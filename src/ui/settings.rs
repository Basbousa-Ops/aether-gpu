//! Overglow-style 2-Column Settings:
//! General | Playback & WASAPI Output | Interactive Draggable Curve Equalizer & 8 Audio FX |
//! Lyrics | Appearance & Glass | Performance & Telemetry | Local Files | Connections (Spotify + YT VPN Cookies + Discord)

use std::time::{Duration, Instant};

use rust_glass::context::Cursor;
use rust_glass::prelude::*;

use crate::models::{AudioEffect, EqPreset, NormalizationMode, EQ_FREQS_12};
use crate::spotify;
use crate::state::{AetherApp, Route, SettingsTab};
use crate::ytm;

pub fn show(app: &mut AetherApp, ui: &mut Ui, frame_info: &FrameInfo) {
    ui.heading("Settings");
    ui.space(8.0);

    let total_w = ui.available_width();
    let compact_rail = total_w < 680.0;
    let nav_w = if compact_rail { 52.0 } else { 196.0 };
    let gap = if compact_rail { 12.0 } else { 20.0 };
    let body_w = (total_w - nav_w - gap).max(260.0);

    // Top-aligned 2-column Settings layout with responsive icon-rail collapse
    let top_y = ui.cursor.y;
    let left_x = ui.cursor.x;
    let nav_rect = rect(left_x, top_y, nav_w, 420.0);
    let body_rect = rect(left_x + nav_w + gap, top_y, body_w, 1200.0);

    ui.in_rect("settings_nav", nav_rect, |ui| {
        if compact_rail {
            ui.align = Align::Center;
            ui.spacing = 6.0;
            for &(tab, ic, lbl) in SettingsTab::ALL {
                let active = app.settings_tab == tab;
                if ui
                    .add(Button::icon_only(ic).plain().selected(active))
                    .on_hover_text(ui, lbl)
                    .clicked()
                {
                    app.settings_tab = tab;
                }
            }
        } else {
            let items: Vec<(Icon, &str)> = SettingsTab::ALL.iter().map(|(_, ic, lbl)| (*ic, *lbl)).collect();
            let mut sel = SettingsTab::ALL
                .iter()
                .position(|(t, _, _)| *t == app.settings_tab)
                .unwrap_or(0);
            if nav_list(ui, &mut sel, &items) {
                app.settings_tab = SettingsTab::ALL[sel].0;
            }
        }
    });

    let (_, used_body) = ui.in_rect_sized("settings_body", body_rect, |ui| match app.settings_tab {
        SettingsTab::General => tab_general(app, ui),
        SettingsTab::Playback => tab_playback(app, ui),
        SettingsTab::Equalizer => tab_equalizer(app, ui),
        SettingsTab::Lyrics => tab_lyrics(app, ui),
        SettingsTab::Appearance => tab_appearance(app, ui),
        SettingsTab::Performance => tab_performance(app, ui, frame_info),
        SettingsTab::LocalFiles => tab_local_files(app, ui),
        SettingsTab::Connections => tab_connections(app, ui),
    });
    ui.allocate(vec2(total_w, used_body.y.max(400.0)));
}

