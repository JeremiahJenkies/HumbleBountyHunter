//! One song into the next, parts of songs, and mixes made of them. The engine does the listening
//! and the drawing (`engine/src/blend.rs`, `features.rs`, `mixdown.rs`); this decides what to
//! blend, remembers each song's main part, and turns a finished mix into a song in the library.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sonora_engine::blend::{self, Blend, Options};
use sonora_engine::mixdown::{self, Part};
use tauri::{AppHandle, Emitter, Manager};

use crate::convert::{self, Format, Meta};
use crate::error::{AppError, AppResult};
use crate::{db, AppState};

const RATE: u32 = 48_000;
const MAX_MIX_SECS: f64 = 60.0 * 60.0;

/// Speed that brings a song to `target` bpm. Half and double time count as the same, so a
/// 70 bpm song isn't played twice as fast to reach 140.
pub fn speed_for(bpm: f64, target: f64) -> Option<f64> {
    (bpm > 30.0 && target > 30.0).then(|| (blend::tempo_ratio(target, bpm) * 1000.0).round() / 1000.0)
}

fn number(s: &AppState, key: &str) -> f64 {
    db::setting_get(&s.db.lock(), key).ok().flatten().and_then(|v| v.as_f64()).unwrap_or(0.0)
}

pub fn target_bpm(s: &AppState) -> Option<f64> {
    Some(number(s, "targetBpm")).filter(|b| *b > 30.0)
}

fn file_of(s: &AppState, id: i64) -> AppResult<(db::TrackRow, PathBuf)> {
    let t = db::get_track(&s.db.lock(), id)?.filter(|t| t.source == "local").ok_or_else(|| AppError::msg("This works with songs that are files on your computer."))?;
    let p = t.path.clone().map(PathBuf::from).filter(|p| p.exists()).ok_or_else(|| AppError::msg(format!("“{}” can't be found on your computer.", t.title)))?;
    Ok((t, p))
}

/// The part of a song people remember, `secs` long. Worked out once and kept.
pub fn main_part(s: &AppState, id: i64, secs: f64) -> AppResult<(f64, f64)> {
    let secs = secs.clamp(8.0, 120.0);
    let (t, path) = file_of(s, id)?;
    let hash = db::track_hash(&s.db.lock(), id)?;
    if let Some(p) = db::main_part(&s.db.lock(), id, hash.as_deref(), secs)? {
        return Ok(p);
    }
    let p = sonora_engine::features::main_part(&path, secs, t.bpm).map_err(|e| AppError::msg(e.to_string()))?;
    db::set_main_part(&s.db.lock(), id, hash.as_deref(), secs, p)?;
    Ok(p)
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Cut {
    pub from: f64,
    pub to: f64,
    pub bpm: Option<f64>,
}

/// A part to drop into a mix: the main part, the whole song, or a random stretch on the beat.
pub fn cut(s: &AppState, id: i64, kind: &str, secs: f64) -> AppResult<Cut> {
    let (t, path) = file_of(s, id)?;
    let (from, to) = match kind {
        "whole" => (0.0, t.duration),
        "random" => {
            let room = (t.duration - secs).max(0.0);
            // Away from the intro and the outro, where there is room for it.
            let x = rand_unit();
            let from = room * (0.08 + 0.84 * x);
            let from = match t.bpm {
                Some(b) => sonora_engine::features::on_beat(&path, from, b).unwrap_or(from).min(room),
                None => from,
            };
            (from, (from + secs).min(t.duration))
        }
        _ => main_part(s, id, secs)?,
    };
    // Whole bars, so parts follow each other in time.
    let to = match t.bpm.filter(|_| kind != "whole") {
        Some(b) => {
            let bar = 240.0 / b;
            let n = ((to - from) / bar).round().max(1.0);
            if from + n * bar <= t.duration { from + n * bar } else { from + ((t.duration - from) / bar).floor().max(1.0) * bar }
        }
        None => to,
    };
    Ok(Cut { from, to: to.min(t.duration), bpm: t.bpm })
}

fn rand_unit() -> f64 {
    use std::hash::{BuildHasher, Hasher};
    let h = std::collections::hash_map::RandomState::new().build_hasher().finish();
    (h % 1_000_000) as f64 / 1_000_000.0
}

/// Queue the song after this one. It is queued straight away without a blend, and again with one
/// as soon as the blend is planned (that takes a moment, and nothing may depend on it).
pub fn arm(app: &AppHandle, current: Option<i64>, next: Option<i64>) -> bool {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Relaxed) + 1;
    let s = app.state::<AppState>();
    let Some((id, path)) = next.and_then(|id| file_of(&s, id).ok().map(|f| (id, f.1))) else {
        s.engine.set_next(None);
        return false;
    };
    let loudness = crate::loudness::for_track(&s, id);
    s.engine.set_next_with(Some((id as u64, path.clone())), loudness);
    let fade = number(&s, "crossfadeSecs");
    let parts = number(&s, "mainPartsSecs");
    if let Some(cur) = current.filter(|_| fade > 0.0 || parts > 0.0) {
        let app = app.clone();
        std::thread::spawn(move || {
            let s = app.state::<AppState>();
            match plan(&s, cur, id, fade, parts) {
                Ok(Some(b)) if SEQ.load(Relaxed) == seq => {
                    s.engine.set_next_blended(Some((id as u64, path)), loudness, Some(b));
                    let _ = app.emit("blend-planned", serde_json::json!({ "track": id, "secs": b.secs, "beats": b.beats }));
                }
                Ok(_) => {}
                Err(e) => log::info!("no blend: {e}"),
            }
        });
    }
    true
}

