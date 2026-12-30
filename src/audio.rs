//! 100% Pure-Rust Native Audio & DSP Engine (`symphonia` -> DSP -> `cpal` WASAPI).
//!
//! Features:
//! - Native WASAPI Output Device enumeration & live switching
//! - 12-band Parametric Biquad Equalizer + Auto Preamp + Soft Limiter
//! - 8 real-time DSP Audio FX (8D Sound w/ Auto Loudness Speed, Underwater, Underwater Wave,
//!   Lo-Fi, Telephone, Echo, Chorus, Reverb)
//! - Playback Speed (0.50x..=2.00x) with Preserve Pitch ON (WSOLA overlap-add) or OFF (cubic Hermite tape)
//! - Sample-accurate Loopy Loop A-B & Skip Zones
//! - Loudness Normalization (RMS) + Perceptual Ear Volume Curve + Sleep Timer Fade
//! - Real-time 32-band FFT Spectrum + Bass / Mid / Treble energy atomics for GPU scenes

use std::f32::consts::PI;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::models::{AudioEffect, LoopyConfig, NormalizationMode, EQ_FREQS_12};

// ─── Shared Live Telemetry & DSP Settings ─────────────────────────────────────

#[derive(Debug, Clone)]
pub struct DspParams {
    pub volume: f32,
    pub muted: bool,
    pub volume_by_ear: bool,
    pub sleep_fade: f32, // 0.0..=1.0
    pub speed: f32,      // 0.50..=2.00
    pub preserve_pitch: bool,
    pub eq_enabled: bool,
    pub eq_gains: [f32; 12], // dB, -12.0..=+12.0
    pub auto_preamp: bool,
    pub limiter_enabled: bool,
    pub effect: AudioEffect,
    pub eight_d_auto_speed: bool,
    pub eight_d_speed: f32, // Hz (0.06..=0.50)
    pub normalization: NormalizationMode,
    pub loopy: LoopyConfig,
}

