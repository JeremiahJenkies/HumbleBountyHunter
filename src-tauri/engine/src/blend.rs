//! Blending one song into the next. [`plan`] listens to the end of one song and the start of the
//! other and decides where they overlap, lining up their beats when both have a steady one.
//! `Incoming` then plays the second song into the first, on the decoder thread: the audio thread
//! only ever sees one ordinary stream.

use std::path::Path;

use crate::features::{envelope, Envelope};
use crate::resample::Resampler;
use crate::source::{Read, Source};
use crate::EngineError;

/// Seconds the incoming song takes to drift back to its own tempo once it is alone.
const SETTLE_SECS: f64 = 6.0;
/// The most a song's tempo is changed to meet the other one.
const MAX_BEND: f64 = 0.08;

/// Where and how two songs overlap. Times are song seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blend {
    /// Where the overlap starts in the song that is ending.
    pub out_at: f64,
    /// Where the next song comes in.
    pub in_at: f64,
    /// Length of the overlap, in seconds of the ending song.
    pub secs: f64,
    /// Speed of the incoming song during the overlap (1 = its own).
    pub rate: f64,
    /// The beats line up, so the bass is handed over in one go instead of doubling.
    pub beats: bool,
    /// Level of the incoming song relative to the ending one when volume is being evened out.
    pub gain: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Wanted overlap in seconds.
    pub secs: f64,
    /// Measured tempos. Without both (or with `None`) the songs simply crossfade.
    pub bpm: Option<(f64, f64)>,
    /// Leave the first song here rather than at its end.
    pub leave_at: Option<f64>,
    /// Join the second song here rather than at its start.
    pub join_at: Option<f64>,
}

/// Speed that brings tempo `b` to tempo `a`, treating half and double time as the same.
pub fn tempo_ratio(a: f64, b: f64) -> f64 {
    let l = (a / b).log2();
    2f64.powf(l - l.round())
}

/// A beat grid: one beat time and the time between beats.
pub(crate) fn grid(e: &Envelope, bpm: f64) -> Option<(f64, f64)> {
    let n = e.flux.len() as f64;
    let at = |f: f64| {
        let i = f as usize;
        let w = (f - i as f64) as f32;
        e.flux.get(i).zip(e.flux.get(i + 1)).map_or(0.0, |(a, b)| a + (b - a) * w)
    };
    let mean = e.flux.iter().sum::<f32>() / e.flux.len().max(1) as f32;
    let mut best = (0f32, 0.0, 0.0);
    // The measured tempo is an average over the song: look a little around it.
    for k in -8i32..=8 {
        let p = 60.0 / bpm * (1.0 + k as f64 * 0.001) * e.fps;
        let steps = (p * 2.0) as usize;
        for s in 0..steps {
            let t0 = s as f64 * p / steps as f64;
            let (mut sum, mut c, mut f) = (0f32, 0u32, t0);
            while f < n - 1.0 {
                sum += at(f);
                c += 1;
                f += p;
            }
            if c >= 6 && sum / c as f32 > best.0 {
                best = (sum / c as f32, t0, p);
            }
        }
    }
    (best.0 > mean * 1.6).then(|| (e.start + best.1 / e.fps, best.2 / e.fps))
}

