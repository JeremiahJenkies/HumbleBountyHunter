//! Official SoundCloud API integration.
//!
//! * App credentials (client id + secret) are entered by the user and kept in the OS credential
//!   store (Windows Credential Manager), never in the database or the web UI bundle.
//! * Public browsing uses the Client Credentials grant; account features use Authorization Code
//!   + PKCE (S256) through a loopback redirect, as the API guide requires.
//! * Playback uses the documented `/tracks/{urn}/streams` endpoint. Under the API Terms of Use,
//!   User Content may not be modified unless the uploader has consented (e.g. a Creative Commons
//!   licence that allows adaptations). SONORA therefore applies speed, pitch and effects only to
//!   tracks whose licence permits derivatives; everything else plays unmodified at 1.00x.
//! * Every SoundCloud track shown carries uploader credit and a link back to soundcloud.com.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};

const API: &str = "https://api.soundcloud.com";
const AUTHORIZE: &str = "https://secure.soundcloud.com/authorize";
const TOKEN: &str = "https://secure.soundcloud.com/oauth/token";
const KEYRING_SERVICE: &str = "SONORA SoundCloud";
pub const DEFAULT_REDIRECT_PORT: u16 = 8746;

// ------------------------------------------------------------- licensing

/// Licences under which the uploader allows adaptations (derivative works).
pub fn license_allows_modification(license: Option<&str>) -> bool {
    matches!(
        license.unwrap_or("").to_ascii_lowercase().as_str(),
        "cc-by" | "cc-by-sa" | "cc-by-nc" | "cc-by-nc-sa" | "no-rights-reserved" | "cc0"
    )
}