impl Default for DspParams {
    fn default() -> Self {
        Self {
            volume: 0.82,
            muted: false,
            volume_by_ear: true,
            sleep_fade: 1.0,
            speed: 1.0,
            preserve_pitch: true,
            eq_enabled: false,
            eq_gains: [0.0; 12],
            auto_preamp: true,
            limiter_enabled: true,
            effect: AudioEffect::None,
            eight_d_auto_speed: true,
            eight_d_speed: 0.14,
            normalization: NormalizationMode::Normal,
            loopy: LoopyConfig::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AudioSnapshot {
    pub is_playing: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub ended_generation: u64,
    pub sample_rate: u32,
    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
    pub energy: f32,
    pub bands: [f32; 32],
}

impl Default for AudioSnapshot {
    fn default() -> Self {
        Self {
            is_playing: false,
            position_sec: 0.0,
            duration_sec: 0.0,
            ended_generation: 0,
            sample_rate: 48000,
            bass: 0.0,
            mid: 0.0,
            treble: 0.0,
            energy: 0.0,
            bands: [0.0; 32],
        }
    }
}

/// Decoded interleaved stereo f32 PCM buffer of the active track.
struct TrackBuffer {
    samples: Vec<f32>, // interleaved L, R
    sample_rate: u32,
    duration_sec: f64,
}

struct SharedEngine {
    buffer: Mutex<Option<Arc<TrackBuffer>>>,
    dsp: Mutex<DspParams>,
    playing: AtomicBool,
    // Position stored as f64 bits in frames (stereo pairs) in source sample rate
    playhead_bits: AtomicU64,
    duration_bits: AtomicU64,
    source_sr: AtomicU32,
    ended_gen: AtomicU64,
    track_ended_flag: AtomicBool,
    spectrum: Mutex<([f32; 32], f32, f32, f32, f32)>,
}

impl SharedEngine {
    fn get_playhead(&self) -> f64 {
        f64::from_bits(self.playhead_bits.load(Ordering::Relaxed))
    }

    fn set_playhead(&self, frame: f64) {
        self.playhead_bits.store(frame.to_bits(), Ordering::Relaxed);
    }

    fn get_duration(&self) -> f64 {
        f64::from_bits(self.duration_bits.load(Ordering::Relaxed))
    }
}

// ─── Public Native Audio Engine Handle ────────────────────────────────────────

pub struct AudioEngine {
    shared: Arc<SharedEngine>,
    _stream: Mutex<Option<cpal::Stream>>,
    active_device: Mutex<Option<String>>,
}

// cpal::Stream is not Send on some platforms; keep stream owned on a dedicated audio host thread!
enum StreamCmd {
    SwitchDevice(Option<String>),
}

pub struct NativeAudioHost {
    shared: Arc<SharedEngine>,
    cmd_tx: std::sync::mpsc::Sender<StreamCmd>,
    active_device: Mutex<Option<String>>,
}

impl NativeAudioHost {
    pub fn new() -> Self {
        let shared = Arc::new(SharedEngine {
            buffer: Mutex::new(None),
            dsp: Mutex::new(DspParams::default()),
            playing: AtomicBool::new(false),
            playhead_bits: AtomicU64::new(0.0f64.to_bits()),
            duration_bits: AtomicU64::new(0.0f64.to_bits()),
            source_sr: AtomicU32::new(48000),
            ended_gen: AtomicU64::new(0),
            track_ended_flag: AtomicBool::new(false),
            spectrum: Mutex::new(([0.0; 32], 0.0, 0.0, 0.0, 0.0)),
        });

        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<StreamCmd>();
        let shared_bg = shared.clone();

        let _ = std::thread::Builder::new()
            .name("aether-gpu-wasapi".to_string())
            .spawn(move || {
                let mut current_stream: Option<cpal::Stream> =
                    build_output_stream(shared_bg.clone(), None).ok();
                if current_stream.is_some() {
                    tracing::info!("[Audio] WASAPI native output stream started");
                }
                while let Ok(cmd) = cmd_rx.recv() {
                    match cmd {
                        StreamCmd::SwitchDevice(dev_name) => {
                            drop(current_stream.take());
                            match build_output_stream(shared_bg.clone(), dev_name.as_deref()) {
                                Ok(s) => {
                                    tracing::info!(
                                        "[Audio] Switched output device to {:?}",
                                        dev_name.as_deref().unwrap_or("System Default")
                                    );
                                    current_stream = Some(s);
                                }
                                Err(e) => {
                                    tracing::error!("[Audio] Device switch failed ({e}); reverting to default");
                                    current_stream = build_output_stream(shared_bg.clone(), None).ok();
                                }
                            }
                        }
                    }
                }
            });

        Self {
            shared,
            cmd_tx,
            active_device: Mutex::new(None),
        }
    }

    pub fn list_output_devices(&self) -> Vec<String> {
        let host = cpal::default_host();
        let mut names = vec!["System Default".to_string()];
        if let Ok(devs) = host.output_devices() {
            for d in devs {
                if let Ok(name) = d.name() {
                    if !name.trim().is_empty() && !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
        }
        names
    }

    pub fn active_device_name(&self) -> String {
        self.active_device
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_else(|| "System Default".to_string())
    }

    pub fn set_output_device(&self, name: Option<String>) {
        let clean = name.filter(|s| !s.is_empty() && s != "System Default");
        if let Ok(mut g) = self.active_device.lock() {
            *g = clean.clone();
        }
        let _ = self.cmd_tx.send(StreamCmd::SwitchDevice(clean));
    }

    /// Decodes a local or cached audio file in pure Rust via `symphonia` and begins playback immediately.
    pub fn load_file_and_play(&self, path: &PathBuf) -> Result<(u32, f64), String> {
        let decoded = decode_audio_file(path)?;
        let sr = decoded.sample_rate;
        let dur = decoded.duration_sec;

        self.shared.source_sr.store(sr, Ordering::Relaxed);
        self.shared
            .duration_bits
            .store(dur.to_bits(), Ordering::Relaxed);
        self.shared.set_playhead(0.0);
        self.shared.track_ended_flag.store(false, Ordering::Relaxed);

        if let Ok(mut guard) = self.shared.buffer.lock() {
            *guard = Some(Arc::new(decoded));
        }
        self.shared.playing.store(true, Ordering::Relaxed);
        tracing::info!(
            "[Audio] Loaded {} ({} Hz, {:.1}s) into native WASAPI engine",
            path.display(),
            sr,
            dur
        );
        Ok((sr, dur))
    }

    pub fn set_playing(&self, playing: bool) {
        self.shared.playing.store(playing, Ordering::Relaxed);
    }

    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::Relaxed)
    }

    pub fn seek_seconds(&self, sec: f64) {
        let sr = self.shared.source_sr.load(Ordering::Relaxed).max(8000) as f64;
        let dur = self.shared.get_duration();
        let clamped = sec.clamp(0.0, (dur - 0.05).max(0.0));
        self.shared.set_playhead(clamped * sr);
        self.shared.track_ended_flag.store(false, Ordering::Relaxed);
    }

    pub fn update_dsp(&self, params: DspParams) {
        if let Ok(mut g) = self.shared.dsp.lock() {
            *g = params;
        }
    }

    pub fn snapshot(&self) -> AudioSnapshot {
        let sr = self.shared.source_sr.load(Ordering::Relaxed).max(8000);
        let pos_frames = self.shared.get_playhead();
        let pos_sec = pos_frames / sr as f64;
        let dur_sec = self.shared.get_duration();
        let (bands, bass, mid, treble, energy) = self
            .shared
            .spectrum
            .lock()
            .map(|g| *g)
            .unwrap_or(([0.0; 32], 0.0, 0.0, 0.0, 0.0));
        AudioSnapshot {
            is_playing: self.shared.playing.load(Ordering::Relaxed),
            position_sec: pos_sec,
            duration_sec: dur_sec,
            ended_generation: self.shared.ended_gen.load(Ordering::Relaxed),
            sample_rate: sr,
            bass,
            mid,
            treble,
            energy,
            bands,
        }
    }
}

// Unused placeholder removed by using NativeAudioHost directly
#[allow(dead_code)]
impl AudioEngine {
    fn _unused(&self) {
        let _ = (&self.shared, &self._stream, &self.active_device);
    }
}

// ─── Symphonia File Decoder ───────────────────────────────────────────────────

fn decode_audio_file(path: &PathBuf) -> Result<TrackBuffer, String> {
    let file = std::fs::File::open(path)
        .map_err(|e| format!("Failed to open audio file {}: {e}", path.display()))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("Symphonia probe failed for {}: {e}", path.display()))?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != symphonia::core::codecs::CODEC_TYPE_NULL)
        .ok_or_else(|| "No playable audio track in file".to_string())?
        .clone();

    let track_id = track.id;
    let sample_rate = track.codec_params.sample_rate.unwrap_or(44100);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("Symphonia decoder init failed: {e}"))?;

