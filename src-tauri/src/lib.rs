//! HumbleBountyHunter desktop shell: window, tray, global shortcuts, and the commands the UI calls.

mod commands;
mod db;
mod error;
mod library;
mod shortcuts;
mod soundcloud;
pub mod providers;
mod watcher;
mod stats;
mod convert;
mod downloads;
mod spotify;
mod discord;
mod smart;
mod remote;
mod art;
mod headless;
mod lyrics;
mod resources;
mod media;
mod backup;
mod loudness;
mod names;
mod recommend;
mod fixer;
mod clip;
mod mixing;
mod community;
mod tray;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde::Serialize;
use sonora_engine::{Engine, EngineEvent, PlayState, VizFrame};
use tauri::{Emitter, Listener, Manager, WindowEvent};

pub struct AppState {
    pub db: Mutex<rusqlite::Connection>,
    pub db_path: PathBuf,
    pub art_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub data_dir: PathBuf,
    pub engine: Engine,
    pub sc: soundcloud::SoundCloud,
    pub jamendo: providers::jamendo::Jamendo,
    pub spotify: spotify::Spotify,
    pub jobs: downloads::Jobs,
    /// Folder watcher control (None when watching is off).
    pub watch_tx: Mutex<Option<std::sync::mpsc::Sender<watcher::WatchCmd>>>,
    pub discord: Mutex<std::sync::mpsc::Sender<discord::Msg>>,
    pub remote: Mutex<Option<remote::Remote>>,
    pub scan_cancel: Mutex<Option<Arc<AtomicBool>>>,
    pub current_track: AtomicI64,
    pub gaming: AtomicBool,
    pub main_visible: AtomicBool,
    pub viz_wanted: AtomicBool,
    pub quitting: AtomicBool,
    /// The interface itself is playing (Spotify in the app): don't close it in the tray.
    pub ui_playing: AtomicBool,
    pub shortcut_map: Mutex<std::collections::HashMap<u32, String>>,
}

impl AppState {
    pub fn setting_bool(&self, key: &str, default: bool) -> bool {
        db::setting_get(&self.db.lock(), key).ok().flatten().and_then(|v| v.as_bool()).unwrap_or(default)
    }

    /// Analysis only runs while someone can see it, and never in Gaming Mode.
    pub fn refresh_visualiser(&self) {
        let on = self.viz_wanted.load(Relaxed) && self.main_visible.load(Relaxed) && !self.gaming.load(Relaxed);
        let fps = db::setting_get(&self.db.lock(), "visualiserFps").ok().flatten().and_then(|v| v.as_u64()).unwrap_or(60) as u32;
        let lite = self.setting_bool("liteMode", false);
        self.engine.set_visualiser(on, if lite { fps.min(30) } else { fps });
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct VizPayload {
    bands: Vec<f32>,
    wave: Vec<f32>,
    bass: f32,
    mid: f32,
    treble: f32,
    level: f32,
    beat: bool,
}

impl From<VizFrame> for VizPayload {
    fn from(f: VizFrame) -> Self {
        let r = |v: f32| (v * 1000.0).round() / 1000.0;
        Self {
            bands: f.bands.into_iter().map(r).collect(),
            wave: f.wave.into_iter().map(r).collect(),
            bass: r(f.bass),
            mid: r(f.mid),
            treble: r(f.treble),
            level: r(f.level),
            beat: f.beat,
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(tag = "type", rename_all = "camelCase")]
enum EnginePayload {
    TrackChanged { track: u64 },
    Ended { track: u64 },
    Error { track: Option<u64>, message: String },
    DeviceChanged { name: String, rate: u32 },
}

pub fn show_main(app: &tauri::AppHandle) {
    // Tray-only playback: bring the interface back first.
    headless::restore(app);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        set_low_memory(&w, false);
    }
    if let Some(s) = app.try_state::<AppState>() {
        s.main_visible.store(true, Relaxed);
        s.refresh_visualiser();
    }
}

/// Ask WebView2 to drop caches and keep its memory low while nobody can see the window.
pub fn set_low_memory(w: &tauri::WebviewWindow, low: bool) {
    #[cfg(windows)]
    let _ = w.with_webview(move |wv| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL};
        use windows_core::Interface;
        if let Ok(c) = wv.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_19>()) {
            let _ = c.SetMemoryUsageTargetLevel(if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL });
        }
    });
    #[cfg(not(windows))]
    let _ = (w, low);
}

