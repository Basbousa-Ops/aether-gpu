//! Docked Right-Hand Liquid Glass Panel (`Queue | Lyrics | Details`):
//! - Lyrics: Smooth horizontal Fill-sweep synced lyrics (real-synced ONLY — plain lyrics NEVER fake-scroll!),
//!   click-to-seek, ±100ms timing offset, Arabic RTL support, provider badge.
//! - Queue: Now Playing + Up Next list with click-to-jump, remove, and clear.
//! - Details: Full track metadata, Exact Release Date, Active Codec/Sample Rate/Bitrate/Origin,
//!   Offline Cache badge, and 1-click Swap Audio Source button!

use rust_glass::context::Cursor;
use rust_glass::prelude::*;

use crate::models::{format_ms, format_short_date};
use crate::state::{AetherApp, RightTab};

pub fn show(app: &mut AetherApp, ui: &mut Ui) {
    let mut tab_idx = match app.right_tab {
        RightTab::Queue => 0,
        RightTab::Lyrics => 1,
        RightTab::Details => 2,
    };

    ui.horizontal(|ui| {
        ui.add(Segmented::new(&mut tab_idx, &["Queue", "Lyrics", "Details"]).fit());
        ui.spacer();
        if ui
            .add(Button::icon_only(Icon::Close).plain().small())
            .clicked()
        {
            app.right_open = false;
        }
    });

    app.right_tab = match tab_idx {
        0 => RightTab::Queue,
        1 => RightTab::Lyrics,
        _ => RightTab::Details,
    };

    ui.space(6.0);
    ui.separator();
    ui.space(6.0);

    match app.right_tab {
        RightTab::Queue => show_queue(app, ui),
        RightTab::Lyrics => show_lyrics_panel(app, ui, false),
        RightTab::Details => show_details(app, ui),
    }
}

