use image::RgbaImage;
use sdl2::pixels::Color;
use sdl2::rect::Rect;
use sdl2::render::Canvas;
use sdl2::video::Window;

pub const BG_BASE: Color = Color::RGB(14, 15, 18); // #0E0F12
pub const BG_ELEVATED: Color = Color::RGB(22, 24, 29); // #16181D
pub const BG_CARD: Color = Color::RGB(30, 32, 40); // #1E2028
pub const TEXT_PRIMARY: Color = Color::RGB(248, 250, 252); // #F8FAFC
pub const TEXT_MUTED: Color = Color::RGBA(248, 250, 252, 168);
pub const TEXT_DIM: Color = Color::RGBA(255, 255, 255, 72);
pub const ACCENT_PURPLE: Color = Color::RGB(140, 122, 245); // Liner signature accent
pub const ACCENT_CYAN: Color = Color::RGB(56, 189, 248); // #38BDF8
pub const ACCENT_AMBER: Color = Color::RGB(217, 119, 6); // #D97706 Hi-Res Metal cassette
pub const PILL_BG: Color = Color::RGBA(255, 255, 255, 18); // 0.07
pub const TRACK_BG: Color = Color::RGBA(255, 255, 255, 36); // 0.14

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeId {
    Violet,
    DarkAmoled,
    FrutigerAero,
    Aurora,
    Retro,
}

