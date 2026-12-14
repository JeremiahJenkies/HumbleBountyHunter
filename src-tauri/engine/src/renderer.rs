//! The real-time renderer. Runs on the audio thread: never blocks, never touches the disk.
//!
//! Signal path per block:
//! decoded stereo (source rate) -> Signalsmith Stretch (time stretch + pitch + rate conversion)
//! -> LUFS normalisation & pre-amp (with automatic EQ headroom) -> bass/treble shelves
//! -> 10-band EQ -> high/low-pass -> 8D pan -> reverb -> balance -> true-peak limiter
//! -> volume -> fades -> output.
//!
//! "Original Audio" (DSP bypass) and licence-locked tracks glide every stage to neutral rather
//! than cutting it, so switching between processed and original is click-free.

use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};
use signalsmith_stretch::Stretch;

use crate::decoder::Chunk;
use crate::dsp::{db_to_lin, volume_curve, Limiter, Loudness, Reverb, Smooth};
use crate::fx::Fx;
use crate::params::fx_id;
use crate::tone::ToneChain;
use crate::params::Params;
use crate::{EngineEvent, PlayState, Shared, VizRing};

/// Processing block size in output frames. Small blocks keep parameter changes responsive.
const BLOCK: usize = 256;
/// Fade length for play/pause/seek/track switches, in milliseconds.
const FADE_MS: f32 = 12.0;
/// Filter coefficient glide time constant, in milliseconds.
const GLIDE_MS: f32 = 30.0;

/// Filters glide every this many frames (small steps: inaudible, cheap).
const GLIDE_EVERY: usize = 16;

fn glide_k(rate: u32) -> f32 {
    1.0 - (-(GLIDE_EVERY as f32) / (GLIDE_MS * 0.001 * rate as f32)).exp()
}

pub(crate) enum Ctl {
    Load { gen: u64, track: u64, locked: bool, start_secs: f64, autoplay: bool },
    Seek { gen: u64, secs: f64 },
    Play,
    Pause,
    /// Pause with a tape-stop slowdown regardless of the setting.
    TapeStop,
    Stop { gen: u64 },
    SetLocked(bool),
}

/// What to do once the current fade-out completes.
enum AfterFade {
    Nothing,
    Pause,
    Reset { gen: u64, pos: f64, play: bool },
    Stop,
}

pub struct Renderer {
    params: Arc<Params>,
    shared: Arc<Shared>,
    ctl_rx: Receiver<Ctl>,
    chunk_rx: Receiver<Chunk>,
    recycle_tx: Sender<Vec<f32>>,
    events: Sender<EngineEvent>,
    viz: Arc<VizRing>,

    out_rate: u32,
    stretch: Stretch,
    last_transpose: f32,

    gen: u64,
    track: u64,
    src_rate: u32,
    locked: bool,
    playing: bool,
    /// The decoder has delivered the end of the stream.
    eof: bool,
    /// Zero frames still to push through the stretcher to flush its tail after EOF.
    tail_left: usize,
    waiting_first_chunk: bool,

    cur: Option<Chunk>,
    cur_off: usize,
    /// Stereo input frames collected for the next stretch call.
    in_buf: Vec<f32>,
    in_frames: usize,
    in_acc: f64,
    out_buf: Vec<f32>,
    /// Source frames consumed from the current track.
    src_pos: f64,

    fade: f32,
    fade_target: f32,
    fade_step: f32,
    after_fade: AfterFade,

    speed: f32,
    semis: f32,
    vol: Smooth,
    pre: Smooth,
    bal: Smooth,
    wet: Smooth,
    norm_gain: Smooth,
    headroom: Smooth,
    loud: Loudness,
    loud_track: u64,
    limiter: Limiter,
    glide_k: f32,
    /// Effective "neutral" state (licence lock or Original Audio) the filters were designed for.
    tone_neutral: bool,

    tone_version: u32,
    tone: ToneChain,
    fx: Fx,
    /// Tape-stop speed factor (1 = normal).
    tape: f32,
    /// 0 = none, 1 = slowing to a stop, 2 = spinning back up.
    tape_mode: u8,
    /// Paused by a tape stop: resume spins up from near zero.
    tape_paused: bool,
    pan_phase: f32,
    pan_depth: Smooth,
    reverb: Reverb,
    viz_scratch: Vec<f32>,
    /// Offline mode: wait for the decoder rather than output underrun silence.
    pub(crate) blocking: bool,
}

