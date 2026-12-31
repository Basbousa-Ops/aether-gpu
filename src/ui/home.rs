//! Home view: Hero Now-Playing Aurora card ("Surprise Me"), inline Afterglow streak strip,
//! content filter chips, Quick Picks 2-column grid, and horizontal scrolling Pathfinder shelves.

use chrono::Timelike;
use rust_glass::context::Cursor;
use rust_glass::prelude::*;

use crate::models::{format_ms, HomeCard, Track};
use crate::state::{AetherApp, Route};

pub fn show(app: &mut AetherApp, ui: &mut Ui) {
    let pal = app.current_palette;

    // 1. Overglow-style Full-Width Cinematic Hero Banner
    let hour = chrono::Local::now().hour();
    let greeting_prefix = match hour {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        18..=22 => "Good evening",
        _ => "After hours",
    };
    let greeting_full = if let Some(ref name) = app.spotify_status.display_name {
        format!("{greeting_prefix}, {name}")
    } else {
        greeting_prefix.to_string()
    };

    hero_overglow_banner(app, ui, pal, &greeting_full);

    ui.space(12.0);

    // 2. Full-Width Horizontal Listening Stats Strip (clickable -> Afterglow)
    inline_afterglow_strip(app, ui, pal);

    ui.space(12.0);

    // 3. Content Filter Chips (All / Music / Mixes & Playlists)
    ui.horizontal(|ui| {
        ui.add(Segmented::new(&mut app.home_chip, &["All", "Music", "Mixes & Playlists"]).fit());
        ui.spacer();
        if app.syncing_spotify {
            ui.spinner();
            ui.caption("Syncing Spotify...");
        }
    });

    ui.space(8.0);

    // 4. Quick Picks (2-column compact jump-back-in grid from playlists & favorites)
    let quick_playlists: Vec<(String, String, String, usize)> = app
        .playlists
        .iter()
        .take(6)
        .map(|p| (p.id.clone(), p.name.clone(), p.artwork_url.clone(), p.track_count))
        .collect();

    if !quick_playlists.is_empty() && app.home_chip != 1 {
        let cols = if ui.available_width() > 680.0 { 3 } else { 2 };
        for row_start in (0..quick_playlists.len()).step_by(cols) {
            ui.grid(cols, 10.0, |ui, c| {
                let Some((pid, pname, art, count)) = quick_playlists.get(row_start + c) else {
                    return;
                };
                let w = ui.available_width();
                let r = ui.allocate_response(vec2(w, 56.0), Sense::Click);
                let hov = ui.ctx.animate_bool(r.id.with("h"), r.hovered, Tuning::SNAP);
                if r.hovered {
                    ui.ctx.cursor = Cursor::Pointer;
                }
                let img = app.covers.get_or_request(ui.ctx, art);
                let title_l = ui.layout_text(
                    pname,
                    &TextStyle::new(13.5).weight(Weight::Semibold).truncate((w - 72.0).max(40.0)),
                );
                let sub_l = ui.layout_text(
                    &format!("{count} tracks"),
                    &TextStyle::new(11.5).truncate((w - 72.0).max(40.0)),
                );
                let tc = ui.surface.text_color();
                let sc = ui.surface.secondary_color();
                {
                    let mut p = ui.painter();
                    if hov > 0.02 {
                        // Luminous multi-tone Overglow bloom behind hovered quick-access tile
                        p.shadow(
                            r.rect.shrink(2.0),
                            14.0,
                            18.0,
                            pal.accent.alpha(0.18 * hov),
                        );
                    }
                    let bg = Color::white(0.06 + hov * 0.09);
                    p.fill(r.rect, 14.0, bg);
                    p.stroke(r.rect, 14.0, 1.0, Color::white(0.08 + hov * 0.16));
                    let art_r = Rect::from_min_size(r.rect.min + vec2(4.0, 4.0), vec2(48.0, 48.0));
                    if hov > 0.02 {
                        p.shadow(art_r, 10.0, 12.0, pal.glow.fade(0.55 * hov));
                    }
                    p.image(art_r, 10.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
                    p.text(vec2(art_r.max.x + 12.0, r.rect.min.y + 11.0), &title_l, tc);
                    p.text(vec2(art_r.max.x + 12.0, r.rect.min.y + 30.0), &sub_l, sc);
                }
                if r.clicked() {
                    app.navigate(ui.ctx, Route::Playlist(pid.clone()));
                }
            });
        }
        ui.space(10.0);
    }

    // 5. Personalized Spotify Pathfinder Home Shelves
    let sections = app.home_sections.clone();
    if !sections.is_empty() {
        for (s_idx, sec) in sections.iter().enumerate() {
            if app.home_chip == 1 && sec.items.is_empty() && sec.cards.iter().all(|c| c.kind != "track") {
                continue;
            }
            if app.home_chip == 2 && sec.cards.iter().all(|c| c.kind == "track") {
                continue;
            }
            if sec.cards.is_empty() && sec.items.is_empty() {
                continue;
            }

            ui.subheading(&sec.title);
            ui.space(2.0);

            let shelf_id: &'static str = match s_idx {
                0 => "shelf_0",
                1 => "shelf_1",
                2 => "shelf_2",
                3 => "shelf_3",
                4 => "shelf_4",
                5 => "shelf_5",
                6 => "shelf_6",
                7 => "shelf_7",
                8 => "shelf_8",
                9 => "shelf_9",
                10 => "shelf_10",
                11 => "shelf_11",
                _ => "shelf_more",
            };

            let cards: Vec<HomeCard> = if !sec.cards.is_empty() {
                sec.cards.clone()
            } else {
                sec.items
                    .iter()
                    .map(|t| HomeCard {
                        id: t.id.clone(),
                        kind: "track".into(),
                        source: t.source.clone(),
                        title: t.title.clone(),
                        subtitle: t.artist.clone(),
                        artwork_url: t.artwork_url.clone(),
                        uri: t
                            .spotify_id
                            .as_deref()
                            .map(|sid| format!("spotify:track:{sid}"))
                            .unwrap_or_else(|| t.id.clone()),
                        track: Some(t.clone()),
                    })
                    .collect()
            };

            ScrollArea::horizontal()
                .id(shelf_id)
                .height(222.0)
                .fade_sides(16.0, 24.0)
                .show(ui, |ui| {
                    ui.spacing = 14.0;
                    for (c_idx, card) in cards.iter().take(16).enumerate() {
                        home_card_tile(app, ui, card, s_idx * 100 + c_idx);
                    }
                });
            ui.space(8.0);
        }
    } else if !app.favorites.is_empty() {
        // Offline / instant library shelf when home feed hasn't arrived yet
        ui.subheading("Recently Liked");
        let favs: Vec<Track> = app.favorites.iter().take(12).cloned().collect();
        let cols = ((ui.available_width() / 172.0) as usize).clamp(2, 6);
        for row in (0..favs.len()).step_by(cols) {
            ui.grid(cols, 14.0, |ui, c| {
                let Some(tr) = favs.get(row + c) else { return };
                let card = HomeCard {
                    id: tr.id.clone(),
                    kind: "track".into(),
                    source: tr.source.clone(),
                    title: tr.title.clone(),
                    subtitle: tr.artist.clone(),
                    artwork_url: tr.artwork_url.clone(),
                    uri: tr.id.clone(),
                    track: Some(tr.clone()),
                };
                home_card_tile(app, ui, &card, 5000 + row + c);
            });
        }
    } else {
        ui.card(|ui| {
            ui.subheading("Connect Spotify or drop Local Audio Files");
            ui.secondary("Open Settings -> Connections to paste your Spotify sp_dc cookie, or drag & drop a music folder anywhere onto Aether GPU.");
            ui.space(6.0);
            if ui.prominent_button("Open Connections").clicked() {
                app.settings_tab = crate::state::SettingsTab::Connections;
                app.navigate(ui.ctx, Route::Settings);
            }
        });
    }
}

