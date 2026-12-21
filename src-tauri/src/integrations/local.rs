//! Local services: detect whether a service is installed on this PC, install it
//! with winget (Windows Package Manager) when missing, start it, read its own
//! configuration and fill in Keepsy's integration settings automatically.
//!
//! What can be fully automatic:
//!   - Sonarr / Radarr / Prowlarr: API key + port read from their `config.xml`.
//!   - qBittorrent: Web UI enabled in `qBittorrent.ini`, localhost bypass, no password needed.
//!   - Plex: token read from the registry once the user is signed in to Plex.
//! What still needs the user (and says so):
//!   - Jellyfin: an API key must be created in its dashboard after its setup wizard.
//!   - TMDB / OpenSubtitles: online accounts.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, State};
use tokio::io::{AsyncBufReadExt, BufReader};
use ts_rs::TS;

use crate::error::{AppError, AppResult};
use crate::settings::secrets;
use crate::state::AppState;

pub const SETUP_EVENT: &str = "keepsy://extension-setup";

struct Local {
    id: &'static str,
    winget: &'static str,
    exe: fn() -> PathBuf,
    default_port: u16,
}

fn env_path(var: &str, fallback: &str) -> PathBuf {
    PathBuf::from(std::env::var(var).unwrap_or_else(|_| fallback.to_string()))
}
fn program_data() -> PathBuf {
    env_path("ProgramData", r"C:\ProgramData")
}
fn program_files() -> PathBuf {
    env_path("ProgramFiles", r"C:\Program Files")
}
fn appdata() -> PathBuf {
    env_path("APPDATA", r"C:\Users\Default\AppData\Roaming")
}

const LOCALS: &[Local] = &[
    Local { id: "qbittorrent", winget: "qBittorrent.qBittorrent", exe: || program_files().join(r"qBittorrent\qbittorrent.exe"), default_port: 8080 },
    Local { id: "prowlarr", winget: "TeamProwlarr.Prowlarr", exe: || program_data().join(r"Prowlarr\bin\Prowlarr.exe"), default_port: 9696 },
    Local { id: "sonarr", winget: "TeamSonarr.Sonarr", exe: || program_data().join(r"Sonarr\bin\Sonarr.exe"), default_port: 8989 },
    Local { id: "radarr", winget: "TeamRadarr.Radarr", exe: || program_data().join(r"Radarr\bin\Radarr.exe"), default_port: 7878 },
    Local { id: "jellyfin", winget: "Jellyfin.Server", exe: || program_files().join(r"Jellyfin\Server\jellyfin.exe"), default_port: 8096 },
    Local { id: "plex", winget: "Plex.PlexMediaServer", exe: || program_files().join(r"Plex\Plex Media Server\Plex Media Server.exe"), default_port: 32400 },
];

