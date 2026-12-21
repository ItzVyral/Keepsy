//! Metadata domain: TMDB access, caching and the local `media` table.

pub mod models;
pub mod tmdb;

use std::collections::HashMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::State;
use ts_rs::TS;

use crate::database::now;
use crate::error::{AppError, AppResult};
use crate::settings::secrets;
use crate::state::AppState;
pub use models::*;
use tmdb::Tmdb;

pub const TMDB_SECRET: &str = "tmdb.api_key";

pub async fn client(state: &AppState) -> AppResult<Tmdb> {
    let key = secrets::get(TMDB_SECRET)?.ok_or_else(|| {
        AppError::NotConfigured(
            "TMDB n'est pas configuré. Ajoutez votre clé API gratuite dans Paramètres › Intégrations › TMDB.".into(),
        )
    })?;
    let s = state.settings().await;
    Ok(Tmdb {
        http: state.http().await,
        key,
        language: s.metadata.language.clone(),
        region: s.metadata.region.clone(),
        include_adult: s.metadata.include_adult,
    })
}

// ---------------------------------------------------------------- cache

pub async fn cache_get<T: DeserializeOwned>(pool: &SqlitePool, key: &str) -> Option<T> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM metadata_cache WHERE key = ? AND expires_at > ?")
        .bind(key)
        .bind(now())
        .fetch_optional(pool)
        .await
        .ok()
        .flatten();
    row.and_then(|(v,)| serde_json::from_str(&v).ok())
}

pub async fn cache_put<T: Serialize>(pool: &SqlitePool, key: &str, value: &T, ttl_secs: i64) {
    if let Ok(json) = serde_json::to_string(value) {
        let _ = sqlx::query(
            "INSERT INTO metadata_cache (key, value, expires_at) VALUES (?, ?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, expires_at = excluded.expires_at",
        )
        .bind(key)
        .bind(json)
        .bind(now() + ttl_secs)
        .execute(pool)
        .await;
    }
}

pub async fn cache_purge(pool: &SqlitePool) {
    let _ = sqlx::query("DELETE FROM metadata_cache WHERE expires_at <= ?").bind(now()).execute(pool).await;
}

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;

/// id → localized genre name, both movie and tv lists merged.
pub async fn genre_map(state: &AppState, t: &Tmdb) -> HashMap<i32, String> {
    let key = format!("genres:{}", t.language);
    if let Some(m) = cache_get::<HashMap<i32, String>>(&state.db, &key).await {
        return m;
    }
    let mut map = HashMap::new();
    for kind in ["movie", "tv"] {
        match t.genres(kind).await {
            Ok(list) => map.extend(list.into_iter().map(|g| (g.id, g.name))),
            Err(e) => tracing::warn!(error = %e, "genre list failed"),
        }
    }
    if !map.is_empty() {
        cache_put(&state.db, &key, &map, 7 * DAY).await;
    }
    map
}

pub async fn details_cached(state: &AppState, t: &Tmdb, media_type: &str, id: i64) -> AppResult<MediaDetails> {
    validate_type(media_type)?;
    let key = format!("details:{}:{media_type}:{id}", t.language);
    if let Some(d) = cache_get::<MediaDetails>(&state.db, &key).await {
        return Ok(d);
    }
    let genres = genre_map(state, t).await;
    let mut d = t.details(media_type, id, &genres).await?;
    if d.summary.is_anime && media_type == "tv" {
        d.related = related_anime_movies(t, &d, &genres).await;
    }
    cache_put(&state.db, &key, &d, DAY).await;
    Ok(d)
}

/// Anime films / OAV linked to a series: animated Japanese movies whose title
/// (original or localized) starts with the series' title.
async fn related_anime_movies(t: &Tmdb, d: &MediaDetails, genres: &HashMap<i32, String>) -> Vec<MediaSummary> {
    let mut out: Vec<MediaSummary> = Vec::new();
    let names = [d.summary.title.clone(), d.summary.original_title.clone()];
    for name in names.iter().filter(|n| !n.is_empty()) {
        if let Ok(p) = t.search("movie", name, None, 1, genres).await {
            for m in p.results {
                let base = normalize_title(name);
                let matches = normalize_title(&m.title).starts_with(&base)
                    || normalize_title(&m.original_title).starts_with(&base);
                if m.genre_ids.contains(&GENRE_ANIMATION) && matches && !out.iter().any(|o| o.tmdb_id == m.tmdb_id) {
                    out.push(m);
                }
            }
        }
    }
    out.sort_by(|a, b| a.release_date.cmp(&b.release_date));
    out
}

