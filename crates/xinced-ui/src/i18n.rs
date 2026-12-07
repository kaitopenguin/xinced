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

#[derive(Debug, Clone, Copy)]
pub struct UiSettings {
    pub language: Language,
    pub backdrop_style: BackdropStyle,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            language: Language::detect_system(),
            backdrop_style: BackdropStyle::SpicyBlurredMotion,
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
                        "backdrop_style" => {
                            s.backdrop_style = BackdropStyle::from_code(val);
                        }
                        _ => {}
                    }
                }
            }
        }
        s
    }

    pub fn save(self) {
        let body = format!(
            "language = \"{}\"\nbackdrop_style = \"{}\"\n",
            self.language.code(),
            self.backdrop_style.code()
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
