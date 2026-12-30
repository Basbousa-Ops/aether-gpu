//! Virtualized Playlist / Liked Songs / Recents / Local Files view:
//! - Cover-tinted hero header with `ctx.morph` cover animation
//! - In-playlist Search + Sort (Custom, Title, Artist, Date Added, Release Date Newest & OLDEST, Duration, Plays!)
//! - Plays count column, Date Added (1970 filtered), Exact Release Date column
//! - Play All, Shuffle Mix, + Save to Library, Download / Cache Offline (`↓`), Add Folder (Local Files)
//! - Virtualized `ScrollArea::show_rows` so 10,000+ songs scroll at 120 fps!

use rust_glass::context::Cursor;
use rust_glass::prelude::*;

use crate::models::{format_ms, format_short_date, Playlist, PlaylistSort, Track};
use crate::state::AetherApp;

pub struct PlaylistHeaderMeta {
    pub id: String,
    pub badge: String,
    pub title: String,
    pub description: String,
    pub artwork_url: String,
    pub remote_uri: Option<String>,
    pub can_save_to_library: bool,
    pub is_local_files: bool,
}

pub fn show_collection(
    app: &mut AetherApp,
    ui: &mut Ui,
    meta: PlaylistHeaderMeta,
    tracks: &[Track],
    remote_playlist_for_save: Option<Playlist>,
) {
    let pal = app.current_palette;

    // 1. Cover-tinted Hero Header
    let w = ui.available_width();
    let art_img = app.covers.get_or_request(ui.ctx, &meta.artwork_url);
    let art_accent = app.covers.accent_for(&meta.artwork_url).unwrap_or(pal.accent);

    let header_r = ui.allocate_response(vec2(w, 186.0), Sense::Hover).rect;
    let art_slot = Rect::from_min_size(header_r.min + vec2(18.0, 18.0), vec2(150.0, 150.0));
    let morph_key = Id::new(("cover_morph", meta.id.as_str()));
    let shown_art = ui.ctx.morph(morph_key, Id::new("playlist_detail"), art_slot);

    let total_ms: i64 = tracks.iter().map(|t| t.duration_ms.max(0)).sum();
    let total_min = total_ms / 60_000;
    let summary_text = if total_min >= 60 {
        format!("{} tracks • {} hr {} min", tracks.len(), total_min / 60, total_min % 60)
    } else {
        format!("{} tracks • {} min", tracks.len(), total_min)
    };

    let tw = (w - 200.0).max(120.0);
    let badge_l = ui.layout_text(&meta.badge, &TextStyle::new(11.5).weight(Weight::Semibold));
    let title_l = ui.layout_text(&meta.title, &TextStyle::new(28.0).weight(Weight::Bold).truncate(tw));
    let desc_l = ui.layout_text(&meta.description, &TextStyle::new(13.0).truncate(tw));
    let sum_l = ui.layout_text(&summary_text, &TextStyle::new(12.5).weight(Weight::Medium));

    {
        let mut p = ui.painter();
        p.gradient(
            header_r,
            24.0,
            art_accent.alpha(0.24),
            Color::black(0.32),
            vec2(0.4, 1.0),
        );
        p.stroke(header_r, 24.0, 1.0, art_accent.alpha(0.24));
        p.shadow(shown_art.translate(vec2(0.0, 8.0)), 18.0, 22.0, Color::black(0.45));
        p.image(shown_art, 18.0, art_img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);

        let tx = art_slot.max.x + 22.0;
        p.text(vec2(tx, header_r.min.y + 22.0), &badge_l, art_accent);
        p.text(vec2(tx, header_r.min.y + 42.0), &title_l, Color::WHITE);
        if !meta.description.is_empty() {
            p.text(vec2(tx, header_r.min.y + 82.0), &desc_l, Color::white(0.68));
        }
        p.text(vec2(tx, header_r.min.y + 106.0), &sum_l, Color::white(0.82));
    }

    ui.space(8.0);

    // 2. Action Toolbar (Play, Shuffle Mix, Save to Library, Cache Offline, Search, Sort)
    ui.horizontal(|ui| {
        if ui.add(Button::new("Play").icon(Icon::Play).prominent()).clicked() && !tracks.is_empty() {
            app.shuffle = false;
            app.play_track_in_list(ui.ctx, tracks.to_vec(), 0);
        }
        if ui.add(Button::new("Mix").icon(Icon::Flash)).clicked() && !tracks.is_empty() {
            app.shuffle = true;
            let idx = ((ui.ctx.time * 7919.0) as usize) % tracks.len();
            app.play_track_in_list(ui.ctx, tracks.to_vec(), idx);
        }
        if meta.can_save_to_library {
            if let Some(ref uri) = meta.remote_uri {
                if ui.add(Button::new("Save to Library").icon(Icon::Plus)).clicked() {
                    app.trigger_save_entity_to_library(
                        ui.ctx,
                        uri.clone(),
                        remote_playlist_for_save.clone(),
                    );
                }
            }
        }
        if !meta.is_local_files && !tracks.is_empty() {
            if ui
                .add(Button::new("Cache Offline").icon(Icon::Download))
                .clicked()
            {
                app.trigger_cache_playlist_offline(ui.ctx, meta.title.clone(), tracks.to_vec());
            }
        }
        if meta.is_local_files {
            if ui.add(Button::new("Rescan").icon(Icon::Folder)).clicked() {
                app.trigger_local_scan(ui.ctx);
            }
        }
        ui.spacer();
        ui.add(
            TextEdit::new(&mut app.playlist_search)
                .search()
                .hint("Filter tracks...")
                .width(190.0),
        );
        let sort_labels: Vec<&str> = PlaylistSort::ALL.iter().map(|s| s.label()).collect();
        let mut sort_idx = PlaylistSort::ALL
            .iter()
            .position(|s| *s == app.playlist_sort)
            .unwrap_or(0);
        if ComboBox::new(&mut sort_idx, &sort_labels).width(178.0).show(ui) {
            app.playlist_sort = PlaylistSort::ALL[sort_idx];
        }
    });

    // Local Files quick folder bar
    if meta.is_local_files {
        ui.space(4.0);
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::new(&mut app.local_folder_input)
                    .hint(r"Add music folder path (e.g. C:\Users\muham\Music) or drag & drop folder onto window...")
                    .width((ui.available_width() - 120.0).max(200.0)),
            );
            if ui.button("Add Folder").clicked() && !app.local_folder_input.trim().is_empty() {
                let f = app.local_folder_input.trim().to_string();
                let _ = app.db.add_local_folder(&f);
                app.local_folders = app.db.get_local_folders().unwrap_or_default();
                app.local_folder_input.clear();
                app.trigger_local_scan(ui.ctx);
            }
        });
    }

    ui.space(6.0);

    // 3. Filter & Sort tracks (including Release Date Oldest & Newest!)
    let q = app.playlist_search.trim().to_lowercase();
    let mut visible: Vec<Track> = tracks
        .iter()
        .filter(|t| {
            if q.is_empty() {
                true
            } else {
                t.title.to_lowercase().contains(&q)
                    || t.artist.to_lowercase().contains(&q)
                    || t.album.to_lowercase().contains(&q)
            }
        })
        .cloned()
        .collect();

    sort_tracks(&mut visible, app.playlist_sort);

    if visible.is_empty() {
        ui.space(18.0);
        ui.secondary(if meta.is_local_files {
            "No local audio files indexed yet. Drag & drop MP3, FLAC, M4A, AAC, OGG, or WAV files or a folder directly onto Aether GPU!"
        } else {
            "No matching tracks found."
        });
        return;
    }

    // 4. Table Column Headers
    let table_w = ui.available_width();
    let show_album = table_w > 780.0;
    let show_added = table_w > 640.0;
    let show_release = table_w > 540.0;
    let show_plays = table_w > 900.0;

    let hdr_r = ui.allocate_response(vec2(table_w, 26.0), Sense::Hover).rect;
    {
        let st = TextStyle::new(11.5).weight(Weight::Semibold);
        let c = Color::white(0.45);
        let l_num = ui.layout_text("#", &st);
        let l_title = ui.layout_text("TITLE", &st);
        let l_album = ui.layout_text("ALBUM", &st);
        let l_plays = ui.layout_text("PLAYS", &st);
        let l_added = ui.layout_text("ADDED", &st);
        let l_rel = ui.layout_text("RELEASED", &st);
        let l_dur = ui.layout_text("TIME", &st);
        let mut p = ui.painter();
        p.text(vec2(hdr_r.min.x + 14.0, hdr_r.min.y + 4.0), &l_num, c);
        p.text(vec2(hdr_r.min.x + 48.0, hdr_r.min.y + 4.0), &l_title, c);
        if show_album {
            p.text(vec2(hdr_r.min.x + table_w * 0.44, hdr_r.min.y + 4.0), &l_album, c);
        }
        if show_plays {
            p.text(vec2(hdr_r.max.x - 355.0, hdr_r.min.y + 4.0), &l_plays, c);
        }
        if show_added {
            p.text(vec2(hdr_r.max.x - 265.0, hdr_r.min.y + 4.0), &l_added, c);
        }
        if show_release {
            p.text(vec2(hdr_r.max.x - 168.0, hdr_r.min.y + 4.0), &l_rel, c);
        }
        p.text(vec2(hdr_r.max.x - 52.0, hdr_r.min.y + 4.0), &l_dur, c);
        p.fill(
            rect(hdr_r.min.x, hdr_r.max.y - 1.0, table_w, 1.0),
            0.0,
            Color::white(0.08),
        );
    }

    // 5. Virtualized High-Speed Track List (`show_rows`)
    let list_h = (ui.available_height()).max(260.0);
    let mut play_idx: Option<usize> = None;
    let mut like_track: Option<Track> = None;
    let mut queue_track: Option<Track> = None;
    let mut open_artist_name: Option<String> = None;

    ScrollArea::new()
        .id("playlist_rows")
        .height(list_h)
        .insets(4.0, 128.0)
        .fade(8.0, 24.0)
        .show_rows(ui, 52.0, visible.len(), |ui, range| {
            ui.spacing = 2.0;
            for i in range {
                let tr = &visible[i];
                let r = ui.allocate_response(vec2(table_w, 50.0), Sense::Click);
                let hov = ui.ctx.animate_bool(r.id.with("tr_h"), r.hovered, Tuning::SNAP);
                if r.hovered {
                    ui.ctx.cursor = Cursor::Pointer;
                }
                let is_active =
                    app.current_track.as_ref().map(|c| c.id.as_str()) == Some(tr.id.as_str());
                let is_liked = app.favorite_ids.contains(&tr.id);
                let img = app.covers.get_or_request(ui.ctx, &tr.artwork_url);

                let title_max_x = if show_album {
                    r.rect.min.x + table_w * 0.43
                } else if show_added {
                    r.rect.max.x - 275.0
                } else {
                    r.rect.max.x - 110.0
                };
                let title_w = (title_max_x - (r.rect.min.x + 96.0)).max(60.0);

                let num_l = ui.layout_text(&(i + 1).to_string(), &TextStyle::new(12.5));
                let tl = ui.layout_text(
                    &tr.title,
                    &TextStyle::new(13.8).weight(Weight::Semibold).truncate(title_w),
                );
                let al = ui.layout_text(&tr.artist, &TextStyle::new(12.0).truncate(title_w));
                let alb_l = show_album.then(|| {
                    let aw = ((r.rect.max.x - if show_plays { 365.0 } else { 275.0 })
                        - (r.rect.min.x + table_w * 0.44))
                        .max(40.0);
                    ui.layout_text(&tr.album, &TextStyle::new(12.0).truncate(aw))
                });
                let plays_l = show_plays.then(|| {
                    let txt = tr
                        .play_count_text
                        .as_deref()
                        .map(format_playcount)
                        .unwrap_or_else(|| "—".to_string());
                    ui.layout_text(&txt, &TextStyle::new(12.0).truncate(84.0))
                });
                let added_l = show_added.then(|| {
                    let txt = tr
                        .clean_added_at()
                        .map(format_short_date)
                        .unwrap_or_else(|| "—".to_string());
                    ui.layout_text(&txt, &TextStyle::new(12.0).truncate(88.0))
                });
                let rel_l = show_release.then(|| {
                    let txt = tr
                        .release_date
                        .as_deref()
                        .map(format_short_date)
                        .unwrap_or_else(|| "—".to_string());
                    ui.layout_text(&txt, &TextStyle::new(12.0).truncate(88.0))
                });
                let dur_l = ui.layout_text(&format_ms(tr.duration_ms), &TextStyle::new(12.5));

                let like_btn =
                    Rect::from_center_size(vec2(r.rect.max.x - 78.0, r.rect.center().y), Vec2::splat(28.0));

                {
                    let mut p = ui.painter();
                    if is_active || hov > 0.01 {
                        let bg = if is_active {
                            pal.accent.alpha(0.16)
                        } else {
                            Color::white(0.065 * hov)
                        };
                        p.fill(r.rect, 11.0, bg);
                    }
                    let cy = r.rect.center().y;
                    if is_active && app.audio_snap.is_playing {
                        p.icon(vec2(r.rect.min.x + 20.0, cy), 14.0, Icon::Volume, pal.accent);
                    } else if hov > 0.4 {
                        p.icon(vec2(r.rect.min.x + 20.0, cy), 14.0, Icon::Play, Color::WHITE);
                    } else {
                        p.text(
                            vec2(r.rect.min.x + 14.0, cy - num_l.size.y * 0.5),
                            &num_l,
                            if is_active { pal.accent } else { Color::white(0.45) },
                        );
                    }

                    let ar = Rect::from_min_size(r.rect.min + vec2(44.0, 5.0), vec2(40.0, 40.0));
                    p.image(ar, 8.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
                    p.text(
                        vec2(ar.max.x + 12.0, r.rect.min.y + 8.0),
                        &tl,
                        if is_active { pal.accent } else { Color::WHITE },
                    );
                    p.text(vec2(ar.max.x + 12.0, r.rect.min.y + 27.0), &al, Color::white(0.60));

                    if let Some(ref l) = alb_l {
                        p.text(vec2(r.rect.min.x + table_w * 0.44, cy - l.size.y * 0.5), l, Color::white(0.58));
                    }
                    if let Some(ref l) = plays_l {
                        p.text(vec2(r.rect.max.x - 355.0, cy - l.size.y * 0.5), l, Color::white(0.55));
                    }
                    if let Some(ref l) = added_l {
                        p.text(vec2(r.rect.max.x - 265.0, cy - l.size.y * 0.5), l, Color::white(0.55));
                    }
                    if let Some(ref l) = rel_l {
                        p.text(vec2(r.rect.max.x - 168.0, cy - l.size.y * 0.5), l, Color::white(0.55));
                    }

                    p.icon(
                        like_btn.center(),
                        15.0,
                        Icon::Heart,
                        if is_liked {
                            Color::PINK
                        } else {
                            Color::white(0.22 + hov * 0.45)
                        },
                    );
                    p.text(
                        vec2(r.rect.max.x - 52.0, cy - dur_l.size.y * 0.5),
                        &dur_l,
                        Color::white(0.55),
                    );
                }

                // Native Right-Click Context Menu on every track!
                let mut close_cm = false;
                ContextMenu::new(&r).show(ui.ctx, |ui| {
                    if ui.add(MenuItem::new("Play now").icon(Icon::Play)).clicked() {
                        play_idx = Some(i);
                        close_cm = true;
                    }
                    if ui.add(MenuItem::new("Add to queue").icon(Icon::Plus)).clicked() {
                        queue_track = Some(tr.clone());
                        close_cm = true;
                    }
                    if ui
                        .add(MenuItem::new(if is_liked { "Remove Like" } else { "Like song" }).icon(Icon::Heart))
                        .clicked()
                    {
                        like_track = Some(tr.clone());
                        close_cm = true;
                    }
                    ui.separator();
                    if ui
                        .add(MenuItem::new("Search artist").icon(Icon::Search))
                        .clicked()
                    {
                        open_artist_name = Some(
                            tr.artist
                                .split(',')
                                .next()
                                .unwrap_or(&tr.artist)
                                .trim()
                                .to_string(),
                        );
                        close_cm = true;
                    }
                });
                if close_cm {
                    ContextMenu::close(ui.ctx, &r);
                }

                if r.clicked() {
                    if let Some(pt) = r.pointer {
                        if like_btn.contains(pt) {
                            like_track = Some(tr.clone());
                            continue;
                        }
                    }
                    play_idx = Some(i);
                }
            }
        });

    if let Some(idx) = play_idx {
        app.play_track_in_list(ui.ctx, visible, idx);
    }
    if let Some(tr) = like_track {
        app.toggle_like(ui.ctx, tr);
    }
    if let Some(tr) = queue_track {
        app.add_to_queue(ui.ctx, tr);
    }
    if let Some(aname) = open_artist_name {
        app.trigger_search(ui.ctx, aname);
    }
}

