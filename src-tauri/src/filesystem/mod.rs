//! Filesystem helpers with protection against dangerous paths.

use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, State};
use ts_rs::TS;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub const VIDEO_EXTENSIONS: &[&str] = &["mkv", "mp4", "avi", "m4v", "mov", "wmv", "ts", "m2ts", "webm", "mpg", "mpeg", "flv", "ogm"];
pub const SUBTITLE_EXTENSIONS: &[&str] = &["srt", "ass", "ssa", "sub", "vtt"];

pub fn is_video(p: &Path) -> bool {
    ext_in(p, VIDEO_EXTENSIONS)
}
pub fn is_subtitle(p: &Path) -> bool {
    ext_in(p, SUBTITLE_EXTENSIONS)
}
fn ext_in(p: &Path, list: &[&str]) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| list.iter().any(|x| x.eq_ignore_ascii_case(e)))
        .unwrap_or(false)
}

const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Makes a single path component safe for Windows (no separators, reserved names or trailing dots).
pub fn sanitize_component(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            ':' => '-',
            c if (c as u32) < 32 => ' ',
            c => c,
        })
        .collect();
    // collapse whitespace
    out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = out.trim_end_matches(['.', ' ']).trim_start().to_string();
    let mut s = if trimmed.is_empty() || trimmed == "." || trimmed == ".." { "_".to_string() } else { trimmed };
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        s = format!("_{s}");
    }
    if s.chars().count() > 180 {
        s = s.chars().take(180).collect();
    }
    s
}

/// Joins a relative path built from user/template input onto `root`, refusing
/// anything that could escape it (absolute paths, `..`, drive prefixes).
pub fn safe_join(root: &Path, relative: &str) -> AppResult<PathBuf> {
    let rel = Path::new(relative);
    let mut out = root.to_path_buf();
    for comp in rel.components() {
        match comp {
            Component::Normal(c) => {
                let s = c.to_string_lossy();
                out.push(sanitize_component(&s));
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(AppError::validation("Chemin refusé : il sortirait du dossier autorisé."));
            }
        }
    }
    if out == root {
        return Err(AppError::validation("Chemin de destination vide."));
    }
    Ok(out)
}

/// Lexically normalises a path (resolves `.` and `..` without touching the disk).
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// True when `path` is inside one of `roots` (case-insensitive on Windows).
pub fn is_within(path: &Path, roots: &[PathBuf]) -> bool {
    let p = normalize(path).to_string_lossy().to_lowercase().replace('/', "\\");
    roots.iter().any(|r| {
        let mut r = normalize(r).to_string_lossy().to_lowercase().replace('/', "\\");
        if !r.ends_with('\\') {
            r.push('\\');
        }
        p.starts_with(&r)
    })
}

/// Validates a user-chosen directory: absolute, existing, not a system location.
pub fn validate_user_dir(path: &str) -> AppResult<PathBuf> {
    let p = PathBuf::from(path.trim());
    if path.trim().is_empty() {
        return Err(AppError::validation("Aucun dossier sélectionné."));
    }
    if !p.is_absolute() {
        return Err(AppError::validation("Le chemin doit être absolu (ex : D:\\Films)."));
    }
    let lower = normalize(&p).to_string_lossy().to_lowercase();
    let forbidden = ["\\windows", "\\program files", "\\programdata", "\\$recycle.bin", "\\system volume information"];
    if forbidden.iter().any(|f| lower.contains(f)) {
        return Err(AppError::validation("Ce dossier système ne peut pas être utilisé."));
    }
    if !p.is_dir() {
        return Err(AppError::validation("Ce dossier n'existe pas ou n'est pas accessible."));
    }
    Ok(p)
}

