use crate::theme::{
    apply_sdf_rounded_corners, build_ambient_glow_rgba, build_backdrop_rgba, build_cover_blur_rgba,
    build_orbital_blur_64_rgba, LyricsBlurLevel, Palette3, ThemeId,
};
use image::RgbaImage;
use lofty::picture::PictureType;
use lofty::prelude::TaggedFileExt;
use lofty::probe::Probe;
use sdl2::pixels::PixelFormatEnum;
use sdl2::render::{BlendMode, Texture, TextureCreator};
use sdl2::video::WindowContext;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct IconSet<'a> {
    pub icons_24: HashMap<String, Texture<'a>>,
    pub icons_32: HashMap<String, Texture<'a>>,
}

impl<'a> IconSet<'a> {
    pub fn load(assets_dir: &Path, creator: &'a TextureCreator<WindowContext>) -> Self {
        let mut icons_24 = HashMap::new();
        let mut icons_32 = HashMap::new();

        for (size_dir, map) in [("24", &mut icons_24), ("32", &mut icons_32)] {
            let dir = assets_dir.join("icons").join(size_dir);
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.extension().and_then(|e| e.to_str()) == Some("png") {
                        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                            if let Ok(tex) = load_png_texture(&p, creator) {
                                map.insert(stem.to_string(), tex);
                            }
                        }
                    }
                }
            }
        }

        Self { icons_24, icons_32 }
    }
}

fn load_png_texture<'a>(
    path: &Path,
    creator: &'a TextureCreator<WindowContext>,
) -> Result<Texture<'a>, String> {
    let img = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
    rgba_to_texture(&img, img.width(), img.height(), false, creator)
}

pub fn rgba_to_texture<'a>(
    rgba: &[u8],
    w: u32,
    h: u32,
    smooth_linear: bool,
    creator: &'a TextureCreator<WindowContext>,
) -> Result<Texture<'a>, String> {
    let _ = sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", if smooth_linear { "1" } else { "0" });
    let mut tex = creator
        .create_texture_streaming(PixelFormatEnum::ABGR8888, w, h)
        .map_err(|e| e.to_string())?;
    tex.set_blend_mode(BlendMode::Blend);
    tex.update(None, rgba, (w * 4) as usize)
        .map_err(|e| e.to_string())?;
    Ok(tex)
}

