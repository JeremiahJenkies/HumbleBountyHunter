//! SQLite storage: schema, migrations and every query the UI needs.

use std::path::Path;

use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::error::AppResult;

pub const MIGRATIONS: &[&str] = &[
    // v1 — initial schema
    r#"
    CREATE TABLE artists (
        id    INTEGER PRIMARY KEY,
        name  TEXT NOT NULL UNIQUE COLLATE NOCASE
    );
    CREATE TABLE albums (
        id         INTEGER PRIMARY KEY,
        title      TEXT NOT NULL COLLATE NOCASE,
        artist_id  INTEGER REFERENCES artists(id) ON DELETE SET NULL,
        year       INTEGER,
        artwork    TEXT,
        UNIQUE(title, artist_id)
    );
    CREATE TABLE tracks (
        id            INTEGER PRIMARY KEY,
        source        TEXT NOT NULL DEFAULT 'local',      -- 'local' | 'soundcloud'
        path          TEXT UNIQUE,
        title         TEXT NOT NULL,
        artist_id     INTEGER REFERENCES artists(id) ON DELETE SET NULL,
        album_id      INTEGER REFERENCES albums(id) ON DELETE SET NULL,
        album_artist  TEXT,
        genre         TEXT,
        year          INTEGER,
        track_no      INTEGER,
        disc_no       INTEGER,
        duration      REAL NOT NULL DEFAULT 0,
        bitrate       INTEGER,
        sample_rate   INTEGER,
        channels      INTEGER,
        size          INTEGER,
        mtime         INTEGER,
        hash          TEXT,
        artwork       TEXT,
        added_at      INTEGER NOT NULL,
        play_count    INTEGER NOT NULL DEFAULT 0,
        last_played   INTEGER,
        folder_id     INTEGER REFERENCES imported_folders(id) ON DELETE SET NULL,
        sc_urn        TEXT UNIQUE,
        sc_permalink  TEXT,
        sc_license    TEXT,
        sc_access     TEXT,
        sc_user       TEXT,
        sc_user_url   TEXT
    );
    CREATE INDEX idx_tracks_artist   ON tracks(artist_id);
    CREATE INDEX idx_tracks_album    ON tracks(album_id);
    CREATE INDEX idx_tracks_genre    ON tracks(genre COLLATE NOCASE);
    CREATE INDEX idx_tracks_added    ON tracks(added_at);
    CREATE INDEX idx_tracks_played   ON tracks(last_played);
    CREATE INDEX idx_tracks_plays    ON tracks(play_count);
    CREATE INDEX idx_tracks_title    ON tracks(title COLLATE NOCASE);
    CREATE INDEX idx_tracks_hash     ON tracks(hash);
    CREATE INDEX idx_tracks_duration ON tracks(duration);
    CREATE INDEX idx_tracks_source   ON tracks(source);

    CREATE VIRTUAL TABLE tracks_fts USING fts5(
        title, artist, album, genre,
        tokenize = 'unicode61 remove_diacritics 2'
    );

    CREATE TABLE playlists (
        id          INTEGER PRIMARY KEY,
        name        TEXT NOT NULL,
        description TEXT,
        pinned      INTEGER NOT NULL DEFAULT 0,
        created_at  INTEGER NOT NULL,
        updated_at  INTEGER NOT NULL
    );
    CREATE TABLE playlist_tracks (
        id          INTEGER PRIMARY KEY,
        playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
        track_id    INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
        position    INTEGER NOT NULL,
        added_at    INTEGER NOT NULL
    );
    CREATE INDEX idx_pt_playlist ON playlist_tracks(playlist_id, position);
    CREATE INDEX idx_pt_track    ON playlist_tracks(track_id);

    CREATE TABLE favourites (
        track_id  INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
        added_at  INTEGER NOT NULL
    );
    CREATE TABLE playback_history (
        id         INTEGER PRIMARY KEY,
        track_id   INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
        played_at  INTEGER NOT NULL,
        seconds    REAL NOT NULL DEFAULT 0,
        speed      REAL NOT NULL DEFAULT 1
    );
    CREATE INDEX idx_history_time ON playback_history(played_at);
    CREATE TABLE user_settings (
        key    TEXT PRIMARY KEY,
        value  TEXT NOT NULL
    );
    -- Tokens and client secrets live in the OS credential store, never here.
    CREATE TABLE soundcloud_accounts (
        id            INTEGER PRIMARY KEY,
        user_urn      TEXT NOT NULL UNIQUE,
        username      TEXT NOT NULL,
        avatar_url    TEXT,
        permalink_url TEXT,
        connected_at  INTEGER NOT NULL
    );
    CREATE TABLE imported_folders (
        id           INTEGER PRIMARY KEY,
        path         TEXT NOT NULL UNIQUE,
        added_at     INTEGER NOT NULL,
        last_scan    INTEGER,
        track_count  INTEGER NOT NULL DEFAULT 0
    );
    "#,
    // v2: tracks from external providers (Jamendo now, more later). Metadata and licence only —
    // never audio. The track row keeps source = provider id.
    r#"
    CREATE TABLE external_tracks (
        track_id      INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
        provider      TEXT NOT NULL,
        ext_id        TEXT NOT NULL,
        source_url    TEXT,
        audio_url     TEXT,
        licence_json  TEXT NOT NULL,
        attribution   TEXT,
        release_date  TEXT,
        added_at      INTEGER NOT NULL,
        UNIQUE(provider, ext_id)
    );
    "#,
    // v3: which Audio Pack was on for each play (for stats and Wrapped).
    r#"
    ALTER TABLE playback_history ADD COLUMN pack TEXT;
    "#,
    // v4: smart playlists keep their rules as JSON; their tracks are computed live.
    r#"
    ALTER TABLE playlists ADD COLUMN rules TEXT;
    "#,
    // v5: measured loudness (BS.1770 integrated LUFS and true peak) for static normalisation.
    // Tied to the file's content hash, so an edited file is measured again.
    r#"
    CREATE TABLE track_loudness (
        track_id     INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
        hash         TEXT,
        lufs         REAL,
        peak         REAL,
        measured_at  INTEGER NOT NULL
    );
    "#,
    // v6 (0.7.0): what songs sound like, a sound remembered per song, skips, hidden duplicate
    // files, and protection for details you corrected. Genres that say nothing ("Music") go.
    r#"
    CREATE TABLE track_features (
        track_id     INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
        hash         TEXT,
        bpm          REAL,
        key          INTEGER,
        energy       REAL,
        brightness   REAL,
        cutoff       REAL,
        analysed_at  INTEGER NOT NULL
    );
    CREATE TABLE song_sound (
        track_id    INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
        sound       TEXT NOT NULL,
        updated_at  INTEGER NOT NULL
    );
    CREATE TABLE hidden_files (
        path       TEXT PRIMARY KEY,
        kept_id    INTEGER,
        hidden_at  INTEGER NOT NULL
    );
    ALTER TABLE tracks ADD COLUMN skips INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE tracks ADD COLUMN edited INTEGER NOT NULL DEFAULT 0;
    UPDATE tracks_fts SET genre = '' WHERE rowid IN (SELECT id FROM tracks WHERE LOWER(TRIM(genre)) IN
        ('music','other','others','unknown','unknown genre','misc','miscellaneous','genre','none','n/a','undefined','default','people & blogs','entertainment'));
    UPDATE tracks SET genre = NULL WHERE LOWER(TRIM(genre)) IN
        ('music','other','others','unknown','unknown genre','misc','miscellaneous','genre','none','n/a','undefined','default','people & blogs','entertainment');
    UPDATE OR IGNORE artists SET name = 'HumbleBountyHunter Originals' WHERE name = 'SONORA Originals';
    UPDATE tracks_fts SET artist = 'HumbleBountyHunter Originals' WHERE rowid IN
        (SELECT t.id FROM tracks t JOIN artists a ON a.id = t.artist_id WHERE a.name = 'HumbleBountyHunter Originals');
    "#,
    // v7 (0.8.0): the part of each song people remember, per wanted length.
    r#"
    CREATE TABLE main_parts (
        track_id  INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
        secs      INTEGER NOT NULL,
        hash      TEXT,
        start     REAL NOT NULL,
        stop      REAL NOT NULL,
        PRIMARY KEY (track_id, secs)
    );
    "#,
];

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn open(path: &Path) -> AppResult<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -2000;
         PRAGMA busy_timeout = 5000;",
    )?;
    migrate(&conn)?;
    Ok(conn)
}

#[cfg(test)]
pub fn open_memory() -> AppResult<Connection> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    migrate(&conn)?;
    Ok(conn)
}

/// Schema version this SONORA build expects.
pub fn schema_version() -> i64 {
    MIGRATIONS.len() as i64
}

fn migrate(conn: &Connection) -> AppResult<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.execute_batch(&format!("PRAGMA user_version = {}", i + 1))?;
        tx.commit()?;
    }
    Ok(())
}

// ------------------------------------------------------------------ types

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct TrackRow {
    pub id: i64,
    pub source: String,
    pub path: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub artist_id: Option<i64>,
    pub album: Option<String>,
    pub album_id: Option<i64>,
    pub genre: Option<String>,
    pub year: Option<i64>,
    pub track_no: Option<i64>,
    pub duration: f64,
    pub bitrate: Option<i64>,
    pub artwork: Option<String>,
    pub added_at: i64,
    pub play_count: i64,
    pub last_played: Option<i64>,
    pub favourite: bool,
    pub sc_urn: Option<String>,
    pub sc_permalink: Option<String>,
    pub sc_license: Option<String>,
    pub sc_access: Option<String>,
    pub sc_user: Option<String>,
    pub sc_user_url: Option<String>,
    pub bpm: Option<f64>,
    /// Highest frequency with real content (Hz), once analysed.
    pub cutoff: Option<f64>,
}

pub const TRACK_COLS: &str = "t.id, t.source, t.path, t.title, ar.name, t.artist_id, al.title, t.album_id, t.genre, t.year,
    t.track_no, t.duration, t.bitrate, COALESCE(t.artwork, al.artwork), t.added_at, t.play_count, t.last_played,
    (f.track_id IS NOT NULL), t.sc_urn, t.sc_permalink, t.sc_license, t.sc_access, t.sc_user, t.sc_user_url, tf.bpm, tf.cutoff";

pub const TRACK_FROM: &str = "FROM tracks t
    LEFT JOIN artists ar ON ar.id = t.artist_id
    LEFT JOIN albums al ON al.id = t.album_id
    LEFT JOIN track_features tf ON tf.track_id = t.id
    LEFT JOIN favourites f ON f.track_id = t.id";

