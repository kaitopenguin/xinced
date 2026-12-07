use crate::assets::{CoverArtBundle, IconSet};
use crate::lyrics::ParsedLyrics;
use crate::text::{FontEngine, FontFace};
use crate::theme::{draw_rounded_border, fill_rounded_rect_aa, ThemeColors, ACCENT_AMBER};
use sdl2::pixels::Color;
use sdl2::rect::{Point, Rect};
use sdl2::render::Canvas;
use sdl2::video::Window;
use std::f64::consts::PI;
use xinced_proto::{DaemonState, TrackMeta};

pub const WIN_W: i32 = 1024;
pub const WIN_H: i32 = 768;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualizerStyle {
    Bars,
    Wave,
    Radial,
}

impl VisualizerStyle {
    #[must_use]
    pub const fn from_u8(v: u8) -> Self {
        match v % 3 {
            0 => Self::Bars,
            1 => Self::Wave,
            _ => Self::Radial,
        }
    }

    #[must_use]
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Bars => 0,
            Self::Wave => 1,
            Self::Radial => 2,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Bars => "Spectrum Bars",
            Self::Wave => "Oscilloscope Wave",
            Self::Radial => "Radial Halo",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct VuBallistics {
    pub needle_l: f32,
    pub needle_r: f32,
    pub peak_hold_l: f32,
    pub peak_hold_r: f32,
}

impl Default for VuBallistics {
    fn default() -> Self {
        Self {
            needle_l: 0.0,
            needle_r: 0.0,
            peak_hold_l: 0.0,
            peak_hold_r: 0.0,
        }
    }
}

impl VuBallistics {
    pub fn step(&mut self, dt: f32, db_l: f32, db_r: f32, peak_l: bool, peak_r: bool) {
        let tgt_l = ((db_l + 45.0) / 45.0).clamp(0.0, 1.0);
        let tgt_r = ((db_r + 45.0) / 45.0).clamp(0.0, 1.0);
        let rise = (dt * 18.0).min(1.0);
        let fall = (dt * 5.2).min(1.0);
        self.needle_l += (tgt_l - self.needle_l) * if tgt_l > self.needle_l { rise } else { fall };
        self.needle_r += (tgt_r - self.needle_r) * if tgt_r > self.needle_r { rise } else { fall };
        if peak_l {
            self.peak_hold_l = 1.0;
        } else {
            self.peak_hold_l = (self.peak_hold_l - dt * 1.4).max(0.0);
        }
        if peak_r {
            self.peak_hold_r = 1.0;
        } else {
            self.peak_hold_r = (self.peak_hold_r - dt * 1.4).max(0.0);
        }
    }
}

fn draw_line_thick(canvas: &mut Canvas<Window>, x0: i32, y0: i32, x1: i32, y1: i32, thickness: i32) {
    let half = thickness / 2;
    for dy in -half..=half {
        for dx in -half..=half {
            let _ = canvas.draw_line(Point::new(x0 + dx, y0 + dy), Point::new(x1 + dx, y1 + dy));
        }
    }
}

fn draw_circle_outline(canvas: &mut Canvas<Window>, cx: i32, cy: i32, radius: i32, col: Color) {
    canvas.set_draw_color(col);
    let steps = 72;
    let mut prev: Option<Point> = None;
    for i in 0..=steps {
        let a = (f64::from(i) / f64::from(steps)) * 2.0 * PI;
        let px = cx + (f64::from(radius) * a.cos()).round() as i32;
        let py = cy + (f64::from(radius) * a.sin()).round() as i32;
        let pt = Point::new(px, py);
        if let Some(p) = prev {
            let _ = canvas.draw_line(p, pt);
        }
        prev = Some(pt);
    }
}

fn draw_filled_circle(canvas: &mut Canvas<Window>, cx: i32, cy: i32, radius: i32, col: Color) {
    canvas.set_draw_color(col);
    for dy in -radius..=radius {
        let dx = ((radius * radius - dy * dy) as f32).sqrt().round() as i32;
        let _ = canvas.draw_line(Point::new(cx - dx, cy + dy), Point::new(cx + dx, cy + dy));
    }
}

/// 3. Theatre View: hides all chrome unless woken by recent input; large art + 3 floating lyric lines.
#[allow(clippy::too_many_arguments)]
pub fn render_theatre_view<'a>(
    canvas: &mut Canvas<Window>,
    fonts: &mut FontEngine<'a>,
    cover: &CoverArtBundle<'a>,
    tr: &TrackMeta,
    lyrics: &ParsedLyrics,
    pos_ms: u64,
    wake_controls: bool,
    th: &ThemeColors,
) {
    let art_x = 120;
    let art_y = 184;
    let _ = canvas.copy(
        &cover.glow,
        None,
        Some(Rect::new(art_x - 36, art_y - 36, 412, 412)),
    );
    if let Some(t340) = &cover.art_340 {
        let _ = canvas.copy(t340, None, Some(Rect::new(art_x, art_y, 340, 340)));
        draw_rounded_border(canvas, art_x, art_y, 340, 340, 16, th.border_subtle);
    } else {
        fill_rounded_rect_aa(canvas, art_x, art_y, 340, 340, 16, th.bg_elevated);
    }

    let lx = 504;
    if lyrics.lines.is_empty() {
        fonts.draw_text(
            canvas,
            FontFace::InterBold,
            30,
            &tr.title,
            lx,
            310,
            th.text_primary,
        );
        fonts.draw_text(
            canvas,
            FontFace::InterRegular,
            20,
            &tr.display_artist,
            lx,
            356,
            th.text_muted,
        );
    } else {
        let active = lyrics.active_line_index(pos_ms).unwrap_or(0);
        let prev_line = active.checked_sub(1).and_then(|i| lyrics.lines.get(i));
        let cur_line = lyrics.lines.get(active);
        let next_line = lyrics.lines.get(active + 1);

        if let Some(p) = prev_line {
            fonts.draw_text(
                canvas,
                FontFace::InterSemiBold,
                26,
                &p.text,
                lx,
                245,
                Color::RGBA(255, 255, 255, 76),
            );
        }
        if let Some(c) = cur_line {
            fonts.draw_text(
                canvas,
                FontFace::InterBold,
                38,
                &c.text,
                lx,
                330,
                Color::RGB(255, 255, 255),
            );
        }
        if let Some(n) = next_line {
            fonts.draw_text(
                canvas,
                FontFace::InterSemiBold,
                26,
                &n.text,
                lx,
                425,
                Color::RGBA(255, 255, 255, 118),
            );
        }
    }

    if wake_controls {
        fill_rounded_rect_aa(canvas, 340, WIN_H - 64, 344, 34, 17, th.pill_bg);
        draw_rounded_border(canvas, 340, WIN_H - 64, 344, 34, 17, th.border_subtle);
        let hud = format!("{} · {}", tr.title, tr.display_artist);
        fonts.draw_text_centered_y(
            canvas,
            FontFace::InterSemiBold,
            13,
            &hud,
            360,
            WIN_H - 64,
            34,
            th.text_primary,
        );
    }
}

