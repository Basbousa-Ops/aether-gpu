use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use once_cell::sync::Lazy;
use regex::Regex;
use reqwest::Client;
use serde_json::{json, Value};
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardTagKey};
use symphonia::core::probe::Hint;
use tokio::io::AsyncWriteExt;
use tokio::sync::RwLock;
use walkdir::WalkDir;

use crate::db::{app_cache_dir, AudioMatchRecord, Database};
use crate::models::{AudioSourceInfo, Track};
use crate::soundcloud;
use crate::ytm;

const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const VISIONOS_UA: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
const ANDROID_VR_UA: &str =
    "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip";
const VISITOR_TTL: Duration = Duration::from_secs(7200);

static VIDEO_ID_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#""videoId"\s*:\s*"([A-Za-z0-9_-]{11})""#).expect("valid videoId regex")
});
static VISITOR_DATA_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#""(Cg[A-Za-z0-9%_-]{15,})""#).expect("valid visitorData regex")
});
static PAREN_STRIP_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\s*[\(\[](?:feat\.?|ft\.?|featuring|remaster(?:ed)?[^\)\]]*|radio\s*edit|deluxe[^\)\]]*|explicit|clean|bonus\s*track)[\)\]]")
        .expect("valid paren strip regex")
});

const VARIANT_KEYWORDS: &[&str] = &[
    "live",
    "remix",
    "cover",
    "karaoke",
    "slowed",
    "reverb",
    "sped up",
    "speed up",
    "nightcore",
    "instrumental",
    "8d",
    "acoustic",
    "concert",
    "mashup",
    "tribute",
    "piano version",
    "orchestral",
];

#[derive(Debug, Clone)]
pub struct ResolvedAudioFile {
    pub path: PathBuf,
    pub info: AudioSourceInfo,
}

pub struct AudioResolver {
    pub http: Client,
    pub cache_dir: PathBuf,
    visitor_data: RwLock<Option<(String, Instant)>>,
    yt_dlp_path: RwLock<Option<PathBuf>>,
    node_runtime: String,
}

impl AudioResolver {
    pub fn new(http: Client) -> Self {
        let cache_dir = app_cache_dir().join("audio");
        let _ = std::fs::create_dir_all(&cache_dir);
        let yt_dlp_path = find_yt_dlp();
        let node_runtime = find_node_runtime();
        if let Some(ref p) = yt_dlp_path {
            tracing::info!("[Resolver] Found yt-dlp engine at {}", p.display());
        } else {
            tracing::info!("[Resolver] InnerTube primary active (yt-dlp will auto-fetch if needed)");
        }
        tracing::info!("[Resolver] Node.js JS runtime: {}", node_runtime);
        Self {
            http,
            cache_dir,
            visitor_data: RwLock::new(None),
            yt_dlp_path: RwLock::new(yt_dlp_path),
            node_runtime,
        }
    }