pub struct PreparedTrackAssets {
    pub track_id: u32,
    pub art_340_rgba: Option<Vec<u8>>,
    pub art_360_rgba: Option<Vec<u8>>,
    pub art_36_rgba: Option<Vec<u8>>,
    pub disc_full_380_rgba: Vec<u8>,
    pub disc_classic_380_rgba: Vec<u8>,
    pub disc_sheen_380_rgba: Vec<u8>,
    pub glow_rgba: Vec<u8>,
    pub backdrop_rgba: Vec<u8>,
    pub backdrop_full_rgba: Vec<u8>,
    pub orbital_64_rgba: Vec<u8>,
    pub avg_luminance: f32,
    pub palette: Palette3,
    pub raw_cover: Option<RgbaImage>,
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn cover_square_source(img: &RgbaImage, size: u32) -> RgbaImage {
    let (iw, ih) = (img.width(), img.height());
    let side = iw.min(ih).max(1);
    let cx = (iw.saturating_sub(side)) / 2;
    let cy = (ih.saturating_sub(side)) / 2;
    let cropped = image::imageops::crop_imm(img, cx, cy, side, side).to_image();
    image::imageops::resize(&cropped, size, size, image::imageops::FilterType::CatmullRom)
}

#[must_use]
pub fn build_full_bleed_vinyl_disc_380_rgba(src: &RgbaImage) -> Vec<u8> {
    const SZ: u32 = 380;
    let scaled = if src.width() == SZ && src.height() == SZ {
        src.clone()
    } else {
        cover_square_source(src, SZ)
    };
    let mut out = vec![0_u8; (SZ * SZ * 4) as usize];
    let center = 190.0_f32;

    for y in 0..SZ {
        let dy = y as f32 + 0.5 - center;
        for x in 0..SZ {
            let dx = x as f32 + 0.5 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let outer_a = 1.0 - smoothstep(184.5, 187.5, dist);
            let inner_a = smoothstep(15.25, 16.75, dist);
            let mask = outer_a * inner_a;
            if mask <= 0.002 {
                continue;
            }

            let px = scaled.get_pixel(x, y);
            let mut r = f32::from(px[0]);
            let mut g = f32::from(px[1]);
            let mut b = f32::from(px[2]);

            // Subtle concentric vinyl grooves (alpha 0.06..0.10) preserving original album fidelity
            if (35.0..=183.5).contains(&dist) {
                let g1 = (dist * 1.18).sin() * 0.5 + 0.5;
                let g2 = (dist * 0.41).cos() * 0.5 + 0.5;
                let groove_darken = 0.06 + 0.04 * g1 * g2;
                let mul = 1.0 - groove_darken;
                r *= mul;
                g *= mul;
                b *= mul;
            }

            // Brushed metallic hub ring (r = 16.0..34.0px) + crisp 1px bright rims
            if (15.25..=34.8).contains(&dist) {
                let hub_cov = (1.0 - smoothstep(33.2, 34.8, dist)) * smoothstep(15.25, 16.75, dist);
                let ang = dy.atan2(dx);
                let sheen = 0.88 + 0.12 * (ang * 2.0 + 0.6).cos();
                let ring_grain = 0.94 + 0.06 * (dist * 2.4).sin();
                let hub_v = 205.0 * sheen * ring_grain;
                let rim_outer = (1.0 - (dist - 34.0).abs() / 1.1).clamp(0.0, 1.0);
                let rim_inner = (1.0 - (dist - 16.3).abs() / 1.1).clamp(0.0, 1.0);
                let rim = rim_outer.max(rim_inner) * 0.52;
                let mix = hub_cov * 0.58;
                r = r * (1.0 - mix) + hub_v * mix + rim * 255.0;
                g = g * (1.0 - mix) + hub_v * mix + rim * 255.0;
                b = b * (1.0 - mix) + (hub_v + 6.0) * mix + rim * 255.0;
            }

            // Crisp dark outer bevel hairline
            if (184.0..=187.5).contains(&dist) {
                let bevel = (1.0 - (dist - 185.4).abs() / 1.4).clamp(0.0, 1.0);
                r += bevel * 24.0;
                g += bevel * 24.0;
                b += bevel * 26.0;
            }

            let idx = ((y * SZ + x) * 4) as usize;
            if let Some(slice) = out.get_mut(idx..idx + 4) {
                slice[0] = r.clamp(0.0, 255.0) as u8;
                slice[1] = g.clamp(0.0, 255.0) as u8;
                slice[2] = b.clamp(0.0, 255.0) as u8;
                slice[3] = (mask * 255.0).round() as u8;
            }
        }
    }
    out
}

#[must_use]
pub fn build_classic_vinyl_disc_380_rgba(src: &RgbaImage) -> Vec<u8> {
    const SZ: u32 = 380;
    const LABEL_SZ: u32 = 148;
    let label_img = cover_square_source(src, LABEL_SZ);
    let mut out = vec![0_u8; (SZ * SZ * 4) as usize];
    let center = 190.0_f32;
    let label_half = LABEL_SZ as f32 * 0.5;

    for y in 0..SZ {
        let dy = y as f32 + 0.5 - center;
        for x in 0..SZ {
            let dx = x as f32 + 0.5 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let outer_a = 1.0 - smoothstep(184.5, 187.5, dist);
            let inner_a = smoothstep(15.25, 16.75, dist);
            let mask = outer_a * inner_a;
            if mask <= 0.002 {
                continue;
            }

            // Deep glossy charcoal vinyl base with finely etched concentric grooves
            let g1 = (dist * 1.45).sin() * 0.5 + 0.5;
            let g2 = (dist * 0.32).cos() * 0.5 + 0.5;
            let runout_band = if (73.5..=82.5).contains(&dist) { 5.5 } else { 0.0 };
            let track_gap = if ((dist - 96.0).abs() < 1.2) || ((dist - 134.0).abs() < 1.2) {
                4.5
            } else {
                0.0
            };
            let v_tone = 15.0 + g1 * 5.0 + g2 * 3.0 + runout_band + track_gap;
            let mut r = v_tone;
            let mut g = v_tone + 1.0;
            let mut b = v_tone + 4.0;

            // Circular center album label (r <= 72.0px)
            if dist <= 73.2 {
                let lbl_cov = 1.0 - smoothstep(70.8, 73.2, dist);
                let lx = ((dx + label_half).floor() as i32).clamp(0, (LABEL_SZ - 1) as i32) as u32;
                let ly = ((dy + label_half).floor() as i32).clamp(0, (LABEL_SZ - 1) as i32) as u32;
                let lp = label_img.get_pixel(lx, ly);
                r = r * (1.0 - lbl_cov) + f32::from(lp[0]) * lbl_cov;
                g = g * (1.0 - lbl_cov) + f32::from(lp[1]) * lbl_cov;
                b = b * (1.0 - lbl_cov) + f32::from(lp[2]) * lbl_cov;
            }

            // Brushed metallic hub ring around spindle hole (r = 16..27px)
            if (15.25..=28.0).contains(&dist) {
                let hub_cov = (1.0 - smoothstep(26.2, 27.8, dist)) * smoothstep(15.25, 16.75, dist);
                let ang = dy.atan2(dx);
                let sheen = 0.88 + 0.12 * (ang * 2.0 + 0.6).cos();
                let hub_v = 198.0 * sheen;
                let rim = (1.0 - (dist - 27.0).abs() / 1.0).clamp(0.0, 1.0) * 0.45;
                let mix = hub_cov * 0.65;
                r = r * (1.0 - mix) + hub_v * mix + rim * 255.0;
                g = g * (1.0 - mix) + hub_v * mix + rim * 255.0;
                b = b * (1.0 - mix) + (hub_v + 6.0) * mix + rim * 255.0;
            }

            // Outer vinyl rim sheen
            if (183.8..=187.5).contains(&dist) {
                let bevel = (1.0 - (dist - 185.2).abs() / 1.5).clamp(0.0, 1.0);
                r += bevel * 28.0;
                g += bevel * 29.0;
                b += bevel * 34.0;
            }

            let idx = ((y * SZ + x) * 4) as usize;
            if let Some(slice) = out.get_mut(idx..idx + 4) {
                slice[0] = r.clamp(0.0, 255.0) as u8;
                slice[1] = g.clamp(0.0, 255.0) as u8;
                slice[2] = b.clamp(0.0, 255.0) as u8;
                slice[3] = (mask * 255.0).round() as u8;
            }
        }
    }
    out
}

#[must_use]
pub fn build_disc_sheen_380_rgba() -> Vec<u8> {
    const SZ: u32 = 380;
    let mut out = vec![0_u8; (SZ * SZ * 4) as usize];
    let center = 190.0_f32;

    for y in 0..SZ {
        let dy = y as f32 + 0.5 - center;
        for x in 0..SZ {
            let dx = x as f32 + 0.5 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let outer_a = 1.0 - smoothstep(184.5, 187.5, dist);
            let inner_a = smoothstep(16.0, 20.0, dist);
            let mask = outer_a * inner_a;
            if mask <= 0.002 {
                continue;
            }

            let ang = dy.atan2(dx);
            // Fixed diagonal studio bow-tie specular sheen at -42 degrees
            let lobe = ((ang + 0.73) * 2.0).cos().max(0.0).powi(5);
            let radial = smoothstep(32.0, 72.0, dist) * (1.0 - smoothstep(168.0, 186.0, dist) * 0.45);
            let alpha = (lobe * radial * 0.17 * mask).clamp(0.0, 0.20);
            if alpha <= 0.002 {
                continue;
            }

            let idx = ((y * SZ + x) * 4) as usize;
            if let Some(slice) = out.get_mut(idx..idx + 4) {
                slice[0] = 248;
                slice[1] = 250;
                slice[2] = 255;
                slice[3] = (alpha * 255.0).round() as u8;
            }
        }
    }
    out
}

fn fallback_disc_source_from_palette(palette: Palette3, theme: ThemeId) -> RgbaImage {
    let raw = build_backdrop_rgba(palette, theme, 380, 380);
    RgbaImage::from_raw(380, 380, raw).unwrap_or_else(|| RgbaImage::new(380, 380))
}

/// CPU-only track asset preparation safe to run on a background worker thread.
/// Performs cover decoding, resizing, SDF corner masking, circular disc generation, blur generation,
/// and palette extraction without touching SDL2 textures.
pub fn prepare_track_assets_cpu(
    track_id: u32,
    audio_path: &str,
    theme: ThemeId,
    blur_level: LyricsBlurLevel,
) -> PreparedTrackAssets {
    let img_opt = extract_cover_image(Path::new(audio_path));
    let palette = img_opt
        .as_ref()
        .map_or_else(Palette3::default, Palette3::from_rgba);

    let disc_sheen_380_rgba = build_disc_sheen_380_rgba();

    let (
        art_340_rgba,
        art_360_rgba,
        art_36_rgba,
        disc_full_380_rgba,
        disc_classic_380_rgba,
        backdrop_rgba,
        backdrop_full_rgba,
        orbital_64_rgba,
        avg_luminance,
    ) = if let Some(img) = &img_opt {
        let mut b340 = cover_square_source(img, 340).into_raw();
        apply_sdf_rounded_corners(&mut b340, 340, 340, 14.0);

        let mut b360 = cover_square_source(img, 360).into_raw();
        apply_sdf_rounded_corners(&mut b360, 360, 360, 16.0);

        let mut b36 = cover_square_source(img, 36).into_raw();
        apply_sdf_rounded_corners(&mut b36, 36, 36, 6.0);

        let disc_full = build_full_bleed_vinyl_disc_380_rgba(img);
        let disc_classic = build_classic_vinyl_disc_380_rgba(img);

        let bd_rgba = build_cover_blur_rgba(img, palette, theme, 256, 192, 20.0, 0.42);
        let bd_full_rgba = build_cover_blur_rgba(
            img,
            palette,
            theme,
            256,
            192,
            blur_level.sigma() * 1.35,
            blur_level.brightness(),
        );
        let (orb_rgba, avg_lum) = build_orbital_blur_64_rgba(img, palette);

        (
            Some(b340),
            Some(b360),
            Some(b36),
            disc_full,
            disc_classic,
            bd_rgba,
            bd_full_rgba,
            orb_rgba,
            avg_lum,
        )
    } else {
        let fb = fallback_disc_source_from_palette(palette, theme);
        let disc_full = build_full_bleed_vinyl_disc_380_rgba(&fb);
        let disc_classic = build_classic_vinyl_disc_380_rgba(&fb);
        let bd_rgba = build_backdrop_rgba(palette, theme, 256, 192);
        let bd_full_rgba = bd_rgba.clone();
        let orb_rgba = build_backdrop_rgba(palette, theme, 64, 64);
        (
            None,
            None,
            None,
            disc_full,
            disc_classic,
            bd_rgba,
            bd_full_rgba,
            orb_rgba,
            0.18,
        )
    };

    let glow_rgba = build_ambient_glow_rgba(palette, 256);

    PreparedTrackAssets {
        track_id,
        art_340_rgba,
        art_360_rgba,
        art_36_rgba,
        disc_full_380_rgba,
        disc_classic_380_rgba,
        disc_sheen_380_rgba,
        glow_rgba,
        backdrop_rgba,
        backdrop_full_rgba,
        orbital_64_rgba,
        avg_luminance,
        palette,
        raw_cover: img_opt,
    }
}

pub struct CoverArtBundle<'a> {
    pub track_id: u32,
    pub art_340: Option<Texture<'a>>,
    pub art_360: Option<Texture<'a>>,
    pub art_36: Option<Texture<'a>>,
    pub disc_full_380: Texture<'a>,
    pub disc_classic_380: Texture<'a>,
    pub disc_sheen_380: Texture<'a>,
    pub glow: Texture<'a>,
    pub backdrop: Texture<'a>,
    pub backdrop_full: Texture<'a>,
    pub orbital_64: Texture<'a>,
    pub avg_luminance: f32,
    pub palette: Palette3,
    pub raw_cover: Option<RgbaImage>,
}

