//! Persistent application preferences (stored as JSON in the `settings` table).

pub mod secrets;

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::{AppHandle, State};
use ts_rs::TS;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct AccentSettings {
    /// "auto" (from background poster), "manual", "gradient" or "off".
    pub mode: String,
    pub color: String,
    pub gradient_from: String,
    pub gradient_to: String,
}

impl Default for AccentSettings {
    fn default() -> Self {
        Self {
            mode: "auto".into(),
            color: "#e0785f".into(),
            gradient_from: "#f0a37f".into(),
            gradient_to: "#c2364b".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct GeneralSettings {
    pub language: String,
    /// "dark" | "midnight" | "light"
    pub theme: String,
    pub accent: AccentSettings,
    pub dynamic_background: bool,
    pub background_interval_secs: u32,
    pub background_blur: u32,
    /// "system" | "on" | "reduced" | "off"
    pub animations: String,
    pub autostart: bool,
    pub sidebar_collapsed: bool,
    pub onboarding_done: bool,
    pub library_view: String,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            language: "fr".into(),
            theme: "dark".into(),
            accent: AccentSettings::default(),
            dynamic_background: true,
            background_interval_secs: 45,
            background_blur: 60,
            animations: "system".into(),
            autostart: false,
            sidebar_collapsed: false,
            onboarding_done: false,
            library_view: "grid".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Default)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct StorageSettings {
    pub download_dir: String,
    pub movies_dir: String,
    pub series_dir: String,
    pub anime_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct NetworkSettings {
    /// KiB/s, 0 = unlimited. Applied to the download client.
    pub global_download_limit: u32,
    pub global_upload_limit: u32,
    /// Default per-download limit in KiB/s, 0 = unlimited.
    pub per_download_limit: u32,
    pub max_concurrent_downloads: u32,
    pub max_connections: u32,
    pub proxy_enabled: bool,
    /// http://host:port or socks5://host:port
    pub proxy_url: String,
    pub request_timeout_secs: u32,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        Self {
            global_download_limit: 0,
            global_upload_limit: 0,
            per_download_limit: 0,
            max_concurrent_downloads: 3,
            // qBittorrent's own default: Keepsy must never lower it
            max_connections: 500,
            proxy_enabled: false,
            proxy_url: String::new(),
            request_timeout_secs: 20,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct DownloadSettings {
    pub client: String,
    pub category: String,
    pub notify_on_complete: bool,
    pub auto_retry: bool,
    pub max_retries: u32,
    pub preferred_languages: Vec<String>,
    pub preferred_resolutions: Vec<String>,
    /// Save straight into the library folder (Films / Séries / Animés) instead of the download folder.
    pub direct_to_library: bool,
}

impl Default for DownloadSettings {
    fn default() -> Self {
        Self {
            client: "qbittorrent".into(),
            category: "keepsy".into(),
            notify_on_complete: true,
            auto_retry: true,
            max_retries: 3,
            preferred_languages: vec!["VF".into(), "MULTI".into(), "VOSTFR".into()],
            preferred_resolutions: vec!["1080p".into(), "2160p".into()],
            direct_to_library: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct MetadataSettings {
    /// TMDB language, e.g. fr-FR
    pub language: String,
    pub region: String,
    pub include_adult: bool,
}

impl Default for MetadataSettings {
    fn default() -> Self {
        Self { language: "fr-FR".into(), region: "FR".into(), include_adult: false }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct SubtitleSettings {
    /// ISO 639-1 codes in order of preference.
    pub languages: Vec<String>,
    pub hearing_impaired: bool,
    pub prefer_ass: bool,
}

impl Default for SubtitleSettings {
    fn default() -> Self {
        Self { languages: vec!["fr".into(), "en".into()], hearing_impaired: false, prefer_ass: false }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationSettings {
    /// Move finished downloads into the matching library folder.
    pub move_completed: bool,
    /// Rename files using the templates below.
    pub rename: bool,
    pub movie_template: String,
    pub series_template: String,
    /// Download subtitles for finished downloads in preferred languages.
    pub fetch_subtitles: bool,
    pub refresh_jellyfin: bool,
    pub refresh_plex: bool,
    /// Periodic library rescan, 0 = disabled.
    pub scan_interval_minutes: u32,
    /// Remove torrent from client (keeping files) after post-processing.
    pub remove_from_client: bool,
}

impl Default for AutomationSettings {
    fn default() -> Self {
        Self {
            move_completed: false,
            rename: true,
            movie_template: "{title} ({year})/{title} ({year}){ext}".into(),
            series_template: "{title}/Saison {season:02}/{title} - S{season:02}E{episode:02}{ext}".into(),
            fetch_subtitles: false,
            refresh_jellyfin: false,
            refresh_plex: false,
            scan_interval_minutes: 0,
            remove_from_client: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Default)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub general: GeneralSettings,
    pub storage: StorageSettings,
    pub network: NetworkSettings,
    pub downloads: DownloadSettings,
    pub metadata: MetadataSettings,
    pub subtitles: SubtitleSettings,
    pub automations: AutomationSettings,
}

impl Settings {
    pub fn validate(&self) -> AppResult<()> {
        let n = &self.network;
        if n.max_concurrent_downloads == 0 || n.max_concurrent_downloads > 50 {
            return Err(AppError::validation("Le nombre de téléchargements simultanés doit être compris entre 1 et 50."));
        }
        if n.request_timeout_secs < 3 || n.request_timeout_secs > 300 {
            return Err(AppError::validation("Le délai réseau doit être compris entre 3 et 300 secondes."));
        }
        if n.proxy_enabled {
            let u = url::Url::parse(&n.proxy_url)
                .map_err(|_| AppError::validation("Adresse de proxy invalide (ex : socks5://127.0.0.1:1080)."))?;
            if !matches!(u.scheme(), "http" | "https" | "socks5" | "socks5h") {
                return Err(AppError::validation("Le proxy doit utiliser http, https ou socks5."));
            }
        }
        for c in [&self.general.accent.color, &self.general.accent.gradient_from, &self.general.accent.gradient_to] {
            if !is_hex_color(c) {
                return Err(AppError::validation(format!("Couleur invalide : {c}")));
            }
        }
        if !matches!(self.general.accent.mode.as_str(), "auto" | "manual" | "gradient" | "off") {
            return Err(AppError::validation("Mode de couleur d'accent inconnu."));
        }
        let a = &self.automations;
        for (name, t) in [("films", &a.movie_template), ("séries", &a.series_template)] {
            if t.contains("..") || t.starts_with('/') || t.starts_with('\\') || t.chars().nth(1) == Some(':') {
                return Err(AppError::validation(format!("Le modèle de nommage des {name} ne doit pas contenir « .. », « : » ni commencer par un séparateur.")));
            }
            if !t.contains("{ext}") {
                return Err(AppError::validation(format!("Le modèle de nommage des {name} doit se terminer par {{ext}}.")));
            }
        }
        if self.general.background_interval_secs < 10 {
            return Err(AppError::validation("L'intervalle du fond dynamique doit être d'au moins 10 secondes."));
        }
        Ok(())
    }
}

pub fn is_hex_color(s: &str) -> bool {
    let s = s.trim_start_matches('#');
    (s.len() == 6 || s.len() == 3) && s.chars().all(|c| c.is_ascii_hexdigit())
}

const KEY: &str = "app";

pub async fn load(pool: &SqlitePool) -> AppResult<Settings> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM settings WHERE key = ?")
        .bind(KEY)
        .fetch_optional(pool)
        .await?;
    let mut s = match row {
        Some((json,)) => serde_json::from_str(&json).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "settings unreadable, falling back to defaults");
            Settings::default()
        }),
        None => Settings::default(),
    };
    // 0.1.0 shipped 200 as default, which lowered qBittorrent's own limit (500).
    if s.network.max_connections == 200 {
        s.network.max_connections = 500;
    }
    Ok(s)
}

pub async fn save(pool: &SqlitePool, s: &Settings) -> AppResult<()> {
    let json = serde_json::to_string(s)?;
    sqlx::query("INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(KEY)
        .bind(json)
        .execute(pool)
        .await?;
    Ok(())
}

#[tauri::command]
pub async fn settings_get(state: State<'_, AppState>) -> AppResult<Settings> {
    Ok(state.settings().await)
}

#[tauri::command]
pub async fn settings_update(app: AppHandle, state: State<'_, AppState>, settings: Settings) -> AppResult<Settings> {
    settings.validate()?;
    let previous = state.settings().await;
    save(&state.db, &settings).await?;
    *state.settings.write().await = settings.clone();

    if previous.network != settings.network {
        state.rebuild_http().await?;
        crate::downloads::apply_network_limits(&app).await;
    }
    if previous.general.autostart != settings.general.autostart {
        use tauri_plugin_autostart::ManagerExt;
        let mgr = app.autolaunch();
        let r = if settings.general.autostart { mgr.enable() } else { mgr.disable() };
        if let Err(e) = r {
            tracing::warn!(error = %e, "autostart toggle failed");
        }
    }
    tracing::info!("settings updated");
    Ok(settings)
}

#[tauri::command]
pub async fn settings_reset(state: State<'_, AppState>) -> AppResult<Settings> {
    let mut s = Settings::default();
    // keep onboarding status and storage paths – reset is about preferences
    let current = state.settings().await;
    s.general.onboarding_done = current.general.onboarding_done;
    s.storage = current.storage;
    save(&state.db, &s).await?;
    *state.settings.write().await = s.clone();
    state.rebuild_http().await?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn roundtrip_and_defaults() {
        let pool = crate::database::memory().await;
        let s = load(&pool).await.unwrap();
        assert_eq!(s, Settings::default());
        let mut s2 = s.clone();
        s2.general.theme = "midnight".into();
        save(&pool, &s2).await.unwrap();
        assert_eq!(load(&pool).await.unwrap().general.theme, "midnight");
    }

    #[test]
    fn validation_rejects_bad_values() {
        let mut s = Settings::default();
        assert!(s.validate().is_ok());
        s.network.max_concurrent_downloads = 0;
        assert!(s.validate().is_err());
        let mut s = Settings::default();
        s.general.accent.color = "red".into();
        assert!(s.validate().is_err());
        let mut s = Settings::default();
        s.automations.movie_template = "../{title}{ext}".into();
        assert!(s.validate().is_err());
        let mut s = Settings::default();
        s.network.proxy_enabled = true;
        s.network.proxy_url = "ftp://x".into();
        assert!(s.validate().is_err());
    }

    #[test]
    fn partial_json_uses_defaults() {
        let s: Settings = serde_json::from_str(r#"{"general":{"theme":"light"}}"#).unwrap();
        assert_eq!(s.general.theme, "light");
        assert_eq!(s.network.max_concurrent_downloads, 3);
    }
}