pub fn validate_type(media_type: &str) -> AppResult<()> {
    if media_type == "movie" || media_type == "tv" {
        Ok(())
    } else {
        Err(AppError::validation("Type de média inconnu."))
    }
}

/// Lowercase, accents stripped, punctuation removed, collapsed spaces.
pub fn normalize_title(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let c = match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' | 'À' | 'Á' | 'Â' | 'Ä' => 'a',
            'ç' | 'Ç' => 'c',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Î' | 'Ï' => 'i',
            'ñ' => 'n',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'Ô' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Û' | 'Ü' => 'u',
            'ÿ' => 'y',
            'œ' => 'o',
            'æ' => 'a',
            c => c,
        };
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else {
            out.push(' ');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------- local media rows

#[derive(Debug, Clone, Serialize, Deserialize, TS, sqlx::FromRow)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct LocalMedia {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub tmdb_id: i64,
    pub media_type: String,
    pub is_anime: bool,
    pub title: String,
    pub original_title: String,
    pub year: Option<i32>,
    pub overview: String,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    pub genres: String,
    pub vote: Option<f64>,
    pub runtime: Option<i32>,
    pub favorite: bool,
    pub view_count: i32,
    #[ts(type = "number | null")]
    pub last_viewed: Option<i64>,
    #[ts(type = "number")]
    pub added_at: i64,
}

/// Inserts or refreshes a media row from TMDB data and returns its id.
pub async fn upsert_media(pool: &SqlitePool, m: &MediaSummary) -> AppResult<i64> {
    let genres = serde_json::to_string(&m.genres)?;
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO media (tmdb_id, media_type, is_anime, title, original_title, year, overview, poster_path, backdrop_path, genres, vote, runtime, added_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(tmdb_id, media_type) DO UPDATE SET
            is_anime = excluded.is_anime, title = excluded.title, original_title = excluded.original_title,
            year = excluded.year, overview = excluded.overview, poster_path = excluded.poster_path,
            backdrop_path = excluded.backdrop_path, genres = excluded.genres, vote = excluded.vote,
            runtime = COALESCE(excluded.runtime, media.runtime)
         RETURNING id",
    )
    .bind(m.tmdb_id)
    .bind(&m.media_type)
    .bind(m.is_anime)
    .bind(&m.title)
    .bind(&m.original_title)
    .bind(m.year)
    .bind(&m.overview)
    .bind(&m.poster_path)
    .bind(&m.backdrop_path)
    .bind(genres)
    .bind(m.vote)
    .bind(m.runtime)
    .bind(now())
    .fetch_one(pool)
    .await?;
    Ok(id)
}

pub async fn find_local(pool: &SqlitePool, media_type: &str, tmdb_id: i64) -> AppResult<Option<LocalMedia>> {
    Ok(sqlx::query_as::<_, LocalMedia>("SELECT * FROM media WHERE media_type = ? AND tmdb_id = ?")
        .bind(media_type)
        .bind(tmdb_id)
        .fetch_optional(pool)
        .await?)
}

// ---------------------------------------------------------------- commands

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct LocalState {
    pub favorite: bool,
    pub view_count: i32,
    pub file_count: i32,
    #[ts(type = "number")]
    pub total_size: i64,
    pub episodes_on_disk: Vec<EpisodeKey>,
    pub active_downloads: i32,
}

#[derive(Debug, Clone, Serialize, TS, sqlx::FromRow)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeKey {
    pub season: i32,
    pub episode: i32,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DetailsResponse {
    pub details: MediaDetails,
    pub local: LocalState,
}