impl<'a> CoverArtBundle<'a> {
    pub fn empty(
        theme: ThemeId,
        creator: &'a TextureCreator<WindowContext>,
    ) -> Result<Self, String> {
        let palette = Palette3::default();
        let fb = fallback_disc_source_from_palette(palette, theme);
        let disc_full_380 =
            rgba_to_texture(&build_full_bleed_vinyl_disc_380_rgba(&fb), 380, 380, true, creator)?;
        let disc_classic_380 =
            rgba_to_texture(&build_classic_vinyl_disc_380_rgba(&fb), 380, 380, true, creator)?;
        let disc_sheen_380 =
            rgba_to_texture(&build_disc_sheen_380_rgba(), 380, 380, true, creator)?;
        let bd_rgba = build_backdrop_rgba(palette, theme, 256, 192);
        let backdrop = rgba_to_texture(&bd_rgba, 256, 192, true, creator)?;
        let backdrop_full = rgba_to_texture(&bd_rgba, 256, 192, true, creator)?;
        let orb_rgba = build_backdrop_rgba(palette, theme, 64, 64);
        let _ = sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "1");
        let orbital_64 = rgba_to_texture(&orb_rgba, 64, 64, true, creator)?;
        let gl_rgba = build_ambient_glow_rgba(palette, 256);
        let glow = rgba_to_texture(&gl_rgba, 256, 256, true, creator)?;

