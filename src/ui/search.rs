//! Full Spotify Search (All / Songs / Playlists / Albums / Artists), Top Result,
//! Recent Searches history, and colorful Overglow-style Browse Categories grid.

use rust_glass::context::Cursor;
use rust_glass::input::Key;
use rust_glass::prelude::*;

use crate::models::{format_ms, SpotifySearchEntity, Track};
use crate::state::{AetherApp, SearchTab};

const BROWSE_CATEGORIES: [(&str, &str, u32, u32); 12] = [
    ("Arab", "Arabic Pop & Classics", 0xD946EF, 0x6D28D9),
    ("Phonk", "Drift & Brazilian Phonk", 0xF43F5E, 0x881337),
    ("Pop", "Global Pop Hits", 0x06B6D4, 0x1D4ED8),
    ("Hip-Hop", "Rap & Trap Anthems", 0xF59E0B, 0xB45309),
    ("Chill", "Late Night & Ambient", 0x10B981, 0x065F46),
    ("Gaming", "High Energy Gaming", 0x6366F1, 0x312E81),
    ("Workout", "Beast Mode & Gym", 0xEF4444, 0x991B1B),
    ("New Releases", "Fresh 2026 Drops", 0xEC4899, 0x831843),
    ("Focus", "Deep Work Instrumentals", 0x0EA5E9, 0x0C4A6E),
    ("Rock", "Alt, Indie & Classics", 0xF97316, 0x7C2D12),
    ("Electronic", "House, Techno & Synth", 0x8B5CF6, 0x4C1D95),
    ("Charts", "Top 50 Worldwide", 0x22C55E, 0x14532D),
];

