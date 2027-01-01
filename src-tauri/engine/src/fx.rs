//! Creative effects for Viral Audio / Audio Packs: saturation, tape wow, modulation (chorus,
//! flanger, tremolo), vinyl noise, grain reverse, glitch stutter, delay and stereo width.
//!
//! Runs on the audio thread after tone shaping. All buffers are allocated in [`Fx::new`] (never on
//! the audio thread), every amount is smoothed, and when the track is licence-locked or "Original
//! Audio" is on, every wet amount glides to zero so switching is click-free.

use std::f32::consts::PI;

use crate::dsp::Smooth;
use crate::params::{fx_id as id, Params};

const TWO_PI: f32 = 2.0 * PI;

/// Fractional-delay line (linear interpolation), one channel.
struct Line {
    buf: Vec<f32>,
    w: usize,
}

impl Line {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(4)], w: 0 }
    }
    #[inline]
    fn push(&mut self, x: f32) {
        self.buf[self.w] = x;
        self.w += 1;
        if self.w == self.buf.len() {
            self.w = 0;
        }
    }
    /// Sample `d` frames behind the most recent write (d >= 1).
    #[inline]
    fn read(&self, d: f32) -> f32 {
        let n = self.buf.len();
        let d = d.clamp(1.0, (n - 2) as f32);
        let i = d.floor();
        let frac = d - i;
        let a = (self.w + n - i as usize) % n;
        let b = (a + n - 1) % n;
        self.buf[a] + (self.buf[b] - self.buf[a]) * frac
    }
    #[inline]
    fn at(&self, back: usize) -> f32 {
        let n = self.buf.len();
        self.buf[(self.w + n - 1 - back % n) % n]
    }
    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

/// The long recordings behind echo, reverse and glitch: about 3.5 MB at 48 kHz, so they only exist
/// while one of those effects is in use. Allocated and freed by the decoder thread.
pub(crate) struct Tapes {
    rate: u32,
    rev: [Line; 2],
    glitch: [Line; 2],
    delay: [Line; 2],
}

impl Tapes {
    pub(crate) fn new(rate: u32) -> Box<Self> {
        let pair = |s: f32| [(); 2].map(|_| Line::new((s * rate as f32) as usize + 8));
        Box::new(Self { rate, rev: pair(4.2), glitch: pair(3.2), delay: pair(1.6) })
    }
}

/// tanh saturation with first-order antiderivative anti-aliasing (ADAA): far less aliasing
/// than plain tanh without oversampling.
#[derive(Default, Clone, Copy)]
struct Adaa {
    x1: f32,
    f1: f32,
}

#[inline]
fn log_cosh(x: f32) -> f32 {
    let a = x.abs();
    a + (-2.0 * a).exp().ln_1p() - std::f32::consts::LN_2
}

impl Adaa {
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let f = log_cosh(x);
        let d = x - self.x1;
        let y = if d.abs() < 1e-4 { (0.5 * (x + self.x1)).tanh() } else { (f - self.f1) / d };
        self.x1 = x;
        self.f1 = f;
        y
    }
}

/// Small xorshift RNG: deterministic, allocation-free.
struct Rng(u32);
impl Rng {
    #[inline]
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32).clamp(0.0, 1.0)
    }
}

/// Per-block targets read from [`Params`].
#[derive(Default, Clone, Copy)]
struct Targets {
    drive: f32,
    sat_mix: f32,
    width: f32,
    mod_mix: f32,
    mod_depth: f32,
    trem: f32,
    mod_step: f32,
    wow: f32,
    noise: f32,
    rev: f32,
    rev_len: usize,
    glitch_rate: f32,
    glitch_ms: f32,
    glitch: f32,
    delay: f32,
    fb: f32,
    dtime: f32,
    pingpong: bool,
}

struct Glitch {
    active: bool,
    start: usize, // frames back from the write head when the stutter began
    len: usize,
    idx: usize,
    repeats: u32,
}