pub fn hide_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
        set_low_memory(&w, true);
    }
    if let Some(s) = app.try_state::<AppState>() {
        s.main_visible.store(false, Relaxed);
        s.refresh_visualiser();
        // Tray-only playback: unload the interface to free its memory; music keeps playing.
        if s.setting_bool("trayUnload", true) && !s.ui_playing.load(Relaxed) {
            headless::unload(app);
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = env_logger_lite();
    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("thumb", art::protocol)
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        shortcuts::on_shortcut(app, shortcut.id());
                    }
                })
                .build(),
        )
        .setup(|app| {
            let handle = app.handle().clone();
            let data_dir = app.path().app_data_dir()?;
            let cache_dir = app.path().app_cache_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            std::fs::create_dir_all(&cache_dir)?;
            let db_path = data_dir.join("sonora.db");
            // Safe open: backs up before upgrades, daily backups, auto-recovery from damage.
            let (conn, recovery) = backup::open_safe(&data_dir).map_err(|e| e.to_string())?;

            let ev_handle = handle.clone();
            let viz_handle = handle.clone();
            let engine = Engine::new(
                move |e| {
                    let p = match e {
                        EngineEvent::TrackChanged { track } => {
                            if let Some(s) = ev_handle.try_state::<AppState>() {
                                s.current_track.store(track as i64, Relaxed);
                            }
                            headless::on_changed(&ev_handle, track);
                            EnginePayload::TrackChanged { track }
                        }
                        EngineEvent::Ended { track } => {
                            headless::on_ended(&ev_handle, track);
                            EnginePayload::Ended { track }
                        }
                        EngineEvent::Error { track, message } => EnginePayload::Error { track, message },
                        EngineEvent::DeviceChanged { name, rate } => EnginePayload::DeviceChanged { name, rate },
                    };
                    let _ = ev_handle.emit("engine-event", p);
                },
                move |f| {
                    let _ = viz_handle.emit_to("main", "viz", VizPayload::from(f));
                },
            );

            let jamendo_id = db::setting_get(&conn, "jamendoClientId").ok().flatten().and_then(|v| v.as_str().map(String::from));
            let spotify_id = db::setting_get(&conn, "spotifyClientId").ok().flatten().and_then(|v| v.as_str().map(String::from));
            downloads::clean_up(&data_dir);
            // Streamed audio is only buffered while it plays; clear anything left from last run.
            let _ = std::fs::remove_dir_all(cache_dir.join("stream-buffer"));
            let state = AppState {
                db: Mutex::new(conn),
                db_path,
                art_dir: cache_dir.join("artwork"),
                sc: soundcloud::SoundCloud::new(cache_dir.clone()),
                jamendo: providers::jamendo::Jamendo::new(jamendo_id),
                spotify: spotify::Spotify::new(spotify_id),
                jobs: Default::default(),
                watch_tx: Mutex::new(None),
                discord: Mutex::new(discord::spawn()),
                remote: Mutex::new(None),
                cache_dir,
                data_dir,
                engine,
                scan_cancel: Mutex::new(None),
                current_track: AtomicI64::new(0),
                gaming: AtomicBool::new(false),
                main_visible: AtomicBool::new(true),
                viz_wanted: AtomicBool::new(true),
                quitting: AtomicBool::new(false),
                ui_playing: AtomicBool::new(false),
                shortcut_map: Mutex::new(Default::default()),
            };
            commands::restore_audio_settings(&state);
            app.manage(state);
            app.manage(headless::Headless::default());
            headless::start(&handle);
            {
                // The mini player's buttons, when the main interface is unloaded.
                let h = handle.clone();
                handle.listen("mini-action", move |e| {
                    if let Ok(a) = serde_json::from_str::<String>(e.payload()) {
                        headless::handles(&h, &a);
                    }
                });
            }
            if recovery.restored_from.is_some() || recovery.started_fresh {
                let h = handle.clone();
                let r = recovery.clone();
                // Tell the UI once it's listening.
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    let _ = h.emit("library-recovered", r);
                });
            }
            commands::set_watching(&handle, app.state::<AppState>().setting_bool("watchFolders", true));
            if app.state::<AppState>().setting_bool("remoteEnabled", false) {
                let _ = commands::remote_start(&handle);
            }
            {
                let st = app.state::<AppState>();
                let id = db::setting_get(&st.db.lock(), "discordAppId").ok().flatten().and_then(|v| v.as_str().map(String::from));
                let _ = st.discord.lock().send(discord::Msg::Configure { enabled: st.setting_bool("discordEnabled", false), app_id: id });
            }

            // A plain hidden window for the Windows media overlay, so the interface can close.
            #[cfg(windows)]
            tauri::window::WindowBuilder::new(app, "media").title("HumbleBountyHunter").inner_size(1.0, 1.0).visible(false).skip_taskbar(true).build()?;
            tray::build(&handle)?;
            shortcuts::apply_saved(&handle);
            commands::import_starter_collection(&handle);
            loudness::spawn(handle.clone());

            // Status ticker: 4 Hz while someone is watching (the interface interpolates in between),
            // once a second in the background.
            let tick = handle.clone();
            std::thread::Builder::new()
                .name("sonora-status".into())
                .spawn(move || {
                    let mut last_state = 255u8;
                    // Media keys and the Windows media overlay follow the player from here.
                    let media = media::start(&tick);
                    let mut last_track = 0u64;
                    let mut last_media_push = std::time::Instant::now();
                    loop {
                        let Some(s) = tick.try_state::<AppState>() else { break };
                        if s.quitting.load(Relaxed) {
                            break;
                        }
                        let st = s.engine.status();
                        let code = st.state as u8;
                        let playing = st.state == PlayState::Playing;
                        headless::tick(&tick, st.track, playing, st.position, s.engine.params().speed() as f64);
                        if st.track != last_track && st.track != 0 {
                            last_track = st.track;
                            if let Ok(Some(t)) = db::get_track(&s.db.lock(), st.track as i64) {
                                media.send(media::Msg::Track { title: t.title.clone(), artist: t.artist.clone(), album: t.album.clone(), cover: t.artwork.clone(), duration: t.duration });
                            }
                            last_state = 255;
                        }
                        if code != last_state || (playing && last_media_push.elapsed() > Duration::from_secs(5)) {
                            last_media_push = std::time::Instant::now();
                            media.send(media::Msg::State { playing, stopped: st.state == PlayState::Stopped, position: st.position });
                        }
                        let watching = s.main_visible.load(Relaxed) || tick.get_webview_window("mini").is_some();
                        if (playing && watching) || code != last_state {
                            let _ = tick.emit("player-status", commands::StatusPayload::from_status(&st, &s));
                            last_state = code;
                        }
                        drop(s);
                        std::thread::sleep(Duration::from_millis(if watching { 250 } else { 1000 }));
                    }
                })?;

            let minimized = std::env::args().any(|a| a == "--minimized")
                || handle.state::<AppState>().setting_bool("startMinimized", false);
            if minimized {
                hide_main(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            let app = window.app_handle();
            match event {
                WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                    let s = app.state::<AppState>();
                    if !s.quitting.load(Relaxed) && s.setting_bool("closeToTray", true) {
                        api.prevent_close();
                        hide_main(app);
                    } else {
                        s.quitting.store(true, Relaxed);
                        app.exit(0);
                    }
                }
                WindowEvent::Focused(true) if window.label() == "main" => {
                    let s = app.state::<AppState>();
                    s.main_visible.store(true, Relaxed);
                    s.refresh_visualiser();
                }
                WindowEvent::Resized(size) if window.label() == "main" => {
                    // Minimised windows report a 0x0 size on Windows.
                    let s = app.state::<AppState>();
                    let visible = size.width > 0 && size.height > 0 && window.is_visible().unwrap_or(true);
                    if s.main_visible.swap(visible, Relaxed) != visible {
                        if let Some(w) = app.get_webview_window("main") {
                            set_low_memory(&w, !visible);
                        }
                    }
                    s.refresh_visualiser();
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::library_tracks,
            commands::library_track_ids,
            commands::library_tracks_by_ids,
            commands::library_track,
            commands::library_artists,
            commands::library_albums,
            commands::library_genres,
            commands::library_stats,
            commands::library_home,
            commands::library_history,
            commands::library_clear_history,
            commands::library_record_play,
            commands::listening_summary,
            commands::discord_configure,
            commands::discord_presence,
            commands::remote_set,
            commands::remote_info,
            commands::remote_forget,
            commands::library_backups,
            commands::library_backup_now,
            commands::library_restore,
            commands::library_set_favourite,
            commands::library_edit_track,
            commands::library_remove_tracks,
            commands::library_duplicates,
            commands::library_missing,
            commands::library_merge,
            commands::library_hidden,
            commands::library_unhide,
            commands::library_record_skip,
            commands::library_fix_candidates,
            commands::library_fix_lookup,
            commands::library_fix_apply,
            commands::library_analysis,
            commands::song_sound_get,
            commands::song_sound_set,
            commands::song_sounds_clear,
            commands::player_set_loop,
            commands::clip_export,
            commands::community_list,
            commands::community_get,
            commands::community_package,
            commands::mix_cut,
            commands::mix_make,
            commands::song_main_part,
            commands::library_radio,
            commands::library_find,
            commands::library_folders,
            commands::library_add_folders,
            commands::library_remove_folder,
            commands::library_import_files,
            commands::library_rescan,
            commands::library_cancel_scan,
            commands::playlists_list,
            commands::playlist_create,
            commands::playlist_update,
            commands::playlist_delete,
            commands::playlist_tracks,
            commands::playlist_add,
            commands::playlist_membership,
            commands::playlist_set_rules,
            commands::smart_preview,
            commands::playlist_set_membership,
            commands::playlist_remove,
            commands::playlist_move,
            commands::playlist_sort,
            commands::settings_get_all,
            commands::settings_set,
            commands::player_load,
            commands::player_play,
            commands::player_pause,
            commands::player_toggle,
            commands::player_stop,
            commands::player_tape_stop,
            commands::providers_list,
            commands::jamendo_set_client_id,
            commands::spotify_status,
            commands::spotify_set_client_id,
            commands::spotify_connect,
            commands::spotify_disconnect,
            commands::spotify_token,
            commands::spotify_request,
            commands::music_folder,
            commands::jobs_list,
            commands::jobs_cancel,
            commands::jobs_clear,
            commands::convert_start,
            commands::archive_search,
            commands::archive_item,
            commands::archive_download,
            commands::link_download,
            commands::jamendo_download,
            commands::search_all,
            commands::search_suggest,
            commands::discover_sections,
            commands::providers_remember,
            commands::player_seek,
            commands::player_set_next,
            commands::player_status,
            commands::player_set_params,
            commands::player_get_params,
            commands::player_waveform,
            commands::audio_devices,
            commands::audio_set_device,
            commands::audio_diagnostics,
            commands::audio_track_info,
            commands::eq_response,
            commands::visualiser_set,
            commands::artwork_palette,
            commands::track_lyrics,
            commands::audio_signal_path,
            commands::player_ui_attach,
            commands::ui_unload_ready,
            commands::app_resources,
            commands::ui_playing,
            commands::sc_status,
            commands::sc_set_credentials,
            commands::sc_connect,
            commands::sc_disconnect,
            commands::sc_account,
            commands::sc_search,
            commands::sc_playlist_tracks,
            commands::sc_user_tracks,
            commands::sc_remember,
            commands::gaming_set,
            commands::gaming_get,
            commands::mini_open,
            commands::mini_close,
            commands::mini_set_on_top,
            commands::window_show_main,
            commands::app_quit,
            commands::app_info,
            commands::tray_now_playing,
            shortcuts::shortcuts_get,
            shortcuts::shortcuts_apply,
        ])
        .build(tauri::generate_context!())
        .expect("error while running HumbleBountyHunter")
        .run(|app, event| {
            // Clicking the Dock icon brings back a window that was closed or unloaded.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                show_main(app);
            }
            // Closing the interface in the tray leaves no visible window; keep playing.
            if let tauri::RunEvent::ExitRequested { api, code: None, .. } = event {
                if !app.state::<AppState>().quitting.load(Relaxed) {
                    api.prevent_exit();
                }
            }
        });
}

/// Minimal stderr logger (warnings and errors) without pulling in a logging framework.
fn env_logger_lite() -> Result<(), log::SetLoggerError> {
    struct L;
    impl log::Log for L {
        fn enabled(&self, m: &log::Metadata) -> bool {
            m.level() <= log::Level::Warn
        }
        fn log(&self, r: &log::Record) {
            if self.enabled(r.metadata()) {
                eprintln!("[{}] {}", r.level(), r.args());
            }
        }
        fn flush(&self) {}
    }
    static LOGGER: L = L;
    log::set_logger(&LOGGER).map(|()| log::set_max_level(log::LevelFilter::Warn))
}
