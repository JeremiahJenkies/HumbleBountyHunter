//! Post-stretch processing: tone shaping, equaliser, reverb, gain staging and a soft limiter.

use std::f32::consts::PI;

#[derive(Clone, Copy, Default, PartialEq)]
struct Coeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

#[derive(Clone, Copy, Default)]
struct State {
    z1: f32,
    z2: f32,
}

const IDENTITY: Coeffs = Coeffs { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

/// RBJ cookbook biquad, transposed direct form II, one state per channel.
///
/// Coefficient changes glide: [`Biquad::design`] sets a *target* and [`Biquad::glide`] moves the
/// live coefficients towards it a step per block. Interpolating between two stable designs stays
/// stable (the biquad stability triangle is convex), and gliding removes the clicks and zipper
/// noise of swapping filters mid-stream. A filter switched "off" glides to identity first.
#[derive(Clone, Copy, Default)]
pub struct Biquad {
    c: Coeffs,
    t: Coeffs,
    s: [State; 2],
    /// Processing is needed (target is a real filter, or the glide to identity is unfinished).
    pub active: bool,
    want: bool,
    primed: bool,
}

pub enum Shape {
    Peak { q: f32 },
    LowPass { q: f32 },
    HighPass { q: f32 },
    LowShelf { q: f32 },
    HighShelf { q: f32 },
    Notch { q: f32 },
}

/// Butterworth Q, also the shelf Q equal to the classic slope S = 1.
pub const Q_BUTTERWORTH: f32 = std::f32::consts::FRAC_1_SQRT_2;

impl Biquad {
    pub fn design(&mut self, shape: Shape, freq: f32, gain_db: f32, rate: f32) {
        let mut want = gain_db.abs() > 0.01;
        let freq = freq.min(rate * 0.45);
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq / rate;
        let (sn, cs) = w0.sin_cos();
        let c = match shape {
            Shape::Peak { q } => {
                let alpha = sn / (2.0 * q);
                let a0 = 1.0 + alpha / a;
                Coeffs {
                    b0: (1.0 + alpha * a) / a0,
                    b1: (-2.0 * cs) / a0,
                    b2: (1.0 - alpha * a) / a0,
                    a1: (-2.0 * cs) / a0,
                    a2: (1.0 - alpha / a) / a0,
                }
            }
            Shape::Notch { q } => {
                // gain_db is an on/off flag (> 0.5 = on) for the notch.
                want = gain_db > 0.5;
                let alpha = sn / (2.0 * q.max(0.05));
                let a0 = 1.0 + alpha;
                Coeffs { b0: 1.0 / a0, b1: -2.0 * cs / a0, b2: 1.0 / a0, a1: -2.0 * cs / a0, a2: (1.0 - alpha) / a0 }
            }
            Shape::LowPass { q } | Shape::HighPass { q } => {
                // gain_db is an on/off flag (> 0.5 = on). "Active" means audibly in range.
                want = match shape {
                    Shape::LowPass { .. } => freq < rate * 0.45 && gain_db > 0.5,
                    _ => gain_db > 0.5,
                };
                let alpha = sn / (2.0 * q.max(0.05));
                let a0 = 1.0 + alpha;
                let (b0, b1, b2) = if matches!(shape, Shape::LowPass { .. }) {
                    ((1.0 - cs) / 2.0, 1.0 - cs, (1.0 - cs) / 2.0)
                } else {
                    ((1.0 + cs) / 2.0, -(1.0 + cs), (1.0 + cs) / 2.0)
                };
                Coeffs { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: -2.0 * cs / a0, a2: (1.0 - alpha) / a0 }
            }
            Shape::LowShelf { q } | Shape::HighShelf { q } => {
                let alpha = sn / (2.0 * q.max(0.05));
                let ta = 2.0 * a.sqrt() * alpha;
                if matches!(shape, Shape::LowShelf { .. }) {
                    let a0 = (a + 1.0) + (a - 1.0) * cs + ta;
                    Coeffs {
                        b0: a * ((a + 1.0) - (a - 1.0) * cs + ta) / a0,
                        b1: 2.0 * a * ((a - 1.0) - (a + 1.0) * cs) / a0,
                        b2: a * ((a + 1.0) - (a - 1.0) * cs - ta) / a0,
                        a1: -2.0 * ((a - 1.0) + (a + 1.0) * cs) / a0,
                        a2: ((a + 1.0) + (a - 1.0) * cs - ta) / a0,
                    }
                } else {
                    let a0 = (a + 1.0) - (a - 1.0) * cs + ta;
                    Coeffs {
                        b0: a * ((a + 1.0) + (a - 1.0) * cs + ta) / a0,
                        b1: -2.0 * a * ((a - 1.0) + (a + 1.0) * cs) / a0,
                        b2: a * ((a + 1.0) + (a - 1.0) * cs - ta) / a0,
                        a1: 2.0 * ((a - 1.0) - (a + 1.0) * cs) / a0,
                        a2: ((a + 1.0) - (a - 1.0) * cs - ta) / a0,
                    }
                }
            }
        };
        self.want = want;
        self.t = if want { c } else { IDENTITY };
        if !self.primed {
            // First design: no glide from the zero default.
            self.primed = true;
            self.c = self.t;
        }
        self.active = self.want || self.c != IDENTITY;
    }

    /// Magnitude response of the *target* design at `freq`, in dB (for EQ curve drawing).
    pub fn magnitude_db(&self, freq: f32, rate: f32) -> f32 {
        if !self.want {
            return 0.0;
        }
        let c = &self.t;
        let w = 2.0 * std::f64::consts::PI * freq as f64 / rate as f64;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let (b0, b1, b2, a1, a2) = (c.b0 as f64, c.b1 as f64, c.b2 as f64, c.a1 as f64, c.a2 as f64);
        let nr = b0 + b1 * c1 + b2 * c2;
        let ni = -(b1 * s1 + b2 * s2);
        let dr = 1.0 + a1 * c1 + a2 * c2;
        let di = -(a1 * s1 + a2 * s2);
        let mag2 = (nr * nr + ni * ni) / (dr * dr + di * di).max(1e-30);
        (10.0 * mag2.max(1e-30).log10()) as f32
    }

    /// Set coefficients immediately (used for fixed analysis filters).
    pub fn snap(&mut self) {
        self.c = self.t;
        self.active = self.want || self.c != IDENTITY;
    }

    /// Move the live coefficients a fraction `k` (0..1) towards the target. Call once per block.
    #[inline]
    pub fn glide(&mut self, k: f32) {
        if self.c == self.t {
            return;
        }
        let lerp = |a: f32, b: f32| {
            let v = a + (b - a) * k;
            if (b - v).abs() < 1e-6 { b } else { v }
        };
        let (c, t) = (self.c, self.t);
        self.c = Coeffs {
            b0: lerp(c.b0, t.b0),
            b1: lerp(c.b1, t.b1),
            b2: lerp(c.b2, t.b2),
            a1: lerp(c.a1, t.a1),
            a2: lerp(c.a2, t.a2),
        };
        if !self.want && self.c == IDENTITY {
            self.active = false;
            self.reset();
        } else {
            self.active = true;
        }
    }

    #[inline]
    pub fn tick(&mut self, ch: usize, x: f32) -> f32 {
        let s = &mut self.s[ch];
        let c = &self.c;
        let y = c.b0 * x + s.z1;
        s.z1 = c.b1 * x - c.a1 * y + s.z2;
        s.z2 = c.b2 * x - c.a2 * y;
        y
    }

    pub fn reset(&mut self) {
        self.s = Default::default();
    }
}

// ---------------------------------------------------------------- Freeverb

/// Tiny DC offset that keeps recursive tails out of denormal range (denormals cost 10-100x CPU
/// and were a cause of audio dropouts on long reverb tails). Far below audibility (-300 dB).
const DENORMAL_GUARD: f32 = 1e-15;

struct Comb {
    buf: Vec<f32>,
    idx: usize,
    store: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], idx: 0, store: 0.0 }
    }
    #[inline]
    fn tick(&mut self, x: f32, feedback: f32, damp: f32) -> f32 {
        let out = self.buf[self.idx];
        self.store = out * (1.0 - damp) + self.store * damp + DENORMAL_GUARD;
        self.buf[self.idx] = x + self.store * feedback;
        self.idx += 1;
        if self.idx == self.buf.len() {
            self.idx = 0;
        }
        out
    }
}

