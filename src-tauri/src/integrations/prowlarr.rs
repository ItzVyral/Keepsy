//! Prowlarr API v1 — indexer aggregation and release search.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::Config;
use crate::error::{http_status_message, AppError, AppResult};

/// Adding or testing an indexer makes Prowlarr query the site itself: slow sites need time.
const INDEXER_TEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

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
            .timeout(INDEXER_TEST_TIMEOUT)
            .send()
            .await?;
        let r = Self::check(r).await?;
        Ok(r.json().await.unwrap_or(serde_json::json!([])))
    }

    /// Same as `search` but restricted to one indexer, so each can be awaited (and timed out) separately.
    pub async fn search_indexer(&self, query: &str, categories: &[u32], indexer_id: i64) -> AppResult<Vec<RawRelease>> {
        let mut q: Vec<(&str, String)> =
            vec![("query", query.to_string()), ("type", "search".into()), ("limit", "100".into()), ("indexerIds", indexer_id.to_string())];
        for c in categories {
            q.push(("categories", c.to_string()));
        }
        let resp = self.req("/api/v1/search")?.query(&q).timeout(std::time::Duration::from_secs(60)).send().await?;
        let r = Self::check(resp).await?;
        Ok(r.json().await?)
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

// ---------------------------------------------------------------- indexer catalogue

impl Prowlarr {
    /// Every indexer definition Prowlarr knows (≈ 600+). No secrets inside.
    pub async fn schema(&self) -> AppResult<Vec<serde_json::Value>> {
        let r = self.req("/api/v1/indexer/schema")?.timeout(std::time::Duration::from_secs(60)).send().await?;
        Ok(Self::check(r).await?.json().await?)
    }

    pub async fn app_profile_id(&self) -> i64 {
        async {
            let r = self.req("/api/v1/appprofile")?.send().await?;
            let v: Vec<serde_json::Value> = Self::check(r).await?.json().await?;
            AppResult::Ok(v.first().and_then(|p| p.get("id")).and_then(|i| i.as_i64()).unwrap_or(1))
        }
        .await
        .unwrap_or(1)
    }

    /// Prowlarr validates (and tests) the indexer when saving; its messages are surfaced as-is.
    pub async fn add_indexer(&self, body: &serde_json::Value) -> AppResult<Indexer> {
        let key = self.cfg.require_secret()?;
        let r = self
            .http
            .post(self.cfg.endpoint("/api/v1/indexer")?)
            .header("X-Api-Key", key)
            .json(body)
            .timeout(INDEXER_TEST_TIMEOUT)
            .send()
            .await?;
        if !r.status().is_success() {
            let code = r.status().as_u16();
            let text = r.text().await.unwrap_or_default();
            let detail = serde_json::from_str::<Vec<serde_json::Value>>(&text)
                .ok()
                .map(|v| {
                    v.iter()
                        .filter_map(|e| e.get("errorMessage").and_then(|m| m.as_str()))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .filter(|s| !s.is_empty());
            let detail = detail.unwrap_or_else(|| http_status_message(code));
            let low = detail.to_lowercase();
            if low.contains("cloudflare") {
                return Err(AppError::integration(
                    "Ce site bloque les accès automatisés (protection Cloudflare) : Prowlarr ne peut pas l'interroger. Choisissez un autre indexeur.",
                ));
            }
            if low.contains("forbidden") {
                return Err(AppError::integration(
                    "Le site de cet indexeur refuse les requêtes (erreur 403). Il bloque peut-être les accès automatisés, est inaccessible depuis votre pays, ou a changé d'adresse. Essayez une autre adresse dans « Base Url », ou un autre indexeur.",
                ));
            }
            if low.contains("unable to connect") || low.contains("timed out") || low.contains("name resolution") {
                return Err(AppError::integration(
                    "Impossible de joindre le site de cet indexeur (hors ligne, bloqué par votre fournisseur d'accès, ou adresse obsolète). Essayez une autre adresse dans « Base Url », ou un autre indexeur.",
                ));
            }
            return Err(AppError::integration(format!("Prowlarr refuse cet indexeur : {detail}")));
        }
        Ok(r.json().await?)
    }

    pub async fn delete_indexer(&self, id: i64) -> AppResult<()> {
        let key = self.cfg.require_secret()?;
        let r = self.http.delete(self.cfg.endpoint(&format!("/api/v1/indexer/{id}"))?).header("X-Api-Key", key).send().await?;
        Self::check(r).await?;
        Ok(())
    }

    /// Re-tests an existing indexer; Ok(()) when it answers correctly.
    pub async fn test_indexer(&self, id: i64) -> AppResult<()> {
        let key = self.cfg.require_secret()?;
        let r = self.req(&format!("/api/v1/indexer/{id}"))?.send().await?;
        let body: serde_json::Value = Self::check(r).await?.json().await?;
        let r = self
            .http
            .post(self.cfg.endpoint("/api/v1/indexer/test")?)
            .header("X-Api-Key", key)
            .json(&body)
            .timeout(INDEXER_TEST_TIMEOUT)
            .send()
            .await?;
        if r.status().is_success() {
            return Ok(());
        }
        let text = r.text().await.unwrap_or_default();
        let msg = serde_json::from_str::<Vec<serde_json::Value>>(&text)
            .ok()
            .and_then(|v| v.first().and_then(|e| e.get("errorMessage")).and_then(|m| m.as_str()).map(str::to_string))
            .unwrap_or_else(|| "le test a échoué".into());
        Err(AppError::integration(format!("Test : {msg}")))
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct FieldOption {
    pub value: serde_json::Value,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IndexerField {
    pub name: String,
    pub label: String,
    /// textbox | password | select | checkbox | number | url
    pub kind: String,
    pub help: Option<String>,
    pub value: serde_json::Value,
    pub options: Vec<FieldOption>,
    /// Credentials the user must provide (private trackers).
    pub required: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IndexerDefinition {
    /// definitionName, or implementation for built-in indexers
    pub key: String,
    pub name: String,
    pub description: String,
    pub language: String,
    /// public | semiPrivate | private
    pub privacy: String,
    pub protocol: String,
    /// Top-level categories: Movies, TV, Audio…
    pub categories: Vec<String>,
    pub has_anime: bool,
    pub url: Option<String>,
    pub fields: Vec<IndexerField>,
}

const CREDENTIAL_FIELDS: &[&str] = &["username", "password", "apikey", "apiKey", "cookie", "passkey", "rssKey", "pid", "uid", "key", "token", "2facode"];

pub fn definition_key(d: &serde_json::Value) -> String {
    d.get("definitionName")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| d.get("implementation").and_then(|v| v.as_str()))
        .unwrap_or_default()
        .to_string()
}

/// Turns a raw schema entry into what the UI needs (only user-facing, non-advanced fields).
pub fn to_definition(d: &serde_json::Value) -> IndexerDefinition {
    let s = |k: &str| d.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let urls: Vec<String> = d.get("indexerUrls").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|u| u.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let cats = d.pointer("/capabilities/categories").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let has_anime = cats.iter().any(|c| {
        c.get("id").and_then(|i| i.as_i64()) == Some(5070)
            || c.get("subCategories").and_then(|s| s.as_array()).is_some_and(|s| s.iter().any(|x| x.get("id").and_then(|i| i.as_i64()) == Some(5070)))
    });
    let mut categories: Vec<String> = cats.iter().filter_map(|c| c.get("name").and_then(|n| n.as_str()).map(str::to_string)).collect();
    categories.dedup();
    let fields = d
        .get("fields")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter(|f| !f.get("advanced").and_then(|x| x.as_bool()).unwrap_or(false))
                .filter(|f| !f.get("hidden").and_then(|x| x.as_str()).is_some_and(|h| h == "hidden"))
                .filter(|f| {
                    let n = f.get("name").and_then(|x| x.as_str()).unwrap_or_default();
                    !n.starts_with("torrentBaseSettings.") && !n.starts_with("baseSettings.") && n != "definitionFile"
                })
                .filter(|f| !matches!(f.get("type").and_then(|x| x.as_str()), Some("info" | "cardigannCaptcha" | "tag")))
                .map(|f| {
                    let name = f.get("name").and_then(|x| x.as_str()).unwrap_or_default().to_string();
                    let kind = f.get("type").and_then(|x| x.as_str()).unwrap_or("textbox").to_string();
                    let mut options: Vec<FieldOption> = f
                        .get("selectOptions")
                        .and_then(|o| o.as_array())
                        .map(|o| o.iter().map(|x| FieldOption { value: x.get("value").cloned().unwrap_or_default(), name: x.get("name").and_then(|n| n.as_str()).unwrap_or_default().to_string() }).collect())
                        .unwrap_or_default();
                    let mut value = f.get("value").cloned().unwrap_or(serde_json::Value::Null);
                    if name == "baseUrl" {
                        options = urls.iter().map(|u| FieldOption { value: serde_json::Value::String(u.clone()), name: u.clone() }).collect();
                        if value.is_null() || value == "" {
                            value = urls.first().map(|u| serde_json::Value::String(u.clone())).unwrap_or_default();
                        }
                    }
                    let required = matches!(kind.as_str(), "textbox" | "password") && CREDENTIAL_FIELDS.iter().any(|c| c.eq_ignore_ascii_case(&name));
                    IndexerField {
                        label: f.get("label").and_then(|x| x.as_str()).unwrap_or(&name).to_string(),
                        help: f.get("helpText").and_then(|x| x.as_str()).map(str::to_string).filter(|h| !h.is_empty()),
                        name,
                        kind,
                        value,
                        options,
                        required,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    IndexerDefinition {
        key: definition_key(d),
        name: s("name"),
        description: s("description"),
        language: s("language"),
        privacy: s("privacy"),
        protocol: s("protocol"),
        categories,
        has_anime,
        url: urls.first().cloned(),
        fields,
    }
}

/// Fills a schema entry with the user's values, ready to POST.
pub fn build_indexer(schema: &serde_json::Value, values: &serde_json::Map<String, serde_json::Value>, app_profile_id: i64) -> serde_json::Value {
    let mut body = schema.clone();
    if let Some(obj) = body.as_object_mut() {
        obj.insert("enable".into(), true.into());
        obj.insert("appProfileId".into(), app_profile_id.into());
        obj.insert("priority".into(), 25.into());
        obj.remove("id");
        if let Some(fields) = obj.get_mut("fields").and_then(|f| f.as_array_mut()) {
            for f in fields.iter_mut() {
                let name = f.get("name").and_then(|n| n.as_str()).unwrap_or_default().to_string();
                if let Some(v) = values.get(&name) {
                    f["value"] = v.clone();
                } else if name == "baseUrl" && f.get("value").map_or(true, |v| v.is_null() || v == "") {
                    if let Some(u) = schema.pointer("/indexerUrls/0") {
                        f["value"] = u.clone();
                    }
                }
            }
        }
    }
    body
}

#[cfg(test)]
mod catalogue_tests {
    use super::*;

    fn sample() -> serde_json::Value {
        serde_json::json!({
            "name": "Exemple", "definitionName": "exemple", "implementation": "Cardigann", "privacy": "private",
            "protocol": "torrent", "language": "fr-FR", "description": "d", "indexerUrls": ["https://a.example/", "https://b.example/"],
            "capabilities": {"categories": [{"id": 2000, "name": "Movies", "subCategories": []}, {"id": 5000, "name": "TV", "subCategories": [{"id": 5070, "name": "TV/Anime"}]}]},
            "fields": [
                {"name": "definitionFile", "type": "textbox", "advanced": false, "hidden": "hidden"},
                {"name": "baseUrl", "label": "Base Url", "type": "select", "advanced": false},
                {"name": "username", "label": "Username", "type": "textbox", "advanced": false},
                {"name": "password", "label": "Password", "type": "password", "advanced": false},
                {"name": "freeleechOnly", "label": "Freeleech Only", "type": "checkbox", "advanced": false, "value": false},
                {"name": "baseSettings.queryLimit", "type": "number", "advanced": true},
                {"name": "torrentBaseSettings.seedRatio", "type": "number", "advanced": false}
            ]
        })
    }

    #[test]
    fn definition_keeps_user_fields_only() {
        let d = to_definition(&sample());
        assert_eq!(d.key, "exemple");
        assert!(d.has_anime);
        assert_eq!(d.categories, vec!["Movies", "TV"]);
        let names: Vec<_> = d.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["baseUrl", "username", "password", "freeleechOnly"]);
        assert!(d.fields.iter().find(|f| f.name == "password").unwrap().required);
        assert_eq!(d.fields[0].value, "https://a.example/");
        assert_eq!(d.fields[0].options.len(), 2);
    }

    #[test]
    fn build_fills_values_and_defaults() {
        let mut values = serde_json::Map::new();
        values.insert("username".into(), "me".into());
        let b = build_indexer(&sample(), &values, 3);
        assert_eq!(b["enable"], true);
        assert_eq!(b["appProfileId"], 3);
        let f = b["fields"].as_array().unwrap();
        assert_eq!(f.iter().find(|x| x["name"] == "username").unwrap()["value"], "me");
        assert_eq!(f.iter().find(|x| x["name"] == "baseUrl").unwrap()["value"], "https://a.example/");
    }
}

#[cfg(test)]
mod live_catalogue {
    /// Manual: `cargo test live_catalogue -- --ignored --nocapture` (needs a local Prowlarr)
    #[tokio::test]
    #[ignore]
    async fn converts_real_schema() {
        let xml = std::fs::read_to_string(r"C:\ProgramData\Prowlarr\config.xml").unwrap();
        let key = crate::integrations::local::parse_arr_config(&xml).api_key.unwrap();
        let v: Vec<serde_json::Value> = reqwest::Client::new()
            .get("http://localhost:9696/api/v1/indexer/schema")
            .header("X-Api-Key", key)
            .send().await.unwrap().json().await.unwrap();
        let defs: Vec<_> = v.iter().map(super::to_definition).collect();
        let empty_keys = defs.iter().filter(|d| d.key.is_empty()).count();
        let public = defs.iter().filter(|d| d.privacy == "public").count();
        let with_creds = defs.iter().filter(|d| d.fields.iter().any(|f| f.required)).count();
        let fr = defs.iter().filter(|d| d.language.starts_with("fr")).count();
        println!("defs={} public={} with_creds={} fr={} empty_keys={}", defs.len(), public, with_creds, fr, empty_keys);
        assert!(defs.len() > 100);
        assert_eq!(empty_keys, 0);
    }
}
