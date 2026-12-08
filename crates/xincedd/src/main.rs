// Copyright (c) 2026 Lâm Hải Thắng. Licensed under the PolyForm Noncommercial License 1.0.0.

mod audio;
mod ipc;
mod library;

use audio::device_manager;
use audio::engine::{compute_track_bitrate_kbps, load_resume, AudioEngine, ResumeState};
use ipc::{spawn_ipc_server, IpcCommand};
use library::{
    cache_file_path, discover_music_dirs, load_cached_library, save_cached_library,
    scan_all_music_dirs_with_progress, ScanProgress,
};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use xinced_proto::{ClientRequest, DaemonResponse, RepeatMode, TrackMeta};

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn pick_next_index(engine: &AudioEngine) -> Option<usize> {
    if engine.queue.is_empty() {
        return None;
    }
    if engine.state.repeat_mode == RepeatMode::One {
        return Some(engine.state.queue_index.min(engine.queue.len() - 1));
    }
    if engine.state.shuffle && engine.queue.len() > 1 {
        let seed = now_secs() as usize ^ engine.state.position_ms as usize ^ engine.state.queue_index;
        let candidate = seed % engine.queue.len();
        return Some(if candidate == engine.state.queue_index {
            (candidate + 1) % engine.queue.len()
        } else {
            candidate
        });
    }
    let next = engine.state.queue_index + 1;
    if next < engine.queue.len() {
        Some(next)
    } else if engine.state.repeat_mode == RepeatMode::All {
        Some(0)
    } else {
        None
    }
}

fn find_track(tracks: &[TrackMeta], id: u32) -> Option<&TrackMeta> {
    tracks.iter().find(|t| t.id == id)
}

fn compute_next_track(engine: &AudioEngine, tracks: &[TrackMeta]) -> Option<TrackMeta> {
    let nxt_idx = pick_next_index(engine)?;
    let nxt_id = *engine.queue.get(nxt_idx)?;
    find_track(tracks, nxt_id).cloned()
}

fn restore_queue_from_resume(engine: &mut AudioEngine, tracks: &[TrackMeta], resume: &ResumeState) {
    if tracks.is_empty() {
        return;
    }
    engine.queue = tracks.iter().map(|t| t.id).collect();
    engine.state.queue_len = engine.queue.len();
    if let Some(last_path) = &resume.last_track_path {
        if let Some((idx, tr)) = tracks.iter().enumerate().find(|(_, t)| t.path == *last_path) {
            engine.state.queue_index = idx;
            engine.state.current_track_id = Some(tr.id);
            engine.state.duration_ms = tr.duration_ms;
            engine.state.position_ms = resume.position_ms.min(tr.duration_ms);
            engine.state.sample_rate = tr.sample_rate;
            engine.state.bit_depth = tr.bit_depth;
            engine.state.codec_name.clone_from(&tr.codec);
            engine.state.active_bitrate_kbps = compute_track_bitrate_kbps(tr);
        }
    }
}

fn sync_scan_progress(engine: &mut AudioEngine, progress: &ScanProgress) {
    engine.state.scan_active = progress.active.load(Ordering::Acquire);
    engine.state.scan_phase = progress.phase.load(Ordering::Acquire);
    engine.state.scan_done = progress.done.load(Ordering::Acquire);
    engine.state.scan_total = progress.total.load(Ordering::Acquire);
    if engine.state.scan_active {
        if let Ok(guard) = progress.current_file.try_lock() {
            engine.state.scan_current_file.clone_from(&guard);
        }
    } else {
        engine.state.scan_current_file.clear();
    }
}

