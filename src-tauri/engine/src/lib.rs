//! # SONORA audio engine
//!
//! A self-contained playback engine, independent of any UI:
//!
//! * streaming decode (MP3, WAV, FLAC, AAC/M4A, OGG Vorbis, Opus, ALAC, AIFF) on a background thread
//! * pitch-preserving time stretching and independent pitch shifting with Signalsmith Stretch
//!   (a phase-vocoder design, not a playback-rate change), 0.5x – 2.0x, changed live with no restart
//! * bass/treble shelves, 10-band EQ, reverb, pre-amp, loudness normalisation, balance, limiter
//! * gapless queued next track, click-free fades on play/pause/seek
//! * FFT/waveform/beat analysis for visualisers
//! * output through the normal system mixer, with device selection
//!
//! The UI talks to [`Engine`]; tests drive an [`OfflinePlayer`] with no audio device.

mod analysis;
pub mod blend;
mod decoder;
pub mod features;
pub mod dsp;
mod lean;
mod fx;
pub mod mixdown;
mod output;
pub mod params;
mod renderer;
pub mod resample;
pub mod source;
pub mod tone;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering::Relaxed};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crossbeam_channel::{bounded, unbounded, Receiver, Sender};
use parking_lot::Mutex;

pub use analysis::{Analyzer, VizFrame, BANDS, WAVE_POINTS};
pub use renderer::PathKind;
pub use output::list_devices;
pub use params::{Params, PeqBand, PeqKind, EQ_FREQS, FX, MAX_SPEED, MIN_SPEED, PEQ_BANDS};
pub use renderer::Renderer;
pub use dsp::LoudnessReport;
/// Level change (linear) normalisation gives a track of this measured loudness.
pub fn normalise_gain(lufs: f32) -> f32 {
    dsp::db_to_lin(renderer::gain_for(lufs))
}
pub use source::{is_supported, measure_loudness, probe_info, waveform_overview, TrackInfo, SUPPORTED_EXTENSIONS};

