//! Songs worth playing next, from your own library. Compares how songs sound (tempo, key, energy,
//! brightness: see `engine/src/features.rs`) with what you play, replay, favourite and skip.
//! Every pick can say why it is there. Nothing leaves the computer.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;
use serde::Serialize;

use crate::db::{self, TrackRow};
use crate::error::AppResult;
use crate::names::identity;

const DAY: i64 = 86_400;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Pick {
    pub track: TrackRow,
    pub reason: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SpeedPicks {
    pub speed: f64,
    pub picks: Vec<Pick>,
}

#[derive(Clone, Copy, Default)]
struct Sound {
    bpm: Option<f64>,
    key: Option<i64>,
    energy: Option<f64>,
    brightness: Option<f64>,
}

struct Song {
    id: i64,
    title: String,
    artist: Option<String>,
    genre: Option<String>,
    name: (String, String),
    plays: i64,
    skips: i64,
    last: i64,
    fav: bool,
    sound: Sound,
}

/// Tempo match, 0–1. Half and double time feel the same.
fn tempo_match(a: f64, b: f64) -> f64 {
    let d = (a / b).log2();
    let d = (d - d.round()).abs();
    (1.0 - d / 0.16).clamp(0.0, 1.0)
}

/// Keys that mix well (same, relative, a fifth apart), 0–1.
fn key_match(a: i64, b: i64) -> f64 {
    // Position on the circle of fifths; minor keys sit with their relative major.
    let pos = |k: i64| if k < 12 { k * 7 % 12 } else { (k - 12 + 3) * 7 % 12 };
    let d = (pos(a) - pos(b)).rem_euclid(12);
    match d.min(12 - d) {
        0 => 1.0,
        1 => 0.8,
        2 => 0.4,
        _ => 0.0,
    }
}

fn similarity(a: &Song, b: &Song) -> f64 {
    let (mut s, mut w) = (0.0, 0.0);
    let mut add = |weight: f64, v: Option<f64>| {
        if let Some(v) = v {
            s += weight * v;
            w += weight;
        }
    };
    add(0.30, a.sound.bpm.zip(b.sound.bpm).map(|(x, y)| tempo_match(x, y)));
    add(0.28, a.sound.energy.zip(b.sound.energy).map(|(x, y)| (1.0 - (x - y).abs() / 0.35).max(0.0)));
    add(0.12, a.sound.key.zip(b.sound.key).map(|(x, y)| key_match(x, y)));
    add(0.12, a.sound.brightness.zip(b.sound.brightness).map(|(x, y)| (1.0 - (x - y).abs() / 0.4).max(0.0)));
    let sound = if w > 0.0 { s / w } else { 0.35 };
    let same_artist = !a.name.1.is_empty() && a.name.1 == b.name.1;
    let same_genre = a.genre.as_ref().zip(b.genre.as_ref()).is_some_and(|(x, y)| x.eq_ignore_ascii_case(y));
    0.62 * sound + if same_artist { 0.22 } else { 0.0 } + if same_genre { 0.16 } else { 0.0 }
}

fn load(c: &Connection) -> AppResult<Vec<Song>> {
    let mut st = c.prepare_cached(
        "SELECT t.id, t.title, ar.name, t.genre, t.play_count, t.skips, COALESCE(t.last_played, 0), f.track_id IS NOT NULL,
                x.bpm, x.key, x.energy, x.brightness
         FROM tracks t LEFT JOIN artists ar ON ar.id = t.artist_id LEFT JOIN favourites f ON f.track_id = t.id
         LEFT JOIN track_features x ON x.track_id = t.id WHERE t.source = 'local'",
    )?;
    let rows = st
        .query_map([], |r| {
            let (title, artist): (String, Option<String>) = (r.get(1)?, r.get(2)?);
            Ok(Song {
                id: r.get(0)?,
                name: identity(&title, artist.as_deref()),
                title,
                artist,
                genre: r.get(3)?,
                plays: r.get(4)?,
                skips: r.get(5)?,
                last: r.get(6)?,
                fav: r.get(7)?,
                sound: Sound { bpm: r.get(8)?, key: r.get(9)?, energy: r.get(10)?, brightness: r.get(11)? },
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// A number from 0 to 1 that changes every day, so the shelf isn't the same all week.
fn daily(id: i64, now: i64) -> f64 {
    let mut x = (id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (now / DAY) as u64;
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 29;
    (x % 10_000) as f64 / 10_000.0
}

fn reason(song: &Song, seed: &Song) -> String {
    let near = |a: Option<f64>, b: Option<f64>, f: &dyn Fn(f64, f64) -> bool| a.zip(b).is_some_and(|(a, b)| f(a, b));
    if !song.name.1.is_empty() && song.name.1 == seed.name.1 {
        return format!("More from {}", seed.artist.as_deref().unwrap_or("this artist"));
    }
    let tempo = near(song.sound.bpm, seed.sound.bpm, &|a, b| tempo_match(a, b) > 0.6);
    let energy = near(song.sound.energy, seed.sound.energy, &|a, b| (a - b).abs() < 0.12);
    let what = match (tempo, energy) {
        (true, true) => "Same tempo and energy as",
        (true, false) => "Same tempo as",
        (false, true) => "Same energy as",
        _ if song.genre.is_some() && song.genre == seed.genre => return format!("{}, like “{}”", song.genre.as_deref().unwrap_or(""), seed.title),
        _ => "Goes with",
    };
    format!("{what} “{}”", seed.title)
}

/// Score every candidate against the seeds and keep the best, mixing artists.
fn rank(songs: &[Song], seeds: &[(usize, f64)], skip: &HashSet<(String, String)>, now: i64, limit: usize, rest: bool) -> Vec<(usize, String)> {
    let top = seeds.iter().map(|s| s.1).fold(f64::MIN_POSITIVE, f64::max);
    let mut scored: Vec<(f64, usize, String)> = songs
        .iter()
        .enumerate()
        .filter(|(_, s)| !skip.contains(&s.name))
        .map(|(i, s)| {
            // The best match counts most, the others a little.
            let mut best = (0.0, 0usize);
            let mut sum = 0.0;
            for (k, w) in seeds {
                let v = similarity(s, &songs[*k]) * (0.7 + 0.3 * w / top);
                sum += v;
                if v > best.0 {
                    best = (v, *k);
                }
            }
            let mut score = if seeds.is_empty() { 0.4 } else { 0.75 * best.0 + 0.25 * sum / seeds.len() as f64 };
            score += if s.fav { 0.08 } else { 0.0 } + 0.02 * (s.plays.min(30) as f64 + 1.0).ln();
            // Skipped more than played: leave it alone.
            score -= 0.35 * s.skips as f64 / (s.plays + s.skips + 1) as f64;
            if rest {
                let days = (now - s.last) / DAY;
                score -= if s.last == 0 { 0.0 } else if days < 2 { 0.5 } else if days < 7 { 0.18 } else { 0.0 };
            }
            score += 0.07 * daily(s.id, now);
            let why = if seeds.is_empty() { if s.fav { "One of your favourites".into() } else { "From your library".into() } } else { reason(s, &songs[best.1]) };
            (score, i, why)
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (mut seen, mut per_artist) = (HashSet::new(), HashMap::<&str, usize>::new());
    let mut out = vec![];
    for (_, i, why) in scored {
        let s = &songs[i];
        let n = per_artist.entry(s.name.1.as_str()).or_default();
        if (*n >= 2 && !s.name.1.is_empty()) || !seen.insert(&s.name) {
            continue;
        }
        *n += 1;
        out.push((i, why));
        if out.len() >= limit {
            break;
        }
    }
    out
}

fn picks(c: &Connection, songs: &[Song], ranked: Vec<(usize, String)>) -> AppResult<Vec<Pick>> {
    let mut out = vec![];
    for (i, reason) in ranked {
        if let Some(track) = db::get_track(c, songs[i].id)? {
            out.push(Pick { track, reason });
        }
    }
    Ok(out)
}

/// What the listener is into at the moment: songs by recent listening time and favourites.
fn taste(c: &Connection, songs: &[Song], now: i64) -> AppResult<Vec<(usize, f64)>> {
    let at: HashMap<i64, usize> = songs.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
    let mut w: HashMap<usize, f64> = HashMap::new();
    let mut st = c.prepare_cached("SELECT track_id, played_at, seconds FROM playback_history WHERE played_at > ?")?;
    for r in st.query_map([now - 120 * DAY], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, f64>(2)?)))? {
        let (id, t, secs) = r?;
        if let Some(i) = at.get(&id) {
            *w.entry(*i).or_default() += secs / 60.0 * 0.5f64.powf((now - t) as f64 / (21 * DAY) as f64);
        }
    }
    for (i, s) in songs.iter().enumerate().filter(|(_, s)| s.fav) {
        *w.entry(i).or_default() += if s.plays > 0 { 8.0 } else { 4.0 };
    }
    // One song on repeat shouldn't drown out everything else.
    let mut v: Vec<(usize, f64)> = w.into_iter().map(|(i, x)| (i, x.sqrt())).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(10);
    Ok(v)
}

/// Picks for Home and Discover. Songs in `leave_out` (ids) and their copies are never picked.
pub fn for_you(c: &Connection, limit: usize, leave_out: &HashSet<i64>, now: i64) -> AppResult<Vec<Pick>> {
    let songs = load(c)?;
    let seeds = taste(c, &songs, now)?;
    let skip: HashSet<_> = songs.iter().filter(|s| leave_out.contains(&s.id)).map(|s| s.name.clone()).collect();
    let ranked = rank(&songs, &seeds, &skip, now, limit, true);
    picks(c, &songs, ranked)
}

/// What to play after `seed`, in an order that flows: each song goes well with the one before it
/// and still belongs with the song the radio started from.
pub fn radio(c: &Connection, seed: i64, leave_out: &HashSet<i64>, limit: usize, now: i64) -> AppResult<Vec<Pick>> {
    let songs = load(c)?;
    let Some(first) = songs.iter().position(|s| s.id == seed) else { return Ok(vec![]) };
    let skip: HashSet<_> = songs.iter().filter(|s| s.id == seed || leave_out.contains(&s.id)).map(|s| s.name.clone()).collect();
    let mut left: Vec<(usize, f64)> = songs
        .iter()
        .enumerate()
        .filter(|(_, s)| !skip.contains(&s.name))
        .map(|(i, s)| {
            let liked = if s.fav { 0.05 } else { 0.0 } + 0.01 * (s.plays.min(30) as f64 + 1.0).ln();
            (i, similarity(s, &songs[first]) + liked - 0.35 * s.skips as f64 / (s.plays + s.skips + 1) as f64 + 0.08 * daily(s.id, now))
        })
        .collect();
    // Only the songs that fit best take part, however big the library is.
    left.sort_by(|a, b| b.1.total_cmp(&a.1));
    left.truncate(limit * 4);
    let (mut out, mut at, mut seen) = (vec![], first, HashSet::new());
    let mut recent: Vec<&str> = vec![&songs[first].name.1];
    while out.len() < limit {
        let flow = |i: usize, fit: f64| {
            let s = &songs[i];
            let again = !s.name.1.is_empty() && recent.iter().rev().take(3).any(|a| *a == s.name.1);
            0.55 * fit + 0.45 * similarity(s, &songs[at]) - if again { 0.3 } else { 0.0 }
        };
        let Some((k, _)) = left.iter().enumerate().filter(|(_, (i, _))| !seen.contains(&songs[*i].name)).map(|(k, (i, fit))| (k, flow(*i, *fit))).max_by(|a, b| a.1.total_cmp(&b.1)) else { break };
        let i = left.swap_remove(k).0;
        seen.insert(songs[i].name.clone());
        recent.push(&songs[i].name.1);
        out.push((i, reason(&songs[i], &songs[at])));
        at = i;
    }
    picks(c, &songs, out)
}

/// Songs like the ones you play at your favourite changed speed, that you haven't tried at it.
pub fn for_speed(c: &Connection, limit: usize, now: i64) -> AppResult<Option<SpeedPicks>> {
    let songs = load(c)?;
    let at: HashMap<i64, usize> = songs.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
    let mut by_speed: HashMap<i64, HashMap<usize, f64>> = HashMap::new();
    let mut st = c.prepare_cached("SELECT track_id, speed, seconds FROM playback_history WHERE played_at > ? AND ABS(speed - 1.0) > 0.02")?;
    for r in st.query_map([now - 120 * DAY], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?)))? {
        let (id, speed, secs) = r?;
        if let Some(i) = at.get(&id) {
            *by_speed.entry((speed * 20.0).round() as i64).or_default().entry(*i).or_default() += secs / 60.0;
        }
    }
    let Some((speed, heard)) = by_speed.into_iter().filter(|(_, h)| h.len() >= 2).max_by(|a, b| a.1.values().sum::<f64>().total_cmp(&b.1.values().sum::<f64>())) else {
        return Ok(None);
    };
    let tried: HashSet<_> = heard.keys().map(|i| songs[*i].name.clone()).collect();
    let mut seeds: Vec<(usize, f64)> = heard.into_iter().map(|(i, m)| (i, m.sqrt())).collect();
    seeds.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    seeds.truncate(8);
    let ranked = rank(&songs, &seeds, &tried, now, limit, false);
    let picks = picks(c, &songs, ranked)?;
    Ok((!picks.is_empty()).then_some(SpeedPicks { speed: speed as f64 / 20.0, picks }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    fn lib() -> Connection {
        let c = db::open_memory().unwrap();
        for (i, a) in ["Kai", "Mira", "Sol", "Ada", "Zed"].iter().enumerate() {
            c.execute("INSERT INTO artists(id, name) VALUES (?, ?)", params![i as i64 + 1, a]).unwrap();
        }
        c
    }
    fn add(c: &Connection, id: i64, title: &str, artist: i64, bpm: f64, key: i64, energy: f64) {
        c.execute("INSERT INTO tracks(id, source, title, artist_id, duration, added_at) VALUES (?, 'local', ?, ?, 180, 0)", params![id, title, artist]).unwrap();
        c.execute("INSERT INTO track_features(track_id, bpm, key, energy, brightness, analysed_at) VALUES (?, ?, ?, ?, 0.5, 0)", params![id, bpm, key, energy]).unwrap();
    }
    fn play(c: &Connection, id: i64, at: i64, speed: f64) {
        c.execute("INSERT INTO playback_history(track_id, played_at, seconds, speed) VALUES (?, ?, 180, ?)", params![id, at, speed]).unwrap();
        c.execute("UPDATE tracks SET play_count = play_count + 1, last_played = ? WHERE id = ?", params![at, id]).unwrap();
    }

    #[test]
    fn picks_by_sound_not_by_alphabet() {
        let c = lib();
        let now = 1_000 * DAY;
        add(&c, 1, "Fast one", 1, 150.0, 0, 0.9);
        for n in 0..6 {
            play(&c, 1, now - n * 3600, 1.0);
        }
        add(&c, 2, "Aaa slow", 2, 70.5, 6, 0.1);
        add(&c, 3, "Aab slow", 3, 88.0, 6, 0.15);
        add(&c, 4, "Zzz banger", 4, 151.0, 0, 0.88);
        add(&c, 5, "Zzy half-time", 5, 75.0, 7, 0.85);
        let p = for_you(&c, 2, &HashSet::new(), now).unwrap();
        assert_eq!(p.iter().map(|p| p.track.id).collect::<HashSet<_>>(), HashSet::from([4, 5]), "{p:?}");
        assert!(p[0].reason.contains("Fast one"), "{}", p[0].reason);
        // Skipping it again and again makes it go away.
        for _ in 0..6 {
            db::record_skip(&c, 4).unwrap();
        }
        assert!(for_you(&c, 1, &HashSet::new(), now).unwrap()[0].track.id == 5);
    }

    #[test]
    fn never_suggests_another_copy_of_what_was_left_out() {
        let c = lib();
        let now = 1_000 * DAY;
        add(&c, 1, "Falling for U", 1, 90.0, 0, 0.4);
        add(&c, 2, "Falling for U (Official Audio)", 1, 90.0, 0, 0.4);
        add(&c, 3, "Other", 2, 91.0, 0, 0.4);
        play(&c, 1, now - 100, 1.0);
        let p = for_you(&c, 10, &HashSet::from([1]), now).unwrap();
        assert_eq!(p.iter().map(|p| p.track.id).collect::<Vec<_>>(), vec![3]);
    }

    #[test]
    fn suggests_songs_for_the_favourite_speed() {
        let c = lib();
        let now = 1_000 * DAY;
        add(&c, 1, "A", 1, 120.0, 0, 0.5);
        add(&c, 2, "B", 2, 122.0, 0, 0.5);
        add(&c, 3, "Like them", 3, 121.0, 0, 0.5);
        add(&c, 4, "Unlike", 4, 170.0, 6, 1.0);
        assert!(for_speed(&c, 5, now).unwrap().is_none());
        play(&c, 1, now - 100, 0.85);
        play(&c, 2, now - 200, 0.86);
        play(&c, 4, now - 200, 1.0);
        let s = for_speed(&c, 5, now).unwrap().unwrap();
        assert!((s.speed - 0.85).abs() < 1e-9);
        assert_eq!(s.picks[0].track.id, 3);
        assert!(s.picks.iter().all(|p| ![1, 2].contains(&p.track.id)));
    }

    #[test]
    fn radio_flows_and_never_repeats() {
        let c = lib();
        let now = 1_000 * DAY;
        add(&c, 1, "Seed", 1, 140.0, 0, 0.8);
        for n in 0..12 {
            add(&c, 10 + n, &format!("Fits {n}"), 1 + n % 4, 138.0 + n as f64 * 0.4, 0, 0.78);
            add(&c, 40 + n, &format!("Slow {n}"), 1 + n % 4, 88.0, 6, 0.1);
        }
        add(&c, 90, "Seed (Official Audio)", 1, 140.0, 0, 0.8);
        let r = radio(&c, 1, &HashSet::from([10]), 8, now).unwrap();
        let ids: Vec<i64> = r.iter().map(|p| p.track.id).collect();
        assert_eq!(ids.len(), 8);
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 8);
        assert!(ids.iter().all(|i| (11..22).contains(i)), "only what fits, no copies of the seed: {ids:?}");
        assert!(r.windows(2).all(|w| w[0].track.artist != w[1].track.artist), "artists take turns");
        // Runs dry quietly in a small library.
        assert!(radio(&c, 1, &(0..200).collect(), 8, now).unwrap().is_empty());
        assert!(radio(&c, 999, &HashSet::new(), 8, now).unwrap().is_empty());
    }

    #[test]
    fn keys_and_tempos_compare_like_a_dj_would() {
        assert_eq!(key_match(0, 21), 1.0, "C major and A minor are relatives");
        assert_eq!(key_match(0, 7), 0.8, "C and G");
        assert_eq!(key_match(0, 6), 0.0, "C and F sharp");
        assert!(tempo_match(75.0, 150.0) > 0.99);
        assert!(tempo_match(100.0, 120.0) < 0.1);
    }
}