fn apply_scanned_library(
    engine: &mut AudioEngine,
    tracks: &mut Vec<TrackMeta>,
    mut scanned: Vec<TrackMeta>,
    cache_path: &std::path::Path,
    resume: &ResumeState,
) {
    // Preserve play stats & ID mapping if a track is currently active
    let old_by_id: HashMap<u32, String> = tracks.iter().map(|t| (t.id, t.path.clone())).collect();
    let old_by_path: HashMap<&str, &TrackMeta> =
        tracks.iter().map(|t| (t.path.as_str(), t)).collect();
    for tr in &mut scanned {
        if let Some(old) = old_by_path.get(tr.path.as_str()) {
            tr.play_count = tr.play_count.max(old.play_count);
            tr.last_played_ts = tr.last_played_ts.max(old.last_played_ts);
            tr.is_favorite |= old.is_favorite;
        }
    }

    let path_to_new_id: HashMap<&str, u32> =
        scanned.iter().map(|t| (t.path.as_str(), t.id)).collect();

    if !engine.queue.is_empty() {
        let mut new_queue = Vec::with_capacity(engine.queue.len());
        let mut new_q_idx = 0_usize;
        for (idx, old_id) in engine.queue.iter().enumerate() {
            if let Some(old_path) = old_by_id.get(old_id) {
                if let Some(&nid) = path_to_new_id.get(old_path.as_str()) {
                    if idx == engine.state.queue_index {
                        new_q_idx = new_queue.len();
                    }
                    new_queue.push(nid);
                }
            }
        }
        if !new_queue.is_empty() {
            engine.queue = new_queue;
            engine.state.queue_len = engine.queue.len();
            engine.state.queue_index = new_q_idx.min(engine.queue.len().saturating_sub(1));
        } else {
            engine.queue = scanned.iter().map(|t| t.id).collect();
            engine.state.queue_len = engine.queue.len();
            engine.state.queue_index = 0;
        }
    }

    if let Some(cur_id) = engine.state.current_track_id {
        if let Some(cur_path) = old_by_id.get(&cur_id) {
            if let Some(&nid) = path_to_new_id.get(cur_path.as_str()) {
                engine.state.current_track_id = Some(nid);
                engine.atomics.current_track_id.store(nid, Ordering::Release);
            }
        }
    }

    *tracks = scanned;
    engine.state.library_count = tracks.len() as u32;
    engine.state.library_rev = engine.state.library_rev.saturating_add(1);

    if engine.queue.is_empty() && !tracks.is_empty() {
        restore_queue_from_resume(engine, tracks, resume);
    }

    let _ = save_cached_library(cache_path, tracks);
}

