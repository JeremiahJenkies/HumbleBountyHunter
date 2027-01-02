//! Several songs, or parts of them, drawn into one: each part plays through its own copy of the
//! engine at its own speed, and the sum goes through one true-peak limiter. Faster than real
//! time, and only the parts sounding at that moment are open.

use std::path::PathBuf;

use crate::dsp::{db_to_lin, Limiter};
use crate::{EngineError, EngineEvent, LoadRequest, OfflinePlayer};

const BLOCK: usize = 480;

#[derive(Clone, Debug)]
pub struct Part {
    pub path: PathBuf,
    /// The stretch of the song to use, in song seconds.
    pub from: f64,
    pub to: f64,
    pub speed: f32,
    pub keep_pitch: bool,
    /// Measured loudness, so loud and quiet songs sit together.
    pub loudness: Option<f32>,
    pub gain_db: f32,
    /// Where it starts in the mix, in seconds.
    pub at: f64,
    pub fade_in: f64,
    pub fade_out: f64,
}

impl Part {
    /// Its length in the mix.
    pub fn secs(&self) -> f64 {
        (self.to - self.from).max(0.0) / self.speed.max(0.1) as f64
    }
}

struct Deck {
    player: OfflinePlayer,
    /// Rendered but not used yet.
    spare: Vec<f32>,
    ended: bool,
}

impl Deck {
    fn open(p: &Part, rate: u32) -> Result<Self, EngineError> {
        let player = OfflinePlayer::new(rate);
        player.params.set_volume(1.0);
        player.params.set_normalize(p.loudness.is_some());
        player.params.set_speed(p.speed);
        player.params.set_preserve_pitch(p.keep_pitch);
        player.load(LoadRequest { path: p.path.clone(), track: 1, start_secs: p.from, locked: false, autoplay: true, loudness: p.loudness });
        let mut d = Self { player, spare: Vec::new(), ended: false };
        // Keeping the pitch takes the stretcher a moment to start: skip that, so every part
        // begins exactly on time.
        let mut buf = [0f32; 128];
        for _ in 0..rate as usize / 64 {
            d.player.render(&mut buf);
            d.check()?;
            if d.ended || d.player.status().position > p.from + 1e-4 {
                d.spare.extend_from_slice(&buf);
                break;
            }
        }
        let lag = d.player.output_lag();
        d.take(lag)?;
        Ok(d)
    }

    fn check(&mut self) -> Result<(), EngineError> {
        for e in self.player.events() {
            match e {
                EngineEvent::Error { message, .. } => return Err(EngineError::Decode(message)),
                EngineEvent::Ended { .. } => self.ended = true,
                _ => {}
            }
        }
        Ok(())
    }

    fn take(&mut self, frames: usize) -> Result<Vec<f32>, EngineError> {
        let mut buf = [0f32; BLOCK * 2];
        while self.spare.len() < frames * 2 {
            if self.ended {
                self.spare.resize(frames * 2, 0.0);
            } else {
                self.player.render(&mut buf);
                self.spare.extend_from_slice(&buf);
                self.check()?;
            }
        }
        Ok(self.spare.drain(..frames * 2).collect())
    }
}

/// Length of the finished mix.
pub fn length(parts: &[Part]) -> f64 {
    parts.iter().map(|p| p.at + p.secs()).fold(0.0, f64::max)
}

/// Draw the mix, handing over interleaved stereo blocks and how far along it is (0–1).
pub fn render<E: From<EngineError>>(parts: &[Part], rate: u32, mut out: impl FnMut(&[f32], f32) -> Result<(), E>) -> Result<(), E> {
    let total = (length(parts) * rate as f64).round() as u64;
    let span: Vec<(u64, u64)> = parts.iter().map(|p| { let a = (p.at.max(0.0) * rate as f64).round() as u64; (a, a + (p.secs() * rate as f64).round() as u64) }).collect();
    let mut decks: Vec<Option<Deck>> = parts.iter().map(|_| None).collect();
    let mut limiter = Limiter::new(rate);
    let lag = limiter.lookahead() as u64;
    let (mut t, mut skip) = (0u64, lag as usize);
    while t < total + lag {
        let mut block = vec![0f32; BLOCK * 2];
        for (i, p) in parts.iter().enumerate() {
            let (a, b) = span[i];
            if t + BLOCK as u64 <= a || t >= b {
                if t >= b {
                    decks[i] = None;
                }
                continue;
            }
            if decks[i].is_none() {
                decks[i] = Some(Deck::open(p, rate)?);
            }
            let start = a.saturating_sub(t) as usize;
            let n = ((b - t) as usize).min(BLOCK) - start;
            let x = decks[i].as_mut().expect("deck").take(n)?;
            let g = db_to_lin(p.gain_db);
            // At least a few milliseconds each side, so no cut can click.
            let (fi, fo) = (p.fade_in.max(0.004) * rate as f64, p.fade_out.max(0.004) * rate as f64);
            for k in 0..n {
                let pos = t + (start + k) as u64;
                let edge = (((pos - a) as f64 / fi).min((b - pos) as f64 / fo)).min(1.0);
                let w = g * (edge as f32 * std::f32::consts::FRAC_PI_2).sin();
                block[(start + k) * 2] += x[k * 2] * w;
                block[(start + k) * 2 + 1] += x[k * 2 + 1] * w;
            }
        }
        limiter.begin_block();
        for f in block.chunks_exact_mut(2) {
            (f[0], f[1]) = limiter.tick(f[0], f[1]);
        }
        // The limiter looks ahead: drop its start-up silence, and stop at the exact end.
        let end = (((total + lag - t) as usize).min(BLOCK)) * 2;
        let s = (skip * 2).min(end);
        skip -= s / 2;
        t += BLOCK as u64;
        out(&block[s..end], (t as f32 / (total + lag) as f32).min(1.0))?;
    }
    Ok(())
}
