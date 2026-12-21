//! Searching sources (releases) for a title through Prowlarr.
//!
//! Download URLs often embed the Prowlarr API key: they stay in the backend
//! cache and the UI only receives an opaque release id.

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use futures::StreamExt;
use tauri::{AppHandle, State};
use ts_rs::TS;

use crate::error::{AppError, AppResult};
use crate::integrations::prowlarr::{self, Prowlarr, RawRelease};
use crate::metadata::{self, normalize_title};
use crate::search::release::{self, ReleaseInfo};
use crate::state::AppState;

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct ReleaseSearchRequest {
    #[ts(type = "number")]
    pub tmdb_id: i64,
    pub media_type: String,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    /// Free text replacing the generated query.
    pub custom_query: Option<String>,
    /// When set, partial results are streamed with this id.
    pub search_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseView {
    pub id: String,
    pub title: String,
    pub indexer: String,
    pub protocol: String,
    #[ts(type = "number")]
    pub size: i64,
    #[ts(type = "number | null")]
    pub seeders: Option<i64>,
    #[ts(type = "number | null")]
    pub leechers: Option<i64>,
    pub publish_date: Option<String>,
    /// Declared by the release name, NOT verified.
    pub info: ReleaseInfo,
    #[ts(type = "number")]
    pub score: i64,
    /// How well the release name matches the title (0..1).
    pub title_match: f64,
    pub matches_request: bool,
    pub categories: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseSearchResponse {
    pub queries: Vec<String>,
    pub releases: Vec<ReleaseView>,
    pub errors: Vec<String>,
}

fn release_id(r: &RawRelease) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    r.guid.hash(&mut h);
    r.indexer_id.hash(&mut h);
    format!("{:016x}", h.finish())
}

pub async fn cached_release(pool: &SqlitePool, id: &str) -> Option<RawRelease> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM metadata_cache WHERE key = ? AND expires_at > ?")
        .bind(format!("release:{id}"))
        .bind(crate::database::now())
        .fetch_optional(pool)
        .await
        .ok()
        .flatten();
    row.and_then(|(v,)| serde_json::from_str::<CachedRelease>(&v).ok()).map(|c| c.into())
}

#[derive(Serialize, Deserialize)]
struct CachedRelease {
    guid: String,
    title: String,
    size: i64,
    indexer: String,
    indexer_id: i64,
    download_url: Option<String>,
    magnet_url: Option<String>,
    info_hash: Option<String>,
    protocol: String,
}

impl From<&RawRelease> for CachedRelease {
    fn from(r: &RawRelease) -> Self {
        Self {
            guid: r.guid.clone(),
            title: r.title.clone(),
            size: r.size,
            indexer: r.indexer.clone(),
            indexer_id: r.indexer_id,
            download_url: r.download_url.clone(),
            magnet_url: r.magnet_url.clone(),
            info_hash: r.info_hash.clone(),
            protocol: r.protocol.clone(),
        }
    }
}

impl From<CachedRelease> for RawRelease {
    fn from(c: CachedRelease) -> Self {
        RawRelease {
            guid: c.guid,
            title: c.title,
            size: c.size,
            indexer: c.indexer,
            indexer_id: c.indexer_id,
            download_url: c.download_url,
            magnet_url: c.magnet_url,
            info_hash: c.info_hash,
            protocol: c.protocol,
            ..Default::default()
        }
    }
}

/// Builds the search strings for a request.
pub fn build_queries(title: &str, original: &str, year: Option<i32>, media_type: &str, is_anime: bool, season: Option<i32>, episode: Option<i32>) -> Vec<String> {
    let mut names = vec![clean(title)];
    if !original.is_empty() && normalize_title(original) != normalize_title(title) && original.is_ascii() {
        names.push(clean(original));
    }
    let mut out = Vec::new();
    for n in &names {
        match (media_type, season, episode) {
            ("movie", _, _) => out.push(match year {
                Some(y) => format!("{n} {y}"),
                None => n.clone(),
            }),
            (_, Some(s), Some(e)) => {
                out.push(format!("{n} S{s:02}E{e:02}"));
                if is_anime {
                    // fansub releases often number episodes without season
                    out.push(format!("{n} {e:02}"));
                }
            }
            (_, Some(s), None) => {
                out.push(format!("{n} S{s:02}"));
                out.push(format!("{n} saison {s}"));
            }
            _ => out.push(n.clone()),
        }
    }
    out.dedup();
    out
}