    let mut samples: Vec<f32> = Vec::with_capacity(sample_rate as usize * 2 * 180);
    let mut sample_buf: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(_)) => break,
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        };

        if packet.track_id() != track_id {
            continue;
        }

        match decoder.decode(&packet) {
            Ok(audio_buf) => {
                let spec = *audio_buf.spec();
                let ch = spec.channels.count().max(1);
                let duration = audio_buf.capacity() as u64;
                let buf = sample_buf.get_or_insert_with(|| SampleBuffer::<f32>::new(duration, spec));
                if buf.capacity() < audio_buf.frames() * ch {
                    *buf = SampleBuffer::<f32>::new(duration, spec);
                }
                buf.copy_interleaved_ref(audio_buf);
                let raw = buf.samples();
                if ch == 1 {
                    for &s in raw {
                        samples.push(s);
                        samples.push(s);
                    }
                } else if ch == 2 {
                    samples.extend_from_slice(raw);
                } else {
                    for frame in raw.chunks_exact(ch) {
                        samples.push(frame[0]);
                        samples.push(frame[1]);
                    }
                }
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }

    if samples.is_empty() {
        return Err("Decoded 0 audio samples from file".to_string());
    }

    let frames = samples.len() / 2;
    let duration_sec = frames as f64 / sample_rate.max(1) as f64;
    Ok(TrackBuffer {
        samples,
        sample_rate,
        duration_sec,
    })
}

// ─── Real-Time DSP Processor (Biquad EQ + 8 FX + Speed/Pitch + FFT) ───────────

#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1_l: f32,
    z2_l: f32,
    z1_r: f32,
    z2_r: f32,
}

impl Biquad {
    fn set_peaking(&mut self, sr: f32, freq: f32, q: f32, gain_db: f32) {
        let freq = freq.clamp(20.0, sr * 0.45);
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq / sr;
        let alpha = w0.sin() / (2.0 * q.max(0.2));
        let cos_w0 = w0.cos();
        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    fn set_lowpass(&mut self, sr: f32, freq: f32, q: f32) {
        let freq = freq.clamp(40.0, sr * 0.45);
        let w0 = 2.0 * PI * freq / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.2));
        let b0 = (1.0 - cos_w0) * 0.5;
        let b1 = 1.0 - cos_w0;
        let b2 = (1.0 - cos_w0) * 0.5;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    fn set_highpass(&mut self, sr: f32, freq: f32, q: f32) {
        let freq = freq.clamp(20.0, sr * 0.45);
        let w0 = 2.0 * PI * freq / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.2));
        let b0 = (1.0 + cos_w0) * 0.5;
        let b1 = -(1.0 + cos_w0);
        let b2 = (1.0 + cos_w0) * 0.5;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let yl = self.b0 * l + self.z1_l;
        self.z1_l = self.b1 * l - self.a1 * yl + self.z2_l;
        self.z2_l = self.b2 * l - self.a2 * yl;

        let yr = self.b0 * r + self.z1_r;
        self.z1_r = self.b1 * r - self.a1 * yr + self.z2_r;
        self.z2_r = self.b2 * r - self.a2 * yr;

        (yl, yr)
    }
}

struct CombFilter {
    buf: Vec<f32>,
    idx: usize,
    feedback: f32,
    damp_store: f32,
    damp: f32,
}

