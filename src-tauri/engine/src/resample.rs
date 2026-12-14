//! High-quality streaming sample-rate conversion and varispeed.
//!
//! Band-limited (windowed-sinc) interpolation with a 192-tap Kaiser kernel (β = 10, ≈ −100 dB
//! stop band, pass band flat to ≈ 20 kHz at 44.1 kHz). The kernel is designed once, independent of
//! the sample rates: down-sampling stretches it (lower cut-off, more taps) so nothing aliases.
//!
//! The ratio (source frames per output frame) may change every block, which gives true
//! "varispeed": slowing a song down by resampling it, exactly like a turntable or tape deck,
//! with no phase-vocoder artefacts. At a ratio of exactly 1 the converter copies samples
//! untouched (bit-exact), easing onto the integer grid with a short crossfade if needed.
//!
//! Real-time safe: all memory is allocated up front; `push`/`produce` never allocate.

use std::f64::consts::PI;

/// Kernel half-length in input samples at unity scale.
pub const HALF: usize = 96;
/// Table resolution per input sample (linearly interpolated between entries).
const PHASES: usize = 512;
/// Cut-off in cycles per input sample at unity scale (≈ 21 kHz at 44.1 kHz).
const FC: f64 = 0.4768;
const BETA: f64 = 10.0;
/// Down-sampling stretches the kernel by up to this factor (ratio 4) to bound the cost.
const MAX_STRETCH: f64 = 4.0;
/// Widest kernel half-length in input samples.
pub const MAX_HALF: usize = HALF * MAX_STRETCH as usize;
/// Crossfade used when settling onto the integer grid for bit-exact playback.
const SNAP_FRAMES: u32 = 480;

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    let y = x * x / 4.0;
    for k in 1..64 {
        term *= y / (k * k) as f64;
        sum += term;
        if term < 1e-14 * sum {
            break;
        }
    }
    sum
}

/// Taps in the unity-scale (up-sampling / near-unity) kernel.
const TAPS: usize = HALF * 2;

fn kernel_value(x: f64, i0b: f64) -> f64 {
    let r = x / HALF as f64;
    if r >= 1.0 {
        return 0.0;
    }
    let w = bessel_i0(BETA * (1.0 - r * r).sqrt()) / i0b;
    let s = if x == 0.0 { 1.0 } else { (2.0 * PI * FC * x).sin() / (2.0 * PI * FC * x) };
    2.0 * FC * s * w
}

/// The interpolation kernel: a polyphase bank for unity scale (rows of [`TAPS`] coefficients in
/// input order, one per fractional phase, normalised to exact unity gain) and a plain table over
/// distance for stretched (down-sampling) kernels.
pub struct Kernel {
    bank: Box<[f32]>,
    t: Box<[f32]>,
}

impl Default for Kernel {
    fn default() -> Self {
        Self::new()
    }
}

impl Kernel {
    pub fn new() -> Self {
        let i0b = bessel_i0(BETA);
        let mut bank = vec![0f32; (PHASES + 1) * TAPS];
        for p in 0..=PHASES {
            let f = p as f64 / PHASES as f64;
            let row: Vec<f64> = (0..TAPS).map(|i| kernel_value((i as f64 - (HALF - 1) as f64 - f).abs(), i0b)).collect();
            let dc: f64 = row.iter().sum();
            for (dst, v) in bank[p * TAPS..(p + 1) * TAPS].iter_mut().zip(row) {
                *dst = (v / dc) as f32;
            }
        }
        let n = HALF * PHASES;
        let mut t = vec![0f64; n + 2];
        for (i, v) in t.iter_mut().enumerate().take(n + 1) {
            *v = kernel_value(i as f64 / PHASES as f64, i0b);
        }
        let dc: f64 = t[0] + 2.0 * (1..HALF).map(|j| t[j * PHASES]).sum::<f64>();
        Self { bank: bank.into_boxed_slice(), t: t.into_iter().map(|v| (v / dc) as f32).collect() }
    }

    /// Stretched-kernel value at `d` table steps (d = distance × PHASES).
    #[inline(always)]
    fn at(&self, d: f32) -> f32 {
        let i = d as usize;
        if i >= HALF * PHASES {
            return 0.0;
        }
        let f = d - i as f32;
        let a = self.t[i];
        a + f * (self.t[i + 1] - a)
    }
}

