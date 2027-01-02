//! What a song sounds like: tempo, key, energy, brightness and how high its treble really goes.
//! Measured once per file in the background; recommendations compare songs by these numbers.
//! One streaming pass, so memory use doesn't depend on the song's length.

use std::path::Path;
use std::sync::Arc;

use rustfft::{num_complex::Complex32, Fft, FftPlanner};

use crate::source::{Read, Source};
use crate::EngineError;

const ONSET_FFT: usize = 2048;
const TONE_FFT: usize = 8192;
/// Onset frames per second.
const FPS: f32 = 86.0;
/// Every n-th onset frame also gets the long transform (key and treble limit).
const TONE_EVERY: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Features {
    pub duration: f64,
    /// Beats per minute, 60–200. `None` when there is no steady pulse.
    pub bpm: Option<f32>,
    /// 0–11 = C–B major, 12–23 = C–B minor. `None` when no key stands out.
    pub key: Option<u8>,
    /// 0 (calm) to 1 (intense).
    pub energy: f32,
    /// 0 (dark) to 1 (bright).
    pub brightness: f32,
    /// Highest frequency with real content, in Hz. Low-bitrate files stop around 16 kHz
    /// whatever their format claims.
    pub cutoff_hz: f32,
}

struct Spectrum {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    buf: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl Spectrum {
    fn new(n: usize) -> Self {
        let fft = FftPlanner::new().plan_fft_forward(n);
        let scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
        let window = (0..n).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos()).collect();
        Self { fft, window, buf: vec![Complex32::default(); n], scratch }
    }

    /// Magnitudes, 1.0 = a full-scale sine.
    fn run(&mut self, x: &[f32], out: &mut [f32]) {
        for ((b, v), w) in self.buf.iter_mut().zip(x).zip(&self.window) {
            *b = Complex32::new(v * w, 0.0);
        }
        self.fft.process_with_scratch(&mut self.buf, &mut self.scratch);
        let k = 4.0 / x.len() as f32;
        for (o, b) in out.iter_mut().zip(&self.buf) {
            *o = b.norm() * k;
        }
    }
}