pub struct Fx {
    rate: f32,
    // smoothed amounts
    sat_drive: Smooth,
    sat_mix: Smooth,
    width: Smooth,
    mod_mix: Smooth,
    mod_depth: Smooth,
    trem_depth: Smooth,
    wow: Smooth,
    wow_mix: Smooth,
    noise: Smooth,
    rev_mix: Smooth,
    glitch_mix: Smooth,
    delay_mix: Smooth,
    delay_fb: Smooth,
    delay_time: Smooth,
    // state
    sat: [Adaa; 2],
    wow_line: [Line; 2],
    wow_phase: [f32; 2],
    mod_line: [Line; 2],
    mod_phase: f32,
    mod_kind: u32,
    crackle: f32,
    hiss_lp: [f32; 2],
    rng: Rng,
    /// None until an effect needs it (see [`Tapes`]).
    tapes: Option<Box<Tapes>>,
    /// Frames recorded since the tapes arrived: reverse and glitch wait until there is enough.
    recorded: usize,
    /// Frames since a tape effect was last audible.
    unused: usize,
    rev_len: usize,
    rev_pos: usize,
    glitch: Glitch,
    delay_damp: [f32; 2],
    t: Targets,
    fade_n: usize,
    /// Whether any stage is audible (lets the renderer skip the whole block cheaply).
    pub active: bool,
}

fn sm(v: f32, ms: f32, rate: u32) -> Smooth {
    Smooth::new(v, ms, rate)
}

impl Fx {
    pub fn new(rate: u32) -> Self {
        let r = rate as f32;
        let secs = |s: f32| (s * r) as usize + 8;
        Self {
            rate: r,
            sat_drive: sm(0.0, 60.0, rate),
            sat_mix: sm(0.0, 60.0, rate),
            width: sm(1.0, 60.0, rate),
            mod_mix: sm(0.0, 60.0, rate),
            mod_depth: sm(0.0, 120.0, rate),
            trem_depth: sm(0.0, 60.0, rate),
            wow: sm(0.0, 200.0, rate),
            wow_mix: sm(0.0, 30.0, rate),
            noise: sm(0.0, 80.0, rate),
            rev_mix: sm(0.0, 60.0, rate),
            glitch_mix: sm(0.0, 30.0, rate),
            delay_mix: sm(0.0, 60.0, rate),
            delay_fb: sm(0.0, 60.0, rate),
            delay_time: sm(secs(0.35) as f32, 250.0, rate),
            sat: [Adaa::default(); 2],
            wow_line: [Line::new(secs(0.03)), Line::new(secs(0.03))],
            wow_phase: [0.0, 0.0],
            mod_line: [Line::new(secs(0.05)), Line::new(secs(0.05))],
            mod_phase: 0.0,
            mod_kind: 0,
            crackle: 0.0,
            hiss_lp: [0.0; 2],
            rng: Rng(0x9E37_79B9),
            tapes: None,
            recorded: 0,
            unused: 0,
            rev_len: secs(0.6),
            rev_pos: 0,
            glitch: Glitch { active: false, start: 0, len: 1, idx: 0, repeats: 0 },
            delay_damp: [0.0; 2],
            t: Targets { width: 1.0, rev_len: secs(0.6), ..Default::default() },
            fade_n: (0.004 * r) as usize,
            active: false,
        }
    }

    /// Clear tails (seek / new track) so old audio never leaks into new.
    pub fn reset(&mut self) {
        for l in self.mod_line.iter_mut().chain(self.wow_line.iter_mut()) {
            l.clear();
        }
        if let Some(t) = &mut self.tapes {
            t.delay.iter_mut().for_each(Line::clear);
        }
        self.glitch.active = false;
        self.delay_damp = [0.0; 2];
    }

    #[cfg(test)]
    pub(crate) fn has_tapes(&self) -> bool {
        self.tapes.is_some()
    }

    /// Echo, reverse or glitch is switched on but has no tapes yet.
    pub(crate) fn wants_tapes(&self, p: &Params, neutral: bool) -> bool {
        self.tapes.is_none() && !neutral && (p.fx(id::REVERSE_MIX) > 0.0 || p.fx(id::GLITCH_RATE) > 0.0 || p.fx(id::DELAY_MIX) > 0.0)
    }

    /// Returns the tapes when they don't fit (made for another rate, or already present).
    pub(crate) fn give_tapes(&mut self, t: Box<Tapes>) -> Option<Box<Tapes>> {
        if self.tapes.is_some() || t.rate as f32 != self.rate {
            return Some(t);
        }
        self.tapes = Some(t);
        self.recorded = 0;
        self.unused = 0;
        None
    }