struct Allpass {
    buf: Vec<f32>,
    idx: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], idx: 0 }
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let b = self.buf[self.idx];
        let out = b - x;
        self.buf[self.idx] = x + b * 0.5;
        self.idx += 1;
        if self.idx == self.buf.len() {
            self.idx = 0;
        }
        out
    }
}

/// Stereo Freeverb (Jezar's public-domain design), tuned for the output sample rate.
pub struct Reverb {
    combs: [Vec<Comb>; 2],
    alls: [Vec<Allpass>; 2],
    feedback: f32,
    damp: f32,
}

impl Reverb {
    pub fn new(rate: u32) -> Self {
        const COMB: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
        const ALL: [usize; 4] = [556, 441, 341, 225];
        const SPREAD: usize = 23;
        let k = rate as f32 / 44_100.0;
        let mk = |n: usize| (n as f32 * k) as usize;
        Self {
            combs: [
                COMB.iter().map(|&n| Comb::new(mk(n))).collect(),
                COMB.iter().map(|&n| Comb::new(mk(n + SPREAD))).collect(),
            ],
            alls: [
                ALL.iter().map(|&n| Allpass::new(mk(n))).collect(),
                ALL.iter().map(|&n| Allpass::new(mk(n + SPREAD))).collect(),
            ],
            feedback: 0.84,
            damp: 0.25,
        }
    }

