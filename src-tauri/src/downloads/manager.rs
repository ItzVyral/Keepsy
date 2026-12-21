//! Background task: sends queued items to the client within the concurrency
//! limit, mirrors client state into SQLite, detects completion, retries errors.
//! It survives restarts: rows are reconciled with the client by tag on each tick.

use std::collections::HashMap;
use std::time::Duration;

use tauri::{AppHandle, Manager};

use super::{list, tag_of, Download, ACTIVE};
use crate::database::now;
use crate::error::AppResult;
use crate::events;
use crate::integrations::qbittorrent::{self, Torrent};
use crate::state::AppState;

const TICK: Duration = Duration::from_secs(2);
/// A sent torrent that never shows up in the client after this long is an error.
const MISSING_GRACE_SECS: i64 = 90;

pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // give the UI a moment to start
        tokio::time::sleep(Duration::from_secs(2)).await;
        super::apply_network_limits(&app).await;
        let mut last_error: Option<String> = None;
        loop {
            let state = app.state::<AppState>();
            match tick(&app, &state).await {
                Ok(()) => last_error = None,
                Err(e) => {
                    let msg = e.to_string();
                    if last_error.as_deref() != Some(msg.as_str()) {
                        tracing::warn!(error = %msg, "download manager tick failed");
                        last_error = Some(msg);
                    }
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(TICK) => {}
                _ = state.download_wakeup.notified() => {}
            }
        }
    });
}

pub async fn emit_update(app: &AppHandle) {
    let state = app.state::<AppState>();
    if let Ok(v) = list(&state.db, "current").await {
        events::emit(app, events::DOWNLOADS_UPDATED, v);
    }
}

async fn tick(app: &AppHandle, state: &AppState) -> AppResult<()> {
    let pending: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM downloads WHERE status IN ('queued','sending','downloading','stalled','paused','queued_client','moving','error') OR (status = 'completed' AND post_processed = 0)",
    )
    .fetch_one(&state.db)
    .await?;
    if pending.0 == 0 {
        return Ok(());
    }
    if !crate::integrations::is_enabled(&state.db, "qbittorrent").await {
        return Ok(());
    }

    let settings = state.settings().await;
    let category = settings.downloads.category.clone();
    let torrents: Vec<Torrent> = {
        let q = qbittorrent::session(state).await?;
        q.torrents(&category).await?
    };
    let by_tag: HashMap<String, &Torrent> = torrents
        .iter()
        .flat_map(|t| t.tags.split(',').map(move |tag| (tag.trim().to_string(), t)))
        .filter(|(tag, _)| tag.starts_with("keepsy-"))
        .collect();

    let rows = list(&state.db, "all").await?;
    let mut changed = false;

    // 1. mirror client state
    // An "error" row whose torrent is actually in the client (e.g. a send reported as failed
    // although the client accepted it) is recovered and synced like any active download.
    for d in rows.iter().filter(|d| {
        ACTIVE.contains(&d.status.as_str())
            || (d.status == "completed" && !d.post_processed)
            || (d.status == "error" && by_tag.contains_key(&tag_of(&d.id)))
    }) {
        let tag = tag_of(&d.id);
        match by_tag.get(&tag) {
            Some(t) => {
                if sync_row(app, state, d, t).await? {
                    changed = true;
                }
            }
            None => {
                let since = d.started_at.unwrap_or(d.updated_at);
                if d.status != "completed" && now() - since > MISSING_GRACE_SECS {
                    sqlx::query("UPDATE downloads SET status = 'error', error = ?, updated_at = ? WHERE id = ?")
                        .bind("Le téléchargement n'existe plus dans qBittorrent (supprimé manuellement ou source invalide).")
                        .bind(now())
                        .bind(&d.id)
                        .execute(&state.db)
                        .await?;
                    changed = true;
                } else if d.status == "completed" && !d.post_processed {
                    // removed from the client after completion: still post-process from saved paths
                    crate::automations::post_process(app, state, &d.id).await;
                    changed = true;
                }
            }
        }
    }

    // 2. auto-retry errors (exponential-ish backoff)
    if settings.downloads.auto_retry {
        let r = sqlx::query(
            "UPDATE downloads SET status = 'queued', updated_at = ? WHERE status = 'error' AND info_hash IS NULL AND retries < ? AND updated_at < ? - 60 * (retries + 1)",
        )
        .bind(now())
        .bind(settings.downloads.max_retries as i64)
        .bind(now())
        .execute(&state.db)
        .await?;
        if r.rows_affected() > 0 {
            changed = true;
        }
    }

    // 3. send queued items while under the concurrency limit
    let active = rows.iter().filter(|d| matches!(d.status.as_str(), "sending" | "downloading" | "stalled" | "queued_client")).count() as u32;
    let slots = settings.network.max_concurrent_downloads.saturating_sub(active);
    if slots > 0 {
        let queued: Vec<(String,)> = sqlx::query_as(
            "SELECT id FROM downloads WHERE status = 'queued' ORDER BY priority DESC, created_at ASC LIMIT ?",
        )
        .bind(slots as i64)
        .fetch_all(&state.db)
        .await?;
        for (id,) in queued {
            send(app, state, &id, &settings).await;
            changed = true;
        }
    }

    if changed || rows.iter().any(|d| d.status == "downloading") {
        emit_update(app).await;
    }
    Ok(())
}

