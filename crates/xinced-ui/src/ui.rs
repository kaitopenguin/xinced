use crate::asset_worker::{AssetRequest, AssetWorker};
use crate::assets::{CoverArtBundle, IconSet};
use crate::i18n::{self, BackdropStyle, CassetteFinish, DiscStyle, Language, UiSettings};
use crate::input::{ActionEvent, InputLayoutMode};
use crate::ipc_client::IpcClient;
use crate::lyrics::{LyricLine, LyricWord, ParsedLyrics};
use crate::text::{FontEngine, FontFace};
use crate::theme::{
    draw_rounded_border, fill_rounded_rect_aa, LyricsBlurLevel, Spring, ThemeColors, ThemeId,
    ACCENT_AMBER,
};
use crate::themes_registry::{ThemeCategory, THEMES};
use crate::views::{
    render_audiophile_telemetry, render_cassette_view, render_dual_vu_meter,
    render_startup_scan_view, render_theatre_view, render_vinyl_turntable,
    render_visualizer_studio, VisualizerStyle, VuBallistics,
};
use sdl2::pixels::Color;
use sdl2::rect::Rect;
use sdl2::render::{BlendMode, Canvas};
use sdl2::video::Window;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;
use std::time::Instant;
use xinced_proto::{
    ClientRequest, DaemonResponse, DaemonState, EqPreset, RepeatMode, TrackMeta,
};

pub const WIN_W: i32 = 1024;
pub const WIN_H: i32 = 768;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Library,
    NowPlaying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NowPlayingMode {
    SplitView,
    FullscreenLyrics,
    TheatreView,
    VisualizerStudio,
    DualAnalogVuMeter,
    Cassette,
    VinylTurntable,
    AudiophileTelemetry,
}

impl NowPlayingMode {
    #[must_use]
    pub const fn bit(self) -> u8 {
        match self {
            Self::SplitView => 1 << 0,
            Self::FullscreenLyrics => 1 << 1,
            Self::TheatreView => 1 << 2,
            Self::VisualizerStudio => 1 << 3,
            Self::DualAnalogVuMeter => 1 << 4,
            Self::Cassette => 1 << 5,
            Self::VinylTurntable => 1 << 6,
            Self::AudiophileTelemetry => 1 << 7,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::SplitView => "Split View",
            Self::FullscreenLyrics => "Only Lyrics",
            Self::TheatreView => "Theatre View",
            Self::VisualizerStudio => "Visualizer Studio",
            Self::DualAnalogVuMeter => "Dual Analog VU",
            Self::Cassette => "Walkman Cassette",
            Self::VinylTurntable => "Vinyl Turntable",
            Self::AudiophileTelemetry => "Audiophile Telemetry",
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::SplitView => Self::FullscreenLyrics,
            Self::FullscreenLyrics => Self::TheatreView,
            Self::TheatreView => Self::VisualizerStudio,
            Self::VisualizerStudio => Self::DualAnalogVuMeter,
            Self::DualAnalogVuMeter => Self::Cassette,
            Self::Cassette => Self::VinylTurntable,
            Self::VinylTurntable => Self::AudiophileTelemetry,
            Self::AudiophileTelemetry => Self::SplitView,
        }
    }

    #[must_use]
    pub fn next_enabled(self, mask: u8) -> Self {
        let mut cur = self;
        for _ in 0..8 {
            cur = cur.next();
            if (mask & cur.bit()) != 0 {
                return cur;
            }
        }
        Self::SplitView
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryTab {
    Folders,
    Albums,
    Artists,
    Songs,
    SmartLists,
}

impl LibraryTab {
    pub const ALL: [Self; 5] = [
        Self::Folders,
        Self::Albums,
        Self::Artists,
        Self::Songs,
        Self::SmartLists,
    ];

    #[must_use]
    pub const fn label_with(self, lang: Language) -> &'static str {
        let s = i18n::strings(lang);
        match self {
            Self::Folders => s.folders,
            Self::Albums => s.albums,
            Self::Artists => s.artists,
            Self::Songs => s.songs,
            Self::SmartLists => s.smart_lists,
        }
    }

    #[must_use]
    pub const fn icon_name(self) -> &'static str {
        match self {
            Self::Folders => "folder",
            Self::Albums => "album",
            Self::Artists => "artist",
            Self::Songs => "music_note",
            Self::SmartLists => "playlist",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Alpha,
    Year,
    Artist,
    HiResFirst,
    PlayCount,
    RecentlyAdded,
}

impl SortOrder {
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Alpha => Self::Artist,
            Self::Artist => Self::HiResFirst,
            Self::HiResFirst => Self::PlayCount,
            Self::PlayCount => Self::RecentlyAdded,
            Self::RecentlyAdded => Self::Year,
            Self::Year => Self::Alpha,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Alpha => "A–Z",
            Self::Year => "Year",
            Self::Artist => "Artist",
            Self::HiResFirst => "Hi-Res First",
            Self::PlayCount => "Most Played",
            Self::RecentlyAdded => "Recently Added",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    AudioDac,
    AudioLab,
    Appearance,
    Lyrics,
    PowerCool,
    Controls,
}

impl SettingsTab {
    pub const ALL: [Self; 6] = [
        Self::AudioDac,
        Self::AudioLab,
        Self::Appearance,
        Self::Lyrics,
        Self::PowerCool,
        Self::Controls,
    ];

    #[must_use]
    pub const fn label_with(self, lang: Language) -> &'static str {
        let s = i18n::strings(lang);
        match self {
            Self::AudioDac => s.tab_audio_dac,
            Self::AudioLab => s.tab_audio_lab,
            Self::Appearance => s.tab_appearance,
            Self::Lyrics => s.tab_lyrics,
            Self::PowerCool => s.tab_power_cool,
            Self::Controls => s.tab_controls,
        }
    }

    #[must_use]
    pub const fn row_count(self) -> usize {
        match self {
            Self::AudioDac => 8,
            Self::AudioLab => 7,
            Self::Appearance => 10,
            Self::Lyrics => 7,
            Self::PowerCool => 7,
            Self::Controls => 7,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayModal {
    None,
    EqDsp { row: usize },
    Theme { row: usize },
    Settings { tab: usize, row: usize },
    ContextMenu { row: usize },
    ExitConfirm { row: usize },
    SortSearch {
        mode_search: bool,
        kbd_row: usize,
        kbd_col: usize,
    },
}

#[derive(Debug, Clone)]
pub enum ListRow {
    Group {
        title: String,
        subtitle: String,
        track_ids: Vec<u32>,
    },
    Track(u32),
}

const KBD_ROWS: [&str; 4] = ["ABCDEFGHIJ", "KLMNOPQRST", "UVWXYZ0123", "456789 _<-"];

pub struct AppState<'a> {
    pub screen: Screen,
    pub np_mode: NowPlayingMode,
    pub prev_np_mode: NowPlayingMode,
    pub mode_fade: f32,
    pub lib_tab: LibraryTab,
    pub sort_order: SortOrder,
    pub search_query: String,
    pub group_filter: Option<String>,
    pub group_tracks: Vec<u32>,
    pub selected_idx: usize,
    pub sidebar_focused: bool,
    pub sidebar_idx: usize,
    pub list_scroll: Spring,
    pub lyric_scroll: Spring,
    pub overlay: OverlayModal,
    pub hold_locked: bool,
    pub screen_off: bool,
    pub seeking_active: bool,
    pub seek_hide_at: Instant,
    pub last_input_at: Instant,
    pub tracks: Vec<TrackMeta>,
    pub rows: Vec<ListRow>,
    pub daemon: DaemonState,
    pub last_pos_sync_at: Instant,
    last_smooth_pos_ms: u64,
    smooth_clock_pos_ms: f64,
    last_smooth_track_id: Option<u32>,
    optimistic_position_ms: Option<u64>,
    last_seek_instant: Option<Instant>,
    pub input_layout: InputLayoutMode,
    pub input_diag: String,
    pub lyrics: ParsedLyrics,
    pub loaded_lyrics_track: u32,
    pub requested_assets_track: u32,
    glyph_prewarm_cursor: usize,
    prewarm_done_for_track: Option<u32>,
    pub asset_worker: AssetWorker,
    wrapped_lyrics: Vec<Vec<WrappedSubLine>>,
    wrapped_cache_key: Option<(u32, NowPlayingMode)>,
    pub cover: CoverArtBundle<'a>,
    pub theme: ThemeId,
    pub ui_cfg: UiSettings,
    pub language: Language,
    pub backdrop_style: BackdropStyle,
    pub cassette_finish: CassetteFinish,
    pub disc_style: DiscStyle,
    pub orbital_time: f32,
    pub vu_ballistics: VuBallistics,
    pub vinyl_angle: f64,
    pub vinyl_rpm_factor: f64,
    pub tonearm_angle: f64,
    pub theatre_wake_at: Instant,
    pub peq_selected_band: usize,
    active_lyric_line_id: Option<usize>,
    past_lyric_line_id: Option<usize>,
    past_line_fade_at: Instant,
    pub lyrics_blur: LyricsBlurLevel,
    pub lyrics_offset_ms: i64,
    pub eco_mode: bool,
    pub auto_screen_off_secs: u16,
    backdrop_dirty: bool,
    hud_blur_rect: Rect,
    hud_theme_rect: Rect,
    pub cassette_angle: f64,
    pub cassette_heart_rect: Rect,
    pub top_power_focused: bool,
    pub startup_scan_visible: bool,
    pub scan_hidden_to_bg: bool,
    pub scan_sweep_phase: f32,
    pub scan_started_at: Instant,
    pub pending_exit: bool,
    pub battery_bars: u8,
    pub last_batt_check: Instant,
    pub status_toast: Option<(String, Instant)>,
}

impl<'a> AppState<'a> {
    pub fn new(cover: CoverArtBundle<'a>) -> Self {
        let now = Instant::now();
        let ui_cfg = UiSettings::load();
        Self {
            screen: Screen::Library,
            np_mode: NowPlayingMode::SplitView,
            prev_np_mode: NowPlayingMode::SplitView,
            mode_fade: 1.0,
            lib_tab: LibraryTab::Songs,
            sort_order: SortOrder::Alpha,
            search_query: String::new(),
            group_filter: None,
            group_tracks: Vec::new(),
            selected_idx: 0,
            sidebar_focused: false,
            sidebar_idx: 3,
            list_scroll: Spring::new(0.0),
            lyric_scroll: Spring::new(0.0),
            overlay: OverlayModal::None,
            hold_locked: false,
            screen_off: false,
            seeking_active: false,
            seek_hide_at: now,
            last_input_at: now,
            tracks: Vec::new(),
            rows: Vec::new(),
            daemon: DaemonState::default(),
            last_pos_sync_at: now,
            last_smooth_pos_ms: 0,
            smooth_clock_pos_ms: 0.0,
            last_smooth_track_id: None,
            optimistic_position_ms: None,
            last_seek_instant: None,
            input_layout: InputLayoutMode::TrimUiBrickPro,
            input_diag: String::from("Press any button to inspect raw code"),
            lyrics: ParsedLyrics::default(),
            loaded_lyrics_track: 0,
            requested_assets_track: 0,
            glyph_prewarm_cursor: 0,
            prewarm_done_for_track: None,
            asset_worker: AssetWorker::new(),
            wrapped_lyrics: Vec::new(),
            wrapped_cache_key: None,
            cover,
            theme: ThemeId::from_slug(&ui_cfg.theme_slug),
            language: ui_cfg.language,
            backdrop_style: ui_cfg.backdrop_style,
            cassette_finish: ui_cfg.cassette_finish,
            disc_style: ui_cfg.disc_style,
            orbital_time: 0.0,
            vu_ballistics: VuBallistics::default(),
            vinyl_angle: 0.0,
            vinyl_rpm_factor: 0.0,
            tonearm_angle: 1.48,
            theatre_wake_at: now,
            peq_selected_band: 0,
            ui_cfg,
            active_lyric_line_id: None,
            past_lyric_line_id: None,
            past_line_fade_at: now,
            lyrics_blur: LyricsBlurLevel::Deep,
            lyrics_offset_ms: 0,
            eco_mode: true,
            auto_screen_off_secs: 0,
            backdrop_dirty: false,
            hud_blur_rect: Rect::new(WIN_W - 506, 15, 118, 26),
            hud_theme_rect: Rect::new(WIN_W - 380, 15, 170, 26),
            cassette_angle: 0.0,
            cassette_heart_rect: Rect::new(0, 0, 0, 0),
            top_power_focused: false,
            startup_scan_visible: false,
            scan_hidden_to_bg: false,
            scan_sweep_phase: 0.0,
            scan_started_at: now,
            pending_exit: false,
            battery_bars: read_system_battery_bars(),
            last_batt_check: now,
            status_toast: None,
        }
    }

    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.status_toast = Some((msg.into(), Instant::now()));
    }

    fn save_ui_settings(&mut self) {
        self.ui_cfg.language = self.language;
        self.ui_cfg.backdrop_style = self.backdrop_style;
        self.ui_cfg.cassette_finish = self.cassette_finish;
        self.ui_cfg.disc_style = self.disc_style;
        self.ui_cfg.theme_slug = self.theme.slug().to_string();
        self.ui_cfg.auto_screen_off_secs = self.auto_screen_off_secs;
        self.ui_cfg.save();
    }

    pub fn jump_to_time(&mut self, position_ms: u64) {
        let clamped = if self.daemon.duration_ms > 0 {
            position_ms.min(self.daemon.duration_ms)
        } else {
            position_ms
        };
        self.last_smooth_pos_ms = clamped;
        self.smooth_clock_pos_ms = clamped as f64;
        let adj = (clamped as i64 + self.lyrics_offset_ms).max(0) as u64;
        let active = self.lyrics.active_line_index(adj);
        self.active_lyric_line_id = active;
        self.past_lyric_line_id = None;

        let (_, _, _, _, _, subline_h, para_gap) = lyric_pane_layout(self.np_mode);
        let mut y_acc = 0.0_f32;
        if let Some(act_idx) = active {
            for (idx, wrapped) in self.wrapped_lyrics.iter().enumerate() {
                if idx == act_idx {
                    break;
                }
                let lines_cnt = wrapped.len().max(1) as f32;
                y_acc += lines_cnt * subline_h as f32 + para_gap as f32;
            }
            self.glyph_prewarm_cursor = act_idx.saturating_sub(1);
        } else {
            self.glyph_prewarm_cursor = 0;
        }
        self.lyric_scroll.target = y_acc;
        self.lyric_scroll.value = y_acc;
    }

    pub fn sync_daemon_state(&mut self, mut st: DaemonState) {
        if st.scan_active {
            if !self.scan_hidden_to_bg {
                self.startup_scan_visible = true;
            }
        } else {
            self.scan_hidden_to_bg = false;
            if self.startup_scan_visible && self.scan_started_at.elapsed().as_millis() > 250 {
                self.startup_scan_visible = false;
            }
        }

        let track_changed = st.current_track_id != self.last_smooth_track_id;
        if track_changed {
            self.optimistic_position_ms = None;
            self.last_seek_instant = None;
        }

        if let (Some(opt_ms), Some(seek_at)) = (self.optimistic_position_ms, self.last_seek_instant) {
            let within_window = seek_at.elapsed() < std::time::Duration::from_millis(120);
            let stale_snapshot = st.position_ms.abs_diff(opt_ms) > 350;
            if within_window && stale_snapshot {
                let keep_ms = self.smooth_pos_ms();
                st.position_ms = keep_ms;
                self.daemon = st;
                self.last_pos_sync_at = Instant::now();
                return;
            }
            self.optimistic_position_ms = None;
            self.last_seek_instant = None;
        }

        let cur_u64 = self.smooth_clock_pos_ms.round().max(0.0) as u64;
        let jumped = st.position_ms.abs_diff(cur_u64) > 350;
        if track_changed || !st.is_playing || jumped {
            self.last_smooth_track_id = st.current_track_id;
            self.last_smooth_pos_ms = st.position_ms;
            self.smooth_clock_pos_ms = st.position_ms as f64;
            if jumped && !track_changed {
                let pos = st.position_ms;
                self.daemon = st;
                self.jump_to_time(pos);
                self.last_pos_sync_at = Instant::now();
                return;
            }
        } else {
            // Smooth PLL phase-lock: eliminates 80ms IPC / 42ms ALSA buffer jitter
            let err = st.position_ms as f64 - self.smooth_clock_pos_ms;
            self.smooth_clock_pos_ms = (self.smooth_clock_pos_ms + err * 0.18).max(0.0);
            self.last_smooth_pos_ms = st.position_ms;
        }
        self.daemon = st;
        self.last_pos_sync_at = Instant::now();
    }

    /// Monotonic PLL-interpolated playback position for butter-smooth 30/60fps lyrics sweep.
    #[must_use]
    pub fn smooth_pos_ms(&self) -> u64 {
        if !self.daemon.is_playing {
            return self.optimistic_position_ms.unwrap_or(self.daemon.position_ms);
        }
        let dur = self.daemon.duration_ms;
        let pos = self.smooth_clock_pos_ms.round().max(0.0) as u64;
        if dur > 0 {
            pos.min(dur)
        } else {
            pos
        }
    }

    /// Smooth playback position adjusted by user's lyrics sync offset.
    #[must_use]
    pub fn lyrics_pos_ms(&self) -> u64 {
        let base = self.smooth_pos_ms() as i64;
        (base + self.lyrics_offset_ms).max(0) as u64
    }

    #[must_use]
    pub fn current_track(&self) -> Option<&TrackMeta> {
        let id = self.daemon.current_track_id?;
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn rebuild_rows(&mut self) {
        self.rows.clear();
        let q = fold_vietnamese(&self.search_query);

        if let Some(_grp) = &self.group_filter {
            let mut filtered: Vec<&TrackMeta> = self
                .group_tracks
                .iter()
                .filter_map(|id| self.tracks.iter().find(|t| t.id == *id))
                .filter(|t| matches_query(t, &q))
                .collect();
            filtered.sort_by_key(|t| (t.disc_number, t.track_number, t.title.clone()));
            for t in filtered {
                self.rows.push(ListRow::Track(t.id));
            }
            self.selected_idx = self.selected_idx.min(self.rows.len().saturating_sub(1));
            return;
        }

        match self.lib_tab {
            LibraryTab::Songs => {
                let mut list: Vec<&TrackMeta> = self
                    .tracks
                    .iter()
                    .filter(|t| matches_query(t, &q))
                    .collect();
                sort_tracks(&mut list, self.sort_order);
                for t in list {
                    self.rows.push(ListRow::Track(t.id));
                }
            }
            LibraryTab::Albums => {
                let mut map: BTreeMap<String, Vec<&TrackMeta>> = BTreeMap::new();
                for t in &self.tracks {
                    if matches_query(t, &q) {
                        map.entry(t.album.clone()).or_default().push(t);
                    }
                }
                for (album, mut list) in map {
                    list.sort_by_key(|t| (t.disc_number, t.track_number));
                    let artist = list
                        .first()
                        .map_or_else(String::new, |t| t.album_artist.clone());
                    let year_str = list
                        .first()
                        .and_then(|t| t.year)
                        .map_or_else(String::new, |y| format!(" · {y}"));
                    let ids = list.iter().map(|t| t.id).collect::<Vec<_>>();
                    self.rows.push(ListRow::Group {
                        title: album,
                        subtitle: format!("{artist}{year_str} · {} tracks", ids.len()),
                        track_ids: ids,
                    });
                }
            }
            LibraryTab::Artists => {
                let mut map: BTreeMap<String, Vec<&TrackMeta>> = BTreeMap::new();
                for t in &self.tracks {
                    if matches_query(t, &q) {
                        for art in &t.artists {
                            map.entry(art.clone()).or_default().push(t);
                        }
                    }
                }
                for (artist, list) in map {
                    let albums: BTreeSet<&str> = list.iter().map(|t| t.album.as_str()).collect();
                    let ids = list.iter().map(|t| t.id).collect::<Vec<_>>();
                    self.rows.push(ListRow::Group {
                        title: artist,
                        subtitle: format!("{} albums · {} tracks", albums.len(), ids.len()),
                        track_ids: ids,
                    });
                }
            }
            LibraryTab::Folders => {
                let mut map: BTreeMap<String, Vec<&TrackMeta>> = BTreeMap::new();
                for t in &self.tracks {
                    if matches_query(t, &q) {
                        let folder = folder_group_label(&t.path);
                        map.entry(folder).or_default().push(t);
                    }
                }
                for (folder, mut list) in map {
                    list.sort_by_key(|t| (t.disc_number, t.track_number, t.title.clone()));
                    let ids = list.iter().map(|t| t.id).collect::<Vec<_>>();
                    self.rows.push(ListRow::Group {
                        title: folder,
                        subtitle: format!("{} tracks", ids.len()),
                        track_ids: ids,
                    });
                }
            }
            LibraryTab::SmartLists => {
                let s = i18n::strings(self.language);
                let unit = match self.language {
                    Language::En => "tracks",
                    Language::Vi => "bài",
                };
                let favs: Vec<u32> = self
                    .tracks
                    .iter()
                    .filter(|t| t.is_favorite)
                    .map(|t| t.id)
                    .collect();
                self.rows.push(ListRow::Group {
                    title: s.favorites.to_string(),
                    subtitle: format!("{} {unit}", favs.len()),
                    track_ids: favs,
                });

                let mut most = self.tracks.clone();
                most.sort_by(|a, b| b.play_count.cmp(&a.play_count));
                let most_ids: Vec<u32> = most.iter().take(50).map(|t| t.id).collect();
                self.rows.push(ListRow::Group {
                    title: s.most_played.to_string(),
                    subtitle: format!("{} {unit}", most_ids.len()),
                    track_ids: most_ids,
                });

                let mut recent_add = self.tracks.clone();
                recent_add.sort_by(|a, b| b.added_ts.cmp(&a.added_ts));
                let recent_add_ids: Vec<u32> = recent_add.iter().take(50).map(|t| t.id).collect();
                self.rows.push(ListRow::Group {
                    title: s.recently_added.to_string(),
                    subtitle: format!("{} {unit}", recent_add_ids.len()),
                    track_ids: recent_add_ids,
                });

                let mut recent_play = self.tracks.clone();
                recent_play.sort_by(|a, b| b.last_played_ts.cmp(&a.last_played_ts));
                let recent_play_ids: Vec<u32> = recent_play
                    .iter()
                    .filter(|t| t.last_played_ts > 0)
                    .take(50)
                    .map(|t| t.id)
                    .collect();
                self.rows.push(ListRow::Group {
                    title: s.recently_played.to_string(),
                    subtitle: format!("{} {unit}", recent_play_ids.len()),
                    track_ids: recent_play_ids,
                });
            }
        }
        self.selected_idx = self.selected_idx.min(self.rows.len().saturating_sub(1));
    }

    pub fn handle_action(&mut self, act: ActionEvent, ipc: &mut IpcClient) -> bool {
        self.last_input_at = Instant::now();
        self.theatre_wake_at = Instant::now();

        if act == ActionEvent::QuitCombo {
            self.save_ui_settings();
            let _ = ipc.request(&ClientRequest::ShutdownDaemon);
            return true;
        }

        if act == ActionEvent::FnHoldToggle {
            self.hold_locked = !self.hold_locked;
            self.set_toast(if self.hold_locked {
                "HOLD Locked"
            } else {
                "HOLD Unlocked"
            });
            return false;
        }

        if self.hold_locked {
            return false;
        }

        if self.screen_off {
            self.screen_off = false;
            return false;
        }

        if self.startup_scan_visible {
            if act == ActionEvent::B {
                self.scan_hidden_to_bg = true;
                self.startup_scan_visible = false;
            }
            return false;
        }

        if act == ActionEvent::F2 {
            if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::RefreshDac) {
                let name = st.active_dac_name.clone();
                self.sync_daemon_state(st);
                self.set_toast(format!("Clean DAC Reset: {name}"));
            } else {
                self.set_toast("Clean DAC Reset failed");
            }
            return false;
        }

        if act == ActionEvent::Start {
            // Close UI cleanly, keep xincedd running in background!
            self.save_ui_settings();
            ipc.disconnect();
            return true;
        }

        if act == ActionEvent::VolUp || act == ActionEvent::VolDown {
            let delta = if act == ActionEvent::VolUp { 0.05 } else { -0.05 };
            let v = (self.daemon.volume + delta).clamp(0.0, 1.0);
            if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetVolume(v)) {
                let pct = (st.volume * 100.0).round() as u32;
                self.sync_daemon_state(st);
                self.set_toast(format!("Volume {pct}%"));
            }
            return false;
        }

        // Overlay routing first
        match self.overlay.clone() {
            OverlayModal::EqDsp { row } => {
                self.handle_eq_action(act, row, ipc);
                return false;
            }
            OverlayModal::Theme { row } => {
                self.handle_theme_action(act, row);
                return false;
            }
            OverlayModal::Settings { tab, row } => {
                self.handle_settings_action(act, tab, row, ipc);
                return false;
            }
            OverlayModal::ContextMenu { row } => {
                self.handle_context_action(act, row, ipc);
                return false;
            }
            OverlayModal::ExitConfirm { row } => {
                return self.handle_exit_confirm_action(act, row, ipc);
            }
            OverlayModal::SortSearch {
                mode_search,
                kbd_row,
                kbd_col,
            } => {
                self.handle_sort_search_action(act, mode_search, kbd_row, kbd_col);
                return false;
            }
            OverlayModal::None => {}
        }

        // Global shortcuts
        match act {
            ActionEvent::F1 => {
                self.overlay = OverlayModal::EqDsp { row: 0 };
                return false;
            }
            ActionEvent::X => {
                if self.screen == Screen::NowPlaying && self.np_mode == NowPlayingMode::Cassette {
                    self.toggle_current_favorite(ipc);
                    return false;
                }
                self.overlay = OverlayModal::ContextMenu { row: 0 };
                return false;
            }
            _ => {}
        }

        match self.screen {
            Screen::Library => self.handle_library_action(act, ipc),
            Screen::NowPlaying => self.handle_now_playing_action(act, ipc),
        }
        false
    }

    fn toggle_current_favorite(&mut self, ipc: &mut IpcClient) {
        if let Some(tid) = self.daemon.current_track_id {
            let _ = ipc.request(&ClientRequest::ToggleFavorite(tid));
            let mut toggled_fav = None;
            if let Some(t) = self.tracks.iter_mut().find(|t| t.id == tid) {
                t.is_favorite = !t.is_favorite;
                toggled_fav = Some(t.is_favorite);
            }
            if let Some(fav) = toggled_fav {
                self.set_toast(if fav {
                    "Added to Favorites"
                } else {
                    "Removed from Favorites"
                });
            }
        }
    }

    fn confirm_exit_choice(&mut self, choice: usize, ipc: &mut IpcClient) -> bool {
        match choice {
            0 => {
                self.save_ui_settings();
                ipc.disconnect();
                self.pending_exit = true;
                true
            }
            1 => {
                self.save_ui_settings();
                let _ = ipc.request(&ClientRequest::ShutdownDaemon);
                self.pending_exit = true;
                true
            }
            _ => {
                self.overlay = OverlayModal::None;
                false
            }
        }
    }

    fn handle_exit_confirm_action(
        &mut self,
        act: ActionEvent,
        mut row: usize,
        ipc: &mut IpcClient,
    ) -> bool {
        const TOTAL: usize = 3;
        match act {
            ActionEvent::B => {
                self.overlay = OverlayModal::None;
                false
            }
            ActionEvent::Up => {
                row = if row == 0 { TOTAL - 1 } else { row - 1 };
                self.overlay = OverlayModal::ExitConfirm { row };
                false
            }
            ActionEvent::Down => {
                row = (row + 1) % TOTAL;
                self.overlay = OverlayModal::ExitConfirm { row };
                false
            }
            ActionEvent::A => self.confirm_exit_choice(row, ipc),
            _ => false,
        }
    }

    /// Direct mouse click support on the 1024x768 screen for effortless Windows testing.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn handle_screen_click(&mut self, mx: i32, my: i32, ipc: &mut IpcClient) {
        if !(0..WIN_W).contains(&mx) || !(0..WIN_H).contains(&my) {
            return;
        }
        self.last_input_at = Instant::now();
        if self.hold_locked {
            return;
        }
        if self.screen_off {
            self.screen_off = false;
            return;
        }
        if self.startup_scan_visible {
            if (380..644).contains(&mx) && (454..496).contains(&my) {
                self.scan_hidden_to_bg = true;
                self.startup_scan_visible = false;
            }
            return;
        }
        match self.overlay {
            OverlayModal::EqDsp { .. } => {
                let (ox, oy, ow, oh) = (172, 54, 680, 616);
                if !(ox..ox + ow).contains(&mx) || !(oy..oy + oh).contains(&my) {
                    self.overlay = OverlayModal::None;
                    return;
                }
                if my >= oy + 86 {
                    let clicked_row = ((my - (oy + 86)) / 41) as usize;
                    if clicked_row < 12 {
                        let act = if mx >= ox + ow / 2 {
                            ActionEvent::Right
                        } else {
                            ActionEvent::Left
                        };
                        self.handle_eq_action(act, clicked_row, ipc);
                    }
                }
                return;
            }
            OverlayModal::Theme { .. } => {
                let (ox, oy, ow, oh) = (262, 130, 500, 440);
                if !(ox..ox + ow).contains(&mx) || !(oy..oy + oh).contains(&my) {
                    self.overlay = OverlayModal::None;
                    return;
                }
                if my >= oy + 82 {
                    let clicked_row = ((my - (oy + 82)) / 52) as usize;
                    if clicked_row < 6 {
                        if clicked_row < 5 {
                            if let Some(&t) = ThemeId::ALL.get(clicked_row) {
                                self.theme = t;
                                self.backdrop_dirty = true;
                                self.set_toast(format!("Theme: {}", self.theme.label()));
                            }
                        } else {
                            self.lyrics_blur = self.lyrics_blur.next();
                            self.backdrop_dirty = true;
                            self.set_toast(format!("Lyrics Blur: {}", self.lyrics_blur.label()));
                        }
                        self.overlay = OverlayModal::Theme { row: clicked_row };
                    }
                }
                return;
            }
            OverlayModal::Settings { tab, row } => {
                let (ox, oy, ow, oh) = (132, 62, 760, 626);
                if !(ox..ox + ow).contains(&mx) || !(oy..oy + oh).contains(&my) {
                    self.overlay = OverlayModal::None;
                    return;
                }
                // Left category rail (190px wide)
                if mx < ox + 198 && my >= oy + 96 {
                    let clicked_tab = ((my - (oy + 96)) / 48) as usize;
                    if clicked_tab < SettingsTab::ALL.len() {
                        self.overlay = OverlayModal::Settings {
                            tab: clicked_tab,
                            row: 0,
                        };
                    }
                    return;
                }
                // Right settings list
                if mx >= ox + 210 && my >= oy + 132 {
                    let clicked_row = ((my - (oy + 132)) / 47) as usize;
                    let max_rows = SettingsTab::ALL[tab.min(SettingsTab::ALL.len() - 1)].row_count();
                    if clicked_row < max_rows {
                        let dir = if mx < ox + 460 { -1_i32 } else { 1_i32 };
                        self.adjust_setting_row(tab, clicked_row, dir, ipc);
                        self.overlay = OverlayModal::Settings {
                            tab,
                            row: clicked_row,
                        };
                    }
                } else {
                    self.overlay = OverlayModal::Settings { tab, row };
                }
                return;
            }
            OverlayModal::ExitConfirm { .. } => {
                let (ox, oy, ow, oh) = (252, 229, 520, 310);
                if !(ox..ox + ow).contains(&mx) || !(oy..oy + oh).contains(&my) {
                    self.overlay = OverlayModal::None;
                    return;
                }
                if my >= oy + 58 {
                    let clicked_row = ((my - (oy + 58)) / 78) as usize;
                    if clicked_row < 3 {
                        self.confirm_exit_choice(clicked_row, ipc);
                    }
                }
                return;
            }
            OverlayModal::ContextMenu { .. } => {
                let (ox, oy, ow, oh) = (292, 160, 440, 396);
                if !(ox..ox + ow).contains(&mx) || !(oy..oy + oh).contains(&my) {
                    self.overlay = OverlayModal::None;
                    return;
                }
                if my >= oy + 66 {
                    let clicked_row = ((my - (oy + 66)) / 44) as usize;
                    if clicked_row < 7 {
                        self.handle_context_action(ActionEvent::A, clicked_row, ipc);
                    }
                }
                return;
            }
            OverlayModal::SortSearch { .. } => {
                let (ox, oy, ow, oh) = (192, 150, 640, 430);
                if !(ox..ox + ow).contains(&mx) || !(oy..oy + oh).contains(&my) {
                    self.overlay = OverlayModal::None;
                }
                return;
            }
            OverlayModal::None => {}
        }

        // Top-left Power button click in Library rail (x=12..52, y=12..52)
        if self.screen == Screen::Library && (12..52).contains(&mx) && (12..52).contains(&my) {
            self.top_power_focused = false;
            self.overlay = OverlayModal::ExitConfirm { row: 0 };
            return;
        }

        match self.screen {
            Screen::Library => {
                // Clickable Theme pill in top-right header -> opens Theme modal
                if (WIN_W - 228..WIN_W - 28).contains(&mx) && (32..72).contains(&my) {
                    let cur_row = ThemeId::ALL
                        .iter()
                        .position(|&t| t == self.theme)
                        .unwrap_or(0);
                    self.overlay = OverlayModal::Theme { row: cur_row };
                    return;
                }
                // Left rail tabs
                if mx < 64 {
                    for (i, tab) in LibraryTab::ALL.iter().enumerate() {
                        let ty = 66 + i as i32 * 52;
                        if (ty..ty + 44).contains(&my) {
                            self.lib_tab = *tab;
                            self.sidebar_idx = i;
                            self.sidebar_focused = false;
                            self.group_filter = None;
                            self.selected_idx = 0;
                            self.rebuild_rows();
                            return;
                        }
                    }
                    if (WIN_H - 232..WIN_H - 188).contains(&my) {
                        self.sidebar_idx = 5;
                        self.sidebar_focused = false;
                        let cur_row = ThemeId::ALL
                            .iter()
                            .position(|&t| t == self.theme)
                            .unwrap_or(0);
                        self.overlay = OverlayModal::Theme { row: cur_row };
                        return;
                    }
                    if (WIN_H - 186..WIN_H - 142).contains(&my) {
                        self.sidebar_idx = 6;
                        self.sidebar_focused = false;
                        self.overlay = OverlayModal::Settings { tab: 0, row: 0 };
                        return;
                    }
                    if (WIN_H - 140..WIN_H - 96).contains(&my) {
                        self.sidebar_idx = 7;
                        self.sidebar_focused = false;
                        self.overlay = OverlayModal::EqDsp { row: 0 };
                        return;
                    }
                    if (WIN_H - 94..WIN_H - 50).contains(&my) {
                        self.sidebar_idx = 8;
                        self.sidebar_focused = false;
                        self.overlay = OverlayModal::SortSearch {
                            mode_search: true,
                            kbd_row: 0,
                            kbd_col: 0,
                        };
                        return;
                    }
                }
                // Mini-player bar at bottom -> switch to Now Playing
                if my >= WIN_H - 96 && mx >= 64 && self.daemon.current_track_id.is_some() {
                    if (WIN_W / 2 - 24..WIN_W / 2 + 24).contains(&mx) {
                        if let Ok(DaemonResponse::State(st)) =
                            ipc.request(&ClientRequest::TogglePlayPause)
                        {
                            self.sync_daemon_state(st);
                        }
                    } else {
                        self.screen = Screen::NowPlaying;
                    }
                    return;
                }
                // List rows
                let list_y = 118;
                let list_h = 540;
                if mx >= 88 && (list_y..list_y + list_h).contains(&my) && !self.rows.is_empty() {
                    let scroll_y = self.list_scroll.value.round() as i32;
                    let idx = ((my - list_y + scroll_y) / 56) as usize;
                    if idx < self.rows.len() {
                        self.selected_idx = idx;
                        self.handle_library_action(ActionEvent::A, ipc);
                    }
                }
            }
            Screen::NowPlaying => {
                if self.np_mode == NowPlayingMode::FullscreenLyrics {
                    if (self.hud_theme_rect.x()..self.hud_theme_rect.x() + self.hud_theme_rect.width() as i32)
                        .contains(&mx)
                        && (self.hud_theme_rect.y() - 4..self.hud_theme_rect.y() + self.hud_theme_rect.height() as i32 + 4)
                            .contains(&my)
                    {
                        let cur_row = ThemeId::ALL
                            .iter()
                            .position(|&t| t == self.theme)
                            .unwrap_or(0);
                        self.overlay = OverlayModal::Theme { row: cur_row };
                        return;
                    }
                    if (self.hud_blur_rect.x()..self.hud_blur_rect.x() + self.hud_blur_rect.width() as i32)
                        .contains(&mx)
                        && (self.hud_blur_rect.y() - 4..self.hud_blur_rect.y() + self.hud_blur_rect.height() as i32 + 4)
                            .contains(&my)
                    {
                        self.lyrics_blur = self.lyrics_blur.next();
                        self.backdrop_dirty = true;
                        self.set_toast(format!("Lyrics Blur: {}", self.lyrics_blur.label()));
                        return;
                    }
                }
                if self.np_mode == NowPlayingMode::Cassette
                    && (self.cassette_heart_rect.x()
                        ..self.cassette_heart_rect.x() + self.cassette_heart_rect.width() as i32)
                        .contains(&mx)
                    && (self.cassette_heart_rect.y()
                        ..self.cassette_heart_rect.y() + self.cassette_heart_rect.height() as i32)
                        .contains(&my)
                {
                    self.toggle_current_favorite(ipc);
                    return;
                }
                if self.np_mode == NowPlayingMode::SplitView {
                    let art_x = 40;
                    let meta_y = 456;
                    // Heart icon
                    if (art_x + 300..art_x + 350).contains(&mx)
                        && (meta_y..meta_y + 38).contains(&my)
                    {
                        if let Some(tid) = self.daemon.current_track_id {
                            let _ = ipc.request(&ClientRequest::ToggleFavorite(tid));
                            if let Some(t) = self.tracks.iter_mut().find(|t| t.id == tid) {
                                t.is_favorite = !t.is_favorite;
                            }
                        }
                        return;
                    }
                    // Progress bar click-to-seek
                    let bar_y = meta_y + 110;
                    if (art_x..art_x + 340).contains(&mx)
                        && (bar_y - 12..bar_y + 16).contains(&my)
                        && self.daemon.duration_ms > 0
                    {
                        let frac = ((mx - art_x) as f64 / 340.0).clamp(0.0, 1.0);
                        let target_ms = (frac * self.daemon.duration_ms as f64).round() as u64;
                        self.perform_seek_abs(target_ms, ipc);
                        return;
                    }
                    // Transport controls
                    let ctrl_y = bar_y + 42;
                    if (ctrl_y - 8..ctrl_y + 40).contains(&my) {
                        if (art_x + 26..art_x + 74).contains(&mx) {
                            self.handle_now_playing_action(ActionEvent::Select, ipc);
                        } else if (art_x + 86..art_x + 134).contains(&mx) {
                            self.handle_now_playing_action(ActionEvent::L1, ipc);
                        } else if (art_x + 142..art_x + 198).contains(&mx) {
                            self.handle_now_playing_action(ActionEvent::A, ipc);
                        } else if (art_x + 206..art_x + 254).contains(&mx) {
                            self.handle_now_playing_action(ActionEvent::R1, ipc);
                        } else if (art_x + 266..art_x + 314).contains(&mx) {
                            if let Ok(DaemonResponse::State(st)) =
                                ipc.request(&ClientRequest::CycleRepeat)
                            {
                                let lbl = st.repeat_mode.label();
                                self.sync_daemon_state(st);
                                self.set_toast(format!("Repeat: {lbl}"));
                            }
                        }
                    }
                }
            }
        }
    }

