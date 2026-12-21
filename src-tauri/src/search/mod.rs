//! Universal search: TMDB + local library, with typo tolerance and filters.

pub mod release;

use std::collections::HashMap;
use std::sync::LazyLock;

use futures::stream::{self, StreamExt};
use regex::Regex;
use serde::{Deserialize, Serialize};
use tauri::State;
use ts_rs::TS;

use crate::error::{AppError, AppResult};
use crate::metadata::{self, normalize_title, MediaSummary, GENRE_ANIMATION, GENRE_DOCUMENTARY};
use crate::state::AppState;

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchFilters {
    /// "all" | "movie" | "tv" | "anime" | "animation" | "documentary"
    pub kind: String,
    pub year_from: Option<i32>,
    pub year_to: Option<i32>,
    pub genre_id: Option<i32>,
    /// ISO 639-1 original language, e.g. "ja", "fr", "en"
    pub language: Option<String>,
    /// "relevance" | "popularity" | "date" | "rating"
    pub sort: String,
    pub min_rating: Option<f64>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeTarget {
    pub season: i32,
    pub episode: Option<i32>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SearchResponse {
    pub query: String,
    /// Set when no results matched the raw query and a corrected one was used.
    pub corrected_query: Option<String>,
    pub episode_target: Option<EpisodeTarget>,
    pub results: Vec<MediaSummary>,
    #[ts(type = "number")]
    pub total: i64,
    pub page: u32,
}

static EP_QUERY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*(?:\bS(\d{1,2})(?:\s*E(\d{1,4}))?\b|\bsaison\s*(\d{1,2})(?:\s*(?:[ée]pisode|ep|e)\s*(\d{1,4}))?|\bseason\s*(\d{1,2})(?:\s*(?:episode|ep|e)\s*(\d{1,4}))?)\s*$").unwrap()
});

/// Splits "breaking bad s02e05" / "one piece saison 3 épisode 2" into (title, target).
pub fn split_episode_query(q: &str) -> (String, Option<EpisodeTarget>) {
    if let Some(c) = EP_QUERY.captures(q) {
        let nums: Vec<Option<i32>> = (1..=6).map(|i| c.get(i).and_then(|m| m.as_str().parse().ok())).collect();
        let (season, episode) = match (nums[0], nums[2], nums[4]) {
            (Some(s), _, _) => (s, nums[1]),
            (_, Some(s), _) => (s, nums[3]),
            (_, _, Some(s)) => (s, nums[5]),
            _ => return (q.to_string(), None),
        };
        let title = q[..c.get(0).unwrap().start()].trim().to_string();
        if !title.is_empty() {
            return (title, Some(EpisodeTarget { season, episode }));
        }
    }
    (q.trim().to_string(), None)
}

/// Candidate rewrites of a query that returned nothing (typo tolerance).
pub fn query_variants(q: &str) -> Vec<String> {
    let mut v = Vec::new();
    let norm = normalize_title(q);
    if norm != q.to_lowercase() && !norm.is_empty() {
        v.push(norm.clone());
    }
    let words: Vec<&str> = norm.split(' ').filter(|w| !w.is_empty()).collect();
    // drop doubled letters ("harrry" -> "harry")
    let dedup: String = norm.chars().fold(String::new(), |mut acc, c| {
        if acc.chars().rev().take(2).all(|p| p == c) && acc.ends_with(c) {
            return acc;
        }
        acc.push(c);
        acc
    });
    if dedup != norm {
        v.push(dedup);
    }
    if words.len() > 1 {
        // each word omitted in turn (one misspelt word kills TMDB matching)
        for i in 0..words.len() {
            let w: Vec<&str> = words.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, w)| *w).collect();
            v.push(w.join(" "));
        }
    } else if let Some(w) = words.first() {
        if w.chars().count() > 4 {
            // prefix search on a single long word
            v.push(w.chars().take(w.chars().count() - 1).collect());
            v.push(w.chars().take(4).collect());
        }
    }
    v.dedup();
    v
}

fn passes(m: &MediaSummary, f: &SearchFilters) -> bool {
    let kind_ok = match f.kind.as_str() {
        "movie" => m.media_type == "movie" && !m.is_anime,
        "tv" => m.media_type == "tv" && !m.is_anime,
        "anime" => m.is_anime,
        "animation" => m.genre_ids.contains(&GENRE_ANIMATION),
        "documentary" => m.genre_ids.contains(&GENRE_DOCUMENTARY),
        _ => true,
    };
    let year_ok = match (m.year, f.year_from, f.year_to) {
        (None, Some(_), _) | (None, _, Some(_)) => false,
        (Some(y), from, to) => from.map_or(true, |a| y >= a) && to.map_or(true, |b| y <= b),
        _ => true,
    };
    let genre_ok = f.genre_id.map_or(true, |g| m.genre_ids.contains(&g));
    let lang_ok = f.language.as_deref().filter(|l| !l.is_empty()).map_or(true, |l| m.original_language == l);
    let rating_ok = f.min_rating.map_or(true, |r| m.vote >= r);
    kind_ok && year_ok && genre_ok && lang_ok && rating_ok
}