/// Measure a file. `None` when it is silent or too short to say anything.
pub fn analyse(path: &Path) -> Result<Option<Features>, EngineError> {
    let mut src = Source::open(path)?;
    let rate = src.rate as f32;
    let hop = (rate / FPS).round() as usize;
    let fps = rate / hop as f32;
    let (mut onset, mut tone) = (Spectrum::new(ONSET_FFT), Spectrum::new(TONE_FFT));
    let (mut mag, mut prev) = (vec![0f32; ONSET_FFT / 2], vec![0f32; ONSET_FFT / 2]);
    let mut tmag = vec![0f32; TONE_FFT / 2];
    let mut avg = vec![0f64; TONE_FFT / 2];
    let (mut tones, mut flux) = (0u32, Vec::<f32>::new());
    let (mut chroma, mut power, mut centroid, mut loud_frames) = ([0f64; 12], 0f64, 0f64, 0u32);
    let (mut mono, mut buf): (Vec<f32>, Vec<f32>) = (Vec::with_capacity(TONE_FFT * 4), Vec::new());
    let (mut frames, mut total) = (0usize, 0u64);
    let hi = ((8_000.0 / rate * ONSET_FFT as f32) as usize).min(ONSET_FFT / 2);

    loop {
        buf.clear();
        let more = matches!(src.read(&mut buf)?, Read::Data);
        total += buf.len() as u64 / 2;
        mono.extend(buf.chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5));
        let mut at = 0;
        while mono.len() - at >= TONE_FFT {
            let x = &mono[at..at + ONSET_FFT];
            onset.run(x, &mut mag);
            let (mut rise, mut num, mut den) = (0f32, 0f32, 1e-9f32);
            for b in 1..hi {
                let l = (1.0 + 1000.0 * mag[b]).ln();
                rise += (l - prev[b]).max(0.0);
                prev[b] = l;
                num += b as f32 * mag[b];
                den += mag[b];
            }
            flux.push(rise / hi as f32);
            let p = x.iter().map(|v| v * v).sum::<f32>() / ONSET_FFT as f32;
            if p > 1e-7 {
                power += p as f64;
                centroid += (num / den * rate / ONSET_FFT as f32) as f64;
                loud_frames += 1;
                if frames % TONE_EVERY == 0 {
                    tone.run(&mono[at..at + TONE_FFT], &mut tmag);
                    tones += 1;
                    for (a, m) in avg.iter_mut().zip(&tmag) {
                        *a += (m * m) as f64;
                    }
                    let (b0, b1) = ((110.0 / rate * TONE_FFT as f32) as usize, (1760.0 / rate * TONE_FFT as f32) as usize);
                    let mut c = [0f64; 12];
                    for (b, &m) in tmag.iter().enumerate().take(b1).skip(b0.max(2)) {
                        // Peaks only, so broadband drums don't blur the harmony.
                        if m > tmag[b - 1] && m >= tmag[b + 1] {
                            let midi = 69.0 + 12.0 * (b as f32 * rate / TONE_FFT as f32 / 440.0).log2();
                            c[(midi.round() as i32).rem_euclid(12) as usize] += m as f64;
                        }
                    }
                    let sum: f64 = c.iter().sum();
                    if sum > 0.0 {
                        for (a, v) in chroma.iter_mut().zip(c) {
                            *a += v / sum;
                        }
                    }
                }
            }
            frames += 1;
            at += hop;
        }
        mono.drain(..at);
        if !more {
            break;
        }
    }
    let duration = total as f64 / rate as f64;
    if loud_frames < 40 || tones == 0 {
        return Ok(None);
    }

    let n = loud_frames as f64;
    let rms_db = 10.0 * (power / n).log10() as f32;
    let brightness = (((centroid / n) as f32 - 600.0) / 3000.0).clamp(0.0, 1.0);
    let busy = (flux.iter().sum::<f32>() / flux.len() as f32 / 0.22).clamp(0.0, 1.0);
    let energy = (0.5 * ((rms_db + 30.0) / 22.0).clamp(0.0, 1.0) + 0.35 * busy + 0.15 * brightness).clamp(0.0, 1.0);
    Ok(Some(Features { duration, bpm: tempo(&flux, fps), key: key_of(&chroma), energy, brightness, cutoff_hz: cutoff(&avg, tones, rate) }))
}

/// How a stretch of a song moves: hits and level, about 86 times a second.
pub(crate) struct Envelope {
    pub start: f64,
    pub fps: f64,
    pub flux: Vec<f32>,
    /// Level in dB of every frame.
    pub level: Vec<f32>,
    pub end: f64,
}

impl Envelope {
    const SOUND_DB: f32 = -54.0;
    pub fn first_sound(&self) -> Option<f64> {
        self.level.iter().position(|l| *l > Self::SOUND_DB).map(|i| (self.start + i as f64 / self.fps).max(self.start))
    }
    pub fn last_sound(&self) -> Option<f64> {
        self.level.iter().rposition(|l| *l > Self::SOUND_DB).map(|i| (self.start + (i as f64 + 2.0) / self.fps).min(self.end))
    }
}