    fn handle_library_action(&mut self, act: ActionEvent, ipc: &mut IpcClient) {
        if self.top_power_focused {
            match act {
                ActionEvent::A | ActionEvent::B => {
                    self.top_power_focused = false;
                    self.overlay = OverlayModal::ExitConfirm { row: 0 };
                }
                ActionEvent::Down => {
                    self.top_power_focused = false;
                }
                ActionEvent::Left => {
                    self.top_power_focused = false;
                    self.sidebar_focused = true;
                    self.sidebar_idx = 0;
                }
                ActionEvent::Right => {
                    self.top_power_focused = false;
                }
                ActionEvent::Y => {
                    if self.daemon.current_track_id.is_some() {
                        self.top_power_focused = false;
                        self.screen = Screen::NowPlaying;
                    }
                }
                _ => {}
            }
            return;
        }

        if self.sidebar_focused {
            const SIDEBAR_ITEMS: usize = 9; // 0..4: LibraryTab, 5: Theme, 6: Settings, 7: EQ, 8: Search
            match act {
                ActionEvent::Up => {
                    if self.sidebar_idx == 0 {
                        self.sidebar_focused = false;
                        self.top_power_focused = true;
                        return;
                    }
                    self.sidebar_idx -= 1;
                    if let Some(&tab) = LibraryTab::ALL.get(self.sidebar_idx) {
                        self.lib_tab = tab;
                        self.group_filter = None;
                        self.selected_idx = 0;
                        self.rebuild_rows();
                    }
                }
                ActionEvent::Down => {
                    self.sidebar_idx = (self.sidebar_idx + 1) % SIDEBAR_ITEMS;
                    if let Some(&tab) = LibraryTab::ALL.get(self.sidebar_idx) {
                        self.lib_tab = tab;
                        self.group_filter = None;
                        self.selected_idx = 0;
                        self.rebuild_rows();
                    }
                }
                ActionEvent::Right | ActionEvent::B => {
                    self.sidebar_focused = false;
                }
                ActionEvent::A => match self.sidebar_idx {
                    0..=4 => {
                        self.sidebar_focused = false;
                    }
                    5 => {
                        self.sidebar_focused = false;
                        let cur_row = ThemeId::ALL
                            .iter()
                            .position(|&t| t == self.theme)
                            .unwrap_or(0);
                        self.overlay = OverlayModal::Theme { row: cur_row };
                    }
                    6 => {
                        self.sidebar_focused = false;
                        self.overlay = OverlayModal::Settings { tab: 0, row: 0 };
                    }
                    7 => {
                        self.sidebar_focused = false;
                        self.overlay = OverlayModal::EqDsp { row: 0 };
                    }
                    8 => {
                        self.sidebar_focused = false;
                        self.overlay = OverlayModal::SortSearch {
                            mode_search: true,
                            kbd_row: 0,
                            kbd_col: 0,
                        };
                    }
                    _ => {}
                },
                ActionEvent::Y => {
                    if self.daemon.current_track_id.is_some() {
                        self.sidebar_focused = false;
                        self.screen = Screen::NowPlaying;
                    }
                }
                _ => {}
            }
            return;
        }

        match act {
            ActionEvent::Left => {
                self.sidebar_focused = true;
                self.sidebar_idx = LibraryTab::ALL
                    .iter()
                    .position(|&t| t == self.lib_tab)
                    .unwrap_or(0);
            }
            ActionEvent::Up => {
                if self.selected_idx > 0 {
                    self.selected_idx -= 1;
                } else {
                    self.top_power_focused = true;
                }
            }
            ActionEvent::Down => {
                if self.selected_idx + 1 < self.rows.len() {
                    self.selected_idx += 1;
                }
            }
            ActionEvent::L1 => {
                let idx = LibraryTab::ALL
                    .iter()
                    .position(|&t| t == self.lib_tab)
                    .unwrap_or(0);
                let prev = if idx == 0 {
                    LibraryTab::ALL.len() - 1
                } else {
                    idx - 1
                };
                self.lib_tab = LibraryTab::ALL[prev];
                self.sidebar_idx = prev;
                self.group_filter = None;
                self.selected_idx = 0;
                self.rebuild_rows();
            }
            ActionEvent::R1 => {
                let idx = LibraryTab::ALL
                    .iter()
                    .position(|&t| t == self.lib_tab)
                    .unwrap_or(0);
                let next = (idx + 1) % LibraryTab::ALL.len();
                self.lib_tab = LibraryTab::ALL[next];
                self.sidebar_idx = next;
                self.group_filter = None;
                self.selected_idx = 0;
                self.rebuild_rows();
            }
            ActionEvent::L2 => {
                self.selected_idx = self.selected_idx.saturating_sub(10);
            }
            ActionEvent::R2 => {
                self.selected_idx = (self.selected_idx + 10).min(self.rows.len().saturating_sub(1));
            }
            ActionEvent::Select => {
                self.overlay = OverlayModal::SortSearch {
                    mode_search: false,
                    kbd_row: 0,
                    kbd_col: 0,
                };
            }
            ActionEvent::A => {
                if let Some(row) = self.rows.get(self.selected_idx).cloned() {
                    match row {
                        ListRow::Group {
                            title, track_ids, ..
                        } => {
                            if !track_ids.is_empty() {
                                self.group_filter = Some(title);
                                self.group_tracks = track_ids;
                                self.selected_idx = 0;
                                self.rebuild_rows();
                            }
                        }
                        ListRow::Track(tid) => {
                            let queue: Vec<u32> = self
                                .rows
                                .iter()
                                .filter_map(|r| match r {
                                    ListRow::Track(id) => Some(*id),
                                    ListRow::Group { .. } => None,
                                })
                                .collect();
                            let start_index =
                                queue.iter().position(|&id| id == tid).unwrap_or(0);
                            if let Ok(DaemonResponse::State(st)) = ipc.request(
                                &ClientRequest::PlayQueue {
                                    track_ids: queue,
                                    start_index,
                                },
                            ) {
                                self.daemon = st;
                                self.screen = Screen::NowPlaying;
                            }
                        }
                    }
                }
            }
            ActionEvent::B => {
                if self.group_filter.is_some() {
                    self.group_filter = None;
                    self.selected_idx = 0;
                    self.rebuild_rows();
                } else {
                    self.overlay = OverlayModal::ExitConfirm { row: 0 };
                }
            }
            ActionEvent::Y => {
                if self.daemon.current_track_id.is_some() {
                    self.screen = Screen::NowPlaying;
                }
            }
            _ => {}
        }
    }