pub fn track_from_row(r: &Row) -> rusqlite::Result<TrackRow> {
    track_at(r, 0)
}

/// A track whose [`TRACK_COLS`] start at column `o`.
fn track_at(r: &Row, o: usize) -> rusqlite::Result<TrackRow> {
    Ok(TrackRow {
        id: r.get(o + 0)?,
        source: r.get(o + 1)?,
        path: r.get(o + 2)?,
        title: r.get(o + 3)?,
        artist: r.get(o + 4)?,
        artist_id: r.get(o + 5)?,
        album: r.get(o + 6)?,
        album_id: r.get(o + 7)?,
        genre: r.get(o + 8)?,
        year: r.get(o + 9)?,
        track_no: r.get(o + 10)?,
        duration: r.get(o + 11)?,
        bitrate: r.get(o + 12)?,
        artwork: r.get(o + 13)?,
        added_at: r.get(o + 14)?,
        play_count: r.get(o + 15)?,
        last_played: r.get(o + 16)?,
        favourite: r.get(o + 17)?,
        sc_urn: r.get(o + 18)?,
        sc_permalink: r.get(o + 19)?,
        sc_license: r.get(o + 20)?,
        sc_access: r.get(o + 21)?,
        sc_user: r.get(o + 22)?,
        sc_user_url: r.get(o + 23)?,
        bpm: r.get(o + 24)?,
        cutoff: r.get(o + 25)?,
    })
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackQuery {
    pub search: Option<String>,
    pub artist_id: Option<i64>,
    pub album_id: Option<i64>,
    pub genre: Option<String>,
    pub min_duration: Option<f64>,
    pub max_duration: Option<f64>,
    pub favourites_only: bool,
    pub source: Option<String>,
    /// title | artist | album | added | duration | plays | recent | genre
    pub sort: Option<String>,
    pub desc: bool,
    pub offset: i64,
    pub limit: Option<i64>,
}

#[derive(Serialize)]
pub struct TrackPage {
    pub total: i64,
    pub rows: Vec<TrackRow>,
}

/// Turn free text into a safe FTS5 prefix query: `daft pu` -> `"daft"* "pu"*`.
pub fn fts_query(s: &str) -> Option<String> {
    let terms: Vec<String> = s
        .split_whitespace()
        .map(|t| t.chars().filter(|c| c.is_alphanumeric() || *c == '\'' || *c == '-').collect::<String>())
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"*", t.replace('"', "")))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

fn build_where(q: &TrackQuery) -> (String, Vec<rusqlite::types::Value>) {
    use rusqlite::types::Value;
    let mut w = vec!["1=1".to_string()];
    let mut p: Vec<Value> = vec![];
    if let Some(fq) = q.search.as_deref().and_then(fts_query) {
        w.push("t.id IN (SELECT rowid FROM tracks_fts WHERE tracks_fts MATCH ?)".into());
        p.push(Value::Text(fq));
    }
    if let Some(a) = q.artist_id {
        w.push("t.artist_id = ?".into());
        p.push(Value::Integer(a));
    }
    if let Some(a) = q.album_id {
        w.push("t.album_id = ?".into());
        p.push(Value::Integer(a));
    }
    if let Some(g) = &q.genre {
        w.push("t.genre = ? COLLATE NOCASE".into());
        p.push(Value::Text(g.clone()));
    }
    if let Some(d) = q.min_duration {
        w.push("t.duration >= ?".into());
        p.push(Value::Real(d));
    }
    if let Some(d) = q.max_duration {
        w.push("t.duration <= ?".into());
        p.push(Value::Real(d));
    }
    if q.favourites_only {
        w.push("f.track_id IS NOT NULL".into());
    }
    match q.source.as_deref() {
        Some(s) => {
            w.push("t.source = ?".into());
            p.push(Value::Text(s.into()));
        }
        // SoundCloud entries appear in the library only once saved (favourited / in a playlist).
        None => w.push(
            "(t.source = 'local' OR f.track_id IS NOT NULL OR EXISTS (SELECT 1 FROM playlist_tracks pt WHERE pt.track_id = t.id))"
                .into(),
        ),
    }
    (w.join(" AND "), p)
}

fn order_by(q: &TrackQuery) -> String {
    let dir = if q.desc { "DESC" } else { "ASC" };
    let o = match q.sort.as_deref().unwrap_or("title") {
        "artist" => format!("ar.name COLLATE NOCASE {dir}, al.title COLLATE NOCASE, t.disc_no, t.track_no"),
        "album" => format!("al.title COLLATE NOCASE {dir}, t.disc_no, t.track_no"),
        "added" => format!("t.added_at {dir}, t.id {dir}"),
        "duration" => format!("t.duration {dir}"),
        "plays" => format!("t.play_count {dir}, t.last_played DESC"),
        "recent" => format!("t.last_played {dir} NULLS LAST"),
        "genre" => format!("t.genre COLLATE NOCASE {dir}, ar.name COLLATE NOCASE"),
        _ => format!("t.title COLLATE NOCASE {dir}"),
    };
    format!("{o}, t.id")
}