    async fn ensure_yt_dlp(&self) -> Option<PathBuf> {
        if let Some(p) = self.yt_dlp_path.read().await.clone() {
            if p.exists() {
                return Some(p);
            }
        }
        if let Some(p) = find_yt_dlp() {
            *self.yt_dlp_path.write().await = Some(p.clone());
            return Some(p);
        }
        // Auto-download official yt-dlp.exe once into %LOCALAPPDATA%\aether-gpu\bin\yt-dlp.exe
        let bin_dir = app_cache_dir().join("bin");
        let _ = std::fs::create_dir_all(&bin_dir);
        let target = bin_dir.join("yt-dlp.exe");
        let part = bin_dir.join("yt-dlp.exe.part");
        tracing::info!("[Resolver] Downloading official yt-dlp.exe fallback into {}", target.display());
        let resp = self
            .http
            .get("https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe")
            .header("User-Agent", BROWSER_UA)
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let mut f = tokio::fs::File::create(&part).await.ok()?;
        let mut stream = resp.bytes_stream();
        let mut total = 0u64;
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.ok()?;
            f.write_all(&bytes).await.ok()?;
            total += bytes.len() as u64;
        }
        let _ = f.flush().await;
        drop(f);
        if total < 1_000_000 {
            let _ = tokio::fs::remove_file(&part).await;
            return None;
        }
        let _ = tokio::fs::rename(&part, &target).await;
        tracing::info!("[Resolver] Downloaded yt-dlp.exe ({:.1} MB)", total as f64 / 1_048_576.0);
        *self.yt_dlp_path.write().await = Some(target.clone());
        Some(target)
    }

    pub fn cached_file_for_video(&self, video_id: &str) -> Option<PathBuf> {
        for ext in ["m4a", "mp3", "ogg", "flac", "wav"] {
            let p = self.cache_dir.join(format!("{video_id}.{ext}"));
            if let Ok(meta) = std::fs::metadata(&p) {
                if meta.len() > 8192 {
                    return Some(p);
                }
            }
        }
        None
    }

    pub fn cache_size_bytes(&self) -> u64 {
        let Ok(rd) = std::fs::read_dir(&self.cache_dir) else {
            return 0;
        };
        rd.flatten()
            .filter_map(|e| e.metadata().ok().map(|m| m.len()))
            .sum()
    }

    pub fn clear_cache(&self) -> Result<(), String> {
        let Ok(rd) = std::fs::read_dir(&self.cache_dir) else {
            return Ok(());
        };
        for entry in rd.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
        tracing::info!("[Resolver] Cleared offline audio cache");
        Ok(())
    }

    pub fn prune_cache_if_needed(&self, max_mb: u64) {
        let max_bytes = max_mb.max(128) * 1024 * 1024;
        let Ok(rd) = std::fs::read_dir(&self.cache_dir) else {
            return;
        };
        let mut entries: Vec<(PathBuf, u64, std::time::SystemTime)> = rd
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                let modified = m.modified().unwrap_or(std::time::UNIX_EPOCH);
                Some((e.path(), m.len(), modified))
            })
            .collect();

        let mut total: u64 = entries.iter().map(|e| e.1).sum();
        if total <= max_bytes {
            return;
        }
        entries.sort_by_key(|e| e.2);
        for (path, len, _) in entries {
            if total <= max_bytes * 85 / 100 {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }

    async fn get_visitor_data(&self) -> Option<String> {
        if let Some((ref v, ts)) = *self.visitor_data.read().await {
            if ts.elapsed() < VISITOR_TTL && !v.is_empty() {
                return Some(v.clone());
            }
        }
        let resp = self
            .http
            .get("https://www.youtube.com/sw.js_data")
            .header("User-Agent", VISIONOS_UA)
            .send()
            .await
            .ok()?;
        let body = resp.text().await.ok()?;
        let vis = VISITOR_DATA_RE
            .captures(&body)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())?;
        *self.visitor_data.write().await = Some((vis.clone(), Instant::now()));
        Some(vis)
    }

    /// Resolves any track (Local File -> Offline Cache -> Exact ISRC / YTM -> InnerTube VISIONOS / yt-dlp)
    /// into a locally playable audio file path for pure-Rust `symphonia` decoding!
    pub async fn resolve_playable(
        &self,
        db: &Database,
        track: &Track,
        max_cache_mb: u64,
    ) -> Result<ResolvedAudioFile, String> {
        // Layer 1: Native Local Audio File (<5 ms)
        if let Some(local_p) = track.local_path() {
            let p = PathBuf::from(local_p);
            if p.exists() {
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("audio")
                    .to_uppercase();
                return Ok(ResolvedAudioFile {
                    path: p.clone(),
                    info: AudioSourceInfo {
                        codec: ext,
                        origin: "Local File".to_string(),
                        file_path: Some(p.display().to_string()),
                        ..Default::default()
                    },
                });
            }
            return Err(format!("Local file no longer exists: {}", p.display()));
        }

        // Layer 1B: Direct SoundCloud Track Resolution & Caching
        if track.source == "soundcloud" || track.id.starts_with("soundcloud:") {
            return self.resolve_soundcloud_playable(track, max_cache_mb).await;
        }

        // Layer 2: Match Spotify/YTM track -> YouTube Video ID
        let matched = self.match_track_to_ytm(db, track).await?;
        let vid = matched.ytm_video_id.clone();

        // Check Offline Disk Cache first (<15 ms, zero network!)
        if let Some(cached) = self.cached_file_for_video(&vid) {
            tracing::info!(
                "[Resolver] Offline cache HIT for '{}' -> {}",
                track.title,
                cached.display()
            );
            return Ok(ResolvedAudioFile {
                path: cached.clone(),
                info: AudioSourceInfo {
                    codec: cached
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("M4A")
                        .to_uppercase(),
                    origin: "Offline Cache".to_string(),
                    file_path: Some(cached.display().to_string()),
                    ytm_video_id: Some(vid),
                    matched_title: matched.matched_title,
                    matched_artist: matched.matched_artist,
                    ..Default::default()
                },
            });
        }

        // Gather YouTube authentication (1. Built-in YouTube Login -> 2. Manual Settings fallback)
        let ytm_auth = ytm::YtmAuth::load(db);
        let auto_cookies_path = ytm::yt_cookies_file_path();
        let manual_cookies_file = db
            .get_setting("yt_cookies_path")
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty());
        let manual_cookie_header = db
            .get_setting("yt_cookie_header")
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty());

        let effective_cookies_file: Option<String> = if auto_cookies_path.exists() {
            Some(auto_cookies_path.display().to_string())
        } else {
            manual_cookies_file
        };

        let effective_cookie_header: Option<String> = ytm_auth
            .as_ref()
            .map(|a| a.cookies.clone())
            .or(manual_cookie_header)
            .or_else(|| {
                effective_cookies_file
                    .as_deref()
                    .and_then(parse_netscape_cookies_to_header)
            });

        let effective_sapisid_auth: Option<String> = ytm_auth
            .as_ref()
            .map(|a| a.sapisid_hash_for_origin("https://www.youtube.com"))
            .or_else(|| {
                effective_cookie_header
                    .as_deref()
                    .and_then(extract_sapisid_from_header)
                    .map(|sid| {
                        ytm::YtmAuth {
                            cookies: String::new(),
                            sapisid: sid,
                        }
                        .sapisid_hash_for_origin("https://www.youtube.com")
                    })
            });

        let mut last_err = String::new();

        // Layer 3A: Ultra-fast Native Rust InnerTube VISIONOS 1.02
        match self
            .fetch_via_innertube_visionos(
                &vid,
                effective_cookie_header.as_deref(),
                effective_sapisid_auth.as_deref(),
            )
            .await
        {
            Ok((stream_url, ext, bitrate_kbps)) => {
                match self
                    .download_to_cache(
                        &vid,
                        &ext,
                        &stream_url,
                        VISIONOS_UA,
                        effective_cookie_header.as_deref(),
                    )
                    .await
                {
                    Ok(target) => {
                        self.prune_cache_if_needed(max_cache_mb);
                        return Ok(ResolvedAudioFile {
                            path: target.clone(),
                            info: AudioSourceInfo {
                                codec: ext.to_uppercase(),
                                bitrate_kbps,
                                origin: "ISRC -> YT Topic (VISIONOS)".to_string(),
                                file_path: Some(target.display().to_string()),
                                ytm_video_id: Some(vid),
                                matched_title: matched.matched_title,
                                matched_artist: matched.matched_artist,
                                ..Default::default()
                            },
                        });
                    }
                    Err(dl_err) => {
                        tracing::warn!(
                            "[Resolver] VISIONOS CDN download failed for {} ({dl_err}); falling through to ANDROID_VR / yt-dlp",
                            vid
                        );
                        last_err = dl_err;
                    }
                }
            }
            Err(e) => {
                tracing::warn!(
                    "[Resolver] InnerTube VISIONOS failed for {} ({e}); trying ANDROID_VR / yt-dlp",
                    vid
                );
                last_err = e;
            }
        }

        // Layer 3B: Native Rust InnerTube ANDROID_VR 1.65.10 (direct M4A stream, often bypasses VISIONOS 403!)
        match self
            .fetch_via_innertube_android_vr(
                &vid,
                effective_cookie_header.as_deref(),
                effective_sapisid_auth.as_deref(),
            )
            .await
        {
            Ok((stream_url, ext, bitrate_kbps)) => {
                match self
                    .download_to_cache(
                        &vid,
                        &ext,
                        &stream_url,
                        ANDROID_VR_UA,
                        effective_cookie_header.as_deref(),
                    )
                    .await
                {
                    Ok(target) => {
                        self.prune_cache_if_needed(max_cache_mb);
                        return Ok(ResolvedAudioFile {
                            path: target.clone(),
                            info: AudioSourceInfo {
                                codec: ext.to_uppercase(),
                                bitrate_kbps,
                                origin: "ISRC -> YT Topic (ANDROID_VR)".to_string(),
                                file_path: Some(target.display().to_string()),
                                ytm_video_id: Some(vid),
                                matched_title: matched.matched_title,
                                matched_artist: matched.matched_artist,
                                ..Default::default()
                            },
                        });
                    }
                    Err(dl_err) => {
                        tracing::warn!(
                            "[Resolver] ANDROID_VR CDN download failed for {} ({dl_err}); falling through to yt-dlp",
                            vid
                        );
                        last_err = dl_err;
                    }
                }
            }
            Err(e) => {
                tracing::warn!("[Resolver] InnerTube ANDROID_VR failed for {} ({e})", vid);
                if last_err.is_empty() {
                    last_err = e;
                }
            }
        }

        // Layer 3C: Bulletproof yt-dlp + Netscape cookies + Node.js JS runtime (deciphers all YouTube n-challenges & avoids 403!)
        if let Some(ytdlp) = self.ensure_yt_dlp().await {
            match self
                .download_via_yt_dlp(&ytdlp, &vid, effective_cookies_file.as_deref())
                .await
            {
                Ok(path) => {
                    self.prune_cache_if_needed(max_cache_mb);
                    return Ok(ResolvedAudioFile {
                        path: path.clone(),
                        info: AudioSourceInfo {
                            codec: path
                                .extension()
                                .and_then(|s| s.to_str())
                                .unwrap_or("M4A")
                                .to_uppercase(),
                            bitrate_kbps: 128,
                            origin: if effective_cookies_file.is_some() {
                                "YouTube Signed-In (yt-dlp)".to_string()
                            } else {
                                "YouTube (yt-dlp)".to_string()
                            },
                            file_path: Some(path.display().to_string()),
                            ytm_video_id: Some(vid),
                            matched_title: matched.matched_title,
                            matched_artist: matched.matched_artist,
                            ..Default::default()
                        },
                    });
                }
                Err(yt_err) => {
                    tracing::warn!("[Resolver] yt-dlp failed for {}: {}", vid, yt_err);
                    last_err = yt_err;
                }
            }
        }

        let err_lower = last_err.to_ascii_lowercase();
        if (err_lower.contains("sign in")
            || err_lower.contains("login_required")
            || err_lower.contains("bot")
            || err_lower.contains("403"))
            && effective_cookies_file.is_none()
            && effective_cookie_header.is_none()
        {
            return Err(
                "YouTube requires sign-in on this network (VPN anti-bot). Click 'Sign in YT' in the top bar!"
                    .to_string(),
            );
        }

        Err(last_err)
    }

    async fn fetch_via_innertube_visionos(
        &self,
        video_id: &str,
        cookie_header: Option<&str>,
        sapisid_auth: Option<&str>,
    ) -> Result<(String, String, u32), String> {
        let visitor = self.get_visitor_data().await;
        let body = json!({
            "context": {
                "client": {
                    "clientName": "VISIONOS",
                    "clientVersion": "1.02",
                    "deviceMake": "Apple",
                    "deviceModel": "RealityDevice17,1",
                    "userAgent": VISIONOS_UA,
                    "osName": "visionOS",
                    "osVersion": "26.5.23O471",
                    "hl": "en",
                    "timeZone": "UTC",
                    "utcOffsetMinutes": 0
                }
            },
            "videoId": video_id,
            "playbackContext": {
                "contentPlaybackContext": {
                    "html5Preference": "HTML5_PREF_WANTS"
                }
            },
            "contentCheckOk": true,
            "racyCheckOk": true
        });

        let mut req = self
            .http
            .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header("Content-Type", "application/json")
            .header("User-Agent", VISIONOS_UA)
            .header("X-Youtube-Client-Name", "101")
            .header("X-Youtube-Client-Version", "1.02")
            .header("Origin", "https://www.youtube.com")
            .header("Referer", "https://www.youtube.com/");

        if let Some(ref vis) = visitor {
            req = req.header("X-Goog-Visitor-Id", vis);
        }
        if let Some(ck) = cookie_header {
            req = req.header("Cookie", ck);
        }
        if let Some(auth) = sapisid_auth {
            req = req
                .header("Authorization", auth)
                .header("X-Origin", "https://www.youtube.com")
                .header("X-Goog-AuthUser", "0");
        }

        let resp = req
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("InnerTube VISIONOS network error: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("InnerTube VISIONOS HTTP {}", resp.status()));
        }

        let data: Value = resp
            .json()
            .await
            .map_err(|e| format!("InnerTube JSON error: {e}"))?;

        extract_best_m4a_format(&data)
    }

    async fn fetch_via_innertube_android_vr(
        &self,
        video_id: &str,
        cookie_header: Option<&str>,
        sapisid_auth: Option<&str>,
    ) -> Result<(String, String, u32), String> {
        let visitor = self.get_visitor_data().await;
        let body = json!({
            "context": {
                "client": {
                    "clientName": "ANDROID_VR",
                    "clientVersion": "1.65.10",
                    "deviceMake": "Oculus",
                    "deviceModel": "Quest 3",
                    "osName": "Android",
                    "osVersion": "12L",
                    "androidSdkVersion": 32,
                    "userAgent": ANDROID_VR_UA,
                    "hl": "en",
                    "gl": "US"
                }
            },
            "videoId": video_id,
            "contentCheckOk": true,
            "racyCheckOk": true
        });

        let mut req = self
            .http
            .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header("Content-Type", "application/json")
            .header("User-Agent", ANDROID_VR_UA)
            .header("X-Youtube-Client-Name", "28")
            .header("X-Youtube-Client-Version", "1.65.10")
            .header("Origin", "https://www.youtube.com");

        if let Some(ref vis) = visitor {
            req = req.header("X-Goog-Visitor-Id", vis);
        }
        if let Some(ck) = cookie_header {
            req = req.header("Cookie", ck);
        }
        if let Some(auth) = sapisid_auth {
            req = req
                .header("Authorization", auth)
                .header("X-Origin", "https://www.youtube.com")
                .header("X-Goog-AuthUser", "0");
        }

        let resp = req
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("InnerTube ANDROID_VR network error: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("InnerTube ANDROID_VR HTTP {}", resp.status()));
        }

        let data: Value = resp
            .json()
            .await
            .map_err(|e| format!("InnerTube JSON error: {e}"))?;

        extract_best_m4a_format(&data)
    }

    async fn download_to_cache(
        &self,
        video_id: &str,
        ext: &str,
        url: &str,
        ua: &str,
        cookie_header: Option<&str>,
    ) -> Result<PathBuf, String> {
        let final_path = self.cache_dir.join(format!("{video_id}.{ext}"));
        let part_path = self.cache_dir.join(format!("{video_id}.{ext}.part"));

        let mut req = self
            .http
            .get(url)
            .header("User-Agent", ua)
            .header("Origin", "https://www.youtube.com")
            .header("Referer", "https://www.youtube.com/")
            .header("Accept", "*/*");
        if let Some(ck) = cookie_header {
            req = req.header("Cookie", ck);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Stream download failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Stream CDN returned HTTP {}", resp.status()));
        }

        let mut file = tokio::fs::File::create(&part_path)
            .await
            .map_err(|e| format!("Cache file create error: {e}"))?;
        let mut stream = resp.bytes_stream();
        let mut total = 0u64;
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| format!("Stream read error: {e}"))?;
            file.write_all(&bytes)
                .await
                .map_err(|e| format!("Cache write error: {e}"))?;
            total += bytes.len() as u64;
        }
        file.flush().await.ok();
        drop(file);

        if total < 4096 {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err("Downloaded audio stream was empty".to_string());
        }

        let _ = tokio::fs::rename(&part_path, &final_path).await;
        tracing::info!(
            "[Resolver] Cached {} ({:.1} MB) -> {}",
            video_id,
            total as f64 / (1024.0 * 1024.0),
            final_path.display()
        );
        Ok(final_path)
    }

    async fn resolve_soundcloud_playable(
        &self,
        track: &Track,
        max_cache_mb: u64,
    ) -> Result<ResolvedAudioFile, String> {
        let raw_id = track.id.strip_prefix("soundcloud:").unwrap_or(&track.id);
        let clean_id: String = raw_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
        let cache_key = format!("sc_{clean_id}");

        if let Some(cached) = self.cached_file_for_video(&cache_key) {
            tracing::info!(
                "[Resolver] Offline SoundCloud cache HIT for '{}' -> {}",
                track.title,
                cached.display()
            );
            return Ok(ResolvedAudioFile {
                path: cached.clone(),
                info: AudioSourceInfo {
                    codec: cached
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("MP3")
                        .to_uppercase(),
                    origin: "SoundCloud (Cached)".to_string(),
                    file_path: Some(cached.display().to_string()),
                    matched_title: Some(track.title.clone()),
                    matched_artist: Some(track.artist.clone()),
                    ..Default::default()
                },
            });
        }

        let resolved = soundcloud::resolve_stream_detail(&self.http, &track.id).await?;
        let ext = if resolved.mime_type.contains("mp4") || resolved.mime_type.contains("aac") {
            "m4a"
        } else if resolved.mime_type.contains("ogg") {
            "ogg"
        } else {
            "mp3"
        };

        let target = if resolved.is_hls {
            self.download_hls_to_cache(&cache_key, ext, &resolved.url).await?
        } else {
            self.download_to_cache(&cache_key, ext, &resolved.url, BROWSER_UA, None).await?
        };

        self.prune_cache_if_needed(max_cache_mb);
        Ok(ResolvedAudioFile {
            path: target.clone(),
            info: AudioSourceInfo {
                codec: ext.to_uppercase(),
                bitrate_kbps: 128,
                origin: "SoundCloud".to_string(),
                file_path: Some(target.display().to_string()),
                matched_title: resolved.title.or_else(|| Some(track.title.clone())),
                matched_artist: resolved.artist.or_else(|| Some(track.artist.clone())),
                ..Default::default()
            },
        })
    }

    async fn download_hls_to_cache(
        &self,
        cache_key: &str,
        ext: &str,
        m3u8_url: &str,
    ) -> Result<PathBuf, String> {
        let final_path = self.cache_dir.join(format!("{cache_key}.{ext}"));
        let part_path = self.cache_dir.join(format!("{cache_key}.{ext}.part"));

        let m3u8_resp = self
            .http
            .get(m3u8_url)
            .header("User-Agent", BROWSER_UA)
            .send()
            .await
            .map_err(|e| format!("Failed to fetch SoundCloud HLS playlist: {e}"))?;
        if !m3u8_resp.status().is_success() {
            return Err(format!(
                "SoundCloud HLS playlist returned HTTP {}",
                m3u8_resp.status()
            ));
        }
        let m3u8_text = m3u8_resp
            .text()
            .await
            .map_err(|e| format!("Failed to read SoundCloud HLS playlist: {e}"))?;

        let mut segment_urls: Vec<String> = Vec::new();
        for line in m3u8_text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("#EXT-X-MAP:") {
                if let Some(uri_start) = rest.find("URI=\"") {
                    let after = &rest[uri_start + 5..];
                    if let Some(uri_end) = after.find('"') {
                        segment_urls.push(resolve_hls_segment_url(m3u8_url, &after[..uri_end]));
                    }
                }
                continue;
            }
            if trimmed.starts_with('#') {
                continue;
            }
            segment_urls.push(resolve_hls_segment_url(m3u8_url, trimmed));
        }

        if segment_urls.is_empty() {
            return Err("SoundCloud HLS playlist contained no media segments".to_string());
        }

        let mut file = tokio::fs::File::create(&part_path)
            .await
            .map_err(|e| format!("Failed to create HLS cache file: {e}"))?;

        for seg_url in segment_urls {
            let seg_resp = self
                .http
                .get(&seg_url)
                .header("User-Agent", BROWSER_UA)
                .send()
                .await
                .map_err(|e| format!("SoundCloud HLS segment fetch failed: {e}"))?;
            if !seg_resp.status().is_success() {
                drop(file);
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(format!(
                    "SoundCloud HLS segment returned HTTP {}",
                    seg_resp.status()
                ));
            }
            let bytes = seg_resp
                .bytes()
                .await
                .map_err(|e| format!("SoundCloud HLS segment read failed: {e}"))?;
            if let Err(e) = file.write_all(&bytes).await {
                drop(file);
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(format!("SoundCloud HLS cache write failed: {e}"));
            }
        }

        file.flush().await.ok();
        drop(file);
        let _ = tokio::fs::rename(&part_path, &final_path).await;
        Ok(final_path)
    }

    async fn download_via_yt_dlp(
        &self,
        yt_dlp: &Path,
        video_id: &str,
        cookies_file: Option<&str>,
    ) -> Result<PathBuf, String> {
        match self
            .download_via_yt_dlp_with_client(yt_dlp, video_id, cookies_file, None)
            .await
        {
            Ok(path) => Ok(path),
            Err(first_err) => {
                tracing::warn!(
                    "[Resolver] yt-dlp default client failed for {} ({}); retrying with player_client=tv,mweb,web",
                    video_id,
                    first_err
                );
                self.download_via_yt_dlp_with_client(
                    yt_dlp,
                    video_id,
                    cookies_file,
                    Some("tv,mweb,web"),
                )
                .await
                .map_err(|retry_err| format!("{first_err} | fallback: {retry_err}"))
            }
        }
    }

    pub async fn download_via_yt_dlp_with_client(
        &self,
        yt_dlp: &Path,
        video_id: &str,
        cookies_file: Option<&str>,
        player_client: Option<&str>,
    ) -> Result<PathBuf, String> {
        let out_path = self.cache_dir.join(format!("{video_id}.m4a"));
        let part_path = self.cache_dir.join(format!("{video_id}.dl.m4a"));
        let _ = std::fs::remove_file(&part_path);
        let url = format!("https://music.youtube.com/watch?v={video_id}");
        let mut cmd = tokio::process::Command::new(yt_dlp);
        cmd.arg("--no-playlist")
            .arg("--no-part")
            .arg("--force-overwrites")
            .arg("--force-ipv4")
            .arg("--js-runtimes")
            .arg(&self.node_runtime)
            .arg("--remote-components")
            .arg("ejs:github")
            .arg("-f")
            .arg("140/bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]/bestaudio")
            .arg("-o")
            .arg(&part_path)
            .arg("--no-warnings")
            .arg("--quiet");

        if let Some(client) = player_client {
            cmd.arg("--extractor-args")
                .arg(format!("youtube:player_client={client}"));
        }

        if let Some(ck) = cookies_file {
            if Path::new(ck).exists() {
                cmd.arg("--cookies").arg(ck);
            }
        }
        cmd.arg(&url)
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        {
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }

        let output = cmd
            .output()
            .await
            .map_err(|e| format!("Failed to spawn yt-dlp: {e}"))?;
        if !output.status.success() {
            let _ = std::fs::remove_file(&part_path);
            let err = String::from_utf8_lossy(&output.stderr);
            let cleaned = err
                .lines()
                .rev()
                .find(|l| l.contains("ERROR:"))
                .unwrap_or(err.trim());
            return Err(format!("yt-dlp: {}", cleaned.trim()));
        }
        if let Ok(meta) = std::fs::metadata(&part_path) {
            if meta.len() > 4096 {
                let _ = std::fs::rename(&part_path, &out_path);
                tracing::info!(
                    "[Resolver] Cached via yt-dlp {} ({:.1} MB, client={:?}) -> {}",
                    video_id,
                    meta.len() as f64 / 1_048_576.0,
                    player_client,
                    out_path.display()
                );
                return Ok(out_path);
            }
        }
        let _ = std::fs::remove_file(&part_path);
        Err("yt-dlp finished without writing audio file".to_string())
    }

    /// Exact Deezer ISRC -> Official YouTube Music `[Artist - Topic]` matcher + YTM search fallback.
    pub async fn match_track_to_ytm(
        &self,
        db: &Database,
        track: &Track,
    ) -> Result<AudioMatchRecord, String> {
        if let Ok(Some(saved)) = db.get_audio_match(&track.id) {
            let dur_mismatch = !saved.is_override
                && track.duration_ms > 0
                && saved.duration_ms > 0
                && (track.duration_ms - saved.duration_ms).abs() > 20_000;
            if !dur_mismatch {
                return Ok(saved);
            }
        }

        if let Some(ref vid) = track.ytm_video_id {
            if !vid.is_empty() {
                return Ok(AudioMatchRecord {
                    track_id: track.id.clone(),
                    ytm_video_id: vid.clone(),
                    matched_title: Some(track.title.clone()),
                    matched_artist: Some(track.artist.clone()),
                    duration_ms: track.duration_ms,
                    is_override: false,
                });
            }
        }

        let primary_artist = track
            .artist
            .split(',')
            .next()
            .unwrap_or(&track.artist)
            .trim();
        let cleaned_title = strip_title_extras(&track.title);

        if let Some(rec) = self
            .try_match_via_deezer_isrc(track, &cleaned_title, primary_artist)
            .await
        {
            let _ = db.save_audio_match(&rec);
            return Ok(rec);
        }

        // YTM studio search fallback
        let primary_query = format!("{cleaned_title} {primary_artist}");
        let mut candidates = ytm::ytm_search(db, &self.http, &primary_query, "songs")
            .await
            .unwrap_or_default();

        if candidates.is_empty() {
            let alt = format!("{primary_artist} {cleaned_title}");
            if let Ok(more) = ytm::ytm_search(db, &self.http, &alt, "all").await {
                candidates.extend(more);
            }
        }

        let best = candidates
            .into_iter()
            .enumerate()
            .filter(|(_, c)| c.ytm_video_id.is_some())
            .map(|(i, c)| (score_candidate(track, &c, i), c))
            .max_by(|(a, _), (b, _)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let Some((_, cand)) = best else {
            return Err(format!(
                "No YouTube Music audio match found for '{}' by '{}'",
                track.title, track.artist
            ));
        };

        let vid = cand
            .ytm_video_id
            .clone()
            .ok_or_else(|| "Candidate missing videoId".to_string())?;

        let rec = AudioMatchRecord {
            track_id: track.id.clone(),
            ytm_video_id: vid,
            matched_title: Some(cand.title),
            matched_artist: Some(cand.artist),
            duration_ms: cand.duration_ms,
            is_override: false,
        };
        let _ = db.save_audio_match(&rec);
        Ok(rec)
    }

    async fn try_match_via_deezer_isrc(
        &self,
        track: &Track,
        cleaned_title: &str,
        primary_artist: &str,
    ) -> Option<AudioMatchRecord> {
        let safe_title = cleaned_title.replace('"', " ").trim().to_string();
        let safe_artist = primary_artist.replace('"', " ").trim().to_string();
        if safe_title.is_empty() {
            return None;
        }
        let q = if !safe_artist.is_empty() {
            format!("track:\"{safe_title}\" artist:\"{safe_artist}\"")
        } else {
            format!("track:\"{safe_title}\"")
        };

        let mut cands = fetch_deezer_candidates(&self.http, &q).await;
        if cands.is_empty() {
            let fallback = format!("{safe_title} {safe_artist}");
            cands = fetch_deezer_candidates(&self.http, fallback.trim()).await;
        }

        let chosen = if track.duration_ms > 0 {
            cands
                .into_iter()
                .take(10)
                .filter(|c| c.duration_ms > 0 && c.duration_ms.abs_diff(track.duration_ms) <= 15_000)
                .min_by_key(|c| c.duration_ms.abs_diff(track.duration_ms))?
        } else {
            cands.into_iter().next()?
        };

        let isrc = match chosen.isrc {
            Some(ref s) if !s.is_empty() => s.clone(),
            _ => fetch_deezer_track_isrc(&self.http, chosen.id).await?,
        };

        let vid = search_ytm_by_isrc(&self.http, &isrc).await?;
        tracing::info!(
            "[ISRC] Exact official match '{}' ({}) -> {}",
            track.title,
            isrc,
            vid
        );

        Some(AudioMatchRecord {
            track_id: track.id.clone(),
            ytm_video_id: vid,
            matched_title: Some(if !chosen.title.is_empty() {
                chosen.title
            } else {
                track.title.clone()
            }),
            matched_artist: Some(if !chosen.artist.is_empty() {
                chosen.artist
            } else {
                track.artist.clone()
            }),
            duration_ms: if chosen.duration_ms > 0 {
                chosen.duration_ms
            } else {
                track.duration_ms
            },
            is_override: false,
        })
    }
}