fn main() {
    let music_dirs = discover_music_dirs();
    eprintln!("[xincedd] music dirs: {music_dirs:?}");
    let cache_path = cache_file_path();

    let t0 = std::time::Instant::now();
    let mut tracks = load_cached_library(&cache_path).unwrap_or_default();
    eprintln!(
        "[xincedd] loaded {} tracks from cache in {}ms",
        tracks.len(),
        t0.elapsed().as_millis()
    );

    let resume = load_resume();
    let mut engine = match AudioEngine::new(&resume) {
        Ok(e) => e,
        Err(err) => {
            eprintln!("[xincedd] fatal audio init error: {err}");
            return;
        }
    };
    engine.state.library_count = tracks.len() as u32;
    restore_queue_from_resume(&mut engine, &tracks, &resume);

    let (cmd_tx, cmd_rx) = mpsc::channel::<IpcCommand>();
    if let Err(err) = spawn_ipc_server(cmd_tx) {
        eprintln!("[xincedd] failed to start IPC server: {err}");
        return;
    }

    // Only auto-scan on startup when cache is empty (first boot); otherwise load from library.bin in <30ms
    // and rescan only when the user triggers RescanLibrary.
    let (scan_tx, scan_rx) = mpsc::channel::<Vec<TrackMeta>>();
    let scan_progress = Arc::new(ScanProgress::new());
    let mut rescan_in_flight = false;
    if tracks.is_empty() {
        rescan_in_flight = true;
        scan_progress.active.store(true, Ordering::Release);
        scan_progress.phase.store(1, Ordering::Release);
        let snapshot = tracks.clone();
        let tx_clone = scan_tx.clone();
        let prog_clone = Arc::clone(&scan_progress);
        thread::Builder::new()
            .name("xincedd-scan".to_string())
            .spawn(move || {
                match scan_all_music_dirs_with_progress(&snapshot, &prog_clone) {
                    Ok(scanned) => {
                        let _ = tx_clone.send(scanned);
                    }
                    Err(_) => {
                        prog_clone.active.store(false, Ordering::Release);
                    }
                }
            })
            .ok();
    }

    let mut ticks: u64 = 0;
    let mut prev_cb_ticks = engine.atomics.cb_ticks.load(Ordering::Relaxed);
    let mut stalled_checks: u32 = 0;

    loop {
        while let Ok(scanned) = scan_rx.try_recv() {
            rescan_in_flight = false;
            scan_progress.active.store(false, Ordering::Release);
            scan_progress.phase.store(0, Ordering::Release);
            let changed = scanned.len() != tracks.len()
                || scanned
                    .iter()
                    .zip(tracks.iter())
                    .any(|(a, b)| a.path != b.path || a.added_ts != b.added_ts);
            if changed || tracks.is_empty() {
                apply_scanned_library(&mut engine, &mut tracks, scanned, &cache_path, &resume);
            }
            sync_scan_progress(&mut engine, &scan_progress);
        }

        // Handle IPC commands
        while let Ok(cmd) = cmd_rx.try_recv() {
            let resp = match cmd.req {
                ClientRequest::Ping => DaemonResponse::Pong,
                ClientRequest::GetState => {
                    engine.sync_from_atomics();
                    sync_scan_progress(&mut engine, &scan_progress);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::GetLibrary => DaemonResponse::Library(tracks.clone()),
                ClientRequest::RescanLibrary => {
                    if !rescan_in_flight {
                        rescan_in_flight = true;
                        scan_progress.active.store(true, Ordering::Release);
                        scan_progress.phase.store(1, Ordering::Release);
                        scan_progress.done.store(0, Ordering::Release);
                        scan_progress.total.store(0, Ordering::Release);
                        let snapshot = tracks.clone();
                        let tx_clone = scan_tx.clone();
                        let prog_clone = Arc::clone(&scan_progress);
                        thread::Builder::new()
                            .name("xincedd-rescan".to_string())
                            .spawn(move || {
                                match scan_all_music_dirs_with_progress(&snapshot, &prog_clone) {
                                    Ok(scanned) => {
                                        let _ = tx_clone.send(scanned);
                                    }
                                    Err(_) => {
                                        prog_clone.active.store(false, Ordering::Release);
                                    }
                                }
                            })
                            .ok();
                    }
                    sync_scan_progress(&mut engine, &scan_progress);
                    DaemonResponse::Library(tracks.clone())
                }
                ClientRequest::PlayQueue {
                    track_ids,
                    start_index,
                } => {
                    engine.queue = track_ids;
                    engine.state.queue_len = engine.queue.len();
                    let idx = start_index.min(engine.queue.len().saturating_sub(1));
                    engine.state.queue_index = idx;
                    if let Some(&tid) = engine.queue.get(idx) {
                        if let Some(t_idx) = tracks.iter().position(|t| t.id == tid) {
                            if let Some(tr) = tracks.get_mut(t_idx) {
                                tr.play_count = tr.play_count.saturating_add(1);
                                tr.last_played_ts = now_secs();
                            }
                            if let Some(tr) = tracks.get(t_idx).cloned() {
                                let nxt = compute_next_track(&engine, &tracks);
                                engine.play_track(&tr, nxt, 0);
                            }
                        }
                    }
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::TogglePlayPause => {
                    if engine.state.is_playing {
                        engine.pause();
                    } else if engine.state.is_paused || engine.state.current_track_id.is_some() {
                        if engine.atomics.current_track_id.load(Ordering::Acquire) == 0 {
                            if let Some(tid) = engine.state.current_track_id {
                                if let Some(tr) = find_track(&tracks, tid).cloned() {
                                    let pos = engine.state.position_ms;
                                    let nxt = compute_next_track(&engine, &tracks);
                                    engine.play_track(&tr, nxt, pos);
                                }
                            }
                        } else {
                            engine.resume();
                        }
                    }
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::Pause => {
                    engine.pause();
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::Resume => {
                    engine.resume();
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::Next => {
                    if let Some(nxt_idx) = pick_next_index(&engine) {
                        engine.state.queue_index = nxt_idx;
                        if let Some(&tid) = engine.queue.get(nxt_idx) {
                            if let Some(tr) = find_track(&tracks, tid).cloned() {
                                let nxt = compute_next_track(&engine, &tracks);
                                engine.play_track(&tr, nxt, 0);
                            }
                        }
                    }
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::Prev => {
                    engine.sync_from_atomics();
                    if engine.state.position_ms > 3500 {
                        engine.seek_ms(0);
                    } else if !engine.queue.is_empty() {
                        let prev_idx = if engine.state.queue_index == 0 {
                            engine.queue.len() - 1
                        } else {
                            engine.state.queue_index - 1
                        };
                        engine.state.queue_index = prev_idx;
                        if let Some(&tid) = engine.queue.get(prev_idx) {
                            if let Some(tr) = find_track(&tracks, tid).cloned() {
                                let nxt = compute_next_track(&engine, &tracks);
                                engine.play_track(&tr, nxt, 0);
                            }
                        }
                    }
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SeekMs(ms) => {
                    engine.seek_ms(ms);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SeekRelativeMs(delta) => {
                    engine.sync_from_atomics();
                    let cur = engine.state.position_ms as i64;
                    let target = (cur + delta).max(0) as u64;
                    engine.seek_ms(target);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetVolume(v) => {
                    engine.set_volume(v);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetEqPreset(p) => {
                    engine.set_eq_preset(p);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetEqBand { band, gain_db } => {
                    engine.set_eq_band(band, gain_db);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetBalance(b) => {
                    engine.set_balance(b);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetPreamp(p) => {
                    engine.set_preamp(p);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetShuffle(s) => {
                    engine.state.shuffle = s;
                    let nxt = compute_next_track(&engine, &tracks);
                    engine.set_next_track(nxt);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::CycleRepeat => {
                    engine.state.repeat_mode = engine.state.repeat_mode.cycle();
                    let nxt = compute_next_track(&engine, &tracks);
                    engine.set_next_track(nxt);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetCrossfadeSecs(s) => {
                    engine.state.crossfade_secs = s.min(8);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetSleepTimerMins(m) => {
                    engine.set_sleep_timer(m);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::ToggleFavorite(tid) => {
                    if let Some(tr) = tracks.iter_mut().find(|t| t.id == tid) {
                        tr.is_favorite = !tr.is_favorite;
                        let _ = save_cached_library(&cache_path, &tracks);
                    }
                    DaemonResponse::Ack
                }
                ClientRequest::SetOutputMode(mode) => {
                    engine.set_output_mode(mode);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetBitPerfect(enabled) => {
                    engine.set_bit_perfect(enabled);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetUsbDacHost(enabled) => {
                    engine.set_usb_dac_host(enabled);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetReplayGainMode(mode) => {
                    let cur = engine
                        .state
                        .current_track_id
                        .and_then(|id| find_track(&tracks, id));
                    engine.set_replay_gain_mode(mode, cur);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::RefreshDac => {
                    engine.refresh_output_device();
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetMixMode(m) => {
                    engine.set_mix_mode(m);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetCrossfeed(c) => {
                    engine.set_crossfeed(c);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetGainMode(g) => {
                    engine.set_gain_mode(g);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetAutoEq(prof) => {
                    engine.set_autoeq(prof);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::ReloadAutoEqProfiles => {
                    engine.reload_autoeq_profiles();
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetAbLoopA(a) => {
                    let b = engine.state.ab_loop_b_ms;
                    engine.set_ab_loop(a, b);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetAbLoopB(b) => {
                    let a = engine.state.ab_loop_a_ms;
                    engine.set_ab_loop(a, b);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::ClearAbLoop => {
                    engine.set_ab_loop(None, None);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetAudioLabSignal(sig) => {
                    engine.set_audio_lab_signal(sig);
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetPeqBand { idx, freq_hz, gain_db, q } => {
                    if engine.state.peq_bands.len() != 10 {
                        engine.state.peq_bands = xinced_proto::PeqBandDto::default_10_bands();
                    }
                    if let Some(band) = engine.state.peq_bands.get_mut(idx) {
                        band.freq_hz = freq_hz.clamp(20.0, 20_000.0);
                        band.gain_db = gain_db.clamp(-12.0, 12.0);
                        band.q = q.clamp(0.5, 10.0);
                    }
                    let mapped_idx = (idx / 2).min(4);
                    engine.set_eq_band(mapped_idx, gain_db.clamp(-12.0, 12.0));
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetResamplerQuality(q) => {
                    engine.state.resampler_quality = q;
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetDitherMode(d) => {
                    engine.state.dither_mode = d;
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetPerDeviceMemory(v) => {
                    engine.state.per_device_memory = v;
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetPreventClipping(v) => {
                    engine.state.prevent_clipping = v;
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetResumeOnStartup(v) => {
                    engine.state.resume_on_startup = v;
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::SetSmartShuffleBias(v) => {
                    engine.state.smart_shuffle_bias = v;
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::VerifyTrackIntegrity(tid) => {
                    let tr = find_track(&tracks, tid).cloned();
                    engine.verify_track_integrity(tr.as_ref());
                    DaemonResponse::State(engine.state.clone())
                }
                ClientRequest::Shutdown | ClientRequest::ShutdownDaemon => {
                    engine.sync_from_atomics();
                    engine.save_resume(&tracks);
                    let _ = save_cached_library(&cache_path, &tracks);
                    engine.fade_out_and_shutdown();
                    #[cfg(unix)]
                    {
                        let _ = std::fs::remove_file(xinced_proto::UNIX_IPC_PATH);
                    }
                    let _ = cmd.reply.send(DaemonResponse::Ack);
                    thread::sleep(Duration::from_millis(20));
                    return;
                }
            };
            let _ = cmd.reply.send(resp);
        }

        // Check gapless track end signal from decoder
        if engine.atomics.track_ended_signal.swap(false, Ordering::AcqRel) {
            if let Some(nxt_idx) = pick_next_index(&engine) {
                engine.state.queue_index = nxt_idx;
                if let Some(&tid) = engine.queue.get(nxt_idx) {
                    if let Some(tr) = tracks.iter().find(|t| t.id == tid).cloned() {
                        engine.state.current_track_id = Some(tr.id);
                        engine.state.duration_ms = tr.duration_ms;
                        engine.state.sample_rate = tr.sample_rate;
                        engine.state.bit_depth = tr.bit_depth;
                        engine.state.active_bitrate_kbps = compute_track_bitrate_kbps(&tr);
                        engine.state.codec_name = tr.codec;
                        let nxt = compute_next_track(&engine, &tracks);
                        engine.set_next_track(nxt);
                    }
                }
            } else {
                engine.stop();
            }
        }

        engine.tick_sleep_timer();
        ticks = ticks.wrapping_add(1);
        if engine.atomics.stream_failed.swap(false, Ordering::AcqRel) {
            eprintln!("[xincedd] ALSA stream error detected, recovering output device...");
            engine.refresh_output_device();
            stalled_checks = 0;
        }
        if ticks.is_multiple_of(25) {
            let cur_cb = engine.atomics.cb_ticks.load(Ordering::Relaxed);
            if engine.state.is_playing && cur_cb == prev_cb_ticks {
                stalled_checks = stalled_checks.saturating_add(1);
                if stalled_checks >= 3 {
                    eprintln!("[xincedd] audio callback stalled while playing, reopening ALSA stream...");
                    engine.refresh_output_device();
                    stalled_checks = 0;
                }
            } else {
                stalled_checks = 0;
            }
            prev_cb_ticks = cur_cb;

            // Hot-plug USB DAC & 3.5mm Headphone detection
            let probed = device_manager::probe_dac_info();
            let want_usb = engine.state.output_mode != xinced_proto::AudioOutputMode::Onboard35mm;
            if want_usb && probed.usb_card_idx != engine.usb_card_idx {
                eprintln!(
                    "[xincedd] USB DAC change detected ({:?} -> {:?}), refreshing output...",
                    engine.usb_card_idx, probed.usb_card_idx
                );
                engine.refresh_output_device();
            } else if probed.headphones_plugged != engine.state.headphones_plugged {
                engine.on_headphone_jack_changed(probed.headphones_plugged);
            }
        }
        if ticks.is_multiple_of(250) {
            engine.sync_from_atomics();
            engine.save_resume(&tracks);
        }

        thread::sleep(Duration::from_millis(20));
    }
}
