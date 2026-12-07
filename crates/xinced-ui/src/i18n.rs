use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    En,
    Vi,
}

impl Language {
    #[must_use]
    pub const fn toggle(self) -> Self {
        match self {
            Self::En => Self::Vi,
            Self::Vi => Self::En,
        }
    }

    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Vi => "vi",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Vi => "Tiếng Việt",
        }
    }

    #[must_use]
    pub fn detect_system() -> Self {
        for key in ["LC_ALL", "LANG"] {
            if let Ok(val) = std::env::var(key) {
                if val.trim().to_ascii_lowercase().starts_with("vi") {
                    return Self::Vi;
                }
            }
        }
        Self::En
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackdropStyle {
    #[default]
    SpicyBlurredMotion,
    StaticAmbientTint,
    SolidThemeColor,
}

impl BackdropStyle {
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::SpicyBlurredMotion => Self::StaticAmbientTint,
            Self::StaticAmbientTint => Self::SolidThemeColor,
            Self::SolidThemeColor => Self::SpicyBlurredMotion,
        }
    }

    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::SpicyBlurredMotion => Self::SolidThemeColor,
            Self::StaticAmbientTint => Self::SpicyBlurredMotion,
            Self::SolidThemeColor => Self::StaticAmbientTint,
        }
    }

    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::SpicyBlurredMotion => "spicy_motion",
            Self::StaticAmbientTint => "static_tint",
            Self::SolidThemeColor => "solid_theme",
        }
    }

    #[must_use]
    pub fn from_code(s: &str) -> Self {
        match s.trim() {
            "static_tint" => Self::StaticAmbientTint,
            "solid_theme" => Self::SolidThemeColor,
            _ => Self::SpicyBlurredMotion,
        }
    }

    #[must_use]
    pub const fn label(self, lang: Language) -> &'static str {
        match (lang, self) {
            (Language::En, Self::SpicyBlurredMotion) => "Spicy Blurred Motion",
            (Language::En, Self::StaticAmbientTint) => "Static Ambient Tint",
            (Language::En, Self::SolidThemeColor) => "Solid Theme Color",
            (Language::Vi, Self::SpicyBlurredMotion) => "Nền mờ chuyển động",
            (Language::Vi, Self::StaticAmbientTint) => "Nền mờ tĩnh",
            (Language::Vi, Self::SolidThemeColor) => "Màu nền chủ đề",
        }
    }
}

#[derive(Debug, Clone)]
pub struct UiSettings {
    pub language: Language,
    pub backdrop_style: BackdropStyle,
    pub theme_slug: String,
    pub blur_intensity: u8,
    pub backdrop_dimming: u8,
    pub enabled_views_mask: u8,
    pub visualizer_style: u8,
    pub visualizer_sens_db: i8,
    pub ui_font_scale: u8,
    pub lyrics_font_px: u16,
    pub lyrics_line_spacing: u8,
    pub lyrics_align_center: bool,
    pub word_sweep_enabled: bool,
    pub word_pop_enabled: bool,
    pub lyrics_auto_fetch: bool,
    pub lyrics_source_mode: u8,
    pub haptic_level: u8,
    pub auto_screen_off_secs: u16,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            language: Language::detect_system(),
            backdrop_style: BackdropStyle::SpicyBlurredMotion,
            theme_slug: String::from("liner-editorial"),
            blur_intensity: 70,
            backdrop_dimming: 45,
            enabled_views_mask: 0xFF,
            visualizer_style: 0,
            visualizer_sens_db: 0,
            ui_font_scale: 100,
            lyrics_font_px: 34,
            lyrics_line_spacing: 140,
            lyrics_align_center: false,
            word_sweep_enabled: true,
            word_pop_enabled: true,
            lyrics_auto_fetch: true,
            lyrics_source_mode: 0,
            haptic_level: 1,
            auto_screen_off_secs: 0,
        }
    }
}