    /// Time passed without this stage running.
    pub(crate) fn idle(&mut self, frames: usize) {
        self.unused = self.unused.saturating_add(frames);
        self.recorded = 0;
    }

    /// Hand the tapes back once no effect has used them for 20 seconds.
    pub(crate) fn take_unused_tapes(&mut self) -> Option<Box<Tapes>> {
        if self.unused as f32 > 20.0 * self.rate {
            self.unused = 0;
            return self.tapes.take();
        }
        None
    }

    /// Read the targets for the next block. `neutral` = Original Audio / licence-locked.
    pub fn begin_block(&mut self, p: &Params, neutral: bool) {
        let on = |v: f32| if neutral { 0.0 } else { v };
        let kind = p.fx(id::MOD_KIND).round() as u32;
        let drive = on(p.fx(id::SAT_DRIVE));
        let rev_len = ((p.fx(id::REVERSE_MS) * 0.001 * self.rate) as usize).clamp(256, (2.0 * self.rate) as usize);
        let glitch_len = (p.fx(id::GLITCH_MS) * 0.001 * self.rate) as usize + 2 * self.fade_n + 2;
        let has = self.tapes.is_some();
        let tape = |v: f32, ready: bool| if has && ready { on(v) } else { 0.0 };
        let glitch_rate = tape(p.fx(id::GLITCH_RATE), self.recorded > glitch_len);
        let t = Targets {
            drive,
            sat_mix: if drive > 0.0 { p.fx(id::SAT_MIX) } else { 0.0 },
            width: if neutral { 1.0 } else { p.fx(id::WIDTH) },
            mod_mix: if (1..=2).contains(&kind) { on(p.fx(id::MOD_MIX)) } else { 0.0 },
            mod_depth: on(p.fx(id::MOD_DEPTH)),
            trem: if kind == 3 { on(p.fx(id::MOD_DEPTH)) } else { 0.0 },
            mod_step: TWO_PI * p.fx(id::MOD_RATE) / self.rate,
            wow: on(p.fx(id::WOW)),
            noise: on(p.fx(id::VINYL_NOISE)),
            rev: tape(p.fx(id::REVERSE_MIX), self.recorded > 2 * rev_len),
            rev_len,
            glitch_rate,
            glitch_ms: p.fx(id::GLITCH_MS),
            glitch: if glitch_rate > 0.0 { 1.0 } else { 0.0 },
            delay: tape(p.fx(id::DELAY_MIX), true),
            fb: p.fx(id::DELAY_FEEDBACK),
            dtime: p.fx(id::DELAY_MS) * 0.001 * self.rate,
            pingpong: p.fx(id::DELAY_PINGPONG) > 0.5,
        };
        // Switch chorus/flanger type only while the modulation is silent.
        if kind != self.mod_kind && self.mod_mix.value < 1e-3 {
            self.mod_kind = kind;
        }
        let busy = t.drive > 0.0
            || (t.width - 1.0).abs() > 1e-3
            || t.mod_mix > 0.0
            || t.trem > 0.0
            || t.wow > 0.0
            || t.noise > 0.0
            || t.rev > 0.0
            || t.glitch > 0.0
            || t.delay > 0.0;
        let tails = self.sat_mix.value > 1e-4
            || (self.width.value - 1.0).abs() > 1e-4
            || self.mod_mix.value > 1e-4
            || self.trem_depth.value > 1e-4
            || self.wow_mix.value > 1e-4
            || self.noise.value > 1e-4
            || self.rev_mix.value > 1e-4
            || self.glitch_mix.value > 1e-4
            || self.delay_mix.value > 1e-4
            || self.delay_damp[0].abs() + self.delay_damp[1].abs() > 1e-5;
        self.active = busy || tails;
        let wanted = !neutral && (p.fx(id::REVERSE_MIX) > 0.0 || p.fx(id::GLITCH_RATE) > 0.0 || p.fx(id::DELAY_MIX) > 0.0);
        let sounding = self.rev_mix.value > 1e-4 || self.glitch_mix.value > 1e-4 || self.delay_mix.value > 1e-4 || self.delay_damp[0].abs() + self.delay_damp[1].abs() > 1e-5;
        if wanted || sounding {
            self.unused = 0;
        }
        // Reverse and glitch first need something recorded.
        self.active |= wanted && has;
        self.t = t;
    }

