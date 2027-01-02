//! Export part of a song as a file with the sound you hear: speed, pitch, EQ and effects, drawn
//! by the same engine faster than real time. Local files only; the original is never touched.

use std::io::Write;
use std::path::Path;

use serde_json::{Map, Value};
use sonora_engine::{EngineEvent, LoadRequest, OfflinePlayer, Params};

use crate::convert::{encode, Format};
use crate::error::{AppError, AppResult};

const RATE: u32 = 48_000;
/// Longest clip (of finished audio).
const MAX_SECS: f64 = 15.0 * 60.0;

/// Render `from..to` seconds of `src` with `sound` (the player's parameters) into `out`.
pub fn export(src: &Path, from: f64, to: f64, sound: &Map<String, Value>, loudness: Option<f32>, out: &Path, format: Format, tmp: &Path, progress: &mut dyn FnMut(f32)) -> AppResult<()> {
    let len = to - from;
    if !(len >= 0.5 && from >= 0.0) {
        return Err(AppError::msg("Choose at least half a second."));
    }
    let mut p = OfflinePlayer::new(RATE);
    for (k, v) in sound {
        set(&p.params, k, v);
    }
    // The clip has its own level: the volume slider is for your ears only.
    p.params.set_volume(1.0);
    p.params.set_muted(false);
    let speed = if p.params.bypass() { 1.0 } else { p.params.speed() as f64 };
    let secs = len / speed;
    if secs > MAX_SECS {
        return Err(AppError::msg("Clips can be up to 15 minutes long."));
    }
    p.load(LoadRequest { path: src.into(), track: 1, start_secs: from, locked: false, autoplay: true, loudness });

    std::fs::create_dir_all(tmp)?;
    let wav = tmp.join(format!("clip-{}.wav", std::process::id()));
    let r = (|| -> AppResult<()> {
        let total = (secs * RATE as f64) as usize;
        let mut f = std::io::BufWriter::new(std::fs::File::create(&wav)?);
        let bytes = total as u32 * 4;
        f.write_all(b"RIFF")?;
        f.write_all(&(36 + bytes).to_le_bytes())?;
        f.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x02\0")?;
        f.write_all(&RATE.to_le_bytes())?;
        f.write_all(&(RATE * 4).to_le_bytes())?;
        f.write_all(b"\x04\0\x10\0data")?;
        f.write_all(&bytes.to_le_bytes())?;
        let mut buf = vec![0f32; 1024 * 2];
        // Short fades, so the clip starts and stops cleanly wherever it was cut.
        let fade = (RATE as usize / 100).min(total / 4).max(1);
        let (mut done, mut silent) = (0usize, false);
        while done < total {
            let n = 1024.min(total - done);
            if silent {
                buf.fill(0.0);
            } else {
                p.render(&mut buf);
            }
            for e in p.events() {
                match e {
                    EngineEvent::Error { message, .. } => return Err(AppError::msg(message)),
                    EngineEvent::Ended { .. } => silent = true,
                    _ => {}
                }
            }
            for (i, s) in buf[..n * 2].chunks_exact(2).enumerate() {
                let at = done + i;
                let g = (at as f32 / fade as f32).min((total - at) as f32 / fade as f32).min(1.0);
                for v in s {
                    f.write_all(&((v * g * 32767.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes())?;
                }
            }
            done += n;
            if done % (RATE as usize / 2) < 1024 {
                progress(done as f32 / total as f32 * 0.9);
            }
        }
        f.flush()?;
        drop(f);
        match format {
            Format::Wav | Format::Original => {
                std::fs::copy(&wav, out)?;
            }
            f => encode(&wav, out, f, &mut |_| true)?,
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&wav);
    if r.is_err() {
        let _ = std::fs::remove_file(out);
    }
    progress(1.0);
    r
}

/// Same names as the interface uses (see `commands::apply_param`).
pub fn set(p: &Params, key: &str, v: &Value) {
    match key {
        "eq" => {
            for (i, x) in v.as_array().into_iter().flatten().take(10).enumerate() {
                p.set_eq_band(i, x.as_f64().unwrap_or(0.0) as f32);
            }
        }
        _ => {
            if let Some(n) = v.as_f64().or_else(|| v.as_bool().map(|b| if b { 1.0 } else { 0.0 })) {
                p.set_by_name(key, n);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sonora_engine::source::{Read, Source};

    #[test]
    fn exports_the_chosen_part_with_the_sound_on() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/starter/01 Glass Horizon.mp3");
        let dir = std::env::temp_dir().join(format!("hbh-clip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sound = json!({"speed": 0.8, "preservePitch": false, "reverbMix": 0.3, "volume": 0.0, "muted": true});
        for (f, ext) in [(Format::Wav, "wav"), (Format::Mp3, "mp3"), (Format::Flac, "flac")] {
            let out = dir.join(format!("clip.{ext}"));
            let mut last = 0.0;
            export(&src, 20.0, 24.0, sound.as_object().unwrap(), None, &out, f, &dir, &mut |p| last = p).unwrap();
            assert_eq!(last, 1.0);
            let mut s = Source::open(&out).unwrap();
            let mut v = vec![];
            while let Read::Data = s.read(&mut v).unwrap() {}
            let secs = v.len() as f64 / 2.0 / s.rate as f64;
            assert!((secs - 5.0).abs() < 0.06, "4 s at 0.8x is 5 s, got {secs} ({ext})");
            let rms = (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
            assert!(rms > 0.01, "audible whatever the volume slider says: {rms}");
            assert!(v[..4].iter().all(|x| x.abs() < 0.02), "fades in");
        }
        assert!(export(&src, 5.0, 5.1, &Map::new(), None, &dir.join("x.wav"), Format::Wav, &dir, &mut |_| {}).is_err());
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 3, "no temporary files left: {left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
