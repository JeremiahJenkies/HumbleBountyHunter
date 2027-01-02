//! Converts audio files to FLAC, MP3 or WAV and files them as `Artist/Album/01 - Title.ext`.
//! Everything streams: a song is decoded, encoded and written a fraction of a second at a time, so
//! memory use doesn't depend on its length. Originals are only ever read.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use lofty::config::WriteOptions;
use lofty::prelude::*;
use lofty::tag::{ItemKey, Tag};
use serde::Deserialize;
use sonora_engine::source::{Read, Source};

use crate::error::{AppError, AppResult};

#[derive(Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// Copy the file as it is.
    #[default]
    Original,
    Flac,
    Mp3,
    Wav,
}

/// Details for the folder names and for tags the file doesn't have yet.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Meta {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_no: Option<u32>,
    pub year: Option<u32>,
    /// Licence and source, kept in the file's comment.
    pub comment: Option<String>,
}

impl Meta {
    /// Fill the gaps from the tags already in `path`.
    pub fn or_from_file(mut self, path: &Path) -> Self {
        if let Ok(f) = lofty::read_from_path(path) {
            if let Some(t) = f.primary_tag().or_else(|| f.first_tag()) {
                let own = |v: Option<std::borrow::Cow<str>>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
                self.title = self.title.or(own(t.title()));
                self.artist = self.artist.or(own(t.artist()));
                self.album = self.album.or(own(t.album()));
                self.album_artist = self.album_artist.or(t.get_string(&ItemKey::AlbumArtist).map(String::from));
                self.track_no = self.track_no.or(t.track());
                self.year = self.year.or(t.year());
            }
        }
        self
    }
}

/// A name that is valid as one folder or file name on Windows.
pub fn safe_name(s: &str, fallback: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t: String = t.trim_matches(|c| c == '.' || c == ' ').chars().take(80).collect();
    let t = t.trim_end_matches(['.', ' ']).to_string();
    let stem = t.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    match (t.is_empty(), device) {
        (true, _) => fallback.to_string(),
        (_, true) => format!("_{t}"),
        _ => t,
    }
}

/// Where a song belongs: `root/Artist/Album/01 - Title.ext`, never overwriting another file.
pub fn organised_path(root: &Path, m: &Meta, stem: &str, ext: &str) -> PathBuf {
    let artist = m.album_artist.as_deref().or(m.artist.as_deref()).unwrap_or("");
    let dir = root.join(safe_name(artist, "Unknown Artist")).join(safe_name(m.album.as_deref().unwrap_or(""), "Singles"));
    let title = safe_name(m.title.as_deref().unwrap_or(stem), "Untitled");
    let name = match m.track_no.filter(|n| *n > 0) {
        Some(n) => format!("{n:02} - {title}"),
        None => title,
    };
    let mut p = dir.join(format!("{name}.{ext}"));
    let mut i = 2;
    while p.exists() {
        p = dir.join(format!("{name} ({i}).{ext}"));
        i += 1;
    }
    p
}

