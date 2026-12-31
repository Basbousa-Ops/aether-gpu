//! 14 Real-time Audio-Reactive GPU Background Scenes painted onto `ctx.background()`.
//!
//! Because `rust-glass` optically bends & blurs whatever is drawn behind each `Panel`,
//! animating rich layered glows, arcs, ribbons, and spectrum energy behind the panels
//! makes every glass surface come alive with genuine Liquid Glass refraction!

use std::f32::consts::{PI, TAU};

use rust_glass::prelude::*;
use serde::{Deserialize, Serialize};

use crate::audio::AudioSnapshot;
use crate::themes::Palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SceneKind {
    #[default]
    Aurora,
    Calm,
    Halo,
    Vinyl,
    Cosmos,
    Waves,
    Silk,
    Fireflies,
    Neon,
    Lava,
    Kaleidoscope,
    BlackHole,
    Bars,
    Ripples,
}

impl SceneKind {
    pub const ALL: &'static [SceneKind] = &[
        SceneKind::Aurora,
        SceneKind::Calm,
        SceneKind::Halo,
        SceneKind::Vinyl,
        SceneKind::Cosmos,
        SceneKind::Waves,
        SceneKind::Silk,
        SceneKind::Fireflies,
        SceneKind::Neon,
        SceneKind::Lava,
        SceneKind::Kaleidoscope,
        SceneKind::BlackHole,
        SceneKind::Bars,
        SceneKind::Ripples,
    ];

    pub fn name(self) -> &'static str {
        match self {
            SceneKind::Aurora => "Aurora",
            SceneKind::Calm => "Calm",
            SceneKind::Halo => "Halo",
            SceneKind::Vinyl => "Vinyl",
            SceneKind::Cosmos => "Cosmos",
            SceneKind::Waves => "Waves",
            SceneKind::Silk => "Silk",
            SceneKind::Fireflies => "Fireflies",
            SceneKind::Neon => "Neon",
            SceneKind::Lava => "Lava",
            SceneKind::Kaleidoscope => "Kaleidoscope",
            SceneKind::BlackHole => "Black Hole",
            SceneKind::Bars => "Spectrum Bars",
            SceneKind::Ripples => "Ripples",
        }
    }
}

