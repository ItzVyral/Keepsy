//! Media library: storage locations, scanning, identification, organisation.

pub mod organizer;
pub mod parser;
pub mod probe;
pub mod scanner;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;

use crate::database::now;
use crate::error::{AppError, AppResult};
use crate::filesystem;
use crate::metadata::{self, LocalMedia};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize, TS, sqlx::FromRow)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct LibraryRoot {
    #[ts(type = "number")]
    pub id: i64,
    pub path: String,
    pub kind: String,
    pub label: String,
    #[ts(type = "number")]
    pub added_at: i64,
    #[ts(type = "number | null")]
    pub last_scan: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct LibraryRootView {
    pub root: LibraryRoot,
    pub file_count: i32,
    #[ts(type = "number")]
    pub total_size: i64,
    pub exists: bool,
    pub disk: Option<filesystem::DiskInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, sqlx::FromRow)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct MediaFile {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number | null")]
    pub media_id: Option<i64>,
    #[ts(type = "number | null")]
    pub root_id: Option<i64>,
    pub path: String,
    #[ts(type = "number")]
    pub size: i64,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub episode_end: Option<i32>,
    pub is_special: bool,
    pub parsed_title: String,
    pub parsed_year: Option<i32>,
    pub resolution: Option<String>,
    pub source: Option<String>,
    pub codec: Option<String>,
    /// declared by the file name (unverified)
    pub release_langs: String,
    /// verified by ffprobe
    pub audio_langs: String,
    pub sub_langs: String,
    pub external_subs: String,
    pub probed: bool,
    pub duration: Option<f64>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub video_codec: Option<String>,
    pub match_confidence: f64,
    pub manual_match: bool,
    pub missing: bool,
    #[ts(type = "number | null")]
    pub modified_at: Option<i64>,
    #[ts(type = "number")]
    pub added_at: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItem {
    pub media: LocalMedia,
    pub file_count: i32,
    #[ts(type = "number")]
    pub total_size: i64,
    pub episode_count: i32,
    pub season_count: i32,
    pub best_resolution: Option<String>,
    #[ts(type = "number")]
    pub first_added: i64,
}

pub async fn get_file(state: &AppState, id: i64) -> AppResult<MediaFile> {
    sqlx::query_as::<_, MediaFile>("SELECT * FROM media_files WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::not_found("Fichier introuvable dans la bibliothèque."))
}

fn validate_kind(kind: &str) -> AppResult<()> {
    if matches!(kind, "movie" | "tv" | "anime" | "mixed") {
        Ok(())
    } else {
        Err(AppError::validation("Type d'emplacement inconnu."))
    }
}

// ---------------------------------------------------------------- roots

#[tauri::command]
pub async fn library_roots(state: State<'_, AppState>) -> AppResult<Vec<LibraryRootView>> {
    let roots: Vec<LibraryRoot> = sqlx::query_as("SELECT * FROM library_roots ORDER BY kind, path").fetch_all(&state.db).await?;
    let mut out = Vec::new();
    for r in roots {
        let (c, s): (i64, Option<i64>) = sqlx::query_as("SELECT COUNT(*), SUM(size) FROM media_files WHERE root_id = ? AND missing = 0")
            .bind(r.id)
            .fetch_one(&state.db)
            .await?;
        let p = PathBuf::from(&r.path);
        out.push(LibraryRootView { exists: p.is_dir(), disk: filesystem::disk_for(&p), file_count: c as i32, total_size: s.unwrap_or(0), root: r });
    }
    Ok(out)
}

#[tauri::command]
pub async fn library_root_add(app: AppHandle, state: State<'_, AppState>, path: String, kind: String, label: Option<String>) -> AppResult<LibraryRoot> {
    validate_kind(&kind)?;
    let p = filesystem::validate_user_dir(&path)?;
    let p_str = p.to_string_lossy().to_string();
    let existing: Vec<(String,)> = sqlx::query_as("SELECT path FROM library_roots").fetch_all(&state.db).await?;
    for (e,) in existing {
        let ep = PathBuf::from(&e);
        if filesystem::is_within(&p, &[ep.clone()]) || filesystem::is_within(&ep, &[p.clone()]) || e.eq_ignore_ascii_case(&p_str) {
            return Err(AppError::validation(format!("Cet emplacement chevauche un emplacement existant : {e}")));
        }
    }
    let label = label.unwrap_or_default().chars().take(80).collect::<String>();
    let root: LibraryRoot = sqlx::query_as("INSERT INTO library_roots (path, kind, label, added_at) VALUES (?, ?, ?, ?) RETURNING *")
        .bind(&p_str)
        .bind(&kind)
        .bind(label)
        .bind(now())
        .fetch_one(&state.db)
        .await?;
    tracing::info!(kind = %kind, "library root added");
    spawn_scan(app, Some(root.id));
    Ok(root)
}

#[tauri::command]
pub async fn library_root_remove(app: AppHandle, state: State<'_, AppState>, id: i64) -> AppResult<()> {
    // Only forgets the location: files on disk are never touched.
    sqlx::query("DELETE FROM library_roots WHERE id = ?").bind(id).execute(&state.db).await?;
    crate::events::emit(&app, crate::events::LIBRARY_CHANGED, ());
    Ok(())
}

pub fn spawn_scan(app: AppHandle, root: Option<i64>) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        if let Err(e) = scanner::scan(&app, &state, root).await {
            tracing::error!(error = %e, "library scan failed");
            crate::events::notify(&app, "error", "Analyse de la bibliothèque", e.to_string());
            crate::events::emit(&app, crate::events::LIBRARY_SCAN, scanner::ScanProgress { done: true, phase: "error".into(), message: e.to_string(), ..Default::default() });
        }
    });
}

