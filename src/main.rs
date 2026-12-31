#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod auth_window;
mod covers;
mod db;
mod dev_style;
mod discord;
mod lyrics;
mod models;
mod resolver;
mod scenes;
mod soundcloud;
mod spotify;
mod state;
mod themes;
mod ui;
mod ytm;

use rust_glass::prelude::*;
use tracing_subscriber::EnvFilter;

use crate::state::AetherApp;

struct AetherHost {
    app: AetherApp,
}

impl App for AetherHost {
    fn setup(&mut self, ctx: &mut Context) {
        self.app.covers.init_placeholder(ctx);
        let pal = self
            .app
            .glass
            .apply_to_context(ctx, self.app.dynamic_accent);
        self.app.current_palette = pal;
        self.app.startup_async(ctx);
        tracing::info!(
            "[AetherGPU] First frame ready — {} playlists, {} liked songs, connected={}",
            self.app.playlists.len(),
            self.app.favorites.len(),
            self.app.spotify_status.connected
        );
    }

    fn images_lost(&mut self, ctx: &mut Context) {
        self.app.covers.reupload_all(ctx);
    }

    fn update(&mut self, ctx: &mut Context, info: &FrameInfo) {
        ui::render_app(&mut self.app, ctx, info);
    }

    fn file_dropped(&mut self, ctx: &mut Context, path: &std::path::Path) {
        self.app.handle_dropped_file(ctx, path);
    }

    fn close_requested(&mut self, _ctx: &mut Context) -> bool {
        self.app.record_active_play_if_eligible();
        self.app.save_glass_prefs();
        true
    }
}

/// Generates a crisp 64x64 Liquid Glass glowing "A" icon procedurally in RGBA for the window & taskbar.
fn build_app_icon() -> rust_glass::WindowIcon {
    let (w, h) = (64u32, 64u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let fx = (x as f32 + 0.5) / w as f32;
            let fy = (y as f32 + 0.5) / h as f32;
            // Squircle mask
            let dx = (fx - 0.5).abs() * 2.0;
            let dy = (fy - 0.5).abs() * 2.0;
            let d = (dx.powf(4.0) + dy.powf(4.0)).powf(0.25);
            let idx = ((y * w + x) * 4) as usize;
            if d > 0.96 {
                continue;
            }
            let edge_aa = ((0.96 - d) * 24.0).clamp(0.0, 1.0);
            // Deep violet-cyan gradient background
            let mut r = 20.0 + fx * 38.0 + (1.0 - fy) * 32.0;
            let mut g = 18.0 + fx * 54.0 + fy * 16.0;
            let mut b = 52.0 + (1.0 - fx) * 85.0 + fy * 45.0;

            // Stylized glowing "A" strokes
            let ax = (fx - 0.5).abs();
            let left_leg = (ax - (fy - 0.22) * 0.44).abs();
            let in_leg = fy >= 0.22 && fy <= 0.78 && left_leg < 0.068;
            let in_bar = fy >= 0.54 && fy <= 0.63 && ax < 0.17;
            if in_leg || in_bar {
                r = 220.0 + fx * 35.0;
                g = 238.0;
                b = 255.0;
            }
            rgba[idx] = r.clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = g.clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = b.clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = (255.0 * edge_aa) as u8;
        }
    }
    rust_glass::WindowIcon { width: w, height: h, rgba }
}

fn main() -> Result<(), String> {
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("aether_gpu=info,warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_target(false)
        .try_init();

    tracing::info!("[AetherGPU] Launching 100% Pure-Rust Liquid Glass GPU Engine");

    let app = AetherApp::new()?;
    let options = Options {
        title: "Aether".into(),
        size: (1320.0, 820.0),
        min_size: Some((860.0, 560.0)),
        vsync: true,
        low_power: true,
        visible: true,
        icon: Some(build_app_icon()),
        title_bar_follows_theme: true,
        title_bar_colors: Some([Color::hex(0x11111B), Color::hex(0x0D0A1A)]),
    };

    run(options, AetherHost { app })
}
