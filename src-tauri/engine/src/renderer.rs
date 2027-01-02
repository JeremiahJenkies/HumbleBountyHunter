//! The real-time renderer. Runs on the audio thread: never blocks, never touches the disk.
//!
//! Signal path per block:
//! decoded stereo (source rate)
//! -> band-limited sinc resampler: sample-rate conversion plus varispeed (speed with the pitch
//!    following it, and tape stop), into a stream at the output rate
//! -> direct path (untouched copy) or Signalsmith Stretch (pitch-preserving speed, pitch shift).
//!    The two are latency-aligned and crossfaded, so switching between them is seamless, and the
//!    phase vocoder only runs while it is actually needed
//! -> loudness normalisation & pre-amp (with automatic EQ headroom) -> bass/treble shelves
//! -> 10-band EQ -> high/low-pass -> effects -> 8D pan -> reverb -> balance -> true-peak limiter
//! -> volume -> fades -> output.
//!
//! At 1.00x with no pitch shift a file at the device rate comes out sample-for-sample identical
//! (before gain), and other rates go through a −100 dB resampler instead of the vocoder.
//!
//! "Original Audio" (DSP bypass) and licence-locked tracks glide every stage to neutral rather
//! than cutting it, so switching between processed and original is click-free.

use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};
use signalsmith_stretch::Stretch;

use crate::decoder::Chunk;
use crate::dsp::{db_to_lin, volume_curve, Limiter, Loudness, Reverb, Smooth, NORM_MAX_BOOST_DB, NORM_MAX_CUT_DB, TARGET_LUFS};
use crate::resample::Resampler;
use crate::fx::{Fx, Tapes};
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
/// Crossfade between the direct path and the stretcher, in milliseconds.
const XF_MS: f32 = 40.0;
/// Fade-in of the stretcher's input after a fresh start (load, seek, device switch).
const START_RAMP_MS: f32 = 10.0;
/// Resampler production run, in frames.
const PROD: usize = 256;

/// Which processing carries the sound.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Path {
    /// Stretcher idle: the resampled stream plays as it is.
    Direct,
    /// Stretcher warming up at 1:1 beside the direct path (frames left).
    Arming(usize),
    /// Stretcher carries the sound (fading in while `xf` < 1).
    Stretch,
    /// Stretcher back at 1:1 and aligned: fading over to the direct path.
    Release,
}

/// What the signal path is doing, published for the "signal path" display.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PathKind {
    /// Untouched samples: no resampling, no stretching.
    BitExact = 0,
    /// High-quality resampling (rate conversion and/or varispeed).
    Resampled = 1,
    /// Phase-vocoder time stretch / pitch shift.
    Stretched = 2,
}

/// Static normalisation gain for a track of known integrated loudness.
pub(crate) fn gain_for(lufs: f32) -> f32 {
    (TARGET_LUFS - lufs).clamp(NORM_MAX_CUT_DB, NORM_MAX_BOOST_DB)
}