use decoder::{Chunk, DecCmd};
use renderer::Ctl;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("could not open file: {0}")]
    Open(String),
    #[error("unsupported or corrupt audio: {0}")]
    Unsupported(String),
    #[error("decode error: {0}")]
    Decode(String),
    #[error("seek failed: {0}")]
    Seek(String),
    #[error("audio device: {0}")]
    Device(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PlayState {
    Stopped = 0,
    Playing = 1,
    Paused = 2,
}

#[derive(Clone, Debug)]
pub enum EngineEvent {
    /// The queued next track started (gapless hand-over).
    TrackChanged { track: u64 },
    /// Playback reached the end and nothing was queued.
    Ended { track: u64 },
    Error { track: Option<u64>, message: String },
    DeviceChanged { name: String, rate: u32 },
}

/// Live audio-quality and performance figures published by the audio thread.
#[derive(Debug)]
pub struct Diag {
    /// Blocks where the decoder had not delivered audio in time.
    pub underruns: std::sync::atomic::AtomicU64,
    /// Device callbacks that could not get the renderer and played silence.
    pub missed_callbacks: std::sync::atomic::AtomicU64,
    pub callbacks: std::sync::atomic::AtomicU64,
    /// Highest render time as a share of the callback's real-time budget since last read (0..1+).
    pub peak_load: params::AtomicF32,
    pub avg_load: params::AtomicF32,
    pub lufs_momentary: params::AtomicF32,
    pub lufs_programme: params::AtomicF32,
    pub norm_gain_db: params::AtomicF32,
    pub limiter_gr_db: params::AtomicF32,
    pub true_peak_db: params::AtomicF32,
    pub src_rate: AtomicU32,
    /// [`PathKind`] of the sound being heard.
    pub path: AtomicU8,
}

impl Default for Diag {
    fn default() -> Self {
        use params::AtomicF32 as F;
        Self {
            underruns: Default::default(),
            missed_callbacks: Default::default(),
            callbacks: Default::default(),
            peak_load: F::zero(),
            avg_load: F::zero(),
            lufs_momentary: F::new(-120.0),
            lufs_programme: F::new(-120.0),
            norm_gain_db: F::zero(),
            limiter_gr_db: F::zero(),
            true_peak_db: F::new(-120.0),
            src_rate: AtomicU32::new(0),
            path: AtomicU8::new(0),
        }
    }
}

/// Snapshot of [`Diag`] for the UI.
#[derive(Clone, Debug)]
pub struct Diagnostics {
    pub underruns: u64,
    pub missed_callbacks: u64,
    pub callbacks: u64,
    pub peak_load: f32,
    pub avg_load: f32,
    pub lufs_momentary: f32,
    pub lufs_programme: f32,
    pub norm_gain_db: f32,
    pub limiter_gr_db: f32,
    pub true_peak_db: f32,
    pub src_rate: u32,
    pub out_rate: u32,
    pub bypass: bool,
    /// What the signal path is doing right now.
    pub path: PathKind,
}

/// Values the audio thread publishes for the UI.
#[derive(Default)]
pub struct Shared {
    pub diag: Diag,
    pos_bits: AtomicU64,
    dur_bits: AtomicU64,
    pub(crate) state: AtomicU8,
    pub(crate) track: AtomicU64,
    pub(crate) buffering: AtomicBool,
    pub(crate) out_rate: AtomicU32,
    /// Sample rate to make effect buffers for (0 = none wanted). Set by the audio thread.
    pub(crate) want_tapes: AtomicU32,
}

impl Shared {
    pub(crate) fn set_pos(&self, s: f64) {
        self.pos_bits.store(s.to_bits(), Relaxed)
    }
    pub fn pos(&self) -> f64 {
        f64::from_bits(self.pos_bits.load(Relaxed))
    }
    pub(crate) fn set_duration(&self, s: f64) {
        self.dur_bits.store(s.to_bits(), Relaxed)
    }
    pub fn duration(&self) -> Option<f64> {
        let d = f64::from_bits(self.dur_bits.load(Relaxed));
        (d > 0.0).then_some(d)
    }
}

pub use analysis::VizRing;

#[derive(Clone, Debug)]
pub struct Status {
    pub state: PlayState,
    pub position: f64,
    pub duration: Option<f64>,
    pub track: u64,
    pub buffering: bool,
    pub out_rate: u32,
}

/// What to play.
#[derive(Clone, Debug)]
pub struct LoadRequest {
    pub path: PathBuf,
    /// Caller-chosen id reported back in events.
    pub track: u64,
    pub start_secs: f64,
    /// Content whose licence forbids modification: speed, pitch and effects are bypassed.
    pub locked: bool,
    pub autoplay: bool,
    /// Integrated loudness (LUFS) measured in advance. Normalisation then applies one fixed
    /// gain to the whole track instead of adapting while it plays.
    pub loudness: Option<f32>,
}

/// Cloneable handle that drives playback. Shared by [`Engine`] and [`OfflinePlayer`].
#[derive(Clone)]
pub struct Controller {
    pub params: Arc<Params>,
    pub shared: Arc<Shared>,
    ctl_tx: Sender<Ctl>,
    dec_tx: Sender<DecCmd>,
    gen: Arc<AtomicU64>,
}

impl Controller {
    fn next_gen(&self) -> u64 {
        self.gen.fetch_add(1, Relaxed) + 1
    }

    pub fn load(&self, req: LoadRequest) {
        let gen = self.next_gen();
        self.shared.dur_bits.store(0, Relaxed);
        let _ = self.ctl_tx.send(Ctl::Load {
            gen,
            track: req.track,
            locked: req.locked,
            start_secs: req.start_secs,
            autoplay: req.autoplay,
        });
        let _ = self.dec_tx.send(DecCmd::Load {
            gen,
            track: req.track,
            path: req.path,
            start_secs: req.start_secs,
            loudness: req.loudness,
        });
    }

    /// Queue the track to continue into gaplessly (or clear it).
    pub fn set_next(&self, next: Option<(u64, PathBuf)>) {
        self.set_next_with(next, None);
    }

    /// [`Controller::set_next`] with the next track's measured loudness (LUFS), if known.
    pub fn set_next_with(&self, next: Option<(u64, PathBuf)>, loudness: Option<f32>) {
        self.set_next_blended(next, loudness, None);
    }

    /// Queue the next track and blend into it as planned by [`blend::plan`].
    pub fn set_next_blended(&self, next: Option<(u64, PathBuf)>, loudness: Option<f32>, blend: Option<blend::Blend>) {
        let _ = self.dec_tx.send(DecCmd::SetNext(next.map(|(track, path)| decoder::Next { track, path, loudness, blend })));
    }

    pub fn seek(&self, secs: f64) {
        let gen = self.next_gen();
        let secs = secs.max(0.0);
        let _ = self.ctl_tx.send(Ctl::Seek { gen, secs });
        let _ = self.dec_tx.send(DecCmd::Seek { gen, secs, heard: self.shared.track.load(Relaxed) });
    }

    /// Repeat `from..to` seconds of `track` without a gap (A–B loop), or stop repeating. Audio
    /// already decoded ahead isn't affected, so seek to A after setting one.
    pub fn set_loop(&self, ab: Option<(u64, f64, f64)>) {
        let _ = self.dec_tx.send(DecCmd::Loop(ab));
    }

    pub fn play(&self) {
        let _ = self.ctl_tx.send(Ctl::Play);
    }

    pub fn pause(&self) {
        let _ = self.ctl_tx.send(Ctl::Pause);
    }

    /// Pause with a tape-stop slowdown (speed and pitch sink to a halt).
    pub fn tape_stop(&self) {
        let _ = self.ctl_tx.send(Ctl::TapeStop);
    }

    pub fn stop(&self) {
        let gen = self.next_gen();
        let _ = self.ctl_tx.send(Ctl::Stop { gen });
        let _ = self.dec_tx.send(DecCmd::Stop { gen });
    }

    pub fn set_locked(&self, locked: bool) {
        let _ = self.ctl_tx.send(Ctl::SetLocked(locked));
    }

    /// Audio quality and performance snapshot. Resets the peak-load reading.
    pub fn diagnostics(&self) -> Diagnostics {
        let d = &self.shared.diag;
        let peak = d.peak_load.get();
        d.peak_load.set(0.0);
        Diagnostics {
            underruns: d.underruns.load(Relaxed),
            missed_callbacks: d.missed_callbacks.load(Relaxed),
            callbacks: d.callbacks.load(Relaxed),
            peak_load: peak,
            avg_load: d.avg_load.get(),
            lufs_momentary: d.lufs_momentary.get(),
            lufs_programme: d.lufs_programme.get(),
            norm_gain_db: d.norm_gain_db.get(),
            limiter_gr_db: d.limiter_gr_db.get(),
            true_peak_db: d.true_peak_db.get(),
            src_rate: d.src_rate.load(Relaxed),
            out_rate: self.shared.out_rate.load(Relaxed),
            bypass: self.params.bypass(),
            path: match d.path.load(Relaxed) {
                0 => PathKind::BitExact,
                1 => PathKind::Resampled,
                _ => PathKind::Stretched,
            },
        }
    }

    pub fn status(&self) -> Status {
        let state = match self.shared.state.load(Relaxed) {
            1 => PlayState::Playing,
            2 => PlayState::Paused,
            _ => PlayState::Stopped,
        };
        Status {
            state,
            position: self.shared.pos(),
            duration: self.shared.duration(),
            track: self.shared.track.load(Relaxed),
            buffering: self.shared.buffering.load(Relaxed),
            out_rate: self.shared.out_rate.load(Relaxed),
        }
    }
}

/// Before an output (re)opens: settle the renderer and, when a track is playing or paused,
/// seek it to the heard position, so a device switch or reconnect carries on exactly where the
/// listener was (nothing skipped or repeated, a short fade-in) whatever the new device's rate.
fn carry_over(renderer: &mut Renderer, controller: &Controller, resync: bool) {
    renderer.output_restarted();
    renderer.settle();
    if let Some(pos) = resync.then(|| renderer.resume_point()).flatten() {
        controller.seek(pos);
    }
}

struct Core {
    controller: Controller,
    renderer: Renderer,
    events_rx: Receiver<EngineEvent>,
    events_tx: Sender<EngineEvent>,
    viz: Arc<VizRing>,
    dec_handle: thread::JoinHandle<()>,
}

fn build_core(out_rate: u32) -> Core {
    let params = Arc::new(Params::default());
    let shared = Arc::new(Shared::default());
    // Bounded (array-backed) so the audio thread never frees channel blocks.
    let (ctl_tx, ctl_rx) = bounded(256);
    let (dec_tx, dec_rx) = unbounded();
    let (chunk_tx, chunk_rx) = bounded::<Chunk>(decoder::QUEUE_CHUNKS);
    let (recycle_tx, recycle_rx) = bounded(decoder::QUEUE_CHUNKS * 2);
    let (events_tx, events_rx) = bounded(256);
    let viz = Arc::new(VizRing::default());
    let (tape_tx, tape_rx) = bounded(1);
    let (tape_back_tx, tape_back_rx) = bounded(1);
    let dec_handle = decoder::spawn(dec_rx, chunk_tx, recycle_rx, events_tx.clone(), shared.clone(), decoder::TapeExchange { give: tape_tx, back: tape_back_rx });
    let renderer = Renderer::new(
        out_rate,
        params.clone(),
        shared.clone(),
        ctl_rx,
        chunk_rx,
        recycle_tx,
        events_tx.clone(),
        viz.clone(),
        (tape_rx, tape_back_tx),
    );
    Core {
        controller: Controller { params, shared, ctl_tx, dec_tx, gen: Arc::new(AtomicU64::new(0)) },
        renderer,
        events_rx,
        events_tx,
        viz,
        dec_handle,
    }
}

/// The live engine: renderer on the device's audio thread plus decoder, analysis and event threads.
pub struct Engine {
    controller: Controller,
    renderer: Arc<Mutex<Renderer>>,
    output: Arc<Mutex<Option<output::Output>>>,
    device_pref: Arc<Mutex<Option<String>>>,
    rate_pref: Arc<Mutex<Option<u32>>>,
    lost_tx: Sender<()>,
    events_tx: Sender<EngineEvent>,
    viz_enabled: Arc<AtomicBool>,
    viz_fps: Arc<AtomicU32>,
    running: Arc<AtomicBool>,
}

impl Engine {
    /// Starts the engine. `on_event` and `on_viz` are called from engine threads.
    pub fn new(
        on_event: impl Fn(EngineEvent) + Send + Sync + 'static,
        on_viz: impl Fn(VizFrame) + Send + Sync + 'static,
    ) -> Self {
        let core = build_core(48_000);
        let renderer = Arc::new(Mutex::new(core.renderer));
        let running = Arc::new(AtomicBool::new(true));
        let viz_enabled = Arc::new(AtomicBool::new(true));
        let viz_fps = Arc::new(AtomicU32::new(60));
        let (lost_tx, lost_rx) = bounded::<()>(4);
        let output: Arc<Mutex<Option<output::Output>>> = Arc::new(Mutex::new(None));
        let device_pref: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let rate_pref: Arc<Mutex<Option<u32>>> = Arc::new(Mutex::new(None));
        drop(core.dec_handle);

        // Event pump.
        let ev_rx = core.events_rx;
        thread::Builder::new()
            .name("sonora-events".into())
            .spawn(move || {
                while let Ok(e) = ev_rx.recv() {
                    on_event(e);
                }
            })
            .expect("spawn event thread");

        analysis::spawn(
            core.viz,
            core.controller.shared.clone(),
            viz_enabled.clone(),
            running.clone(),
            viz_fps.clone(),
            Box::new(on_viz),
        );

        // Device supervisor: reopen when a device disappears (unplugged headset, driver reset).
        {
            let renderer = renderer.clone();
            let output = output.clone();
            let pref = device_pref.clone();
            let rpref = rate_pref.clone();
            let lost_tx2 = lost_tx.clone();
            let events = core.events_tx.clone();
            let running = running.clone();
            let controller = core.controller.clone();
            thread::Builder::new()
                .name("sonora-device".into())
                .spawn(move || {
                    while running.load(Relaxed) {
                        if lost_rx.recv_timeout(Duration::from_secs(5)).is_ok() {
                            thread::sleep(Duration::from_millis(400));
                            while lost_rx.try_recv().is_ok() {}
                            *output.lock() = None;
                            carry_over(&mut renderer.lock(), &controller, true);
                            let want = pref.lock().clone();
                            let rate = *rpref.lock();
                            let res = output::open(want.as_deref(), rate, renderer.clone(), lost_tx2.clone())
                                .or_else(|_| output::open(None, rate, renderer.clone(), lost_tx2.clone()));
                            match res {
                                Ok(o) => {
                                    let _ = events.try_send(EngineEvent::DeviceChanged {
                                        name: o.device_name.clone(),
                                        rate: o.rate,
                                    });
                                    *output.lock() = Some(o);
                                }
                                Err(e) => {
                                    let _ = events.try_send(EngineEvent::Error { track: None, message: e.to_string() });
                                }
                            }
                        }
                    }
                })
                .expect("spawn device thread");
        }

        let engine = Self {
            controller: core.controller,
            renderer,
            output,
            device_pref,
            rate_pref,
            lost_tx,
            events_tx: core.events_tx,
            viz_enabled,
            viz_fps,
            running,
        };
        if let Err(e) = engine.set_output_device(None) {
            let _ = engine.events_tx.try_send(EngineEvent::Error { track: None, message: e.to_string() });
        }
        engine
    }

    pub fn controller(&self) -> &Controller {
        &self.controller
    }

    pub fn params(&self) -> &Params {
        &self.controller.params
    }

    /// Open a named output device (`None` = system default). Playback carries on from exactly
    /// where it was, at whatever rate the new device runs.
    pub fn set_output_device(&self, name: Option<String>) -> Result<String, EngineError> {
        self.reopen(name, true)
    }

    fn reopen(&self, name: Option<String>, resync: bool) -> Result<String, EngineError> {
        *self.device_pref.lock() = name.clone();
        // Drop the old stream first so exclusive drivers release the device.
        *self.output.lock() = None;
        carry_over(&mut self.renderer.lock(), &self.controller, resync);
        let rate = *self.rate_pref.lock();
        let o = output::open(name.as_deref(), rate, self.renderer.clone(), self.lost_tx.clone())?;
        let dname = o.device_name.clone();
        let _ = self.events_tx.try_send(EngineEvent::DeviceChanged { name: dname.clone(), rate: o.rate });
        *self.output.lock() = Some(o);
        Ok(dname)
    }

    /// Native-rate output: reopen the device at `rate` if it supports it (`None` = device rate).
    /// Reopening briefly interrupts sound, so callers do this only when a new track is loaded.
    /// Returns the rate the device actually runs at.
    pub fn set_preferred_rate(&self, rate: Option<u32>) -> Result<u32, EngineError> {
        let current = self.output.lock().as_ref().map(|o| o.rate);
        let changed = *self.rate_pref.lock() != rate;
        *self.rate_pref.lock() = rate;
        let target_met = match (rate, current) {
            (Some(r), Some(c)) => r == c,
            (None, Some(_)) => !changed,
            _ => false,
        };
        if target_met {
            return Ok(current.unwrap_or(0));
        }
        // A new track is loaded right after this, so there is nothing to carry over.
        let name = self.device_pref.lock().clone();
        self.reopen(name, false)?;
        Ok(self.output.lock().as_ref().map(|o| o.rate).unwrap_or(0))
    }

    pub fn current_device(&self) -> Option<String> {
        self.output.lock().as_ref().map(|o| o.device_name.clone())
    }

    /// Turn analysis on/off (off when hidden / in Gaming Mode to save CPU) and set its frame rate.
    pub fn set_visualiser(&self, enabled: bool, fps: u32) {
        self.viz_enabled.store(enabled, Relaxed);
        self.viz_fps.store(fps.clamp(10, 120), Relaxed);
    }
}

impl std::ops::Deref for Engine {
    type Target = Controller;
    fn deref(&self) -> &Controller {
        &self.controller
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.running.store(false, Relaxed);
        let _ = self.controller.dec_tx.send(DecCmd::Shutdown);
        *self.output.lock() = None;
    }
}

/// Drives the engine without an audio device: call [`OfflinePlayer::render`] to pull audio.
/// Used by the test-suite and for offline rendering.
pub struct OfflinePlayer {
    pub controller: Controller,
    renderer: Renderer,
    events: Receiver<EngineEvent>,
    viz: Arc<VizRing>,
}

impl OfflinePlayer {
    pub fn new(out_rate: u32) -> Self {
        let mut core = build_core(out_rate);
        core.renderer.blocking = true;
        Self { controller: core.controller, renderer: core.renderer, events: core.events_rx, viz: core.viz }
    }

    /// Render interleaved stereo. Offline rendering waits for the decoder instead of
    /// producing underrun silence, so results are deterministic.
    pub fn render(&mut self, out: &mut [f32]) {
        self.renderer.render(out);
    }

    pub fn events(&self) -> Vec<EngineEvent> {
        self.events.try_iter().collect()
    }

    pub(crate) fn output_lag(&self) -> usize {
        self.renderer.output_lag()
    }

    /// Switch to an output running at `rate`, the way the live engine does on a device change.
    pub fn switch_output(&mut self, rate: u32) {
        carry_over(&mut self.renderer, &self.controller, true);
        self.renderer.set_out_rate(rate);
    }

    pub fn viz(&self) -> &VizRing {
        &self.viz
    }
}

impl std::ops::Deref for OfflinePlayer {
    type Target = Controller;
    fn deref(&self) -> &Controller {
        &self.controller
    }
}

#[cfg(test)]
mod tape_tests {
    use super::*;

    /// The live engine gets its echo/reverse/glitch buffers from the decoder thread, without
    /// allocating on the audio thread, and gives them back once they are no longer used.
    #[test]
    fn effect_buffers_arrive_on_demand_and_are_returned() {
        // A minute of silence as a WAV file, so the decoder is still busy.
        let wav = std::env::temp_dir().join(format!("hbh-tapes-{}.wav", std::process::id()));
        let n: u32 = 60 * 48_000 * 2;
        let mut b = b"RIFF".to_vec();
        b.extend((36 + n).to_le_bytes());
        b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        b.extend(48_000u32.to_le_bytes());
        b.extend(96_000u32.to_le_bytes());
        b.extend(b"\x02\0\x10\0data");
        b.extend(n.to_le_bytes());
        b.resize(b.len() + n as usize, 0);
        std::fs::write(&wav, b).unwrap();
        let mut p = OfflinePlayer::new(48_000);
        p.controller.load(LoadRequest {
            path: wav.clone(),
            track: 1, start_secs: 0.0, locked: false, autoplay: true, loudness: None,
        });
        let mut out = vec![0f32; 960];
        for _ in 0..20 { p.render(&mut out); }
        p.renderer.blocking = false;
        assert!(!p.renderer.has_tapes(), "nothing is allocated until an effect needs it");
        p.params.set_by_name("delayMix", 0.5);
        for _ in 0..300 {
            p.render(&mut out);
            if p.renderer.has_tapes() { break; }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(p.renderer.has_tapes(), "delivered by the decoder thread");
        p.params.set_by_name("delayMix", 0.0);
        p.renderer.blocking = true; // wait for the decoder: only sounding audio counts
        for _ in 0..(26 * 100) { p.render(&mut out); }
        assert!(!p.renderer.has_tapes(), "returned after 20 unused seconds");
        let _ = std::fs::remove_file(&wav);
    }
}
