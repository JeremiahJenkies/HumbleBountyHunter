//! Permitted downloads and conversions, one at a time in the background, into an organised music
//! folder. Sources: the Internet Archive (only items published under a Creative Commons or public
//! domain licence), Jamendo tracks whose artist allows downloads, and direct links to audio files
//! the listener has the rights to. Streaming sites are refused: nothing is ripped from them.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::AsyncWriteExt;

use crate::convert::{convert, Format, Meta};
use crate::error::{AppError, AppResult};
use crate::AppState;

const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: u64,
    pub title: String,
    /// "waiting" | "downloading" | "converting" | "done" | "error" | "cancelled"
    pub status: &'static str,
    pub progress: f32,
    pub message: Option<String>,
}

pub enum Work {
    Convert { path: PathBuf },
    Url { url: String, ext: String },
    Link { url: String },
    Jamendo { id: String },
}

struct Task {
    id: u64,
    work: Work,
    meta: Meta,
    format: Format,
}

#[derive(Default)]
pub struct Jobs {
    list: Mutex<Vec<Job>>,
    tx: OnceLock<tokio::sync::mpsc::UnboundedSender<Task>>,
    next: AtomicU64,
}

impl Jobs {
    pub fn list(&self) -> Vec<Job> {
        self.list.lock().clone()
    }

    fn set(&self, app: &AppHandle, id: u64, f: impl FnOnce(&mut Job)) {
        let job = {
            let mut l = self.list.lock();
            let Some(j) = l.iter_mut().find(|j| j.id == id) else { return };
            f(j);
            j.clone()
        };
        let _ = app.emit("job", job);
    }

    fn cancelled(&self, id: u64) -> bool {
        self.list.lock().iter().any(|j| j.id == id && j.status == "cancelled")
    }

    /// Cancel one job, or every unfinished one.
    pub fn cancel(&self, app: &AppHandle, id: Option<u64>) {
        let ids: Vec<u64> = self.list.lock().iter().filter(|j| id.is_none_or(|i| i == j.id) && matches!(j.status, "waiting" | "downloading" | "converting")).map(|j| j.id).collect();
        for i in ids {
            self.set(app, i, |j| j.status = "cancelled");
        }
    }

    pub fn clear_finished(&self) {
        self.list.lock().retain(|j| matches!(j.status, "waiting" | "downloading" | "converting"));
    }

    pub fn add(&self, app: &AppHandle, title: String, work: Work, meta: Meta, format: Format) -> u64 {
        let id = self.next.fetch_add(1, Relaxed) + 1;
        let job = Job { id, title, status: "waiting", progress: 0.0, message: None };
        {
            let mut l = self.list.lock();
            l.push(job.clone());
            // Keep the history short.
            while l.len() > 200 {
                match l.iter().position(|j| matches!(j.status, "done" | "error" | "cancelled")) {
                    Some(i) => l.remove(i),
                    None => break,
                };
            }
        }
        let _ = app.emit("job", job);
        let tx = self.tx.get_or_init(|| {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Task>();
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                while let Some(t) = rx.recv().await {
                    run(&app, t).await;
                }
            });
            tx
        });
        let _ = tx.send(Task { id, work, meta, format });
        id
    }
}

/// Where downloads and conversions go: the listener's choice, or Music\HumbleBountyHunter.
pub fn music_folder(s: &AppState) -> PathBuf {
    let set = crate::db::setting_get(&s.db.lock(), "musicFolder").ok().flatten().and_then(|v| v.as_str().map(String::from));
    set.filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::audio_dir().unwrap_or_else(|| s.data_dir.clone()).join("HumbleBountyHunter"))
}

