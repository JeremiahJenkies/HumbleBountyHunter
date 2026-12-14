//! Lock-free parameters shared between the control side and the audio thread.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

/// An `f32` stored in an `AtomicU32`.
#[derive(Debug)]
pub struct AtomicF32(AtomicU32);

impl AtomicF32 {
    pub const fn zero() -> Self {
        Self(AtomicU32::new(0))
    }
    pub fn new(v: f32) -> Self {
        Self(AtomicU32::new(v.to_bits()))
    }
    #[inline]
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
    #[inline]
    pub fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Relaxed)
    }
}

/// Centre frequencies of the graphic equaliser bands, in Hz.
pub const EQ_FREQS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

/// Number of parametric EQ bands.
pub const PEQ_BANDS: usize = 8;
/// Parametric band gain limit, dB.
pub const PEQ_MAX_DB: f32 = 18.0;

/// Filter type of a parametric EQ band.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PeqKind {
    Peak = 0,
    LowShelf = 1,
    HighShelf = 2,
    LowPass = 3,
    HighPass = 4,
    Notch = 5,
}

impl PeqKind {
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::LowShelf,
            2 => Self::HighShelf,
            3 => Self::LowPass,
            4 => Self::HighPass,
            5 => Self::Notch,
            _ => Self::Peak,
        }
    }
    pub fn from_name(s: &str) -> Self {
        match s {
            "lowShelf" => Self::LowShelf,
            "highShelf" => Self::HighShelf,
            "lowPass" => Self::LowPass,
            "highPass" => Self::HighPass,
            "notch" => Self::Notch,
            _ => Self::Peak,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Peak => "peak",
            Self::LowShelf => "lowShelf",
            Self::HighShelf => "highShelf",
            Self::LowPass => "lowPass",
            Self::HighPass => "highPass",
            Self::Notch => "notch",
        }
    }
    /// Whether the band's gain setting does anything for this type.
    pub fn uses_gain(self) -> bool {
        matches!(self, Self::Peak | Self::LowShelf | Self::HighShelf)
    }
}

/// One parametric band as plain values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeqBand {
    pub enabled: bool,
    pub kind: PeqKind,
    pub freq: f32,
    pub gain_db: f32,
    pub q: f32,
}

#[derive(Debug)]
struct AtomicBand {
    enabled: AtomicBool,
    kind: AtomicU32,
    freq: AtomicF32,
    gain: AtomicF32,
    q: AtomicF32,
}

/// Default parametric layout: low shelf, six peaks spread over the spectrum, high shelf. All flat.
pub const PEQ_DEFAULT_FREQS: [f32; PEQ_BANDS] = [80.0, 160.0, 400.0, 1000.0, 2500.0, 5000.0, 8000.0, 12000.0];

/// Creative effect parameters (Viral Audio / Audio Packs). Name, min, max, default.
/// Stored as floats (switches are 0/1) so packs can set them generically by name.
pub const FX: &[(&str, f32, f32, f32)] = &[
    ("delayMs", 1.0, 1500.0, 350.0),
    ("delayFeedback", 0.0, 0.9, 0.35),
    ("delayMix", 0.0, 1.0, 0.0),
    ("delayPingPong", 0.0, 1.0, 0.0),
    ("satDrive", 0.0, 1.0, 0.0),
    ("satMix", 0.0, 1.0, 1.0),
    ("width", 0.0, 2.0, 1.0),
    ("modKind", 0.0, 3.0, 0.0),
    ("modRate", 0.05, 10.0, 0.8),
    ("modDepth", 0.0, 1.0, 0.5),
    ("modMix", 0.0, 1.0, 0.5),
    ("wow", 0.0, 1.0, 0.0),
    ("vinylNoise", 0.0, 1.0, 0.0),
    ("reverseMix", 0.0, 1.0, 0.0),
    ("reverseMs", 100.0, 2000.0, 600.0),
    ("glitchRate", 0.0, 4.0, 0.0),
    ("glitchMs", 20.0, 500.0, 120.0),
    ("tapeStopOnPause", 0.0, 1.0, 0.0),
    ("tapeStopSecs", 0.2, 3.0, 0.9),
];

