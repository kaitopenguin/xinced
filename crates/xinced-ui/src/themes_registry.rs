use crate::theme::ThemeColors;
use sdl2::pixels::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeCategory {
    AdaptiveMinimalist,
    RetroHandheld,
    ClassicHiFi,
    DeveloperPalettes,
    AnalogStudio,
    AtmosphericMoods,
}

impl ThemeCategory {
    pub const ALL: [Self; 6] = [
        Self::AdaptiveMinimalist,
        Self::RetroHandheld,
        Self::ClassicHiFi,
        Self::DeveloperPalettes,
        Self::AnalogStudio,
        Self::AtmosphericMoods,
    ];

    #[must_use]
    pub const fn label_en(self) -> &'static str {
        match self {
            Self::AdaptiveMinimalist => "Adaptive & Minimal",
            Self::RetroHandheld => "Retro Handhelds",
            Self::ClassicHiFi => "Classic Hi-Fi & DAP",
            Self::DeveloperPalettes => "Developer Palettes",
            Self::AnalogStudio => "Analog & Studio",
            Self::AtmosphericMoods => "Atmospheric Moods",
        }
    }

    #[must_use]
    pub const fn label_vi(self) -> &'static str {
        match self {
            Self::AdaptiveMinimalist => "Hiện đại & Tối giản",
            Self::RetroHandheld => "Máy chơi game Retro",
            Self::ClassicHiFi => "Hi-Fi & DAP Cổ điển",
            Self::DeveloperPalettes => "Bảng màu Lập trình",
            Self::AnalogStudio => "Băng từ & Phòng thu",
            Self::AtmosphericMoods => "Không gian & Cảm xúc",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeDef {
    pub slug: &'static str,
    pub name: &'static str,
    pub category: ThemeCategory,
    pub bg_primary: [u8; 3],
    pub bg_elevated: [u8; 3],
    pub text_primary: [u8; 3],
    pub text_secondary: [u8; 3],
    pub accent_primary: [u8; 3],
    pub accent_secondary: [u8; 3],
    pub pill_bg: [u8; 4],
    pub cursor_bg: [u8; 4],
    pub supports_album_blur: bool,
    pub is_light_mode: bool,
}

const fn td(
    slug: &'static str,
    name: &'static str,
    category: ThemeCategory,
    bg_primary: [u8; 3],
    bg_elevated: [u8; 3],
    text_primary: [u8; 3],
    text_secondary: [u8; 3],
    accent_primary: [u8; 3],
    accent_secondary: [u8; 3],
    supports_album_blur: bool,
    is_light_mode: bool,
) -> ThemeDef {
    let pill_bg = if is_light_mode {
        [0, 0, 0, 16]
    } else {
        [255, 255, 255, 20]
    };
    let cursor_bg = if is_light_mode {
        [accent_primary[0], accent_primary[1], accent_primary[2], 32]
    } else {
        [255, 255, 255, 22]
    };
    ThemeDef {
        slug,
        name,
        category,
        bg_primary,
        bg_elevated,
        text_primary,
        text_secondary,
        accent_primary,
        accent_secondary,
        pill_bg,
        cursor_bg,
        supports_album_blur,
        is_light_mode,
    }
}

impl ThemeDef {
    #[must_use]
    pub const fn to_theme_colors(self) -> ThemeColors {
        let [br, bg, bb] = self.bg_primary;
        let [er, eg, eb] = self.bg_elevated;
        let [tr, tg, tb] = self.text_primary;
        let [sr, sg, sb] = self.text_secondary;
        let [ar, ag, ab] = self.accent_primary;
        let [a2r, a2g, a2b] = self.accent_secondary;
        let card_r = if self.is_light_mode {
            er.saturating_sub(8)
        } else {
            er.saturating_add(10)
        };
        let card_g = if self.is_light_mode {
            eg.saturating_sub(8)
        } else {
            eg.saturating_add(11)
        };
        let card_b = if self.is_light_mode {
            eb.saturating_sub(8)
        } else {
            eb.saturating_add(14)
        };
        let border = if self.is_light_mode {
            Color::RGBA(15, 23, 42, 26)
        } else {
            Color::RGBA(255, 255, 255, 22)
        };
        let track_bg = if self.is_light_mode {
            Color::RGBA(15, 23, 42, 34)
        } else {
            Color::RGBA(255, 255, 255, 38)
        };
        let text_dim = if self.is_light_mode {
            Color::RGBA(sr, sg, sb, 145)
        } else {
            Color::RGBA(sr, sg, sb, 128)
        };
        ThemeColors {
            bg_base: Color::RGB(br, bg, bb),
            bg_elevated: Color::RGB(er, eg, eb),
            bg_card: Color::RGB(card_r, card_g, card_b),
            rail_bg: Color::RGBA(br, bg, bb, 232),
            mini_bg: Color::RGBA(er, eg, eb, 244),
            text_primary: Color::RGB(tr, tg, tb),
            text_muted: Color::RGBA(sr, sg, sb, 215),
            text_dim,
            accent: Color::RGB(ar, ag, ab),
            accent_secondary: Color::RGB(a2r, a2g, a2b),
            pill_bg: Color::RGBA(
                self.pill_bg[0],
                self.pill_bg[1],
                self.pill_bg[2],
                self.pill_bg[3],
            ),
            row_select_bg: Color::RGBA(
                self.cursor_bg[0],
                self.cursor_bg[1],
                self.cursor_bg[2],
                self.cursor_bg[3],
            ),
            track_bg,
            border_subtle: border,
            backdrop_tint: [er as f32 * 1.15, eg as f32 * 1.15, eb as f32 * 1.25],
            is_glass: self.supports_album_blur,
        }
    }
}

/// Curated 51-theme registry across 6 design categories.
pub const THEMES: [ThemeDef; 51] = [
    // 1. Adaptive & Modern Minimalist (8)
    td("liner-editorial", "Liner Editorial", ThemeCategory::AdaptiveMinimalist, [12, 13, 16], [22, 23, 28], [248, 250, 252], [186, 192, 206], [140, 122, 245], [56, 189, 248], true, false),
    td("obsidian-studio", "Obsidian Studio", ThemeCategory::AdaptiveMinimalist, [16, 17, 20], [26, 28, 34], [243, 244, 246], [156, 163, 175], [99, 102, 241], [148, 163, 184], true, false),
    td("alabaster-daylight", "Alabaster Daylight", ThemeCategory::AdaptiveMinimalist, [244, 241, 234], [252, 250, 246], [28, 25, 23], [108, 102, 95], [180, 83, 9], [15, 118, 110], true, true),
    td("oled-pure-black", "OLED Pure Black", ThemeCategory::AdaptiveMinimalist, [0, 0, 0], [14, 14, 16], [250, 250, 250], [161, 161, 170], [167, 139, 250], [56, 189, 248], false, false),
    td("frosted-glass-dark", "Frosted Glass Dark", ThemeCategory::AdaptiveMinimalist, [14, 18, 28], [26, 33, 48], [248, 250, 252], [176, 190, 212], [96, 165, 250], [52, 211, 153], true, false),
    td("frosted-glass-light", "Frosted Glass Light", ThemeCategory::AdaptiveMinimalist, [235, 242, 250], [248, 251, 255], [15, 23, 42], [71, 85, 105], [37, 99, 235], [14, 165, 233], true, true),
    td("linear-monochrome", "Linear Monochrome", ThemeCategory::AdaptiveMinimalist, [13, 13, 15], [24, 24, 27], [244, 244, 245], [161, 161, 170], [228, 228, 231], [113, 113, 122], false, false),
    td("apple-music-dark", "Apple Music Dark", ThemeCategory::AdaptiveMinimalist, [18, 18, 20], [30, 30, 34], [255, 255, 255], [174, 174, 178], [250, 45, 72], [255, 107, 129], true, false),

    // 2. Retro Handheld & Console Editions (12)
    td("trimui-brick-red", "TrimUI Brick Red", ThemeCategory::RetroHandheld, [20, 12, 14], [34, 19, 22], [252, 245, 245], [204, 172, 176], [225, 45, 62], [245, 158, 11], false, false),
    td("trimui-brick-white", "TrimUI Brick White", ThemeCategory::RetroHandheld, [238, 239, 242], [250, 250, 252], [24, 24, 27], [100, 104, 114], [220, 38, 38], [59, 130, 246], false, true),
    td("trimui-brick-purple", "TrimUI Brick Purple", ThemeCategory::RetroHandheld, [18, 14, 28], [30, 24, 46], [248, 246, 255], [186, 176, 214], [154, 114, 245], [232, 121, 249], true, false),
    td("dmg-01-classic-olive", "DMG-01 Classic Olive", ThemeCategory::RetroHandheld, [202, 208, 166], [186, 194, 148], [24, 42, 24], [58, 80, 48], [132, 34, 62], [44, 64, 124], false, true),
    td("gb-pocket-silver", "Game Boy Pocket Silver", ThemeCategory::RetroHandheld, [212, 216, 218], [194, 199, 202], [28, 31, 34], [84, 90, 96], [185, 28, 28], [55, 65, 81], false, true),
    td("gbc-atomic-purple", "GBC Atomic Purple", ThemeCategory::RetroHandheld, [25, 19, 40], [39, 30, 62], [244, 240, 255], [186, 174, 218], [168, 85, 247], [45, 212, 191], true, false),
    td("analogue-glow", "Analogue Glow", ThemeCategory::RetroHandheld, [16, 18, 20], [26, 29, 32], [236, 242, 235], [148, 163, 154], [134, 239, 172], [253, 224, 71], false, false),
    td("famicom-crimson-gold", "Famicom Crimson & Gold", ThemeCategory::RetroHandheld, [26, 14, 14], [42, 22, 22], [250, 242, 228], [208, 184, 156], [198, 40, 40], [217, 164, 65], false, false),
    td("super-famicom-4color", "Super Famicom 4-Color", ThemeCategory::RetroHandheld, [28, 30, 36], [42, 45, 54], [244, 245, 248], [176, 180, 192], [220, 53, 69], [59, 130, 246], false, false),
    td("psp-piano-black-xmb", "PSP Piano Black XMB", ThemeCategory::RetroHandheld, [9, 11, 16], [19, 23, 33], [245, 248, 255], [164, 178, 204], [96, 165, 250], [192, 132, 252], true, false),
    td("ps-vita-sapphire", "PS Vita Sapphire", ThemeCategory::RetroHandheld, [11, 22, 46], [19, 36, 72], [240, 247, 255], [160, 188, 224], [56, 189, 248], [129, 140, 248], true, false),
    td("switch-neon-minimal", "Switch Neon Minimal", ThemeCategory::RetroHandheld, [22, 23, 27], [34, 36, 42], [248, 250, 252], [168, 174, 186], [239, 68, 68], [14, 165, 233], false, false),

    // 3. Classic Hi-Fi & DAP Heritage (10)
    td("sony-walkman-wm-dd9", "Sony Walkman WM-DD9", ThemeCategory::ClassicHiFi, [18, 20, 24], [30, 34, 40], [242, 244, 248], [162, 170, 182], [214, 164, 68], [96, 165, 250], false, false),
    td("walkman-nw-a306-blue", "Walkman NW-A306 Blue", ThemeCategory::ClassicHiFi, [14, 24, 38], [22, 38, 58], [241, 246, 252], [156, 180, 208], [56, 189, 248], [245, 158, 11], true, false),
    td("ipod-classic-5th-white", "iPod Classic 5th White", ThemeCategory::ClassicHiFi, [242, 243, 245], [255, 255, 255], [24, 24, 27], [113, 113, 122], [37, 99, 235], [14, 165, 233], false, true),
    td("ipod-u2-black-red", "iPod U2 Black & Red", ThemeCategory::ClassicHiFi, [10, 10, 12], [22, 22, 26], [248, 248, 250], [164, 164, 174], [220, 38, 38], [248, 113, 113], false, false),
    td("braun-tp1-rams", "Braun TP1 (Dieter Rams)", ThemeCategory::ClassicHiFi, [236, 234, 228], [246, 244, 239], [28, 28, 26], [108, 106, 100], [217, 91, 38], [75, 85, 99], false, true),
    td("te-op-1", "Teenage Eng. OP-1", ThemeCategory::ClassicHiFi, [228, 230, 232], [242, 243, 245], [26, 28, 32], [102, 108, 118], [249, 115, 22], [59, 130, 246], false, true),
    td("mcintosh-vacuum-tube", "McIntosh Vacuum Tube", ThemeCategory::ClassicHiFi, [8, 12, 16], [16, 23, 30], [238, 246, 252], [146, 168, 188], [34, 197, 94], [56, 189, 248], false, false),
    td("marantz-champagne-gold", "Marantz Champagne Gold", ThemeCategory::ClassicHiFi, [24, 21, 18], [38, 34, 29], [248, 243, 232], [192, 178, 152], [212, 175, 95], [56, 189, 248], false, false),
    td("naim-olive-black", "Naim Olive & Black", ThemeCategory::ClassicHiFi, [14, 16, 14], [24, 28, 24], [238, 244, 236], [156, 168, 152], [74, 222, 128], [163, 230, 53], false, false),
    td("astell-kern-copper", "Astell&Kern Copper", ThemeCategory::ClassicHiFi, [18, 15, 14], [30, 25, 23], [248, 242, 238], [186, 168, 158], [198, 122, 82], [217, 154, 108], true, false),

    // 4. Developer & Editor Palettes (10)
    td("nordic-slate", "Nordic Slate (Nord)", ThemeCategory::DeveloperPalettes, [46, 52, 64], [59, 66, 82], [236, 239, 244], [216, 222, 233], [136, 192, 208], [129, 161, 193], true, false),
    td("gruvbox-dark", "Gruvbox Dark", ThemeCategory::DeveloperPalettes, [40, 40, 40], [50, 48, 47], [235, 219, 178], [189, 174, 147], [250, 189, 47], [254, 128, 25], false, false),
    td("gruvbox-light", "Gruvbox Light", ThemeCategory::DeveloperPalettes, [251, 241, 199], [242, 229, 188], [60, 56, 54], [124, 111, 100], [181, 118, 20], [175, 58, 3], false, true),
    td("catppuccin-mocha", "Catppuccin Mocha", ThemeCategory::DeveloperPalettes, [30, 30, 46], [49, 50, 68], [205, 214, 244], [166, 173, 200], [203, 166, 247], [137, 180, 250], true, false),
    td("catppuccin-latte", "Catppuccin Latte", ThemeCategory::DeveloperPalettes, [239, 241, 245], [230, 233, 239], [76, 79, 105], [108, 111, 133], [136, 57, 239], [30, 102, 245], true, true),
    td("tokyo-night-storm", "Tokyo Night Storm", ThemeCategory::DeveloperPalettes, [36, 40, 59], [47, 53, 77], [192, 202, 245], [154, 165, 206], [122, 162, 247], [187, 154, 247], true, false),
    td("rose-pine-moon", "Rose Pine Moon", ThemeCategory::DeveloperPalettes, [35, 33, 54], [42, 39, 63], [224, 222, 244], [144, 140, 170], [234, 154, 151], [196, 167, 231], true, false),
    td("dracula-pro", "Dracula Pro", ThemeCategory::DeveloperPalettes, [34, 33, 44], [48, 46, 62], [248, 248, 242], [172, 168, 198], [149, 128, 255], [255, 128, 191], true, false),
    td("solarized-dark", "Solarized Dark", ThemeCategory::DeveloperPalettes, [0, 43, 54], [7, 54, 66], [238, 232, 213], [147, 161, 161], [38, 139, 210], [42, 161, 152], false, false),
    td("kanagawa-wave", "Kanagawa Wave", ThemeCategory::DeveloperPalettes, [31, 31, 40], [42, 42, 55], [220, 215, 186], [166, 166, 156], [126, 156, 216], [220, 165, 97], true, false),

    // 5. Analog Media & Studio Gear (6)
    td("tdk-sax-cassette", "TDK SA-X Cassette", ThemeCategory::AnalogStudio, [22, 24, 28], [34, 37, 44], [244, 245, 248], [174, 180, 190], [218, 174, 72], [220, 68, 55], false, false),
    td("maxell-xl-ii-gold", "Maxell XL-II Gold", ThemeCategory::AnalogStudio, [20, 18, 14], [34, 30, 22], [248, 242, 224], [194, 180, 148], [226, 178, 62], [234, 118, 48], false, false),
    td("vinyl-wax-warm", "Vinyl Wax Warm", ThemeCategory::AnalogStudio, [18, 16, 15], [30, 27, 25], [245, 238, 228], [186, 172, 158], [214, 128, 64], [232, 176, 104], true, false),
    td("reel-to-reel-tape", "Reel-to-Reel Tape", ThemeCategory::AnalogStudio, [24, 26, 28], [38, 41, 45], [238, 240, 242], [164, 170, 178], [192, 198, 206], [217, 119, 6], false, false),
    td("studer-tape-deck", "Studer Tape Deck", ThemeCategory::AnalogStudio, [32, 34, 38], [46, 49, 55], [242, 243, 245], [178, 182, 190], [239, 83, 62], [245, 188, 66], false, false),
    td("neve-console-blue", "Neve Console Blue", ThemeCategory::AnalogStudio, [26, 38, 52], [38, 54, 74], [240, 246, 252], [168, 186, 206], [224, 88, 72], [96, 165, 250], false, false),

    // 6. Atmospheric Moods (5)
    td("midnight-rain", "Midnight Rain", ThemeCategory::AtmosphericMoods, [11, 16, 26], [19, 28, 44], [236, 244, 252], [148, 172, 198], [72, 168, 224], [129, 140, 248], true, false),
    td("kyoto-moss", "Kyoto Moss", ThemeCategory::AtmosphericMoods, [16, 24, 19], [25, 38, 30], [236, 244, 235], [156, 178, 160], [116, 184, 122], [190, 212, 134], true, false),
    td("sakura-mist", "Sakura Mist", ThemeCategory::AtmosphericMoods, [28, 20, 26], [42, 30, 39], [252, 242, 247], [202, 174, 188], [236, 136, 168], [192, 148, 232], true, false),
    td("desert-sand", "Desert Sand", ThemeCategory::AtmosphericMoods, [34, 26, 20], [50, 38, 30], [248, 240, 228], [198, 178, 156], [216, 134, 72], [232, 182, 114], true, false),
    td("arctic-ice", "Arctic Ice", ThemeCategory::AtmosphericMoods, [14, 24, 30], [22, 37, 46], [238, 248, 252], [158, 190, 204], [103, 212, 232], [148, 198, 248], true, false),
];

#[must_use]
pub fn find_theme_index(slug: &str) -> Option<usize> {
    THEMES.iter().position(|t| t.slug == slug)
}
