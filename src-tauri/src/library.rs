//! Library import: recursive folder scanning, metadata and artwork extraction, duplicate hashing.
//! Scans run on a background thread with their own database connection and report progress
//! through a callback; nothing audio is loaded into memory.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;

use lofty::prelude::*;
use lofty::picture::PictureType;
use serde::Serialize;
use walkdir::WalkDir;

use crate::db::{self, NewTrack};
use crate::error::AppResult;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub phase: String,
    pub found: usize,
    pub processed: usize,
    pub added: usize,
    pub updated: usize,
    pub skipped: usize,
    pub failed: usize,
    pub current: Option<String>,
    pub done: bool,
}

/// Content fingerprint for duplicate detection: size + first and last 64 KiB, hashed.
/// Cheap even for thousands of large FLAC files.
pub fn quick_hash(path: &Path, size: u64) -> std::io::Result<String> {
    let mut f = fs::File::open(path)?;
    let mut h = blake3::Hasher::new();
    h.update(&size.to_le_bytes());
    let mut buf = vec![0u8; 64 * 1024];
    let n = f.read(&mut buf)?;
    h.update(&buf[..n]);
    if size > 128 * 1024 {
        f.seek(SeekFrom::End(-(64 * 1024)))?;
        let n = f.read(&mut buf)?;
        h.update(&buf[..n]);
    }
    Ok(h.finalize().to_hex()[..32].to_string())
}

fn clean(s: Option<std::borrow::Cow<'_, str>>) -> Option<String> {
    s.map(|v| v.trim().trim_matches('\0').to_string()).filter(|v| !v.is_empty())
}

/// Save embedded cover art into the artwork cache (deduplicated by content hash).
pub fn cache_artwork(art_dir: &Path, data: &[u8], mime: Option<&str>) -> Option<String> {
    if data.len() < 64 {
        return None;
    }
    let ext = match mime {
        Some(m) if m.contains("png") => "png",
        Some(m) if m.contains("webp") => "webp",
        _ => {
            if data.starts_with(&[0x89, b'P', b'N', b'G']) {
                "png"
            } else {
                "jpg"
            }
        }
    };
    let name = format!("{}.{}", &blake3::hash(data).to_hex()[..24], ext);
    let p = art_dir.join(name);
    if !p.exists() {
        fs::create_dir_all(art_dir).ok()?;
        fs::write(&p, data).ok()?;
    }
    Some(p.to_string_lossy().into_owned())
}

/// Look for folder.jpg / cover.png etc. next to the file.
fn folder_art(dir: &Path) -> Option<String> {
    const NAMES: [&str; 6] = ["cover", "folder", "front", "album", "artwork", "Cover"];
    for n in NAMES {
        for e in ["jpg", "jpeg", "png", "webp"] {
            let p = dir.join(format!("{n}.{e}"));
            if p.is_file() {
                return Some(p.to_string_lossy().into_owned());
            }
        }
    }
    None
}

