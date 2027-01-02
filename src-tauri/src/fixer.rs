//! "Fix my library": finds songs with messy or missing details and proposes better ones. Names are
//! tidied on this computer; genres, albums and covers come from MusicBrainz and the Cover Art
//! Archive (both open databases with a public API), one polite request a second, and only when
//! the listener presses the button. Nothing is saved until they say so.

use std::sync::OnceLock;
use std::time::Duration;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::db::{self, TrackRow};
use crate::error::{AppError, AppResult};
use crate::names;

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub year: Option<i64>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub track: TrackRow,
    /// "name", "artist", "genre", "cover"
    pub problems: Vec<&'static str>,
    /// What can be tidied without looking anything up.
    pub tidy: Details,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Match {
    pub details: Details,
    /// 0–100: how sure it is that this is the same recording.
    pub confidence: u32,
    /// Front cover on the Cover Art Archive, when it has one.
    pub cover: Option<String>,
    /// The recording's MusicBrainz page.
    pub source_url: String,
    #[serde(skip)]
    artist_id: Option<String>,
    #[serde(skip)]
    release_group: Option<String>,
}

/// Every local song that could use a hand.
pub fn candidates(c: &Connection) -> AppResult<Vec<Candidate>> {
    let rows = db::query_tracks(c, &db::TrackQuery { source: Some("local".into()), sort: Some("plays".into()), desc: true, limit: Some(5000), ..Default::default() })?.rows;
    Ok(rows
        .into_iter()
        .filter_map(|t| {
            let (title, artist) = names::clean(&t.title, t.artist.as_deref());
            let mut problems = vec![];
            let mut tidy = Details::default();
            if title != t.title {
                problems.push("name");
                tidy.title = Some(title);
            }
            if t.artist.is_none() {
                problems.push("artist");
            }
            if artist != t.artist {
                tidy.artist = artist;
            }
            if t.genre.is_none() {
                problems.push("genre");
            }
            if t.artwork.is_none() {
                problems.push("cover");
            }
            (!problems.is_empty()).then_some(Candidate { track: t, problems, tidy })
        })
        .collect())
}

fn http() -> &'static reqwest::Client {
    static H: OnceLock<reqwest::Client> = OnceLock::new();
    H.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("HumbleBountyHunter/", env!("CARGO_PKG_VERSION"), " ( https://github.com/JeremiahJenkies/HumbleBountyHunter )"))
            .timeout(Duration::from_secs(20))
            .build()
            .expect("http client")
    })
}

/// Tries per request. When MusicBrainz is overloaded it turns away searches at random (about 7 in
/// 10 when measured), so a few tries aren't enough.
const TRIES: u32 = 8;

/// How long to wait after being turned away: what the server asks for, and a little longer each time.
fn busy_wait(retry_after: Option<&str>, attempt: u32) -> Duration {
    let asked = retry_after.and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(1).clamp(1, 10);
    Duration::from_secs(asked) + Duration::from_millis(500) * attempt
}

/// MusicBrainz asks for at most one request a second from each app.
async fn musicbrainz(path: &str, query: &[(&str, &str)]) -> AppResult<Value> {
    static LAST: tokio::sync::Mutex<Option<tokio::time::Instant>> = tokio::sync::Mutex::const_new(None);
    let mut last = LAST.lock().await;
    for attempt in 0..TRIES {
        if let Some(t) = *last {
            tokio::time::sleep_until(t + Duration::from_millis(1100)).await;
        }
        let r = http().get(format!("https://musicbrainz.org/ws/2/{path}")).query(query).query(&[("fmt", "json")]).send().await;
        *last = Some(tokio::time::Instant::now());
        let r = r.map_err(|e| AppError::msg(format!("MusicBrainz can't be reached: {e}")))?;
        if r.status().as_u16() == 503 {
            if attempt + 1 < TRIES {
                tokio::time::sleep(busy_wait(r.headers().get("retry-after").and_then(|v| v.to_str().ok()), attempt)).await;
            }
            continue;
        }
        if !r.status().is_success() {
            return Err(AppError::msg(format!("MusicBrainz answered {}", r.status())));
        }
        return r.json().await.map_err(|e| AppError::msg(format!("MusicBrainz sent something unreadable: {e}")));
    }
    Err(AppError::msg("MusicBrainz is busy. Try again in a minute."))
}