async fn local_state(pool: &SqlitePool, media_type: &str, tmdb_id: i64) -> AppResult<LocalState> {
    let local = find_local(pool, media_type, tmdb_id).await?;
    let (file_count, total_size, episodes) = if let Some(l) = &local {
        let (c, s): (i64, Option<i64>) =
            sqlx::query_as("SELECT COUNT(*), SUM(size) FROM media_files WHERE media_id = ? AND missing = 0")
                .bind(l.id)
                .fetch_one(pool)
                .await?;
        let eps: Vec<EpisodeKey> = sqlx::query_as(
            "SELECT DISTINCT season, episode FROM media_files WHERE media_id = ? AND missing = 0 AND season IS NOT NULL AND episode IS NOT NULL",
        )
        .bind(l.id)
        .fetch_all(pool)
        .await?;
        (c as i32, s.unwrap_or(0), eps)
    } else {
        (0, 0, vec![])
    };
    let (active,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM downloads WHERE tmdb_id = ? AND media_type = ? AND status IN ('queued','sending','downloading','paused','stalled','queued_client','moving')",
    )
    .bind(tmdb_id)
    .bind(media_type)
    .fetch_one(pool)
    .await?;
    Ok(LocalState {
        favorite: local.as_ref().map(|l| l.favorite).unwrap_or(false),
        view_count: local.as_ref().map(|l| l.view_count).unwrap_or(0),
        file_count,
        total_size,
        episodes_on_disk: episodes,
        active_downloads: active as i32,
    })
}

/// Full details for a title. Opening a title counts as a consultation (history + "most viewed").
#[tauri::command]
pub async fn media_details(
    state: State<'_, AppState>,
    media_type: String,
    tmdb_id: i64,
    record_view: Option<bool>,
) -> AppResult<DetailsResponse> {
    let t = client(&state).await?;
    let details = details_cached(&state, &t, &media_type, tmdb_id).await?;
    if record_view.unwrap_or(true) {
        let id = upsert_media(&state.db, &details.summary).await?;
        sqlx::query("UPDATE media SET view_count = view_count + 1, last_viewed = ? WHERE id = ?")
            .bind(now())
            .bind(id)
            .execute(&state.db)
            .await?;
    }
    let local = local_state(&state.db, &media_type, tmdb_id).await?;
    Ok(DetailsResponse { details, local })
}

#[tauri::command]
pub async fn media_season(state: State<'_, AppState>, tmdb_id: i64, season: i32) -> AppResult<Vec<Episode>> {
    if !(0..=200).contains(&season) {
        return Err(AppError::validation("Numéro de saison invalide."));
    }
    let t = client(&state).await?;
    let key = format!("season:{}:{tmdb_id}:{season}", t.language);
    if let Some(v) = cache_get::<Vec<Episode>>(&state.db, &key).await {
        return Ok(v);
    }
    let eps = t.season(tmdb_id, season).await?;
    cache_put(&state.db, &key, &eps, 12 * HOUR).await;
    Ok(eps)
}

#[tauri::command]
pub async fn media_toggle_favorite(state: State<'_, AppState>, summary: MediaSummary) -> AppResult<bool> {
    validate_type(&summary.media_type)?;
    let id = upsert_media(&state.db, &summary).await?;
    let (fav,): (bool,) = sqlx::query_as("UPDATE media SET favorite = NOT favorite WHERE id = ? RETURNING favorite")
        .bind(id)
        .fetch_one(&state.db)
        .await?;
    if fav {
        crate::database::log_activity(&state.db, "favorite", &format!("{} ajouté aux favoris", summary.title), Some(id)).await;
    }
    Ok(fav)
}

#[tauri::command]
pub async fn media_favorites(state: State<'_, AppState>) -> AppResult<Vec<LocalMedia>> {
    Ok(sqlx::query_as("SELECT * FROM media WHERE favorite = 1 ORDER BY title COLLATE NOCASE")
        .fetch_all(&state.db)
        .await?)
}

#[tauri::command]
pub async fn media_history(state: State<'_, AppState>, limit: Option<i64>) -> AppResult<Vec<LocalMedia>> {
    Ok(sqlx::query_as("SELECT * FROM media WHERE last_viewed IS NOT NULL ORDER BY last_viewed DESC LIMIT ?")
        .bind(limit.unwrap_or(100).clamp(1, 500))
        .fetch_all(&state.db)
        .await?)
}