fn tab_general(app: &mut AetherApp, ui: &mut Ui) {
    section(ui, "Workspace & Interface", |ui| {
        SettingsRow::new("Compact Covers-Only Sidebar").icon(Icon::Window, Color::INDIGO).show(ui, |ui| {
            ui.add(Toggle::new(&mut app.sidebar_compact));
        });
        SettingsRow::new("Docked Right Panel (Queue / Lyrics / Details)")
            .icon(Icon::Layers, Color::TEAL)
            .show(ui, |ui| {
                ui.add(Toggle::new(&mut app.right_open));
            });
        SettingsRow::new("Discord Rich Presence").icon(Icon::Bell, Color::PURPLE).show(ui, |ui| {
            if ui.add(Toggle::new(&mut app.discord_enabled)).changed() {
                let _ = app.db.set_setting(
                    "discord_rpc_enabled",
                    if app.discord_enabled { "1" } else { "0" },
                );
            }
        });
    });

    ui.space(10.0);

    section(ui, "Sleep Timer (with 15s Gentle Fade-Out)", |ui| {
        if let Some(end_at) = app.sleep_end_at {
            let rem = end_at.saturating_duration_since(Instant::now()).as_secs();
            ui.horizontal(|ui| {
                ui.strong(&format!("Active: {}m {:02}s remaining", rem / 60, rem % 60));
                ui.spacer();
                if ui.add(Button::new("Cancel Timer").tinted(Color::RED).small()).clicked() {
                    app.sleep_end_at = None;
                    app.dsp.sleep_fade = 1.0;
                    app.sync_dsp_to_engine();
                }
            });
        } else {
            ui.secondary("Pause playback smoothly after a set duration.");
        }
        ui.space(4.0);
        ui.horizontal(|ui| {
            for mins in [5u64, 10, 15, 30, 45, 60, 90] {
                if ui.add(Button::new(&format!("{mins}m")).small()).clicked() {
                    app.sleep_end_at = Some(Instant::now() + Duration::from_secs(mins * 60));
                    app.dsp.sleep_fade = 1.0;
                    ui.ctx.toast(Some(Icon::Moon), format!("Sleep timer set for {mins} min"));
                }
            }
        });
    });

    ui.space(10.0);

    section(ui, "About Aether", |ui| {
        ui.horizontal(|ui| {
            ui.strong("Aether");
            ui.spacer();
            ui.caption("Version 1.0.0");
        });
        ui.secondary("Pure-Rust Liquid Glass desktop music player with lossless native DSP, synced lyrics, and multi-platform library integration.");
    });
}

