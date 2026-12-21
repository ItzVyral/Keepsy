//! Sonarr / Radarr API v3 (same conventions for both).

use serde::{Deserialize, Serialize};
use tauri::State;
use ts_rs::TS;

use super::Config;
use crate::error::{http_status_message, AppError, AppResult};
use crate::state::AppState;

pub struct Arr {
    http: reqwest::Client,
    cfg: Config,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, Default)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct QualityProfile {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, Default)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct RootFolder {
    #[ts(type = "number")]
    pub id: i64,
    pub path: String,
    #[ts(type = "number | null")]
    pub free_space: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ArrOptions {
    pub quality_profiles: Vec<QualityProfile>,
    pub root_folders: Vec<RootFolder>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, Default)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct CalendarEntry {
    pub series_title: String,
    pub title: String,
    pub season_number: i32,
    pub episode_number: i32,
    pub air_date_utc: Option<String>,
    pub has_file: bool,
    pub monitored: bool,
    #[ts(type = "number | null")]
    pub tmdb_id: Option<i64>,
}

impl Arr {
    pub fn new(http: reqwest::Client, cfg: Config) -> Self {
        Self { http, cfg }
    }

    fn name(&self) -> &'static str {
        if self.cfg.id == "sonarr" { "Sonarr" } else { "Radarr" }
    }

    fn get(&self, path: &str) -> AppResult<reqwest::RequestBuilder> {
        Ok(self.http.get(self.cfg.endpoint(path)?).header("X-Api-Key", self.cfg.require_secret()?))
    }

    async fn check(&self, resp: reqwest::Response) -> AppResult<reqwest::Response> {
        if resp.status().is_success() {
            return Ok(resp);
        }
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        // *arr returns [{ "errorMessage": "..." }] on validation errors
        let detail = serde_json::from_str::<Vec<serde_json::Value>>(&body)
            .ok()
            .and_then(|v| v.first().and_then(|e| e.get("errorMessage")).and_then(|m| m.as_str()).map(str::to_string));
        Err(AppError::integration(format!("{} : {}", self.name(), detail.unwrap_or_else(|| http_status_message(code)))))
    }

    pub async fn status(&self) -> AppResult<String> {
        let r = self.get("/api/v3/system/status")?.send().await?;
        let v: serde_json::Value = self.check(r).await?.json().await?;
        Ok(format!("Connecté à {} {}", self.name(), v.get("version").and_then(|v| v.as_str()).unwrap_or("")))
    }

    pub async fn options(&self) -> AppResult<ArrOptions> {
        let r = self.get("/api/v3/qualityprofile")?.send().await?;
        let quality_profiles = self.check(r).await?.json().await?;
        let r = self.get("/api/v3/rootfolder")?.send().await?;
        let root_folders = self.check(r).await?.json().await?;
        Ok(ArrOptions { quality_profiles, root_folders })
    }

    async fn lookup(&self, term: &str, path: &str) -> AppResult<serde_json::Value> {
        let r = self.get(path)?.query(&[("term", term)]).send().await?;
        let v: serde_json::Value = self.check(r).await?.json().await?;
        let first = match v {
            serde_json::Value::Array(mut a) if !a.is_empty() => a.remove(0),
            serde_json::Value::Object(_) => v,
            _ => return Err(AppError::not_found(format!("{} ne trouve pas ce titre.", self.name()))),
        };
        Ok(first)
    }

    /// Adds a movie (Radarr, by TMDB id) or a series (Sonarr, by TVDB id) and starts a search.
    pub async fn add(&self, tmdb_id: i64, tvdb_id: Option<i64>) -> AppResult<String> {
        let profile = self.cfg.extra_i64("qualityProfileId");
        let root = self.cfg.extra_str("rootFolderPath");
        let (profile, root) = match (profile, root.clone()) {
            (Some(p), Some(r)) => (p, r),
            _ => {
                let o = self.options().await?;
                (
                    profile.or(o.quality_profiles.first().map(|q| q.id)).ok_or_else(|| AppError::integration(format!("Aucun profil de qualité dans {}.", self.name())))?,
                    root.or(o.root_folders.first().map(|r| r.path.clone())).ok_or_else(|| AppError::integration(format!("Aucun dossier racine dans {}.", self.name())))?,
                )
            }
        };
        let (mut item, path) = if self.cfg.id == "radarr" {
            (self.lookup(&format!("tmdb:{tmdb_id}"), "/api/v3/movie/lookup").await?, "/api/v3/movie")
        } else {
            let tvdb = tvdb_id.ok_or_else(|| AppError::integration("Cette série n'a pas d'identifiant TVDB : Sonarr ne peut pas l'ajouter."))?;
            (self.lookup(&format!("tvdb:{tvdb}"), "/api/v3/series/lookup").await?, "/api/v3/series")
        };
        if item.get("id").and_then(|v| v.as_i64()).unwrap_or(0) > 0 {
            return Ok(format!("Déjà présent dans {}.", self.name()));
        }
        let obj = item.as_object_mut().ok_or_else(|| AppError::internal("Réponse inattendue."))?;
        obj.insert("qualityProfileId".into(), profile.into());
        obj.insert("rootFolderPath".into(), root.into());
        obj.insert("monitored".into(), true.into());
        if self.cfg.id == "radarr" {
            obj.insert("addOptions".into(), serde_json::json!({ "searchForMovie": true }));
        } else {
            obj.insert("languageProfileId".into(), 1.into());
            obj.insert("seasonFolder".into(), true.into());
            obj.insert("addOptions".into(), serde_json::json!({ "searchForMissingEpisodes": true, "monitor": "all" }));
        }
        let r = self
            .http
            .post(self.cfg.endpoint(path)?)
            .header("X-Api-Key", self.cfg.require_secret()?)
            .json(&item)
            .send()
            .await?;
        self.check(r).await?;
        Ok(format!("Ajouté à {} — la recherche a démarré.", self.name()))
    }

    pub async fn calendar(&self, start: &str, end: &str) -> AppResult<Vec<CalendarEntry>> {
        let r = self
            .get("/api/v3/calendar")?
            .query(&[("start", start), ("end", end), ("includeSeries", "true")])
            .send()
            .await?;
        let raw: Vec<serde_json::Value> = self.check(r).await?.json().await?;
        Ok(raw
            .into_iter()
            .map(|v| CalendarEntry {
                series_title: v.pointer("/series/title").and_then(|x| x.as_str()).unwrap_or_default().to_string(),
                title: v.get("title").and_then(|x| x.as_str()).unwrap_or_default().to_string(),
                season_number: v.get("seasonNumber").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
                episode_number: v.get("episodeNumber").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
                air_date_utc: v.get("airDateUtc").and_then(|x| x.as_str()).map(str::to_string),
                has_file: v.get("hasFile").and_then(|x| x.as_bool()).unwrap_or(false),
                monitored: v.get("monitored").and_then(|x| x.as_bool()).unwrap_or(false),
                tmdb_id: v.pointer("/series/tmdbId").and_then(|x| x.as_i64()),
            })
            .collect())
    }
}

#[tauri::command]
pub async fn arr_options(state: State<'_, AppState>, id: String) -> AppResult<ArrOptions> {
    if id != "sonarr" && id != "radarr" {
        return Err(AppError::validation("Service inconnu."));
    }
    let cfg = super::config(&state.db, &id).await?;
    Arr::new(state.http().await, cfg).options().await
}

/// Sends a title to Radarr (movie) or Sonarr (series).
#[tauri::command]
pub async fn arr_add(state: State<'_, AppState>, media_type: String, tmdb_id: i64) -> AppResult<String> {
    crate::metadata::validate_type(&media_type)?;
    let id = if media_type == "movie" { "radarr" } else { "sonarr" };
    let cfg = super::config(&state.db, id).await?;
    let t = crate::metadata::client(&state).await?;
    let d = crate::metadata::details_cached(&state, &t, &media_type, tmdb_id).await?;
    let msg = Arr::new(state.http().await, cfg).add(tmdb_id, d.tvdb_id).await?;
    crate::database::log_activity(&state.db, "arr", &format!("{} : {}", d.summary.title, msg), None).await;
    Ok(msg)
}
