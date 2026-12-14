//! Music providers behind one model.
//!
//! Each provider (local library, SoundCloud, Jamendo, later artist uploads) maps its own data to
//! [`UnifiedTrack`] and reports what it can do in [`ProviderInfo`]. The UI only ever sees these
//! types, never a provider's raw API. Missing metadata stays `None`: nothing is invented.

pub mod jamendo;

use serde::{Deserialize, Serialize};

/// Licence and permissions of an external track. `None` = not stated by the provider.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Licence {
    /// Short label, e.g. "CC BY-NC-SA 3.0" or "All rights reserved".
    pub label: String,
    pub url: Option<String>,
    /// Streaming inside SONORA is allowed by the provider's terms.
    pub playback_allowed: bool,
    pub commercial_use: Option<bool>,
    /// Adaptations allowed. `Some(false)` (CC "ND") makes SONORA play the track unmodified.
    pub derivatives: Option<bool>,
    pub share_alike: Option<bool>,
    pub download_allowed: Option<bool>,
    pub territory: Option<String>,
}

impl Licence {
    /// Whether SONORA may apply speed/pitch/effects. Unknown = not allowed (safe default).
    pub fn modification_allowed(&self) -> bool {
        self.derivatives == Some(true)
    }
}

/// Parse a Creative Commons licence URL such as
/// `http://creativecommons.org/licenses/by-nc-sa/3.0/` into a [`Licence`].
pub fn licence_from_cc_url(url: Option<&str>) -> Licence {
    let Some(u) = url.filter(|u| !u.trim().is_empty()) else {
        return Licence { label: "Licence not stated".into(), playback_allowed: true, ..Default::default() };
    };
    let lower = u.to_ascii_lowercase();
    if lower.contains("publicdomain/zero") {
        return Licence {
            label: "CC0 (public domain dedication)".into(),
            url: Some(u.to_string()),
            playback_allowed: true,
            commercial_use: Some(true),
            derivatives: Some(true),
            share_alike: Some(false),
            ..Default::default()
        };
    }
    let Some(pos) = lower.find("/licenses/") else {
        return Licence { label: "Custom licence".into(), url: Some(u.to_string()), playback_allowed: true, ..Default::default() };
    };
    let rest: Vec<&str> = lower[pos + 10..].split('/').filter(|s| !s.is_empty()).collect();
    let code = rest.first().copied().unwrap_or("");
    let version = rest.get(1).copied().unwrap_or("");
    let parts: Vec<&str> = code.split('-').collect();
    if !parts.contains(&"by") {
        return Licence { label: "Custom licence".into(), url: Some(u.to_string()), playback_allowed: true, ..Default::default() };
    }
    let nc = parts.contains(&"nc");
    let nd = parts.contains(&"nd");
    let sa = parts.contains(&"sa");
    let label = format!("CC {}{}", parts.iter().map(|p| p.to_ascii_uppercase()).collect::<Vec<_>>().join("-"), if version.is_empty() { String::new() } else { format!(" {version}") });
    Licence {
        label,
        url: Some(u.to_string()),
        playback_allowed: true,
        commercial_use: Some(!nc),
        derivatives: Some(!nd),
        share_alike: Some(sa),
        ..Default::default()
    }
}

/// One track from any provider.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct UnifiedTrack {
    /// Stable id: `"<provider>:<ext_id>"`.
    pub id: String,
    pub provider_id: String,
    pub provider_name: String,
    pub ext_id: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub artwork: Option<String>,
    pub duration: Option<f64>,
    pub genre: Option<String>,
    pub release_date: Option<String>,
    /// The track's page on the provider (required attribution link for Jamendo).
    pub source_url: Option<String>,
    /// How to play it: a stream URL for remote providers, a library id for local files.
    pub playback_ref: Option<String>,
    pub licence: Licence,
    /// Credit line the UI must show next to the track.
    pub attribution: Option<String>,
    /// "playable" | "preview" | "blocked" | "unavailable"
    pub availability: String,
    pub audio_format: Option<String>,
    /// SONORA library id when the track is already known locally.
    pub library_id: Option<i64>,
    /// Ids of the same recording on other providers (filled by [`dedupe`]).
    pub also_on: Vec<String>,
    /// Provider-specific payload the UI hands back to play it (e.g. the SoundCloud track view).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw: Option<serde_json::Value>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub id: &'static str,
    pub name: &'static str,
    /// Ready to search right now.
    pub connected: bool,
    /// What is missing when not connected.
    pub needs: Option<String>,
    pub can_search: bool,
    pub can_play: bool,
    pub can_modify_audio: &'static str,
}

