//! Your library is never lost on update.
//!
//! The library lives in the app-data folder (`%APPDATA%\app.sonora.player\sonora.db`), which
//! installers and updates never touch. On top of that:
//! * before any database upgrade (a new SONORA version), a full backup is written first;
//! * a daily backup is kept too (the newest 10 backups are kept in `backups\`);
//! * if the library ever fails to open or upgrade, the damaged file is set aside (never
//!   deleted) and the newest working backup is restored automatically.
//! Backups are complete SQLite copies (`VACUUM INTO`): playlists, favourites, history, packs,
//! settings, profile — everything.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;

use crate::db;
use crate::error::{AppError, AppResult};

const KEEP: usize = 10;
const DAY: u64 = 86_400;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn backups_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("backups")
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub name: String,
    pub created: u64,
    pub bytes: u64,
    pub reason: String,
}

/// What happened at start-up, shown to the user once.
#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Recovery {
    pub restored_from: Option<String>,
    pub started_fresh: bool,
    pub damaged_copy: Option<String>,
    pub upgraded_from: Option<i64>,
}

/// All backups, newest first.
pub fn list(data_dir: &Path) -> Vec<BackupInfo> {
    let mut v: Vec<BackupInfo> = std::fs::read_dir(backups_dir(data_dir))
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().extension().is_some_and(|x| x == "db"))
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    // sonora-<reason>-<unix>.db
                    let stem = name.trim_end_matches(".db");
                    let (rest, ts) = stem.rsplit_once('-')?;
                    let reason = rest.strip_prefix("sonora-").unwrap_or(rest).to_string();
                    Some(BackupInfo { created: ts.parse().ok()?, bytes: e.metadata().map(|m| m.len()).unwrap_or(0), reason, name })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.created.cmp(&a.created).then(b.name.cmp(&a.name)));
    v
}

/// Write a complete copy of the library. `reason` is a short tag such as "daily" or "before-v4".
pub fn backup(conn: &Connection, data_dir: &Path, reason: &str) -> AppResult<BackupInfo> {
    let dir = backups_dir(data_dir);
    std::fs::create_dir_all(&dir)?;
    // Always strictly newer than the newest backup, so ordering and pruning stay correct even
    // with several backups in one second.
    let newest = list(data_dir).first().map(|b| b.created).unwrap_or(0);
    let ts = now().max(newest + 1);
    let path = dir.join(format!("sonora-{reason}-{ts}.db"));
    conn.execute("VACUUM INTO ?", [path.to_string_lossy().as_ref()])?;
    prune(data_dir);
    list(data_dir).into_iter().find(|b| b.created == ts && b.reason == reason).ok_or_else(|| AppError::msg("backup not written"))
}

fn prune(data_dir: &Path) {
    for old in list(data_dir).into_iter().skip(KEEP) {
        let _ = std::fs::remove_file(backups_dir(data_dir).join(old.name));
    }
}

/// Is this file a readable SONORA library? Returns its schema version.
fn check(path: &Path) -> AppResult<i64> {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    let ok: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if ok != "ok" {
        return Err(AppError::msg(format!("library check failed: {ok}")));
    }
    let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    // A real library has the tracks table.
    c.query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get::<_, i64>(0))?;
    Ok(v)
}

fn set_aside(db_path: &Path) -> Option<String> {
    let name = format!("sonora.db.damaged-{}", now());
    let target = db_path.with_file_name(&name);
    std::fs::rename(db_path, &target).ok()?;
    for ext in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{ext}", db_path.display()));
        if side.exists() {
            let _ = std::fs::rename(&side, PathBuf::from(format!("{}{ext}", target.display())));
        }
    }
    Some(name)
}

fn restore_file(data_dir: &Path, name: &str, db_path: &Path) -> AppResult<()> {
    let src = backups_dir(data_dir).join(name);
    check(&src)?;
    for ext in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(PathBuf::from(format!("{}{ext}", db_path.display())));
    }
    std::fs::copy(&src, db_path)?;
    Ok(())
}

/// Marker asking the next start to restore a chosen backup (the open database can't be
/// replaced while it is in use).
fn pending_path(data_dir: &Path) -> PathBuf {
    data_dir.join("restore.pending")
}

pub fn request_restore(data_dir: &Path, name: &str) -> AppResult<()> {
    let src = backups_dir(data_dir).join(name);
    if !src.is_file() || name.contains(['/', '\\']) {
        return Err(AppError::msg("That backup doesn't exist"));
    }
    check(&src)?;
    std::fs::write(pending_path(data_dir), name)?;
    Ok(())
}