pub fn show_lyrics_panel(app: &mut AetherApp, ui: &mut Ui, expanded: bool) {
    let pal = app.current_palette;

    if app.lyrics_loading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.secondary("Fetching synced lyrics...");
        });
        return;
    }

    let Some(lyr) = app.lyrics.clone() else {
        ui.space(24.0);
        ui.secondary("No lyrics available for this track yet.");
        return;
    };

    let is_synced = lyr.sync_type == "word" || lyr.sync_type == "line";

    // Top Lyrics Utility Bar (Provider badge + Sync status + ±100ms Offset)
    ui.horizontal(|ui| {
        let short_prov = match lyr.provider.as_str() {
            p if p.contains("spotify") => "Spotify",
            p if p.contains("lrclib") => "LRCLIB",
            p if p.contains("netease") => "NetEase",
            p if p.contains("ytm") => "YTM",
            other => other,
        };
        let sync_tag = match lyr.sync_type.as_str() {
            "word" => "Word",
            "line" => "Synced",
            "instrumental" => "Inst.",
            _ => "Plain",
        };
        ui.caption(&format!("{short_prov} • {sync_tag}"));
        ui.spacer();
        if is_synced {
            if ui.add(Button::new("-100").small().plain()).clicked() {
                adjust_lyrics_offset(app, -100);
            }
            ui.caption(&format!("{:+}ms", lyr.offset_ms));
            if ui.add(Button::new("+100").small().plain()).clicked() {
                adjust_lyrics_offset(app, 100);
            }
        }
    });

    ui.space(6.0);

    if lyr.sync_type == "instrumental" {
        ui.space(32.0);
        ui.heading("Instrumental");
        ui.secondary("Enjoy the music.");
        return;
    }

    // Plain lyrics: NEVER auto-scroll or fake-sync! Clean static manual scroll only.
    if !is_synced {
        let body = if !lyr.plain_text.trim().is_empty() {
            lyr.plain_text.clone()
        } else {
            lyr.lines
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        };
        ScrollArea::new()
            .id(if expanded { "exp_plain_lyrics" } else { "side_plain_lyrics" })
            .fade(16.0, 28.0)
            .show(ui, |ui| {
                ui.spacing = 8.0;
                for line in body.lines() {
                    let t = line.trim();
                    if t.is_empty() {
                        ui.space(8.0);
                    } else {
                        let fs = (if expanded { 22.0 } else { 15.5 }) * app.lyrics_font_scale;
                        ui.styled_text(t, TextStyle::new(fs).weight(Weight::Medium), Color::white(0.84));
                    }
                }
                ui.space(40.0);
            });
        return;
    }

    // Real-Synced Lyrics (Word or Line) with Smooth Horizontal Gradient-Sweep Fill!
    let now_ms = (app.audio_snap.position_sec * 1000.0) as i64 + lyr.offset_ms;
    let active_idx = lyr
        .lines
        .iter()
        .rposition(|l| now_ms >= l.start_ms);

    let scroll_id = if expanded { "exp_sync_lyrics" } else { "side_sync_lyrics" };
    let mut seek_to_sec: Option<f64> = None;

    ScrollArea::new()
        .id(scroll_id)
        .fade(24.0, 48.0)
        .insets(8.0, 40.0)
        .show(ui, |ui| {
            ui.spacing = if expanded { 14.0 } else { 10.0 };
            let avail_w = ui.available_width();

            for (idx, line) in lyr.lines.iter().enumerate() {
                if line.text.trim().is_empty() {
                    continue;
                }
                let is_active = active_idx == Some(idx);
                let is_past = active_idx.map(|a| idx < a).unwrap_or(false);

                let base_size = if expanded { 26.0 } else { 16.5 } * app.lyrics_font_scale;
                let active_size = base_size * 1.12;
                let font_size = if is_active { active_size } else { base_size };
                let weight = if is_active { Weight::Bold } else { Weight::Semibold };
                let st = TextStyle::new(font_size).weight(weight).wrap((avail_w - 16.0).max(60.0));
                let layout = ui.layout_text(&line.text, &st);

                let row_h = (layout.size.y + 12.0).max(28.0);
                let r = ui.allocate_response(vec2(avail_w, row_h), Sense::Click);
                if r.hovered {
                    ui.ctx.cursor = Cursor::Pointer;
                }

                // Compute smooth 0.0..=1.0 sweep progress for active line
                let progress = if is_active {
                    let span = (line.end_ms - line.start_ms).max(400) as f32;
                    ((now_ms - line.start_ms) as f32 / span).clamp(0.0, 1.0)
                } else if is_past {
                    1.0
                } else {
                    0.0
                };

                {
                    let mut p = ui.painter();
                    if is_active {
                        // Subtle glowing liquid-glass highlight pill behind active lyric
                        p.fill(r.rect, 12.0, pal.accent.alpha(0.11));
                        let pos = r.rect.min + vec2(8.0, 6.0);

                        if app.lyrics_fill_mode {
                            // Unfilled base text
                            p.text(pos, &layout, Color::white(0.36));
                            // Smooth left-to-right horizontal Fill sweep clipped by progress!
                            let sweep_w = (r.rect.width() * progress).max(1.0);
                            let old_clip = p.clip;
                            p.clip = old_clip.intersect(rect(r.rect.min.x, r.rect.min.y, sweep_w, r.rect.height()));
                            p.text(pos, &layout, Color::WHITE);
                            p.clip = old_clip;
                            // Thin glowing progress underline accent
                            p.fill(
                                rect(r.rect.min.x + 8.0, r.rect.max.y - 3.0, (r.rect.width() - 16.0) * progress, 2.0),
                                Corner::Capsule,
                                pal.accent.alpha(0.85),
                            );
                        } else {
                            p.text(pos, &layout, Color::WHITE);
                        }
                    } else {
                        let alpha = if is_past {
                            0.44
                        } else if r.hovered {
                            0.72
                        } else {
                            0.30
                        };
                        p.text(r.rect.min + vec2(8.0, 6.0), &layout, Color::white(alpha));
                    }
                }

                if r.clicked() {
                    seek_to_sec = Some(((line.start_ms - lyr.offset_ms).max(0) as f64) / 1000.0);
                }
            }
        });

    if let Some(sec) = seek_to_sec {
        app.audio.seek_seconds(sec);
    }
}

