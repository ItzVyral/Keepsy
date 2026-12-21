//! TMDB (The Movie Database) API v3 client.
//!
//! Accepts either a v3 API key (sent as `api_key`) or a v4 "API Read Access
//! Token" (sent as a Bearer header). Get one for free at
//! https://www.themoviedb.org/settings/api

use std::collections::HashMap;

use serde::de::DeserializeOwned;
use serde::Deserialize;

use super::models::*;
use crate::error::{http_status_message, AppError, AppResult};

pub const API: &str = "https://api.themoviedb.org/3";
pub const IMAGE_BASE: &str = "https://image.tmdb.org/t/p";

#[derive(Clone)]
pub struct Tmdb {
    pub http: reqwest::Client,
    pub key: String,
    pub language: String,
    pub region: String,
    pub include_adult: bool,
}

#[derive(Deserialize)]
struct Paged<T> {
    #[serde(default)]
    results: Vec<T>,
    #[serde(default)]
    total_results: i64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct RawItem {
    id: i64,
    media_type: Option<String>,
    title: Option<String>,
    name: Option<String>,
    original_title: Option<String>,
    original_name: Option<String>,
    original_language: String,
    release_date: Option<String>,
    first_air_date: Option<String>,
    overview: String,
    poster_path: Option<String>,
    backdrop_path: Option<String>,
    genre_ids: Vec<i32>,
    genres: Vec<Genre>,
    vote_average: f64,
    vote_count: i32,
    popularity: f64,
    origin_country: Vec<String>,
    runtime: Option<i32>,
    episode_run_time: Vec<i32>,
}

impl RawItem {
    fn into_summary(self, forced_type: Option<&str>, genre_names: &HashMap<i32, String>) -> Option<MediaSummary> {
        let media_type = forced_type.map(str::to_string).or(self.media_type.clone())?;
        if media_type != "movie" && media_type != "tv" {
            return None;
        }
        let mut genre_ids = self.genre_ids.clone();
        if genre_ids.is_empty() {
            genre_ids = self.genres.iter().map(|g| g.id).collect();
        }
        let genres: Vec<String> = if !self.genres.is_empty() {
            self.genres.iter().map(|g| g.name.clone()).collect()
        } else {
            genre_ids.iter().filter_map(|id| genre_names.get(id).cloned()).collect()
        };
        let date = if media_type == "movie" { self.release_date.clone() } else { self.first_air_date.clone() };
        let date = date.filter(|d| !d.is_empty());
        let title = self.title.clone().or(self.name.clone()).unwrap_or_default();
        let original_title = self.original_title.clone().or(self.original_name.clone()).unwrap_or_default();
        let runtime = self.runtime.or_else(|| self.episode_run_time.first().copied()).filter(|r| *r > 0);
        Some(MediaSummary {
            tmdb_id: self.id,
            is_anime: detect_anime(&genre_ids, &self.original_language, &self.origin_country),
            media_type,
            title,
            original_title,
            original_language: self.original_language,
            year: year_of(date.as_deref()),
            release_date: date,
            overview: self.overview,
            poster_path: self.poster_path,
            backdrop_path: self.backdrop_path,
            genre_ids,
            genres,
            vote: (self.vote_average * 10.0).round() / 10.0,
            vote_count: self.vote_count,
            popularity: self.popularity,
            runtime,
            origin_country: self.origin_country,
        })
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawDetails {
    #[serde(flatten)]
    item: RawItem,
    tagline: String,
    status: String,
    spoken_languages: Vec<RawLang>,
    seasons: Vec<RawSeason>,
    number_of_seasons: Option<i32>,
    number_of_episodes: Option<i32>,
    next_episode_to_air: Option<RawEpisode>,
    last_episode_to_air: Option<RawEpisode>,
    imdb_id: Option<String>,
    external_ids: Option<RawExternal>,
    credits: Option<RawCredits>,
    videos: Option<Paged<RawVideo>>,
    alternative_titles: Option<RawAltTitles>,
    recommendations: Option<Paged<RawItem>>,
    belongs_to_collection: Option<RawCollection>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawLang {
    english_name: String,
    name: String,
    iso_639_1: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawSeason {
    season_number: i32,
    name: String,
    episode_count: i32,
    air_date: Option<String>,
    poster_path: Option<String>,
    overview: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawEpisode {
    season_number: i32,
    episode_number: i32,
    name: String,
    overview: String,
    air_date: Option<String>,
    runtime: Option<i32>,
    still_path: Option<String>,
    vote_average: f64,
    episode_type: Option<String>,
}

impl From<RawEpisode> for Episode {
    fn from(e: RawEpisode) -> Self {
        Episode {
            season_number: e.season_number,
            episode_number: e.episode_number,
            name: e.name,
            overview: e.overview,
            air_date: e.air_date.filter(|d| !d.is_empty()),
            runtime: e.runtime,
            still_path: e.still_path,
            vote: e.vote_average,
            episode_type: e.episode_type,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawExternal {
    imdb_id: Option<String>,
    tvdb_id: Option<i64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawCredits {
    cast: Vec<RawCast>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawCast {
    name: String,
    character: String,
    profile_path: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawVideo {
    site: String,
    key: String,
    #[serde(rename = "type")]
    kind: String,
    official: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawAltTitles {
    titles: Vec<RawAltTitle>,
    results: Vec<RawAltTitle>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawAltTitle {
    title: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawCollection {
    id: i64,
    name: String,
    poster_path: Option<String>,
}

#[derive(Deserialize)]
struct RawGenres {
    genres: Vec<Genre>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawSeasonDetails {
    episodes: Vec<RawEpisode>,
}

#[derive(Deserialize)]
struct TmdbError {
    status_message: Option<String>,
}

pub struct SearchPage {
    pub results: Vec<MediaSummary>,
    pub total: i64,
}

impl Tmdb {
    fn is_bearer(&self) -> bool {
        self.key.starts_with("eyJ")
    }

    async fn get<T: DeserializeOwned>(&self, path: &str, params: &[(&str, String)]) -> AppResult<T> {
        let mut req = self.http.get(format!("{API}{path}"));
        let mut q: Vec<(&str, String)> = params.to_vec();
        if !params.iter().any(|(k, _)| *k == "language") {
            q.push(("language", self.language.clone()));
        }
        if self.is_bearer() {
            req = req.bearer_auth(&self.key);
        } else {
            q.push(("api_key", self.key.clone()));
        }
        let resp = req.query(&q).send().await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            let detail = serde_json::from_str::<TmdbError>(&body).ok().and_then(|e| e.status_message);
            tracing::warn!(path, status = status.as_u16(), "tmdb request failed");
            return Err(AppError::integration(match (status.as_u16(), detail) {
                (401, _) => "TMDB refuse la clé API. Vérifiez-la dans Paramètres › Intégrations.".to_string(),
                (404, _) => "Ce titre est introuvable sur TMDB.".to_string(),
                (_, Some(d)) => format!("TMDB : {d}"),
                (c, None) => format!("TMDB : {}", http_status_message(c)),
            }));
        }
        Ok(resp.json::<T>().await?)
    }

    pub async fn genres(&self, media_type: &str) -> AppResult<Vec<Genre>> {
        let r: RawGenres = self.get(&format!("/genre/{media_type}/list"), &[]).await?;
        Ok(r.genres)
    }

    /// Validates the key with a cheap authenticated call.
    pub async fn ping(&self) -> AppResult<String> {
        let _: serde_json::Value = self.get("/configuration", &[]).await?;
        Ok(if self.is_bearer() { "Connecté (jeton v4)".into() } else { "Connecté (clé v3)".into() })
    }

    pub async fn search(
        &self,
        kind: &str,
        query: &str,
        year: Option<i32>,
        page: u32,
        genres: &HashMap<i32, String>,
    ) -> AppResult<SearchPage> {
        let mut params = vec![
            ("query", query.to_string()),
            ("page", page.max(1).to_string()),
            ("include_adult", self.include_adult.to_string()),
        ];
        if let Some(y) = year {
            match kind {
                "movie" => params.push(("year", y.to_string())),
                "tv" => params.push(("first_air_date_year", y.to_string())),
                _ => {}
            }
        }
        let r: Paged<RawItem> = self.get(&format!("/search/{kind}"), &params).await?;
        let forced = if kind == "multi" { None } else { Some(kind) };
        Ok(SearchPage {
            total: r.total_results,
            results: r.results.into_iter().filter_map(|i| i.into_summary(forced, genres)).collect(),
        })
    }

    pub async fn discover(
        &self,
        media_type: &str,
        params: Vec<(&str, String)>,
        genres: &HashMap<i32, String>,
    ) -> AppResult<SearchPage> {
        let mut params = params;
        params.push(("include_adult", self.include_adult.to_string()));
        let r: Paged<RawItem> = self.get(&format!("/discover/{media_type}"), &params).await?;
        Ok(SearchPage {
            total: r.total_results,
            results: r.results.into_iter().filter_map(|i| i.into_summary(Some(media_type), genres)).collect(),
        })
    }

    pub async fn trending(&self, media_type: &str, window: &str, genres: &HashMap<i32, String>) -> AppResult<Vec<MediaSummary>> {
        let r: Paged<RawItem> = self.get(&format!("/trending/{media_type}/{window}"), &[]).await?;
        let forced = if media_type == "all" { None } else { Some(media_type) };
        Ok(r.results.into_iter().filter_map(|i| i.into_summary(forced, genres)).collect())
    }

    pub async fn list(&self, media_type: &str, list: &str, genres: &HashMap<i32, String>) -> AppResult<Vec<MediaSummary>> {
        let r: Paged<RawItem> =
            self.get(&format!("/{media_type}/{list}"), &[("region", self.region.clone())]).await?;
        Ok(r.results.into_iter().filter_map(|i| i.into_summary(Some(media_type), genres)).collect())
    }

    pub async fn details(&self, media_type: &str, id: i64, genres: &HashMap<i32, String>) -> AppResult<MediaDetails> {
        let lang_prefix = self.language.split('-').next().unwrap_or("fr").to_string();
        let raw: RawDetails = self
            .get(
                &format!("/{media_type}/{id}"),
                &[
                    ("append_to_response", "credits,external_ids,videos,alternative_titles,recommendations".into()),
                    ("include_video_language", format!("{lang_prefix},en,null")),
                ],
            )
            .await?;
        let ext = raw.external_ids.unwrap_or_default();
        let imdb_id = raw.imdb_id.clone().or(ext.imdb_id).filter(|s| !s.is_empty());
        let trailer = raw.videos.map(|v| v.results).unwrap_or_default().into_iter()
            .filter(|v| v.site == "YouTube" && (v.kind == "Trailer" || v.kind == "Teaser"))
            .max_by_key(|v| (v.kind == "Trailer", v.official))
            .map(|v| v.key);
        let alt = raw.alternative_titles.map(|a| {
            let mut t: Vec<String> = a.titles.into_iter().chain(a.results).map(|t| t.title).collect();
            t.sort();
            t.dedup();
            t
        }).unwrap_or_default();
        let recommendations = raw.recommendations.map(|p| p.results).unwrap_or_default()
            .into_iter().filter_map(|i| i.into_summary(Some(media_type), genres)).take(12).collect();
        let seasons = raw.seasons.into_iter().map(|s| SeasonSummary {
            is_special: s.season_number == 0,
            season_number: s.season_number,
            name: s.name,
            episode_count: s.episode_count,
            air_date: s.air_date.filter(|d| !d.is_empty()),
            poster_path: s.poster_path,
            overview: s.overview,
        }).collect();
        let spoken = raw.spoken_languages.into_iter()
            .map(|l| if !l.name.is_empty() { l.name } else if !l.english_name.is_empty() { l.english_name } else { l.iso_639_1 })
            .collect();
        let summary = raw.item.into_summary(Some(media_type), genres)
            .ok_or_else(|| AppError::internal("Réponse TMDB incomplète."))?;
        Ok(MediaDetails {
            summary,
            tagline: raw.tagline,
            status: raw.status,
            spoken_languages: spoken,
            alternative_titles: alt,
            seasons,
            number_of_seasons: raw.number_of_seasons,
            number_of_episodes: raw.number_of_episodes,
            next_episode: raw.next_episode_to_air.map(Into::into),
            last_episode: raw.last_episode_to_air.map(Into::into),
            imdb_id,
            tvdb_id: ext.tvdb_id,
            cast: raw.credits.map(|c| c.cast).unwrap_or_default().into_iter().take(12)
                .map(|c| CastMember { name: c.name, character: c.character, profile_path: c.profile_path }).collect(),
            trailer_youtube_key: trailer,
            collection: raw.belongs_to_collection.map(|c| CollectionRef { id: c.id, name: c.name, poster_path: c.poster_path }),
            recommendations,
            related: Vec::new(),
        })
    }

    pub async fn season(&self, tv_id: i64, season: i32) -> AppResult<Vec<Episode>> {
        let r: RawSeasonDetails = self.get(&format!("/tv/{tv_id}/season/{season}"), &[]).await?;
        Ok(r.episodes.into_iter().map(Into::into).collect())
    }

    pub async fn find_by_external(&self, source: &str, id: &str, genres: &HashMap<i32, String>) -> AppResult<Vec<MediaSummary>> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Found {
            movie_results: Vec<RawItem>,
            tv_results: Vec<RawItem>,
        }
        let r: Found = self.get(&format!("/find/{id}"), &[("external_source", source.to_string())]).await?;
        Ok(r.movie_results.into_iter().filter_map(|i| i.into_summary(Some("movie"), genres))
            .chain(r.tv_results.into_iter().filter_map(|i| i.into_summary(Some("tv"), genres)))
            .collect())
    }
}

pub fn image_url(path: &str, size: &str) -> String {
    format!("{IMAGE_BASE}/{size}{path}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multi_result() {
        let json = r#"{"page":1,"total_results":2,"results":[
            {"id":438631,"media_type":"movie","title":"Dune","original_title":"Dune","original_language":"en",
             "release_date":"2021-09-15","overview":"x","poster_path":"/a.jpg","genre_ids":[878,12],"vote_average":7.78,"vote_count":10,"popularity":50.0},
            {"id":1429,"media_type":"tv","name":"L'Attaque des Titans","original_name":"進撃の巨人","original_language":"ja",
             "first_air_date":"2013-04-07","genre_ids":[16,10759],"origin_country":["JP"]},
            {"id":1,"media_type":"person","name":"Someone"}
        ]}"#;
        let p: Paged<RawItem> = serde_json::from_str(json).unwrap();
        let genres = HashMap::from([(878, "Science-Fiction".to_string())]);
        let s: Vec<_> = p.results.into_iter().filter_map(|i| i.into_summary(None, &genres)).collect();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].year, Some(2021));
        assert_eq!(s[0].genres, vec!["Science-Fiction"]);
        assert_eq!(s[0].vote, 7.8);
        assert!(s[1].is_anime);
        assert_eq!(s[1].original_title, "進撃の巨人");
    }
}