    pub fn set_size(&mut self, size: f32) {
        self.feedback = 0.7 + size.clamp(0.0, 1.0) * 0.28;
        self.damp = 0.4 - size.clamp(0.0, 1.0) * 0.2;
    }

    /// Returns the wet signal for one stereo frame.
    #[inline]
    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32) {
        let input = (l + r) * 0.015;
        let mut out = [0f32; 2];
        for ch in 0..2 {
            let mut acc = 0.0;
            for c in self.combs[ch].iter_mut() {
                acc += c.tick(input, self.feedback, self.damp);
            }
            for a in self.alls[ch].iter_mut() {
                acc = a.tick(acc);
            }
            out[ch] = acc;
        }
        (out[0], out[1])
    }
}

/// One-pole smoother so parameter changes never produce zipper noise or clicks.
#[derive(Clone, Copy)]
pub struct Smooth {
    pub value: f32,
    coef: f32,
}

impl Smooth {
    /// `ms`: time constant in milliseconds.
    pub fn new(value: f32, ms: f32, rate: u32) -> Self {
        Self { value, coef: (-1.0 / (ms * 0.001 * rate as f32)).exp() }
    }
    #[inline]
    pub fn next(&mut self, target: f32) -> f32 {
        let v = target + (self.value - target) * self.coef;
        // Land exactly on the target: in floating point an exponential stalls a few ulps short
        // (a "unity" gain stuck at 0.99996). Snapping keeps untouched audio bit-exact.
        self.value = if v == self.value || (v - target).abs() < 1e-6 { target } else { v };
        self.value
    }
    /// Change the time constant, keeping the current value.
    pub fn set_ms(&mut self, ms: f32, rate: u32) {
        self.coef = (-1.0 / (ms * 0.001 * rate as f32)).exp();
    }
}

// ------------------------------------------------------- Loudness (ITU-R BS.1770 style)

/// Loudness target for normalisation, LUFS (streaming-service reference level).
pub const TARGET_LUFS: f32 = -14.0;
/// Normalisation never cuts more than this or boosts more than [`NORM_MAX_BOOST_DB`].
pub const NORM_MAX_CUT_DB: f32 = -12.0;
pub const NORM_MAX_BOOST_DB: f32 = 6.0;

/// K-weighted loudness meter: momentary (400 ms) and gated short-term/programme loudness.
///
/// K-weighting is the BS.1770 pre-filter (high shelf ≈ +4 dB above 1.7 kHz) plus RLB high-pass
/// (≈ 38 Hz). Blocks of 400 ms overlap by 75 %. Gating: absolute −70 LUFS and relative −10 LU,
/// computed over an exponentially weighted history so it adapts to each new track.
pub struct Loudness {
    shelf: Biquad,
    hp: Biquad,
    hop: usize,
    hop_n: usize,
    hop_acc: f64,
    hops: [f64; 4],
    hop_idx: usize,
    hops_seen: usize,
    /// Exponentially weighted mean energy of gated blocks (programme loudness).
    prog: f64,
    prog_weight: f64,
    pub momentary: f32,
    pub programme: f32,
}

fn lufs(energy: f64) -> f32 {
    if energy <= 1e-12 { -120.0 } else { (-0.691 + 10.0 * energy.log10()) as f32 }
}