fn tab_playback(app: &mut AetherApp, ui: &mut Ui) {
    let mut dsp_changed = false;
    let pal = app.current_palette;

    section(ui, "Playback & Spatial Sound", |ui| {
        SettingsRow::new("Volume").icon(Icon::Volume, Color::BLUE).show(ui, |ui| {
            let mut eff_vol = if app.dsp.muted { 0.0 } else { app.dsp.volume };
            if ui.add(Slider::new(&mut eff_vol, 0.0..=1.0).width(210.0).tint(pal.accent)).changed() {
                app.dsp.volume = eff_vol;
                app.dsp.muted = eff_vol <= 0.001;
                dsp_changed = true;
            }
            let vol_lbl = if app.dsp.muted {
                "Muted".to_string()
            } else {
                format!("{:.0}%", app.dsp.volume * 100.0)
            };
            ui.caption(&vol_lbl);
        });

        let mut is_8d = app.dsp.effect == AudioEffect::Sound8D;
        SettingsRow::new("8D sound")
            .icon(Icon::Layers, Color::PURPLE)
            .show(ui, |ui| {
                if ui.add(Toggle::new(&mut is_8d)).changed() {
                    app.dsp.effect = if is_8d { AudioEffect::Sound8D } else { AudioEffect::None };
                    dsp_changed = true;
                }
            });
        ui.caption("The music circles your head, best with headphones.");

        SettingsRow::new("Automatic 8D speed")
            .icon(Icon::Flash, Color::INDIGO)
            .show(ui, |ui| {
                if ui.add(Toggle::new(&mut app.dsp.eight_d_auto_speed)).changed() {
                    dsp_changed = true;
                }
            });
        ui.caption("Slower in calm passages, faster in energetic drops.");

        let mut norm_on = app.dsp.normalization != NormalizationMode::Off;
        SettingsRow::new("Normalize volume")
            .icon(Icon::Sliders, Color::GREEN)
            .show(ui, |ui| {
                if ui.add(Toggle::new(&mut norm_on)).changed() {
                    app.dsp.normalization = if norm_on {
                        NormalizationMode::Normal
                    } else {
                        NormalizationMode::Off
                    };
                    dsp_changed = true;
                }
            });

        SettingsRow::new("Volume level").show(ui, |ui| {
            let labels: Vec<&str> = NormalizationMode::ALL.iter().map(|m| m.name()).collect();
            let mut idx = NormalizationMode::ALL
                .iter()
                .position(|m| *m == app.dsp.normalization)
                .unwrap_or(2);
            if ComboBox::new(&mut idx, &labels).width(190.0).show(ui) {
                app.dsp.normalization = NormalizationMode::ALL[idx];
                dsp_changed = true;
            }
        });

        SettingsRow::new("Audio output").icon(Icon::Music, Color::TEAL).show(ui, |ui| {
            let opts: Vec<&str> = app.output_devices.iter().map(|s| s.as_str()).collect();
            if ComboBox::new(&mut app.selected_device_idx, &opts).width(210.0).show(ui) {
                let picked = app.output_devices.get(app.selected_device_idx).cloned();
                app.audio.set_output_device(picked.clone());
                ui.ctx.toast(
                    Some(Icon::Volume),
                    format!("Audio output -> {}", picked.unwrap_or_else(|| "System Default".into())),
                );
            }
            if ui.add(Button::new("Refresh").small()).clicked() {
                app.output_devices = app.audio.list_output_devices();
            }
        });

        SettingsRow::new("Perceptual Ear Volume Curve").show(ui, |ui| {
            if ui.add(Toggle::new(&mut app.dsp.volume_by_ear)).changed() {
                dsp_changed = true;
            }
        });

        // Live active stream codec & bitrate badge
        let info = &app.current_source_info;
        if !info.codec.is_empty() {
            ui.space(4.0);
            ui.horizontal(|ui| {
                ui.secondary(&format!(
                    "Currently playing: {} ({})",
                    info.codec,
                    if info.origin.is_empty() { "Native" } else { &info.origin }
                ));
                let badge = format!(
                    "{} kbps • {} Hz",
                    if info.bitrate_kbps > 0 { info.bitrate_kbps } else { 128 },
                    if info.sample_rate > 0 { info.sample_rate } else { 44100 }
                );
                ui.add(Button::new(&badge).tinted(Color::BLUE).small());
            });
        }
    });

    ui.space(10.0);

    section(ui, "Playback Speed & Slowed / Nightcore Pitch", |ui| {
        SettingsRow::new("Playback Speed").icon(Icon::Flash, Color::ORANGE).show(ui, |ui| {
            if ui.add(Slider::new(&mut app.dsp.speed, 0.50..=2.00).step(0.05).width(200.0)).changed() {
                dsp_changed = true;
            }
            ui.strong(&format!("{:.2}x", app.dsp.speed));
            if ui.add(Button::new("1.0x").small().plain()).clicked() {
                app.dsp.speed = 1.0;
                dsp_changed = true;
            }
        });
        SettingsRow::new("Preserve Vocal Pitch")
            .icon(Icon::Mic, Color::PINK)
            .show(ui, |ui| {
                if ui.add(Toggle::new(&mut app.dsp.preserve_pitch)).changed() {
                    dsp_changed = true;
                }
            });
        ui.caption("Turn OFF for authentic Slowed + Reverb and Nightcore pitch shifting.");
    });

    if dsp_changed {
        app.sync_dsp_to_engine();
    }
}

