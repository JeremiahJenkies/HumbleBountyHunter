//! Background decoder thread. Keeps a few seconds of decoded audio queued ahead of the
//! renderer so the real-time thread never touches the disk or the codec.

use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TrySendError};

use std::sync::{atomic::Ordering::Relaxed, Arc};

use crate::blend::{Blend, Incoming};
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
    /// An A–B loop jumped back: this chunk starts at this track position (seconds).
    pub jumped_to: Option<f64>,
}

/// Effect buffers made here for the audio thread, which never allocates or frees them itself.
pub(crate) struct TapeExchange {
    pub give: Sender<Box<Tapes>>,
    pub back: Receiver<Box<Tapes>>,
}

/// The song queued to follow, and how it is blended in (`None` = straight after, without a gap).
#[derive(Clone)]
pub(crate) struct Next {
    pub track: u64,
    pub path: PathBuf,
    pub loudness: Option<f32>,
    pub blend: Option<Blend>,
}

pub(crate) enum DecCmd {
    Load { gen: u64, track: u64, path: PathBuf, start_secs: f64, loudness: Option<f32> },
    SetNext(Option<Next>),
    /// `heard` is the track that was playing when the listener asked.
    Seek { gen: u64, secs: f64, heard: u64 },
    Stop { gen: u64 },
    /// Repeat [from, to) seconds of a track without a gap (None = play on).
    Loop(Option<(u64, f64, f64)>),
    Shutdown,
}

/// Raised-cosine fade at each side of the loop point, so the join never clicks.
const JOIN_MS: f64 = 4.0;

/// An A–B loop in source frames.
fn loop_frames(l: Option<(u64, f64, f64)>, a: &Active) -> Option<(u64, u64)> {
    let (track, from, to) = l?;
    let f = |s: f64| (s.max(0.0) * a.src.rate as f64).round() as u64;
    (track == a.track && f(to) > f(from) + a.src.rate as u64 / 10).then(|| (f(from), f(to)))
}

/// Fade the frames of `data` (starting at source frame `head`) that touch the loop's ends.
fn soften_join(data: &mut [f32], head: u64, (from, to): (u64, u64), rate: u32, fade_in: bool) {
    let n = (rate as f64 * JOIN_MS / 1000.0).max(1.0);
    let curve = |x: f64| (0.5 - 0.5 * (std::f64::consts::PI * x.clamp(0.0, 1.0)).cos()) as f32;
    for (i, f) in data.chunks_exact_mut(2).enumerate() {
        let at = head + i as u64;
        let mut g = if at < to { curve((to - at) as f64 / n) } else { 1.0 };
        if fade_in && at >= from {
            g *= curve((at - from) as f64 / n);
        }
        f[0] *= g;
        f[1] *= g;
    }
}

fn loop_for(ab: Option<(u64, f64, f64)>, a: &Option<Active>) -> Option<(u64, u64)> {
    a.as_ref().and_then(|a| loop_frames(ab, a))
}

/// The blend is over: the new song becomes the ordinary one, from the exact frame it reached.
fn promote(m: Mix, carry: &mut Vec<f32>) -> (Option<Active>, u64, bool) {
    let (src, frame, rest, ended) = m.inc.finish();
    *carry = rest;
    (Some(Active { src, track: m.next.track, path: m.next.path, loudness: m.next.loudness }), frame, ended)
}

struct Active {
    src: Source,
    track: u64,
    path: PathBuf,
    loudness: Option<f32>,
}

