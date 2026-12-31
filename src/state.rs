//! Central application state, navigation history, queue/playback controller,
//! and Tokio <-> `rust-glass` Waker event bridge.

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::Client;
use rust_glass::prelude::*;

use crate::audio::{AudioSnapshot, DspParams, NativeAudioHost};
use crate::auth_window;
use crate::covers::CoverCache;
use crate::db::{default_db_path, AudioMatchRecord, Database};
use crate::dev_style::{DevStyle, DevStyleWatcher};
use crate::discord::DiscordRpcManager;
use crate::lyrics;
use crate::models::{
    builtin_eq_presets, AudioEffect, AudioSourceInfo, EqPreset, HomeSection, ListeningStats,
    LoopyConfig, LyricsData, LyricsTranslationResult, NormalizationMode, Playlist, PlaylistSort,
    RepeatMode, SkipZone, SpotifyArtistDetail, SpotifyAuthStatus, SpotifySearchResults, Track,
    YtmAuthStatus,
};
use crate::resolver::{scan_local_folders, track_from_local_path, AudioResolver};
use crate::scenes::SceneKind;
use crate::soundcloud;
use crate::spotify;
use crate::themes::{GlassConfig, Palette};
use crate::ytm;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Home,
    Search,
    LikedSongs,
    Recents,
    LocalFiles,
    Playlist(String), // playlist id
    RemotePlaylist,   // transient previewed Spotify playlist/album
    Artist(String),   // artist id
    Themes,
    Afterglow,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightTab {
    Queue,
    Lyrics,
    Details,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Playback,
    Equalizer,
    Lyrics,
    Appearance,
    Performance,
    LocalFiles,
    Connections,
}

