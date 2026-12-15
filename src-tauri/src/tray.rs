//! System tray icon and menu.

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::AppState;

pub struct TrayItems {
    gaming: CheckMenuItem<Wry>,
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show HumbleBountyHunter", true, None::<&str>)?;
    let play = MenuItem::with_id(app, "playPause", "Play / Pause", true, None::<&str>)?;
    let next = MenuItem::with_id(app, "next", "Next track", true, None::<&str>)?;
    let prev = MenuItem::with_id(app, "previous", "Previous track", true, None::<&str>)?;
    let mini = MenuItem::with_id(app, "mini", "Mini player", true, None::<&str>)?;
    let gaming = CheckMenuItem::with_id(app, "gaming", "Gaming Mode", true, false, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit HumbleBountyHunter", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&show, &sep, &play, &next, &prev, &sep2, &mini, &gaming, &quit])?;

    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().cloned().expect("app icon"))
        .tooltip("HumbleBountyHunter")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "show" => crate::show_main(app),
            "mini" => {
                let _ = crate::commands::open_mini(app, true);
            }
            "gaming" => {
                let on = !app.state::<AppState>().gaming.load(std::sync::atomic::Ordering::Relaxed);
                crate::commands::set_gaming(app, on);
            }
            "quit" => {
                let s = app.state::<AppState>();
                s.quitting.store(true, std::sync::atomic::Ordering::Relaxed);
                s.engine.stop();
                app.exit(0);
            }
            other => {
                if !crate::headless::handles(app, other) {
                    let _ = app.emit("shortcut-action", other);
                }
            }
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                crate::show_main(tray.app_handle());
            }
        })
        .build(app)?;
    app.manage(TrayItems { gaming });
    Ok(())
}

pub fn set_gaming_checked(app: &AppHandle, on: bool) {
    if let Some(t) = app.try_state::<TrayItems>() {
        let _ = t.gaming.set_checked(on);
    }
}

pub fn set_tooltip(app: &AppHandle, text: &str) {
    if let Some(t) = app.tray_by_id("main") {
        let tip: String = text.chars().take(120).collect();
        let _ = t.set_tooltip(Some(if tip.is_empty() { "HumbleBountyHunter".to_string() } else { tip }));
    }
}
