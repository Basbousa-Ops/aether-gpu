//! Live-editable Dev Mode & hot-reloadable `dev_style.json` for instant UI iteration
//! without recompiling Rust. Toggle the in-app inspector with `F12` (or `Ctrl+Shift+D`).

use std::path::PathBuf;
use std::time::{Instant, SystemTime};

use rust_glass::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DevStyle {
    // Shell & Layout
    pub margin: f32,
    pub sidebar_width: f32,
    pub sidebar_title: String,
    pub sidebar_title_size: f32,
    pub toolbar_height: f32,
    pub toolbar_boxed: bool,
    pub toolbar_spacing: f32,
    pub dock_height: f32,

    // Glass & Surface Tints
    pub panel_tint_hex: u32,
    pub panel_tint_alpha: f32,
    pub panel_tint_follow: f32,
    pub regular_tint_hex: u32,
    pub regular_tint_alpha: f32,
    pub accent_override_hex: Option<u32>,

    // Home Hero Banner
    pub hero_height: f32,
    pub hero_radius: f32,
    pub hero_bg_left_hex: u32,
    pub hero_bg_right_hex: u32,
    pub hero_bg_alpha: f32,
    pub hero_art_size: f32,
    pub hero_greeting_size: f32,
    pub hero_title_size: f32,
    pub hero_show_wave: bool,

    // Home Stats Strip & Cards
    pub stats_height: f32,
    pub stats_radius: f32,
    pub stats_bg_alpha: f32,
    pub card_radius: f32,
    pub card_bg_alpha: f32,
    pub card_stroke_alpha: f32,
}

impl Default for DevStyle {
    fn default() -> Self {
        Self {
            margin: 12.0,
            sidebar_width: 248.0,
            sidebar_title: "Aether".to_string(),
            sidebar_title_size: 17.0,
            toolbar_height: 48.0,
            toolbar_boxed: false,
            toolbar_spacing: 8.0,
            dock_height: 80.0,

            panel_tint_hex: 0x15131B,
            panel_tint_alpha: 0.58,
            panel_tint_follow: 0.20,
            regular_tint_hex: 0x1A1822,
            regular_tint_alpha: 0.54,
            accent_override_hex: None,

            hero_height: 216.0,
            hero_radius: 24.0,
            hero_bg_left_hex: 0x1D1720,
            hero_bg_right_hex: 0x281B24,
            hero_bg_alpha: 0.86,
            hero_art_size: 138.0,
            hero_greeting_size: 34.0,
            hero_title_size: 19.0,
            hero_show_wave: true,

            stats_height: 72.0,
            stats_radius: 18.0,
            stats_bg_alpha: 0.05,
            card_radius: 16.0,
            card_bg_alpha: 0.05,
            card_stroke_alpha: 0.07,
        }
    }
}

pub struct DevStyleWatcher {
    pub path: PathBuf,
    pub last_modified: Option<SystemTime>,
    pub last_poll: Instant,
    pub reload_count: u32,
    pub last_error: Option<String>,
}

impl DevStyleWatcher {
    pub fn new() -> (Self, DevStyle) {
        let path = Self::resolve_path();
        let mut style = DevStyle::default();
        let mut last_modified = None;
        let mut last_error = None;

        if path.exists() {
            match std::fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str::<DevStyle>(&s).ok())
            {
                Some(loaded) => {
                    style = loaded;
                    last_modified = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
                }
                None => {
                    last_error = Some("Invalid dev_style.json — using defaults".into());
                }
            }
        } else {
            let _ = Self::write_file(&path, &style);
            last_modified = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        }

        (
            Self {
                path,
                last_modified,
                last_poll: Instant::now(),
                reload_count: 0,
                last_error,
            },
            style,
        )
    }

    fn resolve_path() -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                return dir.join("dev_style.json");
            }
        }
        PathBuf::from("dev_style.json")
    }

    pub fn write_file(path: &PathBuf, style: &DevStyle) -> Result<(), String> {
        let json = serde_json::to_string_pretty(style).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    pub fn save(&mut self, style: &DevStyle) -> Result<(), String> {
        Self::write_file(&self.path, style)?;
        self.last_modified = std::fs::metadata(&self.path).ok().and_then(|m| m.modified().ok());
        self.last_error = None;
        Ok(())
    }

    /// Polls `dev_style.json` every 250ms and hot-reloads if modified on disk.
    pub fn poll(&mut self, style: &mut DevStyle) -> bool {
        if self.last_poll.elapsed().as_millis() < 250 {
            return false;
        }
        self.last_poll = Instant::now();
        let Ok(meta) = std::fs::metadata(&self.path) else {
            return false;
        };
        let Ok(mtime) = meta.modified() else {
            return false;
        };
        if self.last_modified == Some(mtime) {
            return false;
        }
        self.last_modified = Some(mtime);
        match std::fs::read_to_string(&self.path) {
            Ok(text) => match serde_json::from_str::<DevStyle>(&text) {
                Ok(parsed) => {
                    *style = parsed;
                    self.reload_count += 1;
                    self.last_error = None;
                    tracing::info!("[DevMode] Hot-reloaded dev_style.json (#{})", self.reload_count);
                    true
                }
                Err(e) => {
                    self.last_error = Some(format!("JSON parse error: {e}"));
                    false
                }
            },
            Err(e) => {
                self.last_error = Some(format!("Read error: {e}"));
                false
            }
        }
    }
}