fn plan(s: &AppState, cur: i64, next: i64, fade: f64, parts: f64) -> AppResult<Option<Blend>> {
    let ((a, pa), (b, pb)) = (file_of(s, cur)?, file_of(s, next)?);
    let only_parts = parts > 0.0;
    // Songs of one album that follow each other were meant to: leave them alone.
    let in_order = a.album.is_some() && a.album == b.album && a.artist == b.artist && a.track_no.zip(b.track_no).is_some_and(|(x, y)| y == x + 1);
    if in_order && !only_parts && s.setting_bool("keepAlbums", true) {
        return Ok(None);
    }
    let now = s.engine.params().speed() as f64;
    let follows = target_bpm(s).is_some();
    // A song with its own speed changes the tempo half-way through, so beats can't stay together.
    let same_speed = follows || (speed_of(s, next).unwrap_or(now) - now).abs() < 0.005;
    let (mut o, mut fade) = (Options::default(), if fade > 0.0 { fade } else { 3.0 });
    if only_parts {
        o.leave_at = Some(main_part(s, cur, parts)?.1);
        o.join_at = Some(main_part(s, next, parts)?.0);
        fade = fade.min(parts * 0.3);
    }
    if !same_speed {
        fade = fade.min(4.0);
    }
    // The setting is in seconds you hear; the plan works in seconds of the song.
    o.secs = fade * now;
    o.bpm = a.bpm.zip(b.bpm).filter(|_| same_speed && s.setting_bool("autoMix", true));
    let mut p = blend::plan(&pa, &pb, o).map_err(|e| AppError::msg(e.to_string()))?;
    if let Some(p) = p.as_mut().filter(|_| s.engine.params().normalize()) {
        if let (Some(x), Some(y)) = (crate::loudness::for_track(s, cur), crate::loudness::for_track(s, next)) {
            p.gain = sonora_engine::normalise_gain(y) / sonora_engine::normalise_gain(x);
        }
    }
    Ok(p)
}