        Ok(Self {
            track_id: 0,
            art_340: None,
            art_360: None,
            art_36: None,
            disc_full_380,
            disc_classic_380,
            disc_sheen_380,
            glow,
            backdrop,
            backdrop_full,
            orbital_64,
            avg_luminance: 0.18,
            palette,
            raw_cover: None,
        })
    }

    pub fn from_prepared(
        prep: PreparedTrackAssets,
        creator: &'a TextureCreator<WindowContext>,
    ) -> Result<Self, String> {
        let art_340 = prep
            .art_340_rgba
            .as_deref()
            .map(|b| rgba_to_texture(b, 340, 340, true, creator))
            .transpose()?;
        let art_360 = prep
            .art_360_rgba
            .as_deref()
            .map(|b| rgba_to_texture(b, 360, 360, true, creator))
            .transpose()?;
        let art_36 = prep
            .art_36_rgba
            .as_deref()
            .map(|b| rgba_to_texture(b, 36, 36, true, creator))
            .transpose()?;
        let disc_full_380 = rgba_to_texture(&prep.disc_full_380_rgba, 380, 380, true, creator)?;
        let disc_classic_380 =
            rgba_to_texture(&prep.disc_classic_380_rgba, 380, 380, true, creator)?;
        let disc_sheen_380 = rgba_to_texture(&prep.disc_sheen_380_rgba, 380, 380, true, creator)?;
        let backdrop = rgba_to_texture(&prep.backdrop_rgba, 256, 192, true, creator)?;
        let backdrop_full = rgba_to_texture(&prep.backdrop_full_rgba, 256, 192, true, creator)?;
        let _ = sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "1");
        let orbital_64 = rgba_to_texture(&prep.orbital_64_rgba, 64, 64, true, creator)?;
        let glow = rgba_to_texture(&prep.glow_rgba, 256, 256, true, creator)?;

        Ok(Self {
            track_id: prep.track_id,
            art_340,
            art_360,
            art_36,
            disc_full_380,
            disc_classic_380,
            disc_sheen_380,
            glow,
            backdrop,
            backdrop_full,
            orbital_64,
            avg_luminance: prep.avg_luminance,
            palette: prep.palette,
            raw_cover: prep.raw_cover,
        })
    }

    pub fn rebuild_backdrops(
        &mut self,
        theme: ThemeId,
        blur_level: LyricsBlurLevel,
        creator: &'a TextureCreator<WindowContext>,
    ) {
        if let Some(img) = &self.raw_cover {
            let bd_rgba = build_cover_blur_rgba(img, self.palette, theme, 256, 192, 20.0, 0.42);
            if let Ok(bd) = rgba_to_texture(&bd_rgba, 256, 192, true, creator) {
                self.backdrop = bd;
            }
            let bd_full_rgba = build_cover_blur_rgba(
                img,
                self.palette,
                theme,
                256,
                192,
                blur_level.sigma() * 1.35,
                blur_level.brightness(),
            );
            if let Ok(bd_full) = rgba_to_texture(&bd_full_rgba, 256, 192, true, creator) {
                self.backdrop_full = bd_full;
            }
        } else {
            let bd_rgba = build_backdrop_rgba(self.palette, theme, 256, 192);
            if let Ok(bd) = rgba_to_texture(&bd_rgba, 256, 192, true, creator) {
                self.backdrop = bd;
            }
            if let Ok(bd_full) = rgba_to_texture(&bd_rgba, 256, 192, true, creator) {
                self.backdrop_full = bd_full;
            }
        }
    }
}