#[tauri::command]
pub async fn library_scan(app: AppHandle, state: State<'_, AppState>, root_id: Option<i64>) -> AppResult<()> {
    if state.scan_lock.try_lock().is_err() {
        return Err(AppError::validation("Une analyse est déjà en cours."));
    }
    spawn_scan(app, root_id);
    Ok(())
}

// ---------------------------------------------------------------- browsing

#[tauri::command]
pub async fn library_items(state: State<'_, AppState>, kind: Option<String>, sort: Option<String>) -> AppResult<Vec<LibraryItem>> {
    let kind_filter = match kind.as_deref().unwrap_or("all") {
        "movie" => "m.media_type = 'movie' AND m.is_anime = 0",
        "tv" => "m.media_type = 'tv' AND m.is_anime = 0",
        "anime" => "m.is_anime = 1",
        _ => "1 = 1",
    };
    let order = match sort.as_deref().unwrap_or("added") {
        "title" => "m.title COLLATE NOCASE ASC",
        "year" => "m.year DESC",
        "rating" => "m.vote DESC",
        "size" => "total_size DESC",
        _ => "first_added DESC",
    };
    let rows: Vec<(i64, i64, i64, i64, i64, Option<i32>, i64)> = sqlx::query_as(&format!(
        "SELECT m.id, COUNT(f.id), COALESCE(SUM(f.size),0) AS total_size,
                COUNT(DISTINCT CASE WHEN f.episode IS NOT NULL THEN COALESCE(f.season,-1) * 100000 + f.episode END),
                COUNT(DISTINCT f.season), MAX(f.height), MIN(f.added_at) AS first_added
         FROM media m JOIN media_files f ON f.media_id = m.id AND f.missing = 0
         WHERE {kind_filter} GROUP BY m.id ORDER BY {order}"
    ))
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for (mid, files, size, eps, seasons, height, first) in rows {
        let media: LocalMedia = sqlx::query_as("SELECT * FROM media WHERE id = ?").bind(mid).fetch_one(&state.db).await?;
        let best: Option<(Option<String>,)> = sqlx::query_as(
            "SELECT resolution FROM media_files WHERE media_id = ? AND missing = 0 AND resolution IS NOT NULL
             ORDER BY CASE resolution WHEN '2160p' THEN 5 WHEN '1440p' THEN 4 WHEN '1080p' THEN 3 WHEN '720p' THEN 2 ELSE 1 END DESC LIMIT 1",
        )
        .bind(mid)
        .fetch_optional(&state.db)
        .await?;
        out.push(LibraryItem {
            media,
            file_count: files as i32,
            total_size: size,
            episode_count: eps as i32,
            season_count: seasons as i32,
            best_resolution: probe::resolution_label(height, None).or(best.and_then(|b| b.0)),
            first_added: first,
        });
    }
    Ok(out)
}

