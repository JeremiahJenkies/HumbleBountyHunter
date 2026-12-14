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
    recommended: Vec<db::TrackRow>,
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
        recommended: db::recommended(&c, 12)?,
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
pub fn library_record_play(s: S, track_id: i64, seconds: f64, speed: f64) -> AppResult<()> {
    db::record_play(&s.db.lock(), track_id, seconds, speed)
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
    Ok(())
}

#[tauri::command]
pub fn library_remove_folder(s: S, id: i64, remove_tracks: bool) -> AppResult<()> {
    db::remove_folder(&s.db.lock(), id, remove_tracks)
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
pub fn settings_set(s: S, key: String, value: Value) -> AppResult<()> {
    db::setting_set(&s.db.lock(), &key, &value)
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
            },
        ))
    } else {
        let p = track.path.clone().ok_or_else(|| AppError::msg("track has no file"))?;
        if !Path::new(&p).exists() {
            return Err(AppError::msg(format!("File not found: {p}")));
        }
        Ok((PathBuf::from(p), LoadInfo { track_id: track.id, locked: false, lock_reason: None, preview: false, licence: None }))
    }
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

#[tauri::command]
pub fn player_stop(s: S) {
    s.engine.stop();
}

#[tauri::command]
pub fn player_seek(s: S, secs: f64) {
    s.engine.seek(secs);
}

/// Queue the following track for gapless playback (local files only).
#[tauri::command]
pub fn player_set_next(s: S, track_id: Option<i64>) -> AppResult<bool> {
    let next = match track_id {
        Some(id) => db::get_track(&s.db.lock(), id)?
            .filter(|t| t.source == "local")
            .and_then(|t| t.path)
            .filter(|p| Path::new(p).exists())
            .map(|p| (id as u64, PathBuf::from(p))),
        None => None,
    };
    let queued = next.is_some();
    s.engine.set_next(next);
    Ok(queued)
}

#[tauri::command]
pub fn player_status(s: S) -> StatusPayload {
    StatusPayload::from_status(&s.engine.status(), &s)
}

pub fn apply_param(s: &AppState, key: &str, v: &Value) {
    let p = s.engine.params();
    let f = || v.as_f64().unwrap_or(0.0) as f32;
    let b = || v.as_bool().unwrap_or(false);
    match key {
        "speed" => p.set_speed(f()),
        "semitones" => p.set_semitones(f()),
        "preservePitch" => p.set_preserve_pitch(b()),
        "volume" => p.set_volume(f()),
        "muted" => p.set_muted(b()),
        "gainDb" => p.set_gain_db(f()),
        "balance" => p.set_balance(f()),
        "normalize" => p.set_normalize(b()),
        "eqEnabled" => p.set_eq_enabled(b()),
        "bassDb" => p.set_bass_db(f()),
        "trebleDb" => p.set_treble_db(f()),
        "reverbMix" => p.set_reverb_mix(f()),
        "reverbSize" => p.set_reverb_size(f()),
        "autopanRate" => p.set_autopan_rate(f()),
        "autopanDepth" => p.set_autopan_depth(f()),
        "lowpassHz" => p.set_lowpass_hz(f()),
        "highpassHz" => p.set_highpass_hz(f()),
        "bypass" => p.set_bypass(b()),
        "autoHeadroom" => p.set_auto_headroom(b()),
        "eqParametric" => p.set_eq_parametric(b()),
        "peq" => {
            if let Some(a) = v.as_array() {
                for (i, x) in a.iter().take(sonora_engine::PEQ_BANDS).enumerate() {
                    let cur = p.peq_band(i);
                    let num = |k: &str, d: f32| x.get(k).and_then(|v| v.as_f64()).map(|v| v as f32).unwrap_or(d);
                    p.set_peq_band(
                        i,
                        sonora_engine::PeqBand {
                            enabled: x.get("enabled").and_then(|v| v.as_bool()).unwrap_or(cur.enabled),
                            kind: x.get("kind").and_then(|v| v.as_str()).map(sonora_engine::PeqKind::from_name).unwrap_or(cur.kind),
                            freq: num("freq", cur.freq),
                            gain_db: num("gainDb", cur.gain_db),
                            q: num("q", cur.q),
                        },
                    );
                }
            }
        }
        "eq" => {
            if let Some(a) = v.as_array() {
                for (i, x) in a.iter().take(10).enumerate() {
                    p.set_eq_band(i, x.as_f64().unwrap_or(0.0) as f32);
                }
            }
        }
        _ => {}
    }
}

pub fn params_json(s: &AppState) -> Value {
    let p = s.engine.params();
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
}

/// Live audio quality and performance figures for the diagnostics panel.
#[tauri::command]
pub fn audio_diagnostics(s: S) -> AudioDiagnostics {
    let d = s.engine.diagnostics();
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
        .title("SONORA mini player")
        .inner_size(380.0, 112.0)
        .min_inner_size(300.0, 96.0)
        .max_inner_size(720.0, 220.0)
        .decorations(false)
        .transparent(true)
        .resizable(true)
        .always_on_top(on_top)
        .skip_taskbar(false)
        .shadow(true)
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
