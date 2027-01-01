//! Jamendo provider through the official API v3.0 (https://developer.jamendo.com/v3.0).
//!
//! Terms followed (devportal.jamendo.com/api_terms_of_use):
//! * non-commercial use only (SONORA is free and has no ads);
//! * audio is buffered only to play it, never kept for offline use — see `stream_buffer` in
//!   commands; nothing from Jamendo goes into SONORA's persistent cache;
//! * every track credits its artist and Jamendo and links to its Jamendo page;
//! * each track's Creative Commons licence is stored and shown; "ND" tracks play unmodified;
//! * rate limits are respected: results are cached in memory for a few minutes.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::Value;

use super::{licence_from_cc_url, UnifiedTrack};
use crate::error::{AppError, AppResult};

pub const API: &str = "https://api.jamendo.com/v3.0";
const CACHE_SECS: u64 = 600;

pub struct Jamendo {
    http: reqwest::Client,
    client_id: Mutex<Option<String>>,
    cache: Mutex<HashMap<String, (Instant, Value)>>,
}

/// Jamendo's `order` value for a UI sort. `None` = leave it to the API (best match).
/// Each endpoint names its date field differently.
pub fn order_param(kind: &str, sort: &str) -> Option<&'static str> {
    match (sort, kind) {
        ("popular", _) => Some("popularity_total"),
        ("newest", "artists") => Some("joindate_desc"),
        ("newest", _) => Some("releasedate_desc"),
        _ => None,
    }
}

impl Jamendo {
    pub fn new(client_id: Option<String>) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("HumbleBountyHunter/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(20))
            .build()
            .expect("http client");
        Self { http, client_id: Mutex::new(client_id.filter(|s| !s.trim().is_empty())), cache: Mutex::new(HashMap::new()) }
    }

    pub fn configured(&self) -> bool {
        self.client_id.lock().is_some()
    }

    pub fn set_client_id(&self, id: Option<String>) {
        *self.client_id.lock() = id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        self.cache.lock().clear();
    }

