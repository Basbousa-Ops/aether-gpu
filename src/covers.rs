//! Async artwork fetcher, disk cache, GPU texture manager, and dominant album accent extractor.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use image::imageops::FilterType;
use reqwest::Client;
use rust_glass::prelude::*;
use sha1::{Digest, Sha1};

use crate::db::app_cache_dir;

const MAX_COVER_DIM: u32 = 256;
const MAX_UPLOADED_COVERS: usize = 240;

pub struct DecodedCover {
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub accent: Color,
}

pub struct CoverCache {
    http: Client,
    runtime: tokio::runtime::Handle,
    cache_dir: PathBuf,
    tx: Sender<DecodedCover>,
    rx: Receiver<DecodedCover>,
    pending: HashSet<String>,
    images: HashMap<String, (ImageId, Color)>,
    raw_store: HashMap<String, (u32, u32, Vec<u8>, Color)>,
    lru_order: Vec<String>,
    placeholder: ImageId,
}

impl CoverCache {
    pub fn new(http: Client, runtime: tokio::runtime::Handle) -> Self {
        let cache_dir = app_cache_dir().join("covers");
        let _ = std::fs::create_dir_all(&cache_dir);
        let (tx, rx) = mpsc::channel();
        Self {
            http,
            runtime,
            cache_dir,
            tx,
            rx,
            pending: HashSet::new(),
            images: HashMap::new(),
            raw_store: HashMap::new(),
            lru_order: Vec::new(),
            placeholder: ImageId::default(),
        }
    }

    pub fn init_placeholder(&mut self, ctx: &mut Context) {
        let (w, h) = (64u32, 64u32);
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let fx = x as f32 / w as f32;
                let fy = y as f32 / h as f32;
                let r = (34.0 + fx * 38.0 + fy * 18.0) as u8;
                let g = (26.0 + fy * 28.0) as u8;
                let b = (62.0 + (1.0 - fx) * 44.0 + fy * 24.0) as u8;
                rgba.extend_from_slice(&[r, g, b, 255]);
            }
        }
        self.placeholder = ctx.add_image(w, h, rgba);
    }

    pub fn reupload_all(&mut self, ctx: &mut Context) {
        self.init_placeholder(ctx);
        self.images.clear();
        for (url, (w, h, rgba, accent)) in &self.raw_store {
            let id = ctx.add_image(*w, *h, rgba.clone());
            self.images.insert(url.clone(), (id, *accent));
        }
    }

    pub fn poll_uploads(&mut self, ctx: &mut Context) -> bool {
        let mut uploaded = false;
        while let Ok(cover) = self.rx.try_recv() {
            self.pending.remove(&cover.url);
            // Evict oldest textures if above cap to keep GPU VRAM minimal (~40 MB)
            while self.lru_order.len() >= MAX_UPLOADED_COVERS {
                let oldest = self.lru_order.remove(0);
                if let Some((old_id, _)) = self.images.remove(&oldest) {
                    ctx.remove_image(old_id);
                }
                self.raw_store.remove(&oldest);
            }
            let id = ctx.add_image(cover.width, cover.height, cover.rgba.clone());
            self.images.insert(cover.url.clone(), (id, cover.accent));
            self.raw_store.insert(
                cover.url.clone(),
                (cover.width, cover.height, cover.rgba, cover.accent),
            );
            self.lru_order.push(cover.url);
            uploaded = true;
        }
        if uploaded {
            ctx.request_repaint();
        }
        uploaded
    }

    pub fn get_or_request(&mut self, ctx: &Context, url: &str) -> ImageId {
        if url.trim().is_empty() || !url.starts_with("http") {
            return self.placeholder;
        }
        if let Some((id, _)) = self.images.get(url) {
            return *id;
        }
        if self.pending.insert(url.to_string()) {
            let url_owned = url.to_string();
            let http = self.http.clone();
            let cache_dir = self.cache_dir.clone();
            let tx = self.tx.clone();
            let waker = ctx.waker();
            self.runtime.spawn(async move {
                if let Some(decoded) = fetch_and_decode(&http, &cache_dir, &url_owned).await {
                    let _ = tx.send(decoded);
                    if let Some(w) = waker {
                        w.wake();
                    }
                }
            });
        }
        self.placeholder
    }

    pub fn accent_for(&self, url: &str) -> Option<Color> {
        self.images.get(url).map(|(_, c)| *c)
    }
}

async fn fetch_and_decode(http: &Client, cache_dir: &PathBuf, url: &str) -> Option<DecodedCover> {
    let mut hasher = Sha1::new();
    hasher.update(url.as_bytes());
    let key: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let disk_path = cache_dir.join(format!("{key}.img"));

    let bytes = if let Ok(data) = tokio::fs::read(&disk_path).await {
        data
    } else {
        let resp = http
            .get(url)
            .header(
                "User-Agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
            )
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let b = resp.bytes().await.ok()?.to_vec();
        let _ = tokio::fs::write(&disk_path, &b).await;
        b
    };

    tokio::task::spawn_blocking(move || {
        let img = image::load_from_memory(&bytes).ok()?;
        let resized = if img.width() > MAX_COVER_DIM || img.height() > MAX_COVER_DIM {
            img.resize(MAX_COVER_DIM, MAX_COVER_DIM, FilterType::Triangle)
        } else {
            img
        };
        let rgba_img = resized.to_rgba8();
        let (w, h) = rgba_img.dimensions();
        let raw = rgba_img.into_raw();
        let accent = extract_dominant_accent(&raw);
        Some(DecodedCover {
            url: String::new(),
            width: w,
            height: h,
            rgba: raw,
            accent,
        })
    })
    .await
    .ok()
    .flatten()
    .map(|mut d| {
        d.url = url.to_string();
        d
    })
}

/// Extracts a rich vibrant accent color from RGBA pixels for the `"From the song"` dynamic theme.
fn extract_dominant_accent(rgba: &[u8]) -> Color {
    let mut best_r = 0.72f32;
    let mut best_g = 0.64f32;
    let mut best_b = 1.0f32;
    let mut best_score = 0.0f32;

    for px in rgba.chunks_exact(4).step_by(19) {
        let r = px[0] as f32 / 255.0;
        let g = px[1] as f32 / 255.0;
        let b = px[2] as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let sat = if max > 0.01 { (max - min) / max } else { 0.0 };
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        if !(0.18..=0.88).contains(&luma) {
            continue;
        }
        let score = sat * sat * (1.0 - (luma - 0.55).abs());
        if score > best_score {
            best_score = score;
            best_r = r;
            best_g = g;
            best_b = b;
        }
    }

    let c = Color::rgb(best_r, best_g, best_b);
    let (h, s, v) = c.to_hsv();
    Color::from_hsv(h, s.clamp(0.42, 0.82), v.clamp(0.68, 0.96))
}
