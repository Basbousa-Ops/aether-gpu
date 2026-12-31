use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use regex::Regex;
use reqwest::Client;
use serde_json::Value;
use tokio::sync::RwLock;

use crate::models::Track;

const SC_API_BASE: &str = "https://api-v2.soundcloud.com";
const SC_WEB_URL: &str = "https://soundcloud.com";
const SC_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const CLIENT_ID_TTL: Duration = Duration::from_secs(6 * 3600);

static CLIENT_ID_CACHE: Lazy<RwLock<Option<(String, Instant)>>> = Lazy::new(|| RwLock::new(None));

static SCRIPT_SRC_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"https://a-v2\.sndcdn\.com/assets/[A-Za-z0-9._-]+\.js"#)
        .expect("valid SoundCloud script regex")
});

static CLIENT_ID_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"client_id\s*[:=]\s*["\']?([A-Za-z0-9]{32})["\']?"#)
        .expect("valid SoundCloud client_id regex")
});

#[derive(Debug, Clone)]
pub struct SoundCloudResolvedStream {
    pub url: String,
    pub mime_type: String,
    pub is_hls: bool,
    pub duration_ms: i64,
    pub title: Option<String>,
    pub artist: Option<String>,
}

pub fn upscale_artwork(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    trimmed
        .replace("-large.", "-t500x500.")
        .replace("-t200x200.", "-t500x500.")
        .replace("-badge.", "-t500x500.")
}

pub async fn invalidate_client_id() {
    *CLIENT_ID_CACHE.write().await = None;
}

pub async fn get_client_id(http: &Client, force_refresh: bool) -> Result<String, String> {
    if !force_refresh {
        if let Some((ref cid, fetched_at)) = *CLIENT_ID_CACHE.read().await {
            if fetched_at.elapsed() < CLIENT_ID_TTL && !cid.is_empty() {
                return Ok(cid.clone());
            }
        }
    }

    tracing::info!("[SoundCloud] Discovering dynamic client_id from soundcloud.com");
    let html = http
        .get(SC_WEB_URL)
        .header("User-Agent", SC_UA)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch soundcloud.com: {e}"))?
        .text()
        .await
        .map_err(|e| format!("Failed to read soundcloud.com HTML: {e}"))?;

    let mut scripts: Vec<String> = SCRIPT_SRC_RE
        .find_iter(&html)
        .map(|m| m.as_str().to_string())
        .collect();
    scripts.reverse();

    for script_url in scripts.into_iter().take(12) {
        let Ok(resp) = http.get(&script_url).header("User-Agent", SC_UA).send().await else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(js) = resp.text().await else {
            continue;
        };
        if let Some(cap) = CLIENT_ID_RE.captures(&js) {
            if let Some(m) = cap.get(1) {
                let cid = m.as_str().to_string();
                *CLIENT_ID_CACHE.write().await = Some((cid.clone(), Instant::now()));
                tracing::info!("[SoundCloud] Discovered client_id ({}...)", &cid[..6]);
                return Ok(cid);
            }
        }
    }

    Err("Could not discover SoundCloud client_id from web bundles".to_string())
}

async fn sc_get_json(http: &Client, path_with_query: &str) -> Result<Value, String> {
    let mut attempt = 0u8;
    loop {
        let force_refresh = attempt > 0;
        let cid = get_client_id(http, force_refresh).await?;
        let sep = if path_with_query.contains('?') { '&' } else { '?' };
        let url = format!("{SC_API_BASE}{path_with_query}{sep}client_id={cid}");

        let resp = http
            .get(&url)
            .header("User-Agent", SC_UA)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| format!("SoundCloud API request failed: {e}"))?;

        let status = resp.status();
        if (status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN)
            && attempt == 0
        {
            tracing::warn!(
                "[SoundCloud] HTTP {status} on {path_with_query}; refreshing client_id and retrying"
            );
            invalidate_client_id().await;
            attempt += 1;
            continue;
        }

        if !status.is_success() {
            return Err(format!("SoundCloud API returned HTTP {status}"));
        }

        return resp
            .json::<Value>()
            .await
            .map_err(|e| format!("SoundCloud API JSON decode failed: {e}"));
    }
}

fn format_play_count(count: i64) -> Option<String> {
    if count <= 0 {
        return None;
    }
    if count >= 1_000_000 {
        Some(format!("{:.1}M", count as f64 / 1_000_000.0))
    } else if count >= 1_000 {
        Some(format!("{:.1}K", count as f64 / 1_000.0))
    } else {
        Some(count.to_string())
    }
}

