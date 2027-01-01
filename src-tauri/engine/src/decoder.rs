//! Background decoder thread. Keeps a few seconds of decoded audio queued ahead of the
//! renderer so the real-time thread never touches the disk or the codec.

use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TrySendError};

use std::sync::{atomic::Ordering::Relaxed, Arc};

use crate::fx::Tapes;
use crate::source::{Read, Source};
use crate::{EngineEvent, PlayState, Shared};

/// Frames per chunk sent to the renderer.
const CHUNK_FRAMES: usize = 4096;
/// Chunks queued ahead (~4 s at 48 kHz).
pub(crate) const QUEUE_CHUNKS: usize = 48;

pub(crate) struct Chunk {
    pub gen: u64,
    pub track: u64,
    pub rate: u32,
    /// Interleaved stereo.
    pub data: Vec<f32>,
    /// Last chunk of the stream (no queued next track).
    pub eof: bool,
    /// Duration of the track this chunk belongs to, when known.
    pub duration: Option<f64>,
    /// Measured integrated loudness of the track (LUFS), when known in advance.
    pub loudness: Option<f32>,
}

/// Effect buffers made here for the audio thread, which never allocates or frees them itself.
pub(crate) struct TapeExchange {
    pub give: Sender<Box<Tapes>>,
    pub back: Receiver<Box<Tapes>>,
}

pub(crate) enum DecCmd {
    Load { gen: u64, track: u64, path: PathBuf, start_secs: f64, loudness: Option<f32> },
    SetNext(Option<(u64, PathBuf, Option<f32>)>),
    Seek { gen: u64, secs: f64 },
    Stop { gen: u64 },
    Shutdown,
}

struct Active {
    src: Source,
    track: u64,
    path: PathBuf,
    loudness: Option<f32>,
}

pub(crate) fn spawn(
    cmd_rx: Receiver<DecCmd>,
    chunk_tx: Sender<Chunk>,
    recycle_rx: Receiver<Vec<f32>>,
    events: Sender<EngineEvent>,
    shared: Arc<Shared>,
    tapes: TapeExchange,
) -> thread::JoinHandle<()> {
    thread::Builder::new()
        .name("sonora-decoder".into())
        .spawn(move || run(cmd_rx, chunk_tx, recycle_rx, events, shared, tapes))
        .expect("spawn decoder thread")
}