fn glide(v: &mut f32, target: f32, snap: f32) {
    *v += (target - *v) * 0.12;
    if (*v - target).abs() < snap {
        *v = target;
    }
}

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
    /// Playback has finished (or was stopped): nothing left to play until a new load.
    eof: bool,
    waiting_first_chunk: bool,

    cur: Option<Chunk>,
    cur_off: usize,
    out_buf: Vec<f32>,

    // ---- input: source -> resampler -> stream at the output rate ----
    rs: Resampler,
    /// Resampled stereo stream, mirrored (`cap` frames twice) so any window is contiguous.
    ring: Box<[f32]>,
    /// Track position (seconds) and track id of every frame in `ring`.
    meta_secs: Box<[f64]>,
    meta_track: Box<[u64]>,
    cap: usize,
    mask: usize,
    /// Frames produced into `ring` (absolute index).
    rs_w: u64,
    /// Index of the first frame after the end of the audio.
    rs_end: Option<u64>,
    /// Direct-path read head.
    d_pos: u64,
    /// Stretcher read head.
    st_pos: u64,
    /// Stream frames [from, to) after a fresh start fade into the stretcher (see `ramp_input`).
    st_ramp: (u64, u64),
    /// Reset and nothing played yet: the start path is chosen again at the first sound.
    fresh: bool,
    /// Frames of history the stretcher needs for a warm start (block + interval).
    hist: usize,
    /// Stretcher latency at 1:1 (input + output), and its output part.
    lat: usize,
    out_lat: usize,
    path: Path,
    /// 0 = direct path, 1 = stretcher.
    xf: f32,
    xf_step: f32,
    /// Frames the stretcher has run exactly 1:1 untransposed.
    steady: usize,
    in_acc: f64,
    st_buf: Vec<f32>,
    prod_buf: Vec<f32>,
    /// Track whose audio was last pushed into the resampler.
    fed_track: u64,
    /// Track position the next load/seek starts from.
    start_secs: f64,
    /// Loudness (LUFS) known in advance for the few tracks in flight.
    known: [(u64, Option<f32>); 4],
    known_idx: usize,
    /// Static normalisation gain for the audible track, when its loudness is known.
    known_gain: Option<f32>,
    norm_snap: bool,
    pending_dur: Option<(u64, f64)>,

    fade: f32,
    fade_target: f32,
    fade_step: f32,
    after_fade: AfterFade,

    /// Smoothed varispeed (speed with pitch following), stretcher time ratio and pitch shift.
    vari: f32,
    tstretch: f32,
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
    /// Effect buffers arrive from, and go back to, the decoder thread.
    tape_rx: Receiver<Box<Tapes>>,
    tape_back: Sender<Box<Tapes>>,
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
        (tape_rx, tape_back): (Receiver<Box<Tapes>>, Sender<Box<Tapes>>),
    ) -> Self {
        let out_rate = out_rate.max(8000);
        shared.out_rate.store(out_rate, Relaxed);
        let mut r = Self {
            rs: Resampler::new(8192),
            ring: Box::new([]),
            meta_secs: Box::new([]),
            meta_track: Box::new([]),
            cap: 0,
            mask: 0,
            rs_w: 0,
            rs_end: None,
            d_pos: 0,
            st_pos: 0,
            st_ramp: (0, 0),
            fresh: false,
            hist: 0,
            lat: 0,
            out_lat: 0,
            path: Path::Direct,
            xf: 0.0,
            xf_step: 0.0,
            steady: 0,
            st_buf: vec![0.0; BLOCK * 2],
            prod_buf: vec![0.0; PROD * 2],
            fed_track: u64::MAX,
            start_secs: 0.0,
            known: [(u64::MAX, None); 4],
            known_idx: 0,
            known_gain: None,
            norm_snap: true,
            pending_dur: None,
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
            waiting_first_chunk: false,
            cur: None,
            cur_off: 0,
            in_acc: 0.0,
            out_buf: vec![0.0; BLOCK * 2],
            fade: 0.0,
            fade_target: 0.0,
            fade_step: 1.0 / (FADE_MS * 0.001 * out_rate as f32),
            after_fade: AfterFade::Nothing,
            vari: 1.0,
            tstretch: 1.0,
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
            tape_rx,
            tape_back,
        };
        r.vol.value = volume_curve(r.params.volume());
        r.alloc_stream();
        r
    }

    /// Size the stream buffers for the current output rate. Not real-time: called on creation
    /// and device changes only.
    fn alloc_stream(&mut self) {
        self.lat = self.stretch.input_latency() + self.stretch.output_latency();
        self.out_lat = self.stretch.output_latency();
        self.hist = self.lat + (0.03 * self.out_rate as f32).ceil() as usize + 16;
        self.cap = (self.hist + self.lat + 8 * BLOCK + PROD).next_power_of_two();
        self.mask = self.cap - 1;
        self.ring = vec![0.0; self.cap * 4].into_boxed_slice();
        self.meta_secs = vec![0.0; self.cap].into_boxed_slice();
        self.meta_track = vec![0; self.cap].into_boxed_slice();
        self.xf_step = 1.0 / (XF_MS * 0.001 * self.out_rate as f32);
        self.reset_stream(self.shared.pos());
        self.eof = true;
    }

    pub(crate) fn shared(&self) -> Arc<Shared> {
        self.shared.clone()
    }

    #[cfg(test)]
    pub(crate) fn has_tapes(&self) -> bool {
        self.fx.has_tapes()
    }

    /// Frames the finished sound comes out after the song position it belongs to.
    pub(crate) fn output_lag(&self) -> usize {
        self.limiter.lookahead()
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
        self.alloc_stream();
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

    /// The output was (re)opened: whatever sat in the old device's buffer is gone, so pending
    /// fades end at once instead of fading audio nobody will hear.
    pub(crate) fn output_restarted(&mut self) {
        self.fade = 0.0;
    }

    /// Apply queued commands now, while no audio is running (fades complete immediately).
    pub(crate) fn settle(&mut self) {
        self.handle_ctl();
        if self.tape_mode == 1 {
            // A tape stop in progress lands at once: there is nothing audible to slow down.
            self.tape = 0.05;
            self.tape_mode = 0;
            self.tape_paused = true;
            self.playing = false;
        }
        if self.fade <= 0.0 && !matches!(self.after_fade, AfterFade::Nothing) {
            self.finish_fade();
        }
    }

    /// Where the loaded track should carry on after the output restarts, unless playback is
    /// stopped or a load or seek is already on its way: the first frame that never left the
    /// limiter's look-ahead (anything after it was never heard), so nothing is skipped.
    pub(crate) fn resume_point(&self) -> Option<f64> {
        let stopped = self.shared.state.load(Relaxed) == PlayState::Stopped as u8;
        if stopped || self.waiting_first_chunk {
            return None;
        }
        let la = self.limiter.lookahead() as u64;
        let pos = if !self.playing {
            // Paused: the fade-out already ended the sound right here.
            self.shared.pos()
        } else if self.path != Path::Stretch || self.xf < 0.5 {
            // Direct and resampled paths play stream frames one for one: exact.
            self.meta_secs[self.d_pos.saturating_sub(la) as usize & self.mask]
        } else {
            let per_frame = self.vari as f64 * self.tstretch as f64 / self.out_rate as f64;
            (self.shared.pos() - la as f64 * per_frame).max(self.start_secs)
        };
        Some(match self.shared.duration() {
            Some(d) => pos.min(d),
            None => pos,
        })
    }

    /// A fresh start mid-song hands the stretcher a hard edge (silence, then the waveform at
    /// full level), which it reproduces as a click once its latency has passed, long after the
    /// output fade-in is over. Fade the first frames of its input in instead (raised cosine).
    fn ramp_input(&mut self, n_in: usize) {
        let (from, to) = self.st_ramp;
        let len = (to - from).max(1) as f32;
        for f in self.st_pos.max(from)..(self.st_pos + n_in as u64).min(to) {
            let g = 0.5 - 0.5 * (std::f32::consts::PI * (f - from) as f32 / len).cos();
            let j = f as usize & self.mask;
            // Both halves of the mirrored ring, so a read across the wrap sees the same data.
            for k in [j * 2, (j + self.cap) * 2] {
                self.ring[k] *= g;
                self.ring[k + 1] *= g;
            }
        }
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
        self.rs.reset();
        // A stretch of silent history, so the stretcher can always be warm-started.
        let h = self.hist;
        self.ring[..h * 2].fill(0.0);
        self.ring[self.cap * 2..(self.cap + h) * 2].fill(0.0);
        self.meta_secs[..h].fill(pos);
        self.meta_track[..h].fill(self.track);
        self.rs_w = h as u64;
        self.d_pos = h as u64;
        self.st_pos = h as u64;
        self.st_ramp = (h as u64, h as u64 + (START_RAMP_MS * 0.001 * self.out_rate as f32) as u64);
        self.rs_end = None;
        self.in_acc = 0.0;
        self.steady = 0;
        self.start_secs = pos;
        self.fed_track = u64::MAX;
        self.norm_snap = true;
        self.pending_dur = None;
        self.start_path();
        self.fresh = true;
        self.shared.set_pos(pos);
        self.shared.buffering.store(true, Relaxed);
    }

    /// A fresh start fades in from silence: begin at the requested speed and pitch at once, on
    /// the right path (the vocoder only when something needs it).
    fn start_path(&mut self) {
        let (v, t, sm) = self.targets();
        self.vari = v;
        if self.want_stretch() {
            self.path = Path::Stretch;
            self.xf = 1.0;
            self.tstretch = t;
            self.semis = sm;
        } else {
            self.path = Path::Direct;
            self.xf = 0.0;
            self.tstretch = 1.0;
            self.semis = 0.0;
        }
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
            if self.waiting_first_chunk || c.track != self.fed_track || c.jumped_to.is_some() {
                // A new track (or the first audio after a load/seek) starts at the next frame.
                let start = if self.waiting_first_chunk { self.start_secs } else { c.jumped_to.unwrap_or(0.0) };
                self.rs.begin_segment(c.track, c.rate.max(1), start, c.loudness);
                self.known[self.known_idx] = (c.track, c.loudness);
                self.known_idx = (self.known_idx + 1) % self.known.len();
                self.fed_track = c.track;
                if self.waiting_first_chunk {
                    self.waiting_first_chunk = false;
                    self.src_rate = c.rate.max(1);
                    self.known_gain = c.loudness.map(gain_for);
                    self.shared.buffering.store(false, Relaxed);
                }
            }
            if let Some(d) = c.duration {
                if c.track == self.track {
                    self.shared.set_duration(d);
                } else {
                    self.pending_dur = Some((c.track, d));
                }
            }
            self.cur = Some(c);
            self.cur_off = 0;
            return true;
        }
    }

    /// Move decoded audio into the resampler. False when nothing more is available yet.
    fn feed(&mut self) -> bool {
        if self.cur.is_none() && !self.next_chunk() {
            return false;
        }
        let space = self.rs.space();
        let c = self.cur.as_ref().expect("chunk");
        let take = (c.data.len() / 2 - self.cur_off).min(space);
        let s = self.cur_off * 2;
        self.rs.push(&c.data[s..s + take * 2]);
        self.cur_off += take;
        if self.cur_off * 2 >= c.data.len() {
            let c = self.cur.take().expect("chunk");
            if c.eof {
                self.rs.set_eof();
            }
            let _ = self.recycle_tx.try_send(c.data);
        }
        true
    }

    /// Extend the resampled stream up to frame `upto`. False on underrun.
    fn ensure(&mut self, upto: u64) -> bool {
        let speed = (self.vari * self.tape) as f64;
        while self.rs_w < upto {
            let ratio = self.rs.ratio(self.out_rate, speed);
            let can = self.rs.available(ratio);
            if can == 0 {
                if !self.feed() {
                    return false;
                }
                continue;
            }
            let n = can.min((upto - self.rs_w) as usize).min(PROD);
            let base = self.rs_w as usize;
            let mask = self.mask;
            let t0 = self.rs.position();
            {
                let (secs, track) = (&mut self.meta_secs, &mut self.meta_track);
                self.rs.produce(ratio, &mut self.prod_buf[..n * 2], |i, s, seg| {
                    let j = (base + i) & mask;
                    secs[j] = s;
                    track[j] = seg.track;
                });
            }
            for i in 0..n {
                let j = (base + i) & mask;
                let (l, r) = (self.prod_buf[i * 2], self.prod_buf[i * 2 + 1]);
                self.ring[j * 2] = l;
                self.ring[j * 2 + 1] = r;
                self.ring[(j + self.cap) * 2] = l;
                self.ring[(j + self.cap) * 2 + 1] = r;
            }
            if self.rs_end.is_none() {
                if let Some(e) = self.rs.eof_at() {
                    if self.rs.position() >= e as f64 {
                        let k = ((e as f64 - t0) / ratio).ceil().clamp(0.0, n as f64) as u64;
                        self.rs_end = Some(base as u64 + k);
                    }
                }
            }
            self.rs_w += n as u64;
        }
        true
    }

    /// (varispeed, stretcher time ratio, semitones) the controls ask for.
    fn targets(&self) -> (f32, f32, f32) {
        if self.neutral() {
            return (1.0, 1.0, 0.0);
        }
        let p = &self.params;
        let (speed, semis) = (p.speed(), p.semitones());
        if p.preserve_pitch() {
            (1.0, speed, semis)
        } else {
            (speed, 1.0, semis)
        }
    }

    fn want_stretch(&self) -> bool {
        let (_, t, s) = self.targets();
        t != 1.0 || s != 0.0
    }

    /// Warm-start the stretcher so its output lines up exactly with the direct path: it gets
    /// the history ending `lat` frames ahead of the direct read head.
    fn arm(&mut self) {
        let st = self.d_pos + self.lat as u64;
        if !self.ensure(st) {
            return; // look-ahead not decoded yet: try again next block
        }
        self.stretch.reset();
        self.last_transpose = -1.0;
        let a = ((st - self.hist as u64) as usize) & self.mask;
        self.stretch.seek(&self.ring[a * 2..(a + self.hist) * 2], 1.0);
        self.st_pos = st;
        self.in_acc = 0.0;
        self.steady = 0;
        self.path = Path::Arming(self.out_lat + BLOCK);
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

        if self.fresh {
            // Nothing has played since the reset, and speed or pitch may have changed while
            // paused or loading: start on the path they need now.
            self.fresh = false;
            self.start_path();
        }

        // Controls, smoothed per block for glitch-free changes. Varispeed follows at once; the
        // stretcher's own controls move only once it fully carries the sound.
        let (t_vari, t_str, t_semis) = self.targets();
        let want_stretch = t_str != 1.0 || t_semis != 0.0;
        glide(&mut self.vari, t_vari, 1e-4);
        let free = self.path == Path::Stretch && self.xf >= 1.0 && want_stretch;
        glide(&mut self.tstretch, if free { t_str } else { 1.0 }, 1e-4);
        glide(&mut self.semis, if free { t_semis } else { 0.0 }, 1e-3);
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

        // Path changes.
        match self.path {
            Path::Direct => {
                if want_stretch {
                    self.arm();
                }
            }
            Path::Arming(left) => {
                self.path = if !want_stretch {
                    Path::Direct
                } else if left <= frames {
                    Path::Stretch
                } else {
                    Path::Arming(left - frames)
                };
            }
            Path::Stretch => {
                if !want_stretch && self.tstretch == 1.0 && self.semis == 0.0 {
                    self.steady += frames;
                    // Once everything the stretcher outputs was made at 1:1, it lines up with
                    // the stream exactly `lat` frames behind its read head.
                    if self.steady >= self.out_lat + 2 * BLOCK {
                        if self.xf >= 1.0 {
                            self.d_pos = self.st_pos - self.lat as u64;
                        }
                        self.path = Path::Release;
                    }
                } else {
                    self.steady = 0;
                }
            }
            Path::Release => {
                if want_stretch {
                    self.path = Path::Stretch;
                    self.steady = 0;
                }
            }
        }
        let stretch_live = self.path != Path::Direct;
        let direct_live = self.path != Path::Stretch || self.xf < 1.0;
        let xf_target = if self.path == Path::Stretch { 1.0 } else { 0.0 };

        // Input for both readers.
        let need = self.in_acc + frames as f64 * self.tstretch as f64;
        let n_in = if stretch_live { need.floor() as usize } else { 0 };
        let mut upto = 0;
        if direct_live {
            upto = self.d_pos + frames as u64;
        }
        if stretch_live {
            upto = upto.max(self.st_pos + n_in as u64);
        }
        if !self.ensure(upto) {
            // Underrun: decoder hasn't caught up. Output silence, keep state.
            self.shared.buffering.store(true, Relaxed);
            self.shared.diag.underruns.fetch_add(1, Relaxed);
            block.fill(0.0);
            return;
        }
        if self.shared.buffering.load(Relaxed) {
            self.shared.buffering.store(false, Relaxed);
        }

        if stretch_live {
            let transpose = 2f32.powf(self.semis / 12.0);
            if (transpose - self.last_transpose).abs() > 1e-6 {
                // Tonality limit keeps very high partials clean when transposing.
                self.stretch.set_transpose_factor(transpose, Some(8000.0 / self.out_rate as f32));
                self.last_transpose = transpose;
            }
            if self.st_pos < self.st_ramp.1 {
                self.ramp_input(n_in);
            }
            let s = (self.st_pos as usize) & self.mask;
            self.stretch.process(&self.ring[s * 2..(s + n_in) * 2], &mut self.st_buf[..frames * 2]);
            self.st_pos += n_in as u64;
            self.in_acc = need - n_in as f64;
        }
        let out = &mut self.out_buf[..frames * 2];
        if direct_live {
            let d = (self.d_pos as usize) & self.mask;
            out.copy_from_slice(&self.ring[d * 2..(d + frames) * 2]);
            self.d_pos += frames as u64;
        }
        if stretch_live && direct_live {
            // Both are time-aligned: a plain (constant-voltage) crossfade is seamless.
            for i in 0..frames {
                if self.xf != xf_target {
                    self.xf = if xf_target > self.xf { (self.xf + self.xf_step).min(1.0) } else { (self.xf - self.xf_step).max(0.0) };
                }
                let w = self.xf;
                out[i * 2] += (self.st_buf[i * 2] - out[i * 2]) * w;
                out[i * 2 + 1] += (self.st_buf[i * 2 + 1] - out[i * 2 + 1]) * w;
            }
            if self.path == Path::Release && self.xf <= 0.0 {
                self.path = Path::Direct;
            }
        } else if stretch_live {
            out.copy_from_slice(&self.st_buf[..frames * 2]);
            self.xf = 1.0;
        } else {
            self.xf = 0.0;
        }

        // Playhead: the stream frame being heard now.
        let heard = if direct_live && self.xf < 0.5 {
            self.d_pos.saturating_sub(1)
        } else {
            let l = self.stretch.input_latency() as f64 + self.stretch.output_latency() as f64 * self.tstretch as f64;
            (self.st_pos as f64 - 1.0 - l).max(0.0) as u64
        };
        let j = heard as usize & self.mask;
        let (secs, trk) = (self.meta_secs[j], self.meta_track[j]);
        if trk != self.track {
            // Gapless hand-over, reported when it is actually heard.
            self.track = trk;
            self.shared.track.store(trk, Relaxed);
            if let Some((t, d)) = self.pending_dur {
                if t == trk {
                    self.shared.set_duration(d);
                    self.pending_dur = None;
                }
            }
            self.known_gain = self.known.iter().find(|(t, _)| *t == trk).and_then(|(_, l)| *l).map(gain_for);
            if let Some(seg) = self.rs.segment() {
                self.src_rate = seg.rate;
            }
            self.emit(EngineEvent::TrackChanged { track: trk });
        }
        let pos = match self.shared.duration() {
            Some(d) => secs.min(d),
            None => secs,
        };
        let ended = self.rs_end.is_some_and(|e| heard >= e + self.limiter.lookahead() as u64);
        if !ended {
            self.shared.set_pos(pos);
        }
        let kind = if self.xf >= 0.5 {
            PathKind::Stretched
        } else if self.src_rate == self.out_rate && self.vari == 1.0 && self.tape == 1.0 && self.rs.exact() {
            PathKind::BitExact
        } else {
            PathKind::Resampled
        };
        self.shared.diag.path.store(kind as u8, Relaxed);

        self.post_process(frames);
        block.copy_from_slice(&self.out_buf[..frames * 2]);

        if ended {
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
        // Known loudness: one fixed gain for the whole track (no riding). Otherwise the live
        // meter adapts slowly.
        let ng_t = match (normalize, self.known_gain) {
            (false, _) => 1.0,
            (true, Some(g)) => db_to_lin(g),
            (true, None) => db_to_lin(self.loud.correction_db()),
        };
        self.norm_gain.set_ms(if self.known_gain.is_some() { 60.0 } else { 1500.0 }, self.out_rate);
        if self.norm_snap {
            // A fresh start fades in from silence: begin at the right level.
            self.norm_snap = false;
            if self.known_gain.is_some() || !normalize {
                self.norm_gain.value = ng_t;
            }
        }
        self.limiter.begin_block();
        if self.fx.wants_tapes(&self.params, !tone) {
            if self.blocking {
                let _ = self.fx.give_tapes(Tapes::new(self.out_rate));
            } else if let Ok(t) = self.tape_rx.try_recv() {
                if let Some(t) = self.fx.give_tapes(t) {
                    let _ = self.tape_back.try_send(t);
                }
                self.shared.want_tapes.store(0, Relaxed);
            } else {
                self.shared.want_tapes.store(self.out_rate, Relaxed);
            }
        } else if !self.tape_back.is_full() {
            // (A late second delivery also goes back to be freed.)
            if let Some(t) = self.fx.take_unused_tapes().or_else(|| self.tape_rx.try_recv().ok()) {
                let _ = self.tape_back.try_send(t);
            }
        }
        self.fx.begin_block(&self.params, !tone);
        let fx_on = self.fx.active;
        if !fx_on {
            self.fx.idle(frames);
        }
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