/// 4. Visualizer Studio: 64-band FFT spectrum (Bars / Wave / Radial) at 60fps.
#[allow(clippy::too_many_arguments)]
pub fn render_visualizer_studio<'a>(
    canvas: &mut Canvas<Window>,
    fonts: &mut FontEngine<'a>,
    cover: &CoverArtBundle<'a>,
    tr: &TrackMeta,
    daemon: &DaemonState,
    style: VisualizerStyle,
    sens_db: i8,
    th: &ThemeColors,
) {
    let gain = 10.0_f32.powf(f32::from(sens_db) / 20.0);
    let mut bins = [0.0_f32; 64];
    for (i, dst) in bins.iter_mut().enumerate() {
        let raw = daemon.spectrum_64.get(i).copied().unwrap_or(0);
        *dst = ((f32::from(raw) / 255.0) * gain).clamp(0.0, 1.0);
    }

    // Header pill
    fonts.draw_text(
        canvas,
        FontFace::InterBold,
        24,
        &tr.title,
        48,
        36,
        th.text_primary,
    );
    fonts.draw_text(
        canvas,
        FontFace::InterRegular,
        15,
        &tr.display_artist,
        48,
        68,
        th.text_muted,
    );
    let mode_pill = format!("VISUALIZER · {}", style.label().to_uppercase());
    fill_rounded_rect_aa(canvas, WIN_W - 290, 38, 242, 28, 14, th.pill_bg);
    draw_rounded_border(canvas, WIN_W - 290, 38, 242, 28, 14, th.border_subtle);
    fonts.draw_text_centered_y(
        canvas,
        FontFace::JetBrainsMono,
        11,
        &mode_pill,
        WIN_W - 274,
        38,
        28,
        th.accent,
    );

    match style {
        VisualizerStyle::Bars => {
            if let Some(t340) = &cover.art_340 {
                let _ = canvas.copy(t340, None, Some(Rect::new(412, 118, 200, 200)));
                draw_rounded_border(canvas, 412, 118, 200, 200, 14, th.border_subtle);
            }
            let base_y = 650;
            let start_x = 64;
            let bar_w = 10;
            let gap = 4;
            for (i, &val) in bins.iter().enumerate() {
                let h = (val * 260.0).round().max(6.0) as u32;
                let bx = start_x + (i as i32) * (bar_w + gap);
                let col = if i < 20 {
                    th.accent
                } else if i < 44 {
                    th.accent_secondary
                } else {
                    th.text_primary
                };
                fill_rounded_rect_aa(
                    canvas,
                    bx,
                    base_y - h as i32,
                    bar_w,
                    h as i32,
                    4,
                    col,
                );
            }
        }
        VisualizerStyle::Wave => {
            let cy = 440;
            let left = 64;
            let step = (WIN_W - 128) / 63;
            canvas.set_draw_color(th.border_subtle);
            let _ = canvas.draw_line(Point::new(left, cy), Point::new(WIN_W - 64, cy));
            canvas.set_draw_color(th.accent);
            let mut prev: Option<Point> = None;
            for (i, &val) in bins.iter().enumerate() {
                let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
                let py = cy + (sign * val * 180.0).round() as i32;
                let px = left + (i as i32) * step;
                let pt = Point::new(px, py);
                if let Some(p) = prev {
                    draw_line_thick(canvas, p.x, p.y, pt.x, pt.y, 2);
                }
                prev = Some(pt);
            }
        }
        VisualizerStyle::Radial => {
            let cx = WIN_W / 2;
            let cy = WIN_H / 2 + 10;
            let _ = canvas.copy(
                &cover.glow,
                None,
                Some(Rect::new(cx - 190, cy - 190, 380, 380)),
            );
            for (i, &val) in bins.iter().enumerate() {
                let ang = (i as f64 / 64.0) * 2.0 * PI - PI * 0.5;
                let r0 = 132.0;
                let r1 = r0 + f64::from(val) * 125.0;
                let x0 = cx + (r0 * ang.cos()).round() as i32;
                let y0 = cy + (r0 * ang.sin()).round() as i32;
                let x1 = cx + (r1 * ang.cos()).round() as i32;
                let y1 = cy + (r1 * ang.sin()).round() as i32;
                canvas.set_draw_color(if i % 2 == 0 {
                    th.accent
                } else {
                    th.accent_secondary
                });
                draw_line_thick(canvas, x0, y0, x1, y1, 3);
            }
            if let Some(t340) = &cover.art_340 {
                let _ = canvas.copy(t340, None, Some(Rect::new(cx - 110, cy - 110, 220, 220)));
                draw_rounded_border(canvas, cx - 110, cy - 110, 220, 220, 14, th.border_subtle);
            }
        }
    }
}