impl Renderer {
    pub(crate) fn new(
        out_rate: u32,
        params: Arc<Params>,
        shared: Arc<Shared>,
        ctl_rx: Receiver<Ctl>,
        chunk_rx: Receiver<Chunk>,
        recycle_tx: Sender<Vec<f32>>,
        events: Sender<EngineEvent>,
        viz: Arc<VizRing>,
    ) -> Self {
        let out_rate = out_rate.max(8000);
        shared.out_rate.store(out_rate, Relaxed);
        let mut r = Self {
            stretch: Stretch::preset_default(2, out_rate),
            last_transpose: -1.0,
            params,
            shared,
            ctl_rx,
            chunk_rx,
            recycle_tx,
            events,
            viz,
            out_rate,
            gen: 0,
            track: 0,
            src_rate: out_rate,
            locked: false,
            playing: false,
            eof: true,
            tail_left: 0,
            waiting_first_chunk: false,
            cur: None,
            cur_off: 0,
            in_buf: Vec::with_capacity(BLOCK * 2 * 8),
            in_frames: 0,
            in_acc: 0.0,
            out_buf: vec![0.0; BLOCK * 2],
            src_pos: 0.0,
            fade: 0.0,
            fade_target: 0.0,
            fade_step: 1.0 / (FADE_MS * 0.001 * out_rate as f32),
            after_fade: AfterFade::Nothing,
            speed: 1.0,
            semis: 0.0,
            vol: Smooth::new(0.0, 25.0, out_rate),
            pre: Smooth::new(1.0, 40.0, out_rate),
            bal: Smooth::new(0.0, 25.0, out_rate),
            wet: Smooth::new(0.0, 40.0, out_rate),
            norm_gain: Smooth::new(1.0, 1500.0, out_rate),
            headroom: Smooth::new(1.0, 60.0, out_rate),
            loud: Loudness::new(out_rate),
            loud_track: u64::MAX,
            limiter: Limiter::new(out_rate),
            glide_k: glide_k(out_rate),
            tone_neutral: false,
            tone_version: 0,
            tone: ToneChain::default(),
            fx: Fx::new(out_rate),
            tape: 1.0,
            tape_mode: 0,
            tape_paused: false,
            pan_phase: 0.0,
            pan_depth: Smooth::new(0.0, 300.0, out_rate),
            reverb: Reverb::new(out_rate),
            viz_scratch: Vec::with_capacity(BLOCK),
            blocking: false,
        };
        r.vol.value = volume_curve(r.params.volume());
        r
    }

    pub(crate) fn shared(&self) -> Arc<Shared> {
        self.shared.clone()
    }

    pub fn out_rate(&self) -> u32 {
        self.out_rate
    }

    /// Re-target a new output sample rate (e.g. after switching device). Keeps the playhead.
    pub fn set_out_rate(&mut self, rate: u32) {
        if rate == self.out_rate || rate < 8000 {
            return;
        }
        self.out_rate = rate;
        self.shared.out_rate.store(rate, Relaxed);
        self.stretch = Stretch::preset_default(2, rate);
        self.last_transpose = -1.0;
        self.reverb = Reverb::new(rate);
        self.fade_step = 1.0 / (FADE_MS * 0.001 * rate as f32);
        self.vol = Smooth::new(self.vol.value, 25.0, rate);
        self.pre = Smooth::new(self.pre.value, 40.0, rate);
        self.bal = Smooth::new(self.bal.value, 25.0, rate);
        self.wet = Smooth::new(self.wet.value, 40.0, rate);
        self.norm_gain = Smooth::new(self.norm_gain.value, 1500.0, rate);
        self.headroom = Smooth::new(self.headroom.value, 60.0, rate);
        self.loud = Loudness::new(rate);
        self.limiter = Limiter::new(rate);
        self.glide_k = glide_k(rate);
        // Filters are redesigned for the new rate immediately (state from the old rate is useless).
        self.tone = ToneChain::default();
        self.fx = Fx::new(rate);
        self.tone_version = 0;
        self.fade = 0.0;
    }