/// One stretch of audio from a single track, starting at an absolute input frame.
#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub start: u64,
    pub track: u64,
    pub rate: u32,
    /// Track position (seconds) of the segment's first frame.
    pub start_secs: f64,
    /// Known loudness correction for the track, if any (dB).
    pub gain_db: Option<f32>,
}

const MAX_SEGMENTS: usize = 4;

/// Streaming stereo resampler. Input frames are pushed in; output frames are produced at any
/// ratio. Positions are absolute frame counts since the last [`Resampler::reset`].
pub struct Resampler {
    kernel: Kernel,
    /// Source frames per channel, mirrored (`cap` frames twice) so any window is contiguous.
    ring_l: Box<[f32]>,
    ring_r: Box<[f32]>,
    cap: usize,
    mask: usize,
    /// Input frames written.
    w: u64,
    /// Read position in input frames.
    t: f64,
    /// Input index where the data ends (zeros follow).
    eof_at: Option<u64>,
    segs: [Option<Segment>; MAX_SEGMENTS],
    snap: u32,
}

impl Resampler {
    /// `cap_frames` is rounded up to a power of two and must hold the kernel plus one push.
    pub fn new(cap_frames: usize) -> Self {
        let cap = cap_frames.max(16 * MAX_HALF).next_power_of_two();
        let mut r = Self {
            kernel: Kernel::new(),
            ring_l: vec![0.0; cap * 2].into_boxed_slice(),
            ring_r: vec![0.0; cap * 2].into_boxed_slice(),
            cap,
            mask: cap - 1,
            w: 0,
            t: 0.0,
            eof_at: None,
            segs: [None; MAX_SEGMENTS],
            snap: 0,
        };
        r.reset();
        r
    }

    /// Forget everything. The first frames read before any input are silent.
    pub fn reset(&mut self) {
        // Start past a stretch of zeros so the kernel's left half reads silence.
        let pad = MAX_HALF as u64 + 2;
        let n = (pad as usize * 2).min(self.cap);
        for ring in [&mut self.ring_l, &mut self.ring_r] {
            ring[..n].fill(0.0);
            ring[self.cap..self.cap + n].fill(0.0);
        }
        self.w = pad;
        self.t = pad as f64;
        self.eof_at = None;
        self.segs = [None; MAX_SEGMENTS];
        self.snap = 0;
    }

    /// Start a new track (or a seek) at the next pushed frame.
    pub fn begin_segment(&mut self, track: u64, rate: u32, start_secs: f64, gain_db: Option<f32>) {
        let seg = Segment { start: self.w, track, rate: rate.max(1), start_secs, gain_db };
        // Drop segments the read head has fully passed (keep the current one).
        let cur = self.current_index();
        if let Some(i) = cur {
            if i > 0 {
                self.segs.rotate_left(i);
                for s in self.segs.iter_mut().rev().take(i) {
                    *s = None;
                }
            }
        }
        if let Some(slot) = self.segs.iter_mut().find(|s| s.is_none()) {
            *slot = Some(seg);
        } else {
            // Full (several tiny tracks within one block): replace the newest.
            self.segs[MAX_SEGMENTS - 1] = Some(seg);
        }
    }

    fn current_index(&self) -> Option<usize> {
        let pos = self.t.floor() as u64;
        let mut idx = None;
        for (i, s) in self.segs.iter().enumerate() {
            match s {
                Some(s) if s.start <= pos => idx = Some(i),
                _ => break,
            }
        }
        idx
    }

    /// The segment the read head is in.
    pub fn segment(&self) -> Option<Segment> {
        self.current_index().and_then(|i| self.segs[i])
    }

    /// Frames that can be pushed without overwriting history the kernel still needs.
    pub fn space(&self) -> usize {
        let oldest = (self.t.floor() as u64).saturating_sub(MAX_HALF as u64 + 2);
        self.cap.saturating_sub((self.w - oldest) as usize)
    }

    /// Append interleaved stereo frames (at most [`Resampler::space`]).
    pub fn push(&mut self, data: &[f32]) {
        let frames = data.len() / 2;
        for f in 0..frames {
            let i = (self.w as usize + f) & self.mask;
            let (l, r) = (data[f * 2], data[f * 2 + 1]);
            self.ring_l[i] = l;
            self.ring_r[i] = r;
            self.ring_l[i + self.cap] = l;
            self.ring_r[i + self.cap] = r;
        }
        self.w += frames as u64;
    }