/// Measure `from..to` seconds of a file.
pub(crate) fn envelope(path: &Path, from: f64, to: f64) -> Result<Envelope, EngineError> {
    let mut src = Source::open(path)?;
    let rate = src.rate as f64;
    let first = (from.max(0.0) * rate) as u64;
    if first > 0 {
        src.seek(first)?;
    }
    let hop = (rate / FPS as f64).round() as usize;
    let want = ((to - from).max(0.0) * rate) as usize;
    let mut sp = Spectrum::new(ONSET_FFT);
    let (mut mag, mut prev) = (vec![0f32; ONSET_FFT / 2], vec![0f32; ONSET_FFT / 2]);
    let hi = ((8_000.0 / rate * ONSET_FFT as f64) as usize).min(ONSET_FFT / 2);
    let (mut flux, mut level) = (vec![], vec![]);
    // Half a window of silence first, so frame i is centred on i hops.
    let mut mono = vec![0f32; ONSET_FFT / 2];
    let (mut buf, mut got, mut more) = (Vec::new(), 0usize, true);
    while more {
        buf.clear();
        more = matches!(src.read(&mut buf)?, Read::Data) && got < want;
        let n = (buf.len() / 2).min(want.saturating_sub(got));
        got += n;
        mono.extend(buf[..n * 2].chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5));
        if !more {
            mono.resize(mono.len() + ONSET_FFT / 2, 0.0);
        }
        let mut at = 0;
        while mono.len() - at >= ONSET_FFT {
            let x = &mono[at..at + ONSET_FFT];
            sp.run(x, &mut mag);
            let mut rise = 0f32;
            for b in 1..hi {
                let l = (1.0 + 1000.0 * mag[b]).ln();
                rise += (l - prev[b]).max(0.0);
                prev[b] = l;
            }
            // The very first frame "rises" from nothing: that isn't a hit.
            flux.push(if flux.is_empty() { 0.0 } else { rise / hi as f32 });
            let m = &x[ONSET_FFT / 2 - hop / 2..ONSET_FFT / 2 + hop / 2];
            level.push(10.0 * (m.iter().map(|v| v * v).sum::<f32>() / m.len() as f32 + 1e-12).log10());
            at += hop;
        }
        mono.drain(..at);
    }
    let start = first as f64 / rate;
    Ok(Envelope { start, fps: rate / hop as f64, flux, level, end: start + got as f64 / rate })
}

/// The part of a song people remember: loud, full, and coming back more than once. Returns
/// `want` seconds (less for short songs), starting on a beat when the song has one.
pub fn main_part(path: &Path, want: f64, bpm: Option<f64>) -> Result<(f64, f64), EngineError> {
    let mut src = Source::open(path)?;
    let rate = src.rate as f64;
    let hop = (rate * 0.5) as usize;
    let mut sp = Spectrum::new(TONE_FFT);
    let mut mag = vec![0f32; TONE_FFT / 2];
    let (b0, b1) = ((110.0 / rate * TONE_FFT as f64) as usize, (1760.0 / rate * TONE_FFT as f64) as usize);
    let (mut chroma, mut level) = (Vec::<[f32; 12]>::new(), Vec::<f32>::new());
    let (mut mono, mut buf, mut total) = (Vec::<f32>::new(), Vec::new(), 0u64);
    loop {
        buf.clear();
        let more = matches!(src.read(&mut buf)?, Read::Data);
        total += buf.len() as u64 / 2;
        mono.extend(buf.chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5));
        let mut at = 0;
        while mono.len() - at >= hop.max(TONE_FFT) {
            sp.run(&mono[at..at + TONE_FFT], &mut mag);
            let mut c = [0f32; 12];
            for b in b0.max(2)..b1 {
                if mag[b] > mag[b - 1] && mag[b] >= mag[b + 1] {
                    let midi = 69.0 + 12.0 * (b as f64 * rate / TONE_FFT as f64 / 440.0).log2();
                    c[(midi.round() as i32).rem_euclid(12) as usize] += mag[b];
                }
            }
            chroma.push(c);
            let x = &mono[at..at + hop];
            level.push((10.0 * (x.iter().map(|v| v * v).sum::<f32>() / hop as f32 + 1e-9).log10()).max(-60.0));
            at += hop;
        }
        mono.drain(..at);
        if !more {
            break;
        }
    }
    let dur = total as f64 / rate;
    let step = hop as f64 / rate;
    let (n, w) = (chroma.len(), (want / step).round().max(2.0) as usize);
    if dur <= want * 1.25 || n <= w + 4 {
        return Ok((0.0, dur));
    }
    // What makes each moment different from the song's average harmony.
    let unit = |c: &[f32; 12]| {
        let l = c.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
        c.map(|v| v / l)
    };
    let mut ch: Vec<[f32; 12]> = chroma.iter().map(unit).collect();
    let mean: [f32; 12] = std::array::from_fn(|i| ch.iter().map(|c| c[i]).sum::<f32>() / n as f32);
    ch = ch.iter().map(|c| unit(&std::array::from_fn(|i| c[i] - mean[i]))).collect();
    let starts = n - w;
    // How well each stretch matches another one, by sliding the song along itself.
    let mut again = vec![0f32; starts + 1];
    for lag in (w * 3 / 4).max(1)..n {
        let sim: Vec<f32> = (0..n - lag).map(|i| ch[i].iter().zip(&ch[i + lag]).map(|(a, b)| a * b).sum()).collect();
        let k = w.min(sim.len());
        if k < w / 2 {
            break;
        }
        let mut sum: f32 = sim[..k].iter().sum();
        for i in 0..=sim.len() - k {
            if i > 0 {
                sum += sim[i + k - 1] - sim[i - 1];
            }
            let v = sum / k as f32;
            for s in [i, i + lag] {
                if s <= starts && v > again[s] {
                    again[s] = v;
                }
            }
        }
    }
    let avg = |a: usize, b: usize| level[a..b.min(n)].iter().sum::<f32>() / (b.min(n) - a).max(1) as f32;
    let (top, low) = (level.iter().cloned().fold(f32::MIN, f32::max), avg(0, n));
    let span = (top - low).max(1.5);
    let score = |s: usize| {
        let loud = (avg(s, s + w) - low) / span;
        // A chorus arrives: the music gets bigger right where it starts.
        let lift = if s >= 6 { ((avg(s, s + 6) - avg(s - 6, s)) / span).clamp(-1.0, 1.0) } else { 0.0 };
        let (from, edge) = (s as f64 / n as f64, (s + w) as f64 / n as f64);
        let odd = if from < 0.08 { 0.35 } else { 0.0 } + if edge > 0.96 { 0.25 } else { 0.0 };
        loud + 0.9 * lift + 0.7 * again[s] - odd
    };
    let best = (0..=starts).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(0);
    let mut from = best as f64 * step;
    if let Some(bpm) = bpm {
        from = on_beat(path, from, bpm)?;
    }
    Ok((from, (from + want).min(dur)))
}