    fn emit(&self, e: EngineEvent) {
        let _ = self.events.try_send(e);
    }

    fn set_state(&self, s: PlayState) {
        self.shared.state.store(s as u8, Relaxed);
    }

    fn handle_ctl(&mut self) {
        while let Ok(c) = self.ctl_rx.try_recv() {
            match c {
                Ctl::Load { gen, track, locked, start_secs, autoplay } => {
                    self.locked = locked;
                    self.track = track;
                    self.shared.track.store(track, Relaxed);
                    self.shared.set_pos(start_secs);
                    self.begin_fade_out(AfterFade::Reset { gen, pos: start_secs, play: autoplay });
                }
                Ctl::Seek { gen, secs } => {
                    self.shared.set_pos(secs);
                    let play = self.playing || matches!(self.after_fade, AfterFade::Reset { play: true, .. });
                    self.begin_fade_out(AfterFade::Reset { gen, pos: secs, play });
                }
                Ctl::Play => {
                    if self.tape_mode == 1 || self.tape_paused {
                        // Spin back up from wherever the tape stop got to.
                        if self.tape_paused {
                            self.tape = 0.05;
                        }
                        self.tape_paused = false;
                        self.tape_mode = 2;
                    }
                    if !self.eof || self.waiting_first_chunk || self.cur.is_some() || !self.chunk_rx.is_empty() {
                        self.playing = true;
                        if let AfterFade::Pause = self.after_fade {
                            self.after_fade = AfterFade::Nothing;
                        }
                        if let AfterFade::Reset { play, .. } = &mut self.after_fade {
                            *play = true;
                        }
                        self.fade_target = 1.0;
                        self.set_state(PlayState::Playing);
                    }
                }
                Ctl::Pause => {
                    if let AfterFade::Reset { play, .. } = &mut self.after_fade {
                        *play = false;
                    } else if self.playing && self.tape_mode != 1 {
                        if self.params.fx(fx_id::TAPE_STOP_ON_PAUSE) > 0.5 && !self.neutral() {
                            self.tape_mode = 1;
                        } else {
                            self.begin_fade_out(AfterFade::Pause);
                        }
                    }
                    self.set_state(PlayState::Paused);
                }
                Ctl::TapeStop => {
                    if self.playing && matches!(self.after_fade, AfterFade::Nothing) && !self.neutral() {
                        self.tape_mode = 1;
                        self.set_state(PlayState::Paused);
                    }
                }
                Ctl::Stop { gen } => {
                    self.gen = gen;
                    self.begin_fade_out(AfterFade::Stop);
                }
                Ctl::SetLocked(l) => self.locked = l,
            }
        }
    }

    fn begin_fade_out(&mut self, then: AfterFade) {
        self.after_fade = then;
        self.fade_target = 0.0;
        if self.fade <= 0.0 || !self.playing {
            self.fade = 0.0;
            self.finish_fade();
        }
    }

    fn finish_fade(&mut self) {
        match std::mem::replace(&mut self.after_fade, AfterFade::Nothing) {
            AfterFade::Nothing => {}
            AfterFade::Pause => {
                self.playing = false;
            }
            AfterFade::Reset { gen, pos, play } => {
                self.gen = gen;
                self.reset_stream(pos);
                self.waiting_first_chunk = true;
                self.eof = false;
                self.playing = play;
                self.fade_target = if play { 1.0 } else { 0.0 };
                self.set_state(if play { PlayState::Playing } else { PlayState::Paused });
            }
            AfterFade::Stop => {
                self.reset_stream(0.0);
                self.playing = false;
                self.eof = true;
                self.set_state(PlayState::Stopped);
            }
        }
    }

    fn reset_stream(&mut self, pos: f64) {
        if let Some(c) = self.cur.take() {
            let _ = self.recycle_tx.try_send(c.data);
        }
        self.cur_off = 0;
        self.stretch.reset();
        self.fx.reset();
        self.tape = 1.0;
        self.tape_mode = 0;
        self.tape_paused = false;
        self.last_transpose = -1.0;
        self.in_frames = 0;
        self.in_buf.clear();
        self.in_acc = 0.0;
        self.tail_left = 0;
        self.src_pos = pos * self.src_rate as f64;
        self.shared.set_pos(pos);
        self.shared.buffering.store(true, Relaxed);
    }