impl Loudness {
    pub fn new(rate: u32) -> Self {
        let r = rate as f32;
        let mut shelf = Biquad::default();
        shelf.design(Shape::HighShelf { q: Q_BUTTERWORTH }, 1681.0, 4.0, r);
        shelf.snap();
        let mut hp = Biquad::default();
        hp.design(Shape::HighPass { q: 0.5 }, 38.0, 1.0, r);
        hp.snap();
        Self {
            shelf,
            hp,
            hop: (rate as usize / 10).max(1),
            hop_n: 0,
            hop_acc: 0.0,
            hops: [0.0; 4],
            hop_idx: 0,
            hops_seen: 0,
            prog: 0.0,
            prog_weight: 0.0,
            momentary: -120.0,
            programme: -120.0,
        }
    }

    /// Forget history (new track or seek) so the next measurement adapts quickly.
    pub fn reset(&mut self) {
        self.prog = 0.0;
        self.prog_weight = 0.0;
        self.hops_seen = 0;
        self.hop_n = 0;
        self.hop_acc = 0.0;
        self.programme = -120.0;
    }

    /// True once there is enough audio (≥ 1.2 s) for a trustworthy programme estimate.
    pub fn settled(&self) -> bool {
        self.prog_weight > 2.5
    }

    #[inline]
    pub fn push(&mut self, l: f32, r: f32) {
        let kl = self.hp.tick(0, self.shelf.tick(0, l));
        let kr = self.hp.tick(1, self.shelf.tick(1, r));
        self.hop_acc += (kl * kl + kr * kr) as f64;
        self.hop_n += 1;
        if self.hop_n < self.hop {
            return;
        }
        self.hops[self.hop_idx] = self.hop_acc / self.hop as f64;
        self.hop_idx = (self.hop_idx + 1) % 4;
        self.hop_acc = 0.0;
        self.hop_n = 0;
        self.hops_seen += 1;
        if self.hops_seen < 4 {
            return;
        }
        let block = self.hops.iter().sum::<f64>() / 4.0;
        self.momentary = lufs(block);
        // Gates: absolute −70 LUFS, relative −10 LU below the current programme estimate.
        if self.momentary < -70.0 {
            return;
        }
        if self.prog_weight > 0.0 && self.momentary < self.programme - 10.0 {
            return;
        }
        // ~30 s memory once settled; equal weighting at the start for a fast first estimate.
        let w = 1.0 / (self.prog_weight + 1.0).min(300.0);
        self.prog += (block - self.prog) * w;
        self.prog_weight += 1.0;
        self.programme = lufs(self.prog);
    }

    /// Gain in dB that brings the programme to [`TARGET_LUFS`], clamped to safe limits.
    pub fn correction_db(&self) -> f32 {
        if self.prog_weight < 1.0 {
            return 0.0;
        }
        (TARGET_LUFS - self.programme).clamp(NORM_MAX_CUT_DB, NORM_MAX_BOOST_DB)
    }
}

// ------------------------------------------------------------------ True-peak limiter

/// Output ceiling, dBTP. −1 dBTP leaves room for inter-sample peaks and lossy re-encoding
/// (e.g. when the system mix is captured by recording software).
pub const CEILING_DBTP: f32 = -1.0;
/// Look-ahead in milliseconds.
pub const LOOKAHEAD_MS: f32 = 1.5;
const MAX_LOOKAHEAD: usize = 512;

/// Look-ahead brick-wall limiter with inter-sample (true-peak) detection.
///
/// Peaks are estimated at 4x oversampling with cubic Hermite interpolation. The required gain is
/// min-held over the look-ahead window then box-smoothed over the same length, so the gain has
/// fully reached its target by the time the peak leaves the delay line: no overshoot, no clipping,
/// and no waveshaping distortion (the previous soft clipper bent every peak above −0.9 dBFS).
/// Release is a smooth exponential.
pub struct Limiter {
    n: usize,
    ceiling: f32,
    rel: f32,
    delay: [[f32; MAX_LOOKAHEAD]; 2],
    d_idx: usize,
    hist: [[f32; 4]; 2],
    // Sliding-window minimum (monotonic deque over a ring of (index, value)).
    dq: [(u64, f32); MAX_LOOKAHEAD],
    dq_head: usize,
    dq_len: usize,
    t: u64,
    // Box filter over the held gain.
    box_buf: [f32; MAX_LOOKAHEAD],
    box_idx: usize,
    box_sum: f64,
    env: f32,
    /// Largest gain reduction in the last block, dB (≤ 0). Read for diagnostics.
    pub gr_db: f32,
    /// Highest true-peak seen in the last block before limiting, dBTP.
    pub peak_db: f32,
}