    fn perform_seek_abs(&mut self, raw_ms: u64, ipc: &mut IpcClient) {
        let clamped = if self.daemon.duration_ms > 250 {
            raw_ms.min(self.daemon.duration_ms.saturating_sub(250))
        } else {
            0
        };
        self.seeking_active = true;
        self.seek_hide_at = Instant::now();
        self.optimistic_position_ms = Some(clamped);
        self.last_seek_instant = Some(Instant::now());
        self.daemon.position_ms = clamped;
        self.jump_to_time(clamped);
        if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SeekMs(clamped)) {
            self.sync_daemon_state(st);
        }
    }

    fn perform_seek_relative(&mut self, delta_ms: i64, ipc: &mut IpcClient) {
        let base = self.optimistic_position_ms.unwrap_or_else(|| self.smooth_pos_ms());
        let max_seek = if self.daemon.duration_ms > 250 {
            self.daemon.duration_ms.saturating_sub(250)
        } else {
            0
        } as i64;
        let next_ms = (base as i64 + delta_ms).clamp(0, max_seek) as u64;
        self.perform_seek_abs(next_ms, ipc);
    }

    fn handle_now_playing_action(&mut self, act: ActionEvent, ipc: &mut IpcClient) {
        match act {
            ActionEvent::A => {
                if let Ok(DaemonResponse::State(st)) =
                    ipc.request(&ClientRequest::TogglePlayPause)
                {
                    self.sync_daemon_state(st);
                }
            }
            ActionEvent::B => {
                self.screen = Screen::Library;
            }
            ActionEvent::Y => {
                self.prev_np_mode = self.np_mode;
                self.np_mode = self.np_mode.next_enabled(self.ui_cfg.enabled_views_mask);
                self.mode_fade = 0.0;
                self.set_toast(self.np_mode.label());
                self.mode_fade = 0.0;
            }
            ActionEvent::Left => {
                self.perform_seek_relative(-5000, ipc);
            }
            ActionEvent::Right => {
                self.perform_seek_relative(5000, ipc);
            }
            ActionEvent::L1 => {
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::Prev) {
                    self.sync_daemon_state(st);
                }
            }
            ActionEvent::R1 => {
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::Next) {
                    self.sync_daemon_state(st);
                }
            }
            ActionEvent::L2 => {
                self.perform_seek_relative(-15000, ipc);
            }
            ActionEvent::R2 => {
                self.perform_seek_relative(15000, ipc);
            }
            ActionEvent::Up => {
                let v = (self.daemon.volume + 0.05).min(1.0);
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetVolume(v)) {
                    let pct = (st.volume * 100.0).round() as u32;
                    self.sync_daemon_state(st);
                    self.set_toast(format!("Volume {pct}%"));
                }
            }
            ActionEvent::Down => {
                let v = (self.daemon.volume - 0.05).max(0.0);
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetVolume(v)) {
                    let pct = (st.volume * 100.0).round() as u32;
                    self.sync_daemon_state(st);
                    self.set_toast(format!("Volume {pct}%"));
                }
            }
            ActionEvent::Select => {
                if let Ok(DaemonResponse::State(st)) =
                    ipc.request(&ClientRequest::SetShuffle(!self.daemon.shuffle))
                {
                    let shuffle = st.shuffle;
                    self.sync_daemon_state(st);
                    self.set_toast(if shuffle {
                        "Shuffle On"
                    } else {
                        "Shuffle Off"
                    });
                }
            }
            _ => {}
        }
    }

    fn adjust_setting_row(&mut self, tab: usize, row: usize, dir: i32, ipc: &mut IpcClient) {
        let s_tab = SettingsTab::ALL[tab.min(SettingsTab::ALL.len() - 1)];
        match (s_tab, row) {
            // 1. Audio & DAC Engine
            (SettingsTab::AudioDac, 0) => {
                let next_m = if dir >= 0 {
                    self.daemon.output_mode.next()
                } else {
                    self.daemon.output_mode.prev()
                };
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetOutputMode(next_m)) {
                    let lbl = st.active_dac_name.clone();
                    self.sync_daemon_state(st);
                    self.set_toast(format!("Output: {lbl}"));
                }
            }
            (SettingsTab::AudioDac, 1) => {
                let next_mix = self.daemon.mix_mode.toggle();
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetMixMode(next_mix)) {
                    let lbl = st.mix_mode.label();
                    self.sync_daemon_state(st);
                    self.set_toast(format!("Mode: {lbl}"));
                }
            }
            (SettingsTab::AudioDac, 2) => {
                let next_bp = !self.daemon.bit_perfect;
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetBitPerfect(next_bp)) {
                    self.sync_daemon_state(st);
                    self.set_toast(if next_bp {
                        "Bit-Perfect / Clean DAC: ON"
                    } else {
                        "Bit-Perfect / Clean DAC: OFF"
                    });
                }
            }
            (SettingsTab::AudioDac, 3) => {
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::RefreshDac) {
                    let name = st.active_dac_name.clone();
                    self.sync_daemon_state(st);
                    self.set_toast(format!("Clean DAC Reset: {name}"));
                }
            }
            (SettingsTab::AudioDac, 4) => {
                let next_rq = self.daemon.resampler_quality.next();
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetResamplerQuality(next_rq)) {
                    let lbl = st.resampler_quality.label();
                    self.sync_daemon_state(st);
                    self.set_toast(format!("Resampler: {lbl}"));
                }
            }
            (SettingsTab::AudioDac, 5) => {
                let next_dm = self.daemon.dither_mode.next();
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetDitherMode(next_dm)) {
                    let lbl = st.dither_mode.label();
                    self.sync_daemon_state(st);
                    self.set_toast(format!("Dithering: {lbl}"));
                }
            }
            (SettingsTab::AudioDac, 6) => {
                let next_mem = !self.daemon.per_device_memory;
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetPerDeviceMemory(next_mem)) {
                    self.sync_daemon_state(st);
                    self.set_toast(if next_mem { "Per-Device Memory: ON" } else { "Per-Device Memory: OFF" });
                }
            }
            (SettingsTab::AudioDac, 7) => {
                let next_p = (self.daemon.preamp_db + if dir >= 0 { 1.0 } else { -1.0 }).clamp(0.0, 12.0);
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetPreamp(next_p)) {
                    self.sync_daemon_state(st);
                    self.set_toast(format!("Output Preamp / Master Gain: {next_p:+.1} dB"));
                }
            }

            // 2. DSP & Equalizer (10-Band PEQ, AutoEQ, ReplayGain, Preamp, Crossfeed, Transition)
            (SettingsTab::AudioLab, 0) => {
                self.peq_selected_band = if dir >= 0 {
                    (self.peq_selected_band + 1) % 10
                } else {
                    (self.peq_selected_band + 9) % 10
                };
                self.set_toast(format!("PEQ Band #{}", self.peq_selected_band + 1));
            }
            (SettingsTab::AudioLab, 1) => {
                let idx = self.peq_selected_band.min(9);
                let cur = self
                    .daemon
                    .peq_bands
                    .get(idx)
                    .copied()
                    .unwrap_or(xinced_proto::PeqBandDto {
                        freq_hz: 1000.0,
                        gain_db: 0.0,
                        q: 1.41,
                    });
                let next_gain = (cur.gain_db + if dir >= 0 { 1.0 } else { -1.0 }).clamp(-12.0, 12.0);
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetPeqBand {
                    idx,
                    freq_hz: cur.freq_hz,
                    gain_db: next_gain,
                    q: cur.q,
                }) {
                    self.sync_daemon_state(st);
                    self.set_toast(format!("PEQ {}Hz: {next_gain:+.1} dB", cur.freq_hz as i32));
                }
            }
            (SettingsTab::AudioLab, 2) => {
                let _ = ipc.request(&ClientRequest::ReloadAutoEqProfiles);
                let list = self.daemon.autoeq_profiles.clone();
                let next_aeq = if list.is_empty() {
                    None
                } else {
                    match &self.daemon.active_autoeq {
                        None => list.first().cloned(),
                        Some(cur) => {
                            let idx = list.iter().position(|n| n == cur);
                            match idx {
                                Some(i) if dir >= 0 => list.get(i + 1).cloned(),
                                Some(i) if i > 0 => list.get(i - 1).cloned(),
                                _ => None,
                            }
                        }
                    }
                };
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetAutoEq(next_aeq)) {
                    let lbl = st.active_autoeq.clone().unwrap_or_else(|| "Off".to_string());
                    self.sync_daemon_state(st);
                    self.set_toast(format!("AutoEQ: {lbl}"));
                }
            }
            (SettingsTab::AudioLab, 3) => {
                let next_rg = if dir >= 0 {
                    self.daemon.replay_gain_mode.next()
                } else {
                    self.daemon.replay_gain_mode.prev()
                };
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetReplayGainMode(next_rg)) {
                    let lbl = st.replay_gain_mode.label();
                    self.sync_daemon_state(st);
                    self.set_toast(format!("ReplayGain: {lbl}"));
                }
            }
            (SettingsTab::AudioLab, 4) => {
                let next_p = (self.daemon.preamp_db + if dir >= 0 { 0.5 } else { -0.5 }).clamp(-6.0, 12.0);
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetPreamp(next_p)) {
                    self.sync_daemon_state(st);
                    self.set_toast(format!("Preamp: {next_p:+.1} dB"));
                }
            }
            (SettingsTab::AudioLab, 5) => {
                let next_cf = if dir >= 0 {
                    self.daemon.crossfeed.next()
                } else {
                    self.daemon.crossfeed.prev()
                };
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetCrossfeed(next_cf)) {
                    let lbl = st.crossfeed.label();
                    self.sync_daemon_state(st);
                    self.set_toast(format!("Crossfeed: {lbl}"));
                }
            }
            (SettingsTab::AudioLab, 6) => {
                let next_xf = if dir >= 0 {
                    (self.daemon.crossfade_secs + 1) % 9
                } else if self.daemon.crossfade_secs == 0 {
                    8
                } else {
                    self.daemon.crossfade_secs - 1
                };
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetCrossfadeSecs(next_xf)) {
                    self.sync_daemon_state(st);
                    self.set_toast(if next_xf == 0 {
                        "Transition: Gapless".to_string()
                    } else {
                        format!("Crossfade: {next_xf}s")
                    });
                }
            }

            // 3. Appearance & Themes
            (SettingsTab::Appearance, 0) => {
                if dir == 0 {
                    self.overlay = OverlayModal::Theme { row: self.theme.index() };
                } else {
                    self.theme = if dir > 0 {
                        self.theme.next()
                    } else {
                        self.theme.prev()
                    };
                    self.backdrop_dirty = true;
                    self.save_ui_settings();
                    self.set_toast(format!("Theme: {}", self.theme.label()));
                }
            }
            (SettingsTab::Appearance, 1) => {
                self.language = self.language.toggle();
                self.save_ui_settings();
                self.rebuild_rows();
                self.set_toast(format!(
                    "{}: {}",
                    i18n::strings(self.language).language_label,
                    self.language.label()
                ));
            }
            (SettingsTab::Appearance, 2) => {
                self.backdrop_style = if dir >= 0 {
                    self.backdrop_style.next()
                } else {
                    self.backdrop_style.prev()
                };
                self.save_ui_settings();
                self.set_toast(format!(
                    "{}: {}",
                    i18n::strings(self.language).backdrop_label,
                    self.backdrop_style.label(self.language)
                ));
            }
            (SettingsTab::Appearance, 3) => {
                let next_blur = (i16::from(self.ui_cfg.blur_intensity) + if dir >= 0 { 10 } else { -10 }).clamp(10, 100) as u8;
                self.ui_cfg.blur_intensity = next_blur;
                self.save_ui_settings();
                self.set_toast(format!("Blur Intensity: {next_blur}%"));
            }
            (SettingsTab::Appearance, 4) => {
                let next_dim = (i16::from(self.ui_cfg.backdrop_dimming) + if dir >= 0 { 5 } else { -5 }).clamp(10, 80) as u8;
                self.ui_cfg.backdrop_dimming = next_dim;
                self.save_ui_settings();
                self.set_toast(format!("Backdrop Dimming: {next_dim}%"));
            }
            (SettingsTab::Appearance, 5) => {
                self.np_mode = self.np_mode.next_enabled(self.ui_cfg.enabled_views_mask);
                self.set_toast(format!("View: {}", self.np_mode.label()));
            }
            (SettingsTab::Appearance, 6) => {
                self.ui_cfg.visualizer_style = (self.ui_cfg.visualizer_style + if dir >= 0 { 1 } else { 2 }) % 3;
                self.save_ui_settings();
                self.set_toast(format!(
                    "Visualizer: {}",
                    VisualizerStyle::from_u8(self.ui_cfg.visualizer_style).label()
                ));
            }
            (SettingsTab::Appearance, 7) => {
                let next_s = (i16::from(self.ui_cfg.visualizer_sens_db) + if dir >= 0 { 2 } else { -2 }).clamp(-12, 12) as i8;
                self.ui_cfg.visualizer_sens_db = next_s;
                self.save_ui_settings();
                self.set_toast(format!("Visualizer Gain: {next_s:+} dB"));
            }
            (SettingsTab::Appearance, 8) => {
                self.cassette_finish = self.cassette_finish.toggle();
                self.save_ui_settings();
                self.set_toast(format!(
                    "{}: {}",
                    i18n::strings(self.language).cassette_finish_label,
                    self.cassette_finish.label(self.language)
                ));
            }
            (SettingsTab::Appearance, 9) => {
                self.disc_style = self.disc_style.toggle();
                self.save_ui_settings();
                self.set_toast(format!(
                    "{}: {}",
                    i18n::strings(self.language).disc_style_label,
                    self.disc_style.label(self.language)
                ));
            }

            // 4. Typography & Lyrics
            (SettingsTab::Lyrics, 0) => {
                let next_sc = (i16::from(self.ui_cfg.ui_font_scale) + if dir >= 0 { 5 } else { -5 }).clamp(85, 130) as u8;
                self.ui_cfg.ui_font_scale = next_sc;
                self.save_ui_settings();
                self.set_toast(format!("UI Font Scale: {next_sc}%"));
            }
            (SettingsTab::Lyrics, 1) => {
                let next_px = (self.ui_cfg.lyrics_font_px as i16 + if dir >= 0 { 2 } else { -2 }).clamp(24, 46) as u16;
                self.ui_cfg.lyrics_font_px = next_px;
                self.wrapped_cache_key = None;
                self.save_ui_settings();
                self.set_toast(format!("Lyrics Size: {next_px}px"));
            }
            (SettingsTab::Lyrics, 2) => {
                let next_sp = (i16::from(self.ui_cfg.lyrics_line_spacing) + if dir >= 0 { 5 } else { -5 }).clamp(125, 165) as u8;
                self.ui_cfg.lyrics_line_spacing = next_sp;
                self.save_ui_settings();
                self.set_toast(format!("Line Spacing: {:.2}x", f32::from(next_sp) / 100.0));
            }
            (SettingsTab::Lyrics, 3) => {
                self.ui_cfg.lyrics_align_center = !self.ui_cfg.lyrics_align_center;
                self.save_ui_settings();
                self.set_toast(if self.ui_cfg.lyrics_align_center {
                    "Lyrics Align: Center"
                } else {
                    "Lyrics Align: Left"
                });
            }
            (SettingsTab::Lyrics, 4) => {
                self.ui_cfg.word_pop_enabled = !self.ui_cfg.word_pop_enabled;
                self.ui_cfg.word_sweep_enabled = self.ui_cfg.word_pop_enabled;
                self.save_ui_settings();
                self.set_toast(if self.ui_cfg.word_pop_enabled {
                    "Spicy Word Sweep & Pop: ON"
                } else {
                    "Spicy Word Sweep & Pop: OFF"
                });
            }
            (SettingsTab::Lyrics, 5) => {
                self.ui_cfg.lyrics_source_mode = (self.ui_cfg.lyrics_source_mode + if dir >= 0 { 1 } else { 2 }) % 3;
                self.ui_cfg.lyrics_auto_fetch = self.ui_cfg.lyrics_source_mode != 2;
                self.save_ui_settings();
                self.set_toast(match self.ui_cfg.lyrics_source_mode {
                    0 => "Lyrics Source: lrc.red -> LRCLIB",
                    1 => "Lyrics Source: LRCLIB Only",
                    _ => "Lyrics Source: Offline Only",
                });
            }
            (SettingsTab::Lyrics, 6) => {
                let step = if dir >= 0 { 50_i64 } else { -50_i64 };
                self.lyrics_offset_ms = (self.lyrics_offset_ms + step).clamp(-1000, 1000);
                self.set_toast(format!("Lyrics Offset: {:+} ms", self.lyrics_offset_ms));
            }

            // 5. Library & Playback
            (SettingsTab::PowerCool, 0) => {
                if let Ok(DaemonResponse::Library(v)) = ipc.request(&ClientRequest::RescanLibrary) {
                    self.tracks = v;
                    self.loaded_lyrics_track = 0;
                    self.rebuild_rows();
                    self.overlay = OverlayModal::None;
                    self.scan_hidden_to_bg = false;
                    self.startup_scan_visible = true;
                    self.scan_started_at = Instant::now();
                }
            }
            (SettingsTab::PowerCool, 1) => {
                let steps = [0_u16, 15, 30, 45, 60];
                let cur_mins = self.daemon.sleep_remaining_secs.map_or(0, |s| (s / 60) as u16);
                let cur_idx = steps.iter().position(|&m| m >= cur_mins).unwrap_or(0);
                let nxt_idx = if dir >= 0 {
                    (cur_idx + 1) % steps.len()
                } else if cur_idx == 0 {
                    steps.len() - 1
                } else {
                    cur_idx - 1
                };
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetSleepTimerMins(steps[nxt_idx])) {
                    self.sync_daemon_state(st);
                }
            }
            (SettingsTab::PowerCool, 2) => {
                let next_r = !self.daemon.resume_on_startup;
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetResumeOnStartup(next_r)) {
                    self.sync_daemon_state(st);
                    self.set_toast(if next_r { "Resume on Startup: ON" } else { "Resume on Startup: OFF" });
                }
            }
            (SettingsTab::PowerCool, 3) => {
                let next_b = !self.daemon.smart_shuffle_bias;
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetSmartShuffleBias(next_b)) {
                    self.sync_daemon_state(st);
                    self.set_toast(if next_b { "Smart Shuffle Bias: ON" } else { "Smart Shuffle Bias: OFF" });
                }
            }
            (SettingsTab::PowerCool, 4) => {
                let next_sig = if dir >= 0 {
                    self.daemon.audio_lab_signal.next()
                } else {
                    self.daemon.audio_lab_signal.prev()
                };
                if let Ok(DaemonResponse::State(st)) = ipc.request(&ClientRequest::SetAudioLabSignal(next_sig)) {
                    let lbl = st.audio_lab_signal.label();
                    self.sync_daemon_state(st);
                    self.set_toast(format!("Audio Lab: {lbl}"));
                }
            }
            (SettingsTab::PowerCool, 5) => {
                self.eco_mode = !self.eco_mode;
                self.set_toast(if self.eco_mode {
                    "Eco/Cool Mode: ON (30fps)"
                } else {
                    "Eco/Cool Mode: OFF (60fps)"
                });
            }
            (SettingsTab::PowerCool, 6) => {
                let steps = [0_u16, 30, 60, 120];
                let idx = steps.iter().position(|&s| s == self.auto_screen_off_secs).unwrap_or(0);
                let nxt = if dir >= 0 {
                    (idx + 1) % steps.len()
                } else if idx == 0 {
                    steps.len() - 1
                } else {
                    idx - 1
                };
                self.auto_screen_off_secs = steps[nxt];
                self.save_ui_settings();
                self.set_toast(if self.auto_screen_off_secs == 0 {
                    "Auto Screen Off: Never".to_string()
                } else {
                    format!("Auto Screen Off: {}s", self.auto_screen_off_secs)
                });
            }

            // 6. Controls & System
            (SettingsTab::Controls, 0) => {
                self.language = self.language.toggle();
                self.save_ui_settings();
                self.rebuild_rows();
                self.set_toast(format!(
                    "{}: {}",
                    i18n::strings(self.language).language_label,
                    self.language.label()
                ));
            }
            (SettingsTab::Controls, 1) => {
                self.input_layout = self.input_layout.next();
                self.set_toast(format!("Layout: {}", self.input_layout.label()));
            }
            (SettingsTab::Controls, 2) => {
                self.ui_cfg.haptic_level = (self.ui_cfg.haptic_level + if dir >= 0 { 1 } else { 2 }) % 3;
                self.save_ui_settings();
                self.set_toast(match self.ui_cfg.haptic_level {
                    0 => "Haptic Feedback: Off",
                    1 => "Haptic Feedback: Light",
                    _ => "Haptic Feedback: Medium",
                });
            }
            (SettingsTab::Controls, 3) => {
                self.hold_locked = !self.hold_locked;
                self.set_toast(if self.hold_locked { "HOLD Locked" } else { "HOLD Unlocked" });
            }
            (SettingsTab::Controls, 4) => {
                self.overlay = OverlayModal::None;
                self.screen_off = true;
            }
            (SettingsTab::Controls, 5) => {
                let _ = ipc.request(&ClientRequest::ShutdownDaemon);
                self.set_toast("Daemon stopped");
            }
            _ => {}
        }
    }

    fn handle_settings_action(
        &mut self,
        act: ActionEvent,
        mut tab: usize,
        mut row: usize,
        ipc: &mut IpcClient,
    ) {
        let total_tabs = SettingsTab::ALL.len();
        match act {
            ActionEvent::B => {
                self.overlay = OverlayModal::None;
                return;
            }
            ActionEvent::L1 => {
                tab = if tab == 0 { total_tabs - 1 } else { tab - 1 };
                row = 0;
            }
            ActionEvent::R1 => {
                tab = (tab + 1) % total_tabs;
                row = 0;
            }
            ActionEvent::Up => {
                let cnt = SettingsTab::ALL.get(tab.min(total_tabs - 1)).map_or(1, |t| t.row_count());
                row = if row == 0 { cnt - 1 } else { row - 1 };
            }
            ActionEvent::Down => {
                let cnt = SettingsTab::ALL.get(tab.min(total_tabs - 1)).map_or(1, |t| t.row_count());
                row = (row + 1) % cnt;
            }
            ActionEvent::Left => self.adjust_setting_row(tab, row, -1, ipc),
            ActionEvent::Right => self.adjust_setting_row(tab, row, 1, ipc),
            ActionEvent::A => self.adjust_setting_row(tab, row, 0, ipc),
            _ => {}
        }
        if matches!(self.overlay, OverlayModal::Settings { .. }) {
            self.overlay = OverlayModal::Settings { tab, row };
        }
    }

    fn handle_theme_action(&mut self, act: ActionEvent, mut row: usize) {
        let total = THEMES.len();
        let cur_cat = THEMES.get(row).map_or(ThemeCategory::AdaptiveMinimalist, |t| t.category);
        let cat_indices: Vec<usize> = THEMES
            .iter()
            .enumerate()
            .filter(|(_, t)| t.category == cur_cat)
            .map(|(i, _)| i)
            .collect();
        let pos_in_cat = cat_indices.iter().position(|&i| i == row).unwrap_or(0);

        match act {
            ActionEvent::B | ActionEvent::X => {
                self.overlay = OverlayModal::None;
                return;
            }
            ActionEvent::L1 | ActionEvent::R1 => {
                let ci = ThemeCategory::ALL
                    .iter()
                    .position(|&c| c == cur_cat)
                    .unwrap_or(0);
                let next_ci = if act == ActionEvent::R1 {
                    (ci + 1) % ThemeCategory::ALL.len()
                } else {
                    (ci + ThemeCategory::ALL.len() - 1) % ThemeCategory::ALL.len()
                };
                if let Some(&target_cat) = ThemeCategory::ALL.get(next_ci) {
                    if let Some(first) = THEMES.iter().position(|t| t.category == target_cat) {
                        row = first;
                    }
                }
            }
            ActionEvent::Left => {
                if !cat_indices.is_empty() {
                    let next_p = (pos_in_cat + cat_indices.len() - 1) % cat_indices.len();
                    if let Some(&idx) = cat_indices.get(next_p) {
                        row = idx;
                    }
                }
            }
            ActionEvent::Right => {
                if !cat_indices.is_empty() {
                    let next_p = (pos_in_cat + 1) % cat_indices.len();
                    if let Some(&idx) = cat_indices.get(next_p) {
                        row = idx;
                    }
                }
            }
            ActionEvent::Up => {
                if !cat_indices.is_empty() {
                    let next_p = pos_in_cat.saturating_sub(3);
                    if let Some(&idx) = cat_indices.get(next_p) {
                        row = idx;
                    }
                }
            }
            ActionEvent::Down => {
                if !cat_indices.is_empty() {
                    let next_p = (pos_in_cat + 3).min(cat_indices.len() - 1);
                    if let Some(&idx) = cat_indices.get(next_p) {
                        row = idx;
                    }
                }
            }
            ActionEvent::A => {
                self.theme = ThemeId::from_index(row % total);
                self.backdrop_dirty = true;
                self.save_ui_settings();
                self.set_toast(format!("Theme: {}", self.theme.label()));
                self.overlay = OverlayModal::None;
                return;
            }
            _ => {}
        }
        self.theme = ThemeId::from_index(row % total);
        self.backdrop_dirty = true;
        self.overlay = OverlayModal::Theme { row: row % total };
    }

    fn handle_eq_action(&mut self, act: ActionEvent, mut row: usize, ipc: &mut IpcClient) {
        const TOTAL_ROWS: usize = 12; // 0: Preset, 1..5: 5 bands, 6: Balance, 7: Preamp, 8: Crossfade, 9: Sleep, 10: Theme, 11: Lyrics Blur
        match act {
            ActionEvent::B | ActionEvent::F1 => {
                self.overlay = OverlayModal::None;
                return;
            }
            ActionEvent::Up => {
                row = if row == 0 { TOTAL_ROWS - 1 } else { row - 1 };
            }
            ActionEvent::Down => {
                row = (row + 1) % TOTAL_ROWS;
            }
            ActionEvent::A => {
                if row == 10 {
                    self.theme = self.theme.next();
                    self.backdrop_dirty = true;
                    self.set_toast(format!("Theme: {}", self.theme.label()));
                } else if row == 11 {
                    self.lyrics_blur = self.lyrics_blur.next();
                    self.backdrop_dirty = true;
                    self.set_toast(format!("Lyrics Blur: {}", self.lyrics_blur.label()));
                }
            }
            ActionEvent::Left | ActionEvent::Right => {
                let dir = if act == ActionEvent::Right { 1.0_f32 } else { -1.0_f32 };
                match row {
                    0 => {
                        let cur = EqPreset::ALL
                            .iter()
                            .position(|&p| p == self.daemon.eq_preset)
                            .unwrap_or(0);
                        let nxt = if dir > 0.0 {
                            (cur + 1) % EqPreset::ALL.len()
                        } else if cur == 0 {
                            EqPreset::ALL.len() - 1
                        } else {
                            cur - 1
                        };
                        if let Some(&preset) = EqPreset::ALL.get(nxt) {
                            if let Ok(DaemonResponse::State(st)) =
                                ipc.request(&ClientRequest::SetEqPreset(preset))
                            {
                                self.daemon = st;
                            }
                        }
                    }
                    1..=5 => {
                        let band = row - 1;
                        let cur_g = self.daemon.eq_gains_db.get(band).copied().unwrap_or(0.0);
                        let g = (cur_g + dir * 0.5).clamp(-12.0, 12.0);
                        if let Ok(DaemonResponse::State(st)) =
                            ipc.request(&ClientRequest::SetEqBand { band, gain_db: g })
                        {
                            self.daemon = st;
                        }
                    }
                    6 => {
                        let b = (self.daemon.balance + dir * 0.1).clamp(-1.0, 1.0);
                        if let Ok(DaemonResponse::State(st)) =
                            ipc.request(&ClientRequest::SetBalance(b))
                        {
                            self.daemon = st;
                        }
                    }
                    7 => {
                        let p = (self.daemon.preamp_db + dir * 0.5).clamp(-6.0, 12.0);
                        if let Ok(DaemonResponse::State(st)) =
                            ipc.request(&ClientRequest::SetPreamp(p))
                        {
                            self.daemon = st;
                        }
                    }
                    8 => {
                        let cf = if dir > 0.0 {
                            (self.daemon.crossfade_secs + 1).min(8)
                        } else {
                            self.daemon.crossfade_secs.saturating_sub(1)
                        };
                        if let Ok(DaemonResponse::State(st)) =
                            ipc.request(&ClientRequest::SetCrossfadeSecs(cf))
                        {
                            self.daemon = st;
                        }
                    }
                    9 => {
                        let steps = [0_u16, 15, 30, 45, 60];
                        let cur_mins = self
                            .daemon
                            .sleep_remaining_secs
                            .map_or(0, |s| (s / 60) as u16);
                        let cur_idx = steps
                            .iter()
                            .position(|&m| m >= cur_mins)
                            .unwrap_or(0);
                        let nxt_idx = if dir > 0.0 {
                            (cur_idx + 1) % steps.len()
                        } else if cur_idx == 0 {
                            steps.len() - 1
                        } else {
                            cur_idx - 1
                        };
                        if let Some(&mins) = steps.get(nxt_idx) {
                            if let Ok(DaemonResponse::State(st)) =
                                ipc.request(&ClientRequest::SetSleepTimerMins(mins))
                            {
                                self.daemon = st;
                            }
                        }
                    }
                    10 => {
                        self.theme = if dir > 0.0 {
                            self.theme.next()
                        } else {
                            self.theme.prev()
                        };
                        self.backdrop_dirty = true;
                        self.set_toast(format!("Theme: {}", self.theme.label()));
                    }
                    11 => {
                        self.lyrics_blur = if dir > 0.0 {
                            self.lyrics_blur.next()
                        } else {
                            self.lyrics_blur.prev()
                        };
                        self.backdrop_dirty = true;
                        self.set_toast(format!("Lyrics Blur: {}", self.lyrics_blur.label()));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        self.overlay = OverlayModal::EqDsp { row };
    }

    fn handle_context_action(&mut self, act: ActionEvent, mut row: usize, ipc: &mut IpcClient) {
        const ITEMS: usize = 7;
        match act {
            ActionEvent::B | ActionEvent::X => {
                self.overlay = OverlayModal::None;
                return;
            }
            ActionEvent::Up => {
                row = if row == 0 { ITEMS - 1 } else { row - 1 };
                self.overlay = OverlayModal::ContextMenu { row };
            }
            ActionEvent::Down => {
                row = (row + 1) % ITEMS;
                self.overlay = OverlayModal::ContextMenu { row };
            }
            ActionEvent::Left | ActionEvent::Right => {
                let fwd = act == ActionEvent::Right;
                if row == 5 {
                    self.theme = if fwd { self.theme.next() } else { self.theme.prev() };
                    self.backdrop_dirty = true;
                    self.set_toast(format!("Theme: {}", self.theme.label()));
                } else if row == 6 {
                    self.lyrics_blur = if fwd {
                        self.lyrics_blur.next()
                    } else {
                        self.lyrics_blur.prev()
                    };
                    self.backdrop_dirty = true;
                    self.set_toast(format!("Lyrics Blur: {}", self.lyrics_blur.label()));
                }
            }
            ActionEvent::A => {
                match row {
                    0 => {
                        if let Some(tid) = self.daemon.current_track_id {
                            let _ = ipc.request(&ClientRequest::ToggleFavorite(tid));
                            let mut toggled_fav = None;
                            if let Some(t) = self.tracks.iter_mut().find(|t| t.id == tid) {
                                t.is_favorite = !t.is_favorite;
                                toggled_fav = Some(t.is_favorite);
                            }
                            if let Some(fav) = toggled_fav {
                                self.set_toast(if fav {
                                    "Added to Favorites"
                                } else {
                                    "Removed from Favorites"
                                });
                            }
                        }
                    }
                    1 => {
                        if let Some(tr) = self.current_track().cloned() {
                            self.lib_tab = LibraryTab::Albums;
                            self.group_tracks = self
                                .tracks
                                .iter()
                                .filter(|t| t.album == tr.album)
                                .map(|t| t.id)
                                .collect();
                            self.group_filter = Some(tr.album);
                            self.screen = Screen::Library;
                            self.rebuild_rows();
                        }
                    }
                    2 => {
                        if let Some(tr) = self.current_track().cloned() {
                            let art = tr
                                .artists
                                .first()
                                .cloned()
                                .unwrap_or(tr.display_artist);
                            self.lib_tab = LibraryTab::Artists;
                            self.group_tracks = self
                                .tracks
                                .iter()
                                .filter(|t| t.artists.contains(&art))
                                .map(|t| t.id)
                                .collect();
                            self.group_filter = Some(art);
                            self.screen = Screen::Library;
                            self.rebuild_rows();
                        }
                    }
                    3 => {
                        if let Ok(DaemonResponse::State(st)) =
                            ipc.request(&ClientRequest::CycleRepeat)
                        {
                            let rep_label = st.repeat_mode.label();
                            self.daemon = st;
                            self.set_toast(format!("Repeat: {rep_label}"));
                        }
                    }
                    4 => {
                        if let Ok(DaemonResponse::Library(v)) =
                            ipc.request(&ClientRequest::RescanLibrary)
                        {
                            self.tracks = v;
                            self.loaded_lyrics_track = 0;
                            self.rebuild_rows();
                            self.scan_hidden_to_bg = false;
                            self.startup_scan_visible = true;
                            self.scan_started_at = Instant::now();
                        }
                    }
                    5 => {
                        self.theme = self.theme.next();
                        self.backdrop_dirty = true;
                        self.set_toast(format!("Theme: {}", self.theme.label()));
                        return;
                    }
                    6 => {
                        self.lyrics_blur = self.lyrics_blur.next();
                        self.backdrop_dirty = true;
                        self.set_toast(format!("Lyrics Blur: {}", self.lyrics_blur.label()));
                        return;
                    }
                    _ => {}
                }
                self.overlay = OverlayModal::None;
            }
            _ => {}
        }
    }

    fn handle_sort_search_action(
        &mut self,
        act: ActionEvent,
        mut mode_search: bool,
        mut kbd_row: usize,
        mut kbd_col: usize,
    ) {
        match act {
            ActionEvent::B | ActionEvent::Select => {
                self.overlay = OverlayModal::None;
                return;
            }
            ActionEvent::L1 | ActionEvent::R1 => {
                mode_search = !mode_search;
            }
            ActionEvent::Up => {
                if mode_search {
                    kbd_row = if kbd_row == 0 {
                        KBD_ROWS.len() - 1
                    } else {
                        kbd_row - 1
                    };
                }
            }
            ActionEvent::Down => {
                if mode_search {
                    kbd_row = (kbd_row + 1) % KBD_ROWS.len();
                }
            }
            ActionEvent::Left => {
                if mode_search {
                    kbd_col = if kbd_col == 0 { 9 } else { kbd_col - 1 };
                } else {
                    self.sort_order = self.sort_order.next();
                    self.rebuild_rows();
                }
            }
            ActionEvent::Right => {
                if mode_search {
                    kbd_col = (kbd_col + 1) % 10;
                } else {
                    self.sort_order = self.sort_order.next();
                    self.rebuild_rows();
                }
            }
            ActionEvent::A => {
                if mode_search {
                    if let Some(ch) = KBD_ROWS.get(kbd_row).and_then(|r| r.chars().nth(kbd_col)) {
                        match ch {
                            '<' => {
                                self.search_query.pop();
                            }
                            '-' => {
                                self.search_query.clear();
                            }
                            '_' => {
                                self.search_query.push(' ');
                            }
                            c => {
                                self.search_query.push(c);
                            }
                        }
                        self.rebuild_rows();
                    }
                } else {
                    self.sort_order = self.sort_order.next();
                    self.rebuild_rows();
                }
            }
            _ => {}
        }
        self.overlay = OverlayModal::SortSearch {
            mode_search,
            kbd_row,
            kbd_col,
        };
    }

    fn ensure_wrapped_lyrics(&mut self, fonts: &FontEngine<'a>) {
        let key = (self.loaded_lyrics_track, self.np_mode);
        if self.wrapped_cache_key == Some(key) {
            return;
        }
        self.wrapped_cache_key = Some(key);
        let (_, _, w, _, font_px, _, _) = lyric_pane_layout(self.np_mode);
        let max_w = (w - 8).max(120) as u32;
        self.wrapped_lyrics = self
            .lyrics
            .lines
            .iter()
            .map(|line| {
                let sz = if line.is_backing {
                    font_px.saturating_sub(6)
                } else {
                    font_px
                };
                wrap_lyric_line(fonts, FontFace::InterBold, sz, line, max_w)
            })
            .collect();
    }

    fn prewarm_lyric_window(&self, fonts: &mut FontEngine<'a>, start_idx: usize, count: usize) {
        let (_, _, _, _, font_px, _, _) = lyric_pane_layout(self.np_mode);
        let base_sz = if self.np_mode == NowPlayingMode::FullscreenLyrics {
            self.ui_cfg.lyrics_font_px
        } else {
            font_px
        };
        let end_idx = (start_idx + count).min(self.wrapped_lyrics.len());
        for i in start_idx..end_idx {
            let is_backing = self.lyrics.lines.get(i).is_some_and(|l| l.is_backing);
            let sz = if is_backing { base_sz.saturating_sub(6) } else { base_sz };
            if let Some(subs) = self.wrapped_lyrics.get(i) {
                for sub in subs {
                    let _ = fonts.ensure_cached(FontFace::InterBold, sz, &sub.text);
                    let _ = fonts.ensure_cached(FontFace::InterSemiBold, sz, &sub.text);
                }
            }
        }
    }

    fn prewarm_lyric_progressive(&mut self, fonts: &mut FontEngine<'a>, max_new_lines: usize) -> bool {
        if self.glyph_prewarm_cursor >= self.wrapped_lyrics.len() {
            return false;
        }
        let (_, _, _, _, font_px, _, _) = lyric_pane_layout(self.np_mode);
        let base_sz = if self.np_mode == NowPlayingMode::FullscreenLyrics {
            self.ui_cfg.lyrics_font_px
        } else {
            font_px
        };
        let mut rasterized = 0_usize;
        while self.glyph_prewarm_cursor < self.wrapped_lyrics.len() && rasterized < max_new_lines {
            let i = self.glyph_prewarm_cursor;
            let is_backing = self.lyrics.lines.get(i).is_some_and(|l| l.is_backing);
            let sz = if is_backing { base_sz.saturating_sub(6) } else { base_sz };
            if let Some(subs) = self.wrapped_lyrics.get(i) {
                for sub in subs {
                    if fonts.ensure_cached(FontFace::InterSemiBold, sz, &sub.text) {
                        rasterized += 1;
                    }
                    if fonts.ensure_cached(FontFace::InterBold, sz, &sub.text) {
                        rasterized += 1;
                    }
                }
            }
            self.glyph_prewarm_cursor += 1;
        }
        self.glyph_prewarm_cursor < self.wrapped_lyrics.len()
    }

    pub fn update_animations(
        &mut self,
        dt: f32,
        creator: &'a sdl2::render::TextureCreator<sdl2::video::WindowContext>,
        fonts: &mut FontEngine<'a>,
    ) -> bool {
        let mut animating = false;
        self.asset_worker.poll();

        if self.last_batt_check.elapsed().as_secs() >= 10 {
            self.last_batt_check = Instant::now();
            self.battery_bars = read_system_battery_bars();
        }

        if self.startup_scan_visible {
            self.scan_sweep_phase = (self.scan_sweep_phase + dt * 3.4) % (2.0 * PI as f32);
            animating = true;
        }

        if self.seeking_active && self.seek_hide_at.elapsed().as_secs_f32() > 1.8 {
            self.seeking_active = false;
        }

        if self.mode_fade < 1.0 {
            self.mode_fade = (self.mode_fade + dt / 0.24).min(1.0);
            animating = true;
        }

        // Zero-stutter async cover art & lyrics pipeline
        let mut just_loaded_lyrics = false;
        if let Some(tid) = self.daemon.current_track_id {
            if self.requested_assets_track != tid {
                self.requested_assets_track = tid;
                self.lyrics = ParsedLyrics::default();
                self.wrapped_lyrics.clear();
                self.wrapped_cache_key = None;
                self.lyric_scroll = Spring::new(0.0);
                self.glyph_prewarm_cursor = 0;
                self.active_lyric_line_id = None;
                self.past_lyric_line_id = None;

                if let Some(tr) = self.tracks.iter().find(|t| t.id == tid).cloned() {
                    self.asset_worker.request_track(AssetRequest {
                        track_id: tid,
                        audio_path: tr.path,
                        title: Some(tr.title),
                        artist: Some(tr.display_artist),
                        theme: self.theme,
                        blur_level: self.lyrics_blur,
                        is_prewarm: false,
                    });
                }
            }

            if self.cover.track_id != tid || self.loaded_lyrics_track != tid {
                if let Some(payload) = self.asset_worker.take_ready(tid) {
                    if let Ok(bundle) = CoverArtBundle::from_prepared(payload.assets, creator) {
                        self.cover = bundle;
                        self.backdrop_dirty = false;
                    }
                    self.loaded_lyrics_track = tid;
                    self.lyrics = payload.lyrics.unwrap_or_default();
                    self.wrapped_cache_key = None;
                    self.lyric_scroll = Spring::new(0.0);
                    self.glyph_prewarm_cursor = 0;
                    just_loaded_lyrics = true;
                } else {
                    animating = true;
                }
            } else if self.backdrop_dirty {
                self.cover
                    .rebuild_backdrops(self.theme, self.lyrics_blur, creator);
                self.backdrop_dirty = false;
            }

            // Look-ahead pre-warming for the next queued track (< 5s remaining)
            if self.daemon.duration_ms > 5_000
                && self.daemon.duration_ms.saturating_sub(self.daemon.position_ms) <= 5_500
                && !self.tracks.is_empty()
            {
                if let Some(cur_idx) = self.tracks.iter().position(|t| t.id == tid) {
                    let nxt_idx = (cur_idx + 1) % self.tracks.len();
                    if let Some(nxt_tr) = self.tracks.get(nxt_idx) {
                        if nxt_tr.id != tid && self.prewarm_done_for_track != Some(nxt_tr.id) {
                            self.prewarm_done_for_track = Some(nxt_tr.id);
                            self.asset_worker.request_track(AssetRequest {
                                track_id: nxt_tr.id,
                                audio_path: nxt_tr.path.clone(),
                                title: Some(nxt_tr.title.clone()),
                                artist: Some(nxt_tr.display_artist.clone()),
                                theme: self.theme,
                                blur_level: self.lyrics_blur,
                                is_prewarm: true,
                            });
                        }
                    }
                }
            }
        } else if self.backdrop_dirty {
            self.cover
                .rebuild_backdrops(self.theme, self.lyrics_blur, creator);
            self.backdrop_dirty = false;
        }

        // List scroll spring
        let row_h = 56.0_f32;
        let visible_h = 490.0_f32;
        let target_y = (self.selected_idx as f32 * row_h - visible_h * 0.4).max(0.0);
        self.list_scroll.target = target_y;
        if self.list_scroll.step(dt, 14.0) {
            animating = true;
        }

        if !self.screen_off
            && self.auto_screen_off_secs > 0
            && self.last_input_at.elapsed().as_secs() >= u64::from(self.auto_screen_off_secs)
        {
            self.screen_off = true;
        }

        // Advance monotonic lyrics/playback clock every frame
        if self.daemon.is_playing {
            self.smooth_clock_pos_ms += f64::from(dt.clamp(0.0, 0.1)) * 1000.0;
        }

        // Lyric scroll spring (pixel-exact from cached wrapped_lyrics, omega = 8.5)
        self.ensure_wrapped_lyrics(fonts);
        let pos_ms = self.lyrics_pos_ms();
        let active = self.lyrics.active_line_index(pos_ms);
        if just_loaded_lyrics && !self.wrapped_lyrics.is_empty() {
            let start = active.unwrap_or(0).saturating_sub(1);
            self.prewarm_lyric_window(fonts, start, 6);
        } else if self.prewarm_lyric_progressive(fonts, 2) {
            animating = true;
        }
        if active != self.active_lyric_line_id {
            self.past_lyric_line_id = self.active_lyric_line_id;
            self.active_lyric_line_id = active;
            self.past_line_fade_at = Instant::now();
        }
        if self.past_lyric_line_id.is_some()
            && self.past_line_fade_at.elapsed().as_millis() < 320
            && self.screen == Screen::NowPlaying
            && !self.screen_off
        {
            animating = true;
        }
        if let Some(active) = active {
            let (_, _, _, _, _, subline_h, para_gap) = lyric_pane_layout(self.np_mode);
            let mut y_acc = 0.0_f32;
            for (idx, wrapped) in self.wrapped_lyrics.iter().enumerate() {
                if idx == active {
                    break;
                }
                let lines_cnt = wrapped.len().max(1) as f32;
                y_acc += lines_cnt * subline_h as f32 + para_gap as f32;
            }
            self.lyric_scroll.target = y_acc;
        } else {
            self.lyric_scroll.target = 0.0;
        }
        if self.lyric_scroll.step(dt, 8.5) {
            animating = true;
        }

        // Cassette & Vinyl rotation + Tonearm sweep + VU Ballistics at 60fps
        if self.daemon.is_playing && self.np_mode == NowPlayingMode::Cassette {
            self.cassette_angle = (self.cassette_angle + f64::from(dt) * 1.8) % (2.0 * PI);
            animating = true;
        }
        let playing_vinyl = self.daemon.is_playing && self.np_mode == NowPlayingMode::VinylTurntable;
        if playing_vinyl {
            self.vinyl_rpm_factor = (self.vinyl_rpm_factor + f64::from(dt) * 2.8).min(1.0);
        } else {
            self.vinyl_rpm_factor = (self.vinyl_rpm_factor - f64::from(dt) * 1.9).max(0.0);
        }
        if self.vinyl_rpm_factor > 0.001 && self.np_mode == NowPlayingMode::VinylTurntable {
            // 33⅓ RPM = 3.49 rad/s (~200 deg/s) with smooth spin-up / spin-down inertia
            self.vinyl_angle =
                (self.vinyl_angle + f64::from(dt) * 3.49 * self.vinyl_rpm_factor) % (2.0 * PI);
            animating = true;
        }
        let dur_ms_v = self.daemon.duration_ms.max(1);
        let frac_v = (self.smooth_pos_ms() as f64 / dur_ms_v as f64).clamp(0.0, 1.0);
        let target_arm = if playing_vinyl {
            1.78 + 0.37 * frac_v
        } else {
            1.48
        };
        let arm_diff = target_arm - self.tonearm_angle;
        if arm_diff.abs() > 0.0015 {
            self.tonearm_angle += arm_diff * (f64::from(dt) * 7.5).min(1.0);
            if self.np_mode == NowPlayingMode::VinylTurntable {
                animating = true;
            }
        } else {
            self.tonearm_angle = target_arm;
        }
        self.vu_ballistics.step(
            dt,
            self.daemon.vu_left_db,
            self.daemon.vu_right_db,
            self.daemon.vu_peak_l,
            self.daemon.vu_peak_r,
        );

        let theatre_orbital = self.np_mode == NowPlayingMode::TheatreView
            && self.theme.def().supports_album_blur
            && self.cover.raw_cover.is_some();
        if self.screen == Screen::NowPlaying
            && !self.screen_off
            && (theatre_orbital
                || (!self.eco_mode
                    && self.backdrop_style == BackdropStyle::SpicyBlurredMotion
                    && self.np_mode != NowPlayingMode::Cassette))
        {
            self.orbital_time += dt;
            animating = true;
        }
        if self.screen == Screen::NowPlaying
            && self.np_mode == NowPlayingMode::TheatreView
            && self.theatre_wake_at.elapsed().as_secs_f32() < 3.2
        {
            animating = true;
        }

        if self.daemon.is_playing
            && self.screen == Screen::NowPlaying
            && matches!(
                self.np_mode,
                NowPlayingMode::VisualizerStudio
                    | NowPlayingMode::DualAnalogVuMeter
                    | NowPlayingMode::VinylTurntable
                    | NowPlayingMode::Cassette
                    | NowPlayingMode::AudiophileTelemetry
            )
        {
            animating = true;
        }

        if self.daemon.is_playing && self.screen == Screen::NowPlaying {
            animating = true;
        }

        animating
    }

    pub fn render(
        &mut self,
        canvas: &mut Canvas<Window>,
        fonts: &mut FontEngine<'a>,
        icons: &mut IconSet<'a>,
    ) {
        if self.screen_off {
            canvas.set_clip_rect(Some(Rect::new(0, 0, WIN_W as u32, WIN_H as u32)));
            canvas.set_draw_color(Color::RGB(0, 0, 0));
            let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, WIN_H as u32));
            canvas.set_clip_rect(None);
            return;
        }

        let th = self.theme.colors();
        canvas.set_blend_mode(BlendMode::Blend);
        canvas.set_clip_rect(Some(Rect::new(0, 0, WIN_W as u32, WIN_H as u32)));

        if self.startup_scan_visible {
            let s = *i18n::strings(self.language);
            render_startup_scan_view(
                canvas,
                fonts,
                &self.daemon,
                &s,
                self.scan_sweep_phase,
                &th,
            );
            canvas.set_clip_rect(None);
            return;
        }

        canvas.set_draw_color(th.bg_base);
        let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, WIN_H as u32));

        match self.screen {
            Screen::Library => {
                self.render_library(canvas, fonts, icons);
                self.render_top_power_button(canvas, icons, &th);
            }
            Screen::NowPlaying => self.render_now_playing(canvas, fonts, icons),
        }

        match &self.overlay {
            OverlayModal::None => {}
            OverlayModal::EqDsp { row } => self.render_eq_modal(canvas, fonts, *row),
            OverlayModal::Theme { row } => self.render_theme_modal(canvas, fonts, *row),
            OverlayModal::Settings { tab, row } => self.render_settings_modal(canvas, fonts, *tab, *row),
            OverlayModal::ContextMenu { row } => self.render_context_modal(canvas, fonts, *row),
            OverlayModal::ExitConfirm { row } => self.render_exit_confirm_modal(canvas, fonts, *row),
            OverlayModal::SortSearch {
                mode_search,
                kbd_row,
                kbd_col,
            } => self.render_sort_search_modal(canvas, fonts, *mode_search, *kbd_row, *kbd_col),
        }

        if self.hold_locked {
            fill_rounded_rect_aa(canvas, WIN_W - 148, 18, 120, 32, 16, th.pill_bg);
            draw_rounded_border(canvas, WIN_W - 148, 18, 120, 32, 16, th.border_subtle);
            draw_icon(canvas, icons, "lock_hold", 24, WIN_W - 136, 22, ACCENT_AMBER);
            fonts.draw_text(
                canvas,
                FontFace::InterSemiBold,
                13,
                "HOLD",
                WIN_W - 104,
                26,
                th.text_primary,
            );
        }

        if let Some((msg, at)) = &self.status_toast {
            if at.elapsed().as_secs_f32() < 2.2 {
                let w = fonts.measure_width(FontFace::InterSemiBold, 14.0, msg) as i32 + 36;
                let x = (WIN_W - w) / 2;
                fill_rounded_rect_aa(canvas, x, 24, w, 36, 18, th.bg_card);
                draw_rounded_border(canvas, x, 24, w, 36, 18, th.border_subtle);
                fonts.draw_text_centered_y(
                    canvas,
                    FontFace::InterSemiBold,
                    14,
                    msg,
                    x + 18,
                    24,
                    36,
                    th.text_primary,
                );
            }
        }

        self.render_keycap_hint_bar(canvas, fonts);
        canvas.set_clip_rect(None);
    }

    fn render_library(
        &mut self,
        canvas: &mut Canvas<Window>,
        fonts: &mut FontEngine<'a>,
        icons: &mut IconSet<'a>,
    ) {
        let th = self.theme.colors();
        // Soft full-screen ambient backdrop (no hard horizontal cut)
        self.cover.backdrop.set_alpha_mod(if th.is_glass { 195 } else { 95 });
        let _ = canvas.copy(
            &self.cover.backdrop,
            None,
            Some(Rect::new(0, 0, WIN_W as u32, WIN_H as u32)),
        );
        self.cover.backdrop.set_alpha_mod(255);

        // Left slim icon rail (64px)
        canvas.set_draw_color(th.rail_bg);
        let _ = canvas.fill_rect(Rect::new(0, 0, 64, WIN_H as u32));
        canvas.set_draw_color(if self.sidebar_focused { th.accent } else { th.border_subtle });
        let _ = canvas.fill_rect(Rect::new(if self.sidebar_focused { 62 } else { 63 }, 0, if self.sidebar_focused { 2 } else { 1 }, WIN_H as u32));

        for (i, tab) in LibraryTab::ALL.iter().enumerate() {
            let y = 66 + i as i32 * 52;
            let active = *tab == self.lib_tab;
            let focused = self.sidebar_focused && self.sidebar_idx == i;
            if focused {
                fill_rounded_rect_aa(
                    canvas,
                    12,
                    y - 2,
                    40,
                    40,
                    11,
                    Color::RGBA(th.accent.r, th.accent.g, th.accent.b, 72),
                );
                fill_rounded_rect_aa(canvas, 14, y, 36, 36, 10, th.pill_bg);
                draw_rounded_border(canvas, 12, y - 2, 40, 40, 11, th.accent);
            } else if active {
                fill_rounded_rect_aa(canvas, 14, y, 36, 36, 10, th.pill_bg);
                draw_rounded_border(canvas, 14, y, 36, 36, 10, th.border_subtle);
            }
            let tint = if focused || active { th.accent } else { th.text_muted };
            draw_icon(canvas, icons, tab.icon_name(), 24, 20, y + 6, tint);
        }

        // Bottom Theme (4-swatch) / Settings / EQ / Search icons in rail
        let theme_focused = self.sidebar_focused && self.sidebar_idx == 5;
        if theme_focused {
            fill_rounded_rect_aa(
                canvas,
                12,
                WIN_H - 230,
                40,
                40,
                11,
                Color::RGBA(th.accent.r, th.accent.g, th.accent.b, 72),
            );
            draw_rounded_border(canvas, 12, WIN_H - 230, 40, 40, 11, th.accent);
        } else {
            fill_rounded_rect_aa(canvas, 14, WIN_H - 228, 36, 36, 10, th.pill_bg);
            draw_rounded_border(canvas, 14, WIN_H - 228, 36, 36, 10, th.border_subtle);
        }
        // 2x2 Theme Swatch icon inside 24x24 center (20, WIN_H - 222)
        fill_rounded_rect_aa(canvas, 22, WIN_H - 220, 9, 9, 3, th.accent);
        fill_rounded_rect_aa(canvas, 33, WIN_H - 220, 9, 9, 3, th.accent_secondary);
        fill_rounded_rect_aa(canvas, 22, WIN_H - 209, 9, 9, 3, th.text_primary);
        fill_rounded_rect_aa(canvas, 33, WIN_H - 209, 9, 9, 3, ACCENT_AMBER);

        let settings_focused = self.sidebar_focused && self.sidebar_idx == 6;
        if settings_focused {
            fill_rounded_rect_aa(
                canvas,
                12,
                WIN_H - 184,
                40,
                40,
                11,
                Color::RGBA(th.accent.r, th.accent.g, th.accent.b, 72),
            );
            draw_rounded_border(canvas, 12, WIN_H - 184, 40, 40, 11, th.accent);
        }
        draw_icon(
            canvas,
            icons,
            "settings",
            24,
            20,
            WIN_H - 176,
            if settings_focused { th.accent } else { th.text_muted },
        );

        let eq_focused = self.sidebar_focused && self.sidebar_idx == 7;
        if eq_focused {
            fill_rounded_rect_aa(
                canvas,
                12,
                WIN_H - 138,
                40,
                40,
                11,
                Color::RGBA(th.accent.r, th.accent.g, th.accent.b, 72),
            );
            draw_rounded_border(canvas, 12, WIN_H - 138, 40, 40, 11, th.accent);
        }
        draw_icon(
            canvas,
            icons,
            "eq",
            24,
            20,
            WIN_H - 130,
            if eq_focused { th.accent } else { th.text_muted },
        );

        let search_focused = self.sidebar_focused && self.sidebar_idx == 8;
        if search_focused {
            fill_rounded_rect_aa(
                canvas,
                12,
                WIN_H - 92,
                40,
                40,
                11,
                Color::RGBA(th.accent.r, th.accent.g, th.accent.b, 72),
            );
            draw_rounded_border(canvas, 12, WIN_H - 92, 40, 40, 11, th.accent);
        }
        draw_icon(
            canvas,
            icons,
            "search",
            24,
            20,
            WIN_H - 84,
            if search_focused { th.accent } else { th.text_muted },
        );

        // Editorial Header
        let s = i18n::strings(self.language);
        let header_x = 96;
        let title_str = self
            .group_filter
            .as_deref()
            .unwrap_or_else(|| self.lib_tab.label_with(self.language));
        fonts.draw_text(canvas, FontFace::InterBold, 34, title_str, header_x, 32, th.text_primary);

        let sub = if self.search_query.is_empty() {
            let (items_lbl, sort_lbl) = match self.language {
                Language::En => ("items", "Sort"),
                Language::Vi => ("mục", "Sắp xếp"),
            };
            format!(
                "{} {items_lbl} · {sort_lbl}: {} · {}",
                self.rows.len(),
                self.sort_order.label(),
                self.theme.label()
            )
        } else {
            let (search_lbl, match_lbl) = match self.language {
                Language::En => ("Search", "matches"),
                Language::Vi => ("Tìm", "kết quả"),
            };
            format!(
                "{search_lbl}: \"{}\" · {} {match_lbl}",
                self.search_query,
                self.rows.len(),
            )
        };
        fonts.draw_text(canvas, FontFace::InterRegular, 14, &sub, header_x, 78, th.text_muted);

        // Visible clickable Theme selector pill in Library top-right
        let theme_lbl = truncate_to_width(
            fonts,
            FontFace::InterSemiBold,
            13,
            &format!("{}: {}", s.theme_label, self.theme.label()),
            270,
        );
        let tp_w = (fonts.measure_width(FontFace::InterSemiBold, 13.0, &theme_lbl) as i32 + 44).max(168);
        let tp_x = WIN_W - tp_w - 28;
        fill_rounded_rect_aa(canvas, tp_x, 36, tp_w, 34, 17, th.pill_bg);
        draw_rounded_border(canvas, tp_x, 36, tp_w, 34, 17, th.border_subtle);
        fill_rounded_rect_aa(canvas, tp_x + 14, 49, 8, 8, 4, th.accent);
        fonts.draw_text_centered_y(
            canvas,
            FontFace::InterSemiBold,
            13,
            &theme_lbl,
            tp_x + 28,
            36,
            34,
            th.text_primary,
        );

        // Borderless list area
        let list_y = 118;
        let list_h = 540;
        canvas.set_clip_rect(Some(Rect::new(88, list_y, (WIN_W - 112) as u32, list_h as u32)));

        let scroll_y = self.list_scroll.value.round() as i32;
        if self.rows.is_empty() {
            let empty_title = if cfg!(unix) {
                "No music files found in /mnt/SDCARD/Music or /MEDIA"
            } else {
                "No music files found in ./music"
            };
            let empty_hint = if cfg!(unix) {
                "Put albums (.flac, .mp3, .wav, .m4a + .lrc/.elrc/.ttml) into /mnt/SDCARD/Music and press Settings -> Rescan."
            } else {
                "Drop .flac, .mp3, .wav, .m4a, or .ogg files (+ .lrc/.elrc/.ttml) into ./music and press X/C -> Rescan."
            };
            fonts.draw_text(
                canvas,
                FontFace::InterSemiBold,
                18,
                empty_title,
                header_x,
                list_y + 40,
                th.text_primary,
            );
            fonts.draw_text(
                canvas,
                FontFace::InterRegular,
                14,
                empty_hint,
                header_x,
                list_y + 72,
                th.text_muted,
            );
        } else {
            for (idx, row) in self.rows.iter().enumerate() {
                let ry = list_y + idx as i32 * 56 - scroll_y;
                if ry + 56 < list_y || ry > list_y + list_h {
                    continue;
                }
                let selected = idx == self.selected_idx;
                if selected {
                    fill_rounded_rect_aa(canvas, 88, ry + 2, WIN_W - 120, 50, 10, th.row_select_bg);
                    draw_rounded_border(canvas, 88, ry + 2, WIN_W - 120, 50, 10, th.border_subtle);
                    if !self.sidebar_focused {
                        fill_rounded_rect_aa(canvas, 88, ry + 13, 3, 28, 1, th.accent);
                    }
                }

                match row {
                    ListRow::Group {
                        title, subtitle, ..
                    } => {
                        draw_icon(
                            canvas,
                            icons,
                            self.lib_tab.icon_name(),
                            24,
                            104,
                            ry + 15,
                            if selected { th.accent } else { th.text_muted },
                        );
                        let t_fit = truncate_to_width(fonts, FontFace::InterSemiBold, 16, title, 780);
                        fonts.draw_text_centered_y(
                            canvas,
                            FontFace::InterSemiBold,
                            16,
                            &t_fit,
                            142,
                            ry + 5,
                            22,
                            th.text_primary,
                        );
                        let s_fit = truncate_to_width(fonts, FontFace::InterRegular, 13, subtitle, 780);
                        fonts.draw_text_centered_y(
                            canvas,
                            FontFace::InterRegular,
                            13,
                            &s_fit,
                            142,
                            ry + 27,
                            20,
                            th.text_muted,
                        );
                    }
                    ListRow::Track(tid) => {
                        if let Some(tr) = self.tracks.iter().find(|t| t.id == *tid) {
                            let is_cur = self.daemon.current_track_id == Some(tr.id);
                            let title_col = if is_cur { th.accent } else { th.text_primary };
                            let max_text_w = if tr.is_hires { 650 } else { 730 };
                            let t_fit = truncate_to_width(fonts, FontFace::InterSemiBold, 16, &tr.title, max_text_w);
                            fonts.draw_text_centered_y(
                                canvas,
                                FontFace::InterSemiBold,
                                16,
                                &t_fit,
                                106,
                                ry + 5,
                                22,
                                title_col,
                            );
                            let sub = format!("{} · {}", tr.display_artist, tr.album);
                            let s_fit = truncate_to_width(fonts, FontFace::InterRegular, 13, &sub, max_text_w);
                            fonts.draw_text_centered_y(
                                canvas,
                                FontFace::InterRegular,
                                13,
                                &s_fit,
                                106,
                                ry + 27,
                                20,
                                th.text_muted,
                            );
                            if tr.is_hires {
                                fill_rounded_rect_aa(canvas, WIN_W - 210, ry + 16, 60, 22, 11, th.pill_bg);
                                draw_rounded_border(canvas, WIN_W - 210, ry + 16, 60, 22, 11, th.border_subtle);
                                fonts.draw_text_centered_xy(
                                    canvas,
                                    FontFace::JetBrainsMono,
                                    10,
                                    "HI-RES",
                                    WIN_W - 210,
                                    ry + 16,
                                    60,
                                    22,
                                    th.accent_secondary,
                                );
                            }
                            let dur = format_ms(tr.duration_ms);
                            fonts.draw_text_right_centered_y(
                                canvas,
                                FontFace::JetBrainsMono,
                                13,
                                &dur,
                                WIN_W - 48,
                                ry + 2,
                                50,
                                th.text_muted,
                            );
                        }
                    }
                }
            }
        }
        canvas.set_clip_rect(None);

        // Bottom Mini-Player Bar (Liner / Theme style)
        if let Some(tr) = self.current_track().cloned() {
            canvas.set_draw_color(th.mini_bg);
            let _ = canvas.fill_rect(Rect::new(64, WIN_H - 96, (WIN_W - 64) as u32, 62));
            canvas.set_draw_color(th.border_subtle);
            let _ = canvas.fill_rect(Rect::new(64, WIN_H - 96, (WIN_W - 64) as u32, 1));

            if let Some(t36) = &self.cover.art_36 {
                let _ = canvas.copy(t36, None, Some(Rect::new(84, WIN_H - 83, 36, 36)));
            } else {
                fill_rounded_rect_aa(canvas, 84, WIN_H - 83, 36, 36, 6, th.bg_card);
                draw_icon(canvas, icons, "music_note", 24, 90, WIN_H - 77, th.text_muted);
            }

            let mp_title = truncate_to_width(fonts, FontFace::InterSemiBold, 15, &tr.title, 330);
            fonts.draw_text_centered_y(
                canvas,
                FontFace::InterSemiBold,
                15,
                &mp_title,
                132,
                WIN_H - 87,
                22,
                th.text_primary,
            );
            let mp_art = truncate_to_width(fonts, FontFace::InterRegular, 12, &tr.display_artist, 330);
            fonts.draw_text_centered_y(
                canvas,
                FontFace::InterRegular,
                12,
                &mp_art,
                132,
                WIN_H - 65,
                20,
                th.text_muted,
            );

            // Center Play/Pause indicator
            let play_icon = if self.daemon.is_playing { "pause" } else { "play" };
            draw_icon(canvas, icons, play_icon, 24, WIN_W / 2 - 12, WIN_H - 77, th.text_primary);

            // Slim 3px progress line at top of mini-player
            let pos_ms = self.smooth_pos_ms();
            draw_progress_bar(
                canvas,
                64,
                WIN_H - 96,
                WIN_W - 64,
                pos_ms,
                self.daemon.duration_ms,
                false,
                &th,
            );
        }
    }

    fn render_orbital_backdrop(&mut self, canvas: &mut Canvas<Window>, is_fullscreen: bool) {
        let th = self.theme.colors();
        let force_theatre_orbital = self.np_mode == NowPlayingMode::TheatreView
            && self.theme.def().supports_album_blur
            && self.cover.raw_cover.is_some();

        if force_theatre_orbital
            || (self.backdrop_style == BackdropStyle::SpicyBlurredMotion && !self.eco_mode)
        {
            canvas.set_draw_color(th.bg_base);
            let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, WIN_H as u32));

            let t = self.orbital_time;
            // Layer 1: 1.65x scale, +0.04 rad/s rotation + Lissajous drift
            let size1 = (WIN_W as f32 * 1.65).round() as u32;
            let dx1 = (t * 0.25).sin() * 45.0;
            let dy1 = (t * 0.20).cos() * 35.0;
            let cx1 = (WIN_W as f32 * 0.5 + dx1).round() as i32;
            let cy1 = (WIN_H as f32 * 0.5 + dy1).round() as i32;
            let angle1 = f64::from(t * 0.04).to_degrees();
            self.cover.orbital_64.set_alpha_mod(255);
            let _ = canvas.copy_ex(
                &self.cover.orbital_64,
                None,
                Some(Rect::new(
                    cx1 - (size1 as i32 / 2),
                    cy1 - (size1 as i32 / 2),
                    size1,
                    size1,
                )),
                angle1,
                None,
                false,
                false,
            );

            // Layer 2: 1.85x scale, -0.03 rad/s counter-rotation at alpha=110
            let size2 = (WIN_W as f32 * 1.85).round() as u32;
            let dx2 = (t * 0.18).cos() * -35.0;
            let dy2 = (t * 0.22).sin() * 30.0;
            let cx2 = (WIN_W as f32 * 0.5 + dx2).round() as i32;
            let cy2 = (WIN_H as f32 * 0.5 + dy2).round() as i32;
            let angle2 = -f64::from(t * 0.03).to_degrees();
            self.cover.orbital_64.set_alpha_mod(110);
            let _ = canvas.copy_ex(
                &self.cover.orbital_64,
                None,
                Some(Rect::new(
                    cx2 - (size2 as i32 / 2),
                    cy2 - (size2 as i32 / 2),
                    size2,
                    size2,
                )),
                angle2,
                None,
                false,
                false,
            );
            self.cover.orbital_64.set_alpha_mod(255);

            // Adaptive Luminance Scrim + backdrop_dimming (default 55%) ensuring crisp lyric contrast
            let lum = self.cover.avg_luminance;
            let base_scrim = if lum > 0.55 {
                140_u8
            } else if lum > 0.35 {
                112_u8
            } else {
                89_u8
            };
            let user_scrim =
                ((f32::from(self.ui_cfg.backdrop_dimming) / 100.0) * 255.0).round() as u8;
            let scrim_a = if is_fullscreen {
                base_scrim.max(self.lyrics_blur.scrim_alpha()).max(user_scrim)
            } else {
                base_scrim.max(user_scrim)
            };
            canvas.set_draw_color(Color::RGBA(6, 6, 12, scrim_a));
            let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, WIN_H as u32));
            return;
        }

        match self.backdrop_style {
            BackdropStyle::SolidThemeColor => {
                canvas.set_draw_color(th.bg_base);
                let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, WIN_H as u32));
            }
            BackdropStyle::StaticAmbientTint => {
                let bg_tex = if is_fullscreen {
                    &self.cover.backdrop_full
                } else {
                    &self.cover.backdrop
                };
                let _ = canvas.copy(
                    bg_tex,
                    None,
                    Some(Rect::new(0, 0, WIN_W as u32, WIN_H as u32)),
                );
                if is_fullscreen {
                    let scrim_a = self.lyrics_blur.scrim_alpha();
                    if scrim_a > 0 {
                        canvas.set_draw_color(Color::RGBA(
                            th.bg_base.r,
                            th.bg_base.g,
                            th.bg_base.b,
                            scrim_a,
                        ));
                        let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, WIN_H as u32));
                    }
                }
            }
            BackdropStyle::SpicyBlurredMotion => {
                // Eco Mode: fast single-pass 1024x768 pre-blurred backdrop (7x less GPU fillrate)
                let bg_tex = if is_fullscreen {
                    &self.cover.backdrop_full
                } else {
                    &self.cover.backdrop
                };
                let _ = canvas.copy(
                    bg_tex,
                    None,
                    Some(Rect::new(0, 0, WIN_W as u32, WIN_H as u32)),
                );
                let user_scrim =
                    ((f32::from(self.ui_cfg.backdrop_dimming) / 100.0) * 255.0).round() as u8;
                let scrim_a = if is_fullscreen {
                    self.lyrics_blur.scrim_alpha().max(user_scrim)
                } else {
                    user_scrim / 2
                };
                if scrim_a > 0 {
                    canvas.set_draw_color(Color::RGBA(6, 6, 12, scrim_a));
                    let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, WIN_H as u32));
                }
            }
        }
    }

    fn render_now_playing(
        &mut self,
        canvas: &mut Canvas<Window>,
        fonts: &mut FontEngine<'a>,
        icons: &mut IconSet<'a>,
    ) {
        let is_full = matches!(
            self.np_mode,
            NowPlayingMode::FullscreenLyrics | NowPlayingMode::TheatreView
        );
        self.render_orbital_backdrop(canvas, is_full);

        match self.np_mode {
            NowPlayingMode::SplitView => self.render_split_view(canvas, fonts, icons),
            NowPlayingMode::FullscreenLyrics => self.render_fullscreen_lyrics(canvas, fonts, icons),
            NowPlayingMode::TheatreView => {
                if let Some(tr) = self.current_track().cloned() {
                    let th = self.theme.colors();
                    let pos_ms = self.lyrics_pos_ms();
                    let elapsed = self.theatre_wake_at.elapsed().as_secs_f32();
                    let wake_alpha = if elapsed >= 3.0 {
                        0
                    } else if elapsed >= 2.5 {
                        (((3.0 - elapsed) / 0.5) * 255.0).round() as u8
                    } else {
                        255
                    };
                    render_theatre_view(
                        canvas,
                        fonts,
                        &self.cover,
                        &tr,
                        &self.lyrics,
                        pos_ms,
                        self.daemon.duration_ms,
                        self.daemon.is_playing,
                        wake_alpha,
                        &th,
                    );
                }
            }
            NowPlayingMode::VisualizerStudio => {
                if let Some(tr) = self.current_track().cloned() {
                    let th = self.theme.colors();
                    let style = VisualizerStyle::from_u8(self.ui_cfg.visualizer_style);
                    render_visualizer_studio(
                        canvas,
                        fonts,
                        &self.cover,
                        &tr,
                        &self.daemon,
                        style,
                        self.ui_cfg.visualizer_sens_db,
                        &th,
                    );
                }
            }
            NowPlayingMode::DualAnalogVuMeter => {
                if let Some(tr) = self.current_track().cloned() {
                    let th = self.theme.colors();
                    render_dual_vu_meter(
                        canvas,
                        fonts,
                        &tr,
                        &self.daemon,
                        self.vu_ballistics,
                        &th,
                    );
                }
            }
            NowPlayingMode::Cassette => self.render_cassette_mode(canvas, fonts, icons),
            NowPlayingMode::VinylTurntable => {
                if let Some(tr) = self.current_track().cloned() {
                    let th = self.theme.colors();
                    let pos_ms = self.smooth_pos_ms();
                    render_vinyl_turntable(
                        canvas,
                        fonts,
                        &self.cover,
                        &tr,
                        pos_ms,
                        self.daemon.duration_ms,
                        self.vinyl_angle,
                        self.tonearm_angle,
                        self.disc_style,
                        self.daemon.is_playing,
                        &th,
                    );
                }
            }
            NowPlayingMode::AudiophileTelemetry => {
                if let Some(tr) = self.current_track().cloned() {
                    let th = self.theme.colors();
                    render_audiophile_telemetry(
                        canvas,
                        fonts,
                        icons,
                        &tr,
                        &self.daemon,
                        &th,
                    );
                }
            }
        }
    }

    fn render_split_view(
        &mut self,
        canvas: &mut Canvas<Window>,
        fonts: &mut FontEngine<'a>,
        icons: &mut IconSet<'a>,
    ) {
        let th = self.theme.colors();
        let nothing_msg = match self.language {
            Language::En => "Nothing Playing — Press B/X to browse library",
            Language::Vi => "Chưa phát nhạc — Nhấn B/X để duyệt thư viện",
        };
        let Some(tr) = self.current_track().cloned() else {
            fonts.draw_text(
                canvas,
                FontFace::InterSemiBold,
                22,
                nothing_msg,
                220,
                360,
                th.text_primary,
            );
            return;
        };

        // Left Column (strict 368px clip bounds)
        canvas.set_clip_rect(Some(Rect::new(32, 84, 368, 636)));
        let art_x = 40;
        let art_y = 92;

        // Ambient colored glow behind album art
        let _ = canvas.copy(
            &self.cover.glow,
            None,
            Some(Rect::new(art_x - 36, art_y - 36, 412, 412)),
        );

        if let Some(t340) = &self.cover.art_340 {
            let _ = canvas.copy(t340, None, Some(Rect::new(art_x, art_y, 340, 340)));
            draw_rounded_border(canvas, art_x, art_y, 340, 340, 14, th.border_subtle);
        } else {
            fill_rounded_rect_aa(canvas, art_x, art_y, 340, 340, 14, th.bg_elevated);
            draw_rounded_border(canvas, art_x, art_y, 340, 340, 14, th.border_subtle);
            draw_icon(canvas, icons, "album", 32, art_x + 154, art_y + 154, th.text_dim);
        }

        // Title + Artist + Heart (pixel-exact truncation so text never touches Heart icon)
        let meta_y = 456;
        let title_fit = truncate_to_width(fonts, FontFace::InterSemiBold, 24, &tr.title, 300);
        fonts.draw_text(
            canvas,
            FontFace::InterSemiBold,
            24,
            &title_fit,
            art_x,
            meta_y,
            th.text_primary,
        );
        let art_fit = truncate_to_width(fonts, FontFace::InterRegular, 16, &tr.display_artist, 300);
        fonts.draw_text(
            canvas,
            FontFace::InterRegular,
            16,
            &art_fit,
            art_x,
            meta_y + 32,
            th.text_muted,
        );
        let heart = if tr.is_favorite {
            "heart_filled"
        } else {
            "heart_outline"
        };
        let heart_col = if tr.is_favorite {
            th.accent
        } else {
            th.text_muted
        };
        draw_icon(canvas, icons, heart, 24, art_x + 314, meta_y + 6, heart_col);

        // Quality badge pill + Live DAC / Bit-Perfect pill
        let badge_text = format!(
            "{}-BIT / {:.1}KHZ {}",
            tr.bit_depth,
            f64::from(tr.sample_rate) / 1000.0,
            tr.codec
        );
        let bw = fonts.measure_width(FontFace::JetBrainsMono, 11.0, &badge_text) as i32 + 22;
        fill_rounded_rect_aa(canvas, art_x, meta_y + 66, bw, 24, 12, th.pill_bg);
        draw_rounded_border(canvas, art_x, meta_y + 66, bw, 24, 12, th.border_subtle);
        fonts.draw_text_centered_xy(
            canvas,
            FontFace::JetBrainsMono,
            11,
            &badge_text,
            art_x,
            meta_y + 66,
            bw,
            24,
            th.text_muted,
        );

        let raw_dac_label = if self.daemon.signal_path.is_dsd_dop {
            "DSD DoP · BIT-PERFECT"
        } else if self.daemon.signal_path.is_bit_perfect {
            if self.daemon.cx31993_detected {
                "CX31993 · BIT-PERFECT"
            } else {
                "BIT-PERFECT"
            }
        } else if self.daemon.cx31993_detected {
            "CX31993 · RESAMPLED"
        } else if !self.daemon.active_dac_name.is_empty() {
            self.daemon.active_dac_name.as_str()
        } else if self.daemon.headphones_plugged {
            "3.5mm Headphone"
        } else {
            "Internal Speaker"
        };
        let avail_dw = (340 - bw - 8).max(40);
        let dac_badge = truncate_to_width(
            fonts,
            FontFace::JetBrainsMono,
            10,
            raw_dac_label,
            (avail_dw - 34).max(20) as u32,
        );
        let dw = (fonts.measure_width(FontFace::JetBrainsMono, 10.0, &dac_badge) as i32 + 34)
            .min(avail_dw);
        if avail_dw >= 48 {
            let dx = art_x + bw + 8;
            let led_col = if self.daemon.signal_path.is_bit_perfect {
                Color::RGB(52, 211, 153) // Audiophile emerald LED
            } else {
                ACCENT_AMBER // Resampled/DSP amber LED
            };
            fill_rounded_rect_aa(canvas, dx, meta_y + 66, dw, 24, 12, th.pill_bg);
            draw_rounded_border(canvas, dx, meta_y + 66, dw, 24, 12, th.border_subtle);
            fill_rounded_rect_aa(canvas, dx + 9, meta_y + 75, 6, 6, 3, led_col);
            fonts.draw_text_centered_y(
                canvas,
                FontFace::JetBrainsMono,
                10,
                &dac_badge,
                dx + 20,
                meta_y + 66,
                24,
                if self.daemon.signal_path.is_bit_perfect {
                    Color::RGB(167, 243, 208)
                } else {
                    th.text_muted
                },
            );
        }

        // Progress bar (3px) + A-B Loop markers + timestamps
        let pos_ms = self.smooth_pos_ms();
        let bar_y = meta_y + 110;
        draw_progress_bar(
            canvas,
            art_x,
            bar_y,
            340,
            pos_ms,
            self.daemon.duration_ms,
            self.seeking_active,
            &th,
        );
        draw_ab_loop_markers(
            canvas,
            art_x,
            bar_y,
            340,
            self.daemon.ab_loop_a_ms,
            self.daemon.ab_loop_b_ms,
            self.daemon.duration_ms,
            &th,
        );
        fonts.draw_text_centered_y(
            canvas,
            FontFace::JetBrainsMono,
            12,
            &format_ms(pos_ms),
            art_x,
            bar_y + 10,
            20,
            th.text_muted,
        );
        let dur_s = format_ms(self.daemon.duration_ms);
        fonts.draw_text_right_centered_y(
            canvas,
            FontFace::JetBrainsMono,
            12,
            &dur_s,
            art_x + 340,
            bar_y + 10,
            20,
            th.text_muted,
        );

        // Transport controls
        let ctrl_y = bar_y + 42;
        let shuf_col = if self.daemon.shuffle {
            th.accent
        } else {
            th.text_muted
        };
        draw_icon(canvas, icons, "shuffle", 24, art_x + 38, ctrl_y + 4, shuf_col);
        draw_icon(canvas, icons, "prev", 24, art_x + 98, ctrl_y + 4, th.text_primary);
        let pp = if self.daemon.is_playing { "pause" } else { "play" };
        draw_icon(canvas, icons, pp, 32, art_x + 154, ctrl_y, th.text_primary);
        draw_icon(canvas, icons, "next", 24, art_x + 218, ctrl_y + 4, th.text_primary);
        let rep_icon = if self.daemon.repeat_mode == RepeatMode::One {
            "repeat_one"
        } else {
            "repeat_all"
        };
        let rep_col = if self.daemon.repeat_mode == RepeatMode::Off {
            th.text_muted
        } else {
            th.accent
        };
        draw_icon(canvas, icons, rep_icon, 24, art_x + 278, ctrl_y + 4, rep_col);

        // Volume bar + Real-Time Peak Output Level (dBFS)
        let vol_y = ctrl_y + 48;
        let vol_pct = (self.daemon.volume * 100.0).round() as u32;
        let vol_str = format!("VOL {vol_pct}%");
        fonts.draw_text_centered_y(
            canvas,
            FontFace::JetBrainsMono,
            11,
            &vol_str,
            art_x,
            vol_y,
            20,
            th.text_muted,
        );
        let vbar_x = art_x + 68;
        let vbar_w = 136;
        let vbar_y = vol_y + 8;
        fill_rounded_rect_aa(canvas, vbar_x, vbar_y, vbar_w, 4, 2, th.pill_bg);
        let vfill = ((f32::from(vbar_w as u16) * self.daemon.volume.clamp(0.0, 1.0)).round() as i32)
            .max(if vol_pct > 0 { 4 } else { 0 });
        if vfill > 0 {
            fill_rounded_rect_aa(canvas, vbar_x, vbar_y, vfill, 4, 2, th.accent);
        }
        let peak_db = self.daemon.peak_output_dbfs;
        let peak_str = if peak_db <= -89.0 {
            "PEAK -- dBFS".to_string()
        } else {
            format!("PEAK {peak_db:+.1} dBFS")
        };
        let peak_col = if peak_db >= -0.15 {
            Color::RGB(248, 113, 113)
        } else if peak_db >= -20.0 {
            Color::RGB(52, 211, 153)
        } else if peak_db <= -89.0 {
            th.text_dim
        } else {
            ACCENT_AMBER
        };
        fonts.draw_text_right_centered_y(
            canvas,
            FontFace::JetBrainsMono,
            11,
            &peak_str,
            art_x + 340,
            vol_y,
            20,
            peak_col,
        );
        canvas.set_clip_rect(Some(Rect::new(0, 0, WIN_W as u32, WIN_H as u32)));

        // Right Column (540px with clean right margin): Spicy Lyrics
        let (x, y, w, h, font_px, subline_h, para_gap) = lyric_pane_layout(NowPlayingMode::SplitView);
        self.render_spicy_lyrics_pane(canvas, fonts, x, y, w, h, font_px, subline_h, para_gap);
    }

    fn render_fullscreen_lyrics(
        &mut self,
        canvas: &mut Canvas<Window>,
        fonts: &mut FontEngine<'a>,
        icons: &mut IconSet<'a>,
    ) {
        let Some(tr) = self.current_track().cloned() else {
            return;
        };
        let th = self.theme.colors();

        // Top HUD (56px)
        canvas.set_draw_color(Color::RGBA(th.rail_bg.r, th.rail_bg.g, th.rail_bg.b, 185));
        let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, 56));
        canvas.set_draw_color(th.border_subtle);
        let _ = canvas.fill_rect(Rect::new(0, 55, WIN_W as u32, 1));

        if let Some(t36) = &self.cover.art_36 {
            let _ = canvas.copy(t36, None, Some(Rect::new(28, 10, 36, 36)));
        } else {
            fill_rounded_rect_aa(canvas, 28, 10, 36, 36, 6, th.bg_card);
            draw_icon(canvas, icons, "music_note", 24, 34, 16, th.text_muted);
        }

        // Dynamic right-to-left pill placement so badges never collide
        let badge = format!(
            "{}-BIT / {:.1}KHZ {}",
            tr.bit_depth,
            f64::from(tr.sample_rate) / 1000.0,
            tr.codec
        );
        let bw = fonts.measure_width(FontFace::JetBrainsMono, 11.0, &badge) as i32 + 22;
        let bx = WIN_W - bw - 28;
        fill_rounded_rect_aa(canvas, bx, 16, bw, 24, 12, th.pill_bg);
        draw_rounded_border(canvas, bx, 16, bw, 24, 12, th.border_subtle);
        fonts.draw_text_centered_xy(
            canvas,
            FontFace::JetBrainsMono,
            11,
            &badge,
            bx,
            16,
            bw,
            24,
            th.text_muted,
        );

        let theme_pill = format!("Theme: {}", self.theme.label());
        let tw = (fonts.measure_width(FontFace::InterSemiBold, 12.0, &theme_pill) as i32 + 24).max(110);
        let tx = bx - tw - 10;
        self.hud_theme_rect = Rect::new(tx, 15, tw as u32, 26);
        fill_rounded_rect_aa(canvas, tx, 15, tw, 26, 13, th.pill_bg);
        draw_rounded_border(canvas, tx, 15, tw, 26, 13, th.border_subtle);
        fonts.draw_text_centered_xy(
            canvas,
            FontFace::InterSemiBold,
            12,
            &theme_pill,
            tx,
            15,
            tw,
            26,
            th.accent,
        );

        let blur_pill = format!("Blur: {}", self.lyrics_blur.label());
        let blw = (fonts.measure_width(FontFace::InterSemiBold, 12.0, &blur_pill) as i32 + 24).max(88);
        let blx = tx - blw - 10;
        self.hud_blur_rect = Rect::new(blx, 15, blw as u32, 26);
        fill_rounded_rect_aa(canvas, blx, 15, blw, 26, 13, th.pill_bg);
        draw_rounded_border(canvas, blx, 15, blw, 26, 13, th.border_subtle);
        fonts.draw_text_centered_xy(
            canvas,
            FontFace::InterSemiBold,
            12,
            &blur_pill,
            blx,
            15,
            blw,
            26,
            th.text_primary,
        );

        let title_max_w = (blx - 94).max(120) as u32;
        let t_fit = truncate_to_width(fonts, FontFace::InterSemiBold, 16, &tr.title, title_max_w);
        fonts.draw_text_centered_y(
            canvas,
            FontFace::InterSemiBold,
            16,
            &t_fit,
            78,
            7,
            22,
            th.text_primary,
        );
        let a_fit = truncate_to_width(fonts, FontFace::InterRegular, 12, &tr.display_artist, title_max_w);
        fonts.draw_text_centered_y(
            canvas,
            FontFace::InterRegular,
            12,
            &a_fit,
            78,
            29,
            19,
            th.text_muted,
        );

        // 3px progress bar along bottom edge of HUD
        let pos_ms = self.smooth_pos_ms();
        draw_progress_bar(
            canvas,
            0,
            53,
            WIN_W,
            pos_ms,
            self.daemon.duration_ms,
            false,
            &th,
        );

        // Fullscreen Spicy Lyrics (34px Bold, auto-wrapped clean)
        let (x, y, w, h, font_px, subline_h, para_gap) =
            lyric_pane_layout(NowPlayingMode::FullscreenLyrics);
        self.render_spicy_lyrics_pane(canvas, fonts, x, y, w, h, font_px, subline_h, para_gap);
    }

    #[allow(clippy::too_many_arguments)]
    fn render_spicy_lyrics_pane(
        &mut self,
        canvas: &mut Canvas<Window>,
        fonts: &mut FontEngine<'a>,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        font_px: u16,
        subline_h: i32,
        para_gap: i32,
    ) {
        if self.lyrics.lines.is_empty() {
            let th = self.theme.colors();
            let loc = i18n::strings(self.language);
            fonts.draw_text(
                canvas,
                FontFace::InterSemiBold,
                22,
                loc.no_lyrics_found,
                x,
                y + h / 2 - 20,
                th.text_dim,
            );
            return;
        }

        let pos_ms = self.lyrics_pos_ms();
        canvas.set_clip_rect(Some(Rect::new(x, y, w as u32, h as u32)));
        let active_idx = self.lyrics.active_line_index(pos_ms);
        let center_y = y + h / 3;
        let scroll_y = self.lyric_scroll.value.round() as i32;
        let past_fade_t = (self.past_line_fade_at.elapsed().as_secs_f32() / 0.30).clamp(0.0, 1.0);

        let mut cursor_y = center_y - scroll_y;
        let line_count = self.lyrics.lines.len().min(self.wrapped_lyrics.len());

        for i in 0..line_count {
            let is_backing = self.lyrics.lines.get(i).is_some_and(|l| l.is_backing);
            let is_active = active_idx == Some(i);
            let dist = active_idx.map_or(i as i32, |a| (i as i32) - (a as i32));
            let depth_alpha: u8 = if is_active {
                97 // 0.38 unsung alpha
            } else if self.past_lyric_line_id == Some(i) && dist < 0 {
                // Smooth 300ms fade from 100% -> 0.28 (72)
                (255.0 - (255.0 - 72.0) * past_fade_t).round() as u8
            } else if dist < 0 {
                72 // 0.28 past lines
            } else {
                match dist {
                    1 => 107, // 0.42
                    2 => 72,  // 0.28
                    _ => 38,  // 0.15
                }
            };

            let base_sz = if self.np_mode == NowPlayingMode::FullscreenLyrics {
                self.ui_cfg.lyrics_font_px
            } else {
                font_px
            };
            let sz = if is_backing {
                base_sz.saturating_sub(6)
            } else {
                base_sz
            };

            let face = if is_active {
                FontFace::InterBold
            } else {
                FontFace::InterSemiBold
            };

            let sub_count = self.wrapped_lyrics.get(i).map_or(1, |s| s.len().max(1));
            let block_h = (sub_count as i32) * subline_h + para_gap;

            if cursor_y + block_h >= y - 40 && cursor_y <= y + h + 40 {
                let subs_len = self.wrapped_lyrics.get(i).map_or(0, Vec::len);
                for sub_i in 0..subs_len {
                    let sy = cursor_y + (sub_i as i32) * subline_h;
                    let (sub_text, words_empty, word_count, sweep_px) = {
                        let Some(sub) = self.wrapped_lyrics.get(i).and_then(|v| v.get(sub_i)) else {
                            continue;
                        };
                        let sw_px = if sub.words.is_empty() || !self.ui_cfg.word_sweep_enabled {
                            fonts.measure_width(face, f32::from(sz), &sub.text)
                        } else {
                            let mut px = 0_u32;
                            for (wi, word) in sub.words.iter().enumerate() {
                                let (before_w, after_w) =
                                    sub.word_spans.get(wi).copied().unwrap_or((0, 0));
                                if pos_ms >= word.end_ms {
                                    px = after_w;
                                } else if pos_ms > word.start_ms {
                                    let span =
                                        word.end_ms.saturating_sub(word.start_ms).max(1) as f32;
                                    let frac =
                                        ((pos_ms - word.start_ms) as f32 / span).clamp(0.0, 1.0);
                                    let delta = after_w.saturating_sub(before_w) as f32;
                                    px = before_w + (delta * frac).round() as u32;
                                    break;
                                } else {
                                    px = before_w;
                                    break;
                                }
                            }
                            px
                        };
                        (sub.text.clone(), sub.words.is_empty(), sub.words.len(), sw_px)
                    };
                    let line_w = fonts.measure_width(face, f32::from(sz), &sub_text) as i32;
                    let line_x = if self.ui_cfg.lyrics_align_center {
                        x + ((w - line_w) / 2).max(0)
                    } else {
                        x
                    };
                    if is_active {
                        if words_empty
                            || !self.ui_cfg.word_sweep_enabled
                            || self.eco_mode
                            || !self.ui_cfg.word_pop_enabled
                        {
                            fonts.draw_karaoke_sweep_line(
                                canvas,
                                face,
                                sz,
                                &sub_text,
                                line_x,
                                sy,
                                sweep_px,
                                depth_alpha,
                                255,
                            );
                        } else {
                            // Word-by-word Spicy Lyrics Sweep + 1.04x / -2px Pop
                            let mut word_x = line_x;
                            for wi in 0..word_count {
                                let Some((w_start, w_end, w_text)) = self
                                    .wrapped_lyrics
                                    .get(i)
                                    .and_then(|v| v.get(sub_i))
                                    .and_then(|s| s.words.get(wi))
                                    .map(|wd| (wd.start_ms, wd.end_ms, wd.text.clone()))
                                else {
                                    continue;
                                };
                                let w_px = fonts.measure_width(face, f32::from(sz), &w_text) as i32;

                                let sweep_frac = if pos_ms >= w_end {
                                    1.0_f32
                                } else if pos_ms > w_start {
                                    let span = w_end.saturating_sub(w_start).max(1) as f32;
                                    ((pos_ms - w_start) as f32 / span).clamp(0.0, 1.0)
                                } else {
                                    0.0_f32
                                };

                                let (scale, y_lift, glow_alpha) = if !self.ui_cfg.word_pop_enabled {
                                    (1.0_f32, 0_i32, 0_u8)
                                } else if pos_ms >= w_start && pos_ms <= w_end {
                                    let ease_in = (sweep_frac * 4.0).clamp(0.0, 1.0);
                                    (
                                        1.0 + 0.04 * ease_in,
                                        (-2.0 * ease_in).round() as i32,
                                        (52.0 * ease_in).round() as u8,
                                    )
                                } else if pos_ms > w_end {
                                    let since = (pos_ms - w_end) as f32 / 180.0;
                                    let pop_k = (1.0 - since).clamp(0.0, 1.0);
                                    (
                                        1.0 + 0.04 * pop_k,
                                        (-2.0 * pop_k).round() as i32,
                                        (52.0 * pop_k).round() as u8,
                                    )
                                } else {
                                    (1.0_f32, 0_i32, 0_u8)
                                };

                                fonts.draw_word_pop(
                                    canvas,
                                    face,
                                    sz,
                                    &w_text,
                                    word_x,
                                    sy,
                                    scale,
                                    y_lift,
                                    sweep_frac,
                                    97,
                                    255,
                                    glow_alpha,
                                );
                                word_x += w_px;
                            }
                        }
                    } else {
                        let col = Color::RGBA(255, 255, 255, depth_alpha);
                        fonts.draw_text(canvas, face, sz, &sub_text, line_x, sy, col);
                    }
                }
            }

            cursor_y += block_h;
        }

        canvas.set_clip_rect(None);
    }

    fn render_cassette_mode(
        &mut self,
        canvas: &mut Canvas<Window>,
        fonts: &mut FontEngine<'a>,
        icons: &mut IconSet<'a>,
    ) {
        let Some(tr) = self.current_track().cloned() else {
            return;
        };
        let th = self.theme.colors();
        let pos_ms = self.smooth_pos_ms();
        self.cassette_heart_rect = render_cassette_view(
            canvas,
            fonts,
            icons,
            &tr,
            &self.daemon,
            pos_ms,
            self.cassette_angle,
            self.seeking_active,
            self.cassette_finish,
            self.language,
            self.battery_bars,
            self.tracks.len(),
            &th,
        );
    }

    fn render_top_power_button(
        &self,
        canvas: &mut Canvas<Window>,
        icons: &mut IconSet<'a>,
        th: &ThemeColors,
    ) {
        let focused = self.top_power_focused && self.screen == Screen::Library;
        if focused {
            fill_rounded_rect_aa(
                canvas,
                12,
                12,
                40,
                40,
                11,
                Color::RGBA(th.accent.r, th.accent.g, th.accent.b, 72),
            );
            draw_rounded_border(canvas, 12, 12, 40, 40, 11, th.accent);
        }
        let icon_col = if focused { th.accent } else { th.text_muted };
        draw_icon(canvas, icons, "power", 24, 20, 20, icon_col);
    }

    fn render_exit_confirm_modal(
        &mut self,
        canvas: &mut Canvas<Window>,
        fonts: &mut FontEngine<'a>,
        row: usize,
    ) {
        let th = self.theme.colors();
        canvas.set_draw_color(Color::RGBA(0, 0, 0, 178));
        let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, WIN_H as u32));

        let mx = 252_i32;
        let my = 229_i32;
        let mw = 520_i32;
        let mh = 310_i32;
        fill_rounded_rect_aa(canvas, mx, my, mw, mh, 16, th.bg_elevated);
        draw_rounded_border(canvas, mx, my, mw, mh, 16, th.border_subtle);

        let s = i18n::strings(self.language);
        fonts.draw_text(
            canvas,
            FontFace::InterBold,
            18,
            s.exit_modal_title,
            mx + 24,
            my + 18,
            th.text_primary,
        );

        let options = [
            (s.exit_keep_bg_title, s.exit_keep_bg_desc, th.accent),
            (s.exit_stop_all_title, s.exit_stop_all_desc, Color::RGB(230, 57, 70)),
            (s.exit_cancel_title, s.exit_cancel_desc, th.text_primary),
        ];

        for (i, (title, desc, highlight)) in options.iter().enumerate() {
            let ry = my + 58 + i as i32 * 78;
            let sel = i == row;
            fill_rounded_rect_aa(
                canvas,
                mx + 24,
                ry,
                mw - 48,
                70,
                12,
                if sel { th.bg_card } else { th.pill_bg },
            );
            draw_rounded_border(
                canvas,
                mx + 24,
                ry,
                mw - 48,
                70,
                12,
                if sel { *highlight } else { th.border_subtle },
            );
            if sel {
                fill_rounded_rect_aa(canvas, mx + 24, ry + 14, 3, 42, 1, *highlight);
            }
            fonts.draw_text_centered_y(
                canvas,
                FontFace::InterSemiBold,
                14,
                title,
                mx + 40,
                ry + 7,
                22,
                if sel { th.text_primary } else { th.text_muted },
            );

            // Wrap sub-description up to 2 clean lines within 444px width
            let max_w = (mw - 80) as u32;
            let (line1, line2) = wrap_two_lines(fonts, FontFace::InterRegular, 11, desc, max_w);
            fonts.draw_text_centered_y(
                canvas,
                FontFace::InterRegular,
                11,
                &line1,
                mx + 40,
                ry + 30,
                17,
                th.text_muted,
            );
            if !line2.is_empty() {
                fonts.draw_text_centered_y(
                    canvas,
                    FontFace::InterRegular,
                    11,
                    &line2,
                    mx + 40,
                    ry + 47,
                    17,
                    th.text_muted,
                );
            }
        }
    }

    fn render_settings_modal(
        &mut self,
        canvas: &mut Canvas<Window>,
        fonts: &mut FontEngine<'a>,
        tab: usize,
        row: usize,
    ) {
        let th = self.theme.colors();
        canvas.set_draw_color(Color::RGBA(0, 0, 0, 170));
        let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, WIN_H as u32));

        let mx = 132;
        let my = 62;
        let mw = 760;
        let mh = 626;
        fill_rounded_rect_aa(canvas, mx, my, mw, mh, 18, th.bg_elevated);
        draw_rounded_border(canvas, mx, my, mw, mh, 18, th.border_subtle);

        // Left category rail (Liner Settings style)
        fill_rounded_rect_aa(canvas, mx + 2, my + 2, 196, mh - 4, 16, th.rail_bg);
        canvas.set_draw_color(th.border_subtle);
        let _ = canvas.fill_rect(Rect::new(mx + 198, my + 12, 1, (mh - 24) as u32));

        let s = i18n::strings(self.language);
        fonts.draw_text(
            canvas,
            FontFace::InterBold,
            22,
            s.settings_title,
            mx + 24,
            my + 26,
            th.text_primary,
        );
        let tab_hint = match self.language {
            Language::En => "L1 / R1 SWITCH TAB",
            Language::Vi => "L1 / R1 ĐỔI MỤC",
        };
        fonts.draw_text(
            canvas,
            FontFace::JetBrainsMono,
            10,
            tab_hint,
            mx + 24,
            my + 58,
            th.text_dim,
        );

        let cur_tab = SettingsTab::ALL
            .get(tab.min(SettingsTab::ALL.len() - 1))
            .copied()
            .unwrap_or(SettingsTab::AudioDac);
        for (i, st_tab) in SettingsTab::ALL.iter().enumerate() {
            let ty = my + 96 + i as i32 * 48;
            let active = i == tab;
            if active {
                fill_rounded_rect_aa(canvas, mx + 14, ty, 170, 38, 10, th.bg_card);
                draw_rounded_border(canvas, mx + 14, ty, 170, 38, 10, th.border_subtle);
                fill_rounded_rect_aa(canvas, mx + 14, ty + 9, 3, 20, 1, th.accent);
            }
            fonts.draw_text_centered_y(
                canvas,
                FontFace::InterSemiBold,
                14,
                st_tab.label_with(self.language),
                mx + 28,
                ty,
                38,
                if active { th.text_primary } else { th.text_muted },
            );
        }

        // Right column header & live status card
        let rx = mx + 220;
        let rw = mw - 244;
        fonts.draw_text(
            canvas,
            FontFace::InterBold,
            22,
            cur_tab.label_with(self.language),
            rx,
            my + 26,
            th.text_primary,
        );

        let subtitle = match cur_tab {
            SettingsTab::AudioDac => {
                let led = if self.daemon.signal_path.is_bit_perfect {
                    "BIT-PERFECT"
                } else {
                    "RESAMPLED"
                };
                let peak_s = if self.daemon.peak_output_dbfs <= -89.0 {
                    "--".to_string()
                } else {
                    format!("{:+.1} dBFS", self.daemon.peak_output_dbfs)
                };
                format!(
                    "{} ({:.1} kHz) · Peak {peak_s} · {led}",
                    if self.daemon.active_dac_name.is_empty() {
                        "Audio Output"
                    } else {
                        &self.daemon.active_dac_name
                    },
                    f64::from(self.daemon.active_sample_rate) / 1000.0
                )
            }
            SettingsTab::AudioLab => {
                let sp = &self.daemon.signal_path;
                if sp.source_desc.is_empty() {
                    "Signal Path Inspector & Headphone Test Suite".to_string()
                } else {
                    format!("{} -> {} -> {}", sp.source_desc, sp.dsp_desc, sp.output_desc)
                }
            }
            SettingsTab::Appearance => "Customize Liner-inspired theme & background blur".to_string(),
            SettingsTab::Lyrics => "Supports .ttml, .elrc, .lrc & embedded lyrics".to_string(),
            SettingsTab::PowerCool => "Thermal & battery optimizations for TrimUI Brick Pro".to_string(),
            SettingsTab::Controls => "TrimUI Brick Pro raw button map & live input check".to_string(),
        };

        fill_rounded_rect_aa(canvas, rx, my + 74, rw, 44, 10, th.bg_card);
        draw_rounded_border(canvas, rx, my + 74, rw, 44, 10, th.border_subtle);
        let sub_col = if (cur_tab == SettingsTab::AudioDac || cur_tab == SettingsTab::AudioLab)
            && self.daemon.signal_path.is_bit_perfect
        {
            Color::RGB(52, 211, 153)
        } else {
            th.text_muted
        };
        let sub_fit = truncate_to_width(fonts, FontFace::InterSemiBold, 13, &subtitle, (rw - 28) as u32);
        fonts.draw_text_centered_y(
            canvas,
            FontFace::InterSemiBold,
            13,
            &sub_fit,
            rx + 14,
            my + 74,
            44,
            sub_col,
        );

        // Settings rows
        let telemetry_desc = format!(
            "xincedd CPU {:.1}% · RAM {:.1} MB (Confirm to stop)",
            self.daemon.daemon_cpu_pct, self.daemon.daemon_ram_mb
        );
        let rows_data: Vec<(&str, &str, String, Option<bool>)> = match cur_tab {
            SettingsTab::AudioDac => vec![
                (
                    "Audio Output Device",
                    "Auto USB DAC, USB Only, or Internal 3.5mm/Speaker",
                    self.daemon.output_mode.label().to_string(),
                    None,
                ),
                (
                    "Playback Mix Mode",
                    "Bit-Perfect Exclusive (hw:X,0) or Shared Game-Mix (dmix)",
                    self.daemon.mix_mode.label().to_string(),
                    None,
                ),
                (
                    "Clean DAC / Bit-Perfect",
                    "Unity 0.0dB bypass, DoP DSD & zero-fill buffer flush",
                    String::new(),
                    Some(self.daemon.bit_perfect),
                ),
                (
                    "Clean & Reset Audio DAC",
                    "Flush ring buffer & re-open ALSA hardware stream (F2)",
                    "Reset Now".to_string(),
                    None,
                ),
                (
                    "Sample Rate & Resampler",
                    "Sinc High, Linear Fast, or Integer-Multiple Only",
                    self.daemon.resampler_quality.label().to_string(),
                    None,
                ),
                (
                    "Dithering Mode",
                    "None, TPDF (24/16-bit), or Noise Shaping",
                    self.daemon.dither_mode.label().to_string(),
                    None,
                ),
                (
                    "Per-Device Profile Memory",
                    "Remember safe volume & EQ per headphone / USB DAC",
                    String::new(),
                    Some(self.daemon.per_device_memory),
                ),
                (
                    "Output Preamp / Master Gain",
                    "Software gain boost (0 dB to +12 dB) for high-impedance IEMs",
                    format!("{:+.1} dB", self.daemon.preamp_db),
                    None,
                ),
            ],
            SettingsTab::AudioLab => {
                let idx = self.peq_selected_band.min(9);
                let band = self
                    .daemon
                    .peq_bands
                    .get(idx)
                    .copied()
                    .unwrap_or(xinced_proto::PeqBandDto {
                        freq_hz: 1000.0,
                        gain_db: 0.0,
                        q: 1.41,
                    });
                vec![
                    (
                        "10-Band PEQ Band Select",
                        "Choose parametric EQ band (1..10) to adjust",
                        format!("Band {} ({}Hz)", idx + 1, band.freq_hz as i32),
                        None,
                    ),
                    (
                        "PEQ Band Gain (-12..+12dB)",
                        "Adjust selected band gain in 1.0 dB steps",
                        format!("{:+.1} dB (Q {:.2})", band.gain_db, band.q),
                        None,
                    ),
                    (
                        "AutoEQ Profile (.txt)",
                        "Oratory1990 / Squiglink profiles in eq_profiles/",
                        self.daemon.active_autoeq.clone().unwrap_or_else(|| "Off".to_string()),
                        None,
                    ),
                    (
                        "ReplayGain Mode",
                        "Volume normalization (Off / Track / Album)",
                        self.daemon.replay_gain_mode.label().to_string(),
                        None,
                    ),
                    (
                        "Preamp Gain (-6..+12 dB)",
                        "Headroom & software boost before limiter stage",
                        format!("{:+.1} dB", self.daemon.preamp_db),
                        None,
                    ),
                    (
                        "Bauer Crossfeed",
                        "64-bit binaural speaker-like crossfeed for IEMs",
                        self.daemon.crossfeed.label().to_string(),
                        None,
                    ),
                    (
                        "Track Transition",
                        "Gapless playback or 1–8s smooth crossfade",
                        if self.daemon.crossfade_secs == 0 {
                            "Gapless".to_string()
                        } else {
                            format!("Crossfade {}s", self.daemon.crossfade_secs)
                        },
                        None,
                    ),
                ]
            }
            SettingsTab::Appearance => vec![
                (
                    "Theme Gallery (51 Themes)",
                    "6 curated categories with color swatches & live preview",
                    self.theme.label().to_string(),
                    None,
                ),
                (
                    s.language_label,
                    s.language_desc,
                    self.language.label().to_string(),
                    None,
                ),
                (
                    s.backdrop_label,
                    s.backdrop_desc,
                    self.backdrop_style.label(self.language).to_string(),
                    None,
                ),
                (
                    "Blur Intensity",
                    "Cover art blur strength in Now Playing",
                    format!("{}%", self.ui_cfg.blur_intensity),
                    None,
                ),
                (
                    "Backdrop Dimming",
                    "Adaptive dark scrim intensity (10%–80%)",
                    format!("{}%", self.ui_cfg.backdrop_dimming),
                    None,
                ),
                (
                    "Viewing Mode (Y Cycle)",
                    "Switch across 8 Now Playing viewing modes",
                    self.np_mode.label().to_string(),
                    None,
                ),
                (
                    "Visualizer Style",
                    "Spectrum Bars, Oscilloscope Wave, or Radial Halo",
                    VisualizerStyle::from_u8(self.ui_cfg.visualizer_style).label().to_string(),
                    None,
                ),
                (
                    "Visualizer Sensitivity",
                    "FFT gain adjustment (-12 dB to +12 dB)",
                    format!("{:+} dB", self.ui_cfg.visualizer_sens_db),
                    None,
                ),
                (
                    s.cassette_finish_label,
                    s.cassette_finish_desc,
                    self.cassette_finish.label(self.language).to_string(),
                    None,
                ),
                (
                    s.disc_style_label,
                    s.disc_style_desc,
                    self.disc_style.label(self.language).to_string(),
                    None,
                ),
            ],
            SettingsTab::Lyrics => vec![
                (
                    "Global UI Font Scale",
                    "Scale interface typography (85%–130%)",
                    format!("{}%", self.ui_cfg.ui_font_scale),
                    None,
                ),
                (
                    "Lyrics Font Size",
                    "Synced lyrics size (24px–46px)",
                    format!("{}px", self.ui_cfg.lyrics_font_px),
                    None,
                ),
                (
                    "Lyrics Line Spacing",
                    "Vertical line spacing (1.25x–1.65x)",
                    format!("{:.2}x", f32::from(self.ui_cfg.lyrics_line_spacing) / 100.0),
                    None,
                ),
                (
                    "Lyrics Alignment",
                    "Left-aligned or Centered Spicy Lyrics",
                    if self.ui_cfg.lyrics_align_center {
                        "Center".to_string()
                    } else {
                        "Left".to_string()
                    },
                    None,
                ),
                (
                    "Spicy Word Sweep & Pop",
                    "Word-by-word sweep & 1.04x active word pop",
                    String::new(),
                    Some(self.ui_cfg.word_pop_enabled),
                ),
                (
                    "Lyrics Auto-Fetch Source",
                    "Online fetch priority (lrc.red / LRCLIB / Offline)",
                    match self.ui_cfg.lyrics_source_mode {
                        0 => "lrc.red -> LRCLIB".to_string(),
                        1 => "LRCLIB Only".to_string(),
                        _ => "Offline Only".to_string(),
                    },
                    None,
                ),
                (
                    "Lyrics Timing Offset",
                    "Shift synced lyrics ahead or behind playback",
                    format!("{:+} ms", self.lyrics_offset_ms),
                    None,
                ),
            ],
            SettingsTab::PowerCool => vec![
                (
                    s.rescan_label,
                    "Scan SD card / music folder for new songs & lyrics",
                    format!("{} tracks", self.tracks.len()),
                    None,
                ),
                (
                    "Sleep Timer",
                    "Gentle 5s fade-out and pause when timer expires",
                    self.daemon
                        .sleep_remaining_secs
                        .map_or_else(|| "Off".to_string(), |s| format!("{}m", (s + 59) / 60)),
                    None,
                ),
                (
                    "Resume on Startup",
                    "Restore last played track & position on launch",
                    String::new(),
                    Some(self.daemon.resume_on_startup),
                ),
                (
                    "Smart Shuffle Bias",
                    "Prefer unplayed / favorite tracks when shuffling",
                    String::new(),
                    Some(self.daemon.smart_shuffle_bias),
                ),
                (
                    "Audio Lab (Headphone Tester)",
                    "Pink/White Noise, 20Hz-20kHz Sweep, L/R, Phase",
                    self.daemon.audio_lab_signal.label().to_string(),
                    None,
                ),
                (
                    "Eco / Cool Mode",
                    "30fps UI & low CPU/GPU heat during playback",
                    String::new(),
                    Some(self.eco_mode),
                ),
                (
                    "Auto Screen Off",
                    "Blank display backlight while music keeps playing",
                    if self.auto_screen_off_secs == 0 {
                        "Never".to_string()
                    } else {
                        format!("{}s", self.auto_screen_off_secs)
                    },
                    None,
                ),
            ],
            SettingsTab::Controls => vec![
                (
                    s.language_label,
                    s.language_desc,
                    self.language.label().to_string(),
                    None,
                ),
                (
                    "Gamepad Button Layout",
                    "TrimUI Brick Pro raw hardware or PC/Xbox swap",
                    self.input_layout.label().to_string(),
                    None,
                ),
                (
                    "Haptic Feedback",
                    "Tactile rumble on button press (Off / Light / Medium)",
                    match self.ui_cfg.haptic_level {
                        0 => "Off".to_string(),
                        1 => "Light".to_string(),
                        _ => "Medium".to_string(),
                    },
                    None,
                ),
                (
                    "Key Hold Mode",
                    "Lock buttons to prevent pocket presses (F3 / H)",
                    String::new(),
                    Some(self.hold_locked),
                ),
                (
                    "Screen Off Now",
                    "Turn off display backlight while audio continues",
                    "Blank".to_string(),
                    None,
                ),
                (
                    "Daemon Telemetry / Stop",
                    telemetry_desc.as_str(),
                    "Stop Daemon".to_string(),
                    None,
                ),
                (
                    s.about_title,
                    s.about_license,
                    "1.0.0".to_string(),
                    None,
                ),
            ],
        };

        for (i, (title, desc, val, toggle_opt)) in rows_data.iter().enumerate() {
            let ry = my + 132 + i as i32 * 47;
            let sel = i == row;
            fill_rounded_rect_aa(
                canvas,
                rx,
                ry,
                rw,
                44,
                10,
                if sel { th.bg_card } else { th.pill_bg },
            );
            draw_rounded_border(
                canvas,
                rx,
                ry,
                rw,
                44,
                10,
                if sel { th.accent } else { th.border_subtle },
            );

            let val_fit = if toggle_opt.is_none() {
                truncate_to_width(fonts, FontFace::JetBrainsMono, 12, val, 210)
            } else {
                String::new()
            };
            let right_reserved = if toggle_opt.is_some() {
                72
            } else {
                fonts.measure_width(FontFace::JetBrainsMono, 12.0, &val_fit) as i32 + 28
            };
            let left_max_w = (rw - 28 - right_reserved).max(120) as u32;
            let title_fit = truncate_to_width(fonts, FontFace::InterSemiBold, 14, title, left_max_w);
            let desc_fit = truncate_to_width(fonts, FontFace::InterRegular, 11, desc, left_max_w);

            fonts.draw_text_centered_y(
                canvas,
                FontFace::InterSemiBold,
                14,
                &title_fit,
                rx + 14,
                ry + 3,
                21,
                if sel { th.text_primary } else { th.text_muted },
            );
            fonts.draw_text_centered_y(
                canvas,
                FontFace::InterRegular,
                11,
                &desc_fit,
                rx + 14,
                ry + 22,
                19,
                th.text_dim,
            );

            if let Some(on) = toggle_opt {
                // Liner-style pill toggle switch
                let sw = 44;
                let sh = 24;
                let sx = rx + rw - sw - 14;
                let sy = ry + 10;
                fill_rounded_rect_aa(
                    canvas,
                    sx,
                    sy,
                    sw,
                    sh,
                    12,
                    if *on { th.accent } else { th.track_bg },
                );
                let knob_x = if *on { sx + sw - 21 } else { sx + 3 };
                fill_rounded_rect_aa(canvas, knob_x, sy + 3, 18, 18, 9, th.text_primary);
            } else {
                fonts.draw_text_right_centered_y(
                    canvas,
                    FontFace::JetBrainsMono,
                    12,
                    &val_fit,
                    rx + rw - 14,
                    ry,
                    44,
                    if sel { th.accent } else { th.text_primary },
                );
            }
        }
    }

    fn render_theme_modal(&mut self, canvas: &mut Canvas<Window>, fonts: &mut FontEngine<'a>, row: usize) {
        let th = self.theme.colors();
        canvas.set_draw_color(Color::RGBA(0, 0, 0, 145));
        let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, WIN_H as u32));

        let mx = 82;
        let my = 84;
        let mw = 860;
        let mh = 590;
        fill_rounded_rect_aa(canvas, mx, my, mw, mh, 18, th.bg_elevated);
        draw_rounded_border(canvas, mx, my, mw, mh, 18, th.border_subtle);

        let cur_def = THEMES.get(row).copied().unwrap_or(THEMES[0]);
        let cur_cat = cur_def.category;
        let header = match self.language {
            Language::En => format!("Theme Gallery (51 Curated) · {}", cur_def.name),
            Language::Vi => format!("Bộ sưu tập 51 Chủ đề · {}", cur_def.name),
        };
        fonts.draw_text(canvas, FontFace::InterBold, 22, &header, mx + 26, my + 20, th.text_primary);

        // 6 Category Pills
        let pill_metrics: Vec<(&str, i32)> = ThemeCategory::ALL
            .iter()
            .map(|cat| {
                let lbl = match self.language {
                    Language::En => cat.label_en(),
                    Language::Vi => cat.label_vi(),
                };
                let tw = fonts.measure_width(FontFace::InterSemiBold, 11.0, lbl) as i32;
                (lbl, tw + 20)
            })
            .collect();
        let total_pills_w: i32 =
            pill_metrics.iter().map(|(_, pw)| *pw).sum::<i32>() + (pill_metrics.len() as i32 - 1) * 8;
        let max_row_w = mw - 48;
        let gap = if total_pills_w > max_row_w { 5 } else { 8 };
        let mut cx = mx + 24;
        for (cat, (lbl, pw_raw)) in ThemeCategory::ALL.iter().zip(pill_metrics.iter()) {
            let pw = if total_pills_w > max_row_w {
                *pw_raw - 4
            } else {
                *pw_raw
            };
            let active_cat = *cat == cur_cat;
            fill_rounded_rect_aa(
                canvas,
                cx,
                my + 58,
                pw,
                26,
                13,
                if active_cat { th.accent } else { th.pill_bg },
            );
            fonts.draw_text_centered_xy(
                canvas,
                FontFace::InterSemiBold,
                11,
                lbl,
                cx,
                my + 58,
                pw,
                26,
                if active_cat { th.bg_base } else { th.text_muted },
            );
            cx += pw + gap;
        }

        // 3-column Color Swatch Card grid for the active category
        let cat_items: Vec<(usize, crate::themes_registry::ThemeDef)> = THEMES
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, t)| t.category == cur_cat)
            .collect();

        let card_w = 258;
        let card_h = 92;
        let gap_x = 16;
        let gap_y = 14;
        for (slot, (idx, tdef)) in cat_items.iter().enumerate() {
            let col_i = (slot % 3) as i32;
            let row_i = (slot / 3) as i32;
            let x = mx + 26 + col_i * (card_w + gap_x);
            let y = my + 102 + row_i * (card_h + gap_y);
            if y + card_h > my + mh - 42 {
                break;
            }
            let sel = *idx == row;
            let tc = tdef.to_theme_colors();
            fill_rounded_rect_aa(canvas, x, y, card_w, card_h, 12, tc.bg_base);
            draw_rounded_border(
                canvas,
                x,
                y,
                card_w,
                card_h,
                12,
                if sel { th.accent } else { th.border_subtle },
            );
            if sel {
                draw_rounded_border(canvas, x - 1, y - 1, card_w + 2, card_h + 2, 13, th.accent);
            }

            // Swatch dots (bg_elevated, text_primary, accent, accent_secondary)
            fill_rounded_rect_aa(canvas, x + 14, y + 14, 24, 24, 6, tc.bg_elevated);
            fill_rounded_rect_aa(canvas, x + 44, y + 14, 24, 24, 6, tc.accent);
            fill_rounded_rect_aa(canvas, x + 74, y + 14, 24, 24, 6, tc.accent_secondary);
            fill_rounded_rect_aa(canvas, x + 104, y + 14, 24, 24, 6, tc.text_primary);

            if sel {
                fonts.draw_text_right_centered_y(
                    canvas,
                    FontFace::JetBrainsMono,
                    10,
                    "ACTIVE",
                    x + card_w - 14,
                    y + 14,
                    24,
                    tc.accent,
                );
            }
            let name_fit = truncate_to_width(
                fonts,
                FontFace::InterSemiBold,
                14,
                tdef.name,
                (card_w - 28) as u32,
            );
            fonts.draw_text_centered_y(
                canvas,
                FontFace::InterSemiBold,
                14,
                &name_fit,
                x + 14,
                y + 48,
                30,
                tc.text_primary,
            );
        }

        let hint = match self.language {
            Language::En => "[L1/R1] Category   [D-Pad] Live Preview   [A/Z] Apply & Save   [B/X] Close",
            Language::Vi => "[L1/R1] Nhóm màu   [D-Pad] Xem trước trực tiếp   [A/Z] Lưu & Áp dụng   [B/X] Đóng",
        };
        fonts.draw_text(canvas, FontFace::InterRegular, 12, hint, mx + 26, my + mh - 30, th.text_muted);
    }

    fn render_eq_modal(&mut self, canvas: &mut Canvas<Window>, fonts: &mut FontEngine<'a>, row: usize) {
        let th = self.theme.colors();
        canvas.set_draw_color(Color::RGBA(0, 0, 0, 165));
        let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, WIN_H as u32));

        let mx = 172;
        let my = 54;
        let mw = 680;
        let mh = 616;
        fill_rounded_rect_aa(canvas, mx, my, mw, mh, 16, th.bg_elevated);
        draw_rounded_border(canvas, mx, my, mw, mh, 16, th.border_subtle);

        fonts.draw_text(
            canvas,
            FontFace::InterBold,
            24,
            "Equalizer, DSP & Theme",
            mx + 32,
            my + 22,
            th.text_primary,
        );
        fonts.draw_text(
            canvas,
            FontFace::InterRegular,
            13,
            "5-Band Biquad IIR · ReplayGain · Appearance & Lyrics Blur",
            mx + 32,
            my + 52,
            th.text_muted,
        );

        let labels = [
            ("EQ Preset", self.daemon.eq_preset.label().to_string()),
            ("60 Hz (Sub-Bass)", format!("{:+.1} dB", self.daemon.eq_gains_db[0])),
            ("230 Hz (Warmth)", format!("{:+.1} dB", self.daemon.eq_gains_db[1])),
            ("910 Hz (Mid)", format!("{:+.1} dB", self.daemon.eq_gains_db[2])),
            ("3.6 kHz (Presence)", format!("{:+.1} dB", self.daemon.eq_gains_db[3])),
            ("14 kHz (Air)", format!("{:+.1} dB", self.daemon.eq_gains_db[4])),
            ("L/R Balance", format!("{:+.0}%", self.daemon.balance * 100.0)),
            ("Preamp", format!("{:+.1} dB", self.daemon.preamp_db)),
            ("Crossfade", format!("{}s", self.daemon.crossfade_secs)),
            (
                "Sleep Timer",
                self.daemon
                    .sleep_remaining_secs
                    .map_or_else(|| "Off".to_string(), |s| format!("{}m", (s + 59) / 60)),
            ),
            ("Theme", self.theme.label().to_string()),
            ("Fullscreen Lyrics Blur", self.lyrics_blur.label().to_string()),
        ];

        for (i, (lbl, val)) in labels.iter().enumerate() {
            let ry = my + 86 + i as i32 * 41;
            let sel = i == row;
            if sel {
                fill_rounded_rect_aa(canvas, mx + 24, ry, mw - 48, 36, 10, th.bg_card);
                draw_rounded_border(canvas, mx + 24, ry, mw - 48, 36, 10, th.border_subtle);
            }
            let lbl_fit = truncate_to_width(
                fonts,
                FontFace::InterSemiBold,
                15,
                lbl,
                (mw - 200).max(120) as u32,
            );
            fonts.draw_text_centered_y(
                canvas,
                FontFace::InterSemiBold,
                15,
                &lbl_fit,
                mx + 40,
                ry,
                36,
                if sel { th.text_primary } else { th.text_muted },
            );
            fonts.draw_text_right_centered_y(
                canvas,
                FontFace::JetBrainsMono,
                14,
                val,
                mx + mw - 40,
                ry,
                36,
                if sel { th.accent } else { th.text_primary },
            );
        }
    }

    fn render_context_modal(&mut self, canvas: &mut Canvas<Window>, fonts: &mut FontEngine<'a>, row: usize) {
        let th = self.theme.colors();
        canvas.set_draw_color(Color::RGBA(0, 0, 0, 155));
        let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, WIN_H as u32));

        let mx = 292;
        let my = 160;
        let mw = 440;
        let mh = 396;
        fill_rounded_rect_aa(canvas, mx, my, mw, mh, 16, th.bg_elevated);
        draw_rounded_border(canvas, mx, my, mw, mh, 16, th.border_subtle);
        let s = i18n::strings(self.language);
        let (ctx_title, add_fav, rm_fav, cyc_rep) = match self.language {
            Language::En => (
                "Track & Theme Options",
                "Add to Favorites",
                "Remove from Favorites",
                "Cycle Repeat",
            ),
            Language::Vi => (
                "Tùy chọn bài hát & Giao diện",
                "Thêm vào Yêu thích",
                "Xóa khỏi Yêu thích",
                "Chế độ lặp",
            ),
        };
        fonts.draw_text(canvas, FontFace::InterBold, 20, ctx_title, mx + 28, my + 22, th.text_primary);

        let is_fav = self.current_track().is_some_and(|t| t.is_favorite);
        let items = [
            if is_fav { rm_fav } else { add_fav },
            s.jump_to_album,
            s.jump_to_artist,
            &format!("{cyc_rep} ({})", self.daemon.repeat_mode.label()),
            s.rescan_label,
            &format!("{}: {}  < >", s.theme_label, self.theme.label()),
            &format!("{}: {}  < >", s.blur_label, self.lyrics_blur.label()),
        ];

        for (i, item) in items.iter().enumerate() {
            let ry = my + 66 + i as i32 * 44;
            let sel = i == row;
            if sel {
                fill_rounded_rect_aa(canvas, mx + 20, ry, mw - 40, 38, 10, th.bg_card);
                draw_rounded_border(canvas, mx + 20, ry, mw - 40, 38, 10, th.border_subtle);
            }
            let item_fit = truncate_to_width(
                fonts,
                FontFace::InterSemiBold,
                15,
                item,
                (mw - 72).max(120) as u32,
            );
            fonts.draw_text_centered_y(
                canvas,
                FontFace::InterSemiBold,
                15,
                &item_fit,
                mx + 36,
                ry,
                38,
                if sel { th.accent } else { th.text_primary },
            );
        }
    }

    fn render_sort_search_modal(
        &mut self,
        canvas: &mut Canvas<Window>,
        fonts: &mut FontEngine<'a>,
        mode_search: bool,
        kbd_row: usize,
        kbd_col: usize,
    ) {
        let th = self.theme.colors();
        canvas.set_draw_color(Color::RGBA(0, 0, 0, 165));
        let _ = canvas.fill_rect(Rect::new(0, 0, WIN_W as u32, WIN_H as u32));

        let mx = 192;
        let my = 150;
        let mw = 640;
        let mh = 430;
        fill_rounded_rect_aa(canvas, mx, my, mw, mh, 16, th.bg_elevated);
        draw_rounded_border(canvas, mx, my, mw, mh, 16, th.border_subtle);

        fonts.draw_text(
            canvas,
            FontFace::InterBold,
            22,
            if mode_search { "Search Library (L1/R1: Sort)" } else { "Sort Library (L1/R1: Search)" },
            mx + 28,
            my + 24,
            th.text_primary,
        );

        // Search input box
        fill_rounded_rect_aa(canvas, mx + 28, my + 68, mw - 56, 44, 10, th.bg_card);
        draw_rounded_border(canvas, mx + 28, my + 68, mw - 56, 44, 10, th.border_subtle);
        let q_disp = if self.search_query.is_empty() {
            "Type with D-pad virtual keyboard...".to_string()
        } else {
            self.search_query.clone()
        };
        let q_fit = truncate_to_width(
            fonts,
            FontFace::InterSemiBold,
            16,
            &q_disp,
            (mw - 88) as u32,
        );
        fonts.draw_text_centered_y(
            canvas,
            FontFace::InterSemiBold,
            16,
            &q_fit,
            mx + 44,
            my + 68,
            44,
            if self.search_query.is_empty() { th.text_dim } else { th.text_primary },
        );

        if mode_search {
            for (r, row_str) in KBD_ROWS.iter().enumerate() {
                for (c, ch) in row_str.chars().enumerate() {
                    let kx = mx + 44 + c as i32 * 56;
                    let ky = my + 136 + r as i32 * 56;
                    let sel = r == kbd_row && c == kbd_col;
                    fill_rounded_rect_aa(
                        canvas,
                        kx,
                        ky,
                        48,
                        48,
                        10,
                        if sel { th.accent } else { th.bg_card },
                    );
                    if !sel {
                        draw_rounded_border(canvas, kx, ky, 48, 48, 10, th.border_subtle);
                    }
                    let s = match ch {
                        '_' => "SPC".to_string(),
                        '<' => "DEL".to_string(),
                        '-' => "CLR".to_string(),
                        other => other.to_string(),
                    };
                    fonts.draw_text_centered_xy(
                        canvas,
                        FontFace::JetBrainsMono,
                        14,
                        &s,
                        kx,
                        ky,
                        48,
                        48,
                        if sel { th.bg_base } else { th.text_primary },
                    );
                }
            }
        } else {
            fonts.draw_text(
                canvas,
                FontFace::InterSemiBold,
                18,
                &format!("Current Sort: {}", self.sort_order.label()),
                mx + 28,
                my + 156,
                th.accent,
            );
            fonts.draw_text(
                canvas,
                FontFace::InterRegular,
                14,
                "Press Left / Right / A(Z) to cycle sort order. Press L1/R1 (Q/E) to search.",
                mx + 28,
                my + 196,
                th.text_muted,
            );
        }
    }

    fn render_keycap_hint_bar(&mut self, canvas: &mut Canvas<Window>, fonts: &mut FontEngine<'a>) {
        if self.screen == Screen::NowPlaying
            && self.np_mode == NowPlayingMode::TheatreView
            && matches!(self.overlay, OverlayModal::None)
        {
            return;
        }
        let th = self.theme.colors();
        let idle = self.last_input_at.elapsed().as_secs_f32();
        let alpha: u8 = if idle > 3.0 { 48 } else { 132 };
        let col = Color::RGBA(th.text_primary.r, th.text_primary.g, th.text_primary.b, alpha);

        let s = i18n::strings(self.language);
        let hints = match (&self.overlay, self.screen, self.np_mode, self.language) {
            (OverlayModal::None, Screen::Library, _, _) => s.hint_library,
            (OverlayModal::None, Screen::NowPlaying, NowPlayingMode::Cassette, Language::Vi) => {
                "[A] Phát/Dừng   [L/R] Tua   [X] Yêu thích   [Y] Đổi giao diện   [B] Thư viện"
            }
            (OverlayModal::None, Screen::NowPlaying, NowPlayingMode::Cassette, Language::En) => {
                "[A/Z] Play/Pause   [L/R] Seek   [X/C] Favorite   [Y/V] Switch View   [B/X] Library"
            }
            (OverlayModal::None, Screen::NowPlaying, _, _) => s.hint_now_playing,
            _ => s.hint_modal,
        };
        fonts.draw_text(canvas, FontFace::InterRegular, 12, hints, 28, WIN_H - 26, col);
    }
}

