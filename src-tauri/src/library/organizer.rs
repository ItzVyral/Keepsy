//! Renaming / moving files according to naming templates.

use std::path::{Path, PathBuf};

use crate::error::{AppError, AppResult};
use crate::filesystem::{safe_join, sanitize_component};

pub struct TemplateVars<'a> {
    pub title: &'a str,
    pub original_title: &'a str,
    pub year: Option<i32>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub resolution: Option<&'a str>,
    pub ext: &'a str,
}

/// Renders `{title} ({year})/{title} ({year}){ext}`-style templates.
/// Supported: {title} {original_title} {year} {season} {season:02} {episode} {episode:02} {resolution} {ext}
pub fn render(template: &str, v: &TemplateVars) -> AppResult<String> {
    let mut out = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let end = rest[start..].find('}').ok_or_else(|| AppError::validation("Modèle de nommage invalide : accolade non fermée."))? + start;
        let token = &rest[start + 1..end];
        let (name, fmt) = token.split_once(':').unwrap_or((token, ""));
        let pad = fmt.trim_start_matches('0').parse::<usize>().unwrap_or(0);
        let num = |n: Option<i32>| n.map(|x| format!("{x:0pad$}")).unwrap_or_default();
        let value = match name {
            "title" => sanitize_component(v.title),
            "original_title" => sanitize_component(v.original_title),
            "year" => v.year.map(|y| y.to_string()).unwrap_or_default(),
            "season" => num(v.season),
            "episode" => num(v.episode),
            "resolution" => v.resolution.unwrap_or("").to_string(),
            "ext" => v.ext.to_string(),
            other => return Err(AppError::validation(format!("Variable inconnue dans le modèle : {{{other}}}"))),
        };
        out.push_str(&value);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    // tidy artefacts of empty variables: "Title ()" → "Title"
    let cleaned = out.replace(" ()", "").replace("()", "").replace("  ", " ");
    Ok(cleaned.split(['/', '\\']).map(|p| p.trim()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("/"))
}

/// Destination for a file under `root`, guaranteed to stay inside it.
pub fn destination(root: &Path, template: &str, v: &TemplateVars) -> AppResult<PathBuf> {
    let rel = render(template, v)?;
    safe_join(root, &rel)
}

/// Creates a hard link when possible (same volume, keeps seeding), else copies.
pub async fn link_or_copy(from: &Path, to: &Path) -> AppResult<()> {
    if tokio::fs::try_exists(to).await.unwrap_or(false) {
        return Err(AppError::fs(format!("La destination existe déjà : {}", to.display())));
    }
    if let Some(parent) = to.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let (f, t) = (from.to_path_buf(), to.to_path_buf());
    let linked = tokio::task::spawn_blocking(move || std::fs::hard_link(&f, &t)).await.map(|r| r.is_ok()).unwrap_or(false);
    if !linked {
        tokio::fs::copy(from, to).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v<'a>() -> TemplateVars<'a> {
        TemplateVars { title: "Mission: Impossible", original_title: "Mission: Impossible", year: Some(1996), season: Some(1), episode: Some(4), resolution: Some("1080p"), ext: ".mkv" }
    }

    #[test]
    fn renders_movie() {
        let r = render("{title} ({year})/{title} ({year}){ext}", &v()).unwrap();
        assert_eq!(r, "Mission- Impossible (1996)/Mission- Impossible (1996).mkv");
    }

    #[test]
    fn renders_episode_padding() {
        let r = render("{title}/Saison {season:02}/{title} - S{season:02}E{episode:02}{ext}", &v()).unwrap();
        assert!(r.ends_with("Saison 01/Mission- Impossible - S01E04.mkv"));
    }

    #[test]
    fn missing_year_is_tidied() {
        let mut x = v();
        x.year = None;
        assert_eq!(render("{title} ({year}){ext}", &x).unwrap(), "Mission- Impossible.mkv");
    }

    #[test]
    fn rejects_unknown_vars_and_escape() {
        assert!(render("{nope}{ext}", &v()).is_err());
        let mut x = v();
        x.title = "../../evil";
        let d = destination(Path::new("D:\\Media"), "{title}{ext}", &x).unwrap();
        assert!(d.starts_with("D:\\Media"));
    }
}