fn clean(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '\'' { c } else { ' ' }).collect::<String>()
        .split_whitespace().collect::<Vec<_>>().join(" ")
}

fn matches_request(info: &ReleaseInfo, media_type: &str, season: Option<i32>, episode: Option<i32>) -> bool {
    if media_type == "movie" {
        return info.season.is_none() && info.episodes.is_empty();
    }
    match (season, episode) {
        (Some(s), Some(e)) => (info.season == Some(s) || info.season.is_none()) && (info.episodes.contains(&e) || (info.full_season && info.season == Some(s))),
        (Some(s), None) => info.season == Some(s) && (info.full_season || info.episodes.len() > 1),
        _ => true,
    }
}

pub const RELEASE_BATCH_EVENT: &str = "keepsy://release-batch";
/// One slow indexer must not hold back the others.
const PER_INDEXER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const PARALLEL_QUERIES: usize = 10;

/// Partial results pushed to the UI as each indexer answers.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseBatch {
    pub search_id: String,
    pub indexer: String,
    pub releases: Vec<ReleaseView>,
    pub error: Option<String>,
    pub done: u32,
    pub total: u32,
}

struct ViewContext {
    names: Vec<String>,
    media_type: String,
    season: Option<i32>,
    episode: Option<i32>,
    langs: Vec<String>,
    resolutions: Vec<String>,
}

fn to_view(r: &RawRelease, ctx: &ViewContext) -> ReleaseView {
    let info = release::parse(&r.title);
    let norm = normalize_title(&r.title);
    let title_match = ctx
        .names
        .iter()
        .map(|n| if norm.starts_with(n.as_str()) { 1.0 } else { strsim::jaro_winkler(&norm.chars().take(n.len() + 6).collect::<String>(), n) })
        .fold(0.0f64, f64::max);
    let matches = matches_request(&info, &ctx.media_type, ctx.season, ctx.episode);
    let score = release::score(&info, r.seeders.unwrap_or(0), &ctx.langs, &ctx.resolutions)
        + if matches { 500 } else { 0 }
        + (title_match * 300.0) as i64;
    ReleaseView {
        id: release_id(r),
        title: r.title.clone(),
        indexer: r.indexer.clone(),
        protocol: r.protocol.clone(),
        size: r.size,
        seeders: r.seeders,
        leechers: r.leechers,
        publish_date: r.publish_date.clone(),
        info,
        score,
        title_match,
        matches_request: matches,
        categories: r.categories.iter().map(|c| c.name.clone()).collect(),
    }
}

/// Enabled indexers, cached for a minute (the list rarely changes during a search session).
static ENABLED: std::sync::LazyLock<tokio::sync::Mutex<Option<(std::time::Instant, Vec<prowlarr::Indexer>)>>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(None));

async fn enabled_indexers(p: &Prowlarr) -> AppResult<Vec<prowlarr::Indexer>> {
    let mut g = ENABLED.lock().await;
    if let Some((at, v)) = g.as_ref() {
        if at.elapsed() < std::time::Duration::from_secs(60) {
            return Ok(v.clone());
        }
    }
    let v: Vec<_> = p.indexers().await?.into_iter().filter(|i| i.enable).collect();
    *g = Some((std::time::Instant::now(), v.clone()));
    Ok(v)
}

