//! Post-stretch processing: tone shaping, equaliser, reverb, gain staging and a soft limiter.

use std::f32::consts::PI;

#[derive(Clone, Copy, Default)]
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

/// RBJ cookbook biquad, transposed direct form II, one state per channel.
#[derive(Clone, Copy, Default)]
pub struct Biquad {
    c: Coeffs,
    s: [State; 2],
    pub active: bool,
}

pub enum Shape {
    Peak { q: f32 },
    LowPass,
    HighPass,
    LowShelf,
    HighShelf,
}

impl Biquad {
    pub fn design(&mut self, shape: Shape, freq: f32, gain_db: f32, rate: f32) {
        self.active = gain_db.abs() > 0.01;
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
            Shape::LowPass | Shape::HighPass => {
                // Butterworth (Q = 0.707). "Active" means the filter is audibly in range.
                self.active = match shape {
                    Shape::LowPass => freq < rate * 0.45 && gain_db > 0.5,
                    _ => gain_db > 0.5,
                };
                let alpha = sn / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
                let a0 = 1.0 + alpha;
                let (b0, b1, b2) = if matches!(shape, Shape::LowPass) {
                    ((1.0 - cs) / 2.0, 1.0 - cs, (1.0 - cs) / 2.0)
                } else {
                    ((1.0 + cs) / 2.0, -(1.0 + cs), (1.0 + cs) / 2.0)
                };
                Coeffs { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: -2.0 * cs / a0, a2: (1.0 - alpha) / a0 }
            }
            Shape::LowShelf | Shape::HighShelf => {
                let s = 1.0f32; // shelf slope
                let alpha = sn / 2.0 * ((a + 1.0 / a) * (1.0 / s - 1.0) + 2.0).sqrt();
                let ta = 2.0 * a.sqrt() * alpha;
                if matches!(shape, Shape::LowShelf) {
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
        self.c = c;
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
        self.store = out * (1.0 - damp) + self.store * damp;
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
        self.value = target + (self.value - target) * self.coef;
        self.value
    }
}

/// Soft knee limiter: transparent below 0.9, smoothly bounded above, never exceeds 1.0.
#[inline]
pub fn soft_clip(x: f32) -> f32 {
    const T: f32 = 0.9;
    let a = x.abs();
    if a <= T {
        x
    } else {
        let over = (a - T) / (1.0 - T);
        let y = T + (1.0 - T) * (over / (1.0 + over));
        y.copysign(x)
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
    fn soft_clip_bounded() {
        for i in -100..100 {
            let y = soft_clip(i as f32 * 0.1);
            assert!(y.abs() <= 1.0);
        }
        assert_eq!(soft_clip(0.5), 0.5);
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
}