fn extract_cover_image(audio_path: &Path) -> Option<RgbaImage> {
    if let Ok(tagged) = Probe::open(audio_path).and_then(lofty::probe::Probe::read) {
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            let pic = tag
                .pictures()
                .iter()
                .find(|p| p.pic_type() == PictureType::CoverFront)
                .or_else(|| tag.pictures().first());
            if let Some(p) = pic {
                if let Ok(dyn_img) = image::load_from_memory(p.data()) {
                    return Some(dyn_img.to_rgba8());
                }
            }
        }
    }

    let parent = audio_path.parent()?;
    if let Ok(entries) = std::fs::read_dir(parent) {
        let mut best: Option<(usize, PathBuf)> = None;
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if fname.starts_with('.') {
                continue;
            }
            let Some(ext) = p.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            let ext_lower = ext.to_ascii_lowercase();
            if !matches!(ext_lower.as_str(), "jpg" | "jpeg" | "png" | "webp") {
                continue;
            }
            let stem_lower = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let rank = match stem_lower.as_str() {
                "cover" | "folder" => 0,
                "front" | "album" | "artwork" | "coverart" => 1,
                _ => 2,
            };
            if best.as_ref().is_none_or(|(r, _)| rank < *r) {
                best = Some((rank, p));
            }
        }
        if let Some((_, p)) = best {
            if let Ok(dyn_img) = image::open(&p) {
                return Some(dyn_img.to_rgba8());
            }
        }
    }
    None
}
