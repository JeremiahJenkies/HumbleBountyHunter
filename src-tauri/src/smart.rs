//! Smart playlists: rule-based playlists that update themselves (e.g. "Phonk I haven't played
//! this month"). Rules are stored as JSON on the playlist and turned into parameterised SQL.

use rusqlite::types::Value as Sql;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::db::{self, TrackRow};
use crate::error::{AppError, AppResult};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Condition {
    /// genre | artist | title | album | source | favourite | plays | lastPlayed | added | duration | year | pack
    pub field: String,
    /// is | isNot | contains | gt | lt | within | notWithin | never
    pub op: String,
    #[serde(default)]
    pub value: serde_json::Value,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Rules {
    /// true = every condition must match; false = any.
    #[serde(default = "yes")]
    pub match_all: bool,
    pub conditions: Vec<Condition>,
    /// recent | plays | least | added | title | random | duration
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
}

fn yes() -> bool {
    true
}

fn text(v: &serde_json::Value) -> AppResult<String> {
    v.as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).ok_or_else(|| AppError::msg("a rule needs a value"))
}

fn num(v: &serde_json::Value) -> AppResult<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).ok_or_else(|| AppError::msg("a rule needs a number"))
}

/// One condition as SQL (with `?` placeholders) and its parameters.
fn condition(c: &Condition) -> AppResult<(String, Vec<Sql>)> {
    let like = |s: String| Sql::Text(format!("%{}%", s.replace('%', "").replace('_', "")));
    let days = |v: &serde_json::Value| -> AppResult<Sql> { Ok(Sql::Integer((num(v)? * 86400.0) as i64)) };
    let col = match c.field.as_str() {
        "genre" => "t.genre",
        "artist" => "COALESCE(ar.name, t.sc_user)",
        "title" => "t.title",
        "album" => "al.title",
        "source" => "t.source",
        _ => "",
    };
    Ok(match (c.field.as_str(), c.op.as_str()) {
        ("genre" | "artist" | "title" | "album" | "source", "is") => (format!("{col} = ? COLLATE NOCASE"), vec![Sql::Text(text(&c.value)?)]),
        ("genre" | "artist" | "title" | "album" | "source", "isNot") => (format!("COALESCE({col}, '') != ? COLLATE NOCASE"), vec![Sql::Text(text(&c.value)?)]),
        ("genre" | "artist" | "title" | "album", "contains") => (format!("{col} LIKE ? COLLATE NOCASE"), vec![like(text(&c.value)?)]),
        ("favourite", "is") => (if c.value.as_bool().unwrap_or(true) { "f.track_id IS NOT NULL" } else { "f.track_id IS NULL" }.into(), vec![]),
        ("plays", "gt") => ("t.play_count > ?".into(), vec![Sql::Integer(num(&c.value)? as i64)]),
        ("plays", "lt") => ("t.play_count < ?".into(), vec![Sql::Integer(num(&c.value)? as i64)]),
        ("plays", "is") => ("t.play_count = ?".into(), vec![Sql::Integer(num(&c.value)? as i64)]),
        ("lastPlayed", "within") => ("t.last_played >= strftime('%s','now') - ?".into(), vec![days(&c.value)?]),
        ("lastPlayed", "notWithin") => ("(t.last_played IS NULL OR t.last_played < strftime('%s','now') - ?)".into(), vec![days(&c.value)?]),
        ("lastPlayed", "never") => ("t.last_played IS NULL".into(), vec![]),
        ("added", "within") => ("t.added_at >= strftime('%s','now') - ?".into(), vec![days(&c.value)?]),
        ("added", "notWithin") => ("t.added_at < strftime('%s','now') - ?".into(), vec![days(&c.value)?]),
        ("duration", "gt") => ("t.duration > ?".into(), vec![Sql::Real(num(&c.value)?)]),
        ("duration", "lt") => ("t.duration < ?".into(), vec![Sql::Real(num(&c.value)?)]),
        ("year", "gt") => ("t.year > ?".into(), vec![Sql::Integer(num(&c.value)? as i64)]),
        ("year", "lt") => ("t.year < ?".into(), vec![Sql::Integer(num(&c.value)? as i64)]),
        ("year", "is") => ("t.year = ?".into(), vec![Sql::Integer(num(&c.value)? as i64)]),
        ("pack", "is") => (
            "EXISTS (SELECT 1 FROM playback_history h WHERE h.track_id = t.id AND h.pack = ?)".into(),
            vec![Sql::Text(text(&c.value)?)],
        ),
        (f, o) => return Err(AppError::msg(format!("unknown rule: {f} {o}"))),
    })
}

