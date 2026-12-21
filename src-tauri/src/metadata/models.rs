use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct MediaSummary {
    #[ts(type = "number")]
    pub tmdb_id: i64,
    /// "movie" | "tv"
    pub media_type: String,
    pub title: String,
    pub original_title: String,
    pub original_language: String,
    pub year: Option<i32>,
    pub release_date: Option<String>,
    pub overview: String,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    pub genre_ids: Vec<i32>,
    pub genres: Vec<String>,
    pub vote: f64,
    pub vote_count: i32,
    pub popularity: f64,
    pub is_anime: bool,
    pub runtime: Option<i32>,
    pub origin_country: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SeasonSummary {
    pub season_number: i32,
    pub name: String,
    pub episode_count: i32,
    pub air_date: Option<String>,
    pub poster_path: Option<String>,
    pub overview: String,
    /// Season 0 on TMDB holds specials / OAV.
    pub is_special: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Episode {
    pub season_number: i32,
    pub episode_number: i32,
    pub name: String,
    pub overview: String,
    pub air_date: Option<String>,
    pub runtime: Option<i32>,
    pub still_path: Option<String>,
    pub vote: f64,
    /// "standard" | "finale" | "mid_season" ... from TMDB, if any
    pub episode_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct CastMember {
    pub name: String,
    pub character: String,
    pub profile_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct MediaDetails {
    pub summary: MediaSummary,
    pub tagline: String,
    pub status: String,
    /// Languages spoken in the work itself (TMDB), not available audio tracks.
    pub spoken_languages: Vec<String>,
    pub alternative_titles: Vec<String>,
    pub seasons: Vec<SeasonSummary>,
    pub number_of_seasons: Option<i32>,
    pub number_of_episodes: Option<i32>,
    pub next_episode: Option<Episode>,
    pub last_episode: Option<Episode>,
    pub imdb_id: Option<String>,
    #[ts(type = "number | null")]
    pub tvdb_id: Option<i64>,
    pub cast: Vec<CastMember>,
    pub trailer_youtube_key: Option<String>,
    pub collection: Option<CollectionRef>,
    pub recommendations: Vec<MediaSummary>,
    /// Anime only: movies/specials related by title (OAV, films).
    pub related: Vec<MediaSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct CollectionRef {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    pub poster_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Genre {
    pub id: i32,
    pub name: String,
}

pub const GENRE_ANIMATION: i32 = 16;
pub const GENRE_DOCUMENTARY: i32 = 99;

/// Anime = animation of Japanese origin (language or production country).
pub fn detect_anime(genre_ids: &[i32], original_language: &str, origin_country: &[String]) -> bool {
    genre_ids.contains(&GENRE_ANIMATION)
        && (original_language == "ja" || origin_country.iter().any(|c| c == "JP"))
}

pub fn year_of(date: Option<&str>) -> Option<i32> {
    date.and_then(|d| d.get(0..4)).and_then(|y| y.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anime_detection() {
        assert!(detect_anime(&[16, 10759], "ja", &[]));
        assert!(detect_anime(&[16], "en", &["JP".into()]));
        assert!(!detect_anime(&[16], "en", &["US".into()]));
        assert!(!detect_anime(&[18], "ja", &["JP".into()]));
    }

    #[test]
    fn years() {
        assert_eq!(year_of(Some("2021-09-15")), Some(2021));
        assert_eq!(year_of(Some("")), None);
        assert_eq!(year_of(None), None);
    }
}
