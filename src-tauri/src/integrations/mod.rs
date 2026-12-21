//! External services. Non-secret configuration lives in SQLite, secrets in the
//! Windows Credential Manager. The frontend only ever sees `has_secret` flags.

pub mod arr;
pub mod local;
pub mod mediaserver;
pub mod opensubtitles;
pub mod prowlarr;
pub mod qbittorrent;

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::{AppHandle, State};
use ts_rs::TS;

use crate::database::now;
use crate::error::{AppError, AppResult};
use crate::settings::secrets;
use crate::state::AppState;

pub struct Definition {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub needs_url: bool,
    pub default_url: &'static str,
    pub secret_label: Option<&'static str>,
    pub needs_username: bool,
    pub needs_password: bool,
    pub help: &'static str,
}

pub const DEFINITIONS: &[Definition] = &[
    Definition {
        id: "tmdb", name: "TMDB", category: "metadata",
        description: "Métadonnées, affiches, saisons et épisodes. Indispensable à la recherche.",
        needs_url: false, default_url: "", secret_label: Some("Clé API (v3) ou jeton d'accès (v4)"),
        needs_username: false, needs_password: false,
        help: "Créez un compte gratuit sur themoviedb.org, puis Paramètres › API. Collez la « clé API » ou le « jeton d'accès en lecture ».",
    },
    Definition {
        id: "prowlarr", name: "Prowlarr", category: "indexers",
        description: "Agrège vos indexeurs et fournit les sources disponibles pour chaque titre.",
        needs_url: true, default_url: "http://localhost:9696", secret_label: Some("Clé API"),
        needs_username: false, needs_password: false,
        help: "Dans Prowlarr : Settings › General › Security › API Key.",
    },
    Definition {
        id: "qbittorrent", name: "qBittorrent", category: "clients",
        description: "Client de téléchargement. Keepsy envoie, suit et contrôle les téléchargements via son interface Web.",
        needs_url: true, default_url: "http://localhost:8080", secret_label: None,
        needs_username: true, needs_password: true,
        help: "Dans qBittorrent : Outils › Options › Interface Web, cochez « Interface Web » et définissez un identifiant et un mot de passe.",
    },
    Definition {
        id: "sonarr", name: "Sonarr", category: "automation",
        description: "Suivi automatique des séries : Keepsy peut y ajouter une série en un clic.",
        needs_url: true, default_url: "http://localhost:8989", secret_label: Some("Clé API"),
        needs_username: false, needs_password: false,
        help: "Dans Sonarr : Settings › General › Security › API Key.",
    },
    Definition {
        id: "radarr", name: "Radarr", category: "automation",
        description: "Suivi automatique des films : Keepsy peut y ajouter un film en un clic.",
        needs_url: true, default_url: "http://localhost:7878", secret_label: Some("Clé API"),
        needs_username: false, needs_password: false,
        help: "Dans Radarr : Settings › General › Security › API Key.",
    },
    Definition {
        id: "opensubtitles", name: "OpenSubtitles", category: "subtitles",
        description: "Recherche et téléchargement de sous-titres (API officielle opensubtitles.com).",
        needs_url: false, default_url: "", secret_label: Some("Clé API (consumer)"),
        needs_username: true, needs_password: true,
        help: "Créez un compte sur opensubtitles.com, puis « API consumers » pour obtenir une clé. L'identifiant et le mot de passe du compte sont nécessaires pour télécharger.",
    },
    Definition {
        id: "jellyfin", name: "Jellyfin", category: "servers",
        description: "Actualise la bibliothèque Jellyfin après chaque ajout.",
        needs_url: true, default_url: "http://localhost:8096", secret_label: Some("Clé API"),
        needs_username: false, needs_password: false,
        help: "Dans Jellyfin : Tableau de bord › Clés API › +.",
    },
    Definition {
        id: "plex", name: "Plex", category: "servers",
        description: "Actualise les bibliothèques Plex après chaque ajout.",
        needs_url: true, default_url: "http://localhost:32400", secret_label: Some("Jeton X-Plex-Token"),
        needs_username: false, needs_password: false,
        help: "Voir support.plex.tv : « Finding an authentication token / X-Plex-Token ».",
    },
];

pub fn definition(id: &str) -> AppResult<&'static Definition> {
    DEFINITIONS.iter().find(|d| d.id == id).ok_or_else(|| AppError::not_found("Intégration inconnue."))
}