fn sort_results(v: &mut [MediaSummary], sort: &str, query: &str) {
    match sort {
        "popularity" => v.sort_by(|a, b| b.popularity.total_cmp(&a.popularity)),
        "date" => v.sort_by(|a, b| b.release_date.cmp(&a.release_date)),
        "rating" => v.sort_by(|a, b| {
            // weight by vote count so a single 10/10 vote doesn't win
            let wa = a.vote * (a.vote_count as f64 / (a.vote_count as f64 + 50.0));
            let wb = b.vote * (b.vote_count as f64 / (b.vote_count as f64 + 50.0));
            wb.total_cmp(&wa)
        }),
        _ => {
            let q = normalize_title(query);
            v.sort_by(|a, b| relevance(b, &q).total_cmp(&relevance(a, &q)));
        }
    }
}

fn relevance(m: &MediaSummary, q: &str) -> f64 {
    let t = normalize_title(&m.title);
    let o = normalize_title(&m.original_title);
    let sim = strsim::jaro_winkler(&t, q).max(strsim::jaro_winkler(&o, q));
    let exact = if t == q || o == q { 1.0 } else { 0.0 };
    sim * 2.0 + exact + (m.popularity.max(0.0).ln_1p() / 10.0) + (m.vote_count as f64).ln_1p() / 20.0
}

async fn tmdb_search(
    state: &AppState,
    t: &metadata::tmdb::Tmdb,
    query: &str,
    f: &SearchFilters,
    page: u32,
    genres: &HashMap<i32, String>,
) -> AppResult<(Vec<MediaSummary>, i64)> {
    let year = if f.year_from.is_some() && f.year_from == f.year_to { f.year_from } else { None };
    let kind = match f.kind.as_str() {
        "movie" | "documentary" => "movie",
        "tv" => "tv",
        _ => "multi",
    };
    let key = format!("search:{}:{kind}:{query}:{year:?}:{page}", t.language);
    if let Some(v) = metadata::cache_get::<(Vec<MediaSummary>, i64)>(&state.db, &key).await {
        return Ok(v);
    }
    let p = t.search(kind, query, year, page, genres).await?;
    let out = (p.results, p.total);
    metadata::cache_put(&state.db, &key, &out, 3600).await;
    Ok(out)
}

#[tauri::command]
pub async fn search_media(
    state: State<'_, AppState>,
    query: String,
    filters: Option<SearchFilters>,
    page: Option<u32>,
) -> AppResult<SearchResponse> {
    let query = query.trim().to_string();
    if query.is_empty() {
        return Err(AppError::validation("Saisissez un titre à rechercher."));
    }
    if query.chars().count() > 200 {
        return Err(AppError::validation("Recherche trop longue."));
    }
    let f = filters.unwrap_or_default();
    let page = page.unwrap_or(1).clamp(1, 500);
    let t = metadata::client(&state).await?;
    let genres = metadata::genre_map(&state, &t).await;

    let (title, target) = split_episode_query(&query);
    let mut used = title.clone();
    let (mut results, mut total) = tmdb_search(&state, &t, &title, &f, page, &genres).await?;
    let mut corrected = None;

    if results.is_empty() && page == 1 {
        for v in query_variants(&title) {
            if v.chars().count() < 2 {
                continue;
            }
            let (r, n) = tmdb_search(&state, &t, &v, &f, 1, &genres).await?;
            if !r.is_empty() {
                // keep only results that actually resemble the original query
                let q = normalize_title(&title);
                let close: Vec<MediaSummary> = r
                    .into_iter()
                    .filter(|m| {
                        let a = strsim::jaro_winkler(&normalize_title(&m.title), &q);
                        let b = strsim::jaro_winkler(&normalize_title(&m.original_title), &q);
                        a.max(b) > 0.72
                    })
                    .collect();
                if !close.is_empty() {
                    corrected = Some(close[0].title.clone());
                    used = v;
                    total = close.len() as i64;
                    results = close;
                    break;
                }
                let _ = n;
            }
        }
    }

    results.retain(|m| passes(m, &f));
    if target.is_some() {
        results.retain(|m| m.media_type == "tv");
    }
    sort_results(&mut results, &f.sort, &used);

    // Enrich with runtime / full genre names (details are cached for 24h).
    let enriched: Vec<MediaSummary> = stream::iter(results.into_iter().enumerate())
        .map(|(i, m)| {
            let t = t.clone();
            let st = &*state;
            async move {
                if i < 20 {
                    if let Ok(d) = metadata::details_cached(st, &t, &m.media_type, m.tmdb_id).await {
                        let mut m2 = m.clone();
                        m2.runtime = d.summary.runtime.or(m.runtime);
                        if m2.genres.is_empty() {
                            m2.genres = d.summary.genres;
                        }
                        m2.origin_country = d.summary.origin_country;
                        m2.is_anime = d.summary.is_anime;
                        return (i, m2);
                    }
                }
                (i, m)
            }
        })
        .buffer_unordered(6)
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .fold(Vec::new(), |mut acc, (i, m)| {
            acc.push((i, m));
            acc
        })
        .into_iter()
        .collect::<std::collections::BTreeMap<_, _>>()
        .into_values()
        .collect();

    Ok(SearchResponse { query, corrected_query: corrected, episode_target: target, results: enriched, total, page })
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub source: String,
    pub item: MediaSummary,
}

