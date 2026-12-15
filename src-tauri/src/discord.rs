//! Discord Rich Presence over Discord's local IPC: shows "Listening to SONORA" with the track,
//! artist, Audio Pack and a live progress bar. Works only while the Discord desktop app runs;
//! nothing is sent anywhere else. Needs a (free) Discord application ID.

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use discord_rich_presence::activity::{Activity, ActivityType, Assets, Button, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use serde::Deserialize;

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Presence {
    pub title: String,
    pub artist: Option<String>,
    /// e.g. "Slowed + Reverb · 0.80x"
    pub detail: Option<String>,
    pub playing: bool,
    /// Seconds into the track and its length, in real (speed-adjusted) time.
    pub position: f64,
    pub duration: Option<f64>,
    /// Public page of the track (Jamendo/SoundCloud) for a "Listen" button.
    pub url: Option<String>,
}

pub enum Msg {
    Configure { enabled: bool, app_id: Option<String> },
    Update(Option<Presence>),
}

pub fn spawn() -> Sender<Msg> {
    let (tx, rx) = channel();
    std::thread::Builder::new().name("sonora-discord".into()).spawn(move || run(rx)).expect("discord thread");
    tx
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Discord field limits: 2..=128 characters.
fn clip(s: &str) -> String {
    let mut t: String = s.chars().take(128).collect();
    while t.chars().count() < 2 {
        t.push(' ');
    }
    t
}

fn run(rx: Receiver<Msg>) {
    let mut enabled = false;
    let mut app_id: Option<String> = None;
    let mut client: Option<DiscordIpcClient> = None;
    let mut last: Option<Presence> = None;
    let mut dirty = false;
    let mut next_try = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Msg::Configure { enabled: e, app_id: a }) => {
                let changed = a != app_id || e != enabled;
                enabled = e;
                app_id = a.filter(|x| x.chars().all(|c| c.is_ascii_digit()) && x.len() >= 15);
                if changed {
                    if let Some(mut c) = client.take() {
                        let _ = c.clear_activity();
                        let _ = c.close();
                    }
                    next_try = Instant::now();
                    dirty = true;
                }
            }
            Ok(Msg::Update(p)) => {
                if p != last {
                    last = p;
                    dirty = true;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if !enabled || app_id.is_none() {
            continue;
        }
        if client.is_none() && Instant::now() >= next_try {
            let mut c = DiscordIpcClient::new(app_id.as_deref().unwrap_or_default());
            if c.connect().is_ok() {
                client = Some(c);
                dirty = true;
            } else {
                // Discord isn't running: try again later, quietly.
                next_try = Instant::now() + Duration::from_secs(20);
            }
        }
        if !dirty {
            continue;
        }
        let Some(c) = client.as_mut() else { continue };
        let res = match &last {
            Some(p) if p.playing => {
                let mut a = Activity::new().activity_type(ActivityType::Listening).details(clip(&p.title));
                let state = match (&p.artist, &p.detail) {
                    (Some(ar), Some(d)) => format!("{ar} · {d}"),
                    (Some(ar), None) => ar.clone(),
                    (None, Some(d)) => d.clone(),
                    (None, None) => "HumbleBountyHunter".into(),
                };
                a = a.state(clip(&state)).assets(Assets::new().large_image("sonora").large_text("HumbleBountyHunter"));
                let start = now_ms() - (p.position * 1000.0) as i64;
                let mut ts = Timestamps::new().start(start);
                if let Some(d) = p.duration.filter(|d| *d > 1.0) {
                    ts = ts.end(start + (d * 1000.0) as i64);
                }
                a = a.timestamps(ts);
                let buttons;
                if let Some(u) = p.url.as_deref().filter(|u| u.starts_with("https://")) {
                    buttons = vec![Button::new("Listen to this track", u)];
                    a = a.buttons(buttons);
                }
                c.set_activity(a)
            }
            _ => c.clear_activity(),
        };
        if res.is_err() {
            // Discord closed or restarted: reconnect next time.
            let _ = c.close();
            client = None;
            next_try = Instant::now() + Duration::from_secs(10);
        } else {
            dirty = false;
        }
    }
}