/// Text inside a quoted Lucene phrase.
fn phrase(s: &str) -> String {
    s.replace(['\\', '"'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Words that say a song is a changed version: the original's details then only half apply.
fn is_version(t: &str) -> bool {
    let t = t.to_lowercase();
    ["slowed", "sped up", "speed up", "spedup", "reverb", "nightcore", "remix", "8d", "instrumental", "acapella", "cover", "live", "edit", "mashup"].iter().any(|w| t.contains(w))
}

/// The best recording in a search answer, if it really is the same song.
fn best_match(v: &Value, title: &str, artist: Option<&str>, secs: f64) -> Option<Match> {
    let want = names::identity(title, artist);
    let mut best: Option<(i64, Match)> = None;
    for r in v["recordings"].as_array()? {
        let Some(t) = r["title"].as_str() else { continue };
        let credit: String = r["artist-credit"].as_array().into_iter().flatten().map(|a| format!("{}{}", a["name"].as_str().unwrap_or(""), a["joinphrase"].as_str().unwrap_or(""))).collect();
        let got = names::identity(t, Some(&credit));
        let title_ok = got.0 == want.0;
        let artist_ok = !want.1.is_empty() && (got.1 == want.1 || names::key(&credit).contains(&want.1) || want.1.contains(&got.1) && !got.1.is_empty());
        if !title_ok || is_version(t) != is_version(title) || (artist.is_some() && !artist_ok) {
            continue;
        }
        let gap = r["length"].as_f64().filter(|_| secs > 1.0).map(|ms| (ms / 1000.0 - secs).abs());
        let mut score = r["score"].as_i64().unwrap_or(0).min(100) * 4 / 10;
        score += if artist_ok { 35 } else { 0 };
        score += match gap {
            Some(g) if g <= 2.5 => 25,
            Some(g) if g <= 8.0 => 12,
            Some(_) => -25,
            None => 5,
        };
        // Official albums and singles before compilations.
        let releases: Vec<&Value> = r["releases"].as_array().into_iter().flatten().collect();
        let rank = |x: &&&Value| {
            let g = &x["release-group"];
            let mixed = g["secondary-types"].as_array().is_some_and(|s| !s.is_empty());
            let kind = match g["primary-type"].as_str() {
                Some("Album") => 0,
                Some("EP") => 1,
                Some("Single") => 2,
                _ => 3,
            };
            (x["status"].as_str() != Some("Official"), mixed, kind, x["date"].as_str().filter(|d| !d.is_empty()).unwrap_or("9999").to_string())
        };
        let rel = releases.iter().min_by_key(rank);
        let m = Match {
            details: Details {
                title: Some(t.to_string()),
                artist: Some(credit).filter(|c| !c.is_empty()),
                album: rel.and_then(|x| x["title"].as_str()).map(String::from),
                genre: genre_of(&r["tags"]),
                year: rel.and_then(|x| x["date"].as_str()).and_then(|d| d.get(..4)).and_then(|y| y.parse().ok()),
            },
            confidence: score.clamp(0, 100) as u32,
            cover: None,
            source_url: format!("https://musicbrainz.org/recording/{}", r["id"].as_str().unwrap_or("")),
            artist_id: r["artist-credit"][0]["artist"]["id"].as_str().map(String::from),
            release_group: rel.and_then(|x| x["release-group"]["id"].as_str()).map(String::from),
        };
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, m));
        }
    }
    best.map(|b| b.1)
}

