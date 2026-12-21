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
    // a fresh Sonarr/Radarr has no root folder, client or indexer: set them up first
    let setup = ensure_stack(&state, id).await?;
    let mut msg = Arr::new(state.http().await, cfg).add(tmdb_id, d.tvdb_id).await?;
    if !setup.is_empty() {
        msg = format!("{msg} Configuré au passage : {}.", setup.join(", "));
    }
    crate::database::log_activity(&state.db, "arr", &format!("{} : {}", d.summary.title, msg), None).await;
    Ok(msg)
}

// ---------------------------------------------------------------- automatic stack setup

/// Sets a value on every field named `name` in a *arr/Prowlarr schema object.
fn set_field(obj: &mut serde_json::Value, name: &str, value: serde_json::Value) {
    if let Some(fields) = obj.get_mut("fields").and_then(|f| f.as_array_mut()) {
        for f in fields.iter_mut().filter(|f| f.get("name").and_then(|n| n.as_str()) == Some(name)) {
            f["value"] = value.clone();
        }
    }
}

fn first_error(text: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let arr = v.as_array().cloned().unwrap_or_else(|| vec![v]);
    arr.iter()
        .filter_map(|e| e.get("errorMessage").or_else(|| e.get("message")).and_then(|m| m.as_str()))
        .next()
        .map(str::to_string)
}

impl Arr {
    fn key(&self) -> AppResult<&str> {
        self.cfg.require_secret()
    }

    async fn get_json(&self, path: &str) -> AppResult<serde_json::Value> {
        let r = self.get(path)?.send().await?;
        Ok(self.check(r).await?.json().await?)
    }

    async fn post_json(&self, path: &str, body: &serde_json::Value) -> AppResult<serde_json::Value> {
        let r = self.http.post(self.cfg.endpoint(path)?).header("X-Api-Key", self.key()?).json(body).send().await?;
        if r.status().is_success() {
            return Ok(r.json().await.unwrap_or_default());
        }
        let code = r.status().as_u16();
        let text = r.text().await.unwrap_or_default();
        Err(AppError::integration(format!("{} : {}", self.name(), first_error(&text).unwrap_or_else(|| http_status_message(code)))))
    }

    /// Adds `dir` as root folder when none exists. Returns a description of what was done.
    async fn ensure_root_folder(&self, dir: &str) -> AppResult<Option<String>> {
        let roots = self.get_json("/api/v3/rootfolder").await?;
        if roots.as_array().is_some_and(|a| !a.is_empty()) {
            return Ok(None);
        }
        if dir.trim().is_empty() {
            return Err(AppError::NotConfigured(format!(
                "{} n'a aucun dossier racine et Keepsy ne sait pas lequel utiliser : définissez le dossier {} dans Paramètres › Stockage.",
                self.name(),
                if self.cfg.id == "radarr" { "Films" } else { "Séries" }
            )));
        }
        match self.post_json("/api/v3/rootfolder", &serde_json::json!({ "path": dir })).await {
            Ok(_) => Ok(Some(format!("dossier racine {dir}"))),
            Err(e) => {
                let m = e.to_string();
                if m.to_lowercase().contains("writable") || m.to_lowercase().contains("access") || m.to_lowercase().contains("permission") {
                    Err(AppError::integration(format!(
                        "{} ne peut pas écrire dans {dir}. Il tourne comme service Windows (compte « LocalService ») sans accès à ce dossier. Donnez-lui l'accès (clic droit sur le dossier › Propriétés › Sécurité › Modifier › Ajouter « LOCAL SERVICE » en Modification), puis réessayez.",
                        self.name()
                    )))
                } else {
                    Err(e)
                }
            }
        }
    }

    /// Adds qBittorrent as download client when none exists.
    async fn ensure_download_client(&self, qbit: &super::Config) -> AppResult<Option<String>> {
        let clients = self.get_json("/api/v3/downloadclient").await?;
        if clients.as_array().is_some_and(|a| !a.is_empty()) {
            return Ok(None);
        }
        let schema = self.get_json("/api/v3/downloadclient/schema").await?;
        let mut body = schema
            .as_array()
            .and_then(|a| a.iter().find(|d| d.get("implementation").and_then(|i| i.as_str()) == Some("QBittorrent")).cloned())
            .ok_or_else(|| AppError::integration(format!("{} ne propose pas qBittorrent comme client.", self.name())))?;
        let url = qbit.base()?;
        set_field(&mut body, "host", url.host_str().unwrap_or("localhost").into());
        set_field(&mut body, "port", url.port_or_known_default().unwrap_or(8080).into());
        set_field(&mut body, "useSsl", (url.scheme() == "https").into());
        set_field(&mut body, "username", qbit.username.clone().into());
        set_field(&mut body, "password", qbit.password.clone().unwrap_or_default().into());
        let category = if self.cfg.id == "radarr" { ("movieCategory", "radarr") } else { ("tvCategory", "sonarr") };
        set_field(&mut body, category.0, category.1.into());
        body["name"] = "qBittorrent".into();
        body["enable"] = true.into();
        body["priority"] = 1.into();
        body.as_object_mut().map(|o| o.remove("id"));
        self.post_json("/api/v3/downloadclient", &body).await?;
        Ok(Some("client qBittorrent".into()))
    }
}

