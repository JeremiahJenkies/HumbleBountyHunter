//! Audio-engine tests. Run with `cargo test --release -p sonora-engine` (debug works but is slow).

use std::io::Write;
use std::path::{Path, PathBuf};

use sonora_engine::{EngineEvent, LoadRequest, OfflinePlayer, PlayState};

const OUT_RATE: u32 = 48_000;

fn write_sine_wav(path: &Path, freq: f32, rate: u32, secs: f32) {
    let frames = (rate as f32 * secs) as u32;
    let mut f = std::fs::File::create(path).unwrap();
    let data_len = frames * 4;
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data_len).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
    f.write_all(&2u16.to_le_bytes()).unwrap(); // stereo
    f.write_all(&rate.to_le_bytes()).unwrap();
    f.write_all(&(rate * 4).to_le_bytes()).unwrap();
    f.write_all(&4u16.to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&data_len.to_le_bytes()).unwrap();
    let mut buf = Vec::with_capacity(data_len as usize);
    for i in 0..frames {
        let v = ((2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin() * 0.5 * 32767.0) as i16;
        buf.extend_from_slice(&v.to_le_bytes());
        buf.extend_from_slice(&v.to_le_bytes());
    }
    f.write_all(&buf).unwrap();
}

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("sonora-engine-tests");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn sine_file(freq: f32, rate: u32, secs: f32) -> PathBuf {
    let p = tmp(&format!("sine_{freq}_{rate}_{secs}.wav"));
    if !p.exists() {
        write_sine_wav(&p, freq, rate, secs);
    }
    p
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn load(p: &OfflinePlayer, path: &Path) {
    p.load(LoadRequest { path: path.into(), track: 1, start_secs: 0.0, locked: false, autoplay: true });
}

/// Render until the engine reports the end (or `max_secs`). Returns the left channel.
fn render_all(p: &mut OfflinePlayer, max_secs: f32) -> (Vec<f32>, bool) {
    let mut left = Vec::new();
    let mut buf = vec![0f32; 960 * 2];
    let max = (max_secs * OUT_RATE as f32) as usize;
    let mut ended = false;
    while left.len() < max {
        p.render(&mut buf);
        left.extend(buf.chunks_exact(2).map(|f| f[0]));
        if p.events().iter().any(|e| matches!(e, EngineEvent::Ended { .. })) {
            ended = true;
            break;
        }
    }
    (left, ended)
}

fn render_secs(p: &mut OfflinePlayer, secs: f32) -> Vec<f32> {
    let mut out = Vec::new();
    let mut buf = vec![0f32; 480 * 2];
    while (out.len() as f32) < secs * OUT_RATE as f32 {
        p.render(&mut buf);
        out.extend(buf.chunks_exact(2).map(|f| f[0]));
    }
    out
}

/// Frequency by counting rising zero crossings (with interpolation) in a window.
fn measure_freq(x: &[f32]) -> f32 {
    let mut first = None;
    let mut last = 0f32;
    let mut count = 0;
    for i in 1..x.len() {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            let t = (i - 1) as f32 + (-x[i - 1]) / (x[i] - x[i - 1]);
            if first.is_none() {
                first = Some(t);
            } else {
                count += 1;
            }
            last = t;
        }
    }
    match first {
        Some(f) if count > 0 => count as f32 * OUT_RATE as f32 / (last - f),
        _ => 0.0,
    }
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// Steady part of a render: skip the stretcher latency / fade-in and the tail.
fn steady(x: &[f32]) -> &[f32] {
    let a = (OUT_RATE as f32 * 0.4) as usize;
    let b = x.len().saturating_sub((OUT_RATE as f32 * 0.4) as usize);
    &x[a.min(b)..b]
}

const PRESETS: [f32; 18] = [
    0.50, 0.60, 0.70, 0.75, 0.80, 0.85, 0.90, 0.95, 1.00, 1.05, 1.10, 1.15, 1.20, 1.25, 1.35, 1.50, 1.75, 2.00,
];

#[test]
fn every_speed_preset_preserves_pitch_and_changes_duration() {
    // 44.1 kHz source into a 48 kHz device also exercises sample-rate conversion.
    let file = sine_file(440.0, 44_100, 3.0);
    for &speed in PRESETS.iter() {
        let mut p = OfflinePlayer::new(OUT_RATE);
        p.params.set_speed(speed);
        load(&p, &file);
        let (out, ended) = render_all(&mut p, 10.0);
        assert!(ended, "speed {speed}: never ended");
        let secs = out.len() as f32 / OUT_RATE as f32;
        let expected = 3.0 / speed;
        // Output includes stretcher latency and the flush tail (~0.1-0.25 s).
        assert!(
            secs > expected * 0.97 && secs < expected + 0.45,
            "speed {speed}: rendered {secs:.3}s, expected about {expected:.3}s"
        );
        let f = measure_freq(steady(&out));
        assert!((f - 440.0).abs() < 440.0 * 0.01, "speed {speed}: pitch {f:.1} Hz (should stay 440)");
        assert!(rms(steady(&out)) > 0.15, "speed {speed}: output too quiet");
        assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
    }
}

#[test]
fn pitch_follows_speed_when_preservation_is_off() {
    let file = sine_file(440.0, 48_000, 3.0);
    for (speed, want) in [(2.0f32, 880.0f32), (0.5, 220.0), (1.25, 550.0)] {
        let mut p = OfflinePlayer::new(OUT_RATE);
        p.params.set_preserve_pitch(false);
        p.params.set_speed(speed);
        load(&p, &file);
        let (out, _) = render_all(&mut p, 10.0);
        let f = measure_freq(steady(&out));
        assert!((f - want).abs() < want * 0.015, "speed {speed}: {f:.1} Hz, want {want}");
    }
}

#[test]
fn independent_pitch_shift() {
    let file = sine_file(440.0, 48_000, 3.0);
    for (semis, want) in [(12.0f32, 880.0f32), (-12.0, 220.0), (7.0, 659.26)] {
        let mut p = OfflinePlayer::new(OUT_RATE);
        p.params.set_semitones(semis);
        p.params.set_speed(1.0);
        load(&p, &file);
        let (out, _) = render_all(&mut p, 10.0);
        let secs = out.len() as f32 / OUT_RATE as f32;
        assert!(secs < 3.5, "pitch shift must not change duration ({secs}s)");
        let f = measure_freq(steady(&out));
        assert!((f - want).abs() < want * 0.015, "{semis} st: {f:.1} Hz, want {want}");
    }
}

#[test]
fn live_speed_changes_are_smooth_and_keep_the_playhead() {
    let file = sine_file(440.0, 48_000, 12.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    load(&p, &file);
    let a = render_secs(&mut p, 2.0);
    let pos_before = p.status().position;
    p.params.set_speed(1.5);
    let b = render_secs(&mut p, 2.0);
    p.params.set_speed(0.75);
    let c = render_secs(&mut p, 2.0);
    let pos_after = p.status().position;

    // No restart: the playhead kept moving forward (2 s at ~1.5x + 2 s at ~0.75x ≈ 4.5 s more).
    assert!(pos_before > 1.6 && pos_before < 2.1, "pos before {pos_before}");
    let moved = pos_after - pos_before;
    assert!(moved > 4.0 && moved < 5.0, "moved {moved}");

    // No clicks: a 0.5-amplitude 440 Hz sine changes by at most ~0.029 per sample.
    let all: Vec<f32> = a.into_iter().chain(b).chain(c).collect();
    let s = &all[(OUT_RATE as usize / 2)..];
    let max_step = s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(max_step < 0.06, "discontinuity {max_step}");
    // Pitch unchanged in every segment.
    for seg in s.chunks(OUT_RATE as usize).skip(1) {
        let f = measure_freq(seg);
        assert!((f - 440.0).abs() < 6.0, "segment pitch {f}");
    }
}

#[test]
fn seeking_jumps_without_restarting() {
    let file = sine_file(440.0, 44_100, 12.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    load(&p, &file);
    render_secs(&mut p, 0.5);
    p.seek(8.0);
    render_secs(&mut p, 1.0);
    let pos = p.status().position;
    assert!(pos > 8.6 && pos < 9.1, "position after seek {pos}");
    assert_eq!(p.status().state, PlayState::Playing);
    let out = render_secs(&mut p, 1.0);
    assert!((measure_freq(&out) - 440.0).abs() < 5.0);
}

#[test]
fn pause_and_resume_fade_without_clicks() {
    let file = sine_file(440.0, 48_000, 6.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    load(&p, &file);
    let mut out = render_secs(&mut p, 1.0);
    p.pause();
    out.extend(render_secs(&mut p, 0.3));
    let pos_paused = p.status().position;
    out.extend(render_secs(&mut p, 0.3));
    assert!((p.status().position - pos_paused).abs() < 1e-6, "position moved while paused");
    p.play();
    out.extend(render_secs(&mut p, 1.0));
    let s = &out[(OUT_RATE as usize / 2)..];
    let max_step = s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(max_step < 0.06, "click {max_step}");
    let tail = &out[out.len() - OUT_RATE as usize / 2..];
    assert!(rms(tail) > 0.2, "did not resume");
}

#[test]
fn locked_tracks_ignore_speed_and_pitch() {
    let file = sine_file(440.0, 48_000, 3.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_speed(2.0);
    p.params.set_semitones(5.0);
    p.load(LoadRequest { path: file, track: 9, start_secs: 0.0, locked: true, autoplay: true });
    let (out, ended) = render_all(&mut p, 10.0);
    assert!(ended);
    let secs = out.len() as f32 / OUT_RATE as f32;
    assert!(secs > 2.9 && secs < 3.5, "locked track duration {secs}");
    assert!((measure_freq(steady(&out)) - 440.0).abs() < 5.0);
}

#[test]
fn every_container_and_codec_decodes() {
    for name in ["tone.wav", "tone.mp3", "tone.flac", "tone.ogg", "tone.opus", "tone.m4a"] {
        let mut p = OfflinePlayer::new(OUT_RATE);
        load(&p, &fixture(name));
        let (out, ended) = render_all(&mut p, 5.0);
        assert!(ended, "{name}: did not finish");
        let errors: Vec<_> = p.events().into_iter().filter(|e| matches!(e, EngineEvent::Error { .. })).collect();
        assert!(errors.is_empty(), "{name}: {errors:?}");
        let f = measure_freq(steady(&out));
        assert!((f - 440.0).abs() < 6.0, "{name}: {f} Hz");
    }
}

#[test]
fn gapless_handover_to_next_track() {
    let a = sine_file(440.0, 48_000, 2.0);
    let b = sine_file(440.0, 44_100, 2.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    load(&p, &a);
    p.set_next(Some((2, b)));
    let mut out = Vec::new();
    let mut changed = false;
    let mut buf = vec![0f32; 480 * 2];
    for _ in 0..(OUT_RATE as usize * 5 / 480) {
        p.render(&mut buf);
        out.extend(buf.chunks_exact(2).map(|f| f[0]));
        for e in p.events() {
            if matches!(e, EngineEvent::TrackChanged { track: 2 }) {
                changed = true;
            }
        }
    }
    assert!(changed, "no hand-over event");
    // No silent gap anywhere between 0.3 s and 3.7 s.
    let s = &out[(OUT_RATE as f32 * 0.3) as usize..(OUT_RATE as f32 * 3.7) as usize];
    for (i, w) in s.chunks(480).enumerate() {
        assert!(rms(w) > 0.1, "gap in gapless playback at {:.3}s (rms {})", 0.3 + i as f32 * 0.01, rms(w));
    }
}

#[test]
fn long_session_stays_stable() {
    // 10 minutes of audio at 1.25x with constant parameter wiggling.
    let file = sine_file(330.0, 44_100, 60.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_speed(1.25);
    p.params.set_reverb_mix(0.3);
    p.params.set_bass_db(6.0);
    load(&p, &file);
    let mut next_id = 2u64;
    p.set_next(Some((next_id, file.clone())));
    let mut buf = vec![0f32; 512 * 2];
    let total = OUT_RATE as usize * 600;
    let mut done = 0;
    let mut peak = 0f32;
    let mut handovers = 0;
    while done < total {
        p.render(&mut buf);
        for v in &buf {
            assert!(v.is_finite());
            peak = peak.max(v.abs());
        }
        for e in p.events() {
            if let EngineEvent::TrackChanged { .. } = e {
                handovers += 1;
                next_id += 1;
                p.set_next(Some((next_id, file.clone())));
            }
        }
        if done % (OUT_RATE as usize * 7) < 512 {
            p.params.set_speed(if (done / 7) % 2 == 0 { 0.8 } else { 1.6 });
        }
        done += 512;
    }
    assert!(peak <= 1.0);
    assert!(handovers >= 6, "handovers {handovers}");
    assert_eq!(p.status().state, PlayState::Playing);
}

#[test]
fn effects_change_the_signal_and_stay_bounded() {
    let file = sine_file(100.0, 48_000, 3.0);
    let mut flat = OfflinePlayer::new(OUT_RATE);
    load(&flat, &file);
    let a = render_secs(&mut flat, 2.0);
    let mut boosted = OfflinePlayer::new(OUT_RATE);
    boosted.params.set_bass_db(9.0);
    boosted.params.set_eq_band(2, 6.0);
    load(&boosted, &file);
    let b = render_secs(&mut boosted, 2.0);
    assert!(rms(steady(&b)) > rms(steady(&a)) * 1.3, "bass boost had no effect");
    assert!(b.iter().all(|v| v.abs() <= 1.0), "limiter let a sample through above 0 dBFS");
}

#[test]
fn lowpass_muffles_and_autopan_moves_sound() {
    let file = sine_file(6000.0, 48_000, 4.0);
    let mut dry = OfflinePlayer::new(OUT_RATE);
    load(&dry, &file);
    let a = render_secs(&mut dry, 2.0);
    let mut muffled = OfflinePlayer::new(OUT_RATE);
    muffled.params.set_lowpass_hz(600.0);
    load(&muffled, &file);
    let b = render_secs(&mut muffled, 2.0);
    assert!(rms(steady(&b)) < rms(steady(&a)) * 0.1, "low-pass did not muffle");

    // 8D: left-channel level rises and falls over a 2 s cycle.
    let file = sine_file(440.0, 48_000, 6.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_autopan_rate(0.5);
    load(&p, &file);
    let mut buf = vec![0f32; 4800 * 2];
    let mut levels = vec![];
    for _ in 0..40 {
        p.render(&mut buf);
        let l: Vec<f32> = buf.chunks_exact(2).map(|f| f[0]).collect();
        levels.push(rms(&l));
    }
    let (lo, hi) = levels[10..].iter().fold((f32::MAX, 0f32), |(a, b), &v| (a.min(v), b.max(v)));
    assert!(hi > lo * 3.0, "auto-pan did not move the sound ({lo}..{hi})");
}
