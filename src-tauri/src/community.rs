//! The public library: songs their makers, or whoever may pass them on, chose to share. There is
//! no server: the catalogue and the songs live in the app's public GitHub repository. Sharing
//! makes a package (song + details + licence) to attach to a form there, and nothing becomes
//! public until the repository's owner has approved it (`.github/workflows/community.yml`).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::convert::{self, Format, Meta};
use crate::error::{AppError, AppResult};
use crate::{db, AppState};

pub const REPO: &str = "https://github.com/JeremiahJenkies/HumbleBountyHunter";
const CATALOG: &str = "https://raw.githubusercontent.com/JeremiahJenkies/HumbleBountyHunter/main/community/catalog.json";
/// GitHub takes attachments up to 25 MB.
const MAX_PACKAGE: u64 = 24 * 1024 * 1024;
/// Licences that let everyone listen to and share a song.
pub const LICENCES: [(&str, &str); 5] = [
    ("CC0-1.0", "https://creativecommons.org/publicdomain/zero/1.0/"),
    ("CC-BY-4.0", "https://creativecommons.org/licenses/by/4.0/"),
    ("CC-BY-SA-4.0", "https://creativecommons.org/licenses/by-sa/4.0/"),
    ("CC-BY-NC-4.0", "https://creativecommons.org/licenses/by-nc/4.0/"),
    ("CC-BY-NC-SA-4.0", "https://creativecommons.org/licenses/by-nc-sa/4.0/"),
];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Shared {
    pub id: String,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub genre: Option<String>,
    pub licence: String,
    #[serde(default)]
    pub source: Option<String>,
    pub url: String,
    pub ext: String,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub added: String,
}

#[derive(Deserialize)]
struct Catalog {
    songs: Vec<Shared>,
}

/// Only songs with a known licence, served from this repository's own releases.
fn usable(s: &Shared) -> bool {
    s.url.starts_with(&format!("{REPO}/releases/download/community/"))
        && !s.url.contains("..")
        && LICENCES.iter().any(|l| l.0 == s.licence)
        && ["mp3", "flac", "ogg", "opus", "m4a", "wav"].contains(&s.ext.as_str())
        && !s.title.trim().is_empty()
        && !s.id.is_empty()
}

pub async fn list() -> AppResult<Vec<Shared>> {
    let http = reqwest::Client::builder().user_agent(concat!("HumbleBountyHunter/", env!("CARGO_PKG_VERSION"))).timeout(Duration::from_secs(20)).build().map_err(|e| AppError::msg(e.to_string()))?;
    let r = http.get(CATALOG).send().await.map_err(|_| AppError::msg("The public library can't be reached. Check your connection."))?;
    if r.status().as_u16() == 404 {
        return Ok(vec![]);
    }
    let c: Catalog = r.error_for_status().map_err(|e| AppError::msg(format!("The public library can't be reached: {e}")))?.json().await.map_err(|_| AppError::msg("The public library's list couldn't be read."))?;
    Ok(c.songs.into_iter().filter(usable).collect())
}