impl CombFilter {
    fn new(len: usize, feedback: f32, damp: f32) -> Self {
        Self {
            buf: vec![0.0; len.max(16)],
            idx: 0,
            feedback,
            damp_store: 0.0,
            damp,
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let out = self.buf[self.idx];
        self.damp_store = out * (1.0 - self.damp) + self.damp_store * self.damp;
        self.buf[self.idx] = input + self.damp_store * self.feedback;
        self.idx = (self.idx + 1) % self.buf.len();
        out
    }
}

struct AllPassFilter {
    buf: Vec<f32>,
    idx: usize,
}

impl AllPassFilter {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(8)],
            idx: 0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let buf_out = self.buf[self.idx];
        let out = -input + buf_out;
        self.buf[self.idx] = input + buf_out * 0.5;
        self.idx = (self.idx + 1) % self.buf.len();
        out
    }
}

struct DspProcessor {
    out_sr: f32,
    eq_bands: [Biquad; 12],
    last_eq_gains: [f32; 12],
    fx_lp: Biquad,
    fx_hp: Biquad,
    // Delay lines for Echo & Chorus
    echo_l: Vec<f32>,
    echo_r: Vec<f32>,
    echo_idx: usize,
    chorus_l: Vec<f32>,
    chorus_r: Vec<f32>,
    chorus_idx: usize,
    // Freeverb stereo hall
    combs_l: [CombFilter; 4],
    combs_r: [CombFilter; 4],
    ap_l: [AllPassFilter; 2],
    ap_r: [AllPassFilter; 2],
    // LFO phases & envelopes
    phase_8d: f32,
    phase_wave: f32,
    phase_chorus: f32,
    rms_env: f32,
    norm_gain: f32,
    lofi_counter: u32,
    lofi_hold_l: f32,
    lofi_hold_r: f32,
    rng_state: u32,
    // Overlap-add grain phase for Preserve Pitch speed change
    ola_phase: f64,
    // Real-time 512-sample FFT ring buffer
    fft_buf: [f32; 512],
    fft_pos: usize,
    smooth_bands: [f32; 32],
}

impl DspProcessor {
    fn new(out_sr: f32) -> Self {
        let scale = (out_sr / 44100.0).max(0.5);
        let mut s = Self {
            out_sr,
            eq_bands: [Biquad::default(); 12],
            last_eq_gains: [999.0; 12],
            fx_lp: Biquad::default(),
            fx_hp: Biquad::default(),
            echo_l: vec![0.0; (out_sr * 0.45) as usize],
            echo_r: vec![0.0; (out_sr * 0.60) as usize],
            echo_idx: 0,
            chorus_l: vec![0.0; (out_sr * 0.05) as usize],
            chorus_r: vec![0.0; (out_sr * 0.05) as usize],
            chorus_idx: 0,
            combs_l: [
                CombFilter::new((1116.0 * scale) as usize, 0.80, 0.25),
                CombFilter::new((1188.0 * scale) as usize, 0.80, 0.25),
                CombFilter::new((1277.0 * scale) as usize, 0.80, 0.25),
                CombFilter::new((1356.0 * scale) as usize, 0.80, 0.25),
            ],
            combs_r: [
                CombFilter::new((1139.0 * scale) as usize, 0.80, 0.25),
                CombFilter::new((1211.0 * scale) as usize, 0.80, 0.25),
                CombFilter::new((1300.0 * scale) as usize, 0.80, 0.25),
                CombFilter::new((1379.0 * scale) as usize, 0.80, 0.25),
            ],
            ap_l: [
                AllPassFilter::new((556.0 * scale) as usize),
                AllPassFilter::new((441.0 * scale) as usize),
            ],
            ap_r: [
                AllPassFilter::new((579.0 * scale) as usize),
                AllPassFilter::new((464.0 * scale) as usize),
            ],
            phase_8d: 0.0,
            phase_wave: 0.0,
            phase_chorus: 0.0,
            rms_env: 0.15,
            norm_gain: 1.0,
            lofi_counter: 0,
            lofi_hold_l: 0.0,
            lofi_hold_r: 0.0,
            rng_state: 0x1234_5678,
            ola_phase: 0.0,
            fft_buf: [0.0; 512],
            fft_pos: 0,
            smooth_bands: [0.0; 32],
        };
        s.fx_lp.set_lowpass(out_sr, 450.0, 1.1);
        s.fx_hp.set_highpass(out_sr, 300.0, 0.8);
        s
    }

    fn update_eq_if_needed(&mut self, gains: &[f32; 12]) {
        for i in 0..12 {
            if (gains[i] - self.last_eq_gains[i]).abs() > 0.02 {
                self.eq_bands[i].set_peaking(self.out_sr, EQ_FREQS_12[i], 1.4, gains[i]);
                self.last_eq_gains[i] = gains[i];
            }
        }
    }