// ─── Local Audio Files Scanner ────────────────────────────────────────────────

pub fn scan_local_folders(folders: &[String]) -> Vec<Track> {
    let mut tracks = Vec::new();
    let mut seen = HashSet::new();
    for folder in folders {
        let root = Path::new(folder);
        if !root.exists() {
            continue;
        }
        for entry in WalkDir::new(root)
            .max_depth(6)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() {
                continue;
            }
            if let Some(tr) = track_from_local_path(entry.path()) {
                if seen.insert(tr.id.clone()) {
                    tracks.push(tr);
                }
            }
        }
    }
    tracks.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    tracks
}

pub fn track_from_local_path(path: &Path) -> Option<Track> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "mp3" | "flac" | "m4a" | "aac" | "ogg" | "wav") {
        return None;
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown Track")
        .trim()
        .to_string();

    let (mut title, mut artist) = if let Some((a, t)) = stem.split_once(" - ") {
        (t.trim().to_string(), a.trim().to_string())
    } else {
        (stem.clone(), "Local Audio".to_string())
    };
    let mut album = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("Local Files")
        .to_string();
    let mut duration_ms = 0i64;
    let mut release_date: Option<String> = None;

    if let Ok(file) = std::fs::File::open(path) {
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        hint.with_extension(&ext);
        if let Ok(mut probed) = symphonia::default::get_probe().format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        ) {
            if let Some(tr) = probed.format.default_track() {
                if let (Some(n_frames), Some(tb)) = (tr.codec_params.n_frames, tr.codec_params.time_base) {
                    let time = tb.calc_time(n_frames);
                    duration_ms = (time.seconds as i64) * 1000 + (time.frac * 1000.0) as i64;
                }
            }
            let mut apply_rev = |rev: &symphonia::core::meta::MetadataRevision| {
                for tag in rev.tags() {
                    let val = tag.value.to_string();
                    if val.trim().is_empty() {
                        continue;
                    }
                    match tag.std_key {
                        Some(StandardTagKey::TrackTitle) => title = val.trim().to_string(),
                        Some(StandardTagKey::Artist) | Some(StandardTagKey::AlbumArtist) => {
                            artist = val.trim().to_string()
                        }
                        Some(StandardTagKey::Album) => album = val.trim().to_string(),
                        Some(StandardTagKey::Date) => release_date = Some(val.trim().to_string()),
                        _ => {}
                    }
                }
            };
            if let Some(meta) = probed.metadata.get() {
                if let Some(rev) = meta.current() {
                    apply_rev(rev);
                }
            }
            if let Some(rev) = probed.format.metadata().current() {
                apply_rev(rev);
            }
        }
    }

    Some(Track {
        id: format!("local:{}", path.display()),
        source: "local".to_string(),
        title,
        artist,
        album,
        album_id: None,
        duration_ms,
        artwork_url: String::new(),
        release_date,
        added_at: None,
        ytm_video_id: None,
        spotify_id: None,
        is_explicit: false,
        play_count_text: Some(ext.to_uppercase()),
    })
}