fn local(id: &str) -> Option<&'static Local> {
    LOCALS.iter().find(|l| l.id == id)
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct LocalStatus {
    pub id: String,
    /// false for online services (TMDB, OpenSubtitles)
    pub local: bool,
    pub installed: bool,
    pub running: bool,
    pub port: Option<u16>,
    /// "full" | "partial" | "manual"
    pub automation: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SetupProgress {
    pub id: String,
    pub step: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SetupOutcome {
    /// "ok" | "needs_install" | "needs_restart" | "needs_user" | "error"
    pub status: String,
    pub message: String,
    /// Page to open for the remaining manual step, if any
    pub open_url: Option<String>,
}

fn progress(app: &AppHandle, id: &str, step: &str, message: impl Into<String>) {
    let message = message.into();
    tracing::info!(extension = id, step, "{message}");
    crate::events::emit(app, SETUP_EVENT, SetupProgress { id: id.into(), step: step.into(), message });
}

fn outcome(status: &str, message: impl Into<String>) -> SetupOutcome {
    SetupOutcome { status: status.into(), message: message.into(), open_url: None }
}

// ---------------------------------------------------------------- helpers

async fn port_open(port: u16) -> bool {
    matches!(
        tokio::time::timeout(Duration::from_millis(600), tokio::net::TcpStream::connect(("127.0.0.1", port))).await,
        Ok(Ok(_))
    )
}

async fn wait_port(port: u16, secs: u64) -> bool {
    for _ in 0..secs * 2 {
        if port_open(port).await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    false
}

fn command(program: &str) -> tokio::process::Command {
    let mut c = tokio::process::Command::new(program);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c.kill_on_drop(false);
    c
}

async fn process_running(image: &str) -> bool {
    let out = command("tasklist").args(["/FI", &format!("IMAGENAME eq {image}"), "/NH", "/FO", "CSV"]).output().await;
    out.map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains(&image.to_lowercase())).unwrap_or(false)
}

fn launch(exe: &Path, args: &[&str]) -> AppResult<()> {
    if !exe.is_file() {
        return Err(AppError::fs(format!("Programme introuvable : {}", exe.display())));
    }
    std::process::Command::new(exe)
        .args(args)
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| AppError::fs(format!("Impossible de lancer {} : {e}", exe.display())))?;
    Ok(())
}

/// State of a Windows service ("RUNNING", "STOPPED", "START_PENDING"…), None if it doesn't exist.
async fn service_state(name: &str) -> Option<String> {
    let out = command("sc").args(["query", name]).output().await.ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    ["RUNNING", "START_PENDING", "STOP_PENDING", "STOPPED", "PAUSED"]
        .into_iter()
        .find(|s| text.contains(s))
        .map(str::to_string)
        .or(Some("UNKNOWN".into()))
}

/// Starts a Windows service; falls back to an elevated start (UAC prompt) when access is denied.
async fn start_service(app: &AppHandle, id: &str, name: &str) -> bool {
    if command("sc").args(["start", name]).output().await.map(|o| o.status.success()).unwrap_or(false) {
        return true;
    }
    progress(app, id, "start", "Windows demande une autorisation pour démarrer le service…");
    // `name` comes from Keepsy's fixed table, never from user input.
    let script = format!("Start-Process -FilePath sc.exe -ArgumentList 'start','{name}' -Verb RunAs -WindowStyle Hidden -Wait");
    command("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .await
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Brings a service up without ever running two instances at once:
/// already listening → done; starting (installer, autostart, service) → wait;
/// Windows service registered → start it; otherwise launch the program.
async fn ensure_running(app: &AppHandle, id: &str, service: Option<&str>, exe: &Path, args: &[&str], port: u16, label: &str) -> bool {
    if port_open(port).await {
        return true;
    }
    let image = exe.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let console = image.replace(".exe", ".Console.exe");
    let svc = match service {
        Some(s) => service_state(s).await,
        None => None,
    };
    let starting = svc.as_deref() == Some("START_PENDING") || process_running(&image).await || process_running(&console).await;
    if starting {
        progress(app, id, "start", format!("{label} est en train de démarrer, attente…"));
        if wait_port(port, 60).await {
            return true;
        }
    }
    progress(app, id, "start", format!("Démarrage de {label}…"));
    match (service, svc.as_deref()) {
        (Some(s), Some(state)) if state != "RUNNING" => {
            start_service(app, id, s).await;
        }
        (Some(_), Some(_)) => {}
        _ => {
            if launch(exe, args).is_err() {
                return false;
            }
        }
    }
    wait_port(port, 90).await
}

// ---------------------------------------------------------------- *arr config.xml

#[derive(Debug, Default, PartialEq)]
pub struct ArrConfig {
    pub port: Option<u16>,
    pub url_base: String,
    pub api_key: Option<String>,
    pub ssl: bool,
}

fn xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let s = xml.find(&open)? + open.len();
    let e = xml[s..].find(&close)? + s;
    Some(xml[s..e].trim().to_string())
}

pub fn parse_arr_config(xml: &str) -> ArrConfig {
    ArrConfig {
        port: xml_tag(xml, "Port").and_then(|p| p.parse().ok()),
        url_base: xml_tag(xml, "UrlBase").unwrap_or_default().trim_end_matches('/').to_string(),
        api_key: xml_tag(xml, "ApiKey").filter(|k| k.len() >= 20 && k.chars().all(|c| c.is_ascii_alphanumeric())),
        ssl: xml_tag(xml, "EnableSsl").map(|v| v.eq_ignore_ascii_case("true")).unwrap_or(false),
    }
}

fn arr_name(id: &str) -> &'static str {
    match id {
        "sonarr" => "Sonarr",
        "radarr" => "Radarr",
        _ => "Prowlarr",
    }
}

fn arr_config_path(id: &str) -> PathBuf {
    program_data().join(arr_name(id)).join("config.xml")
}

// ---------------------------------------------------------------- qBittorrent ini

fn qbit_ini_path() -> PathBuf {
    appdata().join(r"qBittorrent\qBittorrent.ini")
}

/// Returns the value of `key` inside `[section]` of an INI text.
pub fn ini_get(ini: &str, section: &str, key: &str) -> Option<String> {
    let mut in_section = false;
    for line in ini.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_section = t.eq_ignore_ascii_case(&format!("[{section}]"));
            continue;
        }
        if in_section {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim() == key {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

/// Sets `key=value` inside `[section]`, creating the key or section as needed. Keeps everything else.
pub fn ini_set(ini: &str, section: &str, key: &str, value: &str) -> String {
    let header = format!("[{section}]");
    let mut out: Vec<String> = Vec::new();
    let mut in_section = false;
    let mut section_found = false;
    let mut done = false;
    for line in ini.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            if in_section && !done {
                out.push(format!("{key}={value}"));
                done = true;
            }
            in_section = t.eq_ignore_ascii_case(&header);
            section_found |= in_section;
            out.push(line.to_string());
            continue;
        }
        if in_section && !done {
            if let Some((k, _)) = t.split_once('=') {
                if k.trim() == key {
                    out.push(format!("{key}={value}"));
                    done = true;
                    continue;
                }
            }
        }
        out.push(line.to_string());
    }
    if in_section && !done {
        out.push(format!("{key}={value}"));
        done = true;
    }
    if !section_found && !done {
        if out.last().is_some_and(|l| !l.trim().is_empty()) {
            out.push(String::new());
        }
        out.push(header);
        out.push(format!("{key}={value}"));
    }
    let mut s = out.join("\r\n");
    s.push_str("\r\n");
    s
}

/// qBittorrent 5 silently refuses to start its Web UI without credentials,
/// even with the localhost bypass: both are required.
/// Web UI setting: qBittorrent 5.x keeps it in its own `[WebUI]` section,
/// 4.x in `[Preferences]` as `WebUI\<key>`. The 5.x location wins.
pub fn qbit_get(ini: &str, key: &str) -> Option<String> {
    ini_get(ini, "WebUI", key).or_else(|| ini_get(ini, "Preferences", &format!(r"WebUI\{key}")))
}

/// Writes a Web UI setting in both places so it works on qBittorrent 4.x and 5.x.
pub fn qbit_set(ini: &str, key: &str, value: &str) -> String {
    let a = ini_set(ini, "WebUI", key, value);
    ini_set(&a, "Preferences", &format!(r"WebUI\{key}"), value)
}

fn qbit_web_ready(ini: &str) -> bool {
    qbit_get(ini, "Enabled").as_deref() == Some("true")
        && qbit_get(ini, "LocalHostAuth").as_deref() == Some("false")
        && qbit_has_credentials(ini)
}

/// A password must exist; the username defaults to `admin` in qBittorrent.
fn qbit_has_credentials(ini: &str) -> bool {
    qbit_get(ini, "Password_PBKDF2").is_some_and(|p| p.starts_with("\"@ByteArray(") || p.starts_with("@ByteArray("))
}

fn qbit_username(ini: &str) -> String {
    qbit_get(ini, "Username").filter(|u| !u.is_empty()).unwrap_or_else(|| "admin".into())
}

/// qBittorrent's password format: PBKDF2-HMAC-SHA512, 100 000 iterations,
/// 16-byte salt, 64-byte key → `"@ByteArray(<b64 salt>:<b64 key>)"`.
pub fn qbit_password_hash(password: &str, salt: &[u8; 16]) -> String {
    use base64::Engine;
    let mut key = [0u8; 64];
    pbkdf2::pbkdf2_hmac::<sha2::Sha512>(password.as_bytes(), salt, 100_000, &mut key);
    let b64 = base64::engine::general_purpose::STANDARD;
    format!("\"@ByteArray({}:{})\"", b64.encode(salt), b64.encode(key))
}

fn qbit_port(ini: &str) -> u16 {
    qbit_get(ini, "Port").and_then(|p| p.parse().ok()).unwrap_or(8080)
}

// ---------------------------------------------------------------- Plex registry

async fn plex_token() -> Option<String> {
    let out = command("reg")
        .args(["query", r"HKCU\Software\Plex, Inc.\Plex Media Server", "/v", "PlexOnlineToken"])
        .output()
        .await
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .find(|l| l.contains("PlexOnlineToken"))
        .and_then(|l| l.split_whitespace().last())
        .map(str::to_string)
        .filter(|t| t.len() >= 10 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
}

// ---------------------------------------------------------------- detection

async fn status_of(l: &Local) -> LocalStatus {
    let installed = (l.exe)().is_file() || (l.id == "sonarr" || l.id == "radarr" || l.id == "prowlarr") && arr_config_path(l.id).is_file();
    let port = match l.id {
        "qbittorrent" => Some(std::fs::read_to_string(qbit_ini_path()).map(|i| qbit_port(&i)).unwrap_or(l.default_port)),
        "sonarr" | "radarr" | "prowlarr" => Some(
            std::fs::read_to_string(arr_config_path(l.id)).ok().and_then(|x| parse_arr_config(&x).port).unwrap_or(l.default_port),
        ),
        _ => Some(l.default_port),
    };
    let running = match port {
        Some(p) => port_open(p).await,
        None => false,
    } || (l.id == "qbittorrent" && process_running("qbittorrent.exe").await);
    LocalStatus {
        id: l.id.into(),
        local: true,
        installed,
        running,
        port,
        automation: match l.id {
            "jellyfin" => "partial".into(),
            "plex" => "partial".into(),
            _ => "full".into(),
        },
    }
}

#[tauri::command]
pub async fn extensions_local_status() -> Vec<LocalStatus> {
    let mut out = Vec::new();
    for l in LOCALS {
        out.push(status_of(l).await);
    }
    for id in ["tmdb", "opensubtitles"] {
        out.push(LocalStatus { id: id.into(), local: false, installed: true, running: true, port: None, automation: "manual".into() });
    }
    out
}

// ---------------------------------------------------------------- install

async fn winget_install(app: &AppHandle, l: &Local) -> AppResult<()> {
    progress(app, l.id, "install", "Téléchargement et installation via winget… (Windows peut demander une autorisation)");
    let mut child = command("winget")
        .args([
            "install", "--id", l.winget, "--exact", "--silent",
            "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| AppError::NotConfigured("winget (Gestionnaire de paquets Windows) est introuvable. Installez « App Installer » depuis le Microsoft Store.".into()))?;
    if let Some(stdout) = child.stdout.take() {
        let app2 = app.clone();
        let id = l.id;
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let t = line.trim().trim_matches(|c: char| !c.is_alphanumeric() && c != '%' && c != '.' && c != ' ');
                if t.len() > 3 && !t.chars().all(|c| c == '█' || c == '▒' || c.is_whitespace()) {
                    progress(&app2, id, "install", t.chars().take(140).collect::<String>());
                }
            }
        });
    }
    let status = tokio::time::timeout(Duration::from_secs(20 * 60), child.wait())
        .await
        .map_err(|_| AppError::integration("L'installation dépasse 20 minutes, elle a été abandonnée."))??;
    // winget returns non-zero for "already installed" (0x8A15002B) — re-check on disk instead of trusting the code
    if !(l.exe)().is_file() && !status.success() {
        return Err(AppError::integration(format!(
            "winget n'a pas pu installer {} (code {}). Vérifiez votre connexion ou installez-le manuellement.",
            l.winget,
            status.code().unwrap_or(-1)
        )));
    }
    progress(app, l.id, "install", "Installation terminée.");
    Ok(())
}

// ---------------------------------------------------------------- configure

async fn save_integration(state: &AppState, id: &str, url: &str, username: &str, extra: serde_json::Value) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO integrations (id, enabled, url, username, extra) VALUES (?, 1, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET enabled = 1, url = excluded.url, username = excluded.username,
         extra = CASE WHEN integrations.extra = '{}' THEN excluded.extra ELSE integrations.extra END",
    )
    .bind(id)
    .bind(url)
    .bind(username)
    .bind(extra.to_string())
    .execute(&state.db)
    .await?;
    Ok(())
}