/// Open the library safely: back up before upgrades, keep a daily backup, and recover from
/// backups if the file is damaged. Never deletes the user's data.
pub fn open_safe(data_dir: &Path) -> AppResult<(Connection, Recovery)> {
    let db_path = data_dir.join("sonora.db");
    let mut rec = Recovery::default();

    // A restore the user asked for (applied before anything opens the file).
    if let Ok(name) = std::fs::read_to_string(pending_path(data_dir)) {
        let _ = std::fs::remove_file(pending_path(data_dir));
        let name = name.trim().to_string();
        if db_path.exists() {
            if let Ok(c) = Connection::open(&db_path) {
                let _ = backup(&c, data_dir, "before-restore");
            }
        }
        if restore_file(data_dir, &name, &db_path).is_ok() {
            rec.restored_from = Some(name);
        }
    }

    let existing = db_path.exists();
    let healthy = if existing { check(&db_path) } else { Ok(0) };
    match healthy {
        Ok(version) => {
            if existing && version < db::schema_version() {
                // New SONORA version: copy the library before upgrading it.
                let c = Connection::open(&db_path)?;
                backup(&c, data_dir, &format!("before-v{}", db::schema_version()))?;
                rec.upgraded_from = Some(version);
            }
            match db::open(&db_path) {
                Ok(conn) => {
                    daily(&conn, data_dir);
                    return Ok((conn, rec));
                }
                Err(e) => log::error!("library failed to open/upgrade: {e}"),
            }
        }
        Err(e) => log::error!("library damaged: {e}"),
    }

    // Recovery: keep the damaged file, then try backups newest-first.
    rec.damaged_copy = set_aside(&db_path);
    for b in list(data_dir) {
        if restore_file(data_dir, &b.name, &db_path).is_ok() {
            if let Ok(conn) = db::open(&db_path) {
                rec.restored_from = Some(b.name);
                return Ok((conn, rec));
            }
            set_aside(&db_path);
        }
    }
    rec.started_fresh = true;
    Ok((db::open(&db_path)?, rec))
}

fn daily(conn: &Connection, data_dir: &Path) {
    let newest = list(data_dir).first().map(|b| b.created).unwrap_or(0);
    if now().saturating_sub(newest) > DAY {
        if let Err(e) = backup(conn, data_dir, "daily") {
            log::warn!("daily backup failed: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sonora-backup-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn add_track(c: &Connection, title: &str) {
        c.execute("INSERT INTO tracks(source, title, added_at) VALUES ('local', ?, 0)", [title]).unwrap();
    }
    fn count(c: &Connection) -> i64 {
        c.query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn upgrade_backs_up_first_and_keeps_data() {
        let d = dir("upgrade");
        {
            // Simulate an older library: schema v1 only.
            let c = Connection::open(d.join("sonora.db")).unwrap();
            c.execute_batch(db::MIGRATIONS[0]).unwrap();
            c.execute_batch("PRAGMA user_version = 1").unwrap();
            add_track(&c, "Old favourite");
        }
        let (c, rec) = open_safe(&d).unwrap();
        assert_eq!(rec.upgraded_from, Some(1));
        assert_eq!(count(&c), 1, "library kept through the upgrade");
        let b = list(&d);
        assert!(b.iter().any(|x| x.reason.starts_with("before-v")), "{b:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn damaged_library_is_restored_from_backup() {
        let d = dir("damaged");
        {
            let (c, _) = open_safe(&d).unwrap();
            add_track(&c, "Song A");
            add_track(&c, "Song B");
            backup(&c, &d, "daily").unwrap();
        }
        std::fs::write(d.join("sonora.db"), b"this is not a database").unwrap();
        let _ = std::fs::remove_file(d.join("sonora.db-wal"));
        let (c, rec) = open_safe(&d).unwrap();
        assert!(rec.restored_from.is_some(), "{rec:?}");
        assert_eq!(count(&c), 2);
        let damaged = rec.damaged_copy.unwrap();
        assert!(d.join(damaged).exists(), "damaged file kept, never deleted");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn requested_restore_applies_on_next_start() {
        let d = dir("restore");
        let name;
        {
            let (c, _) = open_safe(&d).unwrap();
            add_track(&c, "Keep me");
            name = backup(&c, &d, "manual").unwrap().name;
            c.execute("DELETE FROM tracks", []).unwrap();
        }
        request_restore(&d, &name).unwrap();
        let (c, rec) = open_safe(&d).unwrap();
        assert_eq!(rec.restored_from.as_deref(), Some(name.as_str()));
        assert_eq!(count(&c), 1);
        assert!(request_restore(&d, "../evil.db").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn keeps_only_the_newest_backups() {
        let d = dir("prune");
        let (c, _) = open_safe(&d).unwrap();
        for _ in 0..14 {
            backup(&c, &d, "manual").unwrap();
        }
        assert_eq!(list(&d).len(), KEEP);
        let _ = std::fs::remove_dir_all(&d);
    }
}
