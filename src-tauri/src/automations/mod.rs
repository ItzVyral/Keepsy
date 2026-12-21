//! Automations: post-processing of finished downloads, periodic library scans,
//! media-server refresh, and the release calendar.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;

use crate::database::now;
use crate::error::{AppError, AppResult};
use crate::filesystem;
use crate::library::organizer;
use crate::state::AppState;

pub fn library_dir_for(s: &crate::settings::Settings, media_type: &str, is_anime: bool) -> Option<PathBuf> {
    let d = if is_anime && !s.storage.anime_dir.is_empty() {
        &s.storage.anime_dir
    } else if media_type == "movie" {
        &s.storage.movies_dir
    } else {
        &s.storage.series_dir
    };
    (!d.trim().is_empty()).then(|| PathBuf::from(d))
}

fn videos_in(content: &Path) -> Vec<PathBuf> {
    if content.is_file() {
        return if filesystem::is_video(content) { vec![content.to_path_buf()] } else { vec![] };
    }
    walkdir::WalkDir::new(content)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file() && filesystem::is_video(e.path()))
        .filter(|e| !e.file_name().to_string_lossy().to_lowercase().contains("sample"))
        .map(|e| e.into_path())
        .collect()
}

/// Runs once per completed download. Failures are reported, never fatal, and
/// the row is marked processed so it doesn't loop.
pub async fn post_process(app: &AppHandle, state: &AppState, download_id: &str) {
    let claimed = sqlx::query("UPDATE downloads SET post_processed = 1 WHERE id = ? AND post_processed = 0")
        .bind(download_id)
        .execute(&state.db)
        .await
        .map(|r| r.rows_affected() == 1)
        .unwrap_or(false);
    if !claimed {
        return;
    }
    if let Err(e) = run(app, state, download_id).await {
        tracing::warn!(download = download_id, error = %e, "post-processing failed");
        crate::events::notify(app, "warning", "Traitement après téléchargement", e.to_string());
        crate::database::log_activity(&state.db, "automation_error", &e.to_string(), None).await;
    }
}

async fn run(app: &AppHandle, state: &AppState, download_id: &str) -> AppResult<()> {
    let d = crate::downloads::get(&state.db, download_id).await?;
    let s = state.settings().await;
    let a = &s.automations;
    let Some(content) = d.content_path.as_ref().filter(|c| !c.is_empty()).map(PathBuf::from) else {
        return Ok(());
    };
    let (media_type, media_id) = match (&d.media_type, d.media_id) {
        (Some(t), Some(id)) => (t.clone(), id),
        _ => return Ok(()),
    };
    let media: crate::metadata::LocalMedia = sqlx::query_as("SELECT * FROM media WHERE id = ?").bind(media_id).fetch_one(&state.db).await?;

    let mut final_files: Vec<PathBuf> = Vec::new();
    let already_in_library = library_dir_for(&s, &media_type, media.is_anime)
        .is_some_and(|dir| filesystem::is_within(&content, &[dir]));
    if a.move_completed && !already_in_library {
        let dest_root = library_dir_for(&s, &media_type, media.is_anime)
            .ok_or_else(|| AppError::NotConfigured("Définissez les dossiers de bibliothèque dans Paramètres › Stockage pour ranger automatiquement.".into()))?;
        if a.remove_from_client {
            if let Some(h) = &d.info_hash {
                if let Ok(q) = crate::integrations::qbittorrent::session(state).await {
                    let _ = q.delete(h, false).await;
                }
            }
        }
        for v in videos_in(&content) {
            let pf = crate::library::parser::parse_path(&v);
            let ext = v.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
            let template = if media_type == "movie" { &a.movie_template } else { &a.series_template };
            let dest = if a.rename {
                organizer::destination(&dest_root, template, &organizer::TemplateVars {
                    title: &media.title,
                    original_title: &media.original_title,
                    year: media.year,
                    season: pf.season.or(d.season),
                    episode: pf.episode.or(d.episode),
                    resolution: pf.resolution.as_deref(),
                    ext: &ext,
                })?
            } else {
                filesystem::safe_join(&dest_root, &v.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())?
            };
            if a.remove_from_client {
                filesystem::move_file(&v, &dest).await?;
            } else {
                // keep seeding: hard link (same disk) or copy
                organizer::link_or_copy(&v, &dest).await?;
            }
            final_files.push(dest);
        }
    } else {
        final_files = videos_in(&content);
    }

    // Register in the library if the files sit inside a library location.
    let mut file_ids = Vec::new();
    for f in &final_files {
        let pf = crate::library::parser::parse_path(f);
        if let Ok(id) = crate::library::register_file(state, f, media_id, pf.season.or(d.season), pf.episode.or(d.episode)).await {
            file_ids.push(id);
        }
    }
    if !file_ids.is_empty() {
        crate::events::emit(app, crate::events::LIBRARY_CHANGED, ());
        crate::database::log_activity(&state.db, "library", &format!("{} ajouté à la bibliothèque", media.title), Some(media_id)).await;
    }

    if a.fetch_subtitles {
        let mut n = 0;
        for id in &file_ids {
            match crate::subtitles::auto_fetch(state, *id).await {
                Ok(k) => n += k,
                Err(e) => tracing::warn!(error = %e, "auto subtitles failed"),
            }
        }
        if n > 0 {
            crate::database::log_activity(&state.db, "subtitle", &format!("{n} sous-titre(s) récupéré(s) pour {}", media.title), Some(media_id)).await;
        }
    }
    refresh_media_servers(state).await;
    Ok(())
}