pub fn parse_sc_track(val: &Value) -> Option<Track> {
    let numeric_id = val
        .get("id")
        .and_then(|v| v.as_i64().or_else(|| v.as_u64().map(|u| u as i64)))?;
    if numeric_id <= 0 {
        return None;
    }
    let title = val
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();

    let artist = val
        .pointer("/user/username")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("SoundCloud Artist")
        .to_string();

    let album = val
        .pointer("/publisher_metadata/album_title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("SoundCloud")
        .to_string();

    let duration_ms = val
        .get("duration")
        .and_then(|v| v.as_i64())
        .or_else(|| val.get("full_duration").and_then(|v| v.as_i64()))
        .unwrap_or(0);

    let raw_art = val
        .get("artwork_url")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            val.pointer("/user/avatar_url")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or("");
    let artwork_url = upscale_artwork(raw_art);

    let release_date = val
        .get("release_date")
        .and_then(|v| v.as_str())
        .or_else(|| val.get("created_at").and_then(|v| v.as_str()))
        .map(|s| s.chars().take(10).collect::<String>())
        .filter(|s| !s.is_empty());

    let is_explicit = val
        .pointer("/publisher_metadata/explicit")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let play_count_text = val
        .get("playback_count")
        .and_then(|v| v.as_i64())
        .and_then(format_play_count);

    Some(Track {
        id: format!("soundcloud:{numeric_id}"),
        source: "soundcloud".to_string(),
        title,
        artist,
        album,
        album_id: None,
        duration_ms,
        artwork_url,
        release_date,
        added_at: None,
        ytm_video_id: None,
        spotify_id: None,
        is_explicit,
        play_count_text,
    })
}

pub async fn search_tracks(http: &Client, query: &str) -> Result<Vec<Track>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let encoded = urlencoding::encode(trimmed);
    let path = format!("/search/tracks?q={encoded}&limit=25&offset=0");
    let data = sc_get_json(http, &path).await?;

    let tracks = data
        .get("collection")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(parse_sc_track).collect::<Vec<_>>())
        .unwrap_or_default();

    Ok(tracks)
}

pub async fn resolve_stream_detail(
    http: &Client,
    track_id_or_url: &str,
) -> Result<SoundCloudResolvedStream, String> {
    let trimmed = track_id_or_url.trim();
    let track_json = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let encoded = urlencoding::encode(trimmed);
        sc_get_json(http, &format!("/resolve?url={encoded}")).await?
    } else {
        let raw = trimmed.strip_prefix("soundcloud:").unwrap_or(trimmed);
        let clean_id: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
        if clean_id.is_empty() {
            return Err(format!("Invalid SoundCloud track ID: {track_id_or_url}"));
        }
        sc_get_json(http, &format!("/tracks/{clean_id}")).await?
    };

    let title = track_json
        .get("title")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let artist = track_json
        .pointer("/user/username")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let duration_ms = track_json
        .get("duration")
        .and_then(|v| v.as_i64())
        .or_else(|| track_json.get("full_duration").and_then(|v| v.as_i64()))
        .unwrap_or(0);
    let track_auth = track_json
        .get("track_authorization")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let transcodings = track_json
        .pointer("/media/transcodings")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "SoundCloud track has no playable transcodings".to_string())?;

    // Prefer progressive MP3/AAC over HLS for direct Symphonia decoding.
    let mut best: Option<(u8, String, String, bool)> = None;
    for tc in transcodings {
        let Some(tc_url) = tc.get("url").and_then(|v| v.as_str()) else {
            continue;
        };
        let protocol = tc
            .pointer("/format/protocol")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let raw_mime = tc
            .pointer("/format/mime_type")
            .and_then(|v| v.as_str())
            .unwrap_or("audio/mpeg");
        let clean_mime = raw_mime
            .split(';')
            .next()
            .unwrap_or("audio/mpeg")
            .trim()
            .to_string();
        let is_snipped = tc.get("snipped").and_then(|v| v.as_bool()).unwrap_or(false);

        let (tier, is_hls) = match (protocol, clean_mime.as_str(), is_snipped) {
            ("progressive", "audio/mpeg", false) => (10, false),
            ("progressive", "audio/mp4", false) => (9, false),
            ("progressive", _, false) => (8, false),
            ("hls", "audio/mpeg", false) => (6, true),
            ("hls", "audio/mp4", false) => (5, true),
            ("hls", _, false) => (4, true),
            ("progressive", _, true) => (3, false),
            ("hls", _, true) => (2, true),
            _ => (1, protocol == "hls"),
        };

        if best.as_ref().map(|(b, _, _, _)| tier > *b).unwrap_or(true) {
            best = Some((tier, tc_url.to_string(), clean_mime, is_hls));
        }
    }

    let (_, tc_url, mime_type, is_hls) = best
        .ok_or_else(|| "No supported SoundCloud audio transcoding found".to_string())?;

    let cid = get_client_id(http, false).await?;
    let sep = if tc_url.contains('?') { '&' } else { '?' };
    let mut resolve_url = format!("{tc_url}{sep}client_id={cid}");
    if let Some(ref auth) = track_auth {
        if !auth.is_empty() {
            resolve_url.push_str(&format!("&track_authorization={}", urlencoding::encode(auth)));
        }
    }

    let resp = http
        .get(&resolve_url)
        .header("User-Agent", SC_UA)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("SoundCloud transcoding resolve failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "SoundCloud transcoding endpoint returned HTTP {}",
            resp.status()
        ));
    }
    let resolved_json: Value = resp
        .json()
        .await
        .map_err(|e| format!("SoundCloud transcoding JSON decode failed: {e}"))?;

    let final_url = resolved_json
        .get("url")
        .and_then(|v| v.as_str())
        .filter(|u| u.starts_with("http"))
        .ok_or_else(|| "SoundCloud transcoding response missing stream URL".to_string())?
        .to_string();

    Ok(SoundCloudResolvedStream {
        url: final_url,
        mime_type,
        is_hls,
        duration_ms,
        title,
        artist,
    })
}

pub async fn resolve_stream_url(http: &Client, track_url: &str) -> Result<String, String> {
    Ok(resolve_stream_detail(http, track_url).await?.url)
}
