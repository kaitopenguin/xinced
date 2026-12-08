// Copyright (c) 2026 Lâm Hải Thắng. Licensed under the PolyForm Noncommercial License 1.0.0.

mod asset_worker;
mod assets;
#[cfg(windows)]
mod emulator_panel;
mod i18n;
mod input;
mod ipc_client;
mod lyrics;
mod text;
mod theme;
mod themes_registry;
mod ui;
mod views;

use assets::{CoverArtBundle, IconSet};
use input::{ActionEvent, InputHandler};
use ipc_client::IpcClient;
use sdl2::event::Event;
#[cfg(windows)]
use sdl2::mouse::MouseButton;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use text::FontEngine;
use theme::ThemeId;
use ui::{AppState, WIN_H, WIN_W};

#[cfg(target_os = "linux")]
struct BacklightState {
    path: std::path::PathBuf,
    saved_val: String,
}

#[cfg(target_os = "linux")]
fn set_hw_backlight(off: bool, saved: &mut Option<BacklightState>) {
    use std::fs;
    if off {
        if saved.is_some() {
            return;
        }
        if let Ok(entries) = fs::read_dir("/sys/class/backlight") {
            for ent in entries.flatten() {
                let p = ent.path().join("brightness");
                if p.exists() {
                    if let Ok(cur) = fs::read_to_string(&p) {
                        let trimmed = cur.trim().to_string();
                        if fs::write(&p, "0").is_ok() {
                            *saved = Some(BacklightState {
                                path: p,
                                saved_val: trimmed,
                            });
                            break;
                        }
                    }
                }
            }
        }
    } else if let Some(st) = saved.take() {
        let _ = fs::write(&st.path, &st.saved_val);
    }
}

fn resolve_assets_dir() -> PathBuf {
    let candidates = [
        PathBuf::from("./assets"),
        PathBuf::from("./dist/Xinced/assets"),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("assets")))
            .unwrap_or_else(|| PathBuf::from("./assets")),
    ];
    for c in candidates {
        if c.join("fonts").exists() {
            return c;
        }
    }
    PathBuf::from("./assets")
}