    #[inline]
    fn sample_hermite(buf: &[f32], total_frames: usize, pos: f64) -> (f32, f32) {
        let i1 = (pos.floor() as isize).clamp(0, (total_frames - 1) as isize) as usize;
        let i0 = i1.saturating_sub(1);
        let i2 = (i1 + 1).min(total_frames - 1);
        let i3 = (i1 + 2).min(total_frames - 1);
        let t = (pos - pos.floor()) as f32;

        let hermite = |y0: f32, y1: f32, y2: f32, y3: f32| -> f32 {
            let c0 = y1;
            let c1 = 0.5 * (y2 - y0);
            let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
            let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
            ((c3 * t + c2) * t + c1) * t + c0
        };

        let l = hermite(buf[i0 * 2], buf[i1 * 2], buf[i2 * 2], buf[i3 * 2]);
        let r = hermite(
            buf[i0 * 2 + 1],
            buf[i1 * 2 + 1],
            buf[i2 * 2 + 1],
            buf[i3 * 2 + 1],
        );
        (l, r)
    }

    /// Reads next stereo pair with Speed control (Preserve Pitch ON = Hann overlap-add grain stretcher;
    /// Preserve Pitch OFF = authentic cubic Hermite tape resampler for Slowed+Reverb / Nightcore).
    #[inline]
    fn read_resampled(
        &mut self,
        buf: &TrackBuffer,
        playhead: &mut f64,
        speed: f32,
        preserve_pitch: bool,
    ) -> (f32, f32) {
        let total_frames = buf.samples.len() / 2;
        if total_frames < 4 {
            return (0.0, 0.0);
        }
        let sr_ratio = buf.sample_rate as f64 / self.out_sr as f64;
        let speed = speed.clamp(0.5, 2.0) as f64;

        let out = if !preserve_pitch || (speed - 1.0).abs() < 0.005 {
            let sample = Self::sample_hermite(&buf.samples, total_frames, *playhead);
            *playhead += sr_ratio * speed;
            sample
        } else {
            // Dual Hann-windowed overlap-add (WSOLA-style) preserves vocal pitch cleanly at any speed!
            let grain = (buf.sample_rate as f64 * 0.048).max(512.0); // 48ms grain
            let p1 = self.ola_phase.fract();
            let p2 = (self.ola_phase + 0.5).fract();
            let w1 = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * p1).cos();
            let w2 = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * p2).cos();

            // Each grain advances at 1.0x pitch rate (`sr_ratio`) anchored near `*playhead`
            let pos1 = (*playhead + (p1 - 0.5) * grain).clamp(0.0, (total_frames - 2) as f64);
            let pos2 = (*playhead + (p2 - 0.5) * grain).clamp(0.0, (total_frames - 2) as f64);

            let (l1, r1) = Self::sample_hermite(&buf.samples, total_frames, pos1);
            let (l2, r2) = Self::sample_hermite(&buf.samples, total_frames, pos2);

            *playhead += sr_ratio * speed;
            self.ola_phase += (sr_ratio * (1.0 - speed)) / grain;
            self.ola_phase = self.ola_phase.rem_euclid(1.0);

