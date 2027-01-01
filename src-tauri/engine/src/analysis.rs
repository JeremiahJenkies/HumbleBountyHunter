//! Real-time analysis for the visualiser: FFT spectrum, waveform, band energies and beats.
//! Runs on its own low-priority thread and only while someone is watching.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use rustfft::{num_complex::Complex32, FftPlanner};

use crate::Shared;

const RING: usize = 4096;
pub const FFT_SIZE: usize = 2048;
pub const BANDS: usize = 64;
pub const WAVE_POINTS: usize = 128;

/// Lock-light ring of mono samples written by the audio thread.
pub struct VizRing {
    inner: Mutex<(Vec<f32>, usize)>,
}

impl Default for VizRing {
    fn default() -> Self {
        Self { inner: Mutex::new((vec![0.0; RING], 0)) }
    }
}

impl VizRing {
    /// Called from the audio thread. Skips the write rather than ever waiting.
    pub fn push(&self, s: &[f32]) {
        if let Some(mut g) = self.inner.try_lock() {
            let (buf, idx) = &mut *g;
            for &v in s {
                buf[*idx] = v;
                *idx = (*idx + 1) % RING;
            }
        }
    }

    fn snapshot(&self, out: &mut [f32]) {
        let g = self.inner.lock();
        let (buf, idx) = &*g;
        let n = out.len();
        for (i, o) in out.iter_mut().enumerate() {
            *o = buf[(idx + RING - n + i) % RING];
        }
    }
}

/// One frame of visualiser data. Values are normalised to 0..1.
#[derive(Clone, Debug, Default)]
pub struct VizFrame {
    pub bands: Vec<f32>,
    pub wave: Vec<f32>,
    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
    pub level: f32,
    pub beat: bool,
}

pub(crate) fn spawn(
    ring: Arc<VizRing>,
    shared: Arc<Shared>,
    enabled: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    fps: Arc<std::sync::atomic::AtomicU32>,
    on_frame: Box<dyn Fn(VizFrame) + Send + Sync>,
) -> thread::JoinHandle<()> {
    thread::Builder::new()
        .name("sonora-analysis".into())
        .spawn(move || {
            // Tables and buffers exist only while someone is watching.
            let mut live: Option<(Analyzer, Vec<f32>)> = None;
            while running.load(Relaxed) {
                let playing = shared.state.load(Relaxed) == crate::PlayState::Playing as u8;
                if !enabled.load(Relaxed) || !playing {
                    live = None;
                    thread::sleep(Duration::from_millis(250));
                    continue;
                }
                let t0 = Instant::now();
                let (a, samples) = live.get_or_insert_with(|| (Analyzer::new(), vec![0f32; FFT_SIZE]));
                ring.snapshot(samples);
                let rate = shared.out_rate.load(Relaxed).max(8000) as f32;
                on_frame(a.analyse(samples, rate));
                let frame = Duration::from_secs_f32(1.0 / fps.load(Relaxed).clamp(10, 120) as f32);
                if let Some(rest) = frame.checked_sub(t0.elapsed()) {
                    thread::sleep(rest);
                }
            }
        })
        .expect("spawn analysis thread")
}

pub struct Analyzer {
    fft: Arc<dyn rustfft::Fft<f32>>,
    window: Vec<f32>,
    buf: Vec<Complex32>,
    smooth: Vec<f32>,
    bass_hist: Vec<f32>,
    hist_i: usize,
    last_beat: Instant,
}

