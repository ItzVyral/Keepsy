//! qBittorrent Web API v2 client (works with qBittorrent 4.1+ and 5.x).

use std::time::Duration;

use serde::Deserialize;

use super::Config;
use crate::error::{http_status_message, AppError, AppResult};
use crate::state::{AppState, USER_AGENT};

pub struct QbitSession {
    http: reqwest::Client,
    base: url::Url,
    username: String,
    password: String,
    /// qBittorrent 5 renamed pause/resume to stop/start.
    v5: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct Torrent {
    pub hash: String,
    pub name: String,
    pub size: i64,
    pub total_size: i64,
    pub progress: f64,
    pub dlspeed: i64,
    pub upspeed: i64,
    pub eta: i64,
    pub state: String,
    pub save_path: String,
    pub content_path: String,
    pub tags: String,
    pub category: String,
    pub priority: i64,
    pub dl_limit: i64,
    pub downloaded: i64,
    pub completion_on: i64,
    pub num_seeds: i64,
    pub num_leechs: i64,
    /// Seeders in the whole swarm (tracker/DHT), not only connected ones.
    pub num_complete: i64,
}

impl Torrent {
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.split(',').any(|t| t.trim() == tag)
    }

    /// Maps qBittorrent's state machine onto Keepsy's statuses.
    pub fn keepsy_status(&self) -> &'static str {
        match self.state.as_str() {
            "error" | "missingFiles" => "error",
            "pausedDL" | "stoppedDL" => "paused",
            "queuedDL" => "queued_client",
            "stalledDL" => "stalled",
            "moving" => "moving",
            "metaDL" | "forcedMetaDL" | "checkingDL" | "allocating" | "checkingResumeData" => "downloading",
            "downloading" | "forcedDL" => "downloading",
            "uploading" | "stalledUP" | "forcedUP" | "queuedUP" | "checkingUP" | "pausedUP" | "stoppedUP" => "completed",
            _ if self.progress >= 1.0 => "completed",
            _ => "downloading",
        }
    }
}