            (
                (l1 as f64 * w1 + l2 as f64 * w2) as f32,
                (r1 as f64 * w1 + r2 as f64 * w2) as f32,
            )
        };
        out
    }

    fn process_block(
        &mut self,
        out: &mut [f32],
        channels: usize,
        shared: &SharedEngine,
    ) {
        if !shared.playing.load(Ordering::Relaxed) {
            out.fill(0.0);
            // Smoothly decay spectrum bars when paused
            let mut any = false;
            for b in &mut self.smooth_bands {
                *b *= 0.85;
                if *b > 0.002 {
                    any = true;
                }
            }
            if any {
                if let Ok(mut spec) = shared.spectrum.try_lock() {
                    spec.0 = self.smooth_bands;
                    spec.1 *= 0.85;
                    spec.2 *= 0.85;
                    spec.3 *= 0.85;
                    spec.4 *= 0.85;
                }
            }
            return;
        }

        let buf_opt = shared.buffer.try_lock().ok().and_then(|g| g.clone());
        let Some(buf) = buf_opt else {
            out.fill(0.0);
            return;
        };
        let dsp = shared
            .dsp
            .try_lock()
            .map(|g| g.clone())
            .unwrap_or_default();

        if dsp.eq_enabled {
            self.update_eq_if_needed(&dsp.eq_gains);
        }

        // Update effect filter cutoffs once per block
        match dsp.effect {
            AudioEffect::Underwater => {
                self.fx_lp.set_lowpass(self.out_sr, 450.0, 1.3);
            }
            AudioEffect::UnderwaterWave => {
                let sweep = 580.0 + 340.0 * self.phase_wave.sin();
                self.fx_lp.set_lowpass(self.out_sr, sweep, 1.6);
            }
            AudioEffect::LoFi => {
                self.fx_lp.set_lowpass(self.out_sr, 3200.0, 0.8);
                self.fx_hp.set_highpass(self.out_sr, 170.0, 0.7);
            }
            AudioEffect::Telephone => {
                self.fx_lp.set_lowpass(self.out_sr, 3200.0, 1.0);
                self.fx_hp.set_highpass(self.out_sr, 340.0, 1.0);
            }
            _ => {}
        }

        let preamp_gain = if dsp.eq_enabled && dsp.auto_preamp {
            let max_boost = dsp
                .eq_gains
                .iter()
                .copied()
                .fold(0.0_f32, f32::max);
            10.0_f32.powf((-max_boost * 0.65) / 20.0)
        } else {
            1.0
        };

        let user_vol = if dsp.muted {
            0.0
        } else if dsp.volume_by_ear {
            dsp.volume.clamp(0.0, 1.0).powf(2.1)
        } else {
            dsp.volume.clamp(0.0, 1.0)
        } * dsp.sleep_fade.clamp(0.0, 1.0);

        let total_frames = (buf.samples.len() / 2) as f64;
        let sr_f64 = buf.sample_rate.max(1) as f64;
        let mut playhead = shared.get_playhead();

        let frames_in_block = out.len() / channels.max(1);
        for f in 0..frames_in_block {
            // Sample-accurate Loopy Skip Zones & A-B Loop checks!
            let cur_sec = playhead / sr_f64;
            for sz in &dsp.loopy.skip_zones {
                if sz.end_sec > sz.start_sec + 0.1
                    && cur_sec >= sz.start_sec
                    && cur_sec < sz.end_sec - 0.02
                {
                    playhead = (sz.end_sec * sr_f64).min(total_frames - 2.0);
                    break;
                }
            }
            if dsp.loopy.loop_enabled {
                if let (Some(a), Some(b)) = (dsp.loopy.start_sec, dsp.loopy.end_sec) {
                    if b > a + 0.25 && playhead / sr_f64 >= b {
                        playhead = (a * sr_f64).max(0.0);
                    }
                }
            }

            if playhead >= total_frames - 2.0 {
                if !shared.track_ended_flag.swap(true, Ordering::Relaxed) {
                    shared.ended_gen.fetch_add(1, Ordering::Relaxed);
                }
                shared.playing.store(false, Ordering::Relaxed);
                for c in 0..channels {
                    out[f * channels + c] = 0.0;
                }
                continue;
            }

            let (mut l, mut r) =
                self.read_resampled(&buf, &mut playhead, dsp.speed, dsp.preserve_pitch);

            // Track RMS envelope (for Normalization & 8D Auto Speed)
            let inst_sq = 0.5 * (l * l + r * r);
            self.rms_env = self.rms_env * 0.9992 + inst_sq.sqrt() * 0.0008;

            // Volume Normalization
            if let Some(target) = dsp.normalization.target_rms() {
                let desired = (target / self.rms_env.max(0.03)).clamp(0.45, 2.2);
                self.norm_gain = self.norm_gain * 0.9995 + desired * 0.0005;
                l *= self.norm_gain;
                r *= self.norm_gain;
            }

            // 12-Band Parametric EQ
            if dsp.eq_enabled {
                l *= preamp_gain;
                r *= preamp_gain;
                for band in &mut self.eq_bands {
                    (l, r) = band.process(l, r);
                }
            }

            // 8 Real-Time Audio FX
            match dsp.effect {
                AudioEffect::None => {}
                AudioEffect::Sound8D => {
                    let auto_boost = if dsp.eight_d_auto_speed {
                        (self.rms_env * 3.2).clamp(0.55, 2.1)
                    } else {
                        1.0
                    };
                    let hz = dsp.eight_d_speed.clamp(0.05, 0.6) * auto_boost;
                    self.phase_8d = (self.phase_8d + 2.0 * PI * hz / self.out_sr) % (2.0 * PI);
                    let pan = 0.5 * (self.phase_8d.sin() + 1.0); // 0..1
                    let gl = (pan * PI * 0.5).cos();
                    let gr = (pan * PI * 0.5).sin();
                    let wet_l = self.process_reverb_l(l * 0.5 + r * 0.5) * 0.25;
                    let wet_r = self.process_reverb_r(l * 0.5 + r * 0.5) * 0.25;
                    l = l * (0.22 + 0.88 * gl) + wet_l;
                    r = r * (0.22 + 0.88 * gr) + wet_r;
                }
                AudioEffect::Underwater => {
                    (l, r) = self.fx_lp.process(l, r);
                    l *= 1.25;
                    r *= 1.25;
                }
                AudioEffect::UnderwaterWave => {
                    self.phase_wave = (self.phase_wave + 2.0 * PI * 0.22 / self.out_sr) % (2.0 * PI);
                    (l, r) = self.fx_lp.process(l, r);
                    l *= 1.2;
                    r *= 1.2;
                }
                AudioEffect::LoFi => {
                    self.lofi_counter = self.lofi_counter.wrapping_add(1);
                    if self.lofi_counter % 3 == 0 {
                        // Subtle 10-bit quantization
                        self.lofi_hold_l = (l * 48.0).round() / 48.0;
                        self.lofi_hold_r = (r * 48.0).round() / 48.0;
                    }
                    (l, r) = self.fx_lp.process(self.lofi_hold_l, self.lofi_hold_r);
                    (l, r) = self.fx_hp.process(l, r);
                    // Gentle vinyl dust crackle
                    self.rng_state = self.rng_state.wrapping_mul(1664525).wrapping_add(1013904223);
                    if (self.rng_state >> 20) == 0 {
                        let pop = ((self.rng_state & 0xFF) as f32 / 255.0 - 0.5) * 0.08;
                        l += pop;
                        r += pop * 0.8;
                    }
                }
                AudioEffect::Telephone => {
                    (l, r) = self.fx_hp.process(l, r);
                    (l, r) = self.fx_lp.process(l, r);
                    l = (l * 1.9).tanh() * 0.78;
                    r = (r * 1.9).tanh() * 0.78;
                }
                AudioEffect::Echo => {
                    let dl = self.echo_l[self.echo_idx % self.echo_l.len()];
                    let dr = self.echo_r[self.echo_idx % self.echo_r.len()];
                    let len_l = self.echo_l.len();
                    let len_r = self.echo_r.len();
                    self.echo_l[self.echo_idx % len_l] = l + dr * 0.44;
                    self.echo_r[self.echo_idx % len_r] = r + dl * 0.44;
                    self.echo_idx = self.echo_idx.wrapping_add(1);
                    l = l * 0.78 + dl * 0.42;
                    r = r * 0.78 + dr * 0.42;
                }
                AudioEffect::Chorus => {
                    self.phase_chorus = (self.phase_chorus + 2.0 * PI * 0.75 / self.out_sr) % (2.0 * PI);
                    let len = self.chorus_l.len();
                    let d1 = ((0.016 + 0.004 * self.phase_chorus.sin()) * self.out_sr) as usize;
                    let d2 = ((0.020 + 0.004 * self.phase_chorus.cos()) * self.out_sr) as usize;
                    let cl = self.chorus_l[(self.chorus_idx + len - d1.min(len - 1)) % len];
                    let cr = self.chorus_r[(self.chorus_idx + len - d2.min(len - 1)) % len];
                    self.chorus_l[self.chorus_idx] = l;
                    self.chorus_r[self.chorus_idx] = r;
                    self.chorus_idx = (self.chorus_idx + 1) % len;
                    l = l * 0.72 + cl * 0.42;
                    r = r * 0.72 + cr * 0.42;
                }
                AudioEffect::Reverb => {
                    let wet_l = self.process_reverb_l(l);
                    let wet_r = self.process_reverb_r(r);
                    l = l * 0.68 + wet_l * 0.48;
                    r = r * 0.68 + wet_r * 0.48;
                }
            }

            // Master Volume + Soft Limiter
            l *= user_vol;
            r *= user_vol;
            if dsp.limiter_enabled {
                l = soft_limit(l);
                r = soft_limit(r);
            } else {
                l = l.clamp(-1.0, 1.0);
                r = r.clamp(-1.0, 1.0);
            }

            // Feed real-time FFT analyzer
            self.fft_buf[self.fft_pos] = 0.5 * (l + r);
            self.fft_pos += 1;
            if self.fft_pos >= 512 {
                self.fft_pos = 0;
                self.publish_fft(shared);
            }

            if channels == 1 {
                out[f] = 0.5 * (l + r);
            } else {
                out[f * channels] = l;
                out[f * channels + 1] = r;
                for c in 2..channels {
                    out[f * channels + c] = 0.0;
                }
            }
        }

        shared.set_playhead(playhead);
    }

    #[inline]
    fn process_reverb_l(&mut self, input: f32) -> f32 {
        let mut sum = 0.0;
        for c in &mut self.combs_l {
            sum += c.process(input * 0.25);
        }
        let mut out = sum * 0.5;
        for ap in &mut self.ap_l {
            out = ap.process(out);
        }
        out
    }

    #[inline]
    fn process_reverb_r(&mut self, input: f32) -> f32 {
        let mut sum = 0.0;
        for c in &mut self.combs_r {
            sum += c.process(input * 0.25);
        }
        let mut out = sum * 0.5;
        for ap in &mut self.ap_r {
            out = ap.process(out);
        }
        out
    }

    /// Lightweight 512-point radix-2 FFT publishing 32 logarithmic visual bands + bass/mid/treble energy.
    fn publish_fft(&mut self, shared: &SharedEngine) {
        const N: usize = 512;
        let mut re = [0.0f32; N];
        let mut im = [0.0f32; N];
        for i in 0..N {
            let win = 0.5 - 0.5 * (2.0 * PI * i as f32 / (N - 1) as f32).cos();
            re[i] = self.fft_buf[i] * win;
        }
        // Bit-reversal permutation
        let mut j = 0usize;
        for i in 1..N {
            let mut bit = N >> 1;
            while j & bit != 0 {
                j ^= bit;
                bit >>= 1;
            }
            j ^= bit;
            if i < j {
                re.swap(i, j);
            }
        }
        let mut len = 2usize;
        while len <= N {
            let ang = -2.0 * PI / len as f32;
            let (wlen_im, wlen_re) = ang.sin_cos();
            let half = len / 2;
            for i in (0..N).step_by(len) {
                let (mut wr, mut wi) = (1.0f32, 0.0f32);
                for k in 0..half {
                    let u_re = re[i + k];
                    let u_im = im[i + k];
                    let v_re = re[i + k + half] * wr - im[i + k + half] * wi;
                    let v_im = re[i + k + half] * wi + im[i + k + half] * wr;
                    re[i + k] = u_re + v_re;
                    im[i + k] = u_im + v_im;
                    re[i + k + half] = u_re - v_re;
                    im[i + k + half] = u_im - v_im;
                    let nwr = wr * wlen_re - wi * wlen_im;
                    wi = wr * wlen_im + wi * wlen_re;
                    wr = nwr;
                }
            }
            len <<= 1;
        }

        // Map 256 FFT bins onto 32 perceptual log bands
        for b in 0..32 {
            let f0 = (1.0 * (250.0_f32).powf(b as f32 / 32.0)) as usize;
            let f1 = ((1.0 * (250.0_f32).powf((b + 1) as f32 / 32.0)) as usize)
                .max(f0 + 1)
                .min(255);
            let mut sum = 0.0f32;
            for k in f0..f1 {
                sum += (re[k] * re[k] + im[k] * im[k]).sqrt();
            }
            let mag = (sum / (f1 - f0) as f32) / 36.0;
            let norm = (mag.ln_1p() * 1.45).clamp(0.0, 1.0);
            let alpha = if norm > self.smooth_bands[b] { 0.45 } else { 0.16 };
            self.smooth_bands[b] = self.smooth_bands[b] * (1.0 - alpha) + norm * alpha;
        }

        let bass = self.smooth_bands[0..6].iter().sum::<f32>() / 6.0;
        let mid = self.smooth_bands[6..18].iter().sum::<f32>() / 12.0;
        let treble = self.smooth_bands[18..32].iter().sum::<f32>() / 14.0;
        let energy = (bass * 0.5 + mid * 0.35 + treble * 0.15).clamp(0.0, 1.0);

        if let Ok(mut spec) = shared.spectrum.try_lock() {
            *spec = (self.smooth_bands, bass, mid, treble, energy);
        }
    }
}