impl UiSettings {
    #[must_use]
    pub fn file_path() -> PathBuf {
        #[cfg(unix)]
        {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    if dir.exists() {
                        return dir.join("settings.toml");
                    }
                }
            }
            PathBuf::from("/mnt/SDCARD/Apps/Xinced/settings.toml")
        }
        #[cfg(windows)]
        {
            PathBuf::from("./settings.toml")
        }
    }

    #[must_use]
    pub fn load() -> Self {
        let mut s = Self::default();
        if let Ok(raw) = fs::read_to_string(Self::file_path()) {
            for line in raw.lines() {
                let t = line.trim();
                if let Some((k, v)) = t.split_once('=') {
                    let key = k.trim();
                    let val = v.trim().trim_matches('"');
                    match key {
                        "language" => {
                            s.language = if val.eq_ignore_ascii_case("vi") {
                                Language::Vi
                            } else {
                                Language::En
                            };
                        }
                        "backdrop_style" => s.backdrop_style = BackdropStyle::from_code(val),
                        "theme_slug" if !val.is_empty() => s.theme_slug = val.to_string(),
                        "blur_intensity" => {
                            if let Ok(n) = val.parse::<u8>() {
                                s.blur_intensity = n.clamp(10, 100);
                            }
                        }
                        "backdrop_dimming" => {
                            if let Ok(n) = val.parse::<u8>() {
                                s.backdrop_dimming = n.clamp(10, 80);
                            }
                        }
                        "enabled_views_mask" => {
                            if let Ok(n) = val.parse::<u8>() {
                                s.enabled_views_mask = n.max(1);
                            }
                        }
                        "visualizer_style" => {
                            if let Ok(n) = val.parse::<u8>() {
                                s.visualizer_style = n % 3;
                            }
                        }
                        "visualizer_sens_db" => {
                            if let Ok(n) = val.parse::<i8>() {
                                s.visualizer_sens_db = n.clamp(-12, 12);
                            }
                        }
                        "ui_font_scale" => {
                            if let Ok(n) = val.parse::<u8>() {
                                s.ui_font_scale = n.clamp(85, 130);
                            }
                        }
                        "lyrics_font_px" => {
                            if let Ok(n) = val.parse::<u16>() {
                                s.lyrics_font_px = n.clamp(24, 46);
                            }
                        }
                        "lyrics_line_spacing" => {
                            if let Ok(n) = val.parse::<u8>() {
                                s.lyrics_line_spacing = n.clamp(125, 165);
                            }
                        }
                        "lyrics_align_center" => s.lyrics_align_center = val == "true",
                        "word_sweep_enabled" => s.word_sweep_enabled = val != "false",
                        "word_pop_enabled" => s.word_pop_enabled = val != "false",
                        "lyrics_auto_fetch" => s.lyrics_auto_fetch = val != "false",
                        "lyrics_source_mode" => {
                            if let Ok(n) = val.parse::<u8>() {
                                s.lyrics_source_mode = n % 3;
                            }
                        }
                        "haptic_level" => {
                            if let Ok(n) = val.parse::<u8>() {
                                s.haptic_level = n % 3;
                            }
                        }
                        "auto_screen_off_secs" => {
                            if let Ok(n) = val.parse::<u16>() {
                                s.auto_screen_off_secs = n;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        s
    }

    pub fn save(&self) {
        let body = format!(
            "language = \"{}\"\n\
             backdrop_style = \"{}\"\n\
             theme_slug = \"{}\"\n\
             blur_intensity = {}\n\
             backdrop_dimming = {}\n\
             enabled_views_mask = {}\n\
             visualizer_style = {}\n\
             visualizer_sens_db = {}\n\
             ui_font_scale = {}\n\
             lyrics_font_px = {}\n\
             lyrics_line_spacing = {}\n\
             lyrics_align_center = {}\n\
             word_sweep_enabled = {}\n\
             word_pop_enabled = {}\n\
             lyrics_auto_fetch = {}\n\
             lyrics_source_mode = {}\n\
             haptic_level = {}\n\
             auto_screen_off_secs = {}\n",
            self.language.code(),
            self.backdrop_style.code(),
            self.theme_slug,
            self.blur_intensity,
            self.backdrop_dimming,
            self.enabled_views_mask,
            self.visualizer_style,
            self.visualizer_sens_db,
            self.ui_font_scale,
            self.lyrics_font_px,
            self.lyrics_line_spacing,
            self.lyrics_align_center,
            self.word_sweep_enabled,
            self.word_pop_enabled,
            self.lyrics_auto_fetch,
            self.lyrics_source_mode,
            self.haptic_level,
            self.auto_screen_off_secs,
        );
        let _ = fs::write(Self::file_path(), body);
    }
}

/// Zero-allocation static string table (`&'static str` lookup in 0ms).
#[derive(Debug, Clone, Copy)]
pub struct Strings {
    pub folders: &'static str,
    pub albums: &'static str,
    pub artists: &'static str,
    pub songs: &'static str,
    pub smart_lists: &'static str,
    pub favorites: &'static str,
    pub most_played: &'static str,
    pub recently_added: &'static str,
    pub recently_played: &'static str,
    pub jump_to_album: &'static str,
    pub jump_to_artist: &'static str,
    pub refetch_lyrics: &'static str,
    pub no_lyrics_found: &'static str,
    pub no_music_found: &'static str,
    pub settings_title: &'static str,
    pub tab_audio_dac: &'static str,
    pub tab_audio_lab: &'static str,
    pub tab_appearance: &'static str,
    pub tab_lyrics: &'static str,
    pub tab_power_cool: &'static str,
    pub tab_controls: &'static str,
    pub language_label: &'static str,
    pub language_desc: &'static str,
    pub backdrop_label: &'static str,
    pub backdrop_desc: &'static str,
    pub theme_label: &'static str,
    pub blur_label: &'static str,
    pub rescan_label: &'static str,
    pub audio_output_label: &'static str,
    pub mix_mode_label: &'static str,
    pub clean_dac_label: &'static str,
    pub gain_stage_label: &'static str,
    pub crossfeed_label: &'static str,
    pub autoeq_label: &'static str,
    pub lyrics_offset_label: &'static str,
    pub lyrics_layout_label: &'static str,
    pub eco_mode_label: &'static str,
    pub auto_screen_off_label: &'static str,
    pub sleep_timer_label: &'static str,
    pub screen_off_now_label: &'static str,
    pub hint_library: &'static str,
    pub hint_now_playing: &'static str,
    pub hint_modal: &'static str,
    pub hold_locked: &'static str,
    pub hold_unlocked: &'static str,
    pub clean_dac_reset: &'static str,
}

const EN_STRINGS: Strings = Strings {
    folders: "Folders",
    albums: "Albums",
    artists: "Artists",
    songs: "Songs",
    smart_lists: "Smart Lists",
    favorites: "Favorites",
    most_played: "Most Played",
    recently_added: "Recently Added",
    recently_played: "Recently Played",
    jump_to_album: "Jump to Album",
    jump_to_artist: "Jump to Artist",
    refetch_lyrics: "Re-fetch Lyrics",
    no_lyrics_found: "No synced lyrics (.ttml / .elrc / .lrc) found",
    no_music_found: "No music files found",
    settings_title: "Settings",
    tab_audio_dac: "Audio & DSP",
    tab_audio_lab: "Audio Lab",
    tab_appearance: "Appearance",
    tab_lyrics: "Lyrics Sync",
    tab_power_cool: "Power & Cool",
    tab_controls: "Input & Remap",
    language_label: "Language / Ngôn ngữ",
    language_desc: "Instant zero-alloc UI language switch",
    backdrop_label: "Backdrop Style",
    backdrop_desc: "Spicy Blurred Motion, Static Tint, or Solid Theme",
    theme_label: "Color Theme",
    blur_label: "Fullscreen Lyrics Blur",
    rescan_label: "Rescan Music Library",
    audio_output_label: "Audio Output Device",
    mix_mode_label: "Playback Mix Mode",
    clean_dac_label: "Clean DAC / Bit-Perfect",
    gain_stage_label: "Output Gain Stage",
    crossfeed_label: "Bauer Crossfeed",
    autoeq_label: "AutoEQ Profile (.txt)",
    lyrics_offset_label: "Lyrics Timing Offset",
    lyrics_layout_label: "Lyrics Screen Layout",
    eco_mode_label: "Eco / Cool Mode",
    auto_screen_off_label: "Auto Screen Off",
    sleep_timer_label: "Sleep Timer",
    screen_off_now_label: "Screen Off Now",
    hint_library: "[<-] Sidebar   [A/Z] Select   [L1/R1] Tab   [SELECT] Search   [F1] EQ   [START] Background",
    hint_now_playing: "[A/Z] Play/Pause   [Y/V] Switch View   [L/R] Seek   [X/C] Menu   [F1] EQ   [F2] Clean DAC",
    hint_modal: "[D-Pad] Navigate/Adjust   [A/Z] Confirm   [B/X] Close",
    hold_locked: "HOLD Locked",
    hold_unlocked: "HOLD Unlocked",
    clean_dac_reset: "Clean DAC / Reset Audio",
};

const VI_STRINGS: Strings = Strings {
    folders: "Thư mục",
    albums: "Album",
    artists: "Nghệ sĩ",
    songs: "Bài hát",
    smart_lists: "Danh sách thông minh",
    favorites: "Yêu thích",
    most_played: "Nghe nhiều nhất",
    recently_added: "Mới thêm",
    recently_played: "Vừa nghe",
    jump_to_album: "Tới Album",
    jump_to_artist: "Tới Nghệ sĩ",
    refetch_lyrics: "Tải lại lời bài hát",
    no_lyrics_found: "Không tìm thấy lời bài hát (.ttml / .elrc / .lrc)",
    no_music_found: "Không tìm thấy nhạc trong thư mục Music",
    settings_title: "Cài đặt",
    tab_audio_dac: "Âm thanh & DAC",
    tab_audio_lab: "Audio Lab",
    tab_appearance: "Giao diện",
    tab_lyrics: "Đồng bộ lời",
    tab_power_cool: "Pin & Tản nhiệt",
    tab_controls: "Nút bấm",
    language_label: "Language / Ngôn ngữ",
    language_desc: "Đổi ngôn ngữ tức thì không cần khởi động lại",
    backdrop_label: "Kiểu nền phát nhạc",
    backdrop_desc: "Nền mờ chuyển động, Nền mờ tĩnh hoặc Màu chủ đề",
    theme_label: "Bảng màu giao diện",
    blur_label: "Độ mờ nền Lyrics",
    rescan_label: "Quét lại thư viện nhạc",
    audio_output_label: "Thiết bị xuất âm thanh",
    mix_mode_label: "Chế độ xuất ALSA",
    clean_dac_label: "Clean DAC / Bit-Perfect",
    gain_stage_label: "Mức khuếch đại (Gain)",
    crossfeed_label: "Bauer Crossfeed",
    autoeq_label: "Hồ sơ AutoEQ (.txt)",
    lyrics_offset_label: "Độ lệch lời bài hát",
    lyrics_layout_label: "Bố cục màn hình lời",
    eco_mode_label: "Chế độ Eco / Mát máy",
    auto_screen_off_label: "Tự tắt màn hình",
    sleep_timer_label: "Hẹn giờ tắt nhạc",
    screen_off_now_label: "Tắt màn hình ngay",
    hint_library: "[<-] Thanh bên   [A] Chọn   [L1/R1] Thẻ   [SELECT] Tìm   [F1] EQ   [START] Chạy nền",
    hint_now_playing: "[A] Phát/Dừng   [Y] Đổi giao diện   [L/R] Tua   [X] Menu   [F1] EQ   [F2] Clean DAC",
    hint_modal: "[D-Pad] Chọn/Chỉnh   [A] Xác nhận   [B] Đóng",
    hold_locked: "Đã khóa nút (HOLD)",
    hold_unlocked: "Đã mở khóa nút",
    clean_dac_reset: "Làm sạch DAC / Reset Audio",
};

#[must_use]
pub const fn strings(lang: Language) -> &'static Strings {
    match lang {
        Language::En => &EN_STRINGS,
        Language::Vi => &VI_STRINGS,
    }
}