/// 5. Dual Analog VU Meter: mechanical L/R needles, dBFS arc, and PEAK LEDs.
pub fn render_dual_vu_meter<'a>(
    canvas: &mut Canvas<Window>,
    fonts: &mut FontEngine<'a>,
    tr: &TrackMeta,
    daemon: &DaemonState,
    vu: VuBallistics,
    th: &ThemeColors,
) {
    fonts.draw_text(
        canvas,
        FontFace::InterBold,
        24,
        &tr.title,
        56,
        42,
        th.text_primary,
    );
    fonts.draw_text(
        canvas,
        FontFace::InterRegular,
        15,
        &tr.display_artist,
        56,
        74,
        th.text_muted,
    );

    let meters = [
        ("LEFT CH", 56_i32, vu.needle_l, vu.peak_hold_l, daemon.vu_left_db),
        ("RIGHT CH", 528_i32, vu.needle_r, vu.peak_hold_r, daemon.vu_right_db),
    ];

    for (label, mx, needle, peak_hold, db_val) in meters {
        let my = 156;
        let mw = 440;
        let mh = 380;
        fill_rounded_rect_aa(canvas, mx, my, mw, mh, 18, th.bg_elevated);
        draw_rounded_border(canvas, mx, my, mw, mh, 18, th.border_subtle);

        // Warm analog dial face
        fill_rounded_rect_aa(canvas, mx + 22, my + 24, mw - 44, 240, 14, th.bg_card);
        draw_rounded_border(canvas, mx + 22, my + 24, mw - 44, 240, 14, th.border_subtle);

        fonts.draw_text(
            canvas,
            FontFace::JetBrainsMono,
            13,
            label,
            mx + 38,
            my + 40,
            th.text_muted,
        );

        // PEAK LED
        let peak_col = if peak_hold > 0.1 {
            Color::RGB(239, 68, 68)
        } else {
            Color::RGBA(239, 68, 68, 45)
        };
        draw_filled_circle(canvas, mx + mw - 54, my + 48, 7, peak_col);
        fonts.draw_text(
            canvas,
            FontFace::JetBrainsMono,
            11,
            "PEAK",
            mx + mw - 102,
            my + 41,
            if peak_hold > 0.1 {
                Color::RGB(248, 113, 113)
            } else {
                th.text_dim
            },
        );

        // Scale arc & tick marks (-40 dB to +3 dB)
        let pivot_x = mx + mw / 2;
        let pivot_y = my + 248;
        let arc_r = 164.0;
        for step in 0..=10 {
            let frac = f64::from(step) / 10.0;
            let ang = -PI * 0.78 + frac * (PI * 0.56);
            let r_in = arc_r - 12.0;
            let r_out = arc_r;
            let x0 = pivot_x + (r_in * ang.cos()).round() as i32;
            let y0 = pivot_y + (r_in * ang.sin()).round() as i32;
            let x1 = pivot_x + (r_out * ang.cos()).round() as i32;
            let y1 = pivot_y + (r_out * ang.sin()).round() as i32;
            canvas.set_draw_color(if step >= 8 {
                Color::RGB(239, 68, 68)
            } else {
                th.text_muted
            });
            draw_line_thick(canvas, x0, y0, x1, y1, 2);
        }

        // Needle
        let n_ang = -PI * 0.78 + f64::from(needle.clamp(0.0, 1.0)) * (PI * 0.56);
        let nx = pivot_x + ((arc_r - 18.0) * n_ang.cos()).round() as i32;
        let ny = pivot_y + ((arc_r - 18.0) * n_ang.sin()).round() as i32;
        canvas.set_draw_color(ACCENT_AMBER);
        draw_line_thick(canvas, pivot_x, pivot_y, nx, ny, 3);
        draw_filled_circle(canvas, pivot_x, pivot_y, 10, th.text_primary);

        let db_str = format!("{db_val:+.1} dBFS");
        fonts.draw_text(
            canvas,
            FontFace::JetBrainsMono,
            18,
            &db_str,
            mx + 38,
            my + 304,
            th.accent,
        );
        fonts.draw_text(
            canvas,
            FontFace::JetBrainsMono,
            12,
            "-40    -20    -10   -3   0  +3dB",
            mx + 92,
            my + 224,
            th.text_dim,
        );
    }
}