// ─── Helpers ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
struct DeezerCandidate {
    id: u64,
    title: String,
    artist: String,
    duration_ms: i64,
    isrc: Option<String>,
}

async fn fetch_deezer_candidates(http: &Client, query: &str) -> Vec<DeezerCandidate> {
    let url = format!(
        "https://api.deezer.com/search?q={}&limit=10",
        urlencoding::encode(query)
    );
    let Ok(resp) = http.get(&url).header("User-Agent", BROWSER_UA).send().await else {
        return Vec::new();
    };
    let Ok(data) = resp.json::<Value>().await else {
        return Vec::new();
    };
    let Some(arr) = data.get("data").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_u64()?;
            let title = item.get("title")?.as_str().unwrap_or("").to_string();
            let artist = item
                .pointer("/artist/name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let dur_s = item.get("duration").and_then(|v| v.as_i64()).unwrap_or(0);
            let isrc = item
                .get("isrc")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            Some(DeezerCandidate {
                id,
                title,
                artist,
                duration_ms: dur_s * 1000,
                isrc,
            })
        })
        .collect()
}

async fn fetch_deezer_track_isrc(http: &Client, id: u64) -> Option<String> {
    let url = format!("https://api.deezer.com/track/{id}");
    let resp = http.get(&url).header("User-Agent", BROWSER_UA).send().await.ok()?;
    let data: Value = resp.json().await.ok()?;
    data.get("isrc")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

async fn search_ytm_by_isrc(http: &Client, isrc: &str) -> Option<String> {
    let body = json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": "1.20250101.01.00",
                "hl": "en",
                "gl": "US"
            }
        },
        "query": format!("\"{isrc}\""),
        "params": "EgWKAQIIAWoMEAMQBBAJEAoQBRAV"
    });
    let resp = http
        .post("https://music.youtube.com/youtubei/v1/search?prettyPrint=false")
        .header("User-Agent", BROWSER_UA)
        .header("Origin", "https://music.youtube.com")
        .json(&body)
        .send()
        .await
        .ok()?;
    let text = resp.text().await.ok()?;
    VIDEO_ID_RE
        .captures(&text)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