#[inline]
fn hermite(x0: f32, x1: f32, x2: f32, x3: f32, t: f32) -> f32 {
    let c1 = 0.5 * (x2 - x0);
    let c2 = x0 - 2.5 * x1 + 2.0 * x2 - 0.5 * x3;
    let c3 = 0.5 * (x3 - x0) + 1.5 * (x1 - x2);
    ((c3 * t + c2) * t + c1) * t + x1
}

impl Limiter {
    pub fn new(rate: u32) -> Self {
        let n = ((LOOKAHEAD_MS * 0.001 * rate as f32) as usize).clamp(8, MAX_LOOKAHEAD - 4);
        Self {
            n,
            ceiling: db_to_lin(CEILING_DBTP),
            rel: (-1.0 / (0.08 * rate as f32)).exp(),
            delay: [[0.0; MAX_LOOKAHEAD]; 2],
            d_idx: 0,
            hist: [[0.0; 4]; 2],
            dq: [(0, 1.0); MAX_LOOKAHEAD],
            dq_head: 0,
            dq_len: 0,
            t: 0,
            box_buf: [1.0; MAX_LOOKAHEAD],
            box_idx: 0,
            box_sum: n as f64,
            env: 1.0,
            gr_db: 0.0,
            peak_db: -120.0,
        }
    }

    /// Latency added by the look-ahead, in frames.
    pub fn latency(&self) -> usize {
        self.n
    }

    /// Look-ahead delay in frames.
    pub fn lookahead(&self) -> usize {
        self.n
    }

    pub fn begin_block(&mut self) {
        self.gr_db = 0.0;
        self.peak_db = -120.0;
    }

    #[inline]
    fn true_peak(&mut self, ch: usize, x: f32) -> f32 {
        let h = &mut self.hist[ch];
        h.copy_within(1..4, 0);
        h[3] = x;
        // Inter-sample estimates between h[1] and h[2] at 1/4, 2/4, 3/4.
        let mut p = h[2].abs();
        for t in [0.25f32, 0.5, 0.75] {
            p = p.max(hermite(h[0], h[1], h[2], h[3], t).abs());
        }
        p.max(x.abs())
    }

    #[inline]
    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32) {
        let n = self.n;
        let peak = self.true_peak(0, l).max(self.true_peak(1, r));
        let need = if peak > self.ceiling { self.ceiling / peak } else { 1.0 };
        if peak > 1e-9 {
            self.peak_db = self.peak_db.max(20.0 * peak.log10());
        }

        // Sliding minimum over n + 2 frames (covers the 1-frame detection lag).
        let win = n as u64 + 2;
        let cap = MAX_LOOKAHEAD;
        while self.dq_len > 0 {
            let back = (self.dq_head + self.dq_len - 1) % cap;
            if self.dq[back].1 >= need { self.dq_len -= 1; } else { break; }
        }
        let slot = (self.dq_head + self.dq_len) % cap;
        self.dq[slot] = (self.t, need);
        self.dq_len += 1;
        while self.dq_len > 0 && self.dq[self.dq_head].0 + win <= self.t {
            self.dq_head = (self.dq_head + 1) % cap;
            self.dq_len -= 1;
        }
        let held = self.dq[self.dq_head].1;
        self.t += 1;

        // Box-smooth the held gain over n frames.
        self.box_sum += (held - self.box_buf[self.box_idx]) as f64;
        self.box_buf[self.box_idx] = held;
        self.box_idx = (self.box_idx + 1) % n;
        let target = ((self.box_sum / n as f64) as f32).min(1.0);
        self.env = if target < self.env {
            target
        } else {
            let e = target + (self.env - target) * self.rel;
            // Snap when the release stalls short of the target in floating point.
            if e == self.env || target - e < 1e-6 { target } else { e }
        };

        // Delay the audio by n frames.
        let i = self.d_idx;
        let (dl, dr) = (self.delay[0][i], self.delay[1][i]);
        self.delay[0][i] = l;
        self.delay[1][i] = r;
        self.d_idx = (i + 1) % n;

        if self.env < 0.9999 {
            self.gr_db = self.gr_db.min(20.0 * self.env.log10());
        }
        // Final guard: never exceed full scale even on pathological input.
        ((dl * self.env).clamp(-1.0, 1.0), (dr * self.env).clamp(-1.0, 1.0))
    }
}