fn wrap_two_lines(
    fonts: &FontEngine<'_>,
    face: FontFace,
    size_px: u16,
    text: &str,
    max_width: u32,
) -> (String, String) {
    let sz = f32::from(size_px);
    if fonts.measure_width(face, sz, text) <= max_width {
        return (text.to_string(), String::new());
    }
    let mut line1 = String::new();
    let mut line2 = String::new();
    let mut on_second = false;
    for word in text.split_whitespace() {
        if !on_second {
            let cand = if line1.is_empty() {
                word.to_string()
            } else {
                format!("{line1} {word}")
            };
            if !line1.is_empty() && fonts.measure_width(face, sz, &cand) > max_width {
                on_second = true;
                line2.push_str(word);
            } else {
                line1 = cand;
            }
        } else if line2.is_empty() {
            line2.push_str(word);
        } else {
            line2.push(' ');
            line2.push_str(word);
        }
    }
    if !line2.is_empty() && fonts.measure_width(face, sz, &line2) > max_width {
        line2 = truncate_to_width(fonts, face, size_px, &line2, max_width);
    }
    (line1, line2)
}

#[must_use]
fn read_system_battery_bars() -> u8 {
    #[cfg(target_os = "linux")]
    {
        if let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") {
            for ent in entries.flatten() {
                let cap_path = ent.path().join("capacity");
                if let Ok(raw) = std::fs::read_to_string(cap_path) {
                    if let Ok(pct) = raw.trim().parse::<u8>() {
                        return match pct {
                            0..=15 => 1,
                            16..=45 => 2,
                            46..=75 => 3,
                            _ => 4,
                        };
                    }
                }
            }
        }
    }
    4
}

