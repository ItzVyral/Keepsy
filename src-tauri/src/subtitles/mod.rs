//! Subtitle management: inventory (external + embedded), search & download
//! through OpenSubtitles, saved next to the video as `<video>.<lang>.<ext>`.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::State;
use ts_rs::TS;

use crate::error::{AppError, AppResult};
use crate::integrations::opensubtitles::{self, OpenSubtitles, SubtitleQuery, SubtitleResult};
use crate::library::{get_file, scanner, MediaFile};
use crate::metadata::LocalMedia;
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleStatus {
    pub file: MediaFile,
    pub title: String,
    pub poster_path: Option<String>,
    /// Languages found as external files (fr, en…)
    pub external: Vec<String>,
    /// Embedded tracks verified by ffprobe (ISO 639-2)
    pub embedded: Vec<String>,
    /// Preferred languages with no subtitle at all
    pub missing: Vec<String>,
}

/// ISO 639-1 → common ISO 639-2 variants found in containers.
fn iso2_matches(code1: &str, code2: &str) -> bool {
    let c2 = code2.to_lowercase();
    match code1 {
        "fr" => matches!(c2.as_str(), "fre" | "fra" | "fr"),
        "en" => matches!(c2.as_str(), "eng" | "en"),
        "es" => matches!(c2.as_str(), "spa" | "es"),
        "de" => matches!(c2.as_str(), "ger" | "deu" | "de"),
        "it" => matches!(c2.as_str(), "ita" | "it"),
        "ja" => matches!(c2.as_str(), "jpn" | "ja"),
        "pt" => matches!(c2.as_str(), "por" | "pt"),
        other => c2 == other,
    }
}

pub fn status_for(file: MediaFile, title: String, poster: Option<String>, prefs: &[String]) -> SubtitleStatus {
    let ext: Vec<String> = serde_json::from_str::<Vec<String>>(&file.external_subs)
        .unwrap_or_default()
        .iter()
        .map(|p| scanner::subtitle_language(p).unwrap_or_else(|| "?".into()))
        .collect();
    let emb: Vec<String> = serde_json::from_str(&file.sub_langs).unwrap_or_default();
    let missing = prefs
        .iter()
        .filter(|l| !ext.iter().any(|e| e == *l) && !emb.iter().any(|e| iso2_matches(l, e)))
        .cloned()
        .collect();
    SubtitleStatus { file, title, poster_path: poster, external: ext, embedded: emb, missing }
}

#[tauri::command]
pub async fn subtitles_overview(state: State<'_, AppState>, only_missing: Option<bool>) -> AppResult<Vec<SubtitleStatus>> {
    let prefs = state.settings().await.subtitles.languages;
    let rows: Vec<(i64,)> = sqlx::query_as("SELECT id FROM media_files WHERE missing = 0 AND media_id IS NOT NULL ORDER BY added_at DESC LIMIT 2000")
        .fetch_all(&state.db)
        .await?;
    let mut out = Vec::new();
    for (id,) in rows {
        let f = get_file(&state, id).await?;
        let m: Option<LocalMedia> = sqlx::query_as("SELECT * FROM media WHERE id = ?").bind(f.media_id).fetch_optional(&state.db).await?;
        let title = match (&m, f.season, f.episode) {
            (Some(m), Some(s), Some(e)) => format!("{} · S{s:02}E{e:02}", m.title),
            (Some(m), _, Some(e)) => format!("{} · {e:02}", m.title),
            (Some(m), _, _) => m.title.clone(),
            _ => f.parsed_title.clone(),
        };
        let st = status_for(f, title, m.and_then(|m| m.poster_path), &prefs);
        if !only_missing.unwrap_or(false) || !st.missing.is_empty() {
            out.push(st);
        }
    }
    Ok(out)
}

async fn query_for(state: &AppState, f: &MediaFile, languages: Vec<String>) -> AppResult<SubtitleQuery> {
    let m: Option<LocalMedia> = sqlx::query_as("SELECT * FROM media WHERE id = ?").bind(f.media_id).fetch_optional(&state.db).await?;
    let hash = opensubtitles::movie_hash(Path::new(&f.path)).await.ok();
    Ok(SubtitleQuery {
        tmdb_id: m.as_ref().map(|m| m.tmdb_id),
        media_type: m.as_ref().map(|m| m.media_type.clone()).unwrap_or_else(|| "movie".into()),
        season: f.season,
        episode: f.episode,
        query: if m.is_none() { Some(f.parsed_title.clone()) } else { None },
        languages,
        movie_hash: hash,
    })
}