/// Floating F12 Dev Mode Inspector Overlay
pub fn render_dev_inspector(
    style: &mut DevStyle,
    watcher: &mut DevStyleWatcher,
    glass: &mut crate::themes::GlassConfig,
    open: &mut bool,
    ctx: &mut Context,
    info: &FrameInfo,
) {
    if !*open {
        return;
    }

    let screen = ctx.screen;
    let w = 320.0;
    let h = (screen.height() - 40.0).min(680.0);
    let panel_rect = rect(screen.max.x - w - 16.0, 20.0, w, h);

    Panel::new("dev_inspector", panel_rect)
        .corner(20.0)
        .padding(14.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.styled_text("DEV INSPECTOR (F12)", TextStyle::new(13.0).weight(Weight::Heavy), Color::WHITE);
                ui.spacer();
                if ui.add(Button::icon_only(Icon::Close).plain().small()).clicked() {
                    *open = false;
                }
            });
            ui.caption(&format!(
                "Hot-reloads: {} • {:.1}ms/frame",
                watcher.reload_count,
                info.interval_ms
            ));
            if let Some(ref err) = watcher.last_error {
                ui.styled_text(err, TextStyle::new(11.0), Color::RED);
            }
            ui.space(4.0);

            ui.horizontal(|ui| {
                if ui.add(Button::new("Save JSON").prominent().small()).clicked() {
                    let _ = watcher.save(style);
                }
                if ui.add(Button::new("Reset").small()).clicked() {
                    *style = DevStyle::default();
                    let _ = watcher.save(style);
                }
            });

            ui.separator();

            ScrollArea::new().id("dev_scroll").show(ui, |ui| {
                ui.spacing = 6.0;

                ui.caption("SHELL & TOP BAR");
                ui.horizontal(|ui| {
                    ui.label("Boxed Top Bar");
                    ui.spacer();
                    ui.add(Toggle::new(&mut style.toolbar_boxed));
                });
                ui.horizontal(|ui| {
                    ui.label(&format!("Margin: {:.0}", style.margin));
                    ui.add(Slider::new(&mut style.margin, 4.0..=28.0));
                });
                ui.horizontal(|ui| {
                    ui.label(&format!("Sidebar W: {:.0}", style.sidebar_width));
                    ui.add(Slider::new(&mut style.sidebar_width, 190.0..=320.0));
                });
                ui.horizontal(|ui| {
                    ui.label(&format!("Dock H: {:.0}", style.dock_height));
                    ui.add(Slider::new(&mut style.dock_height, 64.0..=104.0));
                });

                ui.separator();
                ui.caption("GLASS & SURFACE TINT");
                ui.horizontal(|ui| {
                    ui.label(&format!("Panel Alpha: {:.2}", style.panel_tint_alpha));
                    ui.add(Slider::new(&mut style.panel_tint_alpha, 0.05..=0.95));
                });
                ui.horizontal(|ui| {
                    ui.label(&format!("Tint Follow: {:.2}", style.panel_tint_follow));
                    ui.add(Slider::new(&mut style.panel_tint_follow, 0.0..=1.0));
                });
                ui.horizontal(|ui| {
                    ui.label(&format!("Glass Blur: {:.0}", glass.blur));
                    ui.add(Slider::new(&mut glass.blur, 0.0..=28.0));
                });
                ui.horizontal(|ui| {
                    ui.label(&format!("Corner Radius: {:.0}", glass.corner_radius));
                    ui.add(Slider::new(&mut glass.corner_radius, 8.0..=32.0));
                });

                ui.separator();
                ui.caption("HOME HERO BANNER");
                ui.horizontal(|ui| {
                    ui.label("Show Audio Wave");
                    ui.spacer();
                    ui.add(Toggle::new(&mut style.hero_show_wave));
                });
                ui.horizontal(|ui| {
                    ui.label(&format!("Hero H: {:.0}", style.hero_height));
                    ui.add(Slider::new(&mut style.hero_height, 140.0..=300.0));
                });
                ui.horizontal(|ui| {
                    ui.label(&format!("Hero Alpha: {:.2}", style.hero_bg_alpha));
                    ui.add(Slider::new(&mut style.hero_bg_alpha, 0.1..=1.0));
                });
                ui.horizontal(|ui| {
                    ui.label(&format!("Art Size: {:.0}", style.hero_art_size));
                    ui.add(Slider::new(&mut style.hero_art_size, 80.0..=180.0));
                });
                ui.horizontal(|ui| {
                    ui.label(&format!("Greeting Pt: {:.0}", style.hero_greeting_size));
                    ui.add(Slider::new(&mut style.hero_greeting_size, 20.0..=44.0));
                });

                ui.separator();
                ui.caption("STATS & CARDS");
                ui.horizontal(|ui| {
                    ui.label(&format!("Stats H: {:.0}", style.stats_height));
                    ui.add(Slider::new(&mut style.stats_height, 52.0..=110.0));
                });
                ui.horizontal(|ui| {
                    ui.label(&format!("Card Alpha: {:.2}", style.card_bg_alpha));
                    ui.add(Slider::new(&mut style.card_bg_alpha, 0.01..=0.35));
                });
                ui.horizontal(|ui| {
                    ui.label(&format!("Card Radius: {:.0}", style.card_radius));
                    ui.add(Slider::new(&mut style.card_radius, 8.0..=28.0));
                });
            });
        });
}