/// Index of each [`FX`] entry.
pub mod fx_id {
    pub const DELAY_MS: usize = 0;
    pub const DELAY_FEEDBACK: usize = 1;
    pub const DELAY_MIX: usize = 2;
    pub const DELAY_PINGPONG: usize = 3;
    pub const SAT_DRIVE: usize = 4;
    pub const SAT_MIX: usize = 5;
    pub const WIDTH: usize = 6;
    pub const MOD_KIND: usize = 7;
    pub const MOD_RATE: usize = 8;
    pub const MOD_DEPTH: usize = 9;
    pub const MOD_MIX: usize = 10;
    pub const WOW: usize = 11;
    pub const VINYL_NOISE: usize = 12;
    pub const REVERSE_MIX: usize = 13;
    pub const REVERSE_MS: usize = 14;
    pub const GLITCH_RATE: usize = 15;
    pub const GLITCH_MS: usize = 16;
    pub const TAPE_STOP_ON_PAUSE: usize = 17;
    pub const TAPE_STOP_SECS: usize = 18;
}

pub const MIN_SPEED: f32 = 0.5;
pub const MAX_SPEED: f32 = 2.0;

/// Every user-adjustable value the renderer reads. Setters clamp to safe ranges.
#[derive(Debug)]
pub struct Params {
    speed: AtomicF32,
    semitones: AtomicF32,
    preserve_pitch: AtomicBool,
    volume: AtomicF32,
    muted: AtomicBool,
    gain_db: AtomicF32,
    balance: AtomicF32,
    normalize: AtomicBool,
    eq_enabled: AtomicBool,
    eq: [AtomicF32; 10],
    bass_db: AtomicF32,
    treble_db: AtomicF32,
    reverb_mix: AtomicF32,
    reverb_size: AtomicF32,
    autopan_rate: AtomicF32,
    autopan_depth: AtomicF32,
    lowpass_hz: AtomicF32,
    highpass_hz: AtomicF32,
    /// "Original Audio": every speed/pitch/tone/effect stage is bypassed (crossfaded, not cut).
    bypass: AtomicBool,
    /// true = parametric EQ, false = 10-band graphic EQ.
    eq_parametric: AtomicBool,
    peq: [AtomicBand; PEQ_BANDS],
    fx: [AtomicF32; 19],
    /// Lower the pre-amp by part of the largest EQ/shelf boost so boosts don't drive the limiter.
    auto_headroom: AtomicBool,
    /// Bumped whenever a filter setting changes so the renderer recomputes coefficients only then.
    pub(crate) tone_version: AtomicU32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            speed: AtomicF32::new(1.0),
            semitones: AtomicF32::new(0.0),
            preserve_pitch: AtomicBool::new(true),
            volume: AtomicF32::new(0.8),
            muted: AtomicBool::new(false),
            gain_db: AtomicF32::new(0.0),
            balance: AtomicF32::new(0.0),
            normalize: AtomicBool::new(false),
            eq_enabled: AtomicBool::new(true),
            eq: std::array::from_fn(|_| AtomicF32::zero()),
            bass_db: AtomicF32::zero(),
            treble_db: AtomicF32::zero(),
            reverb_mix: AtomicF32::zero(),
            reverb_size: AtomicF32::new(0.5),
            autopan_rate: AtomicF32::zero(),
            autopan_depth: AtomicF32::new(1.0),
            lowpass_hz: AtomicF32::new(20_000.0),
            highpass_hz: AtomicF32::new(20.0),
            bypass: AtomicBool::new(false),
            eq_parametric: AtomicBool::new(false),
            fx: std::array::from_fn(|i| AtomicF32::new(FX[i].3)),
            peq: std::array::from_fn(|i| AtomicBand {
                enabled: AtomicBool::new(true),
                kind: AtomicU32::new(match i {
                    0 => PeqKind::LowShelf as u32,
                    7 => PeqKind::HighShelf as u32,
                    _ => PeqKind::Peak as u32,
                }),
                freq: AtomicF32::new(PEQ_DEFAULT_FREQS[i]),
                gain: AtomicF32::zero(),
                q: AtomicF32::new(if i == 0 || i == 7 { 0.71 } else { 1.0 }),
            }),
            auto_headroom: AtomicBool::new(true),
            tone_version: AtomicU32::new(1),
        }
    }
}

macro_rules! getter {
    ($name:ident, f32) => {
        pub fn $name(&self) -> f32 {
            self.$name.get()
        }
    };
    ($name:ident, bool) => {
        pub fn $name(&self) -> bool {
            self.$name.load(Relaxed)
        }
    };
}

impl Params {
    getter!(speed, f32);
    getter!(semitones, f32);
    getter!(preserve_pitch, bool);
    getter!(volume, f32);
    getter!(muted, bool);
    getter!(gain_db, f32);
    getter!(balance, f32);
    getter!(normalize, bool);
    getter!(eq_enabled, bool);
    getter!(bass_db, f32);
    getter!(treble_db, f32);
    getter!(reverb_mix, f32);
    getter!(reverb_size, f32);
    getter!(autopan_rate, f32);
    getter!(autopan_depth, f32);
    getter!(lowpass_hz, f32);
    getter!(highpass_hz, f32);
    getter!(bypass, bool);
    getter!(auto_headroom, bool);
    getter!(eq_parametric, bool);