/// Perceptual volume curve.
#[inline]
pub fn volume_curve(v: f32) -> f32 {
    v * v
}

pub fn db_to_lin(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn integrated_loudness_reads_reference_tone_and_gates_silence() {
        let rate = 48_000;
        let tone: Vec<f32> = (0..rate * 10)
            .flat_map(|i| {
                let v = 0.1 * (2.0 * PI * 997.0 * i as f32 / rate as f32).sin();
                [v, v]
            })
            .collect();
        let mut m = IntegratedLoudness::new(rate as u32);
        m.push(&tone);
        let a = m.finish().unwrap();
        assert!((a.integrated + 20.0).abs() < 0.2, "{a:?}");
        assert!((a.true_peak_db + 20.0).abs() < 0.1, "{a:?}");
        // Ten seconds of silence afterwards are gated out.
        m.push(&vec![0.0; rate * 20]);
        let b = m.finish().unwrap();
        // (Only the three 400 ms blocks straddling the end count, slightly.)
        assert!((b.integrated - a.integrated).abs() < 0.1, "{b:?}");
        assert!(IntegratedLoudness::new(48_000).finish().is_none());
    }

    use super::*;

    #[test]
    fn flat_biquad_is_identity() {
        let mut b = Biquad::default();
        b.design(Shape::Peak { q: 1.4 }, 1000.0, 0.0, 48_000.0);
        for i in 0..100 {
            let x = (i as f32 * 0.1).sin();
            assert!((b.tick(0, x) - x).abs() < 1e-5);
        }
    }


    #[test]
    fn reverb_is_stable() {
        let mut r = Reverb::new(48_000);
        r.set_size(1.0);
        let mut peak = 0f32;
        for i in 0..48_000 * 4 {
            let x = if i < 100 { 1.0 } else { 0.0 };
            let (l, rr) = r.tick(x, x);
            peak = peak.max(l.abs()).max(rr.abs());
            assert!(l.is_finite());
        }
        assert!(peak < 2.0);
    }

    #[test]
    fn loudness_meter_reads_a_reference_tone() {
        // 1 kHz stereo sine at -20 dBFS peak: BS.1770 gives about -20 LUFS (+0.7 K-weighting
        // at 1 kHz, -3 for sine RMS, +3 for two channels, -0.69 offset).
        let mut m = Loudness::new(48_000);
        let a = 0.1f32;
        for i in 0..48_000 * 4 {
            let x = a * (2.0 * PI * 1000.0 * i as f32 / 48_000.0).sin();
            m.push(x, x);
        }
        assert!((m.programme + 20.0).abs() < 1.0, "measured {}", m.programme);
        assert!(m.settled());
    }

    #[test]
    fn limiter_never_exceeds_ceiling_and_is_transparent_below_it() {
        let mut lim = Limiter::new(48_000);
        let ceil = db_to_lin(CEILING_DBTP);
        let mut out = vec![];
        for i in 0..48_000 {
            let amp = if i < 24_000 { 0.5 } else { 3.0 };
            let x = amp * (2.0 * PI * 3000.0 * i as f32 / 48_000.0).sin();
            out.push((x, lim.tick(x, -x)));
        }
        let lat = lim.latency();
        // Quiet half passes untouched (allowing for the look-ahead delay).
        for i in 2000..20_000 {
            assert!((out[i].1 .0 - out[i - lat].0).abs() < 1e-6);
        }
        assert!(out.iter().all(|(_, (l, r))| l.abs() <= ceil + 1e-6 && r.abs() <= ceil + 1e-6));
    }

    #[test]
    fn glide_reaches_target_and_switches_off() {
        let mut b = Biquad::default();
        b.design(Shape::Peak { q: 1.0 }, 1000.0, 0.0, 48_000.0);
        assert!(!b.active);
        b.design(Shape::Peak { q: 1.0 }, 1000.0, 6.0, 48_000.0);
        assert!(b.active);
        b.glide(0.5);
        b.design(Shape::Peak { q: 1.0 }, 1000.0, 0.0, 48_000.0);
        assert!(b.active, "must keep processing until the glide finishes");
        for _ in 0..200 {
            b.glide(0.2);
        }
        assert!(!b.active);
    }
}

