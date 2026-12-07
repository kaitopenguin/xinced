use sdl2::pixels::PixelFormatEnum;
use sdl2::rect::Rect;
use sdl2::render::{BlendMode, Canvas, Texture, TextureCreator};
use sdl2::video::{Window, WindowContext};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use fontdue::{Font, FontSettings};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontFace {
    InterRegular,
    InterSemiBold,
    InterBold,
    JetBrainsMono,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct TextCacheKey {
    face: FontFace,
    size_px: u16,
    text: String,
}

pub struct CachedText<'a> {
    pub texture: Texture<'a>,
    pub width: u32,
    pub height: u32,
}

pub struct FontEngine<'a> {
    regular: Font,
    semibold: Font,
    bold: Font,
    mono: Font,
    creator: &'a TextureCreator<WindowContext>,
    cache: HashMap<TextCacheKey, CachedText<'a>>,
    lru_order: Vec<TextCacheKey>,
    max_entries: usize,
}

impl<'a> FontEngine<'a> {
    pub fn load(
        fonts_dir: &Path,
        creator: &'a TextureCreator<WindowContext>,
    ) -> Result<Self, String> {
        let settings = FontSettings {
            collection_index: 0,
            scale: 64.0,
            load_substitutions: true,
        };
        let load_font = |name: &str| -> Result<Font, String> {
            let path = fonts_dir.join(name);
            let bytes = fs::read(&path)
                .map_err(|e| format!("failed to read font {}: {e}", path.display()))?;
            Font::from_bytes(bytes, settings)
                .map_err(|e| format!("failed to parse font {name}: {e}"))
        };

        Ok(Self {
            regular: load_font("Inter-Regular.ttf")?,
            semibold: load_font("Inter-SemiBold.ttf")?,
            bold: load_font("Inter-Bold.ttf")?,
            mono: load_font("JetBrainsMono-Medium.ttf")?,
            creator,
            cache: HashMap::with_capacity(512),
            lru_order: Vec::with_capacity(512),
            max_entries: 480,
        })
    }

    const fn font_for(&self, face: FontFace) -> &Font {
        match face {
            FontFace::InterRegular => &self.regular,
            FontFace::InterSemiBold => &self.semibold,
            FontFace::InterBold => &self.bold,
            FontFace::JetBrainsMono => &self.mono,
        }
    }

    #[must_use]
    pub fn measure_width(&self, face: FontFace, size_px: f32, text: &str) -> u32 {
        let font = self.font_for(face);
        let mut total_w = 0.0_f32;
        let mut min_x = 0.0_f32;
        let mut max_x = 0.0_f32;
        let mut prev: Option<char> = None;
        for ch in text.chars() {
            if let Some(p) = prev {
                if let Some(kern) = font.horizontal_kern(p, ch, size_px) {
                    total_w += kern;
                }
            }
            let metrics = font.metrics(ch, size_px);
            let gx = total_w + metrics.xmin as f32;
            min_x = min_x.min(gx);
            max_x = max_x.max(gx + metrics.width as f32);
            total_w += metrics.advance_width;
            max_x = max_x.max(total_w);
            prev = Some(ch);
        }
        let left_shift = (-min_x).ceil().max(0.0);
        ((max_x + left_shift).ceil() as u32 + 1).max(1)
    }

    #[must_use]
    pub fn visual_center_offset(&self, face: FontFace, size_px: u16) -> f32 {
        let sz = f32::from(size_px);
        let font = self.font_for(face);
        let ascent = font
            .horizontal_line_metrics(sz)
            .map_or(sz * 0.82, |m| m.ascent);
        let cap_h = font.metrics('H', sz).height as f32;
        let cap = if cap_h > 1.0 { cap_h } else { sz * 0.72 };
        let pad_top = 4.0_f32;
        let baseline = ascent + pad_top;
        baseline - cap * 0.5
    }

