//! File decoding with Symphonia. Every source is delivered as interleaved stereo `f32`.

use std::fs::File;
use std::path::Path;
use std::sync::OnceLock;

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase, Timestamp};

use crate::EngineError;

fn codecs() -> &'static CodecRegistry {
    static REG: OnceLock<CodecRegistry> = OnceLock::new();
    REG.get_or_init(|| {
        let mut r = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut r);
        r.register_audio_decoder_at_tier::<symphonia_opus::OpusDecoder>(Tier::Fallback);
        r
    })
}

/// File extensions SONORA will try to import and play.
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "mp3", "wav", "flac", "aac", "m4a", "mp4", "ogg", "oga", "opus", "webm", "mka", "aif", "aiff",
    "caf", "alac",
];

pub fn is_supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| SUPPORTED_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub enum Read {
    /// Some frames were appended.
    Data,
    /// The stream has ended.
    Eof,
}

pub struct Source {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    pub rate: u32,
    pub channels: usize,
    pub total_frames: Option<u64>,
    tmp: Vec<f32>,
    /// Frame index of the next frame the decoder will deliver.
    cur_frame: u64,
    /// After an accurate seek, frames before this index are dropped.
    skip_until: u64,
}

impl Source {
    pub fn open(path: &Path) -> Result<Self, EngineError> {
        let file = File::open(path).map_err(|e| EngineError::Open(format!("{}: {e}", path.display())))?;
        let file = crate::lean::Lean::new(file).map_err(|e| EngineError::Open(format!("{}: {e}", path.display())))?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        let reader = symphonia::default::get_probe()
            .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
            .map_err(|e| EngineError::Unsupported(format!("{}: {e}", path.display())))?;
        Self::from_reader(reader)
    }

    fn from_reader(reader: Box<dyn FormatReader>) -> Result<Self, EngineError> {
        let track = reader
            .default_track(TrackType::Audio)
            .ok_or_else(|| EngineError::Unsupported("no audio track".into()))?;
        let track_id = track.id;
        let time_base = track.time_base;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| EngineError::Unsupported("track has no audio parameters".into()))?
            .clone();
        let decoder = codecs()
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .map_err(|e| EngineError::Unsupported(format!("decoder: {e}")))?;
        let rate = params.sample_rate.unwrap_or(48_000).max(1);
        let channels = params.channels.as_ref().map(|c| c.count()).unwrap_or(2).max(1);
        let total_frames = track.num_frames.or_else(|| {
            let tb = time_base?;
            let dur = track.duration?;
            let t = tb.calc_duration(dur)?;
            Some((t.as_secs_f64() * rate as f64) as u64)
        });
        Ok(Self {
            reader,
            decoder,
            track_id,
            time_base,
            rate,
            channels,
            total_frames,
            tmp: Vec::with_capacity(8192),
            cur_frame: 0,
            skip_until: 0,
        })
    }

    pub fn duration_secs(&self) -> Option<f64> {
        self.total_frames.map(|f| f as f64 / self.rate as f64)
    }

    fn ts_to_frame(&self, ts: Timestamp) -> u64 {
        match self.time_base {
            Some(tb) => tb
                .calc_time(ts)
                .map(|t| (t.as_secs_f64() * self.rate as f64).max(0.0) as u64)
                .unwrap_or(0),
            None => ts.get().max(0) as u64,
        }
    }

    /// Seek so that the next delivered frame is `frame` (sample-accurate where the format allows).
    pub fn seek(&mut self, frame: u64) -> Result<u64, EngineError> {
        let secs = frame as f64 / self.rate as f64;
        let time = Time::try_from_secs_f64(secs).unwrap_or(Time::from(0u32));
        match self.reader.seek(
            SeekMode::Accurate,
            SeekTo::Time { time, track_id: Some(self.track_id) },
        ) {
            Ok(to) => {
                self.decoder.reset();
                self.cur_frame = self.ts_to_frame(to.actual_ts);
                self.skip_until = self.ts_to_frame(to.required_ts);
                Ok(self.skip_until)
            }
            Err(e) => Err(EngineError::Seek(e.to_string())),
        }
    }

    /// Decode the next packet and append its frames, as interleaved stereo, to `out`.
    pub fn read(&mut self, out: &mut Vec<f32>) -> Result<Read, EngineError> {
        loop {
            let packet = match self.reader.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => return Ok(Read::Eof),
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(Read::Eof)
                }
                Err(SymError::ResetRequired) => {
                    let fresh = Self::from_reader_reset(&mut self.reader)?;
                    self.decoder = fresh;
                    continue;
                }
                Err(e) => return Err(EngineError::Decode(e.to_string())),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(buf) => buf,
                // A single corrupt packet should never stop playback.
                Err(SymError::DecodeError(_)) | Err(SymError::IoError(_)) => continue,
                Err(e) => return Err(EngineError::Decode(e.to_string())),
            };
            let ch = decoded.spec().channels().count().max(1);
            if decoded.spec().rate() > 0 {
                self.rate = decoded.spec().rate();
            }
            self.channels = ch;
            decoded.copy_to_vec_interleaved::<f32>(&mut self.tmp);
            let frames = self.tmp.len() / ch;
            if frames == 0 {
                continue;
            }
            let start = self.cur_frame;
            self.cur_frame += frames as u64;
            // Drop frames before the seek target.
            let skip = if self.skip_until > start {
                ((self.skip_until - start) as usize).min(frames)
            } else {
                0
            };
            if skip == frames {
                continue;
            }
            push_stereo(&self.tmp[skip * ch..], ch, out);
            return Ok(Read::Data);
        }
    }

    fn from_reader_reset(reader: &mut Box<dyn FormatReader>) -> Result<Box<dyn AudioDecoder>, EngineError> {
        let track = reader
            .default_track(TrackType::Audio)
            .ok_or_else(|| EngineError::Unsupported("no audio track".into()))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| EngineError::Unsupported("track has no audio parameters".into()))?
            .clone();
        codecs()
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .map_err(|e| EngineError::Unsupported(format!("decoder: {e}")))
    }
}

