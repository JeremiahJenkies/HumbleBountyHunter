//! Watched music folders: anything added to, changed in, renamed in or removed from a library
//! folder shows up in SONORA automatically, without a full rescan.
//!
//! File-system events are collected and handled in debounced batches (so a file still being
//! copied is only read once it stops changing). A file that disappears and reappears with the
//! same content (a rename or move inside the library) keeps its library entry, so its playlists,
//! favourites and play history survive.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use notify::{RecursiveMode, Watcher};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use crate::{db, library};

/// Quiet time after the last event before a batch is handled.
const SETTLE: Duration = Duration::from_millis(1500);

pub enum WatchCmd {
    /// Library folders changed: re-read the list and re-watch.
    Refresh,
    Stop,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibraryChange {
    pub added: Vec<String>,
    pub updated: usize,
    pub moved: usize,
    pub removed: usize,
}

impl LibraryChange {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.updated == 0 && self.moved == 0 && self.removed == 0
    }
}

/// Start the watcher thread. `enabled` is read on every batch (setting `watchFolders`).
pub fn spawn(db_path: PathBuf, art_dir: PathBuf, on_change: impl Fn(LibraryChange) + Send + 'static) -> Sender<WatchCmd> {
    let (cmd_tx, cmd_rx) = channel::<WatchCmd>();
    std::thread::Builder::new()
        .name("sonora-watch".into())
        .spawn(move || run(db_path, art_dir, cmd_rx, on_change))
        .expect("spawn watcher");
    let _ = cmd_tx.send(WatchCmd::Refresh);
    cmd_tx
}

fn folders(db_path: &Path) -> Vec<(i64, PathBuf)> {
    db::open(db_path).and_then(|c| db::folders(&c)).map(|f| f.into_iter().map(|f| (f.id, PathBuf::from(f.path))).collect()).unwrap_or_default()
}