    /// A creative effect value by index (see [`fx_id`]).
    #[inline]
    pub fn fx(&self, i: usize) -> f32 {
        self.fx[i].get()
    }

    /// Set a creative effect by its [`FX`] name. Clamped; unknown names and NaN are ignored.
    /// Returns whether the name was known.
    pub fn set_fx(&self, name: &str, v: f32) -> bool {
        match FX.iter().position(|e| e.0 == name) {
            Some(i) => {
                if v.is_finite() {
                    let (_, lo, hi, _) = FX[i];
                    self.fx[i].set(v.clamp(lo, hi));
                }
                true
            }
            None => false,
        }
    }

    /// Every creative effect back to its default (off).
    pub fn reset_fx(&self) {
        for (i, e) in FX.iter().enumerate() {
            self.fx[i].set(e.3);
        }
    }

    /// Set any scalar parameter by its UI/pack name (numbers; switches as 0/1). One mapping used
    /// by the app, Audio Packs and tests. Returns whether the name was known.
    pub fn set_by_name(&self, name: &str, v: f64) -> bool {
        let f = v as f32;
        let b = v != 0.0;
        match name {
            "speed" => self.set_speed(f),
            "semitones" => self.set_semitones(f),
            "preservePitch" => self.set_preserve_pitch(b),
            "volume" => self.set_volume(f),
            "muted" => self.set_muted(b),
            "gainDb" => self.set_gain_db(f),
            "balance" => self.set_balance(f),
            "normalize" => self.set_normalize(b),
            "eqEnabled" => self.set_eq_enabled(b),
            "bassDb" => self.set_bass_db(f),
            "trebleDb" => self.set_treble_db(f),
            "reverbMix" => self.set_reverb_mix(f),
            "reverbSize" => self.set_reverb_size(f),
            "autopanRate" => self.set_autopan_rate(f),
            "autopanDepth" => self.set_autopan_depth(f),
            "lowpassHz" => self.set_lowpass_hz(f),
            "highpassHz" => self.set_highpass_hz(f),
            "bypass" => self.set_bypass(b),
            "autoHeadroom" => self.set_auto_headroom(b),
            "eqParametric" => self.set_eq_parametric(b),
            other => return self.set_fx(other, f),
        }
        true
    }

    pub fn set_eq_parametric(&self, v: bool) {
        self.eq_parametric.store(v, Relaxed);
        self.bump();
    }

    pub fn peq_band(&self, i: usize) -> PeqBand {
        let b = &self.peq[i.min(PEQ_BANDS - 1)];
        PeqBand {
            enabled: b.enabled.load(Relaxed),
            kind: PeqKind::from_u32(b.kind.load(Relaxed)),
            freq: b.freq.get(),
            gain_db: b.gain.get(),
            q: b.q.get(),
        }
    }

    /// Set one parametric band. Values are clamped: 20 Hz–20 kHz, ±18 dB, Q 0.1–10.
    pub fn set_peq_band(&self, i: usize, band: PeqBand) {
        if i >= PEQ_BANDS {
            return;
        }
        let b = &self.peq[i];
        b.enabled.store(band.enabled, Relaxed);
        b.kind.store(band.kind as u32, Relaxed);
        if band.freq.is_finite() {
            b.freq.set(band.freq.clamp(20.0, 20_000.0));
        }
        if band.gain_db.is_finite() {
            b.gain.set(band.gain_db.clamp(-PEQ_MAX_DB, PEQ_MAX_DB));
        }
        if band.q.is_finite() {
            b.q.set(band.q.clamp(0.1, 10.0));
        }
        self.bump();
    }

    /// Toggle "Original Audio" (DSP bypass). Source audio is never modified either way.
    pub fn set_bypass(&self, v: bool) {
        self.bypass.store(v, Relaxed);
        self.bump();
    }
    pub fn set_auto_headroom(&self, v: bool) {
        self.auto_headroom.store(v, Relaxed);
        self.bump();
    }

    /// Largest positive boost (dB) across the shelves and active EQ bands.
    pub fn max_boost_db(&self) -> f32 {
        let mut m = self.bass_db().max(self.treble_db()).max(0.0);
        if self.eq_enabled() {
            if self.eq_parametric() {
                for i in 0..PEQ_BANDS {
                    let b = self.peq_band(i);
                    if b.enabled && b.kind.uses_gain() {
                        m = m.max(b.gain_db);
                    }
                }
            } else {
                for i in 0..10 {
                    m = m.max(self.eq_band(i));
                }
            }
        }
        m
    }