fn hero_overglow_banner(
    app: &mut AetherApp,
    ui: &mut Ui,
    pal: crate::themes::Palette,
    greeting: &str,
) {
    let ds = &app.dev_style;
    let w = ui.available_width();
    let h = ds.hero_height.clamp(140.0, 300.0);
    let banner_rect = ui.allocate(vec2(w, h));

    let cur_opt = app.current_track.clone().or_else(|| app.favorites.first().cloned());
    let (track_title, track_artist, art_url, is_fav) = if let Some(ref tr) = cur_opt {
        (
            tr.title.clone(),
            tr.artist.clone(),
            tr.artwork_url.clone(),
            app.favorite_ids.contains(&tr.id),
        )
    } else {
        (
            "Ready to listen".to_string(),
            "Pick any song or hit Surprise me".to_string(),
            String::new(),
            false,
        )
    };

    let img = app.covers.get_or_request(ui.ctx, &art_url);
    let text_w = (w - 230.0).max(160.0);
    let greet_l = ui.layout_text(
        greeting,
        &TextStyle::new(ds.hero_greeting_size).weight(Weight::Heavy).truncate(text_w),
    );
    let title_l = ui.layout_text(
        &track_title,
        &TextStyle::new(ds.hero_title_size).weight(Weight::Bold).truncate(text_w),
    );
    let artist_l = ui.layout_text(&track_artist, &TextStyle::new(13.5).truncate(text_w));

    // Paint cinematic dark gradient card + luminous multi-tone Overglow bloom + circular album art
    {
        let mut p = ui.painter();
        let bass = app.audio_snap.bass.clamp(0.0, 1.0);
        let energy = app.audio_snap.energy.clamp(0.0, 1.0);
        p.gradient(
            banner_rect,
            ds.hero_radius,
            Color::hex(ds.hero_bg_left_hex).alpha(ds.hero_bg_alpha),
            pal.bg_top.lerp(Color::hex(ds.hero_bg_right_hex), 0.5).alpha(ds.hero_bg_alpha),
            vec2(1.0, 0.3),
        );
        // Specular glass border highlight
        p.stroke(banner_rect, ds.hero_radius, 1.1, Color::white(0.13));

        // Luminous multi-tone album art bloom behind the circular artwork
        let art_size = ds.hero_art_size.clamp(80.0, 180.0);
        let art_center = vec2(banner_rect.max.x - 104.0, banner_rect.center().y + 4.0);
        let bloom_primary = Rect::from_center_size(
            art_center + vec2(-10.0, -6.0),
            Vec2::splat(art_size + 42.0 + bass * 20.0),
        );
        let bloom_secondary = Rect::from_center_size(
            art_center + vec2(12.0, 10.0),
            Vec2::splat(art_size + 34.0 + energy * 18.0),
        );
        p.shadow(bloom_primary, Corner::Capsule, 44.0, pal.glow.fade(0.65 + bass * 0.3));
        p.shadow(bloom_secondary, Corner::Capsule, 38.0, pal.glow2.fade(0.55 + energy * 0.3));
        let halo_r = Rect::from_center_size(art_center, Vec2::splat(art_size + 22.0));
        p.fill(halo_r, Corner::Capsule, pal.accent.alpha(0.16 + bass * 0.08));

        // Horizontal audio-wave ribbon bars across the center-right
        let wave_x0 = banner_rect.min.x + 210.0;
        let wave_x1 = art_center.x - art_size * 0.5 - 16.0;
        if ds.hero_show_wave && wave_x1 > wave_x0 + 40.0 {
            let count = 28;
            let step = (wave_x1 - wave_x0) / count as f32;
            let mid_y = banner_rect.center().y + 6.0;
            for i in 0..count {
                let band = app.audio_snap.bands[i % 24];
                let t = i as f32 / count as f32;
                let env = (t * std::f32::consts::PI).sin();
                let amp = (6.0 + env * 22.0 + band * 34.0).min(48.0);
                let x = wave_x0 + i as f32 * step;
                p.fill(
                    rect(x, mid_y - amp * 0.5, (step * 0.45).max(2.0), amp),
                    Corner::Capsule,
                    pal.accent.alpha(0.22 + env * 0.32),
                );
            }
        }

        // Circular album artwork with crisp glowing ring
        let art_r = Rect::from_center_size(art_center, Vec2::splat(art_size));
        p.shadow(art_r.translate(vec2(0.0, 6.0)), Corner::Capsule, 18.0, Color::black(0.45));
        p.image(art_r, Corner::Capsule, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
        p.stroke(art_r, Corner::Capsule, 3.0, pal.accent.alpha(0.75));

        // Crisp white typography on left
        p.text(banner_rect.min + vec2(26.0, 22.0), &greet_l, Color::WHITE);
        p.text(banner_rect.min + vec2(26.0, 74.0), &title_l, Color::WHITE);
        p.text(banner_rect.min + vec2(26.0, 102.0), &artist_l, Color::white(0.66));
    }

    // Action Pills Row inside bottom-left of Hero Banner: [ Play ] [ Surprise me ] [ ♥ ] [ ★ Afterglow ]
    let btn_row = Rect::from_min_size(
        banner_rect.min + vec2(26.0, 144.0),
        vec2((w - 220.0).max(240.0), 42.0),
    );
    ui.row_in_rect("hero_actions", btn_row, |ui| {
        ui.spacing = 10.0;
        let play_lbl = if app.audio_snap.is_playing { "Pause" } else { "Play" };
        if ui
            .add(Button::new(play_lbl).prominent())
            .clicked()
        {
            if app.current_track.is_some() {
                app.toggle_play_pause(ui.ctx);
            } else if let Some(tr) = cur_opt.clone() {
                app.play_single_track(ui.ctx, tr);
            } else {
                app.surprise_me(ui.ctx);
            }
        }
        if ui
            .add(Button::new("Surprise me").icon(Icon::Flash))
            .clicked()
        {
            app.surprise_me(ui.ctx);
        }
        if let Some(ref tr) = cur_opt {
            let heart_btn = if is_fav {
                Button::icon_only(Icon::Heart).tinted(pal.accent)
            } else {
                Button::icon_only(Icon::Heart).plain()
            };
            if ui.add(heart_btn).clicked() {
                app.toggle_like(ui.ctx, tr.clone());
            }
        }
        if ui
            .add(Button::new("Afterglow").icon(Icon::Star))
            .clicked()
        {
            app.afterglow_slide = 0;
            app.navigate(ui.ctx, Route::Afterglow);
        }
    });
}

fn inline_afterglow_strip(app: &mut AetherApp, ui: &mut Ui, pal: crate::themes::Palette) {
    let w = ui.available_width();
    let r = ui.allocate_response(vec2(w, 72.0), Sense::Click);
    let hov = ui.ctx.animate_bool(r.id.with("ag_strip_h"), r.hovered, Tuning::SNAP);
    if r.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }

    let today_m = app.stats.today_ms / 60_000;
    let week_m = app.stats.week_ms / 60_000;
    let streak = app.stats.streak_days;

    let v1 = ui.layout_text(&format!("{today_m} min"), &TextStyle::new(15.5).weight(Weight::Bold));
    let l1 = ui.layout_text("Today", &TextStyle::new(11.5));
    let v2 = ui.layout_text(&format!("{week_m} min"), &TextStyle::new(15.5).weight(Weight::Bold));
    let l2 = ui.layout_text("Last 7 days", &TextStyle::new(11.5));
    let v3 = ui.layout_text(&format!("{streak}"), &TextStyle::new(15.5).weight(Weight::Bold));
    let l3 = ui.layout_text("Days in a row", &TextStyle::new(11.5));

    {
        let mut p = ui.painter();
        p.fill(r.rect, 18.0, Color::white(0.05 + hov * 0.04));
        p.stroke(r.rect, 18.0, 1.0, Color::white(0.07 + hov * 0.08));

        let x1 = r.rect.min.x + 22.0;
        let x2 = r.rect.min.x + (w * 0.28).max(130.0);
        let x3 = r.rect.min.x + (w * 0.54).max(250.0);
        let y_val = r.rect.min.y + 16.0;
        let y_lbl = r.rect.min.y + 39.0;

        p.text(vec2(x1, y_val), &v1, Color::WHITE);
        p.text(vec2(x1, y_lbl), &l1, Color::white(0.55));
        p.text(vec2(x2, y_val), &v2, Color::WHITE);
        p.text(vec2(x2, y_lbl), &l2, Color::white(0.55));
        p.text(vec2(x3, y_val), &v3, Color::WHITE);
        p.text(vec2(x3, y_lbl), &l3, Color::white(0.55));

        // Right-aligned compact 7-day mini bars
        let max_v = app
            .stats
            .daily_7d_mins
            .iter()
            .copied()
            .fold(10.0_f32, f32::max);
        let bar_w = 8.0;
        let bar_gap = 6.0;
        let chart_w = bar_w * 7.0 + bar_gap * 6.0;
        let bx0 = r.rect.max.x - 22.0 - chart_w;
        let base_y = r.rect.max.y - 16.0;
        for (i, &mins) in app.stats.daily_7d_mins.iter().enumerate() {
            let bh = ((mins / max_v) * 38.0).max(4.0);
            let bx = bx0 + i as f32 * (bar_w + bar_gap);
            let col = if i == 6 { pal.accent } else { Color::white(0.24) };
            p.fill(rect(bx, base_y - bh, bar_w, bh), 3.0, col);
        }
    }

    if r.clicked() {
        app.afterglow_slide = 0;
        app.navigate(ui.ctx, Route::Afterglow);
    }
}