async fn send(app: &AppHandle, state: &AppState, id: &str, settings: &crate::settings::Settings) {
    let row: Option<(Option<String>, i32, String)> =
        sqlx::query_as("SELECT download_url, dl_limit, title FROM downloads WHERE id = ?")
            .bind(id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    let Some((Some(url), limit, title)) = row else { return };
    let _ = sqlx::query("UPDATE downloads SET status = 'sending', updated_at = ? WHERE id = ?").bind(now()).bind(id).execute(&state.db).await;

    let res = async {
        let q = qbittorrent::session(state).await?;
        let library = if settings.downloads.direct_to_library { super::library_target(state, id).await } else { None };
        let save = match library {
            Some(dir) => dir.to_string_lossy().to_string(),
            None if settings.storage.download_dir.trim().is_empty() => q.default_save_path().await.unwrap_or_default(),
            None => settings.storage.download_dir.clone(),
        };
        q.ensure_category(&settings.downloads.category, &save).await;
        q.add(&url, &save, &settings.downloads.category, &tag_of(id), limit as i64 * 1024).await?;
        crate::error::AppResult::Ok(save)
    }
    .await;

    match res {
        Ok(save) => {
            let _ = sqlx::query("UPDATE downloads SET status = 'downloading', save_path = ?, started_at = ?, error = NULL, updated_at = ? WHERE id = ?")
                .bind(save)
                .bind(now())
                .bind(now())
                .bind(id)
                .execute(&state.db)
                .await;
            tracing::info!(download = id, "sent to qBittorrent");
        }
        Err(e) => {
            let msg = e.to_string();
            let _ = sqlx::query("UPDATE downloads SET status = 'error', error = ?, retries = retries + 1, updated_at = ? WHERE id = ?")
                .bind(&msg)
                .bind(now())
                .bind(id)
                .execute(&state.db)
                .await;
            tracing::warn!(download = id, error = %msg, "sending to client failed");
            events::notify(app, "error", "Échec de l'envoi au client", format!("{title} : {msg}"));
        }
    }
}

/// Updates one row from its torrent. Returns true when something user-visible changed.
async fn sync_row(app: &AppHandle, state: &AppState, d: &Download, t: &Torrent) -> AppResult<bool> {
    let mut status = t.keepsy_status().to_string();
    // honour Keepsy-side pause even if the client reports "stalled" for a moment
    if d.status == "paused" && status != "completed" && status != "error" {
        status = "paused".into();
    }
    let size = if t.total_size > 0 { t.total_size } else if t.size > 0 { t.size } else { d.size };
    let eta = if t.eta >= 8_640_000 || t.eta < 0 { None } else { Some(t.eta) };
    let error = if status == "error" {
        Some(if t.state == "missingFiles" { "Fichiers introuvables sur le disque.".to_string() } else { "qBittorrent signale une erreur sur ce torrent.".to_string() })
    } else {
        None
    };
    // first completion only (a later move inside qBittorrent must not notify again)
    let completed_now = status == "completed" && d.status != "completed" && d.completed_at.is_none();
    sqlx::query(
        "UPDATE downloads SET status = ?, progress = ?, downloaded = ?, speed = ?, eta = ?, size = ?, info_hash = ?, save_path = ?, content_path = ?, seeds = ?, swarm_seeds = ?, priority = CASE WHEN ? > 0 THEN ? ELSE priority END, error = ?,
         completed_at = CASE WHEN ? THEN ? ELSE completed_at END, updated_at = CASE WHEN status != ? OR progress != ? THEN ? ELSE updated_at END
         WHERE id = ?",
    )
    .bind(&status)
    .bind(t.progress)
    .bind(if t.downloaded > 0 { t.downloaded } else { (t.progress * size as f64) as i64 })
    .bind(t.dlspeed)
    .bind(eta)
    .bind(size)
    .bind(t.hash.to_lowercase())
    .bind(&t.save_path)
    .bind(&t.content_path)
    .bind(t.num_seeds)
    .bind(t.num_complete.max(t.num_seeds))
    .bind(t.priority)
    .bind(t.priority as i32)
    .bind(error)
    .bind(completed_now)
    .bind(now())
    .bind(&status)
    .bind(t.progress)
    .bind(now())
    .bind(&d.id)
    .execute(&state.db)
    .await?;

    if completed_now {
        tracing::info!(download = %d.id, "download completed");
        crate::database::log_activity(&state.db, "download_done", &format!("Téléchargement terminé : {}", d.title), d.media_id).await;
        let s = state.settings().await;
        if s.downloads.notify_on_complete {
            events::system_notification(app, "Téléchargement terminé", &d.title);
        }
        events::notify(app, "success", "Téléchargement terminé", d.title.clone());
    }
    if status == "completed" && !d.post_processed {
        crate::automations::post_process(app, state, &d.id).await;
    }
    Ok(d.status != status || (d.progress - t.progress).abs() > f64::EPSILON || d.speed != t.dlspeed)
}
