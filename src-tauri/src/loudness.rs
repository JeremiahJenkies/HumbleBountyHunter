//! Background loudness analysis: measures each local track once (BS.1770 integrated loudness
//! and true peak) so normalisation can apply one fixed gain per track — or per album — from the
//! first note, instead of riding the level while a song plays.
//!
//! Polite by design: one thread, at most half of one core (it rests as long as it worked), and
//! it pauses in Gaming Mode, in Lite mode and while normalisation is switched off.
//!
//! The same thread then listens to each song once for its tempo, key, energy and treble limit
//! (`track_features`), which recommendations and quality badges use.

use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

use crate::{db, AppState};

pub fn spawn(app: AppHandle) {
    std::thread::Builder::new()
        .name("sonora-loudness".into())
        .spawn(move || run(app))
        .ok();
}

fn paused(s: &AppState) -> bool {
    resting(s) || !s.engine.params().normalize()
}

/// No background listening at all right now.
fn resting(s: &AppState) -> bool {
    s.gaming.load(Relaxed) || s.setting_bool("liteMode", false) || !s.setting_bool("loudnessAnalysis", true)
}

/// Analyse a few songs' sound. Returns false when there is nothing left to do.
fn analyse_some(app: &AppHandle, s: &AppState) -> bool {
    let batch = match db::features_pending(&s.db.lock(), 6) {
        Ok(b) => b,
        Err(e) => {
            log::warn!("analysis queue: {e}");
            return false;
        }
    };
    if batch.is_empty() {
        return false;
    }
    let mut stored = false;
    for (id, path, hash) in batch {
        if s.quitting.load(Relaxed) || resting(s) {
            break;
        }
        let t = Instant::now();
        let p = std::path::PathBuf::from(&path);
        if p.exists() {
            let f = sonora_engine::features::analyse(&p).unwrap_or_else(|e| {
                log::info!("analysis: {}: {e}", p.display());
                None
            });
            match db::features_store(&s.db.lock(), id, hash.as_deref(), f.as_ref()) {
                Ok(()) => stored = true,
                Err(e) => log::warn!("analysis store: {e}"),
            }
        }
        std::thread::sleep(t.elapsed().min(Duration::from_secs(5)));
    }
    if let Ok(p) = db::features_progress(&s.db.lock()) {
        let _ = app.emit("analysis-progress", p);
    }
    // Songs whose files are missing stay in the queue: don't spin on them.
    stored
}

fn run(app: AppHandle) {
    // Let startup, the first scan and the first song settle.
    std::thread::sleep(Duration::from_secs(20));
    let mut announced = 0i64;
    loop {
        let s = app.state::<AppState>();
        if s.quitting.load(Relaxed) {
            return;
        }
        if resting(&s) {
            std::thread::sleep(Duration::from_secs(10));
            continue;
        }
        // Loudness first (it is audible), then what the songs sound like.
        let waiting = !paused(&s) && db::loudness_pending(&s.db.lock(), 1).is_ok_and(|b| !b.is_empty());
        if !waiting {
            if !analyse_some(&app, &s) {
                std::thread::sleep(Duration::from_secs(30));
            }
            continue;
        }
        let batch = match db::loudness_pending(&s.db.lock(), 8) {
            Ok(b) => b,
            Err(e) => {
                log::warn!("loudness queue: {e}");
                std::thread::sleep(Duration::from_secs(60));
                continue;
            }
        };
        if batch.is_empty() {
            std::thread::sleep(Duration::from_secs(30));
            continue;
        }
        for (id, path, hash) in batch {
            if s.quitting.load(Relaxed) || paused(&s) {
                break;
            }
            let t = Instant::now();
            let p = std::path::PathBuf::from(&path);
            let (lufs, peak) = if p.exists() {
                match sonora_engine::measure_loudness(&p) {
                    Ok(Some(r)) => (Some(r.integrated), Some(r.true_peak_db)),
                    Ok(None) => (None, None),
                    Err(e) => {
                        log::info!("loudness: {}: {e}", p.display());
                        (None, None)
                    }
                }
            } else {
                (None, None)
            };
            if p.exists() {
                if let Err(e) = db::loudness_store(&s.db.lock(), id, hash.as_deref(), lufs, peak) {
                    log::warn!("loudness store: {e}");
                }
            }
            // Rest as long as the work took: at most half of one core.
            std::thread::sleep(t.elapsed().min(Duration::from_secs(5)));
        }
        let progress = db::loudness_progress(&s.db.lock());
        if let Ok((done, total)) = progress {
            if done != announced {
                announced = done;
                let _ = app.emit("loudness-progress", (done, total));
            }
        }
    }
}

/// Loudness to hand the engine for a track, per the "normalizeMode" setting (track or album).
pub fn for_track(s: &AppState, id: i64) -> Option<f32> {
    let c = s.db.lock();
    let album = matches!(db::setting_get(&c, "normalizeMode"), Ok(Some(serde_json::Value::String(m))) if m == "album");
    let r = if album { db::album_loudness(&c, id) } else { db::track_loudness(&c, id) };
    r.ok().flatten()
}
