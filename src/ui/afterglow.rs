//! Afterglow Listening Stats & Animated 6-Slide Wrapped-Style Story Deck backed by live `aether.db`.

use rust_glass::prelude::*;

use crate::state::AetherApp;

const STORY_SLIDES: usize = 6;

pub fn show(app: &mut AetherApp, ui: &mut Ui) {
    let pal = app.current_palette;
    let stats = app.stats.clone();

    ui.horizontal(|ui| {
        ui.vertical(360.0, |ui| {
            ui.spacing = 2.0;
            ui.heading("Afterglow");
            ui.secondary("Your live listening story & play history from aether.db.");
        });
        ui.spacer();
        if ui.add(Button::new("Refresh Stats").icon(Icon::Flash)).clicked() {
            if let Ok(s) = app.db.get_stats() {
                app.stats = s;
            }
        }
    });

    ui.space(10.0);

    // 1. 6-Slide Animated Wrapped Story Deck Card
    let w = ui.available_width();
    let card_h = 268.0;
    let r = ui.allocate_response(vec2(w, card_h), Sense::Hover).rect;

    let slide_palettes: [(u32, u32); STORY_SLIDES] = [
        (0x6D28D9, 0x0F172A),
        (0xE11D48, 0x1E1B4B),
        (0x0284C7, 0x082F49),
        (0x059669, 0x064E3B),
        (0xD97706, 0x451A03),
        (0x9333EA, 0x09090B),
    ];
    let sidx = app.afterglow_slide % STORY_SLIDES;
    let (c1, c2) = slide_palettes[sidx];

    let total_hours = stats.total_ms as f64 / 3_600_000.0;
    let top_track = stats.top_tracks.first();
    let top_artist = stats.top_artists.first();

    let (kicker, big_stat, detail, art_url) = match sidx {
        0 => (
            "SLIDE 1 OF 6 • TOTAL LISTENING",
            format!("{:.1} Hours", total_hours),
            format!(
                "{} total plays across {} unique tracks and {} artists.",
                stats.total_plays, stats.unique_tracks, stats.unique_artists
            ),
            top_track.map(|t| t.artwork_url.clone()).unwrap_or_default(),
        ),
        1 => (
            "SLIDE 2 OF 6 • YOUR #1 ANTHEM",
            top_track
                .map(|t| t.name.clone())
                .unwrap_or_else(|| "Play more songs!".into()),
            top_track
                .map(|t| format!("by {} • {} plays ({} min)", t.subtitle, t.play_count, t.total_ms / 60_000))
                .unwrap_or_else(|| "Your most replayed song will appear here.".into()),
            top_track.map(|t| t.artwork_url.clone()).unwrap_or_default(),
        ),
        2 => (
            "SLIDE 3 OF 6 • TOP ARTIST",
            top_artist
                .map(|a| a.name.clone())
                .unwrap_or_else(|| "No top artist yet".into()),
            top_artist
                .map(|a| format!("{} plays • {} minutes together", a.play_count, a.total_ms / 60_000))
                .unwrap_or_else(|| "Keep listening to crown your #1 artist.".into()),
            top_artist.map(|a| a.artwork_url.clone()).unwrap_or_default(),
        ),
        3 => (
            "SLIDE 4 OF 6 • LISTENING STREAK",
            format!("{} Day Streak", stats.streak_days),
            format!(
                "{} min today • {} min in the last 7 days.",
                stats.today_ms / 60_000,
                stats.week_ms / 60_000
            ),
            String::new(),
        ),
        4 => {
            let names: Vec<String> = stats
                .top_tracks
                .iter()
                .take(4)
                .enumerate()
                .map(|(i, t)| format!("{}. {}", i + 1, t.name))
                .collect();
            (
                "SLIDE 5 OF 6 • YOUR TOP ROTATION",
                format!("Top {} Tracks", stats.top_tracks.len().min(5)),
                if names.is_empty() {
                    "Start playing tracks to build your rotation.".into()
                } else {
                    names.join("   •   ")
                },
                top_track.map(|t| t.artwork_url.clone()).unwrap_or_default(),
            )
        }
        _ => (
            "SLIDE 6 OF 6 • LIBRARY PULSE",
            format!("{} Liked Songs", app.favorites.len()),
            format!(
                "{} playlists • {} local audio files • Powered by Aether.",
                app.playlists.len(),
                app.local_tracks.len()
            ),
            top_track.map(|t| t.artwork_url.clone()).unwrap_or_default(),
        ),
    };

    let art_img = if !art_url.is_empty() {
        Some(app.covers.get_or_request(ui.ctx, &art_url))
    } else {
        None
    };

    let kl = ui.layout_text(kicker, &TextStyle::new(12.0).weight(Weight::Semibold));
    let bl = ui.layout_text(&big_stat, &TextStyle::new(36.0).weight(Weight::Bold).truncate((w - 220.0).max(160.0)));
    let dl = ui.layout_text(&detail, &TextStyle::new(14.5).wrap((w - 220.0).max(160.0)));

    {
        let mut p = ui.painter();
        p.gradient(
            r,
            24.0,
            Color::hex(c1).alpha(0.78),
            Color::hex(c2).alpha(0.92),
            vec2(0.8, 1.0),
        );
        p.stroke(r, 24.0, 1.2, Color::white(0.18));

        // Top story progress segments
        let seg_gap = 6.0;
        let seg_w = (w - 48.0 - seg_gap * (STORY_SLIDES as f32 - 1.0)) / STORY_SLIDES as f32;
        for i in 0..STORY_SLIDES {
            let col = if i <= sidx { Color::WHITE } else { Color::white(0.24) };
            p.fill(
                rect(r.min.x + 24.0 + i as f32 * (seg_w + seg_gap), r.min.y + 18.0, seg_w, 3.5),
                Corner::Capsule,
                col,
            );
        }

        if let Some(img) = art_img {
            let ar = Rect::from_min_size(vec2(r.max.x - 184.0, r.min.y + 54.0), vec2(156.0, 156.0));
            p.shadow(ar.translate(vec2(-6.0, 4.0)), 18.0, 32.0, pal.glow.fade(0.65));
            p.shadow(ar.translate(vec2(0.0, 8.0)), 18.0, 22.0, Color::black(0.45));
            p.image(ar, 18.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
            p.stroke(ar, 18.0, 1.1, Color::white(0.22));
        }

        p.text(r.min + vec2(28.0, 48.0), &kl, Color::white(0.78));
        p.text(r.min + vec2(28.0, 74.0), &bl, Color::WHITE);
        p.text(r.min + vec2(28.0, 128.0), &dl, Color::white(0.84));
    }

    ui.space(6.0);
    ui.horizontal(|ui| {
        if ui.add(Button::new("Previous").icon(Icon::ChevronLeft)).clicked() {
            app.afterglow_slide = (app.afterglow_slide + STORY_SLIDES - 1) % STORY_SLIDES;
        }
        ui.spacer();
        ui.add(PageDots::new(&mut app.afterglow_slide, STORY_SLIDES));
        ui.spacer();
        if ui.add(Button::new("Next Slide").icon(Icon::ChevronRight).prominent()).clicked() {
            app.afterglow_slide = (app.afterglow_slide + 1) % STORY_SLIDES;
        }
    });

    ui.space(14.0);

    // 2. Two-Column Full Stats Dashboard: Top Tracks & Top Artists
    ui.grid(2, 16.0, |ui, col| {
        if col == 0 {
            ui.card(|ui| {
                ui.subheading("Top Tracks");
                ui.space(4.0);
                if stats.top_tracks.is_empty() {
                    ui.secondary("No plays recorded yet.");
                } else {
                    for (i, item) in stats.top_tracks.iter().take(10).enumerate() {
                        ui.horizontal(|ui| {
                            ui.caption(&format!("{:2}.", i + 1));
                            let img = app.covers.get_or_request(ui.ctx, &item.artwork_url);
                            ui.image(img, vec2(34.0, 34.0), 7.0);
                            ui.vertical((ui.available_width() - 80.0).max(80.0), |ui| {
                                ui.spacing = 0.0;
                                ui.strong(&item.name);
                                ui.caption(&item.subtitle);
                            });
                            ui.spacer();
                            ui.styled_text(
                                &format!("{}x", item.play_count),
                                TextStyle::new(12.5).weight(Weight::Semibold),
                                pal.accent,
                            );
                        });
                    }
                }
            });
        } else {
            ui.card(|ui| {
                ui.subheading("Top Artists");
                ui.space(4.0);
                if stats.top_artists.is_empty() {
                    ui.secondary("No artist stats recorded yet.");
                } else {
                    for (i, item) in stats.top_artists.iter().take(10).enumerate() {
                        ui.horizontal(|ui| {
                            ui.caption(&format!("{:2}.", i + 1));
                            let img = app.covers.get_or_request(ui.ctx, &item.artwork_url);
                            ui.image(img, vec2(34.0, 34.0), Corner::Capsule);
                            ui.vertical((ui.available_width() - 90.0).max(80.0), |ui| {
                                ui.spacing = 0.0;
                                ui.strong(&item.name);
                                ui.caption(&format!("{} min", item.total_ms / 60_000));
                            });
                            ui.spacer();
                            ui.styled_text(
                                &format!("{} plays", item.play_count),
                                TextStyle::new(12.5).weight(Weight::Semibold),
                                pal.accent,
                            );
                        });
                    }
                }
            });
        }
    });
}
