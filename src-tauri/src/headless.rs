//! Tray-only playback. With "Unload the interface in the tray" on, closing the window to the tray
//! closes the interface's window and with it every WebView2 process, freeing most of the app's
//! memory, while the queue keeps playing from here: next songs, gapless hand-overs,
//! repeat, play history, the tray menu, media keys, global shortcuts and the mini player all keep
//! working. Reopening the window reloads the interface, which takes the queue back
//! (`player_ui_attach`) without interrupting the song.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewWindowBuilder};

use crate::{db, AppState};
use sonora_engine::{LoadRequest, PlayState};

fn off() -> String {
    "off".into()
}

/// The queue as the interface saves it (`session` setting) and takes back.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QueueState {
    pub queue: Vec<i64>,
    #[serde(default)]
    pub order: Vec<usize>,
    #[serde(default)]
    pub pos: usize,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default = "off")]
    pub repeat: String,
    #[serde(default)]
    pub position: f64,
    /// The song an endless radio was started from.
    #[serde(default)]
    pub radio: Option<Radio>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Radio {
    pub id: i64,
    pub title: String,
}

impl QueueState {
    fn normalised(mut self) -> Self {
        if self.order.len() != self.queue.len() {
            self.order = (0..self.queue.len()).collect();
        }
        if self.pos >= self.order.len() {
            self.pos = 0;
        }
        self
    }

    fn id_at(&self, i: usize) -> Option<i64> {
        self.order.get(i).and_then(|&o| self.queue.get(o)).copied()
    }

    /// Same rules as the interface: on a song's natural end, repeat-one replays it and the end of
    /// the queue stops unless repeat-all; pressing Next wraps around.
    pub fn next_index(&self, auto: bool) -> Option<usize> {
        if self.order.is_empty() {
            return None;
        }
        if auto && self.repeat == "one" {
            return Some(self.pos);
        }
        if self.pos + 1 < self.order.len() {
            Some(self.pos + 1)
        } else if self.repeat == "all" || !auto {
            Some(0)
        } else {
            None
        }
    }

    pub fn prev_index(&self) -> usize {
        if self.pos > 0 {
            self.pos - 1
        } else if self.repeat == "all" {
            self.order.len().saturating_sub(1)
        } else {
            0
        }
    }
}

enum Cmd {
    Ended(u64),
    Changed(u64),
    Action(String),
}

pub struct Headless {
    active: AtomicBool,
    state: Mutex<Option<QueueState>>,
    tx: Sender<Cmd>,
    rx: Mutex<Option<Receiver<Cmd>>>,
    ack: AtomicBool,
    /// Size, position and maximised state of the closed window.
    geometry: Mutex<Option<(LogicalSize<f64>, LogicalPosition<f64>, bool)>>,
    /// Listening time on the current song, for play history.
    listened: Mutex<(i64, f64, f64)>,
}

impl Default for Headless {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self { active: AtomicBool::new(false), state: Mutex::new(None), tx, rx: Mutex::new(Some(rx)), ack: AtomicBool::new(false), geometry: Mutex::new(None), listened: Mutex::new((0, 0.0, 0.0)) }
    }
}

impl Headless {
    pub fn is_active(&self) -> bool {
        self.active.load(Relaxed)
    }
}

/// Start the worker that runs the queue while the interface is unloaded.
pub fn start(app: &AppHandle) {
    let Some(h) = app.try_state::<Headless>() else { return };
    let Some(rx) = h.rx.lock().take() else { return };
    let app = app.clone();
    let _ = std::thread::Builder::new().name("hbh-headless".into()).spawn(move || {
        for cmd in rx {
            let Some(h) = app.try_state::<Headless>() else { break };
            if !h.is_active() {
                continue;
            }
            match cmd {
                Cmd::Ended(track) => {
                    flush_listened(&app);
                    let next = h.state.lock().as_ref().filter(|q| q.id_at(q.pos) == Some(track as i64)).and_then(|q| q.next_index(true));
                    if let Some(i) = next {
                        load_at(&app, i, true, 0.0);
                    }
                }
                Cmd::Changed(track) => {
                    // A gapless hand-over happened inside the engine: follow it.
                    flush_listened(&app);
                    let mut moved = false;
                    if let Some(q) = h.state.lock().as_mut() {
                        if let Some(i) = q.next_index(true) {
                            if q.id_at(i) == Some(track as i64) {
                                q.pos = i;
                                moved = true;
                            }
                        }
                    }
                    if moved {
                        song_sound(&app, track as i64);
                        announce(&app, track as i64);
                        arm_next(&app);
                    }
                }
                Cmd::Action(a) => action(&app, &a),
            }
        }
    });
}

