//! Folder scanning and TMDB identification.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::AppHandle;
use ts_rs::TS;

use super::parser::{parse_path, ParsedFile};
use crate::database::now;
use crate::error::AppResult;
use crate::events;
use crate::filesystem;
use crate::metadata::{self, normalize_title, MediaSummary};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, TS, Default)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub phase: String,
    pub current: u32,
    pub total: u32,
    pub message: String,
    pub done: bool,
    pub added: u32,
    pub removed: u32,
    pub matched: u32,
    pub unmatched: u32,
}

fn emit(app: &AppHandle, p: &ScanProgress) {
    events::emit(app, events::LIBRARY_SCAN, p.clone());
}

/// Sibling subtitle files for a video ("Movie.mkv" → "Movie.fr.srt", "Movie.srt"...).
pub fn external_subtitles(video: &Path) -> Vec<String> {
    let Some(dir) = video.parent() else { return vec![] };
    let Some(stem) = video.file_stem().and_then(|s| s.to_str()) else { return vec![] };
    let stem_l = stem.to_lowercase();
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if !filesystem::is_subtitle(&p) {
                continue;
            }
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_lowercase();
            if name.starts_with(&stem_l) {
                out.push(p.to_string_lossy().to_string());
            }
        }
    }
    out.sort();
    out
}

/// Language code from a subtitle filename ("x.fr.srt", "x.french.forced.ass" → "fr").
pub fn subtitle_language(path: &str) -> Option<String> {
    let name = Path::new(path).file_name()?.to_str()?.to_lowercase();
    let parts: Vec<&str> = name.split('.').collect();
    for p in parts.iter().rev().skip(1) {
        let code = match *p {
            "fr" | "fre" | "fra" | "french" | "vf" | "vff" => "fr",
            "en" | "eng" | "english" => "en",
            "es" | "spa" | "spanish" => "es",
            "de" | "ger" | "deu" | "german" => "de",
            "it" | "ita" | "italian" => "it",
            "ja" | "jpn" | "japanese" => "ja",
            "pt" | "por" | "pob" => "pt",
            _ => continue,
        };
        return Some(code.to_string());
    }
    None
}