#[tauri::command]
pub async fn subtitles_search(state: State<'_, AppState>, file_id: i64, languages: Option<Vec<String>>) -> AppResult<Vec<SubtitleResult>> {
    let cfg = crate::integrations::config(&state.db, "opensubtitles").await?;
    let f = get_file(&state, file_id).await?;
    let langs = languages.unwrap_or(state.settings().await.subtitles.languages);
    if langs.iter().any(|l| l.len() > 5 || !l.chars().all(|c| c.is_ascii_alphabetic() || c == '-')) {
        return Err(AppError::validation("Code de langue invalide."));
    }
    let q = query_for(&state, &f, langs).await?;
    OpenSubtitles::new(state.http().await, cfg).search(&q).await
}

/// Downloads a subtitle and stores it beside the video.
pub async fn download_to(state: &AppState, f: &MediaFile, file_id: i64, language: &str) -> AppResult<PathBuf> {
    let cfg = crate::integrations::config(&state.db, "opensubtitles").await?;
    let (bytes, name) = OpenSubtitles::new(state.http().await, cfg).download(file_id).await?;
    let ext = Path::new(&name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .filter(|e| matches!(e.as_str(), "srt" | "ass" | "ssa" | "vtt" | "sub"))
        .unwrap_or_else(|| "srt".into());
    let lang = language.to_lowercase();
    if lang.len() > 5 || !lang.chars().all(|c| c.is_ascii_alphabetic() || c == '-') {
        return Err(AppError::validation("Code de langue invalide."));
    }
    let video = PathBuf::from(&f.path);
    let stem = video.file_stem().map(|s| s.to_string_lossy().to_string()).ok_or_else(|| AppError::fs("Nom de fichier invalide."))?;
    let dir = video.parent().ok_or_else(|| AppError::fs("Dossier invalide."))?;
    let mut dest = dir.join(format!("{stem}.{lang}.{ext}"));
    let mut n = 2;
    while dest.exists() {
        dest = dir.join(format!("{stem}.{lang}.{n}.{ext}"));
        n += 1;
    }
    tokio::fs::write(&dest, &bytes).await?;
    let subs = scanner::external_subtitles(&video);
    sqlx::query("UPDATE media_files SET external_subs = ? WHERE id = ?")
        .bind(serde_json::to_string(&subs)?)
        .bind(f.id)
        .execute(&state.db)
        .await?;
    tracing::info!(file = f.id, lang = %lang, "subtitle downloaded");
    Ok(dest)
}

#[tauri::command]
pub async fn subtitles_download(state: State<'_, AppState>, file_id: i64, subtitle_file_id: i64, language: String) -> AppResult<String> {
    let f = get_file(&state, file_id).await?;
    let p = download_to(&state, &f, subtitle_file_id, &language).await?;
    crate::database::log_activity(&state.db, "subtitle", &format!("Sous-titre {} ajouté : {}", language.to_uppercase(), p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()), f.media_id).await;
    Ok(p.to_string_lossy().to_string())
}

/// Picks and downloads the best subtitle for each missing preferred language.
pub async fn auto_fetch(state: &AppState, file_id: i64) -> AppResult<u32> {
    let f = get_file(state, file_id).await?;
    let s = state.settings().await.subtitles;
    let st = status_for(f.clone(), String::new(), None, &s.languages);
    if st.missing.is_empty() {
        return Ok(0);
    }
    let cfg = crate::integrations::config(&state.db, "opensubtitles").await?;
    let q = query_for(state, &f, st.missing.clone()).await?;
    let results = OpenSubtitles::new(state.http().await, cfg).search(&q).await?;
    let mut n = 0;
    for lang in st.missing {
        let best = results
            .iter()
            .filter(|r| r.language.eq_ignore_ascii_case(&lang))
            .filter(|r| s.hearing_impaired || !r.hearing_impaired)
            .filter(|r| !r.machine_translated && !r.ai_translated)
            .max_by_key(|r| (r.hash_match, r.from_trusted, r.download_count));
        if let Some(b) = best {
            if download_to(state, &f, b.file_id, &lang).await.is_ok() {
                n += 1;
            }
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_codes() {
        assert!(iso2_matches("fr", "fre"));
        assert!(iso2_matches("en", "ENG"));
        assert!(!iso2_matches("fr", "eng"));
    }
}