/// Route a control (tray, media key, shortcut, mini player) to the headless queue when the
/// interface is unloaded. Returns false when the interface should handle it.
pub fn handles(app: &AppHandle, action: &str) -> bool {
    match app.try_state::<Headless>() {
        Some(h) if h.is_active() => {
            let _ = h.tx.send(Cmd::Action(action.to_string()));
            true
        }
        _ => false,
    }
}

pub fn on_ended(app: &AppHandle, track: u64) -> bool {
    match app.try_state::<Headless>() {
        Some(h) if h.is_active() => h.tx.send(Cmd::Ended(track)).is_ok(),
        _ => false,
    }
}

pub fn on_changed(app: &AppHandle, track: u64) -> bool {
    match app.try_state::<Headless>() {
        Some(h) if h.is_active() => h.tx.send(Cmd::Changed(track)).is_ok(),
        _ => false,
    }
}

/// Count listening time (called by the status ticker while the interface is unloaded).
pub fn tick(app: &AppHandle, track: u64, playing: bool, position: f64, speed: f64) {
    let Some(h) = app.try_state::<Headless>() else { return };
    if !h.is_active() {
        return;
    }
    let mut l = h.listened.lock();
    if l.0 != track as i64 {
        *l = (track as i64, 0.0, position);
        return;
    }
    let d = position - l.2;
    if playing && d > 0.0 && d < 2.5 {
        l.1 += d / speed.max(0.5);
    }
    l.2 = position;
}

fn flush_listened(app: &AppHandle) {
    let Some(h) = app.try_state::<Headless>() else { return };
    let (id, secs, _) = std::mem::take(&mut *h.listened.lock());
    if id <= 0 || secs <= 0.0 {
        return;
    }
    let s = app.state::<AppState>();
    let c = s.db.lock();
    let dur = db::get_track(&c, id).ok().flatten().map(|t| t.duration).unwrap_or(0.0);
    // Same threshold as the interface: half the song, at least 5 s, at most 30 s.
    if secs >= (dur * 0.5).clamp(5.0, 30.0) {
        let _ = db::record_play_with(&c, id, secs, s.engine.params().speed() as f64, None);
    }
}