pub fn show(app: &mut AetherApp, ui: &mut Ui) {
    let pal = app.current_palette;

    ui.heading("Search");
    ui.space(4.0);

    // Search Input + Submit + URL Import shortcut
    let mut run_search = false;
    ui.horizontal(|ui| {
        let r = ui.add(
            TextEdit::new(&mut app.global_search)
                .search()
                .hint("Search Spotify & SoundCloud songs, playlists, albums, artists, or paste a URL...")
                .width((ui.available_width() - 120.0).max(200.0)),
        );
        if r.focused && ui.ctx.input.take_key(Key::Enter) {
            run_search = true;
        }
        if ui.prominent_button("Search").clicked() {
            run_search = true;
        }
    });

    if run_search {
        let q = app.global_search.trim().to_string();
        if q.contains("open.spotify.com/") || q.starts_with("spotify:") {
            app.trigger_import_url(ui.ctx, q);
        } else if !q.is_empty() {
            app.trigger_search(ui.ctx, q);
        }
    }

    ui.space(6.0);

    // Recent Searches pills
    if !app.search_history.is_empty() {
        let history = app.search_history.clone();
        ui.horizontal(|ui| {
            ui.caption("Recent:");
            for h in history.iter().take(6) {
                if ui.add(Button::new(h).small()).clicked() {
                    app.trigger_search(ui.ctx, h.clone());
                }
            }
            if ui.add(Button::new("Clear").plain().small()).clicked() {
                let _ = app.db.clear_search_history();
                app.search_history.clear();
            }
        });
        ui.space(6.0);
    }

    if app.search_loading && app.soundcloud_loading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.secondary("Searching Spotify & SoundCloud...");
        });
        return;
    }

    let has_results = app.search_results.top_result.is_some()
        || !app.search_results.tracks.is_empty()
        || !app.search_results.playlists.is_empty()
        || !app.search_results.albums.is_empty()
        || !app.search_results.artists.is_empty()
        || !app.soundcloud_results.is_empty();

    if !has_results {
        // Browse Categories colorful grid
        ui.subheading("Browse All");
        ui.space(6.0);
        let cols = ((ui.available_width() / 195.0) as usize).clamp(2, 4);
        for row_start in (0..BROWSE_CATEGORIES.len()).step_by(cols) {
            ui.grid(cols, 14.0, |ui, c| {
                let Some(&(name, sub, c1, c2)) = BROWSE_CATEGORIES.get(row_start + c) else {
                    return;
                };
                let w = ui.available_width();
                let r = ui.allocate_response(vec2(w, 96.0), Sense::Click);
                let hov = ui.ctx.animate_bool(r.id.with("cat"), r.hovered, Tuning::SNAP);
                if r.hovered {
                    ui.ctx.cursor = Cursor::Pointer;
                }
                let tl = ui.layout_text(name, &TextStyle::new(18.0).weight(Weight::Bold));
                let sl = ui.layout_text(sub, &TextStyle::new(12.0).truncate((w - 28.0).max(40.0)));
                {
                    let mut p = ui.painter();
                    p.gradient(
                        r.rect,
                        18.0,
                        Color::hex(c1).alpha(0.75 + hov * 0.2),
                        Color::hex(c2).alpha(0.88),
                        vec2(0.8, 1.0),
                    );
                    p.stroke(r.rect, 18.0, 1.0, Color::white(0.14 + hov * 0.18));
                    p.text(r.rect.min + vec2(16.0, 16.0), &tl, Color::WHITE);
                    p.text(r.rect.min + vec2(16.0, 44.0), &sl, Color::white(0.80));
                }
                if r.clicked() {
                    app.trigger_search(ui.ctx, name.to_string());
                }
            });
        }
        return;
    }

    // Tabbed Search Results
    let mut tab_idx = match app.search_tab {
        SearchTab::All => 0,
        SearchTab::Songs => 1,
        SearchTab::SoundCloud => 2,
        SearchTab::Playlists => 3,
        SearchTab::Albums => 4,
        SearchTab::Artists => 5,
    };
    ui.add(
        Segmented::new(
            &mut tab_idx,
            &["All", "Songs", "SoundCloud", "Playlists", "Albums", "Artists"],
        )
        .fit(),
    );
    app.search_tab = match tab_idx {
        1 => SearchTab::Songs,
        2 => SearchTab::SoundCloud,
        3 => SearchTab::Playlists,
        4 => SearchTab::Albums,
        5 => SearchTab::Artists,
        _ => SearchTab::All,
    };
    ui.space(8.0);

    let results = app.search_results.clone();
    let sc_results = app.soundcloud_results.clone();

    if app.search_tab == SearchTab::All {
        if let Some(ref top) = results.top_result {
            ui.subheading("Top Result");
            top_result_card(app, ui, top, pal);
            ui.space(8.0);
        }
    }

    if matches!(app.search_tab, SearchTab::All | SearchTab::Songs) && !results.tracks.is_empty() {
        ui.subheading("Songs");
        let limit = if app.search_tab == SearchTab::All { 8 } else { 40 };
        for (i, tr) in results.tracks.iter().take(limit).enumerate() {
            search_track_row(app, ui, tr, &results.tracks, i, pal);
        }
        ui.space(10.0);
    }

    if matches!(app.search_tab, SearchTab::All | SearchTab::SoundCloud) {
        if app.search_tab == SearchTab::SoundCloud && app.soundcloud_loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.secondary("Searching SoundCloud...");
            });
        } else if !sc_results.is_empty() {
            ui.subheading("SoundCloud");
            let limit = if app.search_tab == SearchTab::All { 6 } else { 40 };
            for (i, tr) in sc_results.iter().take(limit).enumerate() {
                search_track_row(app, ui, tr, &sc_results, i, pal);
            }
            ui.space(10.0);
        } else if app.search_tab == SearchTab::SoundCloud {
            ui.secondary("No SoundCloud tracks found for this query.");
        }
    }

    if matches!(app.search_tab, SearchTab::All | SearchTab::Playlists) && !results.playlists.is_empty() {
        ui.subheading("Playlists");
        entity_grid(app, ui, &results.playlists, false);
        ui.space(10.0);
    }

    if matches!(app.search_tab, SearchTab::All | SearchTab::Albums) && !results.albums.is_empty() {
        ui.subheading("Albums");
        entity_grid(app, ui, &results.albums, false);
        ui.space(10.0);
    }

    if matches!(app.search_tab, SearchTab::All | SearchTab::Artists) && !results.artists.is_empty() {
        ui.subheading("Artists");
        entity_grid(app, ui, &results.artists, true);
    }
}