/// The beat nearest to `t` (or `t` itself when none stands out).
pub fn on_beat(path: &Path, t: f64, bpm: f64) -> Result<f64, EngineError> {
    let e = envelope(path, (t - 8.0).max(0.0), t + 12.0)?;
    Ok(crate::blend::grid(&e, bpm).map_or(t, |(b, p)| b + ((t - b) / p).round() * p).max(0.0))
}

/// Tempo from the onset curve: autocorrelation, favouring moderate tempos and lags whose
/// multiples also line up with beats.
fn tempo(flux: &[f32], fps: f32) -> Option<f32> {
    if flux.len() < (fps * 6.0) as usize {
        return None;
    }
    // Remove the slow trend, so only the hits count.
    let w = (fps * 0.4) as usize;
    let mut sum: f32 = flux[..w.min(flux.len())].iter().sum();
    let x: Vec<f32> = (0..flux.len())
        .map(|i| {
            if i + w < flux.len() {
                sum += flux[i + w];
            }
            if i > w {
                sum -= flux[i - w - 1];
            }
            let n = (i + w).min(flux.len() - 1) - i.saturating_sub(w) + 1;
            (flux[i] - sum / n as f32).max(0.0)
        })
        .collect();
    // A little blur, so beats that fall between two frames still line up.
    let x: Vec<f32> = (0..x.len()).map(|i| x[i] + 0.6 * (x[i.saturating_sub(1)] + x[(i + 1).min(x.len() - 1)]) + 0.2 * (x[i.saturating_sub(2)] + x[(i + 2).min(x.len() - 1)])).collect();
    let zero: f32 = x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32;
    if zero <= 1e-9 {
        return None;
    }
    let mean = x.iter().sum::<f32>() / x.len() as f32;
    let (lo, hi) = ((fps * 60.0 / 200.0).floor() as usize, (fps * 60.0 / 60.0).ceil() as usize);
    let top = (hi * 4 + 2).min(x.len() / 2);
    let ac: Vec<f32> = (0..=top).map(|l| x.iter().zip(&x[l..]).map(|(a, b)| (a - mean) * (b - mean)).sum::<f32>() / (x.len() - l) as f32 / zero).collect();
    let near = |l: f32| {
        let c = l.round() as usize;
        (c.saturating_sub(1)..=c + 1).filter_map(|i| ac.get(i)).fold(0f32, |a, b| a.max(*b))
    };
    let score = |l: usize| {
        let bpm = 60.0 * fps / l as f32;
        let prior = (-0.5 * ((bpm / 118.0).log2() / 0.75).powi(2)).exp();
        (ac[l].max(0.0) + 0.5 * near(l as f32 * 2.0) + 0.33 * near(l as f32 * 3.0) + 0.25 * near(l as f32 * 4.0)) * prior
    };
    let mut best = (lo..=hi.min(top)).max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
    // Off-beat hats make one and a half beats look like a beat: the real one correlates better.
    let two_thirds = (best as f32 / 1.5).round() as usize;
    if let Some(l) = (two_thirds.saturating_sub(1)..=two_thirds + 1).filter(|l| *l >= lo).max_by(|a, b| ac[*a].total_cmp(&ac[*b])) {
        if ac[l] > ac[best] * 1.15 {
            best = l;
        }
    }
    if ac[best] < 0.06 {
        return None;
    }
    // Refine on the fourth multiple, where a small error in the lag shows best.
    let mut lag = best as f32;
    for m in [2.0, 4.0] {
        let c = (lag * m).round() as usize;
        if let Some(i) = (c.saturating_sub(3)..=c + 3).filter(|i| *i > 0 && i + 1 < ac.len()).max_by(|a, b| ac[*a].total_cmp(&ac[*b])) {
            let (a, b, c) = (ac[i - 1], ac[i], ac[i + 1]);
            let d = a - 2.0 * b + c;
            let off = if d.abs() > 1e-9 { (0.5 * (a - c) / d).clamp(-0.5, 0.5) } else { 0.0 };
            lag = (i as f32 + off) / m;
        }
    }
    Some((60.0 * fps / lag * 10.0).round() / 10.0)
}