/// Unload the interface (called when the window goes to the tray with the setting on).
pub fn unload(app: &AppHandle) {
    let Some(h) = app.try_state::<Headless>() else { return };
    if h.is_active() {
        return;
    }
    h.ack.store(false, Relaxed);
    let app = app.clone();
    std::thread::spawn(move || {
        // Ask the interface to save its queue right now, and wait briefly for it.
        let _ = app.emit_to("main", "ui-unloading", ());
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(1500) {
            if app.state::<Headless>().ack.load(Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let s = app.state::<AppState>();
        if s.main_visible.load(Relaxed) {
            return; // reopened meanwhile
        }
        let saved = db::setting_get(&s.db.lock(), "session").ok().flatten();
        let q = saved.and_then(|v| serde_json::from_value::<QueueState>(v).ok()).unwrap_or_default().normalised();
        let h = app.state::<Headless>();
        *h.state.lock() = Some(q);
        h.active.store(true, Relaxed);
        arm_next(&app);
        if let Some(w) = app.get_webview_window("main") {
            let scale = w.scale_factor().unwrap_or(1.0);
            if let (Ok(size), Ok(pos)) = (w.inner_size(), w.outer_position()) {
                if size.width > 0 {
                    *h.geometry.lock() = Some((size.to_logical(scale), pos.to_logical(scale), w.is_maximized().unwrap_or(false)));
                }
            }
            let _ = w.destroy();
        }
        let _ = s.db.lock().execute_batch("PRAGMA shrink_memory");
        crate::resources::release();
        log::info!("interface unloaded; playing from the tray");
    });
}

/// The interface is ready to save its queue for unloading (`ui_unload_ready`).
pub fn ack(app: &AppHandle) {
    if let Some(h) = app.try_state::<Headless>() {
        h.ack.store(true, Relaxed);
    }
}

/// Open the interface again if it was closed (called when the window is shown). Returns true when
/// a new window is on its way. Built on its own thread: creating a WebView from an event handler
/// or a synchronous command deadlocks on Windows.
pub fn restore(app: &AppHandle) -> bool {
    static BUILDING: AtomicBool = AtomicBool::new(false);
    if app.get_webview_window("main").is_some() {
        return false;
    }
    if BUILDING.swap(true, Relaxed) {
        return true;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let built = app
            .config()
            .app
            .windows
            .iter()
            .find(|w| w.label == "main")
            .ok_or_else(|| "no main window in the configuration".to_string())
            .and_then(|c| {
                let mut b = WebviewWindowBuilder::from_config(&app, c).map_err(|e| e.to_string())?;
                if let Some((size, pos, max)) = *app.state::<Headless>().geometry.lock() {
                    b = b.center().inner_size(size.width, size.height).position(pos.x, pos.y).maximized(max);
                }
                b.build().map_err(|e| e.to_string())
            });
        BUILDING.store(false, Relaxed);
        match built {
            Ok(w) => {
                let _ = w.set_focus();
            }
            Err(e) => log::error!("could not reopen the window: {e}"),
        }
    });
    true
}

/// The reloaded interface takes the queue back. `None` when nothing was unloaded.
pub fn attach(app: &AppHandle) -> Option<QueueState> {
    let h = app.try_state::<Headless>()?;
    if !h.active.swap(false, Relaxed) {
        return None;
    }
    flush_listened(app);
    let mut q = h.state.lock().take()?;
    q.position = app.state::<AppState>().engine.status().position;
    Some(q)
}

fn local_path(s: &AppState, id: i64) -> Option<PathBuf> {
    let t = db::get_track(&s.db.lock(), id).ok().flatten()?;
    if t.source != "local" {
        return None;
    }
    t.path.map(PathBuf::from).filter(|p| p.exists())
}

/// Play the song at `i` (skipping songs that can't play here, such as streams).
fn load_at(app: &AppHandle, mut i: usize, autoplay: bool, start: f64) {
    let s = app.state::<AppState>();
    let h = app.state::<Headless>();
    let tries = h.state.lock().as_ref().map(|q| q.order.len()).unwrap_or(0);
    for _ in 0..tries {
        let id = match h.state.lock().as_ref().and_then(|q| q.id_at(i)) {
            Some(id) => id,
            None => return,
        };
        if let Some(path) = local_path(&s, id) {
            if let Some(q) = h.state.lock().as_mut() {
                q.pos = i;
            }
            s.current_track.store(id, Relaxed);
            song_sound(app, id);
            // "Main parts only" starts every song where its main part does.
            let parts = db::setting_get(&s.db.lock(), "mainPartsSecs").ok().flatten().and_then(|v| v.as_f64()).unwrap_or(0.0);
            let start = if start == 0.0 && parts > 0.0 { crate::mixing::main_part(&s, id, parts).map_or(0.0, |p| p.0) } else { start };
            s.engine.load(LoadRequest { path, track: id as u64, start_secs: start, locked: false, autoplay, loudness: crate::loudness::for_track(&s, id) });
            *h.listened.lock() = (id, 0.0, start);
            announce(app, id);
            arm_next(app);
            return;
        }
        // Not playable without the interface (e.g. a stream): move on.
        let next = h.state.lock().as_mut().and_then(|q| {
            q.pos = i;
            q.next_index(false)
        });
        match next {
            Some(n) if n != i => i = n,
            _ => return,
        }
    }
}

/// The sound this song was last given, or the listener's general one (same rule as the
/// interface, see `src/lib/songSound.ts`).
fn song_sound(app: &AppHandle, id: i64) {
    let s = app.state::<AppState>();
    if !s.setting_bool("rememberSongSound", true) {
        return;
    }
    let sound = {
        let c = s.db.lock();
        // A playlist with its own linked sound keeps it.
        if matches!(db::setting_get(&c, "playlistSoundOn"), Ok(Some(serde_json::Value::Bool(true)))) {
            return;
        }
        db::song_sound(&c, id).ok().flatten().or_else(|| db::setting_get(&c, "baseSound").ok().flatten())
    };
    if let Some(serde_json::Value::Object(mut p)) = sound.and_then(|v| v.get("params").cloned()) {
        crate::mixing::with_target(&s, id, &mut p);
        for (k, v) in &p {
            crate::commands::apply_param(&s, k, v);
        }
        crate::commands::save_params(&s);
        let _ = app.emit("params-changed", crate::commands::params_json(&s));
    }
}

fn arm_next(app: &AppHandle) {
    top_up_radio(app);
    let h = app.state::<Headless>();
    let next_id = h.state.lock().as_ref().and_then(|q| if q.repeat == "one" { None } else { q.next_index(true).and_then(|i| q.id_at(i)) });
    let current = h.state.lock().as_ref().and_then(|q| q.id_at(q.pos));
    crate::mixing::arm(app, current, next_id);
}

/// A radio keeps a few fitting songs waiting here too.
fn top_up_radio(app: &AppHandle) {
    let h = app.state::<Headless>();
    let wanted = h.state.lock().as_ref().filter(|q| q.radio.is_some() && q.order.len() < q.pos + 6).and_then(|q| {
        let from = q.pos.saturating_sub(60);
        Some((q.id_at(q.pos)?, (from..q.order.len()).filter_map(|i| q.id_at(i)).collect::<std::collections::HashSet<_>>()))
    });
    let Some((at, heard)) = wanted else { return };
    let more = crate::recommend::radio(&app.state::<AppState>().db.lock(), at, &heard, 12, db::now()).unwrap_or_default();
    if let Some(q) = h.state.lock().as_mut() {
        for p in more {
            q.order.push(q.queue.len());
            q.queue.push(p.track.id);
        }
    };
}

/// Tray tooltip and the mini player follow the song.
fn announce(app: &AppHandle, id: i64) {
    let s = app.state::<AppState>();
    let t = db::get_track(&s.db.lock(), id).ok().flatten();
    let text = t.as_ref().map(|t| format!("{} — {}", t.title, t.artist.clone().unwrap_or_else(|| "Unknown artist".into()))).unwrap_or_default();
    crate::tray::set_tooltip(app, &text);
    let _ = app.emit("now-playing", serde_json::json!({ "track": t, "params": crate::commands::params_json(&s), "info": null }));
}

fn action(app: &AppHandle, a: &str) {
    let s = app.state::<AppState>();
    let st = s.engine.status();
    let h = app.state::<Headless>();
    let (pos, has_queue) = h.state.lock().as_ref().map(|q| (q.pos, !q.order.is_empty())).unwrap_or((0, false));
    let (verb, arg) = a.split_once(':').unwrap_or((a, ""));
    match verb {
        "playPause" | "toggle" | "play" | "pause" => {
            let playing = st.state == PlayState::Playing;
            if (verb == "play" && playing) || (verb == "pause" && !playing) {
                return;
            }
            if st.state == PlayState::Stopped {
                if has_queue {
                    load_at(app, pos, true, 0.0);
                }
            } else if playing {
                s.engine.pause();
            } else {
                s.engine.play();
            }
        }
        "next" => {
            flush_listened(app);
            let n = h.state.lock().as_ref().and_then(|q| q.next_index(false));
            if let Some(i) = n {
                load_at(app, i, true, 0.0);
            }
        }
        "previous" => {
            if st.position > 3.0 {
                s.engine.seek(0.0);
            } else {
                flush_listened(app);
                let i = h.state.lock().as_ref().map(|q| q.prev_index());
                if let Some(i) = i {
                    load_at(app, i, true, 0.0);
                }
            }
        }
        "hello" => {
            let id = h.state.lock().as_ref().and_then(|q| q.id_at(q.pos));
            if let Some(id) = id {
                announce(app, id);
            }
        }
        "seekBy" => {
            if let Ok(d) = arg.parse::<f64>() {
                s.engine.seek((st.position + d).max(0.0));
            }
        }
        "seekTo" => {
            if let Ok(t) = arg.parse::<f64>() {
                s.engine.seek(t.max(0.0));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(len: usize, pos: usize, repeat: &str) -> QueueState {
        QueueState { queue: (1..=len as i64).collect(), order: (0..len).collect(), pos, shuffle: false, repeat: repeat.into(), position: 0.0, radio: None }
    }

    #[test]
    fn next_and_previous_follow_the_interface_rules() {
        assert_eq!(q(3, 0, "off").next_index(true), Some(1));
        assert_eq!(q(3, 2, "off").next_index(true), None, "the queue ends");
        assert_eq!(q(3, 2, "off").next_index(false), Some(0), "pressing Next wraps");
        assert_eq!(q(3, 2, "all").next_index(true), Some(0));
        assert_eq!(q(3, 1, "one").next_index(true), Some(1), "repeat one replays");
        assert_eq!(q(3, 1, "one").next_index(false), Some(2), "but Next still moves on");
        assert_eq!(q(3, 0, "off").prev_index(), 0);
        assert_eq!(q(3, 0, "all").prev_index(), 2);
        assert_eq!(q(0, 0, "all").next_index(true), None);
    }

    #[test]
    fn reads_the_saved_session_and_repairs_it() {
        let v = serde_json::json!({ "queue": [5, 6, 7], "order": [2, 0], "pos": 9, "shuffle": true, "repeat": "all", "position": 12.5 });
        let s = serde_json::from_value::<QueueState>(v).unwrap().normalised();
        assert_eq!(s.order, vec![0, 1, 2], "order of the wrong length is rebuilt");
        assert_eq!(s.pos, 0);
        assert_eq!(s.id_at(2), Some(7));
        let v = serde_json::json!({ "queue": [1] });
        assert_eq!(serde_json::from_value::<QueueState>(v).unwrap().repeat, "off");
    }
}