pub fn license_label(license: Option<&str>) -> String {
    match license.unwrap_or("all-rights-reserved") {
        "all-rights-reserved" => "All rights reserved".into(),
        "no-rights-reserved" => "No rights reserved (CC0)".into(),
        other => other.to_uppercase().replace("CC-", "CC "),
    }
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Availability {
    Playable,
    Preview,
    Blocked,
    Unavailable,
}

pub fn availability(access: Option<&str>, streamable: Option<bool>) -> Availability {
    match access {
        Some("playable") if streamable != Some(false) => Availability::Playable,
        Some("preview") => Availability::Preview,
        Some("blocked") => Availability::Blocked,
        None if streamable == Some(true) => Availability::Playable,
        _ => Availability::Unavailable,
    }
}

// ------------------------------------------------------------- PKCE

pub fn pkce_pair() -> (String, String) {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
    let mut rng = rand::thread_rng();
    let verifier: String = (0..64).map(|_| CHARS[rng.gen_range(0..CHARS.len())] as char).collect();
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

pub(crate) fn random_state() -> String {
    let b: [u8; 16] = rand::thread_rng().gen();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

// ------------------------------------------------------------- secrets

fn entry(name: &str) -> AppResult<keyring::Entry> {
    Ok(keyring::Entry::new(KEYRING_SERVICE, name)?)
}

pub(crate) fn secret_get(name: &str) -> Option<String> {
    entry(name).ok()?.get_password().ok()
}

pub(crate) fn secret_set(name: &str, value: Option<&str>) -> AppResult<()> {
    let e = entry(name)?;
    match value {
        Some(v) => e.set_password(v)?,
        None => match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(x) => return Err(x.into()),
        },
    }
    Ok(())
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: i64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ScConfigStatus {
    pub has_credentials: bool,
    pub client_id_hint: Option<String>,
    pub redirect_uri: String,
    pub signed_in: bool,
}

pub fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}/callback")
}

// ------------------------------------------------------------- client

pub struct SoundCloud {
    http: reqwest::Client,
    app_tokens: tokio::sync::Mutex<Option<Tokens>>,
    user_tokens: tokio::sync::Mutex<Option<Tokens>>,
    pub redirect_port: std::sync::atomic::AtomicU16,
    cache_dir: PathBuf,
}

fn now() -> i64 {
    crate::db::now()
}

impl SoundCloud {
    pub fn new(cache_dir: PathBuf) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("HumbleBountyHunter/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()
            .expect("http client");
        let user = secret_get("user_tokens").and_then(|s| serde_json::from_str(&s).ok());
        Self {
            http,
            app_tokens: tokio::sync::Mutex::new(None),
            user_tokens: tokio::sync::Mutex::new(user),
            redirect_port: std::sync::atomic::AtomicU16::new(DEFAULT_REDIRECT_PORT),
            cache_dir,
        }
    }

    fn credentials() -> Option<(String, String)> {
        Some((secret_get("client_id")?, secret_get("client_secret")?))
    }

    pub async fn status(&self) -> ScConfigStatus {
        let id = secret_get("client_id");
        ScConfigStatus {
            has_credentials: Self::credentials().is_some(),
            client_id_hint: id.map(|s| format!("{}…", s.chars().take(6).collect::<String>())),
            redirect_uri: redirect_uri(self.redirect_port.load(std::sync::atomic::Ordering::Relaxed)),
            signed_in: self.user_tokens.lock().await.is_some(),
        }
    }

    pub async fn set_credentials(&self, client_id: Option<&str>, client_secret: Option<&str>) -> AppResult<()> {
        secret_set("client_id", client_id.map(str::trim).filter(|s| !s.is_empty()))?;
        secret_set("client_secret", client_secret.map(str::trim).filter(|s| !s.is_empty()))?;
        *self.app_tokens.lock().await = None;
        Ok(())
    }

    async fn token_request(&self, form: &[(&str, &str)], basic: bool) -> AppResult<Tokens> {
        let (id, secret) = Self::credentials().ok_or_else(|| AppError::msg("Add your SoundCloud app credentials in Settings first."))?;
        let mut req = self.http.post(TOKEN).header("accept", "application/json; charset=utf-8");
        let mut body: Vec<(&str, &str)> = form.to_vec();
        if basic {
            req = req.basic_auth(&id, Some(&secret));
        } else {
            body.push(("client_id", &id));
            body.push(("client_secret", &secret));
        }
        let resp = req.form(&body).send().await?;
        let status = resp.status();
        let v: Value = resp.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let msg = v.get("error_description").or(v.get("error")).and_then(Value::as_str).unwrap_or("token request failed");
            return Err(AppError::msg(format!("SoundCloud authentication failed ({status}): {msg}")));
        }
        Ok(Tokens {
            access_token: v["access_token"].as_str().unwrap_or_default().to_string(),
            refresh_token: v["refresh_token"].as_str().map(String::from),
            expires_at: now() + v["expires_in"].as_i64().unwrap_or(3600) - 60,
        })
    }

    /// Token for public endpoints: the signed-in user's if any, otherwise an app token
    /// (cached, because SoundCloud limits how many client-credential tokens can be issued).
    async fn token(&self) -> AppResult<String> {
        if let Some(t) = self.user_token().await? {
            return Ok(t);
        }
        let mut app = self.app_tokens.lock().await;
        if let Some(t) = app.as_ref().filter(|t| t.expires_at > now()) {
            return Ok(t.access_token.clone());
        }
        if app.is_none() {
            if let Some(cached) = secret_get("app_tokens").and_then(|s| serde_json::from_str::<Tokens>(&s).ok()) {
                if cached.expires_at > now() {
                    let tok = cached.access_token.clone();
                    *app = Some(cached);
                    return Ok(tok);
                }
            }
        }
        let t = self.token_request(&[("grant_type", "client_credentials")], true).await?;
        let _ = secret_set("app_tokens", Some(&serde_json::to_string(&t).unwrap_or_default()));
        let tok = t.access_token.clone();
        *app = Some(t);
        Ok(tok)
    }

    async fn user_token(&self) -> AppResult<Option<String>> {
        let mut g = self.user_tokens.lock().await;
        let Some(t) = g.clone() else { return Ok(None) };
        if t.expires_at > now() {
            return Ok(Some(t.access_token));
        }
        // Refresh tokens are single-use: store the new pair immediately.
        let Some(rt) = t.refresh_token.clone() else {
            *g = None;
            let _ = secret_set("user_tokens", None);
            return Ok(None);
        };
        match self.token_request(&[("grant_type", "refresh_token"), ("refresh_token", &rt)], false).await {
            Ok(nt) => {
                secret_set("user_tokens", Some(&serde_json::to_string(&nt).unwrap_or_default()))?;
                let tok = nt.access_token.clone();
                *g = Some(nt);
                Ok(Some(tok))
            }
            Err(e) => {
                // Expired or revoked: drop the session so the user can reconnect.
                *g = None;
                let _ = secret_set("user_tokens", None);
                Err(AppError::msg(format!("Your SoundCloud session expired — please connect again. ({e})")))
            }
        }
    }

    /// Full Authorization Code + PKCE flow. `open_url` opens the system browser.
    pub async fn connect(&self, open_url: impl FnOnce(String) -> AppResult<()>) -> AppResult<Value> {
        let (client_id, _) = Self::credentials().ok_or_else(|| AppError::msg("Add your SoundCloud app credentials in Settings first."))?;
        let port = self.redirect_port.load(std::sync::atomic::Ordering::Relaxed);
        let redirect = redirect_uri(port);
        let (verifier, challenge) = pkce_pair();
        let state = random_state();
        let listener = TcpListener::bind(("127.0.0.1", port))
            .map_err(|e| AppError::msg(format!("Could not listen on 127.0.0.1:{port} for the sign-in redirect: {e}")))?;
        let mut url = url::Url::parse(AUTHORIZE).expect("static url");
        url.query_pairs_mut()
            .append_pair("client_id", &client_id)
            .append_pair("redirect_uri", &redirect)
            .append_pair("response_type", "code")
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state);
        open_url(url.to_string())?;

        let expected_state = state.clone();
        let code = tokio::task::spawn_blocking(move || wait_for_code(listener, &expected_state, "SoundCloud"))
            .await
            .map_err(|e| AppError::msg(e.to_string()))??;
        let t = self
            .token_request(
                &[
                    ("grant_type", "authorization_code"),
                    ("redirect_uri", &redirect),
                    ("code_verifier", &verifier),
                    ("code", &code),
                ],
                false,
            )
            .await?;
        secret_set("user_tokens", Some(&serde_json::to_string(&t).unwrap_or_default()))?;
        *self.user_tokens.lock().await = Some(t);
        self.get("/me", &[]).await
    }

    pub async fn disconnect(&self) -> AppResult<()> {
        *self.user_tokens.lock().await = None;
        secret_set("user_tokens", None)?;
        Ok(())
    }

    pub async fn get(&self, path: &str, query: &[(&str, String)]) -> AppResult<Value> {
        let url = if path.starts_with("http") { path.to_string() } else { format!("{API}{path}") };
        let mut retried = false;
        loop {
            let token = self.token().await?;
            let resp = self
                .http
                .get(&url)
                .query(query)
                .header("accept", "application/json; charset=utf-8")
                .header("Authorization", format!("OAuth {token}"))
                .send()
                .await?;
            let status = resp.status();
            if status == reqwest::StatusCode::UNAUTHORIZED && !retried {
                // Token revoked early: clear the app token and retry once.
                *self.app_tokens.lock().await = None;
                let _ = secret_set("app_tokens", None);
                retried = true;
                continue;
            }
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                return Err(AppError::msg("SoundCloud rate limit reached. Try again later."));
            }
            if !status.is_success() {
                return Err(AppError::msg(match status.as_u16() {
                    401 => "SoundCloud needs you to sign in for this.".to_string(),
                    403 => "This SoundCloud content isn't available (it may be restricted in your region).".to_string(),
                    404 => "Not found on SoundCloud.".to_string(),
                    _ => format!("SoundCloud request failed ({status})."),
                }));
            }
            return Ok(resp.json().await?);
        }
    }

    pub async fn search(&self, kind: &str, q: &str, genre: Option<&str>, next: Option<&str>) -> AppResult<Value> {
        if let Some(n) = next {
            return self.get(n, &[]).await;
        }
        let path = match kind {
            "users" => "/users",
            "playlists" => "/playlists",
            _ => "/tracks",
        };
        let mut query = vec![("q", q.to_string()), ("limit", "30".into()), ("linked_partitioning", "true".into())];
        if kind == "tracks" {
            query.push(("access", "playable,preview,blocked".into()));
            if let Some(g) = genre.filter(|g| !g.is_empty()) {
                query.push(("genres", g.to_string()));
            }
        }
        if kind == "playlists" {
            query.push(("show_tracks", "false".into()));
        }
        self.get(path, &query).await
    }

    pub async fn playlist_tracks(&self, urn: &str) -> AppResult<Value> {
        self.get(&format!("/playlists/{urn}/tracks"), &[("linked_partitioning", "true".into()), ("limit", "100".into())]).await
    }

    pub async fn user_tracks(&self, urn: &str) -> AppResult<Value> {
        self.get(&format!("/users/{urn}/tracks"), &[("linked_partitioning", "true".into()), ("limit", "50".into())]).await
    }

    /// Fetch the stream for a track into the local cache and return the file path.
    /// Returns (path, is_preview).
    pub async fn fetch_stream(&self, urn: &str, access: Availability) -> AppResult<(PathBuf, bool)> {
        if access == Availability::Blocked || access == Availability::Unavailable {
            return Err(AppError::msg("This track can't be played through the SoundCloud API (blocked or restricted)."));
        }
        let safe: String = urn.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let dir = self.cache_dir.join("soundcloud");
        std::fs::create_dir_all(&dir)?;
        let preview = access == Availability::Preview;
        for ext in ["mp3", "m4a", "opus"] {
            let p = dir.join(format!("{safe}{}.{ext}", if preview { "-preview" } else { "" }));
            if p.exists() && std::fs::metadata(&p).map(|m| m.len() > 1024).unwrap_or(false) {
                return Ok((p, preview));
            }
        }
        let streams = self.get(&format!("/tracks/{urn}/streams"), &[]).await?;
        let pick = |k: &str| streams.get(k).and_then(Value::as_str).map(String::from);
        let token = self.token().await?;
        if preview {
            let url = pick("preview_mp3_128_url").ok_or_else(|| AppError::msg("No preview stream available."))?;
            let out = dir.join(format!("{safe}-preview.mp3"));
            self.download(&url, &token, &out).await?;
            return Ok((out, true));
        }
        if let Some(url) = pick("http_mp3_128_url") {
            let out = dir.join(format!("{safe}.mp3"));
            self.download(&url, &token, &out).await?;
            return Ok((out, false));
        }
        for (key, ext) in [("hls_mp3_128_url", "mp3"), ("hls_aac_160_url", "m4a"), ("hls_opus_64_url", "opus")] {
            if let Some(url) = pick(key) {
                let out = dir.join(format!("{safe}.{ext}"));
                if self.download_hls(&url, &token, &out).await.is_ok() {
                    return Ok((out, false));
                }
            }
        }
        if let Some(url) = pick("preview_mp3_128_url") {
            let out = dir.join(format!("{safe}-preview.mp3"));
            self.download(&url, &token, &out).await?;
            return Ok((out, true));
        }
        Err(AppError::msg("SoundCloud returned no playable stream for this track."))
    }

    async fn fetch_bytes(&self, url: &str, token: &str) -> AppResult<Vec<u8>> {
        let resp = self.http.get(url).header("Authorization", format!("OAuth {token}")).send().await?;
        if !resp.status().is_success() {
            return Err(AppError::msg(format!("Stream request failed ({})", resp.status())));
        }
        Ok(resp.bytes().await?.to_vec())
    }

    async fn download(&self, url: &str, token: &str, out: &Path) -> AppResult<()> {
        let bytes = self.fetch_bytes(url, token).await?;
        let tmp = out.with_extension("part");
        tokio::fs::write(&tmp, &bytes).await?;
        tokio::fs::rename(&tmp, out).await?;
        Ok(())
    }

    /// Download an HLS playlist (init segment + media segments) into one file.
    async fn download_hls(&self, url: &str, token: &str, out: &Path) -> AppResult<()> {
        let base = url::Url::parse(url).map_err(|e| AppError::msg(e.to_string()))?;
        let text = String::from_utf8_lossy(&self.fetch_bytes(url, token).await?).into_owned();
        let mut parts: Vec<String> = vec![];
        for line in text.lines() {
            let l = line.trim();
            if let Some(rest) = l.strip_prefix("#EXT-X-MAP:") {
                if let Some(u) = rest.split("URI=\"").nth(1).and_then(|s| s.split('"').next()) {
                    parts.push(u.to_string());
                }
            } else if !l.is_empty() && !l.starts_with('#') {
                parts.push(l.to_string());
            }
        }
        if parts.is_empty() {
            return Err(AppError::msg("empty HLS playlist"));
        }
        let tmp = out.with_extension("part");
        let mut file = std::fs::File::create(&tmp)?;
        for p in parts {
            let u = base.join(&p).map_err(|e| AppError::msg(e.to_string()))?;
            let resp = self.http.get(u).send().await?;
            if !resp.status().is_success() {
                return Err(AppError::msg(format!("segment failed ({})", resp.status())));
            }
            file.write_all(&resp.bytes().await?)?;
        }
        drop(file);
        std::fs::rename(&tmp, out)?;
        Ok(())
    }
}

