//! OpenSubtitles.com REST API v1.
//! Requires an API consumer key; downloading additionally requires a user login.

use std::path::Path;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use ts_rs::TS;

use super::Config;
use crate::error::{http_status_message, AppError, AppResult};

const API: &str = "https://api.opensubtitles.com/api/v1";

pub struct OpenSubtitles {
    http: reqwest::Client,
    cfg: Config,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleResult {
    #[ts(type = "number")]
    pub file_id: i64,
    pub file_name: String,
    pub language: String,
    pub release: String,
    pub download_count: i64,
    pub hearing_impaired: bool,
    pub machine_translated: bool,
    pub ai_translated: bool,
    pub from_trusted: bool,
    pub hash_match: bool,
    pub fps: Option<f64>,
    pub upload_date: Option<String>,
    pub rating: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct SubtitleQuery {
    #[ts(type = "number | null")]
    pub tmdb_id: Option<i64>,
    /// "movie" | "tv"
    pub media_type: String,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub query: Option<String>,
    pub languages: Vec<String>,
    pub movie_hash: Option<String>,
}

impl OpenSubtitles {
    pub fn new(http: reqwest::Client, cfg: Config) -> Self {
        Self { http, cfg }
    }

    fn req(&self, method: reqwest::Method, path: &str) -> AppResult<reqwest::RequestBuilder> {
        Ok(self
            .http
            .request(method, format!("{API}{path}"))
            .header("Api-Key", self.cfg.require_secret()?)
            .header("User-Agent", format!("Keepsy v{}", env!("CARGO_PKG_VERSION")))
            .header("Accept", "application/json"))
    }

    async fn check(resp: reqwest::Response) -> AppResult<reqwest::Response> {
        let code = resp.status().as_u16();
        if resp.status().is_success() {
            return Ok(resp);
        }
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        let msg = body.get("message").and_then(|m| m.as_str()).map(str::to_string);
        Err(AppError::integration(match (code, msg) {
            (401, _) => "OpenSubtitles refuse la clé API ou les identifiants.".into(),
            (406, Some(m)) | (403, Some(m)) => format!("OpenSubtitles : {m}"),
            (429, _) => "OpenSubtitles limite le nombre de requêtes : réessayez dans quelques secondes.".into(),
            (_, Some(m)) => format!("OpenSubtitles : {m}"),
            (c, None) => format!("OpenSubtitles : {}", http_status_message(c)),
        }))
    }

    async fn login(&self) -> AppResult<String> {
        if self.cfg.username.is_empty() || self.cfg.password.is_none() {
            return Err(AppError::NotConfigured(
                "Pour télécharger des sous-titres, renseignez l'identifiant et le mot de passe OpenSubtitles.".into(),
            ));
        }
        let r = self
            .req(reqwest::Method::POST, "/login")?
            .json(&serde_json::json!({ "username": self.cfg.username, "password": self.cfg.password }))
            .send()
            .await?;
        let v: serde_json::Value = Self::check(r).await?.json().await?;
        v.get("token")
            .and_then(|t| t.as_str())
            .map(str::to_string)
            .ok_or_else(|| AppError::integration("OpenSubtitles n'a pas renvoyé de jeton de session."))
    }

    pub async fn test(&self) -> AppResult<String> {
        let r = self.req(reqwest::Method::GET, "/infos/languages")?.send().await?;
        Self::check(r).await?;
        if self.cfg.username.is_empty() {
            return Ok("Clé API valide (recherche uniquement — ajoutez un compte pour télécharger)".into());
        }
        let token = self.login().await?;
        let r = self.req(reqwest::Method::GET, "/infos/user")?.bearer_auth(&token).send().await?;
        let v: serde_json::Value = Self::check(r).await?.json().await?;
        let remaining = v.pointer("/data/remaining_downloads").and_then(|x| x.as_i64());
        Ok(match remaining {
            Some(n) => format!("Connecté — {n} téléchargements restants aujourd'hui"),
            None => "Connecté".into(),
        })
    }

    pub async fn search(&self, q: &SubtitleQuery) -> AppResult<Vec<SubtitleResult>> {
        let mut params: Vec<(&str, String)> = Vec::new();
        if !q.languages.is_empty() {
            let mut langs: Vec<String> = q.languages.iter().map(|l| l.to_lowercase()).collect();
            langs.sort();
            params.push(("languages", langs.join(",")));
        }
        if let Some(h) = &q.movie_hash {
            params.push(("moviehash", h.clone()));
        }
        match (q.media_type.as_str(), q.tmdb_id) {
            ("tv", Some(id)) => {
                params.push(("parent_tmdb_id", id.to_string()));
                if let Some(s) = q.season {
                    params.push(("season_number", s.to_string()));
                }
                if let Some(e) = q.episode {
                    params.push(("episode_number", e.to_string()));
                }
            }
            (_, Some(id)) => params.push(("tmdb_id", id.to_string())),
            _ => {}
        }
        if let Some(qs) = q.query.as_ref().filter(|s| !s.trim().is_empty()) {
            params.push(("query", qs.trim().to_lowercase()));
        }
        if params.iter().all(|(k, _)| *k == "languages") {
            return Err(AppError::validation("Précisez un titre ou un fichier pour rechercher des sous-titres."));
        }
        // OpenSubtitles requires parameters sorted alphabetically to avoid redirects
        params.sort_by(|a, b| a.0.cmp(b.0));
        let r = self.req(reqwest::Method::GET, "/subtitles")?.query(&params).send().await?;
        let v: serde_json::Value = Self::check(r).await?.json().await?;
        let mut out = Vec::new();
        for item in v.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default() {
            let a = match item.get("attributes") {
                Some(a) => a,
                None => continue,
            };
            let hash_match = a.get("moviehash_match").and_then(|x| x.as_bool()).unwrap_or(false);
            for f in a.get("files").and_then(|f| f.as_array()).cloned().unwrap_or_default() {
                out.push(SubtitleResult {
                    file_id: f.get("file_id").and_then(|x| x.as_i64()).unwrap_or(0),
                    file_name: f.get("file_name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    language: a.get("language").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    release: a.get("release").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    download_count: a.get("download_count").and_then(|x| x.as_i64()).unwrap_or(0),
                    hearing_impaired: a.get("hearing_impaired").and_then(|x| x.as_bool()).unwrap_or(false),
                    machine_translated: a.get("machine_translated").and_then(|x| x.as_bool()).unwrap_or(false),
                    ai_translated: a.get("ai_translated").and_then(|x| x.as_bool()).unwrap_or(false),
                    from_trusted: a.get("from_trusted").and_then(|x| x.as_bool()).unwrap_or(false),
                    hash_match,
                    fps: a.get("fps").and_then(|x| x.as_f64()),
                    upload_date: a.get("upload_date").and_then(|x| x.as_str()).map(str::to_string),
                    rating: a.get("ratings").and_then(|x| x.as_f64()),
                });
            }
        }
        out.retain(|s| s.file_id > 0);
        out.sort_by(|a, b| (b.hash_match, b.from_trusted, b.download_count).cmp(&(a.hash_match, a.from_trusted, a.download_count)));
        Ok(out)
    }

    /// Downloads a subtitle file and returns (bytes, original file name).
    pub async fn download(&self, file_id: i64) -> AppResult<(Vec<u8>, String)> {
        let token = self.login().await?;
        let r = self
            .req(reqwest::Method::POST, "/download")?
            .bearer_auth(&token)
            .json(&serde_json::json!({ "file_id": file_id }))
            .send()
            .await?;
        let v: serde_json::Value = Self::check(r).await?.json().await?;
        let link = v
            .get("link")
            .and_then(|l| l.as_str())
            .ok_or_else(|| AppError::integration("OpenSubtitles n'a pas fourni de lien de téléchargement (quota atteint ?)."))?;
        let name = v.get("file_name").and_then(|l| l.as_str()).unwrap_or("subtitle.srt").to_string();
        let url = url::Url::parse(link)?;
        if url.scheme() != "https" {
            return Err(AppError::integration("Lien de téléchargement non sécurisé refusé."));
        }
        let bytes = self.http.get(url).send().await?.error_for_status()?.bytes().await?;
        if bytes.len() > 10 * 1024 * 1024 {
            return Err(AppError::integration("Fichier de sous-titres anormalement volumineux, ignoré."));
        }
        Ok((bytes.to_vec(), name))
    }
}

/// OpenSubtitles "moviehash": file size + 64-bit sum of the first and last 64 KiB.
pub async fn movie_hash(path: &Path) -> AppResult<String> {
    const CHUNK: u64 = 65536;
    let mut f = tokio::fs::File::open(path).await?;
    let size = f.metadata().await?.len();
    if size < CHUNK * 2 {
        return Err(AppError::fs("Fichier trop petit pour calculer l'empreinte."));
    }
    let mut hash: u64 = size;
    let mut buf = vec![0u8; CHUNK as usize];
    for offset in [0, size - CHUNK] {
        f.seek(std::io::SeekFrom::Start(offset)).await?;
        f.read_exact(&mut buf).await?;
        for c in buf.chunks_exact(8) {
            hash = hash.wrapping_add(u64::from_le_bytes(c.try_into().unwrap()));
        }
    }
    Ok(format!("{hash:016x}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn hash_is_deterministic() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.mkv");
        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        tokio::fs::write(&p, &data).await.unwrap();
        let a = movie_hash(&p).await.unwrap();
        let b = movie_hash(&p).await.unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), 16);
    }
}