impl QbitSession {
    pub async fn connect(state: &AppState, cfg: &Config) -> AppResult<Self> {
        let s = state.settings().await;
        let mut b = reqwest::Client::builder()
            .cookie_store(true)
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(s.network.request_timeout_secs.max(5) as u64))
            .connect_timeout(Duration::from_secs(6));
        if s.network.proxy_enabled && !s.network.proxy_url.is_empty() {
            // the download client is usually on the LAN: never proxy it
            b = b.no_proxy();
        }
        let http = b.build().map_err(|e| AppError::internal(e.to_string()))?;
        let mut session = Self {
            http,
            base: cfg.base()?,
            username: cfg.username.clone(),
            password: cfg.password.clone().unwrap_or_default(),
            v5: false,
        };
        // version() logs in on demand (403), and works directly when localhost auth is bypassed
        let v = session.version().await?;
        session.v5 = v.trim_start_matches('v').split('.').next().and_then(|m| m.parse::<u32>().ok()).unwrap_or(4) >= 5;
        Ok(session)
    }

    fn url(&self, path: &str) -> AppResult<url::Url> {
        Ok(self.base.join(path.trim_start_matches('/'))?)
    }

    async fn login(&self) -> AppResult<()> {
        let resp = self
            .http
            .post(self.url("api/v2/auth/login")?)
            .header("Referer", self.base.as_str())
            .form(&[("username", self.username.as_str()), ("password", self.password.as_str())])
            .send()
            .await?;
        match resp.status().as_u16() {
            200 => {
                let body = resp.text().await.unwrap_or_default();
                if body.trim().eq_ignore_ascii_case("Fails.") {
                    Err(AppError::integration("qBittorrent refuse l'identifiant ou le mot de passe."))
                } else {
                    Ok(())
                }
            }
            403 => Err(AppError::integration(
                "qBittorrent a temporairement bloqué Keepsy après trop d'échecs de connexion. Patientez ou redémarrez qBittorrent.",
            )),
            404 => Err(AppError::integration("Interface Web de qBittorrent introuvable à cette adresse.")),
            c => Err(AppError::integration(format!("qBittorrent : {}", http_status_message(c)))),
        }
    }

    /// GET/POST with automatic re-login when the session cookie expired.
    async fn call(&self, method: reqwest::Method, path: &str, form: Option<&[(&str, String)]>) -> AppResult<reqwest::Response> {
        for attempt in 0..2 {
            let mut rb = self.http.request(method.clone(), self.url(path)?).header("Referer", self.base.as_str());
            if let Some(f) = form {
                rb = rb.form(f);
            }
            let resp = rb.send().await?;
            match resp.status().as_u16() {
                200..=299 => return Ok(resp), // qBittorrent 5 answers 202 Accepted to torrents/add
                403 if attempt == 0 => {
                    self.login().await?;
                    continue;
                }
                404 => return Err(AppError::NotFound(format!("qBittorrent : opération inconnue ({path})."))),
                409 => {
                    return Err(AppError::integration(
                        "qBittorrent refuse l'opération. Pour les priorités, activez « File d'attente des torrents » dans ses options.",
                    ))
                }
                415 => return Err(AppError::integration("qBittorrent n'a pas pu lire ce fichier torrent.")),
                c => return Err(AppError::integration(format!("qBittorrent : {}", http_status_message(c)))),
            }
        }
        Err(AppError::integration("Session qBittorrent expirée."))
    }

    pub async fn version(&self) -> AppResult<String> {
        Ok(self.call(reqwest::Method::GET, "api/v2/app/version", None).await?.text().await?)
    }

    pub async fn torrents(&self, category: &str) -> AppResult<Vec<Torrent>> {
        let path = format!("api/v2/torrents/info?category={}", urlencode(category));
        Ok(self.call(reqwest::Method::GET, &path, None).await?.json().await?)
    }

    pub async fn ensure_category(&self, category: &str, save_path: &str) {
        let _ = self
            .call(
                reqwest::Method::POST,
                "api/v2/torrents/createCategory",
                Some(&[("category", category.to_string()), ("savePath", save_path.to_string())]),
            )
            .await;
    }

    pub async fn add(&self, url: &str, save_path: &str, category: &str, tag: &str, dl_limit_bytes: i64) -> AppResult<()> {
        let mut form = vec![
            ("urls", url.to_string()),
            ("category", category.to_string()),
            ("tags", tag.to_string()),
            ("autoTMM", "false".to_string()),
        ];
        if !save_path.is_empty() {
            form.push(("savepath", save_path.to_string()));
        }
        if dl_limit_bytes > 0 {
            form.push(("dlLimit", dl_limit_bytes.to_string()));
        }
        let body = self.call(reqwest::Method::POST, "api/v2/torrents/add", Some(&form)).await?.text().await?;
        if body.trim().eq_ignore_ascii_case("Fails.") {
            return Err(AppError::integration("qBittorrent n'a pas accepté cette source (lien invalide ou torrent déjà présent)."));
        }
        Ok(())
    }

    async fn hashes_op(&self, op: &str, hashes: &str, extra: &[(&str, String)]) -> AppResult<()> {
        let mut form = vec![("hashes", hashes.to_string())];
        form.extend(extra.iter().cloned());
        self.call(reqwest::Method::POST, &format!("api/v2/torrents/{op}"), Some(&form)).await?;
        Ok(())
    }

    pub async fn pause(&self, hash: &str) -> AppResult<()> {
        let (a, b) = if self.v5 { ("stop", "pause") } else { ("pause", "stop") };
        match self.hashes_op(a, hash, &[]).await {
            Err(AppError::NotFound(_)) => self.hashes_op(b, hash, &[]).await,
            r => r,
        }
    }

    pub async fn resume(&self, hash: &str) -> AppResult<()> {
        let (a, b) = if self.v5 { ("start", "resume") } else { ("resume", "start") };
        match self.hashes_op(a, hash, &[]).await {
            Err(AppError::NotFound(_)) => self.hashes_op(b, hash, &[]).await,
            r => r,
        }
    }

    pub async fn delete(&self, hash: &str, delete_files: bool) -> AppResult<()> {
        self.hashes_op("delete", hash, &[("deleteFiles", delete_files.to_string())]).await
    }

    /// Moves the torrent's files to another folder; qBittorrent keeps seeding from there.
    pub async fn set_location(&self, hash: &str, location: &str) -> AppResult<()> {
        self.hashes_op("setLocation", hash, &[("location", location.to_string())]).await
    }

    pub async fn recheck(&self, hash: &str) -> AppResult<()> {
        self.hashes_op("recheck", hash, &[]).await
    }

    /// "increasePrio" | "decreasePrio" | "topPrio" | "bottomPrio"
    pub async fn priority(&self, hash: &str, op: &str) -> AppResult<()> {
        if !matches!(op, "increasePrio" | "decreasePrio" | "topPrio" | "bottomPrio") {
            return Err(AppError::validation("Opération de priorité inconnue."));
        }
        self.hashes_op(op, hash, &[]).await
    }

    pub async fn set_download_limit(&self, hash: &str, bytes_per_sec: i64) -> AppResult<()> {
        self.hashes_op("setDownloadLimit", hash, &[("limit", bytes_per_sec.max(0).to_string())]).await
    }

    pub async fn set_global_limits(&self, down_bytes: i64, up_bytes: i64) -> AppResult<()> {
        self.call(reqwest::Method::POST, "api/v2/transfer/setDownloadLimit", Some(&[("limit", down_bytes.max(0).to_string())])).await?;
        self.call(reqwest::Method::POST, "api/v2/transfer/setUploadLimit", Some(&[("limit", up_bytes.max(0).to_string())])).await?;
        Ok(())
    }

    pub async fn set_preferences(&self, prefs: serde_json::Value) -> AppResult<()> {
        self.call(reqwest::Method::POST, "api/v2/app/setPreferences", Some(&[("json", prefs.to_string())])).await?;
        Ok(())
    }

    pub async fn default_save_path(&self) -> AppResult<String> {
        Ok(self.call(reqwest::Method::GET, "api/v2/app/defaultSavePath", None).await?.text().await?)
    }
}

