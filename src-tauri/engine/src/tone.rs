//! The tone-shaping filter chain (shelves, graphic or parametric EQ, cut filters).
//!
//! One design function drives both the real-time renderer and the EQ response graph, so the curve
//! the UI draws is computed from exactly the coefficients the audio runs through.

use crate::dsp::{Biquad, Shape, Q_BUTTERWORTH};
use crate::params::{Params, PeqKind, EQ_FREQS, PEQ_BANDS};

#[derive(Clone, Copy, Default)]
pub struct ToneChain {
    pub bass: Biquad,
    pub treble: Biquad,
    pub eq: [Biquad; 10],
    pub peq: [Biquad; PEQ_BANDS],
    pub lowpass: Biquad,
    pub highpass: Biquad,
}

/// Frequencies of the bass and treble shelves.
pub const BASS_HZ: f32 = 105.0;
pub const TREBLE_HZ: f32 = 7500.0;

impl ToneChain {
    /// Set every filter's target from `p`. `neutral` (licence lock / Original Audio) designs all
    /// filters flat so they glide out.
    pub fn design(&mut self, p: &Params, rate: f32, neutral: bool) {
        let g = |db: f32| if neutral { 0.0 } else { db };
        self.bass.design(Shape::LowShelf { q: Q_BUTTERWORTH }, BASS_HZ, g(p.bass_db()), rate);
        self.treble.design(Shape::HighShelf { q: Q_BUTTERWORTH }, TREBLE_HZ, g(p.treble_db()), rate);
        let eq_on = p.eq_enabled() && !neutral;
        let graphic = eq_on && !p.eq_parametric();
        let parametric = eq_on && p.eq_parametric();
        for (i, b) in self.eq.iter_mut().enumerate() {
            let db = if graphic { p.eq_band(i) } else { 0.0 };
            b.design(Shape::Peak { q: 1.41 }, EQ_FREQS[i], db, rate);
        }
        for (i, b) in self.peq.iter_mut().enumerate() {
            let band = p.peq_band(i);
            let on = parametric && band.enabled;
            // For pass/notch types the gain argument is an on/off flag.
            let flag = if on { 1.0 } else { 0.0 };
            let gain = if on { band.gain_db } else { 0.0 };
            let q = band.q;
            match band.kind {
                PeqKind::Peak => b.design(Shape::Peak { q }, band.freq, gain, rate),
                PeqKind::LowShelf => b.design(Shape::LowShelf { q }, band.freq, gain, rate),
                PeqKind::HighShelf => b.design(Shape::HighShelf { q }, band.freq, gain, rate),
                PeqKind::LowPass => b.design(Shape::LowPass { q }, band.freq, flag, rate),
                PeqKind::HighPass => b.design(Shape::HighPass { q }, band.freq, flag, rate),
                PeqKind::Notch => b.design(Shape::Notch { q }, band.freq, flag, rate),
            }
        }
        let lp = p.lowpass_hz();
        self.lowpass.design(Shape::LowPass { q: Q_BUTTERWORTH }, lp, if lp < 19_000.0 && !neutral { 1.0 } else { 0.0 }, rate);
        let hp = p.highpass_hz();
        self.highpass.design(Shape::HighPass { q: Q_BUTTERWORTH }, hp, if hp > 25.0 && !neutral { 1.0 } else { 0.0 }, rate);
    }

    pub fn glide(&mut self, k: f32) {
        for b in self.all_mut() {
            b.glide(k);
        }
    }

    fn all_mut(&mut self) -> impl Iterator<Item = &mut Biquad> {
        [&mut self.bass, &mut self.treble, &mut self.highpass, &mut self.lowpass]
            .into_iter()
            .chain(self.eq.iter_mut())
            .chain(self.peq.iter_mut())
    }

    pub fn any_active(&self) -> bool {
        self.bass.active
            || self.treble.active
            || self.lowpass.active
            || self.highpass.active
            || self.eq.iter().any(|b| b.active)
            || self.peq.iter().any(|b| b.active)
    }

    /// Process one stereo frame through every active filter.
    #[inline]
    pub fn tick(&mut self, mut l: f32, mut r: f32) -> (f32, f32) {
        for b in [&mut self.bass, &mut self.treble].into_iter().chain(self.eq.iter_mut()).chain(self.peq.iter_mut()) {
            if b.active {
                l = b.tick(0, l);
                r = b.tick(1, r);
            }
        }
        for b in [&mut self.highpass, &mut self.lowpass] {
            if b.active {
                l = b.tick(0, l);
                r = b.tick(1, r);
            }
        }
        (l, r)
    }

    /// Total magnitude response in dB at each frequency (targets, not mid-glide values).
    pub fn response_db(&self, freqs: &[f32], rate: f32) -> Vec<f32> {
        let filters: Vec<&Biquad> = [&self.bass, &self.treble, &self.highpass, &self.lowpass]
            .into_iter()
            .chain(self.eq.iter())
            .chain(self.peq.iter())
            .collect();
        freqs.iter().map(|&f| filters.iter().map(|b| b.magnitude_db(f, rate)).sum()).collect()
    }
}

/// The EQ curve the UI draws: the chain's response for the current parameters, plus the
/// automatic-headroom offset so the graph shows the real level change.
pub fn response_curve(p: &Params, freqs: &[f32]) -> Vec<f32> {
    let rate = 48_000.0;
    let mut chain = ToneChain::default();
    chain.design(p, rate, p.bypass());
    let headroom = if p.auto_headroom() && !p.bypass() { -0.5 * p.max_boost_db() } else { 0.0 };
    let gain = if p.bypass() { 0.0 } else { p.gain_db() };
    chain.response_db(freqs, rate).into_iter().map(|v| v + headroom + gain).collect()
}

/// `n` log-spaced frequencies from 20 Hz to 20 kHz.
pub fn log_freqs(n: usize) -> Vec<f32> {
    let n = n.max(2);
    (0..n).map(|i| 20.0 * 1000f32.powf(i as f32 / (n - 1) as f32)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::PeqBand;

    #[test]
    fn response_matches_settings() {
        let p = Params::default();
        p.set_auto_headroom(false);
        p.set_eq_parametric(true);
        p.set_peq_band(3, PeqBand { enabled: true, kind: PeqKind::Peak, freq: 1000.0, gain_db: 9.0, q: 1.0 });
        let r = response_curve(&p, &[1000.0, 50.0, 15_000.0]);
        assert!((r[0] - 9.0).abs() < 0.2, "{r:?}");
        assert!(r[1].abs() < 0.5 && r[2].abs() < 0.5, "{r:?}");
        // Notch cuts deep at its centre.
        p.set_peq_band(4, PeqBand { enabled: true, kind: PeqKind::Notch, freq: 3000.0, gain_db: 0.0, q: 4.0 });
        assert!(response_curve(&p, &[3000.0])[0] < -30.0);
        // Graphic mode ignores the parametric bands.
        p.set_eq_parametric(false);
        assert!(response_curve(&p, &[1000.0])[0].abs() < 0.2);
    }
}