    /// Pull the next chunk of the current generation. Stale chunks are recycled.
    fn next_chunk(&mut self) -> bool {
        loop {
            let c = if self.blocking {
                match self.chunk_rx.recv_timeout(std::time::Duration::from_secs(2)) {
                    Ok(c) => c,
                    Err(_) => return false,
                }
            } else {
                match self.chunk_rx.try_recv() {
                    Ok(c) => c,
                    Err(_) => return false,
                }
            };
            if c.gen != self.gen {
                let _ = self.recycle_tx.try_send(c.data);
                continue;
            }
            if c.track != self.track || self.waiting_first_chunk {
                if c.track != self.track {
                    // Gapless hand-over to the queued track.
                    self.track = c.track;
                    self.shared.track.store(c.track, Relaxed);
                    self.src_pos = 0.0;
                    self.emit(EngineEvent::TrackChanged { track: c.track });
                }
                if self.waiting_first_chunk {
                    self.waiting_first_chunk = false;
                    self.src_pos = self.shared.pos() * c.rate as f64;
                }
                self.src_rate = c.rate.max(1);
                self.shared.buffering.store(false, Relaxed);
            }
            if let Some(d) = c.duration {
                self.shared.set_duration(d);
            }
            if c.rate != self.src_rate && !c.data.is_empty() {
                self.src_rate = c.rate.max(1);
            }
            self.cur = Some(c);
            self.cur_off = 0;
            return true;
        }
    }

    /// Collect `want` stereo frames into `in_buf`. Returns false on underrun.
    fn fill_input(&mut self, want: usize) -> bool {
        while self.in_frames < want {
            if self.cur.is_none() && (self.eof || !self.next_chunk()) {
                if self.eof {
                    // Flushing the tail with silence.
                    let n = want - self.in_frames;
                    self.in_buf.extend(std::iter::repeat(0.0).take(n * 2));
                    self.in_frames += n;
                    return true;
                }
                return false;
            }
            let c = self.cur.as_ref().unwrap();
            let avail = c.data.len() / 2 - self.cur_off;
            let take = avail.min(want - self.in_frames);
            let s = self.cur_off * 2;
            self.in_buf.extend_from_slice(&c.data[s..s + take * 2]);
            self.in_frames += take;
            self.cur_off += take;
            self.src_pos += take as f64;
            if self.cur_off * 2 >= c.data.len() {
                let c = self.cur.take().unwrap();
                if c.eof {
                    self.eof = true;
                    // Push enough silence through to hear the stretcher's tail.
                    self.tail_left = self.stretch.input_latency() + self.stretch.output_latency() + BLOCK;
                }
                let _ = self.recycle_tx.try_send(c.data);
            }
        }
        true
    }

    /// Licence lock or "Original Audio": every modifying stage goes neutral.
    #[inline]
    fn neutral(&self) -> bool {
        self.locked || self.params.bypass()
    }

    fn update_tone(&mut self) {
        let v = self.params.tone_version.load(Relaxed);
        let neutral = self.neutral();
        if v == self.tone_version && neutral == self.tone_neutral {
            return;
        }
        self.tone_version = v;
        self.tone_neutral = neutral;
        self.tone.design(&self.params, self.out_rate as f32, neutral);
        let p = &self.params;
        self.reverb.set_size(p.reverb_size());
    }

    /// Fill `out` (interleaved stereo) with the next audio.
    pub fn render(&mut self, out: &mut [f32]) {
        self.handle_ctl();
        self.update_tone();
        for block in out.chunks_mut(BLOCK * 2) {
            self.render_block(block);
        }
    }