#[tauri::command]
pub async fn media_history_clear(state: State<'_, AppState>) -> AppResult<()> {
    sqlx::query("UPDATE media SET last_viewed = NULL, view_count = 0").execute(&state.db).await?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ExploreSection {
    pub id: String,
    pub title: String,
    pub items: Vec<MediaSummary>,
}

/// Explore page rows. Each row is cached for a few hours.
#[tauri::command]
pub async fn explore_sections(state: State<'_, AppState>) -> AppResult<Vec<ExploreSection>> {
    let t = client(&state).await?;
    let key = format!("explore:{}", t.language);
    if let Some(v) = cache_get::<Vec<ExploreSection>>(&state.db, &key).await {
        return Ok(v);
    }
    let g = genre_map(&state, &t).await;
    let anime_params = || {
        vec![
            ("with_genres", GENRE_ANIMATION.to_string()),
            ("with_original_language", "ja".to_string()),
            ("sort_by", "popularity.desc".to_string()),
        ]
    };
    let (trending, now_playing, popular_tv, top_movies, anime, anime_movies, docs) = tokio::join!(
        t.trending("all", "week", &g),
        t.list("movie", "now_playing", &g),
        t.list("tv", "popular", &g),
        t.list("movie", "top_rated", &g),
        t.discover("tv", anime_params(), &g),
        t.discover("movie", anime_params(), &g),
        t.discover("movie", vec![("with_genres", GENRE_DOCUMENTARY.to_string()), ("sort_by", "popularity.desc".to_string())], &g),
    );
    let mut out = Vec::new();
    let mut push = |id: &str, title: &str, r: AppResult<Vec<MediaSummary>>| match r {
        Ok(items) if !items.is_empty() => out.push(ExploreSection { id: id.into(), title: title.into(), items }),
        Ok(_) => {}
        Err(e) => tracing::warn!(section = id, error = %e, "explore section failed"),
    };
    push("trending", "Tendances de la semaine", trending);
    push("now_playing", "Actuellement au cinéma", now_playing);
    push("popular_tv", "Séries populaires", popular_tv);
    push("anime", "Animés", anime.map(|p| p.results));
    push("anime_movies", "Films d'animation japonais", anime_movies.map(|p| p.results));
    push("top_movies", "Les mieux notés", top_movies);
    push("documentaries", "Documentaires", docs.map(|p| p.results));
    if out.is_empty() {
        return Err(AppError::integration("Impossible de charger le catalogue TMDB. Vérifiez votre connexion et votre clé API."));
    }
    cache_put(&state.db, &key, &out, 6 * HOUR).await;
    Ok(out)
}

#[tauri::command]
pub async fn metadata_genres(state: State<'_, AppState>) -> AppResult<Vec<Genre>> {
    let t = client(&state).await?;
    let mut v: Vec<Genre> = genre_map(&state, &t).await.into_iter().map(|(id, name)| Genre { id, name }).collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_titles() {
        assert_eq!(normalize_title("L'Âge de Glace : La Dérive"), "l age de glace la derive");
        assert_eq!(normalize_title("  Spider-Man:   No Way Home "), "spider man no way home");
    }

    #[tokio::test]
    async fn upsert_is_idempotent_and_cache_expires() {
        let pool = crate::database::memory().await;
        let m = MediaSummary {
            tmdb_id: 1, media_type: "movie".into(), title: "A".into(), original_title: "A".into(),
            original_language: "en".into(), year: Some(2020), release_date: None, overview: String::new(),
            poster_path: None, backdrop_path: None, genre_ids: vec![], genres: vec!["Drame".into()], vote: 7.0,
            vote_count: 1, popularity: 1.0, is_anime: false, runtime: Some(100), origin_country: vec![],
        };
        let a = upsert_media(&pool, &m).await.unwrap();
        let b = upsert_media(&pool, &m).await.unwrap();
        assert_eq!(a, b);
        cache_put(&pool, "k", &42, 100).await;
        assert_eq!(cache_get::<i32>(&pool, "k").await, Some(42));
        cache_put(&pool, "old", &1, -1).await;
        assert_eq!(cache_get::<i32>(&pool, "old").await, None);
    }
}
