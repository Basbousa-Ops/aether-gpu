//! 16+ Overglow-inspired Liquid Glass Color Palettes + Live Glass Sliders + Custom JSON Theme Support.

use rust_glass::prelude::*;
use serde::{Deserialize, Serialize};

use crate::db::app_themes_dir;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeId {
    #[default]
    FromSong,
    ObsidianCyan,
    Aurora,
    CatppuccinMocha,
    Dracula,
    Gruvbox,
    Everforest,
    CherryCola,
    CrimsonNight,
    DeepSea,
    Ember,
    Espresso,
    Honey,
    Ice,
    Lavender,
    Mint,
    Nord,
    Custom,
}

impl ThemeId {
    pub const ALL: &'static [ThemeId] = &[
        ThemeId::FromSong,
        ThemeId::ObsidianCyan,
        ThemeId::Aurora,
        ThemeId::CatppuccinMocha,
        ThemeId::Dracula,
        ThemeId::Gruvbox,
        ThemeId::Everforest,
        ThemeId::CherryCola,
        ThemeId::CrimsonNight,
        ThemeId::DeepSea,
        ThemeId::Ember,
        ThemeId::Espresso,
        ThemeId::Honey,
        ThemeId::Ice,
        ThemeId::Lavender,
        ThemeId::Mint,
        ThemeId::Nord,
        ThemeId::Custom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ThemeId::FromSong => "From the song",
            ThemeId::ObsidianCyan => "Obsidian Cyan",
            ThemeId::Aurora => "Aurora",
            ThemeId::CatppuccinMocha => "Catppuccin Mocha",
            ThemeId::Dracula => "Dracula",
            ThemeId::Gruvbox => "Gruvbox",
            ThemeId::Everforest => "Everforest",
            ThemeId::CherryCola => "Cherry Cola",
            ThemeId::CrimsonNight => "Crimson Night",
            ThemeId::DeepSea => "Deep Sea",
            ThemeId::Ember => "Ember",
            ThemeId::Espresso => "Espresso",
            ThemeId::Honey => "Honey",
            ThemeId::Ice => "Ice",
            ThemeId::Lavender => "Lavender",
            ThemeId::Mint => "Mint",
            ThemeId::Nord => "Nord",
            ThemeId::Custom => "Custom",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            ThemeId::FromSong => "Adapts live to every album cover",
            ThemeId::ObsidianCyan => "Deep obsidian glass & electric cyan",
            ThemeId::Aurora => "Polar green & violet ribbons",
            ThemeId::CatppuccinMocha => "Soft pastel lavender on dark mocha",
            ThemeId::Dracula => "Violet dusk with neon green play",
            ThemeId::Gruvbox => "Warm vintage amber & charcoal",
            ThemeId::Everforest => "Calm forest sage after rain",
            ThemeId::CherryCola => "Rich dark cola & cherry glow",
            ThemeId::CrimsonNight => "Velvet charcoal & crimson coral",
            ThemeId::DeepSea => "Bioluminescent abyssal teal",
            ThemeId::Ember => "Glowing fireplace orange on coal",
            ThemeId::Espresso => "Roasted espresso & golden crema",
            ThemeId::Honey => "Warm liquid gold on dark amber",
            ThemeId::Ice => "Crisp pale frost on midnight blue",
            ThemeId::Lavender => "Soft violet fields at twilight",
            ThemeId::Mint => "Cool fresh mint on deep emerald",
            ThemeId::Nord => "Arctic slate & frost blue",
            ThemeId::Custom => "Your custom ColorPicker / JSON palette",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg_top: Color,
    pub bg_bottom: Color,
    pub glow: Color,
    pub glow2: Color,
    pub accent: Color,
    pub play_bg: Color,
    pub surface_tint: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GlassPreset {
    Clear,
    #[default]
    Default,
    Tinted,
    Obsidian,
}

impl GlassPreset {
    pub const ALL: &'static [GlassPreset] = &[
        GlassPreset::Clear,
        GlassPreset::Default,
        GlassPreset::Tinted,
        GlassPreset::Obsidian,
    ];

