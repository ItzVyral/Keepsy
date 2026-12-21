//! Downloads: release search (Prowlarr), Keepsy's own queue, and live
//! synchronisation with the download client (qBittorrent).
//!
//! Lifecycle of a row in `downloads`:
//!   queued ─▶ sending ─▶ downloading/stalled/paused/queued_client ─▶ completed
//!      │          └──────▶ error (auto-retry re-queues it)
//!      └─ held (paused inside Keepsy's queue)          cancelled (user)

pub mod manager;
pub mod releases;

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;

use crate::database::now;
use crate::error::{AppError, AppResult};
use crate::integrations::qbittorrent;
use crate::state::AppState;

pub const ACTIVE: &[&str] = &["sending", "downloading", "stalled", "paused", "queued_client", "moving"];

/// Library folder for a download: `<Films|Séries|Animés>\<Titre (année)>`. None when not configured.
pub async fn library_target(state: &AppState, download_id: &str) -> Option<std::path::PathBuf> {
    let row: Option<(Option<String>, String, Option<i32>, Option<bool>)> = sqlx::query_as(
        "SELECT d.media_type, d.title, m.year, m.is_anime FROM downloads d LEFT JOIN media m ON m.id = d.media_id WHERE d.id = ?",
    )
    .bind(download_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let (media_type, title, year, is_anime) = row?;
    let media_type = media_type?;
    let s = state.settings().await;
    let root = crate::automations::library_dir_for(&s, &media_type, is_anime.unwrap_or(false))?;
    if !root.is_dir() {
        return None;
    }
    let folder = match (media_type.as_str(), year) {
        ("movie", Some(y)) => format!("{title} ({y})"),
        _ => title,
    };
    crate::filesystem::safe_join(&root, &crate::filesystem::sanitize_component(&folder)).ok()
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, sqlx::FromRow)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub id: String,
    #[ts(type = "number | null")]
    pub media_id: Option<i64>,
    #[ts(type = "number | null")]
    pub tmdb_id: Option<i64>,
    pub media_type: Option<String>,
    pub title: String,
    pub poster_path: Option<String>,
    pub release_title: String,
    pub indexer: String,
    pub protocol: String,
    #[ts(type = "number")]
    pub size: i64,
    pub info_hash: Option<String>,
    pub client: String,
    pub status: String,
    pub progress: f64,
    #[ts(type = "number")]
    pub downloaded: i64,
    #[ts(type = "number")]
    pub speed: i64,
    #[ts(type = "number | null")]
    pub eta: Option<i64>,
    pub priority: i32,
    /// KiB/s, 0 = unlimited
    pub dl_limit: i32,
    pub save_path: Option<String>,
    pub content_path: Option<String>,
    pub error: Option<String>,
    pub retries: i32,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    /// JSON: release info declared by the name (languages, resolution...)
    pub attributes: String,
    pub post_processed: bool,
    /// Seeders connected right now / seeders in the whole swarm (from the client).
    pub seeds: i32,
    pub swarm_seeds: i32,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number | null")]
    pub started_at: Option<i64>,
    #[ts(type = "number | null")]
    pub completed_at: Option<i64>,
    #[ts(type = "number")]
    pub updated_at: i64,
}

const COLUMNS: &str = "id, media_id, tmdb_id, media_type, title, poster_path, release_title, indexer, protocol, size, info_hash, client, status, progress, downloaded, speed, eta, priority, dl_limit, save_path, content_path, error, retries, season, episode, attributes, post_processed, seeds, swarm_seeds, created_at, started_at, completed_at, updated_at";

pub async fn get(pool: &SqlitePool, id: &str) -> AppResult<Download> {
    sqlx::query_as::<_, Download>(&format!("SELECT {COLUMNS} FROM downloads WHERE id = ?"))
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| AppError::not_found("Téléchargement introuvable."))
}

