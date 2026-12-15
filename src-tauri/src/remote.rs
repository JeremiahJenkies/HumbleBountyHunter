//! Phone remote & Wi-Fi file sharing, entirely on your local network (no internet, no account).
//!
//! When switched on, SONORA serves a small web app on the LAN. A phone pairs by scanning a QR
//! code (which carries a one-time pairing link) or typing a 6-digit PIN. Paired devices can:
//! control playback, change speed and Audio Packs, search the library and play from it, upload
//! music to the PC (saved in the "SONORA Inbox" library folder, picked up by the folder watcher)
//! and download local songs to the phone. Streams from Jamendo/SoundCloud are never shared.

use std::collections::HashMap;
use std::io::Read;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::{db, AppState};

pub const DEFAULT_PORT: u16 = 47_900;
/// Largest single upload (bytes).
const MAX_UPLOAD: u64 = 600 * 1024 * 1024;
const PAGE: &str = include_str!("remote.html");
const PACKS: &str = include_str!("../../src/lib/audio-packs.json");

fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    getrandom::getrandom(&mut b).expect("os random");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn random_pin() -> String {
    let mut b = [0u8; 4];
    getrandom::getrandom(&mut b).expect("os random");
    format!("{:06}", u32::from_le_bytes(b) % 1_000_000)
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    pub running: bool,
    pub url: Option<String>,
    /// Link with a one-time pairing code, for the QR code.
    pub pair_url: Option<String>,
    pub pin: Option<String>,
    pub qr_svg: Option<String>,
    pub devices: usize,
    pub inbox: Option<String>,
    pub error: Option<String>,
}

pub struct Remote {
    stop: Arc<AtomicBool>,
    pub port: u16,
    pub ip: IpAddr,
    pin: String,
    pair_code: String,
    tokens: Arc<Mutex<Vec<String>>>,
}

struct Shared {
    app: AppHandle,
    pin: String,
    pair_code: String,
    tokens: Arc<Mutex<Vec<String>>>,
    fails: Mutex<HashMap<IpAddr, (u32, Instant)>>,
    inbox: PathBuf,
}

/// The PC's address on the local network.
pub fn lan_ip() -> Option<IpAddr> {
    local_ip_address::local_ip().ok().filter(|ip| !ip.is_loopback())
}

