use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub source: String, // "spotify" | "ytm" | "local"
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: Option<String>,
    pub duration_ms: i64,
    pub artwork_url: String,
    pub release_date: Option<String>,
    #[serde(default)]
    pub added_at: Option<String>,
    pub ytm_video_id: Option<String>,
    pub spotify_id: Option<String>,
    #[serde(default)]
    pub is_explicit: bool,
    pub play_count_text: Option<String>,
}

impl Track {
    pub fn duration_text(&self) -> String {
        format_ms(self.duration_ms)
    }

    pub fn clean_added_at(&self) -> Option<&str> {
        self.added_at.as_deref().and_then(|s| {
            let t = s.trim();
            if t.is_empty() || t.starts_with("1970-01-01") {
                None
            } else {
                Some(t)
            }
        })
    }

    pub fn local_path(&self) -> Option<&str> {
        if self.source == "local" {
            self.id.strip_prefix("local:")
        } else {
            None
        }
    }
}

pub fn format_ms(ms: i64) -> String {
    let total_sec = (ms.max(0) / 1000) as u64;
    let m = total_sec / 60;
    let s = total_sec % 60;
    format!("{m}:{s:02}")
}

pub fn format_sec(sec: f64) -> String {
    let total = sec.max(0.0).round() as u64;
    let m = total / 60;
    let s = total % 60;
    format!("{m}:{s:02}")
}

