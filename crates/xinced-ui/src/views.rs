use crate::assets::{CoverArtBundle, IconSet};
use crate::i18n::{CassetteFinish, DiscStyle, Language, Strings};
use crate::lyrics::ParsedLyrics;
use crate::text::{FontEngine, FontFace};
use crate::theme::{draw_rounded_border, fill_rounded_rect_aa, ThemeColors, ACCENT_AMBER};
use sdl2::pixels::Color;
use sdl2::rect::{Point, Rect};
use sdl2::render::Canvas;
use sdl2::video::Window;
use std::f64::consts::PI;
use xinced_proto::{AudioOutputMode, DaemonState, RepeatMode, TrackMeta};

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

/// Strict Vietnamese-aware word-wrapper guaranteeing no text ever overflows `max_width`.
#[must_use]
pub fn wrap_text_to_width(
    fonts: &FontEngine<'_>,
    face: FontFace,
    size_px: u16,
    text: &str,
    max_width: u32,
) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let sz = f32::from(size_px);
    if fonts.measure_width(face, sz, trimmed) <= max_width {
        return vec![trimmed.to_string()];
    }

    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();

    for word in trimmed.split_whitespace() {
        let cand = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if !cur.is_empty() && fonts.measure_width(face, sz, &cand) > max_width {
            lines.push(cur);
            cur = String::new();
        }
        // Handle single unspaced token wider than max_width (e.g. long CJK phrase or URL)
        if fonts.measure_width(face, sz, word) > max_width {
            if !cur.is_empty() {
                lines.push(cur);
                cur = String::new();
            }
            for ch in word.chars() {
                let mut next = cur.clone();
                next.push(ch);
                if !cur.is_empty() && fonts.measure_width(face, sz, &next) > max_width {
                    lines.push(cur);
                    cur = ch.to_string();
                } else {
                    cur = next;
                }
            }
        } else if cur.is_empty() {
            cur = word.to_string();
        } else {
            cur.push(' ');
            cur.push_str(word);
        }
    }

    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

fn draw_line_aa(
    canvas: &mut Canvas<Window>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    thickness: f32,
    col: Color,
) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len_sq = dx * dx + dy * dy;
    if len_sq < 0.001 {
        return;
    }
    let half_t = thickness * 0.5;
    let pad = (half_t + 1.5).ceil() as i32;
    let min_x = x0.min(x1).floor() as i32 - pad;
    let max_x = x0.max(x1).ceil() as i32 + pad;
    let min_y = y0.min(y1).floor() as i32 - pad;
    let max_y = y0.max(y1).ceil() as i32 + pad;
    let base_a = f32::from(col.a);

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let t = (((fx - x0) * dx + (fy - y0) * dy) / len_sq).clamp(0.0, 1.0);
            let proj_x = x0 + t * dx;
            let proj_y = y0 + t * dy;
            let dist = ((fx - proj_x).powi(2) + (fy - proj_y).powi(2)).sqrt();
            let cov = (half_t + 0.5 - dist).clamp(0.0, 1.0);
            if cov <= 0.01 {
                continue;
            }
            let a = (base_a * cov).round() as u8;
            if a > 0 {
                canvas.set_draw_color(Color::RGBA(col.r, col.g, col.b, a));
                let _ = canvas.draw_point(Point::new(px, py));
            }
        }
    }
}