    /// Process one stereo frame. Call [`Fx::begin_block`] once per block first.
    #[inline]
    pub fn tick(&mut self, mut l: f32, mut rr: f32) -> (f32, f32) {
        if !self.active {
            // Keep recording so effects start with real audio, not silence.
            if let Some(tp) = &mut self.tapes {
                tp.rev[0].push(l);
                tp.rev[1].push(rr);
                tp.glitch[0].push(l);
                tp.glitch[1].push(rr);
                self.recorded += 1;
                self.unused += 1;
            }
            self.wow_line[0].push(l);
            self.wow_line[1].push(rr);
            self.mod_line[0].push(l);
            self.mod_line[1].push(rr);
            return (l, rr);
        }
        let t = self.t;
        let r = self.rate;
        let fade_n = self.fade_n;
        {

            // --- Saturation (tape / tube warmth)
            let drive = self.sat_drive.next(t.drive);
            let smix = self.sat_mix.next(t.sat_mix);
            if smix > 1e-5 {
                let g = 1.0 + 9.0 * drive * drive;
                let comp = 1.0 / g.sqrt();
                let wl = self.sat[0].tick(l * g) * comp;
                let wr = self.sat[1].tick(rr * g) * comp;
                l += (wl - l) * smix;
                rr += (wr - rr) * smix;
            }

            // --- Tape wow & flutter (pitch wobble through a modulated delay)
            let wow = self.wow.next(t.wow);
            self.wow_line[0].push(l);
            self.wow_line[1].push(rr);
            let wmix = self.wow_mix.next(if t.wow > 0.0 { 1.0 } else { 0.0 });
            if wmix > 1e-5 {
                let mut d = [0.0f32; 2];
                for (ch, dd) in d.iter_mut().enumerate() {
                    self.wow_phase[ch] = (self.wow_phase[ch] + TWO_PI * if ch == 0 { 0.55 } else { 0.57 } / r) % TWO_PI;
                    let flutter = (self.wow_phase[ch] * 11.0).sin();
                    *dd = (0.006 + wow * 0.004 * (0.8 * self.wow_phase[ch].sin() + 0.2 * flutter)) * r;
                }
                // Crossfaded in/out so the small delay never jumps audibly.
                l += (self.wow_line[0].read(d[0].max(1.0)) - l) * wmix;
                rr += (self.wow_line[1].read(d[1].max(1.0)) - rr) * wmix;
            }

            // --- Modulation: chorus / flanger (delay based), tremolo (amplitude)
            let mmix = self.mod_mix.next(t.mod_mix);
            let mdepth = self.mod_depth.next(t.mod_depth);
            self.mod_phase = (self.mod_phase + t.mod_step) % TWO_PI;
            if mmix > 1e-5 {
                let (base, span, fb) = if self.mod_kind == 2 { (0.0015, 0.0025, 0.55) } else { (0.012, 0.008, 0.0) };
                let dl = (base + span * mdepth * 0.5 * (1.0 + self.mod_phase.sin())) * r;
                let dr = (base + span * mdepth * 0.5 * (1.0 + (self.mod_phase + PI * 0.5).sin())) * r;
                let wl = self.mod_line[0].read(dl);
                let wr = self.mod_line[1].read(dr);
                self.mod_line[0].push(l + wl * fb);
                self.mod_line[1].push(rr + wr * fb);
                l += wl * mmix * 0.7;
                rr += wr * mmix * 0.7;
            } else {
                self.mod_line[0].push(l);
                self.mod_line[1].push(rr);
            }
            let trem = self.trem_depth.next(t.trem);
            if trem > 1e-5 {
                let g = 1.0 - trem * 0.5 * (1.0 + self.mod_phase.sin());
                l *= g;
                rr *= g;
            }

            // --- Grain reverse: each recorded slice plays back reversed, windowed
            let rmix = self.rev_mix.next(t.rev);
            if let Some(tp) = &mut self.tapes {
                tp.rev[0].push(l);
                tp.rev[1].push(rr);
                self.recorded += 1;
                self.unused += 1;
            }
            self.rev_pos += 1;
            if self.rev_pos >= self.rev_len {
                self.rev_pos = 0;
                self.rev_len = t.rev_len;
            }
            if rmix > 1e-5 {
                // Position k into the current grain reads the previous grain backwards:
                // newest frame of the previous grain first.
                let k = self.rev_pos;
                let back = 2 * k; // previous grain's end is k frames back; reverse walks further back
                let win = {
                    let e = k.min(self.rev_len - 1 - k.min(self.rev_len - 1));
                    if e < fade_n { e as f32 / fade_n as f32 } else { 1.0 }
                };
                if let Some(tp) = &self.tapes {
                    let wl = tp.rev[0].at(back) * win;
                    let wr = tp.rev[1].at(back) * win;
                    l += (wl - l) * rmix;
                    rr += (wr - rr) * rmix;
                }
            }

            // --- Glitch stutter: repeat a short slice a few times at random moments
            let gmix = self.glitch_mix.next(t.glitch);
            if let Some(tp) = &mut self.tapes {
                tp.glitch[0].push(l);
                tp.glitch[1].push(rr);
            }
            if gmix > 1e-5 {
                let g = &mut self.glitch;
                if !g.active {
                    if t.glitch_rate > 0.0 && self.rng.next() < t.glitch_rate / r {
                        g.len = ((t.glitch_ms * 0.001 * r) as usize).max(2 * fade_n + 2);
                        g.start = g.len;
                        g.idx = 0;
                        g.repeats = 2 + (self.rng.next() * 3.0) as u32;
                        g.active = true;
                    }
                } else {
                    g.start += 1; // the slice drifts back as new audio is recorded
                }
                if let (true, Some(tp)) = (self.glitch.active, &self.tapes) {
                    let g = &mut self.glitch;
                    let back = g.start - g.idx;
                    let e = g.idx.min(g.len - 1 - g.idx);
                    let win = if e < fade_n { e as f32 / fade_n as f32 } else { 1.0 };
                    let sl = tp.glitch[0].at(back) * win;
                    let sr = tp.glitch[1].at(back) * win;
                    l += (sl - l) * gmix;
                    rr += (sr - rr) * gmix;
                    g.idx += 1;
                    if g.idx >= g.len {
                        g.idx = 0;
                        g.repeats = g.repeats.saturating_sub(1);
                        if g.repeats == 0 {
                            g.active = false;
                        }
                    }
                }
            } else {
                self.glitch.active = false;
            }

            // --- Vinyl: crackle + hiss
            let noise = self.noise.next(t.noise);
            if noise > 1e-5 {
                if self.rng.next() < noise * 6.0 / r {
                    self.crackle = (self.rng.next() - 0.5) * 0.5;
                }
                self.crackle *= 0.86;
                for ch in 0..2 {
                    let w = self.rng.next() - 0.5;
                    self.hiss_lp[ch] += (w - self.hiss_lp[ch]) * 0.3;
                }
                let n = noise * noise;
                l += (self.crackle + self.hiss_lp[0] * 0.02) * n;
                rr += (self.crackle * 0.8 + self.hiss_lp[1] * 0.02) * n;
            }

            // --- Delay / echo (damped feedback, optional ping-pong)
            let dmix = self.delay_mix.next(t.delay);
            let fb = self.delay_fb.next(t.fb);
            let dt = self.delay_time.next(t.dtime);
            if let Some(tp) = &mut self.tapes {
                let el = tp.delay[0].read(dt);
                let er = tp.delay[1].read(dt);
                // One-pole damping in the loop so repeats darken like a real echo.
                self.delay_damp[0] += (el - self.delay_damp[0]) * 0.45;
                self.delay_damp[1] += (er - self.delay_damp[1]) * 0.45;
                let (fl, fr) = (self.delay_damp[0] * fb, self.delay_damp[1] * fb);
                let send = if dmix > 1e-5 { 1.0 } else { 0.0 };
                if t.pingpong {
                    tp.delay[0].push((l + rr) * 0.5 * send + fr);
                    tp.delay[1].push(fl);
                } else {
                    tp.delay[0].push(l * send + fl);
                    tp.delay[1].push(rr * send + fr);
                }
                l += el * dmix;
                rr += er * dmix;
            }

            // --- Stereo width (mid/side)
            let w = self.width.next(t.width);
            if (w - 1.0).abs() > 1e-4 {
                let m = (l + rr) * 0.5;
                let s = (l - rr) * 0.5 * w;
                l = m + s;
                rr = m - s;
            }

        }
        (l, rr)
    }
}
