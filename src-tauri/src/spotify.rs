//! Spotify through its official Web API: sign-in with the listener's own free app registration
//! (Authorization Code + PKCE, no secret), then library, search and playback control. Audio is only
//! ever played by Spotify itself (the Web Playback SDK in the interface, or another Spotify Connect
//! device), so it never reaches our engine: no effects, no downloads.

use std::net::TcpListener;
use std::time::Duration;

use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::{AppError, AppResult};
use crate::soundcloud::{pkce_pair, random_state, secret_get, secret_set, wait_for_code};

const AUTHORIZE: &str = "https://accounts.spotify.com/authorize";
const TOKEN: &str = "https://accounts.spotify.com/api/token";
const API: &str = "https://api.spotify.com/v1";
/// Registered as http://127.0.0.1:8765/callback. With PKCE Spotify accepts any loopback port, so a
/// busy port is no problem.
const PORT: u16 = 8765;
const SCOPES: &str = "streaming user-read-email user-read-private user-read-playback-state user-modify-playback-state user-library-read user-library-modify playlist-read-private playlist-read-collaborative";

struct Access {
    token: String,
    expires_at: i64,
}

pub struct Spotify {
    http: std::sync::OnceLock<reqwest::Client>,
    client_id: Mutex<Option<String>>,
    access: tokio::sync::Mutex<Option<Access>>,
}

#[derive(Deserialize)]
struct TokenReply {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: i64,
}

pub fn redirect_uri() -> String {
    format!("http://127.0.0.1:{PORT}/callback")
}

/// Only the parts of the API this app uses.
fn allowed(method: &str, path: &str) -> bool {
    let p = path.split('?').next().unwrap_or("");
    if !path.starts_with('/') || path.contains("..") || path.contains("//") {
        return false;
    }
    match method {
        "GET" => p == "/me" || p == "/search" || ["/me/playlists", "/me/tracks", "/me/albums", "/me/player", "/me/library/contains", "/playlists/", "/albums/"].iter().any(|a| p.starts_with(a)),
        "PUT" => p.starts_with("/me/player") || p == "/me/library",
        "POST" => p.starts_with("/me/player/"),
        "DELETE" => p == "/me/library",
        _ => false,
    }
}

impl Spotify {
    pub fn new(client_id: Option<String>) -> Self {
        Self { http: Default::default(), client_id: Mutex::new(client_id.filter(|s| !s.is_empty())), access: Default::default() }
    }