/// Krumhansl–Kessler key profiles.
fn key_of(chroma: &[f64; 12]) -> Option<u8> {
    const MAJOR: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
    const MINOR: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
    let corr = |p: &[f64; 12], root: usize| {
        let (mc, mp) = (chroma.iter().sum::<f64>() / 12.0, p.iter().sum::<f64>() / 12.0);
        let (mut a, mut b, mut c) = (0.0, 1e-12, 1e-12);
        for i in 0..12 {
            let (x, y) = (chroma[(i + root) % 12] - mc, p[i] - mp);
            a += x * y;
            b += x * x;
            c += y * y;
        }
        a / (b * c as f64).sqrt()
    };
    let (k, r) = (0..24).map(|k| (k, corr(if k < 12 { &MAJOR } else { &MINOR }, k % 12))).max_by(|a, b| a.1.total_cmp(&b.1))?;
    (r > 0.5).then_some(k as u8)
}

/// Where the treble ends: the highest band that stands clearly above digital silence.
fn cutoff(avg: &[f64], n: u32, rate: f32) -> f32 {
    let hz = rate / TONE_FFT as f32;
    let band = (250.0 / hz) as usize;
    let level = |b: usize| 10.0 * (avg[b..(b + band).min(avg.len())].iter().sum::<f64>() / band as f64 / n as f64 + 1e-16).log10();
    let mut b = avg.len().saturating_sub(band);
    while b > band && level(b) < -100.0 {
        b -= band / 2;
    }
    ((b + band) as f32 * hz).min(rate / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn wav(name: &str, rate: u32, secs: f32, f: impl Fn(f64, usize) -> f32) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("hbh-features-{}-{name}.wav", std::process::id()));
        let n = (rate as f32 * secs) as usize;
        let mut b = b"RIFF".to_vec();
        b.extend((36 + n as u32 * 2).to_le_bytes());
        b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        b.extend(rate.to_le_bytes());
        b.extend((rate * 2).to_le_bytes());
        b.extend(b"\x02\0\x10\0data");
        b.extend((n as u32 * 2).to_le_bytes());
        for i in 0..n {
            b.extend(((f(i as f64 / rate as f64, i).clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
        std::fs::File::create(&p).unwrap().write_all(&b).unwrap();
        p
    }
    fn noise(i: usize) -> f32 {
        let mut x = (i as u32).wrapping_mul(2_654_435_761) ^ 0x9E37_79B9;
        x ^= x >> 15;
        x = x.wrapping_mul(0x85EB_CA6B);
        x ^= x >> 13;
        x as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
    fn tone(t: f64, hz: f32) -> f32 {
        (2.0 * std::f64::consts::PI * hz as f64 * t as f64).sin() as f32
    }

    #[test]
    fn finds_the_tempo_of_a_beat() {
        for bpm in [82.0f32, 92.0, 100.0, 120.0, 128.0, 145.0] {
            let p = wav(&format!("beat{bpm}"), 44_100, 20.0, |t, i| {
                let beat = 60.0 / bpm as f64;
                let (k, h) = ((t % beat) as f32, ((t + beat / 2.0) % beat) as f32);
                0.8 * tone(t, 55.0) * (-k * 18.0).exp() + 0.25 * noise(i) * (-h * 60.0).exp() + 0.3 * noise(i) * (-k * 90.0).exp()
            });
            let f = analyse(&p).unwrap().unwrap();
            let got = f.bpm.expect("a clear beat");
            assert!((got - bpm).abs() < 1.5, "{bpm} bpm measured as {got}");
            assert!((f.duration - 20.0).abs() < 0.01);
            let _ = std::fs::remove_file(p);
        }
    }

    #[test]
    fn hears_major_and_minor_keys_and_energy() {
        let chords = |roots: [f32; 4], minor: [bool; 4]| {
            move |t: f64, _| {
                let c = (t / 2.0) as usize % 4;
                let r = roots[c];
                let third = if minor[c] { 1.1892 } else { 1.2599 };
                0.2 * (tone(t, r) + tone(t, r * third) + tone(t, r * 1.4983) + 0.5 * tone(t, r * 2.0))
            }
        };
        // C F G C, then Am Dm Em Am.
        let a = wav("cmaj", 44_100, 16.0, chords([261.63, 349.23, 392.0, 261.63], [false; 4]));
        let b = wav("amin", 44_100, 16.0, chords([220.0, 293.66, 329.63, 220.0], [true; 4]));
        assert_eq!(analyse(&a).unwrap().unwrap().key, Some(0), "C major");
        let calm = analyse(&b).unwrap().unwrap();
        assert_eq!(calm.key, Some(12 + 9), "A minor");
        let loud = wav("loud", 44_100, 10.0, |t, i| 0.7 * noise(i) * (0.4 + 0.6 * (-(t % 0.4) as f32 * 8.0).exp()) + 0.3 * tone(t, 60.0));
        assert!(analyse(&loud).unwrap().unwrap().energy > calm.energy + 0.2);
        let silent = wav("silent", 44_100, 5.0, |_, _| 0.0);
        assert!(analyse(&silent).unwrap().is_none());
        for p in [a, b, loud, silent] {
            let _ = std::fs::remove_file(p);
        }
    }

    #[test]
    fn sees_where_the_treble_ends() {
        let full = wav("full", 44_100, 6.0, |_, i| 0.4 * noise(i));
        // Tones up to 12 kHz only, like a file squeezed at a low bitrate.
        let low = wav("low", 44_100, 6.0, |t, _| (1..=24).map(|k| tone(t, 500.0 * k as f32)).sum::<f32>() * 0.03);
        assert!(analyse(&full).unwrap().unwrap().cutoff_hz > 21_000.0);
        let c = analyse(&low).unwrap().unwrap().cutoff_hz;
        assert!((11_500.0..13_500.0).contains(&c), "{c}");
        let _ = (std::fs::remove_file(full), std::fs::remove_file(low));
    }
}
