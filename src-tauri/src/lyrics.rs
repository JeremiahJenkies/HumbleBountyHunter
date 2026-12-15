//! Lyrics for local tracks: a `.lrc` file next to the song (synced, the common format from
//! lyric tools and many rips), else lyrics embedded in the file's tags (ID3 USLT, Vorbis
//! LYRICS, MP4 ©lyr), which may themselves be LRC-timed. Nothing is fetched from the internet.

use std::path::{Path, PathBuf};

use lofty::file::TaggedFileExt;
use lofty::tag::ItemKey;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Line {
    /// Start time in seconds (synced lyrics only).
    pub t: Option<f64>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lyrics {
    pub synced: bool,
    pub lines: Vec<Line>,
    /// "lrc" (sidecar file) or "embedded".
    pub source: &'static str,
}

/// `[mm:ss]`, `[mm:ss.xx]`, `[mm:ss:xx]` or `[hh:mm:ss.xx]` → seconds.
fn parse_stamp(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    let num = |x: &str| x.trim().parse::<f64>().ok();
    match parts.as_slice() {
        [m, rest] => Some(num(m)? * 60.0 + num(rest)?),
        [a, b, c] => {
            // mm:ss:xx (hundredths) or hh:mm:ss.xx
            if c.contains('.') || a.len() <= 2 && b.len() == 2 && c.len() > 2 {
                Some(num(a)? * 3600.0 + num(b)? * 60.0 + num(c)?)
            } else {
                Some(num(a)? * 60.0 + num(b)? + num(c)? / 100.0)
            }
        }
        _ => None,
    }
}

/// Strip enhanced-LRC word timings like `<00:12.34>`.
fn strip_word_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = false;
    for ch in s.chars() {
        match ch {
            '<' => depth = true,
            '>' if depth => depth = false,
            _ if !depth => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parse LRC text. Lines without timestamps are kept only when nothing is timed (plain lyrics).
pub fn parse(text: &str) -> Lyrics {
    let mut offset = 0.0;
    let mut timed: Vec<Line> = Vec::new();
    let mut plain: Vec<Line> = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim().trim_start_matches('\u{feff}');
        let mut stamps = Vec::new();
        let mut is_tag = false;
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let inner = &stripped[..end];
            if let Some(t) = parse_stamp(inner) {
                stamps.push(t);
            } else if let Some(v) = inner.strip_prefix("offset:") {
                // Positive offset shifts lyrics earlier (LRC convention), in milliseconds.
                offset = v.trim().parse::<f64>().unwrap_or(0.0) / 1000.0;
                is_tag = true;
            } else if inner.contains(':') {
                is_tag = true; // [ar:], [ti:], [al:], [by:], [length:] …
            } else {
                break;
            }
            rest = &stripped[end + 1..];
        }
        let line = strip_word_tags(rest);
        if !stamps.is_empty() {
            for t in stamps {
                timed.push(Line { t: Some(t), text: line.clone() });
            }
        } else if !is_tag {
            plain.push(Line { t: None, text: line });
        }
    }
    if !timed.is_empty() {
        for l in &mut timed {
            l.t = l.t.map(|t| (t - offset).max(0.0));
        }
        timed.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
        return Lyrics { synced: true, lines: timed, source: "lrc" };
    }
    // Plain: trim blank lines at the ends, collapse runs of blanks to one.
    let mut lines: Vec<Line> = Vec::new();
    for l in plain {
        if l.text.is_empty() && lines.last().is_none_or(|p: &Line| p.text.is_empty()) {
            continue;
        }
        lines.push(l);
    }
    while lines.last().is_some_and(|l| l.text.is_empty()) {
        lines.pop();
    }
    Lyrics { synced: false, lines, source: "lrc" }
}

fn sidecar(audio: &Path) -> Option<PathBuf> {
    let stem = audio.file_stem()?.to_string_lossy().to_lowercase();
    let dir = audio.parent()?;
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
        p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("lrc"))
            && p.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase() == stem)
    })
}

fn read_text(p: &Path) -> Option<String> {
    let bytes = std::fs::read(p).ok()?;
    if bytes.len() > 512 * 1024 {
        return None;
    }
    Some(match String::from_utf8(bytes) {
        Ok(s) => s,
        // Older .lrc files are often Windows-1252: map bytes one-to-one rather than fail.
        Err(e) => e.into_bytes().into_iter().map(|b| b as char).collect(),
    })
}

/// Lyrics for an audio file, or `None`.
pub fn for_file(audio: &Path) -> Option<Lyrics> {
    if let Some(p) = sidecar(audio) {
        if let Some(text) = read_text(&p) {
            let l = parse(&text);
            if !l.lines.is_empty() {
                return Some(l);
            }
        }
    }
    let tagged = lofty::read_from_path(audio).ok()?;
    for tag in tagged.tags() {
        if let Some(text) = tag.get_string(&ItemKey::Lyrics) {
            let mut l = parse(text);
            if !l.lines.is_empty() {
                l.source = "embedded";
                return Some(l);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synced_lrc_with_tags_offsets_repeats_and_word_timings() {
        let l = parse(
            "\u{feff}[ar:Someone]\n[ti:Song]\n[offset:+500]\n[00:12.00]First line\n[00:15.50][01:02.25]Chorus <00:16.00>line\n[01:30]End\nstray text\n",
        );
        assert!(l.synced);
        let got: Vec<(f64, &str)> = l.lines.iter().map(|x| (x.t.unwrap(), x.text.as_str())).collect();
        assert_eq!(got, vec![(11.5, "First line"), (15.0, "Chorus line"), (61.75, "Chorus line"), (89.5, "End")]);
    }

    #[test]
    fn plain_lyrics_keep_verses() {
        let l = parse("\n\nVerse one\nline two\n\n\n\nVerse two\n\n");
        assert!(!l.synced);
        let got: Vec<&str> = l.lines.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(got, vec!["Verse one", "line two", "", "Verse two"]);
    }

    #[test]
    fn timestamp_formats() {
        assert_eq!(parse_stamp("01:02.50"), Some(62.5));
        assert_eq!(parse_stamp("01:02:50"), Some(62.5));
        assert_eq!(parse_stamp("1:01:02.5"), Some(3662.5));
        assert_eq!(parse_stamp("ar"), None);
    }

    #[test]
    fn finds_sidecar_case_insensitively() {
        let dir = std::env::temp_dir().join(format!("hbh-lrc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("My Song.flac");
        std::fs::write(&song, b"not really audio").unwrap();
        std::fs::write(dir.join("my song.LRC"), "[00:01.00]Hello\n").unwrap();
        let l = for_file(&song).unwrap();
        assert_eq!(l.lines[0].text, "Hello");
        assert_eq!(l.source, "lrc");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
