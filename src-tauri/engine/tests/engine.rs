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
    p.load(LoadRequest { path: path.into(), track: 1, start_secs: 0.0, locked: false, autoplay: true, loudness: None });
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
    p.load(LoadRequest { path: file, track: 9, start_secs: 0.0, locked: true, autoplay: true, loudness: None });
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

// ------------------------------------------------------------------ 0.3.0 Phase 1: audio foundation

fn true_peak(x: &[f32]) -> f32 {
    // 8x oversampled estimate via linear interpolation between neighbours is too optimistic, so use
    // the samples themselves plus midpoints of a 4-point cubic; good enough to catch overs.
    let mut p = 0f32;
    for w in x.windows(4) {
        for t in [0.0f32, 0.25, 0.5, 0.75] {
            let (x0, x1, x2, x3) = (w[0], w[1], w[2], w[3]);
            let c1 = 0.5 * (x2 - x0);
            let c2 = x0 - 2.5 * x1 + 2.0 * x2 - 0.5 * x3;
            let c3 = 0.5 * (x3 - x0) + 1.5 * (x1 - x2);
            p = p.max((((c3 * t + c2) * t + c1) * t + x1).abs());
        }
    }
    p
}

#[test]
fn true_peak_limiter_holds_the_ceiling_without_waveshaping() {
    // A hot 0.5 sine at 80 Hz with +12 dB bass and +12 dB EQ: the old soft clipper bent this into
    // audible distortion. The limiter must keep every (inter-sample) peak under -1 dBTP.
    let file = sine_file(80.0, 48_000, 4.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_auto_headroom(false);
    p.params.set_volume(1.0);
    p.params.set_bass_db(12.0);
    p.params.set_eq_band(1, 12.0);
    p.params.set_gain_db(12.0);
    load(&p, &file);
    let out = render_secs(&mut p, 3.0);
    let s = steady(&out);
    let ceiling = 10f32.powf(-1.0 / 20.0);
    assert!(true_peak(s) <= ceiling * 1.01, "true peak {} over ceiling", true_peak(s));
    // Still the same pitch: a limiter changes gain, not the waveform's frequency content.
    assert!((measure_freq(s) - 80.0).abs() < 2.0, "pitch {}", measure_freq(s));
    let d = p.diagnostics();
    assert!(d.limiter_gr_db < -1.0, "limiter reported no gain reduction ({})", d.limiter_gr_db);
}

#[test]
fn auto_headroom_keeps_boosts_out_of_the_limiter() {
    let file = sine_file(100.0, 48_000, 3.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_volume(1.0);
    p.params.set_bass_db(6.0);
    load(&p, &file);
    render_secs(&mut p, 2.0);
    let d = p.diagnostics();
    assert!(d.limiter_gr_db > -0.5, "limiter working hard despite auto headroom ({})", d.limiter_gr_db);
}

#[test]
fn original_audio_bypasses_speed_pitch_and_effects() {
    let file = sine_file(440.0, 48_000, 4.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_speed(1.5);
    p.params.set_preserve_pitch(false);
    p.params.set_semitones(3.0);
    p.params.set_lowpass_hz(300.0);
    p.params.set_reverb_mix(0.6);
    p.params.set_bypass(true);
    load(&p, &file);
    let out = render_secs(&mut p, 2.0);
    let f = measure_freq(steady(&out));
    assert!((f - 440.0).abs() < 3.0, "bypass still pitch-shifted: {f}");
    assert!(rms(steady(&out)) > 0.2, "bypass still low-passed");
    // Turning it back off restores the effects (pitch follows speed again).
    p.params.set_bypass(false);
    let out = render_secs(&mut p, 2.0);
    let f = measure_freq(&out[out.len() / 2..]);
    assert!(f > 440.0 * 1.5, "effects did not come back: {f}");
}

#[test]
fn switching_original_audio_is_click_free() {
    let file = sine_file(200.0, 48_000, 4.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_eq_band(3, 10.0);
    p.params.set_lowpass_hz(400.0);
    load(&p, &file);
    let mut x = render_secs(&mut p, 1.0);
    p.params.set_bypass(true);
    x.extend(render_secs(&mut p, 0.5));
    p.params.set_bypass(false);
    x.extend(render_secs(&mut p, 0.5));
    // A 200 Hz sine at <= 0.9 amplitude moves at most ~0.024 per sample; a click jumps much more.
    let s = &x[4800..];
    let max_step = s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
    assert!(max_step < 0.06, "discontinuity {max_step}");
}

#[test]
fn eq_changes_glide_without_zipper_or_clicks() {
    let file = sine_file(500.0, 48_000, 4.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    load(&p, &file);
    let mut x = render_secs(&mut p, 0.5);
    for step in 0..20 {
        p.params.set_eq_band(4, if step % 2 == 0 { 12.0 } else { -12.0 });
        p.params.set_bass_db(if step % 2 == 0 { -12.0 } else { 12.0 });
        x.extend(render_secs(&mut p, 0.05));
    }
    let s = &x[4800..];
    assert!(s.iter().all(|v| v.is_finite()));
    let max_step = s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
    // 500 Hz at full scale moves ~0.065/sample; allow some gain change but no hard jumps.
    assert!(max_step < 0.15, "discontinuity {max_step}");
}

#[test]
fn loudness_normalisation_matches_quiet_and_loud_tracks() {
    fn level(amp_db: f32) -> f32 {
        let file = tmp(&format!("norm_{amp_db}.wav"));
        if !file.exists() {
            write_scaled_sine(&file, 1000.0, 48_000, 8.0, 10f32.powf(amp_db / 20.0));
        }
        let mut p = OfflinePlayer::new(OUT_RATE);
        p.params.set_normalize(true);
        p.params.set_volume(1.0);
        load(&p, &file);
        let out = render_secs(&mut p, 7.0);
        rms(&out[out.len() - 48_000..])
    }
    // 14 dB apart going in; both are within the +6 / -12 dB correction range of -14 LUFS.
    let quiet = level(-20.0);
    let loud = level(-6.0);
    let diff_db = 20.0 * (loud / quiet).log10();
    assert!(diff_db.abs() < 2.0, "still {diff_db:.1} dB apart");
}

fn write_scaled_sine(path: &Path, freq: f32, rate: u32, secs: f32, amp: f32) {
    let frames = (rate as f32 * secs) as u32;
    let mut f = std::fs::File::create(path).unwrap();
    let data_len = frames * 4;
    for chunk in [&b"RIFF"[..]] {
        f.write_all(chunk).unwrap();
    }
    f.write_all(&(36 + data_len).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&2u16.to_le_bytes()).unwrap();
    f.write_all(&rate.to_le_bytes()).unwrap();
    f.write_all(&(rate * 4).to_le_bytes()).unwrap();
    f.write_all(&4u16.to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&data_len.to_le_bytes()).unwrap();
    let mut buf = Vec::with_capacity(data_len as usize);
    for i in 0..frames {
        let v = ((2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin() * amp * 32767.0) as i16;
        buf.extend_from_slice(&v.to_le_bytes());
        buf.extend_from_slice(&v.to_le_bytes());
    }
    f.write_all(&buf).unwrap();
}

#[test]
fn heaviest_preset_renders_well_inside_real_time() {
    // Dropout guard: every DSP stage on, worst-case speed. Each 10 ms buffer must render in a
    // small fraction of 10 ms (CI machines are slow, so the bound is generous: 50 %).
    let file = sine_file(220.0, 44_100, 30.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_speed(2.0);
    p.params.set_semitones(-5.0);
    p.params.set_reverb_mix(0.8);
    p.params.set_bass_db(8.0);
    p.params.set_treble_db(5.0);
    for i in 0..10 {
        p.params.set_eq_band(i, if i % 2 == 0 { 6.0 } else { -6.0 });
    }
    p.params.set_lowpass_hz(5000.0);
    p.params.set_highpass_hz(80.0);
    p.params.set_autopan_rate(0.5);
    p.params.set_normalize(true);
    load(&p, &file);
    let mut buf = vec![0f32; 480 * 2];
    // Warm up (decoder fill), then time.
    for _ in 0..50 {
        p.render(&mut buf);
    }
    let mut worst = 0f64;
    let mut total = 0f64;
    let n = 1000;
    for _ in 0..n {
        let t = std::time::Instant::now();
        p.render(&mut buf);
        let e = t.elapsed().as_secs_f64();
        worst = worst.max(e);
        total += e;
        assert!(buf.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
    }
    let budget = 0.010;
    let avg = total / n as f64;
    assert!(avg < budget * 0.5, "average render {:.2} ms per 10 ms buffer", avg * 1000.0);
    eprintln!("render: avg {:.3} ms, worst {:.3} ms per 10 ms buffer", avg * 1000.0, worst * 1000.0);
    assert_eq!(p.diagnostics().underruns, 0, "offline render underran");
}

// ------------------------------------------------------------------ 0.3.0 Phase 2: professional audio

#[test]
fn parametric_eq_boosts_and_notches_in_the_audio() {
    use sonora_engine::{PeqBand, PeqKind};
    let file = sine_file(1000.0, 48_000, 3.0);
    let level = |setup: &dyn Fn(&OfflinePlayer)| {
        let mut p = OfflinePlayer::new(OUT_RATE);
        p.params.set_auto_headroom(false);
        p.params.set_volume(1.0);
        p.params.set_eq_parametric(true);
        p.params.set_gain_db(-6.0); // keep the boosted tone under the limiter ceiling
        setup(&p);
        load(&p, &file);
        rms(steady(&render_secs(&mut p, 2.0)))
    };
    let flat = level(&|_| {});
    let boosted = level(&|p| p.params.set_peq_band(2, PeqBand { enabled: true, kind: PeqKind::Peak, freq: 1000.0, gain_db: 6.0, q: 1.0 }));
    let notched = level(&|p| p.params.set_peq_band(2, PeqBand { enabled: true, kind: PeqKind::Notch, freq: 1000.0, gain_db: 0.0, q: 2.0 }));
    let off = level(&|p| p.params.set_peq_band(2, PeqBand { enabled: false, kind: PeqKind::Peak, freq: 1000.0, gain_db: 6.0, q: 1.0 }));
    let db = |x: f32| 20.0 * (x / flat).log10();
    assert!((db(boosted) - 6.0).abs() < 0.7, "boost {:.2} dB", db(boosted));
    assert!(db(notched) < -20.0, "notch {:.2} dB", db(notched));
    assert!(db(off).abs() < 0.2, "disabled band changed level {:.2} dB", db(off));
}

#[test]
fn file_info_reports_real_format_details() {
    let info = sonora_engine::probe_info(&fixture("tone.flac")).unwrap();
    assert!(info.lossless, "{info:?}");
    assert!(info.sample_rate.is_some() && info.bits_per_sample.is_some(), "{info:?}");
    let mp3 = sonora_engine::probe_info(&fixture("tone.mp3")).unwrap();
    assert!(!mp3.lossless && mp3.bits_per_sample.is_none(), "{mp3:?}");
    assert!(mp3.avg_kbps.is_some());
}

// ------------------------------------------------------------------ 0.3.0 Phase 3: Viral Audio / Audio Packs

/// Rich stereo test programme: different tones and noise per side, plus a pulsing envelope, so
/// tone, stereo, time and dynamics effects all have something to change.
fn programme_file() -> PathBuf {
    let p = tmp("programme.wav");
    if p.exists() {
        return p;
    }
    let rate = 48_000u32;
    let frames = rate * 6;
    let mut f = std::fs::File::create(&p).unwrap();
    let data_len = frames * 4;
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data_len).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    for v in [16u32.to_le_bytes().to_vec(), 1u16.to_le_bytes().to_vec(), 2u16.to_le_bytes().to_vec(), rate.to_le_bytes().to_vec(),
        (rate * 4).to_le_bytes().to_vec(), 4u16.to_le_bytes().to_vec(), 16u16.to_le_bytes().to_vec()] {
        f.write_all(&v).unwrap();
    }
    f.write_all(b"data").unwrap();
    f.write_all(&data_len.to_le_bytes()).unwrap();
    let mut seed = 12345u32;
    let mut noise = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 - 0.5
    };
    let mut buf = Vec::with_capacity(data_len as usize);
    for i in 0..frames {
        let t = i as f32 / rate as f32;
        let env = 0.55 + 0.45 * (2.0 * std::f32::consts::PI * 2.0 * t).sin().max(0.0);
        let l = (0.25 * (2.0 * std::f32::consts::PI * 110.0 * t).sin() + 0.12 * (2.0 * std::f32::consts::PI * 1760.0 * t).sin() + 0.08 * noise()) * env;
        let r = (0.25 * (2.0 * std::f32::consts::PI * 165.0 * t).sin() + 0.12 * (2.0 * std::f32::consts::PI * 2640.0 * t).sin() + 0.08 * noise()) * env;
        buf.extend_from_slice(&((l * 32767.0) as i16).to_le_bytes());
        buf.extend_from_slice(&((r * 32767.0) as i16).to_le_bytes());
    }
    f.write_all(&buf).unwrap();
    p
}

fn render_stereo(p: &mut OfflinePlayer, secs: f32) -> Vec<f32> {
    let mut out = Vec::new();
    let mut buf = vec![0f32; 480 * 2];
    while (out.len() as f32) < secs * OUT_RATE as f32 * 2.0 {
        p.render(&mut buf);
        out.extend_from_slice(&buf);
    }
    out
}

fn packs() -> Vec<serde_json::Value> {
    let txt = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/lib/audio-packs.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&txt).unwrap();
    v["packs"].as_array().unwrap().clone()
}

fn apply_pack(p: &OfflinePlayer, pack: &serde_json::Value) {
    for (k, v) in pack["params"].as_object().unwrap() {
        let n = v.as_f64().or_else(|| v.as_bool().map(|b| if b { 1.0 } else { 0.0 })).unwrap();
        assert!(p.params.set_by_name(k, n), "pack {} uses unknown parameter {k}", pack["id"]);
    }
}

#[test]
fn every_audio_pack_really_changes_the_audio() {
    let file = programme_file();
    let mut base = OfflinePlayer::new(OUT_RATE);
    base.params.set_bypass(true);
    base.params.set_volume(1.0);
    load(&base, &file);
    let reference = render_stereo(&mut base, 2.5);
    let range = (OUT_RATE as usize)..(OUT_RATE as usize * 5); // 0.5 s .. 2.5 s, interleaved
    let ref_rms = rms(&reference[range.clone()]);
    let all = packs();
    assert!(all.len() >= 47, "only {} packs", all.len());
    let mut report = vec![];
    for pack in &all {
        let mut p = OfflinePlayer::new(OUT_RATE);
        p.params.set_volume(1.0);
        apply_pack(&p, pack);
        load(&p, &file);
        let out = render_stereo(&mut p, 2.5);
        assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0), "pack {} produced invalid samples", pack["id"]);
        let diff: Vec<f32> = out[range.clone()].iter().zip(&reference[range.clone()]).map(|(a, b)| a - b).collect();
        let rel = rms(&diff) / ref_rms;
        report.push(format!("{}={rel:.2}", pack["id"].as_str().unwrap()));
        assert!(rel > 0.08, "pack {} barely changes the audio (relative difference {rel:.3})", pack["id"]);
        assert!(rms(&out[range.clone()]) > ref_rms * 0.08, "pack {} silenced the audio", pack["id"]);
    }
    eprintln!("{}", report.join(" "));
}

#[test]
fn effects_switch_off_click_free_with_original_audio() {
    let file = sine_file(220.0, 48_000, 6.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    for (k, v) in [("satDrive", 0.6), ("width", 1.6), ("modKind", 1.0), ("modMix", 0.5), ("wow", 0.5), ("delayMix", 0.4), ("reverseMix", 0.5)] {
        p.params.set_by_name(k, v);
    }
    load(&p, &file);
    let mut x = render_stereo(&mut p, 1.0);
    p.params.set_bypass(true);
    x.extend(render_stereo(&mut p, 1.0));
    // Once bypassed and settled, the output is the plain sine again (no lingering effects).
    let tail: Vec<f32> = x[x.len() - 9600..].chunks_exact(2).map(|f| f[0]).collect();
    assert!((measure_freq(&tail) - 220.0).abs() < 2.0);
    let left: Vec<f32> = x.chunks_exact(2).map(|f| f[0]).skip(48_000 - 2400).take(9600).collect();
    let max_step = left.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
    assert!(max_step < 0.12, "switching produced a click: {max_step}");
}

#[test]
fn tape_stop_slows_down_before_pausing() {
    let file = sine_file(440.0, 48_000, 8.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_by_name("tapeStopSecs", 1.0);
    load(&p, &file);
    render_secs(&mut p, 1.0);
    p.tape_stop();
    // During the stop the pitch keeps falling, and sound continues well past a normal 12 ms fade.
    let a = render_secs(&mut p, 0.25);
    let b = render_secs(&mut p, 0.25);
    let fa = measure_freq(&a[2400..]);
    let fb = measure_freq(&b[2400..]);
    assert!(fa < 430.0 && fb < fa, "pitch did not fall: {fa} -> {fb}");
    assert!(rms(&b) > 0.02, "went silent too early");
    let rest = render_secs(&mut p, 1.5);
    assert!(rms(&rest[rest.len() - 4800..]) < 1e-4, "never stopped");
    assert_eq!(p.status().state, PlayState::Paused);
    // Resuming spins back up to normal speed.
    p.play();
    render_secs(&mut p, 0.8);
    let c = render_secs(&mut p, 0.5);
    assert!((measure_freq(&c) - 440.0).abs() < 4.0, "did not spin back up: {}", measure_freq(&c));
}

#[test]
fn delay_and_effect_extremes_stay_bounded_for_minutes() {
    let file = programme_file();
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_volume(1.0);
    for (k, v) in [("delayMix", 1.0), ("delayFeedback", 0.9), ("delayMs", 30.0), ("satDrive", 1.0), ("width", 2.0), ("modKind", 2.0),
        ("modMix", 1.0), ("modDepth", 1.0), ("wow", 1.0), ("vinylNoise", 1.0), ("reverseMix", 1.0), ("glitchRate", 4.0), ("bassDb", 12.0)] {
        p.params.set_by_name(k, v);
    }
    p.params.set_reverb_mix(1.0);
    load(&p, &file);
    p.set_next(Some((2, file.clone())));
    let mut buf = vec![0f32; 512 * 2];
    for i in 0..(OUT_RATE as usize * 120 / 512) {
        p.render(&mut buf);
        assert!(buf.iter().all(|v| v.is_finite() && v.abs() <= 1.0), "invalid sample at block {i}");
        if i % 2000 == 0 {
            p.set_next(Some((3 + i as u64, file.clone())));
        }
    }
}

// ------------------------------------------------------------ Transparent signal path

fn write_wav16(path: &Path, rate: u32, frames: usize, f: impl Fn(usize) -> (f32, f32)) {
    let mut data = Vec::with_capacity(frames * 4);
    for i in 0..frames {
        let (l, r) = f(i);
        data.extend_from_slice(&((l * 32767.0) as i16).to_le_bytes());
        data.extend_from_slice(&((r * 32767.0) as i16).to_le_bytes());
    }
    let mut out = std::fs::File::create(path).unwrap();
    out.write_all(b"RIFF").unwrap();
    out.write_all(&(36 + data.len() as u32).to_le_bytes()).unwrap();
    out.write_all(b"WAVEfmt ").unwrap();
    out.write_all(&16u32.to_le_bytes()).unwrap();
    out.write_all(&1u16.to_le_bytes()).unwrap();
    out.write_all(&2u16.to_le_bytes()).unwrap();
    out.write_all(&rate.to_le_bytes()).unwrap();
    out.write_all(&(rate * 4).to_le_bytes()).unwrap();
    out.write_all(&4u16.to_le_bytes()).unwrap();
    out.write_all(&16u16.to_le_bytes()).unwrap();
    out.write_all(b"data").unwrap();
    out.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
    out.write_all(&data).unwrap();
}

/// Deterministic broadband stereo noise (the hardest material for a time-stretcher).
fn noise_file(rate: u32, secs: f32) -> PathBuf {
    let p = tmp(&format!("noise_{rate}_{secs}.wav"));
    if !p.exists() {
        let mut s = 0x9E37_79B9u32;
        let mut next = move || {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s as f32 / u32::MAX as f32 - 0.5) * 0.5
        };
        let v: Vec<(f32, f32)> = (0..(rate as f32 * secs) as usize).map(|_| (next(), next())).collect();
        write_wav16(&p, rate, v.len(), |i| v[i]);
    }
    p
}

/// Every decoded sample of a file, interleaved stereo.
fn decode_all(path: &Path) -> Vec<f32> {
    let mut src = sonora_engine::source::Source::open(path).unwrap();
    let mut out = Vec::new();
    while let Ok(sonora_engine::source::Read::Data) = src.read(&mut out) {}
    out
}

fn render_interleaved(p: &mut OfflinePlayer, secs: f32) -> Vec<f32> {
    let mut out = Vec::new();
    let mut buf = vec![0f32; 480 * 2];
    while out.len() < (secs * OUT_RATE as f32) as usize * 2 {
        p.render(&mut buf);
        out.extend_from_slice(&buf);
    }
    out
}

/// Frame offset at which `out` (interleaved) best matches `reference`, searched up to `max`.
fn best_offset(out: &[f32], reference: &[f32], from: usize, max: usize) -> (usize, f32) {
    let mut best = (0, -1f32);
    for k in 0..max {
        let (mut s, mut a, mut b) = (0f64, 0f64, 0f64);
        for i in (from..from + 4000).step_by(2) {
            let (x, y) = (out[i * 2] as f64, reference[(i - k) * 2] as f64);
            s += x * y;
            a += x * x;
            b += y * y;
        }
        let c = (s / (a * b).sqrt().max(1e-12)) as f32;
        if c > best.1 {
            best = (k, c);
        }
    }
    best
}

fn quiet_neutral(p: &OfflinePlayer) {
    p.params.set_volume(1.0);
    p.params.set_normalize(false);
}

#[test]
fn original_speed_at_the_device_rate_is_bit_exact() {
    let file = noise_file(48_000, 3.0);
    let reference = decode_all(&file);
    let mut p = OfflinePlayer::new(OUT_RATE);
    quiet_neutral(&p);
    load(&p, &file);
    let out = render_interleaved(&mut p, 2.5);
    let (k, c) = best_offset(&out, &reference, 24_000, 400);
    assert!(c > 0.999, "no alignment found (corr {c})");
    // Once the fade-in and the volume glide are done, every sample is identical to the file.
    for i in 24_000..(OUT_RATE as usize * 2) {
        assert_eq!(out[i * 2], reference[(i - k) * 2], "left differs at frame {i}");
        assert_eq!(out[i * 2 + 1], reference[(i - k) * 2 + 1], "right differs at frame {i}");
    }
    assert_eq!(p.diagnostics().path, sonora_engine::PathKind::BitExact);
    assert!(k < 200, "direct path adds latency: {k} frames");
}

#[test]
fn other_rates_are_converted_cleanly_not_through_the_vocoder() {
    // 44.1 kHz noise on a 48 kHz device. The old path (phase vocoder) correlated ~0.36.
    let file = noise_file(44_100, 3.0);
    let reference = decode_all(&file);
    let mut p = OfflinePlayer::new(OUT_RATE);
    quiet_neutral(&p);
    load(&p, &file);
    let out = render_interleaved(&mut p, 2.5);
    assert_eq!(p.diagnostics().path, sonora_engine::PathKind::Resampled);
    // Compare with the same file through the reference resampler at a matching offset.
    let mut rs = sonora_engine::resample::Resampler::new(1 << 18);
    rs.begin_segment(1, 44_100, 0.0, None);
    rs.push(&reference);
    rs.set_eof();
    let mut ideal = vec![0f32; OUT_RATE as usize * 2 * 2];
    rs.produce(44_100.0 / 48_000.0, &mut ideal, |_, _, _| {});
    let (k, c) = best_offset(&out, &ideal, 24_000, 400);
    assert!(c > 0.9999, "correlation with ideal conversion {c}");
    let mut err = 0f64;
    let mut sig = 0f64;
    for i in 24_000..(OUT_RATE as usize * 2) {
        let d = (out[i * 2] - ideal[(i - k) * 2]) as f64;
        err += d * d;
        sig += (ideal[(i - k) * 2] as f64).powi(2);
    }
    let db = 10.0 * (err / sig).log10();
    assert!(db < -120.0, "differs from the reference conversion by {db:.1} dB");
}

#[test]
fn slowed_with_pitch_following_uses_clean_varispeed() {
    let file = noise_file(48_000, 3.0);
    let reference = decode_all(&file);
    let mut p = OfflinePlayer::new(OUT_RATE);
    quiet_neutral(&p);
    p.params.set_preserve_pitch(false);
    p.params.set_speed(0.8);
    load(&p, &file);
    let out = render_interleaved(&mut p, 2.0);
    assert_eq!(p.diagnostics().path, sonora_engine::PathKind::Resampled, "varispeed should not need the vocoder");
    // Identical to turntable-style resampling of the file at 0.8x (the phase vocoder is not used).
    let mut rs = sonora_engine::resample::Resampler::new(1 << 18);
    rs.begin_segment(1, 48_000, 0.0, None);
    rs.push(&reference);
    rs.set_eof();
    let mut ideal = vec![0f32; OUT_RATE as usize * 2 * 2];
    // The engine's speed control is f32.
    rs.produce(0.8f32 as f64, &mut ideal, |_, _, _| {});
    let (k, c) = best_offset(&out, &ideal, 24_000, 400);
    assert!(c > 0.9999, "correlation with ideal varispeed {c}");
    for i in 24_000..(OUT_RATE as usize * 3 / 2) {
        assert!((out[i * 2] - ideal[(i - k) * 2]).abs() < 1e-6, "differs at frame {i}");
    }
    // And the pitch really follows: 0.8x of a 1 kHz tone is 800 Hz.
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_preserve_pitch(false);
    p.params.set_speed(0.8);
    load(&p, &sine_file(1000.0, 48_000, 4.0));
    let s = render_secs(&mut p, 1.5);
    let f = measure_freq(&s[24_000..]);
    assert!((f - 800.0).abs() < 0.5, "pitch {f}");
}

#[test]
fn stretcher_switches_in_and_out_seamlessly_and_realigns() {
    let file = sine_file(200.0, 48_000, 8.0);
    let reference = decode_all(&file);
    let mut p = OfflinePlayer::new(OUT_RATE);
    quiet_neutral(&p);
    load(&p, &file);
    let mut x = render_interleaved(&mut p, 1.0);
    assert_eq!(p.diagnostics().path, sonora_engine::PathKind::BitExact);
    p.params.set_semitones(3.0);
    x.extend(render_interleaved(&mut p, 1.5));
    assert_eq!(p.diagnostics().path, sonora_engine::PathKind::Stretched);
    p.params.set_semitones(0.0);
    x.extend(render_interleaved(&mut p, 2.0));
    assert_eq!(p.diagnostics().path, sonora_engine::PathKind::BitExact, "did not return to the direct path");
    // No clicks anywhere (200 Hz moves at most ~0.013 per sample at this level).
    let left: Vec<f32> = x.chunks_exact(2).map(|f| f[0]).collect();
    let max_step = left[4800..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
    assert!(max_step < 0.03, "discontinuity {max_step}");
    // A pitch shift keeps time: back on the direct path, samples line up with the file again.
    let (k0, _) = best_offset(&x, &reference, 12_000, 400);
    let end = left.len() - 4800;
    for i in end - 9600..end {
        assert_eq!(x[i * 2], reference[(i - k0) * 2], "not realigned at frame {i}");
    }
}

#[test]
fn pitch_preserving_speed_change_returns_to_bit_exact_without_a_jump() {
    let file = sine_file(200.0, 48_000, 10.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    quiet_neutral(&p);
    p.params.set_preserve_pitch(true);
    load(&p, &file);
    let mut x = render_secs(&mut p, 0.8);
    p.params.set_speed(0.85);
    x.extend(render_secs(&mut p, 1.5));
    p.params.set_speed(1.0);
    x.extend(render_secs(&mut p, 1.5));
    assert_eq!(p.diagnostics().path, sonora_engine::PathKind::BitExact);
    let max_step = x[4800..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
    assert!(max_step < 0.03, "discontinuity {max_step}");
    let pos = p.status().position;
    // 0.8 s + 1.5 s at ~0.85x + 1.5 s: the playhead tracks the slowdown.
    assert!((pos - (0.8 + 1.5 * 0.85 + 1.5)).abs() < 0.2, "playhead {pos}");
}

#[test]
fn starting_at_original_speed_has_no_vocoder_latency() {
    let file = sine_file(440.0, 48_000, 2.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    quiet_neutral(&p);
    load(&p, &file);
    let out = render_secs(&mut p, 0.2);
    let first = out.iter().position(|v| v.abs() > 1e-4).unwrap_or(usize::MAX);
    assert!(first < 480, "first sound after {first} frames");
}

#[test]
fn measured_loudness_gives_one_fixed_gain_from_the_first_note() {
    let file = sine_file(440.0, 48_000, 6.0);
    let report = sonora_engine::measure_loudness(&file).unwrap().unwrap();
    // 0.5-amplitude stereo sine: -0.691 + 10·log10(2 × 0.125) ≈ -6.71 LUFS (K-weighting ≈ 0 dB at 440 Hz).
    assert!((report.integrated + 6.71).abs() < 0.1, "{report:?}");
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_volume(1.0);
    p.params.set_normalize(true);
    p.load(LoadRequest { path: file, track: 1, start_secs: 0.0, locked: false, autoplay: true, loudness: Some(report.integrated) });
    let out = render_secs(&mut p, 4.0);
    let want = 0.5 / 2f32.sqrt() * 10f32.powf((-14.0 - report.integrated) / 20.0);
    // Same level right after the fade-in as seconds later: no gain riding.
    for (a, b) in [(0.1f32, 0.5f32), (1.0, 2.0), (3.0, 3.9)] {
        let w = &out[(a * OUT_RATE as f32) as usize..(b * OUT_RATE as f32) as usize];
        let db = 20.0 * (rms(w) / want).log10();
        assert!(db.abs() < 0.1, "{a}-{b}s off by {db:.2} dB");
    }
}

/// Render `secs` (interleaved) at any device rate, e.g. after `switch_output`.
fn render_at(p: &mut OfflinePlayer, rate: u32, secs: f32) -> Vec<f32> {
    let mut out = Vec::new();
    let mut buf = vec![0f32; (rate / 100) as usize * 2];
    while out.len() < (secs * rate as f32) as usize * 2 {
        p.render(&mut buf);
        out.extend_from_slice(&buf);
    }
    out
}

fn left(x: &[f32]) -> Vec<f32> {
    x.chunks_exact(2).map(|f| f[0]).collect()
}

fn max_step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max)
}

#[test]
fn switching_device_carries_on_from_the_exact_sample_heard() {
    use sonora_engine::PathKind;
    // 44.1 kHz file on a 48 kHz device (resampled), then a 44.1 kHz device (untouched).
    let file = noise_file(44_100, 6.0);
    let reference = decode_all(&file);
    let mut p = OfflinePlayer::new(OUT_RATE);
    quiet_neutral(&p);
    load(&p, &file);
    render_interleaved(&mut p, 1.3);
    assert_eq!(p.diagnostics().path, PathKind::Resampled);
    let heard = p.status().position;

    p.switch_output(44_100);
    let out = render_at(&mut p, 44_100, 1.0);
    assert_eq!(p.status().out_rate, 44_100);
    assert_eq!(p.status().state, PlayState::Playing);
    assert_eq!(p.diagnostics().path, PathKind::BitExact);
    // After the 12 ms fade-in every sample is the file's, starting right where the listener was.
    // The limiter's 1.5 ms look-ahead had not been heard yet on the old device: it plays now.
    let heard_to = ((heard - 0.0015) * 44_100.0).round() as usize;
    let delay = (0..400).find(|&k| out[k * 2] != 0.0).expect("silent after switching");
    let start = (heard_to - 64..heard_to + 64)
        .find(|&s| (2_000..2_200).all(|i| out[(i + delay) * 2] == reference[(s + i) * 2]))
        .expect("output after the switch is not the file's samples");
    assert!(start.abs_diff(heard_to) <= 1, "resumed at frame {start}, last heard frame {heard_to}");
    for i in 2_000..40_000 {
        assert_eq!(out[(i + delay) * 2], reference[(start + i) * 2], "differs at frame {i}");
        assert_eq!(out[(i + delay) * 2 + 1], reference[(start + i) * 2 + 1]);
    }
    let pos = p.status().position;
    assert!((pos - (heard + 1.0)).abs() < 0.006, "playhead {heard} -> {pos}");
}

#[test]
fn device_switches_keep_speed_pitch_pause_and_have_no_clicks() {
    use sonora_engine::PathKind;
    let file = sine_file(440.0, 44_100, 30.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_preserve_pitch(true);
    p.params.set_speed(0.8);
    load(&p, &file);
    render_secs(&mut p, 2.0);
    assert_eq!(p.diagnostics().path, PathKind::Stretched);

    // Slowed with preserved pitch, onto a 96 kHz device: still stretched, still 440 Hz, and
    // the playhead carries on at 0.8x from where it was (no jump in either direction).
    let before = p.status().position;
    p.switch_output(96_000);
    let mut x = left(&render_at(&mut p, 96_000, 0.01));
    let first = p.status().position;
    assert!(first >= before - 0.005 && first < before + 0.01, "playhead jumped {before} -> {first}");
    x.extend(left(&render_at(&mut p, 96_000, 0.5)));
    let mid = p.status().position;
    x.extend(left(&render_at(&mut p, 96_000, 1.5)));
    let moved = p.status().position - mid;
    assert!((moved - 1.2).abs() < 0.03, "moved {moved} in 1.5 s (want 1.2 at 0.8x)");
    assert_eq!(p.diagnostics().path, PathKind::Stretched);
    let f = measure_freq(&x[48_000..]) * 96_000.0 / OUT_RATE as f32;
    assert!((f - 440.0).abs() < 4.0, "pitch {f}");
    // 440 Hz at 0.5 amplitude moves at most ~0.015 per sample at 96 kHz.
    assert!(max_step(&x) < 0.03, "click after switching {}", max_step(&x));

    // The same device again (a driver reset / reconnect): no jump, no click.
    let before = p.status().position;
    p.switch_output(96_000);
    let x = left(&render_at(&mut p, 96_000, 1.0));
    let moved = p.status().position - before;
    assert!(moved > 0.6 && moved < 0.82, "moved {moved}");
    assert!(max_step(&x) < 0.03, "click after reconnecting {}", max_step(&x));

    // Switching while paused stays paused at the same spot, and resumes from it.
    p.pause();
    render_at(&mut p, 96_000, 0.2);
    let paused_at = p.status().position;
    p.switch_output(OUT_RATE);
    let quiet = left(&render_at(&mut p, OUT_RATE, 0.5));
    assert_eq!(p.status().state, PlayState::Paused);
    assert!(quiet.iter().all(|v| *v == 0.0), "sound while paused");
    assert!((p.status().position - paused_at).abs() < 1e-9, "paused playhead moved");
    p.params.set_speed(1.0);
    p.play();
    let x = render_secs(&mut p, 1.0);
    let moved = p.status().position - paused_at;
    assert!((moved - 1.0).abs() < 0.03, "moved {moved} after resuming");
    assert!(max_step(&x) < 0.06, "click on resume {}", max_step(&x));
    assert!((measure_freq(&x[12_000..]) - 440.0).abs() < 3.0);
}

#[test]
fn device_switch_during_a_tape_stop_lands_paused() {
    let file = sine_file(440.0, 48_000, 10.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_speed(1.2);
    load(&p, &file);
    render_secs(&mut p, 1.0);
    p.tape_stop();
    render_secs(&mut p, 0.1);
    p.switch_output(44_100);
    let x = left(&render_at(&mut p, 44_100, 0.5));
    assert_eq!(p.status().state, PlayState::Paused);
    assert!(x.iter().all(|v| *v == 0.0), "the tape stop should have landed");
    p.play();
    let x = left(&render_at(&mut p, 44_100, 1.0));
    assert!(rms(&x[22_050..]) > 0.2, "did not resume");
}


#[test]
fn starting_mid_song_on_the_stretcher_has_no_click() {
    // Loading or seeking into the middle of a waveform while slowed (pitch kept) used to hand
    // the vocoder a hard edge that came out as a click once its latency had passed.
    let file = sine_file(440.0, 44_100, 30.0);
    for start in [0.0, 1.2345, 2.0003, 7.77] {
        let mut p = OfflinePlayer::new(OUT_RATE);
        p.params.set_preserve_pitch(true);
        p.params.set_speed(0.8);
        p.load(LoadRequest { path: file.clone(), track: 1, start_secs: start, locked: false, autoplay: true, loudness: None });
        let x = render_secs(&mut p, 1.0);
        // 440 Hz at this level moves at most ~0.019 per sample at 48 kHz.
        assert!(max_step(&x) < 0.025, "start {start}: click {}", max_step(&x));
        assert!(rms(&x[24_000..]) > 0.15, "start {start}: too quiet");
    }
}

/// A–B loop: the section repeats at its exact length, with no click at the join, and carries on
/// normally once it is switched off.
#[test]
fn ab_loop_repeats_exactly_and_without_clicks() {
    let f = sine_file(440.0, 48_000, 6.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_volume(1.0);
    p.set_loop(Some((1, 1.0, 2.5)));
    p.load(LoadRequest { path: f, track: 1, start_secs: 1.0, locked: false, autoplay: true, loudness: None });
    let mut pos = vec![];
    let mut out = vec![];
    let mut buf = vec![0f32; 480 * 2];
    for _ in 0..800 {
        p.render(&mut buf);
        out.extend(buf.chunks_exact(2).map(|f| f[0]));
        pos.push(p.status().position);
    }
    assert!(p.events().iter().all(|e| !matches!(e, EngineEvent::Ended { .. })), "a loop never ends");
    assert!(pos.iter().skip(5).all(|s| (0.97..=2.53).contains(s)), "stays inside A–B: {:?}", pos.iter().cloned().fold((9.0f64, 0.0f64), |a, s| (a.0.min(s), a.1.max(s))));
    let jumps: Vec<usize> = pos.windows(2).enumerate().filter(|(_, w)| w[1] < w[0] - 1.0).map(|(i, _)| i).collect();
    assert!(jumps.len() >= 4, "{jumps:?}");
    for w in jumps.windows(2) {
        assert!((w[1] - w[0]).abs_diff(150) <= 1, "each pass is 1.5 s (150 blocks): {jumps:?}");
    }
    let step = out.iter().skip(2000).zip(out.iter().skip(2001)).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
    assert!(step < 0.05, "no click at the join: {step}");
    // Off again: the song plays on to its end.
    p.set_loop(None);
    p.seek(2.0);
    let (_, ended) = render_all(&mut p, 8.0);
    assert!(ended);
}

/// Setting a loop past the end of the song repeats from the end.
#[test]
fn ab_loop_works_up_to_the_end_of_the_file_and_at_other_speeds() {
    let f = sine_file(440.0, 44_100, 2.0);
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_preserve_pitch(false);
    p.params.set_speed(0.85);
    p.set_loop(Some((1, 1.0, 9.0)));
    p.load(LoadRequest { path: f, track: 1, start_secs: 0.0, locked: false, autoplay: true, loudness: None });
    let (x, ended) = render_all(&mut p, 10.0);
    assert!(!ended && rms(&x[x.len() - 48_000..]) > 0.05);
}

// ---------------------------------------------------------------- blending songs together

use sonora_engine::blend::{plan, Blend, Options};

/// A drum loop: a kick on every beat and a bright hit in between, `lead` seconds of silence first.
fn beat_file(name: &str, bpm: f64, rate: u32, secs: f64, lead: f64, hz: f64) -> PathBuf {
    let p = tmp(name);
    write_wav16(&p, rate, (secs * rate as f64) as usize, |i| {
        let t = i as f64 / rate as f64 - lead;
        if t < 0.0 { return (0.0, 0.0); }
        let b = 60.0 / bpm;
        let (k, h) = (t % b, (t + b / 2.0) % b);
        let n = ((i as u32).wrapping_mul(2_654_435_761) >> 16) as f64 / 32768.0 - 1.0;
        let v = (0.5 * (t * hz * std::f64::consts::TAU).sin() * (-k * 16.0).exp() + 0.25 * n * (-k * 120.0).exp() + 0.06 * n * (-h * 80.0).exp()) as f32;
        (v, v)
    });
    p
}

fn blend_load(p: &OfflinePlayer, a: &Path, b: &Path, start: f64, bl: Blend) {
    p.params.set_volume(1.0);
    p.params.set_normalize(false);
    p.load(LoadRequest { path: a.into(), track: 1, start_secs: start, locked: false, autoplay: true, loudness: None });
    p.set_next_blended(Some((2, b.into())), None, Some(bl));
}

#[test]
fn crossfade_overlaps_two_songs_without_clicks_or_gaps() {
    for (ra, rb) in [(48_000, 48_000), (44_100, 48_000), (48_000, 44_100)] {
        let (a, b) = (sine_file(300.0, ra, 12.0), sine_file(500.0, rb, 12.0));
        let mut p = OfflinePlayer::new(OUT_RATE);
        blend_load(&p, &a, &b, 0.0, Blend { out_at: 8.0, in_at: 2.0, secs: 3.0, rate: 1.0, beats: false, gain: 1.0 });
        let (mut out, mut pos, mut changed) = (vec![], vec![], vec![]);
        let mut buf = vec![0f32; 480 * 2];
        for k in 0..2000 {
            p.render(&mut buf);
            out.extend(buf.chunks_exact(2).map(|f| f[0]));
            pos.push((p.status().track, p.status().position));
            let e = p.events();
            if e.iter().any(|e| matches!(e, EngineEvent::TrackChanged { track: 2 })) { changed.push(k); }
            if e.iter().any(|e| matches!(e, EngineEvent::Ended { track: 2 })) { break; }
        }
        // 8 s + 10 s left of the second song.
        assert!((out.len() as f32 / 48_000.0 - 18.0).abs() < 0.1, "{ra}->{rb}: {} s", out.len() as f32 / 48_000.0);
        assert_eq!(changed.len(), 1);
        assert!((changed[0] as i32 - 950).abs() <= 3, "switches half-way through the overlap: {changed:?}");
        let at = |s: f64| pos[(s * 100.0) as usize];
        assert_eq!(at(9.0).0, 1);
        assert!((at(9.0).1 - 9.0).abs() < 0.05 && (at(10.5).1 - 4.5).abs() < 0.05 && (at(14.0).1 - 8.0).abs() < 0.05, "{:?} {:?} {:?}", at(9.0), at(10.5), at(14.0));
        let sec = |s: f32, e: f32| &out[(s * 48_000.0) as usize..(e * 48_000.0) as usize];
        assert!((measure_freq(sec(6.0, 7.5)) - 300.0).abs() < 1.0);
        assert!((measure_freq(sec(11.5, 14.0)) - 500.0).abs() < 1.0);
        let level = rms(sec(6.0, 7.0));
        for s in 0..30 {
            let r = rms(sec(8.0 + s as f32 * 0.1, 8.1 + s as f32 * 0.1)) / level;
            assert!((0.8..1.25).contains(&r), "level stays even: {r} at {s}");
        }
        // Loudest slope of both sines together is under 0.05 a sample.
        assert!(max_step(sec(0.1, 17.5)) < 0.06, "{ra}->{rb}: click {}", max_step(sec(0.1, 17.5)));
    }
}

#[test]
fn auto_mix_lines_up_the_beats_and_returns_to_the_songs_own_tempo() {
    let a = beat_file("mix_a.wav", 120.0, 44_100, 60.0, 0.0, 60.0);
    let b = beat_file("mix_b.wav", 125.0, 48_000, 60.0, 0.73, 90.0);
    let bl = plan(&a, &b, Options { secs: 8.0, bpm: Some((120.0, 125.0)), ..Default::default() }).unwrap().unwrap();
    assert!(bl.beats, "{bl:?}");
    assert!((bl.rate - 0.96).abs() < 0.002, "{bl:?}");
    assert!((bl.secs - 8.0).abs() < 0.05, "four bars at 120: {bl:?}");
    // Both ends on a beat.
    let off = |t: f64, bpm: f64, lead: f64| { let b = 60.0 / bpm; let x = (t - lead).rem_euclid(b); x.min(b - x) };
    assert!(off(bl.out_at, 120.0, 0.0) < 0.012, "{bl:?}");
    assert!(off(bl.in_at, 125.0, 0.73) < 0.012, "{bl:?}");
    assert!((bl.in_at - 0.73).abs() < 0.03, "skips the silence: {bl:?}");

    let mut p = OfflinePlayer::new(OUT_RATE);
    let start = bl.out_at - 4.0;
    blend_load(&p, &a, &b, start, bl);
    let out = render_secs(&mut p, 30.0);
    one_steady_beat(&out, 11.5);

    // Queued too late, with the overlap already under way: shorter, but still on the beat.
    let mut p = OfflinePlayer::new(OUT_RATE);
    p.params.set_volume(1.0);
    p.params.set_normalize(false);
    p.load(LoadRequest { path: a.clone(), track: 1, start_secs: start, locked: false, autoplay: true, loudness: None });
    std::thread::sleep(std::time::Duration::from_millis(300));
    p.set_next_blended(Some((2, b.clone())), None, Some(bl));
    one_steady_beat(&render_secs(&mut p, 30.0), 11.5);
}

/// 120 bpm for the first `until` seconds, 125 after 19 s.
fn one_steady_beat(out: &[f32], until: f64) {
    // Kicks: the loudest moment of every beat.
    let env: Vec<f32> = out.chunks(48).map(rms).collect();
    let mut hits = vec![];
    // (Two different basses together ripple at 30 Hz, so only the biggest peak near each beat counts.)
    for i in 200..env.len() - 200 {
        if env[i] > 0.09 && env[i - 200..i + 200].iter().all(|v| *v <= env[i]) { hits.push(i as f64 / 1000.0); }
    }
    let gaps = |f: f64, t: f64| -> Vec<f64> { hits.windows(2).filter(|w| w[0] >= f && w[1] <= t).map(|w| w[1] - w[0]).collect() };
    let during = gaps(0.5, until);
    assert!(during.len() > 18, "{hits:?}");
    assert!(during.iter().all(|g| (g - 0.5).abs() < 0.03), "one steady beat through the blend: {during:?}");
    let later = gaps(19.0, 29.0);
    let mean = later.iter().sum::<f64>() / later.len() as f64;
    assert!((mean - 0.48).abs() < 0.002, "back to 125 bpm: {mean}");
}

#[test]
fn plans_fall_back_to_a_plain_fade_when_tempos_are_far_apart() {
    let a = beat_file("far_a.wav", 90.0, 44_100, 40.0, 0.0, 60.0);
    let b = beat_file("far_b.wav", 120.0, 44_100, 40.0, 2.0, 60.0);
    let bl = plan(&a, &b, Options { secs: 6.0, bpm: Some((90.0, 120.0)), ..Default::default() }).unwrap().unwrap();
    assert!(!bl.beats && bl.rate == 1.0);
    assert!((bl.in_at - 2.0).abs() < 0.05, "{bl:?}");
    assert!((bl.out_at + bl.secs - 40.0).abs() < 0.8, "{bl:?}");
    // Highlights: leave and join where asked.
    let bl = plan(&a, &b, Options { secs: 4.0, bpm: None, leave_at: Some(25.0), join_at: Some(12.0) }).unwrap().unwrap();
    assert!((bl.out_at - 21.0).abs() < 1e-6 && bl.in_at == 12.0);
    let tiny = sine_file(440.0, 48_000, 1.0);
    assert!(plan(&tiny, &b, Options { secs: 6.0, ..Default::default() }).unwrap().is_none());
}

/// The decoder is already on the next song while the last seconds of this one are heard: seeking
/// must still move the song you hear, and the blend must happen again afterwards.
#[test]
fn seeking_during_a_blend_stays_in_the_song_you_hear() {
    let (a, b) = (sine_file(300.0, 48_000, 12.0), sine_file(500.0, 48_000, 12.0));
    let bl = Blend { out_at: 8.0, in_at: 0.0, secs: 3.0, rate: 1.0, beats: false, gain: 1.0 };
    for blend in [Some(bl), None] {
        let mut p = OfflinePlayer::new(OUT_RATE);
        p.params.set_volume(1.0);
        load(&p, &a);
        p.set_next_blended(Some((2, b.clone())), None, blend);
        render_secs(&mut p, 9.0);
        std::thread::sleep(std::time::Duration::from_millis(100)); // let it decode ahead
        p.seek(3.0);
        let x = render_secs(&mut p, 2.0);
        assert_eq!(p.status().track, 1, "still the first song");
        assert!((p.status().position - 5.0).abs() < 0.1);
        assert!((measure_freq(&x[48_000..]) - 300.0).abs() < 1.0);
        render_secs(&mut p, 9.0);
        assert_eq!(p.status().track, 2, "and it still runs into the next one");
        // Now in the second song: seek inside it.
        p.seek(2.0);
        let x = render_secs(&mut p, 2.0);
        assert_eq!(p.status().track, 2);
        assert!((measure_freq(&x[48_000..]) - 500.0).abs() < 1.0);
    }
}

#[test]
fn finds_the_chorus() {
    // Quiet verses, and a louder chorus (its own chords) at 20–36 s and 56–72 s.
    let p = tmp("chorus.wav");
    write_wav16(&p, 44_100, 44_100 * 90, |i| {
        let t = i as f64 / 44_100.0;
        let chorus = (20.0..36.0).contains(&t) || (56.0..72.0).contains(&t);
        let bar = (t / 2.0) as usize;
        let root = if chorus { [261.6, 392.0, 440.0, 349.2][bar % 4] } else { [146.8, 164.8, 185.0, 220.0, 155.6][bar * 7 % 5] };
        let amp = if chorus { 0.24 } else { 0.07 };
        let v = [1.0, 1.26, 1.5].iter().map(|k| (t * root * k * std::f64::consts::TAU).sin()).sum::<f64>() * amp;
        (v as f32, v as f32)
    });
    let (from, to) = sonora_engine::features::main_part(&p, 15.0, None).unwrap();
    assert!((to - from - 15.0).abs() < 1e-6);
    assert!((from - 20.0).abs() <= 1.5 || (from - 56.0).abs() <= 1.5, "{from}");
}

// ---------------------------------------------------------------- mixing parts of songs

use sonora_engine::mixdown::{length, render as mix_render, Part};

fn part(path: PathBuf, from: f64, to: f64, at: f64) -> Part {
    Part { path, from, to, speed: 1.0, keep_pitch: false, loudness: None, gain_db: 0.0, at, fade_in: 0.0, fade_out: 0.0 }
}
fn mixed(parts: &[Part]) -> Vec<f32> {
    let mut v = vec![];
    mix_render::<sonora_engine::EngineError>(parts, OUT_RATE, |b, _| { v.extend(b.chunks_exact(2).map(|f| f[0])); Ok(()) }).unwrap();
    v
}

#[test]
fn a_mix_puts_every_part_exactly_where_it_belongs() {
    // One click at second 5 of a silent file: wherever the part goes, the click goes.
    let click = tmp("click.wav");
    write_wav16(&click, 48_000, 48_000 * 10, |i| if (240_000..240_010).contains(&i) { (0.8, 0.8) } else { (0.0, 0.0) });
    for (speed, keep) in [(1.0f32, false), (0.8, false), (1.25, false), (0.8, true), (1.25, true)] {
        let mut p = part(click.clone(), 4.0, 8.0, 1.5);
        p.speed = speed;
        p.keep_pitch = keep;
        let v = mixed(&[p.clone()]);
        assert!((v.len() as f64 / 48_000.0 - length(&[p])).abs() < 1e-3);
        let at = v.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0 as f64 / 48_000.0;
        let want = 1.5 + 1.0 / speed as f64;
        assert!((at - want).abs() < if keep { 0.015 } else { 0.001 }, "speed {speed} keep {keep}: {at} not {want}");
    }
}

#[test]
fn mixes_overlap_layer_and_never_clip() {
    let (a, b) = (sine_file(300.0, 44_100, 12.0), sine_file(500.0, 48_000, 12.0));
    let mut one = part(a.clone(), 2.0, 8.0, 0.0);
    let mut two = part(b.clone(), 1.0, 7.0, 4.0);
    one.fade_out = 2.0;
    two.fade_in = 2.0;
    let v = mixed(&[one, two]);
    assert!((v.len() as f32 / 48_000.0 - 10.0).abs() < 0.01);
    assert!((measure_freq(&v[24_000..160_000]) - 300.0).abs() < 1.0);
    assert!((measure_freq(&v[320_000..440_000]) - 500.0).abs() < 1.0);
    assert!(max_step(&v) < 0.07, "{}", max_step(&v));
    let mut loud: Vec<Part> = [a.clone(), b, a].into_iter().map(|p| part(p, 0.0, 3.0, 0.0)).collect();
    for p in &mut loud { p.gain_db = 6.0; }
    let v = mixed(&loud);
    assert!(v.iter().all(|x| x.abs() <= 0.9), "limited to -1 dB");
    assert!(mix_render::<sonora_engine::EngineError>(&[part(tmp("nothing.wav"), 0.0, 2.0, 0.0)], OUT_RATE, |_, _| Ok(())).is_err());
}
