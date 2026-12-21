//! Dashboard & statistics — computed from local data only.

use serde::Serialize;
use tauri::State;
use ts_rs::TS;

use crate::database::now;
use crate::error::AppResult;
use crate::filesystem::{self, DiskInfo};
use crate::metadata::LocalMedia;
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, TS, Default)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Counters {
    pub movies: i32,
    pub series: i32,
    pub episodes: i32,
    pub anime: i32,
    pub active_downloads: i32,
    pub queued_downloads: i32,
    pub completed_downloads: i32,
    pub failed_downloads: i32,
    pub library_files: i32,
    #[ts(type = "number")]
    pub library_size: i64,
    pub unmatched_files: i32,
    pub missing_files: i32,
    pub favorites: i32,
    #[ts(type = "number")]
    pub current_speed: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DayPoint {
    /// YYYY-MM-DD
    pub day: String,
    pub downloads: i32,
    #[ts(type = "number")]
    pub volume: i64,
    pub added: i32,
    /// cumulative files in library at end of day
    pub library_total: i32,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEntry {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub ts: i64,
    pub kind: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub counters: Counters,
    pub days: Vec<DayPoint>,
    pub disks: Vec<DiskInfo>,
    pub recent_media: Vec<LocalMedia>,
    pub most_viewed: Vec<LocalMedia>,
    pub recent_downloads: Vec<crate::downloads::Download>,
    pub activity: Vec<ActivityEntry>,
}

async fn count(state: &AppState, sql: &str) -> AppResult<i64> {
    let (n,): (i64,) = sqlx::query_as(sql).fetch_one(&state.db).await?;
    Ok(n)
}

pub async fn counters(state: &AppState) -> AppResult<Counters> {
    Ok(Counters {
        movies: count(state, "SELECT COUNT(DISTINCT m.id) FROM media m JOIN media_files f ON f.media_id = m.id AND f.missing = 0 WHERE m.media_type = 'movie' AND m.is_anime = 0").await? as i32,
        series: count(state, "SELECT COUNT(DISTINCT m.id) FROM media m JOIN media_files f ON f.media_id = m.id AND f.missing = 0 WHERE m.media_type = 'tv' AND m.is_anime = 0").await? as i32,
        episodes: count(state, "SELECT COUNT(*) FROM media_files f JOIN media m ON m.id = f.media_id WHERE f.missing = 0 AND m.media_type = 'tv' AND f.episode IS NOT NULL").await? as i32,
        anime: count(state, "SELECT COUNT(DISTINCT m.id) FROM media m JOIN media_files f ON f.media_id = m.id AND f.missing = 0 WHERE m.is_anime = 1").await? as i32,
        active_downloads: count(state, "SELECT COUNT(*) FROM downloads WHERE status IN ('sending','downloading','stalled','paused','queued_client','moving')").await? as i32,
        queued_downloads: count(state, "SELECT COUNT(*) FROM downloads WHERE status IN ('queued','held')").await? as i32,
        completed_downloads: count(state, "SELECT COUNT(*) FROM downloads WHERE status = 'completed'").await? as i32,
        failed_downloads: count(state, "SELECT COUNT(*) FROM downloads WHERE status = 'error'").await? as i32,
        library_files: count(state, "SELECT COUNT(*) FROM media_files WHERE missing = 0").await? as i32,
        library_size: count(state, "SELECT COALESCE(SUM(size),0) FROM media_files WHERE missing = 0").await?,
        unmatched_files: count(state, "SELECT COUNT(*) FROM media_files WHERE missing = 0 AND media_id IS NULL").await? as i32,
        missing_files: count(state, "SELECT COUNT(*) FROM media_files WHERE missing = 1").await? as i32,
        favorites: count(state, "SELECT COUNT(*) FROM media WHERE favorite = 1").await? as i32,
        current_speed: count(state, "SELECT COALESCE(SUM(speed),0) FROM downloads WHERE status = 'downloading'").await?,
    })
}

pub async fn days(state: &AppState, n: i64) -> AppResult<Vec<DayPoint>> {
    let n = n.clamp(1, 365);
    let start = chrono::Utc::now().date_naive() - chrono::Duration::days(n - 1);
    let start_ts = start.and_hms_opt(0, 0, 0).map(|d| d.and_utc().timestamp()).unwrap_or(0);
    let dl: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT date(completed_at, 'unixepoch', 'localtime') AS d, COUNT(*), COALESCE(SUM(size),0) FROM downloads
         WHERE status = 'completed' AND completed_at >= ? GROUP BY d",
    )
    .bind(start_ts)
    .fetch_all(&state.db)
    .await?;
    let added: Vec<(String, i64)> = sqlx::query_as(
        "SELECT date(added_at, 'unixepoch', 'localtime') AS d, COUNT(*) FROM media_files WHERE added_at >= ? GROUP BY d",
    )
    .bind(start_ts)
    .fetch_all(&state.db)
    .await?;
    let (before,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM media_files WHERE added_at < ? AND missing = 0")
        .bind(start_ts)
        .fetch_one(&state.db)
        .await?;
    let mut total = before as i32;
    let mut out = Vec::with_capacity(n as usize);
    for i in 0..n {
        let day = (start + chrono::Duration::days(i)).format("%Y-%m-%d").to_string();
        let (c, v) = dl.iter().find(|(d, _, _)| *d == day).map(|(_, c, v)| (*c as i32, *v)).unwrap_or((0, 0));
        let a = added.iter().find(|(d, _)| *d == day).map(|(_, a)| *a as i32).unwrap_or(0);
        total += a;
        out.push(DayPoint { day, downloads: c, volume: v, added: a, library_total: total });
    }
    Ok(out)
}

#[tauri::command]
pub async fn stats_dashboard(state: State<'_, AppState>, days_count: Option<i64>) -> AppResult<Dashboard> {
    let counters = counters(&state).await?;
    let days = days(&state, days_count.unwrap_or(30)).await?;

    // disks: those holding library roots / download folder; fall back to all fixed disks
    let mut paths: Vec<String> = sqlx::query_as::<_, (String,)>("SELECT path FROM library_roots").fetch_all(&state.db).await?.into_iter().map(|r| r.0).collect();
    let s = state.settings().await;
    if !s.storage.download_dir.is_empty() {
        paths.push(s.storage.download_dir.clone());
    }
    let all = filesystem::disks();
    let mut disks: Vec<DiskInfo> = all
        .iter()
        .filter(|d| paths.iter().any(|p| p.to_lowercase().starts_with(&d.mount_point.to_lowercase())))
        .cloned()
        .collect();
    if disks.is_empty() {
        disks = all.into_iter().filter(|d| !d.removable).collect();
    }

    let recent_media: Vec<LocalMedia> = sqlx::query_as(
        "SELECT m.* FROM media m JOIN (SELECT media_id, MAX(added_at) AS a FROM media_files WHERE missing = 0 AND media_id IS NOT NULL GROUP BY media_id) f
         ON f.media_id = m.id ORDER BY f.a DESC LIMIT 12",
    )
    .fetch_all(&state.db)
    .await?;
    let most_viewed: Vec<LocalMedia> = sqlx::query_as(
        "SELECT * FROM media WHERE view_count > 0 AND last_viewed > ? ORDER BY view_count DESC, last_viewed DESC LIMIT 10",
    )
    .bind(now() - 30 * 86400)
    .fetch_all(&state.db)
    .await?;
    let recent_downloads = crate::downloads::list(&state.db, "all").await?.into_iter().take(6).collect();
    let activity: Vec<ActivityEntry> = sqlx::query_as::<_, (i64, i64, String, String)>("SELECT id, ts, kind, message FROM activity ORDER BY ts DESC LIMIT 15")
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .map(|(id, ts, kind, message)| ActivityEntry { id, ts, kind, message })
        .collect();
    Ok(Dashboard { counters, days, disks, recent_media, most_viewed, recent_downloads, activity })
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Breakdown {
    pub label: String,
    pub value: i32,
    #[ts(type = "number")]
    pub size: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DetailedStats {
    pub days: Vec<DayPoint>,
    pub by_resolution: Vec<Breakdown>,
    pub by_genre: Vec<Breakdown>,
    pub by_indexer: Vec<Breakdown>,
    pub by_decade: Vec<Breakdown>,
    #[ts(type = "number")]
    pub total_downloaded: i64,
    pub avg_download_minutes: Option<f64>,
}

#[tauri::command]
pub async fn stats_detailed(state: State<'_, AppState>, days_count: Option<i64>) -> AppResult<DetailedStats> {
    let days = days(&state, days_count.unwrap_or(90)).await?;
    let by_resolution = sqlx::query_as::<_, (Option<String>, i64, i64)>(
        "SELECT COALESCE(resolution, 'Inconnue'), COUNT(*), COALESCE(SUM(size),0) FROM media_files WHERE missing = 0 GROUP BY 1 ORDER BY 2 DESC",
    )
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .map(|(l, v, s)| Breakdown { label: l.unwrap_or_default(), value: v as i32, size: s })
    .collect();

    let mut genre_counts: std::collections::HashMap<String, (i32, i64)> = Default::default();
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT m.genres, COALESCE(SUM(f.size),0) FROM media m JOIN media_files f ON f.media_id = m.id AND f.missing = 0 GROUP BY m.id",
    )
    .fetch_all(&state.db)
    .await?;
    for (g, size) in rows {
        for name in serde_json::from_str::<Vec<String>>(&g).unwrap_or_default() {
            let e = genre_counts.entry(name).or_default();
            e.0 += 1;
            e.1 += size;
        }
    }
    let mut by_genre: Vec<Breakdown> = genre_counts.into_iter().map(|(label, (value, size))| Breakdown { label, value, size }).collect();
    by_genre.sort_by(|a, b| b.value.cmp(&a.value));
    by_genre.truncate(10);

    let by_indexer = sqlx::query_as::<_, (String, i64, i64)>(
        "SELECT indexer, COUNT(*), COALESCE(SUM(size),0) FROM downloads WHERE status = 'completed' AND indexer != '' GROUP BY indexer ORDER BY 2 DESC LIMIT 10",
    )
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .map(|(label, v, size)| Breakdown { label, value: v as i32, size })
    .collect();

    let by_decade = sqlx::query_as::<_, (i64, i64)>(
        "SELECT (m.year / 10) * 10 AS dec, COUNT(DISTINCT m.id) FROM media m JOIN media_files f ON f.media_id = m.id AND f.missing = 0 WHERE m.year IS NOT NULL GROUP BY dec ORDER BY dec",
    )
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .map(|(d, v)| Breakdown { label: format!("{d}s"), value: v as i32, size: 0 })
    .collect();

    let (total,): (i64,) = sqlx::query_as("SELECT COALESCE(SUM(size),0) FROM downloads WHERE status = 'completed'").fetch_one(&state.db).await?;
    let (avg,): (Option<f64>,) = sqlx::query_as(
        "SELECT AVG((completed_at - started_at) / 60.0) FROM downloads WHERE status = 'completed' AND started_at IS NOT NULL AND completed_at > started_at",
    )
    .fetch_one(&state.db)
    .await?;
    Ok(DetailedStats { days, by_resolution, by_genre, by_indexer, by_decade, total_downloaded: total, avg_download_minutes: avg })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn day_series_is_continuous() {
        let pool = crate::database::memory().await;
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::new(pool, Default::default(), dir.path().into(), dir.path().into()).unwrap();
        let v = days(&state, 7).await.unwrap();
        assert_eq!(v.len(), 7);
        assert!(v.iter().all(|d| d.downloads == 0));
        let c = counters(&state).await.unwrap();
        assert_eq!(c.movies, 0);
    }
}