/// The most agreed-on genre in a list of MusicBrainz tags or genres.
fn genre_of(tags: &Value) -> Option<String> {
    const NOT: [&str; 20] = ["seen live", "favorites", "favourite", "american", "british", "english", "usa", "uk", "male vocalist", "female vocalist", "male vocalists", "female vocalists", "japanese", "canadian", "german", "french", "korean", "irish", "love", "awesome"];
    let mut v: Vec<(i64, &str)> = tags.as_array()?.iter().filter_map(|t| Some((t["count"].as_i64().unwrap_or(0), t["name"].as_str()?))).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter()
        .filter(|(n, t)| *n >= 0 && t.len() > 1 && t.len() < 28 && !NOT.contains(&t.to_lowercase().as_str()) && !t.chars().any(|c| c.is_ascii_digit() && !t.contains("2-step")))
        .find_map(|(_, t)| names::real_genre(Some(t.to_string())))
        .map(|t| nice_genre(&t))
}

/// "hip hop" → "Hip Hop", "r&b" → "R&B".
fn nice_genre(t: &str) -> String {
    match t.to_lowercase().as_str() {
        "r&b" | "rnb" => return "R&B".into(),
        "edm" => return "EDM".into(),
        "idm" => return "IDM".into(),
        "lo-fi" | "lofi" => return "Lo-fi".into(),
        _ => {}
    }
    t.split(' ').map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }).collect::<Vec<_>>().join(" ")
}

/// Look one song up. `None` when nothing matches well enough to show.
pub async fn look_up(t: &TrackRow) -> AppResult<Option<Match>> {
    let (title, artist) = names::clean(&t.title, t.artist.as_deref());
    let first = artist.as_deref().map(|a| a.split([',', '&', ';', '/']).next().unwrap_or(a).trim().to_string()).filter(|a| !a.is_empty());
    let plain = title.split(" (feat").next().unwrap_or(&title).to_string();
    let mut q = format!("recording:\"{}\"", phrase(&plain));
    if let Some(a) = &first {
        q += &format!(" AND artist:\"{}\"", phrase(a));
    }
    let v = musicbrainz("recording", &[("query", &q), ("limit", "15")]).await?;
    let Some(mut m) = best_match(&v, &title, artist.as_deref(), t.duration).filter(|m| m.confidence >= 45) else { return Ok(None) };
    if m.details.genre.is_none() {
        if let Some(id) = &m.artist_id {
            let a = musicbrainz(&format!("artist/{id}"), &[("inc", "genres+tags")]).await?;
            m.details.genre = genre_of(&a["genres"]).or_else(|| genre_of(&a["tags"]));
        }
    }
    if t.artwork.is_none() {
        if let Some(g) = &m.release_group {
            let url = format!("https://coverartarchive.org/release-group/{g}/front-500");
            // It answers with a redirect to the picture, or 404.
            if http().head(&url).send().await.is_ok_and(|r| r.status().is_success()) {
                m.cover = Some(url);
            }
        }
    }
    Ok(Some(m))
}