/// 3. Theatre View: strict 2-column layout (56px margins), word-wrapped 3-line Spicy Lyrics,
/// 360x360 SDF cover art, and auto-hiding minimalist control pill (no bottom-left leakage).
#[allow(clippy::too_many_arguments)]
pub fn render_theatre_view(
    canvas: &mut Canvas<Window>,
    fonts: &mut FontEngine<'_>,
    cover: &CoverArtBundle<'_>,
    tr: &TrackMeta,
    lyrics: &ParsedLyrics,
    pos_ms: u64,
    dur_ms: u64,
    is_playing: bool,
    wake_alpha: u8,
    th: &ThemeColors,
) {
    const MARGIN: i32 = 56;
    const LEFT_COL_W: u32 = 360;
    const RIGHT_X: i32 = 484;
    const RIGHT_W: u32 = 484; // 484 + 484 = 968 (56px right margin)

    // Left Column: 360x360 SDF Cover + 2-line Title + Artist, vertically centered around y = 384
    let mut title_lines = wrap_text_to_width(fonts, FontFace::InterBold, 22, &tr.title, LEFT_COL_W);
    if title_lines.len() > 2 {
        title_lines.truncate(2);
        if let Some(last) = title_lines.get_mut(1) {
            *last = truncate_text_width(fonts, FontFace::InterBold, 22, last, LEFT_COL_W);
        }
    }
    let artist_fit = truncate_text_width(fonts, FontFace::InterRegular, 16, &tr.display_artist, LEFT_COL_W);
    let title_h = (title_lines.len().max(1) as i32) * 28;
    let total_left_h = 360 + 20 + title_h + 6 + 22;
    let art_x = MARGIN + 10; // Centered cleanly in 380px left column (x = 56..436)
    let art_y = (WIN_H - total_left_h) / 2;

    let _ = canvas.copy(
        &cover.glow,
        None,
        Some(Rect::new(art_x - 36, art_y - 36, 432, 432)),
    );
    if let Some(t360) = &cover.art_360 {
        let _ = canvas.copy(t360, None, Some(Rect::new(art_x, art_y, 360, 360)));
        draw_rounded_border(canvas, art_x, art_y, 360, 360, 16, Color::RGBA(255, 255, 255, 31));
    } else if let Some(t340) = &cover.art_340 {
        let _ = canvas.copy(t340, None, Some(Rect::new(art_x, art_y, 360, 360)));
        draw_rounded_border(canvas, art_x, art_y, 360, 360, 16, Color::RGBA(255, 255, 255, 31));
    } else {
        fill_rounded_rect_aa(canvas, art_x, art_y, 360, 360, 16, th.bg_elevated);
        draw_rounded_border(canvas, art_x, art_y, 360, 360, 16, Color::RGBA(255, 255, 255, 31));
    }

    let mut meta_y = art_y + 360 + 20;
    for tline in &title_lines {
        fonts.draw_text(
            canvas,
            FontFace::InterBold,
            22,
            tline,
            art_x,
            meta_y,
            th.text_primary,
        );
        meta_y += 28;
    }
    fonts.draw_text(
        canvas,
        FontFace::InterRegular,
        16,
        &artist_fit,
        art_x,
        meta_y + 6,
        th.text_muted,
    );

    // Right Column (x = 484..968, max_width = 484px): Strictly word-wrapped & vertically centered
    canvas.set_clip_rect(Some(Rect::new(RIGHT_X, 40, RIGHT_W, (WIN_H - 104) as u32)));
    if lyrics.lines.is_empty() {
        let fallback_lines = wrap_text_to_width(fonts, FontFace::InterBold, 32, &tr.title, RIGHT_W);
        let blk_h = (fallback_lines.len().max(1) as i32) * 42 + 34;
        let mut cy = (WIN_H - blk_h) / 2;
        for line in &fallback_lines {
            fonts.draw_text(canvas, FontFace::InterBold, 32, line, RIGHT_X, cy, th.text_primary);
            cy += 42;
        }
        let art_r = truncate_text_width(fonts, FontFace::InterRegular, 20, &tr.display_artist, RIGHT_W);
        fonts.draw_text(canvas, FontFace::InterRegular, 20, &art_r, RIGHT_X, cy + 8, th.text_muted);
    } else {
        let active = lyrics.active_line_index(pos_ms).unwrap_or(0);
        let prev_wrapped = active
            .checked_sub(1)
            .and_then(|i| lyrics.lines.get(i))
            .map(|l| wrap_text_to_width(fonts, FontFace::InterSemiBold, 24, &l.text, RIGHT_W))
            .unwrap_or_default();
        let cur_wrapped = lyrics
            .lines
            .get(active)
            .map(|l| wrap_text_to_width(fonts, FontFace::InterBold, 36, &l.text, RIGHT_W))
            .unwrap_or_default();
        let next_wrapped = lyrics
            .lines
            .get(active + 1)
            .map(|l| wrap_text_to_width(fonts, FontFace::InterSemiBold, 24, &l.text, RIGHT_W))
            .unwrap_or_default();

        let prev_lh = 32_i32;
        let cur_lh = 46_i32;
        let next_lh = 32_i32;
        let block_gap = 26_i32;

        let mut total_h = 0_i32;
        if !prev_wrapped.is_empty() {
            total_h += (prev_wrapped.len() as i32) * prev_lh + block_gap;
        }
        if !cur_wrapped.is_empty() {
            total_h += (cur_wrapped.len() as i32) * cur_lh;
        }
        if !next_wrapped.is_empty() {
            total_h += block_gap + (next_wrapped.len() as i32) * next_lh;
        }

        let mut cy = ((WIN_H - total_h) / 2).max(52);
        if !prev_wrapped.is_empty() {
            for line in &prev_wrapped {
                fonts.draw_text(
                    canvas,
                    FontFace::InterSemiBold,
                    24,
                    line,
                    RIGHT_X,
                    cy,
                    Color::RGBA(255, 255, 255, 76),
                );
                cy += prev_lh;
            }
            cy += block_gap;
        }
        for line in &cur_wrapped {
            fonts.draw_text(
                canvas,
                FontFace::InterBold,
                36,
                line,
                RIGHT_X,
                cy,
                Color::RGB(255, 255, 255),
            );
            cy += cur_lh;
        }
        if !next_wrapped.is_empty() {
            cy += block_gap;
            for line in &next_wrapped {
                fonts.draw_text(
                    canvas,
                    FontFace::InterSemiBold,
                    24,
                    line,
                    RIGHT_X,
                    cy,
                    Color::RGBA(255, 255, 255, 118),
                );
                cy += next_lh;
            }
        }
    }
    canvas.set_clip_rect(Some(Rect::new(0, 0, WIN_W as u32, WIN_H as u32)));

    // Minimalist transient control pill (only visible for 3s after key press, then completely skipped)
    if wake_alpha > 0 {
        let state_lbl = if is_playing { "PLAYING" } else { "PAUSED" };
        let time_lbl = format!("{} / {}", format_hhmmss(pos_ms), format_hhmmss(dur_ms));
        let hud_raw = format!("{state_lbl}  ·  {}  ·  {time_lbl}", tr.title);
        let hud = truncate_text_width(fonts, FontFace::InterSemiBold, 13, &hud_raw, 480);
        let text_w = fonts.measure_width(FontFace::InterSemiBold, 13.0, &hud) as i32;
        let pill_w = (text_w + 40).min(540);
        let pill_x = (WIN_W - pill_w) / 2;
        let pill_y = WIN_H - 58;
        let bg_a = ((f32::from(th.pill_bg.a.max(190)) * f32::from(wake_alpha)) / 255.0).round() as u8;
        let bd_a = ((f32::from(th.border_subtle.a.max(60)) * f32::from(wake_alpha)) / 255.0).round() as u8;
        fill_rounded_rect_aa(
            canvas,
            pill_x,
            pill_y,
            pill_w,
            34,
            17,
            Color::RGBA(th.bg_elevated.r, th.bg_elevated.g, th.bg_elevated.b, bg_a),
        );
        draw_rounded_border(
            canvas,
            pill_x,
            pill_y,
            pill_w,
            34,
            17,
            Color::RGBA(th.border_subtle.r, th.border_subtle.g, th.border_subtle.b, bd_a),
        );
        fonts.draw_text_centered_xy(
            canvas,
            FontFace::InterSemiBold,
            13,
            &hud,
            pill_x,
            pill_y,
            pill_w,
            34,
            Color::RGBA(th.text_primary.r, th.text_primary.g, th.text_primary.b, wake_alpha),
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
    let mode_pill = format!("VISUALIZER · {}", style.label().to_uppercase());
    let mode_w = (fonts.measure_width(FontFace::JetBrainsMono, 11.0, &mode_pill) as i32 + 28).max(200);
    let mode_x = WIN_W - mode_w - 48;
    let hdr_max_w = (mode_x - 68).max(220) as u32;
    let vis_title = truncate_text_width(fonts, FontFace::InterBold, 24, &tr.title, hdr_max_w);
    let vis_art = truncate_text_width(fonts, FontFace::InterRegular, 15, &tr.display_artist, hdr_max_w);
    fonts.draw_text(
        canvas,
        FontFace::InterBold,
        24,
        &vis_title,
        48,
        36,
        th.text_primary,
    );
    fonts.draw_text(
        canvas,
        FontFace::InterRegular,
        15,
        &vis_art,
        48,
        68,
        th.text_muted,
    );
    fill_rounded_rect_aa(canvas, mode_x, 38, mode_w, 28, 14, th.pill_bg);
    draw_rounded_border(canvas, mode_x, 38, mode_w, 28, 14, th.border_subtle);
    fonts.draw_text_centered_xy(
        canvas,
        FontFace::JetBrainsMono,
        11,
        &mode_pill,
        mode_x,
        38,
        mode_w,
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

/// 7. Vinyl Turntable: 33⅓ RPM circular SDF picture/classic disc with brushed aluminum audiophile tonearm.
#[allow(clippy::too_many_arguments)]
pub fn render_vinyl_turntable(
    canvas: &mut Canvas<Window>,
    fonts: &mut FontEngine<'_>,
    cover: &CoverArtBundle<'_>,
    tr: &TrackMeta,
    pos_ms: u64,
    dur_ms: u64,
    angle_rad: f64,
    tonearm_angle: f64,
    disc_style: DiscStyle,
    is_playing: bool,
    th: &ThemeColors,
) {
    let cx = 300_i32;
    let cy = 384_i32;

    // Turntable Plinth (x = 56..584, y = 128..640)
    fill_rounded_rect_aa(canvas, 56, 128, 528, 512, 24, th.bg_elevated);
    draw_rounded_border(canvas, 56, 128, 528, 512, 24, Color::RGBA(255, 255, 255, 26));

    // Machined dark platter mat beneath disc (r = 194)
    draw_filled_circle(canvas, cx, cy, 194, Color::RGB(12, 14, 18));
    draw_circle_outline(canvas, cx, cy, 194, Color::RGBA(255, 255, 255, 24));

    // Rotating 380x380 circular SDF disc (never square corners, 60fps smooth)
    let disc_tex = match disc_style {
        DiscStyle::FullBleedAlbum => &cover.disc_full_380,
        DiscStyle::ClassicBlackVinyl => &cover.disc_classic_380,
    };
    let disc_rect = Rect::new(cx - 190, cy - 190, 380, 380);
    let _ = canvas.copy_ex(
        disc_tex,
        None,
        Some(disc_rect),
        angle_rad.to_degrees(),
        None,
        false,
        false,
    );

    // Static diagonal studio specular sheen overlay (does not rotate with disc)
    let _ = canvas.copy(&cover.disc_sheen_380, None, Some(disc_rect));

    // Precision center chrome platter spindle pin
    draw_filled_circle(canvas, cx, cy, 9, Color::RGB(185, 192, 204));
    draw_filled_circle(canvas, cx, cy, 4, Color::RGB(238, 242, 248));

    // Tonearm rest post on lower-right platter perimeter
    let rest_x = 539_i32;
    let rest_y = 429_i32;
    draw_filled_circle(canvas, rest_x, rest_y, 7, Color::RGB(35, 38, 46));
    draw_circle_outline(canvas, rest_x, rest_y, 7, Color::RGBA(255, 255, 255, 45));

    // Audiophile Tonearm assembly (Pivot Base + Counterweight + Titanium Arm + Angled Headshell)
    let pivot_x = 518.0_f32;
    let pivot_y = 182.0_f32;
    let arm_a = tonearm_angle as f32;
    let ca = arm_a.cos();
    let sa = arm_a.sin();

    // Rear counterweight rod & gunmetal cylinder
    let cw_end_x = pivot_x - 48.0 * ca;
    let cw_end_y = pivot_y - 48.0 * sa;
    draw_line_aa(
        canvas,
        pivot_x,
        pivot_y,
        cw_end_x,
        cw_end_y,
        4.0,
        Color::RGB(156, 163, 175),
    );
    let cw_c0_x = pivot_x - 24.0 * ca;
    let cw_c0_y = pivot_y - 24.0 * sa;
    let cw_c1_x = pivot_x - 42.0 * ca;
    let cw_c1_y = pivot_y - 42.0 * sa;
    draw_line_aa(
        canvas,
        cw_c0_x,
        cw_c0_y,
        cw_c1_x,
        cw_c1_y,
        14.0,
        Color::RGB(43, 48, 58),
    );
    draw_line_aa(
        canvas,
        cw_c0_x,
        cw_c0_y,
        cw_c0_x - 3.0 * ca,
        cw_c0_y - 3.0 * sa,
        14.5,
        Color::RGB(209, 213, 219),
    );

    // Pivot Base (#23262E + 1px metallic rim + gimbal ring)
    draw_filled_circle(canvas, pivot_x as i32, pivot_y as i32, 24, Color::RGB(35, 38, 46));
    draw_circle_outline(canvas, pivot_x as i32, pivot_y as i32, 24, Color::RGBA(255, 255, 255, 65));
    draw_filled_circle(canvas, pivot_x as i32, pivot_y as i32, 14, Color::RGB(24, 26, 32));
    draw_circle_outline(canvas, pivot_x as i32, pivot_y as i32, 14, Color::RGBA(209, 213, 219, 120));

    // Main brushed titanium-silver arm tube (3.5px anti-aliased) -> elbow joint -> angled headshell
    let elbow_len = 208.0_f32;
    let elbow_x = pivot_x + elbow_len * ca;
    let elbow_y = pivot_y + elbow_len * sa;
    // Soft drop shadow beneath arm
    draw_line_aa(
        canvas,
        pivot_x + 3.0,
        pivot_y + 5.0,
        elbow_x + 3.0,
        elbow_y + 5.0,
        4.5,
        Color::RGBA(0, 0, 0, 90),
    );
    draw_line_aa(
        canvas,
        pivot_x,
        pivot_y,
        elbow_x,
        elbow_y,
        3.6,
        Color::RGB(209, 213, 219),
    );
    draw_line_aa(
        canvas,
        pivot_x - 0.6,
        pivot_y - 0.6,
        elbow_x - 0.6,
        elbow_y - 0.6,
        1.2,
        Color::RGBA(248, 250, 252, 165),
    );

    // Headshell angled 20 deg inward toward center spindle
    let head_ang = arm_a + 0.35;
    let head_len = 40.0_f32;
    let tip_x = elbow_x + head_len * head_ang.cos();
    let tip_y = elbow_y + head_len * head_ang.sin();
    let cart_x = elbow_x + (head_len - 7.0) * head_ang.cos();
    let cart_y = elbow_y + (head_len - 7.0) * head_ang.sin();

    // Elbow collar
    draw_filled_circle(canvas, elbow_x.round() as i32, elbow_y.round() as i32, 4, Color::RGB(209, 213, 219));
    // Matte-black angled headshell (#181A20)
    draw_line_aa(
        canvas,
        elbow_x,
        elbow_y,
        cart_x,
        cart_y,
        9.5,
        Color::RGB(24, 26, 32),
    );
    draw_line_aa(
        canvas,
        elbow_x,
        elbow_y,
        cart_x,
        cart_y,
        2.0,
        Color::RGBA(255, 255, 255, 55),
    );
    // Fine metallic stylus needle tip
    draw_line_aa(
        canvas,
        cart_x,
        cart_y,
        tip_x,
        tip_y,
        2.4,
        if is_playing { Color::RGB(56, 189, 248) } else { Color::RGB(209, 213, 219) },
    );

    // Center gimbal pivot cap
    draw_filled_circle(canvas, pivot_x as i32, pivot_y as i32, 6, Color::RGB(209, 213, 219));

    // Right Metadata Panel (x = 618..968, width = 350px)
    let rx = 618_i32;
    let max_rw = 350_u32;
    let status_lbl = if is_playing {
        "33.3 RPM · DIRECT DRIVE"
    } else {
        "PAUSED · TONEARM PARKED"
    };
    fonts.draw_text(
        canvas,
        FontFace::JetBrainsMono,
        12,
        status_lbl,
        rx,
        214,
        th.accent,
    );

    let mut title_lines = wrap_text_to_width(fonts, FontFace::InterBold, 26, &tr.title, max_rw);
    if title_lines.len() > 2 {
        title_lines.truncate(2);
        if let Some(last) = title_lines.get_mut(1) {
            *last = truncate_text_width(fonts, FontFace::InterBold, 26, last, max_rw);
        }
    }
    let mut ty = 246;
    for tline in &title_lines {
        fonts.draw_text(canvas, FontFace::InterBold, 26, tline, rx, ty, th.text_primary);
        ty += 34;
    }

    let artist_fit = truncate_text_width(fonts, FontFace::InterRegular, 18, &tr.display_artist, max_rw);
    fonts.draw_text(
        canvas,
        FontFace::InterRegular,
        18,
        &artist_fit,
        rx,
        ty + 6,
        th.text_muted,
    );
    let album_fit = truncate_text_width(fonts, FontFace::InterRegular, 15, &tr.album, max_rw);
    fonts.draw_text(
        canvas,
        FontFace::InterRegular,
        15,
        &album_fit,
        rx,
        ty + 36,
        th.text_dim,
    );

    // Clean minimal playback readout & groove track progress
    let frac = if dur_ms > 0 {
        (pos_ms as f64 / dur_ms as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let bar_y = ty + 84;
    fill_rounded_rect_aa(canvas, rx, bar_y, max_rw as i32, 3, 1, th.track_bg);
    let fill_w = ((f64::from(max_rw) * frac).round() as i32).clamp(0, max_rw as i32);
    if fill_w > 0 {
        fill_rounded_rect_aa(canvas, rx, bar_y, fill_w, 3, 1, th.accent);
    }
    let time_s = format!("{}  /  {}", format_hhmmss(pos_ms), format_hhmmss(dur_ms));
    fonts.draw_text(canvas, FontFace::JetBrainsMono, 13, &time_s, rx, bar_y + 14, th.text_muted);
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
        fonts.draw_text_centered_y(
            canvas,
            FontFace::JetBrainsMono,
            12,
            title,
            72,
            cy + 14,
            22,
            th.text_muted,
        );
        let val_fit = truncate_text_width(fonts, FontFace::InterSemiBold, 19, val, (WIN_W - 144) as u32);
        fonts.draw_text_centered_y(
            canvas,
            FontFace::InterSemiBold,
            19,
            &val_fit,
            72,
            cy + 40,
            32,
            *col,
        );
    }

    // Mini-player footer card
    fill_rounded_rect_aa(canvas, 48, 554, WIN_W - 96, 96, 14, th.bg_card);
    draw_rounded_border(canvas, 48, 554, WIN_W - 96, 96, 14, th.border_subtle);
    let ft_max_w = (WIN_W - 250) as u32;
    let ft_title = truncate_text_width(fonts, FontFace::InterBold, 18, &tr.title, ft_max_w);
    let ft_art = truncate_text_width(fonts, FontFace::InterRegular, 14, &tr.display_artist, ft_max_w);
    fonts.draw_text_centered_y(
        canvas,
        FontFace::InterBold,
        18,
        &ft_title,
        72,
        572,
        28,
        th.text_primary,
    );
    fonts.draw_text_centered_y(
        canvas,
        FontFace::InterRegular,
        14,
        &ft_art,
        72,
        604,
        24,
        th.text_muted,
    );
    let badge = if daemon.is_playing { "PLAYING" } else { "PAUSED" };
    fonts.draw_text_right_centered_y(
        canvas,
        FontFace::JetBrainsMono,
        13,
        badge,
        WIN_W - 72,
        554,
        96,
        th.accent,
    );
}

#[must_use]
pub fn format_comma_u32(n: u32) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 3);
    for (idx, &b) in bytes.iter().enumerate() {
        if idx > 0 && (bytes.len() - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

#[must_use]
pub fn truncate_text_width(
    fonts: &FontEngine<'_>,
    face: FontFace,
    size_px: u16,
    s: &str,
    max_width: u32,
) -> String {
    let sz = f32::from(size_px);
    if fonts.measure_width(face, sz, s) <= max_width {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut lo = 0_usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut cand: String = chars.get(..mid).unwrap_or(&[]).iter().collect();
        cand.push('…');
        if fonts.measure_width(face, sz, &cand) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 {
        "…".to_string()
    } else {
        let mut out: String = chars.get(..lo).unwrap_or(&[]).iter().collect();
        out.push('…');
        out
    }
}

/// Clean-Aesthetic Startup & Directory Scan View (Braun / Dieter Rams / Liner industrial minimalism).
pub fn render_startup_scan_view(
    canvas: &mut Canvas<Window>,
    fonts: &mut FontEngine<'_>,
    daemon: &DaemonState,
    strings: &Strings,
    sweep_phase: f32,
    th: &ThemeColors,
) {
    // Calm monotone surface
    canvas.set_draw_color(th.bg_base);
    let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, WIN_H as u32));

    // Centered brand mark: "xinced" (Inter Bold 34px, tracking -0.03em)
    let brand = "xinced";
    let bw = fonts.measure_width_tracked(FontFace::InterBold, 34.0, brand, -0.03) as i32;
    let bx = (WIN_W - bw) / 2;
    fonts.draw_text_tracked(
        canvas,
        FontFace::InterBold,
        34,
        brand,
        bx,
        282,
        -0.03,
        Color::RGB(244, 244, 246),
    );

    // Status subtitle (13px muted)
    let sub_w = fonts.measure_width(FontFace::InterRegular, 13.0, strings.scan_subtitle) as i32;
    fonts.draw_text(
        canvas,
        FontFace::InterRegular,
        13,
        strings.scan_subtitle,
        (WIN_W - sub_w) / 2,
        330,
        th.text_muted,
    );

    // Ultra-thin progress bar (380x3px, rounded ends, groove #23262F, ivory #F4F4F6)
    let bar_w = 380_i32;
    let bar_h = 3_i32;
    let bar_x = (WIN_W - bar_w) / 2;
    let bar_y = 374_i32;
    let groove_col = Color::RGB(35, 38, 47);
    let fill_col = Color::RGB(244, 244, 246);
    fill_rounded_rect_aa(canvas, bar_x, bar_y, bar_w, bar_h, 1, groove_col);

    if daemon.scan_phase == 2 && daemon.scan_total > 0 {
        let frac = (f64::from(daemon.scan_done) / f64::from(daemon.scan_total)).clamp(0.0, 1.0);
        let fw = ((f64::from(bar_w) * frac).round() as i32).clamp(4, bar_w);
        fill_rounded_rect_aa(canvas, bar_x, bar_y, fw, bar_h, 1, fill_col);
    } else {
        // Clean calm linear sweep during directory discovery (no neon glow, no rainbow)
        let seg_w = 96_i32;
        let travel = bar_w - seg_w;
        let t = (sweep_phase * 0.5).sin() * 0.5 + 0.5;
        let sx = bar_x + (f32::from(travel as u16) * t).round() as i32;
        fill_rounded_rect_aa(canvas, sx, bar_y, seg_w, bar_h, 1, fill_col);
    }

    // Aligned tabular metrics row directly beneath progress bar (JetBrains Mono 13px)
    let status_lbl = if daemon.scan_phase == 2 {
        strings.scan_indexing
    } else {
        strings.scan_scanning
    };
    let counter_str = if daemon.scan_phase == 2 && daemon.scan_total > 0 {
        format!(
            "{} / {} tracks",
            format_comma_u32(daemon.scan_done),
            format_comma_u32(daemon.scan_total)
        )
    } else if daemon.scan_total > 0 {
        format!("{} tracks found", format_comma_u32(daemon.scan_total))
    } else {
        "0 / 0 tracks".to_string()
    };

    fonts.draw_text(
        canvas,
        FontFace::JetBrainsMono,
        13,
        status_lbl,
        bar_x,
        bar_y + 16,
        th.text_primary,
    );
    let cw = fonts.measure_width(FontFace::JetBrainsMono, 13.0, &counter_str) as i32;
    fonts.draw_text(
        canvas,
        FontFace::JetBrainsMono,
        13,
        &counter_str,
        bar_x + bar_w - cw,
        bar_y + 16,
        th.text_muted,
    );

    // Current file / folder path truncated inside 380px width
    let path_disp = if daemon.scan_current_file.is_empty() {
        "…".to_string()
    } else {
        truncate_text_width(
            fonts,
            FontFace::JetBrainsMono,
            12,
            &daemon.scan_current_file,
            bar_w as u32,
        )
    };
    let pw = fonts.measure_width(FontFace::JetBrainsMono, 12.0, &path_disp) as i32;
    fonts.draw_text(
        canvas,
        FontFace::JetBrainsMono,
        12,
        &path_disp,
        bar_x + (bar_w - pw).max(0) / 2,
        bar_y + 44,
        th.text_dim,
    );

    // Subtle [B] Hide to Background hint
    let hw = fonts.measure_width(FontFace::InterRegular, 12.0, strings.scan_hide_hint) as i32;
    fonts.draw_text(
        canvas,
        FontFace::InterRegular,
        12,
        strings.scan_hide_hint,
        (WIN_W - hw) / 2,
        bar_y + 92,
        th.text_muted,
    );
}

#[must_use]
fn strip_audio_ext(title: &str) -> &str {
    const EXTS: &[&str] = &[
        ".flac", ".mp3", ".wav", ".alac", ".m4a", ".mp4", ".ogg", ".opus", ".aac", ".aiff",
        ".aif", ".dsf", ".dff",
    ];
    for ext in EXTS {
        if title.len() > ext.len() {
            let split_at = title.len() - ext.len();
            if title
                .get(split_at..)
                .is_some_and(|tail| tail.eq_ignore_ascii_case(ext))
            {
                if let Some(stem) = title.get(..split_at) {
                    return stem;
                }
            }
        }
    }
    title
}

#[must_use]
fn format_hhmmss(ms: u64) -> String {
    let total_secs = ms / 1000;
    let hrs = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    format!("{hrs:02}:{mins:02}:{secs:02}")
}

fn draw_vector_speaker(canvas: &mut Canvas<Window>, x: i32, y: i32, col: Color) {
    canvas.set_draw_color(col);
    // Speaker cone body
    let _ = canvas.fill_rect(Rect::new(x, y + 5, 5, 8));
    let _ = canvas.draw_line(Point::new(x + 5, y + 5), Point::new(x + 10, y + 2));
    let _ = canvas.draw_line(Point::new(x + 10, y + 2), Point::new(x + 10, y + 16));
    let _ = canvas.draw_line(Point::new(x + 10, y + 16), Point::new(x + 5, y + 13));
    let _ = canvas.draw_line(Point::new(x + 5, y + 13), Point::new(x + 5, y + 5));
    // Sound arcs
    let _ = canvas.draw_line(Point::new(x + 13, y + 6), Point::new(x + 14, y + 9));
    let _ = canvas.draw_line(Point::new(x + 14, y + 9), Point::new(x + 13, y + 12));
    let _ = canvas.draw_line(Point::new(x + 16, y + 4), Point::new(x + 17, y + 9));
    let _ = canvas.draw_line(Point::new(x + 17, y + 9), Point::new(x + 16, y + 14));
}

fn draw_vector_output_device(
    canvas: &mut Canvas<Window>,
    x: i32,
    y: i32,
    is_usb: bool,
    headphones: bool,
    col: Color,
) {
    canvas.set_draw_color(col);
    if is_usb {
        // USB-C DAC dongle silhouette
        let _ = canvas.draw_rect(Rect::new(x + 1, y + 5, 7, 8));
        let _ = canvas.draw_rect(Rect::new(x + 8, y + 6, 6, 6));
        let _ = canvas.draw_line(Point::new(x + 14, y + 9), Point::new(x + 18, y + 9));
    } else if headphones {
        // Headphone headband + earcups
        let _ = canvas.draw_line(Point::new(x + 3, y + 10), Point::new(x + 5, y + 4));
        let _ = canvas.draw_line(Point::new(x + 5, y + 4), Point::new(x + 13, y + 4));
        let _ = canvas.draw_line(Point::new(x + 13, y + 4), Point::new(x + 15, y + 10));
        let _ = canvas.fill_rect(Rect::new(x + 2, y + 9, 4, 7));
        let _ = canvas.fill_rect(Rect::new(x + 13, y + 9, 4, 7));
    } else {
        // Built-in speaker box
        let _ = canvas.draw_rect(Rect::new(x + 3, y + 2, 12, 14));
        draw_circle_outline(canvas, x + 9, y + 11, 3, col);
        let _ = canvas.draw_point((x + 9, y + 5));
    }
}

fn draw_vector_sdcard(canvas: &mut Canvas<Window>, x: i32, y: i32, col: Color) {
    canvas.set_draw_color(col);
    let _ = canvas.draw_line(Point::new(x + 4, y + 1), Point::new(x + 13, y + 1));
    let _ = canvas.draw_line(Point::new(x + 13, y + 1), Point::new(x + 13, y + 16));
    let _ = canvas.draw_line(Point::new(x + 13, y + 16), Point::new(x + 1, y + 16));
    let _ = canvas.draw_line(Point::new(x + 1, y + 16), Point::new(x + 1, y + 5));
    let _ = canvas.draw_line(Point::new(x + 1, y + 5), Point::new(x + 4, y + 1));
    for px in [x + 5, x + 8, x + 10] {
        let _ = canvas.draw_line(Point::new(px, y + 4), Point::new(px, y + 7));
    }
}

fn draw_vector_battery(
    canvas: &mut Canvas<Window>,
    x: i32,
    y: i32,
    bars: u8,
    col: Color,
    accent_low: Color,
) {
    let shell_col = if bars <= 1 { accent_low } else { col };
    canvas.set_draw_color(shell_col);
    let _ = canvas.draw_rect(Rect::new(x, y, 30, 14));
    let _ = canvas.fill_rect(Rect::new(x + 30, y + 4, 3, 6));
    let active_bars = bars.min(4);
    for i in 0..4_u8 {
        let bx = x + 3 + i32::from(i) * 6;
        if i < active_bars {
            canvas.set_draw_color(shell_col);
            let _ = canvas.fill_rect(Rect::new(bx, y + 3, 4, 8));
        } else {
            canvas.set_draw_color(Color::RGBA(shell_col.r, shell_col.g, shell_col.b, 48));
            let _ = canvas.fill_rect(Rect::new(bx, y + 3, 4, 8));
        }
    }
}

fn draw_vector_artist(canvas: &mut Canvas<Window>, x: i32, y: i32, col: Color) {
    draw_circle_outline(canvas, x + 9, y + 5, 3, col);
    canvas.set_draw_color(col);
    let _ = canvas.draw_line(Point::new(x + 3, y + 15), Point::new(x + 5, y + 11));
    let _ = canvas.draw_line(Point::new(x + 5, y + 11), Point::new(x + 13, y + 11));
    let _ = canvas.draw_line(Point::new(x + 13, y + 11), Point::new(x + 15, y + 15));
}

fn draw_vector_album(canvas: &mut Canvas<Window>, x: i32, y: i32, col: Color) {
    draw_circle_outline(canvas, x + 9, y + 9, 7, col);
    draw_circle_outline(canvas, x + 9, y + 9, 2, col);
}

fn draw_vector_eq(canvas: &mut Canvas<Window>, x: i32, y: i32, col: Color) {
    canvas.set_draw_color(col);
    for (dx, ky) in [(4, 6), (9, 12), (14, 7)] {
        let _ = canvas.draw_line(Point::new(x + dx, y + 2), Point::new(x + dx, y + 16));
        let _ = canvas.fill_rect(Rect::new(x + dx - 2, y + ky - 1, 5, 3));
    }
}

fn draw_reel_6_spoke(
    canvas: &mut Canvas<Window>,
    cx: i32,
    cy: i32,
    tape_r: f64,
    angle: f64,
    show_outer_tape: bool,
    tape_col: Color,
) {
    if show_outer_tape {
        let tr = tape_r.round() as i32;
        draw_filled_circle(canvas, cx, cy, tr, tape_col);
        // Subtle concentric magnetic tape wind rings
        for ring_step in [tr - 6, tr - 18, tr - 32] {
            if ring_step > 42 {
                draw_circle_outline(canvas, cx, cy, ring_step, Color::RGBA(255, 255, 255, 16));
            }
        }
    }

    // Outer white gear collar
    draw_filled_circle(canvas, cx, cy, 38, Color::RGB(242, 244, 248));
    // Coral-red hub (#E63946)
    let coral = Color::RGB(230, 57, 70);
    draw_filled_circle(canvas, cx, cy, 33, coral);

    // 18 white serrated gear teeth along inner hub perimeter
    canvas.set_draw_color(Color::RGB(245, 247, 250));
    for tooth in 0..18 {
        let a = angle + f64::from(tooth) * (2.0 * PI / 18.0);
        let x0 = cx + (15.0 * a.cos()).round() as i32;
        let y0 = cy + (15.0 * a.sin()).round() as i32;
        let x1 = cx + (20.0 * a.cos()).round() as i32;
        let y1 = cy + (20.0 * a.sin()).round() as i32;
        draw_line_thick(canvas, x0, y0, x1, y1, 2);
    }

    // 6 rotating spokes
    for spoke in 0..6 {
        let a = angle + f64::from(spoke) * (PI / 3.0);
        let x0 = cx + (19.0 * a.cos()).round() as i32;
        let y0 = cy + (19.0 * a.sin()).round() as i32;
        let x1 = cx + (33.0 * a.cos()).round() as i32;
        let y1 = cy + (33.0 * a.sin()).round() as i32;
        canvas.set_draw_color(Color::RGB(244, 245, 248));
        draw_line_thick(canvas, x0, y0, x1, y1, 4);
    }

    // Center spindle hole
    draw_filled_circle(canvas, cx, cy, 11, Color::RGB(16, 18, 24));
    draw_circle_outline(canvas, cx, cy, 11, Color::RGBA(255, 255, 255, 70));
}

fn draw_cassette_screw(canvas: &mut Canvas<Window>, cx: i32, cy: i32) {
    draw_filled_circle(canvas, cx, cy, 6, Color::RGB(54, 58, 68));
    draw_circle_outline(canvas, cx, cy, 6, Color::RGBA(255, 255, 255, 36));
    canvas.set_draw_color(Color::RGB(20, 22, 28));
    let _ = canvas.draw_line(Point::new(cx - 3, cy), Point::new(cx + 3, cy));
    let _ = canvas.draw_line(Point::new(cx, cy - 3), Point::new(cx, cy + 3));
}

/// Redesigned Cassette Tape View (1024x768) matching the audiophile DAP display layout.
///
/// Returns the bounding `Rect` of the favorite heart icon for pointer hit-testing.
#[allow(clippy::too_many_arguments, clippy::similar_names)]
pub fn render_cassette_view(
    canvas: &mut Canvas<Window>,
    fonts: &mut FontEngine<'_>,
    icons: &mut IconSet<'_>,
    tr: &TrackMeta,
    daemon: &DaemonState,
    pos_ms: u64,
    cassette_angle: f64,
    seeking_active: bool,
    finish: CassetteFinish,
    language: Language,
    battery_bars: u8,
    total_library_tracks: usize,
    th: &ThemeColors,
) -> Rect {
    let _ = language;
    // 1. Top Status Bar (y = 18..54, margins 48px)
    let vol_pct = (daemon.volume * 100.0).round() as u32;
    draw_vector_speaker(canvas, 48, 22, th.text_primary);
    fonts.draw_text_centered_y(
        canvas,
        FontFace::JetBrainsMono,
        15,
        &format!("{vol_pct:02}"),
        72,
        18,
        26,
        th.text_primary,
    );

    let is_usb = daemon.cx31993_detected
        || daemon.output_mode == AudioOutputMode::UsbDac
        || daemon.active_dac_name.to_ascii_lowercase().contains("usb");
    let dev_col = if is_usb {
        Color::RGB(56, 189, 248)
    } else {
        th.text_primary
    };
    draw_vector_output_device(canvas, 108, 22, is_usb, daemon.headphones_plugged, dev_col);

    let total_q = daemon.queue_len.max(total_library_tracks).max(1);
    let cur_idx = (daemon.queue_index + 1).min(total_q);
    let counter_str = format!("{cur_idx:03}/{total_q:03}");
    fonts.draw_text_centered_y(
        canvas,
        FontFace::JetBrainsMono,
        14,
        &counter_str,
        142,
        18,
        26,
        th.text_muted,
    );

    let filter_lbl = if daemon.signal_path.is_bit_perfect {
        "BIT-PERFECT"
    } else {
        "FAST-LL"
    };
    let filter_col = if daemon.signal_path.is_bit_perfect {
        Color::RGB(52, 211, 153)
    } else {
        Color::RGB(56, 189, 248)
    };
    let fw = fonts.measure_width(FontFace::JetBrainsMono, 11.0, filter_lbl) as i32 + 16;
    fill_rounded_rect_aa(canvas, 226, 20, fw, 22, 6, th.pill_bg);
    draw_rounded_border(canvas, 226, 20, fw, 22, 6, Color::RGBA(filter_col.r, filter_col.g, filter_col.b, 140));
    fonts.draw_text_centered_xy(
        canvas,
        FontFace::JetBrainsMono,
        11,
        filter_lbl,
        226,
        20,
        fw,
        22,
        filter_col,
    );

    // Right cluster (aligned to WIN_W - 48 = 976)
    draw_vector_battery(
        canvas,
        943,
        24,
        battery_bars,
        th.text_primary,
        Color::RGB(239, 68, 68),
    );
    draw_vector_sdcard(canvas, 914, 22, th.text_muted);

    let rep_lbl = match daemon.repeat_mode {
        RepeatMode::Off => "NOR",
        RepeatMode::All => "ALL",
        RepeatMode::One => "ONE",
    };
    let rep_w = 44_i32;
    let rep_x = 856_i32;
    let rep_col = if daemon.repeat_mode == RepeatMode::Off {
        th.text_muted
    } else {
        th.accent
    };
    draw_rounded_border(canvas, rep_x, 20, rep_w, 22, 5, Color::RGBA(rep_col.r, rep_col.g, rep_col.b, 150));
    fonts.draw_text_centered_xy(
        canvas,
        FontFace::JetBrainsMono,
        11,
        rep_lbl,
        rep_x,
        20,
        rep_w,
        22,
        rep_col,
    );

    let shuf_col = if daemon.shuffle { th.accent } else { th.text_dim };
    if let Some(tex) = icons.icons_24.get_mut("shuffle") {
        tex.set_color_mod(shuf_col.r, shuf_col.g, shuf_col.b);
        tex.set_alpha_mod(shuf_col.a);
        let _ = canvas.copy(tex, None, Some(Rect::new(820, 21, 20, 20)));
    }

    // 2. Clean Centered Track Title (y = 74..116, max_width: 880px, strip extension)
    let clean_title = strip_audio_ext(&tr.title);
    let title_fit = truncate_text_width(fonts, FontFace::InterBold, 26, clean_title, 880);
    let tw = fonts.measure_width(FontFace::InterBold, 26.0, &title_fit) as i32;
    fonts.draw_text(
        canvas,
        FontFace::InterBold,
        26,
        &title_fit,
        (WIN_W - tw) / 2,
        76,
        th.text_primary,
    );

    // 3. Central Cassette Shell (y = 136..468, 860x332px centered at cx = 82)
    let cx = 82_i32;
    let cy = 136_i32;
    let cw = 860_i32;
    let ch = 332_i32;

    let dur_ms = daemon.duration_ms.max(tr.duration_ms);
    let frac = if dur_ms > 0 {
        (pos_ms as f64 / dur_ms as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let min_r = 46.0_f64;
    let max_r = 104.0_f64;
    let left_tape_r = (min_r * min_r + (1.0 - frac) * (max_r * max_r - min_r * min_r)).sqrt();
    let right_tape_r = (min_r * min_r + frac * (max_r * max_r - min_r * min_r)).sqrt();

    let left_rx = cx + 198;  // 280
    let right_rx = cx + cw - 198; // 744
    let reel_y = cy + 150;   // 286

    match finish {
        CassetteFinish::SmokedTranslucent => {
            // Smoked translucent polycarbonate outer housing
            fill_rounded_rect_aa(canvas, cx, cy, cw, ch, 20, Color::RGBA(22, 25, 32, 228));
            draw_rounded_border(canvas, cx, cy, cw, ch, 20, Color::RGBA(255, 255, 255, 42));
            draw_rounded_border(canvas, cx + 6, cy + 6, cw - 12, ch - 12, 16, Color::RGBA(255, 255, 255, 16));

            // Internal structural deck bay visible through smoked shell
            fill_rounded_rect_aa(canvas, cx + 28, cy + 26, cw - 56, 238, 12, Color::RGBA(14, 16, 22, 235));
            draw_rounded_border(canvas, cx + 28, cy + 26, cw - 56, 238, 12, Color::RGBA(255, 255, 255, 22));

            // Subtle tape ribbon leading from spools to bottom guides
            canvas.set_draw_color(Color::RGB(10, 11, 15));
            let lx_edge = left_rx - left_tape_r.round() as i32 + 12;
            let rx_edge = right_rx + right_tape_r.round() as i32 - 12;
            draw_line_thick(canvas, lx_edge, reel_y + 18, cx + 158, cy + 294, 3);
            draw_line_thick(canvas, rx_edge, reel_y + 18, cx + cw - 158, cy + 294, 3);
            draw_line_thick(canvas, cx + 158, cy + 294, cx + cw - 158, cy + 294, 2);

            // Exposed dark tape pancakes + 6-spoke coral hubs
            draw_reel_6_spoke(
                canvas,
                left_rx,
                reel_y,
                left_tape_r,
                cassette_angle,
                true,
                Color::RGB(13, 15, 20),
            );
            draw_reel_6_spoke(
                canvas,
                right_rx,
                reel_y,
                right_tape_r,
                cassette_angle,
                true,
                Color::RGB(13, 15, 20),
            );

            // Minimal translucent label header band
            fonts.draw_text(
                canvas,
                FontFace::JetBrainsMono,
                11,
                "SIDE A",
                cx + 46,
                cy + 38,
                Color::RGBA(226, 232, 240, 120),
            );
            let spec_tag = if tr.is_hires { "TYPE IV · METAL HI-RES" } else { "TYPE II · CHROME LOSSLESS" };
            let stw = fonts.measure_width(FontFace::JetBrainsMono, 11.0, spec_tag) as i32;
            fonts.draw_text(
                canvas,
                FontFace::JetBrainsMono,
                11,
                spec_tag,
                cx + cw - 46 - stw,
                cy + 38,
                Color::RGBA(226, 232, 240, 120),
            );
        }
        CassetteFinish::BrushedSilverLabel => {
            // Anodized dark cassette chassis
            fill_rounded_rect_aa(canvas, cx, cy, cw, ch, 20, Color::RGB(26, 29, 36));
            draw_rounded_border(canvas, cx, cy, cw, ch, 20, Color::RGBA(255, 255, 255, 50));

            // Brushed Silver Label plate
            let lx = cx + 28;
            let ly = cy + 22;
            let lw = cw - 56;
            let lh = 242;
            fill_rounded_rect_aa(canvas, lx, ly, lw, lh, 12, Color::RGB(194, 200, 210));
            // Subtle horizontal brushed-metal micro-grain
            for row in (ly + 8..ly + lh - 8).step_by(3) {
                let col = if ((row / 3) & 1) == 0 {
                    Color::RGBA(255, 255, 255, 22)
                } else {
                    Color::RGBA(15, 23, 42, 16)
                };
                canvas.set_draw_color(col);
                let _ = canvas.draw_line(Point::new(lx + 10, row), Point::new(lx + lw - 10, row));
            }
            draw_rounded_border(canvas, lx, ly, lw, lh, 12, Color::RGBA(255, 255, 255, 160));

            // Etched dark label markings
            fonts.draw_text(canvas, FontFace::InterBold, 14, "SIDE A", lx + 22, ly + 16, Color::RGB(30, 34, 42));
            let tag = if tr.is_hires { "C-90 · TYPE IV METAL HI-RES" } else { "C-60 · TYPE II LOSSLESS" };
            let tag_w = fonts.measure_width(FontFace::JetBrainsMono, 11.0, tag) as i32;
            fonts.draw_text(
                canvas,
                FontFace::JetBrainsMono,
                11,
                tag,
                lx + lw - 22 - tag_w,
                ly + 18,
                Color::RGB(55, 62, 74),
            );
            canvas.set_draw_color(Color::RGBA(30, 34, 42, 70));
            let _ = canvas.fill_rect(Rect::new(lx + 22, ly + 42, (lw - 44) as u32, 1));

            // Recessed dark cutout window showing reels & center meter
            let win_x = cx + 112;
            let win_y = cy + 78;
            let win_w = cw - 224;
            let win_h = 152;
            fill_rounded_rect_aa(canvas, win_x, win_y, win_w, win_h, 16, Color::RGB(14, 16, 22));
            draw_rounded_border(canvas, win_x, win_y, win_w, win_h, 16, Color::RGBA(15, 23, 42, 190));

            // Clip tape pancakes neatly inside the brushed silver cutout window
            canvas.set_clip_rect(Some(Rect::new(win_x + 4, win_y + 4, (win_w - 8) as u32, (win_h - 8) as u32)));
            draw_reel_6_spoke(
                canvas,
                left_rx,
                reel_y,
                left_tape_r,
                cassette_angle,
                true,
                Color::RGB(20, 23, 30),
            );
            draw_reel_6_spoke(
                canvas,
                right_rx,
                reel_y,
                right_tape_r,
                cassette_angle,
                true,
                Color::RGB(20, 23, 30),
            );
            canvas.set_clip_rect(Some(Rect::new(0, 0, WIN_W as u32, WIN_H as u32)));
        }
    }

    // Center Transparent Window (x = 412..612, y = 216..356)
    let wx = 412_i32;
    let wy = 216_i32;
    let ww = 200_i32;
    let wh = 140_i32;
    fill_rounded_rect_aa(canvas, wx, wy, ww, wh, 12, Color::RGBA(11, 13, 18, 224));
    draw_rounded_border(canvas, wx, wy, ww, wh, 12, Color::RGBA(255, 255, 255, 48));

    // Left & right white tape guide arcs "(  " and "  )"
    let arc_col = Color::RGBA(248, 250, 252, 165);
    canvas.set_draw_color(arc_col);
    for step in 0..=16 {
        let frac_y = f64::from(step) / 16.0;
        let py = wy + 16 + (f64::from(wh - 32) * frac_y).round() as i32;
        let bulge = ((frac_y * PI).sin() * 10.0).round() as i32;
        if step > 0 {
            let prev_f = f64::from(step - 1) / 16.0;
            let prev_py = wy + 16 + (f64::from(wh - 32) * prev_f).round() as i32;
            let prev_b = ((prev_f * PI).sin() * 10.0).round() as i32;
            draw_line_thick(canvas, wx + 22 - prev_b, prev_py, wx + 22 - bulge, py, 2);
            draw_line_thick(canvas, wx + ww - 22 + prev_b, prev_py, wx + ww - 22 + bulge, py, 2);
        }
    }

    // Horizontal ruler tick scale |····|····|····| (top & bottom of center window)
    let scale_x0 = wx + 32;
    let scale_x1 = wx + ww - 32;
    let ticks_n = 16;
    for i in 0..=ticks_n {
        let tx = scale_x0 + ((scale_x1 - scale_x0) * i) / ticks_n;
        let is_major = i % 4 == 0;
        let tick_h = if is_major { 9 } else { 4 };
        canvas.set_draw_color(if is_major {
            Color::RGBA(248, 250, 252, 150)
        } else {
            Color::RGBA(248, 250, 252, 72)
        });
        let _ = canvas.draw_line(Point::new(tx, wy + 12), Point::new(tx, wy + 12 + tick_h));
        let _ = canvas.draw_line(
            Point::new(tx, wy + wh - 12 - tick_h),
            Point::new(tx, wy + wh - 12),
        );
    }

    // Center horizontal baseline & fixed center needle line
    let mid_y = wy + wh / 2;
    let mid_x = wx + ww / 2;
    canvas.set_draw_color(Color::RGBA(255, 255, 255, 26));
    let _ = canvas.draw_line(Point::new(scale_x0, mid_y), Point::new(scale_x1, mid_y));

    // Real-time melody & spectrum-driven PCM waveform oscillating inside center window
    let wave_w = scale_x1 - scale_x0;
    let samples_len = daemon.waveform_64.len().min(64);
    if daemon.is_playing {
        let mut bass = 0.0_f32;
        let mut mid = 0.0_f32;
        let mut high = 0.0_f32;
        for (i, &b) in daemon.spectrum_64.iter().take(64).enumerate() {
            let v = f32::from(b) / 255.0;
            if (1..8).contains(&i) {
                bass += v;
            } else if (8..26).contains(&i) {
                mid += v;
            } else if i >= 26 {
                high += v;
            }
        }
        bass = (bass / 7.0).clamp(0.0, 1.0);
        mid = (mid / 18.0).clamp(0.0, 1.0);
        high = (high / 38.0).clamp(0.0, 1.0);
        let vu_rms = ((daemon.vu_left_db.max(daemon.vu_right_db) + 52.0) / 52.0).clamp(0.08, 1.0);
        let phase = (pos_ms as f32) * 0.0085;

        let mut prev_pt: Option<Point> = None;
        for px_step in 0..=48 {
            let t = f32::from(px_step as u16) / 48.0;
            // Local FFT band energy mapped symmetrically from center outward
            let sym = ((t - 0.5).abs() * 2.0).clamp(0.0, 1.0);
            let band_idx = ((sym * 42.0).round() as usize).min(63);
            let band_e = f32::from(daemon.spectrum_64.get(band_idx).copied().unwrap_or(0)) / 255.0;

            let raw_pcm = if samples_len >= 2 {
                let fidx = t * (samples_len - 1) as f32;
                let idx0 = (fidx.floor() as usize).min(samples_len - 1);
                let idx1 = (idx0 + 1).min(samples_len - 1);
                let frac_s = fidx - idx0 as f32;
                let s0 = f32::from(daemon.waveform_64.get(idx0).copied().unwrap_or(0)) / 127.0;
                let s1 = f32::from(daemon.waveform_64.get(idx1).copied().unwrap_or(0)) / 127.0;
                s0 + (s1 - s0) * frac_s
            } else {
                0.0
            };

            // Musical melody/beat synthesis driven by real FFT bands + VU + PCM polarity
            let low_wave = (t * std::f32::consts::TAU * 2.0 + phase * 0.8).sin() * (0.25 + bass * 0.95);
            let mid_wave = (t * std::f32::consts::TAU * 5.0 - phase * 1.4).sin() * (0.15 + mid * 1.05);
            let hi_wave = (t * std::f32::consts::TAU * 11.0 + phase * 2.3).cos() * (high * 0.75);
            let combined = (low_wave + mid_wave + hi_wave) * (0.45 + band_e * 0.85) * vu_rms
                + raw_pcm * 0.55;

            let edge_env = (t * std::f32::consts::PI).sin().powf(0.55);
            let amp = (combined * edge_env * 34.0).clamp(-38.0, 38.0).round() as i32;
            let wx_pt = scale_x0 + (wave_w * px_step) / 48;
            let pt = Point::new(wx_pt, mid_y - amp);
            if let Some(p) = prev_pt {
                canvas.set_draw_color(Color::RGB(56, 189, 248));
                draw_line_thick(canvas, p.x, p.y, pt.x, pt.y, 2);
            }
            prev_pt = Some(pt);
        }
    } else {
        canvas.set_draw_color(Color::RGBA(56, 189, 248, 120));
        draw_line_thick(canvas, scale_x0, mid_y, scale_x1, mid_y, 2);
    }

    // Fixed center vertical needle marker
    canvas.set_draw_color(Color::RGBA(230, 57, 70, 210));
    let _ = canvas.fill_rect(Rect::new(mid_x - 1, wy + 12, 2, (wh - 24) as u32));

    // Bottom cassette trapezoid capstan bridge + screws
    fill_rounded_rect_aa(canvas, cx + 160, cy + 276, cw - 320, 56, 10, Color::RGB(13, 15, 20));
    draw_rounded_border(canvas, cx + 160, cy + 276, cw - 320, 56, 10, Color::RGBA(255, 255, 255, 32));
    draw_filled_circle(canvas, cx + 286, cy + 306, 11, Color::RGB(24, 27, 34));
    draw_circle_outline(canvas, cx + 286, cy + 306, 11, Color::RGBA(255, 255, 255, 45));
    draw_filled_circle(canvas, cx + cw - 286, cy + 306, 11, Color::RGB(24, 27, 34));
    draw_circle_outline(canvas, cx + cw - 286, cy + 306, 11, Color::RGBA(255, 255, 255, 45));
    fill_rounded_rect_aa(canvas, cx + 356, cy + 298, 16, 16, 4, Color::RGB(24, 27, 34));
    fill_rounded_rect_aa(canvas, cx + cw - 372, cy + 298, 16, 16, 4, Color::RGB(24, 27, 34));

    draw_cassette_screw(canvas, cx + 18, cy + 18);
    draw_cassette_screw(canvas, cx + cw - 18, cy + 18);
    draw_cassette_screw(canvas, cx + 18, cy + ch - 18);
    draw_cassette_screw(canvas, cx + cw - 18, cy + ch - 18);

    // 4. Hi-Res & Quality Strip (y = 492..526, centered)
    let sr_str = if tr.sample_rate.is_multiple_of(1000) {
        format!("{}kHz", tr.sample_rate / 1000)
    } else {
        format!("{:.1}kHz", f64::from(tr.sample_rate) / 1000.0)
    };
    let kbps = if daemon.active_bitrate_kbps > 0 {
        daemon.active_bitrate_kbps
    } else {
        (u64::from(tr.sample_rate) * u64::from(tr.bit_depth.max(16)) * 2 / 1000) as u32
    };
    let qual_str = format!("{} | {} | {}bit | {}kbps", tr.codec, sr_str, tr.bit_depth, kbps);
    let qual_w = fonts.measure_width(FontFace::JetBrainsMono, 15.0, &qual_str) as i32;

    let is_hr = tr.bit_depth >= 24 || tr.sample_rate >= 96_000 || tr.is_hires;
    let badge_lbl = if is_hr { "HR" } else { "SQ" };
    let badge_col = if is_hr {
        Color::RGB(245, 158, 11) // Amber
    } else {
        Color::RGB(236, 72, 153) // Magenta-pink
    };
    let badge_w = 34_i32;
    let heart_w = 24_i32;
    let total_strip_w = qual_w + 14 + badge_w + 12 + heart_w;
    let strip_x = (WIN_W - total_strip_w) / 2;

    fonts.draw_text_centered_y(
        canvas,
        FontFace::JetBrainsMono,
        15,
        &qual_str,
        strip_x,
        492,
        32,
        Color::RGB(56, 189, 248),
    );

    let bx = strip_x + qual_w + 14;
    draw_rounded_border(canvas, bx, 496, badge_w, 24, 5, badge_col);
    fonts.draw_text_centered_xy(
        canvas,
        FontFace::JetBrainsMono,
        12,
        badge_lbl,
        bx,
        496,
        badge_w,
        24,
        badge_col,
    );

    let hx = bx + badge_w + 12;
    let hy = 496;
    let heart_icon = if tr.is_favorite { "heart_filled" } else { "heart_outline" };
    let heart_col = if tr.is_favorite {
        Color::RGB(255, 42, 60)
    } else {
        th.text_muted
    };
    if let Some(tex) = icons.icons_24.get_mut(heart_icon) {
        tex.set_color_mod(heart_col.r, heart_col.g, heart_col.b);
        tex.set_alpha_mod(heart_col.a);
        let _ = canvas.copy(tex, None, Some(Rect::new(hx, hy, 24, 24)));
    }
    let heart_rect = Rect::new(hx - 6, hy - 6, 36, 36);

    // 5. Three-Column Metadata Row (y = 548..584, width 860px centered at x = 82..942)
    let meta_y = 552;
    // Left: Artist
    draw_vector_artist(canvas, cx, meta_y + 2, th.text_muted);
    let art_fit = truncate_text_width(fonts, FontFace::InterRegular, 15, &tr.display_artist, 234);
    fonts.draw_text_centered_y(
        canvas,
        FontFace::InterRegular,
        15,
        &art_fit,
        cx + 24,
        meta_y,
        22,
        th.text_primary,
    );

    // Center: Album
    let alb_fit = truncate_text_width(fonts, FontFace::InterRegular, 15, &tr.album, 234);
    let alb_w = fonts.measure_width(FontFace::InterRegular, 15.0, &alb_fit) as i32;
    let alb_total = 24 + alb_w;
    let alb_x = (WIN_W - alb_total) / 2;
    draw_vector_album(canvas, alb_x, meta_y + 2, th.text_muted);
    fonts.draw_text_centered_y(
        canvas,
        FontFace::InterRegular,
        15,
        &alb_fit,
        alb_x + 24,
        meta_y,
        22,
        th.text_primary,
    );

    // Right: EQ Preset or AutoEQ profile
    let eq_lbl = daemon
        .active_autoeq
        .as_deref()
        .map_or_else(|| format!("EQ: {}", daemon.eq_preset.label()), str::to_string);
    let eq_fit = truncate_text_width(fonts, FontFace::InterRegular, 15, &eq_lbl, 234);
    let eq_w = fonts.measure_width(FontFace::InterRegular, 15.0, &eq_fit) as i32;
    let eq_x = cx + cw - eq_w;
    draw_vector_eq(canvas, eq_x - 24, meta_y + 2, th.text_muted);
    fonts.draw_text_centered_y(
        canvas,
        FontFace::InterRegular,
        15,
        &eq_fit,
        eq_x,
        meta_y,
        22,
        th.text_muted,
    );

    // 6. Bottom Progress Bar & Timestamps (y = 612..668, width 860px, x = 82..942)
    let row_y = 624;
    // Play/Pause indicator on left
    if daemon.is_playing {
        canvas.set_draw_color(th.text_primary);
        for dy in 0..=12_i32 {
            let span = 6 - (dy - 6).abs();
            let _ = canvas.draw_line(
                Point::new(cx + 2, row_y + 4 + dy),
                Point::new(cx + 2 + span * 2, row_y + 4 + dy),
            );
        }
    } else {
        canvas.set_draw_color(th.text_primary);
        let _ = canvas.fill_rect(Rect::new(cx + 2, row_y + 4, 4, 13));
        let _ = canvas.fill_rect(Rect::new(cx + 9, row_y + 4, 4, 13));
    }

    let elapsed_s = format_hhmmss(pos_ms);
    let el_w = fonts.measure_width(FontFace::JetBrainsMono, 20.0, &elapsed_s) as i32;
    fonts.draw_text_centered_y(
        canvas,
        FontFace::JetBrainsMono,
        20,
        &elapsed_s,
        cx + 22,
        row_y - 2,
        26,
        th.text_primary,
    );

    let dur_s = format_hhmmss(dur_ms);
    let dur_w = fonts.measure_width(FontFace::JetBrainsMono, 20.0, &dur_s) as i32;
    let dur_x = cx + cw - dur_w;
    fonts.draw_text_centered_y(
        canvas,
        FontFace::JetBrainsMono,
        20,
        &dur_s,
        dur_x,
        row_y - 2,
        26,
        th.text_muted,
    );

    let bar_x = cx + 22 + el_w + 20;
    let bar_right = dur_x - 20;
    let bar_w = (bar_right - bar_x).max(40);
    let bar_h = if seeking_active { 6 } else { 4 };
    let bar_y = row_y + 11 - bar_h / 2;
    fill_rounded_rect_aa(canvas, bar_x, bar_y, bar_w, bar_h, bar_h / 2, Color::RGB(46, 50, 62));

    let fill_w = ((f64::from(bar_w) * frac).round() as i32).clamp(0, bar_w);
    if fill_w > 0 {
        fill_rounded_rect_aa(canvas, bar_x, bar_y, fill_w, bar_h, bar_h / 2, Color::RGB(255, 42, 60));
    }
    // Vertical white indicator needle (3x14px)
    let needle_x = (bar_x + fill_w - 1).clamp(bar_x, bar_x + bar_w - 3);
    canvas.set_draw_color(Color::RGB(255, 255, 255));
    let _ = canvas.fill_rect(Rect::new(needle_x, row_y + 4, 3, 14));

    heart_rect
}