    /// Mark the end of the input: silence is read beyond it.
    pub fn set_eof(&mut self) {
        if self.eof_at.is_none() {
            self.eof_at = Some(self.w);
            // Silence after the end, so kernels reaching past it need no per-tap checks. The
            // region past `w` is free: the ring is far larger than one push plus the kernel.
            for f in 0..2 * MAX_HALF + 8 {
                let i = (self.w as usize + f) & self.mask;
                self.ring_l[i] = 0.0;
                self.ring_r[i] = 0.0;
                self.ring_l[i + self.cap] = 0.0;
                self.ring_r[i + self.cap] = 0.0;
            }
        }
    }

    pub fn eof_at(&self) -> Option<u64> {
        self.eof_at
    }

    pub fn written(&self) -> u64 {
        self.w
    }

    pub fn position(&self) -> f64 {
        self.t
    }

    /// Reading whole samples untouched (bit-exact) at a ratio of 1.
    pub fn exact(&self) -> bool {
        self.snap == 0 && self.t.fract() == 0.0
    }

    fn half_for(ratio: f64) -> (usize, f64) {
        if ratio <= 1.0 {
            return (HALF, 1.0);
        }
        let stretch = ratio.min(MAX_STRETCH);
        // Round the tap count up to a multiple of 8 for the vector loop.
        (((HALF as f64 * stretch).ceil() as usize).div_ceil(4) * 4, 1.0 / stretch)
    }

    /// Input frames still missing before one more output frame can be made at `ratio`.
    pub fn missing(&self, ratio: f64) -> usize {
        if self.eof_at.is_some() {
            return 0;
        }
        let (half, _) = Self::half_for(ratio);
        let need = self.t.floor() as u64 + half as u64 + 1;
        need.saturating_sub(self.w) as usize
    }

    /// Output frames that can be made at `ratio` with the input available now.
    pub fn available(&self, ratio: f64) -> usize {
        if self.eof_at.is_some() {
            return usize::MAX / 4;
        }
        let (half, _) = Self::half_for(ratio);
        let last = self.w as f64 - half as f64 - 1.0; // highest usable read position
        if last < self.t {
            0
        } else {
            ((last - self.t) / ratio.max(1e-6)).floor() as usize + 1
        }
    }

    /// Track position (seconds) of the read head.
    pub fn secs(&self) -> f64 {
        match self.segment() {
            Some(s) => s.start_secs + (self.t - s.start as f64).max(0.0) / s.rate as f64,
            None => 0.0,
        }
    }

    #[inline]
    fn sample(&self, idx: u64) -> (f32, f32) {
        if let Some(e) = self.eof_at {
            if idx >= e {
                return (0.0, 0.0);
            }
        }
        let i = idx as usize & self.mask;
        (self.ring_l[i], self.ring_r[i])
    }

    /// Band-limited value at position `t`.
    #[inline]
    fn interp(&self, t: f64, half: usize, scale: f64) -> (f32, f32) {
        let n0 = t.floor();
        let f = t - n0;
        let n0 = n0 as u64;
        if let Some(e) = self.eof_at {
            if n0 >= e + half as u64 {
                return (0.0, 0.0);
            }
        }
        let start = n0 + 1 - half as u64; // first tap (oldest input)
        let taps = half * 2;
        let base = start as usize & self.mask;
        let xl = &self.ring_l[base..base + taps];
        let xr = &self.ring_r[base..base + taps];
        // Eight independent accumulators per channel so the loops vectorise.
        let (mut al, mut ar) = ([0f32; 8], [0f32; 8]);
        if scale >= 1.0 {
            // Polyphase: interpolate between the two nearest phase rows.
            let pf = f * PHASES as f64;
            let p = (pf as usize).min(PHASES - 1);
            let w = (pf - p as f64) as f32;
            let r0 = &self.kernel.bank[p * TAPS..(p + 1) * TAPS];
            let r1 = &self.kernel.bank[(p + 1) * TAPS..(p + 2) * TAPS];
            for (((xl, xr), k0), k1) in xl.chunks_exact(8).zip(xr.chunks_exact(8)).zip(r0.chunks_exact(8)).zip(r1.chunks_exact(8)) {
                for i in 0..8 {
                    let k = k0[i] + w * (k1[i] - k0[i]);
                    al[i] += xl[i] * k;
                    ar[i] += xr[i] * k;
                }
            }
            (al.iter().sum(), ar.iter().sum())
        } else {
            // Stretched kernel (down-sampling): distance-indexed table.
            let s = (scale * PHASES as f64) as f32;
            let off = (t - start as f64) as f32; // distance of tap 0
            let mut i = 0;
            while i + 8 <= taps {
                for k in 0..8 {
                    let d = (off - (i + k) as f32).abs() * s;
                    let kv = self.kernel.at(d);
                    al[k] += xl[i + k] * kv;
                    ar[k] += xr[i + k] * kv;
                }
                i += 8;
            }
            while i < taps {
                let kv = self.kernel.at((off - i as f32).abs() * s);
                al[0] += xl[i] * kv;
                ar[0] += xr[i] * kv;
                i += 1;
            }
            let g = scale as f32;
            (al.iter().sum::<f32>() * g, ar.iter().sum::<f32>() * g)
        }
    }