fn draw_icon(
    canvas: &mut Canvas<Window>,
    icons: &mut IconSet<'_>,
    name: &str,
    size: u32,
    x: i32,
    y: i32,
    color: Color,
) {
    let map = if size >= 32 {
        &mut icons.icons_32
    } else {
        &mut icons.icons_24
    };
    if let Some(tex) = map.get_mut(name) {
        tex.set_color_mod(color.r, color.g, color.b);
        tex.set_alpha_mod(color.a);
        let _ = canvas.copy(tex, None, Some(Rect::new(x, y, size, size)));
    }
}

fn draw_ab_loop_markers(
    canvas: &mut Canvas<Window>,
    x: i32,
    y: i32,
    w: i32,
    a_ms: Option<u64>,
    b_ms: Option<u64>,
    dur_ms: u64,
    th: &ThemeColors,
) {
    if dur_ms == 0 {
        return;
    }
    let pos_x = |ms: u64| -> i32 {
        let f = (ms as f64 / dur_ms as f64).clamp(0.0, 1.0);
        x + (f64::from(w) * f).round() as i32
    };
    if let (Some(a), Some(b)) = (a_ms, b_ms) {
        if b > a {
            let ax = pos_x(a);
            let bx = pos_x(b);
            canvas.set_draw_color(th.accent_secondary);
            let _ = canvas.fill_rect(Rect::new(ax, y, (bx - ax).max(2) as u32, 3));
        }
    }
    if let Some(a) = a_ms {
        let ax = pos_x(a);
        canvas.set_draw_color(Color::RGB(52, 211, 153));
        let _ = canvas.fill_rect(Rect::new(ax - 1, y - 4, 2, 11));
    }
    if let Some(b) = b_ms {
        let bx = pos_x(b);
        canvas.set_draw_color(ACCENT_AMBER);
        let _ = canvas.fill_rect(Rect::new(bx - 1, y - 4, 2, 11));
    }
}