pub fn query_tracks(c: &Connection, q: &TrackQuery) -> AppResult<TrackPage> {
    let (w, p) = build_where(q);
    let total: i64 = c.query_row(
        &format!("SELECT COUNT(*) {TRACK_FROM} WHERE {w}"),
        params_from_iter(p.iter()),
        |r| r.get(0),
    )?;
    let limit = q.limit.unwrap_or(200).clamp(1, 5000);
    let sql = format!(
        "SELECT {TRACK_COLS} {TRACK_FROM} WHERE {w} ORDER BY {} LIMIT {limit} OFFSET {}",
        order_by(q),
        q.offset.max(0)
    );
    let mut st = c.prepare_cached(&sql)?;
    let rows = st.query_map(params_from_iter(p.iter()), track_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(TrackPage { total, rows })
}

pub fn query_track_ids(c: &Connection, q: &TrackQuery) -> AppResult<Vec<i64>> {
    let (w, p) = build_where(q);
    let sql = format!("SELECT t.id {TRACK_FROM} WHERE {w} ORDER BY {} LIMIT 100000", order_by(q));
    let mut st = c.prepare(&sql)?;
    let ids = st.query_map(params_from_iter(p.iter()), |r| r.get(0))?.collect::<Result<Vec<i64>, _>>()?;
    Ok(ids)
}

pub fn get_track(c: &Connection, id: i64) -> AppResult<Option<TrackRow>> {
    Ok(c
        .query_row(&format!("SELECT {TRACK_COLS} {TRACK_FROM} WHERE t.id = ?"), [id], track_from_row)
        .optional()?)
}

pub fn get_tracks(c: &Connection, ids: &[i64]) -> AppResult<Vec<TrackRow>> {
    let mut out = Vec::with_capacity(ids.len());
    let mut st = c.prepare_cached(&format!("SELECT {TRACK_COLS} {TRACK_FROM} WHERE t.id = ?"))?;
    for id in ids {
        if let Some(t) = st.query_row([id], track_from_row).optional()? {
            out.push(t);
        }
    }
    Ok(out)
}

fn list(c: &Connection, filter_order: &str, limit: i64) -> AppResult<Vec<TrackRow>> {
    let sql = format!("SELECT {TRACK_COLS} {TRACK_FROM} {filter_order} LIMIT {}", limit.clamp(1, 1000));
    let mut st = c.prepare_cached(&sql)?;
    let rows = st.query_map([], track_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn recently_played(c: &Connection, limit: i64) -> AppResult<Vec<TrackRow>> {
    list(c, "WHERE t.last_played IS NOT NULL ORDER BY t.last_played DESC", limit)
}
pub fn most_played(c: &Connection, limit: i64) -> AppResult<Vec<TrackRow>> {
    list(c, "WHERE t.play_count > 0 ORDER BY t.play_count DESC, t.last_played DESC", limit)
}
pub fn recently_added(c: &Connection, limit: i64) -> AppResult<Vec<TrackRow>> {
    list(c, "WHERE t.source = 'local' ORDER BY t.added_at DESC, t.id DESC", limit)
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: i64,
    pub played_at: i64,
    pub seconds: f64,
    pub speed: f64,
    pub track: TrackRow,
}

pub fn history(c: &Connection, limit: i64, offset: i64) -> AppResult<Vec<HistoryEntry>> {
    let sql = format!(
        "SELECT h.id, h.played_at, h.seconds, h.speed, {TRACK_COLS} FROM playback_history h
         JOIN tracks t ON t.id = h.track_id
         LEFT JOIN artists ar ON ar.id = t.artist_id
         LEFT JOIN albums al ON al.id = t.album_id
         LEFT JOIN track_features tf ON tf.track_id = t.id
         LEFT JOIN favourites f ON f.track_id = t.id
         ORDER BY h.played_at DESC, h.id DESC LIMIT ? OFFSET ?"
    );
    let mut st = c.prepare_cached(&sql)?;
    let rows = st
        .query_map(params![limit.clamp(1, 1000), offset.max(0)], |r| {
            let track = track_at(r, 4)?;
            Ok(HistoryEntry { id: r.get(0)?, played_at: r.get(1)?, seconds: r.get(2)?, speed: r.get(3)?, track })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[cfg(test)]
pub fn record_play(c: &Connection, track_id: i64, seconds: f64, speed: f64) -> AppResult<()> {
    record_play_with(c, track_id, seconds, speed, None)
}

/// Record a play, with the Audio Pack that was on (if any).
pub fn record_play_with(c: &Connection, track_id: i64, seconds: f64, speed: f64, pack: Option<&str>) -> AppResult<()> {
    let t = now();
    c.execute(
        "INSERT INTO playback_history(track_id, played_at, seconds, speed, pack) VALUES (?,?,?,?,?)",
        params![track_id, t, seconds, speed, pack],
    )?;
    c.execute(
        "UPDATE tracks SET play_count = play_count + 1, last_played = ? WHERE id = ?",
        params![t, track_id],
    )?;
    Ok(())
}

pub fn clear_history(c: &Connection) -> AppResult<()> {
    c.execute("DELETE FROM playback_history", [])?;
    Ok(())
}

// ------------------------------------------------------------- favourites

pub fn set_favourite(c: &Connection, track_id: i64, on: bool) -> AppResult<()> {
    if on {
        c.execute(
            "INSERT OR IGNORE INTO favourites(track_id, added_at) VALUES (?, ?)",
            params![track_id, now()],
        )?;
    } else {
        c.execute("DELETE FROM favourites WHERE track_id = ?", [track_id])?;
    }
    Ok(())
}

// --------------------------------------------------------------- browsing

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistRow {
    pub id: i64,
    pub name: String,
    pub track_count: i64,
    pub artwork: Option<String>,
}

pub fn artists(c: &Connection) -> AppResult<Vec<ArtistRow>> {
    let mut st = c.prepare_cached(
        "SELECT ar.id, ar.name, COUNT(t.id),
                (SELECT COALESCE(t2.artwork, al2.artwork) FROM tracks t2 LEFT JOIN albums al2 ON al2.id = t2.album_id
                  WHERE t2.artist_id = ar.id AND COALESCE(t2.artwork, al2.artwork) IS NOT NULL LIMIT 1)
         FROM artists ar JOIN tracks t ON t.artist_id = ar.id AND t.source = 'local'
         GROUP BY ar.id ORDER BY ar.name COLLATE NOCASE",
    )?;
    let rows = st
        .query_map([], |r| Ok(ArtistRow { id: r.get(0)?, name: r.get(1)?, track_count: r.get(2)?, artwork: r.get(3)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumRow {
    pub id: i64,
    pub title: String,
    pub artist: Option<String>,
    pub year: Option<i64>,
    pub artwork: Option<String>,
    pub track_count: i64,
}

pub fn albums(c: &Connection) -> AppResult<Vec<AlbumRow>> {
    let mut st = c.prepare_cached(
        "SELECT al.id, al.title, ar.name, al.year, al.artwork, COUNT(t.id)
         FROM albums al JOIN tracks t ON t.album_id = al.id
         LEFT JOIN artists ar ON ar.id = al.artist_id
         GROUP BY al.id ORDER BY al.title COLLATE NOCASE",
    )?;
    let rows = st
        .query_map([], |r| {
            Ok(AlbumRow {
                id: r.get(0)?,
                title: r.get(1)?,
                artist: r.get(2)?,
                year: r.get(3)?,
                artwork: r.get(4)?,
                track_count: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[derive(Serialize)]
pub struct GenreRow {
    pub genre: String,
    pub count: i64,
}

pub fn genres(c: &Connection) -> AppResult<Vec<GenreRow>> {
    let mut st = c.prepare_cached(
        "SELECT genre, COUNT(*) FROM tracks WHERE genre IS NOT NULL AND genre != '' AND source = 'local'
         GROUP BY genre COLLATE NOCASE ORDER BY COUNT(*) DESC, genre",
    )?;
    let rows = st
        .query_map([], |r| Ok(GenreRow { genre: r.get(0)?, count: r.get(1)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub tracks: i64,
    pub artists: i64,
    pub albums: i64,
    pub duration: f64,
    pub folders: i64,
    pub favourites: i64,
    pub playlists: i64,
}

pub fn stats(c: &Connection) -> AppResult<Stats> {
    Ok(c.query_row(
        "SELECT (SELECT COUNT(*) FROM tracks WHERE source='local'),
                (SELECT COUNT(DISTINCT artist_id) FROM tracks WHERE source='local'),
                (SELECT COUNT(DISTINCT album_id) FROM tracks WHERE source='local'),
                (SELECT COALESCE(SUM(duration),0) FROM tracks WHERE source='local'),
                (SELECT COUNT(*) FROM imported_folders),
                (SELECT COUNT(*) FROM favourites),
                (SELECT COUNT(*) FROM playlists)",
        [],
        |r| {
            Ok(Stats {
                tracks: r.get(0)?,
                artists: r.get(1)?,
                albums: r.get(2)?,
                duration: r.get(3)?,
                folders: r.get(4)?,
                favourites: r.get(5)?,
                playlists: r.get(6)?,
            })
        },
    )?)
}

// -------------------------------------------------------------- playlists

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistRow {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub pinned: bool,
    pub track_count: i64,
    pub duration: f64,
    pub artworks: Vec<String>,
    pub updated_at: i64,
    /// Smart playlist rules (None for normal playlists).
    pub rules: Option<serde_json::Value>,
}

pub fn playlists(c: &Connection) -> AppResult<Vec<PlaylistRow>> {
    let mut st = c.prepare_cached(
        "SELECT p.id, p.name, p.description, p.pinned, COUNT(pt.id), COALESCE(SUM(t.duration),0), p.updated_at, p.rules
         FROM playlists p LEFT JOIN playlist_tracks pt ON pt.playlist_id = p.id
         LEFT JOIN tracks t ON t.id = pt.track_id
         GROUP BY p.id ORDER BY p.pinned DESC, p.updated_at DESC",
    )?;
    let mut rows = st
        .query_map([], |r| {
            Ok(PlaylistRow {
                id: r.get(0)?,
                name: r.get(1)?,
                description: r.get(2)?,
                pinned: r.get(3)?,
                track_count: r.get(4)?,
                duration: r.get(5)?,
                artworks: vec![],
                updated_at: r.get(6)?,
                rules: r.get::<_, Option<String>>(7)?.and_then(|s| serde_json::from_str(&s).ok()),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut art = c.prepare_cached(
        "SELECT DISTINCT COALESCE(t.artwork, al.artwork) FROM playlist_tracks pt JOIN tracks t ON t.id = pt.track_id
         LEFT JOIN albums al ON al.id = t.album_id
         WHERE pt.playlist_id = ? AND COALESCE(t.artwork, al.artwork) IS NOT NULL ORDER BY pt.position LIMIT 4",
    )?;
    for p in rows.iter_mut() {
        if let Some(rules) = p.rules.clone().and_then(|r| serde_json::from_value::<crate::smart::Rules>(r).ok()) {
            let t = crate::smart::tracks(c, &rules).unwrap_or_default();
            p.track_count = t.len() as i64;
            p.duration = t.iter().map(|x| x.duration).sum();
            let mut arts: Vec<String> = vec![];
            for a in t.iter().filter_map(|x| x.artwork.clone()) {
                if !arts.contains(&a) {
                    arts.push(a);
                }
                if arts.len() == 4 {
                    break;
                }
            }
            p.artworks = arts;
            continue;
        }
        p.artworks = art.query_map([p.id], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
    }
    Ok(rows)
}

pub fn create_playlist(c: &Connection, name: &str, description: Option<&str>) -> AppResult<i64> {
    let t = now();
    c.execute(
        "INSERT INTO playlists(name, description, created_at, updated_at) VALUES (?,?,?,?)",
        params![name.trim(), description, t, t],
    )?;
    Ok(c.last_insert_rowid())
}

pub fn update_playlist(c: &Connection, id: i64, name: Option<&str>, description: Option<&str>, pinned: Option<bool>) -> AppResult<()> {
    if let Some(n) = name {
        c.execute("UPDATE playlists SET name = ? WHERE id = ?", params![n.trim(), id])?;
    }
    if let Some(d) = description {
        c.execute("UPDATE playlists SET description = ? WHERE id = ?", params![d, id])?;
    }
    if let Some(p) = pinned {
        c.execute("UPDATE playlists SET pinned = ? WHERE id = ?", params![p, id])?;
    }
    c.execute("UPDATE playlists SET updated_at = ? WHERE id = ?", params![now(), id])?;
    Ok(())
}

pub fn delete_playlist(c: &Connection, id: i64) -> AppResult<()> {
    c.execute("DELETE FROM playlists WHERE id = ?", [id])?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistEntry {
    pub entry_id: i64,
    pub position: i64,
    pub track: TrackRow,
}

/// Set (or clear) a playlist's smart rules.
pub fn set_playlist_rules(c: &Connection, id: i64, rules: Option<&crate::smart::Rules>) -> AppResult<()> {
    let json = rules.map(|r| serde_json::to_string(r).unwrap_or_default());
    c.execute("UPDATE playlists SET rules = ?, updated_at = ? WHERE id = ?", params![json, now(), id])?;
    Ok(())
}

pub fn playlist_tracks(c: &Connection, id: i64) -> AppResult<Vec<PlaylistEntry>> {
    let rules: Option<String> = c.query_row("SELECT rules FROM playlists WHERE id = ?", [id], |r| r.get(0)).optional()?.flatten();
    if let Some(r) = rules.and_then(|s| serde_json::from_str::<crate::smart::Rules>(&s).ok()) {
        return Ok(crate::smart::tracks(c, &r)?
            .into_iter()
            .enumerate()
            .map(|(i, track)| PlaylistEntry { entry_id: -(i as i64) - 1, position: i as i64, track })
            .collect());
    }
    let mut st = c.prepare_cached("SELECT id, position, track_id FROM playlist_tracks WHERE playlist_id = ? ORDER BY position")?;
    let entries: Vec<(i64, i64, i64)> = st
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut one = c.prepare_cached(&format!("SELECT {TRACK_COLS} {TRACK_FROM} WHERE t.id = ?"))?;
    let mut out = Vec::with_capacity(entries.len());
    for (entry_id, position, tid) in entries {
        if let Some(track) = one.query_row([tid], track_from_row).optional()? {
            out.push(PlaylistEntry { entry_id, position, track });
        }
    }
    Ok(out)
}

pub fn add_to_playlist(c: &Connection, id: i64, track_ids: &[i64]) -> AppResult<usize> {
    let tx = c.unchecked_transaction()?;
    let mut pos: i64 = tx.query_row(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM playlist_tracks WHERE playlist_id = ?",
        [id],
        |r| r.get(0),
    )?;
    let t = now();
    {
        let mut ins = tx.prepare_cached("INSERT INTO playlist_tracks(playlist_id, track_id, position, added_at) VALUES (?,?,?,?)")?;
        for tid in track_ids {
            ins.execute(params![id, tid, pos, t])?;
            pos += 1;
        }
    }
    tx.execute("UPDATE playlists SET updated_at = ? WHERE id = ?", params![t, id])?;
    tx.commit()?;
    Ok(track_ids.len())
}

fn renumber(c: &Connection, id: i64, order: &[i64]) -> AppResult<()> {
    let mut up = c.prepare_cached("UPDATE playlist_tracks SET position = ? WHERE id = ?")?;
    for (i, eid) in order.iter().enumerate() {
        up.execute(params![i as i64, eid])?;
    }
    c.execute("UPDATE playlists SET updated_at = ? WHERE id = ?", params![now(), id])?;
    Ok(())
}

fn entry_ids(c: &Connection, id: i64) -> AppResult<Vec<i64>> {
    let mut st = c.prepare_cached("SELECT id FROM playlist_tracks WHERE playlist_id = ? ORDER BY position")?;
    let ids = st.query_map([id], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>()?;
    Ok(ids)
}

pub fn remove_from_playlist(c: &Connection, id: i64, entry_ids_to_remove: &[i64]) -> AppResult<()> {
    let tx = c.unchecked_transaction()?;
    for e in entry_ids_to_remove {
        tx.execute("DELETE FROM playlist_tracks WHERE id = ? AND playlist_id = ?", params![e, id])?;
    }
    let order = entry_ids(&tx, id)?;
    renumber(&tx, id, &order)?;
    tx.commit()?;
    Ok(())
}

/// For each playlist holding any of `track_ids`: how many of those tracks it holds.
pub fn playlist_membership(c: &Connection, track_ids: &[i64]) -> AppResult<Vec<(i64, i64)>> {
    if track_ids.is_empty() {
        return Ok(vec![]);
    }
    let marks = vec!["?"; track_ids.len()].join(",");
    let mut st = c.prepare(&format!(
        "SELECT playlist_id, COUNT(DISTINCT track_id) FROM playlist_tracks WHERE track_id IN ({marks}) GROUP BY playlist_id"
    ))?;
    let rows = st
        .query_map(rusqlite::params_from_iter(track_ids.iter()), |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Make every track in `track_ids` be in (or out of) playlist `id`. Adding skips tracks already
/// there, so toggling a playlist on never creates duplicates.
pub fn set_playlist_membership(c: &Connection, id: i64, track_ids: &[i64], on: bool) -> AppResult<()> {
    if on {
        let mut have = c.prepare_cached("SELECT 1 FROM playlist_tracks WHERE playlist_id = ? AND track_id = ? LIMIT 1")?;
        let missing: Vec<i64> = track_ids.iter().copied().filter(|t| !have.exists(params![id, t]).unwrap_or(false)).collect();
        drop(have);
        if !missing.is_empty() {
            add_to_playlist(c, id, &missing)?;
        }
        return Ok(());
    }
    let tx = c.unchecked_transaction()?;
    for t in track_ids {
        tx.execute("DELETE FROM playlist_tracks WHERE playlist_id = ? AND track_id = ?", params![id, t])?;
    }
    let order = entry_ids(&tx, id)?;
    renumber(&tx, id, &order)?;
    tx.commit()?;
    Ok(())
}

pub fn move_in_playlist(c: &Connection, id: i64, from: usize, to: usize) -> AppResult<()> {
    let tx = c.unchecked_transaction()?;
    let mut order = entry_ids(&tx, id)?;
    if from < order.len() && to < order.len() {
        let e = order.remove(from);
        order.insert(to, e);
        renumber(&tx, id, &order)?;
    }
    tx.commit()?;
    Ok(())
}

/// Permanently re-order a playlist by a column.
pub fn sort_playlist(c: &Connection, id: i64, by: &str, desc: bool) -> AppResult<()> {
    let col = match by {
        "artist" => "ar.name COLLATE NOCASE",
        "album" => "al.title COLLATE NOCASE, t.track_no",
        "duration" => "t.duration",
        "added" => "pt.added_at",
        "plays" => "t.play_count",
        _ => "t.title COLLATE NOCASE",
    };
    let dir = if desc { "DESC" } else { "ASC" };
    let tx = c.unchecked_transaction()?;
    let order: Vec<i64> = {
        let mut st = tx.prepare(&format!(
            "SELECT pt.id FROM playlist_tracks pt JOIN tracks t ON t.id = pt.track_id
             LEFT JOIN artists ar ON ar.id = t.artist_id LEFT JOIN albums al ON al.id = t.album_id
             WHERE pt.playlist_id = ? ORDER BY {col} {dir}, pt.position"
        ))?;
        let v = st.query_map([id], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>()?;
        v
    };
    renumber(&tx, id, &order)?;
    tx.commit()?;
    Ok(())
}

// --------------------------------------------------------------- settings

pub fn settings_all(c: &Connection) -> AppResult<serde_json::Map<String, serde_json::Value>> {
    let mut st = c.prepare_cached("SELECT key, value FROM user_settings")?;
    let mut m = serde_json::Map::new();
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (k, v) = row?;
        m.insert(k, serde_json::from_str(&v).unwrap_or(serde_json::Value::Null));
    }
    Ok(m)
}

pub fn setting_get(c: &Connection, key: &str) -> AppResult<Option<serde_json::Value>> {
    let v: Option<String> = c
        .query_row("SELECT value FROM user_settings WHERE key = ?", [key], |r| r.get(0))
        .optional()?;
    Ok(v.and_then(|s| serde_json::from_str(&s).ok()))
}

pub fn setting_set(c: &Connection, key: &str, value: &serde_json::Value) -> AppResult<()> {
    c.execute(
        "INSERT INTO user_settings(key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value.to_string()],
    )?;
    Ok(())
}

// ------------------------------------------------------------ write paths

pub struct NewTrack {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<i64>,
    pub track_no: Option<i64>,
    pub disc_no: Option<i64>,
    pub duration: f64,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub channels: Option<i64>,
    pub size: i64,
    pub mtime: i64,
    pub hash: String,
    pub artwork: Option<String>,
    pub folder_id: Option<i64>,
}

pub fn artist_id(c: &Connection, name: Option<&str>) -> AppResult<Option<i64>> {
    let Some(n) = name.map(str::trim).filter(|s| !s.is_empty()) else { return Ok(None) };
    c.execute("INSERT OR IGNORE INTO artists(name) VALUES (?)", [n])?;
    Ok(Some(c.query_row("SELECT id FROM artists WHERE name = ?", [n], |r| r.get(0))?))
}

pub fn album_id(c: &Connection, title: Option<&str>, artist: Option<i64>, year: Option<i64>, artwork: Option<&str>) -> AppResult<Option<i64>> {
    let Some(t) = title.map(str::trim).filter(|s| !s.is_empty()) else { return Ok(None) };
    c.execute(
        "INSERT OR IGNORE INTO albums(title, artist_id, year, artwork) VALUES (?,?,?,?)",
        params![t, artist, year, artwork],
    )?;
    let id: i64 = c.query_row(
        "SELECT id FROM albums WHERE title = ? AND artist_id IS ?",
        params![t, artist],
        |r| r.get(0),
    )?;
    if artwork.is_some() {
        c.execute("UPDATE albums SET artwork = COALESCE(artwork, ?) WHERE id = ?", params![artwork, id])?;
    }
    Ok(Some(id))
}

fn fts_sync(c: &Connection, id: i64) -> AppResult<()> {
    c.execute("DELETE FROM tracks_fts WHERE rowid = ?", [id])?;
    c.execute(
        "INSERT INTO tracks_fts(rowid, title, artist, album, genre)
         SELECT t.id, t.title, COALESCE(ar.name,'') || ' ' || COALESCE(t.sc_user,''), COALESCE(al.title,''), COALESCE(t.genre,'')
         FROM tracks t LEFT JOIN artists ar ON ar.id = t.artist_id LEFT JOIN albums al ON al.id = t.album_id WHERE t.id = ?",
        [id],
    )?;
    Ok(())
}

/// Insert or update a local track. Returns (id, was_new).
pub fn upsert_local(c: &Connection, t: &NewTrack) -> AppResult<(i64, bool)> {
    let artist = artist_id(c, t.artist.as_deref())?;
    let album_artist = match t.album_artist.as_deref() {
        Some(a) if !a.trim().is_empty() => artist_id(c, Some(a))?,
        _ => artist,
    };
    let album = album_id(c, t.album.as_deref(), album_artist, t.year, t.artwork.as_deref())?;
    let found: Option<(i64, bool)> = c.query_row("SELECT id, edited FROM tracks WHERE path = ?", [&t.path], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let existing = found.map(|(id, _)| id);
    let id = if let Some((id, true)) = found {
        // Names, genre and cover corrected in the app win over what the file says.
        c.execute(
            "UPDATE tracks SET duration = CASE WHEN ?1 > 0 THEN ?1 ELSE duration END, bitrate=?2, sample_rate=?3, channels=?4, size=?5, mtime=?6, hash=?7,
             artwork=COALESCE(artwork, ?8), folder_id=COALESCE(?9, folder_id) WHERE id=?10",
            params![t.duration, t.bitrate, t.sample_rate, t.channels, t.size, t.mtime, t.hash, t.artwork, t.folder_id, id],
        )?;
        id
    } else if let Some(id) = existing {
        c.execute(
            "UPDATE tracks SET title=?, artist_id=?, album_id=?, album_artist=?, genre=?, year=?, track_no=?, disc_no=?,
             duration=?, bitrate=?, sample_rate=?, channels=?, size=?, mtime=?, hash=?, artwork=?, folder_id=COALESCE(?, folder_id)
             WHERE id=?",
            params![t.title, artist, album, t.album_artist, t.genre, t.year, t.track_no, t.disc_no, t.duration, t.bitrate,
                    t.sample_rate, t.channels, t.size, t.mtime, t.hash, t.artwork, t.folder_id, id],
        )?;
        id
    } else {
        c.execute(
            "INSERT INTO tracks(source, path, title, artist_id, album_id, album_artist, genre, year, track_no, disc_no,
             duration, bitrate, sample_rate, channels, size, mtime, hash, artwork, added_at, folder_id)
             VALUES ('local',?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![t.path, t.title, artist, album, t.album_artist, t.genre, t.year, t.track_no, t.disc_no, t.duration,
                    t.bitrate, t.sample_rate, t.channels, t.size, t.mtime, t.hash, t.artwork, now(), t.folder_id],
        )?;
        c.last_insert_rowid()
    };
    fts_sync(c, id)?;
    Ok((id, existing.is_none()))
}

/// (size, mtime) for an already-indexed path, used to skip unchanged files during rescans.
pub fn file_stamp(c: &Connection, path: &str) -> AppResult<Option<(i64, i64)>> {
    Ok(c.query_row("SELECT size, mtime FROM tracks WHERE path = ?", [path], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?)
}

pub struct ScTrack<'a> {
    pub urn: &'a str,
    pub title: &'a str,
    pub user: &'a str,
    pub user_url: Option<&'a str>,
    pub permalink: Option<&'a str>,
    pub artwork: Option<&'a str>,
    pub genre: Option<&'a str>,
    pub duration: f64,
    pub license: Option<&'a str>,
    pub access: Option<&'a str>,
}

/// Remember a SoundCloud track so it can be favourited, queued, added to playlists and shown in history.
pub fn upsert_soundcloud(c: &Connection, s: &ScTrack) -> AppResult<i64> {
    let existing: Option<i64> = c.query_row("SELECT id FROM tracks WHERE sc_urn = ?", [s.urn], |r| r.get(0)).optional()?;
    let id = if let Some(id) = existing {
        c.execute(
            "UPDATE tracks SET title=?, sc_user=?, sc_user_url=?, sc_permalink=?, artwork=?, genre=?, duration=?, sc_license=?, sc_access=? WHERE id=?",
            params![s.title, s.user, s.user_url, s.permalink, s.artwork, s.genre, s.duration, s.license, s.access, id],
        )?;
        id
    } else {
        c.execute(
            "INSERT INTO tracks(source, title, sc_urn, sc_user, sc_user_url, sc_permalink, artwork, genre, duration, sc_license, sc_access, added_at)
             VALUES ('soundcloud',?,?,?,?,?,?,?,?,?,?,?)",
            params![s.title, s.urn, s.user, s.user_url, s.permalink, s.artwork, s.genre, s.duration, s.license, s.access, now()],
        )?;
        c.last_insert_rowid()
    };
    fts_sync(c, id)?;
    Ok(id)
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackEdit {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub year: Option<i64>,
    pub track_no: Option<i64>,
}

pub fn edit_track(c: &Connection, id: i64, e: &TrackEdit) -> AppResult<()> {
    let tx = c.unchecked_transaction()?;
    if let Some(t) = e.title.as_deref().filter(|s| !s.trim().is_empty()) {
        tx.execute("UPDATE tracks SET title = ? WHERE id = ?", params![t.trim(), id])?;
    }
    if let Some(a) = &e.artist {
        let aid = artist_id(&tx, Some(a))?;
        tx.execute("UPDATE tracks SET artist_id = ? WHERE id = ?", params![aid, id])?;
    }
    if let Some(al) = &e.album {
        let aid: Option<i64> = tx.query_row("SELECT artist_id FROM tracks WHERE id = ?", [id], |r| r.get(0))?;
        let alid = album_id(&tx, Some(al), aid, e.year, None)?;
        tx.execute("UPDATE tracks SET album_id = ? WHERE id = ?", params![alid, id])?;
    }
    if let Some(g) = &e.genre {
        tx.execute("UPDATE tracks SET genre = NULLIF(TRIM(?), '') WHERE id = ?", params![g, id])?;
    }
    if e.year.is_some() {
        tx.execute("UPDATE tracks SET year = ? WHERE id = ?", params![e.year, id])?;
    }
    if e.track_no.is_some() {
        tx.execute("UPDATE tracks SET track_no = ? WHERE id = ?", params![e.track_no, id])?;
    }
    tx.execute("UPDATE tracks SET edited = 1 WHERE id = ?", [id])?;
    fts_sync(&tx, id)?;
    tx.commit()?;
    Ok(())
}

pub fn set_artwork(c: &Connection, id: i64, path: &str) -> AppResult<()> {
    c.execute("UPDATE tracks SET artwork = ?, edited = 1 WHERE id = ?", params![path, id])?;
    Ok(())
}

pub fn remove_tracks(c: &Connection, ids: &[i64]) -> AppResult<()> {
    let tx = c.unchecked_transaction()?;
    for id in ids {
        tx.execute("DELETE FROM tracks_fts WHERE rowid = ?", [id])?;
        // Its merged copies may take its place at the next scan.
        tx.execute("DELETE FROM hidden_files WHERE kept_id = ?", [id])?;
        tx.execute("DELETE FROM tracks WHERE id = ?", [id])?;
    }
    tx.execute_batch(
        "DELETE FROM albums WHERE id NOT IN (SELECT DISTINCT album_id FROM tracks WHERE album_id IS NOT NULL);
         DELETE FROM artists WHERE id NOT IN (SELECT DISTINCT artist_id FROM tracks WHERE artist_id IS NOT NULL)
            AND id NOT IN (SELECT DISTINCT artist_id FROM albums WHERE artist_id IS NOT NULL);",
    )?;
    tx.commit()?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    /// Byte-for-byte copies, rather than the same song in different files.
    pub identical: bool,
    /// The copy worth keeping comes first.
    pub tracks: Vec<TrackRow>,
}

/// How good a copy is: lossless before lossy, then bitrate, then real treble.
fn copy_rank(t: &TrackRow) -> (bool, i64, i64, bool, std::cmp::Reverse<i64>) {
    let ext = t.path.as_deref().and_then(|p| p.rsplit('.').next()).unwrap_or("").to_ascii_lowercase();
    let lossless = matches!(ext.as_str(), "flac" | "wav" | "aiff" | "aif" | "alac");
    (lossless, if lossless { 0 } else { t.bitrate.unwrap_or(0) / 32 }, t.cutoff.unwrap_or(0.0) as i64 / 1000, t.artwork.is_some(), std::cmp::Reverse(t.added_at))
}

/// Copies of the same song: identical files, or the same title and artist at the same length.
pub fn duplicates(c: &Connection) -> AppResult<Vec<DuplicateGroup>> {
    let mut st = c.prepare(&format!("SELECT {TRACK_COLS}, t.hash {TRACK_FROM} WHERE t.source = 'local' ORDER BY t.id"))?;
    let rows = st.query_map([], |r| Ok((track_at(r, 0)?, r.get::<_, Option<String>>(26)?)))?.collect::<Result<Vec<_>, _>>()?;
    let mut groups: Vec<Vec<(TrackRow, Option<String>)>> = vec![];
    let mut by_hash: std::collections::HashMap<String, usize> = Default::default();
    let mut by_name: std::collections::HashMap<(String, String), Vec<usize>> = Default::default();
    for (t, hash) in rows {
        let name = crate::names::identity(&t.title, t.artist.as_deref());
        // Without an artist only a distinctive title at exactly the same length counts.
        let slack = if name.1.is_empty() { 0.3 } else { 2.0 };
        let named = (name.0.chars().count() > if name.1.is_empty() { 5 } else { 0 }).then_some(());
        let at = hash.as_ref().and_then(|h| by_hash.get(h).copied()).or_else(|| {
            named?;
            by_name.get(&name)?.iter().copied().find(|g| t.duration > 0.0 && (groups[*g][0].0.duration - t.duration).abs() <= slack)
        });
        let g = at.unwrap_or_else(|| {
            groups.push(vec![]);
            groups.len() - 1
        });
        if let Some(h) = &hash {
            by_hash.entry(h.clone()).or_insert(g);
        }
        let same = by_name.entry(name).or_default();
        if !same.contains(&g) {
            same.push(g);
        }
        groups[g].push((t, hash));
    }
    Ok(groups
        .into_iter()
        .filter(|g| g.len() > 1)
        .map(|mut g| {
            let identical = g[0].1.is_some() && g.iter().all(|x| x.1 == g[0].1);
            g.sort_by(|a, b| copy_rank(&b.0).cmp(&copy_rank(&a.0)));
            DuplicateGroup { identical, tracks: g.into_iter().map(|x| x.0).collect() }
        })
        .collect())
}

/// Fold copies into one entry: plays, history, playlists, favourite and remembered sound move to
/// `keep`. The other files stay on disk but no longer show up in the library.
pub fn merge_tracks(c: &Connection, keep: i64, others: &[i64]) -> AppResult<usize> {
    let tx = c.unchecked_transaction()?;
    let mut done = vec![];
    for &id in others.iter().filter(|i| **i != keep) {
        let Some((plays, skips, last, path, art)) = tx
            .query_row("SELECT play_count, skips, last_played, path, artwork FROM tracks WHERE id = ? AND source = 'local'", [id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?))
            })
            .optional()?
        else {
            continue;
        };
        tx.execute(
            "UPDATE tracks SET play_count = play_count + ?, skips = skips + ?, last_played = NULLIF(MAX(COALESCE(last_played, 0), COALESCE(?, 0)), 0),
             artwork = COALESCE(artwork, ?) WHERE id = ?",
            params![plays, skips, last, art, keep],
        )?;
        tx.execute("UPDATE playback_history SET track_id = ? WHERE track_id = ?", params![keep, id])?;
        // A playlist holding both keeps one of them.
        tx.execute("DELETE FROM playlist_tracks WHERE track_id = ?1 AND playlist_id IN (SELECT playlist_id FROM playlist_tracks WHERE track_id = ?2)", params![id, keep])?;
        tx.execute("UPDATE playlist_tracks SET track_id = ? WHERE track_id = ?", params![keep, id])?;
        tx.execute("UPDATE OR IGNORE favourites SET track_id = ? WHERE track_id = ?", params![keep, id])?;
        tx.execute("UPDATE hidden_files SET kept_id = ? WHERE kept_id = ?", params![keep, id])?;
        tx.execute("UPDATE OR IGNORE song_sound SET track_id = ? WHERE track_id = ?", params![keep, id])?;
        if let Some(p) = path {
            tx.execute("INSERT OR REPLACE INTO hidden_files(path, kept_id, hidden_at) VALUES (?,?,?)", params![p, keep, now()])?;
        }
        done.push(id);
    }
    let lists: Vec<i64> = {
        let mut st = tx.prepare("SELECT DISTINCT playlist_id FROM playlist_tracks WHERE track_id = ?")?;
        let v = st.query_map([keep], |r| r.get(0))?.collect::<Result<_, _>>()?;
        v
    };
    for p in lists {
        let order = entry_ids(&tx, p)?;
        renumber(&tx, p, &order)?;
    }
    tx.commit()?;
    remove_tracks(c, &done)?;
    Ok(done.len())
}

/// Is this file a merged copy that should stay out of the library?
pub fn is_hidden(c: &Connection, path: &str) -> bool {
    c.query_row("SELECT 1 FROM hidden_files WHERE path = ?", [path], |_| Ok(())).optional().ok().flatten().is_some()
}

pub fn hidden_count(c: &Connection) -> AppResult<i64> {
    Ok(c.query_row("SELECT COUNT(*) FROM hidden_files", [], |r| r.get(0))?)
}

/// Let merged copies back in (the next scan finds them).
pub fn unhide_all(c: &Connection) -> AppResult<usize> {
    Ok(c.execute("DELETE FROM hidden_files", [])?)
}

// --------------------------------------------------------- skips, sounds, features

/// The listener moved on within the first part of the song.
pub fn record_skip(c: &Connection, id: i64) -> AppResult<()> {
    c.execute("UPDATE tracks SET skips = skips + 1 WHERE id = ?", [id])?;
    Ok(())
}

pub fn song_sound(c: &Connection, id: i64) -> AppResult<Option<serde_json::Value>> {
    let v: Option<String> = c.query_row("SELECT sound FROM song_sound WHERE track_id = ?", [id], |r| r.get(0)).optional()?;
    Ok(v.and_then(|s| serde_json::from_str(&s).ok()))
}

pub fn track_hash(c: &Connection, id: i64) -> AppResult<Option<String>> {
    Ok(c.query_row("SELECT hash FROM tracks WHERE id = ?", [id], |r| r.get(0)).optional()?.flatten())
}

pub fn id_at(c: &Connection, path: &str) -> AppResult<Option<i64>> {
    Ok(c.query_row("SELECT id FROM tracks WHERE path = ?", [path], |r| r.get(0)).optional()?)
}

/// A song's remembered main part, unless the file changed since.
pub fn main_part(c: &Connection, id: i64, hash: Option<&str>, secs: f64) -> AppResult<Option<(f64, f64)>> {
    Ok(c.query_row("SELECT start, stop FROM main_parts WHERE track_id = ? AND secs = ? AND hash IS ?", params![id, secs.round() as i64, hash], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
}

pub fn set_main_part(c: &Connection, id: i64, hash: Option<&str>, secs: f64, (start, stop): (f64, f64)) -> AppResult<()> {
    c.execute("INSERT OR REPLACE INTO main_parts(track_id, secs, hash, start, stop) VALUES (?,?,?,?,?)", params![id, secs.round() as i64, hash, start, stop])?;
    Ok(())
}

pub fn set_song_sound(c: &Connection, id: i64, sound: Option<&serde_json::Value>) -> AppResult<()> {
    match sound {
        Some(v) => c.execute(
            "INSERT INTO song_sound(track_id, sound, updated_at) VALUES (?,?,?) ON CONFLICT(track_id) DO UPDATE SET sound = excluded.sound, updated_at = excluded.updated_at",
            params![id, v.to_string(), now()],
        )?,
        None => c.execute("DELETE FROM song_sound WHERE track_id = ?", [id])?,
    };
    Ok(())
}

pub fn clear_song_sounds(c: &Connection) -> AppResult<usize> {
    Ok(c.execute("DELETE FROM song_sound", [])?)
}

/// Local songs whose sound hasn't been analysed (or whose file changed since), newest plays first.
pub fn features_pending(c: &Connection, limit: i64) -> AppResult<Vec<(i64, String, Option<String>)>> {
    let mut st = c.prepare_cached(
        "SELECT t.id, t.path, t.hash FROM tracks t LEFT JOIN track_features f ON f.track_id = t.id
         WHERE t.source = 'local' AND t.path IS NOT NULL AND (f.track_id IS NULL OR f.hash IS NOT t.hash)
         ORDER BY t.last_played DESC NULLS LAST, t.id LIMIT ?",
    )?;
    let rows = st.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    Ok(rows)
}

pub fn features_store(c: &Connection, id: i64, hash: Option<&str>, f: Option<&sonora_engine::features::Features>) -> AppResult<()> {
    c.execute(
        "INSERT INTO track_features(track_id, hash, bpm, key, energy, brightness, cutoff, analysed_at) VALUES (?,?,?,?,?,?,?,?)
         ON CONFLICT(track_id) DO UPDATE SET hash=excluded.hash, bpm=excluded.bpm, key=excluded.key, energy=excluded.energy,
            brightness=excluded.brightness, cutoff=excluded.cutoff, analysed_at=excluded.analysed_at",
        params![id, hash, f.and_then(|f| f.bpm), f.and_then(|f| f.key), f.map(|f| f.energy), f.map(|f| f.brightness), f.map(|f| f.cutoff_hz), now()],
    )?;
    // Some files don't state their length: now it is known.
    if let Some(f) = f {
        c.execute("UPDATE tracks SET duration = ? WHERE id = ? AND duration < 0.5", params![f.duration, id])?;
    }
    Ok(())
}

/// (analysed, all) local songs.
pub fn features_progress(c: &Connection) -> AppResult<(i64, i64)> {
    Ok(c.query_row(
        "SELECT (SELECT COUNT(*) FROM tracks t JOIN track_features f ON f.track_id = t.id AND f.hash IS t.hash WHERE t.source = 'local'),
                (SELECT COUNT(*) FROM tracks WHERE source = 'local' AND path IS NOT NULL)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

// ---------------------------------------------------------------- folders

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderRow {
    pub id: i64,
    pub path: String,
    pub added_at: i64,
    pub last_scan: Option<i64>,
    pub track_count: i64,
}

pub fn folders(c: &Connection) -> AppResult<Vec<FolderRow>> {
    let mut st = c.prepare_cached(
        "SELECT f.id, f.path, f.added_at, f.last_scan, (SELECT COUNT(*) FROM tracks t WHERE t.folder_id = f.id)
         FROM imported_folders f ORDER BY f.path",
    )?;
    let rows = st
        .query_map([], |r| {
            Ok(FolderRow { id: r.get(0)?, path: r.get(1)?, added_at: r.get(2)?, last_scan: r.get(3)?, track_count: r.get(4)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn add_folder(c: &Connection, path: &str) -> AppResult<i64> {
    c.execute("INSERT OR IGNORE INTO imported_folders(path, added_at) VALUES (?, ?)", params![path, now()])?;
    Ok(c.query_row("SELECT id FROM imported_folders WHERE path = ?", [path], |r| r.get(0))?)
}

pub fn remove_folder(c: &Connection, id: i64, remove_tracks_too: bool) -> AppResult<()> {
    if remove_tracks_too {
        let ids: Vec<i64> = {
            let mut st = c.prepare("SELECT id FROM tracks WHERE folder_id = ?")?;
            let v = st.query_map([id], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?;
            v
        };
        remove_tracks(c, &ids)?;
    }
    c.execute("DELETE FROM imported_folders WHERE id = ?", [id])?;
    Ok(())
}

pub fn folder_scanned(c: &Connection, id: i64, count: i64) -> AppResult<()> {
    c.execute(
        "UPDATE imported_folders SET last_scan = ?, track_count = ? WHERE id = ?",
        params![now(), count, id],
    )?;
    Ok(())
}

/// Local tracks whose files no longer exist.
pub fn missing_files(c: &Connection) -> AppResult<Vec<i64>> {
    let mut st = c.prepare("SELECT id, path FROM tracks WHERE source = 'local' AND path IS NOT NULL")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = vec![];
    for r in rows {
        let (id, p) = r?;
        if !Path::new(&p).exists() {
            out.push(id);
        }
    }
    Ok(out)
}

// ------------------------------------------------------------- soundcloud

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ScAccountRow {
    pub user_urn: String,
    pub username: String,
    pub avatar_url: Option<String>,
    pub permalink_url: Option<String>,
    pub connected_at: i64,
}

pub fn sc_account(c: &Connection) -> AppResult<Option<ScAccountRow>> {
    Ok(c.query_row(
        "SELECT user_urn, username, avatar_url, permalink_url, connected_at FROM soundcloud_accounts LIMIT 1",
        [],
        |r| {
            Ok(ScAccountRow {
                user_urn: r.get(0)?,
                username: r.get(1)?,
                avatar_url: r.get(2)?,
                permalink_url: r.get(3)?,
                connected_at: r.get(4)?,
            })
        },
    )
    .optional()?)
}

pub fn sc_account_set(c: &Connection, a: Option<&ScAccountRow>) -> AppResult<()> {
    c.execute("DELETE FROM soundcloud_accounts", [])?;
    if let Some(a) = a {
        c.execute(
            "INSERT INTO soundcloud_accounts(user_urn, username, avatar_url, permalink_url, connected_at) VALUES (?,?,?,?,?)",
            params![a.user_urn, a.username, a.avatar_url, a.permalink_url, a.connected_at],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(path: &str, title: &str, artist: &str, album: &str, genre: &str, dur: f64) -> NewTrack {
        NewTrack {
            path: path.into(),
            title: title.into(),
            artist: Some(artist.into()),
            album: Some(album.into()),
            album_artist: None,
            genre: Some(genre.into()),
            year: Some(2024),
            track_no: Some(1),
            disc_no: None,
            duration: dur,
            bitrate: Some(320),
            sample_rate: Some(44100),
            channels: Some(2),
            size: 1000,
            mtime: 1,
            hash: format!("h-{path}"),
            artwork: None,
            folder_id: None,
        }
    }

    #[test]
    fn loudness_is_tied_to_the_file_and_album_mode_averages_energy() {
        let c = open_memory().unwrap();
        let (a, _) = upsert_local(&c, &track("/a.flac", "One", "X", "Album", "Pop", 200.0)).unwrap();
        let (b, _) = upsert_local(&c, &track("/b.flac", "Two", "X", "Album", "Pop", 200.0)).unwrap();
        assert_eq!(loudness_pending(&c, 10).unwrap().len(), 2);
        assert_eq!(track_loudness(&c, a).unwrap(), None);
        loudness_store(&c, a, Some("h-/a.flac"), Some(-8.0), Some(-0.5)).unwrap();
        assert_eq!(track_loudness(&c, a).unwrap(), Some(-8.0));
        // Half the album measured: album mode falls back to the track.
        assert_eq!(album_loudness(&c, a).unwrap(), Some(-8.0));
        loudness_store(&c, b, Some("h-/b.flac"), Some(-18.0), None).unwrap();
        // Energy mean of -8 and -18 LUFS over equal durations ≈ -10.6 LUFS.
        let al = album_loudness(&c, b).unwrap().unwrap();
        assert!((al + 10.6).abs() < 0.05, "{al}");
        assert_eq!(loudness_progress(&c).unwrap(), (2, 2));
        assert!(loudness_pending(&c, 10).unwrap().is_empty());
        // The file changed: its old measurement no longer counts.
        c.execute("UPDATE tracks SET hash = 'new' WHERE id = ?", [a]).unwrap();
        assert_eq!(track_loudness(&c, a).unwrap(), None);
        assert_eq!(loudness_pending(&c, 10).unwrap().len(), 1);
    }

    #[test]
    fn merging_copies_keeps_plays_playlists_and_favourites() {
        let c = open_memory().unwrap();
        let mut mp3 = track("/a/Hex.mp3", "Hex", "80purppp", "Hex", "Pop", 122.0);
        mp3.bitrate = Some(128);
        let flac = track("/b/Hex.flac", "Hex (Official Audio)", "80purppp", "Hex", "Pop", 122.4);
        let slow = track("/b/Hex slowed.mp3", "Hex (slowed)", "80purppp", "Hex", "Pop", 150.0);
        let long = track("/b/Hex long.mp3", "Hex", "80purppp", "Hex", "Pop", 300.0);
        let ids: Vec<i64> = [&mp3, &flac, &slow, &long].iter().map(|t| upsert_local(&c, t).unwrap().0).collect();
        let d = duplicates(&c).unwrap();
        assert_eq!(d.len(), 1);
        assert!(!d[0].identical);
        assert_eq!(d[0].tracks.iter().map(|t| t.id).collect::<Vec<_>>(), vec![ids[1], ids[0]], "the FLAC is worth keeping");

        record_play(&c, ids[0], 100.0, 0.85).unwrap();
        record_play(&c, ids[1], 100.0, 1.0).unwrap();
        set_favourite(&c, ids[0], true).unwrap();
        set_song_sound(&c, ids[0], Some(&serde_json::json!({"params": {"speed": 0.85}}))).unwrap();
        let both = create_playlist(&c, "Both", None).unwrap();
        add_to_playlist(&c, both, &[ids[0], ids[2], ids[1]]).unwrap();
        let one = create_playlist(&c, "One", None).unwrap();
        add_to_playlist(&c, one, &[ids[0]]).unwrap();

        assert_eq!(merge_tracks(&c, ids[1], &[ids[0], ids[1]]).unwrap(), 1);
        let kept = get_track(&c, ids[1]).unwrap().unwrap();
        assert_eq!((kept.play_count, kept.favourite), (2, true));
        assert!(get_track(&c, ids[0]).unwrap().is_none());
        assert_eq!(history(&c, 10, 0).unwrap().len(), 2);
        assert_eq!(playlist_tracks(&c, both).unwrap().iter().map(|e| (e.position, e.track.id)).collect::<Vec<_>>(), vec![(0, ids[2]), (1, ids[1])]);
        assert_eq!(playlist_tracks(&c, one).unwrap()[0].track.id, ids[1]);
        assert!(song_sound(&c, ids[1]).unwrap().is_some());
        assert!(is_hidden(&c, "/a/Hex.mp3") && !is_hidden(&c, "/b/Hex.flac"));
        assert!(duplicates(&c).unwrap().is_empty());
        // Removing the song lets its copy back in.
        remove_tracks(&c, &[ids[1]]).unwrap();
        assert_eq!(hidden_count(&c).unwrap(), 0);
    }

    #[test]
    fn corrected_details_survive_a_rescan() {
        let c = open_memory().unwrap();
        let t = track("/a.mp3", "messy_KLICKAUD", "Kai", "X", "Pop", 0.0);
        let (id, _) = upsert_local(&c, &t).unwrap();
        edit_track(&c, id, &TrackEdit { title: Some("Messy".into()), genre: Some("Phonk".into()), ..Default::default() }).unwrap();
        features_store(&c, id, Some("h-/a.mp3"), Some(&sonora_engine::features::Features { duration: 95.5, bpm: Some(120.0), key: None, energy: 0.5, brightness: 0.5, cutoff_hz: 16_000.0 })).unwrap();
        upsert_local(&c, &t).unwrap();
        let r = get_track(&c, id).unwrap().unwrap();
        assert_eq!((r.title.as_str(), r.genre.as_deref(), r.duration, r.bpm, r.cutoff), ("Messy", Some("Phonk"), 95.5, Some(120.0), Some(16_000.0)));
        assert!(features_pending(&c, 5).unwrap().is_empty());
        assert_eq!(features_progress(&c).unwrap(), (1, 1));
    }

    #[test]
    fn upgrading_clears_empty_genres_and_the_old_name() {
        let c = Connection::open_in_memory().unwrap();
        for m in &MIGRATIONS[..5] {
            c.execute_batch(m).unwrap();
        }
        c.execute_batch("PRAGMA user_version = 5; INSERT INTO artists(id, name) VALUES (1, 'SONORA Originals');
            INSERT INTO tracks(id, title, artist_id, genre, added_at) VALUES (1, 'A', 1, 'Lo-fi', 0), (2, 'B', NULL, 'Music', 0);
            INSERT INTO tracks_fts(rowid, title, artist, album, genre) VALUES (1, 'A', 'SONORA Originals', '', 'Lo-fi'), (2, 'B', '', '', 'Music');").unwrap();
        migrate(&c).unwrap();
        assert_eq!(get_track(&c, 2).unwrap().unwrap().genre, None);
        let a = get_track(&c, 1).unwrap().unwrap();
        assert_eq!((a.genre.as_deref(), a.artist.as_deref()), (Some("Lo-fi"), Some("HumbleBountyHunter Originals")));
        let q = |s: &str| query_tracks(&c, &TrackQuery { search: Some(s.into()), ..Default::default() }).unwrap().total;
        assert_eq!((q("music"), q("humblebounty")), (0, 1));
    }

    #[test]
    fn migrations_are_idempotent() {
        let c = open_memory().unwrap();
        migrate(&c).unwrap();
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
    }

    #[test]
    fn search_filter_sort_and_stats() {
        let c = open_memory().unwrap();
        upsert_local(&c, &track("/a.mp3", "Neon Rain", "Kaito", "Night Drive", "Synthwave", 200.0)).unwrap();
        upsert_local(&c, &track("/b.mp3", "Glass Harbour", "Mira Vale", "Tides", "Ambient", 300.0)).unwrap();
        upsert_local(&c, &track("/c.mp3", "Rain Theory", "Kaito", "Night Drive", "Synthwave", 120.0)).unwrap();
        let q = |s: &str| query_tracks(&c, &TrackQuery { search: Some(s.into()), ..Default::default() }).unwrap();
        assert_eq!(q("rain").total, 2);
        assert_eq!(q("kai").total, 2); // prefix match on artist
        assert_eq!(q("night drive").total, 2); // album
        assert_eq!(q("ambient").total, 1); // genre
        assert_eq!(q("\"bad query (").total, 0); // never errors on odd input
        let page = query_tracks(&c, &TrackQuery { sort: Some("duration".into()), desc: true, ..Default::default() }).unwrap();
        assert_eq!(page.rows[0].title, "Glass Harbour");
        let short = query_tracks(&c, &TrackQuery { max_duration: Some(150.0), ..Default::default() }).unwrap();
        assert_eq!(short.total, 1);
        let s = stats(&c).unwrap();
        assert_eq!((s.tracks, s.artists, s.albums), (3, 2, 2));
        // Rescan updates in place.
        let (id, new) = upsert_local(&c, &track("/a.mp3", "Neon Rain (Edit)", "Kaito", "Night Drive", "Synthwave", 200.0)).unwrap();
        assert!(!new);
        assert_eq!(get_track(&c, id).unwrap().unwrap().title, "Neon Rain (Edit)");
        assert_eq!(q("edit").total, 1);
    }

    #[test]
    fn playlists_favourites_history() {
        let c = open_memory().unwrap();
        let ids: Vec<i64> = (0..5)
            .map(|i| upsert_local(&c, &track(&format!("/{i}.mp3"), &format!("T{i}"), "A", "B", "G", 10.0 * (5 - i) as f64)).unwrap().0)
            .collect();
        let p = create_playlist(&c, "Gym", None).unwrap();
        add_to_playlist(&c, p, &ids).unwrap();
        move_in_playlist(&c, p, 4, 0).unwrap();
        let e = playlist_tracks(&c, p).unwrap();
        assert_eq!(e[0].track.title, "T4");
        remove_from_playlist(&c, p, &[e[1].entry_id]).unwrap();
        assert_eq!(playlist_tracks(&c, p).unwrap().len(), 4);
        sort_playlist(&c, p, "duration", false).unwrap();
        let e = playlist_tracks(&c, p).unwrap();
        assert!(e.windows(2).all(|w| w[0].track.duration <= w[1].track.duration));
        assert!(e.iter().enumerate().all(|(i, x)| x.position == i as i64));

        set_favourite(&c, ids[2], true).unwrap();
        let fav = query_tracks(&c, &TrackQuery { favourites_only: true, ..Default::default() }).unwrap();
        assert_eq!(fav.total, 1);

        record_play(&c, ids[1], 30.0, 1.25).unwrap();
        record_play(&c, ids[1], 30.0, 1.0).unwrap();
        record_play(&c, ids[3], 30.0, 1.0).unwrap();
        assert_eq!(most_played(&c, 10).unwrap()[0].id, ids[1]);
        assert_eq!(history(&c, 10, 0).unwrap().len(), 3);
        delete_playlist(&c, p).unwrap();
        assert!(playlists(&c).unwrap().is_empty());
    }

    #[test]
    fn soundcloud_tracks_and_settings() {
        let c = open_memory().unwrap();
        let s = ScTrack {
            urn: "soundcloud:tracks:1",
            title: "Open Tune",
            user: "creator",
            user_url: None,
            permalink: Some("https://soundcloud.com/creator/open-tune"),
            artwork: None,
            genre: Some("Lo-fi"),
            duration: 100.0,
            license: Some("cc-by"),
            access: Some("playable"),
        };
        let a = upsert_soundcloud(&c, &s).unwrap();
        assert_eq!(upsert_soundcloud(&c, &s).unwrap(), a);
        // Not in the library until saved.
        assert_eq!(query_tracks(&c, &TrackQuery::default()).unwrap().total, 0);
        set_favourite(&c, a, true).unwrap();
        assert_eq!(query_tracks(&c, &TrackQuery::default()).unwrap().total, 1);
        setting_set(&c, "speed", &serde_json::json!(1.25)).unwrap();
        assert_eq!(setting_get(&c, "speed").unwrap().unwrap(), serde_json::json!(1.25));
    }

    #[test]
    fn thousands_of_tracks_stay_fast() {
        let c = open_memory().unwrap();
        let tx = c.unchecked_transaction().unwrap();
        for i in 0..5000 {
            upsert_local(&tx, &track(&format!("/m/{i}.flac"), &format!("Song {i}"), &format!("Artist {}", i % 300), &format!("Album {}", i % 700), "Pop", 180.0)).unwrap();
        }
        tx.commit().unwrap();
        let t = std::time::Instant::now();
        for _ in 0..20 {
            query_tracks(&c, &TrackQuery { search: Some("song 42".into()), limit: Some(200), ..Default::default() }).unwrap();
            query_tracks(&c, &TrackQuery { sort: Some("artist".into()), offset: 2500, limit: Some(200), ..Default::default() }).unwrap();
        }
        let per = t.elapsed().as_secs_f64() / 40.0;
        assert!(per < 0.05, "query took {per}s");
        assert_eq!(stats(&c).unwrap().tracks, 5000);
    }
}

// ------------------------------------------------------------------ external providers

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExternalRow {
    pub provider: String,
    pub ext_id: String,
    pub source_url: Option<String>,
    pub audio_url: Option<String>,
    pub licence: serde_json::Value,
    pub attribution: Option<String>,
}

/// Remember an external track's metadata so it can be queued, favourited and played.
pub fn upsert_external(c: &Connection, t: &crate::providers::UnifiedTrack) -> AppResult<i64> {
    let tx = c.unchecked_transaction()?;
    let existing: Option<i64> = tx
        .query_row("SELECT track_id FROM external_tracks WHERE provider = ? AND ext_id = ?", params![t.provider_id, t.ext_id], |r| r.get(0))
        .optional()?;
    let artist = artist_id(&tx, t.artist.as_deref())?;
    let album = album_id(&tx, t.album.as_deref(), artist, None, t.artwork.as_deref())?;
    let licence = serde_json::to_string(&t.licence).unwrap_or_else(|_| "{}".into());
    let id = if let Some(id) = existing {
        tx.execute(
            "UPDATE tracks SET title=?, artist_id=?, album_id=?, artwork=?, genre=?, duration=? WHERE id=?",
            params![t.title, artist, album, t.artwork, t.genre, t.duration.unwrap_or(0.0), id],
        )?;
        tx.execute(
            "UPDATE external_tracks SET source_url=?, audio_url=?, licence_json=?, attribution=?, release_date=? WHERE track_id=?",
            params![t.source_url, t.playback_ref, licence, t.attribution, t.release_date, id],
        )?;
        id
    } else {
        tx.execute(
            "INSERT INTO tracks(source, title, artist_id, album_id, artwork, genre, duration, added_at) VALUES (?,?,?,?,?,?,?,?)",
            params![t.provider_id, t.title, artist, album, t.artwork, t.genre, t.duration.unwrap_or(0.0), now()],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO external_tracks(track_id, provider, ext_id, source_url, audio_url, licence_json, attribution, release_date, added_at)
             VALUES (?,?,?,?,?,?,?,?,?)",
            params![id, t.provider_id, t.ext_id, t.source_url, t.playback_ref, licence, t.attribution, t.release_date, now()],
        )?;
        id
    };
    fts_sync(&tx, id)?;
    tx.commit()?;
    Ok(id)
}

pub fn external(c: &Connection, track_id: i64) -> AppResult<Option<ExternalRow>> {
    Ok(c.query_row(
        "SELECT provider, ext_id, source_url, audio_url, licence_json, attribution FROM external_tracks WHERE track_id = ?",
        [track_id],
        |r| {
            let lj: String = r.get(4)?;
            Ok(ExternalRow {
                provider: r.get(0)?,
                ext_id: r.get(1)?,
                source_url: r.get(2)?,
                audio_url: r.get(3)?,
                licence: serde_json::from_str(&lj).unwrap_or(serde_json::Value::Null),
                attribution: r.get(5)?,
            })
        },
    )
    .optional()?)
}

/// Library ids of external tracks already remembered, keyed by "provider:ext_id".
pub fn external_ids(c: &Connection, keys: &[(String, String)]) -> AppResult<std::collections::HashMap<String, i64>> {
    let mut out = std::collections::HashMap::new();
    let mut st = c.prepare_cached("SELECT track_id FROM external_tracks WHERE provider = ? AND ext_id = ?")?;
    for (p, e) in keys {
        if let Some(id) = st.query_row(params![p, e], |r| r.get::<_, i64>(0)).optional()? {
            out.insert(format!("{p}:{e}"), id);
        }
    }
    Ok(out)
}

/// Non-local tracks first played in the last `days` days, newest first.
pub fn recently_discovered(c: &Connection, days: i64, limit: i64) -> AppResult<Vec<TrackRow>> {
    list(
        c,
        &format!(
            "WHERE t.source != 'local' AND t.id IN (SELECT track_id FROM playback_history GROUP BY track_id
               HAVING MIN(played_at) > strftime('%s','now') - 86400*{days})
             ORDER BY (SELECT MIN(played_at) FROM playback_history h WHERE h.track_id = t.id) DESC"
        ),
        limit,
    )
}

/// The listener's most-played genres (by listening time), for recommendations.
pub fn top_genres(c: &Connection, limit: i64) -> AppResult<Vec<String>> {
    let mut st = c.prepare_cached(
        "SELECT t.genre FROM playback_history h JOIN tracks t ON t.id = h.track_id
         WHERE t.genre IS NOT NULL AND TRIM(t.genre) != '' GROUP BY LOWER(t.genre) ORDER BY SUM(h.seconds) DESC LIMIT ?",
    )?;
    let rows = st.query_map([limit], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Local tracks for a search, as rows (used by the universal search's local provider).
pub fn search_local(c: &Connection, q: &str, genre: Option<&str>, limit: i64, offset: i64) -> AppResult<Vec<TrackRow>> {
    Ok(query_tracks(
        c,
        &TrackQuery {
            search: Some(q.to_string()).filter(|s| !s.trim().is_empty()),
            genre: genre.map(String::from),
            source: Some("local".into()),
            limit: Some(limit),
            offset,
            ..Default::default()
        },
    )?
    .rows)
}

#[cfg(test)]
mod external_tests {
    use super::*;
    use crate::providers::{licence_from_cc_url, UnifiedTrack};

    #[test]
    fn remembers_external_tracks_once_with_licence() {
        let c = open_memory().unwrap();
        let t = UnifiedTrack {
            id: "jamendo:42".into(),
            provider_id: "jamendo".into(),
            ext_id: "42".into(),
            title: "Neon Rain".into(),
            artist: Some("Kairo Lights".into()),
            duration: Some(214.0),
            source_url: Some("https://www.jamendo.com/track/42".into()),
            playback_ref: Some("https://prod-1.storage.jamendo.com/?trackid=42&format=mp32".into()),
            licence: licence_from_cc_url(Some("http://creativecommons.org/licenses/by-nd/3.0/")),
            ..Default::default()
        };
        let a = upsert_external(&c, &t).unwrap();
        let b = upsert_external(&c, &t).unwrap();
        assert_eq!(a, b, "same Jamendo track stored twice");
        let row = get_track(&c, a).unwrap().unwrap();
        assert_eq!(row.source, "jamendo");
        assert_eq!(row.artist.as_deref(), Some("Kairo Lights"));
        let ext = external(&c, a).unwrap().unwrap();
        assert_eq!(ext.licence["derivatives"], serde_json::json!(false));
        // Jamendo artists don't leak into the local Artists list.
        assert!(artists(&c).unwrap().is_empty());
        let ids = external_ids(&c, &[("jamendo".into(), "42".into())]).unwrap();
        assert_eq!(ids.get("jamendo:42"), Some(&a));
    }
}

#[cfg(test)]
mod membership_tests {
    use super::*;

    #[test]
    fn toggling_membership_never_duplicates() {
        let c = open_memory().unwrap();
        for i in 1..=3 {
            c.execute("INSERT INTO tracks(id, source, title, added_at) VALUES (?, 'local', ?, 0)", params![i, format!("t{i}")]).unwrap();
        }
        let p = create_playlist(&c, "Mix", None).unwrap();
        set_playlist_membership(&c, p, &[1, 2], true).unwrap();
        set_playlist_membership(&c, p, &[1, 2, 3], true).unwrap();
        assert_eq!(entry_ids(&c, p).unwrap().len(), 3);
        assert_eq!(playlist_membership(&c, &[1, 3]).unwrap(), vec![(p, 2)]);
        set_playlist_membership(&c, p, &[1], false).unwrap();
        assert_eq!(playlist_membership(&c, &[1]).unwrap(), vec![]);
        assert_eq!(entry_ids(&c, p).unwrap().len(), 2);
    }
}

// ============================================================ loudness

/// Measured loudness of a track (LUFS), if its current file has been analysed.
pub fn track_loudness(c: &Connection, id: i64) -> AppResult<Option<f32>> {
    Ok(c
        .query_row(
            "SELECT l.lufs FROM track_loudness l JOIN tracks t ON t.id = l.track_id
             WHERE l.track_id = ? AND l.hash IS t.hash",
            [id],
            |r| r.get::<_, Option<f64>>(0),
        )
        .optional()?
        .flatten()
        .map(|v| v as f32))
}

/// Album loudness: the duration-weighted energy mean of its measured tracks (ReplayGain-style
/// "album mode" keeps the intended level differences between songs). Falls back to the track.
pub fn album_loudness(c: &Connection, id: i64) -> AppResult<Option<f32>> {
    let album: Option<i64> = c.query_row("SELECT album_id FROM tracks WHERE id = ?", [id], |r| r.get(0)).optional()?.flatten();
    let Some(album) = album else { return track_loudness(c, id) };
    let mut st = c.prepare(
        "SELECT t.duration, l.lufs FROM tracks t
         LEFT JOIN track_loudness l ON l.track_id = t.id AND l.hash IS t.hash WHERE t.album_id = ?",
    )?;
    let rows: Vec<(f64, Option<f64>)> = st.query_map([album], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    let measured: Vec<(f64, f64)> = rows.iter().filter_map(|(d, l)| l.map(|l| (d.max(1.0), l))).collect();
    // Only trust the album figure once most of the album is measured.
    if rows.len() > 1 && measured.len() * 4 >= rows.len() * 3 {
        let secs: f64 = measured.iter().map(|(d, _)| d).sum();
        let energy: f64 = measured.iter().map(|(d, l)| d * 10f64.powf(l / 10.0)).sum();
        if secs > 0.0 && energy > 0.0 {
            return Ok(Some((10.0 * (energy / secs).log10()) as f32));
        }
    }
    track_loudness(c, id)
}

/// Local tracks whose current file has no measurement yet, most-played first.
pub fn loudness_pending(c: &Connection, limit: usize) -> AppResult<Vec<(i64, String, Option<String>)>> {
    let mut st = c.prepare(
        "SELECT t.id, t.path, t.hash FROM tracks t LEFT JOIN track_loudness l ON l.track_id = t.id
         WHERE t.source = 'local' AND t.path IS NOT NULL AND (l.track_id IS NULL OR l.hash IS NOT t.hash)
         ORDER BY t.play_count DESC, t.last_played DESC, t.id LIMIT ?",
    )?;
    let rows = st.query_map([limit as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Store a measurement (lufs = None marks a silent or unreadable file as done).
pub fn loudness_store(c: &Connection, id: i64, hash: Option<&str>, lufs: Option<f32>, peak: Option<f32>) -> AppResult<()> {
    c.execute(
        "INSERT INTO track_loudness(track_id, hash, lufs, peak, measured_at) VALUES (?,?,?,?,?)
         ON CONFLICT(track_id) DO UPDATE SET hash = excluded.hash, lufs = excluded.lufs, peak = excluded.peak,
         measured_at = excluded.measured_at",
        params![id, hash, lufs.map(|v| v as f64), peak.map(|v| v as f64), now()],
    )?;
    Ok(())
}

/// (measured, local tracks) for the settings progress line.
pub fn loudness_progress(c: &Connection) -> AppResult<(i64, i64)> {
    Ok(c.query_row(
        "SELECT COUNT(l.track_id), COUNT(*) FROM tracks t
         LEFT JOIN track_loudness l ON l.track_id = t.id AND l.hash IS t.hash
         WHERE t.source = 'local' AND t.path IS NOT NULL",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}
