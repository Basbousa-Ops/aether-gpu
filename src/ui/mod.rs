//! Main 3-Column Liquid Glass Shell (`ui/mod.rs`):
//! - Collapsible / resizable Left Glass Sidebar (Quick links, Library Playlists/Albums/Artists, Settings)
//! - Floating Top Glass Toolbar (`Toggle Sidebar`, `< >` Back/Forward, `Home`, Global `Search`, `Sync / Profile`)
//! - Center scrollable content region with smooth blur-in transition (`painter.blur`)
//! - Spring-animated Docked Right-Hand Glass Panel (`Queue | Lyrics | Details`)
//! - Floating Capsule Player Dock (`Corner::Capsule`) + Loopy A-B & Skip Zones Strip +
//!   `1x` Speed & Pitch glass modal + `...` More Controls menu + Swap Audio Source modal

pub mod afterglow;
pub mod artist;
pub mod expanded;
pub mod home;
pub mod playlist;
pub mod right_panel;
pub mod search;
pub mod settings;
pub mod themes_view;

use std::time::{Duration, Instant};

use rust_glass::context::Cursor;
use rust_glass::input::Key;
use rust_glass::prelude::*;

use crate::models::{format_ms, format_sec, format_short_date, AudioEffect, RepeatMode};
use crate::scenes;
use crate::state::{AetherApp, RightTab, Route, SettingsTab};
use crate::ui::playlist::PlaylistHeaderMeta;

pub fn render_app(app: &mut AetherApp, ctx: &mut Context, info: &FrameInfo) {
    // 1. Poll background events, audio snapshot, sleep timer, covers, and hot-reload dev_style.json
    app.poll_background_events(ctx);
    if app.dev_watcher.poll(&mut app.dev_style) {
        app.sidebar_width = app.dev_style.sidebar_width.clamp(190.0, 340.0);
        ctx.toast_icon(Icon::Sliders, format!("Dev hot-reload #{}", app.dev_watcher.reload_count));
        ctx.request_repaint();
    }

    // 2. Apply active Theme + Live Glass Material sliders + DevStyle overrides to `rust-glass` Context
    let accent_override = app.dev_style.accent_override_hex.map(Color::hex).or(app.dynamic_accent);
    let pal = app.glass.apply_to_context(ctx, accent_override);
    ctx.theme.thick.tint = Some(
        Color::hex(app.dev_style.panel_tint_hex)
            .alpha(app.dev_style.panel_tint_alpha.clamp(0.05, 0.95)),
    );
    ctx.theme.thick.tint_follow = app.dev_style.panel_tint_follow.clamp(0.0, 1.0);
    ctx.theme.regular.tint = Some(
        Color::hex(app.dev_style.regular_tint_hex)
            .alpha(app.dev_style.regular_tint_alpha.clamp(0.05, 0.95)),
    );
    app.current_palette = pal;

    // 3. Keyboard Shortcuts (when not typing in a text field)
    handle_shortcuts(app, ctx);

    // 4. Paint live audio-reactive GPU scene onto `ctx.background()` (expanded 64pt for clean edge refraction!)
    let active_cover_img = app
        .current_track
        .as_ref()
        .filter(|t| !t.artwork_url.is_empty())
        .map(|t| app.covers.get_or_request(ctx, &t.artwork_url));
    scenes::paint_scene(
        ctx,
        app.scene,
        pal,
        &app.audio_snap,
        active_cover_img,
        app.glass.reduce_motion,
        app.cinema_mode,
    );

    let screen = ctx.screen;
    let margin = app.dev_style.margin.clamp(4.0, 28.0);

    // 5. Full-canvas Expanded / Cinema mode takes over cleanly when active
    if app.expanded_open || app.cinema_mode {
        expanded::show(app, ctx, screen);
        render_modals(app, ctx);
        return;
    }

    // 6. Animate collapsible Sidebar & Right Panel smoothly on springs
    let target_side_w = if !app.sidebar_open {
        0.0
    } else if app.sidebar_compact {
        76.0
    } else {
        app.sidebar_width.clamp(200.0, 340.0)
    };
    let side_w = ctx.animate(Id::new("sidebar_w"), target_side_w, Tuning::SMOOTH);

    let target_right_w = if app.right_open && screen.width() > 940.0 {
        312.0
    } else {
        0.0
    };
    let right_w = ctx.animate(Id::new("right_w"), target_right_w, Tuning::SMOOTH);

    let dock_h = if app.loopy_open {
        app.dev_style.dock_height + 42.0
    } else {
        app.dev_style.dock_height
    };
    let dock_anim_h = ctx.animate(Id::new("dock_h"), dock_h, Tuning::SMOOTH);

    let side_rect = rect(margin, margin, side_w.max(0.0), (screen.height() - margin * 2.0).max(100.0));
    let right_rect = rect(
        screen.max.x - margin - right_w,
        margin,
        right_w.max(0.0),
        (screen.height() - margin * 2.0 - dock_anim_h - 10.0).max(100.0),
    );

    let center_left = if side_w > 10.0 { side_rect.max.x + 12.0 } else { margin };
    let center_right = if right_w > 10.0 {
        right_rect.min.x - 12.0
    } else {
        screen.max.x - margin
    };
    let center_w = (center_right - center_left).max(320.0);

    let toolbar_h = app.dev_style.toolbar_height.clamp(38.0, 68.0);
    let toolbar_rect = rect(center_left, margin, center_w, toolbar_h);

    let main_rect = Rect {
        min: vec2(center_left, margin),
        max: vec2(center_left + center_w, screen.max.y - margin),
    };

    // 7. Central Scrolling Content Region (drawn BELOW floating toolbar & floating capsule dock so glass bends it!)
    let tuning = ctx.tuning(Tuning::new(0.32, 1.0));
    if app.page_appear.step(1.0, tuning, ctx.dt) {
        ctx.request_repaint();
    }
    let appear = app.page_appear.value;

    region(ctx, "center_page", main_rect, |ui| {
        let is_virtualized_playlist = matches!(
            app.route,
            Route::LikedSongs | Route::Recents | Route::LocalFiles | Route::Playlist(_) | Route::RemotePlaylist
        );

        ui.in_rect("center_inner", main_rect, |ui| {
            if is_virtualized_playlist {
                // Playlist routes own their own virtualized `ScrollArea::show_rows`!
                ui.space(toolbar_h + 12.0);
                ui.padded(vec2(14.0, 0.0), |ui| {
                    render_center_route(app, ui, info);
                });
            } else {
                ScrollArea::new()
                    .id("center_scroll")
                    .insets(toolbar_h + 16.0, dock_anim_h + 28.0)
                    .fade(22.0, 34.0)
                    .show(ui, |ui| {
                        ui.padded(vec2(16.0, 0.0), |ui| {
                            render_center_route(app, ui, info);
                        });
                        ui.space(24.0);
                    });
            }
        });

        // Subtle blur-in page transition (Overglow / iOS 27 signature polish!)
        if appear < 0.99 && !app.glass.reduce_motion {
            ui.painter().blur(main_rect, 18.0, 6.5 * (1.0 - appear));
        }
    });

    // 8. Floating Top Glass Toolbar
    render_top_toolbar(app, ctx, toolbar_rect);

    // 9. Left Floating Glass Sidebar (collapsible + compact covers rail + resizable splitter)
    if side_w > 24.0 {
        render_sidebar(app, ctx, side_rect);

        // Draggable resize handle along right edge of sidebar
        if !app.sidebar_compact && app.sidebar_open {
            let drag_zone = rect(side_rect.max.x - 2.0, margin + 24.0, 10.0, screen.height() - 48.0);
            region(ctx, "sidebar_splitter", drag_zone, |ui| {
                let r = ui.allocate_response(drag_zone.size(), Sense::Drag);
                if r.hovered || r.held {
                    ui.ctx.cursor = Cursor::ResizeHorizontal;
                }
                if r.held {
                    app.sidebar_width = (app.sidebar_width + r.delta.x).clamp(200.0, 340.0);
                }
            });
        }
    }

    // 10. Docked Right-Hand Liquid Glass Panel (`Queue | Lyrics | Details`)
    if right_w > 40.0 {
        Panel::new("right_panel", right_rect)
            .corner(app.glass.corner_radius)
            .padding(14.0)
            .show(ctx, |ui| {
                right_panel::show(app, ui);
            });
    }

    // 11. Floating Capsule Player Dock (spanning center + right area cleanly at the bottom)
    let dock_left = center_left;
    let dock_w = (screen.max.x - margin - dock_left).max(460.0);
    let dock_rect = rect(
        dock_left,
        screen.max.y - margin - dock_anim_h,
        dock_w,
        dock_anim_h,
    );
    render_player_dock(app, ctx, dock_rect);

    // 12. Floating Glass Modals (Speed & Pitch, More Controls, Swap Audio Source, New Playlist)
    render_modals(app, ctx);

    // 13. Live Dev Mode Inspector Overlay (Ctrl+Shift+D)
    crate::dev_style::render_dev_inspector(
        &mut app.dev_style,
        &mut app.dev_watcher,
        &mut app.glass,
        &mut app.dev_inspector_open,
        ctx,
        info,
    );
}