/// Convert interleaved audio with `ch` channels into interleaved stereo.
fn push_stereo(src: &[f32], ch: usize, out: &mut Vec<f32>) {
    match ch {
        1 => {
            out.reserve(src.len() * 2);
            for &s in src {
                out.push(s);
                out.push(s);
            }
        }
        2 => out.extend_from_slice(src),
        _ => {
            // Fold surround down: front L/R plus centre and the rest at -3 dB.
            let frames = src.len() / ch;
            out.reserve(frames * 2);
            for f in src.chunks_exact(ch) {
                let mut l = f[0];
                let mut r = f[1];
                if ch > 2 {
                    let c = f[2] * 0.707;
                    l += c;
                    r += c;
                }
                for (i, &s) in f.iter().enumerate().skip(3) {
                    if i % 2 == 1 {
                        l += s * 0.707;
                    } else {
                        r += s * 0.707;
                    }
                }
                out.push(l * 0.6);
                out.push(r * 0.6);
            }
        }
    }
}

/// Decode a whole file into `points` peak values (0..1) for the seek-bar waveform.
/// Technical details of an audio file for the quality panel. Fields are `None` when the container
/// does not say (never guessed).
#[derive(Clone, Debug, Default)]
pub struct TrackInfo {
    pub codec: String,
    pub codec_long: String,
    pub sample_rate: Option<u32>,
    pub bits_per_sample: Option<u32>,
    pub channels: Option<usize>,
    pub duration_secs: Option<f64>,
    /// Average bitrate from file size and duration, kbit/s.
    pub avg_kbps: Option<u32>,
    pub lossless: bool,
}

pub fn probe_info(path: &Path) -> Result<TrackInfo, EngineError> {
    let src = Source::open(path)?;
    let info = src.decoder.codec_info();
    let params = src.decoder.codec_params();
    let duration = src.duration_secs();
    let size = std::fs::metadata(path).ok().map(|m| m.len());
    let short = info.short_name.to_ascii_lowercase();
    let lossless = ["flac", "alac", "wav", "pcm", "aiff"].iter().any(|n| short.contains(n));
    Ok(TrackInfo {
        codec: info.short_name.to_string(),
        codec_long: info.long_name.to_string(),
        sample_rate: params.sample_rate,
        bits_per_sample: params.bits_per_sample.or(params.bits_per_coded_sample).filter(|_| lossless),
        channels: params.channels.as_ref().map(|c| c.count()),
        duration_secs: duration,
        avg_kbps: match (size, duration) {
            (Some(b), Some(d)) if d > 0.5 => Some((b as f64 * 8.0 / d / 1000.0).round() as u32),
            _ => None,
        },
        lossless,
    })
}

pub fn waveform_overview(path: &Path, points: usize) -> Result<Vec<f32>, EngineError> {
    let points = points.clamp(16, 4096);
    let mut src = Source::open(path)?;
    let total = src.total_frames;
    let mut buf = Vec::with_capacity(16384);
    let mut peaks: Vec<f32> = Vec::new();
    // If the length is unknown, collect fine buckets and downsample at the end.
    let bucket = match total {
        Some(t) if t > 0 => (t as usize / points).max(1),
        _ => 2048,
    };
    let (mut acc, mut n) = (0f32, 0usize);
    loop {
        buf.clear();
        match src.read(&mut buf)? {
            Read::Eof => break,
            Read::Data => {
                for f in buf.chunks_exact(2) {
                    let v = f[0].abs().max(f[1].abs());
                    if v > acc {
                        acc = v;
                    }
                    n += 1;
                    if n == bucket {
                        peaks.push(acc);
                        acc = 0.0;
                        n = 0;
                    }
                }
            }
        }
    }
    if n > 0 {
        peaks.push(acc);
    }
    if peaks.is_empty() {
        return Ok(vec![0.0; points]);
    }
    // Resample to exactly `points` values.
    let out: Vec<f32> = (0..points)
        .map(|i| {
            let a = i * peaks.len() / points;
            let b = (((i + 1) * peaks.len()) / points).max(a + 1).min(peaks.len());
            peaks[a..b].iter().cloned().fold(0.0, f32::max)
        })
        .collect();
    let max = out.iter().cloned().fold(1e-6, f32::max);
    Ok(out.into_iter().map(|v| (v / max).min(1.0)).collect())
}

/// Measure a file's integrated loudness and true peak (decodes the whole file).
/// Returns `None` for silent files.
pub fn measure_loudness(path: &Path) -> Result<Option<crate::dsp::LoudnessReport>, EngineError> {
    let mut src = Source::open(path)?;
    let mut meter = crate::dsp::IntegratedLoudness::new(src.rate);
    let mut buf = Vec::with_capacity(16384);
    loop {
        buf.clear();
        match src.read(&mut buf)? {
            Read::Eof => break,
            Read::Data => meter.push(&buf),
        }
    }
    Ok(meter.finish())
}
