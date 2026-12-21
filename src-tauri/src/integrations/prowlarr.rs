//! Prowlarr API v1 — indexer aggregation and release search.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::Config;
use crate::error::{http_status_message, AppError, AppResult};

pub struct Prowlarr {
    http: reqwest::Client,
    cfg: Config,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RawRelease {
    pub guid: String,
    pub title: String,
    pub size: i64,
    pub indexer: String,
    pub indexer_id: i64,
    pub publish_date: Option<String>,
    pub download_url: Option<String>,
    pub magnet_url: Option<String>,
    pub info_hash: Option<String>,
    pub seeders: Option<i64>,
    pub leechers: Option<i64>,
    pub protocol: String,
    pub categories: Vec<RawCategory>,
    pub info_url: Option<String>,
    pub imdb_id: Option<i64>,
    pub tmdb_id: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct RawCategory {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, Default)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct Indexer {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    pub enable: bool,
    pub protocol: String,
    pub privacy: String,
    pub priority: i32,
    pub language: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, Default)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct IndexerStatus {
    #[ts(type = "number")]
    pub indexer_id: i64,
    pub disabled_till: Option<String>,
    pub most_recent_failure: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SystemStatus {
    version: String,
}

/// Newznab categories: 2000 Movies, 5000 TV, 5070 TV/Anime.
pub fn categories_for(media_type: &str, is_anime: bool) -> Vec<u32> {
    match (media_type, is_anime) {
        ("movie", true) => vec![2000, 5070],
        ("movie", false) => vec![2000],
        (_, true) => vec![5070, 5000],
        _ => vec![5000],
    }
}

impl Prowlarr {
    pub fn new(http: reqwest::Client, cfg: Config) -> Self {
        Self { http, cfg }
    }

    fn req(&self, path: &str) -> AppResult<reqwest::RequestBuilder> {
        let key = self.cfg.require_secret()?;
        Ok(self.http.get(self.cfg.endpoint(path)?).header("X-Api-Key", key))
    }

    async fn check(resp: reqwest::Response) -> AppResult<reqwest::Response> {
        if resp.status().is_success() {
            Ok(resp)
        } else {
            Err(AppError::integration(format!("Prowlarr : {}", http_status_message(resp.status().as_u16()))))
        }
    }

    pub async fn status(&self) -> AppResult<String> {
        let r = Self::check(self.req("/api/v1/system/status")?.send().await?).await?;
        let s: SystemStatus = r.json().await?;
        Ok(format!("Connecté à Prowlarr {}", s.version))
    }

    pub async fn indexers(&self) -> AppResult<Vec<Indexer>> {
        let r = Self::check(self.req("/api/v1/indexer")?.send().await?).await?;
        Ok(r.json().await?)
    }

    pub async fn indexer_status(&self) -> AppResult<Vec<IndexerStatus>> {
        let r = Self::check(self.req("/api/v1/indexerstatus")?.send().await?).await?;
        Ok(r.json().await?)
    }

    pub async fn test_all(&self) -> AppResult<serde_json::Value> {
        let key = self.cfg.require_secret()?;
        let r = self
            .http
            .post(self.cfg.endpoint("/api/v1/indexer/testall")?)
            .header("X-Api-Key", key)
            .send()
            .await?;
        let r = Self::check(r).await?;
        Ok(r.json().await.unwrap_or(serde_json::json!([])))
    }

    pub async fn search(&self, query: &str, categories: &[u32]) -> AppResult<Vec<RawRelease>> {
        let mut q: Vec<(&str, String)> = vec![("query", query.to_string()), ("type", "search".into()), ("limit", "100".into())];
        for c in categories {
            q.push(("categories", c.to_string()));
        }
        let resp = self
            .req("/api/v1/search")?
            .query(&q)
            .timeout(std::time::Duration::from_secs(90))
            .send()
            .await?;
        let r = Self::check(resp).await?;
        Ok(r.json().await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_release() {
        let j = r#"[{"guid":"g1","title":"Dune.2021.MULTi.1080p","size":123,"indexer":"X","indexerId":3,
            "downloadUrl":"http://p/1/download?apikey=s","seeders":10,"leechers":2,"protocol":"torrent",
            "categories":[{"id":2000,"name":"Movies"}]}]"#;
        let v: Vec<RawRelease> = serde_json::from_str(j).unwrap();
        assert_eq!(v[0].seeders, Some(10));
        assert_eq!(v[0].categories[0].id, 2000);
    }

    #[test]
    fn categories() {
        assert_eq!(categories_for("tv", true), vec![5070, 5000]);
        assert_eq!(categories_for("movie", false), vec![2000]);
    }
}
