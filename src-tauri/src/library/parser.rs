//! Extracts title / year / season / episode from a video path.

use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

use crate::search::release;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedFile {
    pub title: String,
    pub year: Option<i32>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub episode_end: Option<i32>,
    pub is_special: bool,
    pub resolution: Option<String>,
    pub source: Option<String>,
    pub codec: Option<String>,
    pub languages: Vec<String>,
}

impl ParsedFile {
    pub fn is_episode(&self) -> bool {
        self.episode.is_some()
    }
}

static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|[ .(\[_-])((?:19|20)\d{2})(?:$|[ .)\]_-])").unwrap());
static CUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[ ._\-\[\(])(S\d{1,2}[ ._-]?E\d{1,4}|S\d{1,2}\b|\d{1,2}x\d{2,3}|saison[ ._-]?\d|season[ ._-]?\d|episode[ ._-]?\d|ep[ ._-]?\d|2160p|1080p|720p|480p|4k|uhd|multi|vff|vf2?|truefrench|french|vostfr|vo|bluray|blu-ray|web-?dl|webrip|hdtv|dvdrip|bdrip|x26[45]|h\.?26[45]|hevc|remux|integrale|complete|proper|repack)(?:$|[ ._\-\]\)])").unwrap()
});
static NXM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|[ ._-])(\d{1,2})x(\d{2,3})(?:$|[ ._-])").unwrap());
static SEASON_DIR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:saison|season|s)[ ._-]?(\d{1,2})$|^specials?$|^(?:oav|ova|oad)s?$").unwrap());
static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]*\]|\{[^}]*\}").unwrap());
static ANIME_DASH_EP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s-\s(\d{1,4})(?:v\d)?(?:\s|$)").unwrap());
static SPECIAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|[ ._\-\[\(])(OAV|OVA|OAD|special|sp\d{1,2})(?:$|[ ._\-\]\)])").unwrap());

/// Cleans a raw name fragment into a searchable title.
pub fn clean_title(raw: &str) -> String {
    let s = BRACKETS.replace_all(raw, " ");
    let s: String = s.chars().map(|c| if matches!(c, '.' | '_' | '(' | ')') { ' ' } else { c }).collect();
    let s = s.trim().trim_end_matches(['-', ' ']).trim();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn title_part(stem: &str) -> String {
    let no_brackets = BRACKETS.replace_all(stem, " ").to_string();
    let mut end = no_brackets.len();
    if let Some(m) = CUT.find(&no_brackets) {
        end = end.min(m.start());
    }
    // a year at the very start is part of the title ("1917 (2019)")
    if let Some(m) = YEAR.find_iter(&no_brackets).find(|m| m.start() > 0) {
        end = end.min(m.start());
    }
    if let Some(m) = ANIME_DASH_EP.find(&no_brackets) {
        end = end.min(m.start());
    }
    clean_title(&no_brackets[..end])
}

pub fn parse_path(path: &Path) -> ParsedFile {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let info = release::parse(stem);
    let mut p = ParsedFile {
        title: title_part(stem),
        year: YEAR.captures_iter(&BRACKETS.replace_all(stem, " ")).last().and_then(|c| c[1].parse().ok()),
        season: info.season,
        episode: info.episodes.first().copied(),
        episode_end: if info.episodes.len() > 1 { info.episodes.last().copied() } else { None },
        is_special: SPECIAL.is_match(stem),
        resolution: info.resolution,
        source: info.source,
        codec: info.video_codec,
        languages: info.languages,
    };
    if p.episode.is_none() {
        if let Some(c) = NXM.captures(stem) {
            p.season = c[1].parse().ok();
            p.episode = c[2].parse().ok();
        } else if let Some(c) = ANIME_DASH_EP.captures(&BRACKETS.replace_all(stem, " ")) {
            p.episode = c[1].parse().ok();
        }
    }
    // a year captured as "title" (e.g. "1917.mkv") is the title
    if p.title.is_empty() {
        if let Some(y) = p.year {
            p.title = y.to_string();
            p.year = None;
        }
    }

    // Walk up parent folders for missing context (series title, season, year).
    let mut parents = path.ancestors().skip(1).filter_map(|a| a.file_name().and_then(|n| n.to_str()));
    let title_from_parent = p.title.is_empty() || (p.is_episode() && p.title.len() < 2);
    for _ in 0..3 {
        let Some(dir) = parents.next() else { break };
        if let Some(c) = SEASON_DIR.captures(dir.trim()) {
            if p.season.is_none() {
                p.season = c.get(1).and_then(|m| m.as_str().parse().ok()).or(Some(0));
            }
            if c.get(1).is_none() {
                p.is_special = true;
            }
            continue;
        }
        if title_from_parent {
            let t = title_part(dir);
            if !t.is_empty() {
                p.title = t;
                if p.year.is_none() {
                    p.year = YEAR.captures(dir).and_then(|c| c[1].parse().ok());
                }
            }
        }
        break;
    }
    if p.is_special && p.season.is_none() && p.episode.is_some() {
        p.season = Some(0);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn pp(s: &str) -> ParsedFile {
        parse_path(&PathBuf::from(s))
    }

    #[test]
    fn movies() {
        let p = pp(r"D:\Films\Dune.Part.Two.2024.MULTi.1080p.WEB-DL.x264-GRP.mkv");
        assert_eq!(p.title, "Dune Part Two");
        assert_eq!(p.year, Some(2024));
        assert!(!p.is_episode());
        let p = pp(r"D:\Films\Le Fabuleux Destin d'Amélie Poulain (2001)\Amelie.mkv");
        assert_eq!(p.title, "Amelie");
        let p = pp(r"D:\Films\1917 (2019).mkv");
        assert_eq!(p.title, "1917");
        assert_eq!(p.year, Some(2019));
    }

    #[test]
    fn episodes() {
        let p = pp(r"D:\Series\The Bear\Saison 2\The.Bear.S02E03.FRENCH.720p.mkv");
        assert_eq!((p.title.as_str(), p.season, p.episode), ("The Bear", Some(2), Some(3)));
        let p = pp(r"D:\Series\Kaamelott\Season 1\S01E05.mkv");
        assert_eq!(p.title, "Kaamelott");
        assert_eq!(p.episode, Some(5));
        let p = pp(r"D:\Series\Friends\1x05 - The One.avi");
        assert_eq!((p.season, p.episode), (Some(1), Some(5)));
        let p = pp(r"D:\Series\Show\Show.S01E01E02.mkv");
        assert_eq!(p.episode, Some(1));
    }

    #[test]
    fn anime() {
        let p = pp(r"D:\Anime\Frieren\[SubsPlease] Sousou no Frieren - 05 (1080p) [ABCD1234].mkv");
        assert_eq!(p.title, "Sousou no Frieren");
        assert_eq!(p.episode, Some(5));
        assert_eq!(p.resolution.as_deref(), Some("1080p"));
        let p = pp(r"D:\Anime\Naruto\OAV\Naruto OAV 01.mkv");
        assert!(p.is_special);
    }
}