fn top_result_card(
    app: &mut AetherApp,
    ui: &mut Ui,
    top: &SpotifySearchEntity,
    pal: crate::themes::Palette,
) {
    let w = ui.available_width().min(480.0);
    let r = ui.allocate_response(vec2(w, 114.0), Sense::Click);
    let hov = ui.ctx.animate_bool(r.id.with("top_h"), r.hovered, Tuning::SNAP);
    if r.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }
    let img = app.covers.get_or_request(ui.ctx, &top.artwork_url);
    let corner: Corner = if top.kind == "artist" {
        Corner::Capsule
    } else {
        Corner::Radius(14.0)
    };
    let tl = ui.layout_text(&top.title, &TextStyle::new(20.0).weight(Weight::Bold).truncate(w - 130.0));
    let sl = ui.layout_text(
        &format!("{} • {}", top.kind.to_uppercase(), top.subtitle),
        &TextStyle::new(12.5).truncate(w - 130.0),
    );
    {
        let mut p = ui.painter();
        p.gradient(
            r.rect,
            18.0,
            pal.accent.alpha(0.16 + hov * 0.08),
            Color::white(0.05),
            vec2(1.0, 0.5),
        );
        p.stroke(r.rect, 18.0, 1.0, pal.accent.alpha(0.25 + hov * 0.2));
        let ar = Rect::from_min_size(r.rect.min + vec2(12.0, 12.0), vec2(90.0, 90.0));
        p.image(ar, corner, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
        p.text(vec2(ar.max.x + 16.0, r.rect.min.y + 26.0), &tl, Color::WHITE);
        p.text(vec2(ar.max.x + 16.0, r.rect.min.y + 56.0), &sl, pal.accent);
    }
    if r.clicked() {
        open_search_entity(app, ui.ctx, top);
    }
}