/// Decide how `a` runs into `b`. `None` when the songs are too short to overlap.
pub fn plan(a: &Path, b: &Path, o: Options) -> Result<Option<Blend>, EngineError> {
    let (da, db) = (song_secs(a)?, song_secs(b)?);
    let leave = o.leave_at.unwrap_or(da).min(da);
    let join = o.join_at.unwrap_or(0.0).clamp(0.0, db);
    let secs = o.secs.min(leave * 0.4).min((db - join) * 0.4);
    if !(secs >= 0.5) {
        return Ok(None);
    }
    // Silence at the end of one song and the start of the next isn't worth blending.
    let tail = envelope(a, (leave - secs - 32.0).max(0.0), leave)?;
    let head = envelope(b, join, join + secs + 24.0)?;
    let end = if o.leave_at.is_some() { leave } else { tail.last_sound().unwrap_or(leave).min(leave) };
    let start = if o.join_at.is_some() { join } else { head.first_sound().unwrap_or(join).min(join + 4.0) };
    let secs = secs.min(end * 0.4);
    let plain = Blend { out_at: (end - secs).max(0.0), in_at: start, secs, rate: 1.0, beats: false, gain: 1.0 };
    if secs < 0.5 {
        return Ok(None);
    }
    let Some((ba, bb)) = o.bpm.filter(|(x, y)| *x > 30.0 && *y > 30.0) else { return Ok(Some(plain)) };
    if (tempo_ratio(ba, bb) - 1.0).abs() > MAX_BEND {
        return Ok(Some(plain));
    }
    let Some(((ta, pa), (tb, pb))) = grid(&tail, ba).zip(grid(&head, bb)) else { return Ok(Some(plain)) };
    let rate = tempo_ratio(1.0 / pa, 1.0 / pb);
    // Whole bars, as long as they fit.
    let bars = (secs / (pa * 4.0)).round().max(1.0);
    let len = bars * 4.0 * pa;
    if len > end * 0.5 || len > (db - start) * 0.5 {
        return Ok(Some(plain));
    }
    let out_at = ta + ((end - len - ta) / pa).floor() * pa;
    let in_at = tb + ((start - tb) / pb - 0.05).ceil().max(0.0) * pb;
    if out_at <= 0.0 {
        return Ok(Some(plain));
    }
    Ok(Some(Blend { out_at, in_at, secs: len, rate, beats: true, gain: 1.0 }))
}

fn song_secs(p: &Path) -> Result<f64, EngineError> {
    let s = Source::open(p)?;
    if let Some(d) = s.duration_secs() {
        return Ok(d);
    }
    let (mut s, mut buf, mut n) = (s, Vec::new(), 0u64);
    while let Read::Data = s.read(&mut buf)? {
        n += buf.len() as u64 / 2;
        buf.clear();
    }
    Ok(n as f64 / s.rate as f64)
}

/// The song coming in, resampled to the ending song's rate and tempo while they overlap.
pub(crate) struct Incoming {
    src: Source,
    rs: Resampler,
    /// Decoded frames kept from `base` on, so playback can carry on from the exact same frame.
    raw: Vec<f32>,
    base: u64,
    /// Frames of `raw` already in the resampler.
    fed: usize,
    ended: bool,
    eof_sent: bool,
    /// Source frame and resampler position the two started from.
    origin: (u64, f64),
    out_rate: u32,
    pub blend: Blend,
    /// Output frames made so far, and how many the overlap has.
    pub done: u64,
    pub overlap: u64,
    low: [[f32; 2]; 2],
    low_k: f32,
}

impl Incoming {
    pub fn open(path: &Path, blend: Blend, out_rate: u32) -> Result<Self, EngineError> {
        let mut src = Source::open(path)?;
        let from = (blend.in_at.max(0.0) * src.rate as f64).round() as u64;
        if from > 0 {
            src.seek(from)?;
        }
        let mut rs = Resampler::new(8192);
        rs.begin_segment(0, src.rate, 0.0, None);
        let origin = (from, rs.position());
        let overlap = (blend.secs * out_rate as f64).round().max(1.0) as u64;
        let low_k = 1.0 - (-2.0 * std::f32::consts::PI * 160.0 / out_rate as f32).exp();
        Ok(Self { src, rs, raw: Vec::new(), base: from, fed: 0, ended: false, eof_sent: false, origin, out_rate, blend, done: 0, overlap, low: [[0.0; 2]; 2], low_k })
    }

    fn settle(&self) -> u64 {
        if (self.blend.rate - 1.0).abs() < 1e-4 { 0 } else { (SETTLE_SECS * self.out_rate as f64) as u64 }
    }
    /// Output frames until this song plays by itself at its own speed.
    pub fn total(&self) -> u64 {
        self.overlap + self.settle()
    }
    /// The frame where the new song becomes the one that is playing.
    pub fn switch(&self) -> u64 {
        self.overlap / 2
    }
    fn frame(&self) -> f64 {
        self.origin.0 as f64 + self.rs.position() - self.origin.1
    }
    /// Song position of the next frame.
    pub fn secs(&self) -> f64 {
        self.frame() / self.src.rate as f64
    }
    pub fn duration(&self) -> Option<f64> {
        self.src.duration_secs()
    }