pub async fn scan(app: &AppHandle, state: &AppState, root_id: Option<i64>) -> AppResult<ScanProgress> {
    let _guard = state.scan_lock.lock().await;
    let roots: Vec<(i64, String, String)> = match root_id {
        Some(id) => sqlx::query_as("SELECT id, path, kind FROM library_roots WHERE id = ?").bind(id).fetch_all(&state.db).await?,
        None => sqlx::query_as("SELECT id, path, kind FROM library_roots").fetch_all(&state.db).await?,
    };
    let mut progress = ScanProgress { phase: "files".into(), message: "Recherche des fichiers…".into(), ..Default::default() };
    emit(app, &progress);

    // 1. Walk folders (blocking IO on a worker thread)
    let roots_for_walk = roots.clone();
    let found: Vec<(i64, String, PathBuf, u64, i64)> = tokio::task::spawn_blocking(move || {
        let mut v = Vec::new();
        for (rid, path, kind) in roots_for_walk {
            for entry in walkdir::WalkDir::new(&path).follow_links(false).into_iter().filter_map(|e| e.ok()) {
                let p = entry.path();
                if !entry.file_type().is_file() || !filesystem::is_video(p) {
                    continue;
                }
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_lowercase();
                if name.contains("sample") || name.starts_with("._") {
                    continue;
                }
                let meta = entry.metadata().ok();
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                if size < 20 * 1024 * 1024 && !name.ends_with(".ts") {
                    // skip tiny files (samples, extras)
                    continue;
                }
                let modified = meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                v.push((rid, kind.clone(), p.to_path_buf(), size, modified));
            }
        }
        v
    })
    .await
    .map_err(|e| crate::error::AppError::internal(e.to_string()))?;

    progress.total = found.len() as u32;
    progress.phase = "index".into();

    // 2. Upsert files
    let known: HashMap<String, (i64, Option<i64>)> = sqlx::query_as::<_, (String, i64, Option<i64>)>("SELECT path, id, modified_at FROM media_files")
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .map(|(p, id, m)| (p, (id, m)))
        .collect();
    let mut seen = std::collections::HashSet::new();
    for (i, (rid, _kind, path, size, modified)) in found.iter().enumerate() {
        let p = path.to_string_lossy().to_string();
        seen.insert(p.clone());
        let subs = external_subtitles(path);
        let subs_json = serde_json::to_string(&subs)?;
        match known.get(&p) {
            Some((id, m)) if *m == Some(*modified) => {
                sqlx::query("UPDATE media_files SET missing = 0, external_subs = ? WHERE id = ?").bind(&subs_json).bind(id).execute(&state.db).await?;
            }
            Some((id, _)) => {
                let pf = parse_path(path);
                sqlx::query("UPDATE media_files SET missing = 0, size = ?, modified_at = ?, external_subs = ?, resolution = ?, source = ?, codec = ?, release_langs = ?, probed = 0 WHERE id = ?")
                    .bind(*size as i64).bind(modified).bind(&subs_json).bind(&pf.resolution).bind(&pf.source).bind(&pf.codec)
                    .bind(serde_json::to_string(&pf.languages)?).bind(id)
                    .execute(&state.db).await?;
            }
            None => {
                let pf = parse_path(path);
                insert_file(state, *rid, &p, *size as i64, *modified, &pf, &subs_json).await?;
                progress.added += 1;
            }
        }
        if i % 25 == 0 {
            progress.current = i as u32;
            progress.message = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            emit(app, &progress);
        }
    }

    // 3. Mark vanished files as missing (only within scanned roots)
    for (rid, _, _) in &roots {
        let files: Vec<(i64, String)> = sqlx::query_as("SELECT id, path FROM media_files WHERE root_id = ? AND missing = 0")
            .bind(rid).fetch_all(&state.db).await?;
        for (id, p) in files {
            if !seen.contains(&p) && !Path::new(&p).exists() {
                sqlx::query("UPDATE media_files SET missing = 1 WHERE id = ?").bind(id).execute(&state.db).await?;
                progress.removed += 1;
            }
        }
        sqlx::query("UPDATE library_roots SET last_scan = ? WHERE id = ?").bind(now()).bind(rid).execute(&state.db).await?;
    }

    // 4. Identify unmatched files with TMDB
    progress.phase = "match".into();
    progress.message = "Identification des médias…".into();
    emit(app, &progress);
    let (m, u) = match_unmatched(app, state, &mut progress).await?;
    progress.matched = m;
    progress.unmatched = u;

    progress.done = true;
    progress.phase = "done".into();
    progress.message = format!("{} ajouté(s), {} manquant(s), {} identifié(s)", progress.added, progress.removed, progress.matched);
    emit(app, &progress);
    events::emit(app, events::LIBRARY_CHANGED, ());
    if progress.added > 0 {
        crate::database::log_activity(&state.db, "library", &format!("Analyse de la bibliothèque : {} nouveau(x) fichier(s)", progress.added), None).await;
    }
    tracing::info!(added = progress.added, removed = progress.removed, matched = progress.matched, "library scan done");
    Ok(progress)
}

pub async fn insert_file(state: &AppState, root_id: i64, path: &str, size: i64, modified: i64, pf: &ParsedFile, subs_json: &str) -> AppResult<i64> {
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO media_files (root_id, path, size, season, episode, episode_end, is_special, parsed_title, parsed_year, resolution, source, codec, release_langs, external_subs, modified_at, added_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(path) DO UPDATE SET missing = 0, size = excluded.size
         RETURNING id",
    )
    .bind(root_id).bind(path).bind(size).bind(pf.season).bind(pf.episode).bind(pf.episode_end).bind(pf.is_special)
    .bind(&pf.title).bind(pf.year).bind(&pf.resolution).bind(&pf.source).bind(&pf.codec)
    .bind(serde_json::to_string(&pf.languages)?).bind(subs_json).bind(modified).bind(now())
    .fetch_one(&state.db)
    .await?;
    Ok(id)
}