/// Moves a file, falling back to copy + delete across volumes. Never overwrites.
pub async fn move_file(from: &Path, to: &Path) -> AppResult<()> {
    if tokio::fs::try_exists(to).await.unwrap_or(false) {
        return Err(AppError::fs(format!("La destination existe déjà : {}", to.display())));
    }
    if let Some(parent) = to.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    match tokio::fs::rename(from, to).await {
        Ok(()) => Ok(()),
        Err(_) => {
            tokio::fs::copy(from, to).await?;
            let src_len = tokio::fs::metadata(from).await?.len();
            let dst_len = tokio::fs::metadata(to).await?.len();
            if src_len != dst_len {
                let _ = tokio::fs::remove_file(to).await;
                return Err(AppError::fs("Copie incomplète, le fichier d'origine a été conservé."));
            }
            tokio::fs::remove_file(from).await?;
            Ok(())
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DiskInfo {
    pub name: String,
    pub mount_point: String,
    #[ts(type = "number")]
    pub total: u64,
    #[ts(type = "number")]
    pub available: u64,
    pub removable: bool,
}

pub fn disks() -> Vec<DiskInfo> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut out: Vec<DiskInfo> = disks
        .list()
        .iter()
        .map(|d| DiskInfo {
            name: d.name().to_string_lossy().to_string(),
            mount_point: d.mount_point().to_string_lossy().to_string(),
            total: d.total_space(),
            available: d.available_space(),
            removable: d.is_removable(),
        })
        .collect();
    out.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    out.dedup_by(|a, b| a.mount_point == b.mount_point);
    out
}

/// Disk that holds `path` (longest matching mount point).
pub fn disk_for(path: &Path) -> Option<DiskInfo> {
    let p = path.to_string_lossy().to_lowercase();
    disks()
        .into_iter()
        .filter(|d| p.starts_with(&d.mount_point.to_lowercase()))
        .max_by_key(|d| d.mount_point.len())
}

#[tauri::command]
pub fn fs_disks() -> Vec<DiskInfo> {
    disks()
}

/// Opens Explorer on a path that Keepsy knows about (library root, download folder, media file).
#[tauri::command]
pub async fn fs_reveal(app: AppHandle, state: State<'_, AppState>, path: String) -> AppResult<()> {
    let p = PathBuf::from(&path);
    let allowed = allowed_roots(&state).await?;
    if !is_within(&p, &allowed) && !allowed.iter().any(|r| normalize(r) == normalize(&p)) {
        return Err(AppError::validation("Ce chemin n'appartient à aucun dossier géré par Keepsy."));
    }
    use tauri_plugin_opener::OpenerExt;
    let target = if p.is_file() { p.clone() } else { p.clone() };
    if !target.exists() {
        return Err(AppError::fs("Ce fichier ou dossier n'existe plus."));
    }
    let res = if target.is_file() {
        app.opener().reveal_item_in_dir(&target)
    } else {
        app.opener().open_path(target.to_string_lossy().to_string(), None::<&str>)
    };
    res.map_err(|e| AppError::fs(format!("Impossible d'ouvrir l'explorateur : {e}")))
}

/// Opens a media file with the default system player.
#[tauri::command]
pub async fn fs_open_file(app: AppHandle, state: State<'_, AppState>, path: String) -> AppResult<()> {
    let p = PathBuf::from(&path);
    let allowed = allowed_roots(&state).await?;
    if !is_within(&p, &allowed) {
        return Err(AppError::validation("Ce fichier n'appartient à aucun dossier géré par Keepsy."));
    }
    if !is_video(&p) && !is_subtitle(&p) {
        return Err(AppError::validation("Seuls les fichiers vidéo et sous-titres peuvent être ouverts."));
    }
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(p.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| AppError::fs(format!("Impossible d'ouvrir le fichier : {e}")))
}

#[tauri::command]
pub async fn fs_open_logs(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(state.log_dir.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| AppError::fs(format!("Impossible d'ouvrir le dossier des logs : {e}")))
}

/// Directories Keepsy is allowed to touch: library roots + configured folders + download paths.
pub async fn allowed_roots(state: &AppState) -> AppResult<Vec<PathBuf>> {
    let mut roots: Vec<PathBuf> = sqlx::query_as::<_, (String,)>("SELECT path FROM library_roots")
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .map(|(p,)| PathBuf::from(p))
        .collect();
    let s = state.settings().await;
    for d in [&s.storage.download_dir, &s.storage.movies_dir, &s.storage.series_dir, &s.storage.anime_dir] {
        if !d.trim().is_empty() {
            roots.push(PathBuf::from(d));
        }
    }
    let saves: Vec<(String,)> =
        sqlx::query_as("SELECT DISTINCT save_path FROM downloads WHERE save_path IS NOT NULL AND save_path != ''")
            .fetch_all(&state.db)
            .await?;
    roots.extend(saves.into_iter().map(|(p,)| PathBuf::from(p)));
    Ok(roots)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_components() {
        assert_eq!(sanitize_component("Mission: Impossible"), "Mission- Impossible");
        assert_eq!(sanitize_component("a/b\\c"), "a b c");
        assert_eq!(sanitize_component("CON"), "_CON");
        assert_eq!(sanitize_component("name. . "), "name");
        assert_eq!(sanitize_component(".."), "_");
    }

    #[test]
    fn safe_join_blocks_traversal() {
        let root = Path::new("D:\\Media");
        assert!(safe_join(root, "..\\Windows\\x.mkv").is_err());
        assert!(safe_join(root, "C:\\Windows").is_err());
        assert!(safe_join(root, "\\abs").is_err());
        let ok = safe_join(root, "Dune (2021)/Dune (2021).mkv").unwrap();
        assert!(ok.starts_with(root));
    }

    #[test]
    fn within_roots() {
        let roots = vec![PathBuf::from("D:\\Media\\Films")];
        assert!(is_within(Path::new("d:\\media\\films\\x.mkv"), &roots));
        assert!(!is_within(Path::new("D:\\Media\\Films2\\x.mkv"), &roots));
        assert!(!is_within(Path::new("D:\\Media\\Films\\..\\Other\\x.mkv"), &roots));
    }

    #[test]
    fn detects_extensions() {
        assert!(is_video(Path::new("a.MKV")));
        assert!(is_subtitle(Path::new("a.fr.srt")));
        assert!(!is_video(Path::new("a.nfo")));
    }
}