    fn render_block(&mut self, block: &mut [f32]) {
        let frames = block.len() / 2;
        let silent = (!self.playing && self.fade <= 0.0) || self.waiting_first_chunk && self.cur.is_none() && !self.next_chunk_peek();
        if silent {
            block.fill(0.0);
            if !matches!(self.after_fade, AfterFade::Nothing) && self.fade <= 0.0 {
                self.finish_fade();
            }
            return;
        }

        // Parameters, smoothed per block for glitch-free changes.
        let (target_speed, target_semis, preserve) = if self.neutral() {
            (1.0, 0.0, true)
        } else {
            (self.params.speed(), self.params.semitones(), self.params.preserve_pitch())
        };
        self.speed += (target_speed - self.speed) * 0.12;
        if (self.speed - target_speed).abs() < 1e-4 {
            self.speed = target_speed;
        }
        self.semis += (target_semis - self.semis) * 0.12;
        if (self.semis - target_semis).abs() < 1e-3 {
            self.semis = target_semis;
        }
        // Tape stop / start: speed and pitch fall (or rise) together like a real deck.
        match self.tape_mode {
            1 => {
                let secs = self.params.fx(fx_id::TAPE_STOP_SECS).max(0.1);
                // Ease-out: slow quickly at first, then drag to a halt.
                self.tape -= frames as f32 / (secs * self.out_rate as f32) * (0.35 + 0.65 * self.tape);
                if self.tape <= 0.05 {
                    self.tape = 0.05;
                    self.tape_mode = 0;
                    self.tape_paused = true;
                    self.begin_fade_out(AfterFade::Pause);
                }
            }
            2 => {
                self.tape += frames as f32 / (0.35 * self.out_rate as f32);
                if self.tape >= 1.0 {
                    self.tape = 1.0;
                    self.tape_mode = 0;
                }
            }
            _ => {}
        }
        let tape = self.tape;
        let rate_ratio = self.src_rate as f64 / self.out_rate as f64;
        let input_per_output = (self.speed * tape) as f64 * rate_ratio;
        let mut transpose = rate_ratio as f32 * 2f32.powf(self.semis / 12.0);
        if !preserve {
            transpose *= self.speed;
        }
        transpose *= tape;
        if (transpose - self.last_transpose).abs() > 1e-6 {
            // Tonality limit keeps very high partials clean when transposing.
            self.stretch.set_transpose_factor(transpose, Some(8000.0 / self.out_rate as f32));
            self.last_transpose = transpose;
        }

        let need = self.in_acc + frames as f64 * input_per_output;
        let n_in = need.floor() as usize;
        if !self.fill_input(n_in) {
            // Underrun: decoder hasn't caught up. Output silence, keep state.
            self.shared.buffering.store(true, Relaxed);
            self.shared.diag.underruns.fetch_add(1, Relaxed);
            block.fill(0.0);
            return;
        }
        self.in_acc = need - n_in as f64;
        if self.out_buf.len() < frames * 2 {
            self.out_buf.resize(frames * 2, 0.0);
        }
        let out = &mut self.out_buf[..frames * 2];
        self.stretch.process(&self.in_buf[..n_in * 2], &mut *out);
        // Keep any surplus input (only when an earlier underrun left extra frames).
        self.in_buf.drain(..n_in * 2);
        self.in_frames -= n_in;

        // Playhead: source frames consumed minus what is still inside the stretcher.
        let latency_src = self.stretch.input_latency() as f64 * rate_ratio
            + self.stretch.output_latency() as f64 * input_per_output;
        let pos = ((self.src_pos - latency_src) / self.src_rate as f64).max(0.0);
        if !self.eof || self.tail_left > 0 {
            self.shared.set_pos(pos);
        }

        self.post_process(frames);
        block.copy_from_slice(&self.out_buf[..frames * 2]);

        if self.eof {
            self.tail_left = self.tail_left.saturating_sub(n_in.max(frames));
            if self.tail_left == 0 && self.cur.is_none() {
                self.playing = false;
                self.fade = 0.0;
                self.eof = true;
                self.set_state(PlayState::Stopped);
                if let Some(d) = self.shared.duration() {
                    self.shared.set_pos(d);
                }
                self.emit(EngineEvent::Ended { track: self.track });
            }
        }
    }

    fn next_chunk_peek(&mut self) -> bool {
        self.next_chunk()
    }

