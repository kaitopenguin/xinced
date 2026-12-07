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
        app.sync_daemon_state(st);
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

        let _ = app.update_animations(0.016, &creator, &fonts);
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
            let _ = app.update_animations(0.016, &creator, &fonts);
            app.render(&mut canvas, &mut fonts, &mut icons);
            save_shot("now_playing.png", &mut canvas, &mut fonts);

            app.handle_action(ActionEvent::Y, &mut ipc);
            let _ = app.update_animations(0.016, &creator, &fonts);
            app.render(&mut canvas, &mut fonts, &mut icons);
            save_shot("lyrics.png", &mut canvas, &mut fonts);

            app.handle_action(ActionEvent::B, &mut ipc);
        }

        app.overlay = ui::OverlayModal::Settings { tab: 0, row: 0 };
        let _ = app.update_animations(0.016, &creator, &fonts);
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
                    app.rebuild_rows();
                    last_library_rev = st.library_rev;
                    if app.tracks.len() != prev_len && !app.tracks.is_empty() {
                        app.set_toast(format!("Loaded {} tracks from library", app.tracks.len()));
                    }
                }
            }
            app.sync_daemon_state(st);
        }

        let animating = app.update_animations(dt, &creator, &fonts);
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