async fn run(app: &AppHandle, t: Task) {
    let s = app.state::<AppState>();
    if s.jobs.cancelled(t.id) {
        return;
    }
    let r = work(app, &s, t.id, t.work, t.meta, t.format).await;
    if s.jobs.cancelled(t.id) {
        return;
    }
    s.jobs.set(app, t.id, |j| match &r {
        Ok(p) => {
            j.status = "done";
            j.progress = 1.0;
            j.message = Some(p.to_string_lossy().into_owned());
        }
        Err(e) => {
            j.status = "error";
            j.message = Some(e.to_string());
        }
    });
    if let Ok(p) = r {
        let _ = crate::commands::add_to_library(app, &music_folder(&s), p);
    }
}

async fn work(app: &AppHandle, s: &AppState, id: u64, work: Work, mut meta: Meta, format: Format) -> AppResult<PathBuf> {
    let root = music_folder(s);
    std::fs::create_dir_all(&root)?;
    let tmp_dir = s.data_dir.join("downloads");
    let (src, temporary) = match work {
        Work::Convert { path } => (path, false),
        Work::Url { url, ext } => (fetch(app, s, id, &url, &tmp_dir, Some(ext)).await?, true),
        Work::Link { url } => (fetch(app, s, id, &url, &tmp_dir, None).await?, true),
        Work::Jamendo { id: ext } => {
            let (url, m) = s.jamendo.download_info(&ext).await?;
            meta = m;
            (fetch(app, s, id, &url, &tmp_dir, Some("mp3".into())).await?, true)
        }
    };
    s.jobs.set(app, id, |j| {
        if j.status != "cancelled" {
            j.status = "converting";
            j.progress = 0.0;
        }
    });
    let app2 = app.clone();
    let out = tokio::task::spawn_blocking(move || {
        let s = app2.state::<AppState>();
        let r = convert(&src, &root, format, meta, &mut |p| {
            if s.jobs.cancelled(id) {
                return false;
            }
            s.jobs.set(&app2, id, |j| j.progress = p);
            true
        });
        if temporary {
            let _ = std::fs::remove_file(&src);
        }
        r
    })
    .await
    .map_err(|e| AppError::msg(e.to_string()))??;
    Ok(out)
}

/// Sites whose music may not be downloaded (or has its own place in the app).
fn refused_host(host: &str) -> bool {
    const SITES: [&str; 17] = [
        "youtube.com", "youtu.be", "googlevideo.com", "spotify.com", "scdn.co", "tiktok.com", "tiktokcdn.com", "soundcloud.com", "sndcdn.com", "deezer.com", "dzcdn.net", "music.apple.com", "tidal.com",
        "music.amazon.com", "instagram.com", "facebook.com", "twitch.tv",
    ];
    SITES.iter().any(|s| host == *s || host.ends_with(&format!(".{s}")))
}

/// Check a pasted link before it is queued.
pub fn check_link(url: &str) -> AppResult<url::Url> {
    let u = url::Url::parse(url.trim()).map_err(|_| AppError::msg("That isn't a web link."))?;
    let host = u.host_str().unwrap_or("").to_ascii_lowercase();
    if !matches!(u.scheme(), "https" | "http") || host.is_empty() {
        return Err(AppError::msg("Use a link that starts with https://"));
    }
    if refused_host(&host) {
        return Err(AppError::msg("That site doesn't allow downloading its music. Use a direct link to an audio file you have the rights to, or the free music search."));
    }
    Ok(u)
}

/// File type from the link, or from what the server says it is. `None` = not audio.
fn audio_ext(url: &url::Url, content_type: Option<&str>) -> Option<String> {
    let ct = content_type.unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    if ct.starts_with("text/") || ct.contains("json") || ct.contains("xml") {
        return None;
    }
    let from_url = Path::new(url.path()).extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
    if let Some(e) = from_url.filter(|e| sonora_engine::is_supported(Path::new(&format!("x.{e}")))) {
        return Some(e);
    }
    let e = match ct.as_str() {
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav",
        "audio/ogg" | "application/ogg" => "ogg",
        "audio/opus" => "opus",
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => "m4a",
        "audio/aac" => "aac",
        "audio/aiff" | "audio/x-aiff" => "aiff",
        _ => return None,
    };
    Some(e.into())
}

