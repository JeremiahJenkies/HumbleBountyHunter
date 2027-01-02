//! Tidy song names: what converter sites and uploaders leave behind in titles is removed, and
//! songs can be recognised as the same recording however their files were named.

use std::sync::OnceLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

/// Genres that say nothing ("Music" is what video converters write into every file).
pub const EMPTY_GENRES: [&str; 14] = ["music", "other", "others", "unknown", "unknown genre", "misc", "miscellaneous", "genre", "none", "n/a", "undefined", "default", "people & blogs", "entertainment"];

/// A genre worth keeping, or `None`.
pub fn real_genre(g: Option<String>) -> Option<String> {
    g.map(|g| g.trim().to_string()).filter(|g| !g.is_empty() && !EMPTY_GENRES.contains(&g.to_lowercase().as_str()))
}

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid pattern"))
}

/// The title without site names, upload labels, underscores and decorative letters.
pub fn clean_title(t: &str) -> String {
    static SITE: OnceLock<Regex> = OnceLock::new();
    static LABEL: OnceLock<Regex> = OnceLock::new();
    static KBPS: OnceLock<Regex> = OnceLock::new();
    static COPY: OnceLock<Regex> = OnceLock::new();
    static EXT: OnceLock<Regex> = OnceLock::new();
    // 𝓯𝓪𝓷𝓬𝔂 letters become ordinary ones; other scripts are untouched.
    let mut s: String = t.nfkc().filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{feff}')).collect();
    if s.matches('_').count() > 1 || !s.contains(' ') {
        s = s.replace('_', " ");
    }
    s = re(&EXT, r"(?i)\.(mp3|m4a|wav|flac|ogg|opus|aac)$").replace(s.trim(), "").into_owned();
    s = re(&SITE, r"(?i)[\s\-_|]*[\(\[]?\b(klickaud|y2mate(\.\w+)*|ytmp3(\.\w+)*|yt1s(\.\w+)*|yt5s(\.\w+)*|onlymp3(\.\w+)*|spotidown(\.\w+)*|spotifymate(\.\w+)*|spotifydown(\.\w+)*|ssyoutube(\.\w+)*|savefrom(\.\w+)*|snaptik(\.\w+)*|tikmate(\.\w+)*|mp3juices?(\.\w+)*|soundcloudmp3(\.\w+)*|sclouddownloader(\.\w+)*|forhub(\.\w+)*)\b[\)\]]?[\s\-_|]*").replace_all(&s, " ").into_owned();
    s = re(&KBPS, r"(?i)[\s\-]*[\(\[]?\b\d{2,3}\s?kbps\b[\)\]]?").replace_all(&s, " ").into_owned();
    s = re(&LABEL, r"(?i)\s*[\(\[]\s*(the\s+)?(official\s*)?(music\s+|lyrics?\s+|hd\s+|4k\s+)?(audio|video|visuali[sz]er|lyrics?|lyric\s+video|mv|m/v|hd|hq|4k|explicit|audio\s+only|free\s+(dl|download))(\s+(video|hd|hq|4k))?\s*[\)\]]").replace_all(&s, " ").into_owned();
    s = re(&COPY, r"\s*(\(\d\)|- copy)\s*$").replace(&s, "").into_owned();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim_matches(|c: char| matches!(c, '-' | '_' | '|' | ' ')).to_string();
    if s.is_empty() { t.trim().to_string() } else { s }
}

/// (title, artist) tidied. "Artist - Title" is split when the artist is missing.
pub fn clean(title: &str, artist: Option<&str>) -> (String, Option<String>) {
    let t = clean_title(title);
    match artist.map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) => {
            let a: String = a.nfkc().collect::<String>().trim_end_matches(" - Topic").trim().to_string();
            // "Artist - Title" although the artist is known too.
            let rest = t.split_once(" - ").filter(|(x, y)| key(x) == key(&a) && !y.trim().is_empty()).map(|(_, y)| y.trim().to_string());
            (rest.unwrap_or(t), Some(a))
        }
        None => match t.split_once(" - ") {
            Some((a, b)) if !a.trim().is_empty() && !b.trim().is_empty() => (b.trim().to_string(), Some(a.trim().to_string())),
            _ => (t, None),
        },
    }
}

/// Letters and digits only, lower case: for comparing names.
pub fn key(s: &str) -> String {
    s.nfkc().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).collect()
}