impl ThemeId {
    pub const ALL: [Self; 5] = [
        Self::Violet,
        Self::DarkAmoled,
        Self::FrutigerAero,
        Self::Aurora,
        Self::Retro,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Violet => "Violet",
            Self::DarkAmoled => "Dark AMOLED",
            Self::FrutigerAero => "Frutiger Aero",
            Self::Aurora => "Aurora",
            Self::Retro => "Retro",
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Violet => Self::DarkAmoled,
            Self::DarkAmoled => Self::FrutigerAero,
            Self::FrutigerAero => Self::Aurora,
            Self::Aurora => Self::Retro,
            Self::Retro => Self::Violet,
        }
    }

    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Violet => Self::Retro,
            Self::DarkAmoled => Self::Violet,
            Self::FrutigerAero => Self::DarkAmoled,
            Self::Aurora => Self::FrutigerAero,
            Self::Retro => Self::Aurora,
        }
    }

    #[must_use]
    pub const fn colors(self) -> ThemeColors {
        match self {
            Self::Violet => ThemeColors {
                bg_base: Color::RGB(12, 13, 16),
                bg_elevated: Color::RGB(22, 23, 28),
                bg_card: Color::RGB(32, 34, 42),
                rail_bg: Color::RGBA(10, 10, 14, 224),
                mini_bg: Color::RGBA(18, 19, 24, 242),
                text_primary: Color::RGB(248, 250, 252),
                text_muted: Color::RGBA(248, 250, 252, 170),
                text_dim: Color::RGBA(255, 255, 255, 76),
                accent: Color::RGB(140, 122, 245),
                accent_secondary: Color::RGB(56, 189, 248),
                pill_bg: Color::RGBA(255, 255, 255, 20),
                row_select_bg: Color::RGBA(255, 255, 255, 18),
                track_bg: Color::RGBA(255, 255, 255, 38),
                border_subtle: Color::RGBA(255, 255, 255, 20),
                backdrop_tint: [30.0, 22.0, 56.0],
                is_glass: false,
            },
            Self::DarkAmoled => ThemeColors {
                bg_base: Color::RGB(0, 0, 0),
                bg_elevated: Color::RGB(10, 10, 12),
                bg_card: Color::RGB(18, 18, 22),
                rail_bg: Color::RGBA(0, 0, 0, 250),
                mini_bg: Color::RGBA(6, 6, 8, 250),
                text_primary: Color::RGB(255, 255, 255),
                text_muted: Color::RGBA(235, 240, 248, 165),
                text_dim: Color::RGBA(255, 255, 255, 68),
                accent: Color::RGB(168, 150, 255),
                accent_secondary: Color::RGB(34, 211, 238),
                pill_bg: Color::RGBA(255, 255, 255, 18),
                row_select_bg: Color::RGBA(255, 255, 255, 14),
                track_bg: Color::RGBA(255, 255, 255, 36),
                border_subtle: Color::RGBA(255, 255, 255, 24),
                backdrop_tint: [0.0, 0.0, 0.0],
                is_glass: false,
            },
            Self::FrutigerAero => ThemeColors {
                bg_base: Color::RGB(9, 44, 74),
                bg_elevated: Color::RGB(16, 64, 102),
                bg_card: Color::RGB(24, 86, 130),
                rail_bg: Color::RGBA(10, 48, 80, 220),
                mini_bg: Color::RGBA(14, 58, 94, 234),
                text_primary: Color::RGB(246, 253, 255),
                text_muted: Color::RGBA(224, 248, 255, 196),
                text_dim: Color::RGBA(224, 248, 255, 102),
                accent: Color::RGB(56, 218, 255),
                accent_secondary: Color::RGB(52, 211, 153),
                pill_bg: Color::RGBA(255, 255, 255, 36),
                row_select_bg: Color::RGBA(140, 235, 255, 38),
                track_bg: Color::RGBA(255, 255, 255, 58),
                border_subtle: Color::RGBA(205, 245, 255, 62),
                backdrop_tint: [14.0, 96.0, 148.0],
                is_glass: true,
            },
            Self::Aurora => ThemeColors {
                bg_base: Color::RGB(7, 13, 20),
                bg_elevated: Color::RGB(12, 22, 32),
                bg_card: Color::RGB(18, 34, 46),
                rail_bg: Color::RGBA(6, 11, 18, 225),
                mini_bg: Color::RGBA(10, 18, 28, 242),
                text_primary: Color::RGB(240, 253, 250),
                text_muted: Color::RGBA(204, 245, 238, 178),
                text_dim: Color::RGBA(200, 245, 238, 80),
                accent: Color::RGB(45, 212, 191),
                accent_secondary: Color::RGB(129, 140, 248),
                pill_bg: Color::RGBA(45, 212, 191, 26),
                row_select_bg: Color::RGBA(45, 212, 191, 24),
                track_bg: Color::RGBA(255, 255, 255, 42),
                border_subtle: Color::RGBA(45, 212, 191, 34),
                backdrop_tint: [14.0, 56.0, 52.0],
                is_glass: false,
            },
            Self::Retro => ThemeColors {
                bg_base: Color::RGB(20, 16, 13),
                bg_elevated: Color::RGB(30, 24, 19),
                bg_card: Color::RGB(44, 34, 26),
                rail_bg: Color::RGBA(15, 12, 10, 232),
                mini_bg: Color::RGBA(26, 20, 16, 244),
                text_primary: Color::RGB(254, 243, 199),
                text_muted: Color::RGBA(253, 230, 138, 172),
                text_dim: Color::RGBA(253, 230, 138, 82),
                accent: Color::RGB(245, 158, 11),
                accent_secondary: Color::RGB(251, 113, 133),
                pill_bg: Color::RGBA(251, 191, 36, 24),
                row_select_bg: Color::RGBA(245, 158, 11, 26),
                track_bg: Color::RGBA(253, 230, 138, 44),
                border_subtle: Color::RGBA(251, 191, 36, 36),
                backdrop_tint: [58.0, 36.0, 16.0],
                is_glass: false,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeColors {
    pub bg_base: Color,
    pub bg_elevated: Color,
    pub bg_card: Color,
    pub rail_bg: Color,
    pub mini_bg: Color,
    pub text_primary: Color,
    pub text_muted: Color,
    pub text_dim: Color,
    pub accent: Color,
    pub accent_secondary: Color,
    pub pill_bg: Color,
    pub row_select_bg: Color,
    pub track_bg: Color,
    pub border_subtle: Color,
    pub backdrop_tint: [f32; 3],
    pub is_glass: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricsBlurLevel {
    Soft,
    Deep,
    Ultra,
}

impl LyricsBlurLevel {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Soft => "Soft",
            Self::Deep => "Deep",
            Self::Ultra => "Ultra",
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Soft => Self::Deep,
            Self::Deep => Self::Ultra,
            Self::Ultra => Self::Soft,
        }
    }

    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Soft => Self::Ultra,
            Self::Deep => Self::Soft,
            Self::Ultra => Self::Deep,
        }
    }

    #[must_use]
    pub const fn sigma(self) -> f32 {
        match self {
            Self::Soft => 14.0,
            Self::Deep => 24.0,
            Self::Ultra => 38.0,
        }
    }

    #[must_use]
    pub const fn brightness(self) -> f32 {
        match self {
            Self::Soft => 0.44,
            Self::Deep => 0.34,
            Self::Ultra => 0.28,
        }
    }

    #[must_use]
    pub const fn scrim_alpha(self) -> u8 {
        match self {
            Self::Soft => 24,
            Self::Deep => 48,
            Self::Ultra => 76,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
}

impl Spring {
    #[must_use]
    pub const fn new(initial: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
        }
    }

    /// Critically damped spring (zeta = 1.0): smooth arrival, zero overshoot/bounce.
    pub fn step(&mut self, dt: f32, omega: f32) -> bool {
        let dt = dt.clamp(0.001, 0.05);
        let diff = self.value - self.target;
        if diff.abs() < 0.05 && self.velocity.abs() < 0.05 {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        let exp = (-omega * dt).exp();
        let temp = (self.velocity + omega * diff) * dt;
        self.velocity = (self.velocity - omega * temp) * exp;
        self.value = self.target + (diff + temp) * exp;
        true
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette3 {
    pub dark_muted: [f32; 3],
    pub deep_vibrant: [f32; 3],
    pub shadow_tone: [f32; 3],
}

impl Default for Palette3 {
    fn default() -> Self {
        Self {
            dark_muted: [28.0, 24.0, 44.0],
            deep_vibrant: [62.0, 42.0, 96.0],
            shadow_tone: [14.0, 15.0, 20.0],
        }
    }
}

impl Palette3 {
    pub fn lerp_toward(&mut self, target: Self, t: f32) {
        for i in 0..3 {
            self.dark_muted[i] += (target.dark_muted[i] - self.dark_muted[i]) * t;
            self.deep_vibrant[i] += (target.deep_vibrant[i] - self.deep_vibrant[i]) * t;
            self.shadow_tone[i] += (target.shadow_tone[i] - self.shadow_tone[i]) * t;
        }
    }

    /// Extract 3 low-saturation editorial tones from an image via 16x16 downscale.
    #[must_use]
    pub fn from_rgba(img: &RgbaImage) -> Self {
        let small = image::imageops::resize(img, 16, 16, image::imageops::FilterType::Triangle);
        let mut r_sum = 0_f32;
        let mut g_sum = 0_f32;
        let mut b_sum = 0_f32;
        let mut best_sat = -1.0_f32;
        let mut vib = [60.0_f32, 48.0, 92.0];
        let mut count = 0_f32;

        for px in small.pixels() {
            let r = f32::from(px[0]);
            let g = f32::from(px[1]);
            let b = f32::from(px[2]);
            r_sum += r;
            g_sum += g;
            b_sum += b;
            count += 1.0;

            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let sat = if max_c > 1.0 { (max_c - min_c) / max_c } else { 0.0 };
            // Prefer mid-bright vibrant pixels
            let lum = (r + g + b) / 3.0;
            let score = sat * (1.0 - ((lum - 135.0).abs() / 200.0).min(0.8));
            if score > best_sat {
                best_sat = score;
                vib = [r, g, b];
            }
        }

        let avg = [
            (r_sum / count.max(1.0)),
            (g_sum / count.max(1.0)),
            (b_sum / count.max(1.0)),
        ];

        // Restrain saturation to 14%-18% over #0C0D10 for night-friendly Liner look
        let clamp_tone = |c: [f32; 3], mix: f32| -> [f32; 3] {
            [
                12.0 + c[0] * mix,
                13.0 + c[1] * mix,
                16.0 + c[2] * mix,
            ]
        };

        Self {
            dark_muted: clamp_tone(avg, 0.24),
            deep_vibrant: clamp_tone(vib, 0.34),
            shadow_tone: clamp_tone(avg, 0.10),
        }
    }
}

/// Apply Signed Distance Field (SDF) anti-aliased rounded corners to an RGBA buffer.
pub fn apply_sdf_rounded_corners(buf: &mut [u8], w: u32, h: u32, radius: f32) {
    let fw = w as f32;
    let fh = h as f32;
    let half_w = fw * 0.5;
    let half_h = fh * 0.5;
    let bx = half_w - radius;
    let by = half_h - radius;

    for y in 0..h {
        let py = (y as f32 + 0.5 - half_h).abs();
        for x in 0..w {
            let px = (x as f32 + 0.5 - half_w).abs();
            let qx = (px - bx).max(0.0);
            let qy = (py - by).max(0.0);
            let dist = (qx * qx + qy * qy).sqrt() + (px - bx).max(py - by).min(0.0) - radius;
            let cov = (0.5 - dist).clamp(0.0, 1.0);
            let idx = ((y * w + x) * 4 + 3) as usize;
            if let Some(a) = buf.get_mut(idx) {
                *a = (f32::from(*a) * cov).round() as u8;
            }
        }
    }
}

#[inline]
fn bayer_dither(x: u32, y: u32) -> f32 {
    const M: [f32; 16] = [
        -0.46875, 0.03125, -0.34375, 0.15625, 0.28125, -0.21875, 0.40625, -0.09375, -0.28125,
        0.21875, -0.40625, 0.09375, 0.46875, -0.03125, 0.34375, -0.15625,
    ];
    M[(((y & 3) << 2) | (x & 3)) as usize]
}

/// Build an organic 256x192 mesh gradient RGBA buffer from Palette3 + ThemeId.
#[must_use]
pub fn build_backdrop_rgba(p: Palette3, theme: ThemeId, w: u32, h: u32) -> Vec<u8> {
    let tc = theme.colors();
    let tint = tc.backdrop_tint;
    let mut buf = vec![0_u8; (w * h * 4) as usize];
    for y in 0..h {
        let ny = y as f32 / h.max(1) as f32;
        for x in 0..w {
            let nx = x as f32 / w.max(1) as f32;

            // Radial lobe 1 (top-left vibrant)
            let d1 = ((nx - 0.24).powi(2) + (ny - 0.28).powi(2)).sqrt();
            let w1 = (1.0 - (d1 * 1.25).min(1.0)).powi(2);

            // Radial lobe 2 (bottom-right muted)
            let d2 = ((nx - 0.78).powi(2) + (ny - 0.72).powi(2)).sqrt();
            let w2 = (1.0 - (d2 * 1.15).min(1.0)).powi(2);

            let base_w = (1.0 - (w1 + w2) * 0.65).max(0.15);
            let norm = w1 + w2 + base_w;

            let mix = if theme == ThemeId::DarkAmoled { 0.25 } else { 0.55 };
            let mut r = ((p.deep_vibrant[0] * w1 + p.dark_muted[0] * w2 + p.shadow_tone[0] * base_w) / norm)
                * mix
                + tint[0] * (1.0 - mix);
            let mut g = ((p.deep_vibrant[1] * w1 + p.dark_muted[1] * w2 + p.shadow_tone[1] * base_w) / norm)
                * mix
                + tint[1] * (1.0 - mix);
            let mut b = ((p.deep_vibrant[2] * w1 + p.dark_muted[2] * w2 + p.shadow_tone[2] * base_w) / norm)
                * mix
                + tint[2] * (1.0 - mix);

            // Frutiger Aero glossy aqua wave sheen
            if theme == ThemeId::FrutigerAero {
                let wave = (1.0 - ((ny - 0.22 - (nx * 0.28).sin() * 0.08).abs() * 3.4).min(1.0)).powi(2);
                r += wave * 18.0;
                g += wave * 42.0;
                b += wave * 54.0;
            }

            let d = bayer_dither(x, y);
            let idx = ((y * w + x) * 4) as usize;
            if let Some(slice) = buf.get_mut(idx..idx + 4) {
                slice[0] = (r + d).clamp(0.0, 255.0) as u8;
                slice[1] = (g + d).clamp(0.0, 255.0) as u8;
                slice[2] = (b + d).clamp(0.0, 255.0) as u8;
                slice[3] = 255;
            }
        }
    }
    buf
}

/// Build a true Gaussian-blurred cover-art backdrop (Liner / Apple Music style)
/// with theme tint, Bayer dithering (zero gradient banding), and vignette.
#[must_use]
pub fn build_cover_blur_rgba(
    img: &RgbaImage,
    p: Palette3,
    theme: ThemeId,
    w: u32,
    h: u32,
    sigma: f32,
    brightness: f32,
) -> Vec<u8> {
    let (iw, ih) = (img.width(), img.height());
    let target_ratio = 4.0_f32 / 3.0;
    let src_ratio = iw as f32 / ih.max(1) as f32;
    let (cw, ch, cx, cy) = if src_ratio > target_ratio {
        let new_w = (ih as f32 * target_ratio).round() as u32;
        ((new_w).min(iw), ih, (iw.saturating_sub(new_w)) / 2, 0)
    } else {
        let new_h = (iw as f32 / target_ratio).round() as u32;
        (iw, new_h.min(ih), 0, (ih.saturating_sub(new_h)) / 2)
    };
    let cropped = image::imageops::crop_imm(img, cx, cy, cw.max(1), ch.max(1)).to_image();
    let small = image::imageops::resize(&cropped, w, h, image::imageops::FilterType::Triangle);
    let blurred = image::imageops::blur(&small, sigma);
    let tint = theme.colors().backdrop_tint;
    let base_floor = if theme == ThemeId::DarkAmoled {
        [0.0_f32, 0.0, 0.0]
    } else {
        [tint[0] * 0.28, tint[1] * 0.28, tint[2] * 0.28]
    };

    let mut out = vec![0_u8; (w * h * 4) as usize];
    for y in 0..h {
        let ny = y as f32 / h.max(1) as f32 - 0.5;
        for x in 0..w {
            let nx = x as f32 / w.max(1) as f32 - 0.5;
            let vig = (1.0 - (nx * nx + ny * ny) * 0.72).clamp(0.42, 1.0);
            let px = blurred.get_pixel(x, y);

            let d = bayer_dither(x, y);
            let r = (f32::from(px[0]) * 0.66 + p.dark_muted[0] * 0.18 + tint[0] * 0.16) * brightness * vig + base_floor[0] + d;
            let g = (f32::from(px[1]) * 0.66 + p.dark_muted[1] * 0.18 + tint[1] * 0.16) * brightness * vig + base_floor[1] + d;
            let b = (f32::from(px[2]) * 0.66 + p.dark_muted[2] * 0.18 + tint[2] * 0.16) * brightness * vig + base_floor[2] + d;

            let idx = ((y * w + x) * 4) as usize;
            if let Some(slice) = out.get_mut(idx..idx + 4) {
                slice[0] = r.clamp(0.0, 255.0) as u8;
                slice[1] = g.clamp(0.0, 255.0) as u8;
                slice[2] = b.clamp(0.0, 255.0) as u8;
                slice[3] = 255;
            }
        }
    }
    out
}

/// 3-pass separable StackBlur/box blur on a 64x64 RGBA buffer (zero per-frame CPU cost).
#[must_use]
pub fn build_orbital_blur_64_rgba(img: &RgbaImage, p: Palette3) -> (Vec<u8>, f32) {
    const SZ: usize = 64;
    let small = image::imageops::resize(img, SZ as u32, SZ as u32, image::imageops::FilterType::Triangle);
    let mut cur = vec![[0.0_f32; 3]; SZ * SZ];
    let mut lum_sum = 0.0_f32;

    for y in 0..SZ {
        for x in 0..SZ {
            let px = small.get_pixel(x as u32, y as u32);
            let r = f32::from(px[0]);
            let g = f32::from(px[1]);
            let b = f32::from(px[2]);
            lum_sum += (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
            if let Some(slot) = cur.get_mut(y * SZ + x) {
                *slot = [r, g, b];
            }
        }
    }
    let avg_lum = (lum_sum / (SZ * SZ) as f32).clamp(0.0, 1.0);

    // 3-pass separable blur (radius 7)
    let mut tmp = vec![[0.0_f32; 3]; SZ * SZ];
    let rad: isize = 7;
    let win = (rad * 2 + 1) as f32;

    for _ in 0..3 {
        // Horizontal pass
        for y in 0..SZ {
            for x in 0..SZ {
                let mut acc = [0.0_f32; 3];
                for dx in -rad..=rad {
                    let sx = (x as isize + dx).clamp(0, (SZ - 1) as isize) as usize;
                    let c = cur.get(y * SZ + sx).copied().unwrap_or([0.0; 3]);
                    acc[0] += c[0];
                    acc[1] += c[1];
                    acc[2] += c[2];
                }
                if let Some(slot) = tmp.get_mut(y * SZ + x) {
                    *slot = [acc[0] / win, acc[1] / win, acc[2] / win];
                }
            }
        }
        // Vertical pass
        for y in 0..SZ {
            for x in 0..SZ {
                let mut acc = [0.0_f32; 3];
                for dy in -rad..=rad {
                    let sy = (y as isize + dy).clamp(0, (SZ - 1) as isize) as usize;
                    let c = tmp.get(sy * SZ + x).copied().unwrap_or([0.0; 3]);
                    acc[0] += c[0];
                    acc[1] += c[1];
                    acc[2] += c[2];
                }
                if let Some(slot) = cur.get_mut(y * SZ + x) {
                    *slot = [acc[0] / win, acc[1] / win, acc[2] / win];
                }
            }
        }
    }

    let mut out = vec![0_u8; SZ * SZ * 4];
    for y in 0..SZ {
        for x in 0..SZ {
            let c = cur.get(y * SZ + x).copied().unwrap_or([0.0; 3]);
            // Rich color-mesh blend with vibrant palette anchor + Bayer dither
            let d = bayer_dither(x as u32, y as u32);
            let r = (c[0] * 0.82 + p.deep_vibrant[0] * 0.18 + d).clamp(0.0, 255.0) as u8;
            let g = (c[1] * 0.82 + p.deep_vibrant[1] * 0.18 + d).clamp(0.0, 255.0) as u8;
            let b = (c[2] * 0.82 + p.deep_vibrant[2] * 0.18 + d).clamp(0.0, 255.0) as u8;
            let idx = (y * SZ + x) * 4;
            if let Some(slice) = out.get_mut(idx..idx + 4) {
                slice[0] = r;
                slice[1] = g;
                slice[2] = b;
                slice[3] = 255;
            }
        }
    }
    (out, avg_lum)
}

/// Anti-aliased rounded rectangle with zero overlapping seams and smooth SDF corner coverage.
pub fn fill_rounded_rect_aa(
    canvas: &mut Canvas<Window>,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    r: i32,
    color: Color,
) {
    if w <= 0 || h <= 0 || color.a == 0 {
        return;
    }
    let r = r.min(w / 2).min(h / 2).max(0);
    if r == 0 {
        canvas.set_draw_color(color);
        let _ = canvas.fill_rect(Rect::new(x, y, w as u32, h as u32));
        return;
    }

    canvas.set_draw_color(color);
    // Non-overlapping interior strips
    if w > 2 * r {
        let _ = canvas.fill_rect(Rect::new(x + r, y, (w - 2 * r) as u32, h as u32));
    }
    if h > 2 * r {
        let _ = canvas.fill_rect(Rect::new(x, y + r, r as u32, (h - 2 * r) as u32));
        let _ = canvas.fill_rect(Rect::new(x + w - r, y + r, r as u32, (h - 2 * r) as u32));
    }

    // Smooth SDF anti-aliased corner quadrants
    let fr = r as f32;
    let base_a = f32::from(color.a);
    for dy in 0..r {
        let cy = fr - (dy as f32 + 0.5);
        for dx in 0..r {
            let cx = fr - (dx as f32 + 0.5);
            let dist = (cx * cx + cy * cy).sqrt() - fr;
            let cov = (0.5 - dist).clamp(0.0, 1.0);
            if cov <= 0.005 {
                continue;
            }
            let a = (base_a * cov).round() as u8;
            if a == 0 {
                continue;
            }
            if cov >= 0.995 {
                canvas.set_draw_color(color);
            } else {
                canvas.set_draw_color(Color::RGBA(color.r, color.g, color.b, a));
            }
            let _ = canvas.draw_point((x + dx, y + dy));
            let _ = canvas.draw_point((x + w - 1 - dx, y + dy));
            let _ = canvas.draw_point((x + dx, y + h - 1 - dy));
            let _ = canvas.draw_point((x + w - 1 - dx, y + h - 1 - dy));
        }
    }
}

/// Crisp 1px rounded rectangle border highlight (Liner / Frutiger Aero glass edge).
pub fn draw_rounded_border(
    canvas: &mut Canvas<Window>,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    r: i32,
    color: Color,
) {
    if w <= 2 || h <= 2 || color.a == 0 {
        return;
    }
    let r = r.min(w / 2).min(h / 2).max(0);
    canvas.set_draw_color(color);
    let _ = canvas.draw_line((x + r, y), (x + w - 1 - r, y));
    let _ = canvas.draw_line((x + r, y + h - 1), (x + w - 1 - r, y + h - 1));
    let _ = canvas.draw_line((x, y + r), (x, y + h - 1 - r));
    let _ = canvas.draw_line((x + w - 1, y + r), (x + w - 1, y + h - 1 - r));
    if r > 0 {
        let fr = r as f32 - 0.5;
        let base_a = f32::from(color.a);
        for dy in 0..r {
            let cy = r as f32 - (dy as f32 + 0.5);
            for dx in 0..r {
                let cx = r as f32 - (dx as f32 + 0.5);
                let dist = ((cx * cx + cy * cy).sqrt() - fr).abs();
                let cov = (0.75 - dist).clamp(0.0, 1.0);
                if cov <= 0.05 {
                    continue;
                }
                let a = (base_a * cov).round() as u8;
                canvas.set_draw_color(Color::RGBA(color.r, color.g, color.b, a));
                let _ = canvas.draw_point((x + dx, y + dy));
                let _ = canvas.draw_point((x + w - 1 - dx, y + dy));
                let _ = canvas.draw_point((x + dx, y + h - 1 - dy));
                let _ = canvas.draw_point((x + w - 1 - dx, y + h - 1 - dy));
            }
        }
    }
}

/// Build an ambient colored glow RGBA buffer (subtle radial halo behind album art).
#[must_use]
pub fn build_ambient_glow_rgba(p: Palette3, size: u32) -> Vec<u8> {
    let mut buf = vec![0_u8; (size * size * 4) as usize];
    let half = size as f32 * 0.5;
    let r = (p.deep_vibrant[0] * 1.5).clamp(40.0, 220.0) as u8;
    let g = (p.deep_vibrant[1] * 1.5).clamp(40.0, 220.0) as u8;
    let b = (p.deep_vibrant[2] * 1.5).clamp(40.0, 220.0) as u8;

    for y in 0..size {
        let dy = (y as f32 + 0.5 - half) / half;
        for x in 0..size {
            let dx = (x as f32 + 0.5 - half) / half;
            let dist = (dx * dx + dy * dy).sqrt().min(1.0);
            let alpha = ((1.0 - dist).powi(2) * 52.0) as u8; // ~0.20 max alpha
            let idx = ((y * size + x) * 4) as usize;
            if let Some(slice) = buf.get_mut(idx..idx + 4) {
                slice[0] = r;
                slice[1] = g;
                slice[2] = b;
                slice[3] = alpha;
            }
        }
    }
    buf
}