impl Remote {
    pub fn start(app: &AppHandle, tokens: Vec<String>, inbox: PathBuf) -> Result<Remote, String> {
        let ip = lan_ip().ok_or("No local network found. Connect this PC to Wi-Fi or Ethernet.")?;
        let server = (DEFAULT_PORT..DEFAULT_PORT + 20)
            .find_map(|p| Server::http(SocketAddr::new(IpAddr::from([0, 0, 0, 0]), p)).ok().map(|s| (s, p)))
            .ok_or("Couldn't open a network port for the phone remote")?;
        let (server, port) = server;
        let stop = Arc::new(AtomicBool::new(false));
        let tokens = Arc::new(Mutex::new(tokens));
        let shared = Arc::new(Shared {
            app: app.clone(),
            pin: random_pin(),
            pair_code: random_hex(16),
            tokens: tokens.clone(),
            fails: Mutex::new(HashMap::new()),
            inbox,
        });
        let remote = Remote { stop: stop.clone(), port, ip, pin: shared.pin.clone(), pair_code: shared.pair_code.clone(), tokens };
        let server = Arc::new(server);
        for i in 0..4 {
            let server = server.clone();
            let stop = stop.clone();
            let sh = shared.clone();
            std::thread::Builder::new()
                .name(format!("sonora-remote-{i}"))
                .spawn(move || {
                    while !stop.load(Relaxed) {
                        match server.recv_timeout(Duration::from_millis(400)) {
                            Ok(Some(req)) => handle(&sh, req),
                            Ok(None) => {}
                            Err(_) => break,
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
        }
        Ok(remote)
    }

    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }

    pub fn tokens(&self) -> Vec<String> {
        self.tokens.lock().clone()
    }

    pub fn info(&self, inbox: &Path) -> RemoteInfo {
        let url = format!("http://{}:{}", self.ip, self.port);
        let pair_url = format!("{url}/#pair={}", self.pair_code);
        let qr = qrcode::QrCode::new(pair_url.as_bytes()).ok().map(|q| {
            q.render::<qrcode::render::svg::Color>().min_dimensions(220, 220).dark_color(qrcode::render::svg::Color("#0b0c12")).light_color(qrcode::render::svg::Color("#ffffff")).build()
        });
        RemoteInfo {
            running: true,
            url: Some(url),
            pair_url: Some(pair_url),
            pin: Some(self.pin.clone()),
            qr_svg: qr,
            devices: self.tokens.lock().len(),
            inbox: Some(inbox.to_string_lossy().to_string()),
            error: None,
        }
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("header")
}

fn json_resp(status: u16, v: Value) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_data(serde_json::to_vec(&v).unwrap_or_default())
        .with_status_code(status)
        .with_header(header("Content-Type", "application/json"))
        .with_header(header("Cache-Control", "no-store"))
}

fn query(url: &str) -> HashMap<String, String> {
    url.split_once('?')
        .map(|(_, q)| {
            q.split('&')
                .filter_map(|kv| kv.split_once('='))
                .map(|(k, v)| (k.to_string(), urlencoding_decode(v)))
                .collect()
        })
        .unwrap_or_default()
}

fn urlencoding_decode(s: &str) -> String {
    let b = s.replace('+', " ");
    let bytes = b.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() + 1 && i + 2 <= bytes.len() - 1 {
            if let Some(v) = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Keep only safe characters of an uploaded file name.
pub fn safe_name(name: &str) -> Option<String> {
    let base = Path::new(name).file_name()?.to_string_lossy().to_string();
    let clean: String = base.chars().filter(|c| c.is_alphanumeric() || " .-_()[]'&,".contains(*c)).collect();
    let clean = clean.trim().trim_start_matches('.').to_string();
    (!clean.is_empty() && sonora_engine::is_supported(Path::new(&clean))).then_some(clean)
}

fn authorised(sh: &Shared, req: &Request) -> bool {
    let tok = req.headers().iter().find(|h| h.field.equiv("X-Sonora-Token")).map(|h| h.value.as_str().to_string());
    let tok = tok.or_else(|| query(req.url()).get("t").cloned());
    tok.is_some_and(|t| t.len() >= 32 && sh.tokens.lock().iter().any(|x| x == &t))
}

fn handle(sh: &Shared, mut req: Request) {
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("/").to_string();
    let method = req.method().clone();
    let peer = req.remote_addr().map(|a| a.ip());

    // Public: the app shell and pairing.
    let resp = match (&method, path.as_str()) {
        (Method::Get, "/") | (Method::Get, "/index.html") => {
            let _ = req.respond(Response::from_string(PAGE).with_header(header("Content-Type", "text/html; charset=utf-8")).with_header(header("Cache-Control", "no-store")));
            return;
        }
        (Method::Get, "/manifest.webmanifest") => {
            let m = json!({ "name": "HumbleBountyHunter Remote", "short_name": "Bounty", "start_url": "/", "display": "standalone", "background_color": "#0b0c12", "theme_color": "#0b0c12",
                "icons": [{ "src": "/icon.svg", "sizes": "any", "type": "image/svg+xml" }] });
            let _ = req.respond(json_resp(200, m).with_header(header("Content-Type", "application/manifest+json")));
            return;
        }
        (Method::Get, "/icon.svg") => {
            let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><defs><linearGradient id="hn" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#0b0821"/><stop offset=".5" stop-color="#2a0d4c"/><stop offset=".85" stop-color="#7a1a6e"/><stop offset="1" stop-color="#33093f"/></linearGradient><linearGradient id="hs" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffe56b"/><stop offset=".45" stop-color="#ff9442"/><stop offset=".8" stop-color="#ff4d7a"/><stop offset="1" stop-color="#eb2a9e"/></linearGradient><mask id="hm"><rect width="32" height="32" fill="#fff"/><rect x="0" y="18.28" width="32" height="0.19" fill="#000"/><rect x="0" y="19.22" width="32" height="0.28" fill="#000"/><rect x="0" y="20.22" width="32" height="0.41" fill="#000"/><rect x="0" y="21.34" width="32" height="0.56" fill="#000"/><rect x="0" y="22.66" width="32" height="0.75" fill="#000"/></mask></defs><rect width="32" height="32" rx="7" fill="url(#hn)"/><circle cx="16.00" cy="17.97" r="8.44" fill="url(#hs)" mask="url(#hm)"/><path d="M26.88 19.59A11.00 11.00 0 0 1 17.63 28.85M14.37 28.85A11.00 11.00 0 0 1 5.12 19.59M5.12 16.34A11.00 11.00 0 0 1 14.37 7.09M17.63 7.09A11.00 11.00 0 0 1 26.88 16.34M27.94 17.97L29.88 17.97M16.00 29.91L16.00 31.84M4.06 17.97L2.12 17.97M16.00 6.03L16.00 4.09" fill="none" stroke="#5ee6ff" stroke-width="1.35" stroke-linecap="round"/><g fill="#12052a"><rect x="0.84" y="27.59" width="1.42" height="4.66"/><rect x="2.45" y="26.25" width="1.42" height="6.00"/><rect x="4.05" y="26.98" width="1.42" height="5.27"/><rect x="5.66" y="25.16" width="1.42" height="7.09"/><rect x="7.26" y="23.45" width="1.42" height="8.80"/><rect x="8.87" y="25.64" width="1.42" height="6.61"/><rect x="10.48" y="24.30" width="1.42" height="7.95"/><rect x="12.08" y="22.48" width="1.42" height="9.78"/><rect x="13.69" y="23.94" width="1.42" height="8.31"/><rect x="15.29" y="21.62" width="1.42" height="10.63"/><rect x="16.90" y="23.08" width="1.42" height="9.17"/><rect x="18.50" y="24.67" width="1.42" height="7.58"/><rect x="20.11" y="22.84" width="1.42" height="9.41"/><rect x="21.71" y="24.91" width="1.42" height="7.34"/><rect x="23.32" y="26.01" width="1.42" height="6.24"/><rect x="24.92" y="24.18" width="1.42" height="8.07"/><rect x="26.53" y="26.62" width="1.42" height="5.63"/><rect x="28.13" y="25.64" width="1.42" height="6.61"/><rect x="29.74" y="27.35" width="1.42" height="4.90"/></g></svg>"##;
            let _ = req.respond(Response::from_string(svg).with_header(header("Content-Type", "image/svg+xml")));
            return;
        }
        (Method::Post, "/api/pair") => Some(pair(sh, &mut req, peer)),
        _ => None,
    };
    if let Some(r) = resp {
        let _ = req.respond(r);
        return;
    }
    if !path.starts_with("/api/") {
        let _ = req.respond(Response::from_string("Not found").with_status_code(404));
        return;
    }
    if !authorised(sh, &req) {
        let _ = req.respond(json_resp(401, json!({ "error": "Not paired. Scan the QR code or enter the PIN shown in HumbleBountyHunter." })));
        return;
    }
    let st = sh.app.state::<AppState>();
    let resp = match (&method, path.as_str()) {
        (Method::Get, "/api/state") => json_resp(200, state_json(&st)),
        (Method::Post, "/api/cmd") => {
            let mut body = String::new();
            let _ = req.as_reader().take(64 * 1024).read_to_string(&mut body);
            let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            command(sh, &st, &v)
        }
        (Method::Get, "/api/packs") => {
            let v: Value = serde_json::from_str(PACKS).unwrap_or(Value::Null);
            let list: Vec<Value> = v["packs"].as_array().cloned().unwrap_or_default().iter().map(|p| json!({ "id": p["id"], "name": p["name"], "category": p["category"], "desc": p["desc"] })).collect();
            json_resp(200, json!({ "categories": v["categories"], "packs": list }))
        }
        (Method::Get, "/api/search") => {
            let q = query(&url).get("q").cloned().unwrap_or_default();
            let rows = db::search_local(&st.db.lock(), &q, None, 40, 0).unwrap_or_default();
            json_resp(200, json!(rows.iter().map(track_json).collect::<Vec<_>>()))
        }
        (Method::Get, p) if p.starts_with("/api/art/") => return art(&st, p, req),
        (Method::Get, p) if p.starts_with("/api/download/") => return download(&st, p, req),
        (Method::Post, "/api/upload") => upload(sh, &url, &mut req),
        _ => json_resp(404, json!({ "error": "unknown endpoint" })),
    };
    let _ = req.respond(resp);
}

fn pair(sh: &Shared, req: &mut Request, peer: Option<IpAddr>) -> Response<std::io::Cursor<Vec<u8>>> {
    let ip = peer.unwrap_or(IpAddr::from([0, 0, 0, 0]));
    {
        let f = sh.fails.lock();
        if let Some((n, at)) = f.get(&ip) {
            if *n >= 5 && at.elapsed() < Duration::from_secs(60) {
                return json_resp(429, json!({ "error": "Too many wrong PINs. Wait a minute and try again." }));
            }
        }
    }
    let mut body = String::new();
    let _ = req.as_reader().take(4096).read_to_string(&mut body);
    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let ok = v["pin"].as_str().is_some_and(|p| p.trim() == sh.pin) || v["code"].as_str().is_some_and(|c| c == sh.pair_code);
    if !ok {
        let mut f = sh.fails.lock();
        let e = f.entry(ip).or_insert((0, Instant::now()));
        if e.1.elapsed() > Duration::from_secs(60) {
            *e = (0, Instant::now());
        }
        e.0 += 1;
        e.1 = Instant::now();
        return json_resp(403, json!({ "error": "That PIN isn't right. Check the PIN in HumbleBountyHunter → Settings → Phone & Wi-Fi." }));
    }
    let token = random_hex(24);
    {
        let mut t = sh.tokens.lock();
        t.push(token.clone());
        if t.len() > 16 {
            t.remove(0);
        }
        let st = sh.app.state::<AppState>();
        let _ = db::setting_set(&st.db.lock(), "remoteTokens", &json!(t.clone()));
    }
    let _ = sh.app.emit("remote-paired", ());
    json_resp(200, json!({ "token": token }))
}

fn track_json(t: &db::TrackRow) -> Value {
    json!({
        "id": t.id, "title": t.title, "artist": t.artist.clone().or(t.sc_user.clone()), "album": t.album, "duration": t.duration,
        "art": t.artwork.is_some(), "local": t.source == "local", "favourite": t.favourite,
    })
}

fn state_json(st: &AppState) -> Value {
    let s = st.engine.status();
    let p = st.engine.params();
    let id = st.current_track.load(Relaxed);
    let track = db::get_track(&st.db.lock(), id).ok().flatten();
    json!({
        "state": match s.state { sonora_engine::PlayState::Playing => "playing", sonora_engine::PlayState::Paused => "paused", _ => "stopped" },
        "position": s.position, "duration": s.duration, "speed": p.speed(), "volume": p.volume(), "muted": p.muted(),
        "bypass": p.bypass(), "preservePitch": p.preserve_pitch(),
        "track": track.as_ref().map(track_json),
    })
}

/// Pack values reset before applying a pack (mirrors PACK_BASE in the UI).
const PACK_BASE: &[(&str, f64)] = &[
    ("speed", 1.0), ("semitones", 0.0), ("preservePitch", 1.0), ("reverbMix", 0.0), ("reverbSize", 0.5), ("bassDb", 0.0), ("trebleDb", 0.0),
    ("autopanRate", 0.0), ("autopanDepth", 1.0), ("lowpassHz", 20000.0), ("highpassHz", 20.0),
];

fn command(sh: &Shared, st: &AppState, v: &Value) -> Response<std::io::Cursor<Vec<u8>>> {
    let action = v["action"].as_str().unwrap_or("");
    let p = st.engine.params();
    let mut params_changed = false;
    match action {
        // Queue-aware actions run in the app's own player so the queue stays correct.
        "toggle" | "play" | "pause" | "next" | "previous" | "seek" | "playTracks" | "favourite" => {
            let _ = sh.app.emit("remote-command", v.clone());
        }
        "volume" => {
            p.set_volume(v["value"].as_f64().unwrap_or(0.8) as f32);
            params_changed = true;
        }
        "speed" => {
            p.set_speed(v["value"].as_f64().unwrap_or(1.0) as f32);
            params_changed = true;
        }
        "bypass" => {
            p.set_bypass(v["value"].as_bool().unwrap_or(false));
            params_changed = true;
        }
        "pack" => {
            let id = v["value"].as_str().unwrap_or("");
            let all: Value = serde_json::from_str(PACKS).unwrap_or(Value::Null);
            let Some(pack) = all["packs"].as_array().and_then(|a| a.iter().find(|x| x["id"] == id)) else {
                return json_resp(404, json!({ "error": "unknown pack" }));
            };
            p.reset_fx();
            for (k, n) in PACK_BASE {
                p.set_by_name(k, *n);
            }
            p.set_bypass(false);
            if let Some(m) = pack["params"].as_object() {
                for (k, x) in m {
                    if let Some(n) = x.as_f64().or_else(|| x.as_bool().map(|b| if b { 1.0 } else { 0.0 })) {
                        p.set_by_name(k, n);
                    }
                }
            }
            let _ = sh.app.emit("remote-command", json!({ "action": "packApplied", "value": id }));
            params_changed = true;
        }
        _ => return json_resp(400, json!({ "error": "unknown action" })),
    }
    if params_changed {
        crate::commands::save_params(st);
        let _ = sh.app.emit("params-changed", crate::commands::params_json(st));
    }
    json_resp(200, state_json(st))
}

fn art(st: &AppState, path: &str, req: Request) {
    let id: i64 = path.trim_start_matches("/api/art/").parse().unwrap_or(0);
    let file = db::get_track(&st.db.lock(), id).ok().flatten().and_then(|t| t.artwork).map(PathBuf::from).filter(|p| p.is_file());
    match file.and_then(|f| std::fs::read(&f).ok().map(|b| (f, b))) {
        Some((f, bytes)) => {
            let ct = if f.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) { "image/png" } else { "image/jpeg" };
            let _ = req.respond(Response::from_data(bytes).with_header(header("Content-Type", ct)).with_header(header("Cache-Control", "max-age=86400")));
        }
        None => {
            let _ = req.respond(Response::from_string("").with_status_code(404));
        }
    }
}

/// Send a local song to the phone. Streams from Jamendo/SoundCloud are never shared.
fn download(st: &AppState, path: &str, req: Request) {
    let id: i64 = path.trim_start_matches("/api/download/").parse().unwrap_or(0);
    let t = db::get_track(&st.db.lock(), id).ok().flatten();
    let file = t.as_ref().filter(|t| t.source == "local").and_then(|t| t.path.clone()).map(PathBuf::from).filter(|p| p.is_file());
    let Some(f) = file else {
        let _ = req.respond(json_resp(403, json!({ "error": "Only songs from your own library can be sent to the phone." })));
        return;
    };
    let name = f.file_name().map(|n| n.to_string_lossy().replace('"', "")).unwrap_or_else(|| "song".into());
    match std::fs::File::open(&f) {
        Ok(file) => {
            let len = file.metadata().map(|m| m.len() as usize).ok();
            let resp = Response::new(
                200.into(),
                vec![header("Content-Type", "application/octet-stream"), header("Content-Disposition", &format!("attachment; filename=\"{name}\""))],
                file,
                len,
                None,
            );
            let _ = req.respond(resp);
        }
        Err(_) => {
            let _ = req.respond(Response::from_string("").with_status_code(404));
        }
    }
}

/// Receive a song from the phone into the SONORA Inbox folder (the watcher imports it).
fn upload(sh: &Shared, url: &str, req: &mut Request) -> Response<std::io::Cursor<Vec<u8>>> {
    let q = query(url);
    let Some(name) = q.get("name").and_then(|n| safe_name(n)) else {
        return json_resp(400, json!({ "error": "Only audio files (MP3, M4A, FLAC, WAV, OGG, Opus…) can be sent." }));
    };
    if req.body_length().is_some_and(|l| l as u64 > MAX_UPLOAD) {
        return json_resp(413, json!({ "error": "That file is too big (600 MB max)." }));
    }
    if std::fs::create_dir_all(&sh.inbox).is_err() {
        return json_resp(500, json!({ "error": "Couldn't create the inbox folder" }));
    }
    // Never overwrite: add (2), (3)… to the name.
    let mut target = sh.inbox.join(&name);
    let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = Path::new(&name).extension().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mut n = 2;
    while target.exists() {
        target = sh.inbox.join(format!("{stem} ({n}).{ext}"));
        n += 1;
    }
    let part = target.with_extension(format!("{ext}.part"));
    let res = (|| -> std::io::Result<u64> {
        let mut f = std::fs::File::create(&part)?;
        let copied = std::io::copy(&mut req.as_reader().take(MAX_UPLOAD + 1), &mut f)?;
        if copied > MAX_UPLOAD {
            return Err(std::io::Error::other("too big"));
        }
        f.sync_all()?;
        drop(f);
        std::fs::rename(&part, &target)?;
        Ok(copied)
    })();
    match res {
        Ok(bytes) => {
            let _ = sh.app.emit("remote-upload", json!({ "name": target.file_name().map(|n| n.to_string_lossy().to_string()), "bytes": bytes }));
            json_resp(200, json!({ "saved": target.file_name().map(|n| n.to_string_lossy().to_string()) }))
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            json_resp(500, json!({ "error": format!("Upload failed: {e}") }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_names_are_sanitised() {
        assert_eq!(safe_name("Night Drive (slowed).mp3").as_deref(), Some("Night Drive (slowed).mp3"));
        assert_eq!(safe_name("../../Windows/evil.mp3").as_deref(), Some("evil.mp3"));
        assert_eq!(safe_name("..\\..\\x.flac").as_deref().map(|s| s.ends_with("x.flac")), Some(true));
        assert!(safe_name("virus.exe").is_none());
        assert!(safe_name(".mp3").is_none() || safe_name(".mp3").as_deref() == Some("mp3"));
        assert!(safe_name("song.mp3.exe").is_none());
    }

    #[test]
    fn query_decoding() {
        let q = query("/api/upload?name=My%20Song%20%26%20Co.mp3&x=1");
        assert_eq!(q.get("name").map(String::as_str), Some("My Song & Co.mp3"));
    }

    #[test]
    fn pins_and_tokens_look_right() {
        assert_eq!(random_pin().len(), 6);
        assert_eq!(random_hex(24).len(), 48);
        assert_ne!(random_hex(16), random_hex(16));
    }
}