fn strip_title_extras(title: &str) -> String {
    let s = PAREN_STRIP_RE.replace_all(title, "");
    let s = s.trim();
    if s.is_empty() {
        title.trim().to_string()
    } else {
        s.to_string()
    }
}

fn normalize_str(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn score_candidate(target: &Track, cand: &Track, rank: usize) -> f64 {
    let t_title = normalize_str(&strip_title_extras(&target.title));
    let c_title = normalize_str(&strip_title_extras(&cand.title));
    let t_artist = normalize_str(&target.artist);
    let c_artist = normalize_str(&cand.artist);

    let mut score = 80.0 - (rank as f64 * 2.5);
    if t_title == c_title {
        score += 60.0;
    } else if c_title.contains(&t_title) || t_title.contains(&c_title) {
        score += 30.0;
    }
    if !t_artist.is_empty() && (c_artist.contains(&t_artist) || t_artist.contains(&c_artist)) {
        score += 35.0;
    }
    if target.duration_ms > 0 && cand.duration_ms > 0 {
        let diff_s = (target.duration_ms - cand.duration_ms).abs() as f64 / 1000.0;
        if diff_s <= 5.0 {
            score += 25.0;
        } else if diff_s <= 15.0 {
            score += 10.0;
        } else {
            score -= diff_s.min(60.0) * 1.5;
        }
    }
    let tl = target.title.to_lowercase();
    let cl = cand.title.to_lowercase();
    for kw in VARIANT_KEYWORDS {
        if cl.contains(kw) && !tl.contains(kw) {
            score -= 45.0;
        }
    }
    score
}

fn extract_best_m4a_format(data: &Value) -> Result<(String, String, u32), String> {
    let status = data
        .pointer("/playabilityStatus/status")
        .and_then(|v| v.as_str())
        .unwrap_or("UNKNOWN");
    if status != "OK" {
        let reason = data
            .pointer("/playabilityStatus/reason")
            .and_then(|v| v.as_str())
            .unwrap_or("not playable");
        return Err(format!("YouTube playability={status}: {reason}"));
    }

    let formats = data
        .pointer("/streamingData/adaptiveFormats")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Missing adaptiveFormats".to_string())?;

    let mut best: Option<(u8, i64, String, String)> = None;
    for fmt in formats {
        let Some(raw_mime) = fmt.get("mimeType").and_then(|v| v.as_str()) else {
            continue;
        };
        if !raw_mime.starts_with("audio/") {
            continue;
        }
        let Some(url) = fmt
            .get("url")
            .and_then(|v| v.as_str())
            .filter(|u| u.starts_with("http"))
        else {
            continue;
        };
        let clean_mime = raw_mime.split(';').next().unwrap_or("").trim();
        let itag = fmt.get("itag").and_then(|v| v.as_u64()).unwrap_or(0);
        let tier: u8 = if itag == 141 || itag == 140 {
            4
        } else if clean_mime == "audio/mp4" {
            3
        } else if clean_mime == "audio/mpeg" {
            2
        } else {
            continue;
        };
        let bitrate = fmt.get("bitrate").and_then(|v| v.as_i64()).unwrap_or(0);
        let ext = if clean_mime == "audio/mpeg" {
            "mp3".to_string()
        } else {
            "m4a".to_string()
        };
        let replace = match &best {
            None => true,
            Some((bt, bbr, _, _)) => tier > *bt || (tier == *bt && bitrate > *bbr),
        };
        if replace {
            best = Some((tier, bitrate, url.to_string(), ext));
        }
    }

    let (_, br, url, ext) = best.ok_or_else(|| "No M4A/AAC audio stream returned".to_string())?;
    Ok((url, ext, (br / 1000).max(96) as u32))
}

fn extract_sapisid_from_header(cookie_header: &str) -> Option<String> {
    for part in cookie_header.split(';') {
        if let Some((k, v)) = part.trim().split_once('=') {
            let key = k.trim();
            if key == "SAPISID" || key == "__Secure-3PAPISID" {
                let val = v.trim();
                if !val.is_empty() {
                    return Some(val.to_string());
                }
            }
        }
    }
    None
}

fn parse_netscape_cookies_to_header(path: &str) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    let mut pairs = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = trimmed.split('\t').collect();
        if cols.len() >= 7 {
            let domain = cols[0];
            if domain.contains("youtube.com") || domain.contains("google.com") {
                pairs.push(format!("{}={}", cols[5], cols[6]));
            }
        }
    }
    if pairs.is_empty() {
        None
    } else {
        Some(pairs.join("; "))
    }
}