/// Instant suggestions while typing: local library first, then TMDB.
#[tauri::command]
pub async fn search_suggest(state: State<'_, AppState>, query: String) -> AppResult<Vec<Suggestion>> {
    let q = query.trim();
    if q.chars().count() < 2 {
        return Ok(vec![]);
    }
    let nq = normalize_title(q);
    let mut out: Vec<Suggestion> = Vec::new();

    let local: Vec<metadata::LocalMedia> = sqlx::query_as("SELECT * FROM media").fetch_all(&state.db).await?;
    let mut scored: Vec<(f64, &metadata::LocalMedia)> = local
        .iter()
        .map(|m| {
            let t = normalize_title(&m.title);
            let o = normalize_title(&m.original_title);
            let contains = if t.contains(&nq) || o.contains(&nq) { 0.3 } else { 0.0 };
            (strsim::jaro_winkler(&t, &nq).max(strsim::jaro_winkler(&o, &nq)) + contains, m)
        })
        .filter(|(s, _)| *s > 0.86)
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, m) in scored.into_iter().take(4) {
        out.push(Suggestion {
            source: "library".into(),
            item: MediaSummary {
                tmdb_id: m.tmdb_id,
                media_type: m.media_type.clone(),
                title: m.title.clone(),
                original_title: m.original_title.clone(),
                original_language: String::new(),
                year: m.year,
                release_date: None,
                overview: m.overview.clone(),
                poster_path: m.poster_path.clone(),
                backdrop_path: m.backdrop_path.clone(),
                genre_ids: vec![],
                genres: serde_json::from_str(&m.genres).unwrap_or_default(),
                vote: m.vote.unwrap_or(0.0),
                vote_count: 0,
                popularity: 0.0,
                is_anime: m.is_anime,
                runtime: m.runtime,
                origin_country: vec![],
            },
        });
    }

    if let Ok(t) = metadata::client(&state).await {
        let genres = metadata::genre_map(&state, &t).await;
        let (title, _) = split_episode_query(q);
        if let Ok((mut r, _)) = tmdb_search(&state, &t, &title, &SearchFilters::default(), 1, &genres).await {
            sort_results(&mut r, "relevance", &title);
            for m in r.into_iter().take(8) {
                if !out.iter().any(|s| s.item.tmdb_id == m.tmdb_id && s.item.media_type == m.media_type) {
                    out.push(Suggestion { source: "tmdb".into(), item: m });
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episode_queries() {
        let (t, e) = split_episode_query("Breaking Bad S02E05");
        assert_eq!(t, "Breaking Bad");
        let e = e.unwrap();
        assert_eq!((e.season, e.episode), (2, Some(5)));
        let (t, e) = split_episode_query("one piece saison 3 épisode 12");
        assert_eq!(t, "one piece");
        assert_eq!(e.unwrap().episode, Some(12));
        let (t, e) = split_episode_query("Dune");
        assert_eq!(t, "Dune");
        assert!(e.is_none());
        let (t, e) = split_episode_query("Arcane season 2");
        assert_eq!(t, "Arcane");
        assert_eq!(e.unwrap().episode, None);
    }

    #[test]
    fn variants_cover_typos() {
        let v = query_variants("Harrry Poter");
        assert!(v.iter().any(|x| x == "harry poter"));
        assert!(v.iter().any(|x| x == "harrry" || x == "poter"));
        let v = query_variants("Interstelar");
        assert!(v.iter().any(|x| x == "inte"));
    }

    fn m(kind: &str, year: i32, genres: Vec<i32>, anime: bool) -> MediaSummary {
        MediaSummary {
            tmdb_id: 1, media_type: kind.into(), title: "x".into(), original_title: "x".into(),
            original_language: if anime { "ja".into() } else { "en".into() }, year: Some(year), release_date: None,
            overview: String::new(), poster_path: None, backdrop_path: None, genre_ids: genres, genres: vec![],
            vote: 7.0, vote_count: 10, popularity: 1.0, is_anime: anime, runtime: None, origin_country: vec![],
        }
    }

    #[test]
    fn filters() {
        let f = SearchFilters { kind: "anime".into(), ..Default::default() };
        assert!(passes(&m("tv", 2020, vec![16], true), &f));
        assert!(!passes(&m("tv", 2020, vec![18], false), &f));
        let f = SearchFilters { year_from: Some(2010), year_to: Some(2015), ..Default::default() };
        assert!(passes(&m("movie", 2012, vec![], false), &f));
        assert!(!passes(&m("movie", 2020, vec![], false), &f));
        let f = SearchFilters { kind: "documentary".into(), ..Default::default() };
        assert!(passes(&m("movie", 2012, vec![99], false), &f));
        let f = SearchFilters { language: Some("ja".into()), ..Default::default() };
        assert!(!passes(&m("movie", 2012, vec![], false), &f));
    }
}