pub async fn refresh_media_servers(state: &AppState) {
    let s = state.settings().await;
    let http = state.http().await;
    if s.automations.refresh_jellyfin {
        if let Ok(cfg) = crate::integrations::config(&state.db, "jellyfin").await {
            if let Err(e) = crate::integrations::mediaserver::jellyfin_refresh(&http, &cfg).await {
                tracing::warn!(error = %e, "jellyfin refresh failed");
            }
        }
    }
    if s.automations.refresh_plex {
        if let Ok(cfg) = crate::integrations::config(&state.db, "plex").await {
            if let Err(e) = crate::integrations::mediaserver::plex_refresh(&http, &cfg).await {
                tracing::warn!(error = %e, "plex refresh failed");
            }
        }
    }
}

/// Periodic library scan + cache housekeeping.
pub fn spawn_scheduler(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last_scan = now();
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let state = app.state::<AppState>();
            let s = state.settings().await;
            let every = s.automations.scan_interval_minutes as i64 * 60;
            if every > 0 && now() - last_scan >= every {
                last_scan = now();
                crate::library::spawn_scan(app.clone(), None);
            }
            crate::metadata::cache_purge(&state.db).await;
        }
    });
}

#[tauri::command]
pub async fn automations_refresh_servers(state: State<'_, AppState>) -> AppResult<()> {
    refresh_media_servers(&state).await;
    Ok(())
}

// ---------------------------------------------------------------- calendar

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct CalendarItem {
    pub date: String,
    pub title: String,
    pub subtitle: String,
    #[ts(type = "number | null")]
    pub tmdb_id: Option<i64>,
    pub media_type: String,
    pub poster_path: Option<String>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    /// "tmdb" | "sonarr"
    pub source: String,
    pub has_file: bool,
}

/// Upcoming episodes for series in the library or favourites (TMDB), plus Sonarr's calendar.
#[tauri::command]
pub async fn calendar_upcoming(state: State<'_, AppState>, days: Option<i64>) -> AppResult<Vec<CalendarItem>> {
    let days = days.unwrap_or(30).clamp(1, 120);
    let today = chrono::Utc::now().date_naive();
    let end = today + chrono::Duration::days(days);
    let (from, to) = (today.format("%Y-%m-%d").to_string(), end.format("%Y-%m-%d").to_string());
    let mut out: Vec<CalendarItem> = Vec::new();

    if let Ok(t) = crate::metadata::client(&state).await {
        let shows: Vec<(i64, String, Option<String>)> = sqlx::query_as(
            "SELECT DISTINCT m.tmdb_id, m.title, m.poster_path FROM media m
             LEFT JOIN media_files f ON f.media_id = m.id
             WHERE m.media_type = 'tv' AND (m.favorite = 1 OR f.id IS NOT NULL) LIMIT 150",
        )
        .fetch_all(&state.db)
        .await?;
        for (id, title, poster) in shows {
            let Ok(d) = crate::metadata::details_cached(&state, &t, "tv", id).await else { continue };
            if let Some(e) = d.next_episode {
                if let Some(date) = e.air_date.clone().filter(|a| *a >= from && *a <= to) {
                    out.push(CalendarItem {
                        date,
                        title: title.clone(),
                        subtitle: format!("S{:02}E{:02} · {}", e.season_number, e.episode_number, e.name),
                        tmdb_id: Some(id),
                        media_type: "tv".into(),
                        poster_path: poster.clone(),
                        season: Some(e.season_number),
                        episode: Some(e.episode_number),
                        source: "tmdb".into(),
                        has_file: false,
                    });
                }
            }
        }
    }

    if let Ok(cfg) = crate::integrations::config(&state.db, "sonarr").await {
        match crate::integrations::arr::Arr::new(state.http().await, cfg).calendar(&from, &to).await {
            Ok(entries) => {
                for e in entries {
                    let date = e.air_date_utc.as_deref().and_then(|d| d.get(0..10)).unwrap_or(&from).to_string();
                    let dup = out.iter().any(|o| o.tmdb_id.is_some() && o.tmdb_id == e.tmdb_id && o.season == Some(e.season_number) && o.episode == Some(e.episode_number));
                    if !dup {
                        out.push(CalendarItem {
                            date,
                            title: e.series_title,
                            subtitle: format!("S{:02}E{:02} · {}", e.season_number, e.episode_number, e.title),
                            tmdb_id: e.tmdb_id,
                            media_type: "tv".into(),
                            poster_path: None,
                            season: Some(e.season_number),
                            episode: Some(e.episode_number),
                            source: "sonarr".into(),
                            has_file: e.has_file,
                        });
                    }
                }
            }
            Err(e) => tracing::warn!(error = %e, "sonarr calendar failed"),
        }
    }
    out.sort_by(|a, b| a.date.cmp(&b.date).then(a.title.cmp(&b.title)));
    Ok(out)
}