    /// GET an endpoint. Returns the `results` array; API errors from the `headers` block surface
    /// as messages (e.g. an invalid client id).
    pub async fn get(&self, endpoint: &str, params: &[(&str, String)]) -> AppResult<Vec<Value>> {
        let id = self.client_id.lock().clone().ok_or_else(|| AppError::msg("Jamendo isn't set up: add a client ID in Settings → Sources"))?;
        let mut q: Vec<(&str, String)> = vec![("client_id", id), ("format", "json".into())];
        q.extend(params.iter().cloned());
        let key = format!("{endpoint}?{}", q.iter().skip(1).map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&"));
        if let Some((at, v)) = self.cache.lock().get(&key) {
            if at.elapsed().as_secs() < CACHE_SECS {
                return Ok(results(v)?);
            }
        }
        let resp = self
            .http
            .get(format!("{API}/{endpoint}/"))
            .query(&q)
            .send()
            .await
            .map_err(|e| AppError::msg(format!("Jamendo unreachable: {e}")))?;
        let status = resp.status();
        let v: Value = resp.json().await.map_err(|e| AppError::msg(format!("Jamendo sent an unreadable reply ({status}): {e}")))?;
        let out = results(&v)?;
        let mut c = self.cache.lock();
        if c.len() >= 24 {
            c.clear();
        }
        c.insert(key, (Instant::now(), v));
        Ok(out)
    }

    pub async fn tracks(&self, params: &[(&str, String)]) -> AppResult<Vec<UnifiedTrack>> {
        let mut p: Vec<(&str, String)> = vec![
            ("include", "musicinfo licenses".into()),
            ("imagesize", "300".into()),
            ("audioformat", "mp32".into()),
        ];
        p.extend(params.iter().cloned());
        Ok(self.get("tracks", &p).await?.iter().filter_map(map_track).collect())
    }

    /// Check a client id by making one small request with it.
    pub async fn verify(&self) -> AppResult<()> {
        self.get("tracks", &[("limit", "1".into())]).await.map(|_| ())
    }

    /// The download address and details of a track, if its artist allows downloads.
    pub async fn download_info(&self, id: &str) -> AppResult<(String, crate::convert::Meta)> {
        let r = self.get("tracks", &[("id", id.to_string()), ("include", "licenses".into()), ("audiodlformat", "mp32".into())]).await?;
        let v = r.first().ok_or_else(|| AppError::msg("Jamendo doesn't have this track any more."))?;
        let url = s(&v["audiodownload"]).filter(|_| v["audiodownload_allowed"].as_bool() == Some(true)).ok_or_else(|| AppError::msg("The artist doesn't allow downloads of this track."))?;
        let t = map_track(v).ok_or_else(|| AppError::msg("Jamendo sent incomplete track details."))?;
        Ok((
            url,
            crate::convert::Meta {
                title: Some(t.title),
                artist: t.artist.clone(),
                album: t.album,
                album_artist: t.artist,
                track_no: v["position"].as_u64().map(|n| n as u32),
                year: t.release_date.and_then(|d| d.get(..4).and_then(|y| y.parse().ok())),
                comment: Some(format!("{}. {}", t.licence.label, t.source_url.unwrap_or_default())),
            },
        ))
    }

    pub async fn download_to(&self, url: &str, path: &std::path::Path) -> AppResult<()> {
        use tokio::io::AsyncWriteExt;
        let mut resp = self.http.get(url).send().await.map_err(|e| AppError::msg(format!("Jamendo stream failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(AppError::msg(format!("Jamendo stream failed: HTTP {}", resp.status())));
        }
        let tmp = path.with_extension("part");
        let mut f = tokio::fs::File::create(&tmp).await?;
        while let Some(chunk) = resp.chunk().await.map_err(|e| AppError::msg(e.to_string()))? {
            f.write_all(&chunk).await?;
        }
        f.flush().await?;
        drop(f);
        tokio::fs::rename(&tmp, path).await?;
        Ok(())
    }
}

/// The `results` array, or the API's error message.
fn results(v: &Value) -> AppResult<Vec<Value>> {
    let h = &v["headers"];
    if h["status"].as_str().is_some_and(|s| s != "success") {
        let msg = h["error_message"].as_str().filter(|m| !m.is_empty()).unwrap_or("request failed");
        return Err(AppError::msg(format!("Jamendo: {msg} (code {})", h["code"])));
    }
    Ok(v["results"].as_array().cloned().unwrap_or_default())
}

fn s(v: &Value) -> Option<String> {
    match v {
        Value::String(x) if !x.trim().is_empty() => Some(x.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Map one Jamendo track. Fields Jamendo leaves empty stay `None`.
pub fn map_track(v: &Value) -> Option<UnifiedTrack> {
    let id = s(&v["id"])?;
    let title = s(&v["name"])?;
    let artist = s(&v["artist_name"]);
    let mut licence = licence_from_cc_url(v["license_ccurl"].as_str());
    licence.download_allowed = v["audiodownload_allowed"].as_bool();
    let genre = v["musicinfo"]["tags"]["genres"].as_array().and_then(|g| g.first()).and_then(|g| g.as_str()).map(|g| {
        let mut c = g.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    });
    let audio = s(&v["audio"]);
    let page = s(&v["shareurl"]).or_else(|| s(&v["shorturl"]));
    Some(UnifiedTrack {
        id: format!("jamendo:{id}"),
        provider_id: "jamendo".into(),
        provider_name: "Jamendo".into(),
        ext_id: id,
        attribution: Some(format!("“{title}” by {} — on Jamendo ({})", artist.as_deref().unwrap_or("unknown artist"), licence.label)),
        title,
        artist,
        album: s(&v["album_name"]),
        artwork: s(&v["image"]).or_else(|| s(&v["album_image"])),
        duration: v["duration"].as_f64().or_else(|| v["duration"].as_str().and_then(|d| d.parse().ok())).filter(|d| *d > 0.0),
        genre,
        release_date: s(&v["releasedate"]),
        source_url: page,
        availability: if audio.is_some() { "playable".into() } else { "unavailable".into() },
        playback_ref: audio,
        licence,
        audio_format: Some("MP3 (VBR)".into()),
        library_id: None,
        also_on: vec![],
        raw: None,
    })
}

/// Map a Jamendo artist or album result to a small card.
pub fn map_entity(kind: &str, v: &Value) -> Option<Value> {
    let id = s(&v["id"])?;
    let name = s(&v["name"])?;
    Some(serde_json::json!({
        "id": format!("jamendo:{kind}:{id}"),
        "extId": id,
        "providerId": "jamendo",
        "kind": kind,
        "name": name,
        "artist": s(&v["artist_name"]),
        "image": s(&v["image"]),
        "url": s(&v["shareurl"]).or_else(|| s(&v["website"])),
        "releaseDate": s(&v["releasedate"]).or_else(|| s(&v["joindate"])),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shaped exactly like the documented v3.0 `tracks` response (field names from the docs).
    const SAMPLE: &str = r#"{
      "headers": {"status": "success", "code": 0, "error_message": "", "warnings": "", "results_count": 2},
      "results": [
        {"id": "1532771", "name": "Neon Rain", "duration": 214, "artist_id": "7908", "artist_name": "Kairo Lights",
         "artist_idstr": "kairo-lights", "album_name": "City After Dark", "album_id": "184331",
         "license_ccurl": "http://creativecommons.org/licenses/by-nc-sa/3.0/", "position": 2, "releasedate": "2021-03-12",
         "album_image": "https://usercontent.jamendo.com?type=album&id=184331&width=300",
         "audio": "https://prod-1.storage.jamendo.com/?trackid=1532771&format=mp32",
         "audiodownload": "", "audiodownload_allowed": false,
         "shorturl": "https://jamen.do/t/1532771", "shareurl": "https://www.jamendo.com/track/1532771",
         "image": "https://usercontent.jamendo.com?type=album&id=184331&width=300",
         "musicinfo": {"vocalinstrumental": "instrumental", "lang": "", "gender": "", "acousticelectric": "electric",
                       "speed": "medium", "tags": {"genres": ["electronic", "chillout"], "instruments": ["synthesizer"], "vartags": ["night"]}}},
        {"id": "99", "name": "Untitled Single", "duration": 0, "artist_id": "1", "artist_name": "",
         "album_name": "", "album_id": "", "license_ccurl": "http://creativecommons.org/licenses/by-nd/4.0/",
         "releasedate": "", "album_image": "", "audio": "", "audiodownload": "", "audiodownload_allowed": false,
         "shareurl": "https://www.jamendo.com/track/99", "image": "", "musicinfo": {"tags": {"genres": []}}}
      ]
    }"#;

    #[test]
    fn maps_documented_track_fields() {
        let v: Value = serde_json::from_str(SAMPLE).unwrap();
        let r = results(&v).unwrap();
        let a = map_track(&r[0]).unwrap();
        assert_eq!(a.id, "jamendo:1532771");
        assert_eq!(a.artist.as_deref(), Some("Kairo Lights"));
        assert_eq!(a.album.as_deref(), Some("City After Dark"));
        assert_eq!(a.duration, Some(214.0));
        assert_eq!(a.genre.as_deref(), Some("Electronic"));
        assert_eq!(a.release_date.as_deref(), Some("2021-03-12"));
        assert_eq!(a.source_url.as_deref(), Some("https://www.jamendo.com/track/1532771"));
        assert_eq!(a.availability, "playable");
        assert_eq!(a.licence.label, "CC BY-NC-SA 3.0");
        assert_eq!(a.licence.download_allowed, Some(false));
        assert!(a.licence.modification_allowed());
        assert!(a.attribution.unwrap().contains("Kairo Lights"));
        // Empty fields stay empty: nothing invented.
        let b = map_track(&r[1]).unwrap();
        assert!(b.artist.is_none() && b.album.is_none() && b.artwork.is_none() && b.duration.is_none() && b.genre.is_none());
        assert_eq!(b.availability, "unavailable");
        assert!(!b.licence.modification_allowed(), "ND tracks must play unmodified");
    }

    #[test]
    fn sort_orders_match_each_endpoint() {
        assert_eq!(order_param("tracks", "popular"), Some("popularity_total"));
        assert_eq!(order_param("albums", "newest"), Some("releasedate_desc"));
        assert_eq!(order_param("artists", "newest"), Some("joindate_desc"));
        assert_eq!(order_param("tracks", "relevance"), None);
    }

    #[test]
    fn api_errors_surface_their_message() {
        let v: Value = serde_json::from_str(r#"{"headers":{"status":"failed","code":5,"error_message":"Your credential is suspended or does not exist"},"results":[]}"#).unwrap();
        let e = results(&v).unwrap_err().to_string();
        assert!(e.contains("credential"), "{e}");
    }
}