pub async fn list(pool: &SqlitePool, filter: &str) -> AppResult<Vec<Download>> {
    let where_clause = match filter {
        "active" => "status IN ('sending','downloading','stalled','paused','queued_client','moving')",
        "queue" => "status IN ('queued','held')",
        "history" => "status IN ('completed','cancelled','error')",
        "current" => "status NOT IN ('cancelled') AND (status != 'completed' OR completed_at > strftime('%s','now') - 86400)",
        _ => "1 = 1",
    };
    let order = if filter == "queue" { "priority DESC, created_at ASC" } else { "updated_at DESC" };
    Ok(sqlx::query_as::<_, Download>(&format!("SELECT {COLUMNS} FROM downloads WHERE {where_clause} ORDER BY {order} LIMIT 500"))
        .fetch_all(pool)
        .await?)
}

async fn set_status(pool: &SqlitePool, id: &str, status: &str, error: Option<&str>) -> AppResult<()> {
    sqlx::query("UPDATE downloads SET status = ?, error = ?, updated_at = ? WHERE id = ?")
        .bind(status)
        .bind(error)
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

fn tag_of(id: &str) -> String {
    format!("keepsy-{id}")
}

/// Pushes global speed limits & concurrency to the client (best effort).
pub async fn apply_network_limits(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !crate::integrations::is_enabled(&state.db, "qbittorrent").await {
        return;
    }
    let s = state.settings().await;
    let res = async {
        let q = qbittorrent::session(&state).await?;
        q.set_global_limits(s.network.global_download_limit as i64 * 1024, s.network.global_upload_limit as i64 * 1024).await?;
        q.set_preferences(serde_json::json!({
            "max_active_downloads": s.network.max_concurrent_downloads,
            "max_connec": s.network.max_connections,
        }))
        .await?;
        AppResult::Ok(())
    }
    .await;
    if let Err(e) = res {
        tracing::warn!(error = %e, "applying limits to qBittorrent failed");
    }
}

// ---------------------------------------------------------------- commands

#[tauri::command]
pub async fn downloads_list(state: State<'_, AppState>, filter: Option<String>) -> AppResult<Vec<Download>> {
    list(&state.db, filter.as_deref().unwrap_or("current")).await
}

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct EnqueueInput {
    pub release_id: String,
    #[ts(type = "number")]
    pub tmdb_id: i64,
    pub media_type: String,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    /// KiB/s, None = default from settings
    pub dl_limit: Option<i32>,
    pub priority: Option<i32>,
}

#[tauri::command]
pub async fn download_enqueue(app: AppHandle, state: State<'_, AppState>, input: EnqueueInput) -> AppResult<Download> {
    crate::metadata::validate_type(&input.media_type)?;
    let rel = releases::cached_release(&state.db, &input.release_id)
        .await
        .ok_or_else(|| AppError::validation("Cette source a expiré : relancez la recherche."))?;
    let url = rel.download_url.clone().or(rel.magnet_url.clone()).ok_or_else(|| AppError::validation("Cette source ne fournit pas de lien de téléchargement."))?;
    if rel.protocol != "torrent" {
        return Err(AppError::validation("Seules les sources torrent sont prises en charge par le client configuré (qBittorrent)."));
    }

    let t = crate::metadata::client(&state).await?;
    let details = crate::metadata::details_cached(&state, &t, &input.media_type, input.tmdb_id).await?;
    let media_id = crate::metadata::upsert_media(&state.db, &details.summary).await?;

    let dup: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM downloads WHERE release_title = ? AND status NOT IN ('cancelled','error','completed')",
    )
    .bind(&rel.title)
    .fetch_optional(&state.db)
    .await?;
    if dup.is_some() {
        return Err(AppError::validation("Cette source est déjà dans vos téléchargements."));
    }

    let s = state.settings().await;
    let id = uuid::Uuid::new_v4().simple().to_string();
    let info = crate::search::release::parse(&rel.title);
    let ts = now();
    sqlx::query(
        "INSERT INTO downloads (id, media_id, tmdb_id, media_type, title, poster_path, release_title, indexer, protocol, size, download_url, info_hash, client, tag, status, priority, dl_limit, season, episode, attributes, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'qbittorrent', ?, 'queued', ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(media_id)
    .bind(input.tmdb_id)
    .bind(&input.media_type)
    .bind(&details.summary.title)
    .bind(&details.summary.poster_path)
    .bind(&rel.title)
    .bind(&rel.indexer)
    .bind(&rel.protocol)
    .bind(rel.size)
    .bind(&url)
    .bind(rel.info_hash.as_ref().map(|h| h.to_lowercase()))
    .bind(tag_of(&id))
    .bind(input.priority.unwrap_or(0).clamp(-10, 10))
    .bind(input.dl_limit.unwrap_or(s.network.per_download_limit as i32).max(0))
    .bind(input.season.or(info.season))
    .bind(input.episode.or(info.episodes.first().copied().filter(|_| info.episodes.len() == 1)))
    .bind(serde_json::to_string(&info)?)
    .bind(ts)
    .bind(ts)
    .execute(&state.db)
    .await?;
    crate::database::log_activity(&state.db, "download", &format!("Ajouté à la file : {}", details.summary.title), Some(media_id)).await;
    tracing::info!(download = %id, "download queued");
    state.download_wakeup.notify_one();
    manager::emit_update(&app).await;
    get(&state.db, &id).await
}

async fn with_torrent<F, Fut>(state: &AppState, id: &str, f: F) -> AppResult<()>
where
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<Output = AppResult<()>>,
{
    let d = get(&state.db, id).await?;
    let hash = d.info_hash.ok_or_else(|| AppError::validation("Ce téléchargement n'est pas encore chez le client."))?;
    f(hash).await
}

/// action: pause | resume | cancel | remove | retry | recheck | top | up | down | bottom
#[tauri::command]
pub async fn download_action(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    action: String,
    delete_files: Option<bool>,
) -> AppResult<Download> {
    let st: &AppState = &state;
    let d = get(&state.db, &id).await?;
    let in_client = ACTIVE.contains(&d.status.as_str()) || (d.status == "completed" && d.info_hash.is_some());
    match action.as_str() {
        "pause" => {
            if d.status == "queued" {
                set_status(&state.db, &id, "held", None).await?;
            } else {
                with_torrent(st, &id, |h| async move { qbittorrent::session(st).await?.pause(&h).await }).await?;
                set_status(&state.db, &id, "paused", None).await?;
            }
        }
        "resume" => {
            if d.status == "held" {
                set_status(&state.db, &id, "queued", None).await?;
            } else {
                with_torrent(st, &id, |h| async move { qbittorrent::session(st).await?.resume(&h).await }).await?;
                set_status(&state.db, &id, "downloading", None).await?;
            }
        }
        "cancel" => {
            if in_client {
                if let Some(h) = &d.info_hash {
                    qbittorrent::session(&state).await?.delete(h, delete_files.unwrap_or(true)).await?;
                }
            }
            set_status(&state.db, &id, "cancelled", None).await?;
            crate::database::log_activity(&state.db, "download", &format!("Annulé : {}", d.title), d.media_id).await;
        }
        "remove" => {
            if in_client && d.status != "completed" {
                return Err(AppError::validation("Annulez d'abord ce téléchargement avant de le retirer de l'historique."));
            }
            if delete_files.unwrap_or(false) {
                if let Some(h) = &d.info_hash {
                    if let Ok(q) = qbittorrent::session(&state).await {
                        if let Err(e) = q.delete(h, true).await {
                            tracing::warn!(error = %e, "delete files from client failed");
                        }
                    }
                }
            }
            sqlx::query("DELETE FROM downloads WHERE id = ?").bind(&id).execute(&state.db).await?;
            manager::emit_update(&app).await;
            return Ok(d);
        }
        "retry" => {
            if !matches!(d.status.as_str(), "error" | "cancelled") {
                return Err(AppError::validation("Seuls les téléchargements en erreur ou annulés peuvent être relancés."));
            }
            sqlx::query("UPDATE downloads SET status = 'queued', error = NULL, retries = 0, info_hash = CASE WHEN status = 'cancelled' THEN NULL ELSE info_hash END, progress = 0, updated_at = ? WHERE id = ?")
                .bind(now())
                .bind(&id)
                .execute(&state.db)
                .await?;
        }
        "relocate" => {
            let target = library_target(&state, &id).await.ok_or_else(|| {
                AppError::NotConfigured("Définissez le dossier de bibliothèque (Films, Séries ou Animés) dans Paramètres › Stockage.".into())
            })?;
            let target = target.to_string_lossy().to_string();
            with_torrent(st, &id, |h| {
                let target = target.clone();
                async move { qbittorrent::session(st).await?.set_location(&h, &target).await }
            })
            .await?;
            // re-run post-processing once qBittorrent reports the new location
            sqlx::query("UPDATE downloads SET save_path = ?, post_processed = 0, updated_at = ? WHERE id = ?")
                .bind(&target)
                .bind(now())
                .bind(&id)
                .execute(&state.db)
                .await?;
            crate::database::log_activity(&state.db, "download", &format!("Déplacé vers la bibliothèque : {}", d.title), d.media_id).await;
        }
        "recheck" => {
            with_torrent(st, &id, |h| async move { qbittorrent::session(st).await?.recheck(&h).await }).await?;
        }
        "top" | "up" | "down" | "bottom" => {
            if matches!(d.status.as_str(), "queued" | "held") {
                let delta = match action.as_str() { "top" => 10, "up" => 1, "down" => -1, _ => -10 };
                sqlx::query("UPDATE downloads SET priority = MAX(-10, MIN(10, priority + ?)), updated_at = ? WHERE id = ?")
                    .bind(delta)
                    .bind(now())
                    .bind(&id)
                    .execute(&state.db)
                    .await?;
            } else {
                let op = match action.as_str() { "top" => "topPrio", "up" => "increasePrio", "down" => "decreasePrio", _ => "bottomPrio" };
                with_torrent(st, &id, |h| async move { qbittorrent::session(st).await?.priority(&h, op).await }).await?;
            }
        }
        _ => return Err(AppError::validation("Action inconnue.")),
    }
    state.download_wakeup.notify_one();
    manager::emit_update(&app).await;
    get(&state.db, &id).await
}

/// Per-download speed limit in KiB/s (0 = unlimited).
#[tauri::command]
pub async fn download_set_limit(app: AppHandle, state: State<'_, AppState>, id: String, kib: i32) -> AppResult<Download> {
    if !(0..=10_000_000).contains(&kib) {
        return Err(AppError::validation("Limite invalide."));
    }
    let d = get(&state.db, &id).await?;
    if let (Some(h), true) = (&d.info_hash, ACTIVE.contains(&d.status.as_str())) {
        qbittorrent::session(&state).await?.set_download_limit(h, kib as i64 * 1024).await?;
    }
    sqlx::query("UPDATE downloads SET dl_limit = ?, updated_at = ? WHERE id = ?")
        .bind(kib)
        .bind(now())
        .bind(&id)
        .execute(&state.db)
        .await?;
    manager::emit_update(&app).await;
    get(&state.db, &id).await
}

#[tauri::command]
pub async fn downloads_clear_history(app: AppHandle, state: State<'_, AppState>) -> AppResult<u64> {
    let r = sqlx::query("DELETE FROM downloads WHERE status IN ('cancelled','error') OR (status = 'completed' AND post_processed = 1)")
        .execute(&state.db)
        .await?;
    manager::emit_update(&app).await;
    Ok(r.rows_affected())
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ClientStatus {
    pub configured: bool,
    pub connected: bool,
    pub message: String,
}

#[tauri::command]
pub async fn downloads_client_status(state: State<'_, AppState>) -> AppResult<ClientStatus> {
    if !crate::integrations::is_enabled(&state.db, "qbittorrent").await {
        return Ok(ClientStatus {
            configured: false,
            connected: false,
            message: "Aucun client de téléchargement configuré.".into(),
        });
    }
    match qbittorrent::session(&state).await {
        Ok(q) => match q.version().await {
            Ok(v) => Ok(ClientStatus { configured: true, connected: true, message: format!("qBittorrent {v}") }),
            Err(e) => Ok(ClientStatus { configured: true, connected: false, message: e.to_string() }),
        },
        Err(e) => Ok(ClientStatus { configured: true, connected: false, message: e.to_string() }),
    }
}
