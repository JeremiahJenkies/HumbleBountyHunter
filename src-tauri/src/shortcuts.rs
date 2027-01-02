//! System-wide keyboard shortcuts. Volume, mute, play/pause and speed act directly in Rust so they
//! work instantly while a game has focus; queue actions are forwarded to the UI.

use std::collections::HashMap;

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

use crate::commands::{params_json, save_params};
use crate::{db, AppState};

pub const ACTIONS: &[(&str, &str)] = &[
    ("playPause", "Ctrl+Alt+Space"),
    ("next", "Ctrl+Alt+Right"),
    ("previous", "Ctrl+Alt+Left"),
    ("volumeUp", "Ctrl+Alt+Up"),
    ("volumeDown", "Ctrl+Alt+Down"),
    ("mute", "Ctrl+Alt+M"),
    ("speedUp", "Ctrl+Alt+BracketRight"),
    ("slowDown", "Ctrl+Alt+BracketLeft"),
    ("resetSpeed", "Ctrl+Alt+Digit0"),
    ("gamingMode", "Ctrl+Alt+G"),
];

/// Speed steps used by the speed up / slow down shortcuts.
pub const SPEED_STEPS: [f32; 18] = [
    0.50, 0.60, 0.70, 0.75, 0.80, 0.85, 0.90, 0.95, 1.00, 1.05, 1.10, 1.15, 1.20, 1.25, 1.35, 1.50, 1.75, 2.00,
];

pub fn step_speed(current: f32, up: bool) -> f32 {
    if up {
        SPEED_STEPS.iter().copied().find(|s| *s > current + 0.001).unwrap_or(2.0)
    } else {
        SPEED_STEPS.iter().rev().copied().find(|s| *s < current - 0.001).unwrap_or(0.5)
    }
}

fn saved(app: &AppHandle) -> HashMap<String, String> {
    let s = app.state::<AppState>();
    let mut map: HashMap<String, String> = ACTIONS.iter().map(|(a, k)| (a.to_string(), k.to_string())).collect();
    if let Ok(Some(Value::Object(m))) = db::setting_get(&s.db.lock(), "shortcuts") {
        for (k, v) in m {
            if let Some(v) = v.as_str() {
                map.insert(k, v.to_string());
            }
        }
    }
    map
}

/// Shortcuts another program is holding, from the last time they were registered.
static TAKEN: parking_lot::Mutex<Vec<(String, String)>> = parking_lot::Mutex::new(Vec::new());

fn register(app: &AppHandle, bindings: &HashMap<String, String>) -> HashMap<String, String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let mut errors = HashMap::new();
    let mut ids = HashMap::new();
    for (action, accel) in bindings {
        if accel.trim().is_empty() {
            continue;
        }
        match accel.parse::<Shortcut>() {
            Ok(sc) => match gs.register(sc) {
                Ok(()) => {
                    ids.insert(sc.id(), action.clone());
                }
                Err(e) => {
                    errors.insert(action.clone(), {
                        log::info!("{accel}: {e}");
                        format!("{accel} is already used by another app. Pick a different combination.")
                    });
                }
            },
            Err(e) => {
                errors.insert(action.clone(), format!("{accel} isn't a valid shortcut ({e})"));
            }
        }
    }
    *app.state::<AppState>().shortcut_map.lock() = ids;
    *TAKEN.lock() = errors.iter().map(|(a, e): (&String, &String)| (a.clone(), e.clone())).collect();
    errors
}

pub fn apply_saved(app: &AppHandle) {
    let s = app.state::<AppState>();
    let enabled = s.setting_bool("globalShortcuts", true);
    drop(s);
    if enabled {
        let errors = register(app, &saved(app));
        for (a, e) in errors {
            log::warn!("shortcut {a}: {e}");
        }
    } else {
        let _ = app.global_shortcut().unregister_all();
    }
}

#[tauri::command]
pub fn shortcuts_get(app: AppHandle) -> Value {
    let s = app.state::<AppState>();
    json!({
        "enabled": s.setting_bool("globalShortcuts", true),
        "bindings": saved(&app),
        "errors": TAKEN.lock().iter().cloned().collect::<HashMap<_, _>>(),
        "defaults": ACTIONS.iter().map(|(a, k)| (a.to_string(), k.to_string())).collect::<HashMap<_, _>>(),
    })
}

/// Save and register bindings. Returns per-action errors (e.g. combination taken by another app).
#[tauri::command]
pub fn shortcuts_apply(app: AppHandle, enabled: bool, bindings: HashMap<String, String>) -> HashMap<String, String> {
    {
        let s = app.state::<AppState>();
        let c = s.db.lock();
        let _ = db::setting_set(&c, "shortcuts", &json!(bindings));
        let _ = db::setting_set(&c, "globalShortcuts", &json!(enabled));
    }
    if enabled {
        register(&app, &bindings)
    } else {
        let _ = app.global_shortcut().unregister_all();
        HashMap::new()
    }
}

pub fn run_action(app: &AppHandle, action: &str) {
    let s = app.state::<AppState>();
    let p = s.engine.params();
    let mut params_changed = true;
    match action {
        "playPause" => {
            params_changed = false;
            if !crate::headless::handles(app, "playPause") {
                let _ = app.emit("shortcut-action", "playPause");
            }
        }
        "volumeUp" => p.set_volume((p.volume() + 0.05).min(1.0)),
        "volumeDown" => p.set_volume((p.volume() - 0.05).max(0.0)),
        "mute" => p.set_muted(!p.muted()),
        "speedUp" => p.set_speed(step_speed(p.speed(), true)),
        "slowDown" => p.set_speed(step_speed(p.speed(), false)),
        "resetSpeed" => p.set_speed(1.0),
        "gamingMode" => {
            let on = !s.gaming.load(std::sync::atomic::Ordering::Relaxed);
            drop(s);
            crate::commands::set_gaming(app, on);
            return;
        }
        other => {
            params_changed = false;
            if !crate::headless::handles(app, other) {
                let _ = app.emit("shortcut-action", other);
            }
        }
    }
    if params_changed {
        save_params(&s);
        let _ = app.emit("params-changed", params_json(&s));
        let _ = app.emit("shortcut-action", action);
    }
}

pub fn on_shortcut(app: &AppHandle, id: u32) {
    let action = app.state::<AppState>().shortcut_map.lock().get(&id).cloned();
    if let Some(a) = action {
        run_action(app, &a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_steps_walk_presets() {
        assert_eq!(step_speed(1.0, true), 1.05);
        assert_eq!(step_speed(1.0, false), 0.95);
        assert_eq!(step_speed(1.12, true), 1.15);
        assert_eq!(step_speed(2.0, true), 2.0);
        assert_eq!(step_speed(0.5, false), 0.5);
    }

    #[test]
    fn default_bindings_parse() {
        for (a, k) in ACTIONS {
            assert!(k.parse::<Shortcut>().is_ok(), "{a}: {k}");
        }
    }
}
