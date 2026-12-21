//! Parses scene/P2P release names ("Dune.2021.MULTi.1080p.BluRay.x265-GRP").
//!
//! Everything returned here is *declared by the release name*. It is never
//! presented as verified: the UI labels it as such, and real technical data
//! only comes from ffprobe once the file is on disk.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    /// "480p" | "720p" | "1080p" | "1440p" | "2160p"
    pub resolution: Option<String>,
    /// "WEB-DL" | "WEBRip" | "BluRay" | "Remux" | "HDTV" | "DVDRip" | "CAM"
    pub source: Option<String>,
    pub video_codec: Option<String>,
    pub audio: Option<String>,
    pub hdr: Vec<String>,
    /// Normalised language tags: VF, VFF, VFQ, VFI, VO, VOSTFR, VOSTEN, MULTI, + ISO names.
    pub languages: Vec<String>,
    pub season: Option<i32>,
    pub episodes: Vec<i32>,
    pub full_season: bool,
    pub group: Option<String>,
    pub proper: bool,
    pub repack: bool,
}

macro_rules! re {
    ($s:expr) => {
        LazyLock::new(|| Regex::new($s).unwrap())
    };
}

static RES: LazyLock<Regex> = re!(r"(?i)\b(2160p|4k|uhd|1440p|1080p|1080i|720p|576p|480p)\b");
static SOURCE: LazyLock<Regex> = re!(
    r"(?i)\b(remux|bdremux|blu-?ray|bdrip|brrip|bd|web-?dl|webdl|web-?rip|web|hdtv|dvdrip|dvd|hdrip|cam|ts|telesync|hdcam)\b"
);
static CODEC: LazyLock<Regex> = re!(r"(?i)\b(x\.?265|h\.?265|hevc|x\.?264|h\.?264|avc|av1|xvid|vp9)\b");
static AUDIO: LazyLock<Regex> =
    re!(r"(?i)\b(truehd|atmos|dts-?hd(?:[ .-]?ma)?|dts-?x|dts|e-?ac-?3|ddp?(?:5\.1|7\.1|2\.0)?|ac-?3|aac|flac|opus|mp3)\b");
static HDR: LazyLock<Regex> = re!(r"(?i)\b(hdr10\+|hdr10|hdr|dolby[ .]?vision|dv|hlg)\b");
static SXXEYY: LazyLock<Regex> = re!(r"(?i)\bS(\d{1,2})[ ._-]?E(\d{1,4})(?:[ ._-]?-?E?(\d{1,4}))*");
static EP_RANGE: LazyLock<Regex> = re!(r"(?i)S(\d{1,2})[ ._-]?E(\d{1,4})[ ._-]?-?[ ._-]?E(\d{1,4})");
static SEASON_ONLY: LazyLock<Regex> = re!(r"(?i)\b(?:S(\d{1,2})|saison[ ._-]?(\d{1,2})|season[ ._-]?(\d{1,2}))\b");
static INTEGRALE: LazyLock<Regex> = re!(r"(?i)\b(int[ée]grale|complete|complète|collection)\b");
static ANIME_EP: LazyLock<Regex> = re!(r"(?:^|[ ._\]\)-])-?[ ._]?(?:E|EP|Episode[ ._])?(\d{2,4})(?:v\d)?(?:[ ._\[\(-]|$)");
static GROUP: LazyLock<Regex> = re!(r"-([A-Za-z0-9]{2,20})(?:\.[a-z0-9]{2,4})?$");
static BRACKET_GROUP: LazyLock<Regex> = re!(r"^\[([^\]]{2,30})\]");

fn has(name: &str, pat: &str) -> bool {
    Regex::new(&format!(r"(?i)(?:^|[ ._\-\[\(]){pat}(?:$|[ ._\-\]\)])")).map(|r| r.is_match(name)).unwrap_or(false)
}