fn render_center_route(app: &mut AetherApp, ui: &mut Ui, info: &FrameInfo) {
    match app.route.clone() {
        Route::Home => home::show(app, ui),
        Route::Search => search::show(app, ui),
        Route::LikedSongs => {
            let favs = app.favorites.clone();
            let art = favs.first().map(|t| t.artwork_url.clone()).unwrap_or_default();
            playlist::show_collection(
                app,
                ui,
                PlaylistHeaderMeta {
                    id: "liked_songs".into(),
                    badge: "SPOTIFY LIBRARY".into(),
                    title: "Liked Songs".into(),
                    description: "Synced 2-way with your Spotify account & stored in aether.db".into(),
                    artwork_url: art,
                    remote_uri: None,
                    can_save_to_library: false,
                    is_local_files: false,
                },
                &favs,
                None,
            );
        }
        Route::Recents => {
            let recents = app.stats.recent_plays.clone();
            let art = recents.first().map(|t| t.artwork_url.clone()).unwrap_or_default();
            playlist::show_collection(
                app,
                ui,
                PlaylistHeaderMeta {
                    id: "recents".into(),
                    badge: "LISTENING HISTORY".into(),
                    title: "Recently Played".into(),
                    description: "Your latest played tracks across Spotify & Local Files".into(),
                    artwork_url: art,
                    remote_uri: None,
                    can_save_to_library: false,
                    is_local_files: false,
                },
                &recents,
                None,
            );
        }
        Route::LocalFiles => {
            let locals = app.local_tracks.clone();
            playlist::show_collection(
                app,
                ui,
                PlaylistHeaderMeta {
                    id: "local_files".into(),
                    badge: "NATIVE LOSSLESS / LOCAL".into(),
                    title: "Local Audio Files".into(),
                    description: "MP3, FLAC, M4A, AAC, OGG & WAV decoded natively by Symphonia".into(),
                    artwork_url: String::new(),
                    remote_uri: None,
                    can_save_to_library: false,
                    is_local_files: true,
                },
                &locals,
                None,
            );
        }
        Route::Playlist(pid) => {
            if let Some(pl) = app.playlists.iter().find(|p| p.id == pid).cloned() {
                playlist::show_collection(
                    app,
                    ui,
                    PlaylistHeaderMeta {
                        id: pl.id.clone(),
                        badge: format!("{} PLAYLIST", pl.source.to_uppercase()),
                        title: pl.name.clone(),
                        description: pl.description.clone(),
                        artwork_url: pl.artwork_url.clone(),
                        remote_uri: None,
                        can_save_to_library: false,
                        is_local_files: false,
                    },
                    &pl.tracks,
                    None,
                );
            } else {
                ui.secondary("Playlist not found.");
            }
        }
        Route::RemotePlaylist => {
            if let Some(pl) = app.remote_playlist.clone() {
                let already_saved = app.playlists.iter().any(|p| p.id == pl.id);
                playlist::show_collection(
                    app,
                    ui,
                    PlaylistHeaderMeta {
                        id: pl.id.clone(),
                        badge: "SPOTIFY PREVIEW".into(),
                        title: pl.name.clone(),
                        description: pl.description.clone(),
                        artwork_url: pl.artwork_url.clone(),
                        remote_uri: Some(pl.id.clone()),
                        can_save_to_library: !already_saved,
                        is_local_files: false,
                    },
                    &pl.tracks.clone(),
                    Some(pl),
                );
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.secondary("Loading Spotify playlist / album...");
                });
            }
        }
        Route::Artist(_) => artist::show(app, ui),
        Route::Themes => themes_view::show(app, ui),
        Route::Afterglow => afterglow::show(app, ui),
        Route::Settings => settings::show(app, ui, info),
    }
}

// ─── Floating Top Controls (Overglow-style individual glass pills, no giant outer bar) ───