fn main() {
    let _ = sdl2::hint::set("SDL_WINDOWS_DPI_AWARENESS", "permonitorv2");
    let _ = sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "0");

    let sdl_ctx = match sdl2::init() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[xinced-ui] SDL2 init error: {e}");
            return;
        }
    };

    let video = match sdl_ctx.video() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[xinced-ui] SDL2 video error: {e}");
            return;
        }
    };
    let _ = sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "1");

    #[cfg(windows)]
    let total_w = (WIN_W + emulator_panel::PANEL_W) as u32;
    #[cfg(not(windows))]
    let total_w = WIN_W as u32;

    #[cfg(windows)]
    let window = match video
        .window("Xinced — TrimUI Brick Pro (1024×768)", total_w, WIN_H as u32)
        .position_centered()
        .resizable()
        .allow_highdpi()
        .build()
    {
        Ok(w) => w,
        Err(e) => {
            eprintln!("[xinced-ui] window error: {e}");
            return;
        }
    };

    #[cfg(not(windows))]
    let window = match video
        .window("Xinced", total_w, WIN_H as u32)
        .position_centered()
        .borderless()
        .build()
    {
        Ok(w) => w,
        Err(e) => {
            eprintln!("[xinced-ui] window error: {e}");
            return;
        }
    };

    let mut canvas = if let Ok(c) = window.into_canvas().accelerated().present_vsync().build() {
        c
    } else {
        eprintln!("[xinced-ui] accelerated+vsync canvas unavailable, trying software fallback");
        let w2 = match video
            .window("Xinced", total_w, WIN_H as u32)
            .position_centered()
            .build()
        {
            Ok(w) => w,
            Err(e) => {
                eprintln!("[xinced-ui] fallback window error: {e}");
                return;
            }
        };
        match w2.into_canvas().software().build() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[xinced-ui] software canvas error: {e}");
                return;
            }
        }
    };
    let _ = canvas.set_logical_size(total_w, WIN_H as u32);

    let creator = canvas.texture_creator();
    let assets_dir = resolve_assets_dir();

    let mut fonts = match FontEngine::load(&assets_dir.join("fonts"), &creator) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("[xinced-ui] font load error: {e}");
            return;
        }
    };
    let mut icons = IconSet::load(&assets_dir, &creator);
    let empty_cover = match CoverArtBundle::empty(ThemeId::Violet, &creator) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[xinced-ui] cover init error: {e}");
            return;
        }
    };

    if let Some(shot_dir) = std::env::args()
        .skip_while(|a| a != "--screenshot-demo")
        .nth(1)
    {
        let out_dir = PathBuf::from(shot_dir);
        let _ = std::fs::create_dir_all(&out_dir);
        let mut demo_app = AppState::new(empty_cover);
        demo_app.screen = ui::Screen::NowPlaying;
        demo_app.np_mode = ui::NowPlayingMode::SplitView;
        demo_app.theme = ThemeId::Violet;

        // Build crisp synthetic 340x340 album artwork off-thread-style in memory
        let mut img_rgba = image::RgbaImage::new(340, 340);
        for (px_x, px_y, pixel) in img_rgba.enumerate_pixels_mut() {
            let nx = px_x as f32 / 340.0;
            let ny = px_y as f32 / 340.0;
            let dx = nx - 0.5;
            let dy = ny - 0.5;
            let rad = (dx * dx + dy * dy).sqrt();
            let ring = (1.0 - ((rad - 0.28).abs() * 18.0).clamp(0.0, 1.0)).powi(2);
            let glow_core = (1.0 - (rad * 2.1).clamp(0.0, 1.0)).powi(2);
            let r = (24.0 + (1.0 - nx) * 145.0 + ny * 65.0 + ring * 70.0 + glow_core * 80.0).clamp(0.0, 255.0) as u8;
            let g = (20.0 + nx * 82.0 + (1.0 - ny) * 95.0 + ring * 55.0 + glow_core * 40.0).clamp(0.0, 255.0) as u8;
            let b = (64.0 + nx * 155.0 + ny * 72.0 + ring * 95.0 + glow_core * 95.0).clamp(0.0, 255.0) as u8;
            *pixel = image::Rgba([r, g, b, 255]);
        }
        let palette = theme::Palette3::from_rgba(&img_rgba);
        let mut art340_buf = img_rgba.as_raw().clone();
        theme::apply_sdf_rounded_corners(&mut art340_buf, 340, 340, 14.0);
        let mut art360_buf = image::imageops::resize(&img_rgba, 360, 360, image::imageops::FilterType::CatmullRom).into_raw();
        theme::apply_sdf_rounded_corners(&mut art360_buf, 360, 360, 16.0);
        let mut art36_raw = image::imageops::resize(&img_rgba, 36, 36, image::imageops::FilterType::Triangle).into_raw();
        theme::apply_sdf_rounded_corners(&mut art36_raw, 36, 36, 6.0);
        let disc_full_buf = assets::build_full_bleed_vinyl_disc_380_rgba(&img_rgba);
        let disc_classic_buf = assets::build_classic_vinyl_disc_380_rgba(&img_rgba);
        let disc_sheen_buf = assets::build_disc_sheen_380_rgba();
        let bd_rgba = theme::build_cover_blur_rgba(&img_rgba, palette, demo_app.theme, 256, 192, 20.0, 0.42);
        let bd_full_rgba = theme::build_cover_blur_rgba(
            &img_rgba,
            palette,
            demo_app.theme,
            256,
            192,
            demo_app.lyrics_blur.sigma() * 1.35,
            demo_app.lyrics_blur.brightness(),
        );
        let (orb_rgba, avg_lum) = theme::build_orbital_blur_64_rgba(&img_rgba, palette);
        let gl_rgba = theme::build_ambient_glow_rgba(palette, 256);

        if let (
            Ok(t340),
            Ok(t360),
            Ok(t36),
            Ok(d_full),
            Ok(d_classic),
            Ok(d_sheen),
            Ok(bd),
            Ok(bd_full),
            Ok(orb),
            Ok(gl),
        ) = (
            assets::rgba_to_texture(&art340_buf, 340, 340, true, &creator),
            assets::rgba_to_texture(&art360_buf, 360, 360, true, &creator),
            assets::rgba_to_texture(&art36_raw, 36, 36, true, &creator),
            assets::rgba_to_texture(&disc_full_buf, 380, 380, true, &creator),
            assets::rgba_to_texture(&disc_classic_buf, 380, 380, true, &creator),
            assets::rgba_to_texture(&disc_sheen_buf, 380, 380, true, &creator),
            assets::rgba_to_texture(&bd_rgba, 256, 192, true, &creator),
            assets::rgba_to_texture(&bd_full_rgba, 256, 192, true, &creator),
            assets::rgba_to_texture(&orb_rgba, 64, 64, true, &creator),
            assets::rgba_to_texture(&gl_rgba, 256, 256, true, &creator),
        ) {
            demo_app.cover = CoverArtBundle {
                track_id: 1,
                art_340: Some(t340),
                art_360: Some(t360),
                art_36: Some(t36),
                disc_full_380: d_full,
                disc_classic_380: d_classic,
                disc_sheen_380: d_sheen,
                glow: gl,
                backdrop: bd,
                backdrop_full: bd_full,
                orbital_64: orb,
                avg_luminance: avg_lum,
                palette,
                raw_cover: Some(img_rgba),
            };
        }

        demo_app.tracks = vec![xinced_proto::TrackMeta {
            id: 1,
            path: "/mnt/SDCARD/Music/Midnight_Signal.flac".to_string(),
            title: "Midnight Signal (Ánh Đêm Vô Tận)".to_string(),
            display_artist: "Kaito · Hi-Res Studio Session".to_string(),
            artists: vec!["Kaito".to_string()],
            album: "Brick Pro Audiophile Sessions".to_string(),
            album_artist: "Kaito".to_string(),
            year: Some(2026),
            disc_number: 1,
            track_number: 1,
            duration_ms: 238_000,
            sample_rate: 96_000,
            bit_depth: 24,
            codec: "FLAC".to_string(),
            is_hires: true,
            replaygain_track_db: None,
            replaygain_album_db: None,
            play_count: 18,
            added_ts: 1_760_000_000,
            last_played_ts: 1_760_000_000,
            is_favorite: true,
        }];
        demo_app.lyrics = lyrics::ParsedLyrics {
            lines: vec![
                lyrics::LyricLine {
                    start_ms: 14_000,
                    end_ms: 20_500,
                    text: "Beneath the city lights, every frequency aligns".to_string(),
                    words: Vec::new(),
                    is_backing: false,
                    is_interlude: false,
                },
                lyrics::LyricLine {
                    start_ms: 21_000,
                    end_ms: 27_500,
                    text: "Đêm trôi thật êm qua từng thanh âm trong trẻo".to_string(),
                    words: vec![
                        lyrics::LyricWord { text: "Đêm ".to_string(), start_ms: 21_000, end_ms: 21_800 },
                        lyrics::LyricWord { text: "trôi ".to_string(), start_ms: 21_800, end_ms: 22_500 },
                        lyrics::LyricWord { text: "thật ".to_string(), start_ms: 22_500, end_ms: 23_200 },
                        lyrics::LyricWord { text: "êm ".to_string(), start_ms: 23_200, end_ms: 24_200 },
                        lyrics::LyricWord { text: "qua ".to_string(), start_ms: 24_200, end_ms: 24_900 },
                        lyrics::LyricWord { text: "từng ".to_string(), start_ms: 24_900, end_ms: 25_600 },
                        lyrics::LyricWord { text: "thanh ".to_string(), start_ms: 25_600, end_ms: 26_400 },
                        lyrics::LyricWord { text: "âm ".to_string(), start_ms: 26_400, end_ms: 27_000 },
                        lyrics::LyricWord { text: "trong trẻo".to_string(), start_ms: 27_000, end_ms: 27_500 },
                    ],
                    is_backing: false,
                    is_interlude: false,
                },
                lyrics::LyricLine {
                    start_ms: 27_800,
                    end_ms: 33_500,
                    text: "Pure bit-perfect signal floating through midnight air".to_string(),
                    words: Vec::new(),
                    is_backing: false,
                    is_interlude: false,
                },
                lyrics::LyricLine {
                    start_ms: 34_000,
                    end_ms: 40_000,
                    text: "(nhẹ nhàng vang mãi trong không gian yên tĩnh)".to_string(),
                    words: Vec::new(),
                    is_backing: true,
                    is_interlude: false,
                },
            ],
        };
        demo_app.loaded_lyrics_track = 1;
        demo_app.requested_assets_track = 1;
        demo_app.sync_daemon_state(xinced_proto::DaemonState {
            is_playing: true,
            current_track_id: Some(1),
            queue_len: 1,
            position_ms: 24_350,
            duration_ms: 238_000,
            sample_rate: 96_000,
            active_sample_rate: 96_000,
            bit_depth: 24,
            codec_name: "FLAC".to_string(),
            active_dac_name: "CX31993 USB-C DAC".to_string(),
            cx31993_detected: true,
            volume: 0.56,
            preamp_db: 3.0,
            peak_output_dbfs: -2.4,
            active_bitrate_kbps: 4940,
            waveform_64: (0..64)
                .map(|i| (((i as f32 * 0.42).sin() * 0.65 + (i as f32 * 0.91).cos() * 0.35) * 110.0) as i8)
                .collect(),
            bit_perfect: true,
            signal_path: xinced_proto::SignalPathInfo {
                source_desc: "24-bit / 96.0 kHz FLAC".to_string(),
                dsp_desc: "Preamp +3.0 dB · Safe Limiter".to_string(),
                output_desc: "ALSA USB hw:1,0 (CX31993)".to_string(),
                is_bit_perfect: true,
                is_dsd_dop: false,
            },
            ..xinced_proto::DaemonState::default()
        });
        demo_app.daemon.is_playing = false;

        let save_demo = |name: &str, c: &mut sdl2::render::Canvas<sdl2::video::Window>| {
            if let Ok(px) = c.read_pixels(
                sdl2::rect::Rect::new(0, 0, WIN_W as u32, WIN_H as u32),
                sdl2::pixels::PixelFormatEnum::ABGR8888,
            ) {
                if let Some(img) = image::RgbaImage::from_raw(WIN_W as u32, WIN_H as u32, px) {
                    let _ = img.save(out_dir.join(name));
                }
            }
            c.present();
        };

        // 1. Liner Editorial Split View
        demo_app.np_mode = ui::NowPlayingMode::SplitView;
        for _ in 0..8 {
            let _ = demo_app.update_animations(0.032, &creator, &mut fonts);
        }
        demo_app.render(&mut canvas, &mut fonts, &mut icons);
        save_demo("split_view_liner.png", &mut canvas);

        // 2. Fullscreen Spicy Lyrics
        demo_app.np_mode = ui::NowPlayingMode::FullscreenLyrics;
        demo_app.render(&mut canvas, &mut fonts, &mut icons);
        save_demo("fullscreen_spicy_lyrics.png", &mut canvas);

        // 3. Theatre View (Word-Wrapped 3-line Lyrics + Blurred Backdrop + 360x360 Cover)
        demo_app.np_mode = ui::NowPlayingMode::TheatreView;
        demo_app.orbital_time = 2.4;
        demo_app.render(&mut canvas, &mut fonts, &mut icons);
        save_demo("theatre_view.png", &mut canvas);

        // 4. Vinyl Turntable (Full-Bleed & Classic Black Vinyl)
        demo_app.np_mode = ui::NowPlayingMode::VinylTurntable;
        demo_app.daemon.is_playing = true;
        demo_app.vinyl_angle = 0.55;
        demo_app.tonearm_angle = 1.92;
        demo_app.disc_style = i18n::DiscStyle::FullBleedAlbum;
        demo_app.render(&mut canvas, &mut fonts, &mut icons);
        save_demo("vinyl_full_bleed.png", &mut canvas);

        demo_app.disc_style = i18n::DiscStyle::ClassicBlackVinyl;
        demo_app.render(&mut canvas, &mut fonts, &mut icons);
        save_demo("vinyl_classic_black.png", &mut canvas);
        demo_app.daemon.is_playing = false;

        // 5. Walkman Cassette Mode (Smoked Translucent & Brushed Silver)
        demo_app.np_mode = ui::NowPlayingMode::Cassette;
        demo_app.daemon.is_playing = true;
        demo_app.cassette_angle = 0.65;
        demo_app.cassette_finish = i18n::CassetteFinish::SmokedTranslucent;
        demo_app.render(&mut canvas, &mut fonts, &mut icons);
        save_demo("walkman_cassette.png", &mut canvas);

        demo_app.cassette_finish = i18n::CassetteFinish::BrushedSilverLabel;
        demo_app.render(&mut canvas, &mut fonts, &mut icons);
        save_demo("walkman_cassette_silver.png", &mut canvas);
        demo_app.daemon.is_playing = false;

        // 4. Exit Confirm Modal
        demo_app.overlay = ui::OverlayModal::ExitConfirm { row: 0 };
        demo_app.render(&mut canvas, &mut fonts, &mut icons);
        save_demo("exit_confirm.png", &mut canvas);
        demo_app.overlay = ui::OverlayModal::None;

        // 5. Startup Scan View
        demo_app.startup_scan_visible = true;
        demo_app.daemon.scan_active = true;
        demo_app.daemon.scan_phase = 2;
        demo_app.daemon.scan_done = 420;
        demo_app.daemon.scan_total = 4853;
        demo_app.daemon.scan_current_file = "Utada Hikaru / First Love (24bit-96kHz)/01 - Automatic.flac".to_string();
        demo_app.render(&mut canvas, &mut fonts, &mut icons);
        save_demo("startup_scan.png", &mut canvas);
        demo_app.startup_scan_visible = false;

        // 6. Audiophile Audio & DAC Settings (Output Preamp + Live Peak dBFS)
        demo_app.np_mode = ui::NowPlayingMode::SplitView;
        demo_app.overlay = ui::OverlayModal::Settings { tab: 0, row: 7 };
        demo_app.render(&mut canvas, &mut fonts, &mut icons);
        save_demo("audiophile_dsp_settings.png", &mut canvas);
        return;
    }

    let mut ipc = IpcClient::new();
    if let Err(e) = ipc.ensure_connected_or_spawn() {
        eprintln!("[xinced-ui] daemon connection warning: {e}");
    }

    let mut app = AppState::new(empty_cover);
    let mut last_library_rev: u64 = u64::MAX;
    if ipc.get_state().is_err() {
        eprintln!("[xinced-ui] stale or unresponsive daemon detected, restarting xincedd...");
        let _ = ipc.restart_stale_daemon();
    }
    if let Ok(lib) = ipc.get_library() {
        app.tracks = lib;
        app.rebuild_rows();
    }
    if let Ok(st) = ipc.get_state() {
        last_library_rev = st.library_rev;
        let is_active_playing = st.is_playing && st.current_track_id.is_some();
        let scan_now = st.scan_active;
        app.sync_daemon_state(st);
        if is_active_playing {
            app.screen = ui::Screen::NowPlaying;
        }
        if scan_now {
            app.startup_scan_visible = true;
            app.scan_started_at = Instant::now();
        }
    }

    if let Some(shot_dir) = std::env::args()
        .skip_while(|a| a != "--screenshots")
        .nth(1)
    {
        let out_dir = PathBuf::from(shot_dir);
        let _ = std::fs::create_dir_all(&out_dir);
        let save_shot = |name: &str,
                         c: &mut sdl2::render::Canvas<sdl2::video::Window>,
                         f: &mut FontEngine<'_>| {
            let _ = f;
            if let Ok(px) = c.read_pixels(
                sdl2::rect::Rect::new(0, 0, WIN_W as u32, WIN_H as u32),
                sdl2::pixels::PixelFormatEnum::ABGR8888,
            ) {
                if let Some(img) =
                    image::RgbaImage::from_raw(WIN_W as u32, WIN_H as u32, px)
                {
                    let _ = img.save(out_dir.join(name));
                }
            }
            c.present();
        };

        let _ = app.update_animations(0.016, &creator, &mut fonts);
        app.render(&mut canvas, &mut fonts, &mut icons);
        save_shot("library.png", &mut canvas, &mut fonts);

        if !app.tracks.is_empty() {
            app.handle_action(ActionEvent::A, &mut ipc);
            if let Ok(st) = ipc.get_state() {
                app.sync_daemon_state(st);
            }
            let _ = ipc.request(&xinced_proto::ClientRequest::SeekMs(18_000));
            if let Ok(st) = ipc.get_state() {
                app.sync_daemon_state(st);
            }
            for _ in 0..40 {
                let anim = app.update_animations(0.016, &creator, &mut fonts);
                if app.cover.track_id != 0 && app.loaded_lyrics_track != 0 && !anim {
                    break;
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            app.render(&mut canvas, &mut fonts, &mut icons);
            save_shot("now_playing.png", &mut canvas, &mut fonts);

            app.handle_action(ActionEvent::Y, &mut ipc);
            let _ = app.update_animations(0.016, &creator, &mut fonts);
            app.render(&mut canvas, &mut fonts, &mut icons);
            save_shot("lyrics.png", &mut canvas, &mut fonts);

            app.handle_action(ActionEvent::B, &mut ipc);
        }

        app.overlay = ui::OverlayModal::Settings { tab: 0, row: 0 };
        let _ = app.update_animations(0.016, &creator, &mut fonts);
        app.render(&mut canvas, &mut fonts, &mut icons);
        save_shot("settings.png", &mut canvas, &mut fonts);
        let _ = ipc.request(&xinced_proto::ClientRequest::Pause);
        return;
    }

    let mut input = InputHandler::new(&sdl_ctx);
    let mut event_pump = match sdl_ctx.event_pump() {
        Ok(ep) => ep,
        Err(e) => {
            eprintln!("[xinced-ui] event pump error: {e}");
            return;
        }
    };

    #[cfg(windows)]
    let emu_buttons = emulator_panel::build_buttons();
    #[cfg(windows)]
    let mut hovered_btn: Option<ActionEvent> = None;
    #[cfg(windows)]
    let mut pressed_btn: Option<ActionEvent> = None;

    let mut actions: Vec<ActionEvent> = Vec::with_capacity(8);
    let mut last_frame = Instant::now();
    #[cfg(target_os = "linux")]
    let mut backlight_saved: Option<BacklightState> = None;
    let mut prev_screen_off = false;

    // Non-blocking background IPC poller so the render thread NEVER stalls on socket I/O
    let (state_tx, state_rx) = std::sync::mpsc::channel::<xinced_proto::DaemonState>();
    let poll_stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let poll_stop_bg = std::sync::Arc::clone(&poll_stop);
    let poller_handle = std::thread::spawn(move || {
        let mut bg_ipc = IpcClient::new();
        while !poll_stop_bg.load(std::sync::atomic::Ordering::Relaxed) {
            if let Ok(st) = bg_ipc.get_state() {
                if state_tx.send(st).is_err() {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    });

    'running: loop {
        let now = Instant::now();
        let dt = now.duration_since(last_frame).as_secs_f32();
        last_frame = now;

        actions.clear();
        for ev in event_pump.poll_iter() {
            match ev {
                Event::Quit { .. } => break 'running,
                #[cfg(windows)]
                Event::MouseMotion { x, y, .. } => {
                    hovered_btn = emulator_panel::hit_test(&emu_buttons, x, y);
                    if let Some(p) = pressed_btn {
                        if hovered_btn != Some(p) {
                            input.trigger_release(p);
                            pressed_btn = None;
                        }
                    }
                }
                #[cfg(windows)]
                Event::MouseButtonDown {
                    mouse_btn: MouseButton::Left,
                    x,
                    y,
                    ..
                } => {
                    if let Some(act) = emulator_panel::hit_test(&emu_buttons, x, y) {
                        pressed_btn = Some(act);
                        input.trigger_press(act, &mut actions);
                    } else {
                        app.handle_screen_click(x, y, &mut ipc);
                    }
                }
                #[cfg(windows)]
                Event::MouseButtonUp {
                    mouse_btn: MouseButton::Left,
                    ..
                } => {
                    if let Some(act) = pressed_btn.take() {
                        input.trigger_release(act);
                    }
                }
                _ => {
                    input.handle_sdl_event(&ev, &mut actions);
                }
            }
        }
        input.layout_mode = app.input_layout;
        input.tick_das_arr(&mut actions);
        app.input_diag.clone_from(&input.last_raw_diag);

        for act in actions.drain(..) {
            if app.handle_action(act, &mut ipc) {
                break 'running;
            }
        }
        if app.pending_exit {
            break 'running;
        }
        input.layout_mode = app.input_layout;

        // Drain latest daemon state non-blockingly (0ms stall on UI thread)
        let mut latest_st: Option<xinced_proto::DaemonState> = None;
        while let Ok(st) = state_rx.try_recv() {
            latest_st = Some(st);
        }
        if let Some(st) = latest_st {
            let need_refresh = st.library_rev != last_library_rev
                || (app.tracks.is_empty() && st.library_count > 0);
            if need_refresh {
                if let Ok(lib) = ipc.get_library() {
                    let prev_len = app.tracks.len();
                    app.tracks = lib;
                    app.loaded_lyrics_track = 0;
                    app.requested_assets_track = 0;
                    app.rebuild_rows();
                    last_library_rev = st.library_rev;
                    if app.tracks.len() != prev_len && !app.tracks.is_empty() {
                        app.set_toast(format!("Loaded {} tracks from library", app.tracks.len()));
                    }
                }
            }
            app.sync_daemon_state(st);
        }

        let animating = app.update_animations(dt, &creator, &mut fonts);
        app.render(&mut canvas, &mut fonts, &mut icons);
        #[cfg(windows)]
        emulator_panel::render_panel(
            &mut canvas,
            &mut fonts,
            &emu_buttons,
            hovered_btn,
            pressed_btn,
            app.hold_locked,
        );
        canvas.present();

        if app.screen_off != prev_screen_off {
            prev_screen_off = app.screen_off;
            #[cfg(target_os = "linux")]
            set_hw_backlight(app.screen_off, &mut backlight_saved);
        }

        // Smart Thermal & Battery Frame Pacing:
        // - ScreenOff: 4fps (250ms)
        // - Idle static: 8fps (125ms)
        // - Eco/Cool animating: 14ms sleep + 60Hz VSync -> rock-solid 30.00fps (33.3ms, never overshoots to 50ms)
        // - Normal animating: VSync-paced 60fps
        let target_ms = if app.screen_off {
            250
        } else if !animating && app.last_input_at.elapsed().as_secs() > 2 {
            125
        } else if app.eco_mode {
            14
        } else {
            0
        };
        let elapsed = now.elapsed();
        if target_ms > 0 && elapsed < Duration::from_millis(target_ms) {
            std::thread::sleep(Duration::from_millis(target_ms) - elapsed);
        }
    }

    poll_stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = poller_handle.join();

    #[cfg(target_os = "linux")]
    set_hw_backlight(false, &mut backlight_saved);
}