    /// Made on first use: people who never use Spotify don't pay for it.
    fn http(&self) -> &reqwest::Client {
        self.http.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(20)).build().expect("http client"))
    }

    pub fn status(&self) -> Value {
        json!({ "clientId": *self.client_id.lock(), "redirectUri": redirect_uri(), "signedIn": self.client_id.lock().is_some() && secret_get("spotify_refresh").is_some() })
    }

    pub async fn set_client_id(&self, id: Option<String>) -> AppResult<()> {
        let id = id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        if id.as_ref().is_some_and(|s| s.len() != 32 || !s.chars().all(|c| c.is_ascii_hexdigit())) {
            return Err(AppError::msg("A Spotify Client ID is 32 letters and digits. Copy it from your app's page on developer.spotify.com."));
        }
        if *self.client_id.lock() != id {
            self.disconnect().await?;
            *self.client_id.lock() = id;
        }
        Ok(())
    }

    pub async fn disconnect(&self) -> AppResult<()> {
        *self.access.lock().await = None;
        secret_set("spotify_refresh", None)
    }

    fn id(&self) -> AppResult<String> {
        self.client_id.lock().clone().ok_or_else(|| AppError::msg("Add your Spotify Client ID first."))
    }

    async fn token_request(&self, form: &[(&str, &str)]) -> AppResult<Access> {
        let r = self.http().post(TOKEN).form(form).send().await?;
        let status = r.status();
        let v: Value = r.json().await.unwrap_or_default();
        if !status.is_success() {
            let why = v["error_description"].as_str().or(v["error"].as_str()).unwrap_or("request refused");
            if v["error"] == "invalid_grant" {
                let _ = secret_set("spotify_refresh", None);
                return Err(AppError::msg("Your Spotify sign-in has expired. Connect again."));
            }
            return Err(AppError::msg(format!("Spotify sign-in failed: {why}")));
        }
        let t: TokenReply = serde_json::from_value(v).map_err(|e| AppError::msg(format!("Spotify sent an unreadable reply: {e}")))?;
        // PKCE refresh tokens are replaced as they are used. The short-lived access token stays in memory.
        if let Some(r) = &t.refresh_token {
            secret_set("spotify_refresh", Some(r))?;
        }
        Ok(Access { token: t.access_token, expires_at: crate::db::now() + t.expires_in - 60 })
    }

    pub async fn connect(&self, open_url: impl FnOnce(String) -> AppResult<()>) -> AppResult<Value> {
        let id = self.id()?;
        let listener = TcpListener::bind(("127.0.0.1", PORT)).or_else(|_| TcpListener::bind(("127.0.0.1", 0)))?;
        let redirect = format!("http://127.0.0.1:{}/callback", listener.local_addr()?.port());
        let (verifier, challenge) = pkce_pair();
        let state = random_state();
        let url = url::Url::parse_with_params(
            AUTHORIZE,
            [("client_id", id.as_str()), ("response_type", "code"), ("redirect_uri", &redirect), ("code_challenge_method", "S256"), ("code_challenge", &challenge), ("state", &state), ("scope", SCOPES)],
        )
        .expect("static url");
        open_url(url.to_string())?;
        let code = tokio::task::spawn_blocking(move || wait_for_code(listener, &state, "Spotify")).await.map_err(|e| AppError::msg(e.to_string()))??;
        let a = self
            .token_request(&[("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", &redirect), ("client_id", &id), ("code_verifier", &verifier)])
            .await?;
        *self.access.lock().await = Some(a);
        self.request("GET", "/me", None).await
    }

    /// A valid access token, refreshed when needed. The lock makes simultaneous callers share one
    /// refresh, because each refresh token works only once.
    pub async fn token(&self) -> AppResult<String> {
        let mut a = self.access.lock().await;
        if let Some(x) = a.as_ref().filter(|x| x.expires_at > crate::db::now()) {
            return Ok(x.token.clone());
        }
        let refresh = secret_get("spotify_refresh").ok_or_else(|| AppError::msg("Connect your Spotify account first."))?;
        let id = self.id()?;
        let fresh = self.token_request(&[("grant_type", "refresh_token"), ("refresh_token", &refresh), ("client_id", &id)]).await?;
        let token = fresh.token.clone();
        *a = Some(fresh);
        Ok(token)
    }

    pub async fn request(&self, method: &str, path: &str, body: Option<Value>) -> AppResult<Value> {
        if !allowed(method, path) {
            return Err(AppError::msg("That Spotify request isn't supported."));
        }
        let m = reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| AppError::msg(e.to_string()))?;
        let mut r = self.http().request(m, format!("{API}{path}")).bearer_auth(self.token().await?);
        r = match body {
            Some(b) => r.json(&b),
            None if method != "GET" => r.header("content-length", "0"),
            None => r,
        };
        let r = r.send().await.map_err(|e| AppError::msg(format!("Spotify can't be reached: {e}")))?;
        let status = r.status();
        let retry = r.headers().get("retry-after").and_then(|h| h.to_str().ok()).map(String::from);
        let v: Value = serde_json::from_str(&r.text().await.unwrap_or_default()).unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(v);
        }
        let why = v["error"]["message"].as_str().unwrap_or("").to_string();
        Err(AppError::msg(match (status.as_u16(), v["error"]["reason"].as_str()) {
            (_, Some("PREMIUM_REQUIRED")) => "Spotify only lets apps play music for Premium accounts.".into(),
            (_, Some("NO_ACTIVE_DEVICE")) => "No Spotify device is active. Choose one from the device menu.".into(),
            (401, _) => "Your Spotify sign-in has expired. Connect again.".into(),
            (403, _) => format!("Spotify refused: {}", if why.is_empty() { "your account may need Premium, or adding under User Management in your Spotify app" } else { &why }),
            (429, _) => format!("Spotify is limiting requests. Try again in {} seconds.", retry.as_deref().unwrap_or("a few")),
            (s, _) => format!("Spotify error {s}{}{why}", if why.is_empty() { "" } else { ": " }),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_endpoints_are_reachable() {
        for (m, p) in [("GET", "/me"), ("GET", "/search?q=a&type=track"), ("GET", "/playlists/abc/items?limit=50"), ("PUT", "/me/player/play?device_id=x"), ("POST", "/me/player/next"), ("PUT", "/me/library?uris=x")] {
            assert!(allowed(m, p), "{m} {p}");
        }
        for (m, p) in [("DELETE", "/playlists/abc/items"), ("POST", "/me/playlists"), ("GET", "/users/x"), ("GET", "me"), ("GET", "/playlists/../me"), ("PATCH", "/me")] {
            assert!(!allowed(m, p), "{m} {p}");
        }
    }
}
