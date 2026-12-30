//! Home view: Hero Now-Playing Aurora card ("Surprise Me"), inline Afterglow streak strip,
//! content filter chips, Quick Picks 2-column grid, and horizontal scrolling Pathfinder shelves.

use chrono::Timelike;
use rust_glass::context::Cursor;
use rust_glass::prelude::*;

use crate::models::{format_ms, HomeCard, Track};
use crate::state::{AetherApp, Route};

pub fn show(app: &mut AetherApp, ui: &mut Ui) {
    let pal = app.current_palette;

    // 1. Greeting Header + Inline Afterglow Streak Pill
    let hour = chrono::Local::now().hour();
    let greeting = match hour {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        18..=22 => "Good evening",
        _ => "After hours",
    };

    ui.horizontal(|ui| {
        ui.vertical(320.0, |ui| {
            ui.spacing = 2.0;
            ui.heading(greeting);
            let sub = if let Some(ref name) = app.spotify_status.display_name {
                format!("Welcome back, {name} • {} liked songs ready", app.favorites.len())
            } else {
                format!("Aether GPU • {} tracks in library", app.favorites.len() + app.local_tracks.len())
            };
            ui.secondary(&sub);
        });
        ui.spacer();
        if ui
            .add(Button::new("Surprise Me").icon(Icon::Flash).prominent())
            .clicked()
        {
            app.surprise_me(ui.ctx);
        }
        if ui
            .add(Button::new("Themes").icon(Icon::Palette))
            .clicked()
        {
            app.navigate(ui.ctx, Route::Themes);
        }
    });

    ui.space(6.0);

    // 2. Hero Split Banner: Now Playing / Showcase + Inline Afterglow Streak Mini-Card
    let avail_w = ui.available_width();
    if avail_w > 640.0 {
        ui.horizontal(|ui| {
            let left_w = (avail_w * 0.62).max(340.0);
            let right_w = (avail_w - left_w - 14.0).max(220.0);

            ui.vertical(left_w, |ui| {
                hero_now_card(app, ui, pal);
            });
            ui.vertical(right_w, |ui| {
                inline_afterglow_card(app, ui, pal);
            });
        });
    } else {
        hero_now_card(app, ui, pal);
        inline_afterglow_card(app, ui, pal);
    }

    ui.space(8.0);

    // 3. Content Filter Chips (All / Music / Mixes & Playlists)
    ui.horizontal(|ui| {
        ui.add(Segmented::new(&mut app.home_chip, &["All", "Music", "Mixes & Playlists"]).fit());
        ui.spacer();
        if app.syncing_spotify {
            ui.spinner();
            ui.caption("Syncing Spotify...");
        }
    });

    ui.space(6.0);

    // 4. Quick Picks (2-column compact jump-back-in grid from playlists & favorites)
    let quick_playlists: Vec<(String, String, String, usize)> = app
        .playlists
        .iter()
        .take(6)
        .map(|p| (p.id.clone(), p.name.clone(), p.artwork_url.clone(), p.track_count))
        .collect();

    if !quick_playlists.is_empty() && app.home_chip != 1 {
        let cols = if ui.available_width() > 760.0 { 3 } else { 2 };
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
                    let bg = Color::white(0.06 + hov * 0.08);
                    p.fill(r.rect, 14.0, bg);
                    p.stroke(r.rect, 14.0, 1.0, Color::white(0.07 + hov * 0.12));
                    let art_r = Rect::from_min_size(r.rect.min + vec2(4.0, 4.0), vec2(48.0, 48.0));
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

fn hero_now_card(app: &mut AetherApp, ui: &mut Ui, pal: crate::themes::Palette) {
    let w = ui.available_width();
    let r = ui.allocate_response(vec2(w, 138.0), Sense::Click);
    let hov = ui.ctx.animate_bool(r.id.with("hero_h"), r.hovered, Tuning::SNAP);
    if r.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }

    let cur_opt = app.current_track.clone();
    let (title, sub, meta, art_url) = if let Some(ref tr) = cur_opt {
        let m = format!(
            "{} • {} • {}",
            if app.audio_snap.is_playing { "NOW PLAYING" } else { "READY TO RESUME" },
            if tr.album.is_empty() { "Single" } else { &tr.album },
            format_ms(tr.duration_ms)
        );
        (tr.title.clone(), tr.artist.clone(), m, tr.artwork_url.clone())
    } else {
        (
            "Aether Pure-Rust GPU".to_string(),
            "Liquid Glass Engine • WASAPI Native DSP".to_string(),
            "PICK ANY SONG OR HIT SURPRISE ME".to_string(),
            String::new(),
        )
    };

    let img = app.covers.get_or_request(ui.ctx, &art_url);
    let text_w = (w - 150.0).max(80.0);
    let badge_l = ui.layout_text(&meta, &TextStyle::new(11.0).weight(Weight::Semibold).truncate(text_w));
    let title_l = ui.layout_text(&title, &TextStyle::new(22.0).weight(Weight::Bold).truncate(text_w));
    let sub_l = ui.layout_text(&sub, &TextStyle::new(14.0).truncate(text_w));

    {
        let mut p = ui.painter();
        p.gradient(
            r.rect,
            22.0,
            pal.accent.alpha(0.18 + hov * 0.06),
            pal.bg_top.alpha(0.72),
            vec2(1.0, 0.4),
        );
        p.stroke(r.rect, 22.0, 1.0, pal.accent.alpha(0.28 + hov * 0.18));

        let art_r = Rect::from_min_size(r.rect.min + vec2(14.0, 14.0), vec2(110.0, 110.0));
        p.shadow(art_r.translate(vec2(0.0, 6.0)), 16.0, 18.0, Color::black(0.42));
        p.image(art_r, 16.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);

        // Mini live equalizer bars overlay on art while playing
        if app.audio_snap.is_playing {
            let bx0 = art_r.min.x + 12.0;
            let by1 = art_r.max.y - 10.0;
            for i in 0..8 {
                let bh = (app.audio_snap.bands[i * 3] * 26.0).max(4.0);
                p.fill(
                    rect(bx0 + i as f32 * 11.0, by1 - bh, 6.0, bh),
                    Corner::Capsule,
                    pal.accent.alpha(0.88),
                );
            }
        }

        let tx = art_r.max.x + 18.0;
        p.text(vec2(tx, r.rect.min.y + 22.0), &badge_l, pal.accent);
        p.text(vec2(tx, r.rect.min.y + 42.0), &title_l, Color::WHITE);
        p.text(vec2(tx, r.rect.min.y + 74.0), &sub_l, Color::white(0.75));
    }

    if r.clicked() {
        if cur_opt.is_some() {
            app.expanded_open = true;
        } else {
            app.surprise_me(ui.ctx);
        }
    }
}

fn inline_afterglow_card(app: &mut AetherApp, ui: &mut Ui, pal: crate::themes::Palette) {
    let w = ui.available_width();
    let r = ui.allocate_response(vec2(w, 138.0), Sense::Click);
    let hov = ui.ctx.animate_bool(r.id.with("ag_h"), r.hovered, Tuning::SNAP);
    if r.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }

    let today_m = app.stats.today_ms / 60_000;
    let week_m = app.stats.week_ms / 60_000;
    let streak = app.stats.streak_days;
    let label_l = ui.layout_text("AFTERGLOW RECAP", &TextStyle::new(11.0).weight(Weight::Semibold));
    let stat_l = ui.layout_text(
        &format!("{today_m}m today  •  {week_m}m 7d  •  {streak}d streak"),
        &TextStyle::new(13.0).weight(Weight::Semibold).truncate((w - 28.0).max(60.0)),
    );
    let cta_l = ui.layout_text("Open 6-slide Story Deck ->", &TextStyle::new(11.5));

    {
        let mut p = ui.painter();
        p.gradient(
            r.rect,
            22.0,
            pal.glow2.alpha(0.20 + hov * 0.08),
            Color::black(0.32),
            vec2(0.0, 1.0),
        );
        p.stroke(r.rect, 22.0, 1.0, Color::white(0.10 + hov * 0.14));
        p.text(r.rect.min + vec2(16.0, 14.0), &label_l, pal.accent);
        p.text(r.rect.min + vec2(16.0, 32.0), &stat_l, Color::WHITE);

        // 7-day sparkline mini-bars
        let max_v = app
            .stats
            .daily_7d_mins
            .iter()
            .copied()
            .fold(10.0_f32, f32::max);
        let chart_w = (w - 32.0).max(80.0);
        let bar_gap = 6.0;
        let bar_w = ((chart_w - bar_gap * 6.0) / 7.0).max(8.0);
        let base_y = r.rect.max.y - 32.0;
        for (i, &mins) in app.stats.daily_7d_mins.iter().enumerate() {
            let bh = ((mins / max_v) * 42.0).max(5.0);
            let bx = r.rect.min.x + 16.0 + i as f32 * (bar_w + bar_gap);
            let col = if i == 6 { pal.accent } else { pal.accent.alpha(0.45) };
            p.fill(rect(bx, base_y - bh, bar_w, bh), 4.0, col);
        }
        p.text(vec2(r.rect.min.x + 16.0, r.rect.max.y - 22.0), &cta_l, Color::white(0.62));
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
        p.fill(r.rect, 18.0, Color::white(0.04 + hov * 0.08));
        p.stroke(r.rect, 18.0, 1.0, Color::white(0.05 + hov * 0.12));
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