fn tab_equalizer(app: &mut AetherApp, ui: &mut Ui) {
    let pal = app.current_palette;
    let mut dsp_changed = false;

    // 1. Interactive Draggable Curve Equalizer + Live 32-Band FFT Spectrum Underlay!
    section(ui, "Parametric Equalizer (Drag Points Directly on Curve)", |ui| {
        ui.horizontal(|ui| {
            if ui.toggle(&mut app.dsp.eq_enabled, "Enable EQ").changed() {
                dsp_changed = true;
            }
            ui.spacer();
            let mut mode_idx = if app.eq_pro_mode { 1 } else { 0 };
            if ui.add(Segmented::new(&mut mode_idx, &["Basic (6-band)", "Pro (12-band)"]).fit()).changed() {
                app.eq_pro_mode = mode_idx == 1;
            }
        });

        ui.space(4.0);

        ui.horizontal(|ui| {
            let pnames: Vec<&str> = app.eq_presets.iter().map(|p| p.name.as_str()).collect();
            if ComboBox::new(&mut app.eq_preset_idx, &pnames).width(190.0).show(ui) {
                if let Some(p) = app.eq_presets.get(app.eq_preset_idx) {
                    app.dsp.eq_gains = p.gains;
                    app.dsp.eq_enabled = true;
                    dsp_changed = true;
                }
            }
            if ui.add(Button::new("Reset Flat").small()).clicked() {
                app.dsp.eq_gains = [0.0; 12];
                app.eq_preset_idx = 0;
                dsp_changed = true;
            }
            ui.spacer();
            if ui.toggle(&mut app.dsp.auto_preamp, "Auto Preamp").changed() {
                dsp_changed = true;
            }
            if ui.toggle(&mut app.dsp.limiter_enabled, "Limiter").changed() {
                dsp_changed = true;
            }
        });

        ui.space(8.0);

        // Interactive GPU EQ Canvas with Live FFT Spectrum Underlay!
        let canvas_w = ui.available_width();
        let canvas_h = 210.0;
        let r = ui.allocate_response(vec2(canvas_w, canvas_h), Sense::Drag);
        if r.hovered || r.held {
            ui.ctx.cursor = Cursor::Grab;
        }

        let band_indices: &[usize] = if app.eq_pro_mode {
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
        } else {
            &[0, 2, 4, 6, 9, 11]
        };

        let pad_x = 24.0;
        let pad_y = 22.0;
        let inner = Rect {
            min: r.rect.min + vec2(pad_x, pad_y),
            max: r.rect.max - vec2(pad_x, pad_y + 12.0),
        };

        // Dragging modifies nearest band smoothly
        if (r.held || r.pressed)
            && let Some(pt) = r.pointer
        {
            let fx = ((pt.x - inner.min.x) / inner.width().max(1.0)).clamp(0.0, 1.0);
            let bi_pos = (fx * (band_indices.len() - 1) as f32).round() as usize;
            let b_idx = band_indices[bi_pos.min(band_indices.len() - 1)];
            let fy = ((pt.y - inner.min.y) / inner.height().max(1.0)).clamp(0.0, 1.0);
            let db = (1.0 - fy * 2.0) * 12.0;
            app.dsp.eq_gains[b_idx] = (db * 2.0).round() * 0.5;
            if !app.eq_pro_mode {
                // Smoothly interpolate neighboring bands in 6-band mode
                for k in 0..(band_indices.len() - 1) {
                    let a = band_indices[k];
                    let b = band_indices[k + 1];
                    if b > a + 1 {
                        let ga = app.dsp.eq_gains[a];
                        let gb = app.dsp.eq_gains[b];
                        for mid in (a + 1)..b {
                            let t = (mid - a) as f32 / (b - a) as f32;
                            app.dsp.eq_gains[mid] = ga + (gb - ga) * t;
                        }
                    }
                }
            }
            app.dsp.eq_enabled = true;
            dsp_changed = true;
        }

        // Pre-layout frequency labels
        let freq_labels: Vec<_> = band_indices
            .iter()
            .map(|&bi| {
                let f = EQ_FREQS_12[bi];
                let txt = if f >= 1000.0 {
                    format!("{}k", (f / 1000.0) as u32)
                } else {
                    format!("{}", f as u32)
                };
                ui.layout_text(&txt, &TextStyle::new(10.5))
            })
            .collect();

        {
            let mut p = ui.painter();
            p.fill(r.rect, 16.0, Color::black(0.36));
            p.stroke(r.rect, 16.0, 1.0, Color::white(0.10));

            // Horizontal dB grid lines (+12, +6, 0, -6, -12)
            for step in 0..=4 {
                let y = inner.min.y + inner.height() * (step as f32 / 4.0);
                let col = if step == 2 { Color::white(0.20) } else { Color::white(0.06) };
                p.line(vec2(inner.min.x, y), vec2(inner.max.x, y), 1.0, col);
            }

            // Live 32-band FFT Spectrum Underlay!
            let bar_w = inner.width() / 32.0;
            for i in 0..32 {
                let v = app.audio_snap.bands[i].clamp(0.0, 1.0);
                let bh = v * inner.height() * 0.92;
                p.fill(
                    rect(inner.min.x + i as f32 * bar_w + 1.0, inner.max.y - bh, (bar_w - 2.0).max(2.0), bh),
                    3.0,
                    pal.accent.alpha(0.16),
                );
            }

            // Compute band points
            let pts: Vec<Vec2> = band_indices
                .iter()
                .enumerate()
                .map(|(idx, &bi)| {
                    let fx = idx as f32 / (band_indices.len() - 1) as f32;
                    let x = inner.min.x + fx * inner.width();
                    let db = app.dsp.eq_gains[bi].clamp(-12.0, 12.0);
                    let fy = 0.5 - (db / 24.0);
                    let y = inner.min.y + fy * inner.height();
                    vec2(x, y)
                })
                .collect();

            // Smooth Catmull-Rom curve connecting EQ points
            let curve_col = if app.dsp.eq_enabled { pal.accent } else { Color::white(0.35) };
            for seg in 0..(pts.len().saturating_sub(1)) {
                let p0 = pts[seg.saturating_sub(1)];
                let p1 = pts[seg];
                let p2 = pts[seg + 1];
                let p3 = pts[(seg + 2).min(pts.len() - 1)];
                let mut prev = p1;
                for sub in 1..=8 {
                    let t = sub as f32 / 8.0;
                    let t2 = t * t;
                    let t3 = t2 * t;
                    let x = 0.5
                        * ((2.0 * p1.x)
                            + (-p0.x + p2.x) * t
                            + (2.0 * p0.x - 5.0 * p1.x + 4.0 * p2.x - p3.x) * t2
                            + (-p0.x + 3.0 * p1.x - 3.0 * p2.x + p3.x) * t3);
                    let y = 0.5
                        * ((2.0 * p1.y)
                            + (-p0.y + p2.y) * t
                            + (2.0 * p0.y - 5.0 * p1.y + 4.0 * p2.y - p3.y) * t2
                            + (-p0.y + 3.0 * p1.y - 3.0 * p2.y + p3.y) * t3);
                    let next = vec2(x, y.clamp(inner.min.y, inner.max.y));
                    p.line(prev, next, 3.0, curve_col);
                    prev = next;
                }
            }

            // Draggable Node Handles + Frequency Labels
            for (idx, &pt) in pts.iter().enumerate() {
                p.shadow(Rect::from_center_size(pt, Vec2::splat(18.0)), Corner::Capsule, 8.0, curve_col.alpha(0.55));
                p.fill(Rect::from_center_size(pt, Vec2::splat(12.0)), Corner::Capsule, Color::WHITE);
                p.stroke(Rect::from_center_size(pt, Vec2::splat(12.0)), Corner::Capsule, 2.0, curve_col);
                let lbl = &freq_labels[idx];
                p.text(
                    vec2(pt.x - lbl.size.x * 0.5, inner.max.y + 6.0),
                    lbl,
                    Color::white(0.55),
                );
            }
        }

        ui.space(6.0);
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::new(&mut app.custom_eq_name)
                    .hint("Save custom preset name...")
                    .width(200.0),
            );
            if ui.add(Button::new("Save Preset").icon(Icon::Plus).small()).clicked()
                && !app.custom_eq_name.trim().is_empty()
            {
                let preset = EqPreset {
                    name: app.custom_eq_name.trim().to_string(),
                    gains: app.dsp.eq_gains,
                };
                if app.db.save_custom_eq_preset(&preset).is_ok() {
                    app.eq_presets.push(preset);
                    app.eq_preset_idx = app.eq_presets.len() - 1;
                    app.custom_eq_name.clear();
                    ui.ctx.toast(Some(Icon::Check), "Saved custom EQ preset");
                }
            }
        });
    });

    ui.space(12.0);

    // 2. 8 Native Real-Time Audio FX (DSP)
    section(ui, "Sound Effects (100% Pure-Rust Real-Time DSP)", |ui| {
        ui.horizontal(|ui| {
            for &fx in AudioEffect::ALL {
                let active = app.dsp.effect == fx;
                let b = if active {
                    Button::new(fx.name()).prominent().small()
                } else {
                    Button::new(fx.name()).small()
                };
                if ui.add(b).clicked() {
                    app.dsp.effect = fx;
                    dsp_changed = true;
                }
            }
        });
        ui.space(4.0);
        ui.secondary(app.dsp.effect.description());

        if app.dsp.effect == AudioEffect::Sound8D {
            ui.space(6.0);
            SettingsRow::new("Automatic 8D Speed (reacts to song loudness)").show(ui, |ui| {
                if ui.add(Toggle::new(&mut app.dsp.eight_d_auto_speed)).changed() {
                    dsp_changed = true;
                }
            });
            SettingsRow::new("Base 8D Rotation Speed").show(ui, |ui| {
                if ui.add(Slider::new(&mut app.dsp.eight_d_speed, 0.06..=0.45).width(180.0)).changed() {
                    dsp_changed = true;
                }
                ui.caption(&format!("{:.2} Hz", app.dsp.eight_d_speed));
            });
        }
    });

    if dsp_changed {
        app.sync_dsp_to_engine();
    }
}