    pub fn draw_text_centered_y(
        &mut self,
        canvas: &mut Canvas<Window>,
        face: FontFace,
        size_px: u16,
        text: &str,
        x: i32,
        box_y: i32,
        box_h: i32,
        color: sdl2::pixels::Color,
    ) -> u32 {
        let vis_center = self.visual_center_offset(face, size_px);
        let draw_y = box_y + (box_h as f32 * 0.5 - vis_center).round() as i32;
        self.draw_text(canvas, face, size_px, text, x, draw_y, color)
    }

    pub fn draw_text(
        &mut self,
        canvas: &mut Canvas<Window>,
        face: FontFace,
        size_px: u16,
        text: &str,
        x: i32,
        y: i32,
        color: sdl2::pixels::Color,
    ) -> u32 {
        if text.is_empty() {
            return 0;
        }
        let key = TextCacheKey {
            face,
            size_px,
            text: text.to_string(),
        };

        if !self.cache.contains_key(&key) {
            if self.lru_order.len() >= self.max_entries {
                if let Some(oldest) = self.lru_order.first().cloned() {
                    self.lru_order.remove(0);
                    self.cache.remove(&oldest);
                }
            }
            if let Ok(ct) = self.rasterize_line(face, f32::from(size_px), text) {
                self.lru_order.push(key.clone());
                self.cache.insert(key.clone(), ct);
            }
        }

        if let Some(ct) = self.cache.get_mut(&key) {
            ct.texture.set_color_mod(color.r, color.g, color.b);
            ct.texture.set_alpha_mod(color.a);
            let _ = canvas.copy(
                &ct.texture,
                None,
                Some(Rect::new(x, y, ct.width, ct.height)),
            );
            return ct.width;
        }
        0
    }

    /// Draws a cached text line with scaling and vertical lift, preserving Vietnamese diacritics.
    pub fn draw_text_scaled(
        &mut self,
        canvas: &mut Canvas<Window>,
        face: FontFace,
        size_px: u16,
        text: &str,
        x: i32,
        y: i32,
        scale: f32,
        y_lift: i32,
        color: sdl2::pixels::Color,
    ) -> u32 {
        if text.is_empty() {
            return 0;
        }
        let key = TextCacheKey {
            face,
            size_px,
            text: text.to_string(),
        };

        if !self.cache.contains_key(&key) {
            if self.lru_order.len() >= self.max_entries {
                if let Some(oldest) = self.lru_order.first().cloned() {
                    self.lru_order.remove(0);
                    self.cache.remove(&oldest);
                }
            }
            if let Ok(ct) = self.rasterize_line(face, f32::from(size_px), text) {
                self.lru_order.push(key.clone());
                self.cache.insert(key.clone(), ct);
            }
        }

        if let Some(ct) = self.cache.get_mut(&key) {
            let sw = ((ct.width as f32) * scale).round().max(1.0) as u32;
            let sh = ((ct.height as f32) * scale).round().max(1.0) as u32;
            let dx = x - ((sw as i32 - ct.width as i32) / 2);
            let dy = y + y_lift - ((sh as i32 - ct.height as i32) / 2);
            ct.texture.set_color_mod(color.r, color.g, color.b);
            ct.texture.set_alpha_mod(color.a);
            let _ = canvas.copy(&ct.texture, None, Some(Rect::new(dx, dy, sw, sh)));
            return ct.width;
        }
        0
    }