/// Accept one HTTP request on the loopback listener and extract the authorization code.
pub(crate) fn wait_for_code(listener: TcpListener, expected_state: &str, service: &str) -> AppResult<String> {
    // Poll, so giving up in the browser doesn't keep the port and a thread for ever.
    listener.set_nonblocking(true)?;
    let deadline = std::time::Instant::now() + Duration::from_secs(300);
    loop {
        if std::time::Instant::now() > deadline {
            return Err(AppError::msg(format!("Timed out waiting for the {service} sign-in.")));
        }
        let mut stream = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut first = String::new();
        BufReader::new(&stream).read_line(&mut first)?;
        let target = first.split_whitespace().nth(1).unwrap_or("/");
        let u = url::Url::parse(&format!("http://127.0.0.1{target}")).map_err(|e| AppError::msg(e.to_string()))?;
        if u.path() != "/callback" {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            continue;
        }
        let get = |k: &str| u.query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.into_owned());
        let (ok, msg) = match (get("code"), get("state"), get("error")) {
            (_, _, Some(err)) => (Err(AppError::msg(format!("{service} sign-in was cancelled ({err})."))), "Sign-in cancelled."),
            (Some(code), Some(st), _) if st == expected_state => (Ok(code), "Connected to HumbleBountyHunter. You can close this tab."),
            _ => (Err(AppError::msg("Sign-in response did not match (state mismatch).")), "Sign-in failed."),
        };
        let body = format!(
            "<!doctype html><meta charset=utf-8><title>HumbleBountyHunter</title><body style=\"background:#0d0f17;color:#e8e9f3;font:16px system-ui;display:grid;place-items:center;height:100vh;margin:0\"><p>{msg}</p></body>"
        );
        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        return ok;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_matches_rfc7636_example() {
        // RFC 7636 appendix B test vector.
        let v = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let c = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(v.as_bytes()));
        assert_eq!(c, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let (v2, c2) = pkce_pair();
        assert_eq!(v2.len(), 64);
        assert_eq!(c2, base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(v2.as_bytes())));
    }

    #[test]
    fn licence_rules() {
        assert!(license_allows_modification(Some("cc-by")));
        assert!(license_allows_modification(Some("cc-by-nc-sa")));
        assert!(license_allows_modification(Some("no-rights-reserved")));
        assert!(!license_allows_modification(Some("cc-by-nd")));
        assert!(!license_allows_modification(Some("cc-by-nc-nd")));
        assert!(!license_allows_modification(Some("all-rights-reserved")));
        assert!(!license_allows_modification(None));
    }

    #[test]
    fn availability_rules() {
        assert_eq!(availability(Some("playable"), Some(true)), Availability::Playable);
        assert_eq!(availability(Some("preview"), Some(true)), Availability::Preview);
        assert_eq!(availability(Some("blocked"), None), Availability::Blocked);
        assert_eq!(availability(Some("playable"), Some(false)), Availability::Unavailable);
    }

    #[test]
    fn loopback_redirect_extracts_code_and_checks_state() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || wait_for_code(l, "abc", "SoundCloud"));
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(b"GET /callback?code=XYZ&state=abc HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        assert_eq!(h.join().unwrap().unwrap(), "XYZ");

        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || wait_for_code(l, "abc", "SoundCloud"));
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(b"GET /callback?code=XYZ&state=evil HTTP/1.1\r\n\r\n").unwrap();
        assert!(h.join().unwrap().is_err());
    }
}