fn tab_lyrics(app: &mut AetherApp, ui: &mut Ui) {
    section(ui, "Synced Lyrics Display", |ui| {
        SettingsRow::new("Smooth Horizontal Fill-Sweep Highlight").icon(Icon::Mic, Color::PURPLE).show(ui, |ui| {
            ui.add(Toggle::new(&mut app.lyrics_fill_mode));
        });
        SettingsRow::new("Lyrics Font Scale").icon(Icon::Sliders, Color::BLUE).show(ui, |ui| {
            ui.add(Slider::new(&mut app.lyrics_font_scale, 0.8..=1.5).width(180.0));
            ui.caption(&format!("{:.0}%", app.lyrics_font_scale * 100.0));
        });
    });
}

fn tab_appearance(app: &mut AetherApp, ui: &mut Ui) {
    let mut changed = false;
    section(ui, "Display & Motion", |ui| {
        SettingsRow::new("UI Zoom Scale (Ctrl + / - / 0)").icon(Icon::Eye, Color::BLUE).show(ui, |ui| {
            if ui.add(Slider::new(&mut app.glass.ui_zoom, 0.85..=1.25).step(0.05).width(180.0)).changed() {
                changed = true;
            }
            ui.caption(&format!("{:.0}%", app.glass.ui_zoom * 100.0));
        });
        SettingsRow::new("Reduce Motion (Calm Springs)").icon(Icon::Moon, Color::INDIGO).show(ui, |ui| {
            if ui.add(Toggle::new(&mut app.glass.reduce_motion)).changed() {
                changed = true;
            }
        });
        ui.space(6.0);
        if ui.add(Button::new("Open Full Themes & Liquid Glass Studio").icon(Icon::Palette).prominent()).clicked() {
            app.navigate(ui.ctx, Route::Themes);
        }
    });
    if changed {
        app.save_glass_prefs();
    }
}