fn search_track_row(
    app: &mut AetherApp,
    ui: &mut Ui,
    tr: &Track,
    all_tracks: &[Track],
    idx: usize,
    pal: crate::themes::Palette,
) {
    let w = ui.available_width();
    let r = ui.allocate_response(vec2(w, 54.0), Sense::Click);
    let hov = ui.ctx.animate_bool(r.id.with("sr"), r.hovered, Tuning::SNAP);
    let is_active = app.current_track.as_ref().map(|c| c.id.as_str()) == Some(tr.id.as_str());
    let is_liked = app.favorite_ids.contains(&tr.id);
    if r.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }

    let img = app.covers.get_or_request(ui.ctx, &tr.artwork_url);
    let title_w = (w - 220.0).max(80.0);
    let tl = ui.layout_text(&tr.title, &TextStyle::new(14.0).weight(Weight::Semibold).truncate(title_w));
    let sl = ui.layout_text(&tr.artist, &TextStyle::new(12.0).truncate(title_w));
    let dur_l = ui.layout_text(&format_ms(tr.duration_ms), &TextStyle::new(12.5));

    let like_r = Rect::from_center_size(vec2(r.rect.max.x - 84.0, r.rect.center().y), Vec2::splat(30.0));
    let q_r = Rect::from_center_size(vec2(r.rect.max.x - 50.0, r.rect.center().y), Vec2::splat(30.0));

    {
        let mut p = ui.painter();
        if is_active || hov > 0.01 {
            let bg = if is_active {
                pal.accent.alpha(0.16)
            } else {
                Color::white(0.07 * hov)
            };
            p.fill(r.rect, 12.0, bg);
        }
        let ar = Rect::from_min_size(r.rect.min + vec2(8.0, 6.0), vec2(42.0, 42.0));
        p.image(ar, 8.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
        p.text(
            vec2(ar.max.x + 12.0, r.rect.min.y + 9.0),
            &tl,
            if is_active { pal.accent } else { Color::WHITE },
        );
        p.text(vec2(ar.max.x + 12.0, r.rect.min.y + 29.0), &sl, Color::white(0.62));
        p.icon(
            like_r.center(),
            16.0,
            Icon::Heart,
            if is_liked { Color::PINK } else { Color::white(0.35 + hov * 0.35) },
        );
        p.icon(q_r.center(), 15.0, Icon::Plus, Color::white(0.45 + hov * 0.4));
        p.text(
            vec2(r.rect.max.x - 34.0 - dur_l.size.x * 0.5, r.rect.center().y - dur_l.size.y * 0.5),
            &dur_l,
            Color::white(0.55),
        );
    }

    if r.clicked() {
        if let Some(pt) = r.pointer {
            if like_r.contains(pt) {
                app.toggle_like(ui.ctx, tr.clone());
                return;
            }
            if q_r.contains(pt) {
                app.add_to_queue(ui.ctx, tr.clone());
                return;
            }
        }
        app.play_track_in_list(ui.ctx, all_tracks.to_vec(), idx);
    }
}

fn entity_grid(app: &mut AetherApp, ui: &mut Ui, items: &[SpotifySearchEntity], round: bool) {
    let cols = ((ui.available_width() / 168.0) as usize).clamp(2, 6);
    for start in (0..items.len()).step_by(cols) {
        ui.grid(cols, 14.0, |ui, c| {
            let Some(item) = items.get(start + c) else {
                return;
            };
            let w = ui.available_width();
            let h = w + 56.0;
            let r = ui.allocate_response(vec2(w, h), Sense::Click);
            let hov = ui.ctx.animate_bool(r.id.with("eg"), r.hovered, Tuning::SNAP);
            if r.hovered {
                ui.ctx.cursor = Cursor::Pointer;
            }
            let img = app.covers.get_or_request(ui.ctx, &item.artwork_url);
            let corner: Corner = if round { Corner::Capsule } else { Corner::Radius(14.0) };
            let tl = ui.layout_text(&item.title, &TextStyle::new(13.5).weight(Weight::Semibold).truncate(w - 14.0));
            let sl = ui.layout_text(&item.subtitle, &TextStyle::new(11.5).truncate(w - 14.0));
            {
                let mut p = ui.painter();
                p.fill(r.rect, 16.0, Color::white(0.04 + hov * 0.08));
                let ar = Rect::from_min_size(r.rect.min + vec2(8.0, 8.0), vec2(w - 16.0, w - 16.0));
                p.image(ar, corner, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
                p.text(vec2(r.rect.min.x + 10.0, ar.max.y + 8.0), &tl, Color::WHITE);
                p.text(vec2(r.rect.min.x + 10.0, ar.max.y + 28.0), &sl, Color::white(0.60));
            }
            if r.clicked() {
                open_search_entity(app, ui.ctx, item);
            }
        });
    }
}

fn open_search_entity(app: &mut AetherApp, ctx: &mut Context, ent: &SpotifySearchEntity) {
    if ent.kind == "track" {
        if let Some(ref tr) = ent.track {
            app.play_single_track(ctx, tr.clone());
        }
    } else if ent.kind == "artist" {
        let aid = ent.uri.rsplit(':').next().unwrap_or(&ent.id).to_string();
        app.trigger_open_artist(ctx, aid);
    } else {
        app.trigger_open_entity(ctx, ent.uri.clone(), false);
    }
}