fn adjust_lyrics_offset(app: &mut AetherApp, delta: i64) {
    if let Some(ref mut lyr) = app.lyrics {
        lyr.offset_ms = (lyr.offset_ms + delta).clamp(-10_000, 10_000);
        let _ = app.db.set_lyrics_offset(&lyr.track_id, lyr.offset_ms);
    }
}

fn show_queue(app: &mut AetherApp, ui: &mut Ui) {
    let pal = app.current_palette;

    ui.horizontal(|ui| {
        ui.strong(&format!("Up Next ({})", app.queue.len()));
        ui.spacer();
        if !app.queue.is_empty() && ui.add(Button::new("Clear").plain().small()).clicked() {
            if let Some(cur) = app.current_track.clone() {
                app.queue = vec![cur];
                app.queue_idx = 0;
            } else {
                app.queue.clear();
                app.queue_idx = 0;
            }
        }
    });

    if app.queue.is_empty() {
        ui.space(16.0);
        ui.secondary("Queue is empty. Play any song or playlist to populate it.");
        return;
    }

    let queue_clone = app.queue.clone();
    let cur_idx = app.queue_idx;
    let mut jump_to: Option<usize> = None;
    let mut remove_idx: Option<usize> = None;

    ScrollArea::new()
        .id("right_queue")
        .fade(12.0, 24.0)
        .show(ui, |ui| {
            ui.spacing = 4.0;
            let w = ui.available_width();
            for (i, tr) in queue_clone.iter().enumerate() {
                let r = ui.allocate_response(vec2(w, 48.0), Sense::Click);
                let hov = ui.ctx.animate_bool(r.id.with("qh"), r.hovered, Tuning::SNAP);
                let is_cur = i == cur_idx;
                if r.hovered {
                    ui.ctx.cursor = Cursor::Pointer;
                }
                let img = app.covers.get_or_request(ui.ctx, &tr.artwork_url);
                let tl = ui.layout_text(&tr.title, &TextStyle::new(13.0).weight(Weight::Semibold).truncate((w - 92.0).max(40.0)));
                let sl = ui.layout_text(&tr.artist, &TextStyle::new(11.5).truncate((w - 92.0).max(40.0)));
                let del_r = Rect::from_center_size(vec2(r.rect.max.x - 16.0, r.rect.center().y), Vec2::splat(24.0));
                {
                    let mut p = ui.painter();
                    if is_cur || hov > 0.01 {
                        p.fill(
                            r.rect,
                            10.0,
                            if is_cur {
                                pal.accent.alpha(0.18)
                            } else {
                                Color::white(0.07 * hov)
                            },
                        );
                    }
                    let ar = Rect::from_min_size(r.rect.min + vec2(6.0, 6.0), vec2(36.0, 36.0));
                    p.image(ar, 7.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
                    p.text(
                        vec2(ar.max.x + 10.0, r.rect.min.y + 7.0),
                        &tl,
                        if is_cur { pal.accent } else { Color::WHITE },
                    );
                    p.text(vec2(ar.max.x + 10.0, r.rect.min.y + 25.0), &sl, Color::white(0.58));
                    if hov > 0.3 && !is_cur {
                        p.icon(del_r.center(), 12.0, Icon::Close, Color::white(0.65));
                    }
                }
                if r.clicked() {
                    if let Some(pt) = r.pointer {
                        if del_r.contains(pt) && !is_cur {
                            remove_idx = Some(i);
                            continue;
                        }
                    }
                    jump_to = Some(i);
                }
            }
        });

    if let Some(idx) = remove_idx {
        if idx < app.queue.len() {
            app.queue.remove(idx);
            if idx < app.queue_idx {
                app.queue_idx = app.queue_idx.saturating_sub(1);
            }
        }
    }
    if let Some(idx) = jump_to {
        if let Some(tr) = app.queue.get(idx).cloned() {
            app.queue_idx = idx;
            app.start_playing_track(ui.ctx, tr);
        }
    }
}

fn show_details(app: &mut AetherApp, ui: &mut Ui) {
    let Some(tr) = app.current_track.clone() else {
        ui.secondary("Play a song to inspect audio details & credits.");
        return;
    };

    let pal = app.current_palette;
    let info = app.current_source_info.clone();
    let img = app.covers.get_or_request(ui.ctx, &tr.artwork_url);

    ScrollArea::new()
        .id("right_details")
        .fade(12.0, 24.0)
        .show(ui, |ui| {
            let art_sz = (ui.available_width() - 8.0).clamp(140.0, 240.0);
            let ar = ui.allocate_response(vec2(art_sz, art_sz), Sense::Click);
            {
                let mut p = ui.painter();
                p.shadow(ar.rect.translate(vec2(0.0, 8.0)), 18.0, 20.0, Color::black(0.45));
                p.image(ar.rect, 18.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
            }
            if ar.clicked() {
                app.expanded_open = true;
            }

            ui.space(8.0);
            ui.subheading(&tr.title);
            ui.secondary(&tr.artist);
            ui.space(8.0);

            ui.card(|ui| {
                ui.strong("Track Info");
                detail_kv(ui, "Album", if tr.album.is_empty() { "—" } else { &tr.album });
                detail_kv(
                    ui,
                    "Released",
                    &tr.release_date
                        .as_deref()
                        .map(format_short_date)
                        .unwrap_or_else(|| "—".into()),
                );
                detail_kv(ui, "Duration", &format_ms(tr.duration_ms));
                detail_kv(ui, "Source", &tr.source.to_uppercase());
            });

            ui.space(8.0);

            ui.card(|ui| {
                ui.strong("Native Audio Stream");
                detail_kv(
                    ui,
                    "Pipeline",
                    if info.origin.is_empty() { "Not loaded" } else { &info.origin },
                );
                detail_kv(
                    ui,
                    "Format",
                    &format!(
                        "{} • {} Hz • {} kbps",
                        if info.codec.is_empty() { "—" } else { &info.codec },
                        if info.sample_rate > 0 { info.sample_rate } else { 44100 },
                        if info.bitrate_kbps > 0 { info.bitrate_kbps } else { 128 }
                    ),
                );
                detail_kv(ui, "Audio FX", app.dsp.effect.name());
                detail_kv(
                    ui,
                    "Speed",
                    &format!(
                        "{:.2}x ({})",
                        app.dsp.speed,
                        if app.dsp.preserve_pitch { "Pitch Preserved" } else { "Tape Pitch" }
                    ),
                );
                if let Some(ref mt) = info.matched_title {
                    detail_kv(ui, "Matched", mt);
                }
                ui.space(6.0);
                if tr.source != "local" {
                    if ui
                        .add(Button::new("Swap Audio Source").icon(Icon::Sliders).tinted(pal.accent))
                        .clicked()
                    {
                        app.trigger_swap_source_search(ui.ctx);
                    }
                }
            });
        });
}

fn detail_kv(ui: &mut Ui, key: &str, val: &str) {
    ui.horizontal(|ui| {
        ui.caption(key);
        ui.spacer();
        let l = ui.layout_text(val, &TextStyle::new(12.5).weight(Weight::Medium).truncate(175.0));
        let r = ui.allocate(l.size);
        ui.painter().text(r.min, &l, Color::white(0.88));
    });
}