pub fn read_track(path: &Path, art_dir: &Path, folder_id: Option<i64>) -> AppResult<NewTrack> {
    let meta = fs::metadata(path)?;
    let size = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let hash = quick_hash(path, size)?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();

    let mut t = NewTrack {
        path: path.to_string_lossy().into_owned(),
        title: stem.clone(),
        artist: None,
        album: None,
        album_artist: None,
        genre: None,
        year: None,
        track_no: None,
        disc_no: None,
        duration: 0.0,
        bitrate: None,
        sample_rate: None,
        channels: None,
        size: size as i64,
        mtime,
        hash,
        artwork: None,
        folder_id,
    };

    match lofty::read_from_path(path) {
        Ok(tagged) => {
            let p = tagged.properties();
            t.duration = p.duration().as_secs_f64();
            t.bitrate = p.audio_bitrate().or(p.overall_bitrate()).map(|v| v as i64);
            t.sample_rate = p.sample_rate().map(|v| v as i64);
            t.channels = p.channels().map(|v| v as i64);
            if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
                if let Some(v) = clean(tag.title()) {
                    t.title = v;
                }
                t.artist = clean(tag.artist()).map(|a| if a == "SONORA Originals" { "HumbleBountyHunter Originals".into() } else { a });
                t.album = clean(tag.album());
                t.genre = crate::names::real_genre(clean(tag.genre()));
                t.year = tag.year().map(|y| y as i64);
                t.track_no = tag.track().map(|v| v as i64);
                t.disc_no = tag.disk().map(|v| v as i64);
                t.album_artist = tag.get_string(&ItemKey::AlbumArtist).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
                let pics = tag.pictures();
                let pic = pics
                    .iter()
                    .find(|p| p.pic_type() == PictureType::CoverFront)
                    .or_else(|| pics.first());
                if let Some(pic) = pic {
                    t.artwork = cache_artwork(art_dir, pic.data(), pic.mime_type().map(|m| m.as_str()));
                }
            }
        }
        Err(e) => log::warn!("tags unreadable for {}: {e}", path.display()),
    }
    if t.artwork.is_none() {
        t.artwork = path.parent().and_then(folder_art);
    }
    // "Artist - Title" file names when tags are missing.
    if t.artist.is_none() {
        if let Some((a, b)) = stem.split_once(" - ") {
            if t.title == stem {
                t.artist = Some(a.trim().to_string());
                t.title = b.trim().to_string();
            }
        }
    }
    Ok(t)
}

/// Write edited tags back into the file itself (optional; the database is always updated).
pub fn write_tags(path: &Path, e: &db::TrackEdit) -> AppResult<()> {
    use lofty::config::WriteOptions;
    use lofty::tag::Tag;
    let mut tagged = lofty::read_from_path(path).map_err(|x| crate::error::AppError::msg(x.to_string()))?;
    if tagged.primary_tag().is_none() {
        let tt = tagged.primary_tag_type();
        tagged.insert_tag(Tag::new(tt));
    }
    let tag = tagged.primary_tag_mut().expect("tag inserted");
    if let Some(v) = &e.title {
        tag.set_title(v.clone());
    }
    if let Some(v) = &e.artist {
        tag.set_artist(v.clone());
    }
    if let Some(v) = &e.album {
        tag.set_album(v.clone());
    }
    if let Some(v) = &e.genre {
        tag.set_genre(v.clone());
    }
    if let Some(v) = e.year {
        tag.set_year(v as u32);
    }
    if let Some(v) = e.track_no {
        tag.set_track(v as u32);
    }
    tag.save_to_path(path, WriteOptions::default()).map_err(|x| crate::error::AppError::msg(x.to_string()))?;
    Ok(())
}

pub struct ScanJob {
    pub db_path: PathBuf,
    pub art_dir: PathBuf,
    /// Folders (with their ids) and loose files to import.
    pub folders: Vec<(i64, PathBuf)>,
    pub files: Vec<PathBuf>,
    /// Re-read tags even when size/mtime are unchanged.
    pub force: bool,
}