pub fn format_short_date(raw: &str) -> String {
    let s = raw.trim();
    if s.len() < 4 || s.starts_with("1970-01-01") {
        return "—".to_string();
    }
    let date_part = if s.len() >= 10 { &s[..10] } else { s };
    let parts: Vec<&str> = date_part.split('-').collect();
    if parts.len() == 3 {
        let month = match parts[1] {
            "01" => "Jan",
            "02" => "Feb",
            "03" => "Mar",
            "04" => "Apr",
            "05" => "May",
            "06" => "Jun",
            "07" => "Jul",
            "08" => "Aug",
            "09" => "Sep",
            "10" => "Oct",
            "11" => "Nov",
            "12" => "Dec",
            _ => parts[1],
        };
        let day = parts[2].trim_start_matches('0');
        format!("{month} {day}, {}", parts[0])
    } else {
        date_part.to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricWord {
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricLine {
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
    #[serde(default)]
    pub words: Vec<LyricWord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricsData {
    pub track_id: String,
    pub provider: String,
    pub sync_type: String, // "word" | "line" | "plain" | "instrumental" | "none"
    pub lines: Vec<LyricLine>,
    pub plain_text: String,
    pub offset_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricsTranslationResult {
    pub track_id: String,
    pub target_lang: String,
    pub mode: String,
    pub translations: Vec<Option<String>>,
    pub romanizations: Vec<Option<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkipZone {
    pub id: String,
    pub start_sec: f64,
    pub end_sec: f64,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopyConfig {
    pub track_id: String,
    pub loop_enabled: bool,
    pub start_sec: Option<f64>,
    pub end_sec: Option<f64>,
    #[serde(default)]
    pub skip_zones: Vec<SkipZone>,
}

impl Default for LoopyConfig {
    fn default() -> Self {
        Self {
            track_id: String::new(),
            loop_enabled: false,
            start_sec: None,
            end_sec: None,
            skip_zones: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub description: String,
    pub source: String, // "local" | "spotify" | "ytm"
    pub source_url: Option<String>,
    pub artwork_url: String,
    pub track_count: usize,
    pub tracks: Vec<Track>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HomeCard {
    pub id: String,
    pub kind: String,   // "track" | "playlist" | "album" | "artist"
    pub source: String, // "ytm" | "spotify"
    pub title: String,
    pub subtitle: String,
    pub artwork_url: String,
    pub uri: String,
    pub track: Option<Track>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpotifySearchEntity {
    pub id: String,
    pub kind: String, // "playlist" | "album" | "artist" | "track"
    pub title: String,
    pub subtitle: String,
    pub description: Option<String>,
    pub artwork_url: String,
    pub uri: String,
    pub release_year: Option<String>,
    pub track: Option<Track>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SpotifySearchResults {
    pub top_result: Option<SpotifySearchEntity>,
    pub tracks: Vec<Track>,
    pub playlists: Vec<SpotifySearchEntity>,
    pub albums: Vec<SpotifySearchEntity>,
    pub artists: Vec<SpotifySearchEntity>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpotifyArtistDetail {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub artwork_url: String,
    pub header_url: Option<String>,
    pub bio: String,
    pub followers: Option<i64>,
    pub monthly_listeners: Option<i64>,
    pub top_tracks: Vec<Track>,
    pub albums: Vec<SpotifySearchEntity>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HomeSection {
    pub title: String,
    #[serde(default = "default_spotify_source")]
    pub source: String,
    pub items: Vec<Track>,
    #[serde(default)]
    pub cards: Vec<HomeCard>,
}

fn default_spotify_source() -> String {
    "spotify".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopItem {
    pub name: String,
    pub subtitle: String,
    pub artwork_url: String,
    pub play_count: i64,
    pub total_ms: i64,
    pub track_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ListeningStats {
    pub total_plays: i64,
    pub total_ms: i64,
    pub unique_tracks: i64,
    pub unique_artists: i64,
    pub today_ms: i64,
    pub week_ms: i64,
    pub streak_days: i64,
    pub daily_7d_mins: [f32; 7],
    pub top_tracks: Vec<TopItem>,
    pub top_artists: Vec<TopItem>,
    pub recent_plays: Vec<Track>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SpotifyAuthStatus {
    pub connected: bool,
    pub display_name: Option<String>,
    pub product: Option<String>,
    pub client_id: Option<String>,
    #[serde(default)]
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct YtmAuthStatus {
    pub connected: bool,
    pub account_name: Option<String>,
    pub handle: Option<String>,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            RepeatMode::Off => "Off",
            RepeatMode::All => "All",
            RepeatMode::One => "One",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AudioEffect {
    #[default]
    None,
    Sound8D,
    Underwater,
    UnderwaterWave,
    LoFi,
    Telephone,
    Echo,
    Chorus,
    Reverb,
}

impl AudioEffect {
    pub const ALL: &'static [AudioEffect] = &[
        AudioEffect::None,
        AudioEffect::Sound8D,
        AudioEffect::Underwater,
        AudioEffect::UnderwaterWave,
        AudioEffect::LoFi,
        AudioEffect::Telephone,
        AudioEffect::Echo,
        AudioEffect::Chorus,
        AudioEffect::Reverb,
    ];

    pub fn name(self) -> &'static str {
        match self {
            AudioEffect::None => "Off",
            AudioEffect::Sound8D => "8D Sound",
            AudioEffect::Underwater => "Underwater",
            AudioEffect::UnderwaterWave => "Underwater Wave",
            AudioEffect::LoFi => "Lo-Fi",
            AudioEffect::Telephone => "Telephone",
            AudioEffect::Echo => "Echo",
            AudioEffect::Chorus => "Chorus",
            AudioEffect::Reverb => "Reverb",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            AudioEffect::None => "Clean studio output",
            AudioEffect::Sound8D => "Spatial 360° binaural sweep with auto loudness speed",
            AudioEffect::Underwater => "Deep resonant 450 Hz low-pass warmth",
            AudioEffect::UnderwaterWave => "Slow undulating underwater filter sweep",
            AudioEffect::LoFi => "Warm tape band-limit, gentle bit-crush & subtle crackle",
            AudioEffect::Telephone => "Classic 300 Hz–3.4 kHz narrowband radio filter",
            AudioEffect::Echo => "Stereo ping-pong rhythmic feedback delay",
            AudioEffect::Chorus => "Lush dual-voice detuned shimmer",
            AudioEffect::Reverb => "Spacious stereo concert hall reflections",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NormalizationMode {
    #[default]
    Normal,
    Off,
    Quiet,
    Loud,
}

impl NormalizationMode {
    pub const ALL: &'static [NormalizationMode] = &[
        NormalizationMode::Off,
        NormalizationMode::Quiet,
        NormalizationMode::Normal,
        NormalizationMode::Loud,
    ];

    pub fn name(self) -> &'static str {
        match self {
            NormalizationMode::Off => "Off",
            NormalizationMode::Quiet => "Quiet (-18 LUFS)",
            NormalizationMode::Normal => "Normal (-14 LUFS)",
            NormalizationMode::Loud => "Loud (-11 LUFS)",
        }
    }

    pub fn target_rms(self) -> Option<f32> {
        match self {
            NormalizationMode::Off => None,
            NormalizationMode::Quiet => Some(0.11),
            NormalizationMode::Normal => Some(0.18),
            NormalizationMode::Loud => Some(0.26),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PlaylistSort {
    #[default]
    Custom,
    TitleAsc,
    ArtistAsc,
    DateAddedDesc,
    DateAddedAsc,
    ReleaseDesc,
    ReleaseAsc,
    DurationDesc,
    PlaysDesc,
}

impl PlaylistSort {
    pub const ALL: &'static [PlaylistSort] = &[
        PlaylistSort::Custom,
        PlaylistSort::TitleAsc,
        PlaylistSort::ArtistAsc,
        PlaylistSort::DateAddedDesc,
        PlaylistSort::DateAddedAsc,
        PlaylistSort::ReleaseDesc,
        PlaylistSort::ReleaseAsc,
        PlaylistSort::DurationDesc,
        PlaylistSort::PlaysDesc,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PlaylistSort::Custom => "Custom order",
            PlaylistSort::TitleAsc => "Title (A-Z)",
            PlaylistSort::ArtistAsc => "Artist (A-Z)",
            PlaylistSort::DateAddedDesc => "Date Added (Newest)",
            PlaylistSort::DateAddedAsc => "Date Added (Oldest)",
            PlaylistSort::ReleaseDesc => "Release Date (Newest)",
            PlaylistSort::ReleaseAsc => "Release Date (Oldest)",
            PlaylistSort::DurationDesc => "Duration (Longest)",
            PlaylistSort::PlaysDesc => "Plays (Highest)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EqPreset {
    pub name: String,
    pub gains: [f32; 12],
}

pub const EQ_FREQS_12: [f32; 12] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 6000.0, 8000.0, 12000.0, 16000.0,
];

pub fn builtin_eq_presets() -> Vec<EqPreset> {
    vec![
        EqPreset { name: "Flat".into(), gains: [0.0; 12] },
        EqPreset { name: "Bass Boost".into(), gains: [6.0, 5.5, 4.0, 2.0, 0.5, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 0.5] },
        EqPreset { name: "Deep Sub".into(), gains: [7.5, 6.0, 3.0, 0.5, -0.5, 0.0, 0.5, 1.0, 1.5, 1.5, 1.0, 0.5] },
        EqPreset { name: "Vocal Clarity".into(), gains: [-1.5, -1.0, 0.0, 1.5, 3.0, 4.0, 4.0, 2.5, 1.0, 0.5, 0.0, -0.5] },
        EqPreset { name: "Electronic / Phonk".into(), gains: [5.5, 4.5, 2.0, -0.5, -1.0, 0.5, 2.0, 3.5, 4.0, 4.5, 3.5, 2.5] },
        EqPreset { name: "Hip-Hop".into(), gains: [5.0, 4.5, 2.5, 1.0, -0.5, 0.0, 1.0, 1.5, 2.0, 2.5, 2.0, 1.0] },
        EqPreset { name: "Pop".into(), gains: [-1.0, 1.0, 2.5, 3.0, 2.0, 0.5, -0.5, 0.5, 1.5, 2.5, 2.0, 1.5] },
        EqPreset { name: "Rock".into(), gains: [4.0, 3.0, 1.0, -0.5, -1.0, 0.5, 2.5, 3.5, 4.0, 3.5, 2.5, 1.5] },
        EqPreset { name: "R&B / Soul".into(), gains: [3.5, 4.0, 2.5, 0.5, -1.0, 0.5, 1.5, 2.0, 1.5, 2.0, 2.5, 2.0] },
        EqPreset { name: "Jazz".into(), gains: [2.5, 2.0, 1.0, 1.5, -1.0, -1.0, 0.5, 1.5, 2.5, 3.0, 2.5, 2.0] },
        EqPreset { name: "Classical".into(), gains: [3.0, 2.0, 0.5, 0.0, 0.0, 0.0, -0.5, 1.0, 2.0, 3.0, 3.5, 3.0] },
        EqPreset { name: "Acoustic".into(), gains: [2.5, 2.0, 1.5, 1.0, 1.5, 2.0, 2.5, 2.5, 2.0, 2.0, 1.5, 1.0] },
        EqPreset { name: "Late Night".into(), gains: [-2.0, -1.0, 1.0, 2.0, 2.5, 2.0, 1.5, 0.5, -0.5, -1.5, -2.5, -3.5] },
        EqPreset { name: "Bright & Airy".into(), gains: [-1.0, -0.5, 0.0, 0.5, 1.0, 1.5, 2.5, 3.5, 4.5, 5.0, 5.5, 5.0] },
        EqPreset { name: "Warm Studio".into(), gains: [2.5, 3.0, 2.5, 1.5, 0.5, 0.0, -0.5, -1.0, -1.0, -1.5, -2.0, -2.0] },
        EqPreset { name: "Loudness".into(), gains: [5.0, 4.0, 1.5, -1.0, -2.0, -1.5, 0.5, 2.0, 3.5, 4.5, 4.0, 3.0] },
    ]
}

#[derive(Debug, Clone, Default)]
pub struct AudioSourceInfo {
    pub codec: String,
    pub sample_rate: u32,
    pub bitrate_kbps: u32,
    pub channels: u16,
    pub origin: String, // "Local File" | "Offline Cache" | "ISRC -> YT Topic"
    pub file_path: Option<String>,
    pub ytm_video_id: Option<String>,
    pub matched_title: Option<String>,
    pub matched_artist: Option<String>,
}