/// Picks the best TMDB candidate for a parsed title. Returns (summary, confidence 0..1).
pub fn best_candidate(cands: &[MediaSummary], title: &str, year: Option<i32>) -> Option<(MediaSummary, f64)> {
    let q = normalize_title(title);
    cands
        .iter()
        .map(|c| {
            let sim = strsim::jaro_winkler(&normalize_title(&c.title), &q).max(strsim::jaro_winkler(&normalize_title(&c.original_title), &q));
            let year_bonus = match (year, c.year) {
                (Some(a), Some(b)) if a == b => 0.15,
                (Some(a), Some(b)) if (a - b).abs() == 1 => 0.05,
                (Some(_), Some(_)) => -0.2,
                _ => 0.0,
            };
            let pop = (c.popularity.max(0.0).ln_1p() / 100.0).min(0.05);
            (c.clone(), (sim + year_bonus + pop).clamp(0.0, 1.0))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

async fn match_unmatched(app: &AppHandle, state: &AppState, progress: &mut ScanProgress) -> AppResult<(u32, u32)> {
    let t = match metadata::client(state).await {
        Ok(t) => t,
        Err(_) => {
            let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM media_files WHERE media_id IS NULL AND missing = 0").fetch_one(&state.db).await?;
            return Ok((0, n as u32));
        }
    };
    let genres = metadata::genre_map(state, &t).await;
    // group by (title, year, is_episode, root kind) to query TMDB once per show/movie
    let rows: Vec<(i64, String, Option<i32>, Option<i32>, String)> = sqlx::query_as(
        "SELECT f.id, f.parsed_title, f.parsed_year, f.episode, r.kind FROM media_files f JOIN library_roots r ON r.id = f.root_id
         WHERE f.media_id IS NULL AND f.missing = 0 AND f.manual_match = 0",
    )
    .fetch_all(&state.db)
    .await?;
    let mut groups: HashMap<(String, Option<i32>, bool, String), Vec<i64>> = HashMap::new();
    for (id, title, year, ep, kind) in rows {
        groups.entry((normalize_title(&title), year, ep.is_some(), kind)).or_default().push(id);
    }
    let total = groups.len() as u32;
    let (mut matched, mut unmatched) = (0u32, 0u32);
    for (i, ((title, year, is_ep, kind), ids)) in groups.into_iter().enumerate() {
        progress.current = i as u32;
        progress.total = total;
        progress.message = title.clone();
        emit(app, progress);
        if title.is_empty() {
            unmatched += ids.len() as u32;
            continue;
        }
        let media_type = match kind.as_str() {
            "movie" => "movie",
            "tv" | "anime" => "tv",
            _ => if is_ep { "tv" } else { "movie" },
        };
        let res = t.search(media_type, &title, if media_type == "movie" { year } else { None }, 1, &genres).await;
        let cands = match res {
            Ok(p) if !p.results.is_empty() => p.results,
            Ok(_) if year.is_some() => t.search(media_type, &title, None, 1, &genres).await.map(|p| p.results).unwrap_or_default(),
            Ok(_) => vec![],
            Err(e) => {
                tracing::warn!(error = %e, "tmdb match failed");
                vec![]
            }
        };
        match best_candidate(&cands, &title, year) {
            Some((m, conf)) if conf >= 0.82 => {
                let mid = metadata::upsert_media(&state.db, &m).await?;
                for id in &ids {
                    sqlx::query("UPDATE media_files SET media_id = ?, match_confidence = ? WHERE id = ?").bind(mid).bind(conf).bind(id).execute(&state.db).await?;
                }
                matched += ids.len() as u32;
            }
            _ => unmatched += ids.len() as u32,
        }
        // stay well under TMDB rate limits
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    }
    Ok((matched, unmatched))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(title: &str, year: i32) -> MediaSummary {
        MediaSummary {
            tmdb_id: year as i64, media_type: "movie".into(), title: title.into(), original_title: title.into(),
            original_language: "en".into(), year: Some(year), release_date: None, overview: String::new(), poster_path: None,
            backdrop_path: None, genre_ids: vec![], genres: vec![], vote: 0.0, vote_count: 0, popularity: 10.0,
            is_anime: false, runtime: None, origin_country: vec![],
        }
    }

    #[test]
    fn picks_year_match() {
        let cands = vec![c("Dune", 1984), c("Dune", 2021)];
        let (m, conf) = best_candidate(&cands, "Dune", Some(2021)).unwrap();
        assert_eq!(m.year, Some(2021));
        assert!(conf > 0.9);
    }

    #[test]
    fn subtitle_langs() {
        assert_eq!(subtitle_language(r"D:\a\Movie.fr.srt").as_deref(), Some("fr"));
        assert_eq!(subtitle_language(r"D:\a\Movie.english.forced.ass").as_deref(), Some("en"));
        assert_eq!(subtitle_language(r"D:\a\Movie.srt"), None);
    }
}