fn http() -> &'static reqwest::Client {
    static H: OnceLock<reqwest::Client> = OnceLock::new();
    H.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("HumbleBountyHunter/", env!("CARGO_PKG_VERSION"), " (+https://github.com/JeremiahJenkies/HumbleBountyHunter)"))
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::custom(|a| {
                if a.previous().len() > 8 || refused_host(a.url().host_str().unwrap_or("")) { a.stop() } else { a.follow() }
            }))
            .build()
            .expect("http client")
    })
}

async fn fetch(app: &AppHandle, s: &AppState, id: u64, url: &str, dir: &Path, ext: Option<String>) -> AppResult<PathBuf> {
    s.jobs.set(app, id, |j| {
        if j.status != "cancelled" {
            j.status = "downloading";
        }
    });
    let u = check_link(url)?;
    let mut r = http().get(u.clone()).send().await.map_err(|e| AppError::msg(format!("Download failed: {e}")))?;
    if !r.status().is_success() {
        return Err(AppError::msg(format!("Download failed: the server answered {}", r.status())));
    }
    let ct = r.headers().get("content-type").and_then(|h| h.to_str().ok()).map(String::from);
    let ext = ext.or_else(|| audio_ext(r.url(), ct.as_deref())).ok_or_else(|| AppError::msg("That link is a web page or another kind of file, not an audio file."))?;
    let total = r.content_length();
    if total.is_some_and(|t| t > MAX_BYTES) {
        return Err(AppError::msg("That file is over 2 GB."));
    }
    // Each download gets its own folder, so the file can keep its name (used when it has no title).
    let dir = dir.join(id.to_string());
    std::fs::create_dir_all(&dir)?;
    let stem = Path::new(u.path()).file_stem().and_then(|x| x.to_str()).unwrap_or("download");
    let stem = url::form_urlencoded::parse(format!("x={}", stem.replace('+', "%2B")).as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_default();
    let path = dir.join(format!("{}.{ext}", crate::convert::safe_name(&stem, "download")));
    let mut f = tokio::fs::File::create(&path).await?;
    let (mut got, mut told) = (0u64, Instant::now());
    let r: AppResult<()> = async {
        while let Some(c) = r.chunk().await.map_err(|e| AppError::msg(format!("Download interrupted: {e}")))? {
            f.write_all(&c).await?;
            got += c.len() as u64;
            if got > MAX_BYTES {
                return Err(AppError::msg("That file is over 2 GB."));
            }
            if told.elapsed() > Duration::from_millis(300) {
                told = Instant::now();
                if s.jobs.cancelled(id) {
                    return Err(AppError::msg("Cancelled"));
                }
                s.jobs.set(app, id, |j| j.progress = total.map_or(0.0, |t| got as f32 / t as f32));
            }
        }
        f.flush().await?;
        Ok(())
    }
    .await;
    drop(f);
    if let Err(e) = r {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok(path)
}

/// Downloads that were cut off by closing the app.
pub fn clean_up(data_dir: &Path) {
    let _ = std::fs::remove_dir_all(data_dir.join("downloads"));
}

// ------------------------------------------------------------- Internet Archive

fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        Value::Array(a) => a.iter().find_map(text),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Free to download and keep: Creative Commons licences and public-domain marks.
fn open_licence(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| {
        let h = u.host_str().unwrap_or("");
        (h == "creativecommons.org" || h.ends_with(".creativecommons.org")) && ["/licenses/", "/publicdomain/"].iter().any(|p| u.path().starts_with(p))
    })
}

/// Words only: no one types Lucene operators into a music search.
fn archive_query(q: &str, genre: Option<&str>) -> String {
    let words: Vec<String> = q.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !matches!(*w, "AND" | "OR" | "NOT" | "TO")).take(12).map(String::from).collect();
    let base = "mediatype:audio AND licenseurl:*creativecommons.org* AND NOT collection:(podcasts OR librivoxaudio)";
    // Genres are searched as subjects, e.g. "lo-fi" also as "lofi".
    let subject = genre.map(|g| g.chars().filter(|c| c.is_alphanumeric() || " -&".contains(*c)).take(40).collect::<String>()).filter(|g| !g.trim().is_empty()).map(|g| {
        let joined: String = g.chars().filter(|c| c.is_alphanumeric()).collect();
        format!("subject:(\"{}\" OR {joined}) AND ", g.trim())
    });
    let base = format!("{}{base}", subject.as_deref().unwrap_or(""));
    if words.is_empty() && subject.is_some() {
        base
    } else if words.is_empty() {
        format!("collection:netlabels AND {base}")
    } else {
        format!("({}) AND {base}", words.join(" AND "))
    }
}