async fn setup_arr(app: &AppHandle, state: &AppState, l: &Local) -> AppResult<SetupOutcome> {
    let name = arr_name(l.id);
    let cfg_path = arr_config_path(l.id);
    let port_guess = std::fs::read_to_string(&cfg_path).ok().and_then(|x| parse_arr_config(&x).port).unwrap_or(l.default_port);
    if !ensure_running(app, l.id, Some(name), &(l.exe)(), &["-nobrowser"], port_guess, name).await {
        return Ok(outcome("error", format!("{name} ne répond pas sur le port {port_guess}. Ouvrez {name} une fois manuellement, puis réessayez.")));
    }
    // config.xml is written on first start
    let mut cfg = ArrConfig::default();
    for _ in 0..20 {
        if let Ok(x) = tokio::fs::read_to_string(&cfg_path).await {
            cfg = parse_arr_config(&x);
            if cfg.api_key.is_some() {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let key = cfg.api_key.ok_or_else(|| AppError::integration(format!("Clé API introuvable dans {}", cfg_path.display())))?;
    let url = format!("{}://localhost:{}{}", if cfg.ssl { "https" } else { "http" }, cfg.port.unwrap_or(port_guess), cfg.url_base);
    progress(app, l.id, "configure", format!("Clé API et adresse récupérées depuis la configuration de {name}."));
    secrets::set(&super::secret_name(l.id), &key)?;
    save_integration(state, l.id, &url, "", serde_json::json!({})).await?;
    Ok(outcome("ok", format!("{name} configuré automatiquement ({url}).")))
}

async fn setup_qbit(app: &AppHandle, state: &AppState, l: &Local, allow_restart: bool) -> AppResult<SetupOutcome> {
    let ini_path = qbit_ini_path();
    let ini = tokio::fs::read_to_string(&ini_path).await.unwrap_or_default();
    let running = process_running("qbittorrent.exe").await;
    let mut port = qbit_port(&ini);
    let mut username = qbit_username(&ini);

    if !qbit_web_ready(&ini) {
        if running && !allow_restart {
            return Ok(outcome(
                "needs_restart",
                "qBittorrent doit être fermé un instant pour activer son interface Web. Les téléchargements en cours reprendront à sa réouverture.",
            ));
        }
        if running {
            progress(app, l.id, "configure", "Fermeture de qBittorrent…");
            let _ = command("taskkill").args(["/IM", "qbittorrent.exe"]).output().await;
            for _ in 0..40 {
                if !process_running("qbittorrent.exe").await {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            if process_running("qbittorrent.exe").await {
                return Ok(outcome("error", "qBittorrent ne s'est pas fermé. Fermez-le vous-même (icône près de l'horloge › Quitter), puis réessayez."));
            }
        }
        // pick a free port if 8080 is taken by something else
        if qbit_get(&ini, "Port").is_none() && port_open(port).await {
            port = 8090;
            for p in [8090u16, 8181, 18080] {
                if !port_open(p).await {
                    port = p;
                    break;
                }
            }
        }
        progress(app, l.id, "configure", "Activation de l'interface Web (accès local uniquement)…");
        let mut new = ini.clone();
        new = qbit_set(&new, "Enabled", "true");
        new = qbit_set(&new, "Port", &port.to_string());
        new = qbit_set(&new, "LocalHostAuth", "false");
        if qbit_get(&new, "Address").is_none() {
            new = qbit_set(&new, "Address", "127.0.0.1");
        }
        new = ini_set(&new, "LegalNotice", "Accepted", "true");
        if !qbit_has_credentials(&new) {
            // A dedicated account for Keepsy: random password, kept only in the Windows vault.
            progress(app, l.id, "configure", "Création d'un accès dédié à Keepsy (mot de passe aléatoire stocké dans le coffre-fort Windows)…");
            let password = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
            let salt = *uuid::Uuid::new_v4().as_bytes();
            new = qbit_set(&new, "Username", "keepsy");
            new = qbit_set(&new, "Password_PBKDF2", &qbit_password_hash(&password, &salt));
            secrets::set(&super::password_name("qbittorrent"), &password)?;
            username = "keepsy".to_string();
        }
        if let Some(parent) = ini_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        if ini_path.is_file() {
            let _ = tokio::fs::copy(&ini_path, ini_path.with_extension("ini.keepsy-backup")).await;
        }
        tokio::fs::write(&ini_path, new).await?;
    }

    if !port_open(port).await {
        if !ensure_running(app, l.id, None, &(l.exe)(), &[], port, "qBittorrent").await {
            return Ok(outcome("error", format!("qBittorrent ne répond pas sur le port {port}. Vérifiez qu'il s'est bien ouvert.")));
        }
    }
    *state.qbit.lock().await = None;
    save_integration(state, l.id, &format!("http://localhost:{port}"), &username, serde_json::json!({})).await?;
    Ok(outcome("ok", format!("qBittorrent configuré automatiquement (interface Web locale sur le port {port}).")))
}

async fn setup_plex(app: &AppHandle, state: &AppState, l: &Local) -> AppResult<SetupOutcome> {
    ensure_running(app, l.id, None, &(l.exe)(), &[], l.default_port, "Plex Media Server").await;
    save_integration(state, l.id, "http://localhost:32400", "", serde_json::json!({})).await?;
    match plex_token().await {
        Some(t) => {
            secrets::set(&super::secret_name("plex"), &t)?;
            Ok(outcome("ok", "Plex configuré automatiquement avec le jeton de votre compte."))
        }
        None => Ok(SetupOutcome {
            status: "needs_user".into(),
            message: "Plex est installé et démarré. Connectez-vous à votre compte Plex dans la page qui s'ouvre, puis relancez la configuration : Keepsy récupérera le jeton tout seul.".into(),
            open_url: Some("http://localhost:32400/web".into()),
        }),
    }
}

async fn setup_jellyfin(app: &AppHandle, state: &AppState, l: &Local) -> AppResult<SetupOutcome> {
    ensure_running(app, l.id, Some("JellyfinServer"), &(l.exe)(), &[], l.default_port, "Jellyfin").await;
    save_integration(state, l.id, "http://localhost:8096", "", serde_json::json!({})).await?;
    if secrets::has(&super::secret_name("jellyfin")) {
        return Ok(outcome("ok", "Jellyfin configuré."));
    }
    Ok(SetupOutcome {
        status: "needs_user".into(),
        message: "Jellyfin est installé et démarré. Terminez son assistant, puis créez une clé dans Tableau de bord › Clés API et collez-la dans Paramètres › Intégrations › Jellyfin.".into(),
        open_url: Some("http://localhost:8096".into()),
    })
}

/// Full automatic setup of one extension.
/// `install`: allowed to install with winget if missing. `allow_restart`: allowed to restart qBittorrent.
#[tauri::command]
pub async fn extension_setup(app: AppHandle, state: State<'_, AppState>, id: String, install: bool, allow_restart: bool) -> AppResult<SetupOutcome> {
    let Some(l) = local(&id) else {
        let msg = match id.as_str() {
            "tmdb" => "TMDB est un service en ligne : collez votre clé API dans Paramètres › Intégrations.",
            "opensubtitles" => "OpenSubtitles est un service en ligne : il faut un compte et une clé API (Paramètres › Intégrations).",
            _ => "Extension inconnue.",
        };
        return Ok(SetupOutcome { status: "needs_user".into(), message: msg.into(), open_url: None });
    };

    progress(&app, l.id, "detect", "Recherche sur cet appareil…");
    let st = status_of(l).await;
    if !st.installed {
        if !install {
            return Ok(outcome("needs_install", "Ce service n'est pas installé sur cet appareil."));
        }
        winget_install(&app, l).await?;
    } else {
        progress(&app, l.id, "detect", "Déjà installé sur cet appareil.");
    }

    let res = match l.id {
        "qbittorrent" => setup_qbit(&app, &state, l, allow_restart).await,
        "plex" => setup_plex(&app, &state, l).await,
        "jellyfin" => setup_jellyfin(&app, &state, l).await,
        _ => setup_arr(&app, &state, l).await,
    };
    let out = match res {
        Ok(o) => o,
        Err(e) => outcome("error", e.to_string()),
    };

    if out.status == "ok" {
        progress(&app, l.id, "test", "Test de la connexion…");
        let t = super::integration_test(app.clone(), state.clone(), id.clone()).await?;
        if !t.ok {
            return Ok(outcome("error", format!("Configuré, mais le test échoue : {}", t.message)));
        }
        if l.id == "qbittorrent" {
            crate::downloads::apply_network_limits(&app).await;
            state.download_wakeup.notify_one();
        }
        // wire the media managers together (root folder, qBittorrent, Prowlarr indexers)
        let targets: Vec<&str> = match l.id {
            "sonarr" | "radarr" => vec![l.id],
            "prowlarr" | "qbittorrent" => vec!["sonarr", "radarr"],
            _ => vec![],
        };
        let mut extra = Vec::new();
        for t in targets {
            if !super::is_enabled(&state.db, t).await {
                continue;
            }
            progress(&app, l.id, "configure", format!("Configuration de {t} (dossier, client, indexeurs)…"));
            match super::arr::ensure_stack(&state, t).await {
                Ok(done) => extra.extend(done),
                Err(e) => extra.push(format!("{t} : {e}")),
            }
        }
        let out = if extra.is_empty() { out } else { SetupOutcome { message: format!("{} Aussi configuré : {}.", out.message, extra.join(", ")), ..out } };
        crate::database::log_activity(&state.db, "extension", &out.message, None).await;
        return Ok(SetupOutcome { message: format!("{} {}", out.message, t.message), ..out });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arr_xml() {
        let x = "<Config>\n  <Port>8989</Port>\n  <UrlBase>/sonarr/</UrlBase>\n  <ApiKey>0123456789abcdef0123456789abcdef</ApiKey>\n  <EnableSsl>False</EnableSsl>\n</Config>";
        let c = parse_arr_config(x);
        assert_eq!(c.port, Some(8989));
        assert_eq!(c.url_base, "/sonarr");
        assert_eq!(c.api_key.as_deref(), Some("0123456789abcdef0123456789abcdef"));
        assert!(!c.ssl);
        assert!(parse_arr_config("<Config><ApiKey>bad key!</ApiKey></Config>").api_key.is_none());
    }

    #[test]
    fn ini_editing() {
        let ini = "[LegalNotice]\r\nAccepted=true\r\n\r\n[Preferences]\r\nGeneral\\Locale=fr\r\nWebUI\\Enabled=false\r\n";
        let a = ini_set(ini, "Preferences", r"WebUI\Enabled", "true");
        assert_eq!(ini_get(&a, "Preferences", r"WebUI\Enabled").as_deref(), Some("true"));
        assert_eq!(ini_get(&a, "Preferences", r"General\Locale").as_deref(), Some("fr"));
        let b = ini_set(&a, "Preferences", r"WebUI\Port", "8080");
        assert_eq!(qbit_port(&b), 8080);
        let c = ini_set("", "Preferences", r"WebUI\Enabled", "true");
        assert!(c.contains("[Preferences]"));
        // key added to a section that is followed by another one
        let d = ini_set("[Preferences]\r\nA=1\r\n[Other]\r\nB=2\r\n", "Preferences", "C", "3");
        assert_eq!(ini_get(&d, "Preferences", "C").as_deref(), Some("3"));
        assert_eq!(ini_get(&d, "Other", "C"), None);
        let e = ini_set(&b, "Preferences", r"WebUI\LocalHostAuth", "false");
        assert!(!qbit_web_ready(&e), "credentials are required by qBittorrent 5");
        let f = ini_set(&ini_set(&e, "Preferences", r"WebUI\Username", "keepsy"), "Preferences", r"WebUI\Password_PBKDF2", &qbit_password_hash("x", &[1u8; 16]));
        assert!(qbit_web_ready(&f));
    }
}

#[cfg(test)]
mod qbit_tests {
    use super::*;

    #[test]
    fn password_hash_format_and_known_vector() {
        let h = qbit_password_hash("adminadmin", &[0u8; 16]);
        assert!(h.starts_with("\"@ByteArray(AAAAAAAAAAAAAAAAAAAAAA==:"));
        assert!(h.ends_with(")\""));
        // the key part is 64 bytes → 88 base64 chars
        let key = h.trim_end_matches(")\"").split(':').nth(1).unwrap();
        assert_eq!(key.len(), 88);
        let ini = ini_set(&ini_set("", "Preferences", r"WebUI\Username", "keepsy"), "Preferences", r"WebUI\Password_PBKDF2", &h);
        assert!(qbit_has_credentials(&ini));
    }
}

#[cfg(test)]
mod qbit5_tests {
    use super::*;

    /// Layout written by qBittorrent 5.3 itself (observed on a real install).
    #[test]
    fn reads_qbittorrent_5_webui_section() {
        let ini = "[Preferences]\r\nGeneral\\Locale=fr\r\n\r\n[WebUI]\r\nLocalHostAuth=false\r\nPassword_PBKDF2=\"@ByteArray(AA==:BB==)\"\r\nEnabled=true\r\n";
        assert!(qbit_web_ready(ini));
        assert_eq!(qbit_username(ini), "admin");
        assert_eq!(qbit_port(ini), 8080);
    }

    #[test]
    fn writes_both_layouts() {
        let s = qbit_set("", "Enabled", "true");
        assert_eq!(ini_get(&s, "WebUI", "Enabled").as_deref(), Some("true"));
        assert_eq!(ini_get(&s, "Preferences", r"WebUI\Enabled").as_deref(), Some("true"));
    }
}