    /// Produce `out.len() / 2` frames at `ratio` (input frames per output frame). The caller
    /// ensures enough input is [`available`](Resampler::available). `on_frame` receives each
    /// frame's track position (seconds) and segment, for playhead and track-change bookkeeping.
    pub fn produce(&mut self, ratio: f64, out: &mut [f32], mut on_frame: impl FnMut(usize, f64, &Segment)) {
        let ratio = ratio.max(1e-4);
        let (half, scale) = Self::half_for(ratio);
        let unity = ratio == 1.0;
        if !unity {
            self.snap = 0;
        } else if self.t.fract() != 0.0 && self.snap == 0 {
            self.snap = SNAP_FRAMES;
        }
        let mut seg_i = self.current_index();
        for f in 0..out.len() / 2 {
            // Advance to the next segment when the read head crosses into it.
            while let Some(i) = seg_i {
                match self.segs.get(i + 1).copied().flatten() {
                    Some(n) if n.start as f64 <= self.t => seg_i = Some(i + 1),
                    _ => break,
                }
            }
            if seg_i.is_none() {
                seg_i = self.current_index();
            }
            let (l, r) = if unity && self.snap == 0 {
                self.sample(self.t as u64)
            } else if unity {
                // Ease from the fractional grid onto whole samples (bit-exact from then on).
                let a = 1.0 - self.snap as f32 / SNAP_FRAMES as f32;
                let (fl, fr) = self.interp(self.t, half, scale);
                let (cl, cr) = self.sample(self.t.round() as u64);
                self.snap -= 1;
                if self.snap == 0 {
                    self.t = self.t.round() - 1.0; // +1 below
                }
                (fl + (cl - fl) * a, fr + (cr - fr) * a)
            } else {
                self.interp(self.t, half, scale)
            };
            out[f * 2] = l;
            out[f * 2 + 1] = r;
            if let Some(s) = seg_i.and_then(|i| self.segs[i]) {
                let secs = s.start_secs + (self.t - s.start as f64).max(0.0) / s.rate as f64;
                on_frame(f, secs, &s);
            }
            self.t += ratio;
        }
    }

    /// Ratio for the current segment at `speed` (1 = original speed).
    pub fn ratio(&self, out_rate: u32, speed: f64) -> f64 {
        let rate = self.segment().map(|s| s.rate).unwrap_or(out_rate);
        rate as f64 / out_rate as f64 * speed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: f64, freq: f64, n: usize, phase: f64) -> Vec<f32> {
        (0..n)
            .flat_map(|i| {
                let v = (2.0 * PI * freq * (i as f64) / rate + phase).sin() as f32 * 0.5;
                [v, v]
            })
            .collect()
    }

    fn run(src_rate: f64, out_rate: f64, freq: f64, speed: f64) -> (Vec<f32>, f64) {
        let mut r = Resampler::new(16384);
        r.begin_segment(1, src_rate as u32, 0.0, None);
        let src = sine(src_rate, freq, (src_rate * 1.5) as usize, 0.0);
        let mut out = vec![0f32; 2 * (out_rate as usize)];
        let ratio = src_rate / out_rate * speed;
        let (mut fed, mut made) = (0usize, 0usize);
        while made < out.len() / 2 {
            while r.available(ratio) == 0 {
                let n = r.space().min(src.len() / 2 - fed).min(4096);
                r.push(&src[fed * 2..(fed + n) * 2]);
                fed += n;
            }
            let n = r.available(ratio).min(out.len() / 2 - made).min(256);
            r.produce(ratio, &mut out[made * 2..(made + n) * 2], |_, _, _| {});
            made += n;
        }
        (out, ratio)
    }