fn render_top_toolbar(app: &mut AetherApp, ctx: &mut Context, bar_rect: Rect) {
    let mut submit_search = false;
    region(ctx, "top_toolbar_pills", bar_rect, |ui| {
        ui.row_in_rect("tb_row", bar_rect.shrink2(vec2(4.0, 4.0)), |ui| {
            ui.spacing = 8.0;

            // Sidebar toggle pill
            if ui
                .add(Button::icon_only(Icon::Window).small())
                .on_hover_text(ui, "Toggle Sidebar (Ctrl+B)")
                .clicked()
            {
                app.sidebar_open = !app.sidebar_open;
            }

            // Back / Forward buttons
            ui.add_enabled(app.can_go_back(), |ui| {
                if ui
                    .add(Button::icon_only(Icon::ChevronLeft).small())
                    .on_hover_text(ui, "Back (Alt+Left)")
                    .clicked()
                {
                    app.go_back(ui.ctx);
                }
            });
            ui.add_enabled(app.can_go_forward(), |ui| {
                if ui
                    .add(Button::icon_only(Icon::ChevronRight).small())
                    .on_hover_text(ui, "Forward (Alt+Right)")
                    .clicked()
                {
                    app.go_forward(ui.ctx);
                }
            });

            // Home circular/pill button
            if ui
                .add(
                    Button::icon_only(Icon::Home)
                        .small()
                        .selected(app.route == Route::Home),
                )
                .on_hover_text(ui, "Home")
                .clicked()
            {
                app.navigate(ui.ctx, Route::Home);
            }

            // Floating Search pill
            let search_w = (ui.available_width() - 250.0).clamp(160.0, 440.0);
            let sr = ui.add(
                TextEdit::new(&mut app.global_search)
                    .search()
                    .hint("Search songs, artists, or paste a link")
                    .width(search_w),
            );
            if sr.focused && ui.ctx.input.take_key(Key::Enter) {
                submit_search = true;
            }

            ui.spacer();

            // Active Audio FX / Speed indicator badges
            if app.dsp.effect != AudioEffect::None {
                if ui
                    .add(Button::new(app.dsp.effect.name()).tinted(app.current_palette.accent).small())
                    .clicked()
                {
                    app.settings_tab = SettingsTab::Equalizer;
                    app.navigate(ui.ctx, Route::Settings);
                }
            }
            if (app.dsp.speed - 1.0).abs() > 0.01 {
                if ui
                    .add(Button::new(&format!("{:.2}x", app.dsp.speed)).tinted(Color::ORANGE).small())
                    .clicked()
                {
                    app.speed_popup_open = true;
                }
            }

            // YouTube Sign-In / Connected Pill
            if app.ytm_status.connected {
                let yt_tip = format!(
                    "YouTube connected as {} (click to manage)",
                    app.ytm_status.account_name.as_deref().unwrap_or("Google")
                );
                if ui
                    .add(Button::new("YT").icon(Icon::Check).tinted(Color::GREEN).small())
                    .on_hover_text(ui, &yt_tip)
                    .clicked()
                {
                    app.settings_tab = SettingsTab::Connections;
                    app.navigate(ui.ctx, Route::Settings);
                }
            } else {
                let lbl = if app.yt_login_pending {
                    "Signing in..."
                } else {
                    "Sign in YT"
                };
                if ui
                    .add(Button::new(lbl).icon(Icon::Play).small())
                    .on_hover_text(
                        ui,
                        "Sign in with your Google / YouTube account to unlock VPN playback & prevent HTTP 403",
                    )
                    .clicked()
                {
                    app.trigger_youtube_login(ui.ctx);
                }
            }

            // Profile button
            let profile_tip = app
                .spotify_status
                .display_name
                .as_deref()
                .map(|n| format!("Signed in as {n} — click to sync Spotify"))
                .unwrap_or_else(|| "Connect Spotify".to_string());
            if ui
                .add(Button::icon_only(Icon::User).small())
                .on_hover_text(ui, &profile_tip)
                .clicked()
            {
                if app.spotify_status.connected {
                    app.trigger_spotify_sync(ui.ctx);
                } else {
                    app.settings_tab = SettingsTab::Connections;
                    app.navigate(ui.ctx, Route::Settings);
                }
            }
        });
    });

    if submit_search {
        let q = app.global_search.trim().to_string();
        if q.contains("open.spotify.com/") || q.starts_with("spotify:") {
            app.trigger_import_url(ctx, q);
        } else if !q.is_empty() {
            app.trigger_search(ctx, q);
        }
    }
}

// ─── Left Floating Liquid Glass Sidebar ───────────────────────────────────────