fn run(
    cmd_rx: Receiver<DecCmd>,
    chunk_tx: Sender<Chunk>,
    recycle_rx: Receiver<Vec<f32>>,
    events: Sender<EngineEvent>,
    shared: Arc<Shared>,
    tapes: TapeExchange,
) {
    let mut gen = 0u64;
    let mut active: Option<Active> = None;
    // Remembered so a seek after the end of a track can reopen it.
    let mut last: Option<(u64, PathBuf, Option<f32>)> = None;
    let mut next: Option<(u64, PathBuf, Option<f32>)> = None;
    let mut pending: Option<Chunk> = None;

    let take_buf = |rx: &Receiver<Vec<f32>>| {
        let mut v = rx.try_recv().unwrap_or_else(|_| Vec::with_capacity(CHUNK_FRAMES * 2));
        v.clear();
        v
    };

    // Decoded audio that didn't fit the last chunk. Keeps every chunk at its exact size, so the
    // queue holds only audio and no slack.
    let mut carry: Vec<f32> = Vec::new();
    let mut ended = false;

    loop {
        // Effect buffers the audio thread asked for, or no longer needs.
        drop(tapes.back.try_recv());
        let want = shared.want_tapes.swap(0, Relaxed);
        if want > 0 {
            let _ = tapes.give.try_send(Tapes::new(want));
        }
        let mut waiting = false;
        // 1. Produce a chunk if we have room for one.
        if pending.is_none() {
            if let Some(a) = active.as_mut() {
                let mut data = take_buf(&recycle_rx);
                let mut failed = None;
                while !ended && carry.len() < CHUNK_FRAMES * 2 {
                    match a.src.read(&mut carry) {
                        Ok(Read::Data) => {}
                        Ok(Read::Eof) => ended = true,
                        Err(e) => {
                            failed = Some(e);
                            ended = true;
                        }
                    }
                }
                let n = carry.len().min(CHUNK_FRAMES * 2);
                data.extend_from_slice(&carry[..n]);
                carry.drain(..n);
                let (rate, track, loudness, duration) = (a.src.rate, a.track, a.loudness, a.src.duration_secs());
                if let Some(e) = failed {
                    let _ = events.try_send(EngineEvent::Error { track: Some(a.track), message: e.to_string() });
                }
                let finished = ended && carry.is_empty();
                if !data.is_empty() {
                    pending = Some(Chunk { gen, track, rate, data, eof: false, duration, loudness });
                } else if finished && next.is_none() && chunk_tx.len() > (rate as usize / 4).div_ceil(CHUNK_FRAMES) + 1 {
                    // Everything is decoded but still being heard: a next song queued in these
                    // last seconds can still follow without a gap.
                    waiting = true;
                } else if finished {
                    ended = false;
                    // Gapless hand-over to the queued next track.
                    let opened = next.take().and_then(|(nt, np, nl)| match Source::open(&np) {
                        Ok(src) => {
                            last = Some((nt, np.clone(), nl));
                            Some(Active { src, track: nt, path: np, loudness: nl })
                        }
                        Err(e) => {
                            let _ = events.try_send(EngineEvent::Error { track: Some(nt), message: e.to_string() });
                            None
                        }
                    });
                    if opened.is_none() {
                        pending = Some(Chunk { gen, track, rate, data, eof: true, duration, loudness });
                    }
                    active = opened;
                }
            }
        }

        // 2. Hand it over, or wait for room / commands.
        let cmd = if let Some(chunk) = pending.take() {
            match chunk_tx.try_send(chunk) {
                Ok(()) => match cmd_rx.try_recv() {
                    Ok(c) => Some(c),
                    Err(_) => continue,
                },
                Err(TrySendError::Full(chunk)) => {
                    pending = Some(chunk);
                    match cmd_rx.recv_timeout(Duration::from_millis(if shared.state.load(Relaxed) == PlayState::Playing as u8 { 50 } else { 250 })) {
                        Ok(c) => Some(c),
                        Err(RecvTimeoutError::Timeout) => continue,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                Err(TrySendError::Disconnected(_)) => return,
            }
        } else if waiting {
            match cmd_rx.recv_timeout(Duration::from_millis(50)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else if active.is_some() {
            match cmd_rx.try_recv() {
                Ok(c) => Some(c),
                Err(_) => continue,
            }
        } else {
            // Nothing to decode: free the spare buffers after a moment, then sleep until needed.
            match cmd_rx.recv_timeout(Duration::from_secs(2)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {
                    while recycle_rx.try_recv().is_ok() {}
                    carry = Vec::new();
                    match cmd_rx.recv() {
                        Ok(c) => Some(c),
                        Err(_) => return,
                    }
                }
            }
        };

        let Some(cmd) = cmd else { continue };
        match cmd {
            DecCmd::Load { gen: g, track, path, start_secs, loudness } => {
                gen = g;
                pending = None;
                carry.clear();
                ended = false;
                active = None;
                match Source::open(&path) {
                    Ok(mut src) => {
                        if start_secs > 0.0 {
                            let f = (start_secs * src.rate as f64) as u64;
                            let _ = src.seek(f);
                        }
                        last = Some((track, path.clone(), loudness));
                        active = Some(Active { src, track, path, loudness });
                    }
                    Err(e) => {
                        let _ = events.try_send(EngineEvent::Error {
                            track: Some(track),
                            message: e.to_string(),
                        });
                        // Tell the renderer this load produced nothing.
                        pending = Some(Chunk { gen, track, rate: 48_000, data: Vec::new(), eof: true, duration: None, loudness: None });
                    }
                }
            }
            DecCmd::SetNext(n) => next = n,
            DecCmd::Seek { gen: g, secs } => {
                gen = g;
                pending = None;
                carry.clear();
                ended = false;
                if active.is_none() {
                    if let Some((t, p, l)) = last.clone() {
                        if let Ok(src) = Source::open(&p) {
                            active = Some(Active { src, track: t, path: p, loudness: l });
                        }
                    }
                }
                if let Some(a) = active.as_mut() {
                    let f = (secs.max(0.0) * a.src.rate as f64) as u64;
                    if let Err(e) = a.src.seek(f) {
                        // Some streams can't seek: reopen and decode forward instead.
                        log::warn!("seek failed ({e}), reopening");
                        if let Ok(mut src) = Source::open(&a.path) {
                            let mut skip = Vec::new();
                            let mut done = 0u64;
                            while done < f {
                                skip.clear();
                                match src.read(&mut skip) {
                                    Ok(Read::Data) => done += (skip.len() / 2) as u64,
                                    _ => break,
                                }
                            }
                            a.src = src;
                        }
                    }
                }
            }
            DecCmd::Stop { gen: g } => {
                gen = g;
                pending = None;
                carry.clear();
                ended = false;
                active = None;
            }
            DecCmd::Shutdown => return,
        }
    }
}
