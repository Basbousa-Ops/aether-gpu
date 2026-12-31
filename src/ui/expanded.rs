//! Full-Canvas Expanded Now-Playing View & Cinema Mode:
//! Giant glowing album art + live 32-band GPU FFT spectrum + transport + scene switcher on left,
//! massive smooth horizontal Fill-sweep synced lyrics on right!

use rust_glass::prelude::*;

use crate::models::format_sec;
use crate::scenes::SceneKind;
use crate::state::AetherApp;
use crate::ui::right_panel::show_lyrics_panel;

pub fn show(app: &mut AetherApp, ctx: &mut Context, area: Rect) {
    let pal = app.current_palette;

    region(ctx, "expanded_overlay", area, |ui| {
        // Subtle dark atmospheric veil so lyrics stay razor-sharp over intense scenes
        ui.painter().fill(area, 0.0, Color::black(if app.cinema_mode { 0.42 } else { 0.28 }));

        let pad = 28.0;
        let inner = area.shrink(pad);

        // Top Bar: Back / Cinema toggle / Scene Switcher pills / FX indicator
        let top_bar = Rect::from_min_size(inner.min, vec2(inner.width(), 44.0));
        ui.row_in_rect("exp_top", top_bar, |ui| {
            if ui
                .add(Button::new("Back").icon(Icon::ChevronDown).clear())
                .clicked()
            {
                app.expanded_open = false;
                app.cinema_mode = false;
            }
            if ui
                .add(
                    Button::new(if app.cinema_mode { "Exit Cinema" } else { "Cinema Mode" })
                        .icon(Icon::Eye)
                        .clear()
                        .selected(app.cinema_mode),
                )
                .clicked()
            {
                app.cinema_mode = !app.cinema_mode;
            }
            ui.spacer();
            // Quick Scene cycling pill
            let scene_btn = format!("Scene: {}", app.scene.name());
            if ui.add(Button::new(&scene_btn).icon(Icon::Layers).clear()).clicked() {
                let idx = SceneKind::ALL
                    .iter()
                    .position(|s| *s == app.scene)
                    .unwrap_or(0);
                app.scene = SceneKind::ALL[(idx + 1) % SceneKind::ALL.len()];
                app.save_glass_prefs();
            }
            if ui
                .add(
                    Button::new(if app.lyrics_fill_mode { "Fill Sweep: ON" } else { "Fill Sweep: OFF" })
                        .clear()
                        .small(),
                )
                .clicked()
            {
                app.lyrics_fill_mode = !app.lyrics_fill_mode;
            }
        });

        let body = Rect {
            min: vec2(inner.min.x, top_bar.max.y + 18.0),
            max: vec2(inner.max.x, inner.max.y - 12.0),
        };

        let left_w = (body.width() * 0.44).clamp(290.0, 480.0);
        let left_rect = Rect::from_min_size(body.min, vec2(left_w, body.height()));
        let right_rect = Rect {
            min: vec2(left_rect.max.x + 32.0, body.min.y),
            max: body.max,
        };

        // LEFT COLUMN: Giant Artwork + Live 32-Band FFT Visualizer + Title + Seek + Controls
        ui.in_rect("exp_left", left_rect, |ui| {
            ui.align = Align::Center;
            ui.spacing = 10.0;

            let art_sz = (left_rect.width() - 36.0).min(left_rect.height() - 250.0).clamp(180.0, 360.0);
            let cur_opt = app.current_track.clone();
            let art_url = cur_opt.as_ref().map(|t| t.artwork_url.as_str()).unwrap_or("");
            let img = app.covers.get_or_request(ui.ctx, art_url);

            let ar = ui.allocate_response(vec2(art_sz, art_sz), Sense::Hover).rect;
            let bass = app.audio_snap.bass.clamp(0.0, 1.0);
            let energy = app.audio_snap.energy.clamp(0.0, 1.0);
            let pulse = 1.0 + bass * 0.035;
            let art_draw = Rect::from_center_size(ar.center(), ar.size() * pulse);
            {
                let mut p = ui.painter();
                // Luminous multi-tone album art bloom (dual ambient halos)
                p.shadow(
                    art_draw.translate(vec2(-10.0, 10.0)),
                    26.0,
                    48.0,
                    pal.glow.fade(0.65 + bass * 0.35),
                );
                p.shadow(
                    art_draw.translate(vec2(12.0, 14.0)),
                    26.0,
                    42.0,
                    pal.glow2.fade(0.55 + energy * 0.35),
                );
                p.image(art_draw, 26.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
                p.stroke(art_draw, 26.0, 1.25, Color::white(0.22));
            }

            // Live 32-band GPU FFT Sound Wave Visualizer (centered symmetric wave bars)
            let spec_w = art_sz;
            let spec_r = ui.allocate(vec2(spec_w, 46.0));
            {
                let mut p = ui.painter();
                let bw = spec_w / 32.0;
                let mid_y = spec_r.center().y;
                for i in 0..32 {
                    let v = app.audio_snap.bands[i].clamp(0.05, 1.0);
                    let bh = (v * 40.0).max(4.0);
                    let col = pal.accent.lerp(pal.glow2.alpha(1.0), i as f32 / 31.0);
                    p.fill(
                        rect(
                            spec_r.min.x + i as f32 * bw + 1.5,
                            mid_y - bh * 0.5,
                            (bw - 3.0).max(2.5),
                            bh,
                        ),
                        Corner::Capsule,
                        col.alpha(0.86),
                    );
                }
            }

            if let Some(ref tr) = cur_opt {
                ui.styled_text(
                    &tr.title,
                    TextStyle::new(22.0).weight(Weight::Bold).truncate(left_w - 20.0),
                    Color::WHITE,
                );
                ui.styled_text(
                    &tr.artist,
                    TextStyle::new(15.0).truncate(left_w - 20.0),
                    pal.accent,
                );
            }

            // Interactive Seekbar
            let dur = app.audio_snap.duration_sec.max(1.0);
            let mut pos_frac = (app.audio_snap.position_sec / dur).clamp(0.0, 1.0) as f32;
            let sr = ui.add(
                Slider::new(&mut pos_frac, 0.0..=1.0)
                    .width(art_sz)
                    .tint(pal.accent),
            );
            if sr.changed() {
                app.audio.seek_seconds(pos_frac as f64 * dur);
            }
            ui.horizontal(|ui| {
                ui.caption(&format_sec(app.audio_snap.position_sec));
                ui.spacer();
                ui.caption(&format_sec(app.audio_snap.duration_sec));
            });

            // Transport Controls
            ui.horizontal_centered(|ui| {
                if ui.add(Button::icon_only(Icon::Backward).clear()).clicked() {
                    app.prev_track(ui.ctx);
                }
                let play_ic = if app.audio_snap.is_playing {
                    Icon::Pause
                } else {
                    Icon::Play
                };
                if ui.add(Button::icon_only(play_ic).prominent().large()).clicked() {
                    app.toggle_play_pause(ui.ctx);
                }
                if ui.add(Button::icon_only(Icon::Forward).clear()).clicked() {
                    app.next_track(ui.ctx);
                }
            });
        });

        // RIGHT COLUMN: Massive Smooth Horizontal Gradient-Sweep Synced Lyrics!
        if right_rect.width() > 220.0 {
            ui.in_rect("exp_right", right_rect, |ui| {
                show_lyrics_panel(app, ui, true);
            });
        }
    });
}