/// Links Sonarr/Radarr in Prowlarr so it pushes its indexers to them, then triggers a sync.
async fn ensure_prowlarr_link(http: &reqwest::Client, prowlarr: &super::Config, arr: &super::Config) -> AppResult<Option<String>> {
    let name = if arr.id == "radarr" { "Radarr" } else { "Sonarr" };
    let key = prowlarr.require_secret()?;
    let apps: serde_json::Value = http.get(prowlarr.endpoint("/api/v1/applications")?).header("X-Api-Key", key).send().await?.error_for_status()?.json().await?;
    if apps.as_array().is_some_and(|a| a.iter().any(|x| x.get("implementation").and_then(|i| i.as_str()) == Some(name))) {
        return Ok(None);
    }
    let schema: serde_json::Value = http.get(prowlarr.endpoint("/api/v1/applications/schema")?).header("X-Api-Key", key).send().await?.error_for_status()?.json().await?;
    let mut body = schema
        .as_array()
        .and_then(|a| a.iter().find(|d| d.get("implementation").and_then(|i| i.as_str()) == Some(name)).cloned())
        .ok_or_else(|| AppError::integration(format!("Prowlarr ne propose pas {name}.")))?;
    set_field(&mut body, "prowlarrUrl", prowlarr.url.trim_end_matches('/').into());
    set_field(&mut body, "baseUrl", arr.url.trim_end_matches('/').into());
    set_field(&mut body, "apiKey", arr.require_secret()?.into());
    body["name"] = name.into();
    body["syncLevel"] = "fullSync".into();
    body.as_object_mut().map(|o| o.remove("id"));
    let r = http.post(prowlarr.endpoint("/api/v1/applications")?).header("X-Api-Key", key).json(&body).send().await?;
    if !r.status().is_success() {
        let code = r.status().as_u16();
        let text = r.text().await.unwrap_or_default();
        return Err(AppError::integration(format!("Prowlarr : {}", first_error(&text).unwrap_or_else(|| http_status_message(code)))));
    }
    // push the indexers right away instead of waiting for Prowlarr's schedule
    let _ = http
        .post(prowlarr.endpoint("/api/v1/command")?)
        .header("X-Api-Key", key)
        .json(&serde_json::json!({ "name": "ApplicationIndexerSync" }))
        .send()
        .await;
    Ok(Some(format!("lien Prowlarr › {name} (indexeurs synchronisés)")))
}

/// Makes Sonarr/Radarr usable end to end: root folder, qBittorrent, Prowlarr indexers.
/// Each step only runs when missing; returns what was configured.
pub async fn ensure_stack(state: &AppState, id: &str) -> AppResult<Vec<String>> {
    let cfg = super::config(&state.db, id).await?;
    let http = state.http().await;
    let arr = Arr::new(http.clone(), cfg.clone());
    let s = state.settings().await;
    let dir = if id == "radarr" {
        s.storage.movies_dir.clone()
    } else if !s.storage.series_dir.is_empty() {
        s.storage.series_dir.clone()
    } else {
        s.storage.anime_dir.clone()
    };
    let mut done = Vec::new();
    done.extend(arr.ensure_root_folder(&dir).await?);
    if let Ok(qbit) = super::config(&state.db, "qbittorrent").await {
        match arr.ensure_download_client(&qbit).await {
            Ok(v) => done.extend(v),
            Err(e) => tracing::warn!(error = %e, "download client setup failed"),
        }
    }
    if let Ok(prowlarr) = super::config(&state.db, "prowlarr").await {
        match ensure_prowlarr_link(&http, &prowlarr, &cfg).await {
            Ok(v) => done.extend(v),
            Err(e) => tracing::warn!(error = %e, "prowlarr link failed"),
        }
    }
    if !done.is_empty() {
        tracing::info!(service = id, steps = ?done, "*arr stack configured");
    }
    Ok(done)
}

#[cfg(test)]
mod stack_tests {
    use super::*;

    #[test]
    fn sets_named_fields() {
        let mut v = serde_json::json!({ "fields": [{ "name": "host", "value": "x" }, { "name": "port", "value": 1 }] });
        set_field(&mut v, "port", 8080.into());
        assert_eq!(v["fields"][1]["value"], 8080);
        assert_eq!(v["fields"][0]["value"], "x");
    }

    #[test]
    fn reads_arr_errors() {
        assert_eq!(first_error(r#"[{"propertyName":"Path","errorMessage":"Folder is not writable"}]"#).as_deref(), Some("Folder is not writable"));
        assert_eq!(first_error(r#"{"message":"boom"}"#).as_deref(), Some("boom"));
    }
}