/// Searches every enabled indexer in parallel (not through Prowlarr's own fan-out, which
/// waits for the slowest one). Results stream to the UI through `keepsy://release-batch`;
/// the final, de-duplicated and ranked list is also returned.
#[tauri::command]
pub async fn releases_search(app: AppHandle, state: State<'_, AppState>, request: ReleaseSearchRequest) -> AppResult<ReleaseSearchResponse> {
    metadata::validate_type(&request.media_type)?;
    let cfg = crate::integrations::config(&state.db, "prowlarr").await?;
    let t = metadata::client(&state).await?;
    let d = metadata::details_cached(&state, &t, &request.media_type, request.tmdb_id).await?;
    let s = &d.summary;
    let queries = match request.custom_query.as_ref().map(|q| q.trim()).filter(|q| !q.is_empty()) {
        Some(q) => {
            if q.len() > 200 {
                return Err(AppError::validation("Requête trop longue."));
            }
            vec![q.to_string()]
        }
        None => build_queries(&s.title, &s.original_title, s.year, &s.media_type, s.is_anime, request.season, request.episode),
    };
    let cats = prowlarr::categories_for(&s.media_type, s.is_anime);
    let p = Prowlarr::new(state.http().await, cfg);
    let indexers = enabled_indexers(&p).await?;
    if indexers.is_empty() {
        return Err(AppError::NotConfigured(
            "Prowlarr n'a aucun indexeur actif : il ne peut chercher nulle part. Ajoutez vos indexeurs dans Prowlarr (Indexers › Add Indexer), puis relancez la recherche.".into(),
        ));
    }

    let settings = state.settings().await;
    let ctx = ViewContext {
        names: [s.title.as_str(), s.original_title.as_str()]
            .into_iter()
            .chain(d.alternative_titles.iter().map(|a| a.as_str()))
            .map(normalize_title)
            .filter(|n| !n.is_empty())
            .collect(),
        media_type: s.media_type.clone(),
        season: request.season,
        episode: request.episode,
        langs: settings.downloads.preferred_languages.clone(),
        resolutions: settings.downloads.preferred_resolutions.clone(),
    };
    let search_id = request.search_id.clone().unwrap_or_default();

    // one job per (indexer, query)
    let jobs: Vec<(prowlarr::Indexer, String)> =
        indexers.iter().flat_map(|ix| queries.iter().map(move |q| (ix.clone(), q.clone()))).collect();
    let total = jobs.len() as u32;
    let mut stream = futures::stream::iter(jobs.into_iter().map(|(ix, q)| {
        let p = &p;
        let cats = &cats;
        async move {
            let res = tokio::time::timeout(PER_INDEXER_TIMEOUT, p.search_indexer(&q, cats, ix.id)).await;
            (ix, res)
        }
    }))
    .buffer_unordered(PARALLEL_QUERIES);

    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<ReleaseView> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    let mut done = 0u32;
    while let Some((ix, res)) = stream.next().await {
        done += 1;
        let (batch, error) = match res {
            Ok(Ok(raw)) => {
                let mut views = Vec::new();
                for r in raw {
                    let view = to_view(&r, &ctx);
                    if seen.insert(view.id.clone()) {
                        crate::metadata::cache_put(&state.db, &format!("release:{}", view.id), &CachedRelease::from(&r), 6 * 3600).await;
                        views.push(view);
                    }
                }
                (views, None)
            }
            Ok(Err(e)) => (vec![], Some(format!("{} : {}", ix.name, e))),
            Err(_) => (vec![], Some(format!("{} : trop lent (plus de {} s), ignoré pour cette recherche", ix.name, PER_INDEXER_TIMEOUT.as_secs()))),
        };
        if let Some(e) = &error {
            if !errors.contains(e) {
                errors.push(e.clone());
            }
        }
        if !search_id.is_empty() {
            crate::events::emit(
                &app,
                RELEASE_BATCH_EVENT,
                ReleaseBatch { search_id: search_id.clone(), indexer: ix.name.clone(), releases: batch.clone(), error, done, total },
            );
        }
        out.extend(batch);
    }
    drop(stream);

    if out.is_empty() && errors.len() as u32 == total {
        return Err(AppError::integration(errors.remove(0)));
    }
    out.sort_by(|a, b| b.score.cmp(&a.score));
    tracing::info!(count = out.len(), indexers = indexers.len(), "release search done");
    Ok(ReleaseSearchResponse { queries, releases: out, errors })
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IndexersOverview {
    pub indexers: Vec<prowlarr::Indexer>,
    pub statuses: Vec<prowlarr::IndexerStatus>,
}

#[tauri::command]
pub async fn indexers_list(state: State<'_, AppState>) -> AppResult<IndexersOverview> {
    let cfg = crate::integrations::config(&state.db, "prowlarr").await?;
    let p = Prowlarr::new(state.http().await, cfg);
    let (indexers, statuses) = tokio::join!(p.indexers(), p.indexer_status());
    Ok(IndexersOverview { indexers: indexers?, statuses: statuses.unwrap_or_default() })
}

#[tauri::command]
pub async fn indexers_test_all(state: State<'_, AppState>) -> AppResult<serde_json::Value> {
    let cfg = crate::integrations::config(&state.db, "prowlarr").await?;
    Prowlarr::new(state.http().await, cfg).test_all().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries() {
        let q = build_queries("Dune : Deuxième partie", "Dune: Part Two", Some(2024), "movie", false, None, None);
        assert_eq!(q, vec!["Dune Deuxième partie 2024", "Dune Part Two 2024"]);
        let q = build_queries("Frieren", "葬送のフリーレン", None, "tv", true, Some(1), Some(5));
        assert_eq!(q, vec!["Frieren S01E05", "Frieren 05"]);
        let q = build_queries("Arcane", "Arcane", None, "tv", false, Some(2), None);
        assert_eq!(q, vec!["Arcane S02", "Arcane saison 2"]);
    }

    #[test]
    fn request_matching() {
        let ep = release::parse("Show.S01E05.1080p");
        assert!(matches_request(&ep, "tv", Some(1), Some(5)));
        assert!(!matches_request(&ep, "tv", Some(1), Some(6)));
        let pack = release::parse("Show.S01.1080p");
        assert!(matches_request(&pack, "tv", Some(1), None));
        assert!(matches_request(&pack, "tv", Some(1), Some(3)));
        assert!(!matches_request(&ep, "movie", None, None));
    }
}

// ---------------------------------------------------------------- indexer catalogue (Prowlarr)

static SCHEMA: std::sync::LazyLock<tokio::sync::Mutex<Option<(std::time::Instant, Vec<serde_json::Value>)>>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(None));