/// Convert or copy `src` into the organised music folder and return the new file.
/// `progress` gets 0..=1 and returns false to cancel.
pub fn convert(src: &Path, root: &Path, format: Format, meta: Meta, progress: &mut dyn FnMut(f32) -> bool) -> AppResult<PathBuf> {
    let meta = meta.or_from_file(src);
    let own_ext = src.extension().and_then(|e| e.to_str()).unwrap_or("mp3").to_ascii_lowercase();
    let ext = match format {
        Format::Original => own_ext.as_str(),
        Format::Flac => "flac",
        Format::Mp3 => "mp3",
        Format::Wav => "wav",
    };
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let out = organised_path(root, &meta, &stem, ext);
    std::fs::create_dir_all(out.parent().expect("has a folder"))?;
    // Work on a hidden name so the folder watcher never sees half a song.
    let tmp = out.with_extension(format!("{ext}.part"));
    let done = (|| -> AppResult<()> {
        match format {
            Format::Original => {
                std::fs::copy(src, &tmp)?;
            }
            _ => encode(src, &tmp, format, progress)?,
        }
        write_tags(src, &tmp, ext, &meta);
        std::fs::rename(&tmp, &out)?;
        Ok(())
    })();
    if let Err(e) = done {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    progress(1.0);
    Ok(out)
}

/// Carry every tag and the cover over, then add what was missing.
fn write_tags(src: &Path, out: &Path, ext: &str, m: &Meta) {
    let Some(kind) = lofty::file::FileType::from_ext(ext) else { return };
    let tag_type = kind.primary_tag_type();
    let mut tag = lofty::read_from_path(src)
        .ok()
        .and_then(|f| f.primary_tag().or_else(|| f.first_tag()).cloned())
        .unwrap_or_else(|| Tag::new(tag_type));
    tag.re_map(tag_type);
    let mut fill = |key: ItemKey, v: Option<String>| {
        if let Some(v) = v.filter(|v| !v.is_empty()) {
            if tag.get_string(&key).is_none_or(|x| x.trim().is_empty()) {
                tag.insert_text(key, v);
            }
        }
    };
    fill(ItemKey::TrackTitle, m.title.clone());
    fill(ItemKey::TrackArtist, m.artist.clone());
    fill(ItemKey::AlbumTitle, m.album.clone());
    fill(ItemKey::AlbumArtist, m.album_artist.clone());
    fill(ItemKey::TrackNumber, m.track_no.map(|n| n.to_string()));
    fill(ItemKey::RecordingDate, m.year.map(|n| n.to_string()));
    fill(ItemKey::Comment, m.comment.clone());
    // The temporary name hides the real type, so say what it is.
    let save = || -> Result<(), Box<dyn std::error::Error>> {
        let mut f = std::fs::OpenOptions::new().read(true).write(true).open(out)?;
        tag.save_to(&mut f, WriteOptions::default())?;
        Ok(())
    };
    if let Err(e) = save() {
        log::info!("tags not written to {}: {e}", out.display());
    }
}

fn enc_err(e: impl std::fmt::Debug) -> AppError {
    AppError::msg(format!("Encoder error: {e:?}"))
}

pub fn encode(src: &Path, out: &Path, format: Format, progress: &mut dyn FnMut(f32) -> bool) -> AppResult<()> {
    let info = sonora_engine::probe_info(src)?;
    let mut s = Source::open(src)?;
    let rate = s.rate;
    let total = s.total_frames.filter(|n| *n > 0);
    // Keep high-resolution sources at 24 bits. Everything else fits 16 exactly or is lossy anyway.
    let bits: usize = if info.lossless && info.bits_per_sample.unwrap_or(16) > 16 { 24 } else { 16 };
    let mut w = BufWriter::new(File::create(out)?);
    let mut buf: Vec<f32> = Vec::new();
    let mut frames = 0u64;
    // Reads at least `want` stereo frames unless the song ends; false at the end.
    let mut fill = |buf: &mut Vec<f32>, want: usize| -> AppResult<bool> {
        while buf.len() < want * 2 {
            match s.read(buf)? {
                Read::Data => {}
                Read::Eof => return Ok(false),
            }
        }
        Ok(true)
    };
    let mut step = |n: usize| -> AppResult<()> {
        let before = frames / rate as u64;
        frames += n as u64;
        // Report about once per second of audio.
        if frames / rate as u64 != before && !progress(total.map_or(0.0, |t| (frames as f32 / t as f32).min(0.99))) {
            return Err(AppError::msg("Cancelled"));
        }
        Ok(())
    };
    let max = (1i64 << (bits - 1)) as f32;
    let int = |v: f32| (v * max).round().clamp(-max, max - 1.0) as i32;
    match format {
        Format::Original => unreachable!("copied, not encoded"),
        Format::Wav => {
            let header = |w: &mut BufWriter<File>, data: u32| -> std::io::Result<()> {
                let block = 2 * bits as u32 / 8;
                w.write_all(b"RIFF")?;
                w.write_all(&(36 + data).to_le_bytes())?;
                w.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x02\0")?;
                w.write_all(&rate.to_le_bytes())?;
                w.write_all(&(rate * block).to_le_bytes())?;
                w.write_all(&(block as u16).to_le_bytes())?;
                w.write_all(&(bits as u16).to_le_bytes())?;
                w.write_all(b"data")?;
                w.write_all(&data.to_le_bytes())
            };
            header(&mut w, 0)?;
            let mut bytes = 0u64;
            loop {
                let more = fill(&mut buf, 4096)?;
                for v in &buf {
                    w.write_all(&int(*v).to_le_bytes()[..bits / 8])?;
                }
                bytes += (buf.len() * bits / 8) as u64;
                step(buf.len() / 2)?;
                buf.clear();
                if !more {
                    break;
                }
            }
            let data = u32::try_from(bytes).ok().filter(|b| *b < u32::MAX - 36).ok_or_else(|| AppError::msg("Too long for a WAV file (4 GB limit). Use FLAC instead."))?;
            w.seek(SeekFrom::Start(0))?;
            header(&mut w, data)?;
        }
        Format::Flac => {
            use flacenc::bitsink::ByteSink;
            use flacenc::component::{BitRepr, StreamInfo};
            use flacenc::error::Verify;
            use flacenc::source::{Context, Fill, FrameBuf};
            const BLOCK: usize = 4096;
            let config = flacenc::config::Encoder::default().into_verified().map_err(|e| enc_err(e.1))?;
            let mut si = StreamInfo::new(rate as usize, 2, bits).map_err(enc_err)?;
            let mut ctx = Context::new(bits, 2);
            let head = |si: &StreamInfo| -> AppResult<Vec<u8>> {
                let mut sink = ByteSink::new();
                si.write(&mut sink).map_err(enc_err)?;
                let body = sink.as_slice().to_vec();
                let mut h = b"fLaC\x00".to_vec();
                h.extend(&(body.len() as u32).to_be_bytes()[1..]);
                h.extend(body);
                // A last block of padding leaves room for tags.
                h.extend(b"\x81\0\x10\0");
                h.resize(h.len() + 4096, 0);
                Ok(h)
            };
            w.write_all(&head(&si)?)?;
            let mut pcm: Vec<i32> = Vec::with_capacity(BLOCK * 2);
            let mut n = 0;
            loop {
                let more = fill(&mut buf, BLOCK)?;
                while buf.len() >= BLOCK * 2 || (!more && !buf.is_empty()) {
                    let take = buf.len().min(BLOCK * 2);
                    pcm.clear();
                    pcm.extend(buf[..take].iter().map(|v| int(*v)));
                    buf.drain(..take);
                    ctx.fill_interleaved(&pcm).map_err(enc_err)?;
                    let mut fb = FrameBuf::with_size(2, take / 2).map_err(enc_err)?;
                    fb.fill_interleaved(&pcm).map_err(enc_err)?;
                    let frame = flacenc::encode_fixed_size_frame(&config, &fb, n, &si).map_err(enc_err)?;
                    let mut sink = ByteSink::new();
                    frame.write(&mut sink).map_err(enc_err)?;
                    w.write_all(sink.as_slice())?;
                    si.update_frame_info(&frame);
                    n += 1;
                    step(take / 2)?;
                }
                if !more {
                    break;
                }
            }
            // A short last block doesn't count towards the block sizes of a fixed-size stream.
            if n > 1 {
                si.set_block_sizes(BLOCK, BLOCK).map_err(enc_err)?;
            }
            si.set_total_samples(ctx.total_samples());
            si.set_md5_digest(&ctx.md5_digest());
            w.seek(SeekFrom::Start(0))?;
            w.write_all(&head(&si)?)?;
        }
        Format::Mp3 => {
            use mp3lame_encoder::{Bitrate, Builder, FlushNoGap, InterleavedPcm, Quality};
            let mut b = Builder::new().ok_or_else(|| AppError::msg("The MP3 encoder couldn't start"))?;
            b.set_num_channels(2).map_err(enc_err)?;
            b.set_sample_rate(rate).map_err(enc_err)?;
            if rate > 48_000 {
                b.set_output_sample_rate(std::num::NonZeroU32::new(if rate % 44_100 == 0 { 44_100 } else { 48_000 })).map_err(enc_err)?;
            }
            b.set_brate(Bitrate::Kbps320).map_err(enc_err)?;
            b.set_quality(Quality::NearBest).map_err(enc_err)?;
            b.set_to_write_vbr_tag(true).map_err(enc_err)?;
            let mut enc = b.build().map_err(enc_err)?;
            let mut mp3: Vec<u8> = Vec::new();
            loop {
                let more = fill(&mut buf, 4096)?;
                mp3.clear();
                mp3.reserve(mp3lame_encoder::max_required_buffer_size(buf.len() / 2));
                enc.encode_to_vec(InterleavedPcm(&buf), &mut mp3).map_err(enc_err)?;
                w.write_all(&mp3)?;
                step(buf.len() / 2)?;
                buf.clear();
                if !more {
                    break;
                }
            }
            mp3.clear();
            mp3.reserve(7200);
            enc.flush_to_vec::<FlushNoGap>(&mut mp3).map_err(enc_err)?;
            w.write_all(&mp3)?;
            // The first frame holds the exact length and padding, for gapless playback.
            let mut tag = Vec::with_capacity(enc.lame_tag_size().max(2880));
            if enc.lame_tag_encode_to_vec(&mut tag).is_some() {
                w.seek(SeekFrom::Start(0))?;
                w.write_all(&tag)?;
            }
        }
    }
    w.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_all(p: &Path) -> (u32, Vec<f32>) {
        let mut s = Source::open(p).unwrap();
        let mut v = vec![];
        while let Read::Data = s.read(&mut v).unwrap() {}
        (s.rate, v)
    }

    #[test]
    fn names_are_safe_on_windows() {
        assert_eq!(safe_name("AC/DC: Live?", "x"), "AC DC Live");
        assert_eq!(safe_name("  ...  ", "Unknown"), "Unknown");
        assert_eq!(safe_name("CON", "x"), "_CON");
        assert_eq!(safe_name("..\\..\\evil", "x"), "evil");
        assert_eq!(safe_name("Mr. Smith.", "x"), "Mr. Smith");
    }

    #[test]
    fn converts_streams_tags_and_files_songs() {
        let dir = std::env::temp_dir().join(format!("hbh-convert-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("engine/tests/fixtures/tone.flac");
        let (rate, original) = read_all(&src);
        let meta = Meta { title: Some("Tone: one".into()), artist: Some("Test".into()), album: Some("Set".into()), track_no: Some(3), ..Default::default() };
        for f in [Format::Flac, Format::Wav, Format::Mp3, Format::Original] {
            let mut calls = 0;
            let out = convert(&src, &dir, f, meta.clone(), &mut |_| { calls += 1; true }).unwrap_or_else(|e| panic!("{f:?}: {e}"));
            assert!(out.starts_with(dir.join("Test").join("Set")), "{}", out.display());
            assert!(out.file_name().unwrap().to_string_lossy().starts_with("03 - Tone one"));
            let (r, got) = read_all(&out);
            assert_eq!(r, rate, "{f:?}");
            if f == Format::Mp3 {
                assert!((got.len() as i64 - original.len() as i64).abs() < 2 * 2400, "{} vs {}", got.len(), original.len());
            } else {
                let first = got.iter().zip(&original).position(|(a, b)| a != b);
                assert!(got == original, "{f:?} must be lossless: {} vs {} samples, first difference {first:?}", got.len(), original.len());
            }
            let tags = Meta::default().or_from_file(&out);
            assert_eq!(tags.artist.as_deref(), Some("Test"), "{f:?}");
            assert_eq!(tags.track_no, Some(3), "{f:?}");
        }
        // Cancelling leaves nothing behind.
        let long = dir.join("long.wav");
        let n = 48_000u32 * 2 * 20;
        let mut b = b"RIFF".to_vec();
        b.extend((36 + n).to_le_bytes());
        b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data");
        b.extend(n.to_le_bytes());
        b.resize(b.len() + n as usize, 0);
        std::fs::write(&long, b).unwrap();
        let e = convert(&long, &dir.join("c"), Format::Flac, Meta::default(), &mut |_| false).unwrap_err();
        assert_eq!(e.to_string(), "Cancelled");
        let left = walkdir::WalkDir::new(dir.join("c")).into_iter().flatten().filter(|e| e.file_type().is_file()).count();
        assert_eq!(left, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
