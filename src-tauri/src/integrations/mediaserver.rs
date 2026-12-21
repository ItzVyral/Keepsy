//! Jellyfin & Plex: connection check and library refresh.

use super::Config;
use crate::error::{http_status_message, AppError, AppResult};

fn jellyfin_auth(cfg: &Config) -> AppResult<String> {
    Ok(format!(
        "MediaBrowser Client=\"Keepsy\", Device=\"Windows\", DeviceId=\"keepsy-desktop\", Version=\"{}\", Token=\"{}\"",
        env!("CARGO_PKG_VERSION"),
        cfg.require_secret()?
    ))
}

pub async fn jellyfin_status(http: &reqwest::Client, cfg: &Config) -> AppResult<String> {
    let r = http.get(cfg.endpoint("/System/Info")?).header("Authorization", jellyfin_auth(cfg)?).send().await?;
    if !r.status().is_success() {
        return Err(AppError::integration(format!("Jellyfin : {}", http_status_message(r.status().as_u16()))));
    }
    let v: serde_json::Value = r.json().await?;
    Ok(format!(
        "Connecté à {} (Jellyfin {})",
        v.get("ServerName").and_then(|x| x.as_str()).unwrap_or("Jellyfin"),
        v.get("Version").and_then(|x| x.as_str()).unwrap_or("?")
    ))
}

pub async fn jellyfin_refresh(http: &reqwest::Client, cfg: &Config) -> AppResult<()> {
    let r = http.post(cfg.endpoint("/Library/Refresh")?).header("Authorization", jellyfin_auth(cfg)?).send().await?;
    if !r.status().is_success() {
        return Err(AppError::integration(format!("Jellyfin : {}", http_status_message(r.status().as_u16()))));
    }
    Ok(())
}

pub async fn plex_status(http: &reqwest::Client, cfg: &Config) -> AppResult<String> {
    let r = http
        .get(cfg.endpoint("/identity")?)
        .header("X-Plex-Token", cfg.require_secret()?)
        .header("Accept", "application/json")
        .send()
        .await?;
    if !r.status().is_success() {
        return Err(AppError::integration(format!("Plex : {}", http_status_message(r.status().as_u16()))));
    }
    let v: serde_json::Value = r.json().await?;
    let version = v.pointer("/MediaContainer/version").and_then(|x| x.as_str()).unwrap_or("?");
    // /identity does not require auth: also check the token with /library/sections
    let r = http
        .get(cfg.endpoint("/library/sections")?)
        .header("X-Plex-Token", cfg.require_secret()?)
        .header("Accept", "application/json")
        .send()
        .await?;
    if !r.status().is_success() {
        return Err(AppError::integration("Plex répond mais refuse le jeton X-Plex-Token."));
    }
    Ok(format!("Connecté à Plex {version}"))
}

pub async fn plex_refresh(http: &reqwest::Client, cfg: &Config) -> AppResult<()> {
    let token = cfg.require_secret()?;
    let r = http
        .get(cfg.endpoint("/library/sections")?)
        .header("X-Plex-Token", token)
        .header("Accept", "application/json")
        .send()
        .await?;
    if !r.status().is_success() {
        return Err(AppError::integration(format!("Plex : {}", http_status_message(r.status().as_u16()))));
    }
    let v: serde_json::Value = r.json().await?;
    let keys: Vec<String> = v
        .pointer("/MediaContainer/Directory")
        .and_then(|d| d.as_array())
        .map(|a| a.iter().filter_map(|d| d.get("key").and_then(|k| k.as_str()).map(str::to_string)).collect())
        .unwrap_or_default();
    for k in keys {
        if !k.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let _ = http
            .get(cfg.endpoint(&format!("/library/sections/{k}/refresh"))?)
            .header("X-Plex-Token", token)
            .send()
            .await;
    }
    Ok(())
}