fn home_card_tile(app: &mut AetherApp, ui: &mut Ui, card: &HomeCard, morph_seed: usize) {
    let w = 156.0;
    let h = 212.0;
    let r = ui.allocate_response(vec2(w, h), Sense::Click);
    let hov = ui.ctx.animate_bool(r.id.with("tile_h"), r.hovered, Tuning::SNAP);
    if r.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }

    let img = app.covers.get_or_request(ui.ctx, &card.artwork_url);
    let art_slot = Rect::from_min_size(r.rect.min + vec2(8.0, 8.0), vec2(140.0, 140.0));
    let morph_key = Id::new(("cover_morph", card.id.as_str(), morph_seed));
    let shown_art = ui.ctx.morph(morph_key, Id::new("home_grid"), art_slot);

    let title_l = ui.layout_text(
        &card.title,
        &TextStyle::new(13.5).weight(Weight::Semibold).truncate(140.0),
    );
    let sub_l = ui.layout_text(&card.subtitle, &TextStyle::new(11.5).truncate(140.0));
    let corner: Corner = if card.kind == "artist" {
        Corner::Capsule
    } else {
        Corner::Radius(14.0)
    };
    let pal = app.current_palette;

    {
        let mut p = ui.painter();
        if hov > 0.02 {
            // Luminous multi-tone bloom behind hovered album card
            p.shadow(shown_art.translate(vec2(-4.0, 2.0)), corner, 22.0, pal.glow.fade(0.42 * hov));
            p.shadow(shown_art.translate(vec2(4.0, 4.0)), corner, 18.0, pal.glow2.fade(0.32 * hov));
        }
        p.fill(r.rect, 18.0, Color::white(0.04 + hov * 0.08));
        p.stroke(r.rect, 18.0, 1.0, Color::white(0.06 + hov * 0.14));
        p.shadow(shown_art.translate(vec2(0.0, 4.0 + hov * 4.0)), corner, 12.0, Color::black(0.32));
        p.image(shown_art, corner, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);

        // Hover floating play badge on artwork
        if hov > 0.05 {
            let play_r = Rect::from_center_size(
                vec2(art_slot.max.x - 24.0, art_slot.max.y - 24.0 + (1.0 - hov) * 8.0),
                Vec2::splat(36.0),
            );
            p.fill(play_r, Corner::Capsule, pal.play_bg.fade(hov));
            p.icon(play_r.center() + vec2(1.0, 0.0), 16.0, Icon::Play, Color::black(0.92 * hov));
        }

        p.text(vec2(r.rect.min.x + 10.0, art_slot.max.y + 10.0), &title_l, Color::WHITE);
        p.text(vec2(r.rect.min.x + 10.0, art_slot.max.y + 30.0), &sub_l, Color::white(0.62));
    }

    if r.clicked() {
        if card.kind == "track" {
            if let Some(ref tr) = card.track {
                app.play_single_track(ui.ctx, tr.clone());
            }
        } else if card.kind == "artist" {
            let aid = card.uri.rsplit(':').next().unwrap_or(&card.id).to_string();
            app.trigger_open_artist(ui.ctx, aid);
        } else {
            app.trigger_open_entity(ui.ctx, card.uri.clone(), false);
        }
    }
}
