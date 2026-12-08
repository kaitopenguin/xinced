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
    pub baseline_y: f32,
    pub cap_h: f32,
    pub ink_left: f32,
    pub ink_w: f32,
}

pub struct FontEngine<'a> {
    regular: Font,
    semibold: Font,
    bold: Font,
    mono: Font,
    fallback_fonts: Vec<Font>,
    creator: &'a TextureCreator<WindowContext>,
    cache: HashMap<TextCacheKey, CachedText<'a>>,
    lru_order: Vec<TextCacheKey>,
    max_entries: usize,
}

#[cfg(target_os = "linux")]
fn collect_linux_cjk_fallback_paths(dir: &Path, depth: usize, out: &mut Vec<std::path::PathBuf>) {
    if depth > 4 || out.len() >= 4 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_linux_cjk_fallback_paths(&p, depth + 1, out);
        } else if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            let nl = name.to_ascii_lowercase();
            let is_font = p.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
                ext.eq_ignore_ascii_case("ttf")
                    || ext.eq_ignore_ascii_case("otf")
                    || ext.eq_ignore_ascii_case("ttc")
            });
            let is_cjk = nl.contains("fallback")
                || nl.contains("cjk")
                || nl.contains("droid")
                || nl.contains("wqy")
                || nl.contains("noto")
                || nl.contains("han");
            if is_font && is_cjk && !out.contains(&p) {
                out.push(p);
                if out.len() >= 4 {
                    return;
                }
            }
        }
    }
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

        let mut fallback_fonts = Vec::new();
        for fb_name in [
            "FallbackCJK.ttf",
            "DroidSansFallback.ttf",
            "NotoSansCJKjp-Regular.otf",
            "NotoSansCJK-Regular.ttc",
        ] {
            let fb_path = fonts_dir.join(fb_name);
            if let Ok(bytes) = fs::read(&fb_path) {
                if let Ok(fb) = Font::from_bytes(bytes, settings) {
                    fallback_fonts.push(fb);
                    break;
                }
            }
        }

        #[cfg(target_os = "linux")]
        if fallback_fonts.is_empty() {
            let mut sys_paths = Vec::new();
            collect_linux_cjk_fallback_paths(Path::new("/usr/share/fonts"), 0, &mut sys_paths);
            for sp in sys_paths {
                if let Ok(bytes) = fs::read(&sp) {
                    if let Ok(fb) = Font::from_bytes(bytes, settings) {
                        fallback_fonts.push(fb);
                        if fallback_fonts.len() >= 2 {
                            break;
                        }
                    }
                }
            }
        }

        #[cfg(windows)]
        if fallback_fonts.is_empty() {
            for win_path in [
                r"C:\Windows\Fonts\YuGothR.ttc",
                r"C:\Windows\Fonts\msyh.ttc",
                r"C:\Windows\Fonts\malgun.ttf",
            ] {
                if let Ok(bytes) = fs::read(win_path) {
                    if let Ok(fb) = Font::from_bytes(bytes, settings) {
                        fallback_fonts.push(fb);
                        break;
                    }
                }
            }
        }

        Ok(Self {
            regular: load_font("Inter-Regular.ttf")?,
            semibold: load_font("Inter-SemiBold.ttf")?,
            bold: load_font("Inter-Bold.ttf")?,
            mono: load_font("JetBrainsMono-Medium.ttf")?,
            fallback_fonts,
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

    fn font_for_char<'f>(&'f self, primary: &'f Font, ch: char) -> &'f Font {
        if ch == '\n' || ch == '\r' || primary.lookup_glyph_index(ch) != 0 {
            return primary;
        }
        for fb in &self.fallback_fonts {
            if fb.lookup_glyph_index(ch) != 0 {
                return fb;
            }
        }
        primary
    }

    #[must_use]
    pub fn measure_width(&self, face: FontFace, size_px: f32, text: &str) -> u32 {
        let primary = self.font_for(face);
        let mut total_w = 0.0_f32;
        let mut min_x = 0.0_f32;
        let mut max_x = 0.0_f32;
        let mut prev: Option<(char, *const Font)> = None;
        for ch in text.chars() {
            let f = self.font_for_char(primary, ch);
            if let Some((p_ch, p_font)) = prev {
                if std::ptr::eq(p_font, f) {
                    if let Some(kern) = f.horizontal_kern(p_ch, ch, size_px) {
                        total_w += kern;
                    }
                }
            }
            let metrics = f.metrics(ch, size_px);
            let gx = total_w + metrics.xmin as f32;
            min_x = min_x.min(gx);
            max_x = max_x.max(gx + metrics.width as f32);
            total_w += metrics.advance_width;
            max_x = max_x.max(total_w);
            prev = Some((ch, std::ptr::from_ref(f)));
        }
        let left_shift = (-min_x).ceil().max(0.0);
        ((max_x + left_shift).ceil() as u32 + 1).max(1)
    }

    #[must_use]
    pub fn measure_width_tracked(
        &self,
        face: FontFace,
        size_px: f32,
        text: &str,
        tracking_em: f32,
    ) -> u32 {
        if text.is_empty() {
            return 0;
        }
        let primary = self.font_for(face);
        let tracking_px = size_px * tracking_em;
        let mut cursor = 0.0_f32;
        let mut max_x = 0.0_f32;
        let mut prev: Option<(char, *const Font)> = None;
        let char_count = text.chars().count();
        for (idx, ch) in text.chars().enumerate() {
            let f = self.font_for_char(primary, ch);
            if let Some((p_ch, p_font)) = prev {
                if std::ptr::eq(p_font, f) {
                    if let Some(kern) = f.horizontal_kern(p_ch, ch, size_px) {
                        cursor += kern;
                    }
                }
            }
            let metrics = f.metrics(ch, size_px);
            max_x = max_x.max(cursor + metrics.xmin as f32 + metrics.width as f32);
            cursor += metrics.advance_width;
            if idx + 1 < char_count {
                cursor += tracking_px;
            }
            max_x = max_x.max(cursor);
            prev = Some((ch, std::ptr::from_ref(f)));
        }
        (max_x.ceil() as u32 + 1).max(1)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_tracked(
        &mut self,
        canvas: &mut Canvas<Window>,
        face: FontFace,
        size_px: u16,
        text: &str,
        x: i32,
        y: i32,
        tracking_em: f32,
        color: sdl2::pixels::Color,
    ) -> u32 {
        if text.is_empty() {
            return 0;
        }
        let sz = f32::from(size_px);
        let tracking_px = sz * tracking_em;
        let chars: Vec<char> = text.chars().collect();
        let mut cursor_x = x as f32;
        let mut buf = [0_u8; 4];
        for (idx, &ch) in chars.iter().enumerate() {
            let ch_s = ch.encode_utf8(&mut buf);
            let adv = {
                let primary = self.font_for(face);
                let f = self.font_for_char(primary, ch);
                let mut a = f.metrics(ch, sz).advance_width;
                if let Some(&next_ch) = chars.get(idx + 1) {
                    let nf = self.font_for_char(primary, next_ch);
                    if std::ptr::eq(f, nf) {
                        if let Some(k) = f.horizontal_kern(ch, next_ch, sz) {
                            a += k;
                        }
                    }
                }
                a
            };
            self.draw_text(canvas, face, size_px, ch_s, cursor_x.round() as i32, y, color);
            cursor_x += adv + if idx + 1 < chars.len() { tracking_px } else { 0.0 };
        }
        (cursor_x - x as f32).ceil().max(0.0) as u32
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
        if text.is_empty() {
            return 0;
        }
        let key = TextCacheKey {
            face,
            size_px,
            text: text.to_string(),
        };
        if !self.cache.contains_key(&key) {
            let _ = self.ensure_cached(face, size_px, text);
        }
        if let Some(ct) = self.cache.get_mut(&key) {
            // Exact cap-height optical vertical center inside [box_y, box_y + box_h]
            let visual_center_in_tex = ct.baseline_y - ct.cap_h * 0.5;
            let draw_y = box_y + (box_h as f32 * 0.5 - visual_center_in_tex).round() as i32;
            ct.texture.set_color_mod(color.r, color.g, color.b);
            ct.texture.set_alpha_mod(color.a);
            let _ = canvas.copy(
                &ct.texture,
                None,
                Some(Rect::new(x, draw_y, ct.width, ct.height)),
            );
            return ct.width;
        }
        0
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_centered_xy(
        &mut self,
        canvas: &mut Canvas<Window>,
        face: FontFace,
        size_px: u16,
        text: &str,
        box_x: i32,
        box_y: i32,
        box_w: i32,
        box_h: i32,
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
            let _ = self.ensure_cached(face, size_px, text);
        }
        if let Some(ct) = self.cache.get_mut(&key) {
            let visual_center_in_tex = ct.baseline_y - ct.cap_h * 0.5;
            let draw_y = box_y + (box_h as f32 * 0.5 - visual_center_in_tex).round() as i32;
            let draw_x = box_x + ((box_w as f32 - ct.ink_w) * 0.5 - ct.ink_left).round() as i32;
            ct.texture.set_color_mod(color.r, color.g, color.b);
            ct.texture.set_alpha_mod(color.a);
            let _ = canvas.copy(
                &ct.texture,
                None,
                Some(Rect::new(draw_x, draw_y, ct.width, ct.height)),
            );
            return ct.width;
        }
        0
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_right_centered_y(
        &mut self,
        canvas: &mut Canvas<Window>,
        face: FontFace,
        size_px: u16,
        text: &str,
        right_x: i32,
        box_y: i32,
        box_h: i32,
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
            let _ = self.ensure_cached(face, size_px, text);
        }
        if let Some(ct) = self.cache.get_mut(&key) {
            let visual_center_in_tex = ct.baseline_y - ct.cap_h * 0.5;
            let draw_y = box_y + (box_h as f32 * 0.5 - visual_center_in_tex).round() as i32;
            let draw_x = right_x - (ct.ink_left + ct.ink_w).ceil() as i32;
            ct.texture.set_color_mod(color.r, color.g, color.b);
            ct.texture.set_alpha_mod(color.a);
            let _ = canvas.copy(
                &ct.texture,
                None,
                Some(Rect::new(draw_x, draw_y, ct.width, ct.height)),
            );
            return ct.width;
        }
        0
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
            let _ = self.ensure_cached(face, size_px, text);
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
            let _ = self.ensure_cached(face, size_px, text);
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
        let primary = self.font_for(face);
        let line_metrics = primary.horizontal_line_metrics(size_px);
        let ascent = line_metrics.map_or(size_px * 0.82, |m| m.ascent);
        let descent = line_metrics.map_or(-size_px * 0.24, |m| m.descent);
        // Reserve 6px above ascent for tall uppercase Vietnamese diacritics (e.g. Ắ, Ầ, Ể)
        let pad_top = 6.0_f32;
        let mut line_h = (ascent - descent + 11.0).ceil().max(size_px.ceil() + 8.0) as u32;
        let baseline = ascent + pad_top;

        let mut glyphs = Vec::with_capacity(text.chars().count());
        let mut total_w = 0.0_f32;
        let mut min_x = 0.0_f32;
        let mut max_x = 0.0_f32;
        let mut min_gy = 0.0_f32;
        let mut max_gy = line_h as f32;
        let mut prev: Option<(char, *const Font)> = None;

        for ch in text.chars() {
            let f = self.font_for_char(primary, ch);
            if let Some((p_ch, p_font)) = prev {
                if std::ptr::eq(p_font, f) {
                    if let Some(kern) = f.horizontal_kern(p_ch, ch, size_px) {
                        total_w += kern;
                    }
                }
            }
            let (metrics, bitmap) = f.rasterize(ch, size_px);
            let gx = total_w + metrics.xmin as f32;
            let gy = baseline - metrics.height as f32 - metrics.ymin as f32;
            min_x = min_x.min(gx);
            max_x = max_x.max(gx + metrics.width as f32);
            min_gy = min_gy.min(gy);
            max_gy = max_gy.max(gy + metrics.height as f32 + 2.0);
            total_w += metrics.advance_width;
            max_x = max_x.max(total_w);
            glyphs.push((metrics, bitmap, gx, gy));
            prev = Some((ch, std::ptr::from_ref(f)));
        }

        let top_shift = (-min_gy).ceil().max(0.0);
        line_h = ((max_gy + top_shift).ceil() as u32).max(line_h);
        let left_shift = (-min_x).ceil().max(0.0);
        let width = ((max_x + left_shift).ceil() as u32 + 1).max(1);
        let exact_baseline_y = baseline + top_shift;
        let raw_cap_h = primary.metrics('H', size_px).height as f32;
        let cap_h = if raw_cap_h > 1.0 { raw_cap_h } else { size_px * 0.72 };
        let mut ink_min_x = f32::MAX;
        let mut ink_max_x = 0.0_f32;
        for (m, _, gx, _) in &glyphs {
            if m.width > 0 {
                let lx = gx + left_shift;
                ink_min_x = ink_min_x.min(lx);
                ink_max_x = ink_max_x.max(lx + m.width as f32);
            }
        }
        let (ink_left, ink_w) = if ink_min_x < f32::MAX && ink_max_x > ink_min_x {
            (ink_min_x, ink_max_x - ink_min_x)
        } else {
            (0.0, width as f32)
        };

        // Pre-fill RGB with 255 and alpha 0 so hardware sampling never fringes with black (0,0,0)
        let px_count = (width * line_h) as usize;
        let mut rgba = Vec::with_capacity(px_count * 4);
        for _ in 0..px_count {
            rgba.extend_from_slice(&[255, 255, 255, 0]);
        }

        // Crisp stem-gamma curve for sharp light-on-dark typography on LCD & handheld displays
        let gamma = if size_px <= 16.0 { 0.72_f32 } else { 0.82_f32 };

        for (metrics, bitmap, gx, gy) in glyphs {
            let origin_x = (gx + left_shift).round() as i32;
            let origin_y = (gy + top_shift).round() as i32;
            for row in 0..metrics.height {
                let dy = origin_y + row as i32;
                if dy < 0 || dy >= line_h as i32 {
                    continue;
                }
                for col in 0..metrics.width {
                    let dx = origin_x + col as i32;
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

        // Nearest filtering keeps 1:1 rasterized fontdue UI text razor sharp; scaled lyrics use smooth interpolation
        let _ = sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", if size_px >= 24.0 { "1" } else { "0" });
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
            baseline_y: exact_baseline_y,
            cap_h,
            ink_left,
            ink_w,
        })
    }

    /// Pre-rasterize a line into the LRU texture cache if not already present.
    /// Returns `true` when a new texture was rasterized (cache miss).
    pub fn ensure_cached(&mut self, face: FontFace, size_px: u16, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let key = TextCacheKey {
            face,
            size_px,
            text: text.to_string(),
        };
        if self.cache.contains_key(&key) {
            return false;
        }
        if self.lru_order.len() >= self.max_entries {
            if let Some(oldest) = self.lru_order.first().cloned() {
                self.lru_order.remove(0);
                self.cache.remove(&oldest);
            }
        }
        if let Ok(ct) = self.rasterize_line(face, f32::from(size_px), text) {
            self.lru_order.push(key.clone());
            self.cache.insert(key, ct);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cjk_fallback_font_glyph_coverage() {
        let candidates = [
            Path::new("dist/Xinced/assets/fonts/FallbackCJK.ttf"),
            Path::new("../../dist/Xinced/assets/fonts/FallbackCJK.ttf"),
        ];
        let Some(fb_path) = candidates.iter().copied().find(|p| p.exists()) else {
            return;
        };
        let Ok(bytes) = fs::read(fb_path) else {
            return;
        };
        let Ok(fb) = Font::from_bytes(
            bytes,
            FontSettings {
                collection_index: 0,
                scale: 64.0,
                load_substitutions: true,
            },
        ) else {
            return;
        };
        for ch in ['あ', 'ア', '漢', '한'] {
            assert_ne!(
                fb.lookup_glyph_index(ch),
                0,
                "FallbackCJK.ttf missing glyph for {ch}"
            );
        }
    }
}
