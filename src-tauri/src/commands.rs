//! Tauri commands called by the UI.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sonora_engine::{LoadRequest, PlayState, Status};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::db::{self, TrackQuery};
use crate::error::{AppError, AppResult};
use crate::library::{self, ScanJob};
use crate::soundcloud::{self, availability, license_allows_modification};
use crate::AppState;

type S<'a> = State<'a, AppState>;

// ================================================================ library

#[tauri::command]
pub fn library_tracks(s: S, query: TrackQuery) -> AppResult<db::TrackPage> {
    db::query_tracks(&s.db.lock(), &query)
}

#[tauri::command]
pub fn library_track_ids(s: S, query: TrackQuery) -> AppResult<Vec<i64>> {
    db::query_track_ids(&s.db.lock(), &query)
}

#[tauri::command]
pub fn library_tracks_by_ids(s: S, ids: Vec<i64>) -> AppResult<Vec<db::TrackRow>> {
    db::get_tracks(&s.db.lock(), &ids)
}

#[tauri::command]
pub fn library_track(s: S, id: i64) -> AppResult<Option<db::TrackRow>> {
    db::get_track(&s.db.lock(), id)
}

#[tauri::command]
pub fn library_artists(s: S) -> AppResult<Vec<db::ArtistRow>> {
    db::artists(&s.db.lock())
}

#[tauri::command]
pub fn library_albums(s: S) -> AppResult<Vec<db::AlbumRow>> {
    db::albums(&s.db.lock())
}

#[tauri::command]
pub fn library_genres(s: S) -> AppResult<Vec<db::GenreRow>> {
    db::genres(&s.db.lock())
}