/// The speed a song will play at: its own, or the one chosen last.
fn speed_of(s: &AppState, id: i64) -> Option<f64> {
    if !s.setting_bool("rememberSongSound", true) || s.setting_bool("playlistSoundOn", false) {
        return None;
    }
    let c = s.db.lock();
    let v = db::song_sound(&c, id).ok().flatten().or_else(|| db::setting_get(&c, "baseSound").ok().flatten())?;
    v.get("params")?.get("speed")?.as_f64()
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MixPart {
    pub track_id: i64,
    pub from: f64,
    pub to: f64,
    pub speed: f32,
    #[serde(default)]
    pub keep_pitch: bool,
    #[serde(default)]
    pub gain_db: f32,
    pub at: f64,
    #[serde(default)]
    pub fade_in: f64,
    #[serde(default)]
    pub fade_out: f64,
}

/// Draw a mix and put it in the library. Returns the new song's id.
pub fn make(app: &AppHandle, title: &str, parts: &[MixPart], format: Format) -> AppResult<i64> {
    let s = app.state::<AppState>();
    if parts.is_empty() {
        return Err(AppError::msg("Add a song first."));
    }
    let (mut list, mut names) = (vec![], vec![]);
    for p in parts {
        let (t, path) = file_of(&s, p.track_id)?;
        if !(p.to - p.from >= 0.25 && p.from >= 0.0 && p.at >= 0.0 && (0.25..=4.0).contains(&p.speed)) {
            return Err(AppError::msg(format!("The part of “{}” is too short.", t.title)));
        }
        list.push(Part {
            path, from: p.from, to: p.to, speed: p.speed, keep_pitch: p.keep_pitch, loudness: crate::loudness::for_track(&s, p.track_id),
            gain_db: p.gain_db.clamp(-24.0, 12.0), at: p.at, fade_in: p.fade_in, fade_out: p.fade_out,
        });
        let name = match &t.artist { Some(a) => format!("{a} - {}", t.title), None => t.title.clone() };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    // Loudness is used for all parts or none, or one unmeasured song would stick out.
    if list.iter().any(|p| p.loudness.is_none()) {
        for p in &mut list {
            p.loudness = None;
        }
    }
    let root = crate::downloads::music_folder(&s);
    let tmp = s.cache_dir.join("mixes");
    let meta = Meta { title: Some(title.trim().to_string()).filter(|t| !t.is_empty()).or(Some("My mix".into())), artist: Some("My mixes".into()), album: Some("My mixes".into()), comment: Some(format!("Mixed from: {}", names.join("; "))), ..Default::default() };
    let out = draw(&list, &tmp, &root, format, meta, &mut |p| { let _ = app.emit("mix-progress", p); })?;
    crate::commands::add_to_library(app, &root, out.clone())?;
    let id = db::id_at(&s.db.lock(), &out.to_string_lossy())?;
    id.ok_or_else(|| AppError::msg(format!("Your mix was saved as {}", out.display())))
}

fn draw(parts: &[Part], tmp: &Path, root: &Path, format: Format, meta: Meta, progress: &mut dyn FnMut(f32)) -> AppResult<PathBuf> {
    let secs = mixdown::length(parts);
    if secs > MAX_MIX_SECS {
        return Err(AppError::msg("A mix can be up to an hour long."));
    }
    std::fs::create_dir_all(tmp)?;
    let wav = tmp.join(format!("mix-{}-{}.wav", std::process::id(), db::now()));
    let r = (|| -> AppResult<PathBuf> {
        let bytes = (secs * RATE as f64).round() as u32 * 4;
        let mut f = std::io::BufWriter::new(std::fs::File::create(&wav)?);
        f.write_all(b"RIFF")?;
        f.write_all(&(36 + bytes).to_le_bytes())?;
        f.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x02\0")?;
        f.write_all(&RATE.to_le_bytes())?;
        f.write_all(&(RATE * 4).to_le_bytes())?;
        f.write_all(b"\x04\0\x10\0data")?;
        f.write_all(&bytes.to_le_bytes())?;
        let mut told = 0.0;
        mixdown::render::<AppError>(parts, RATE, |block, done| {
            for v in block {
                f.write_all(&((v * 32767.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes())?;
            }
            if done - told > 0.01 {
                told = done;
                progress(done * 0.85);
            }
            Ok(())
        })?;
        f.flush()?;
        drop(f);
        let format = if matches!(format, Format::Original) { Format::Mp3 } else { format };
        convert::convert(&wav, root, format, meta, &mut |p| { progress(0.85 + p * 0.15); true })
    })();
    let _ = std::fs::remove_file(&wav);
    r
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wanted {
    pub title: String,
    pub artist: Option<String>,
    #[serde(default)]
    pub secs: f64,
}

/// Which of these songs are already in the library (by name, and roughly the same length).
pub fn find_in_library(c: &rusqlite::Connection, wanted: &[Wanted]) -> AppResult<Vec<Option<i64>>> {
    use std::collections::HashMap;
    let mut st = c.prepare("SELECT t.id, t.title, a.name, t.duration FROM tracks t LEFT JOIN artists a ON a.id = t.artist_id WHERE t.source = 'local'")?;
    let mut by: HashMap<String, Vec<(i64, String, f64)>> = HashMap::new();
    for r in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, f64>(3)?)))? {
        let (id, title, artist, secs) = r?;
        let (t, a) = crate::names::identity(&title, artist.as_deref());
        by.entry(t).or_default().push((id, a, secs));
    }
    Ok(wanted
        .iter()
        .map(|w| {
            let (t, a) = crate::names::identity(&w.title, w.artist.as_deref());
            let everyone = crate::names::key(w.artist.as_deref().unwrap_or(""));
            by.get(&t)?
                .iter()
                .filter(|(_, who, secs)| {
                    let same = !who.is_empty() && (*who == a || everyone.contains(who.as_str()));
                    let close = w.secs > 1.0 && *secs > 1.0 && (secs - w.secs).abs() < 4.0;
                    // Files without an artist count when the length agrees.
                    same && (close || w.secs <= 1.0 || (secs - w.secs).abs() < 30.0) || who.is_empty() && close
                })
                .min_by(|x, y| (x.2 - w.secs).abs().total_cmp(&(y.2 - w.secs).abs()))
                .map(|x| x.0)
        })
        .collect())
}

/// The sound to use for a song while "match my speed" is on.
pub fn with_target(s: &AppState, id: i64, params: &mut serde_json::Map<String, Value>) {
    let Some(target) = target_bpm(s) else { return };
    let bpm = db::get_track(&s.db.lock(), id).ok().flatten().and_then(|t| t.bpm);
    if let Some(v) = bpm.and_then(|b| speed_for(b, target)) {
        params.insert("speed".into(), v.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    #[test]
    fn speeds_reach_the_target_by_the_shortest_way() {
        assert_eq!(speed_for(120.0, 140.0), Some(1.167));
        assert_eq!(speed_for(70.0, 140.0), Some(1.0), "half time already fits");
        assert_eq!(speed_for(174.0, 90.0), Some(1.034));
        assert_eq!(speed_for(0.0, 140.0), None);
        for b in 60..200 {
            let v = speed_for(b as f64, 140.0).unwrap();
            assert!((0.7..1.42).contains(&v), "{b}: {v}");
        }
    }

    #[test]
    fn finds_songs_you_have_whatever_the_file_is_called() {
        let c = db::open_memory().unwrap();
        c.execute("INSERT INTO artists(id, name) VALUES (1, 'Panic! At The Disco')", []).unwrap();
        let add = |id: i64, t: &str, a: Option<i64>, d: f64| { c.execute("INSERT INTO tracks(id, source, title, artist_id, duration, added_at) VALUES (?, 'local', ?, ?, ?, 0)", params![id, t, a, d]).unwrap(); };
        add(1, "High_Hopes_KLICKAUD", Some(1), 191.0);
        add(2, "High Hopes (slowed)", Some(1), 230.0);
        add(3, "Mystery", None, 100.0);
        let w = |t: &str, a: &str, secs: f64| Wanted { title: t.into(), artist: Some(a.into()), secs };
        let r = find_in_library(&c, &[
            w("High Hopes", "Panic! At The Disco", 190.9), w("High Hopes", "Someone Else", 190.9), w("Mystery", "Kai", 101.0), w("Mystery", "Kai", 180.0), w("Nowhere", "Kai", 100.0),
        ]).unwrap();
        assert_eq!(r, vec![Some(1), None, Some(3), None, None]);
    }

    #[test]
    fn draws_a_mix_into_a_tagged_song() {
        let dir = std::env::temp_dir().join(format!("hbh-mix-{}", std::process::id()));
        let song = |n: &str| Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/starter").join(n);
        let p = |n: &str, from: f64, at: f64, speed: f32| Part { path: song(n), from, to: from + 8.0, speed, keep_pitch: false, loudness: Some(-14.0), gain_db: 0.0, at, fade_in: 2.0, fade_out: 2.0 };
        let parts = [p("01 Glass Horizon.mp3", 20.0, 0.0, 1.0), p("03 Night Circuit.mp3", 30.0, 6.0, 0.8065)];
        let mut last = 0.0;
        let out = draw(&parts, &dir.join("tmp"), &dir, Format::Mp3, Meta { title: Some("Test: mix?".into()), artist: Some("My mixes".into()), album: Some("My mixes".into()), ..Default::default() }, &mut |x| last = x).unwrap();
        assert_eq!(last, 1.0);
        assert!(out.ends_with("My mixes/My mixes/Test mix.mp3"), "{}", out.display());
        let t = crate::library::read_track(&out, &dir, None).unwrap();
        assert!((t.duration - 15.92).abs() < 0.2, "{}", t.duration);
        assert_eq!(std::fs::read_dir(dir.join("tmp")).unwrap().count(), 0, "no temporary files left");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