/// The same recording gives the same value however its file was named. Versions ("slowed",
/// "remix") stay different, because their titles say so.
pub fn identity(title: &str, artist: Option<&str>) -> (String, String) {
    let (t, a) = clean(title, artist);
    // Featured artists move between the title and the artist field.
    let t = t.split(" (feat").next().unwrap_or(&t).split(" (ft").next().unwrap_or("").to_string();
    let first = a.as_deref().unwrap_or("").split([',', '&', ';', '/']).next().unwrap_or("").to_string();
    let k = key(&t);
    (if k.is_empty() { t.to_lowercase() } else { k }, key(&first))
}

/// Text that was UTF-8 but got read as Latin-1 ("IrÃ²i" → "Iròi").
pub fn unscramble(s: &str) -> String {
    if !s.contains(['Ã', 'Â', 'â', 'Ð', 'Ñ', 'ã', 'å']) {
        return s.to_string();
    }
    // Windows-1252 keeps printable characters where Latin-1 has control codes.
    const C1: [char; 32] = ['€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ'];
    let bytes: Option<Vec<u8>> = s.chars().map(|c| u8::try_from(c as u32).ok().or_else(|| C1.iter().position(|x| *x == c).map(|i| 0x80 + i as u8))).collect();
    bytes.and_then(|b| String::from_utf8(b).ok()).unwrap_or_else(|| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_what_sites_leave_in_titles() {
        for (from, to) in [
            ("𝐲𝐨𝐮_𝐫𝐢𝐠𝐡𝐭_𝐱_𝐥𝐮𝐱𝐮𝐫𝐢𝐨𝐮𝐬_KLICKAUD", "you right x luxurious"),
            ("𝘿𝙧𝙪𝙣𝙠_𝙖𝙣𝙙_𝙉𝙖𝙨𝙩𝙮𝙎𝙡𝙤𝙬𝙚𝙙_KLICKAUD", "Drunk and NastySlowed"),
            ("90mh (Official Audio)", "90mh"),
            ("Still The Same! (prod. Twinuzis) [official Audio]", "Still The Same! (prod. Twinuzis)"),
            ("jungkook (slowed reverb) (1)", "jungkook (slowed reverb)"),
            ("Song (128 kbps).mp3", "Song"),
            ("Y2mate.com - My Song (320 kbps)", "My Song"),
            ("落泪", "落泪"),
            ("I love abigail but she don't love me back - Slowed Down", "I love abigail but she don't love me back - Slowed Down"),
            ("Renai Circulation - English Ver.【lizz】", "Renai Circulation - English Ver.【lizz】"),
            ("Blurry (Lyric Video)", "Blurry"),
            ("HD", "HD"),
            ("number (obsessed post-frailty) - vip", "number (obsessed post-frailty) - vip"),
        ] {
            assert_eq!(clean_title(from), to);
        }
        assert_eq!(clean("Kai - Rain (Official Video)", None), ("Rain".into(), Some("Kai".into())));
        assert_eq!(clean("Kai - Rain", Some("Kai")), ("Rain".into(), Some("Kai".into())));
        assert_eq!(clean("Rain - live", Some("Kai")), ("Rain - live".into(), Some("Kai".into())));
    }

    #[test]
    fn knows_the_same_song_but_keeps_versions_apart() {
        assert_eq!(identity("Hex", Some("80purppp")), identity("hex (Official Audio)", Some("80purppp")));
        assert_eq!(identity("Eyes Blue (feat. Subvrbs)", Some("Sista Prod, Subvrbs")), identity("Eyes Blue", Some("Sista Prod")));
        assert_ne!(identity("Hex", Some("80purppp")), identity("Hex (slowed)", Some("80purppp")));
        assert_ne!(identity("WORTH IT", Some("Jacob Sartorius")), identity("WORTH IT", Some("Someone")));
    }

    #[test]
    fn unscrambles_only_scrambled_text() {
        assert_eq!(unscramble("Populous - IrÃ²i"), "Populous - Iròi");
        assert_eq!(unscramble("Ã©tÃ© â€“ live"), "été – live");
        for s in ["São Paulo", "Ñandú", "château", "落泪", "Plain"] {
            assert_eq!(unscramble(s), s);
        }
    }

    #[test]
    fn empty_genres_are_dropped() {
        assert_eq!(real_genre(Some("Music".into())), None);
        assert_eq!(real_genre(Some(" Phonk ".into())), Some("Phonk".into()));
    }
}