/// Two songs overlapping. `next` is kept to undo it if the listener jumps back.
struct Mix {
    inc: Incoming,
    next: Next,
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
    let mut next: Option<Next> = None;
    let mut mix: Option<Mix> = None;
    // The song before this one, whose last seconds may still be heard, and what followed it.
    let mut prev: Option<(u64, PathBuf, Option<f32>, Next)> = None;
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
    // Source frame that `carry` starts at, the A–B loop, and where a jump just landed.
    let mut head = 0u64;
    let mut ab: Option<(u64, f64, f64)> = None;
    let mut jumped: Option<f64> = None;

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
            // Time to bring in the next song?
            if let (None, Some(a), Some(b), None) = (&mix, &active, next.as_ref().and_then(|n| n.blend), loop_for(ab, &active)) {
                let (from, rate) = ((b.out_at * a.src.rate as f64).round() as u64, a.src.rate);
                let end = from + (b.secs * rate as f64) as u64;
                if head >= from && head + rate as u64 / 2 < end {
                    let n = next.take().expect("next");
                    // Joined late (queued in the last moment, or after a seek): fade over what is
                    // left, entering the song just as far in, so the beats still line up.
                    let late = (head - from) as f64 / rate as f64;
                    let b = Blend { secs: b.secs - late, in_at: b.in_at + late * b.rate, ..b };
                    match Incoming::open(&n.path, b, rate) {
                        Ok(inc) => mix = Some(Mix { inc, next: n }),
                        Err(e) => {
                            let _ = events.try_send(EngineEvent::Error { track: Some(n.track), message: e.to_string() });
                        }
                    }
                }
            }
            if let (Some(m), Some(a)) = (mix.as_mut(), active.as_mut()) {
                let (at, total, switch) = (m.inc.done, m.inc.total(), m.inc.switch());
                let stop = [switch, m.inc.overlap, total].into_iter().find(|s| *s > at).unwrap_or(total);
                let n = ((stop - at) as usize).min(CHUNK_FRAMES);
                let mut data = take_buf(&recycle_rx);
                let after = at >= switch;
                let secs = m.inc.secs();
                if let Err(e) = m.inc.produce(n, &mut data) {
                    let _ = events.try_send(EngineEvent::Error { track: Some(m.next.track), message: e.to_string() });
                }
                if at < m.inc.overlap {
                    while !ended && carry.len() < n * 2 {
                        ended = !matches!(a.src.read(&mut carry), Ok(Read::Data));
                    }
                    let k = carry.len().min(n * 2);
                    m.inc.mix(&carry[..k], &mut data, at, after);
                    carry.drain(..k);
                    head += n as u64;
                }
                pending = Some(if after {
                    // While its tempo settles every chunk says where it is, as it isn't 1:1.
                    Chunk { gen, track: m.next.track, rate: a.src.rate, data, eof: false, duration: m.inc.duration(), loudness: m.next.loudness, jumped_to: Some(secs) }
                } else {
                    Chunk { gen, track: a.track, rate: a.src.rate, data, eof: false, duration: a.src.duration_secs(), loudness: a.loudness, jumped_to: jumped.take() }
                });
                if m.inc.done >= total {
                    let m = mix.take().expect("mix");
                    let old = active.take().expect("active");
                    prev = Some((old.track, old.path, old.loudness, m.next.clone()));
                    (active, head, ended) = promote(m, &mut carry);
                    last = active.as_ref().map(|a| (a.track, a.path.clone(), a.loudness));
                    jumped = Some(head as f64 / active.as_ref().map_or(1, |a| a.src.rate) as f64);
                }
            } else if let Some(a) = active.as_mut() {
                let mut data = take_buf(&recycle_rx);
                let mut failed = None;
                let looped = loop_frames(ab, a).filter(|(_, to)| head <= *to);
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
                let mut n = carry.len().min(CHUNK_FRAMES * 2);
                if let Some((_, to)) = looped {
                    n = n.min((to - head) as usize * 2);
                } else if let Some(b) = next.as_ref().and_then(|n| n.blend) {
                    // Stop exactly where the next song comes in.
                    let from = (b.out_at * a.src.rate as f64).round() as u64;
                    if from > head {
                        n = n.min((from - head) as usize * 2);
                    }
                }
                data.extend_from_slice(&carry[..n]);
                carry.drain(..n);
                if let Some(l) = looped {
                    soften_join(&mut data, head, l, a.src.rate, jumped.is_some());
                }
                head += n as u64 / 2;
                let (rate, track, loudness, duration) = (a.src.rate, a.track, a.loudness, a.src.duration_secs());
                if let Some(e) = failed {
                    let _ = events.try_send(EngineEvent::Error { track: Some(a.track), message: e.to_string() });
                }
                let finished = ended && carry.is_empty();
                let turn = looped.filter(|(from, to)| head > *from && (head >= *to || finished));
                if !data.is_empty() {
                    pending = Some(Chunk { gen, track, rate, data, eof: false, duration, loudness, jumped_to: jumped.take() });
                }
                if let Some((from, _)) = turn.filter(|_| a.src.seek(turn.map_or(0, |t| t.0)).is_ok()) {
                    // The end of an A–B loop: carry on from A within the same stream.
                    carry.clear();
                    ended = false;
                    head = from;
                    jumped = Some(from as f64 / rate as f64);
                } else if pending.is_some() {
                    // Hand over what there is first.
                } else if finished && next.is_none() && chunk_tx.len() > (rate as usize / 4).div_ceil(CHUNK_FRAMES) + 1 {
                    // Everything is decoded but still being heard: a next song queued in these
                    // last seconds can still follow without a gap.
                    waiting = true;
                } else if finished {
                    ended = false;
                    // Gapless hand-over to the queued next track.
                    head = 0;
                    let opened = next.take().and_then(|n| match Source::open(&n.path) {
                        Ok(mut src) => {
                            prev = Some((a.track, a.path.clone(), a.loudness, n.clone()));
                            last = Some((n.track, n.path.clone(), n.loudness));
                            // Too late to blend: still skip the part that was planned to be skipped.
                            if let Some(b) = n.blend.filter(|b| b.in_at > 0.0) {
                                let f = (b.in_at * src.rate as f64) as u64;
                                if src.seek(f).is_ok() {
                                    head = f;
                                    jumped = Some(b.in_at);
                                }
                            }
                            Some(Active { src, track: n.track, path: n.path, loudness: n.loudness })
                        }
                        Err(e) => {
                            let _ = events.try_send(EngineEvent::Error { track: Some(n.track), message: e.to_string() });
                            None
                        }
                    });
                    if opened.is_none() {
                        pending = Some(Chunk { gen, track, rate, data: Vec::new(), eof: true, duration, loudness, jumped_to: None });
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
                mix = None;
                prev = None;
                head = 0;
                jumped = None;
                ab = ab.filter(|(t, ..)| *t == track);
                match Source::open(&path) {
                    Ok(mut src) => {
                        if start_secs > 0.0 {
                            let f = (start_secs * src.rate as f64) as u64;
                            let _ = src.seek(f);
                            head = f;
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
                        pending = Some(Chunk { gen, track, rate: 48_000, data: Vec::new(), eof: true, duration: None, loudness: None, jumped_to: None });
                    }
                }
            }
            DecCmd::SetNext(n) => {
                // The song already handed over (but not heard yet) mustn't be queued again.
                let heard = shared.track.load(Relaxed);
                let coming = mix.as_ref().map(|m| m.next.track).or(active.as_ref().map(|a| a.track)).filter(|t| *t != heard);
                if n.is_none() || n.as_ref().map(|n| n.track) != coming {
                    next = n;
                }
            }
            DecCmd::Seek { gen: g, secs, heard } => {
                gen = g;
                pending = None;
                // Decoding runs ahead: seek in the song that is heard, not the one after it.
                if let Some(m) = mix.take() {
                    if m.next.track == heard {
                        let old = active.take().expect("active");
                        prev = Some((old.track, old.path, old.loudness, m.next.clone()));
                        (active, ..) = promote(m, &mut carry);
                        last = active.as_ref().map(|a| (a.track, a.path.clone(), a.loudness));
                    } else {
                        next = Some(m.next);
                    }
                } else if active.as_ref().map(|a| a.track).or(last.as_ref().map(|l| l.0)) != Some(heard) {
                    if let Some((t, p, l, n)) = prev.take_if(|p| p.0 == heard) {
                        if let Ok(src) = Source::open(&p) {
                            last = Some((t, p.clone(), l));
                            active = Some(Active { src, track: t, path: p, loudness: l });
                            next = Some(n);
                        }
                    }
                }
                carry.clear();
                ended = false;
                if active.is_none() {
                    if let Some((t, p, l)) = last.clone() {
                        if let Ok(src) = Source::open(&p) {
                            active = Some(Active { src, track: t, path: p, loudness: l });
                        }
                    }
                }
                jumped = None;
                if let Some(a) = active.as_mut() {
                    let f = (secs.max(0.0) * a.src.rate as f64) as u64;
                    head = f;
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
                mix = None;
                prev = None;
            }
            DecCmd::Loop(l) => ab = l,
            DecCmd::Shutdown => return,
        }
    }
}