    pub fn eq_band(&self, i: usize) -> f32 {
        self.eq[i].get()
    }
    pub fn eq_bands(&self) -> [f32; 10] {
        std::array::from_fn(|i| self.eq[i].get())
    }

    fn bump(&self) {
        self.tone_version.fetch_add(1, Relaxed);
    }

    /// Playback speed, clamped to 0.5x – 2.0x. Non-finite values are ignored.
    pub fn set_speed(&self, v: f32) {
        if v.is_finite() {
            self.speed.set(v.clamp(MIN_SPEED, MAX_SPEED));
        }
    }
    /// Independent pitch shift in semitones, clamped to ±12.
    pub fn set_semitones(&self, v: f32) {
        if v.is_finite() {
            self.semitones.set(v.clamp(-12.0, 12.0));
        }
    }
    pub fn set_preserve_pitch(&self, v: bool) {
        self.preserve_pitch.store(v, Relaxed);
    }
    /// Master volume 0..1 (perceptual curve applied in the renderer).
    pub fn set_volume(&self, v: f32) {
        if v.is_finite() {
            self.volume.set(v.clamp(0.0, 1.0));
        }
    }
    pub fn set_muted(&self, v: bool) {
        self.muted.store(v, Relaxed);
    }
    /// Pre-amp gain in dB, ±12.
    pub fn set_gain_db(&self, v: f32) {
        if v.is_finite() {
            self.gain_db.set(v.clamp(-12.0, 12.0));
        }
    }
    /// Stereo balance -1 (left) .. 1 (right).
    pub fn set_balance(&self, v: f32) {
        if v.is_finite() {
            self.balance.set(v.clamp(-1.0, 1.0));
        }
    }
    pub fn set_normalize(&self, v: bool) {
        self.normalize.store(v, Relaxed);
    }
    pub fn set_eq_enabled(&self, v: bool) {
        self.eq_enabled.store(v, Relaxed);
        self.bump();
    }
    /// One graphic-EQ band in dB, ±12.
    pub fn set_eq_band(&self, i: usize, db: f32) {
        if i < 10 && db.is_finite() {
            self.eq[i].set(db.clamp(-12.0, 12.0));
            self.bump();
        }
    }
    pub fn set_bass_db(&self, v: f32) {
        if v.is_finite() {
            self.bass_db.set(v.clamp(-12.0, 12.0));
            self.bump();
        }
    }
    pub fn set_treble_db(&self, v: f32) {
        if v.is_finite() {
            self.treble_db.set(v.clamp(-12.0, 12.0));
            self.bump();
        }
    }
    /// Reverb wet amount 0..1.
    pub fn set_reverb_mix(&self, v: f32) {
        if v.is_finite() {
            self.reverb_mix.set(v.clamp(0.0, 1.0));
        }
    }
    /// "8D" auto-pan speed in Hz (0 = off), up to 2 Hz.
    pub fn set_autopan_rate(&self, v: f32) {
        if v.is_finite() {
            self.autopan_rate.set(v.clamp(0.0, 2.0));
        }
    }
    /// Auto-pan width 0..1.
    pub fn set_autopan_depth(&self, v: f32) {
        if v.is_finite() {
            self.autopan_depth.set(v.clamp(0.0, 1.0));
        }
    }
    /// Low-pass ("muffled / underwater") cutoff; 20 kHz = off.
    pub fn set_lowpass_hz(&self, v: f32) {
        if v.is_finite() {
            self.lowpass_hz.set(v.clamp(200.0, 20_000.0));
            self.bump();
        }
    }
    /// High-pass ("phone / radio") cutoff; 20 Hz = off.
    pub fn set_highpass_hz(&self, v: f32) {
        if v.is_finite() {
            self.highpass_hz.set(v.clamp(20.0, 2_000.0));
            self.bump();
        }
    }
    /// Reverb room size 0..1.
    pub fn set_reverb_size(&self, v: f32) {
        if v.is_finite() {
            self.reverb_size.set(v.clamp(0.0, 1.0));
            self.bump();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_and_ignores_nan() {
        let p = Params::default();
        p.set_speed(5.0);
        assert_eq!(p.speed(), 2.0);
        p.set_speed(0.1);
        assert_eq!(p.speed(), 0.5);
        p.set_speed(f32::NAN);
        assert_eq!(p.speed(), 0.5);
        p.set_eq_band(3, 40.0);
        assert_eq!(p.eq_band(3), 12.0);
    }
}