#[inline]
fn soft_limit(x: f32) -> f32 {
    if x.abs() <= 0.85 {
        x
    } else {
        x.signum() * (0.85 + 0.15 * ((x.abs() - 0.85) / 0.15).tanh())
    }
}

fn build_output_stream(
    shared: Arc<SharedEngine>,
    preferred_name: Option<&str>,
) -> Result<cpal::Stream, String> {
    let host = cpal::default_host();
    let device = if let Some(target) = preferred_name {
        host.output_devices()
            .ok()
            .and_then(|mut devs| devs.find(|d| d.name().ok().as_deref() == Some(target)))
            .or_else(|| host.default_output_device())
    } else {
        host.default_output_device()
    }
    .ok_or_else(|| "No audio output device available".to_string())?;

    let default_cfg = device
        .default_output_config()
        .map_err(|e| format!("Default output config error: {e}"))?;
    let channels = default_cfg.channels() as usize;
    let out_sr = default_cfg.sample_rate().0 as f32;
    let cfg: cpal::StreamConfig = default_cfg.into();

    let mut dsp = DspProcessor::new(out_sr);
    let stream = device
        .build_output_stream(
            &cfg,
            move |data: &mut [f32], _| {
                dsp.process_block(data, channels, &shared);
            },
            |err| {
                tracing::warn!("[Audio] WASAPI stream error: {err}");
            },
            None,
        )
        .map_err(|e| format!("Failed to build WASAPI output stream: {e}"))?;

    stream
        .play()
        .map_err(|e| format!("Failed to start WASAPI output stream: {e}"))?;
    Ok(stream)
}