pub fn parse(name: &str) -> ReleaseInfo {
    let mut r = ReleaseInfo::default();

    r.resolution = RES.captures(name).map(|c| match c[1].to_lowercase().as_str() {
        "4k" | "uhd" | "2160p" => "2160p".to_string(),
        "1080i" => "1080p".to_string(),
        "576p" => "480p".to_string(),
        other => other.to_string(),
    });

    let sources: Vec<String> = SOURCE.find_iter(name).map(|m| m.as_str().to_lowercase().replace('-', "")).collect();
    r.source = if sources.iter().any(|s| s.contains("remux")) {
        Some("Remux".into())
    } else if sources.iter().any(|s| s == "webdl" || s == "web") {
        Some("WEB-DL".into())
    } else if sources.iter().any(|s| s == "webrip") {
        Some("WEBRip".into())
    } else if sources.iter().any(|s| matches!(s.as_str(), "bluray" | "bdrip" | "brrip" | "bd")) {
        Some("BluRay".into())
    } else if sources.iter().any(|s| s == "hdtv") {
        Some("HDTV".into())
    } else if sources.iter().any(|s| s.starts_with("dvd") || s == "hdrip") {
        Some("DVDRip".into())
    } else if sources.iter().any(|s| matches!(s.as_str(), "cam" | "hdcam" | "telesync")) {
        Some("CAM".into())
    } else {
        None
    };

    r.video_codec = CODEC.captures(name).map(|c| {
        let v = c[1].to_lowercase().replace('.', "");
        match v.as_str() {
            "x265" | "h265" | "hevc" => "HEVC".to_string(),
            "x264" | "h264" | "avc" => "H.264".to_string(),
            "av1" => "AV1".to_string(),
            "xvid" => "XviD".to_string(),
            _ => v.to_uppercase(),
        }
    });
    r.audio = AUDIO.captures(name).map(|c| c[1].to_uppercase().replace('.', " "));
    let mut hdr: Vec<String> = HDR
        .find_iter(name)
        .map(|m| match m.as_str().to_lowercase().replace([' ', '.'], "").as_str() {
            "dv" | "dolbyvision" => "Dolby Vision".to_string(),
            "hdr10+" => "HDR10+".to_string(),
            "hdr10" => "HDR10".to_string(),
            "hlg" => "HLG".to_string(),
            _ => "HDR".to_string(),
        })
        .collect();
    hdr.sort();
    hdr.dedup();
    r.hdr = hdr;

    r.languages = languages(name);

    // Episodes
    if let Some(c) = EP_RANGE.captures(name) {
        r.season = c[1].parse().ok();
        let a: i32 = c[2].parse().unwrap_or(0);
        let b: i32 = c[3].parse().unwrap_or(a);
        if b >= a && b - a < 500 {
            r.episodes = (a..=b).collect();
        }
    } else if let Some(c) = SXXEYY.captures(name) {
        r.season = c[1].parse().ok();
        if let Ok(e) = c[2].parse() {
            r.episodes = vec![e];
        }
    } else if let Some(c) = SEASON_ONLY.captures(name) {
        r.season = c.iter().skip(1).flatten().next().and_then(|m| m.as_str().parse().ok());
        r.full_season = true;
    } else if INTEGRALE.is_match(name) {
        r.full_season = true;
    } else if BRACKET_GROUP.is_match(name) {
        // fansub style: "[Group] Title - 05 [1080p]"
        let stripped = RES.replace_all(name, "");
        if let Some(c) = ANIME_EP.captures(&stripped) {
            if let Ok(e) = c[1].parse::<i32>() {
                if e < 2000 {
                    r.episodes = vec![e];
                }
            }
        }
    }

    r.group = BRACKET_GROUP
        .captures(name)
        .map(|c| c[1].to_string())
        .or_else(|| GROUP.captures(name.trim()).map(|c| c[1].to_string()));
    r.proper = has(name, "proper");
    r.repack = has(name, "repack");
    r
}

/// Language tags *declared* in the release name.
pub fn languages(name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    fn push(out: &mut Vec<String>, s: &str) {
        if !out.iter().any(|x| x == s) {
            out.push(s.to_string());
        }
    }
    macro_rules! add {
        ($s:expr) => {
            push(&mut out, $s)
        };
    }
    if has(name, "multi") || has(name, "multi[ ._-]?vf2?") || has(name, "dual") {
        add!("MULTI");
    }
    if has(name, "vostfr") || has(name, "subfrench") || has(name, "vost[ ._-]?fr") || has(name, "fr[ ._-]?sub") {
        add!("VOSTFR");
    }
    if has(name, "vosten") || has(name, "vost[ ._-]?en") || has(name, "engsub") {
        add!("VOSTEN");
    }
    if has(name, "truefrench") || has(name, "vff") {
        add!("VFF");
    }
    // VF2 = both French dubs (France + Québec)
    if has(name, "vf2") {
        add!("VFF");
        add!("VFQ");
    }
    if has(name, "vfq") || has(name, "french[ ._-]?canadian") {
        add!("VFQ");
    }
    if has(name, "vfi") {
        add!("VFI");
    }
    let has_vf_tag = has(name, "vf") || has(name, "vf2") || has(name, "french") || has(name, "truefrench") || has(name, "vff");
    if has_vf_tag && !out.iter().any(|x| x == "VOSTFR") {
        add!("VF");
    }
    if has(name, "vo") || has(name, "eng") || has(name, "english") {
        add!("VO");
    }
    if has(name, "jap") || has(name, "japanese") || has(name, "jpn") {
        add!("Japonais");
    }
    if has(name, "ita") || has(name, "italian") {
        add!("Italien");
    }
    if has(name, "spa") || has(name, "spanish") || has(name, "esp") {
        add!("Espagnol");
    }
    if has(name, "ger") || has(name, "german") {
        add!("Allemand");
    }
    out
}