fn render_sidebar(app: &mut AetherApp, ctx: &mut Context, rect: Rect) {
    let pal = app.current_palette;

    Panel::new("left_sidebar", rect)
        .corner(app.glass.corner_radius)
        .padding(12.0)
        .show(ctx, |ui| {
            // Compact Covers-Only Rail Mode
            if app.sidebar_compact {
                ui.align = Align::Center;
                ui.spacing = 8.0;
                if ui
                    .add(Button::icon_only(Icon::Home).plain().selected(app.route == Route::Home))
                    .on_hover_text(ui, "Home")
                    .clicked()
                {
                    app.navigate(ui.ctx, Route::Home);
                }
                if ui
                    .add(Button::icon_only(Icon::Search).plain().selected(app.route == Route::Search))
                    .on_hover_text(ui, "Search")
                    .clicked()
                {
                    app.navigate(ui.ctx, Route::Search);
                }
                if ui
                    .add(Button::icon_only(Icon::Heart).plain().selected(app.route == Route::LikedSongs))
                    .on_hover_text(ui, "Liked Songs")
                    .clicked()
                {
                    app.navigate(ui.ctx, Route::LikedSongs);
                }
                if ui
                    .add(Button::icon_only(Icon::Folder).plain().selected(app.route == Route::LocalFiles))
                    .on_hover_text(ui, "Local Files")
                    .clicked()
                {
                    app.navigate(ui.ctx, Route::LocalFiles);
                }
                if ui
                    .add(Button::icon_only(Icon::Palette).plain().selected(app.route == Route::Themes))
                    .on_hover_text(ui, "Themes")
                    .clicked()
                {
                    app.navigate(ui.ctx, Route::Themes);
                }
                ui.separator();

                let pls: Vec<(String, String, String)> = app
                    .playlists
                    .iter()
                    .map(|p| (p.id.clone(), p.name.clone(), p.artwork_url.clone()))
                    .collect();
                ui.bottom(|ui| {
                    if ui
                        .add(Button::icon_only(Icon::Gear).plain().selected(app.route == Route::Settings))
                        .on_hover_text(ui, "Settings")
                        .clicked()
                    {
                        app.navigate(ui.ctx, Route::Settings);
                    }
                });
                ScrollArea::new().id("compact_pls").show(ui, |ui| {
                    ui.align = Align::Center;
                    ui.spacing = 8.0;
                    for (pid, pname, art) in pls {
                        let img = app.covers.get_or_request(ui.ctx, &art);
                        let r = ui.allocate_response(vec2(44.0, 44.0), Sense::Click);
                        if r.hovered {
                            ui.ctx.cursor = Cursor::Pointer;
                        }
                        let active = app.route == Route::Playlist(pid.clone());
                        {
                            let mut p = ui.painter();
                            p.image(r.rect, 10.0, img, rust_glass::rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
                            if active {
                                p.stroke(r.rect, 10.0, 2.0, pal.accent);
                            }
                        }
                        r.on_hover_text(ui, &pname);
                        if r.clicked() {
                            app.navigate(ui.ctx, Route::Playlist(pid));
                        }
                    }
                });
                return;
            }

            // Full Sidebar Mode
            // Brand Header (Clean Overglow-style title, no "GPU")
            ui.horizontal(|ui| {
                ui.styled_text(
                    &app.dev_style.sidebar_title,
                    TextStyle::new(app.dev_style.sidebar_title_size).weight(Weight::Bold),
                    Color::WHITE,
                );
                ui.spacer();
                if ui
                    .add(Button::icon_only(Icon::Sliders).plain().small().selected(app.dev_inspector_open))
                    .on_hover_text(ui, "Dev Mode Inspector (Ctrl+Shift+D)")
                    .clicked()
                {
                    app.dev_inspector_open = !app.dev_inspector_open;
                }
                if ui
                    .add(Button::icon_only(Icon::Plus).plain().small())
                    .on_hover_text(ui, "New Local Playlist")
                    .clicked()
                {
                    app.new_playlist_modal = true;
                }
            });

            // Settings pinned cleanly at bottom using `ui.bottom`
            ui.bottom(|ui| {
                ui.separator();
                ui.space(4.0);
                let active_set = app.route == Route::Settings;
                let btn = if active_set {
                    Button::new("Settings").icon(Icon::Gear).prominent().width(ui.available_width())
                } else {
                    Button::new("Settings").icon(Icon::Gear).plain().width(ui.available_width())
                };
                if ui.add(btn).clicked() {
                    app.navigate(ui.ctx, Route::Settings);
                }
            });

            // Quick Navigation List
            let nav_items = [
                (Icon::Home, "Home"),
                (Icon::Search, "Search"),
                (Icon::Heart, "Liked Songs"),
                (Icon::Clock, "Recents"),
                (Icon::Folder, "Local Files"),
                (Icon::Palette, "Themes"),
                (Icon::Star, "Afterglow"),
            ];
            let mut nav_idx = match app.route {
                Route::Home => 0,
                Route::Search => 1,
                Route::LikedSongs => 2,
                Route::Recents => 3,
                Route::LocalFiles => 4,
                Route::Themes => 5,
                Route::Afterglow => 6,
                _ => 99,
            };
            if nav_idx < nav_items.len() {
                if nav_list(ui, &mut nav_idx, &nav_items) {
                    let target = match nav_idx {
                        0 => Route::Home,
                        1 => Route::Search,
                        2 => Route::LikedSongs,
                        3 => Route::Recents,
                        4 => Route::LocalFiles,
                        5 => Route::Themes,
                        _ => Route::Afterglow,
                    };
                    app.navigate(ui.ctx, target);
                }
            } else {
                // Draw non-highlighted rows when inside a playlist/artist/settings
                for (i, (ic, lbl)) in nav_items.iter().enumerate() {
                    if ui
                        .add(Button::new(lbl).icon(*ic).plain().width(ui.available_width()))
                        .clicked()
                    {
                        let target = match i {
                            0 => Route::Home,
                            1 => Route::Search,
                            2 => Route::LikedSongs,
                            3 => Route::Recents,
                            4 => Route::LocalFiles,
                            5 => Route::Themes,
                            _ => Route::Afterglow,
                        };
                        app.navigate(ui.ctx, target);
                    }
                }
            }

            ui.space(6.0);
            ui.separator();
            ui.space(6.0);

            // Library Section Header + Filter Chips + Inline Search
            ui.horizontal(|ui| {
                ui.caption("LIBRARY");
                ui.spacer();
                ui.caption(&format!("{}", app.playlists.len()));
            });
            ui.add(Segmented::new(&mut app.sidebar_lib_tab, &["Playlists", "Artists"]).fit());
            ui.add(
                TextEdit::new(&mut app.sidebar_filter)
                    .search()
                    .hint("Filter library...")
                    .width(ui.available_width()),
            );
            ui.space(4.0);

            let filter_q = app.sidebar_filter.trim().to_lowercase();

            if app.sidebar_lib_tab == 0 {
                // Playlists List
                let pls: Vec<(String, String, String, usize)> = app
                    .playlists
                    .iter()
                    .filter(|p| filter_q.is_empty() || p.name.to_lowercase().contains(&filter_q))
                    .map(|p| (p.id.clone(), p.name.clone(), p.artwork_url.clone(), p.track_count))
                    .collect();

                ScrollArea::new()
                    .id("sidebar_playlists")
                    .fade(8.0, 16.0)
                    .show(ui, |ui| {
                        ui.spacing = 3.0;
                        let w = ui.available_width();
                        for (pid, pname, art, count) in pls {
                            let r = ui.allocate_response(vec2(w, 46.0), Sense::Press);
                            let hov = ui.ctx.animate_bool(r.id.with("sph"), r.hovered, Tuning::SNAP);
                            let active = app.route == Route::Playlist(pid.clone());
                            if r.hovered {
                                ui.ctx.cursor = Cursor::Pointer;
                            }
                            let img = app.covers.get_or_request(ui.ctx, &art);
                            let tl = ui.layout_text(
                                &pname,
                                &TextStyle::new(13.0).weight(Weight::Semibold).truncate((w - 56.0).max(40.0)),
                            );
                            let sl = ui.layout_text(&format!("{count} tracks"), &TextStyle::new(11.0));
                            {
                                let mut p = ui.painter();
                                if active || hov > 0.01 {
                                    p.fill(
                                        r.rect,
                                        11.0,
                                        if active {
                                            pal.accent.alpha(0.18)
                                        } else {
                                            Color::white(0.08 * hov)
                                        },
                                    );
                                }
                                let ar = Rect::from_min_size(r.rect.min + vec2(5.0, 5.0), vec2(36.0, 36.0));
                                p.image(ar, 8.0, img, rust_glass::rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
                                p.text(
                                    vec2(ar.max.x + 10.0, r.rect.min.y + 7.0),
                                    &tl,
                                    if active { pal.accent } else { Color::WHITE },
                                );
                                p.text(vec2(ar.max.x + 10.0, r.rect.min.y + 24.0), &sl, Color::white(0.55));
                            }
                            if r.clicked() {
                                app.navigate(ui.ctx, Route::Playlist(pid));
                            }
                        }
                    });
            } else {
                // Quick Library Artists derived from Liked Songs & Top Artists
                let mut artists: Vec<String> = Vec::new();
                for tr in &app.favorites {
                    let primary = tr.artist.split(',').next().unwrap_or(&tr.artist).trim().to_string();
                    if !primary.is_empty()
                        && (filter_q.is_empty() || primary.to_lowercase().contains(&filter_q))
                        && !artists.contains(&primary)
                    {
                        artists.push(primary);
                        if artists.len() >= 60 {
                            break;
                        }
                    }
                }
                ScrollArea::new()
                    .id("sidebar_artists")
                    .fade(8.0, 16.0)
                    .show(ui, |ui| {
                        ui.spacing = 2.0;
                        for a in artists {
                            if ui
                                .add(Button::new(&a).icon(Icon::User).plain().small().width(ui.available_width()))
                                .clicked()
                            {
                                app.trigger_search(ui.ctx, a);
                            }
                        }
                    });
            }
        });
}

// ─── Floating Capsule Player Dock + Loopy A-B / Skip Zones Strip ──────────────

fn render_player_dock(app: &mut AetherApp, ctx: &mut Context, rect: Rect) {
    let pal = app.current_palette;
    let corner = if app.loopy_open {
        Corner::Radius(26.0)
    } else {
        Corner::Capsule
    };

    Panel::new("player_dock", rect)
        .corner(corner)
        .material(ctx.theme.regular)
        .padding(0.0)
        .show(ctx, |ui| {
            let main_row = Rect::from_min_size(rect.min + vec2(14.0, 8.0), vec2(rect.width() - 28.0, 64.0));

            let left_w = (main_row.width() * 0.28).clamp(180.0, 290.0);
            let right_w = (main_row.width() * 0.28).clamp(190.0, 290.0);
            let center_w = (main_row.width() - left_w - right_w - 20.0).max(200.0);

            let left_r = Rect::from_min_size(main_row.min, vec2(left_w, 64.0));
            let center_r = Rect::from_min_size(vec2(left_r.max.x + 10.0, main_row.min.y), vec2(center_w, 64.0));
            let right_r = Rect::from_min_size(vec2(center_r.max.x + 10.0, main_row.min.y), vec2(right_w, 64.0));

            // LEFT: Album Cover (click -> Expanded Player), Title, Artist + Release Date, Like Heart
            ui.in_rect("dock_left", left_r, |ui| {
                let cur_opt = app.current_track.clone();
                let art_url = cur_opt.as_ref().map(|t| t.artwork_url.as_str()).unwrap_or("");
                let img = app.covers.get_or_request(ui.ctx, art_url);
                let art_rect = Rect::from_min_size(left_r.min + vec2(4.0, 7.0), vec2(50.0, 50.0));
                let art_resp = ui.interact(Id::new("dock_art"), art_rect, Sense::Click);
                if art_resp.hovered {
                    ui.ctx.cursor = Cursor::Pointer;
                }
                let is_liked = cur_opt
                    .as_ref()
                    .map(|t| app.favorite_ids.contains(&t.id))
                    .unwrap_or(false);
                let like_rect = Rect::from_center_size(vec2(left_r.max.x - 16.0, left_r.center().y), Vec2::splat(28.0));
                let like_resp = ui.interact(Id::new("dock_like"), like_rect, Sense::Click);
                if like_resp.hovered {
                    ui.ctx.cursor = Cursor::Pointer;
                }

                let text_w = (like_rect.min.x - (art_rect.max.x + 14.0)).max(50.0);
                let (title_s, sub_s) = if let Some(ref tr) = cur_opt {
                    let rel = tr
                        .release_date
                        .as_deref()
                        .map(format_short_date)
                        .filter(|s| s != "—");
                    let sub = match rel {
                        Some(d) => format!("{} • {d}", tr.artist),
                        None => tr.artist.clone(),
                    };
                    (tr.title.clone(), sub)
                } else {
                    ("Ready to play".into(), "Pick any song".into())
                };
                let tl = ui.layout_text(&title_s, &TextStyle::new(13.5).weight(Weight::Semibold).truncate(text_w));
                let sl = ui.layout_text(&sub_s, &TextStyle::new(11.5).truncate(text_w));

                {
                    let mut p = ui.painter();
                    p.image(art_rect, 11.0, img, rust_glass::rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
                    if art_resp.hovered {
                        p.fill(art_rect, 11.0, Color::black(0.35));
                        p.icon(art_rect.center(), 18.0, Icon::ChevronUp, Color::WHITE);
                    }
                    p.text(vec2(art_rect.max.x + 12.0, left_r.min.y + 13.0), &tl, Color::WHITE);
                    p.text(vec2(art_rect.max.x + 12.0, left_r.min.y + 33.0), &sl, Color::white(0.62));
                    p.icon(
                        like_rect.center(),
                        17.0,
                        Icon::Heart,
                        if is_liked { Color::PINK } else { Color::white(0.45) },
                    );
                }
                if art_resp.clicked() && cur_opt.is_some() {
                    app.expanded_open = true;
                }
                if like_resp.clicked() {
                    if let Some(tr) = cur_opt {
                        app.toggle_like(ui.ctx, tr);
                    }
                }
            });

            // CENTER: Transport Controls + Interactive Seekbar with Loopy A-B & Skip-Zone Markers!
            ui.in_rect("dock_center", center_r, |ui| {
                let top_r = Rect::from_min_size(center_r.min, vec2(center_r.width(), 34.0));
                ui.row_in_rect("dock_transport", top_r, |ui| {
                    ui.spacer();
                    ui.spacing = 6.0;
                    if ui
                        .add(Button::icon_only(Icon::Flash).plain().small().selected(app.shuffle))
                        .on_hover_text(ui, "Shuffle")
                        .clicked()
                    {
                        app.shuffle = !app.shuffle;
                    }
                    if ui
                        .add(Button::icon_only(Icon::Backward).plain().small())
                        .on_hover_text(ui, "Previous")
                        .clicked()
                    {
                        app.prev_track(ui.ctx);
                    }
                    if app.loading_track_id.is_some() {
                        ui.spinner();
                    } else {
                        let ic = if app.audio_snap.is_playing {
                            Icon::Pause
                        } else {
                            Icon::Play
                        };
                        if ui
                            .add(Button::icon_only(ic).prominent())
                            .on_hover_text(ui, "Play / Pause (Space)")
                            .clicked()
                        {
                            app.toggle_play_pause(ui.ctx);
                        }
                    }
                    if ui
                        .add(Button::icon_only(Icon::Forward).plain().small())
                        .on_hover_text(ui, "Next")
                        .clicked()
                    {
                        app.next_track(ui.ctx);
                    }
                    let rep_lbl = match app.repeat {
                        RepeatMode::Off => "Rep",
                        RepeatMode::All => "All",
                        RepeatMode::One => "1",
                    };
                    if ui
                        .add(
                            Button::new(rep_lbl)
                                .plain()
                                .small()
                                .selected(app.repeat != RepeatMode::Off),
                        )
                        .on_hover_text(ui, &format!("Repeat: {}", app.repeat.label()))
                        .clicked()
                    {
                        app.repeat = app.repeat.next();
                    }
                    let loopy_active = app.dsp.loopy.loop_enabled || !app.dsp.loopy.skip_zones.is_empty();
                    if ui
                        .add(
                            Button::new("Loopy")
                                .small()
                                .selected(app.loopy_open || loopy_active),
                        )
                        .on_hover_text(ui, "Loop A-B & Skip Zones")
                        .clicked()
                    {
                        app.loopy_open = !app.loopy_open;
                    }
                    ui.spacer();
                });

                // Custom Interactive Seekbar with Loopy A-B & Red Skip-Zone visual overlays!
                let bar_row = Rect::from_min_size(vec2(center_r.min.x, center_r.min.y + 38.0), vec2(center_r.width(), 24.0));
                let dur = app
                    .audio_snap
                    .duration_sec
                    .max(
                        app.current_track
                            .as_ref()
                            .map(|t| t.duration_ms as f64 / 1000.0)
                            .unwrap_or(0.0),
                    )
                    .max(1.0);
                let pos = app.audio_snap.position_sec.clamp(0.0, dur);
                let frac = (pos / dur).clamp(0.0, 1.0) as f32;

                let t_cur = ui.layout_text(&format_sec(pos), &TextStyle::new(11.0));
                let t_dur = ui.layout_text(&format_sec(dur), &TextStyle::new(11.0));
                let track_r = Rect {
                    min: vec2(bar_row.min.x + 38.0, bar_row.center().y - 8.0),
                    max: vec2(bar_row.max.x - 38.0, bar_row.center().y + 8.0),
                };
                let seek_resp = ui.interact(Id::new("dock_seekbar"), track_r, Sense::Drag);
                if seek_resp.hovered || seek_resp.held {
                    ui.ctx.cursor = Cursor::Pointer;
                }
                if (seek_resp.pressed || seek_resp.held)
                    && let Some(pt) = seek_resp.pointer
                {
                    let f = ((pt.x - track_r.min.x) / track_r.width().max(1.0)).clamp(0.0, 1.0);
                    app.audio.seek_seconds(f as f64 * dur);
                }

                {
                    let mut p = ui.painter();
                    let cy = bar_row.center().y;
                    p.text(vec2(bar_row.min.x, cy - t_cur.size.y * 0.5), &t_cur, Color::white(0.60));
                    p.text(
                        vec2(bar_row.max.x - t_dur.size.x, cy - t_dur.size.y * 0.5),
                        &t_dur,
                        Color::white(0.60),
                    );

                    let rail = Rect {
                        min: vec2(track_r.min.x, cy - 2.5),
                        max: vec2(track_r.max.x, cy + 2.5),
                    };
                    p.fill(rail, Corner::Capsule, Color::white(0.16));

                    // Loopy Loop A-B highlight band
                    if let (Some(a), Some(b)) = (app.dsp.loopy.start_sec, app.dsp.loopy.end_sec) {
                        if b > a {
                            let x0 = rail.min.x + (a / dur) as f32 * rail.width();
                            let x1 = rail.min.x + (b / dur) as f32 * rail.width();
                            let c = if app.dsp.loopy.loop_enabled {
                                Color::PURPLE.alpha(0.75)
                            } else {
                                Color::PURPLE.alpha(0.32)
                            };
                            p.fill(Rect { min: vec2(x0, cy - 4.0), max: vec2(x1, cy + 4.0) }, Corner::Capsule, c);
                        }
                    }

                    // Red Skip-Zone segments
                    for sz in &app.dsp.loopy.skip_zones {
                        if sz.end_sec > sz.start_sec {
                            let x0 = rail.min.x + (sz.start_sec / dur) as f32 * rail.width();
                            let x1 = rail.min.x + (sz.end_sec / dur) as f32 * rail.width();
                            p.fill(
                                Rect { min: vec2(x0, cy - 4.0), max: vec2(x1, cy + 4.0) },
                                Corner::Capsule,
                                Color::RED.alpha(0.75),
                            );
                        }
                    }

                    // Played progress fill + glowing thumb
                    let fill_w = (rail.width() * frac).max(3.0);
                    p.fill(
                        Rect::from_min_size(rail.min, vec2(fill_w, rail.height())),
                        Corner::Capsule,
                        pal.accent,
                    );
                    if seek_resp.hovered || seek_resp.held {
                        let knob = vec2(rail.min.x + fill_w, cy);
                        p.fill(Rect::from_center_size(knob, Vec2::splat(12.0)), Corner::Capsule, Color::WHITE);
                    }
                }
            });

            // RIGHT: 1x Speed Popover, Right Panel Toggles (Lyrics/Queue), Volume Slider, `...` More Controls!
            ui.row_in_rect("dock_right", right_r, |ui| {
                ui.spacer();
                ui.spacing = 4.0;

                let speed_lbl = if (app.dsp.speed - 1.0).abs() < 0.01 {
                    "1x".to_string()
                } else {
                    format!("{:.2}x", app.dsp.speed)
                };
                if ui
                    .add(
                        Button::new(&speed_lbl)
                            .plain()
                            .small()
                            .selected((app.dsp.speed - 1.0).abs() > 0.01 || !app.dsp.preserve_pitch),
                    )
                    .on_hover_text(ui, "Playback Speed & Slowed/Nightcore Pitch")
                    .clicked()
                {
                    app.speed_popup_open = !app.speed_popup_open;
                }

                if ui
                    .add(
                        Button::icon_only(Icon::Mic)
                            .plain()
                            .small()
                            .selected(app.right_open && app.right_tab == RightTab::Lyrics),
                    )
                    .on_hover_text(ui, "Synced Lyrics (L)")
                    .clicked()
                {
                    if app.right_open && app.right_tab == RightTab::Lyrics {
                        app.right_open = false;
                    } else {
                        app.right_open = true;
                        app.right_tab = RightTab::Lyrics;
                    }
                }

                if ui
                    .add(
                        Button::icon_only(Icon::Layers)
                            .plain()
                            .small()
                            .selected(app.right_open && app.right_tab == RightTab::Queue),
                    )
                    .on_hover_text(ui, "Queue")
                    .clicked()
                {
                    if app.right_open && app.right_tab == RightTab::Queue {
                        app.right_open = false;
                    } else {
                        app.right_open = true;
                        app.right_tab = RightTab::Queue;
                    }
                }

                if ui
                    .add(Button::icon_only(Icon::Volume).plain().small().selected(!app.dsp.muted))
                    .on_hover_text(ui, "Mute / Unmute")
                    .clicked()
                {
                    app.dsp.muted = !app.dsp.muted;
                    app.sync_dsp_to_engine();
                }

                // 1:1 synced horizontal volume bar (matches seekbar & Settings -> Playback)
                let vol_r = ui.allocate_response(vec2(84.0, 22.0), Sense::Drag);
                let vol_hov = ui.ctx.animate_bool(vol_r.id.with("vh"), vol_r.hovered || vol_r.held, Tuning::SNAP);
                if vol_r.hovered || vol_r.held {
                    ui.ctx.cursor = Cursor::Pointer;
                }
                if (vol_r.pressed || vol_r.held)
                    && let Some(pt) = vol_r.pointer
                {
                    let f = ((pt.x - vol_r.rect.min.x) / vol_r.rect.width().max(1.0)).clamp(0.0, 1.0);
                    app.dsp.volume = f;
                    app.dsp.muted = f <= 0.001;
                    app.sync_dsp_to_engine();
                }
                {
                    let mut p = ui.painter();
                    let cy = vol_r.rect.center().y;
                    let rail = Rect {
                        min: vec2(vol_r.rect.min.x, cy - 2.3),
                        max: vec2(vol_r.rect.max.x, cy + 2.3),
                    };
                    p.fill(rail, Corner::Capsule, Color::white(0.18));
                    let effective = if app.dsp.muted { 0.0 } else { app.dsp.volume.clamp(0.0, 1.0) };
                    let fw = (rail.width() * effective).max(2.0);
                    p.fill(
                        Rect::from_min_size(rail.min, vec2(fw, rail.height())),
                        Corner::Capsule,
                        pal.accent,
                    );
                    let knob_pos = vec2(rail.min.x + fw, cy);
                    if vol_hov > 0.05 {
                        p.shadow(
                            Rect::from_center_size(knob_pos, Vec2::splat(14.0)),
                            Corner::Capsule,
                            8.0,
                            pal.accent.alpha(0.55 * vol_hov),
                        );
                    }
                    let knob_sz = 8.0 + vol_hov * 3.5;
                    p.fill(
                        Rect::from_center_size(knob_pos, Vec2::splat(knob_sz)),
                        Corner::Capsule,
                        Color::WHITE,
                    );
                }
                let vol_tip = if app.dsp.muted {
                    "Muted".to_string()
                } else {
                    format!("Volume: {:.0}%", app.dsp.volume * 100.0)
                };
                vol_r.on_hover_text(ui, &vol_tip);

                if ui
                    .add(Button::icon_only(Icon::Ellipsis).plain().small())
                    .on_hover_text(ui, "More Controls (8D, EQ, Expanded, Sleep Timer, Swap Source)")
                    .clicked()
                {
                    app.more_popup_open = !app.more_popup_open;
                }
            });

            // COLLAPSIBLE LOOPY LOOP A-B & SKIP ZONES SUB-BAR
            if app.loopy_open {
                let loopy_row = Rect::from_min_size(
                    vec2(rect.min.x + 20.0, main_row.max.y + 6.0),
                    vec2(rect.width() - 40.0, 36.0),
                );
                ui.row_in_rect("loopy_strip", loopy_row, |ui| {
                    ui.spacing = 8.0;
                    ui.styled_text("LOOPY", TextStyle::new(11.5).weight(Weight::Bold), pal.accent);

                    let a_txt = app
                        .dsp
                        .loopy
                        .start_sec
                        .map(|s| format!("A: {}", format_sec(s)))
                        .unwrap_or_else(|| "Set A".into());
                    if ui.add(Button::new(&a_txt).small()).clicked() {
                        if let Some(ref tr) = app.current_track {
                            app.dsp.loopy.track_id = tr.id.clone();
                        }
                        app.dsp.loopy.start_sec = Some(app.audio_snap.position_sec);
                        app.save_loopy();
                    }

                    let b_txt = app
                        .dsp
                        .loopy
                        .end_sec
                        .map(|s| format!("B: {}", format_sec(s)))
                        .unwrap_or_else(|| "Set B".into());
                    if ui.add(Button::new(&b_txt).small()).clicked() {
                        if let Some(ref tr) = app.current_track {
                            app.dsp.loopy.track_id = tr.id.clone();
                        }
                        app.dsp.loopy.end_sec = Some(app.audio_snap.position_sec);
                        if app.dsp.loopy.start_sec.is_some() {
                            app.dsp.loopy.loop_enabled = true;
                        }
                        app.save_loopy();
                    }

                    if ui
                        .add(
                            Button::new(if app.dsp.loopy.loop_enabled { "A-B Loop: ON" } else { "A-B Loop: OFF" })
                                .small()
                                .selected(app.dsp.loopy.loop_enabled),
                        )
                        .clicked()
                    {
                        app.dsp.loopy.loop_enabled = !app.dsp.loopy.loop_enabled;
                        app.save_loopy();
                    }

                    if ui.add(Button::new("Skip 10s Zone").icon(Icon::Plus).small()).clicked() {
                        app.add_skip_zone_at_current();
                    }

                    if !app.dsp.loopy.skip_zones.is_empty() {
                        ui.caption(&format!("{} skip zone(s)", app.dsp.loopy.skip_zones.len()));
                    }

                    ui.spacer();
                    if ui.add(Button::new("Clear Loopy").plain().small()).clicked() {
                        app.dsp.loopy.loop_enabled = false;
                        app.dsp.loopy.start_sec = None;
                        app.dsp.loopy.end_sec = None;
                        app.dsp.loopy.skip_zones.clear();
                        app.save_loopy();
                    }
                });
            }
        });
}

// ─── Floating Glass Modals (Speed & Pitch, More Controls, Swap Source, New Playlist) ──

fn render_modals(app: &mut AetherApp, ctx: &mut Context) {
    // 1. Speed & Slowed/Nightcore Pitch Modal
    let mut speed_open = app.speed_popup_open;
    let mut close_speed = false;
    modal(ctx, Id::new("speed_modal"), &mut speed_open, 380.0, |ui| {
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.subheading("Playback Speed & Pitch");
            ui.spacer();
            if ui.add(Button::icon_only(Icon::Close).plain().small()).clicked() {
                close_speed = true;
            }
        });
        ui.secondary("Turn Preserve Pitch OFF for smooth Slowed + Reverb or Nightcore!");
        ui.space(8.0);

        ui.horizontal(|ui| {
            ui.strong(&format!("Speed: {:.2}x", app.dsp.speed));
            ui.spacer();
            if ui.add(Button::new("Reset 1.0x").small().plain()).clicked() {
                app.dsp.speed = 1.0;
                app.dsp.preserve_pitch = true;
                changed = true;
            }
        });

        if ui
            .add(Slider::new(&mut app.dsp.speed, 0.50..=2.00).step(0.05).width(320.0))
            .changed()
        {
            changed = true;
        }

        ui.horizontal(|ui| {
            for &preset in &[0.75_f32, 0.85, 1.0, 1.15, 1.25, 1.5] {
                if ui
                    .add(
                        Button::new(&format!("{preset}x"))
                            .small()
                            .selected((app.dsp.speed - preset).abs() < 0.02),
                    )
                    .clicked()
                {
                    app.dsp.speed = preset;
                    changed = true;
                }
            }
        });

        ui.space(8.0);
        if ui
            .toggle(&mut app.dsp.preserve_pitch, "Preserve Vocal Pitch")
            .changed()
        {
            changed = true;
        }

        ui.space(6.0);
        ui.horizontal(|ui| {
            if ui.add(Button::new("Slowed + Reverb").icon(Icon::Moon).small()).clicked() {
                app.dsp.speed = 0.84;
                app.dsp.preserve_pitch = false;
                app.dsp.effect = AudioEffect::Reverb;
                changed = true;
            }
            if ui.add(Button::new("Nightcore").icon(Icon::Flash).small()).clicked() {
                app.dsp.speed = 1.22;
                app.dsp.preserve_pitch = false;
                app.dsp.effect = AudioEffect::None;
                changed = true;
            }
        });

        if changed {
            app.sync_dsp_to_engine();
        }
    });
    app.speed_popup_open = speed_open && !close_speed;

    // 2. `...` Overglow-style More Controls Modal
    let mut more_open = app.more_popup_open;
    let mut close_more = false;
    modal(ctx, Id::new("more_controls_modal"), &mut more_open, 360.0, |ui| {
        ui.horizontal(|ui| {
            ui.subheading("More Controls");
            ui.spacer();
            if ui.add(Button::icon_only(Icon::Close).plain().small()).clicked() {
                close_more = true;
            }
        });
        ui.space(6.0);

        let is_8d = app.dsp.effect == AudioEffect::Sound8D;
        if ui
            .add(
                Button::new(if is_8d { "8D Sound: ON" } else { "8D Sound: OFF" })
                    .icon(Icon::Volume)
                    .selected(is_8d)
                    .width(ui.available_width()),
            )
            .clicked()
        {
            app.dsp.effect = if is_8d {
                AudioEffect::None
            } else {
                AudioEffect::Sound8D
            };
            app.sync_dsp_to_engine();
        }

        ui.caption("Quick Audio FX:");
        ui.horizontal(|ui| {
            ui.spacing = 4.0;
            for &fx in &[
                AudioEffect::None,
                AudioEffect::Reverb,
                AudioEffect::BassBoost,
                AudioEffect::LoFi,
            ] {
                let active = app.dsp.effect == fx;
                if ui.add(Button::new(fx.name()).small().selected(active)).clicked() {
                    app.dsp.effect = fx;
                    app.sync_dsp_to_engine();
                }
            }
        });
        ui.space(4.0);

        if ui
            .add(Button::new("Equalizer & 8 Audio FX").icon(Icon::Sliders).width(ui.available_width()))
            .clicked()
        {
            app.settings_tab = SettingsTab::Equalizer;
            app.navigate(ui.ctx, Route::Settings);
            close_more = true;
        }

        if ui
            .add(Button::new("Expanded Player & Cinema").icon(Icon::Eye).width(ui.available_width()))
            .clicked()
        {
            app.expanded_open = true;
            close_more = true;
        }

        if ui
            .add(Button::new("Song Details & Audio Info").icon(Icon::Info).width(ui.available_width()))
            .clicked()
        {
            app.right_open = true;
            app.right_tab = RightTab::Details;
            close_more = true;
        }

        if ui
            .add(Button::new("Swap Audio Source").icon(Icon::Link).width(ui.available_width()))
            .clicked()
        {
            app.trigger_swap_source_search(ui.ctx);
            close_more = true;
        }

        ui.separator();
        ui.caption("Quick Sleep Timer (15s Gentle Fade):");
        ui.horizontal(|ui| {
            for mins in [15u64, 30, 45, 60] {
                if ui.add(Button::new(&format!("{mins}m")).small()).clicked() {
                    app.sleep_end_at = Some(Instant::now() + Duration::from_secs(mins * 60));
                    app.dsp.sleep_fade = 1.0;
                    ui.ctx.toast(Some(Icon::Moon), format!("Sleep timer set for {mins} min"));
                    close_more = true;
                }
            }
            if app.sleep_end_at.is_some()
                && ui.add(Button::new("Off").tinted(Color::RED).small()).clicked()
            {
                app.sleep_end_at = None;
                app.dsp.sleep_fade = 1.0;
                app.sync_dsp_to_engine();
                close_more = true;
            }
        });
    });
    app.more_popup_open = more_open && !close_more;

    // 3. Swap Audio Source Modal
    let mut swap_open = app.swap_modal_open;
    let mut picked_swap = None;
    modal(ctx, Id::new("swap_source_modal"), &mut swap_open, 480.0, |ui| {
        ui.subheading("Swap Audio Source");
        if let Some(ref tr) = app.current_track {
            ui.secondary(&format!("Choose an alternate stream for '{}' by {}", tr.title, tr.artist));
        }
        ui.space(6.0);
        if app.swap_loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.secondary("Searching alternate versions...");
            });
        } else {
            let cands = app.swap_candidates.clone();
            ScrollArea::new().id("swap_list").height(280.0).show(ui, |ui| {
                ui.spacing = 4.0;
                for cand in cands {
                    let lbl = format!(
                        "{} — {} ({})",
                        cand.title,
                        cand.artist,
                        format_ms(cand.duration_ms)
                    );
                    if ui.add(Button::new(&lbl).plain().width(ui.available_width())).clicked() {
                        picked_swap = Some(cand);
                    }
                }
            });
        }
    });
    app.swap_modal_open = swap_open;
    if let Some(cand) = picked_swap {
        app.apply_swap_source(ctx, cand);
    }

    // 4. Create New Local Playlist Modal
    let mut new_pl_open = app.new_playlist_modal;
    let mut created_pl = false;
    modal(ctx, Id::new("new_pl_modal"), &mut new_pl_open, 360.0, |ui| {
        ui.subheading("Create Playlist");
        ui.add(
            TextEdit::new(&mut app.new_playlist_name)
                .hint("Playlist name...")
                .width(ui.available_width()),
        );
        ui.space(8.0);
        ui.horizontal_right(|ui| {
            if ui.prominent_button("Create").clicked() && !app.new_playlist_name.trim().is_empty() {
                if let Ok(pl) = app.db.create_playlist(app.new_playlist_name.trim(), "") {
                    let pid = pl.id.clone();
                    app.playlists.insert(0, pl);
                    app.new_playlist_name.clear();
                    app.navigate(ui.ctx, Route::Playlist(pid));
                    created_pl = true;
                }
            }
        });
    });
    app.new_playlist_modal = new_pl_open && !created_pl;
}