    /// Spicy Lyrics Word Sweep + Pop: draws a single word with `1.04x` scale, `-2px` Y lift,
    /// soft glow, and intra-word left-to-right clip-rect sweep (`sweep_frac` in 0.0..=1.0).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_word_pop(
        &mut self,
        canvas: &mut Canvas<Window>,
        face: FontFace,
        size_px: u16,
        word: &str,
        x: i32,
        y: i32,
        scale: f32,
        y_lift: i32,
        sweep_frac: f32,
        unsung_alpha: u8,
        bright_alpha: u8,
        glow_alpha: u8,
    ) -> u32 {
        if word.is_empty() {
            return 0;
        }
        let key = TextCacheKey {
            face,
            size_px,
            text: word.to_string(),
        };

        if !self.cache.contains_key(&key) {
            if self.lru_order.len() >= self.max_entries {
                if let Some(oldest) = self.lru_order.first().cloned() {
                    self.lru_order.remove(0);
                    self.cache.remove(&oldest);
                }
            }
            if let Ok(ct) = self.rasterize_line(face, f32::from(size_px), word) {
                self.lru_order.push(key.clone());
                self.cache.insert(key.clone(), ct);
            }
        }

        if let Some(ct) = self.cache.get_mut(&key) {
            let sw = ((ct.width as f32) * scale).round().max(1.0) as u32;
            let sh = ((ct.height as f32) * scale).round().max(1.0) as u32;
            let dx = x - ((sw as i32 - ct.width as i32) / 2);
            let dy = y + y_lift - ((sh as i32 - ct.height as i32) / 2);

            if glow_alpha > 0 {
                let gw = ((ct.width as f32) * (scale + 0.03)).round().max(1.0) as u32;
                let gh = ((ct.height as f32) * (scale + 0.03)).round().max(1.0) as u32;
                let gx = x - ((gw as i32 - ct.width as i32) / 2);
                let gy = y + y_lift - ((gh as i32 - ct.height as i32) / 2);
                ct.texture.set_color_mod(255, 255, 255);
                ct.texture.set_alpha_mod(glow_alpha);
                let _ = canvas.copy(&ct.texture, None, Some(Rect::new(gx, gy, gw, gh)));
            }

            let frac = sweep_frac.clamp(0.0, 1.0);
            if frac < 0.999 {
                ct.texture.set_color_mod(255, 255, 255);
                ct.texture.set_alpha_mod(unsung_alpha);
                let _ = canvas.copy(&ct.texture, None, Some(Rect::new(dx, dy, sw, sh)));
            }

            if frac > 0.001 {
                let src_w = ((ct.width as f32) * frac).round().max(1.0) as u32;
                let dst_w = ((sw as f32) * frac).round().max(1.0) as u32;
                ct.texture.set_color_mod(255, 255, 255);
                ct.texture.set_alpha_mod(bright_alpha);
                let _ = canvas.copy(
                    &ct.texture,
                    Some(Rect::new(0, 0, src_w, ct.height)),
                    Some(Rect::new(dx, dy, dst_w, sh)),
                );
            }

            return ct.width;
        }
        0
    }

    /// Zero-allocation Clip-Rect Sweep: draws a line with dimmed base + bright white sweep
    /// up to `sweep_px` pixels from the left edge!
    pub fn draw_karaoke_sweep_line(
        &mut self,
        canvas: &mut Canvas<Window>,
        face: FontFace,
        size_px: u16,
        text: &str,
        x: i32,
        y: i32,
        sweep_px: u32,
        dim_alpha: u8,
        bright_alpha: u8,
    ) -> (u32, u32) {
        if text.is_empty() {
            return (0, 0);
        }
        let key = TextCacheKey {
            face,
            size_px,
            text: text.to_string(),
        };

        if !self.cache.contains_key(&key) {
            if self.lru_order.len() >= self.max_entries {
                if let Some(oldest) = self.lru_order.first().cloned() {
                    self.lru_order.remove(0);
                    self.cache.remove(&oldest);
                }
            }
            if let Ok(ct) = self.rasterize_line(face, f32::from(size_px), text) {
                self.lru_order.push(key.clone());
                self.cache.insert(key.clone(), ct);
            }
        }

        let Some(ct) = self.cache.get_mut(&key) else {
            return (0, 0);
        };

        // Pass 1: Dimmed base layer
        ct.texture.set_color_mod(255, 255, 255);
        ct.texture.set_alpha_mod(dim_alpha);
        let dst = Rect::new(x, y, ct.width, ct.height);
        let _ = canvas.copy(&ct.texture, None, Some(dst));

        // Pass 2: Bright white swept layer clipped to [x, x + sweep_px] intersected with outer clip
        if sweep_px > 0 && bright_alpha > 0 {
            let clip_w = sweep_px.min(ct.width);
            let prev_clip = canvas.clip_rect();
            let sweep_rect = Rect::new(x, y - 2, clip_w, ct.height + 4);
            let effective_clip = match prev_clip {
                Some(outer) => outer.intersection(sweep_rect),
                None => Some(sweep_rect),
            };
            if let Some(clipped) = effective_clip {
                canvas.set_clip_rect(Some(clipped));
                ct.texture.set_alpha_mod(bright_alpha);
                let _ = canvas.copy(&ct.texture, None, Some(dst));
                canvas.set_clip_rect(prev_clip);
            }
        }

        (ct.width, ct.height)
    }

    fn rasterize_line(
        &self,
        face: FontFace,
        size_px: f32,
        text: &str,
    ) -> Result<CachedText<'a>, String> {
        let font = self.font_for(face);
        let line_metrics = font.horizontal_line_metrics(size_px);
        let ascent = line_metrics.map_or(size_px * 0.82, |m| m.ascent);
        let descent = line_metrics.map_or(-size_px * 0.24, |m| m.descent);
        // Reserve 4px above ascent for tall uppercase Vietnamese diacritics (e.g. Ắ, Ầ, Ể)
        let pad_top = 4.0_f32;
        let line_h = (ascent - descent + 7.0).ceil().max(size_px.ceil() + 6.0) as u32;
        let baseline = ascent + pad_top;

        let mut glyphs = Vec::with_capacity(text.chars().count());
        let mut total_w = 0.0_f32;
        let mut min_x = 0.0_f32;
        let mut max_x = 0.0_f32;
        let mut prev: Option<char> = None;

        for ch in text.chars() {
            if let Some(p) = prev {
                if let Some(kern) = font.horizontal_kern(p, ch, size_px) {
                    total_w += kern;
                }
            }
            let (metrics, bitmap) = font.rasterize(ch, size_px);
            let gx = total_w + metrics.xmin as f32;
            let gy = baseline - metrics.height as f32 - metrics.ymin as f32;
            min_x = min_x.min(gx);
            max_x = max_x.max(gx + metrics.width as f32);
            total_w += metrics.advance_width;
            max_x = max_x.max(total_w);
            glyphs.push((metrics, bitmap, gx, gy));
            prev = Some(ch);
        }

        let left_shift = (-min_x).ceil().max(0.0);
        let width = ((max_x + left_shift).ceil() as u32 + 1).max(1);

        // Pre-fill RGB with 255 and alpha 0 so hardware sampling never fringes with black (0,0,0)
        let px_count = (width * line_h) as usize;
        let mut rgba = Vec::with_capacity(px_count * 4);
        for _ in 0..px_count {
            rgba.extend_from_slice(&[255, 255, 255, 0]);
        }

        // Gentle stem-gamma darkening curve for crisp light-on-dark typography
        let gamma = if size_px <= 18.0 { 0.80_f32 } else { 0.88_f32 };

        for (metrics, bitmap, gx, gy) in glyphs {
            let base_dx = (gx + left_shift).round() as i32;
            let base_dy = gy.round() as i32;
            for row in 0..metrics.height {
                let dy = base_dy + row as i32;
                if dy < 0 || dy >= line_h as i32 {
                    continue;
                }
                for col in 0..metrics.width {
                    let dx = base_dx + col as i32;
                    if dx < 0 || dx >= width as i32 {
                        continue;
                    }
                    let raw_cov = bitmap.get(row * metrics.width + col).copied().unwrap_or(0);
                    if raw_cov == 0 {
                        continue;
                    }
                    let cov = ((f32::from(raw_cov) / 255.0).powf(gamma) * 255.0)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    let idx = ((dy as u32 * width + dx as u32) * 4 + 3) as usize;
                    if let Some(a) = rgba.get_mut(idx) {
                        *a = (*a).max(cov);
                    }
                }
            }
        }

        // Ensure crisp 1:1 nearest filtering for exact-size glyph textures
        let _ = sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "0");
        let mut tex = self
            .creator
            .create_texture_streaming(PixelFormatEnum::ABGR8888, width, line_h)
            .map_err(|e| e.to_string())?;
        tex.set_blend_mode(BlendMode::Blend);
        tex.update(None, &rgba, (width * 4) as usize)
            .map_err(|e| e.to_string())?;

        Ok(CachedText {
            texture: tex,
            width,
            height: line_h,
        })
    }
}