/// Titles that are sexual in nature (left out unless the listener asks for them).
fn adult(s: &str) -> bool {
    const WORDS: [&str; 16] = ["porn", "porno", "pornographic", "xxx", "sex", "sexual", "erotic", "erotica", "hentai", "nsfw", "orgasm", "nude", "naked", "blowjob", "anal", "hardsex"];
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| WORDS.contains(&w))
}

pub async fn archive_search(q: &str, page: u32, genre: Option<&str>, explicit: bool) -> AppResult<Value> {
    let page = page.clamp(1, 100).to_string();
    let query = archive_query(q, genre);
    let params = [("q", query.as_str()), ("fl[]", "identifier,title,creator,licenseurl,year,downloads"), ("sort[]", "downloads desc"), ("rows", "24"), ("page", &page), ("output", "json")];
    let r = http().get("https://archive.org/advancedsearch.php").query(&params).send().await.map_err(|e| AppError::msg(format!("The Internet Archive can't be reached: {e}")))?;
    let v: Value = r.json().await.map_err(|_| AppError::msg("The Internet Archive didn't send a usable answer. Try again in a moment."))?;
    Ok(map_search(&v, explicit))
}

fn map_search(v: &Value, explicit: bool) -> Value {
    let items: Vec<Value> = v["response"]["docs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let id = text(&d["identifier"])?;
            let lic = text(&d["licenseurl"]).filter(|l| open_licence(l))?;
            let title = text(&d["title"]).map(|t| crate::names::unscramble(&t)).unwrap_or_else(|| id.clone());
            let artist = text(&d["creator"]).map(|t| crate::names::unscramble(&t));
            if !explicit && (adult(&title) || artist.as_deref().is_some_and(adult)) {
                return None;
            }
            Some(json!({
                "id": id, "title": title, "artist": artist, "year": text(&d["year"]),
                "licence": crate::providers::licence_from_cc_url(Some(&lic)).label, "licenceUrl": lic,
                "image": format!("https://archive.org/services/img/{id}"), "page": format!("https://archive.org/details/{id}"),
            }))
        })
        .collect();
    json!({ "total": v["response"]["numFound"].as_u64().unwrap_or(0), "items": items })
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveTrack {
    pub url: String,
    pub ext: String,
    pub bytes: u64,
    pub duration: Option<f64>,
    pub meta: Meta2,
}

/// `Meta` that can also be sent to the interface.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Meta2 {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track_no: Option<u32>,
    pub year: Option<u32>,
    pub comment: Option<String>,
}

impl From<Meta2> for Meta {
    fn from(m: Meta2) -> Self {
        Meta { title: m.title, album_artist: m.album.as_ref().and(m.artist.clone()), artist: m.artist, album: m.album, track_no: m.track_no, year: m.year, comment: m.comment }
    }
}

fn seconds(v: &Value) -> Option<f64> {
    let t = text(v)?;
    t.split(':').try_fold(0.0, |a, p| p.trim().parse::<f64>().ok().map(|x| a * 60.0 + x)).filter(|d| *d > 0.0)
}