impl SettingsTab {
    pub const ALL: &'static [(SettingsTab, Icon, &'static str)] = &[
        (SettingsTab::General, Icon::Gear, "General"),
        (SettingsTab::Playback, Icon::Volume, "Playback"),
        (SettingsTab::Equalizer, Icon::Sliders, "Equalizer & FX"),
        (SettingsTab::Lyrics, Icon::Mic, "Lyrics"),
        (SettingsTab::Appearance, Icon::Palette, "Appearance & Glass"),
        (SettingsTab::Performance, Icon::Flash, "Performance"),
        (SettingsTab::LocalFiles, Icon::Folder, "Local Files"),
        (SettingsTab::Connections, Icon::Link, "Connections"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchTab {
    All,
    Songs,
    SoundCloud,
    Playlists,
    Albums,
    Artists,
}

pub enum UiEvent {
    SpotifySynced {
        status: SpotifyAuthStatus,
        playlists: Vec<Playlist>,
        favorites: Vec<Track>,
    },
    HomeLoaded(Vec<HomeSection>),
    SearchLoaded {
        query: String,
        results: SpotifySearchResults,
    },
    SoundCloudSearchLoaded {
        query: String,
        tracks: Vec<Track>,
    },
    RemotePlaylistLoaded(Playlist),
    ArtistLoaded(SpotifyArtistDetail),
    TrackReady {
        track_id: String,
        info: AudioSourceInfo,
        duration_sec: f64,
        audio_path: std::path::PathBuf,
    },
    TrackError {
        track_id: String,
        error: String,
    },
    LyricsLoaded {
        track_id: String,
        lyrics: LyricsData,
    },
    LyricsWordSynced {
        track_id: String,
        lyrics: LyricsData,
    },
    LyricsTranslated {
        track_id: String,
        translation: LyricsTranslationResult,
    },
    LyricsAiError {
        track_id: String,
        error: String,
    },
    ReleaseDateUpdated {
        track_id: String,
        date: String,
    },
    SwapCandidatesLoaded {
        track_id: String,
        candidates: Vec<Track>,
    },
    LocalFilesScanned(Vec<Track>),
    PlaylistCached {
        name: String,
        cached_count: usize,
        total: usize,
    },
    SpotifyConnected(SpotifyAuthStatus),
    YtmConnected(YtmAuthStatus),
    AuthWindowClosed(Option<String>),
    Toast {
        icon: Option<Icon>,
        message: String,
    },
    Error(String),
}

pub struct AetherApp {
    pub runtime: tokio::runtime::Runtime,
    pub db: Arc<Database>,
    pub http: Client,
    pub resolver: Arc<AudioResolver>,
    pub audio: Arc<NativeAudioHost>,
    pub discord: Arc<DiscordRpcManager>,
    pub covers: CoverCache,
    pub tx: Sender<UiEvent>,
    pub rx: Receiver<UiEvent>,

    // Navigation & Shell
    pub route: Route,
    pub history: Vec<Route>,
    pub history_idx: usize,
    pub page_appear: Spring,
    pub sidebar_open: bool,
    pub sidebar_compact: bool,
    pub sidebar_width: f32,
    pub sidebar_filter: String,
    pub sidebar_lib_tab: usize, // 0 = Playlists, 1 = Albums, 2 = Artists
    pub right_open: bool,
    pub right_tab: RightTab,
    pub right_spring: Spring,
    pub expanded_open: bool,
    pub cinema_mode: bool,
    pub settings_tab: SettingsTab,

    // Visuals & Preferences
    pub glass: GlassConfig,
    pub dev_style: DevStyle,
    pub dev_watcher: DevStyleWatcher,
    pub dev_inspector_open: bool,
    pub scene: SceneKind,
    pub current_palette: Palette,
    pub dynamic_accent: Option<Color>,
    pub lyrics_fill_mode: bool,
    pub lyrics_font_scale: f32,
    pub discord_enabled: bool,
    pub energy_saver: bool,
    pub max_cache_mb: u64,

    // Library & Catalog Data
    pub spotify_status: SpotifyAuthStatus,
    pub ytm_status: YtmAuthStatus,
    pub yt_login_pending: bool,
    pub spotify_login_pending: bool,
    pub retry_track_after_yt_login: Option<Track>,
    pub home_sections: Vec<HomeSection>,
    pub home_chip: usize, // 0 = All, 1 = Music, 2 = Mixes
    pub playlists: Vec<Playlist>,
    pub favorites: Vec<Track>,
    pub favorite_ids: HashSet<String>,
    pub local_tracks: Vec<Track>,
    pub local_folders: Vec<String>,
    pub remote_playlist: Option<Playlist>,
    pub artist_detail: Option<SpotifyArtistDetail>,
    pub blocked_artists: HashSet<String>,
    pub stats: ListeningStats,

    // Search & Playlist Controls
    pub global_search: String,
    pub search_tab: SearchTab,
    pub search_loading: bool,
    pub search_results: SpotifySearchResults,
    pub soundcloud_results: Vec<Track>,
    pub soundcloud_loading: bool,
    pub search_history: Vec<String>,
    pub playlist_search: String,
    pub playlist_sort: PlaylistSort,

    // Playback, Queue, DSP & Lyrics
    pub current_track: Option<Track>,
    pub current_audio_path: Option<std::path::PathBuf>,
    pub current_source_info: AudioSourceInfo,
    pub queue: Vec<Track>,
    pub queue_idx: usize,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub loading_track_id: Option<String>,
    pub last_error: Option<String>,
    pub audio_snap: AudioSnapshot,
    pub last_ended_gen: u64,
    pub dsp: DspParams,
    pub eq_pro_mode: bool,
    pub eq_preset_idx: usize,
    pub eq_presets: Vec<EqPreset>,
    pub custom_eq_name: String,
    pub lyrics: Option<LyricsData>,
    pub lyrics_loading: bool,
    pub lyrics_translation: Option<LyricsTranslationResult>,
    pub lyrics_translate_mode: String,
    pub lyrics_target_lang: String,
    pub lyrics_translating: bool,
    pub lyrics_word_syncing: bool,
    pub loopy_open: bool,

    // Popovers, Modals, Timers & Inputs
    pub speed_popup_open: bool,
    pub more_popup_open: bool,
    pub sleep_end_at: Option<Instant>,
    pub swap_modal_open: bool,
    pub swap_candidates: Vec<Track>,
    pub swap_loading: bool,
    pub new_playlist_modal: bool,
    pub new_playlist_name: String,
    pub import_url_input: String,
    pub sp_dc_input: String,
    pub yt_cookies_path_input: String,
    pub yt_cookie_header_input: String,
    pub local_folder_input: String,
    pub output_devices: Vec<String>,
    pub selected_device_idx: usize,
    pub afterglow_slide: usize,
    pub syncing_spotify: bool,
    pub play_recorded_for: Option<String>,
    pub play_started_at: Option<Instant>,
    pub last_discord_sync: Instant,
}

impl AetherApp {
    pub fn new() -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(4)
            .build()
            .map_err(|e| format!("Tokio runtime failed: {e}"))?;

        let db_path = default_db_path();
        let db = Arc::new(Database::open(&db_path)?);

        let http = Client::builder()
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(10))
            .gzip(true)
            .brotli(true)
            .build()
            .map_err(|e| format!("HTTP client failed: {e}"))?;

        let resolver = Arc::new(AudioResolver::new(http.clone()));
        let audio = Arc::new(NativeAudioHost::new());
        let discord = Arc::new(DiscordRpcManager::new());
        let covers = CoverCache::new(http.clone(), runtime.handle().clone());
        let (tx, rx) = mpsc::channel();

        // Instant Frame-1 Load from existing live aether.db!
        let spotify_status = spotify::spotify_get_status(&db).unwrap_or_default();
        let ytm_status = ytm::ytm_get_status(&db).unwrap_or_default();
        let playlists = db.get_playlists().unwrap_or_default();
        let favorites = db.get_favorites().unwrap_or_default();
        let favorite_ids: HashSet<String> = favorites.iter().map(|t| t.id.clone()).collect();
        let stats = db.get_stats().unwrap_or_default();
        let search_history = db.get_search_history().unwrap_or_default();
        let blocked_artists = db.get_blocked_artists().unwrap_or_default();
        let local_folders = db.get_local_folders().unwrap_or_default();
        let mut eq_presets = builtin_eq_presets();
        if let Ok(custom) = db.get_custom_eq_presets() {
            eq_presets.extend(custom);
        }

        // Load saved preferences from settings table
        let glass: GlassConfig = db
            .get_setting("gpu_glass_config")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let scene: SceneKind = db
            .get_setting("gpu_scene")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(SceneKind::Aurora);
        let yt_cookies_path_input = db
            .get_setting("yt_cookies_path")
            .ok()
            .flatten()
            .unwrap_or_default();
        let yt_cookie_header_input = db
            .get_setting("yt_cookie_header")
            .ok()
            .flatten()
            .unwrap_or_default();
        let discord_enabled = db
            .get_setting("discord_rpc_enabled")
            .ok()
            .flatten()
            .map(|v| v != "0")
            .unwrap_or(true);
        let max_cache_mb = db
            .get_setting("audio_cache_mb")
            .ok()
            .flatten()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(1024);

        let output_devices = audio.list_output_devices();
        let current_palette = glass.palette(None);
        let (dev_watcher, dev_style) = DevStyleWatcher::new();
        let init_sidebar_w = dev_style.sidebar_width.clamp(190.0, 340.0);

        let mut app = Self {
            runtime,
            db,
            http,
            resolver,
            audio,
            discord,
            covers,
            tx,
            rx,
            route: Route::Home,
            history: vec![Route::Home],
            history_idx: 0,
            page_appear: Spring::new(1.0),
            sidebar_open: true,
            sidebar_compact: false,
            sidebar_width: init_sidebar_w,
            sidebar_filter: String::new(),
            sidebar_lib_tab: 0,
            right_open: false,
            right_tab: RightTab::Lyrics,
            right_spring: Spring::new(0.0),
            expanded_open: false,
            cinema_mode: false,
            settings_tab: SettingsTab::General,
            glass,
            dev_style,
            dev_watcher,
            dev_inspector_open: false,
            scene,
            current_palette,
            dynamic_accent: None,
            lyrics_fill_mode: true,
            lyrics_font_scale: 1.0,
            discord_enabled,
            energy_saver: false,
            max_cache_mb,
            spotify_status,
            ytm_status,
            yt_login_pending: false,
            spotify_login_pending: false,
            retry_track_after_yt_login: None,
            home_sections: Vec::new(),
            home_chip: 0,
            playlists,
            favorites,
            favorite_ids,
            local_tracks: Vec::new(),
            local_folders,
            remote_playlist: None,
            artist_detail: None,
            blocked_artists,
            stats,
            global_search: String::new(),
            search_tab: SearchTab::All,
            search_loading: false,
            search_results: SpotifySearchResults::default(),
            soundcloud_results: Vec::new(),
            soundcloud_loading: false,
            search_history,
            playlist_search: String::new(),
            playlist_sort: PlaylistSort::Custom,
            current_track: None,
            current_audio_path: None,
            current_source_info: AudioSourceInfo::default(),
            queue: Vec::new(),
            queue_idx: 0,
            shuffle: false,
            repeat: RepeatMode::Off,
            loading_track_id: None,
            last_error: None,
            audio_snap: AudioSnapshot::default(),
            last_ended_gen: 0,
            dsp: DspParams::default(),
            eq_pro_mode: true,
            eq_preset_idx: 0,
            eq_presets,
            custom_eq_name: String::new(),
            lyrics: None,
            lyrics_loading: false,
            lyrics_translation: None,
            lyrics_translate_mode: "off".to_string(),
            lyrics_target_lang: "en".to_string(),
            lyrics_translating: false,
            lyrics_word_syncing: false,
            loopy_open: false,
            speed_popup_open: false,
            more_popup_open: false,
            sleep_end_at: None,
            swap_modal_open: false,
            swap_candidates: Vec::new(),
            swap_loading: false,
            new_playlist_modal: false,
            new_playlist_name: String::new(),
            import_url_input: String::new(),
            sp_dc_input: String::new(),
            yt_cookies_path_input,
            yt_cookie_header_input,
            local_folder_input: String::new(),
            output_devices,
            selected_device_idx: 0,
            afterglow_slide: 0,
            syncing_spotify: false,
            play_recorded_for: None,
            play_started_at: None,
            last_discord_sync: Instant::now(),
        };

        // Restore last played track into the dock immediately (paused) so the player feels alive on frame 1!
        if let Some(last) = app.stats.recent_plays.first().or_else(|| app.favorites.first()).cloned() {
            let loopy = app.db.get_loopy(&last.id).unwrap_or_default();
            app.dsp.loopy = loopy;
            app.lyrics = app.db.get_lyrics(&last.id).ok().flatten();
            app.current_track = Some(last);
        }

        app.sync_dsp_to_engine();
        Ok(app)
    }

    pub fn startup_async(&mut self, ctx: &Context) {
        self.trigger_home_fetch(ctx);
        if self.spotify_status.connected {
            self.trigger_spotify_sync(ctx);
        }
        if !self.local_folders.is_empty() {
            self.trigger_local_scan(ctx);
        }
    }

    // ─── Navigation with Back/Forward Stack ───────────────────────────────────

    pub fn navigate(&mut self, ctx: &mut Context, target: Route) {
        if self.route == target {
            return;
        }
        self.history.truncate(self.history_idx + 1);
        self.history.push(target.clone());
        self.history_idx = self.history.len() - 1;
        self.route = target;
        self.playlist_search.clear();
        self.page_appear = Spring::new(0.0);
        ctx.request_repaint();
    }

    pub fn can_go_back(&self) -> bool {
        self.history_idx > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.history_idx + 1 < self.history.len()
    }

    pub fn go_back(&mut self, ctx: &mut Context) {
        if self.history_idx > 0 {
            self.history_idx -= 1;
            self.route = self.history[self.history_idx].clone();
            self.page_appear = Spring::new(0.0);
            ctx.request_repaint();
        }
    }

    pub fn go_forward(&mut self, ctx: &mut Context) {
        if self.history_idx + 1 < self.history.len() {
            self.history_idx += 1;
            self.route = self.history[self.history_idx].clone();
            self.page_appear = Spring::new(0.0);
            ctx.request_repaint();
        }
    }

    // ─── Persistence Helpers ──────────────────────────────────────────────────

    pub fn save_glass_prefs(&self) {
        if let Ok(json) = serde_json::to_string(&self.glass) {
            let _ = self.db.set_setting("gpu_glass_config", &json);
        }
        if let Ok(s) = serde_json::to_string(&self.scene) {
            let _ = self.db.set_setting("gpu_scene", &s);
        }
    }

    pub fn sync_dsp_to_engine(&self) {
        self.audio.update_dsp(self.dsp.clone());
    }

    pub fn save_loopy(&self) {
        if !self.dsp.loopy.track_id.is_empty() {
            let _ = self.db.save_loopy(&self.dsp.loopy);
        }
        self.sync_dsp_to_engine();
    }

    // ─── Playback & Queue Control ─────────────────────────────────────────────

    pub fn play_track_in_list(&mut self, ctx: &mut Context, list: Vec<Track>, index: usize) {
        if list.is_empty() {
            return;
        }
        let filtered: Vec<Track> = list
            .into_iter()
            .filter(|t| !self.is_artist_blocked(&t.artist))
            .collect();
        if filtered.is_empty() {
            ctx.toast(Some(Icon::Warning), "All tracks in this list are from blocked artists");
            return;
        }
        let idx = index.min(filtered.len() - 1);
        self.queue = filtered;
        self.queue_idx = idx;
        let track = self.queue[idx].clone();
        self.start_playing_track(ctx, track);
    }

    pub fn play_single_track(&mut self, ctx: &mut Context, track: Track) {
        self.queue = vec![track.clone()];
        self.queue_idx = 0;
        self.start_playing_track(ctx, track);
    }

    pub fn add_to_queue(&mut self, ctx: &mut Context, track: Track) {
        self.queue.push(track.clone());
        ctx.toast(Some(Icon::Plus), format!("Added '{}' to queue", track.title));
    }

    pub fn play_next_in_queue(&mut self, ctx: &mut Context, track: Track) {
        let insert_at = (self.queue_idx + 1).min(self.queue.len());
        self.queue.insert(insert_at, track.clone());
        ctx.toast(Some(Icon::Forward), format!("Playing '{}' next", track.title));
    }

    pub fn is_artist_blocked(&self, artist: &str) -> bool {
        let primary = artist.split(',').next().unwrap_or(artist).trim().to_lowercase();
        self.blocked_artists.contains(&primary)
    }

    pub fn start_playing_track(&mut self, ctx: &mut Context, track: Track) {
        self.record_active_play_if_eligible();
        self.last_error = None;
        self.loading_track_id = Some(track.id.clone());
        self.current_track = Some(track.clone());
        self.current_audio_path = None;
        self.current_source_info = AudioSourceInfo::default();
        self.lyrics = self.db.get_lyrics(&track.id).ok().flatten();
        self.lyrics_loading = self.lyrics.is_none();
        self.lyrics_translation = self
            .db
            .get_lyrics_translation(&track.id, &self.lyrics_target_lang)
            .ok()
            .flatten();
        self.lyrics_translating = false;
        self.lyrics_word_syncing = false;
        self.dsp.loopy = self.db.get_loopy(&track.id).unwrap_or_else(|_| LoopyConfig {
            track_id: track.id.clone(),
            ..Default::default()
        });
        self.sync_dsp_to_engine();
        self.audio.set_playing(false);
        self.play_recorded_for = None;
        self.play_started_at = Some(Instant::now());

        let db = self.db.clone();
        let http = self.http.clone();
        let resolver = self.resolver.clone();
        let audio = self.audio.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        let max_cache = self.max_cache_mb;
        let tr = track.clone();

        self.runtime.spawn(async move {
            // 1. Resolve audio file (Local -> Offline Cache -> ISRC -> VISIONOS/yt-dlp)
            let res = resolver.resolve_playable(&db, &tr, max_cache).await;
            match res {
                Ok(mut resolved) => {
                    let path = resolved.path.clone();
                    let saved_path = path.clone();
                    let audio_ref = audio.clone();
                    let load_res =
                        tokio::task::spawn_blocking(move || audio_ref.load_file_and_play(&path))
                            .await
                            .map_err(|e| format!("Decode task failed: {e}"))
                            .and_then(|r| r);
                    match load_res {
                        Ok((sr, dur)) => {
                            resolved.info.sample_rate = sr;
                            resolved.info.channels = 2;
                            let _ = tx.send(UiEvent::TrackReady {
                                track_id: tr.id.clone(),
                                info: resolved.info,
                                duration_sec: dur,
                                audio_path: saved_path,
                            });
                        }
                        Err(e) => {
                            let _ = tx.send(UiEvent::TrackError {
                                track_id: tr.id.clone(),
                                error: e,
                            });
                        }
                    }
                }
                Err(e) => {
                    let _ = tx.send(UiEvent::TrackError {
                        track_id: tr.id.clone(),
                        error: e,
                    });
                }
            }
            if let Some(ref w) = waker {
                w.wake();
            }

            // 2. Fetch 3-tier synced lyrics in parallel
            if let Ok(lyr) = lyrics::get_lyrics(&db, &http, &tr, false).await {
                let _ = tx.send(UiEvent::LyricsLoaded {
                    track_id: tr.id.clone(),
                    lyrics: lyr,
                });
                if let Some(ref w) = waker {
                    w.wake();
                }
            }

            // 3. Enrich exact release date if missing
            if tr.release_date.as_deref().map(|s| s.len() < 10).unwrap_or(true) {
                if let Ok(Some(date)) = lyrics::enrich_release_date(&db, &http, &tr).await {
                    let _ = tx.send(UiEvent::ReleaseDateUpdated {
                        track_id: tr.id.clone(),
                        date,
                    });
                    if let Some(ref w) = waker {
                        w.wake();
                    }
                }
            }
        });
        ctx.request_repaint();
    }

    pub fn toggle_play_pause(&mut self, ctx: &mut Context) {
        if self.audio_snap.duration_sec > 0.1 {
            let next = !self.audio.is_playing();
            self.audio.set_playing(next);
            ctx.request_repaint();
        } else if let Some(track) = self.current_track.clone() {
            self.start_playing_track(ctx, track);
        } else if let Some(first) = self.favorites.first().cloned() {
            self.play_track_in_list(ctx, self.favorites.clone(), 0);
            let _ = first;
        }
    }

    pub fn next_track(&mut self, ctx: &mut Context) {
        if self.queue.is_empty() {
            return;
        }
        if self.repeat == RepeatMode::One {
            self.audio.seek_seconds(0.0);
            self.audio.set_playing(true);
            return;
        }
        let next_idx = if self.shuffle && self.queue.len() > 1 {
            let t = (ctx.time * 1000.0) as usize;
            let mut candidate = (t.wrapping_mul(2654435761) >> 16) % self.queue.len();
            if candidate == self.queue_idx {
                candidate = (candidate + 1) % self.queue.len();
            }
            candidate
        } else if self.queue_idx + 1 < self.queue.len() {
            self.queue_idx + 1
        } else if self.repeat == RepeatMode::All {
            0
        } else {
            return;
        };
        self.queue_idx = next_idx;
        let tr = self.queue[next_idx].clone();
        self.start_playing_track(ctx, tr);
    }

    pub fn prev_track(&mut self, ctx: &mut Context) {
        if self.audio_snap.position_sec > 3.5 {
            self.audio.seek_seconds(0.0);
            return;
        }
        if self.queue.is_empty() {
            return;
        }
        let prev_idx = if self.queue_idx > 0 {
            self.queue_idx - 1
        } else if self.repeat == RepeatMode::All {
            self.queue.len() - 1
        } else {
            0
        };
        self.queue_idx = prev_idx;
        let tr = self.queue[prev_idx].clone();
        self.start_playing_track(ctx, tr);
    }

    pub fn surprise_me(&mut self, ctx: &mut Context) {
        let pool = if !self.favorites.is_empty() {
            self.favorites.clone()
        } else if let Some(pl) = self.playlists.first() {
            pl.tracks.clone()
        } else {
            self.local_tracks.clone()
        };
        if pool.is_empty() {
            ctx.toast(Some(Icon::Info), "Sync Spotify or add local files first");
            return;
        }
        let idx = ((ctx.time * 9973.0) as usize) % pool.len();
        self.shuffle = true;
        self.play_track_in_list(ctx, pool, idx);
    }

    pub fn toggle_like(&mut self, ctx: &mut Context, track: Track) {
        match self.db.toggle_favorite(&track) {
            Ok(is_now_liked) => {
                if is_now_liked {
                    self.favorite_ids.insert(track.id.clone());
                    if !self.favorites.iter().any(|t| t.id == track.id) {
                        self.favorites.insert(0, track.clone());
                    }
                    ctx.toast(Some(Icon::Heart), format!("Liked '{}'", track.title));
                } else {
                    self.favorite_ids.remove(&track.id);
                    self.favorites.retain(|t| t.id != track.id);
                    ctx.toast(Some(Icon::Heart), format!("Removed '{}' from Liked Songs", track.title));
                }
                if let Some(sid) = track.spotify_id.clone() {
                    let db = self.db.clone();
                    let http = self.http.clone();
                    self.runtime.spawn(async move {
                        let _ = spotify::spotify_toggle_like(&db, &http, &sid, is_now_liked).await;
                    });
                }
            }
            Err(e) => ctx.toast(Some(Icon::Warning), e),
        }
    }

    pub fn record_active_play_if_eligible(&mut self) {
        let Some(ref tr) = self.current_track else {
            return;
        };
        if self.play_recorded_for.as_deref() == Some(tr.id.as_str()) {
            return;
        }
        if let Some(started) = self.play_started_at {
            let elapsed_ms = started.elapsed().as_millis() as i64;
            if elapsed_ms >= 15_000 {
                let _ = self.db.record_play(tr, elapsed_ms);
                self.play_recorded_for = Some(tr.id.clone());
                if let Ok(s) = self.db.get_stats() {
                    self.stats = s;
                }
            }
        }
    }

    // ─── Async Background Commands ────────────────────────────────────────────

    pub fn trigger_home_fetch(&mut self, ctx: &Context) {
        let db = self.db.clone();
        let http = self.http.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        self.runtime.spawn(async move {
            if let Ok(sections) = spotify::spotify_home(&db, &http).await {
                if !sections.is_empty() {
                    let _ = tx.send(UiEvent::HomeLoaded(sections));
                    if let Some(w) = waker {
                        w.wake();
                    }
                }
            }
        });
    }

    pub fn trigger_spotify_sync(&mut self, ctx: &Context) {
        if self.syncing_spotify {
            return;
        }
        self.syncing_spotify = true;
        let db = self.db.clone();
        let http = self.http.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        self.runtime.spawn(async move {
            match spotify::spotify_sync_library(&db, &http).await {
                Ok(synced) => {
                    let playlists = db.get_playlists().unwrap_or(synced);
                    let favorites = db.get_favorites().unwrap_or_default();
                    let status = spotify::spotify_get_status(&db).unwrap_or_default();
                    let _ = tx.send(UiEvent::SpotifySynced {
                        status,
                        playlists,
                        favorites,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiEvent::Error(format!("Spotify sync: {e}")));
                }
            }
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    pub fn trigger_search(&mut self, ctx: &mut Context, query: String) {
        let q = query.trim().to_string();
        if q.is_empty() {
            return;
        }
        let _ = self.db.add_search_history(&q);
        self.search_history = self.db.get_search_history().unwrap_or_default();
        self.global_search = q.clone();
        self.search_loading = true;
        self.soundcloud_loading = true;
        self.soundcloud_results.clear();
        self.navigate(ctx, Route::Search);

        let db = self.db.clone();
        let http = self.http.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        let q_sp = q.clone();
        self.runtime.spawn(async move {
            match spotify::spotify_search_all(&db, &http, &q_sp, "all").await {
                Ok(results) => {
                    let _ = tx.send(UiEvent::SearchLoaded { query: q_sp, results });
                }
                Err(e) => {
                    // Fallback to YTM search if Spotify token is unavailable
                    if let Ok(tracks) = ytm::ytm_search(&db, &http, &q_sp, "songs").await {
                        let _ = tx.send(UiEvent::SearchLoaded {
                            query: q_sp,
                            results: SpotifySearchResults {
                                tracks,
                                ..Default::default()
                            },
                        });
                    } else {
                        let _ = tx.send(UiEvent::Error(e));
                    }
                }
            }
            if let Some(w) = waker {
                w.wake();
            }
        });

        // Parallel SoundCloud catalog search
        let http_sc = self.http.clone();
        let tx_sc = self.tx.clone();
        let waker_sc = ctx.waker();
        self.runtime.spawn(async move {
            let tracks = soundcloud::search_tracks(&http_sc, &q)
                .await
                .unwrap_or_default();
            let _ = tx_sc.send(UiEvent::SoundCloudSearchLoaded { query: q, tracks });
            if let Some(w) = waker_sc {
                w.wake();
            }
        });
    }

    pub fn trigger_ai_word_sync(&mut self, ctx: &mut Context) {
        if self.lyrics_word_syncing {
            return;
        }
        let Some(track) = self.current_track.clone() else {
            ctx.toast(Some(Icon::Info), "Play a track first to run AI Word-Sync");
            return;
        };
        let Some(existing) = self.lyrics.clone() else {
            ctx.toast(Some(Icon::Info), "No lyrics loaded yet to word-sync");
            return;
        };
        self.lyrics_word_syncing = true;
        ctx.toast(Some(Icon::Flash), "Running AI Hybrid Word-Sync...");

        let db = self.db.clone();
        let http = self.http.clone();
        let resolver = self.resolver.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        let max_cache = self.max_cache_mb;
        let cached_path = self.current_audio_path.clone();

        self.runtime.spawn(async move {
            let audio_path = match cached_path {
                Some(p) if p.exists() => Ok(p),
                _ => resolver
                    .resolve_playable(&db, &track, max_cache)
                    .await
                    .map(|r| r.path),
            };
            match audio_path {
                Ok(path) => {
                    match lyrics::ai_word_sync_lyrics(&http, &db, &track, &path, &existing).await {
                        Ok(synced) => {
                            let _ = tx.send(UiEvent::LyricsWordSynced {
                                track_id: track.id,
                                lyrics: synced,
                            });
                        }
                        Err(err) => {
                            let _ = tx.send(UiEvent::LyricsAiError {
                                track_id: track.id,
                                error: format!("AI Word-Sync failed: {err}"),
                            });
                        }
                    }
                }
                Err(err) => {
                    let _ = tx.send(UiEvent::LyricsAiError {
                        track_id: track.id,
                        error: format!("Audio not available for AI Word-Sync: {err}"),
                    });
                }
            }
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    pub fn trigger_translate_lyrics(&mut self, ctx: &mut Context, mode: &str) {
        let norm = mode.trim().to_ascii_lowercase();
        if norm == "off" {
            self.lyrics_translate_mode = "off".to_string();
            self.lyrics_translating = false;
            ctx.request_repaint();
            return;
        }
        let Some(track) = self.current_track.clone() else {
            return;
        };
        let Some(lyr) = self.lyrics.clone() else {
            ctx.toast(Some(Icon::Info), "No lyrics loaded to translate");
            return;
        };
        self.lyrics_translate_mode = norm.clone();

        // Check if already loaded in memory with matching track & mode
        if let Some(ref existing) = self.lyrics_translation {
            if existing.track_id == track.id
                && existing.target_lang == self.lyrics_target_lang
                && (existing.mode == norm || existing.mode == "both")
            {
                self.lyrics_translating = false;
                ctx.request_repaint();
                return;
            }
        }

        self.lyrics_translating = true;
        let db = self.db.clone();
        let http = self.http.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        let target_lang = self.lyrics_target_lang.clone();

        self.runtime.spawn(async move {
            match lyrics::translate_lyrics(&http, &db, &track.id, &lyr.lines, &target_lang, &norm)
                .await
            {
                Ok(translation) => {
                    let _ = tx.send(UiEvent::LyricsTranslated {
                        track_id: track.id,
                        translation,
                    });
                }
                Err(err) => {
                    let _ = tx.send(UiEvent::LyricsAiError {
                        track_id: track.id,
                        error: format!("Lyrics translation failed: {err}"),
                    });
                }
            }
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    pub fn trigger_open_entity(&mut self, ctx: &mut Context, uri: String, save_to_db: bool) {
        if uri.contains(":artist:") || uri.contains("/artist/") {
            let aid = uri.rsplit([':', '/']).next().unwrap_or(&uri).to_string();
            self.trigger_open_artist(ctx, aid);
            return;
        }
        self.navigate(ctx, Route::RemotePlaylist);
        let db = self.db.clone();
        let http = self.http.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        self.runtime.spawn(async move {
            let res = if save_to_db {
                spotify::spotify_open_entity(&db, &http, &uri).await
            } else {
                spotify::spotify_preview_entity(&db, &http, &uri).await
            };
            match res {
                Ok(pl) => {
                    let _ = tx.send(UiEvent::RemotePlaylistLoaded(pl));
                }
                Err(e) => {
                    let _ = tx.send(UiEvent::Error(e));
                }
            }
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    pub fn trigger_open_artist(&mut self, ctx: &mut Context, artist_id: String) {
        self.navigate(ctx, Route::Artist(artist_id.clone()));
        let db = self.db.clone();
        let http = self.http.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        self.runtime.spawn(async move {
            match spotify::spotify_get_artist(&db, &http, &artist_id).await {
                Ok(detail) => {
                    let _ = tx.send(UiEvent::ArtistLoaded(detail));
                }
                Err(e) => {
                    let _ = tx.send(UiEvent::Error(e));
                }
            }
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    pub fn trigger_save_entity_to_library(&mut self, ctx: &Context, uri: String, playlist: Option<Playlist>) {
        if let Some(ref pl) = playlist {
            if let Ok(saved) = self.db.upsert_playlist_with_tracks(pl) {
                if !self.playlists.iter().any(|p| p.id == saved.id) {
                    self.playlists.insert(0, saved);
                }
            }
        }
        let db = self.db.clone();
        let http = self.http.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        self.runtime.spawn(async move {
            let res = if let Some(pl) = playlist {
                spotify::spotify_save_to_library(&db, &http, pl).await.map(|_| ())
            } else {
                spotify::spotify_follow_uri(&db, &http, &uri).await
            };
            match res {
                Ok(()) => {
                    let _ = tx.send(UiEvent::Toast {
                        icon: Some(Icon::Check),
                        message: "Saved to your Spotify Library".to_string(),
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiEvent::Toast {
                        icon: Some(Icon::Check),
                        message: format!("Saved locally (Spotify sync: {e})"),
                    });
                }
            }
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    pub fn trigger_import_url(&mut self, ctx: &mut Context, url: String) {
        let u = url.trim().to_string();
        if u.is_empty() {
            return;
        }
        let db = self.db.clone();
        let http = self.http.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        self.runtime.spawn(async move {
            match spotify::spotify_import_url(&db, &http, &u).await {
                Ok(pl) => {
                    let _ = tx.send(UiEvent::RemotePlaylistLoaded(pl.clone()));
                    let playlists = db.get_playlists().unwrap_or_default();
                    let favorites = db.get_favorites().unwrap_or_default();
                    let status = spotify::spotify_get_status(&db).unwrap_or_default();
                    let _ = tx.send(UiEvent::SpotifySynced {
                        status,
                        playlists,
                        favorites,
                    });
                    let _ = tx.send(UiEvent::Toast {
                        icon: Some(Icon::Check),
                        message: format!("Imported '{}' ({} tracks)", pl.name, pl.track_count),
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiEvent::Error(e));
                }
            }
            if let Some(w) = waker {
                w.wake();
            }
        });
        self.navigate(ctx, Route::RemotePlaylist);
    }

    pub fn trigger_connect_sp_dc(&mut self, ctx: &Context, sp_dc: String) {
        let db = self.db.clone();
        let http = self.http.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        self.runtime.spawn(async move {
            match spotify::spotify_connect_sp_dc(&db, &http, &sp_dc).await {
                Ok(status) => {
                    let _ = tx.send(UiEvent::SpotifyConnected(status));
                }
                Err(e) => {
                    let _ = tx.send(UiEvent::Error(format!("Spotify sp_dc sign-in failed: {e}")));
                }
            }
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    pub fn trigger_youtube_login(&mut self, ctx: &mut Context) {
        if self.yt_login_pending {
            ctx.toast(Some(Icon::Info), "YouTube sign-in window is already open");
            return;
        }
        self.yt_login_pending = true;
        if self.last_error.is_some() {
            self.retry_track_after_yt_login = self.current_track.clone();
        }
        let db = self.db.clone();
        let http = self.http.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        let rt_handle = self.runtime.handle().clone();

        if let Err(e) = auth_window::open_youtube_login_window(move |res| match res {
            Ok(sess) => {
                rt_handle.spawn(async move {
                    match ytm::ytm_save_session(
                        &db,
                        &http,
                        sess.cookie_header,
                        sess.sapisid,
                        Some(sess.netscape_cookies_txt),
                    )
                    .await
                    {
                        Ok(status) => {
                            let _ = tx.send(UiEvent::YtmConnected(status));
                        }
                        Err(err) => {
                            let _ = tx.send(UiEvent::AuthWindowClosed(Some(format!(
                                "YouTube sign-in failed: {err}"
                            ))));
                        }
                    }
                    if let Some(w) = waker {
                        w.wake();
                    }
                });
            }
            Err(err) => {
                let _ = tx.send(UiEvent::AuthWindowClosed(Some(err)));
                if let Some(w) = waker {
                    w.wake();
                }
            }
        }) {
            self.yt_login_pending = false;
            ctx.toast(Some(Icon::Warning), e);
        } else {
            ctx.toast(
                Some(Icon::Info),
                "Sign in with your Google account in the popup window",
            );
        }
    }

    pub fn trigger_spotify_login(&mut self, ctx: &mut Context) {
        if self.spotify_login_pending {
            ctx.toast(Some(Icon::Info), "Spotify sign-in window is already open");
            return;
        }
        self.spotify_login_pending = true;
        let db = self.db.clone();
        let http = self.http.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        let rt_handle = self.runtime.handle().clone();

        if let Err(e) = auth_window::open_spotify_login_window(move |res| match res {
            Ok(sess) => {
                rt_handle.spawn(async move {
                    match spotify::spotify_connect_sp_dc(&db, &http, &sess.sp_dc).await {
                        Ok(status) => {
                            let _ = tx.send(UiEvent::SpotifyConnected(status));
                        }
                        Err(err) => {
                            let _ = tx.send(UiEvent::AuthWindowClosed(Some(format!(
                                "Spotify sign-in failed: {err}"
                            ))));
                        }
                    }
                    if let Some(w) = waker {
                        w.wake();
                    }
                });
            }
            Err(err) => {
                let _ = tx.send(UiEvent::AuthWindowClosed(Some(err)));
                if let Some(w) = waker {
                    w.wake();
                }
            }
        }) {
            self.spotify_login_pending = false;
            ctx.toast(Some(Icon::Warning), e);
        } else {
            ctx.toast(
                Some(Icon::Info),
                "Sign in with Spotify in the popup window",
            );
        }
    }

    pub fn trigger_swap_source_search(&mut self, ctx: &Context) {
        let Some(tr) = self.current_track.clone() else {
            return;
        };
        self.swap_modal_open = true;
        self.swap_loading = true;
        self.swap_candidates.clear();
        let db = self.db.clone();
        let http = self.http.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        let q = format!("{} {}", tr.title, tr.artist);
        self.runtime.spawn(async move {
            let mut list = ytm::ytm_search(&db, &http, &q, "songs")
                .await
                .unwrap_or_default();
            if list.len() < 4 {
                if let Ok(more) = ytm::ytm_search(&db, &http, &q, "all").await {
                    list.extend(more);
                }
            }
            let _ = tx.send(UiEvent::SwapCandidatesLoaded {
                track_id: tr.id,
                candidates: list,
            });
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    pub fn apply_swap_source(&mut self, ctx: &mut Context, cand: Track) {
        let Some(cur) = self.current_track.clone() else {
            return;
        };
        let Some(vid) = cand.ytm_video_id.clone() else {
            return;
        };
        let rec = AudioMatchRecord {
            track_id: cur.id.clone(),
            ytm_video_id: vid,
            matched_title: Some(cand.title.clone()),
            matched_artist: Some(cand.artist.clone()),
            duration_ms: cand.duration_ms,
            is_override: true,
        };
        let _ = self.db.save_audio_match(&rec);
        self.swap_modal_open = false;
        ctx.toast(
            Some(Icon::Check),
            format!("Swapped audio source -> {}", cand.title),
        );
        self.start_playing_track(ctx, cur);
    }

    pub fn trigger_cache_playlist_offline(&mut self, ctx: &mut Context, name: String, tracks: Vec<Track>) {
        let total = tracks.len();
        if total == 0 {
            return;
        }
        ctx.toast(
            Some(Icon::Download),
            format!("Caching {} tracks from '{}' offline...", total, name),
        );
        let db = self.db.clone();
        let resolver = self.resolver.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        let max_mb = self.max_cache_mb;
        self.runtime.spawn(async move {
            let mut ok_count = 0usize;
            for tr in tracks.into_iter().take(50) {
                if resolver.resolve_playable(&db, &tr, max_mb).await.is_ok() {
                    ok_count += 1;
                }
            }
            let _ = tx.send(UiEvent::PlaylistCached {
                name,
                cached_count: ok_count,
                total,
            });
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    pub fn trigger_local_scan(&mut self, ctx: &Context) {
        let folders = self.local_folders.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();
        self.runtime.spawn(async move {
            let scanned = tokio::task::spawn_blocking(move || scan_local_folders(&folders))
                .await
                .unwrap_or_default();
            let _ = tx.send(UiEvent::LocalFilesScanned(scanned));
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    pub fn handle_dropped_file(&mut self, ctx: &mut Context, path: &std::path::Path) {
        if path.is_dir() {
            let p_str = path.display().to_string();
            let _ = self.db.add_local_folder(&p_str);
            self.local_folders = self.db.get_local_folders().unwrap_or_default();
            self.trigger_local_scan(ctx);
            self.navigate(ctx, Route::LocalFiles);
            ctx.toast(Some(Icon::Folder), format!("Scanning local folder: {p_str}"));
            return;
        }
        if let Some(tr) = track_from_local_path(path) {
            if !self.local_tracks.iter().any(|t| t.id == tr.id) {
                self.local_tracks.insert(0, tr.clone());
            }
            self.play_single_track(ctx, tr);
        } else {
            ctx.toast(Some(Icon::Warning), "Drop MP3, FLAC, M4A, AAC, OGG, WAV files or a folder");
        }
    }

    // ─── Per-Frame Event Drain & Playback Tick ────────────────────────────────

    pub fn poll_background_events(&mut self, ctx: &mut Context) {
        self.covers.poll_uploads(ctx);

        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                UiEvent::SpotifySynced {
                    status,
                    playlists,
                    favorites,
                } => {
                    self.syncing_spotify = false;
                    self.spotify_status = status;
                    if !playlists.is_empty() {
                        self.playlists = playlists;
                    }
                    if !favorites.is_empty() {
                        self.favorite_ids = favorites.iter().map(|t| t.id.clone()).collect();
                        self.favorites = favorites;
                    }
                    ctx.toast(Some(Icon::Check), "Spotify library synced");
                }
                UiEvent::HomeLoaded(sections) => {
                    self.home_sections = sections;
                }
                UiEvent::SearchLoaded { results, .. } => {
                    self.search_loading = false;
                    self.search_results = results;
                }
                UiEvent::SoundCloudSearchLoaded { tracks, .. } => {
                    self.soundcloud_loading = false;
                    self.soundcloud_results = tracks;
                }
                UiEvent::RemotePlaylistLoaded(pl) => {
                    self.remote_playlist = Some(pl);
                }
                UiEvent::ArtistLoaded(detail) => {
                    self.artist_detail = Some(detail);
                }
                UiEvent::TrackReady {
                    track_id,
                    info,
                    duration_sec,
                    audio_path,
                } => {
                    if self.current_track.as_ref().map(|t| t.id.as_str()) == Some(track_id.as_str()) {
                        self.loading_track_id = None;
                        self.current_audio_path = Some(audio_path);
                        self.current_source_info = info;
                        if let Some(ref mut tr) = self.current_track {
                            if tr.duration_ms <= 0 && duration_sec > 0.0 {
                                tr.duration_ms = (duration_sec * 1000.0) as i64;
                            }
                        }
                    }
                }
                UiEvent::TrackError { track_id, error } => {
                    if self.current_track.as_ref().map(|t| t.id.as_str()) == Some(track_id.as_str()) {
                        self.loading_track_id = None;
                        self.last_error = Some(error.clone());
                        ctx.toast(Some(Icon::Warning), error);
                    }
                }
                UiEvent::LyricsLoaded { track_id, lyrics } => {
                    if self.current_track.as_ref().map(|t| t.id.as_str()) == Some(track_id.as_str()) {
                        self.lyrics = Some(lyrics);
                        self.lyrics_loading = false;
                    }
                }
                UiEvent::LyricsWordSynced { track_id, lyrics } => {
                    self.lyrics_word_syncing = false;
                    if self.current_track.as_ref().map(|t| t.id.as_str()) == Some(track_id.as_str()) {
                        self.lyrics = Some(lyrics);
                        self.lyrics_translation = None;
                        ctx.toast(Some(Icon::Check), "AI Word-Sync complete!");
                    }
                }
                UiEvent::LyricsTranslated { track_id, translation } => {
                    self.lyrics_translating = false;
                    if self.current_track.as_ref().map(|t| t.id.as_str()) == Some(track_id.as_str()) {
                        self.lyrics_translation = Some(translation);
                    }
                }
                UiEvent::LyricsAiError { track_id, error } => {
                    if self.current_track.as_ref().map(|t| t.id.as_str()) == Some(track_id.as_str()) {
                        self.lyrics_word_syncing = false;
                        self.lyrics_translating = false;
                    }
                    ctx.toast(Some(Icon::Warning), error);
                }
                UiEvent::ReleaseDateUpdated { track_id, date } => {
                    if let Some(ref mut tr) = self.current_track {
                        if tr.id == track_id {
                            tr.release_date = Some(date.clone());
                        }
                    }
                    for t in &mut self.favorites {
                        if t.id == track_id {
                            t.release_date = Some(date.clone());
                        }
                    }
                }
                UiEvent::SwapCandidatesLoaded { candidates, .. } => {
                    self.swap_loading = false;
                    self.swap_candidates = candidates;
                }
                UiEvent::LocalFilesScanned(tracks) => {
                    let n = tracks.len();
                    self.local_tracks = tracks;
                    if n > 0 {
                        ctx.toast(Some(Icon::Folder), format!("Indexed {n} local audio files"));
                    }
                }
                UiEvent::PlaylistCached {
                    name,
                    cached_count,
                    total,
                } => {
                    ctx.toast(
                        Some(Icon::Check),
                        format!("Cached {cached_count}/{total} tracks from '{name}' offline"),
                    );
                }
                UiEvent::SpotifyConnected(status) => {
                    self.spotify_login_pending = false;
                    self.spotify_status = status;
                    self.sp_dc_input.clear();
                    ctx.toast(Some(Icon::Check), "Connected to Spotify!");
                    self.trigger_home_fetch(ctx);
                    self.trigger_spotify_sync(ctx);
                }
                UiEvent::YtmConnected(status) => {
                    self.yt_login_pending = false;
                    let name = status
                        .account_name
                        .clone()
                        .unwrap_or_else(|| "YouTube".to_string());
                    self.ytm_status = status;
                    self.last_error = None;
                    ctx.toast(Some(Icon::Check), format!("Signed in to YouTube as {name}"));
                    if let Some(tr) = self.retry_track_after_yt_login.take() {
                        self.start_playing_track(ctx, tr);
                    }
                }
                UiEvent::AuthWindowClosed(msg) => {
                    self.yt_login_pending = false;
                    self.spotify_login_pending = false;
                    if let Some(m) = msg {
                        ctx.toast(Some(Icon::Info), m);
                    }
                }
                UiEvent::Toast { icon, message } => {
                    ctx.toast(icon, message);
                }
                UiEvent::Error(err) => {
                    self.syncing_spotify = false;
                    self.search_loading = false;
                    ctx.toast(Some(Icon::Warning), err);
                }
            }
            ctx.request_repaint();
        }

        // Pull live audio telemetry snapshot
        self.audio_snap = self.audio.snapshot();

        // Update dynamic album accent color from loaded cover
        if let Some(ref tr) = self.current_track {
            self.dynamic_accent = self.covers.accent_for(&tr.artwork_url);
        }

        // Sleep timer with 15-second gentle fade-out
        if let Some(end_at) = self.sleep_end_at {
            let now = Instant::now();
            if now >= end_at {
                self.sleep_end_at = None;
                self.audio.set_playing(false);
                self.dsp.sleep_fade = 1.0;
                self.sync_dsp_to_engine();
                ctx.toast(Some(Icon::Moon), "Sleep timer paused playback");
            } else {
                let rem = (end_at - now).as_secs_f32();
                let new_fade = if rem < 15.0 { (rem / 15.0).clamp(0.05, 1.0) } else { 1.0 };
                if (new_fade - self.dsp.sleep_fade).abs() > 0.02 {
                    self.dsp.sleep_fade = new_fade;
                    self.sync_dsp_to_engine();
                }
            }
        }

        // Auto-advance when native audio engine reaches end of track
        if self.audio_snap.ended_generation != self.last_ended_gen {
            self.last_ended_gen = self.audio_snap.ended_generation;
            self.record_active_play_if_eligible();
            self.next_track(ctx);
        }

        // Periodic play history check & Discord Rich Presence update (every 4s)
        if self.last_discord_sync.elapsed() >= Duration::from_secs(4) {
            self.last_discord_sync = Instant::now();
            self.record_active_play_if_eligible();
            self.discord.update(
                self.current_track.clone(),
                self.audio_snap.is_playing,
                (self.audio_snap.position_sec * 1000.0) as i64,
                self.discord_enabled,
            );
        }

        // Keep GPU frames smooth while playing (30 fps in Energy Saver, full refresh otherwise)
        if self.audio_snap.is_playing || self.loading_track_id.is_some() {
            if self.energy_saver {
                ctx.request_repaint_after(Duration::from_millis(33));
            } else {
                ctx.request_repaint();
            }
        }
    }

    pub fn add_skip_zone_at_current(&mut self) {
        let cur = self.audio_snap.position_sec;
        let dur = self.audio_snap.duration_sec.max(cur + 10.0);
        let end = (cur + 10.0).min(dur);
        if let Some(ref tr) = self.current_track {
            self.dsp.loopy.track_id = tr.id.clone();
        }
        self.dsp.loopy.skip_zones.push(SkipZone {
            id: uuid::Uuid::new_v4().to_string(),
            start_sec: cur,
            end_sec: end,
            label: Some(format!("Skip {}", self.dsp.loopy.skip_zones.len() + 1)),
        });
        self.save_loopy();
    }

    pub fn current_eq_preset_name(&self) -> &str {
        self.eq_presets
            .get(self.eq_preset_idx)
            .map(|p| p.name.as_str())
            .unwrap_or("Custom")
    }
}