fn sort_tracks(tracks: &mut [Track], sort: PlaylistSort) {
    match sort {
        PlaylistSort::Custom => {}
        PlaylistSort::TitleAsc => {
            tracks.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        }
        PlaylistSort::ArtistAsc => {
            tracks.sort_by(|a, b| a.artist.to_lowercase().cmp(&b.artist.to_lowercase()));
        }
        PlaylistSort::DateAddedDesc => {
            tracks.sort_by(|a, b| {
                let da = a.clean_added_at().unwrap_or("");
                let db = b.clean_added_at().unwrap_or("");
                db.cmp(da)
            });
        }
        PlaylistSort::DateAddedAsc => {
            tracks.sort_by(|a, b| {
                let da = a.clean_added_at().unwrap_or("9999");
                let db = b.clean_added_at().unwrap_or("9999");
                da.cmp(db)
            });
        }
        PlaylistSort::ReleaseDesc => {
            tracks.sort_by(|a, b| {
                let da = a.release_date.as_deref().unwrap_or("");
                let db = b.release_date.as_deref().unwrap_or("");
                db.cmp(da)
            });
        }
        PlaylistSort::ReleaseAsc => {
            // Release Date (Oldest) — missing dates always sort to bottom!
            tracks.sort_by(|a, b| {
                let da = a
                    .release_date
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("9999-99-99");
                let db = b
                    .release_date
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("9999-99-99");
                da.cmp(db)
            });
        }
        PlaylistSort::DurationDesc => {
            tracks.sort_by(|a, b| b.duration_ms.cmp(&a.duration_ms));
        }
        PlaylistSort::PlaysDesc => {
            tracks.sort_by(|a, b| {
                let pa = parse_playcount(a.play_count_text.as_deref());
                let pb = parse_playcount(b.play_count_text.as_deref());
                pb.cmp(&pa)
            });
        }
    }
}

fn parse_playcount(raw: Option<&str>) -> u64 {
    let Some(s) = raw else { return 0 };
    s.chars()
        .filter(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse::<u64>()
        .unwrap_or(0)
}

fn format_playcount(raw: &str) -> String {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if let Ok(n) = digits.parse::<u64>() {
        if n >= 1_000_000_000 {
            format!("{:.2}B", n as f64 / 1e9)
        } else if n >= 1_000_000 {
            format!("{:.1}M", n as f64 / 1e6)
        } else if n >= 1_000 {
            format!("{:.1}K", n as f64 / 1e3)
        } else if n > 0 {
            n.to_string()
        } else {
            raw.to_string()
        }
    } else {
        raw.to_string()
    }
}