pub async fn archive_item(id: &str) -> AppResult<Vec<ArchiveTrack>> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
        return Err(AppError::msg("Unknown item"));
    }
    let r = http().get(format!("https://archive.org/metadata/{id}")).send().await.map_err(|e| AppError::msg(format!("The Internet Archive can't be reached: {e}")))?;
    let v: Value = r.json().await.map_err(|_| AppError::msg("The Internet Archive didn't send a usable answer."))?;
    map_item(id, &v)
}

/// One entry per song: the best file there is (FLAC, then MP3 and the rest).
fn map_item(id: &str, v: &Value) -> AppResult<Vec<ArchiveTrack>> {
    let m = &v["metadata"];
    let lic = text(&m["licenseurl"]).filter(|l| open_licence(l)).ok_or_else(|| AppError::msg("This item has no open licence, so it can't be downloaded here."))?;
    let label = crate::providers::licence_from_cc_url(Some(&lic)).label;
    let album = text(&m["title"]);
    let creator = text(&m["creator"]);
    let year = text(&m["year"]).or_else(|| text(&m["date"])).and_then(|y| y.chars().take(4).collect::<String>().parse().ok());
    let rank = |e: &str| match e {
        "flac" => 0,
        "wav" | "aiff" | "aif" => 1,
        "mp3" => 2,
        "ogg" | "opus" | "m4a" => 3,
        _ => 9,
    };
    let mut best: std::collections::BTreeMap<String, (i32, bool, ArchiveTrack)> = Default::default();
    for f in v["files"].as_array().into_iter().flatten() {
        let Some(name) = text(&f["name"]) else { continue };
        let ext = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let private = f["private"].as_str() == Some("true") || f["private"].as_bool() == Some(true);
        if private || !sonora_engine::is_supported(Path::new(&name)) || name.contains("_sample") {
            continue;
        }
        let original = f["source"].as_str() == Some("original");
        // Derived files name the original they were made from.
        let key = if original { name.clone() } else { text(&f["original"]).unwrap_or_else(|| name.clone()) };
        let key = Path::new(&key).with_extension("").to_string_lossy().into_owned();
        let mut url = url::Url::parse(&format!("https://archive.org/download/{id}/")).expect("static url");
        url.path_segments_mut().expect("https").pop_if_empty().extend(name.split('/'));
        let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().replace('_', " "));
        let t = ArchiveTrack {
            url: url.to_string(),
            bytes: text(&f["size"]).and_then(|s| s.parse().ok()).unwrap_or(0),
            duration: seconds(&f["length"]),
            meta: Meta2 {
                title: text(&f["title"]).or(stem),
                artist: text(&f["artist"]).or_else(|| text(&f["creator"])).or_else(|| creator.clone()),
                album: text(&f["album"]).or_else(|| album.clone()),
                track_no: text(&f["track"]).and_then(|t| t.split('/').next().and_then(|n| n.trim().parse().ok())),
                year,
                comment: Some(format!("{label} ({lic}). From https://archive.org/details/{id}")),
            },
            ext: ext.clone(),
        };
        let r = (rank(&ext), !original);
        match best.get(&key) {
            Some((a, b, _)) if (*a, *b) <= r => {}
            _ => {
                best.insert(key, (r.0, r.1, t));
            }
        }
    }
    let mut out: Vec<ArchiveTrack> = best.into_values().map(|(_, _, t)| t).collect();
    out.sort_by_key(|t| t.meta.track_no.unwrap_or(u32::MAX));
    if out.is_empty() {
        return Err(AppError::msg("This item has no audio files that can be played here."));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_streaming_sites_and_web_pages() {
        for u in ["https://www.youtube.com/watch?v=x", "https://open.spotify.com/track/1", "https://vm.tiktok.com/x", "https://soundcloud.com/a/b", "file:///c:/x.mp3", "nonsense"] {
            assert!(check_link(u).is_err(), "{u}");
        }
        assert!(check_link("https://notyoutube.com.example.org/a.mp3").is_ok());
        let u = url::Url::parse("https://example.org/song").unwrap();
        assert_eq!(audio_ext(&u, Some("text/html; charset=utf-8")), None);
        assert_eq!(audio_ext(&u, Some("audio/mpeg")).as_deref(), Some("mp3"));
        assert_eq!(audio_ext(&u, None), None);
        let f = url::Url::parse("https://example.org/a/song.flac?dl=1").unwrap();
        assert_eq!(audio_ext(&f, Some("application/octet-stream")).as_deref(), Some("flac"));
        assert_eq!(audio_ext(&f, Some("text/html")), None, "an error page with a song's address");
    }

    #[test]
    fn archive_queries_hold_words_only() {
        let q = archive_query("dark ) OR mediatype:(movies AND \"x\"", None);
        assert!(q.starts_with("(dark AND mediatype AND movies AND x) AND mediatype:audio"), "{q}");
        assert!(archive_query("  ", None).starts_with("collection:netlabels"));
        assert!(archive_query("", Some("lo-fi")).starts_with("subject:(\"lo-fi\" OR lofi) AND mediatype:audio"));
        assert!(archive_query("rain", Some("x\") OR (")).starts_with("(rain) AND subject:(\"x OR\" OR xOR) AND"), "{}", archive_query("rain", Some("x\") OR (")));
    }

    #[test]
    fn archive_search_keeps_only_open_licences() {
        let v = json!({"response": {"numFound": 3, "docs": [
            {"identifier": "a", "title": "A", "creator": ["X", "Y"], "licenseurl": "http://creativecommons.org/licenses/by-nc/3.0/"},
            {"identifier": "b", "title": "B"},
            {"identifier": "c", "title": "C", "licenseurl": "https://evil.example/creativecommons.org/licenses/by/3.0/"}]}});
        let r = map_search(&v, false);
        assert_eq!(r["items"].as_array().unwrap().len(), 1);
        assert_eq!(r["items"][0]["artist"], "X");
        let v = json!({"response": {"docs": [
            {"identifier": "a", "title": "Porn Music For The Masses", "licenseurl": "http://creativecommons.org/licenses/by-nc/3.0/"},
            {"identifier": "b", "title": "Essex Sextet", "creator": "IrÃ²i", "licenseurl": "http://creativecommons.org/licenses/by-nc/3.0/"}]}});
        assert_eq!(map_search(&v, false)["items"][0]["artist"], "Iròi");
        assert_eq!(map_search(&v, false)["items"].as_array().unwrap().len(), 1);
        assert_eq!(map_search(&v, true)["items"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn archive_items_give_one_best_file_per_song() {
        let v = json!({"metadata": {"title": "Night Set", "creator": "Kairo", "date": "2009-05-01", "licenseurl": "http://creativecommons.org/licenses/by/3.0/"},
            "files": [
                {"name": "02 b.mp3", "source": "original", "track": "2/2", "title": "B", "length": "03:20", "size": "99"},
                {"name": "01 a.mp3", "source": "derivative", "original": "01 a.flac", "track": "1", "title": "A"},
                {"name": "01 a.flac", "source": "original", "track": "1", "title": "A", "length": "61.5"},
                {"name": "cover.jpg", "source": "original"},
                {"name": "x.flac", "source": "original", "private": "true"}]});
        let t = map_item("id1", &v).unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].ext.as_str(), t[0].duration), ("flac", Some(61.5)));
        assert_eq!(t[0].url, "https://archive.org/download/id1/01%20a.flac");
        assert_eq!((t[1].meta.title.as_deref(), t[1].duration, t[1].meta.year), (Some("B"), Some(200.0), Some(2009)));
        assert!(t[0].meta.comment.as_ref().unwrap().contains("CC BY 3.0"));
        let mut closed = v.clone();
        closed["metadata"]["licenseurl"] = json!("");
        assert!(map_item("id1", &closed).is_err());
    }
}
