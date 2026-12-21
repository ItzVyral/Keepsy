//! Shared application state managed by Tauri.

use std::path::PathBuf;
use std::time::Duration;

use sqlx::SqlitePool;
use tokio::sync::{Mutex, Notify, RwLock};

use crate::error::{AppError, AppResult};
use crate::integrations::qbittorrent::QbitSession;
use crate::settings::Settings;

pub struct AppState {
    pub db: SqlitePool,
    pub settings: RwLock<Settings>,
    http: RwLock<reqwest::Client>,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    pub qbit: Mutex<Option<QbitSession>>,
    /// Wakes the download scheduler immediately (new item, setting change...).
    pub download_wakeup: Notify,
    /// Serialises library scans.
    pub scan_lock: Mutex<()>,
}

pub const USER_AGENT: &str = concat!("Keepsy/", env!("CARGO_PKG_VERSION"));

pub fn build_http(settings: &Settings) -> AppResult<reqwest::Client> {
    let n = &settings.network;
    let mut b = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(n.request_timeout_secs.max(3) as u64))
        .connect_timeout(Duration::from_secs(8))
        .gzip(true);
    if n.proxy_enabled && !n.proxy_url.trim().is_empty() {
        let proxy = reqwest::Proxy::all(n.proxy_url.trim())
            .map_err(|_| AppError::validation("Adresse de proxy invalide."))?;
        b = b.proxy(proxy);
    }
    b.build().map_err(|e| AppError::internal(format!("Client HTTP : {e}")))
}

impl AppState {
    pub fn new(db: SqlitePool, settings: Settings, data_dir: PathBuf, log_dir: PathBuf) -> AppResult<Self> {
        let http = build_http(&settings)?;
        Ok(Self {
            db,
            settings: RwLock::new(settings),
            http: RwLock::new(http),
            data_dir,
            log_dir,
            qbit: Mutex::new(None),
            download_wakeup: Notify::new(),
            scan_lock: Mutex::new(()),
        })
    }

    pub async fn settings(&self) -> Settings {
        self.settings.read().await.clone()
    }

    pub async fn http(&self) -> reqwest::Client {
        self.http.read().await.clone()
    }

    pub async fn rebuild_http(&self) -> AppResult<()> {
        let s = self.settings().await;
        let client = build_http(&s)?;
        *self.http.write().await = client;
        // the qBittorrent session holds its own client: drop it so it is rebuilt
        *self.qbit.lock().await = None;
        Ok(())
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.data_dir.join("cache")
    }
}
