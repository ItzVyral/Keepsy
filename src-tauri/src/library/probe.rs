//! Real technical information via ffprobe (optional: used only if installed).

use std::path::Path;
use std::process::Stdio;

use serde::Serialize;
use ts_rs::TS;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub duration: Option<f64>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub video_codec: Option<String>,
    /// ISO 639-2 codes from the container (verified, unlike release names)
    pub audio_langs: Vec<String>,
    pub sub_langs: Vec<String>,
}

pub fn resolution_label(height: Option<i32>, width: Option<i32>) -> Option<String> {
    let h = height?;
    let w = width.unwrap_or(0);
    Some(
        if h >= 2000 || w >= 3800 { "2160p" } else if h >= 1400 || w >= 2500 { "1440p" } else if h >= 1000 || w >= 1900 { "1080p" } else if h >= 700 || w >= 1260 { "720p" } else { "480p" }
            .to_string(),
    )
}

pub async fn available() -> bool {
    tokio::process::Command::new("ffprobe")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status()
        .await
        .map(|s| s.success())
        .unwrap_or(false)
}

pub async fn probe(path: &Path) -> AppResult<ProbeResult> {
    let mut cmd = tokio::process::Command::new("ffprobe");
    cmd.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW: don't flash a console
        cmd.creation_flags(0x0800_0000);
    }
    let out = tokio::time::timeout(std::time::Duration::from_secs(30), cmd.output())
        .await
        .map_err(|_| AppError::fs("ffprobe n'a pas répondu à temps."))?
        .map_err(|_| AppError::NotConfigured("ffprobe est introuvable. Installez FFmpeg et ajoutez-le au PATH pour analyser les fichiers.".into()))?;
    if !out.status.success() {
        return Err(AppError::fs("ffprobe n'a pas pu lire ce fichier."));
    }
    parse(&out.stdout)
}

pub fn parse(json: &[u8]) -> AppResult<ProbeResult> {
    let v: serde_json::Value = serde_json::from_slice(json)?;
    let mut r = ProbeResult {
        duration: v.pointer("/format/duration").and_then(|d| d.as_str()).and_then(|d| d.parse().ok()),
        ..Default::default()
    };
    for s in v.get("streams").and_then(|s| s.as_array()).cloned().unwrap_or_default() {
        let lang = s.pointer("/tags/language").and_then(|l| l.as_str()).unwrap_or("und").to_string();
        match s.get("codec_type").and_then(|c| c.as_str()) {
            Some("video") if r.video_codec.is_none() => {
                // skip attached pictures (cover art)
                if s.pointer("/disposition/attached_pic").and_then(|a| a.as_i64()) == Some(1) {
                    continue;
                }
                r.video_codec = s.get("codec_name").and_then(|c| c.as_str()).map(|c| c.to_uppercase());
                r.width = s.get("width").and_then(|w| w.as_i64()).map(|w| w as i32);
                r.height = s.get("height").and_then(|h| h.as_i64()).map(|h| h as i32);
            }
            Some("audio") => {
                if !r.audio_langs.contains(&lang) {
                    r.audio_langs.push(lang)
                }
            }
            Some("subtitle") => {
                if !r.sub_langs.contains(&lang) {
                    r.sub_langs.push(lang)
                }
            }
            _ => {}
        }
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffprobe_json() {
        let j = br#"{"streams":[
            {"codec_type":"video","codec_name":"hevc","width":3840,"height":1606},
            {"codec_type":"audio","tags":{"language":"fre"}},
            {"codec_type":"audio","tags":{"language":"eng"}},
            {"codec_type":"subtitle","tags":{"language":"fre"}}
        ],"format":{"duration":"9000.5"}}"#;
        let r = parse(j).unwrap();
        assert_eq!(r.video_codec.as_deref(), Some("HEVC"));
        assert_eq!(r.audio_langs, vec!["fre", "eng"]);
        assert_eq!(r.sub_langs, vec!["fre"]);
        assert_eq!(resolution_label(r.height, r.width).as_deref(), Some("2160p"));
        assert_eq!(r.duration, Some(9000.5));
    }
}