    /// Error against the ideal (analytically resampled) sine, in dB relative to the signal.
    fn error_db(out: &[f32], out_rate: f64, freq_out: f64) -> f64 {
        // The pad offset: output frame 0 reads input frame 0 (start of data).
        let (mut e, mut s) = (0f64, 0f64);
        for i in 4000..out.len() / 2 - 4000 {
            let ideal = (2.0 * PI * freq_out * i as f64 / out_rate).sin() * 0.5;
            let d = out[i * 2] as f64 - ideal;
            e += d * d;
            s += ideal * ideal;
        }
        10.0 * (e / s).log10()
    }

    #[test]
    fn upsampling_44k_to_48k_is_transparent() {
        for freq in [100.0, 1000.0, 10_000.0, 19_000.0] {
            let (out, _) = run(44_100.0, 48_000.0, freq, 1.0);
            let db = error_db(&out, 48_000.0, freq);
            eprintln!("44.1k->48k {freq} Hz: error {db:.1} dB");
            assert!(db < -80.0, "{freq} Hz: error {db:.1} dB");
        }
    }

    #[test]
    fn downsampling_96k_to_48k_is_transparent_and_rejects_aliases() {
        let (out, _) = run(96_000.0, 48_000.0, 5_000.0, 1.0);
        assert!(error_db(&out, 48_000.0, 5_000.0) < -80.0);
        // 30 kHz cannot be represented at 48 kHz: it must be removed, not folded to 18 kHz.
        let (out, _) = run(96_000.0, 48_000.0, 30_000.0, 1.0);
        let rms = (out.iter().skip(8000).map(|v| (v * v) as f64).sum::<f64>() / (out.len() - 8000) as f64).sqrt();
        assert!(20.0 * (rms / 0.3535).log10() < -80.0, "alias leaked: {rms}");
    }

    #[test]
    fn varispeed_shifts_pitch_cleanly() {
        // 0.8x: a 1 kHz tone becomes 800 Hz.
        let (out, _) = run(48_000.0, 48_000.0, 1000.0, 0.8);
        let db = error_db(&out, 48_000.0, 800.0);
        eprintln!("varispeed 0.8x error {db:.1} dB");
        assert!(db < -100.0);
    }

    #[test]
    fn unity_ratio_is_bit_exact() {
        let mut r = Resampler::new(16384);
        r.begin_segment(1, 48_000, 0.0, None);
        let src: Vec<f32> = (0..20_000).map(|i| ((i * 7919) % 2001) as f32 / 1000.0 - 1.0).collect();
        r.push(&src);
        let mut out = vec![0f32; 8000];
        r.produce(1.0, &mut out, |_, _, _| {});
        assert_eq!(&out[..], &src[..8000]);
    }

    #[test]
    fn settles_onto_whole_samples_after_varispeed() {
        let mut r = Resampler::new(16384);
        r.begin_segment(1, 48_000, 0.0, None);
        let src: Vec<f32> = (0..40_000).flat_map(|i| { let v = (i as f32 * 0.01).sin() * 0.5; [v, v] }).collect();
        r.push(&src[..30_000]);
        let mut out = vec![0f32; 2000];
        r.produce(0.7345, &mut out, |_, _, _| {});
        assert!(r.position().fract() > 0.1);
        let mut out = vec![0f32; 2 * 600];
        r.produce(1.0, &mut out, |_, _, _| {});
        // Now exactly on the grid: the next frames are copies.
        let t = r.position();
        assert_eq!(t.fract(), 0.0);
        let mut out = vec![0f32; 200];
        r.produce(1.0, &mut out, |_, _, _| {});
        assert_eq!(&out[..], &src[t as usize * 2 - 2 * (MAX_HALF + 2)..][..200]);
    }

    #[test]
    fn segments_report_track_positions() {
        let mut r = Resampler::new(16384);
        r.begin_segment(1, 48_000, 10.0, None);
        r.push(&vec![0.1; 2 * 4800]);
        r.begin_segment(2, 48_000, 0.0, Some(-3.0));
        r.push(&vec![0.2; 2 * 4800]);
        r.set_eof();
        let mut out = vec![0f32; 2 * 9000];
        let mut seen = Vec::new();
        r.produce(1.0, &mut out, |i, secs, s| {
            if i % 3000 == 0 {
                seen.push((s.track, (secs * 10_000.0).round() / 10_000.0));
            }
        });
        assert_eq!(seen, vec![(1, 10.0), (1, 10.0625), (2, 0.025)]);
        assert_eq!(r.segment().unwrap().track, 2);
        assert_eq!(r.segment().unwrap().gain_db, Some(-3.0));
    }
}