#[tauri::command]
pub async fn library_files(state: State<'_, AppState>, media_id: i64) -> AppResult<Vec<MediaFile>> {
    Ok(sqlx::query_as("SELECT * FROM media_files WHERE media_id = ? ORDER BY season, episode, path")
        .bind(media_id)
        .fetch_all(&state.db)
        .await?)
}

#[tauri::command]
pub async fn library_files_for(state: State<'_, AppState>, media_type: String, tmdb_id: i64) -> AppResult<Vec<MediaFile>> {
    match metadata::find_local(&state.db, &media_type, tmdb_id).await? {
        Some(m) => library_files(state, m.id).await,
        None => Ok(vec![]),
    }
}

#[tauri::command]
pub async fn library_unmatched(state: State<'_, AppState>) -> AppResult<Vec<MediaFile>> {
    Ok(sqlx::query_as("SELECT * FROM media_files WHERE media_id IS NULL AND missing = 0 ORDER BY path").fetch_all(&state.db).await?)
}

#[tauri::command]
pub async fn library_missing_files(state: State<'_, AppState>) -> AppResult<Vec<MediaFile>> {
    Ok(sqlx::query_as("SELECT * FROM media_files WHERE missing = 1 ORDER BY path").fetch_all(&state.db).await?)
}

#[tauri::command]
pub async fn library_forget_missing(app: AppHandle, state: State<'_, AppState>) -> AppResult<u64> {
    let r = sqlx::query("DELETE FROM media_files WHERE missing = 1").execute(&state.db).await?;
    crate::events::emit(&app, crate::events::LIBRARY_CHANGED, ());
    Ok(r.rows_affected())
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub title: String,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub files: Vec<MediaFile>,
}