/// Lower-case, strip punctuation, "feat." credits and decorative suffixes.
pub fn normalise(s: &str) -> String {
    let mut t = s.to_lowercase();
    for cut in [" (feat", " [feat", " (ft.", " (with ", " feat.", " feat ", " ft.", " ft ", " featuring "] {
        if let Some(i) = t.find(cut) {
            t.truncate(i);
        }
    }
    for noise in ["(official audio)", "(official video)", "(official music video)", "(audio)", "(lyrics)", "(lyric video)", "[official audio]"] {
        t = t.replace(noise, "");
    }
    t.chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Words that mark a *different recording* of the same song.
const VERSION_MARKERS: &[&str] = &[
    "remix", "mix", "live", "acoustic", "slowed", "sped", "nightcore", "reverb", "instrumental", "karaoke", "edit", "remaster",
    "remastered", "extended", "radio", "cover", "demo", "version", "unplugged", "orchestral", "8d", "bass boosted", "rework", "vip",
];

fn version_tags(title: &str) -> Vec<&'static str> {
    let n = normalise(title);
    VERSION_MARKERS.iter().copied().filter(|m| n.split(' ').any(|w| w == *m) || (m.contains(' ') && n.contains(m))).collect()
}

/// Same recording? Title (without credits) and artist match, the same version markers, and
/// durations within 2 s when both are known. Different mixes/live/slowed versions never merge.
pub fn same_recording(a: &UnifiedTrack, b: &UnifiedTrack) -> bool {
    let (ta, tb) = (normalise(&a.title), normalise(&b.title));
    if ta.is_empty() || ta != tb {
        return false;
    }
    let (aa, ab) = (a.artist.as_deref().map(normalise), b.artist.as_deref().map(normalise));
    match (aa, ab) {
        (Some(x), Some(y)) if x == y => {}
        _ => return false,
    }
    if version_tags(&a.title) != version_tags(&b.title) {
        return false;
    }
    match (a.duration, b.duration) {
        (Some(x), Some(y)) => (x - y).abs() <= 2.0,
        _ => true,
    }
}

/// Provider preference when the same recording appears more than once.
fn rank(provider: &str) -> u8 {
    match provider {
        "local" => 0,
        "jamendo" => 1,
        "soundcloud" => 2,
        _ => 3,
    }
}

/// Merge duplicates: keep the best source for each recording and list the others in `also_on`.
pub fn dedupe(tracks: Vec<UnifiedTrack>) -> Vec<UnifiedTrack> {
    let mut out: Vec<UnifiedTrack> = Vec::with_capacity(tracks.len());
    for t in tracks {
        if let Some(existing) = out.iter_mut().find(|e| e.provider_id != t.provider_id && same_recording(e, &t)) {
            if rank(&t.provider_id) < rank(&existing.provider_id) {
                let mut better = t;
                better.also_on.push(existing.id.clone());
                better.also_on.extend(existing.also_on.drain(..));
                *existing = better;
            } else {
                existing.also_on.push(t.id);
            }
        } else if !out.iter().any(|e| e.id == t.id) {
            out.push(t);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(provider: &str, id: &str, title: &str, artist: &str, dur: f64) -> UnifiedTrack {
        UnifiedTrack {
            id: format!("{provider}:{id}"),
            provider_id: provider.into(),
            title: title.into(),
            artist: Some(artist.into()),
            duration: Some(dur),
            ..Default::default()
        }
    }

    #[test]
    fn parses_creative_commons_urls() {
        let l = licence_from_cc_url(Some("http://creativecommons.org/licenses/by-nc-nd/3.0/"));
        assert_eq!(l.label, "CC BY-NC-ND 3.0");
        assert_eq!(l.commercial_use, Some(false));
        assert_eq!(l.derivatives, Some(false));
        assert!(!l.modification_allowed());
        let l = licence_from_cc_url(Some("https://creativecommons.org/licenses/by-sa/4.0/"));
        assert_eq!((l.commercial_use, l.derivatives, l.share_alike), (Some(true), Some(true), Some(true)));
        assert!(l.modification_allowed());
        let l = licence_from_cc_url(None);
        assert!(!l.modification_allowed(), "unknown licence must not allow changes");
        assert_eq!(licence_from_cc_url(Some("https://creativecommons.org/publicdomain/zero/1.0/")).derivatives, Some(true));
    }

    #[test]
    fn dedupe_merges_the_same_recording_only() {
        let list = vec![
            t("soundcloud", "1", "Night Drive (feat. Ava)", "Lumen", 201.0),
            t("jamendo", "9", "Night Drive", "LUMEN", 200.0),
            t("jamendo", "10", "Night Drive (Remix)", "Lumen", 240.0),
            t("jamendo", "11", "Night Drive (Slowed + Reverb)", "Lumen", 250.0),
            t("local", "5", "Night Drive", "Lumen", 199.5),
            t("jamendo", "12", "Night Drive", "Other Artist", 200.0),
        ];
        let out = dedupe(list);
        // local wins for the original; remix, slowed version and the other artist stay separate.
        assert_eq!(out.len(), 4, "{:#?}", out.iter().map(|x| &x.id).collect::<Vec<_>>());
        let main = out.iter().find(|x| x.id == "local:5").unwrap();
        assert_eq!(main.also_on.len(), 2);
        assert!(out.iter().any(|x| x.id == "jamendo:10"));
        assert!(out.iter().any(|x| x.id == "jamendo:11"));
    }

    #[test]
    fn durations_far_apart_are_different_recordings() {
        let a = t("local", "1", "Song", "A", 180.0);
        let b = t("jamendo", "2", "Song", "A", 260.0);
        assert!(!same_recording(&a, &b));
    }
}