pub fn urlencode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// Returns a live session, reconnecting when needed.
pub async fn session(state: &AppState) -> AppResult<tokio::sync::MappedMutexGuard<'_, QbitSession>> {
    let mut guard = state.qbit.lock().await;
    if guard.is_none() {
        let cfg = super::config(&state.db, "qbittorrent").await?;
        *guard = Some(QbitSession::connect(state, &cfg).await?);
    }
    Ok(tokio::sync::MutexGuard::map(guard, |g| g.as_mut().expect("session set above")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_states() {
        let mut t = Torrent { state: "stalledUP".into(), progress: 1.0, ..Default::default() };
        assert_eq!(t.keepsy_status(), "completed");
        t.state = "stoppedDL".into();
        assert_eq!(t.keepsy_status(), "paused");
        t.state = "missingFiles".into();
        assert_eq!(t.keepsy_status(), "error");
        t.state = "metaDL".into();
        assert_eq!(t.keepsy_status(), "downloading");
    }

    #[test]
    fn tags() {
        let t = Torrent { tags: "foo, keepsy-abc".into(), ..Default::default() };
        assert!(t.has_tag("keepsy-abc"));
        assert!(!t.has_tag("keepsy"));
    }

    #[test]
    fn parses_info() {
        let j = r#"[{"hash":"abc","name":"n","size":10,"total_size":10,"progress":0.5,"dlspeed":100,"eta":8640000,"state":"downloading","save_path":"D:\\dl","content_path":"D:\\dl\\n","tags":"keepsy-1","category":"keepsy","priority":1,"dl_limit":0,"downloaded":5,"completion_on":-1}]"#;
        let v: Vec<Torrent> = serde_json::from_str(j).unwrap();
        assert_eq!(v[0].progress, 0.5);
        assert!(v[0].has_tag("keepsy-1"));
    }
}