async fn schema(p: &Prowlarr, refresh: bool) -> AppResult<Vec<serde_json::Value>> {
    let mut guard = SCHEMA.lock().await;
    if let Some((at, s)) = guard.as_ref() {
        if !refresh && at.elapsed() < std::time::Duration::from_secs(3600) {
            return Ok(s.clone());
        }
    }
    let s = p.schema().await?;
    *guard = Some((std::time::Instant::now(), s.clone()));
    Ok(s)
}

async fn prowlarr(state: &AppState) -> AppResult<Prowlarr> {
    let cfg = crate::integrations::config(&state.db, "prowlarr").await?;
    Ok(Prowlarr::new(state.http().await, cfg))
}

/// All indexers Prowlarr can add, simplified for the UI.
#[tauri::command]
pub async fn indexers_catalog(state: State<'_, AppState>, refresh: Option<bool>) -> AppResult<Vec<prowlarr::IndexerDefinition>> {
    let p = prowlarr(&state).await?;
    let mut defs: Vec<_> = schema(&p, refresh.unwrap_or(false)).await?.iter().map(prowlarr::to_definition).collect();
    defs.retain(|d| !d.key.is_empty() && !d.name.is_empty());
    defs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(defs)
}

/// Adds the chosen indexer to Prowlarr with the values entered by the user.
#[tauri::command]
pub async fn indexer_add(state: State<'_, AppState>, key: String, values: serde_json::Map<String, serde_json::Value>) -> AppResult<prowlarr::Indexer> {
    if key.is_empty() || key.len() > 120 {
        return Err(AppError::validation("Indexeur inconnu."));
    }
    for (k, v) in &values {
        if k.len() > 80 || v.to_string().len() > 4096 {
            return Err(AppError::validation("Valeur trop longue."));
        }
    }
    let p = prowlarr(&state).await?;
    let all = schema(&p, false).await?;
    let def = all
        .iter()
        .find(|d| prowlarr::definition_key(d) == key)
        .ok_or_else(|| AppError::not_found("Cet indexeur n'existe plus dans Prowlarr. Actualisez le catalogue."))?;
    let body = prowlarr::build_indexer(def, &values, p.app_profile_id().await);
    let added = p.add_indexer(&body).await?;
    tracing::info!(indexer = %added.name, "indexer added to Prowlarr");
    crate::database::log_activity(&state.db, "indexer", &format!("Indexeur ajouté : {}", added.name), None).await;
    Ok(added)
}

#[tauri::command]
pub async fn indexer_remove(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    prowlarr(&state).await?.delete_indexer(id).await?;
    tracing::info!(indexer = id, "indexer removed from Prowlarr");
    Ok(())
}

#[tauri::command]
pub async fn indexer_test(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    prowlarr(&state).await?.test_indexer(id).await
}
