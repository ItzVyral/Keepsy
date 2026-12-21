//! Dynamic background: picks a random poster among the user's media (or TMDB
//! trending titles as a fallback), downloads it, and extracts an accent colour.


use base64::Engine;
use image::GenericImageView;
use serde::{Deserialize, Serialize};
use tauri::State;
use ts_rs::TS;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Backdrop {
    /// data: URL of the (small) poster — CSP-safe and works offline once cached
    pub image: String,
    pub title: String,
    #[ts(type = "number | null")]
    pub tmdb_id: Option<i64>,
    pub media_type: Option<String>,
    /// Accent derived from the poster, already tuned for a dark UI (#rrggbb)
    pub accent: String,
    /// Secondary tone for gradients
    pub accent_secondary: String,
    pub palette: Vec<String>,
}

pub fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn to_hsl(rgb: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = rgb.map(|c| c as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f32::EPSILON {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match h as u32 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [((r + m) * 255.0).round() as u8, ((g + m) * 255.0).round() as u8, ((b + m) * 255.0).round() as u8]
}

/// Makes a colour usable as an accent on a dark UI: enough saturation, mid-high lightness.
pub fn tune_for_dark(rgb: [u8; 3]) -> [u8; 3] {
    let (h, s, l) = to_hsl(rgb);
    let s = if s < 0.12 { s } else { s.clamp(0.42, 0.78) };
    let l = l.clamp(0.56, 0.70);
    from_hsl(h, s, l)
}

/// Dominant colours by hue buckets, weighted by saturation (vivid > muddy).
pub fn palette(img: &image::DynamicImage) -> Vec<[u8; 3]> {
    let small = img.thumbnail(64, 96);
    let mut buckets: Vec<(f32, [f32; 3], f32)> = vec![(0.0, [0.0; 3], 0.0); 24];
    for (_, _, p) in small.pixels() {
        let rgb = [p[0], p[1], p[2]];
        let (h, s, l) = to_hsl(rgb);
        if l < 0.12 || l > 0.92 {
            continue;
        }
        let w = 0.15 + s * (1.0 - (l - 0.5).abs() * 1.4).max(0.0);
        let i = ((h / 15.0) as usize).min(23);
        buckets[i].0 += w;
        for c in 0..3 {
            buckets[i].1[c] += rgb[c] as f32 * w;
        }
        buckets[i].2 += s * w;
    }
    let mut v: Vec<(f32, [u8; 3])> = buckets
        .into_iter()
        .filter(|b| b.0 > 0.0)
        .map(|(w, sum, _)| (w, [(sum[0] / w) as u8, (sum[1] / w) as u8, (sum[2] / w) as u8]))
        .collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<[u8; 3]> = v.into_iter().map(|(_, c)| c).take(5).collect();
    if out.is_empty() {
        out.push([0xe0, 0x78, 0x5f]);
    }
    out
}

pub fn analyse(bytes: &[u8]) -> AppResult<(Vec<String>, String, String)> {
    let img = image::load_from_memory(bytes).map_err(|e| AppError::internal(format!("Affiche illisible : {e}")))?;
    let pal = palette(&img);
    let accent = tune_for_dark(pal[0]);
    let second = tune_for_dark(*pal.get(1).unwrap_or(&pal[0]));
    let (h, s, l) = to_hsl(second);
    let second = if pal.len() < 2 { from_hsl((h + 28.0) % 360.0, s, (l - 0.1).max(0.4)) } else { second };
    Ok((pal.into_iter().map(hex).collect(), hex(accent), hex(second)))
}

#[derive(sqlx::FromRow)]
struct Candidate {
    tmdb_id: i64,
    media_type: String,
    title: String,
    poster_path: Option<String>,
}

#[tauri::command]
pub async fn background_next(state: State<'_, AppState>, exclude: Option<i64>) -> AppResult<Backdrop> {
    // 1. Prefer the user's own media
    let mut cands: Vec<Candidate> = sqlx::query_as(
        "SELECT tmdb_id, media_type, title, poster_path FROM media WHERE poster_path IS NOT NULL ORDER BY RANDOM() LIMIT 8",
    )
    .fetch_all(&state.db)
    .await?;
    // 2. Fallback: trending titles
    if cands.len() < 3 {
        if let Ok(t) = crate::metadata::client(&state).await {
            let key = format!("bg-trending:{}", t.language);
            let list = match crate::metadata::cache_get::<Vec<crate::metadata::MediaSummary>>(&state.db, &key).await {
                Some(l) => l,
                None => {
                    let g = crate::metadata::genre_map(&state, &t).await;
                    let l = t.trending("all", "week", &g).await.unwrap_or_default();
                    crate::metadata::cache_put(&state.db, &key, &l, 12 * 3600).await;
                    l
                }
            };
            cands.extend(list.into_iter().filter(|m| m.poster_path.is_some()).map(|m| Candidate {
                tmdb_id: m.tmdb_id,
                media_type: m.media_type,
                title: m.title,
                poster_path: m.poster_path,
            }));
        }
    }
    cands.retain(|c| Some(c.tmdb_id) != exclude);
    if cands.is_empty() {
        return Err(AppError::NotConfigured("Aucune affiche disponible pour le fond dynamique.".into()));
    }
    let pick = {
        let i = (uuid::Uuid::new_v4().as_u128() % cands.len() as u128) as usize;
        cands.swap_remove(i)
    };
    let poster = pick.poster_path.clone().unwrap_or_default();
    if !poster.starts_with('/') || poster.contains("..") || poster.len() > 100 {
        return Err(AppError::validation("Chemin d'affiche invalide."));
    }

    // cached on disk to work offline and avoid re-downloading
    let cache = state.cache_dir().join("posters");
    tokio::fs::create_dir_all(&cache).await?;
    let file = cache.join(crate::filesystem::sanitize_component(poster.trim_start_matches('/')));
    let bytes = match tokio::fs::read(&file).await {
        Ok(b) => b,
        Err(_) => {
            let url = crate::metadata::tmdb::image_url(&poster, "w342");
            let b = state.http().await.get(url).send().await?.error_for_status()?.bytes().await?.to_vec();
            let _ = tokio::fs::write(&file, &b).await;
            b
        }
    };
    let (palette, accent, accent_secondary) = analyse(&bytes)?;
    let mime = if poster.ends_with(".png") { "image/png" } else { "image/jpeg" };
    let image = format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes));
    Ok(Backdrop { image, title: pick.title, tmdb_id: Some(pick.tmdb_id), media_type: Some(pick.media_type), accent, accent_secondary, palette })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsl_roundtrip() {
        for c in [[224u8, 120, 95], [30, 60, 200], [10, 200, 90]] {
            let (h, s, l) = to_hsl(c);
            let back = from_hsl(h, s, l);
            for i in 0..3 {
                assert!((back[i] as i16 - c[i] as i16).abs() <= 2, "{c:?} -> {back:?}");
            }
        }
    }

    #[test]
    fn dark_tuning_brightens_dark_colors() {
        let (_, _, l) = to_hsl(tune_for_dark([40, 10, 10]));
        assert!(l >= 0.55);
    }

    #[test]
    fn palette_finds_dominant_red() {
        let mut img = image::RgbImage::new(40, 60);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = if x < 30 { image::Rgb([200, 30, 40]) } else { image::Rgb([20, 40, 200]) };
        }
        let pal = palette(&image::DynamicImage::ImageRgb8(img));
        assert!(pal[0][0] > pal[0][2], "dominant should be red: {:?}", pal[0]);
    }
}