fn draw_progress_bar(
    canvas: &mut Canvas<Window>,
    x: i32,
    y: i32,
    w: i32,
    pos_ms: u64,
    dur_ms: u64,
    show_thumb: bool,
    th: &ThemeColors,
) {
    canvas.set_draw_color(th.track_bg);
    let _ = canvas.fill_rect(Rect::new(x, y, w as u32, 3));
    let frac = if dur_ms > 0 {
        (pos_ms as f64 / dur_ms as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let fill_w = ((f64::from(w) * frac).round() as i32).max(0);
    if fill_w > 0 {
        canvas.set_draw_color(th.text_primary);
        let _ = canvas.fill_rect(Rect::new(x, y, fill_w as u32, 3));
    }
    if show_thumb {
        fill_rounded_rect_aa(canvas, x + fill_w - 5, y - 4, 10, 11, 5, th.accent);
    }
}

const fn lyric_pane_layout(mode: NowPlayingMode) -> (i32, i32, i32, i32, u16, i32, i32) {
    match mode {
        NowPlayingMode::FullscreenLyrics | NowPlayingMode::TheatreView => {
            (72, 72, WIN_W - 144, 620, 34, 52, 26)
        }
        _ => (432, 76, 540, 620, 26, 40, 20),
    }
}

struct WrappedSubLine {
    text: String,
    words: Vec<LyricWord>,
    word_spans: Vec<(u32, u32)>,
}

fn compute_word_spans(
    fonts: &FontEngine<'_>,
    face: FontFace,
    size_px: u16,
    words: &[LyricWord],
) -> Vec<(u32, u32)> {
    let mut spans = Vec::with_capacity(words.len());
    let mut prefix = String::new();
    for w in words {
        let before_w = if prefix.is_empty() {
            0
        } else {
            fonts.measure_width(face, f32::from(size_px), prefix.trim_end())
        };
        prefix.push_str(&w.text);
        let after_w = fonts.measure_width(face, f32::from(size_px), prefix.trim_end());
        spans.push((before_w, after_w));
    }
    spans
}

fn wrap_lyric_line(
    fonts: &FontEngine<'_>,
    face: FontFace,
    size_px: u16,
    line: &LyricLine,
    max_width: u32,
) -> Vec<WrappedSubLine> {
    if line.words.is_empty() {
        let mut out = Vec::new();
        let mut cur = String::new();
        for w in line.text.split_whitespace() {
            let candidate = if cur.is_empty() {
                w.to_string()
            } else {
                format!("{cur} {w}")
            };
            if !cur.is_empty() && fonts.measure_width(face, f32::from(size_px), &candidate) > max_width {
                out.push(WrappedSubLine {
                    text: cur,
                    words: Vec::new(),
                    word_spans: Vec::new(),
                });
                cur = w.to_string();
            } else {
                cur = candidate;
            }
        }
        if !cur.is_empty() || out.is_empty() {
            out.push(WrappedSubLine {
                text: if cur.is_empty() { line.text.clone() } else { cur },
                words: Vec::new(),
                word_spans: Vec::new(),
            });
        }
        return out;
    }

    let mut out: Vec<WrappedSubLine> = Vec::new();
    let mut cur_text = String::new();
    let mut cur_words: Vec<LyricWord> = Vec::new();

    for word in &line.words {
        let mut candidate = cur_text.clone();
        candidate.push_str(&word.text);
        let cand_w = fonts.measure_width(face, f32::from(size_px), candidate.trim_end());
        if !cur_words.is_empty() && cand_w > max_width {
            let taken = std::mem::take(&mut cur_words);
            let word_spans = compute_word_spans(fonts, face, size_px, &taken);
            out.push(WrappedSubLine {
                text: cur_text.trim_end().to_string(),
                words: taken,
                word_spans,
            });
            cur_text.clear();
        }
        cur_text.push_str(&word.text);
        cur_words.push(word.clone());
    }

    if !cur_words.is_empty() || out.is_empty() {
        let word_spans = compute_word_spans(fonts, face, size_px, &cur_words);
        out.push(WrappedSubLine {
            text: cur_text.trim_end().to_string(),
            words: cur_words,
            word_spans,
        });
    }

    out
}

fn format_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}")
}

