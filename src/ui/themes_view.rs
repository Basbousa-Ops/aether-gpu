//! Themes Studio: 18 visual palette preview cards, Glass surface presets, live optical Glass sliders
//! (Transparency, Blur, Refraction, Chromatic Dispersion, Rim, Corners), 14 Audio-Reactive GPU Scenes,
//! live ColorPicker for Custom theme, and custom JSON Export/Reload.

use rust_glass::context::Cursor;
use rust_glass::prelude::*;

use crate::scenes::SceneKind;
use crate::state::AetherApp;
use crate::themes::{GlassConfig, GlassPreset, ThemeId};

pub fn show(app: &mut AetherApp, ui: &mut Ui) {
    let pal = app.current_palette;
    let mut changed = false;

    ui.horizontal(|ui| {
        ui.vertical(380.0, |ui| {
            ui.spacing = 2.0;
            ui.heading("Themes & Liquid Glass");
            ui.secondary("Every change updates the live wgpu refraction shaders in real time.");
        });
        ui.spacer();
        if ui.add(Button::new("Export JSON").icon(Icon::Download)).clicked() {
            match app.glass.export_custom_json() {
                Ok(p) => ui.ctx.toast(Some(Icon::Check), format!("Saved theme to {p}")),
                Err(e) => ui.ctx.toast(Some(Icon::Warning), e),
            }
        }
        if ui.add(Button::new("Reload JSON").icon(Icon::Layers)).clicked() {
            match app.glass.import_custom_json() {
                Ok(_) => {
                    changed = true;
                    ui.ctx.toast(Some(Icon::Check), "Reloaded custom.json theme");
                }
                Err(e) => ui.ctx.toast(Some(Icon::Warning), e),
            }
        }
    });

    ui.space(10.0);

    // 1. Audio-Reactive GPU Scene Picker (14 Live Scenes)
    ui.card(|ui| {
        ui.strong("Audio-Reactive Background Scene");
        ui.caption("Drives the real-time animated GPU backdrop refracted through every Liquid Glass panel.");
        ui.space(6.0);
        ui.horizontal(|ui| {
            for &sc in SceneKind::ALL {
                let active = app.scene == sc;
                let btn = if active {
                    Button::new(sc.name()).prominent().small()
                } else {
                    Button::new(sc.name()).small()
                };
                if ui.add(btn).clicked() {
                    app.scene = sc;
                    changed = true;
                }
            }
        });
    });

    ui.space(10.0);

    // 2. Live Liquid Glass Material Controls
    ui.card(|ui| {
        ui.horizontal(|ui| {
            ui.strong("Liquid Glass Optics");
            ui.spacer();
            let mut p_idx = GlassPreset::ALL
                .iter()
                .position(|p| *p == app.glass.preset)
                .unwrap_or(1);
            let names: Vec<&str> = GlassPreset::ALL.iter().map(|p| p.name()).collect();
            if ui.add(Segmented::new(&mut p_idx, &names).fit()).changed() {
                app.glass.apply_preset(GlassPreset::ALL[p_idx]);
                changed = true;
            }
        });
        ui.space(6.0);

        let sliders_w = (ui.available_width() * 0.52).clamp(160.0, 340.0);

        SettingsRow::new("Glass Tint / Frost").show(ui, |ui| {
            if ui.add(Slider::new(&mut app.glass.glass_tint, 0.0..=1.0).width(sliders_w)).changed() {
                changed = true;
            }
            ui.caption(&format!("{:.0}%", app.glass.glass_tint * 100.0));
        });
        SettingsRow::new("Backdrop Blur").show(ui, |ui| {
            if ui.add(Slider::new(&mut app.glass.blur, 0.0..=28.0).width(sliders_w)).changed() {
                changed = true;
            }
            ui.caption(&format!("{:.0} px", app.glass.blur));
        });
        SettingsRow::new("Optical Refraction Bend").show(ui, |ui| {
            if ui.add(Slider::new(&mut app.glass.refraction, 0.0..=60.0).width(sliders_w)).changed() {
                changed = true;
            }
            ui.caption(&format!("{:.0}", app.glass.refraction));
        });
        SettingsRow::new("Chromatic Dispersion (Rainbow Edge)").show(ui, |ui| {
            if ui.add(Slider::new(&mut app.glass.dispersion, 0.0..=0.8).width(sliders_w)).changed() {
                changed = true;
            }
            ui.caption(&format!("{:.2}", app.glass.dispersion));
        });
        SettingsRow::new("Specular Edge Rim Light").show(ui, |ui| {
            if ui.add(Slider::new(&mut app.glass.rim, 0.0..=1.0).width(sliders_w)).changed() {
                changed = true;
            }
            ui.caption(&format!("{:.0}%", app.glass.rim * 100.0));
        });
        SettingsRow::new("Panel Corner Radius").show(ui, |ui| {
            if ui.add(Slider::new(&mut app.glass.corner_radius, 10.0..=32.0).width(sliders_w)).changed() {
                changed = true;
            }
            ui.caption(&format!("{:.0} pt", app.glass.corner_radius));
        });
    });

    ui.space(12.0);

    // 3. 18 Curated Theme Palette Swatch Grid
    ui.subheading("Color Palettes");
    ui.space(6.0);

    let cols = ((ui.available_width() / 208.0) as usize).clamp(2, 5);
    for row_start in (0..ThemeId::ALL.len()).step_by(cols) {
        ui.grid(cols, 12.0, |ui, c| {
            let Some(&tid) = ThemeId::ALL.get(row_start + c) else {
                return;
            };
            let w = ui.available_width();
            let r = ui.allocate_response(vec2(w, 108.0), Sense::Click);
            let hov = ui.ctx.animate_bool(r.id.with("th"), r.hovered, Tuning::SNAP);
            let selected = app.glass.theme_id == tid;
            if r.hovered {
                ui.ctx.cursor = Cursor::Pointer;
            }

            let preview_cfg = GlassConfig {
                theme_id: tid,
                ..app.glass.clone()
            };
            let ppal = preview_cfg.palette(app.dynamic_accent);

            let nl = ui.layout_text(tid.name(), &TextStyle::new(14.5).weight(Weight::Bold).truncate(w - 28.0));
            let sl = ui.layout_text(tid.subtitle(), &TextStyle::new(11.0).truncate(w - 28.0));
            {
                let mut p = ui.painter();
                p.gradient(r.rect, 18.0, ppal.bg_top, ppal.bg_bottom, vec2(0.3, 1.0));
                // Glowing accent orb inside card preview
                p.shadow(
                    Rect::from_center_size(vec2(r.rect.max.x - 36.0, r.rect.min.y + 30.0), Vec2::splat(42.0)),
                    Corner::Capsule,
                    26.0,
                    ppal.glow,
                );
                // Color dots swatch
                p.fill(
                    Rect::from_min_size(r.rect.min + vec2(14.0, 14.0), vec2(20.0, 20.0)),
                    Corner::Capsule,
                    ppal.accent,
                );
                p.fill(
                    Rect::from_min_size(r.rect.min + vec2(38.0, 14.0), vec2(20.0, 20.0)),
                    Corner::Capsule,
                    ppal.play_bg.alpha(0.9),
                );
                p.fill(
                    Rect::from_min_size(r.rect.min + vec2(62.0, 14.0), vec2(20.0, 20.0)),
                    Corner::Capsule,
                    ppal.glow2.alpha(0.95),
                );
                if selected {
                    p.icon(vec2(r.rect.max.x - 22.0, r.rect.min.y + 24.0), 18.0, Icon::Check, ppal.accent);
                }
                p.text(vec2(r.rect.min.x + 14.0, r.rect.min.y + 52.0), &nl, Color::WHITE);
                p.text(vec2(r.rect.min.x + 14.0, r.rect.min.y + 74.0), &sl, Color::white(0.66));
                let border_c = if selected {
                    pal.accent
                } else {
                    Color::white(0.10 + hov * 0.16)
                };
                p.stroke(r.rect, 18.0, if selected { 2.2 } else { 1.0 }, border_c);
            }

            if r.clicked() {
                app.glass.theme_id = tid;
                changed = true;
            }
        });
    }

    // 4. Custom ColorPicker section when Custom theme is active
    if app.glass.theme_id == ThemeId::Custom {
        ui.space(12.0);
        ui.card(|ui| {
            ui.strong("Custom Palette Color Picker");
            ui.horizontal(|ui| {
                ui.vertical(240.0, |ui| {
                    ui.caption("Accent Color");
                    let mut acc = Color::hex(app.glass.custom_accent_hex);
                    if ui.color_picker(&mut acc).changed() {
                        app.glass.custom_accent_hex = acc.to_hex();
                        changed = true;
                    }
                });
                ui.vertical(240.0, |ui| {
                    ui.caption("Background Tint");
                    let mut bg = Color::hex(app.glass.custom_bg_hex);
                    if ui.color_picker(&mut bg).changed() {
                        app.glass.custom_bg_hex = bg.to_hex();
                        changed = true;
                    }
                });
            });
        });
    }

    if changed {
        app.save_glass_prefs();
        ui.ctx.request_repaint();
    }
}
