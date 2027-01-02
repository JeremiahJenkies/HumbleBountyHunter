//! System media controls: the keyboard's media keys, headset and Bluetooth buttons, and the
//! Windows media overlay (title, artist and cover, with play/pause/next/previous and a seek bar).
//! On Windows this is the System Media Transport Controls (SMTC), tied to a small hidden
//! window of its own, so it keeps working while the interface is closed.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};

pub enum Msg {
    Track { title: String, artist: Option<String>, album: Option<String>, cover: Option<String>, duration: f64 },
    State { playing: bool, stopped: bool, position: f64 },
}

/// Handle for sending updates to the media-controls thread (no-op when unavailable).
pub struct Media {
    tx: Option<Sender<Msg>>,
}

impl Media {
    pub fn send(&self, m: Msg) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(m);
        }
    }
}

#[derive(Clone, Serialize)]
pub struct ControlEvent {
    pub action: &'static str,
    pub secs: Option<f64>,
}

pub fn start(app: &AppHandle) -> Media {
    #[cfg(windows)]
    let hwnd: Option<isize> = {
        use tauri::Manager;
        app.get_window("media").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize)
    };
    #[cfg(not(windows))]
    let hwnd: Option<isize> = None;
    let (tx, rx) = channel::<Msg>();
    let app = app.clone();
    let ok = std::thread::Builder::new().name("hbh-media".into()).spawn(move || run(app, hwnd, rx)).is_ok();
    Media { tx: ok.then_some(tx) }
}

fn run(app: AppHandle, hwnd: Option<isize>, rx: Receiver<Msg>) {
    use souvlaki::{MediaControlEvent, MediaControls, MediaPosition, PlatformConfig, SeekDirection};
    if cfg!(windows) && hwnd.is_none() {
        return;
    }
    let config = PlatformConfig { display_name: "HumbleBountyHunter", dbus_name: "humblebountyhunter", hwnd: hwnd.map(|h| h as *mut std::ffi::c_void) };
    let mut controls = match MediaControls::new(config) {
        Ok(c) => c,
        Err(e) => {
            log::info!("media controls unavailable: {e:?}");
            return;
        }
    };
    let h = app.clone();
    let attached = controls.attach(move |ev| {
        let e = |action: &'static str, secs: Option<f64>| ControlEvent { action, secs };
        let msg = match ev {
            MediaControlEvent::Play => e("play", None),
            MediaControlEvent::Pause => e("pause", None),
            MediaControlEvent::Toggle => e("toggle", None),
            MediaControlEvent::Next => e("next", None),
            MediaControlEvent::Previous => e("previous", None),
            MediaControlEvent::Stop => e("pause", None),
            MediaControlEvent::Seek(SeekDirection::Forward) => e("seekBy", Some(10.0)),
            MediaControlEvent::Seek(SeekDirection::Backward) => e("seekBy", Some(-10.0)),
            MediaControlEvent::SeekBy(SeekDirection::Forward, d) => e("seekBy", Some(d.as_secs_f64())),
            MediaControlEvent::SeekBy(SeekDirection::Backward, d) => e("seekBy", Some(-d.as_secs_f64())),
            MediaControlEvent::SetPosition(MediaPosition(p)) => e("seekTo", Some(p.as_secs_f64())),
            MediaControlEvent::Raise => e("raise", None),
            _ => return,
        };
        // With the interface unloaded (tray-only playback) the queue is run from Rust.
        let routed = match (msg.action, msg.secs) {
            ("raise", _) => {
                crate::show_main(&h);
                true
            }
            (a @ ("seekBy" | "seekTo"), Some(x)) => crate::headless::handles(&h, &format!("{a}:{x}")),
            (a, _) => crate::headless::handles(&h, a),
        };
        if !routed {
            let _ = h.emit("media-control", msg);
        }
    });
    if let Err(e) = attached {
        log::info!("media controls: {e:?}");
        return;
    }
    for msg in rx {
        // The Mac's frameworks hand out temporary objects that are freed when this pool ends.
        #[cfg(target_os = "macos")]
        let r = objc2::rc::autoreleasepool(|_| update(&mut controls, msg));
        #[cfg(not(target_os = "macos"))]
        let r = update(&mut controls, msg);
        if let Err(e) = r {
            log::debug!("media controls update: {e:?}");
        }
    }
}

/// Address of a cover for the system. The Mac needs a properly written one ("Application Support"
/// has a space in it) and doesn't forgive a picture that isn't there.
fn cover_url(c: String) -> Option<String> {
    if c.starts_with("http") {
        Some(c)
    } else if cfg!(windows) {
        Some(format!("file://{c}"))
    } else {
        std::path::Path::new(&c).exists().then(|| url::Url::from_file_path(&c).ok().map(String::from)).flatten()
    }
}

fn update(controls: &mut souvlaki::MediaControls, msg: Msg) -> Result<(), souvlaki::Error> {
    use souvlaki::{MediaMetadata, MediaPlayback, MediaPosition};
    match msg {
        Msg::Track { title, artist, album, cover, duration } => {
            let cover = cover.and_then(cover_url);
            controls.set_metadata(MediaMetadata {
                title: Some(&title),
                artist: artist.as_deref(),
                album: album.as_deref(),
                cover_url: cover.as_deref(),
                duration: (duration > 0.0).then(|| Duration::from_secs_f64(duration)),
            })
        }
        Msg::State { playing, stopped, position } => {
            let progress = Some(MediaPosition(Duration::from_secs_f64(position.max(0.0))));
            controls.set_playback(if stopped {
                MediaPlayback::Stopped
            } else if playing {
                MediaPlayback::Playing { progress }
            } else {
                MediaPlayback::Paused { progress }
            })
        }
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    #[test]
    fn cover_addresses_are_written_properly() {
        let d = std::env::temp_dir().join("hbh cover é");
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("a b.jpg");
        std::fs::write(&f, b"x").unwrap();
        let u = super::cover_url(f.to_string_lossy().into_owned()).unwrap();
        assert!(u.starts_with("file:///") && u.ends_with("hbh%20cover%20%C3%A9/a%20b.jpg"), "{u}");
        assert!(super::cover_url("/nowhere/x.jpg".into()).is_none());
        let _ = std::fs::remove_dir_all(d);
    }
}