fn resolve_hls_segment_url(playlist_url: &str, segment: &str) -> String {
    if segment.starts_with("http://") || segment.starts_with("https://") {
        return segment.to_string();
    }
    if segment.starts_with('/') {
        if let Some(scheme_end) = playlist_url.find("://") {
            let after_scheme = &playlist_url[scheme_end + 3..];
            if let Some(path_start) = after_scheme.find('/') {
                let origin = &playlist_url[..scheme_end + 3 + path_start];
                return format!("{origin}{segment}");
            }
        }
    }
    if let Some(last_slash) = playlist_url.rfind('/') {
        format!("{}/{}", &playlist_url[..last_slash], segment)
    } else {
        segment.to_string()
    }
}

pub fn find_node_runtime() -> String {
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in ["node.exe", "node"] {
                let p = dir.join(name);
                if p.is_file() {
                    return format!("node:{}", p.display());
                }
            }
        }
    }
    let mut candidates = vec![
        PathBuf::from(r"C:\Program Files\nodejs\node.exe"),
        PathBuf::from(r"C:\Program Files (x86)\nodejs\node.exe"),
    ];
    if let Some(local) = dirs::data_local_dir() {
        candidates.push(local.join("Programs").join("nodejs").join("node.exe"));
    }
    for c in candidates {
        if c.is_file() {
            return format!("node:{}", c.display());
        }
    }
    "node".to_string()
}