fn truncate_to_width(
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
        let mut cand: String = chars[..mid].iter().collect();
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
        let mut out: String = chars[..lo].iter().collect();
        out.push('…');
        out
    }
}

fn sort_tracks(list: &mut [&TrackMeta], order: SortOrder) {
    match order {
        SortOrder::Alpha => list.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        SortOrder::Year => list.sort_by(|a, b| b.year.cmp(&a.year)),
        SortOrder::Artist => {
            list.sort_by(|a, b| a.display_artist.to_lowercase().cmp(&b.display_artist.to_lowercase()));
        }
        SortOrder::HiResFirst => list.sort_by(|a, b| b.is_hires.cmp(&a.is_hires).then(a.title.cmp(&b.title))),
        SortOrder::PlayCount => list.sort_by(|a, b| b.play_count.cmp(&a.play_count)),
        SortOrder::RecentlyAdded => list.sort_by(|a, b| b.added_ts.cmp(&a.added_ts)),
    }
}

fn matches_query(t: &TrackMeta, folded_q: &str) -> bool {
    if folded_q.is_empty() {
        return true;
    }
    fold_vietnamese(&t.title).contains(folded_q)
        || fold_vietnamese(&t.display_artist).contains(folded_q)
        || fold_vietnamese(&t.album).contains(folded_q)
}