// ------------------------------------------------------------------ Offline loudness

/// Programme loudness of a whole file (ITU-R BS.1770-4 / EBU R128).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoudnessReport {
    /// Gated integrated loudness, LUFS.
    pub integrated: f32,
    /// Highest inter-sample peak, dBTP (4x interpolated).
    pub true_peak_db: f32,
}

/// Accumulates a BS.1770 integrated measurement: K-weighting, 400 ms blocks with 75 % overlap,
/// absolute gate −70 LUFS and relative gate −10 LU.
pub struct IntegratedLoudness {
    /// Exact BS.1770 K-weighting (pre-filter + RLB), as in libebur128, per channel state.
    k: [[f64; 5]; 2],
    z: [[f64; 4]; 2],
    hop: usize,
    hop_n: usize,
    hop_acc: f64,
    hops: Vec<f64>,
    peak: f32,
    hist: [[f32; 4]; 2],
}

impl IntegratedLoudness {
    pub fn new(rate: u32) -> Self {
        let sr = rate as f64;
        // Stage 1: high shelf (the "pre-filter"); stage 2: RLB high-pass. Coefficients are
        // re-derived for any sample rate, matching the reference values at 48 kHz.
        let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
        let k = (std::f64::consts::PI * f0 / sr).tan();
        let vh = 10f64.powf(g / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        let pre = [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
        let (f0, q) = (38.13547087602444, 0.5003270373238773);
        let k = (std::f64::consts::PI * f0 / sr).tan();
        let a0 = 1.0 + k / q + k * k;
        let rlb = [1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
        Self {
            k: [pre, rlb],
            z: [[0.0; 4]; 2],
            hop: (rate as usize / 10).max(1),
            hop_n: 0,
            hop_acc: 0.0,
            hops: Vec::new(),
            peak: 0.0,
            hist: [[0.0; 4]; 2],
        }
    }

    #[inline]
    fn weight(&mut self, ch: usize, x: f64) -> f64 {
        // Two transposed direct-form II biquads in series.
        let [b0, b1, b2, a1, a2] = self.k[0];
        let z = &mut self.z[ch];
        let y1 = b0 * x + z[0];
        z[0] = b1 * x - a1 * y1 + z[1];
        z[1] = b2 * x - a2 * y1;
        let [b0, b1, b2, a1, a2] = self.k[1];
        let y2 = b0 * y1 + z[2];
        z[2] = b1 * y1 - a1 * y2 + z[3];
        z[3] = b2 * y1 - a2 * y2;
        y2
    }

    /// Feed interleaved stereo.
    pub fn push(&mut self, frames: &[f32]) {
        for f in frames.chunks_exact(2) {
            for ch in 0..2 {
                let h = &mut self.hist[ch];
                h.copy_within(1..4, 0);
                h[3] = f[ch];
                let mut p = h[2].abs();
                for t in [0.25f32, 0.5, 0.75] {
                    p = p.max(hermite(h[0], h[1], h[2], h[3], t).abs());
                }
                self.peak = self.peak.max(p);
            }
            let kl = self.weight(0, f[0] as f64);
            let kr = self.weight(1, f[1] as f64);
            self.hop_acc += kl * kl + kr * kr;
            self.hop_n += 1;
            if self.hop_n == self.hop {
                self.hops.push(self.hop_acc / self.hop as f64);
                self.hop_acc = 0.0;
                self.hop_n = 0;
            }
        }
    }

    pub fn finish(&self) -> Option<LoudnessReport> {
        let lufs = |e: f64| -0.691 + 10.0 * e.max(1e-20).log10();
        let blocks: Vec<f64> = self.hops.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).collect();
        let abs: Vec<f64> = blocks.iter().copied().filter(|&e| lufs(e) >= -70.0).collect();
        if abs.is_empty() {
            return None;
        }
        let rel = lufs(abs.iter().sum::<f64>() / abs.len() as f64) - 10.0;
        let gated: Vec<f64> = abs.into_iter().filter(|&e| lufs(e) >= rel).collect();
        let integrated = lufs(gated.iter().sum::<f64>() / gated.len().max(1) as f64) as f32;
        Some(LoudnessReport { integrated, true_peak_db: 20.0 * self.peak.max(1e-9).log10() })
    }
}