pub fn find_yt_dlp() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("yt-dlp.exe"));
            candidates.push(dir.join("yt-dlp-x86_64-pc-windows-msvc.exe"));
            candidates.push(dir.join("binaries").join("yt-dlp-x86_64-pc-windows-msvc.exe"));
            candidates.push(dir.join("binaries").join("yt-dlp.exe"));
            candidates.push(
                dir.join("src-tauri")
                    .join("binaries")
                    .join("yt-dlp-x86_64-pc-windows-msvc.exe"),
            );
            candidates.push(dir.join("src-tauri").join("binaries").join("yt-dlp.exe"));
            candidates.push(dir.join("yt-dlp"));
            if let Some(parent) = dir.parent() {
                candidates.push(
                    parent
                        .join("aether-player")
                        .join("src-tauri")
                        .join("binaries")
                        .join("yt-dlp-x86_64-pc-windows-msvc.exe"),
                );
            }
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(
        manifest_dir
            .join("binaries")
            .join("yt-dlp-x86_64-pc-windows-msvc.exe"),
    );
    candidates.push(manifest_dir.join("binaries").join("yt-dlp.exe"));
    candidates.push(manifest_dir.join("binaries").join("yt-dlp"));
    candidates.push(PathBuf::from("binaries/yt-dlp-x86_64-pc-windows-msvc.exe"));
    candidates.push(PathBuf::from("binaries/yt-dlp.exe"));
    candidates.push(PathBuf::from("src-tauri/binaries/yt-dlp-x86_64-pc-windows-msvc.exe"));
    candidates.push(app_cache_dir().join("bin").join("yt-dlp.exe"));
    if let Some(local) = dirs::data_local_dir() {
        candidates.push(
            local
                .join("Programs")
                .join("Aether")
                .join("binaries")
                .join("yt-dlp.exe"),
        );
        candidates.push(local.join("Programs").join("Aether").join("yt-dlp.exe"));
    }
    for c in candidates {
        if c.is_file() {
            return Some(c);
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in ["yt-dlp.exe", "yt-dlp"] {
                let p = dir.join(name);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}