/// Human score used to rank releases: prefers user languages & resolutions, then seeders.
pub fn score(info: &ReleaseInfo, seeders: i64, pref_langs: &[String], pref_res: &[String]) -> i64 {
    let mut s = 0i64;
    for (i, l) in pref_langs.iter().enumerate() {
        if info.languages.iter().any(|x| x.eq_ignore_ascii_case(l)) {
            s += 400 - (i as i64 * 50);
            break;
        }
    }
    for (i, r) in pref_res.iter().enumerate() {
        if info.resolution.as_deref() == Some(r.as_str()) {
            s += 300 - (i as i64 * 40);
            break;
        }
    }
    s += match info.source.as_deref() {
        Some("Remux") => 60,
        Some("BluRay") => 55,
        Some("WEB-DL") => 50,
        Some("WEBRip") => 35,
        Some("HDTV") => 20,
        Some("CAM") => -500,
        _ => 0,
    };
    if info.proper || info.repack {
        s += 10;
    }
    s + (seeders.clamp(0, 2000) as f64).sqrt() as i64 * 6
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movie_multi() {
        let r = parse("Dune.Part.Two.2024.MULTi.VFF.2160p.WEB-DL.DV.HDR10.x265.DDP5.1-GRP");
        assert_eq!(r.resolution.as_deref(), Some("2160p"));
        assert_eq!(r.source.as_deref(), Some("WEB-DL"));
        assert_eq!(r.video_codec.as_deref(), Some("HEVC"));
        assert!(r.languages.contains(&"MULTI".to_string()));
        assert!(r.languages.contains(&"VFF".to_string()));
        assert!(r.hdr.contains(&"Dolby Vision".to_string()));
        assert_eq!(r.group.as_deref(), Some("GRP"));
        assert!(r.episodes.is_empty());
    }

    #[test]
    fn episode_and_range() {
        let r = parse("The.Bear.S03E04.VOSTFR.1080p.WEBRip.x264-TEAM");
        assert_eq!(r.season, Some(3));
        assert_eq!(r.episodes, vec![4]);
        assert_eq!(r.languages, vec!["VOSTFR"]);
        assert_eq!(r.source.as_deref(), Some("WEBRip"));
        let r = parse("Show.S01E01-E03.FRENCH.720p.HDTV");
        assert_eq!(r.episodes, vec![1, 2, 3]);
        assert_eq!(r.resolution.as_deref(), Some("720p"));
        assert!(r.languages.contains(&"VF".to_string()));
    }

    #[test]
    fn season_pack() {
        let r = parse("Arcane.S02.MULTi.1080p.NF.WEB-DL.H264-AAA");
        assert_eq!(r.season, Some(2));
        assert!(r.full_season);
        let r = parse("Kaamelott Saison 3 Integrale FRENCH DVDRip");
        assert_eq!(r.season, Some(3));
        assert_eq!(r.source.as_deref(), Some("DVDRip"));
    }

    #[test]
    fn fansub_anime() {
        let r = parse("[SubsPlease] Frieren - 12 (1080p) [ABCDEF12].mkv");
        assert_eq!(r.group.as_deref(), Some("SubsPlease"));
        assert_eq!(r.episodes, vec![12]);
        assert_eq!(r.resolution.as_deref(), Some("1080p"));
    }

    #[test]
    fn remux_wins() {
        let r = parse("Heat.1995.2160p.UHD.BluRay.REMUX.HDR.HEVC.TrueHD.Atmos");
        assert_eq!(r.source.as_deref(), Some("Remux"));
        assert_eq!(r.audio.as_deref(), Some("TRUEHD"));
    }

    #[test]
    fn vf2_means_both_french_dubs() {
        let l = parse("Spider-Man.2026.MULTi.VF2.2160p.WEB.H265").languages;
        assert!(l.contains(&"MULTI".to_string()));
        assert!(l.contains(&"VFF".to_string()));
        assert!(l.contains(&"VFQ".to_string()));
    }

    #[test]
    fn no_false_language() {
        assert!(parse("Movie.2020.1080p.BluRay.x264-GRP").languages.is_empty());
        // "vostfr" must not also yield VF
        assert_eq!(parse("Movie.VOSTFR.720p").languages, vec!["VOSTFR"]);
    }

    #[test]
    fn scoring_prefers_language_then_resolution() {
        let pl = vec!["VF".to_string()];
        let pr = vec!["1080p".to_string()];
        let a = score(&parse("X.FRENCH.1080p.WEB-DL"), 5, &pl, &pr);
        let b = score(&parse("X.1080p.WEB-DL"), 500, &pl, &pr);
        let c = score(&parse("X.FRENCH.HDCAM"), 900, &pl, &pr);
        assert!(a > b);
        assert!(b > c);
    }
}