    pub fn name(self) -> &'static str {
        match self {
            GlassPreset::Clear => "Clear",
            GlassPreset::Default => "Default",
            GlassPreset::Tinted => "Tinted",
            GlassPreset::Obsidian => "Obsidian",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlassConfig {
    pub theme_id: ThemeId,
    pub preset: GlassPreset,
    pub glass_tint: f32,    // 0.0..=1.0
    pub blur: f32,          // 0.0..=28.0
    pub refraction: f32,    // 0.0..=60.0
    pub dispersion: f32,    // 0.0..=1.0
    pub rim: f32,           // 0.0..=1.0
    pub corner_radius: f32, // 10.0..=32.0
    pub reduce_motion: bool,
    pub ui_zoom: f32,       // 0.85..=1.25
    pub custom_accent_hex: u32,
    pub custom_bg_hex: u32,
}

impl Default for GlassConfig {
    fn default() -> Self {
        Self {
            theme_id: ThemeId::FromSong,
            preset: GlassPreset::Default,
            glass_tint: 0.34,
            blur: 11.0,
            refraction: 32.0,
            dispersion: 0.14,
            rim: 0.48,
            corner_radius: 22.0,
            reduce_motion: false,
            ui_zoom: 1.0,
            custom_accent_hex: 0x38E8FF,
            custom_bg_hex: 0x0E1624,
        }
    }
}

impl GlassConfig {
    pub fn apply_preset(&mut self, preset: GlassPreset) {
        self.preset = preset;
        match preset {
            GlassPreset::Clear => {
                self.glass_tint = 0.12;
                self.blur = 4.0;
                self.refraction = 36.0;
                self.dispersion = 0.24;
                self.rim = 0.72;
            }
            GlassPreset::Default => {
                self.glass_tint = 0.34;
                self.blur = 11.0;
                self.refraction = 32.0;
                self.dispersion = 0.14;
                self.rim = 0.48;
            }
            GlassPreset::Tinted => {
                self.glass_tint = 0.68;
                self.blur = 18.0;
                self.refraction = 24.0;
                self.dispersion = 0.08;
                self.rim = 0.36;
            }
            GlassPreset::Obsidian => {
                self.glass_tint = 0.48;
                self.blur = 22.0;
                self.refraction = 40.0;
                self.dispersion = 0.22;
                self.rim = 0.65;
            }
        }
    }

    pub fn palette(&self, dynamic_song_accent: Option<Color>) -> Palette {
        match self.theme_id {
            ThemeId::FromSong => {
                let acc = dynamic_song_accent.unwrap_or(Color::hex(0xFFB4B4));
                let (h, s, _) = acc.to_hsv();
                let bg_top = Color::from_hsv(h, (s * 0.28).clamp(0.08, 0.24), 0.14);
                let bg_bottom = Color::from_hsv((h + 0.03) % 1.0, (s * 0.22).clamp(0.06, 0.18), 0.07);
                let glow2 = Color::from_hsv((h + 0.12) % 1.0, (s * 0.72).clamp(0.35, 0.80), 0.88);
                Palette {
                    bg_top,
                    bg_bottom,
                    glow: acc.alpha(0.24),
                    glow2: glow2.alpha(0.18),
                    accent: acc,
                    play_bg: acc,
                    surface_tint: Color::hex(0x16141C).alpha(0.62),
                }
            }
            ThemeId::ObsidianCyan => Palette {
                bg_top: Color::hex(0x0E1624),
                bg_bottom: Color::hex(0x06090F),
                glow: Color::hex(0x38E8FF).alpha(0.26),
                glow2: Color::hex(0x3B82F6).alpha(0.22),
                accent: Color::hex(0x38E8FF),
                play_bg: Color::hex(0x38E8FF),
                surface_tint: Color::hex(0x142236).alpha(0.44),
            },
            ThemeId::Aurora => Palette {
                bg_top: Color::hex(0x0C2A2E),
                bg_bottom: Color::hex(0x0A0A1C),
                glow: Color::hex(0x5CFFB0).alpha(0.30),
                glow2: Color::hex(0xB59CFF).alpha(0.24),
                accent: Color::hex(0x6DFFC0),
                play_bg: Color::hex(0xB59CFF),
                surface_tint: Color::hex(0x0F3335).alpha(0.34),
            },
            ThemeId::CatppuccinMocha => Palette {
                bg_top: Color::hex(0x181825),
                bg_bottom: Color::hex(0x11111B),
                glow: Color::hex(0xCBA6F7).alpha(0.24),
                glow2: Color::hex(0xF5C2E7).alpha(0.18),
                accent: Color::hex(0xCBA6F7),
                play_bg: Color::hex(0xCBA6F7),
                surface_tint: Color::hex(0x313244).alpha(0.48),
            },
            ThemeId::Dracula => Palette {
                bg_top: Color::hex(0x282A36),
                bg_bottom: Color::hex(0x1B1C25),
                glow: Color::hex(0xBD93F9).alpha(0.24),
                glow2: Color::hex(0x50FA7B).alpha(0.18),
                accent: Color::hex(0xBD93F9),
                play_bg: Color::hex(0x50FA7B),
                surface_tint: Color::hex(0x44475A).alpha(0.45),
            },
            ThemeId::Gruvbox => Palette {
                bg_top: Color::hex(0x282828),
                bg_bottom: Color::hex(0x1D2021),
                glow: Color::hex(0xFE8019).alpha(0.22),
                glow2: Color::hex(0xFABD2F).alpha(0.18),
                accent: Color::hex(0xFABD2F),
                play_bg: Color::hex(0xFE8019),
                surface_tint: Color::hex(0x504945).alpha(0.44),
            },
            ThemeId::Everforest => Palette {
                bg_top: Color::hex(0x2D353B),
                bg_bottom: Color::hex(0x232A2E),
                glow: Color::hex(0xA7C080).alpha(0.20),
                glow2: Color::hex(0x83C092).alpha(0.18),
                accent: Color::hex(0xA7C080),
                play_bg: Color::hex(0xA7C080),
                surface_tint: Color::hex(0x3D484D).alpha(0.45),
            },
            ThemeId::CherryCola => Palette {
                bg_top: Color::hex(0x2C1014),
                bg_bottom: Color::hex(0x0F0506),
                glow: Color::hex(0xFF3B5C).alpha(0.30),
                glow2: Color::hex(0xFF6F86).alpha(0.22),
                accent: Color::hex(0xFF6F86),
                play_bg: Color::hex(0xFF6F86),
                surface_tint: Color::hex(0x3D141B).alpha(0.40),
            },
            ThemeId::CrimsonNight => Palette {
                bg_top: Color::hex(0x1A0B10),
                bg_bottom: Color::hex(0x0C0508),
                glow: Color::hex(0xFF4D6D).alpha(0.26),
                glow2: Color::hex(0xC9184A).alpha(0.22),
                accent: Color::hex(0xFF4D6D),
                play_bg: Color::hex(0xFF4D6D),
                surface_tint: Color::hex(0x3A1622).alpha(0.44),
            },
            ThemeId::DeepSea => Palette {
                bg_top: Color::hex(0x062A3C),
                bg_bottom: Color::hex(0x030F1A),
                glow: Color::hex(0x3CDCD2).alpha(0.25),
                glow2: Color::hex(0x0EA5E9).alpha(0.20),
                accent: Color::hex(0x4FE0D0),
                play_bg: Color::hex(0x4FE0D0),
                surface_tint: Color::hex(0x0B3B52).alpha(0.36),
            },
            ThemeId::Ember => Palette {
                bg_top: Color::hex(0x2B1512),
                bg_bottom: Color::hex(0x120808),
                glow: Color::hex(0xFF6E3C).alpha(0.32),
                glow2: Color::hex(0xFFB48F).alpha(0.22),
                accent: Color::hex(0xFF9B6A),
                play_bg: Color::hex(0xFFB48F),
                surface_tint: Color::hex(0x401E17).alpha(0.38),
            },
            ThemeId::Espresso => Palette {
                bg_top: Color::hex(0x2A1D16),
                bg_bottom: Color::hex(0x120B08),
                glow: Color::hex(0xD9A066).alpha(0.28),
                glow2: Color::hex(0xE8B98A).alpha(0.20),
                accent: Color::hex(0xE8B98A),
                play_bg: Color::hex(0xE8B98A),
                surface_tint: Color::hex(0x3D2A20).alpha(0.40),
            },
            ThemeId::Honey => Palette {
                bg_top: Color::hex(0x2E2008),
                bg_bottom: Color::hex(0x120C03),
                glow: Color::hex(0xFFB92E).alpha(0.30),
                glow2: Color::hex(0xFFCB57).alpha(0.20),
                accent: Color::hex(0xFFCB57),
                play_bg: Color::hex(0xFFCB57),
                surface_tint: Color::hex(0x45310E).alpha(0.38),
            },
            ThemeId::Ice => Palette {
                bg_top: Color::hex(0x10243A),
                bg_bottom: Color::hex(0x070D18),
                glow: Color::hex(0x8FD8FF).alpha(0.30),
                glow2: Color::hex(0x38BDF8).alpha(0.22),
                accent: Color::hex(0xA8E2FF),
                play_bg: Color::hex(0xA8E2FF),
                surface_tint: Color::hex(0x183452).alpha(0.38),
            },
            ThemeId::Lavender => Palette {
                bg_top: Color::hex(0x261D3F),
                bg_bottom: Color::hex(0x0F0B1B),
                glow: Color::hex(0xB58CFF).alpha(0.30),
                glow2: Color::hex(0xE879F9).alpha(0.20),
                accent: Color::hex(0xCCB2FF),
                play_bg: Color::hex(0xCCB2FF),
                surface_tint: Color::hex(0x382A5C).alpha(0.38),
            },
            ThemeId::Mint => Palette {
                bg_top: Color::hex(0x0F2B25),
                bg_bottom: Color::hex(0x061210),
                glow: Color::hex(0x4EFFC0).alpha(0.28),
                glow2: Color::hex(0x2DD4BF).alpha(0.22),
                accent: Color::hex(0x7DF5CB),
                play_bg: Color::hex(0x7DF5CB),
                surface_tint: Color::hex(0x164037).alpha(0.38),
            },
            ThemeId::Nord => Palette {
                bg_top: Color::hex(0x2E3440),
                bg_bottom: Color::hex(0x242933),
                glow: Color::hex(0x88C0D0).alpha(0.22),
                glow2: Color::hex(0x81A1C1).alpha(0.18),
                accent: Color::hex(0x88C0D0),
                play_bg: Color::hex(0x88C0D0),
                surface_tint: Color::hex(0x3B4252).alpha(0.46),
            },
            ThemeId::Custom => {
                let acc = Color::hex(self.custom_accent_hex);
                let bg = Color::hex(self.custom_bg_hex);
                let (h, s, v) = bg.to_hsv();
                let bg_bot = Color::from_hsv(h, s, (v * 0.45).max(0.04));
                Palette {
                    bg_top: bg,
                    bg_bottom: bg_bot,
                    glow: acc.alpha(0.28),
                    glow2: acc.lerp(Color::PURPLE, 0.4).alpha(0.22),
                    accent: acc,
                    play_bg: acc,
                    surface_tint: bg.alpha(0.42),
                }
            }
        }
    }

    /// Applies palette + live Glass sliders directly to `rust-glass` `Context::theme`.
    pub fn apply_to_context(&self, ctx: &mut Context, dynamic_song_accent: Option<Color>) -> Palette {
        let pal = self.palette(dynamic_song_accent);
        ctx.theme.dark = true;
        ctx.theme.accent = pal.accent;
        ctx.theme.glass_tint = self.glass_tint.clamp(0.0, 1.0);
        ctx.theme.reduce_motion = self.reduce_motion;
        ctx.clear_color = pal.bg_bottom;

        let z = self.ui_zoom.clamp(0.85, 1.25);
        ctx.theme.body_size = 14.0 * z;
        ctx.theme.caption_size = 12.0 * z;
        ctx.theme.title_size = 24.0 * z;
        ctx.theme.control_height = 35.0 * z;

        let mut thick = Material::THICK;
        thick.blur = self.blur.clamp(0.0, 28.0);
        thick.refraction = self.refraction.clamp(0.0, 60.0);
        thick.dispersion = self.dispersion.clamp(0.0, 1.0);
        thick.rim = self.rim.clamp(0.0, 1.0);
        thick.tint = Some(Color::hex(0x15131B).alpha(0.56).lerp(pal.surface_tint, 0.28));
        thick.tint_follow = 0.22;
        ctx.theme.thick = thick;

        let mut regular = Material::REGULAR;
        regular.blur = (self.blur * 0.45).clamp(0.5, 18.0);
        regular.refraction = (self.refraction * 0.92).clamp(0.0, 54.0);
        regular.dispersion = (self.dispersion * 0.7).clamp(0.0, 0.8);
        regular.rim = self.rim.clamp(0.0, 1.0);
        regular.tint = Some(Color::hex(0x1A1822).alpha(0.52));
        regular.tint_follow = 0.18;
        ctx.theme.regular = regular;

        pal
    }

    /// Exports current palette/sliders as editable JSON into `%LOCALAPPDATA%\aether-gpu\themes\custom.json`.
    pub fn export_custom_json(&self) -> Result<String, String> {
        let dir = app_themes_dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create themes dir: {e}"))?;
        let path = dir.join("custom.json");
        let text = serde_json::to_string_pretty(self).map_err(|e| format!("JSON err: {e}"))?;
        std::fs::write(&path, text).map_err(|e| format!("Write err: {e}"))?;
        Ok(path.display().to_string())
    }

    /// Reloads `%LOCALAPPDATA%\aether-gpu\themes\custom.json` if present.
    pub fn import_custom_json(&mut self) -> Result<String, String> {
        let path = app_themes_dir().join("custom.json");
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("No custom.json at {}: {e}", path.display()))?;
        let loaded: GlassConfig =
            serde_json::from_str(&text).map_err(|e| format!("Invalid custom.json: {e}"))?;
        *self = loaded;
        Ok(path.display().to_string())
    }
}
