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
    pub art_36_rgba: Option<Vec<u8>>,
    pub glow_rgba: Vec<u8>,
    pub backdrop_rgba: Vec<u8>,
    pub backdrop_full_rgba: Vec<u8>,
    pub orbital_64_rgba: Vec<u8>,
    pub avg_luminance: f32,
    pub palette: Palette3,
    pub raw_cover: Option<RgbaImage>,
}

/// CPU-only track asset preparation safe to run on a background worker thread.
/// Performs cover decoding, resizing, SDF corner masking, blur generation, and palette extraction
/// without touching SDL2 textures.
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

    let (art_340_rgba, art_36_rgba, backdrop_rgba, backdrop_full_rgba, orbital_64_rgba, avg_luminance) =
        if let Some(img) = &img_opt {
            let mut r340 = image::imageops::resize(
                img,
                340,
                340,
                image::imageops::FilterType::CatmullRom,
            );
            let mut b340 = r340.as_mut().to_vec();
            apply_sdf_rounded_corners(&mut b340, 340, 340, 14.0);

            let mut r36 =
                image::imageops::resize(img, 36, 36, image::imageops::FilterType::Triangle);
            let mut b36 = r36.as_mut().to_vec();
            apply_sdf_rounded_corners(&mut b36, 36, 36, 6.0);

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
                Some(b36),
                bd_rgba,
                bd_full_rgba,
                orb_rgba,
                avg_lum,
            )
        } else {
            let bd_rgba = build_backdrop_rgba(palette, theme, 256, 192);
            let bd_full_rgba = bd_rgba.clone();
            let orb_rgba = build_backdrop_rgba(palette, theme, 64, 64);
            (None, None, bd_rgba, bd_full_rgba, orb_rgba, 0.18)
        };

    let glow_rgba = build_ambient_glow_rgba(palette, 256);

    PreparedTrackAssets {
        track_id,
        art_340_rgba,
        art_36_rgba,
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
    pub art_36: Option<Texture<'a>>,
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
            art_36: None,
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
        let art_36 = prep
            .art_36_rgba
            .as_deref()
            .map(|b| rgba_to_texture(b, 36, 36, true, creator))
            .transpose()?;
        let backdrop = rgba_to_texture(&prep.backdrop_rgba, 256, 192, true, creator)?;
        let backdrop_full = rgba_to_texture(&prep.backdrop_full_rgba, 256, 192, true, creator)?;
        let _ = sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "1");
        let orbital_64 = rgba_to_texture(&prep.orbital_64_rgba, 64, 64, true, creator)?;
        let glow = rgba_to_texture(&prep.glow_rgba, 256, 256, true, creator)?;

        Ok(Self {
            track_id: prep.track_id,
            art_340,
            art_36,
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