pub fn secret_name(id: &str) -> String {
    format!("{id}.api_key")
}
pub fn password_name(id: &str) -> String {
    format!("{id}.password")
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct IntegrationRow {
    pub id: String,
    pub enabled: bool,
    pub url: String,
    pub username: String,
    pub extra: String,
    pub last_status: String,
    pub last_message: String,
    pub last_checked: Option<i64>,
}

/// Ready-to-use configuration for a backend client (includes secrets — never serialise).
#[derive(Clone)]
pub struct Config {
    pub id: String,
    pub enabled: bool,
    pub url: String,
    pub username: String,
    pub secret: Option<String>,
    pub password: Option<String>,
    pub extra: serde_json::Value,
}

impl Config {
    pub fn base(&self) -> AppResult<url::Url> {
        let mut u = url::Url::parse(self.url.trim())?;
        if !u.path().ends_with('/') {
            let p = format!("{}/", u.path());
            u.set_path(&p);
        }
        Ok(u)
    }
    pub fn endpoint(&self, path: &str) -> AppResult<url::Url> {
        Ok(self.base()?.join(path.trim_start_matches('/'))?)
    }
    pub fn require_secret(&self) -> AppResult<&str> {
        self.secret.as_deref().ok_or_else(|| {
            AppError::NotConfigured(format!("La clé de {} n'est pas renseignée.", definition(&self.id).map(|d| d.name).unwrap_or("l'intégration")))
        })
    }
    pub fn extra_str(&self, key: &str) -> Option<String> {
        self.extra.get(key).and_then(|v| v.as_str()).map(str::to_string).filter(|s| !s.is_empty())
    }
    pub fn extra_i64(&self, key: &str) -> Option<i64> {
        self.extra.get(key).and_then(|v| v.as_i64())
    }
}

pub async fn row(pool: &SqlitePool, id: &str) -> AppResult<Option<IntegrationRow>> {
    Ok(sqlx::query_as::<_, IntegrationRow>("SELECT * FROM integrations WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?)
}

/// Loads an integration's config. Errors if it is disabled or not set up.
pub async fn config(pool: &SqlitePool, id: &str) -> AppResult<Config> {
    let def = definition(id)?;
    let r = row(pool, id).await?;
    let r = match r {
        Some(r) if r.enabled => r,
        _ => {
            return Err(AppError::NotConfigured(format!(
                "{} n'est pas activé. Configurez-le dans Paramètres › Intégrations.",
                def.name
            )))
        }
    };
    Ok(Config {
        id: id.to_string(),
        enabled: r.enabled,
        url: if r.url.is_empty() { def.default_url.to_string() } else { r.url },
        username: r.username,
        secret: secrets::get(&secret_name(id))?,
        password: secrets::get(&password_name(id))?,
        extra: serde_json::from_str(&r.extra).unwrap_or(serde_json::json!({})),
    })
}

pub async fn is_enabled(pool: &SqlitePool, id: &str) -> bool {
    matches!(row(pool, id).await, Ok(Some(r)) if r.enabled)
}

async fn set_status(pool: &SqlitePool, id: &str, ok: bool, message: &str) {
    let _ = sqlx::query("UPDATE integrations SET last_status = ?, last_message = ?, last_checked = ? WHERE id = ?")
        .bind(if ok { "ok" } else { "error" })
        .bind(crate::logging::redact(message))
        .bind(now())
        .bind(id)
        .execute(pool)
        .await;
}

// ---------------------------------------------------------------- commands

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationView {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub help: String,
    pub needs_url: bool,
    pub default_url: String,
    pub secret_label: Option<String>,
    pub needs_username: bool,
    pub needs_password: bool,
    pub enabled: bool,
    pub url: String,
    pub username: String,
    pub has_secret: bool,
    pub has_password: bool,
    pub extra: serde_json::Value,
    /// "unknown" | "ok" | "error"
    pub status: String,
    pub message: String,
    #[ts(type = "number | null")]
    pub last_checked: Option<i64>,
}

#[tauri::command]
pub async fn integrations_list(state: State<'_, AppState>) -> AppResult<Vec<IntegrationView>> {
    let mut out = Vec::new();
    for d in DEFINITIONS {
        let r = row(&state.db, d.id).await?;
        out.push(IntegrationView {
            id: d.id.into(),
            name: d.name.into(),
            category: d.category.into(),
            description: d.description.into(),
            help: d.help.into(),
            needs_url: d.needs_url,
            default_url: d.default_url.into(),
            secret_label: d.secret_label.map(Into::into),
            needs_username: d.needs_username,
            needs_password: d.needs_password,
            enabled: r.as_ref().map(|r| r.enabled).unwrap_or(false),
            url: r.as_ref().map(|r| r.url.clone()).filter(|u| !u.is_empty()).unwrap_or_else(|| d.default_url.into()),
            username: r.as_ref().map(|r| r.username.clone()).unwrap_or_default(),
            has_secret: secrets::has(&secret_name(d.id)),
            has_password: secrets::has(&password_name(d.id)),
            extra: r.as_ref().and_then(|r| serde_json::from_str(&r.extra).ok()).unwrap_or(serde_json::json!({})),
            status: r.as_ref().map(|r| r.last_status.clone()).unwrap_or_else(|| "unknown".into()),
            message: r.as_ref().map(|r| r.last_message.clone()).unwrap_or_default(),
            last_checked: r.and_then(|r| r.last_checked),
        });
    }
    Ok(out)
}

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationInput {
    pub id: String,
    pub enabled: bool,
    pub url: String,
    pub username: String,
    pub extra: Option<serde_json::Value>,
    /// None = unchanged, "" = delete, otherwise new value.
    pub secret: Option<String>,
    pub password: Option<String>,
}

pub fn validate_service_url(raw: &str) -> AppResult<String> {
    let raw = raw.trim().trim_end_matches('/');
    let u = url::Url::parse(raw)?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(AppError::validation("L'adresse doit commencer par http:// ou https://"));
    }
    if u.host_str().is_none() {
        return Err(AppError::validation("L'adresse ne contient pas de nom d'hôte."));
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(AppError::validation("N'incluez pas d'identifiants dans l'adresse : utilisez les champs dédiés."));
    }
    if u.query().is_some() {
        return Err(AppError::validation("L'adresse ne doit pas contenir de paramètres (?…)."));
    }
    Ok(raw.to_string())
}

#[tauri::command]
pub async fn integration_save(app: AppHandle, state: State<'_, AppState>, input: IntegrationInput) -> AppResult<IntegrationView> {
    let def = definition(&input.id)?;
    let url = if def.needs_url { validate_service_url(&input.url)? } else { String::new() };
    if input.username.len() > 200 {
        return Err(AppError::validation("Identifiant trop long."));
    }
    let extra = input.extra.clone().unwrap_or(serde_json::json!({}));
    if !extra.is_object() {
        return Err(AppError::validation("Options invalides."));
    }
    if let Some(s) = &input.secret {
        secrets::set(&secret_name(def.id), s)?;
    }
    if let Some(p) = &input.password {
        secrets::set(&password_name(def.id), p)?;
    }
    sqlx::query(
        "INSERT INTO integrations (id, enabled, url, username, extra) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET enabled = excluded.enabled, url = excluded.url, username = excluded.username, extra = excluded.extra",
    )
    .bind(def.id)
    .bind(input.enabled)
    .bind(&url)
    .bind(input.username.trim())
    .bind(extra.to_string())
    .execute(&state.db)
    .await?;
    if def.id == "qbittorrent" {
        *state.qbit.lock().await = None;
        state.download_wakeup.notify_one();
        crate::downloads::apply_network_limits(&app).await;
    }
    tracing::info!(integration = def.id, enabled = input.enabled, "integration saved");
    integrations_list(state).await?
        .into_iter()
        .find(|v| v.id == def.id)
        .ok_or_else(|| AppError::internal("Intégration introuvable après enregistrement."))
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct TestResult {
    pub ok: bool,
    pub message: String,
}

/// Runs a real request against the service and stores the outcome.
#[tauri::command]
pub async fn integration_test(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<TestResult> {
    definition(&id)?;
    let http = state.http().await;
    let res: AppResult<String> = async {
        if id == "tmdb" {
            let c = crate::metadata::client(&state).await?;
            return c.ping().await;
        }
        let cfg = config(&state.db, &id).await?;
        match id.as_str() {
            "prowlarr" => prowlarr::Prowlarr::new(http, cfg).status().await,
            "sonarr" | "radarr" => arr::Arr::new(http, cfg).status().await,
            "qbittorrent" => {
                let s = qbittorrent::QbitSession::connect(&state, &cfg).await?;
                let v = s.version().await?;
                *state.qbit.lock().await = Some(s);
                Ok(format!("Connecté à qBittorrent {v}"))
            }
            "opensubtitles" => opensubtitles::OpenSubtitles::new(http, cfg).test().await,
            "jellyfin" => mediaserver::jellyfin_status(&http, &cfg).await,
            "plex" => mediaserver::plex_status(&http, &cfg).await,
            _ => Err(AppError::not_found("Intégration inconnue.")),
        }
    }
    .await;
    let (ok, message) = match res {
        Ok(m) => (true, m),
        Err(e) => (false, e.to_string()),
    };
    if id == "tmdb" {
        // TMDB has no row until saved once; make sure it exists so status persists
        let _ = sqlx::query("INSERT OR IGNORE INTO integrations (id, enabled) VALUES ('tmdb', 1)").execute(&state.db).await;
    }
    set_status(&state.db, &id, ok, &message).await;
    crate::events::emit(&app, crate::events::INTEGRATION_STATUS, ());
    if ok {
        tracing::info!(integration = %id, "connection test ok");
    } else {
        tracing::warn!(integration = %id, message = %message, "connection test failed");
    }
    Ok(TestResult { ok, message: crate::logging::redact(&message) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation() {
        assert_eq!(validate_service_url("http://localhost:9696/").unwrap(), "http://localhost:9696");
        assert!(validate_service_url("ftp://x").is_err());
        assert!(validate_service_url("http://user:pw@host").is_err());
        assert!(validate_service_url("http://host/?apikey=1").is_err());
        assert!(validate_service_url("localhost:8080").is_err());
    }

    #[test]
    fn endpoints_keep_base_path() {
        let c = Config {
            id: "prowlarr".into(), enabled: true, url: "http://nas:9696/prowlarr".into(), username: String::new(),
            secret: None, password: None, extra: serde_json::json!({}),
        };
        assert_eq!(c.endpoint("/api/v1/search").unwrap().as_str(), "http://nas:9696/prowlarr/api/v1/search");
    }

    #[test]
    fn all_definitions_are_unique() {
        let mut ids: Vec<_> = DEFINITIONS.iter().map(|d| d.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), DEFINITIONS.len());
    }
}