#[tauri::command]
pub fn library_stats(s: S) -> AppResult<db::Stats> {
    db::stats(&s.db.lock())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeData {
    recently_played: Vec<db::TrackRow>,
    most_played: Vec<db::TrackRow>,
    recently_added: Vec<db::TrackRow>,
    recommended: Vec<crate::recommend::Pick>,
    /// Songs to try at the speed you like most.
    for_speed: Option<crate::recommend::SpeedPicks>,
    favourites: Vec<db::TrackRow>,
    playlists: Vec<db::PlaylistRow>,
    stats: db::Stats,
}

#[tauri::command]
pub fn library_home(s: S) -> AppResult<HomeData> {
    let c = s.db.lock();
    Ok(HomeData {
        recently_played: db::recently_played(&c, 12)?,
        most_played: db::most_played(&c, 10)?,
        recently_added: db::recently_added(&c, 12)?,
        recommended: crate::recommend::for_you(&c, 12, &Default::default(), db::now())?,
        for_speed: crate::recommend::for_speed(&c, 12, db::now())?,
        favourites: db::query_tracks(&c, &TrackQuery { favourites_only: true, sort: Some("added".into()), desc: true, limit: Some(12), ..Default::default() })?.rows,
        playlists: db::playlists(&c)?,
        stats: db::stats(&c)?,
    })
}

#[tauri::command]
pub fn library_history(s: S, limit: Option<i64>, offset: Option<i64>) -> AppResult<Vec<db::HistoryEntry>> {
    db::history(&s.db.lock(), limit.unwrap_or(200), offset.unwrap_or(0))
}

#[tauri::command]
pub fn library_clear_history(s: S) -> AppResult<()> {
    db::clear_history(&s.db.lock())
}

#[tauri::command]
pub fn library_record_play(s: S, track_id: i64, seconds: f64, speed: f64, pack: Option<String>) -> AppResult<()> {
    db::record_play_with(&s.db.lock(), track_id, seconds, speed, pack.as_deref().filter(|p| !p.is_empty()))
}

/// Listening summary for [start, end) (unix seconds). `tz_offset_min` = minutes east of UTC, so
/// days and hours are the listener's own.
#[tauri::command]
pub fn listening_summary(s: S, start: i64, end: i64, tz_offset_min: Option<i64>) -> AppResult<crate::stats::Summary> {
    crate::stats::summary(&s.db.lock(), start, end, tz_offset_min.unwrap_or(0))
}

#[tauri::command]
pub fn library_set_favourite(s: S, track_id: i64, favourite: bool) -> AppResult<()> {
    db::set_favourite(&s.db.lock(), track_id, favourite)
}

#[tauri::command]
pub fn library_edit_track(s: S, id: i64, edit: db::TrackEdit, write_to_file: bool) -> AppResult<()> {
    if write_to_file {
        let path = db::get_track(&s.db.lock(), id)?.and_then(|t| t.path);
        if let Some(p) = path {
            library::write_tags(Path::new(&p), &edit)?;
        }
    }
    db::edit_track(&s.db.lock(), id, &edit)
}

#[tauri::command]
pub fn library_remove_tracks(s: S, ids: Vec<i64>) -> AppResult<()> {
    db::remove_tracks(&s.db.lock(), &ids)
}

#[tauri::command]
pub fn library_duplicates(s: S) -> AppResult<Vec<db::DuplicateGroup>> {
    db::duplicates(&s.db.lock())
}

/// Remove database entries whose files were deleted or moved.
/// Merge copies of a song into `keep`. Returns how many entries were folded in.
#[tauri::command]
pub fn library_merge(s: S, keep: i64, others: Vec<i64>) -> AppResult<usize> {
    db::merge_tracks(&s.db.lock(), keep, &others)
}

#[tauri::command]
pub fn library_hidden(s: S) -> AppResult<i64> {
    db::hidden_count(&s.db.lock())
}

/// Bring merged copies back (they return with the scan this starts).
#[tauri::command]
pub fn library_unhide(app: AppHandle, s: S) -> AppResult<usize> {
    let (n, folders) = {
        let c = s.db.lock();
        (db::unhide_all(&c)?, db::folders(&c)?)
    };
    drop(s);
    start_scan(&app, folders.into_iter().map(|f| (f.id, PathBuf::from(f.path))).collect(), vec![], false);
    Ok(n)
}

#[tauri::command]
pub fn library_record_skip(s: S, track_id: i64) -> AppResult<()> {
    db::record_skip(&s.db.lock(), track_id)
}

#[tauri::command]
pub fn library_fix_candidates(s: S) -> AppResult<Vec<crate::fixer::Candidate>> {
    crate::fixer::candidates(&s.db.lock())
}

/// Look one song up on MusicBrainz (only ever called from the Fix my library button).
#[tauri::command]
pub async fn library_fix_lookup(s: S<'_>, id: i64) -> AppResult<Option<crate::fixer::Match>> {
    let t = db::get_track(&s.db.lock(), id)?.ok_or_else(|| AppError::msg("track not found"))?;
    crate::fixer::look_up(&t).await
}

/// Save the chosen fixes. Files are only changed when `write_to_file` is on.
#[tauri::command]
pub async fn library_fix_apply(s: S<'_>, fix: crate::fixer::Fix, write_to_file: bool) -> AppResult<()> {
    let cover = match &fix.cover {
        Some(u) => Some(crate::fixer::fetch_cover(u, &s.art_dir).await?),
        None => None,
    };
    let path = {
        let c = s.db.lock();
        db::edit_track(&c, fix.id, &fix.edit)?;
        if let Some(p) = &cover {
            db::set_artwork(&c, fix.id, p)?;
        }
        db::get_track(&c, fix.id)?.and_then(|t| t.path)
    };
    if let Some(p) = path.filter(|_| write_to_file) {
        library::write_tags(Path::new(&p), &fix.edit)?;
    }
    Ok(())
}

/// (songs analysed for recommendations, all songs)
#[tauri::command]
pub fn library_analysis(s: S) -> AppResult<(i64, i64)> {
    db::features_progress(&s.db.lock())
}

#[tauri::command]
pub fn song_sound_get(s: S, track_id: i64) -> AppResult<Option<Value>> {
    db::song_sound(&s.db.lock(), track_id)
}

#[tauri::command]
pub fn song_sound_set(s: S, track_id: i64, sound: Option<Value>) -> AppResult<()> {
    db::set_song_sound(&s.db.lock(), track_id, sound.as_ref())
}

#[tauri::command]
pub fn song_sounds_clear(s: S) -> AppResult<usize> {
    db::clear_song_sounds(&s.db.lock())
}

#[tauri::command]
pub fn library_missing(s: S, remove: bool) -> AppResult<usize> {
    let c = s.db.lock();
    let ids = db::missing_files(&c)?;
    if remove {
        db::remove_tracks(&c, &ids)?;
    }
    Ok(ids.len())
}

#[tauri::command]
pub fn library_folders(s: S) -> AppResult<Vec<db::FolderRow>> {
    db::folders(&s.db.lock())
}

fn start_scan(app: &AppHandle, folders: Vec<(i64, PathBuf)>, files: Vec<PathBuf>, force: bool) {
    let s = app.state::<AppState>();
    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(old) = s.scan_cancel.lock().replace(cancel.clone()) {
        old.store(true, Relaxed);
    }
    let job = ScanJob { db_path: s.db_path.clone(), art_dir: s.art_dir.clone(), folders, files, force };
    let app = app.clone();
    std::thread::Builder::new()
        .name("sonora-scan".into())
        .spawn(move || {
            let emit_app = app.clone();
            let res = library::run_scan(job, cancel, move |p| {
                let _ = emit_app.emit("scan-progress", p);
            });
            if let Err(e) = res {
                let _ = app.emit("scan-progress", json!({ "phase": "error", "error": e.to_string(), "done": true }));
            }
        })
        .ok();
}

#[tauri::command]
pub fn library_add_folders(app: AppHandle, s: S, paths: Vec<String>) -> AppResult<()> {
    let mut folders = vec![];
    {
        let c = s.db.lock();
        for p in paths {
            let id = db::add_folder(&c, &p)?;
            folders.push((id, PathBuf::from(p)));
        }
    }
    start_scan(&app, folders, vec![], false);
    refresh_watch(&s);
    Ok(())
}

#[tauri::command]
pub fn library_remove_folder(s: S, id: i64, remove_tracks: bool) -> AppResult<()> {
    db::remove_folder(&s.db.lock(), id, remove_tracks)?;
    refresh_watch(&s);
    Ok(())
}

#[tauri::command]
pub fn library_import_files(app: AppHandle, paths: Vec<String>) -> AppResult<()> {
    let files = paths.into_iter().map(PathBuf::from).filter(|p| sonora_engine::is_supported(p)).collect();
    start_scan(&app, vec![], files, true);
    Ok(())
}

#[tauri::command]
pub fn library_rescan(app: AppHandle, s: S, force: bool) -> AppResult<()> {
    let folders = db::folders(&s.db.lock())?.into_iter().map(|f| (f.id, PathBuf::from(f.path))).collect();
    start_scan(&app, folders, vec![], force);
    Ok(())
}

#[tauri::command]
pub fn library_cancel_scan(s: S) {
    if let Some(c) = s.scan_cancel.lock().take() {
        c.store(true, Relaxed);
    }
}

/// First run: copy the bundled original music into the user's data folder and index it.
pub fn import_starter_collection(app: &AppHandle) {
    let s = app.state::<AppState>();
    if s.setting_bool("starterImported", false) {
        return;
    }
    let Ok(src) = app.path().resolve("resources/starter", tauri::path::BaseDirectory::Resource) else { return };
    let dst = s.data_dir.join("Starter Collection");
    if std::fs::create_dir_all(&dst).is_err() {
        return;
    }
    let mut copied = 0;
    if let Ok(rd) = std::fs::read_dir(&src) {
        for e in rd.flatten() {
            let p = e.path();
            if sonora_engine::is_supported(&p) || p.extension().map(|x| x == "txt").unwrap_or(false) {
                if let Some(name) = p.file_name() {
                    if std::fs::copy(&p, dst.join(name)).is_ok() {
                        copied += 1;
                    }
                }
            }
        }
    }
    let _ = db::setting_set(&s.db.lock(), "starterImported", &json!(true));
    if copied > 0 {
        let added = db::add_folder(&s.db.lock(), &dst.to_string_lossy());
        drop(s);
        if let Ok(id) = added {
            start_scan(app, vec![(id, dst)], vec![], false);
        }
    }
}

// ============================================================== playlists

#[tauri::command]
pub fn playlists_list(s: S) -> AppResult<Vec<db::PlaylistRow>> {
    db::playlists(&s.db.lock())
}

#[tauri::command]
pub fn playlist_create(s: S, name: String, description: Option<String>, track_ids: Option<Vec<i64>>) -> AppResult<i64> {
    let c = s.db.lock();
    let id = db::create_playlist(&c, if name.trim().is_empty() { "New playlist" } else { &name }, description.as_deref())?;
    if let Some(ids) = track_ids {
        db::add_to_playlist(&c, id, &ids)?;
    }
    Ok(id)
}

#[tauri::command]
pub fn playlist_update(s: S, id: i64, name: Option<String>, description: Option<String>, pinned: Option<bool>) -> AppResult<()> {
    db::update_playlist(&s.db.lock(), id, name.as_deref(), description.as_deref(), pinned)
}

#[tauri::command]
pub fn playlist_delete(s: S, id: i64) -> AppResult<()> {
    db::delete_playlist(&s.db.lock(), id)
}

#[tauri::command]
pub fn playlist_tracks(s: S, id: i64) -> AppResult<Vec<db::PlaylistEntry>> {
    db::playlist_tracks(&s.db.lock(), id)
}

#[tauri::command]
pub fn playlist_add(s: S, id: i64, track_ids: Vec<i64>) -> AppResult<usize> {
    db::add_to_playlist(&s.db.lock(), id, &track_ids)
}

/// Create a smart playlist, or change an existing playlist's rules (None turns it back to normal).
#[tauri::command]
pub fn playlist_set_rules(s: S, id: Option<i64>, name: Option<String>, rules: Option<crate::smart::Rules>) -> AppResult<i64> {
    let c = s.db.lock();
    if let Some(r) = &rules {
        crate::smart::tracks(&c, r)?; // validate before saving
    }
    let id = match id {
        Some(id) => id,
        None => db::create_playlist(&c, name.as_deref().unwrap_or("Smart playlist"), None)?,
    };
    db::set_playlist_rules(&c, id, rules.as_ref())?;
    Ok(id)
}

/// Preview how many tracks a set of rules matches (for the rule builder).
#[tauri::command]
pub fn smart_preview(s: S, rules: crate::smart::Rules) -> AppResult<Vec<db::TrackRow>> {
    let mut r = rules;
    r.limit = Some(r.limit.unwrap_or(500).min(500));
    crate::smart::tracks(&s.db.lock(), &r)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Membership {
    playlist_id: i64,
    count: i64,
}

/// Which playlists already hold the given tracks (for the Add to playlist picker).
#[tauri::command]
pub fn playlist_membership(s: S, track_ids: Vec<i64>) -> AppResult<Vec<Membership>> {
    Ok(db::playlist_membership(&s.db.lock(), &track_ids)?.into_iter().map(|(playlist_id, count)| Membership { playlist_id, count }).collect())
}

#[tauri::command]
pub fn playlist_set_membership(s: S, id: i64, track_ids: Vec<i64>, on: bool) -> AppResult<()> {
    db::set_playlist_membership(&s.db.lock(), id, &track_ids, on)
}

#[tauri::command]
pub fn playlist_remove(s: S, id: i64, entry_ids: Vec<i64>) -> AppResult<()> {
    db::remove_from_playlist(&s.db.lock(), id, &entry_ids)
}

#[tauri::command]
pub fn playlist_move(s: S, id: i64, from: usize, to: usize) -> AppResult<()> {
    db::move_in_playlist(&s.db.lock(), id, from, to)
}

#[tauri::command]
pub fn playlist_sort(s: S, id: i64, by: String, desc: bool) -> AppResult<()> {
    db::sort_playlist(&s.db.lock(), id, &by, desc)
}

// =============================================================== settings

#[tauri::command]
pub fn settings_get_all(s: S) -> AppResult<serde_json::Map<String, Value>> {
    db::settings_all(&s.db.lock())
}

#[tauri::command]
pub fn settings_set(app: AppHandle, s: S, key: String, value: Value) -> AppResult<()> {
    db::setting_set(&s.db.lock(), &key, &value)?;
    if key == "watchFolders" {
        set_watching(&app, value.as_bool().unwrap_or(true));
    }
    if key == "visualiserFps" || key == "liteMode" {
        s.refresh_visualiser();
    }
    Ok(())
}

/// Start or stop watching library folders for new, changed, renamed and removed music.
pub fn set_watching(app: &AppHandle, on: bool) {
    let s = app.state::<AppState>();
    let mut tx = s.watch_tx.lock();
    if let Some(old) = tx.take() {
        let _ = old.send(crate::watcher::WatchCmd::Stop);
    }
    if on {
        let app2 = app.clone();
        *tx = Some(crate::watcher::spawn(s.db_path.clone(), s.art_dir.clone(), move |ch| {
            let _ = app2.emit("library-changed", ch);
        }));
    }
}

fn refresh_watch(s: &AppState) {
    if let Some(tx) = s.watch_tx.lock().as_ref() {
        let _ = tx.send(crate::watcher::WatchCmd::Refresh);
    }
}

// ================================================================= player

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StatusPayload {
    pub state: &'static str,
    pub position: f64,
    pub duration: Option<f64>,
    pub track: i64,
    pub buffering: bool,
    pub speed: f32,
    pub out_rate: u32,
}

impl StatusPayload {
    pub fn from_status(st: &Status, s: &AppState) -> Self {
        Self {
            state: match st.state {
                PlayState::Playing => "playing",
                PlayState::Paused => "paused",
                PlayState::Stopped => "stopped",
            },
            position: (st.position * 1000.0).round() / 1000.0,
            duration: st.duration,
            track: st.track as i64,
            buffering: st.buffering,
            speed: s.engine.params().speed(),
            out_rate: st.out_rate,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadInfo {
    pub track_id: i64,
    /// Speed/pitch/effects disabled for this track.
    pub locked: bool,
    pub lock_reason: Option<String>,
    pub preview: bool,
    pub licence: Option<String>,
    /// "local" | "soundcloud" | "jamendo"
    pub provider: String,
    /// The track's page on its provider (attribution link).
    pub source_url: Option<String>,
    /// Credit line the UI shows while it plays.
    pub attribution: Option<String>,
}

async fn resolve_playable(s: &AppState, track: &db::TrackRow) -> AppResult<(PathBuf, LoadInfo)> {
    if track.source == "soundcloud" {
        let urn = track.sc_urn.clone().ok_or_else(|| AppError::msg("missing SoundCloud id"))?;
        let avail = availability(track.sc_access.as_deref(), None);
        let (path, preview) = s.sc.fetch_stream(&urn, avail).await?;
        let allowed = license_allows_modification(track.sc_license.as_deref());
        Ok((
            path,
            LoadInfo {
                track_id: track.id,
                locked: !allowed,
                lock_reason: (!allowed).then(|| {
                    format!(
                        "Licence: {}. SoundCloud's API terms don't allow altering this upload, so it plays as published at 1.00x.",
                        soundcloud::license_label(track.sc_license.as_deref())
                    )
                }),
                preview,
                licence: Some(soundcloud::license_label(track.sc_license.as_deref())),
                provider: "soundcloud".into(),
                source_url: track.sc_permalink.clone(),
                attribution: track.sc_user.as_ref().map(|u| format!("by {u} on SoundCloud")),
            },
        ))
    } else if track.source == "jamendo" {
        let ext = db::external(&s.db.lock(), track.id)?.ok_or_else(|| AppError::msg("Jamendo track details missing"))?;
        let licence: crate::providers::Licence = serde_json::from_value(ext.licence.clone()).unwrap_or_default();
        let url = ext.audio_url.clone().ok_or_else(|| AppError::msg("Jamendo doesn't offer a stream for this track"))?;
        let path = stream_buffer(s, "jamendo", &ext.ext_id, "mp3")?;
        if !path.exists() {
            s.jamendo.download_to(&url, &path).await?;
        }
        let allowed = licence.modification_allowed();
        Ok((
            path,
            LoadInfo {
                track_id: track.id,
                locked: !allowed,
                lock_reason: (!allowed).then(|| format!("Licence: {}. It doesn't allow adaptations, so it plays exactly as published.", licence.label)),
                preview: false,
                licence: Some(licence.label.clone()),
                provider: "jamendo".into(),
                source_url: ext.source_url.clone(),
                attribution: ext.attribution.clone(),
            },
        ))
    } else {
        let p = track.path.clone().ok_or_else(|| AppError::msg("track has no file"))?;
        if !Path::new(&p).exists() {
            return Err(AppError::msg(format!("File not found: {p}")));
        }
        Ok((
            PathBuf::from(p),
            LoadInfo { track_id: track.id, locked: false, lock_reason: None, preview: false, licence: None, provider: "local".into(), source_url: None, attribution: None },
        ))
    }
}

/// Temporary playback buffer for streamed audio. Providers like Jamendo allow caching only as far
/// as needed to play, and no offline access: the buffer keeps the current and the previous
/// stream, is never used for anything else, and is wiped at start-up.
fn stream_buffer(s: &AppState, provider: &str, id: &str, ext: &str) -> AppResult<PathBuf> {
    let dir = s.cache_dir.join("stream-buffer");
    std::fs::create_dir_all(&dir)?;
    let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let path = dir.join(format!("{provider}-{safe}.{ext}"));
    // Keep at most one other file (the one playing now while this one loads).
    let mut others: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p != &path)
        .filter_map(|p| std::fs::metadata(&p).and_then(|m| m.modified()).ok().map(|t| (t, p)))
        .collect();
    others.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, p) in others.into_iter().skip(1) {
        let _ = std::fs::remove_file(p);
    }
    Ok(path)
}

#[tauri::command]
pub async fn player_load(s: S<'_>, track_id: i64, start_secs: Option<f64>, autoplay: Option<bool>) -> AppResult<LoadInfo> {
    let track = db::get_track(&s.db.lock(), track_id)?.ok_or_else(|| AppError::msg("track not found"))?;
    let (path, info) = resolve_playable(&s, &track).await?;
    s.current_track.store(track_id, Relaxed);
    // Native sample-rate output: switch the device to the file's own rate (if it can) before
    // loading, so nothing is resampled. Only on an explicit load, never mid-track.
    let match_rate = matches!(db::setting_get(&s.db.lock(), "matchSourceRate"), Ok(Some(Value::Bool(true))));
    let want = if match_rate {
        let p = path.clone();
        tauri::async_runtime::spawn_blocking(move || sonora_engine::probe_info(&p).ok().and_then(|i| i.sample_rate))
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    if let Err(e) = s.engine.set_preferred_rate(want) {
        log::warn!("sample-rate switch failed: {e}");
    }
    s.engine.load(LoadRequest {
        path,
        track: track_id as u64,
        start_secs: start_secs.unwrap_or(0.0),
        locked: info.locked,
        autoplay: autoplay.unwrap_or(true),
        loudness: crate::loudness::for_track(&s, track_id),
    });
    Ok(info)
}

#[tauri::command]
pub fn player_play(s: S) {
    s.engine.play();
}

#[tauri::command]
pub fn player_pause(s: S) {
    s.engine.pause();
}

#[tauri::command]
pub fn player_toggle(s: S) -> bool {
    if s.engine.status().state == PlayState::Playing {
        s.engine.pause();
        false
    } else {
        s.engine.play();
        true
    }
}

/// Pause with a tape-stop slowdown.
#[tauri::command]
pub fn player_tape_stop(s: S) {
    s.engine.tape_stop();
}

#[tauri::command]
pub fn player_stop(s: S) {
    s.engine.stop();
}

#[tauri::command]
pub fn player_seek(s: S, secs: f64) {
    s.engine.seek(secs);
}

/// Repeat part of the song without a gap (A–B loop), or play on.
#[tauri::command]
pub fn player_set_loop(s: S, track_id: i64, range: Option<(f64, f64)>) {
    s.engine.set_loop(range.map(|(a, b)| (track_id as u64, a, b)));
    if let Some((a, b)) = range {
        // Audio decoded ahead may already be past B: start again from inside the loop.
        let pos = s.engine.status().position;
        s.engine.seek(if pos > a && pos < b { pos } else { a });
    }
}

/// Save part of a song as a file, with the sound that is on. Your own files only.
#[tauri::command]
pub async fn clip_export(app: AppHandle, s: S<'_>, track_id: i64, start: f64, end: f64, path: String, format: crate::convert::Format) -> AppResult<()> {
    let t = db::get_track(&s.db.lock(), track_id)?.filter(|t| t.source == "local").ok_or_else(|| AppError::msg("Clips can only be made from your own files."))?;
    let src = PathBuf::from(t.path.ok_or_else(|| AppError::msg("track has no file"))?);
    let out = PathBuf::from(path);
    if out == src {
        return Err(AppError::msg("Choose another name: that would replace the song itself."));
    }
    let Value::Object(sound) = params_json(&s) else { unreachable!() };
    let (loudness, tmp) = (crate::loudness::for_track(&s, track_id), s.cache_dir.join("clips"));
    tauri::async_runtime::spawn_blocking(move || {
        crate::clip::export(&src, start, end, &sound, loudness, &out, format, &tmp, &mut |p| {
            let _ = app.emit("clip-progress", p);
        })
    })
    .await
    .map_err(|e| AppError::msg(e.to_string()))?
}

/// Queue the following track: gapless, or blended in when that is on (local files only).
#[tauri::command]
pub fn player_set_next(app: AppHandle, track_id: Option<i64>, current: Option<i64>) -> bool {
    crate::mixing::arm(&app, current, track_id)
}

/// Songs in the public library.
#[tauri::command]
pub async fn community_list() -> AppResult<Vec<crate::community::Shared>> {
    crate::community::list().await
}

/// Download a song of the public library. Looked up again here, so only listed songs are fetched.
#[tauri::command]
pub async fn community_get(app: AppHandle, s: S<'_>, id: String, format: crate::convert::Format) -> AppResult<()> {
    let x = crate::community::list().await?.into_iter().find(|x| x.id == id).ok_or_else(|| AppError::msg("This song isn't in the public library any more."))?;
    let meta = crate::community::meta(&x);
    s.jobs.add(&app, x.title, crate::downloads::Work::Url { url: x.url, ext: x.ext }, meta, format);
    Ok(())
}

/// Make the package for sharing a song, show it, and open the form it belongs in.
#[tauri::command]
pub async fn community_package(app: AppHandle, share: crate::community::Share) -> AppResult<String> {
    use tauri_plugin_opener::OpenerExt;
    let title = share.title.clone();
    let app2 = app.clone();
    let out = blocking(move || {
        let s = app2.state::<AppState>();
        let dir = dirs::download_dir().unwrap_or_else(|| s.data_dir.join("shared"));
        crate::community::package(&s, &share, &dir)
    })
    .await?;
    let _ = app.opener().reveal_item_in_dir(&out);
    let form: String = url::form_urlencoded::Serializer::new(format!("{}/issues/new?", crate::community::REPO)).append_pair("template", "share-a-song.yml").append_pair("title", &format!("Song: {title}")).finish();
    app.opener().open_url(form, None::<&str>).map_err(|e| AppError::msg(e.to_string()))?;
    Ok(out.to_string_lossy().into_owned())
}

/// The part of a song people remember: [from, to) seconds.
#[tauri::command]
pub async fn song_main_part(app: AppHandle, track_id: i64, secs: f64) -> AppResult<(f64, f64)> {
    blocking(move || crate::mixing::main_part(&app.state::<AppState>(), track_id, secs)).await
}

/// A part for a mix ("main", "random" or "whole"), cut on the beat.
#[tauri::command]
pub async fn mix_cut(app: AppHandle, track_id: i64, kind: String, secs: f64) -> AppResult<crate::mixing::Cut> {
    blocking(move || crate::mixing::cut(&app.state::<AppState>(), track_id, &kind, secs)).await
}

/// Draw a mix into a new song in the library. Emits `mix-progress` (0–1).
#[tauri::command]
pub async fn mix_make(app: AppHandle, title: String, parts: Vec<crate::mixing::MixPart>, format: crate::convert::Format) -> AppResult<i64> {
    blocking(move || crate::mixing::make(&app, &title, &parts, format)).await
}

/// More songs for the radio of a song, leaving out the ones already played or queued.
#[tauri::command]
pub async fn library_radio(app: AppHandle, seed: i64, leave_out: Vec<i64>, limit: usize) -> AppResult<Vec<crate::recommend::Pick>> {
    blocking(move || crate::recommend::radio(&app.state::<AppState>().db.lock(), seed, &leave_out.into_iter().collect(), limit.min(100), db::now())).await
}

/// Which of these songs are in the library.
#[tauri::command]
pub async fn library_find(app: AppHandle, wanted: Vec<crate::mixing::Wanted>) -> AppResult<Vec<Option<i64>>> {
    blocking(move || crate::mixing::find_in_library(&app.state::<AppState>().db.lock(), &wanted)).await
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| AppError::msg(e.to_string()))?
}

#[tauri::command]
pub fn player_status(s: S) -> StatusPayload {
    StatusPayload::from_status(&s.engine.status(), &s)
}

pub fn apply_param(s: &AppState, key: &str, v: &Value) {
    crate::clip::set(s.engine.params(), key, v);
}

pub fn params_json(s: &AppState) -> Value {
    let p = s.engine.params();
    let mut v = params_core_json(p);
    if let Value::Object(m) = &mut v {
        for (i, (name, ..)) in sonora_engine::FX.iter().enumerate() {
            m.insert((*name).to_string(), json!(p.fx(i)));
        }
    }
    v
}

fn params_core_json(p: &sonora_engine::Params) -> Value {
    json!({
        "speed": p.speed(), "semitones": p.semitones(), "preservePitch": p.preserve_pitch(),
        "volume": p.volume(), "muted": p.muted(), "gainDb": p.gain_db(), "balance": p.balance(),
        "normalize": p.normalize(), "eqEnabled": p.eq_enabled(), "eq": p.eq_bands(),
        "bassDb": p.bass_db(), "trebleDb": p.treble_db(), "reverbMix": p.reverb_mix(), "reverbSize": p.reverb_size(),
        "autopanRate": p.autopan_rate(), "autopanDepth": p.autopan_depth(), "lowpassHz": p.lowpass_hz(), "highpassHz": p.highpass_hz(),
        "bypass": p.bypass(), "autoHeadroom": p.auto_headroom(), "eqParametric": p.eq_parametric(),
        "peq": (0..sonora_engine::PEQ_BANDS).map(|i| {
            let b = p.peq_band(i);
            json!({ "enabled": b.enabled, "kind": b.kind.name(), "freq": b.freq, "gainDb": b.gain_db, "q": b.q })
        }).collect::<Vec<_>>(),
    })
}

/// Load the saved audio parameters into the engine at startup.
pub fn restore_audio_settings(s: &AppState) {
    if let Ok(Some(Value::Object(m))) = db::setting_get(&s.db.lock(), "audio") {
        for (k, v) in m.iter() {
            // "Original Audio" is a listening comparison, never restored at launch.
            if k != "bypass" {
                apply_param(s, k, v);
            }
        }
    }
    // A configurable default speed for new sessions.
    if let Ok(Some(v)) = db::setting_get(&s.db.lock(), "defaultSpeed") {
        if let Some(x) = v.as_f64() {
            s.engine.params().set_speed(x as f32);
        }
    }
    if let Ok(Some(Value::String(dev))) = db::setting_get(&s.db.lock(), "outputDevice") {
        if !dev.is_empty() {
            let _ = s.engine.set_output_device(Some(dev));
        }
    }
}

pub fn save_params(s: &AppState) {
    let _ = db::setting_set(&s.db.lock(), "audio", &params_json(s));
}

#[tauri::command]
pub fn player_set_params(app: AppHandle, s: S, params: serde_json::Map<String, Value>) -> Value {
    for (k, v) in params.iter() {
        apply_param(&s, k, v);
    }
    save_params(&s);
    let out = params_json(&s);
    // Keep every window (main + mini player) in sync.
    let _ = app.emit("params-changed", out.clone());
    out
}

#[tauri::command]
pub fn player_get_params(s: S) -> Value {
    params_json(&s)
}

/// The local file a track plays from (library file, or the cached SoundCloud stream).
fn audio_path(s: &AppState, track: &db::TrackRow) -> AppResult<PathBuf> {
    match (&track.path, &track.sc_urn) {
        (Some(p), _) => Ok(PathBuf::from(p)),
        (None, Some(urn)) => {
            let safe: String = urn.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
            let dir = s.cache_dir.join("soundcloud");
            ["mp3", "m4a", "opus"]
                .iter()
                .flat_map(|e| [dir.join(format!("{safe}.{e}")), dir.join(format!("{safe}-preview.{e}"))])
                .find(|p| p.exists())
                .ok_or_else(|| AppError::msg("not cached yet"))
        }
        _ => Err(AppError::msg("no audio")),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackInfoPayload {
    codec: String,
    codec_long: String,
    sample_rate: Option<u32>,
    bits_per_sample: Option<u32>,
    channels: Option<usize>,
    avg_kbps: Option<u32>,
    lossless: bool,
}

/// Real format details of a track's audio file (nothing guessed).
#[tauri::command]
pub async fn audio_track_info(s: S<'_>, track_id: i64) -> AppResult<TrackInfoPayload> {
    let track = db::get_track(&s.db.lock(), track_id)?.ok_or_else(|| AppError::msg("track not found"))?;
    let path = audio_path(&s, &track)?;
    let i = tauri::async_runtime::spawn_blocking(move || sonora_engine::probe_info(&path))
        .await
        .map_err(|e| AppError::msg(e.to_string()))??;
    Ok(TrackInfoPayload {
        codec: i.codec,
        codec_long: i.codec_long,
        sample_rate: i.sample_rate,
        bits_per_sample: i.bits_per_sample,
        channels: i.channels,
        avg_kbps: i.avg_kbps,
        lossless: i.lossless,
    })
}

#[derive(Serialize)]
pub struct EqResponse {
    freqs: Vec<f32>,
    db: Vec<f32>,
}

/// The EQ/tone curve for the current settings, from the same filter designs the engine runs.
#[tauri::command]
pub fn eq_response(s: S, points: Option<usize>) -> EqResponse {
    let freqs = sonora_engine::tone::log_freqs(points.unwrap_or(240).clamp(16, 1024));
    let db = sonora_engine::tone::response_curve(s.engine.params(), &freqs);
    EqResponse { freqs, db }
}

#[tauri::command]
pub async fn player_waveform(s: S<'_>, track_id: i64, points: Option<usize>) -> AppResult<Vec<f32>> {
    let points = points.unwrap_or(600);
    let track = db::get_track(&s.db.lock(), track_id)?.ok_or_else(|| AppError::msg("track not found"))?;
    let path = audio_path(&s, &track)?;
    let key = format!("{}-{}", blake3::hash(path.to_string_lossy().as_bytes()).to_hex(), points);
    let cache = s.cache_dir.join("waveforms").join(format!("{}.json", &key[..40]));
    if let Ok(txt) = std::fs::read_to_string(&cache) {
        if let Ok(v) = serde_json::from_str::<Vec<f32>>(&txt) {
            return Ok(v);
        }
    }
    let peaks = tauri::async_runtime::spawn_blocking(move || sonora_engine::waveform_overview(&path, points))
        .await
        .map_err(|e| AppError::msg(e.to_string()))??;
    let rounded: Vec<f32> = peaks.iter().map(|v| (v * 1000.0).round() / 1000.0).collect();
    let _ = std::fs::create_dir_all(cache.parent().unwrap());
    let _ = std::fs::write(&cache, serde_json::to_string(&rounded).unwrap_or_default());
    Ok(rounded)
}

#[derive(Serialize)]
pub struct Devices {
    devices: Vec<String>,
    current: Option<String>,
}

#[tauri::command]
pub fn audio_devices(s: S) -> Devices {
    Devices { devices: sonora_engine::list_devices(), current: s.engine.current_device() }
}

#[tauri::command]
pub fn audio_set_device(s: S, name: Option<String>) -> AppResult<String> {
    let n = s.engine.set_output_device(name.clone().filter(|n| !n.is_empty()))?;
    db::setting_set(&s.db.lock(), "outputDevice", &json!(name.unwrap_or_default()))?;
    Ok(n)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDiagnostics {
    device: Option<String>,
    out_rate: u32,
    src_rate: u32,
    underruns: u64,
    missed_callbacks: u64,
    callbacks: u64,
    peak_load: f32,
    avg_load: f32,
    lufs_momentary: f32,
    lufs_programme: f32,
    norm_gain_db: f32,
    limiter_gr_db: f32,
    true_peak_db: f32,
    bypass: bool,
    target_lufs: f32,
    ceiling_dbtp: f32,
    /// "bitExact" | "resampled" | "stretched": what the signal path is doing now.
    path: &'static str,
    /// Measured loudness of the playing track (static normalisation), if analysed.
    track_lufs: Option<f32>,
    /// Tracks measured / local tracks.
    loudness_done: i64,
    loudness_total: i64,
}

/// What the signal path is doing now: "bitExact" | "resampled" | "stretched" (cheap to poll).
#[tauri::command]
pub fn audio_signal_path(s: S) -> &'static str {
    let d = s.engine.diagnostics();
    match (d.path, d.bypass) {
        (sonora_engine::PathKind::BitExact, _) => "bitExact",
        (sonora_engine::PathKind::Resampled, _) => "resampled",
        (sonora_engine::PathKind::Stretched, _) => "stretched",
    }
}

/// Live audio quality and performance figures for the diagnostics panel.
#[tauri::command]
pub fn audio_diagnostics(s: S) -> AudioDiagnostics {
    let d = s.engine.diagnostics();
    let progress = db::loudness_progress(&s.db.lock()).unwrap_or((0, 0));
    AudioDiagnostics {
        device: s.engine.current_device(),
        out_rate: d.out_rate,
        src_rate: d.src_rate,
        underruns: d.underruns,
        missed_callbacks: d.missed_callbacks,
        callbacks: d.callbacks,
        peak_load: d.peak_load,
        avg_load: d.avg_load,
        lufs_momentary: d.lufs_momentary,
        lufs_programme: d.lufs_programme,
        norm_gain_db: d.norm_gain_db,
        limiter_gr_db: d.limiter_gr_db,
        true_peak_db: d.true_peak_db,
        bypass: d.bypass,
        target_lufs: sonora_engine::dsp::TARGET_LUFS,
        ceiling_dbtp: sonora_engine::dsp::CEILING_DBTP,
        path: match d.path {
            sonora_engine::PathKind::BitExact => "bitExact",
            sonora_engine::PathKind::Resampled => "resampled",
            sonora_engine::PathKind::Stretched => "stretched",
        },
        track_lufs: crate::loudness::for_track(&s, s.current_track.load(Relaxed)),
        loudness_done: progress.0,
        loudness_total: progress.1,
    }
}

#[tauri::command]
pub fn visualiser_set(s: S, enabled: bool) {
    s.viz_wanted.store(enabled, Relaxed);
    s.refresh_visualiser();
}

// ============================================================= soundcloud

#[tauri::command]
pub async fn sc_status(s: S<'_>) -> AppResult<soundcloud::ScConfigStatus> {
    Ok(s.sc.status().await)
}

#[tauri::command]
pub async fn sc_set_credentials(s: S<'_>, client_id: Option<String>, client_secret: Option<String>) -> AppResult<soundcloud::ScConfigStatus> {
    s.sc.set_credentials(client_id.as_deref(), client_secret.as_deref()).await?;
    Ok(s.sc.status().await)
}

#[tauri::command]
pub async fn sc_connect(app: AppHandle, s: S<'_>) -> AppResult<db::ScAccountRow> {
    use tauri_plugin_opener::OpenerExt;
    let me = s
        .sc
        .connect(|url| app.opener().open_url(url, None::<&str>).map_err(|e| AppError::msg(e.to_string())))
        .await?;
    let acc = db::ScAccountRow {
        user_urn: me["urn"].as_str().map(String::from).unwrap_or_else(|| me["id"].to_string()),
        username: me["username"].as_str().unwrap_or("SoundCloud user").to_string(),
        avatar_url: me["avatar_url"].as_str().map(String::from),
        permalink_url: me["permalink_url"].as_str().map(String::from),
        connected_at: db::now(),
    };
    db::sc_account_set(&s.db.lock(), Some(&acc))?;
    Ok(acc)
}

#[tauri::command]
pub async fn sc_disconnect(s: S<'_>) -> AppResult<()> {
    s.sc.disconnect().await?;
    db::sc_account_set(&s.db.lock(), None)
}

#[tauri::command]
pub fn sc_account(s: S) -> AppResult<Option<db::ScAccountRow>> {
    db::sc_account(&s.db.lock())
}

/// Normalised SoundCloud track for the UI, with availability and licence rules resolved here.
fn sc_track_view(v: &Value) -> Value {
    let access = v["access"].as_str();
    let streamable = v["streamable"].as_bool();
    let license = v["license"].as_str();
    let avail = availability(access, streamable);
    let artwork = v["artwork_url"]
        .as_str()
        .or(v["user"]["avatar_url"].as_str())
        .map(|a| a.replace("-large.", "-t500x500."));
    json!({
        "urn": v["urn"].as_str().map(String::from).unwrap_or_else(|| format!("soundcloud:tracks:{}", v["id"])),
        "title": v["title"],
        "user": v["user"]["username"],
        "userUrl": v["user"]["permalink_url"],
        "userUrn": v["user"]["urn"],
        "permalink": v["permalink_url"],
        "artwork": artwork,
        "genre": v["genre"],
        "duration": v["duration"].as_f64().unwrap_or(0.0) / 1000.0,
        "createdAt": v["created_at"],
        "plays": v["playback_count"],
        "likes": v["favoritings_count"].as_i64().or(v["likes_count"].as_i64()),
        "license": license,
        "licenseLabel": soundcloud::license_label(license),
        "access": access,
        "availability": avail,
        "modifiable": license_allows_modification(license),
    })
}

#[tauri::command]
pub async fn sc_search(s: S<'_>, kind: String, q: String, genre: Option<String>, next: Option<String>) -> AppResult<Value> {
    let res = s.sc.search(&kind, &q, genre.as_deref(), next.as_deref()).await?;
    let items: Vec<Value> = res["collection"].as_array().cloned().unwrap_or_default();
    let mapped: Vec<Value> = match kind.as_str() {
        "users" => items
            .iter()
            .map(|u| {
                json!({ "urn": u["urn"].as_str().map(String::from).unwrap_or_else(|| u["id"].to_string()), "username": u["username"],
                "avatar": u["avatar_url"].as_str().map(|a| a.replace("-large.", "-t500x500.")), "permalink": u["permalink_url"],
                "followers": u["followers_count"], "tracks": u["track_count"], "city": u["city"], "country": u["country"] })
            })
            .collect(),
        "playlists" => items
            .iter()
            .map(|p| {
                json!({ "urn": p["urn"].as_str().map(String::from).unwrap_or_else(|| p["id"].to_string()), "title": p["title"],
                "user": p["user"]["username"], "userUrl": p["user"]["permalink_url"], "permalink": p["permalink_url"],
                "artwork": p["artwork_url"].as_str().map(|a| a.replace("-large.", "-t500x500.")),
                "trackCount": p["track_count"], "duration": p["duration"].as_f64().unwrap_or(0.0) / 1000.0 })
            })
            .collect(),
        _ => items.iter().map(sc_track_view).collect(),
    };
    Ok(json!({ "items": mapped, "next": res["next_href"] }))
}

#[tauri::command]
pub async fn sc_playlist_tracks(s: S<'_>, urn: String) -> AppResult<Vec<Value>> {
    let res = s.sc.playlist_tracks(&urn).await?;
    let items = res["collection"].as_array().or(res.as_array()).cloned().unwrap_or_default();
    Ok(items.iter().map(sc_track_view).collect())
}

#[tauri::command]
pub async fn sc_user_tracks(s: S<'_>, urn: String) -> AppResult<Vec<Value>> {
    let res = s.sc.user_tracks(&urn).await?;
    let items = res["collection"].as_array().or(res.as_array()).cloned().unwrap_or_default();
    Ok(items.iter().map(sc_track_view).collect())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScTrackIn {
    urn: String,
    title: String,
    user: Option<String>,
    user_url: Option<String>,
    permalink: Option<String>,
    artwork: Option<String>,
    genre: Option<String>,
    duration: f64,
    license: Option<String>,
    access: Option<String>,
}

/// Store SoundCloud tracks locally (metadata only) so they can be queued, favourited and listed.
#[tauri::command]
pub fn sc_remember(s: S, tracks: Vec<ScTrackIn>) -> AppResult<Vec<i64>> {
    let c = s.db.lock();
    tracks
        .iter()
        .map(|t| {
            db::upsert_soundcloud(
                &c,
                &db::ScTrack {
                    urn: &t.urn,
                    title: &t.title,
                    user: t.user.as_deref().unwrap_or("SoundCloud"),
                    user_url: t.user_url.as_deref(),
                    permalink: t.permalink.as_deref(),
                    artwork: t.artwork.as_deref(),
                    genre: t.genre.as_deref(),
                    duration: t.duration,
                    license: t.license.as_deref(),
                    access: t.access.as_deref(),
                },
            )
        })
        .collect()
}

// ============================================================ gaming mode

pub fn set_gaming(app: &AppHandle, on: bool) {
    let s = app.state::<AppState>();
    s.gaming.store(on, Relaxed);
    s.refresh_visualiser();
    let _ = db::setting_set(&s.db.lock(), "gamingMode", &json!(on));
    let hide = s.setting_bool("gamingHideWindow", true);
    let mini = s.setting_bool("gamingMiniPlayer", false);
    drop(s);
    crate::tray::set_gaming_checked(app, on);
    if on {
        if hide {
            crate::hide_main(app);
        }
        if mini {
            let _ = open_mini(app, true);
        }
    }
    let _ = app.emit("gaming-changed", on);
}

#[tauri::command]
pub fn gaming_set(app: AppHandle, on: bool) {
    set_gaming(&app, on);
}

#[tauri::command]
pub fn gaming_get(s: S) -> bool {
    s.gaming.load(Relaxed)
}

// ================================================================ windows

pub fn open_mini(app: &AppHandle, on_top: bool) -> AppResult<()> {
    if let Some(w) = app.get_webview_window("mini") {
        let _ = w.show();
        let _ = w.set_always_on_top(on_top);
        let _ = w.set_focus();
        return Ok(());
    }
    WebviewWindowBuilder::new(app, "mini", WebviewUrl::App("index.html#mini".into()))
        .title("HumbleBountyHunter mini player")
        .inner_size(460.0, 124.0)
        .min_inner_size(340.0, 116.0)
        .max_inner_size(720.0, 220.0)
        .decorations(false)
        .transparent(true)
        .resizable(true)
        .always_on_top(on_top)
        // On the Mac this is what lets it float over a game in its own full-screen space.
        .visible_on_all_workspaces(true)
        .skip_taskbar(false)
        .shadow(true)
        // Every window must use the same WebView2 options, or the second one fails to open.
        .additional_browser_args(app.config().app.windows.first().and_then(|w| w.additional_browser_args.as_deref()).unwrap_or_default())
        .build()
        .map_err(|e| AppError::msg(e.to_string()))?;
    Ok(())
}

#[tauri::command]
pub fn mini_open(app: AppHandle, on_top: Option<bool>) -> AppResult<()> {
    open_mini(&app, on_top.unwrap_or(true))
}

#[tauri::command]
pub fn mini_close(app: AppHandle) {
    if let Some(w) = app.get_webview_window("mini") {
        let _ = w.close();
    }
}

#[tauri::command]
pub fn mini_set_on_top(app: AppHandle, on_top: bool) {
    if let Some(w) = app.get_webview_window("mini") {
        let _ = w.set_always_on_top(on_top);
    }
}

#[tauri::command]
pub fn window_show_main(app: AppHandle) {
    crate::show_main(&app);
}

/// The interface itself is (or stops) playing, so the tray must not close it.
#[tauri::command]
pub fn ui_playing(s: S, on: bool) {
    s.ui_playing.store(on, Relaxed);
}

#[tauri::command]
pub fn app_quit(app: AppHandle, s: S) {
    s.quitting.store(true, Relaxed);
    s.engine.stop();
    app.exit(0);
}

#[tauri::command]
pub fn app_info(app: AppHandle, s: S) -> Value {
    json!({
        "version": app.package_info().version.to_string(),
        "dataDir": s.data_dir,
        "cacheDir": s.cache_dir,
        "formats": sonora_engine::SUPPORTED_EXTENSIONS,
    })
}

#[tauri::command]
pub fn tray_now_playing(app: AppHandle, text: String) {
    crate::tray::set_tooltip(&app, &text);
}

// ============================================================ providers, search, discover

use crate::providers::{self, jamendo, Licence, ProviderInfo, UnifiedTrack};

fn local_view(t: &db::TrackRow) -> UnifiedTrack {
    UnifiedTrack {
        id: format!("local:{}", t.id),
        provider_id: "local".into(),
        provider_name: "Your library".into(),
        ext_id: t.id.to_string(),
        title: t.title.clone(),
        artist: t.artist.clone(),
        album: t.album.clone(),
        artwork: t.artwork.clone(),
        duration: Some(t.duration).filter(|d| *d > 0.0),
        genre: t.genre.clone(),
        release_date: t.year.map(|y| y.to_string()),
        source_url: None,
        playback_ref: Some(format!("library:{}", t.id)),
        licence: Licence { label: "Your file".into(), playback_allowed: true, derivatives: Some(true), ..Default::default() },
        attribution: None,
        availability: "playable".into(),
        audio_format: t.path.as_deref().and_then(|p| Path::new(p).extension()).map(|e| e.to_string_lossy().to_uppercase()),
        library_id: Some(t.id),
        also_on: vec![],
        raw: None,
    }
}

/// A remembered external track (Jamendo, SoundCloud) as a unified track.
fn row_view(c: &rusqlite::Connection, t: &db::TrackRow) -> UnifiedTrack {
    if t.source == "local" {
        return local_view(t);
    }
    let mut u = local_view(t);
    u.provider_id = t.source.clone();
    u.provider_name = if t.source == "soundcloud" { "SoundCloud".into() } else if t.source == "jamendo" { "Jamendo".into() } else { t.source.clone() };
    u.audio_format = None;
    if let Ok(Some(ext)) = db::external(c, t.id) {
        u.id = format!("{}:{}", ext.provider, ext.ext_id);
        u.ext_id = ext.ext_id;
        u.source_url = ext.source_url;
        u.playback_ref = ext.audio_url;
        u.attribution = ext.attribution;
        u.licence = serde_json::from_value(ext.licence).unwrap_or_default();
    } else if t.source == "soundcloud" {
        u.id = format!("soundcloud:{}", t.sc_urn.clone().unwrap_or_default());
        u.artist = t.sc_user.clone();
        u.source_url = t.sc_permalink.clone();
        u.licence = Licence {
            label: soundcloud::license_label(t.sc_license.as_deref()),
            playback_allowed: true,
            derivatives: Some(license_allows_modification(t.sc_license.as_deref())),
            ..Default::default()
        };
        u.attribution = t.sc_user.as_ref().map(|x| format!("by {x} on SoundCloud"));
    }
    u
}

fn sc_unified(v: &Value) -> UnifiedTrack {
    let view = sc_track_view(v);
    let urn = view["urn"].as_str().unwrap_or_default().to_string();
    let user = view["user"].as_str().map(String::from);
    UnifiedTrack {
        id: format!("soundcloud:{urn}"),
        provider_id: "soundcloud".into(),
        provider_name: "SoundCloud".into(),
        ext_id: urn.clone(),
        title: view["title"].as_str().unwrap_or("Untitled").to_string(),
        attribution: user.as_ref().map(|u| format!("by {u} on SoundCloud")),
        artist: user,
        album: None,
        artwork: view["artwork"].as_str().map(String::from),
        duration: view["duration"].as_f64().filter(|d| *d > 0.0),
        genre: view["genre"].as_str().filter(|g| !g.is_empty()).map(String::from),
        release_date: view["createdAt"].as_str().map(|d| d.chars().take(10).collect()),
        source_url: view["permalink"].as_str().map(String::from),
        playback_ref: Some(urn),
        licence: Licence {
            label: view["licenseLabel"].as_str().unwrap_or("All rights reserved").to_string(),
            playback_allowed: matches!(view["availability"].as_str(), Some("playable" | "preview")),
            derivatives: Some(view["modifiable"].as_bool().unwrap_or(false)),
            ..Default::default()
        },
        availability: view["availability"].as_str().unwrap_or("unavailable").to_string(),
        audio_format: None,
        library_id: None,
        also_on: vec![],
        raw: Some(view),
    }
}

async fn sc_ready(s: &AppState) -> bool {
    s.sc.status().await.has_credentials
}

#[tauri::command]
pub async fn providers_list(s: S<'_>) -> AppResult<Vec<ProviderInfo>> {
    let sc = sc_ready(&s).await;
    Ok(vec![
        ProviderInfo { id: "local", name: "Your library", connected: true, needs: None, can_search: true, can_play: true, can_modify_audio: "always" },
        ProviderInfo {
            id: "soundcloud",
            name: "SoundCloud",
            connected: sc,
            needs: (!sc).then(|| "SoundCloud app credentials (registration needs SoundCloud Artist Pro)".to_string()),
            can_search: true,
            can_play: true,
            can_modify_audio: "when the licence allows",
        },
        ProviderInfo {
            id: "jamendo",
            name: "Jamendo",
            connected: s.jamendo.configured(),
            needs: (!s.jamendo.configured()).then(|| "a free Jamendo API client ID".to_string()),
            can_search: true,
            can_play: true,
            can_modify_audio: "unless the licence is No-Derivatives",
        },
        ProviderInfo { id: "uploads", name: "Artist uploads", connected: false, needs: Some("planned".into()), can_search: false, can_play: false, can_modify_audio: "planned" },
    ])
}

/// Save a Jamendo client ID after checking it with one API request. Empty clears it.
#[tauri::command]
pub async fn jamendo_set_client_id(s: S<'_>, client_id: Option<String>) -> AppResult<bool> {
    let id = client_id.map(|x| x.trim().to_string()).filter(|x| !x.is_empty());
    let previous = db::setting_get(&s.db.lock(), "jamendoClientId").ok().flatten().and_then(|v| v.as_str().map(String::from));
    s.jamendo.set_client_id(id.clone());
    if id.is_some() {
        if let Err(e) = s.jamendo.verify().await {
            s.jamendo.set_client_id(previous);
            return Err(e);
        }
    }
    db::setting_set(&s.db.lock(), "jamendoClientId", &json!(id.clone().unwrap_or_default()))?;
    Ok(id.is_some())
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    tracks: Vec<UnifiedTrack>,
    artists: Vec<Value>,
    albums: Vec<Value>,
    /// provider id -> error message (one failing provider never hides the others)
    errors: std::collections::HashMap<String, String>,
    /// providers that may have another page
    more: Vec<String>,
}

fn attach_library_ids(s: &AppState, tracks: &mut [UnifiedTrack]) {
    let keys: Vec<(String, String)> = tracks.iter().filter(|t| t.provider_id == "jamendo").map(|t| (t.provider_id.clone(), t.ext_id.clone())).collect();
    if let Ok(map) = db::external_ids(&s.db.lock(), &keys) {
        for t in tracks.iter_mut() {
            if let Some(id) = map.get(&t.id) {
                t.library_id = Some(*id);
            }
        }
    }
}

/// One search across every connected provider. `kind`: tracks | artists | albums.
#[tauri::command]
pub async fn search_all(
    s: S<'_>,
    q: String,
    kind: Option<String>,
    providers: Option<Vec<String>>,
    genre: Option<String>,
    sort: Option<String>,
    page: Option<i64>,
) -> AppResult<SearchResult> {
    const PAGE: i64 = 30;
    let kind = kind.unwrap_or_else(|| "tracks".into());
    let page = page.unwrap_or(0).max(0);
    let want = |p: &str| providers.as_ref().map_or(true, |v| v.iter().any(|x| x == p));
    let q = q.trim().to_string();
    let mut out = SearchResult::default();
    if q.is_empty() && genre.is_none() {
        return Ok(out);
    }

    let local_fut = async {
        if !want("local") || kind != "tracks" {
            return None;
        }
        Some(db::search_local(&s.db.lock(), &q, genre.as_deref(), PAGE, page * PAGE).map(|rows| rows.iter().map(local_view).collect::<Vec<_>>()))
    };
    let jam_fut = async {
        if !want("jamendo") || !s.jamendo.configured() {
            return None;
        }
        let mut p: Vec<(&str, String)> = vec![("limit", PAGE.to_string()), ("offset", (page * PAGE).to_string())];
        if !q.is_empty() {
            p.push(if kind == "tracks" { ("search", q.clone()) } else { ("namesearch", q.clone()) });
        }
        if let Some(g) = &genre {
            p.push(("tags", g.to_lowercase()));
        }
        match jamendo::order_param(&kind, sort.as_deref().unwrap_or("relevance")) {
            Some(o) => p.push(("order", o.into())),
            // Browsing a genre without a search has no "best match".
            None if q.is_empty() => p.push(("order", "popularity_month".into())),
            None => {}
        }
        Some(match kind.as_str() {
            "artists" => s.jamendo.get("artists", &p).await.map(|r| (vec![], r.iter().filter_map(|v| jamendo::map_entity("artist", v)).collect())),
            "albums" => s.jamendo.get("albums", &[p.clone(), vec![("imagesize", "300".into())]].concat()).await.map(|r| (vec![], r.iter().filter_map(|v| jamendo::map_entity("album", v)).collect())),
            _ => s.jamendo.tracks(&p).await.map(|t| (t, vec![])),
        })
    };
    let sc_fut = async {
        if !want("soundcloud") || kind != "tracks" || q.is_empty() || !sc_ready(&s).await {
            return None;
        }
        Some(s.sc.search("tracks", &q, genre.as_deref(), None).await.map(|res| {
            res["collection"].as_array().map(|a| a.iter().map(sc_unified).collect::<Vec<_>>()).unwrap_or_default()
        }))
    };
    let (local, jam, sc) = futures::join!(local_fut, jam_fut, sc_fut);

    let mut tracks = vec![];
    match local {
        Some(Ok(t)) => {
            if t.len() as i64 == PAGE {
                out.more.push("local".into());
            }
            tracks.extend(t)
        }
        Some(Err(e)) => {
            out.errors.insert("local".into(), e.to_string());
        }
        None => {}
    }
    match jam {
        Some(Ok((t, ents))) => {
            if t.len() as i64 == PAGE || ents.len() as i64 == PAGE {
                out.more.push("jamendo".into());
            }
            tracks.extend(t);
            if kind == "artists" {
                out.artists = ents;
            } else {
                out.albums = ents;
            }
        }
        Some(Err(e)) => {
            out.errors.insert("jamendo".into(), e.to_string());
        }
        None => {}
    }
    match sc {
        Some(Ok(t)) => tracks.extend(t),
        Some(Err(e)) => {
            out.errors.insert("soundcloud".into(), e.to_string());
        }
        None => {}
    }
    attach_library_ids(&s, &mut tracks);
    out.tracks = providers::dedupe(tracks);
    Ok(out)
}

/// Instant suggestions from the local library (titles and artists), as you type.
#[tauri::command]
pub fn search_suggest(s: S, q: String) -> AppResult<Vec<String>> {
    let q = q.trim();
    if q.len() < 2 {
        return Ok(vec![]);
    }
    let rows = db::search_local(&s.db.lock(), q, None, 12, 0)?;
    let mut out: Vec<String> = vec![];
    for r in rows {
        for cand in [Some(r.title.clone()), r.artist.clone()].into_iter().flatten() {
            if cand.to_lowercase().contains(&q.to_lowercase()) && !out.iter().any(|x| x.eq_ignore_ascii_case(&cand)) {
                out.push(cand);
            }
        }
    }
    out.truncate(8);
    Ok(out)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverSection {
    id: String,
    title: String,
    subtitle: String,
    provider: String,
    tracks: Vec<UnifiedTrack>,
    error: Option<String>,
}

/// The Discover page. Only real catalogue data: Jamendo's own popularity ordering, the local
/// library and your listening history. No invented counts or trends.
#[tauri::command]
pub async fn discover_sections(s: S<'_>) -> AppResult<Value> {
    let jam = s.jamendo.configured();
    let genres = db::top_genres(&s.db.lock(), 3).unwrap_or_default();
    let tag_sets: Vec<(&str, &str, &str, Vec<(&str, String)>)> = vec![
        ("trending", "Trending Independent Music", "Most popular on Jamendo this week", vec![("order", "popularity_week".into())]),
        ("new", "Recently Added", "Newest releases on Jamendo", vec![("order", "releasedate_desc".into())]),
        ("electronic", "Popular Electronic", "Jamendo · electronic", vec![("tags", "electronic".into()), ("order", "popularity_month".into())]),
        ("hiphop", "Hip-Hop", "Jamendo · hip-hop", vec![("tags", "hiphop".into()), ("order", "popularity_month".into())]),
        ("phonk", "Phonk", "Jamendo · phonk", vec![("tags", "phonk".into()), ("order", "popularity_month".into())]),
        ("pop", "Pop", "Jamendo · pop", vec![("tags", "pop".into()), ("order", "popularity_month".into())]),
        ("rock", "Rock", "Jamendo · rock", vec![("tags", "rock".into()), ("order", "popularity_month".into())]),
        ("ambient", "Ambient", "Jamendo · ambient", vec![("tags", "ambient".into()), ("order", "popularity_month".into())]),
        ("classical", "Classical", "Jamendo · classical", vec![("tags", "classical".into()), ("order", "popularity_month".into())]),
        ("instrumental", "Instrumental", "Jamendo · no vocals", vec![("vocalinstrumental", "instrumental".into()), ("order", "popularity_month".into())]),
    ];
    let jam_futs = tag_sets.iter().map(|(_, _, _, p)| {
        let mut p = p.clone();
        p.push(("limit", "16".into()));
        let s = &s;
        async move {
            if jam {
                Some(s.jamendo.tracks(&p).await)
            } else {
                None
            }
        }
    });
    let rec_fut = async {
        if !jam || genres.is_empty() {
            return None;
        }
        let tags = genres.iter().map(|g| g.to_lowercase().replace([' ', '-'], "")).collect::<Vec<_>>().join(" ");
        Some(s.jamendo.tracks(&[("fuzzytags", tags), ("order", "popularity_month".into()), ("limit", "16".into())]).await)
    };
    let (results, rec) = futures::join!(futures::future::join_all(jam_futs), rec_fut);

    let mut sections: Vec<DiscoverSection> = vec![];
    // Recommended For You: your most-listened genres, from your library and (if set up) Jamendo.
    {
        let c = s.db.lock();
        let now = db::now();
        let mut tracks: Vec<UnifiedTrack> = crate::recommend::for_you(&c, 16, &Default::default(), now).unwrap_or_default().iter().map(|p| local_view(&p.track)).collect();
        if let Ok(Some(sp)) = crate::recommend::for_speed(&c, 16, now) {
            sections.push(DiscoverSection {
                id: "for-speed".into(),
                title: format!("Would sound good at {:.2}x", sp.speed),
                subtitle: "Like the songs you already play at that speed".into(),
                provider: "local".into(),
                tracks: sp.picks.iter().map(|p| local_view(&p.track)).collect(),
                error: None,
            });
        }
        drop(c);
        let mut err = None;
        match rec {
            Some(Ok(t)) => tracks.extend(t),
            Some(Err(e)) => err = Some(e.to_string()),
            None => {}
        }
        attach_library_ids(&s, &mut tracks);
        let subtitle = "By tempo, key and energy, and by what you replay and skip".to_string();
        sections.insert(0, DiscoverSection { id: "for-you".into(), title: "Recommended For You".into(), subtitle, provider: "mixed".into(), tracks: providers::dedupe(tracks), error: err });
    }
    {
        let c = s.db.lock();
        let rows = db::recently_discovered(&c, 30, 16).unwrap_or_default();
        let tracks = rows.iter().map(|r| row_view(&c, r)).collect();
        sections.push(DiscoverSection { id: "discovered".into(), title: "Recently Discovered".into(), subtitle: "Streamed tracks you first played in the last 30 days".into(), provider: "mixed".into(), tracks, error: None });
    }
    for ((id, title, sub, _), r) in tag_sets.iter().zip(results) {
        let (mut tracks, error) = match r {
            Some(Ok(t)) => (t, None),
            Some(Err(e)) => (vec![], Some(e.to_string())),
            None => (vec![], None),
        };
        attach_library_ids(&s, &mut tracks);
        sections.push(DiscoverSection { id: (*id).into(), title: (*title).into(), subtitle: (*sub).into(), provider: "jamendo".into(), tracks, error });
    }
    Ok(json!({ "jamendoReady": jam, "sections": sections }))
}

/// Remember streamed tracks (metadata + licence only) and return their library ids for playback.
#[tauri::command]
pub fn providers_remember(s: S, tracks: Vec<UnifiedTrack>) -> AppResult<Vec<i64>> {
    let c = s.db.lock();
    tracks
        .iter()
        .map(|t| match t.provider_id.as_str() {
            "local" => t.library_id.ok_or_else(|| AppError::msg("missing library id")),
            "jamendo" => {
                if t.playback_ref.as_deref().map_or(true, |u| !u.starts_with("https://")) {
                    return Err(AppError::msg(format!("“{}” has no stream on Jamendo", t.title)));
                }
                db::upsert_external(&c, t)
            }
            other => Err(AppError::msg(format!("{other} tracks are played through their own page"))),
        })
        .collect()
}

// ============================================================ discord

#[tauri::command]
pub fn discord_configure(s: S, enabled: bool, app_id: Option<String>) -> AppResult<()> {
    let app_id = app_id.map(|x| x.trim().to_string()).filter(|x| !x.is_empty());
    if let Some(id) = &app_id {
        if !(id.len() >= 15 && id.chars().all(|c| c.is_ascii_digit())) {
            return Err(AppError::msg("A Discord application ID is a long number (Developer Portal → your app → Application ID)"));
        }
    }
    {
        let c = s.db.lock();
        db::setting_set(&c, "discordEnabled", &json!(enabled))?;
        db::setting_set(&c, "discordAppId", &json!(app_id.clone().unwrap_or_default()))?;
    }
    let _ = s.discord.lock().send(crate::discord::Msg::Configure { enabled, app_id });
    Ok(())
}

#[tauri::command]
pub fn discord_presence(s: S, presence: Option<crate::discord::Presence>) {
    let _ = s.discord.lock().send(crate::discord::Msg::Update(presence));
}

// ============================================================ phone remote & wi-fi sharing

fn inbox_dir(app: &AppHandle) -> PathBuf {
    let music = app.path().audio_dir().unwrap_or_else(|_| app.state::<AppState>().data_dir.clone());
    // Keep using the folder from before the rename, so phone uploads stay in one place.
    let old = music.join("SONORA Inbox");
    if old.is_dir() {
        old
    } else {
        music.join("HumbleBountyHunter Inbox")
    }
}

pub fn remote_start(app: &AppHandle) -> Result<crate::remote::RemoteInfo, String> {
    let s = app.state::<AppState>();
    if let Some(r) = s.remote.lock().as_ref() {
        return Ok(r.info(&inbox_dir(app)));
    }
    let inbox = inbox_dir(app);
    std::fs::create_dir_all(&inbox).map_err(|e| format!("Couldn't create {}: {e}", inbox.display()))?;
    // The inbox is a normal library folder, so uploads are imported by the folder watcher.
    {
        let c = s.db.lock();
        let p = inbox.to_string_lossy().to_string();
        let known = db::folders(&c).map(|f| f.iter().any(|x| x.path == p)).unwrap_or(false);
        if !known {
            let _ = db::add_folder(&c, &p);
        }
    }
    refresh_watch(&s);
    let tokens: Vec<String> = db::setting_get(&s.db.lock(), "remoteTokens").ok().flatten()
        .and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    let r = crate::remote::Remote::start(app, tokens, inbox.clone())?;
    let info = r.info(&inbox);
    *s.remote.lock() = Some(r);
    Ok(info)
}

#[tauri::command]
pub fn remote_set(app: AppHandle, s: S, enabled: bool) -> AppResult<crate::remote::RemoteInfo> {
    db::setting_set(&s.db.lock(), "remoteEnabled", &json!(enabled))?;
    if enabled {
        return remote_start(&app).map_err(AppError::msg);
    }
    if let Some(r) = s.remote.lock().take() {
        r.stop();
    }
    Ok(crate::remote::RemoteInfo { running: false, url: None, pair_url: None, pin: None, qr_svg: None, devices: 0, inbox: Some(inbox_dir(&app).to_string_lossy().to_string()), error: None })
}

#[tauri::command]
pub fn remote_info(app: AppHandle, s: S) -> crate::remote::RemoteInfo {
    match s.remote.lock().as_ref() {
        Some(r) => r.info(&inbox_dir(&app)),
        None => crate::remote::RemoteInfo { running: false, url: None, pair_url: None, pin: None, qr_svg: None, devices: 0, inbox: Some(inbox_dir(&app).to_string_lossy().to_string()), error: None },
    }
}

/// Unpair every phone (they'll need the PIN or QR code again).
#[tauri::command]
pub fn remote_forget(app: AppHandle, s: S) -> AppResult<crate::remote::RemoteInfo> {
    db::setting_set(&s.db.lock(), "remoteTokens", &json!([]))?;
    let running = s.remote.lock().take();
    if let Some(r) = running {
        r.stop();
        std::thread::sleep(std::time::Duration::from_millis(500));
        return remote_start(&app).map_err(AppError::msg);
    }
    Ok(remote_info(app.clone(), s))
}

// ============================================================ library backups

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupsPayload {
    folder: String,
    library: String,
    backups: Vec<crate::backup::BackupInfo>,
}

#[tauri::command]
pub fn library_backups(s: S) -> BackupsPayload {
    BackupsPayload {
        folder: crate::backup::backups_dir(&s.data_dir).to_string_lossy().to_string(),
        library: s.db_path.to_string_lossy().to_string(),
        backups: crate::backup::list(&s.data_dir),
    }
}

#[tauri::command]
pub fn library_backup_now(s: S) -> AppResult<crate::backup::BackupInfo> {
    crate::backup::backup(&s.db.lock(), &s.data_dir, "manual")
}

/// Restore a backup: takes effect after HumbleBountyHunter restarts (done automatically).
#[tauri::command]
pub fn library_restore(app: AppHandle, s: S, name: String) -> AppResult<()> {
    crate::backup::request_restore(&s.data_dir, &name)?;
    app.restart();
}

// ============================================================ artwork colours

/// The cover's colours for the Now Playing backdrop (cached for the session).
#[tauri::command]
pub async fn artwork_palette(app: AppHandle, path: String) -> Option<crate::art::Palette> {
    let cache = app.path().app_cache_dir().ok()?;
    tauri::async_runtime::spawn_blocking(move || crate::art::palette(&cache, std::path::Path::new(&path))).await.ok().flatten()
}

// ============================================================ lyrics

/// Lyrics for a local track (a `.lrc` file beside it, else embedded tags), or null.
#[tauri::command]
pub async fn track_lyrics(s: S<'_>, track_id: i64) -> AppResult<Option<crate::lyrics::Lyrics>> {
    let track = db::get_track(&s.db.lock(), track_id)?.ok_or_else(|| AppError::msg("track not found"))?;
    let Some(path) = track.path.filter(|_| track.source == "local").map(std::path::PathBuf::from) else {
        return Ok(None);
    };
    Ok(tauri::async_runtime::spawn_blocking(move || crate::lyrics::for_file(&path)).await.unwrap_or(None))
}

// ============================================================ tray-only playback

/// The reloaded interface takes back the queue that played while it was unloaded.
#[tauri::command]
pub fn player_ui_attach(app: AppHandle) -> Option<crate::headless::QueueState> {
    crate::headless::attach(&app)
}

/// The interface has saved its queue and may be unloaded.
#[tauri::command]
pub fn ui_unload_ready(app: AppHandle) {
    crate::headless::ack(&app);
}

/// Memory and CPU of the app and its interface (Settings → Performance).
#[tauri::command]
pub async fn app_resources(app: AppHandle) -> crate::resources::Resources {
    let loaded = !app.try_state::<crate::headless::Headless>().is_some_and(|h| h.is_active());
    tauri::async_runtime::spawn_blocking(move || crate::resources::sample(loaded)).await.unwrap_or(crate::resources::Resources {
        app_mb: 0.0,
        interface_mb: 0.0,
        interface_processes: 0,
        cpu_percent: 0.0,
        interface_loaded: loaded,
    })
}

// ================================================================= Spotify, downloads, converter

#[tauri::command]
pub fn spotify_status(s: S) -> Value {
    s.spotify.status()
}

#[tauri::command]
pub async fn spotify_set_client_id(s: S<'_>, client_id: Option<String>) -> AppResult<Value> {
    s.spotify.set_client_id(client_id).await?;
    let st = s.spotify.status();
    db::setting_set(&s.db.lock(), "spotifyClientId", &json!(st["clientId"].as_str().unwrap_or("")))?;
    Ok(st)
}

#[tauri::command]
pub async fn spotify_connect(app: AppHandle, s: S<'_>) -> AppResult<Value> {
    use tauri_plugin_opener::OpenerExt;
    s.spotify.connect(|url| app.opener().open_url(url, None::<&str>).map_err(|e| AppError::msg(e.to_string()))).await
}

#[tauri::command]
pub async fn spotify_disconnect(s: S<'_>) -> AppResult<()> {
    s.spotify.disconnect().await
}

/// Short-lived token for Spotify's own player in the interface.
#[tauri::command]
pub async fn spotify_token(s: S<'_>) -> AppResult<String> {
    s.spotify.token().await
}

#[tauri::command]
pub async fn spotify_request(s: S<'_>, method: String, path: String, body: Option<Value>) -> AppResult<Value> {
    s.spotify.request(&method, &path, body).await
}

/// Index a finished download at once (its folder joins the library the first time).
pub fn add_to_library(app: &AppHandle, folder: &Path, file: PathBuf) -> AppResult<()> {
    let s = app.state::<AppState>();
    let watched: Vec<(i64, PathBuf)> = {
        let c = s.db.lock();
        // The folder may already be inside one the listener added.
        let mut all: Vec<(i64, PathBuf)> = db::folders(&c)?.into_iter().map(|f| (f.id, PathBuf::from(f.path))).collect();
        if !all.iter().any(|(_, p)| folder.starts_with(p)) {
            all.push((db::add_folder(&c, &folder.to_string_lossy())?, folder.to_path_buf()));
        }
        all.retain(|(_, p)| file.starts_with(p));
        all
    };
    refresh_watch(&s);
    let ch = crate::watcher::apply(&s.db_path, &s.art_dir, &watched, &[file])?;
    let _ = app.emit("library-changed", ch);
    Ok(())
}

#[tauri::command]
pub fn music_folder(s: S) -> String {
    crate::downloads::music_folder(&s).to_string_lossy().into_owned()
}

#[tauri::command]
pub fn jobs_list(s: S) -> Vec<crate::downloads::Job> {
    s.jobs.list()
}

#[tauri::command]
pub fn jobs_cancel(app: AppHandle, s: S, id: Option<u64>) {
    s.jobs.cancel(&app, id);
}

#[tauri::command]
pub fn jobs_clear(s: S) {
    s.jobs.clear_finished();
}

/// Queue files, folders and library songs for conversion. Returns how many songs were queued.
#[tauri::command]
pub fn convert_start(app: AppHandle, s: S, paths: Vec<String>, format: crate::convert::Format) -> AppResult<usize> {
    let root = crate::downloads::music_folder(&s);
    let mut n = 0;
    for p in paths {
        let files: Vec<PathBuf> = walkdir::WalkDir::new(&p).sort_by_file_name().into_iter().flatten().map(|e| e.into_path()).filter(|f| f.is_file() && sonora_engine::is_supported(f)).collect();
        for f in files {
            // Organising a file that is already in the organised folder would only duplicate it.
            if format == crate::convert::Format::Original && f.starts_with(&root) {
                continue;
            }
            let title = f.file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
            s.jobs.add(&app, title, crate::downloads::Work::Convert { path: f }, Default::default(), format);
            n += 1;
        }
    }
    Ok(n)
}

#[tauri::command]
pub async fn archive_search(q: String, page: u32, genre: Option<String>, explicit: Option<bool>) -> AppResult<Value> {
    crate::downloads::archive_search(&q, page, genre.as_deref(), explicit.unwrap_or(false)).await
}

#[tauri::command]
pub async fn archive_item(id: String) -> AppResult<Vec<crate::downloads::ArchiveTrack>> {
    crate::downloads::archive_item(&id).await
}

/// Download songs of an Internet Archive item. The item is looked up again here, so only files that
/// really belong to an openly licensed item can be fetched.
#[tauri::command]
pub async fn archive_download(app: AppHandle, s: S<'_>, id: String, urls: Vec<String>, format: crate::convert::Format) -> AppResult<usize> {
    let tracks = crate::downloads::archive_item(&id).await?;
    let mut n = 0;
    for t in tracks.into_iter().filter(|t| urls.contains(&t.url)) {
        let title = t.meta.title.clone().unwrap_or_else(|| id.clone());
        s.jobs.add(&app, title, crate::downloads::Work::Url { url: t.url, ext: t.ext }, t.meta.into(), format);
        n += 1;
    }
    Ok(n)
}

#[tauri::command]
pub fn link_download(app: AppHandle, s: S, url: String, format: crate::convert::Format) -> AppResult<()> {
    let u = crate::downloads::check_link(&url)?;
    let title = u.path_segments().and_then(|mut p| p.next_back().map(String::from)).filter(|x| !x.is_empty()).unwrap_or_else(|| u.host_str().unwrap_or("Link").to_string());
    s.jobs.add(&app, title, crate::downloads::Work::Link { url: u.to_string() }, Default::default(), format);
    Ok(())
}

#[tauri::command]
pub fn jamendo_download(app: AppHandle, s: S, ext_id: String, title: String, format: crate::convert::Format) {
    s.jobs.add(&app, title, crate::downloads::Work::Jamendo { id: ext_id }, Default::default(), format);
}