fn tab_performance(app: &mut AetherApp, ui: &mut Ui, _info: &FrameInfo) {
    section(ui, "Graphics & Battery", |ui| {
        SettingsRow::new("Liquid Glass Visual Quality").icon(Icon::Flash, Color::YELLOW).show(ui, |ui| {
            let mut q_idx = match ui.ctx.quality {
                Quality::Auto => 0,
                Quality::Full => 1,
                Quality::Reduced => 2,
                Quality::Low => 3,
            };
            if ui.add(Segmented::new(&mut q_idx, &["Auto", "Full", "Reduced", "Low"]).fit()).changed() {
                ui.ctx.quality = match q_idx {
                    1 => Quality::Full,
                    2 => Quality::Reduced,
                    3 => Quality::Low,
                    _ => Quality::Auto,
                };
            }
        });
        SettingsRow::new("Energy Saver Mode (Cap Animations to 30 FPS)")
            .icon(Icon::Moon, Color::GREEN)
            .show(ui, |ui| {
                ui.add(Toggle::new(&mut app.energy_saver));
            });
    });

    ui.space(10.0);

    section(ui, "Offline Audio Disk Cache", |ui| {
        let mb = app.resolver.cache_size_bytes() as f64 / (1024.0 * 1024.0);
        ui.secondary(&format!(
            "Currently using {:.1} MB / {} MB (tracks play in <15 ms offline)",
            mb, app.max_cache_mb
        ));
        let mut cap_f = app.max_cache_mb as f32;
        SettingsRow::new("Max Cache Size").show(ui, |ui| {
            if ui.add(Slider::new(&mut cap_f, 256.0..=4096.0).step(256.0).width(190.0)).changed() {
                app.max_cache_mb = cap_f as u64;
                let _ = app.db.set_setting("audio_cache_mb", &app.max_cache_mb.to_string());
            }
            ui.caption(&format!("{} MB", app.max_cache_mb));
        });
        if ui.add(Button::new("Clear Audio Cache").icon(Icon::Trash).tinted(Color::RED).small()).clicked() {
            let _ = app.resolver.clear_cache();
            ui.ctx.toast(Some(Icon::Check), "Offline audio cache cleared");
        }
    });
}

