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
            for i in 0..10 {
                m = m.max(self.eq_band(i));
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
