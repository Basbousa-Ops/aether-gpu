//! Full Spotify Artist Page: Hero Banner, Monthly Listeners & Followers, Popular Top Tracks
//! with Playcounts, Discography grid, About bio, and "Don't play this artist" local blocklist.

use rust_glass::context::Cursor;
use rust_glass::prelude::*;

use crate::models::format_ms;
use crate::state::AetherApp;

pub fn show(app: &mut AetherApp, ui: &mut Ui) {
    let Some(detail) = app.artist_detail.clone() else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.secondary("Loading artist profile...");
        });
        return;
    };

    let pal = app.current_palette;
    let w = ui.available_width();
    let img_url = detail.header_url.as_deref().unwrap_or(&detail.artwork_url);
    let art_img = app.covers.get_or_request(ui.ctx, img_url);
    let avatar_img = app.covers.get_or_request(ui.ctx, &detail.artwork_url);

    let is_blocked = app.is_artist_blocked(&detail.name);

    // 1. Hero Banner
    let hr = ui.allocate_response(vec2(w, 200.0), Sense::Hover).rect;
    let stats_line = match (detail.monthly_listeners, detail.followers) {
        (Some(m), Some(f)) => format!(
            "{} monthly listeners • {} followers",
            format_big_num(m),
            format_big_num(f)
        ),
        (Some(m), None) => format!("{} monthly listeners", format_big_num(m)),
        (None, Some(f)) => format!("{} followers", format_big_num(f)),
        _ => "Verified Artist".to_string(),
    };
    let name_l = ui.layout_text(&detail.name, &TextStyle::new(34.0).weight(Weight::Bold).truncate(w - 190.0));
    let sub_l = ui.layout_text(&stats_line, &TextStyle::new(13.5).weight(Weight::Medium));

    {
        let mut p = ui.painter();
        p.image(hr, 24.0, art_img, rect(0.0, 0.0, 1.0, 1.0), Color::white(0.45));
        p.gradient(hr, 24.0, Color::black(0.15), Color::black(0.82), vec2(0.0, 1.0));
        p.stroke(hr, 24.0, 1.0, Color::white(0.14));

        let av = Rect::from_min_size(hr.min + vec2(20.0, 34.0), vec2(132.0, 132.0));
        p.shadow(av.translate(vec2(0.0, 6.0)), Corner::Capsule, 18.0, Color::black(0.45));
        p.image(av, Corner::Capsule, avatar_img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);

        let tx = av.max.x + 22.0;
        p.text(vec2(tx, hr.min.y + 62.0), &name_l, Color::WHITE);
        p.text(vec2(tx, hr.min.y + 108.0), &sub_l, pal.accent);
    }

    ui.space(10.0);

    // 2. Action Buttons
    ui.horizontal(|ui| {
        if ui.add(Button::new("Play Top Tracks").icon(Icon::Play).prominent()).clicked()
            && !detail.top_tracks.is_empty()
        {
            app.play_track_in_list(ui.ctx, detail.top_tracks.clone(), 0);
        }
        if ui.add(Button::new("Follow / Save").icon(Icon::Heart)).clicked() {
            app.trigger_save_entity_to_library(ui.ctx, detail.uri.clone(), None);
        }
        let block_label = if is_blocked {
            "Unblock Artist"
        } else {
            "Don't play this artist"
        };
        if ui.add(Button::new(block_label).icon(Icon::Close)).clicked() {
            if let Ok(now_blocked) = app.db.toggle_blocked_artist(&detail.name) {
                app.blocked_artists = app.db.get_blocked_artists().unwrap_or_default();
                ui.ctx.toast(
                    Some(Icon::Info),
                    if now_blocked {
                        format!("Blocked '{}' from playback", detail.name)
                    } else {
                        format!("Unblocked '{}'", detail.name)
                    },
                );
            }
        }
    });

    ui.space(12.0);

    // 3. Popular Top Tracks
    if !detail.top_tracks.is_empty() {
        ui.subheading("Popular");
        ui.space(4.0);
        for (i, tr) in detail.top_tracks.iter().enumerate() {
            let rw = ui.available_width();
            let r = ui.allocate_response(vec2(rw, 52.0), Sense::Click);
            let hov = ui.ctx.animate_bool(r.id.with("at"), r.hovered, Tuning::SNAP);
            if r.hovered {
                ui.ctx.cursor = Cursor::Pointer;
            }
            let is_active =
                app.current_track.as_ref().map(|c| c.id.as_str()) == Some(tr.id.as_str());
            let img = app.covers.get_or_request(ui.ctx, &tr.artwork_url);
            let nl = ui.layout_text(&(i + 1).to_string(), &TextStyle::new(13.0));
            let tl = ui.layout_text(
                &tr.title,
                &TextStyle::new(14.0).weight(Weight::Semibold).truncate((rw - 240.0).max(80.0)),
            );
            let pl = ui.layout_text(
                tr.play_count_text.as_deref().unwrap_or(""),
                &TextStyle::new(12.0),
            );
            let dl = ui.layout_text(&format_ms(tr.duration_ms), &TextStyle::new(12.5));

            {
                let mut p = ui.painter();
                if is_active || hov > 0.01 {
                    p.fill(
                        r.rect,
                        12.0,
                        if is_active {
                            pal.accent.alpha(0.16)
                        } else {
                            Color::white(0.07 * hov)
                        },
                    );
                }
                let cy = r.rect.center().y;
                p.text(vec2(r.rect.min.x + 14.0, cy - nl.size.y * 0.5), &nl, Color::white(0.5));
                let ar = Rect::from_min_size(r.rect.min + vec2(40.0, 6.0), vec2(40.0, 40.0));
                p.image(ar, 8.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
                p.text(
                    vec2(ar.max.x + 12.0, cy - tl.size.y * 0.5),
                    &tl,
                    if is_active { pal.accent } else { Color::WHITE },
                );
                p.text(vec2(r.rect.max.x - 165.0, cy - pl.size.y * 0.5), &pl, Color::white(0.55));
                p.text(vec2(r.rect.max.x - 52.0, cy - dl.size.y * 0.5), &dl, Color::white(0.55));
            }

            if r.clicked() {
                app.play_track_in_list(ui.ctx, detail.top_tracks.clone(), i);
            }
        }
        ui.space(14.0);
    }

    // 4. Discography Grid
    if !detail.albums.is_empty() {
        ui.subheading("Discography");
        ui.space(6.0);
        let cols = ((ui.available_width() / 168.0) as usize).clamp(2, 6);
        for start in (0..detail.albums.len()).step_by(cols) {
            ui.grid(cols, 14.0, |ui, c| {
                let Some(alb) = detail.albums.get(start + c) else {
                    return;
                };
                let cw = ui.available_width();
                let r = ui.allocate_response(vec2(cw, cw + 52.0), Sense::Click);
                let hov = ui.ctx.animate_bool(r.id.with("da"), r.hovered, Tuning::SNAP);
                if r.hovered {
                    ui.ctx.cursor = Cursor::Pointer;
                }
                let img = app.covers.get_or_request(ui.ctx, &alb.artwork_url);
                let tl = ui.layout_text(&alb.title, &TextStyle::new(13.0).weight(Weight::Semibold).truncate(cw - 14.0));
                let sl = ui.layout_text(
                    alb.release_year.as_deref().unwrap_or(&alb.subtitle),
                    &TextStyle::new(11.5).truncate(cw - 14.0),
                );
                {
                    let mut p = ui.painter();
                    p.fill(r.rect, 16.0, Color::white(0.04 + hov * 0.08));
                    let ar = Rect::from_min_size(r.rect.min + vec2(8.0, 8.0), vec2(cw - 16.0, cw - 16.0));
                    p.image(ar, 12.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
                    p.text(vec2(r.rect.min.x + 10.0, ar.max.y + 8.0), &tl, Color::WHITE);
                    p.text(vec2(r.rect.min.x + 10.0, ar.max.y + 26.0), &sl, Color::white(0.55));
                }
                if r.clicked() {
                    app.trigger_open_entity(ui.ctx, alb.uri.clone(), false);
                }
            });
        }
        ui.space(14.0);
    }

    // 5. About Bio
    if !detail.bio.trim().is_empty() {
        ui.card(|ui| {
            ui.subheading("About");
            ui.secondary(&detail.bio);
        });
    }
}

fn format_big_num(n: i64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1e3)
    } else {
        n.to_string()
    }
}
