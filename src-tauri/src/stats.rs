//! Listening statistics and Wrapped summaries, computed only from recorded plays.

use std::collections::HashMap;

use rusqlite::{params, Connection};
use serde::Serialize;

use crate::db::{self, TrackRow};
use crate::error::AppResult;

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Ranked<T> {
    pub item: T,
    pub minutes: f64,
    pub plays: i64,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ArtistStat {
    pub name: String,
    pub artwork: Option<String>,
    /// Share of all listening time in the period, 0..1.
    pub share: f64,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub start: i64,
    pub end: i64,
    pub minutes: f64,
    pub plays: i64,
    pub tracks: i64,
    pub artists: i64,
    pub days_listened: i64,
    pub longest_streak: i64,
    /// Local hour (0–23) with the most listening, if any.
    pub peak_hour: Option<u32>,
    /// Listening minutes per local hour.
    pub by_hour: Vec<f64>,
    /// Listening minutes per day of the period (local days).
    pub by_day: Vec<f64>,
    pub top_tracks: Vec<Ranked<TrackRow>>,
    pub top_artists: Vec<Ranked<ArtistStat>>,
    pub top_genres: Vec<Ranked<String>>,
    pub top_packs: Vec<Ranked<String>>,
    /// Speed with the most listening time (rounded to 0.05x).
    pub favourite_speed: Option<f64>,
    /// Share of listening at a speed other than 1.00x.
    pub altered_speed_share: f64,
    /// Tracks first ever played during this period.
    pub new_discoveries: i64,
    /// Library tracks in your top genres you didn't play in this period.
    pub recommended: Vec<TrackRow>,
}

struct Play {
    track: i64,
    at: i64,
    secs: f64,
    speed: f64,
    pack: Option<String>,
    artist: Option<String>,
    genre: Option<String>,
}

pub fn summary(c: &Connection, start: i64, end: i64, tz_offset_min: i64) -> AppResult<Summary> {
    let off = tz_offset_min * 60;
    let mut st = c.prepare_cached(
        "SELECT h.track_id, h.played_at, h.seconds, h.speed, h.pack, COALESCE(ar.name, t.sc_user), t.genre
         FROM playback_history h JOIN tracks t ON t.id = h.track_id LEFT JOIN artists ar ON ar.id = t.artist_id
         WHERE h.played_at >= ? AND h.played_at < ? AND h.seconds > 0",
    )?;
    let plays: Vec<Play> = st
        .query_map(params![start, end], |r| {
            Ok(Play { track: r.get(0)?, at: r.get(1)?, secs: r.get(2)?, speed: r.get(3)?, pack: r.get(4)?, artist: r.get(5)?, genre: r.get(6)? })
        })?
        .collect::<Result<_, _>>()?;
    let mut s = Summary { start, end, by_hour: vec![0.0; 24], ..Default::default() };
    let days = ((end - start) as f64 / 86400.0).ceil().max(1.0) as usize;
    s.by_day = vec![0.0; days.min(400)];
    if plays.is_empty() {
        return Ok(s);
    }
    let total: f64 = plays.iter().map(|p| p.secs).sum();
    s.minutes = (total / 60.0 * 10.0).round() / 10.0;
    s.plays = plays.len() as i64;

    let mut per_track: HashMap<i64, (f64, i64)> = HashMap::new();
    let mut per_artist: HashMap<String, (f64, i64)> = HashMap::new();
    let mut per_genre: HashMap<String, (f64, i64)> = HashMap::new();
    let mut per_pack: HashMap<String, (f64, i64)> = HashMap::new();
    let mut per_speed: HashMap<i64, f64> = HashMap::new();
    let mut day_set = std::collections::BTreeSet::new();
    let mut altered = 0.0;
    for p in &plays {
        let e = per_track.entry(p.track).or_default();
        e.0 += p.secs;
        e.1 += 1;
        if let Some(a) = p.artist.as_ref().filter(|a| !a.trim().is_empty()) {
            let e = per_artist.entry(a.clone()).or_default();
            e.0 += p.secs;
            e.1 += 1;
        }
        if let Some(g) = p.genre.as_ref().filter(|g| !g.trim().is_empty()) {
            let e = per_genre.entry(g.clone()).or_default();
            e.0 += p.secs;
            e.1 += 1;
        }
        if let Some(pk) = &p.pack {
            let e = per_pack.entry(pk.clone()).or_default();
            e.0 += p.secs;
            e.1 += 1;
        }
        *per_speed.entry((p.speed * 20.0).round() as i64).or_default() += p.secs;
        if (p.speed - 1.0).abs() > 0.01 {
            altered += p.secs;
        }
        let local = p.at + off;
        let hour = ((local.rem_euclid(86400)) / 3600) as usize;
        s.by_hour[hour] += p.secs / 60.0;
        let day = (p.at - start).max(0) / 86400;
        if (day as usize) < s.by_day.len() {
            s.by_day[day as usize] += p.secs / 60.0;
        }
        day_set.insert(local.div_euclid(86400));
    }
    s.tracks = per_track.len() as i64;
    s.artists = per_artist.len() as i64;
    s.days_listened = day_set.len() as i64;
    let mut best = 0;
    let mut run = 0;
    let mut prev: Option<i64> = None;
    for d in &day_set {
        run = if prev == Some(d - 1) { run + 1 } else { 1 };
        best = best.max(run);
        prev = Some(*d);
    }
    s.longest_streak = best;
    s.peak_hour = s.by_hour.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).filter(|(_, m)| **m > 0.0).map(|(h, _)| h as u32);
    s.altered_speed_share = if total > 0.0 { altered / total } else { 0.0 };
    s.favourite_speed = per_speed.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(k, _)| k as f64 / 20.0);
    let rank = |m: HashMap<String, (f64, i64)>, n: usize| -> Vec<Ranked<String>> {
        let mut v: Vec<_> = m.into_iter().map(|(k, (secs, plays))| Ranked { item: k, minutes: (secs / 60.0 * 10.0).round() / 10.0, plays }).collect();
        v.sort_by(|a, b| b.minutes.total_cmp(&a.minutes));
        v.truncate(n);
        v
    };
    let mut tracks: Vec<_> = per_track.into_iter().collect();
    tracks.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0));
    for (id, (secs, n)) in tracks.into_iter().take(10) {
        if let Some(t) = db::get_track(c, id)? {
            s.top_tracks.push(Ranked { item: t, minutes: (secs / 60.0 * 10.0).round() / 10.0, plays: n });
        }
    }
    for r in rank(per_artist, 10) {
        let artwork: Option<String> = c
            .query_row(
                "SELECT COALESCE(t.artwork, al.artwork) FROM tracks t JOIN artists ar ON ar.id = t.artist_id LEFT JOIN albums al ON al.id = t.album_id
                 WHERE ar.name = ? AND COALESCE(t.artwork, al.artwork) IS NOT NULL LIMIT 1",
                [&r.item],
                |x| x.get(0),
            )
            .ok();
        let share = r.minutes * 60.0 / total;
        s.top_artists.push(Ranked { item: ArtistStat { name: r.item, artwork, share }, minutes: r.minutes, plays: r.plays });
    }
    s.top_genres = rank(per_genre, 5);
    s.top_packs = rank(per_pack, 5);
    s.new_discoveries = c.query_row(
        "SELECT COUNT(*) FROM (SELECT track_id FROM playback_history GROUP BY track_id HAVING MIN(played_at) >= ? AND MIN(played_at) < ?)",
        params![start, end],
        |r| r.get(0),
    )?;
    // Recommendations: unplayed-in-period library tracks from your top genres, least played first.
    let played: std::collections::HashSet<i64> = plays.iter().map(|p| p.track).collect();
    for g in s.top_genres.iter().take(3) {
        let page = db::query_tracks(
            c,
            &db::TrackQuery { genre: Some(g.item.clone()), source: Some("local".into()), sort: Some("plays".into()), desc: false, limit: Some(20), ..Default::default() },
        )?;
        for t in page.rows {
            if !played.contains(&t.id) && !s.recommended.iter().any(|r| r.id == t.id) && s.recommended.len() < 12 {
                s.recommended.push(t);
            }
        }
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarises_only_the_period() {
        let c = db::open_memory().unwrap();
        c.execute("INSERT INTO artists(id, name) VALUES (1, 'Lumen'), (2, 'Evra')", []).unwrap();
        for (id, a, g) in [(1, 1, "Phonk"), (2, 2, "Phonk"), (3, 1, "Pop"), (4, 2, "Phonk")] {
            c.execute("INSERT INTO tracks(id, source, title, artist_id, genre, added_at) VALUES (?, 'local', ?, ?, ?, 0)", params![id, format!("t{id}"), a, g]).unwrap();
        }
        let day = 86_400;
        let start = 1_000 * day;
        let ins = |t: i64, at: i64, secs: f64, speed: f64, pack: Option<&str>| {
            c.execute("INSERT INTO playback_history(track_id, played_at, seconds, speed, pack) VALUES (?,?,?,?,?)", params![t, at, secs, speed, pack]).unwrap();
        };
        ins(1, start - 10, 600.0, 1.0, None); // before the period: ignored
        ins(1, start + 3600, 600.0, 0.8, Some("slowed-reverb"));
        ins(1, start + day + 3600, 300.0, 0.8, Some("slowed-reverb"));
        ins(2, start + 2 * day + 7200, 120.0, 1.0, None);
        ins(3, start + 5 * day, 60.0, 1.25, Some("sped-up"));
        let s = summary(&c, start, start + 7 * day, 0).unwrap();
        assert_eq!(s.plays, 4);
        assert!((s.minutes - 18.0).abs() < 0.01);
        assert_eq!(s.top_tracks[0].item.id, 1);
        assert_eq!(s.top_artists[0].item.name, "Lumen");
        assert_eq!(s.top_packs[0].item, "slowed-reverb");
        assert_eq!(s.favourite_speed, Some(0.8));
        assert_eq!(s.longest_streak, 3);
        assert_eq!(s.days_listened, 4);
        assert_eq!(s.peak_hour, Some(1));
        assert_eq!(s.new_discoveries, 2, "track 1 was first played before the period");
        assert!(s.recommended.iter().any(|t| t.id == 4), "unplayed Phonk track recommended");
        let empty = summary(&c, start + 30 * day, start + 31 * day, 0).unwrap();
        assert_eq!(empty.plays, 0);
    }
}