/// Download a cover into the artwork cache. Only the Cover Art Archive is ever asked.
pub async fn fetch_cover(url: &str, art_dir: &std::path::Path) -> AppResult<String> {
    if !url.starts_with("https://coverartarchive.org/release-group/") {
        return Err(AppError::msg("Unknown cover source"));
    }
    let r = http().get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| AppError::msg(format!("Cover not downloaded: {e}")))?;
    let b = r.bytes().await.map_err(|e| AppError::msg(format!("Cover not downloaded: {e}")))?;
    if b.len() > 8_000_000 {
        return Err(AppError::msg("That cover is too large"));
    }
    crate::library::cache_artwork(art_dir, &b, None).ok_or_else(|| AppError::msg("Cover couldn't be saved"))
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Fix {
    pub id: i64,
    #[serde(flatten)]
    pub edit: db::TrackEdit,
    pub cover: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn answer() -> Value {
        json!({"recordings": [
            {"id": "live", "score": 100, "title": "Hex (live)", "length": 122000, "artist-credit": [{"name": "80purppp", "artist": {"id": "x"}}]},
            {"id": "other", "score": 100, "title": "Hex", "length": 122000, "artist-credit": [{"name": "Somebody Else", "artist": {"id": "y"}}]},
            {"id": "right", "score": 96, "title": "Hex", "length": 121500, "artist-credit": [{"name": "80purppp", "artist": {"id": "x"}}],
             "tags": [{"count": 1, "name": "american"}, {"count": 3, "name": "pluggnb"}],
             "releases": [
                {"title": "Big Mix 2021", "status": "Official", "date": "2021", "release-group": {"id": "g2", "primary-type": "Album", "secondary-types": ["Compilation"]}},
                {"title": "Hex", "status": "Official", "date": "2020-04-01", "release-group": {"id": "g1", "primary-type": "Single"}}]}]})
    }

    #[test]
    fn matches_the_right_recording_only() {
        let m = best_match(&answer(), "Hex", Some("80purppp"), 122.0).unwrap();
        assert!(m.source_url.ends_with("/right"));
        assert!(m.confidence >= 90, "{}", m.confidence);
        assert_eq!((m.details.album.as_deref(), m.details.year, m.details.genre.as_deref()), (Some("Hex"), Some(2020), Some("Pluggnb")));
        assert_eq!(m.release_group.as_deref(), Some("g1"), "the single, not the compilation");
        // A slowed edit isn't the original, and a different length lowers the confidence.
        assert!(best_match(&answer(), "Hex (slowed)", Some("80purppp"), 150.0).is_none());
        assert!(best_match(&answer(), "Hex", Some("80purppp"), 200.0).unwrap().confidence < 60);
        assert!(best_match(&answer(), "Hex", Some("Nobody"), 122.0).is_none());
    }

    #[test]
    fn waits_as_long_as_the_server_asks() {
        assert_eq!(busy_wait(Some("3"), 0), Duration::from_secs(3));
        assert_eq!(busy_wait(None, 2), Duration::from_secs(2));
        assert_eq!(busy_wait(Some("86400"), 0), Duration::from_secs(10));
        assert_eq!(busy_wait(Some("0"), 0), Duration::from_secs(1));
    }

    #[test]
    fn lists_only_songs_with_problems() {
        let c = db::open_memory().unwrap();
        c.execute("INSERT INTO artists(id, name) VALUES (1, 'Kai')", []).unwrap();
        c.execute("INSERT INTO tracks(id, source, title, artist_id, genre, artwork, added_at) VALUES (1, 'local', 'Rain', 1, 'Pop', 'x.jpg', 0)", []).unwrap();
        c.execute("INSERT INTO tracks(id, source, title, added_at) VALUES (2, 'local', 'Mira - Sun_up_KLICKAUD', 0)", []).unwrap();
        let v = candidates(&c).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].problems, ["name", "artist", "genre", "cover"]);
        assert_eq!((v[0].tidy.title.as_deref(), v[0].tidy.artist.as_deref()), (Some("Sun up"), Some("Mira")));
    }

    /// Asks the real services. Run by hand or in CI: cargo test --lib live_ -- --ignored
    #[test]
    #[ignore = "needs the internet"]
    fn live_lookup_finds_genre_and_cover() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let t = TrackRow { title: "High_Hopes_KLICKAUD".into(), artist: Some("Panic! At The Disco".into()), duration: 190.9, ..Default::default() };
            let m = look_up(&t).await.unwrap().expect("a match");
            println!("{m:?}");
            assert!(m.confidence >= 75);
            assert!(m.details.genre.is_some());
            let dir = std::env::temp_dir().join("hbh-cover");
            let p = fetch_cover(m.cover.as_deref().expect("a cover"), &dir).await.unwrap();
            assert!(std::fs::metadata(p).unwrap().len() > 2000);
        });
    }
}