// ─── Keyboard Shortcuts ───────────────────────────────────────────────────────

fn handle_shortcuts(app: &mut AetherApp, ctx: &mut Context) {
    let mods = ctx.input.modifiers;

    // Escape exits Expanded / Cinema / open modals cleanly
    if (app.cinema_mode
        || app.expanded_open
        || app.speed_popup_open
        || app.more_popup_open
        || app.swap_modal_open
        || app.new_playlist_modal)
        && ctx.input.take_key(Key::Escape)
    {
        app.cinema_mode = false;
        app.expanded_open = false;
        app.speed_popup_open = false;
        app.more_popup_open = false;
        app.swap_modal_open = false;
        app.new_playlist_modal = false;
        return;
    }

    // Global command shortcuts work anywhere
    if mods.command && mods.shift && (ctx.input.take_key(Key::Char('d')) || ctx.input.take_key(Key::Char('D'))) {
        app.dev_inspector_open = !app.dev_inspector_open;
        return;
    }
    if mods.command && ctx.input.take_key(Key::Char('b')) {
        app.sidebar_open = !app.sidebar_open;
        return;
    }
    if mods.command && ctx.input.take_key(Key::Char('k')) {
        app.navigate(ctx, Route::Search);
        return;
    }
    if mods.command && ctx.input.take_key(Key::Char('0')) {
        app.glass.ui_zoom = 1.0;
        app.save_glass_prefs();
        return;
    }
    if mods.command && ctx.input.take_key(Key::Char('=')) {
        app.glass.ui_zoom = (app.glass.ui_zoom + 0.05).min(1.25);
        app.save_glass_prefs();
        return;
    }
    if mods.command && ctx.input.take_key(Key::Char('-')) {
        app.glass.ui_zoom = (app.glass.ui_zoom - 0.05).max(0.85);
        app.save_glass_prefs();
        return;
    }
    if mods.alt && ctx.input.take_key(Key::Left) {
        app.go_back(ctx);
        return;
    }
    if mods.alt && ctx.input.take_key(Key::Right) {
        app.go_forward(ctx);
        return;
    }

    // Single-key shortcuts only when no text input is active
    if ctx.input.text.is_empty() && !mods.command && !mods.ctrl && !mods.alt {
        if ctx.input.take_key(Key::Space) {
            app.toggle_play_pause(ctx);
        } else if ctx.input.take_key(Key::Char('l')) {
            if app.right_open && app.right_tab == RightTab::Lyrics {
                app.right_open = false;
            } else {
                app.right_open = true;
                app.right_tab = RightTab::Lyrics;
            }
        } else if ctx.input.take_key(Key::Char('c')) {
            app.expanded_open = !app.expanded_open;
            app.cinema_mode = app.expanded_open;
        }
    }
}