/// 7. Vinyl Turntable: 33⅓ RPM spinning disc with center album art & progress tonearm.
pub fn render_vinyl_turntable<'a>(
    canvas: &mut Canvas<Window>,
    fonts: &mut FontEngine<'a>,
    cover: &CoverArtBundle<'a>,
    tr: &TrackMeta,
    pos_ms: u64,
    dur_ms: u64,
    angle_rad: f64,
    th: &ThemeColors,
) {
    let cx = 340;
    let cy = 384;

    // Plinth
    fill_rounded_rect_aa(canvas, 84, 128, 512, 512, 24, th.bg_elevated);
    draw_rounded_border(canvas, 84, 128, 512, 512, 24, th.border_subtle);

    // Vinyl disc + subtle grooves
    draw_filled_circle(canvas, cx, cy, 224, Color::RGB(16, 16, 19));
    for r in [218, 196, 174, 152, 130, 108] {
        draw_circle_outline(canvas, cx, cy, r, Color::RGBA(255, 255, 255, 22));
    }

    // Center label (album art or accent)
    draw_filled_circle(canvas, cx, cy, 78, th.accent);
    if let Some(t340) = &cover.art_340 {
        let _ = canvas.copy_ex(
            t340,
            None,
            Some(Rect::new(cx - 64, cy - 64, 128, 128)),
            angle_rad.to_degrees(),
            None,
            false,
            false,
        );
    }
    draw_filled_circle(canvas, cx, cy, 10, th.bg_base);

    // Tonearm tracking playback progress
    let frac = if dur_ms > 0 {
        (pos_ms as f64 / dur_ms as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let pivot_x = 548;
    let pivot_y = 186;
    let arm_ang = PI * 0.62 + frac * 0.34;
    let head_x = pivot_x + (235.0 * arm_ang.cos()).round() as i32;
    let head_y = pivot_y + (235.0 * arm_ang.sin()).round() as i32;
    draw_filled_circle(canvas, pivot_x, pivot_y, 20, th.bg_card);
    draw_circle_outline(canvas, pivot_x, pivot_y, 20, th.border_subtle);
    canvas.set_draw_color(th.text_muted);
    draw_line_thick(canvas, pivot_x, pivot_y, head_x, head_y, 4);
    fill_rounded_rect_aa(canvas, head_x - 7, head_y - 7, 14, 14, 4, ACCENT_AMBER);

    // Right info panel
    let rx = 640;
    fonts.draw_text(
        canvas,
        FontFace::JetBrainsMono,
        12,
        "33⅓ RPM · DIRECT DRIVE",
        rx,
        210,
        th.accent,
    );
    fonts.draw_text(
        canvas,
        FontFace::InterBold,
        28,
        &tr.title,
        rx,
        244,
        th.text_primary,
    );
    fonts.draw_text(
        canvas,
        FontFace::InterRegular,
        18,
        &tr.display_artist,
        rx,
        286,
        th.text_muted,
    );
    fonts.draw_text(
        canvas,
        FontFace::InterRegular,
        15,
        &tr.album,
        rx,
        320,
        th.text_dim,
    );
}

/// 8. Audiophile Telemetry: Signal Path, DR, Hardware Sample Rate, Daemon CPU/RAM, PEQ & Mini-player.
pub fn render_audiophile_telemetry<'a>(
    canvas: &mut Canvas<Window>,
    fonts: &mut FontEngine<'a>,
    icons: &mut IconSet<'a>,
    tr: &TrackMeta,
    daemon: &DaemonState,
    th: &ThemeColors,
) {
    let _ = icons;
    fonts.draw_text(
        canvas,
        FontFace::InterBold,
        26,
        "Audiophile Signal Telemetry",
        48,
        38,
        th.text_primary,
    );

    let sp = &daemon.signal_path;
    let cards = [
        (
            "BIT-PERFECT SIGNAL PATH",
            if sp.source_desc.is_empty() {
                format!("{}-bit / {:.1} kHz {}", tr.bit_depth, f64::from(tr.sample_rate) / 1000.0, tr.codec)
            } else {
                format!("{} -> {} -> {}", sp.source_desc, sp.dsp_desc, sp.output_desc)
            },
            if sp.is_bit_perfect { Color::RGB(52, 211, 153) } else { ACCENT_AMBER },
        ),
        (
            "ACTIVE DAC HARDWARE",
            format!(
                "{} @ {:.1} kHz ({})",
                if daemon.active_dac_name.is_empty() { "System Audio" } else { &daemon.active_dac_name },
                f64::from(daemon.active_sample_rate.max(44100)) / 1000.0,
                daemon.mix_mode.label()
            ),
            th.accent,
        ),
        (
            "DYNAMIC RANGE & METERS",
            format!(
                "DR {:.1} dB  ·  L: {:+.1} dBFS  R: {:+.1} dBFS",
                daemon.dynamic_range_db, daemon.vu_left_db, daemon.vu_right_db
            ),
            th.accent_secondary,
        ),
        (
            "DAEMON TELEMETRY (xincedd)",
            format!(
                "CPU: {:.1}%  ·  RAM: {:.1} MB  ·  Library: {} tracks",
                daemon.daemon_cpu_pct, daemon.daemon_ram_mb, daemon.library_count
            ),
            th.text_primary,
        ),
    ];

    for (i, (title, val, col)) in cards.iter().enumerate() {
        let cy = 98 + (i as i32) * 110;
        fill_rounded_rect_aa(canvas, 48, cy, WIN_W - 96, 92, 14, th.bg_elevated);
        draw_rounded_border(canvas, 48, cy, WIN_W - 96, 92, 14, th.border_subtle);
        fonts.draw_text(canvas, FontFace::JetBrainsMono, 12, title, 72, cy + 18, th.text_muted);
        fonts.draw_text(canvas, FontFace::InterSemiBold, 19, val, 72, cy + 44, *col);
    }

    // Mini-player footer card
    fill_rounded_rect_aa(canvas, 48, 554, WIN_W - 96, 96, 14, th.bg_card);
    draw_rounded_border(canvas, 48, 554, WIN_W - 96, 96, 14, th.border_subtle);
    fonts.draw_text(canvas, FontFace::InterBold, 18, &tr.title, 72, 574, th.text_primary);
    fonts.draw_text(canvas, FontFace::InterRegular, 14, &tr.display_artist, 72, 604, th.text_muted);
    let badge = if daemon.is_playing { "PLAYING" } else { "PAUSED" };
    fonts.draw_text(canvas, FontFace::JetBrainsMono, 13, badge, WIN_W - 144, 590, th.accent);
}