/// Same title (and same episode for series) present more than once.
#[tauri::command]
pub async fn library_duplicates(state: State<'_, AppState>) -> AppResult<Vec<DuplicateGroup>> {
    let keys: Vec<(i64, Option<i32>, Option<i32>, String)> = sqlx::query_as(
        "SELECT f.media_id, f.season, f.episode, m.title FROM media_files f JOIN media m ON m.id = f.media_id
         WHERE f.missing = 0 GROUP BY f.media_id, f.season, f.episode HAVING COUNT(*) > 1 ORDER BY m.title",
    )
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for (mid, s, e, title) in keys {
        let files: Vec<MediaFile> = sqlx::query_as(
            "SELECT * FROM media_files WHERE media_id = ? AND missing = 0 AND season IS ? AND episode IS ? ORDER BY size DESC",
        )
        .bind(mid)
        .bind(s)
        .bind(e)
        .fetch_all(&state.db)
        .await?;
        out.push(DuplicateGroup { title, season: s, episode: e, files });
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct MissingEpisode {
    pub season: i32,
    pub episode: i32,
    pub name: String,
    pub air_date: Option<String>,
}

/// Aired episodes (per TMDB) that are not on disk.
#[tauri::command]
pub async fn library_missing_episodes(state: State<'_, AppState>, tmdb_id: i64) -> AppResult<Vec<MissingEpisode>> {
    let t = metadata::client(&state).await?;
    let d = metadata::details_cached(&state, &t, "tv", tmdb_id).await?;
    let local = metadata::find_local(&state.db, "tv", tmdb_id).await?;
    let have: Vec<(Option<i32>, Option<i32>, Option<i32>)> = match &local {
        Some(l) => sqlx::query_as("SELECT season, episode, episode_end FROM media_files WHERE media_id = ? AND missing = 0").bind(l.id).fetch_all(&state.db).await?,
        None => vec![],
    };
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let mut out = Vec::new();
    for s in d.seasons.iter().filter(|s| !s.is_special) {
        let key = format!("season:{}:{tmdb_id}:{}", t.language, s.season_number);
        let eps = match metadata::cache_get::<Vec<metadata::Episode>>(&state.db, &key).await {
            Some(e) => e,
            None => {
                let e = t.season(tmdb_id, s.season_number).await?;
                metadata::cache_put(&state.db, &key, &e, 12 * 3600).await;
                e
            }
        };
        for e in eps {
            let aired = e.air_date.as_deref().map(|a| a <= today.as_str()).unwrap_or(false);
            let on_disk = have.iter().any(|(hs, he, hend)| {
                (hs.is_none() || *hs == Some(e.season_number))
                    && he.map(|a| a <= e.episode_number && hend.unwrap_or(a) >= e.episode_number).unwrap_or(false)
            });
            if aired && !on_disk {
                out.push(MissingEpisode { season: e.season_number, episode: e.episode_number, name: e.name, air_date: e.air_date });
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- corrections

#[tauri::command]
pub async fn library_match(app: AppHandle, state: State<'_, AppState>, file_ids: Vec<i64>, media_type: String, tmdb_id: i64) -> AppResult<()> {
    metadata::validate_type(&media_type)?;
    if file_ids.is_empty() || file_ids.len() > 5000 {
        return Err(AppError::validation("Sélection invalide."));
    }
    let t = metadata::client(&state).await?;
    let d = metadata::details_cached(&state, &t, &media_type, tmdb_id).await?;
    let mid = metadata::upsert_media(&state.db, &d.summary).await?;
    for id in &file_ids {
        sqlx::query("UPDATE media_files SET media_id = ?, manual_match = 1, match_confidence = 1 WHERE id = ?").bind(mid).bind(id).execute(&state.db).await?;
    }
    crate::database::log_activity(&state.db, "library", &format!("{} fichier(s) associé(s) à {}", file_ids.len(), d.summary.title), Some(mid)).await;
    crate::events::emit(&app, crate::events::LIBRARY_CHANGED, ());
    Ok(())
}

#[tauri::command]
pub async fn library_unmatch(app: AppHandle, state: State<'_, AppState>, file_ids: Vec<i64>) -> AppResult<()> {
    for id in &file_ids {
        sqlx::query("UPDATE media_files SET media_id = NULL, manual_match = 1, match_confidence = 0 WHERE id = ?").bind(id).execute(&state.db).await?;
    }
    crate::events::emit(&app, crate::events::LIBRARY_CHANGED, ());
    Ok(())
}

#[tauri::command]
pub async fn library_set_episode(state: State<'_, AppState>, file_id: i64, season: Option<i32>, episode: Option<i32>) -> AppResult<()> {
    if season.is_some_and(|s| !(0..=200).contains(&s)) || episode.is_some_and(|e| !(0..=10000).contains(&e)) {
        return Err(AppError::validation("Numéro invalide."));
    }
    sqlx::query("UPDATE media_files SET season = ?, episode = ?, episode_end = NULL, is_special = ? WHERE id = ?")
        .bind(season)
        .bind(episode)
        .bind(season == Some(0))
        .bind(file_id)
        .execute(&state.db)
        .await?;
    Ok(())
}

#[tauri::command]
pub async fn library_probe(state: State<'_, AppState>, file_id: i64) -> AppResult<MediaFile> {
    let f = get_file(&state, file_id).await?;
    let r = probe::probe(Path::new(&f.path)).await?;
    sqlx::query("UPDATE media_files SET probed = 1, duration = ?, width = ?, height = ?, video_codec = ?, audio_langs = ?, sub_langs = ?, resolution = COALESCE(?, resolution) WHERE id = ?")
        .bind(r.duration)
        .bind(r.width)
        .bind(r.height)
        .bind(&r.video_codec)
        .bind(serde_json::to_string(&r.audio_langs)?)
        .bind(serde_json::to_string(&r.sub_langs)?)
        .bind(probe::resolution_label(r.height, r.width))
        .bind(file_id)
        .execute(&state.db)
        .await?;
    get_file(&state, file_id).await
}

#[tauri::command]
pub async fn library_probe_available() -> bool {
    probe::available().await
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct RenamePlan {
    #[ts(type = "number")]
    pub file_id: i64,
    pub from: String,
    pub to: String,
    pub conflict: bool,
}

async fn plan_for(state: &AppState, f: &MediaFile, target_root: Option<&Path>) -> AppResult<RenamePlan> {
    let mid = f.media_id.ok_or_else(|| AppError::validation("Associez d'abord ce fichier à un titre."))?;
    let m: LocalMedia = sqlx::query_as("SELECT * FROM media WHERE id = ?").bind(mid).fetch_one(&state.db).await?;
    let s = state.settings().await;
    let template = if m.media_type == "movie" { &s.automations.movie_template } else { &s.automations.series_template };
    let root: PathBuf = match target_root {
        Some(r) => r.to_path_buf(),
        None => {
            let (p,): (String,) = sqlx::query_as("SELECT path FROM library_roots WHERE id = ?")
                .bind(f.root_id)
                .fetch_optional(&state.db)
                .await?
                .ok_or_else(|| AppError::validation("Emplacement d'origine inconnu."))?;
            PathBuf::from(p)
        }
    };
    let ext = Path::new(&f.path).extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
    let to = organizer::destination(
        &root,
        template,
        &organizer::TemplateVars {
            title: &m.title,
            original_title: &m.original_title,
            year: m.year,
            season: f.season,
            episode: f.episode,
            resolution: f.resolution.as_deref(),
            ext: &ext,
        },
    )?;
    let conflict = to.exists() && !to.to_string_lossy().eq_ignore_ascii_case(&f.path);
    Ok(RenamePlan { file_id: f.id, from: f.path.clone(), to: to.to_string_lossy().to_string(), conflict })
}

#[tauri::command]
pub async fn library_rename_preview(state: State<'_, AppState>, file_ids: Vec<i64>, target_root_id: Option<i64>) -> AppResult<Vec<RenamePlan>> {
    let target = match target_root_id {
        Some(id) => Some(PathBuf::from(sqlx::query_as::<_, (String,)>("SELECT path FROM library_roots WHERE id = ?").bind(id).fetch_one(&state.db).await?.0)),
        None => None,
    };
    let mut out = Vec::new();
    for id in file_ids.iter().take(5000) {
        let f = get_file(&state, *id).await?;
        out.push(plan_for(&state, &f, target.as_deref()).await?);
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct RenameOutcome {
    pub done: u32,
    pub skipped: u32,
    pub errors: Vec<String>,
}

/// Moves/renames files (also moves sibling subtitles). Never overwrites.
#[tauri::command]
pub async fn library_rename_apply(app: AppHandle, state: State<'_, AppState>, file_ids: Vec<i64>, target_root_id: Option<i64>) -> AppResult<RenameOutcome> {
    let target = match target_root_id {
        Some(id) => Some(sqlx::query_as::<_, (i64, String)>("SELECT id, path FROM library_roots WHERE id = ?").bind(id).fetch_one(&state.db).await?),
        None => None,
    };
    let allowed = filesystem::allowed_roots(&state).await?;
    let mut out = RenameOutcome { done: 0, skipped: 0, errors: vec![] };
    for id in file_ids.iter().take(5000) {
        let res: AppResult<bool> = async {
            let f = get_file(&state, *id).await?;
            let plan = plan_for(&state, &f, target.as_ref().map(|t| Path::new(&t.1))).await?;
            if plan.from.eq_ignore_ascii_case(&plan.to) {
                return Ok(false);
            }
            if plan.conflict {
                return Err(AppError::fs(format!("Existe déjà : {}", plan.to)));
            }
            let from = PathBuf::from(&plan.from);
            let to = PathBuf::from(&plan.to);
            if !filesystem::is_within(&from, &allowed) || !filesystem::is_within(&to, &allowed) {
                return Err(AppError::validation("Déplacement hors des emplacements gérés refusé."));
            }
            let subs = scanner::external_subtitles(&from);
            filesystem::move_file(&from, &to).await?;
            let new_stem = to.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let old_stem = from.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            for s in subs {
                let sp = PathBuf::from(&s);
                let name = sp.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let suffix = &name[old_stem.len().min(name.len())..];
                if let Some(dir) = to.parent() {
                    let _ = filesystem::move_file(&sp, &dir.join(format!("{new_stem}{suffix}"))).await;
                }
            }
            // remove the old folder if it became empty
            if let Some(dir) = from.parent() {
                let _ = tokio::fs::remove_dir(dir).await;
            }
            sqlx::query("UPDATE media_files SET path = ?, root_id = COALESCE(?, root_id), external_subs = ? WHERE id = ?")
                .bind(&plan.to)
                .bind(target.as_ref().map(|t| t.0))
                .bind(serde_json::to_string(&scanner::external_subtitles(&to))?)
                .bind(id)
                .execute(&state.db)
                .await?;
            Ok(true)
        }
        .await;
        match res {
            Ok(true) => out.done += 1,
            Ok(false) => out.skipped += 1,
            Err(e) => out.errors.push(e.to_string()),
        }
    }
    tracing::info!(done = out.done, errors = out.errors.len(), "rename applied");
    crate::events::emit(&app, crate::events::LIBRARY_CHANGED, ());
    Ok(out)
}

/// Sends a file to the Windows recycle bin (recoverable) and forgets it.
#[tauri::command]
pub async fn library_trash_file(app: AppHandle, state: State<'_, AppState>, file_id: i64) -> AppResult<()> {
    let f = get_file(&state, file_id).await?;
    let p = PathBuf::from(&f.path);
    let allowed = filesystem::allowed_roots(&state).await?;
    if !filesystem::is_within(&p, &allowed) {
        return Err(AppError::validation("Ce fichier n'appartient à aucun emplacement géré."));
    }
    if p.exists() {
        let p2 = p.clone();
        tokio::task::spawn_blocking(move || trash::delete(&p2))
            .await
            .map_err(|e| AppError::internal(e.to_string()))?
            .map_err(|e| AppError::fs(format!("Impossible de placer le fichier dans la corbeille : {e}")))?;
    }
    sqlx::query("DELETE FROM media_files WHERE id = ?").bind(file_id).execute(&state.db).await?;
    crate::database::log_activity(&state.db, "library", &format!("Placé dans la corbeille : {}", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()), f.media_id).await;
    crate::events::emit(&app, crate::events::LIBRARY_CHANGED, ());
    Ok(())
}

/// Registers a single finished file in the library (used by post-processing).
pub async fn register_file(state: &AppState, path: &Path, media_id: i64, season: Option<i32>, episode: Option<i32>) -> AppResult<i64> {
    let roots: Vec<(i64, String)> = sqlx::query_as("SELECT id, path FROM library_roots").fetch_all(&state.db).await?;
    let root_id = roots
        .iter()
        .filter(|(_, r)| filesystem::is_within(path, &[PathBuf::from(r)]))
        .max_by_key(|(_, r)| r.len())
        .map(|(id, _)| *id);
    let Some(root_id) = root_id else {
        return Err(AppError::validation("Le fichier n'est dans aucun emplacement de bibliothèque."));
    };
    let meta = tokio::fs::metadata(path).await?;
    let mut pf = parser::parse_path(path);
    pf.season = season.or(pf.season);
    pf.episode = episode.or(pf.episode);
    let subs = serde_json::to_string(&scanner::external_subtitles(path))?;
    let id = scanner::insert_file(state, root_id, &path.to_string_lossy(), meta.len() as i64, now(), &pf, &subs).await?;
    sqlx::query("UPDATE media_files SET media_id = ?, match_confidence = 1 WHERE id = ?").bind(media_id).bind(id).execute(&state.db).await?;
    Ok(id)
}