    fn post_process(&mut self, frames: usize) {
        let tone = !self.neutral();
        let p = &self.params;
        let vol_t = if p.muted() { 0.0 } else { volume_curve(p.volume()) };
        let pre_t = if tone { db_to_lin(p.gain_db()) } else { 1.0 };
        let head_t = if tone && p.auto_headroom() { db_to_lin(-0.5 * p.max_boost_db()) } else { 1.0 };
        let bal_t = if tone { p.balance() } else { 0.0 };
        let wet_t = if tone { p.reverb_mix() } else { 0.0 };
        // Normalisation is a level match, not an effect: it stays on for Original Audio so A/B
        // comparisons are fair.
        let normalize = p.normalize();
        let reverb_on = wet_t > 0.0 || self.wet.value > 1e-4;
        let pan_rate = if tone { p.autopan_rate() } else { 0.0 };
        let pan_t = if pan_rate > 0.0 { p.autopan_depth() } else { 0.0 };
        let pan_step = 2.0 * std::f32::consts::PI * pan_rate / self.out_rate as f32;

        let k = self.glide_k;
        let mut tone_on = false;

        if self.loud_track != self.track {
            self.loud_track = self.track;
            self.loud.reset();
        }
        let ng_t = if normalize { db_to_lin(self.loud.correction_db()) } else { 1.0 };
        self.limiter.begin_block();
        self.fx.begin_block(&self.params, !tone);
        let fx_on = self.fx.active;
        self.viz_scratch.clear();

        for i in 0..frames {
            if i % GLIDE_EVERY == 0 {
                // Filters glide towards their targets in small steps.
                self.tone.glide(k);
                tone_on = self.tone.any_active();
            }
            let mut l = self.out_buf[i * 2];
            let mut r = self.out_buf[i * 2 + 1];

            // K-weighted loudness of the stretched signal, before any gain.
            self.loud.push(l, r);
            let g = self.pre.next(pre_t) * self.norm_gain.next(ng_t) * self.headroom.next(head_t);
            l *= g;
            r *= g;

            if tone_on {
                (l, r) = self.tone.tick(l, r);
            }
            if fx_on {
                (l, r) = self.fx.tick(l, r);
            }
            // "8D" auto-pan: equal-power sweep left <-> right, eased in and out.
            let depth = self.pan_depth.next(pan_t);
            if depth > 1e-4 {
                self.pan_phase = (self.pan_phase + pan_step) % (2.0 * std::f32::consts::PI);
                let pan = depth * self.pan_phase.sin();
                let a = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
                let (gr, gl) = a.sin_cos();
                let m = (l + r) * 0.5;
                let side = (l - r) * 0.5 * (1.0 - depth);
                l = (m * gl + side) * std::f32::consts::SQRT_2;
                r = (m * gr - side) * std::f32::consts::SQRT_2;
            }
            if reverb_on {
                let w = self.wet.next(wet_t);
                let (wl, wr) = self.reverb.tick(l, r);
                let dry = 1.0 - w * 0.5;
                l = l * dry + wl * w;
                r = r * dry + wr * w;
            }
            let b = self.bal.next(bal_t);
            if b > 0.0 {
                l *= 1.0 - b;
            } else if b < 0.0 {
                r *= 1.0 + b;
            }

            // True-peak limiter: transparent below −1 dBTP, never waveshapes.
            let (ll, lr) = self.limiter.tick(l, r);
            l = ll;
            r = lr;

            // Fades.
            if self.fade != self.fade_target {
                if self.fade < self.fade_target {
                    self.fade = (self.fade + self.fade_step).min(self.fade_target);
                } else {
                    self.fade = (self.fade - self.fade_step).max(self.fade_target);
                }
            }
            let f = self.fade * self.fade; // eased
            let v = self.vol.next(vol_t) * f;

            // Visualiser taps the signal before the volume so it moves even when quiet.
            self.viz_scratch.push((l + r) * 0.5 * f);

            self.out_buf[i * 2] = l * v;
            self.out_buf[i * 2 + 1] = r * v;
        }
        self.viz.push(&self.viz_scratch);
        let d = &self.shared.diag;
        d.lufs_momentary.set(self.loud.momentary);
        d.lufs_programme.set(self.loud.programme);
        d.norm_gain_db.set(20.0 * self.norm_gain.value.max(1e-6).log10());
        d.limiter_gr_db.set(self.limiter.gr_db);
        d.true_peak_db.set(self.limiter.peak_db);
        d.src_rate.store(self.src_rate, Relaxed);

        if self.fade <= 0.0 && self.fade_target <= 0.0 && !matches!(self.after_fade, AfterFade::Nothing) {
            self.finish_fade();
        }
    }
}