    /// Append `n` frames of the song at its current speed.
    pub fn produce(&mut self, n: usize, out: &mut Vec<f32>) -> Result<(), EngineError> {
        let conv = self.src.rate as f64 / self.out_rate as f64;
        let bend = if self.done < self.overlap {
            self.blend.rate
        } else {
            let x = (self.done - self.overlap) as f64 / self.settle().max(1) as f64;
            self.blend.rate + (1.0 - self.blend.rate) * x.min(1.0)
        };
        let mut ratio = conv * bend;
        if self.done + n as u64 >= self.total() {
            // Land on a whole frame, so the song continues from there without a step.
            let p = self.frame();
            ratio = (((p + n as f64 * ratio).round() - p) / n as f64).max(1e-3);
        }
        let start = out.len();
        out.resize(start + n * 2, 0.0);
        let mut at = 0;
        while at < n {
            let can = self.rs.available(ratio).min(n - at).min(1024);
            if can > 0 {
                let s = start + at * 2;
                self.rs.produce(ratio, &mut out[s..s + can * 2], |_, _, _| {});
                at += can;
                continue;
            }
            while !self.ended && self.raw.len() / 2 <= self.fed {
                if !matches!(self.src.read(&mut self.raw)?, Read::Data) {
                    self.ended = true;
                }
            }
            let take = (self.raw.len() / 2 - self.fed).min(self.rs.space());
            if take > 0 {
                self.rs.push(&self.raw[self.fed * 2..(self.fed + take) * 2]);
                self.fed += take;
            } else if self.ended && !self.eof_sent {
                self.rs.set_eof();
                self.eof_sent = true;
            } else {
                break;
            }
        }
        self.done += n as u64;
        // Forget what has been played.
        let gone = ((self.frame().floor() as u64).saturating_sub(self.base) as usize).min(self.fed);
        if gone > 16_384 {
            self.raw.drain(..gone * 2);
            self.base += gone as u64;
            self.fed -= gone;
        }
        Ok(())
    }

    /// Mix the ending song `a` into `b` (both the same length), `at` frames into the overlap.
    /// `after` = the new song already counts as the one playing, so levels are relative to it.
    pub fn mix(&mut self, a: &[f32], b: &mut [f32], at: u64, after: bool) {
        use std::f32::consts::FRAC_PI_2;
        let g = self.blend.gain.max(0.01);
        let (ka, kb) = if after { (1.0 / g, 1.0) } else { (1.0, g) };
        for (i, f) in b.chunks_exact_mut(2).enumerate() {
            let x = ((at + i as u64) as f32 / self.overlap as f32).min(1.0);
            let (gb, ga) = (x * FRAC_PI_2).sin_cos();
            // With the beats together, two basslines at once sound muddy: swap them quickly.
            let (lb, la) = if self.blend.beats {
                let y = ((x - 0.42) / 0.16).clamp(0.0, 1.0);
                (y * y * (3.0 - 2.0 * y) * FRAC_PI_2).sin_cos()
            } else {
                (gb, ga)
            };
            for c in 0..2 {
                let av = a.get(i * 2 + c).copied().unwrap_or(0.0);
                let bv = f[c];
                self.low[0][c] += (av - self.low[0][c]) * self.low_k;
                self.low[1][c] += (bv - self.low[1][c]) * self.low_k;
                let (l0, l1) = (self.low[0][c], self.low[1][c]);
                // Bands rejoin their song's own gain at the ends, where only one is heard.
                f[c] = ka * (l0 * la + (av - l0) * ga) + kb * (l1 * lb + (bv - l1) * gb);
            }
        }
    }

    /// Carry on as an ordinary song: the source, the frame it is at, and what is decoded ahead.
    pub fn finish(mut self) -> (Source, u64, Vec<f32>, bool) {
        let f = self.frame().round() as u64;
        let skip = ((f.saturating_sub(self.base)) as usize * 2).min(self.raw.len());
        self.raw.drain(..skip);
        (self.src, f, self.raw, self.ended)
    }
}