/// Paints the live audio-reactive scene onto `ctx.background()` extended by 64pt past screen borders
/// so Liquid Glass panels near window edges refract rich color smoothly.
pub fn paint_scene(
    ctx: &mut Context,
    scene: SceneKind,
    pal: Palette,
    audio: &AudioSnapshot,
    cover_img: Option<ImageId>,
    reduce_motion: bool,
    cinema_mode: bool,
) {
    let screen = ctx.screen;
    let bg = screen.expand(64.0);
    let t = if reduce_motion { 0.0 } else { ctx.time as f32 };
    let boost = if cinema_mode { 1.35 } else { 1.0 };
    let bass = (audio.bass * boost).clamp(0.0, 1.0);
    let mid = (audio.mid * boost).clamp(0.0, 1.0);
    let treble = (audio.treble * boost).clamp(0.0, 1.0);
    let energy = (audio.energy * boost).clamp(0.0, 1.0);

    let mut p = ctx.background();

    // Base rich gradient backdrop
    p.gradient(bg, 0.0, pal.bg_top, pal.bg_bottom, vec2(0.15, 1.0));

    // Subtle album-art atmospheric wash when playing (richer in Cinema mode)
    if let Some(img) = cover_img {
        let alpha = if cinema_mode {
            0.14 + energy * 0.14
        } else {
            0.08 + energy * 0.08
        };
        p.image(bg, 0.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::white(alpha));
        // Dark vignette veil to guarantee high contrast for text & glass
        p.gradient(
            bg,
            0.0,
            pal.bg_top.alpha(if cinema_mode { 0.52 } else { 0.62 }),
            pal.bg_bottom.alpha(if cinema_mode { 0.78 } else { 0.84 }),
            vec2(0.0, 1.0),
        );
    }

    let c = screen.center();
    let w = screen.width();
    let h = screen.height();

    match scene {
        SceneKind::Aurora => {
            // Sweeping northern-lights aurora ribbons & glowing orbs
            for i in 0..5 {
                let fi = i as f32;
                let phase = t * (0.28 + fi * 0.07) + fi * 1.4;
                let cx = w * (0.18 + 0.16 * fi) + (phase.sin() * 140.0);
                let cy = h * (0.24 + 0.12 * (fi % 3.0)) + (phase * 0.7).cos() * 80.0;
                let rad = (240.0 + fi * 55.0) * (1.0 + bass * 0.35);
                let col = if i % 2 == 0 { pal.glow } else { pal.glow2 };
                let r = Rect::from_center_size(vec2(cx, cy), vec2(rad * 1.5, rad * 0.85));
                p.shadow(r, Corner::Capsule, 110.0, col.fade(0.85 + energy * 0.55));
            }
            // Flowing luminous aurora wave strokes
            for band in 0..3 {
                let fb = band as f32;
                let col = pal.accent.lerp(pal.glow2.alpha(1.0), fb * 0.4).alpha(0.14 + mid * 0.16);
                let mut prev = vec2(bg.min.x, h * 0.3 + fb * 90.0);
                for step in 1..=28 {
                    let fx = step as f32 / 28.0;
                    let x = bg.min.x + bg.width() * fx;
                    let y = h * (0.25 + fb * 0.18)
                        + (fx * 5.0 + t * (0.6 + fb * 0.2)).sin() * (45.0 + bass * 75.0)
                        + (fx * 9.0 - t * 0.4).cos() * 20.0;
                    let next = vec2(x, y);
                    p.line(prev, next, 3.0 + bass * 4.0, col);
                    prev = next;
                }
            }
        }
        SceneKind::Calm => {
            let r1 = 360.0 + (t * 0.35).sin() * 40.0 + bass * 90.0;
            let r2 = 300.0 + (t * 0.27).cos() * 35.0 + mid * 70.0;
            p.shadow(
                Rect::from_center_size(vec2(w * 0.28, h * 0.26), Vec2::splat(r1)),
                Corner::Capsule,
                140.0,
                pal.glow.fade(0.95 + bass * 0.35),
            );
            p.shadow(
                Rect::from_center_size(vec2(w * 0.76, h * 0.72), Vec2::splat(r2)),
                Corner::Capsule,
                130.0,
                pal.glow2.fade(0.85 + mid * 0.35),
            );
        }
        SceneKind::Halo => {
            for i in 0..7 {
                let fi = i as f32;
                let base_r = 90.0 + fi * 68.0 + bass * (24.0 + fi * 8.0);
                let start = t * (0.45 - fi * 0.05) + fi * 0.8;
                let sweep = PI * (1.1 + 0.35 * (t * 0.5 + fi).sin()) + energy * 0.8;
                let col1 = pal.accent.alpha(0.18 + (1.0 - fi / 7.0) * 0.22);
                let col2 = pal.glow2.alpha(0.08 + treble * 0.16);
                p.arc(c, base_r, 3.5 + bass * 5.0, start, sweep, col1, col2);
            }
            p.shadow(
                Rect::from_center_size(c, Vec2::splat(220.0 + bass * 110.0)),
                Corner::Capsule,
                120.0,
                pal.glow.fade(0.8 + energy * 0.6),
            );
        }
        SceneKind::Vinyl => {
            let max_r = w.min(h) * 0.48;
            let spin = t * 0.7;
            p.shadow(
                Rect::from_center_size(c, Vec2::splat(max_r * 1.9)),
                Corner::Capsule,
                90.0,
                pal.glow.fade(0.6 + bass * 0.5),
            );
            for i in 1..14 {
                let rad = max_r * (0.20 + i as f32 * 0.058);
                let alpha = if i % 3 == 0 { 0.18 + mid * 0.12 } else { 0.08 };
                p.arc(
                    c,
                    rad,
                    1.6,
                    spin + i as f32 * 0.3,
                    TAU - 0.15,
                    pal.accent.alpha(alpha),
                    Color::white(alpha * 0.6),
                );
            }
            p.fill(
                Rect::from_center_size(c, Vec2::splat(max_r * 0.34 + bass * 16.0)),
                Corner::Capsule,
                pal.accent.alpha(0.24),
            );
        }
        SceneKind::Cosmos => {
            p.shadow(
                Rect::from_center_size(vec2(w * 0.65, h * 0.35), vec2(520.0, 320.0)),
                Corner::Capsule,
                150.0,
                pal.glow.fade(0.9 + bass * 0.4),
            );
            p.shadow(
                Rect::from_center_size(vec2(w * 0.3, h * 0.7), vec2(440.0, 280.0)),
                Corner::Capsule,
                140.0,
                pal.glow2.fade(0.85 + mid * 0.4),
            );
            for i in 0..56 {
                let fi = i as f32;
                let seed1 = (fi * 12.9898).sin() * 43758.5453;
                let seed2 = (fi * 78.233).sin() * 24634.6345;
                let sx = (seed1.fract().abs() + t * (0.008 + (fi % 5.0) * 0.003)).fract() * w;
                let sy = seed2.fract().abs() * h;
                let twinkle = 0.25 + 0.75 * ((t * (1.2 + (fi % 4.0) * 0.5) + fi).sin() * 0.5 + 0.5);
                let sz = 1.6 + (fi % 3.0) * 1.1 + treble * 2.2;
                p.fill(
                    Rect::from_center_size(vec2(sx, sy), Vec2::splat(sz)),
                    Corner::Capsule,
                    Color::white(0.18 + twinkle * 0.45),
                );
            }
        }
        SceneKind::Waves => {
            for layer in 0..6 {
                let fl = layer as f32;
                let base_y = h * (0.28 + fl * 0.11);
                let col = pal
                    .accent
                    .lerp(pal.glow2.alpha(1.0), fl / 5.0)
                    .alpha(0.14 + (1.0 - fl / 6.0) * 0.18 + energy * 0.10);
                let mut prev = vec2(bg.min.x, base_y);
                for s in 1..=36 {
                    let fx = s as f32 / 36.0;
                    let b_idx = ((fx * 31.0) as usize).min(31);
                    let spec_amp = audio.bands[b_idx] * 64.0;
                    let x = bg.min.x + bg.width() * fx;
                    let y = base_y
                        + (fx * 7.5 + t * (0.9 + fl * 0.15) + fl).sin() * (24.0 + bass * 42.0)
                        - spec_amp * (1.0 - fl * 0.12);
                    let next = vec2(x, y);
                    p.line(prev, next, 2.4 + (1.0 - fl / 6.0) * 2.2, col);
                    prev = next;
                }
            }
        }
        SceneKind::Silk => {
            for i in 0..8 {
                let fi = i as f32;
                let y0 = h * (0.1 + fi * 0.11) + (t * 0.4 + fi).sin() * 40.0;
                let y1 = h * (0.85 - fi * 0.08) + (t * 0.35 + fi * 1.2).cos() * 55.0;
                let col = pal.accent.lerp(pal.glow2.alpha(1.0), fi / 7.0).alpha(0.13 + energy * 0.12);
                p.line(vec2(-40.0, y0), vec2(w + 40.0, y1), 22.0 + bass * 24.0, col);
            }
        }
        SceneKind::Fireflies => {
            for i in 0..34 {
                let fi = i as f32;
                let px = w * (0.08 + 0.84 * ((fi * 0.618033).fract()))
                    + (t * (0.35 + (fi % 5.0) * 0.09) + fi).sin() * 65.0;
                let py = h * (0.1 + 0.8 * ((fi * 0.381966).fract()))
                    + (t * (0.28 + (fi % 4.0) * 0.1) + fi * 2.0).cos() * 55.0;
                let pulse = 0.45 + 0.55 * (t * (1.5 + (fi % 3.0) * 0.5) + fi).sin();
                let rad = 10.0 + (fi % 4.0) * 6.0 + bass * 18.0;
                let col = if i % 3 == 0 { pal.glow2.alpha(1.0) } else { pal.accent };
                p.shadow(
                    Rect::from_center_size(vec2(px, py), Vec2::splat(rad)),
                    Corner::Capsule,
                    28.0,
                    col.alpha(0.32 * pulse + energy * 0.25),
                );
                p.fill(
                    Rect::from_center_size(vec2(px, py), Vec2::splat(3.5 + pulse * 3.0)),
                    Corner::Capsule,
                    Color::white(0.55 * pulse),
                );
            }
        }
        SceneKind::Neon => {
            let horizon = h * 0.54;
            // Glowing synthwave sun
            let sun_r = 160.0 + bass * 44.0;
            let sun_c = vec2(w * 0.5, horizon - sun_r * 0.35);
            p.shadow(
                Rect::from_center_size(sun_c, Vec2::splat(sun_r * 2.0)),
                Corner::Capsule,
                90.0,
                pal.accent.alpha(0.42 + bass * 0.25),
            );
            p.gradient(
                Rect::from_center_size(sun_c, Vec2::splat(sun_r * 1.5)),
                Corner::Capsule,
                pal.accent.alpha(0.65),
                pal.glow2.alpha(0.20),
                vec2(0.0, 1.0),
            );
            // Perspective grid lines
            let grid_col = pal.accent.alpha(0.22 + mid * 0.16);
            for i in 0..10 {
                let f = ((i as f32 / 10.0) + (t * 0.18).fract()).fract();
                let y = horizon + f * f * (h - horizon + 80.0);
                p.line(vec2(0.0, y), vec2(w, y), 1.4, grid_col);
            }
            for i in -8..=8 {
                let top_x = w * 0.5 + i as f32 * 55.0;
                let bot_x = w * 0.5 + i as f32 * 240.0;
                p.line(vec2(top_x, horizon), vec2(bot_x, h + 60.0), 1.3, grid_col.fade(0.75));
            }
        }
        SceneKind::Lava => {
            for i in 0..7 {
                let fi = i as f32;
                let x = w * (0.12 + 0.13 * fi) + (t * 0.25 + fi * 1.7).sin() * 70.0;
                let y = h * (0.5 + 0.36 * (t * (0.18 + fi * 0.04) + fi * 2.3).sin());
                let sz = (170.0 + (fi % 3.0) * 65.0) * (1.0 + bass * 0.30);
                let col = if i % 2 == 0 { pal.glow } else { pal.glow2 };
                p.shadow(
                    Rect::from_center_size(vec2(x, y), vec2(sz, sz * 1.25)),
                    Corner::Capsule,
                    85.0,
                    col.fade(0.95 + energy * 0.45),
                );
            }
        }
        SceneKind::Kaleidoscope => {
            let petals = 8;
            let spin = t * 0.28;
            for k in 0..petals {
                let ang = spin + k as f32 * (TAU / petals as f32);
                let dist = 140.0 + bass * 110.0;
                let pos = c + vec2(ang.cos() * dist, ang.sin() * dist);
                let col = if k % 2 == 0 { pal.accent } else { pal.glow2.alpha(1.0) };
                p.shadow(
                    Rect::from_center_size(pos, Vec2::splat(130.0 + mid * 70.0)),
                    Corner::Capsule,
                    70.0,
                    col.alpha(0.24 + energy * 0.22),
                );
                p.arc(
                    pos,
                    60.0 + treble * 40.0,
                    2.2,
                    ang,
                    PI * 1.3,
                    col.alpha(0.26),
                    Color::white(0.08),
                );
            }
        }
        SceneKind::BlackHole => {
            let core_r = 95.0 + bass * 26.0;
            for ring in 0..10 {
                let fr = ring as f32;
                let rad = core_r + 22.0 + fr * 26.0;
                let start = t * (0.9 - fr * 0.06) + fr * 0.7;
                let col = pal.accent.lerp(pal.glow2.alpha(1.0), fr / 10.0);
                p.arc(
                    c,
                    rad,
                    4.0 - fr * 0.25,
                    start,
                    PI * 1.45,
                    col.alpha(0.32 - fr * 0.02 + energy * 0.14),
                    Color::TRANSPARENT,
                );
            }
            p.fill(
                Rect::from_center_size(c, Vec2::splat(core_r * 1.8)),
                Corner::Capsule,
                Color::black(0.86),
            );
            p.stroke(
                Rect::from_center_size(c, Vec2::splat(core_r * 1.84)),
                Corner::Capsule,
                3.0 + bass * 4.0,
                pal.accent.alpha(0.55),
            );
        }
        SceneKind::Bars => {
            let bar_count = 32usize;
            let bar_w = w / bar_count as f32;
            for i in 0..bar_count {
                let val = audio.bands[i].clamp(0.02, 1.0);
                let bh = val * h * 0.58;
                let x = i as f32 * bar_w + 4.0;
                let r = rect(x, h - bh, (bar_w - 8.0).max(4.0), bh + 32.0);
                let col = pal
                    .accent
                    .lerp(pal.glow2.alpha(1.0), i as f32 / bar_count as f32);
                p.gradient(r, 10.0, col.alpha(0.34), col.alpha(0.04), vec2(0.0, 1.0));
            }
        }
        SceneKind::Ripples => {
            for i in 0..6 {
                let phase = ((t * 0.24) + i as f32 / 6.0).fract();
                let rad = phase * w.max(h) * 0.65;
                let alpha = (1.0 - phase) * (0.28 + bass * 0.28);
                p.arc(
                    c,
                    rad.max(12.0),
                    2.5 + (1.0 - phase) * 5.0,
                    0.0,
                    TAU,
                    pal.accent.alpha(alpha),
                    pal.glow2.alpha(alpha * 0.7),
                );
            }
        }
    }
}