fn tab_local_files(app: &mut AetherApp, ui: &mut Ui) {
    section(ui, "Local Audio Folders (MP3, FLAC, M4A, AAC, OGG, WAV)", |ui| {
        ui.secondary("Tip: You can also drag & drop any music folder or audio file directly onto the Aether GPU window!");
        ui.space(6.0);
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::new(&mut app.local_folder_input)
                    .hint(r"C:\Users\muham\Music")
                    .width((ui.available_width() - 120.0).max(180.0)),
            );
            if ui.prominent_button("Add Folder").clicked() && !app.local_folder_input.trim().is_empty() {
                let p = app.local_folder_input.trim().to_string();
                let _ = app.db.add_local_folder(&p);
                app.local_folders = app.db.get_local_folders().unwrap_or_default();
                app.local_folder_input.clear();
                app.trigger_local_scan(ui.ctx);
            }
        });

        ui.space(6.0);
        let folders = app.local_folders.clone();
        for f in folders {
            ui.horizontal(|ui| {
                ui.label(&f);
                ui.spacer();
                if ui.add(Button::icon_only(Icon::Trash).plain().small()).clicked() {
                    let _ = app.db.remove_local_folder(&f);
                    app.local_folders = app.db.get_local_folders().unwrap_or_default();
                    app.trigger_local_scan(ui.ctx);
                }
            });
        }
        ui.space(6.0);
        if ui.add(Button::new("Rescan Local Files").icon(Icon::Folder)).clicked() {
            app.trigger_local_scan(ui.ctx);
        }
    });
}