impl Default for Analyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl Analyzer {
    pub fn new() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(FFT_SIZE);
        let window = (0..FFT_SIZE)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / FFT_SIZE as f32).cos())
            .collect();
        Self {
            fft,
            window,
            buf: vec![Complex32::default(); FFT_SIZE],
            smooth: vec![0.0; BANDS],
            bass_hist: vec![0.0; 43],
            hist_i: 0,
            last_beat: Instant::now(),
        }
    }

    pub fn analyse(&mut self, samples: &[f32], rate: f32) -> VizFrame {
        for (i, c) in self.buf.iter_mut().enumerate() {
            *c = Complex32::new(samples[i] * self.window[i], 0.0);
        }
        self.fft.process(&mut self.buf);
        let bin_hz = rate / FFT_SIZE as f32;
        let mag = |b: usize| self.buf[b].norm() / (FFT_SIZE as f32 * 0.25);

        // Log-spaced bands 30 Hz .. 16 kHz, in dB mapped to 0..1.
        let (lo, hi) = (30f32, 16_000f32.min(rate * 0.48));
        let mut bands = vec![0f32; BANDS];
        for (i, out) in bands.iter_mut().enumerate() {
            let f0 = lo * (hi / lo).powf(i as f32 / BANDS as f32);
            let f1 = lo * (hi / lo).powf((i + 1) as f32 / BANDS as f32);
            let b0 = ((f0 / bin_hz) as usize).max(1);
            let b1 = ((f1 / bin_hz) as usize).max(b0 + 1).min(FFT_SIZE / 2);
            let peak = (b0..b1).map(mag).fold(0.0, f32::max);
            let db = 20.0 * peak.max(1e-6).log10();
            let v = ((db + 66.0) / 60.0).clamp(0.0, 1.0);
            // Fast attack, gentle release.
            let s = &mut self.smooth[i];
            *s = if v > *s { v } else { *s * 0.82 + v * 0.18 };
            *out = *s;
        }

        let energy = |f0: f32, f1: f32| {
            let b0 = ((f0 / bin_hz) as usize).max(1);
            let b1 = ((f1 / bin_hz) as usize).max(b0 + 1).min(FFT_SIZE / 2);
            let e: f32 = (b0..b1).map(|b| mag(b).powi(2)).sum::<f32>() / (b1 - b0) as f32;
            e.sqrt()
        };
        let to01 = |v: f32| ((20.0 * v.max(1e-6).log10() + 60.0) / 54.0).clamp(0.0, 1.0);
        let bass_raw = energy(20.0, 250.0);
        let bass = to01(bass_raw);
        let mid = to01(energy(250.0, 4000.0));
        let treble = to01(energy(4000.0, 16_000.0));

        // Beat: bass energy jumps well above its ~1 s average.
        let avg = self.bass_hist.iter().sum::<f32>() / self.bass_hist.len() as f32;
        self.bass_hist[self.hist_i] = bass_raw;
        self.hist_i = (self.hist_i + 1) % self.bass_hist.len();
        let beat = bass_raw > avg * 1.45 && bass > 0.35 && self.last_beat.elapsed().as_millis() > 220;
        if beat {
            self.last_beat = Instant::now();
        }

        // Waveform: min/max envelope reduced to peak per point, signed by the max.
        let step = samples.len() / WAVE_POINTS;
        let wave = (0..WAVE_POINTS)
            .map(|i| {
                let seg = &samples[i * step..(i + 1) * step];
                let (mn, mx) = seg.iter().fold((0f32, 0f32), |(a, b), &v| (a.min(v), b.max(v)));
                (if mx.abs() > mn.abs() { mx } else { mn }).clamp(-1.0, 1.0)
            })
            .collect();
        let level = (samples.iter().map(|v| v * v).sum::<f32>() / samples.len() as f32).sqrt();

        VizFrame { bands, wave, bass, mid, treble, level: (level * 2.5).min(1.0), beat }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_lands_in_right_band() {
        let rate = 48_000.0;
        let s: Vec<f32> = (0..FFT_SIZE)
            .map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / rate).sin() * 0.5)
            .collect();
        let mut a = Analyzer::new();
        let f = a.analyse(&s, rate);
        let max_i = f.bands.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        let f0 = 30f32 * (16_000f32 / 30.0).powf(max_i as f32 / BANDS as f32);
        let f1 = 30f32 * (16_000f32 / 30.0).powf((max_i + 1) as f32 / BANDS as f32);
        assert!(f0 <= 1050.0 && f1 >= 950.0, "peak band {f0}-{f1}");
        assert!(f.mid > f.bass && f.mid > f.treble);
    }
}