/// Run a scan. Writes in batched transactions so the UI stays responsive (WAL mode).
pub fn run_scan(job: ScanJob, cancel: Arc<AtomicBool>, progress: impl Fn(&ScanProgress)) -> AppResult<ScanProgress> {
    let conn = db::open(&job.db_path)?;
    let mut prog = ScanProgress { phase: "discovering".into(), ..Default::default() };
    progress(&prog);

    // 1. Discover files.
    let mut work: Vec<(Option<i64>, PathBuf)> = job.files.into_iter().map(|f| (None, f)).collect();
    for (fid, dir) in &job.folders {
        for entry in WalkDir::new(dir).follow_links(true).into_iter().filter_map(Result::ok) {
            if cancel.load(Relaxed) {
                break;
            }
            let p = entry.path();
            if entry.file_type().is_file() && sonora_engine::is_supported(p) {
                work.push((Some(*fid), p.to_path_buf()));
                if work.len() % 250 == 0 {
                    prog.found = work.len();
                    progress(&prog);
                }
            }
        }
    }
    prog.found = work.len();
    prog.phase = "indexing".into();
    progress(&prog);

    // 2. Index in batches.
    let mut per_folder: std::collections::HashMap<i64, i64> = Default::default();
    for batch in work.chunks(150) {
        if cancel.load(Relaxed) {
            break;
        }
        let tx = conn.unchecked_transaction()?;
        for (fid, path) in batch {
            let ps = path.to_string_lossy();
            if let Some(f) = fid {
                *per_folder.entry(*f).or_default() += 1;
            }
            // A copy that was merged into another song stays out (unless opened by hand).
            if fid.is_some() && db::is_hidden(&tx, &ps) {
                prog.skipped += 1;
                prog.processed += 1;
                continue;
            }
            if !job.force {
                if let (Ok(meta), Ok(Some((size, mtime)))) = (fs::metadata(path), db::file_stamp(&tx, &ps)) {
                    let m = meta
                        .modified()
                        .ok()
                        .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    if meta.len() as i64 == size && m == mtime {
                        prog.skipped += 1;
                        prog.processed += 1;
                        continue;
                    }
                }
            }
            match read_track(path, &job.art_dir, *fid).and_then(|t| db::upsert_local(&tx, &t)) {
                Ok((_, true)) => prog.added += 1,
                Ok((_, false)) => prog.updated += 1,
                Err(e) => {
                    log::warn!("import failed for {}: {e}", path.display());
                    prog.failed += 1;
                }
            }
            prog.processed += 1;
        }
        tx.commit()?;
        prog.current = batch.last().map(|(_, p)| p.to_string_lossy().into_owned());
        progress(&prog);
    }
    for (fid, _) in &job.folders {
        db::folder_scanned(&conn, *fid, *per_folder.get(fid).unwrap_or(&0))?;
    }
    prog.done = true;
    prog.phase = if cancel.load(Relaxed) { "cancelled".into() } else { "done".into() };
    progress(&prog);
    Ok(prog)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_fixture_formats_and_detects_duplicates() {
        let dir = std::env::temp_dir().join(format!("sonora-scan-{}", std::process::id()));
        let lib = dir.join("Music/Sub");
        fs::create_dir_all(&lib).unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("engine/tests/fixtures");
        for f in ["tone.mp3", "tone.flac", "tone.ogg", "tone.opus", "tone.m4a", "tone.wav"] {
            fs::copy(fixtures.join(f), lib.join(f)).unwrap();
        }
        fs::copy(fixtures.join("tone.mp3"), dir.join("Music/Artist - Copy.mp3")).unwrap();
        fs::write(lib.join("notes.txt"), "ignore me").unwrap();
        let db_path = dir.join("lib.db");
        let conn = db::open(&db_path).unwrap();
        let fid = db::add_folder(&conn, &dir.join("Music").to_string_lossy()).unwrap();
        let job = ScanJob {
            db_path: db_path.clone(),
            art_dir: dir.join("art"),
            folders: vec![(fid, dir.join("Music"))],
            files: vec![],
            force: false,
        };
        let res = run_scan(job, Arc::new(AtomicBool::new(false)), |_| {}).unwrap();
        assert_eq!(res.found, 7);
        assert_eq!(res.added, 7, "{res:?}");
        assert_eq!(res.failed, 0);
        let s = db::stats(&conn).unwrap();
        assert_eq!(s.tracks, 7);
        let page = db::query_tracks(&conn, &db::TrackQuery { search: Some("copy".into()), ..Default::default() }).unwrap();
        assert_eq!(page.rows[0].artist.as_deref(), Some("Artist"));
        assert!(page.rows.iter().all(|t| t.duration > 1.0 && t.duration < 2.0));
        assert_eq!(db::duplicates(&conn).unwrap().len(), 1);
        // Rescan skips unchanged files.
        let job = ScanJob { db_path, art_dir: dir.join("art"), folders: vec![(fid, dir.join("Music"))], files: vec![], force: false };
        let res = run_scan(job, Arc::new(AtomicBool::new(false)), |_| {}).unwrap();
        assert_eq!(res.skipped, 7);
        let _ = fs::remove_dir_all(&dir);
    }
}