fn run(db_path: PathBuf, art_dir: PathBuf, cmds: Receiver<WatchCmd>, on_change: impl Fn(LibraryChange)) {
    let (ev_tx, ev_rx) = channel::<notify::Result<notify::Event>>();
    let mut watcher = match notify::recommended_watcher(ev_tx) {
        Ok(w) => w,
        Err(e) => {
            log::error!("folder watching unavailable: {e}");
            return;
        }
    };
    let mut watched: Vec<(i64, PathBuf)> = vec![];
    let mut pending: HashSet<PathBuf> = HashSet::new();
    let mut last_event = Instant::now();
    loop {
        match cmds.try_recv() {
            Ok(WatchCmd::Stop) => return,
            Ok(WatchCmd::Refresh) => {
                for (_, p) in &watched {
                    let _ = watcher.unwatch(p);
                }
                watched = folders(&db_path);
                for (_, p) in &watched {
                    if let Err(e) = watcher.watch(p, RecursiveMode::Recursive) {
                        log::warn!("can't watch {}: {e}", p.display());
                    }
                }
            }
            Err(_) => {}
        }
        match ev_rx.recv_timeout(Duration::from_millis(300)) {
            Ok(Ok(ev)) => {
                if matches!(ev.kind, notify::EventKind::Access(_)) {
                    continue;
                }
                pending.extend(ev.paths);
                last_event = Instant::now();
            }
            Ok(Err(e)) => log::warn!("watch error: {e}"),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if !pending.is_empty() && last_event.elapsed() >= SETTLE {
            let batch: Vec<PathBuf> = pending.drain().collect();
            match apply(&db_path, &art_dir, &watched, &batch) {
                Ok(ch) if !ch.is_empty() => on_change(ch),
                Ok(_) => {}
                Err(e) => log::warn!("library update failed: {e}"),
            }
        }
    }
}

fn folder_for(watched: &[(i64, PathBuf)], p: &Path) -> Option<i64> {
    watched.iter().filter(|(_, root)| p.starts_with(root)).max_by_key(|(_, root)| root.as_os_str().len()).map(|(id, _)| *id)
}

/// Bring the library in line with what is on disk for `paths` (files or folders).
pub fn apply(db_path: &Path, art_dir: &Path, watched: &[(i64, PathBuf)], paths: &[PathBuf]) -> crate::error::AppResult<LibraryChange> {
    let conn = db::open(db_path)?;
    let mut ch = LibraryChange::default();
    // Rebuild each path from its components so separators are native ("a/b" -> "a\\b" on Windows),
    // matching how scanned paths are stored.
    let paths: Vec<PathBuf> = paths.iter().map(|p| p.components().collect()).collect();
    let paths = &paths[..];

    // Present on disk: audio files directly, or every audio file inside a new/moved folder.
    let mut present: Vec<PathBuf> = vec![];
    let mut gone: Vec<PathBuf> = vec![];
    for p in paths {
        if p.is_dir() {
            for e in walkdir::WalkDir::new(p).into_iter().filter_map(Result::ok) {
                if e.file_type().is_file() && sonora_engine::is_supported(e.path()) {
                    present.push(e.path().to_path_buf());
                }
            }
        } else if p.is_file() {
            if sonora_engine::is_supported(p) {
                present.push(p.clone());
            }
        } else {
            gone.push(p.clone());
        }
    }

    // Library entries whose file (or whole folder) has gone.
    let mut missing: Vec<(i64, String, Option<String>)> = vec![];
    {
        let mut st = conn.prepare_cached(
            "SELECT id, path, hash FROM tracks WHERE source = 'local' AND (path = ?1 OR path LIKE ?2 ESCAPE '\\')",
        )?;
        for g in &gone {
            let s = g.to_string_lossy().to_string();
            let esc = s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            let like = format!("{esc}{}%", std::path::MAIN_SEPARATOR.to_string().replace('\\', "\\\\"));
            let rows = st.query_map(params![s, like], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?;
            for r in rows.flatten() {
                if !Path::new(&r.1).exists() {
                    missing.push(r);
                }
            }
        }
    }
    let mut by_hash: HashMap<String, (i64, String)> =
        missing.iter().filter_map(|(id, p, h)| h.clone().map(|h| (h, (*id, p.clone())))).collect();

    let tx = conn.unchecked_transaction()?;
    for p in &present {
        let ps = p.to_string_lossy().to_string();
        if db::is_hidden(&tx, &ps) {
            continue;
        }
        let known: Option<i64> = tx.query_row("SELECT id FROM tracks WHERE path = ?", [&ps], |r| r.get(0)).optional()?;
        let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        // Rename / move inside the library: same content under a new path keeps its entry.
        if known.is_none() {
            if let Ok(h) = library::quick_hash(p, size) {
                if let Some((id, _old)) = by_hash.remove(&h) {
                    tx.execute("UPDATE tracks SET path = ?, folder_id = COALESCE(?, folder_id) WHERE id = ?", params![ps, folder_for(watched, p), id])?;
                    ch.moved += 1;
                    continue;
                }
            }
        }
        match library::read_track(p, art_dir, folder_for(watched, p)).and_then(|t| db::upsert_local(&tx, &t)) {
            Ok((_, true)) => ch.added.push(p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or(ps)),
            Ok((_, false)) => ch.updated += 1,
            // Usually a file still being written; the next event for it retries.
            Err(e) => log::info!("not imported yet: {} ({e})", p.display()),
        }
    }
    let remove: Vec<i64> = by_hash.values().map(|(id, _)| *id).chain(missing.iter().filter(|(_, _, h)| h.is_none()).map(|(id, _, _)| *id)).collect();
    tx.commit()?;
    if !remove.is_empty() {
        db::remove_tracks(&conn, &remove)?;
        ch.removed = remove.len();
    }
    for (id, root) in watched {
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM tracks WHERE folder_id = ?", [id], |r| r.get(0)).unwrap_or(0);
        let _ = root;
        let _ = db::folder_scanned(&conn, *id, n);
    }
    Ok(ch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn adds_moves_and_removes_files() {
        let dir = std::env::temp_dir().join(format!("sonora-watch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let music = dir.join("Music");
        fs::create_dir_all(music.join("New")).unwrap();
        let db_path = dir.join("lib.db");
        let conn = db::open(&db_path).unwrap();
        let fid = db::add_folder(&conn, &music.to_string_lossy()).unwrap();
        let watched = vec![(fid, music.clone())];
        let fx = Path::new(env!("CARGO_MANIFEST_DIR")).join("engine/tests/fixtures");

        // Drop two songs in.
        fs::copy(fx.join("tone.mp3"), music.join("New/Song A.mp3")).unwrap();
        fs::copy(fx.join("tone.flac"), music.join("Song B.flac")).unwrap();
        fs::write(music.join("cover.jpg"), b"not audio").unwrap();
        let ch = apply(&db_path, &dir.join("art"), &watched, &[music.join("New"), music.join("Song B.flac"), music.join("cover.jpg")]).unwrap();
        assert_eq!(ch.added.len(), 2, "{ch:?}");
        let id_a: i64 = conn.query_row("SELECT id FROM tracks WHERE path LIKE '%Song A.mp3'", [], |r| r.get(0)).unwrap();
        let pl = db::create_playlist(&conn, "Keep", None).unwrap();
        db::add_to_playlist(&conn, pl, &[id_a]).unwrap();

        // Rename: same entry, playlist kept.
        fs::rename(music.join("New/Song A.mp3"), music.join("New/Song A (renamed).mp3")).unwrap();
        let ch = apply(&db_path, &dir.join("art"), &watched, &[music.join("New/Song A.mp3"), music.join("New/Song A (renamed).mp3")]).unwrap();
        assert_eq!((ch.moved, ch.removed, ch.added.len()), (1, 0, 0), "{ch:?}");
        let still: i64 = conn.query_row("SELECT COUNT(*) FROM playlist_tracks WHERE track_id = ?", [id_a], |r| r.get(0)).unwrap();
        assert_eq!(still, 1);

        // Delete a whole sub-folder.
        fs::remove_dir_all(music.join("New")).unwrap();
        let ch = apply(&db_path, &dir.join("art"), &watched, &[music.join("New")]).unwrap();
        assert_eq!(ch.removed, 1, "{ch:?}");
        assert_eq!(db::stats(&conn).unwrap().tracks, 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