fn tab_connections(app: &mut AetherApp, ui: &mut Ui) {
    section(ui, "YouTube Account (Audio Playback & VPN Anti-Bot)", |ui| {
        if app.ytm_status.connected {
            let mut who = app
                .ytm_status
                .account_name
                .clone()
                .unwrap_or_else(|| "Google Account".to_string());
            if let Some(ref handle) = app.ytm_status.handle {
                if !handle.is_empty() {
                    who.push_str(&format!(" ({handle})"));
                }
            }
            ui.horizontal(|ui| {
                ui.strong(&format!("Connected as {who}"));
                ui.spacer();
                if ui
                    .add(Button::new("Reconnect").icon(Icon::Link).small())
                    .clicked()
                {
                    app.trigger_youtube_login(ui.ctx);
                }
                if ui
                    .add(Button::new("Disconnect").tinted(Color::RED).small())
                    .clicked()
                {
                    let _ = ytm::ytm_disconnect(&app.db);
                    app.ytm_status = ytm::ytm_get_status(&app.db).unwrap_or_default();
                    ui.ctx.toast(Some(Icon::Info), "Disconnected YouTube session");
                }
            });
            ui.space(4.0);
            ui.caption("Signed-in YouTube session is active for both InnerTube & yt-dlp audio streaming.");
        } else {
            ui.secondary(
                "Sign in with your Google / YouTube account in a dedicated native popup window to fix HTTP 403 and VPN 'Sign in to confirm you're not a bot' errors.",
            );
            ui.space(6.0);
            let lbl = if app.yt_login_pending {
                "Waiting for Google Sign-In..."
            } else {
                "Sign in with YouTube"
            };
            if ui
                .add(Button::new(lbl).icon(Icon::Play).prominent())
                .clicked()
            {
                app.trigger_youtube_login(ui.ctx);
            }
        }
    });

    ui.space(12.0);

    section(ui, "Spotify Account & Library Sync", |ui| {
        if app.spotify_status.connected {
            ui.horizontal(|ui| {
                ui.strong(&format!(
                    "Connected as {}",
                    app.spotify_status
                        .display_name
                        .as_deref()
                        .unwrap_or("Spotify User")
                ));
                ui.spacer();
                if ui.add(Button::new("Sync Now").icon(Icon::Flash).prominent().small()).clicked() {
                    app.trigger_spotify_sync(ui.ctx);
                }
                if ui.add(Button::new("Reconnect").small()).clicked() {
                    app.trigger_spotify_login(ui.ctx);
                }
                if ui.add(Button::new("Disconnect").tinted(Color::RED).small()).clicked() {
                    let _ = spotify::spotify_disconnect(&app.db);
                    app.spotify_status = spotify::spotify_get_status(&app.db).unwrap_or_default();
                    ui.ctx.toast(Some(Icon::Info), "Disconnected Spotify session");
                }
            });
        } else {
            ui.secondary("Sign in cleanly via popup window or paste your Spotify Web Player sp_dc cookie.");
            ui.space(6.0);
            let lbl = if app.spotify_login_pending {
                "Waiting for Spotify Sign-In..."
            } else {
                "Sign in with Spotify"
            };
            if ui
                .add(Button::new(lbl).icon(Icon::User).prominent())
                .clicked()
            {
                app.trigger_spotify_login(ui.ctx);
            }
        }

        ui.space(6.0);
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::new(&mut app.sp_dc_input)
                    .password()
                    .hint("Or paste Spotify sp_dc cookie directly...")
                    .width((ui.available_width() - 140.0).max(180.0)),
            );
            if ui.button("Connect sp_dc").clicked() && !app.sp_dc_input.trim().is_empty() {
                let val = app.sp_dc_input.clone();
                app.trigger_connect_sp_dc(ui.ctx, val);
            }
        });

        ui.space(6.0);
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::new(&mut app.import_url_input)
                    .hint("Import any public Spotify Playlist / Album URL (no login needed)...")
                    .width((ui.available_width() - 140.0).max(180.0)),
            );
            if ui.button("Import URL").clicked() && !app.import_url_input.trim().is_empty() {
                let url = app.import_url_input.clone();
                app.import_url_input.clear();
                app.trigger_import_url(ui.ctx, url);
            }
        });
    });

    ui.space(12.0);

    section(ui, "Manual YouTube Cookies (Optional Fallback)", |ui| {
        ui.secondary(
            "Only needed if you prefer importing an external Netscape cookies.txt or raw Cookie header manually instead of using 'Sign in with YouTube' above.",
        );
        ui.space(6.0);
        ui.caption("Path to YouTube cookies.txt file:");
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::new(&mut app.yt_cookies_path_input)
                    .hint(r"e.g. C:\Users\muham\Downloads\youtube_cookies.txt")
                    .width((ui.available_width() - 100.0).max(180.0)),
            );
            if ui.button("Save Path").clicked() {
                let _ = app
                    .db
                    .set_setting("yt_cookies_path", app.yt_cookies_path_input.trim());
                ui.ctx.toast(Some(Icon::Check), "Saved YouTube cookies.txt path");
            }
        });

        ui.space(6.0);
        ui.caption("Or raw YouTube Cookie header:");
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::new(&mut app.yt_cookie_header_input)
                    .password()
                    .hint("SAPISID=...; SID=...; ...")
                    .width((ui.available_width() - 100.0).max(180.0)),
            );
            if ui.button("Save Header").clicked() {
                let _ = app
                    .db
                    .set_setting("yt_cookie_header", app.yt_cookie_header_input.trim());
                ui.ctx.toast(Some(Icon::Check), "Saved YouTube Cookie header");
            }
        });
    });
}