fn fold_vietnamese(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ấ'
            | 'ầ' | 'ẩ' | 'ẫ' | 'ậ' | 'Á' | 'À' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ắ' | 'Ằ' | 'Ẳ'
            | 'Ẵ' | 'Ặ' | 'Â' | 'Ấ' | 'Ầ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'a',
            'é' | 'è' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' | 'É' | 'È'
            | 'Ẻ' | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ế' | 'Ề' | 'Ể' | 'Ễ' | 'Ệ' => 'e',
            'í' | 'ì' | 'ỉ' | 'ĩ' | 'ị' | 'Í' | 'Ì' | 'Ỉ' | 'Ĩ' | 'Ị' => 'i',
            'ó' | 'ò' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ớ'
            | 'ờ' | 'ở' | 'ỡ' | 'ợ' | 'Ó' | 'Ò' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ố' | 'Ồ' | 'Ổ'
            | 'Ỗ' | 'Ộ' | 'Ơ' | 'Ớ' | 'Ờ' | 'Ở' | 'Ỡ' | 'Ợ' => 'o',
            'ú' | 'ù' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' | 'Ú' | 'Ù'
            | 'Ủ' | 'Ũ' | 'Ụ' | 'Ư' | 'Ứ' | 'Ừ' | 'Ử' | 'Ữ' | 'Ự' => 'u',
            'ý' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ý' | 'Ỳ' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'y',
            'đ' | 'Đ' => 'd',
            other => other.to_ascii_lowercase(),
        })
        .collect()
}

fn folder_group_label(track_path: &str) -> String {
    let Some(parent) = std::path::Path::new(track_path).parent() else {
        return "Music".to_string();
    };
    let comps: Vec<String> = parent
        .components()
        .filter_map(|c| c.as_os_str().to_str().map(str::to_string))
        .filter(|s| !s.is_empty() && s != "." && s != "/")
        .collect();

    if let Some(pos) = comps.iter().rposition(|c| {
        matches!(
            c.to_ascii_lowercase().as_str(),
            "music" | "musics" | "media" | "audio" | "songs" | "nhac"
        )
    }) {
        let rel = &comps[pos + 1..];
        if !rel.is_empty() {
            return rel.join(" / ");
        }
    }

    parent
        .file_name()
        .and_then(|n| n.to_str())
        .map_or_else(|| "Music".to_string(), str::to_string)
}