pub fn meta(s: &Shared) -> Meta {
    let link = LICENCES.iter().find(|l| l.0 == s.licence).map_or("", |l| l.1);
    Meta { title: Some(s.title.clone()), artist: Some(s.artist.clone()), comment: Some(format!("{} ({link}). From the HumbleBountyHunter public library: {}", s.licence, s.source.as_deref().unwrap_or(&s.url))), ..Default::default() }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Share {
    pub track_id: i64,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub genre: Option<String>,
    pub licence: String,
    /// "mine" or "allowed".
    pub rights: String,
    /// Where the licence can be checked. Needed unless it is your own song.
    #[serde(default)]
    pub source: Option<String>,
}

fn check(s: &Share) -> AppResult<()> {
    let bad = |m: &str| Err(AppError::msg(m));
    if s.title.trim().is_empty() || s.artist.trim().is_empty() {
        return bad("Give the song a title and an artist.");
    }
    if !LICENCES.iter().any(|l| l.0 == s.licence) {
        return bad("Choose a licence.");
    }
    match s.rights.as_str() {
        "mine" => Ok(()),
        "allowed" => match s.source.as_deref().map(str::trim).and_then(|u| url::Url::parse(u).ok()).filter(|u| u.scheme() == "https") {
            Some(_) => Ok(()),
            None => bad("Add a link to the page that shows this licence (starting with https://)."),
        },
        _ => bad("Say whether you made this song or may share it."),
    }
}

/// Make the package to attach to the form. Returns where it was put.
pub fn package(s: &AppState, share: &Share, dir: &Path) -> AppResult<PathBuf> {
    check(share)?;
    let t = db::get_track(&s.db.lock(), share.track_id)?.filter(|t| t.source == "local").ok_or_else(|| AppError::msg("Only files from your computer can be shared."))?;
    let src = t.path.map(PathBuf::from).filter(|p| p.exists()).ok_or_else(|| AppError::msg("The song's file can't be found."))?;
    pack(&src, share, t.duration, dir, &s.cache_dir.join("share"))
}

fn pack(src: &Path, share: &Share, duration: f64, dir: &Path, tmp: &Path) -> AppResult<PathBuf> {
    let mut ext = src.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    std::fs::create_dir_all(tmp)?;
    let mp3 = tmp.join(format!("share-{}.mp3", std::process::id()));
    let result = (|| -> AppResult<PathBuf> {
        let mut file = src.to_path_buf();
        // Too big for the form, or a format not everyone can play: send a 320 kbps MP3 instead.
        if std::fs::metadata(src)?.len() > MAX_PACKAGE || !["mp3", "flac", "ogg", "opus", "m4a", "wav"].contains(&ext.as_str()) {
            convert::encode(src, &mp3, Format::Mp3, &mut |_| true)?;
            (file, ext) = (mp3.clone(), "mp3".into());
        }
        let audio = std::fs::read(&file)?;
        if audio.len() as u64 > MAX_PACKAGE {
            return Err(AppError::msg("This song is too long to share (24 MB at most)."));
        }
        let info = serde_json::json!({
            "title": share.title.trim(), "artist": share.artist.trim(), "genre": share.genre.as_deref().map(str::trim).filter(|g| !g.is_empty()),
            "licence": share.licence, "rights": share.rights, "source": share.source.as_deref().map(str::trim).filter(|g| !g.is_empty()), "duration": (duration * 10.0).round() / 10.0,
        });
        std::fs::create_dir_all(dir)?;
        let out = dir.join(format!("{}.zip", convert::safe_name(&format!("{} - {}", share.artist, share.title), "song")));
        write_zip(&out, &[("song.json", serde_json::to_vec_pretty(&info).expect("json").as_slice()), (&format!("song.{ext}"), &audio)])?;
        Ok(out)
    })();
    let _ = std::fs::remove_file(&mp3);
    result
}

/// A plain zip without compression (audio doesn't get any smaller).
fn write_zip(out: &Path, files: &[(&str, &[u8])]) -> std::io::Result<()> {
    let (mut body, mut dir) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let at = body.len() as u32;
        let (crc, n) = (crc32fast::hash(data).to_le_bytes(), (data.len() as u32).to_le_bytes());
        let mut common = Vec::new();
        common.extend([20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0x50]); // version, flags, stored, 2020-01-01
        common.extend(crc);
        common.extend(n);
        common.extend(n);
        common.extend((name.len() as u16).to_le_bytes());
        common.extend([0, 0]);
        body.extend(b"PK\x03\x04");
        body.extend(&common);
        body.extend(name.as_bytes());
        body.extend(*data);
        dir.extend(b"PK\x01\x02\x14\0");
        dir.extend(&common);
        dir.extend([0u8; 10]); // comment, disk, attributes
        dir.extend(at.to_le_bytes());
        dir.extend(name.as_bytes());
    }
    let (start, len, n) = (body.len() as u32, dir.len() as u32, files.len() as u16);
    let mut f = std::fs::File::create(out)?;
    f.write_all(&body)?;
    f.write_all(&dir)?;
    f.write_all(b"PK\x05\x06\0\0\0\0")?;
    f.write_all(&n.to_le_bytes())?;
    f.write_all(&n.to_le_bytes())?;
    f.write_all(&len.to_le_bytes())?;
    f.write_all(&start.to_le_bytes())?;
    f.write_all(&[0, 0])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> Shared {
        Shared { id: "1".into(), title: "A".into(), artist: "B".into(), genre: None, licence: "CC-BY-4.0".into(), source: None, url: format!("{REPO}/releases/download/community/1.mp3"), ext: "mp3".into(), duration: 1.0, added: String::new() }
    }

    #[test]
    fn only_lists_licensed_songs_from_the_right_place() {
        assert!(usable(&song()));
        assert!(!usable(&Shared { url: "https://example.com/1.mp3".into(), ..song() }));
        assert!(!usable(&Shared { url: format!("{REPO}/releases/download/community/../../x.mp3"), ..song() }));
        assert!(!usable(&Shared { licence: "All rights reserved".into(), ..song() }));
        assert!(!usable(&Shared { ext: "exe".into(), ..song() }));
    }

    #[test]
    fn sharing_needs_a_licence_and_rights() {
        let s = |rights: &str, licence: &str, source: Option<&str>| check(&Share { track_id: 1, title: "A".into(), artist: "B".into(), genre: None, licence: licence.into(), rights: rights.into(), source: source.map(String::from) });
        assert!(s("mine", "CC-BY-4.0", None).is_ok());
        assert!(s("mine", "", None).is_err());
        assert!(s("", "CC-BY-4.0", None).is_err());
        assert!(s("allowed", "CC-BY-4.0", None).is_err(), "someone else's song needs proof");
        assert!(s("allowed", "CC-BY-4.0", Some("https://archive.org/details/x")).is_ok());
    }

    /// The package is read by `scripts/community_add.py`; its own test uses the file made here
    /// when `HBH_KEEP_PACKAGE` names a folder.
    #[test]
    fn packs_song_and_details() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/starter/01 Glass Horizon.mp3");
        let keep = std::env::var_os("HBH_KEEP_PACKAGE").map(PathBuf::from);
        let dir = keep.clone().unwrap_or_else(|| std::env::temp_dir().join(format!("hbh-share-{}", std::process::id())));
        let share = Share { track_id: 1, title: "Glass: Horizon".into(), artist: "HBH".into(), genre: Some("Ambient".into()), licence: "CC0-1.0".into(), rights: "mine".into(), source: None };
        let out = pack(&src, &share, 76.8, &dir, &dir.join("tmp")).unwrap();
        assert_eq!(out.file_name().unwrap(), "HBH - Glass Horizon.zip");
        let z = std::fs::read(&out).unwrap();
        let audio = std::fs::read(&src).unwrap();
        assert!(z.starts_with(b"PK\x03\x04") && z.windows(8).any(|w| w == b"song.mp3"));
        assert!(z.len() > audio.len() && z.len() < audio.len() + 1000);
        if keep.is_none() {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