/// Tracks matching `rules`, in order.
pub fn tracks(c: &Connection, rules: &Rules) -> AppResult<Vec<TrackRow>> {
    let mut parts = vec![];
    let mut params: Vec<Sql> = vec![];
    for cond in &rules.conditions {
        let (sql, p) = condition(cond)?;
        parts.push(format!("({sql})"));
        params.extend(p);
    }
    // Only playable things: local files, or remembered streams.
    let base = "(t.source != 'local' OR t.path IS NOT NULL)";
    let filter = if parts.is_empty() { base.to_string() } else { format!("{base} AND ({})", parts.join(if rules.match_all { " AND " } else { " OR " })) };
    let order = match rules.sort.as_deref() {
        Some("plays") => "t.play_count DESC, t.last_played DESC",
        Some("least") => "t.play_count ASC, t.added_at DESC",
        Some("added") => "t.added_at DESC",
        Some("title") => "t.title COLLATE NOCASE",
        Some("random") => "RANDOM()",
        Some("duration") => "t.duration DESC",
        _ => "COALESCE(t.last_played, 0) DESC, t.added_at DESC",
    };
    let limit = rules.limit.unwrap_or(500).clamp(1, 5000);
    let sql = format!("SELECT {} {} WHERE {filter} ORDER BY {order} LIMIT {limit}", db::TRACK_COLS, db::TRACK_FROM);
    let mut st = c.prepare(&sql)?;
    let rows = st.query_map(rusqlite::params_from_iter(params), db::track_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    #[test]
    fn rules_select_the_right_tracks() {
        let c = db::open_memory().unwrap();
        c.execute("INSERT INTO artists(id, name) VALUES (1, 'Kordhell'), (2, 'Lumen')", []).unwrap();
        let now = db::now();
        for (id, title, artist, genre, plays, last) in [
            (1, "Murder In My Mind", 1, "Phonk", 30, Some(now - 3600)),
            (2, "Live Another Day", 1, "Phonk", 2, Some(now - 86400 * 60)),
            (3, "Glass", 2, "Pop", 0, None),
            (4, "Night Phonk Edit", 2, "Phonk", 0, None),
        ] {
            c.execute(
                "INSERT INTO tracks(id, source, path, title, artist_id, genre, play_count, last_played, duration, added_at) VALUES (?, 'local', ?, ?, ?, ?, ?, ?, 180, ?)",
                params![id, format!("C:/m/{id}.mp3"), title, artist, genre, plays, last, now],
            ).unwrap();
        }
        let rule = |json: &str| serde_json::from_str::<Rules>(json).unwrap();
        let ids = |r: &Rules| tracks(&c, r).unwrap().iter().map(|t| t.id).collect::<Vec<_>>();

        // Phonk I haven't played this month, least played first.
        let r = rule(r#"{"conditions":[{"field":"genre","op":"is","value":"phonk"},{"field":"lastPlayed","op":"notWithin","value":30}],"sort":"least"}"#);
        assert_eq!(ids(&r), vec![4, 2]);
        // Any of two artists, limited.
        let r = rule(r#"{"matchAll":false,"conditions":[{"field":"artist","op":"is","value":"Lumen"},{"field":"plays","op":"gt","value":10}],"sort":"title","limit":2}"#);
        assert_eq!(ids(&r), vec![3, 1]);
        // Contains, never played.
        let r = rule(r#"{"conditions":[{"field":"title","op":"contains","value":"phonk"},{"field":"lastPlayed","op":"never"}]}"#);
        assert_eq!(ids(&r), vec![4]);
        // Bad rule is an error, not a crash or a silent empty list.
        assert!(tracks(&c, &rule(r#"{"conditions":[{"field":"genre","op":"gt","value":1}]}"#)).is_err());
        // Values never reach the SQL text (injection-safe).
        let r = rule(r#"{"conditions":[{"field":"title","op":"is","value":"x' OR 1=1 --"}]}"#);
        assert!(ids(&r).is_empty());
    }
}
