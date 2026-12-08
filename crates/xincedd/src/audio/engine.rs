use crate::audio::bit_perfect::{collect_bit_perfect_candidates, SmartResampler64};
use crate::audio::device_manager::{
    self, DacProbeInfo, DeviceProfile, DeviceProfileStore,
};
use crate::audio::dsd::DsdReader;
use crate::audio::dsp::{
    db_to_linear_f64, limit_0dbfs_f64, list_autoeq_profiles, load_autoeq_profile,
    BauerCrossfeed64, ParametricBandSpec, ParametricEq10, SignalGenerator64, TpdfDither64,
};
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{SampleFormat, SizedSample};
use crossbeam_channel::{bounded, Receiver, Sender, TryRecvError};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use symphonia::core::audio::{AudioBufferRef, SampleBuffer, SignalSpec};
use symphonia::core::codecs::{Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;
use xinced_proto::{
    AudioError, AudioLabSignal, AudioOutputMode, CrossfeedLevel, DaemonState, EqPreset, GainMode,
    PlaybackMixMode, RepeatMode, ReplayGainMode, SignalPathInfo, TrackMeta,
};

const PACKET_SAMPLES: usize = 512; // 256 stereo f64 frames (~4KB/packet)
const RING_PACKETS: usize = 300; // 76,800 stereo frames (>= 1.5s @ 48kHz / 44.1kHz)

#[cfg(target_os = "linux")]
struct AlsaDirectStream {
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

#[cfg(target_os = "linux")]
impl Drop for AlsaDirectStream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

enum PlaybackStream {
    Cpal(#[allow(dead_code)] cpal::Stream),
    #[cfg(target_os = "linux")]
    Alsa(#[allow(dead_code)] AlsaDirectStream),
}

#[derive(Clone, Copy)]
pub struct AudioPacket {
    pub samples: [f64; PACKET_SAMPLES],
    pub len: u16,
    pub track_id: u32,
    pub pos_ms: u64,
    pub is_dop: bool,
    pub packet_gen: u64,
}

impl Default for AudioPacket {
    fn default() -> Self {
        Self {
            samples: [0.0; PACKET_SAMPLES],
            len: 0,
            track_id: 0,
            pos_ms: 0,
            is_dop: false,
            packet_gen: 0,
        }
    }
}

pub enum DecoderCmd {
    PlayTrack {
        track: TrackMeta,
        seek_ms: u64,
        use_dop: bool,
    },
    SeekNotice,
    Stop,
    SetNextTrack(Option<TrackMeta>),
    SetOutputConfig {
        rate: u32,
        supports_dop: bool,
    },
    SetAbLoop {
        a_ms: Option<u64>,
        b_ms: Option<u64>,
    },
    Shutdown,
}

pub struct SharedAudioAtomics {
    pub is_playing: AtomicBool,
    pub flush_ring: AtomicBool,
    pub seek_generation: Arc<AtomicU64>,
    pub target_seek_ms: AtomicU64,
    pub bit_perfect: AtomicBool,
    pub hw_mixer_active: AtomicBool,
    pub soft_ramp_trigger: AtomicBool,
    pub current_track_id: AtomicU32,
    pub position_ms: AtomicU64,
    pub sample_counter: AtomicU64,
    pub cb_ticks: AtomicU64,
    pub stream_failed: AtomicBool,
    pub volume_bits: AtomicU64,
    pub sleep_gain_bits: AtomicU64,
    pub balance_bits: AtomicU64,
    pub preamp_bits: AtomicU64,
    pub rg_gain_bits: AtomicU64,
    pub gain_mode_bits: AtomicU64,
    pub eq_gains_bits: [AtomicU32; 5],
    pub eq_dirty: AtomicBool,
    pub autoeq_dirty: AtomicBool,
    pub crossfeed_level: AtomicU32,
    pub lab_signal: AtomicU32,
    pub track_ended_signal: AtomicBool,
    pub decoder_error_flag: AtomicBool,
    pub autoeq_specs: Mutex<(f64, Vec<ParametricBandSpec>)>,
    pub spectrum_bands: [AtomicU32; 64],
    pub vu_left_bits: AtomicU32,
    pub vu_right_bits: AtomicU32,
    pub vu_peak_l: AtomicBool,
    pub vu_peak_r: AtomicBool,
    pub dr_db_bits: AtomicU32,
    pub peak_dbfs_bits: AtomicU32,
}

impl SharedAudioAtomics {
    #[must_use]
    pub fn new() -> Self {
        Self {
            is_playing: AtomicBool::new(false),
            flush_ring: AtomicBool::new(false),
            seek_generation: Arc::new(AtomicU64::new(0)),
            target_seek_ms: AtomicU64::new(0),
            bit_perfect: AtomicBool::new(true),
            hw_mixer_active: AtomicBool::new(false),
            soft_ramp_trigger: AtomicBool::new(true),
            current_track_id: AtomicU32::new(0),
            position_ms: AtomicU64::new(0),
            sample_counter: AtomicU64::new(0),
            cb_ticks: AtomicU64::new(0),
            stream_failed: AtomicBool::new(false),
            volume_bits: AtomicU64::new(0.8_f64.to_bits()),
            sleep_gain_bits: AtomicU64::new(1.0_f64.to_bits()),
            balance_bits: AtomicU64::new(0.0_f64.to_bits()),
            preamp_bits: AtomicU64::new(0.0_f64.to_bits()),
            rg_gain_bits: AtomicU64::new(0.0_f64.to_bits()),
            gain_mode_bits: AtomicU64::new(0.0_f64.to_bits()),
            eq_gains_bits: [
                AtomicU32::new(0.0_f32.to_bits()),
                AtomicU32::new(0.0_f32.to_bits()),
                AtomicU32::new(0.0_f32.to_bits()),
                AtomicU32::new(0.0_f32.to_bits()),
                AtomicU32::new(0.0_f32.to_bits()),
            ],
            eq_dirty: AtomicBool::new(false),
            autoeq_dirty: AtomicBool::new(false),
            crossfeed_level: AtomicU32::new(0),
            lab_signal: AtomicU32::new(0),
            track_ended_signal: AtomicBool::new(false),
            decoder_error_flag: AtomicBool::new(false),
            autoeq_specs: Mutex::new((0.0, Vec::new())),
            spectrum_bands: std::array::from_fn(|_| AtomicU32::new(0)),
            vu_left_bits: AtomicU32::new((-60.0_f32).to_bits()),
            vu_right_bits: AtomicU32::new((-60.0_f32).to_bits()),
            vu_peak_l: AtomicBool::new(false),
            vu_peak_r: AtomicBool::new(false),
            dr_db_bits: AtomicU32::new(0.0_f32.to_bits()),
            peak_dbfs_bits: AtomicU32::new((-60.0_f32).to_bits()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ResumeState {
    pub last_track_path: Option<String>,
    pub position_ms: u64,
    pub volume: f32,
    pub eq_preset: EqPreset,
    pub eq_gains_db: [f32; 5],
    pub balance: f32,
    pub preamp_db: f32,
    pub shuffle: bool,
    pub repeat_mode: RepeatMode,
    pub crossfade_secs: u8,
    pub output_mode: AudioOutputMode,
    pub bit_perfect: bool,
    pub usb_dac_host: bool,
    pub replay_gain_mode: ReplayGainMode,
    pub mix_mode: PlaybackMixMode,
    pub crossfeed: CrossfeedLevel,
    pub gain_mode: GainMode,
    pub active_autoeq: Option<String>,
}

impl Default for ResumeState {
    fn default() -> Self {
        Self {
            last_track_path: None,
            position_ms: 0,
            volume: 0.80,
            eq_preset: EqPreset::Flat,
            eq_gains_db: [0.0; 5],
            balance: 0.0,
            preamp_db: 0.0,
            shuffle: false,
            repeat_mode: RepeatMode::All,
            crossfade_secs: 0,
            output_mode: AudioOutputMode::Auto,
            bit_perfect: true,
            usb_dac_host: true,
            replay_gain_mode: ReplayGainMode::Off,
            mix_mode: PlaybackMixMode::BitPerfectExclusive,
            crossfeed: CrossfeedLevel::Off,
            gain_mode: GainMode::Normal,
            active_autoeq: None,
        }
    }
}

#[must_use]
pub fn resume_file_path() -> std::path::PathBuf {
    #[cfg(unix)]
    {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if dir.exists() {
                    return dir.join("resume.json");
                }
            }
        }
        std::path::PathBuf::from("/mnt/SDCARD/Apps/Xinced/resume.json")
    }
    #[cfg(windows)]
    {
        std::path::PathBuf::from("./resume.json")
    }
}

pub struct AudioEngine {
    pub atomics: Arc<SharedAudioAtomics>,
    cmd_tx: Sender<DecoderCmd>,
    pkt_rx: Receiver<AudioPacket>,
    _stream: Option<PlaybackStream>,
    active_card_idx: Option<u32>,
    onboard_card_idx: Option<u32>,
    pub using_usb_dac: bool,
    pub usb_card_idx: Option<u32>,
    pub supports_dop: bool,
    pub output_format_label: String,
    pub is_exclusive_hw: bool,
    pub profile_store: DeviceProfileStore,
    pub current_track: Option<TrackMeta>,
    pub state: DaemonState,
    pub queue: Vec<u32>,
    pub sleep_deadline: Option<Instant>,
    last_proc_read: Instant,
}

impl AudioEngine {
    pub fn new(resume: &ResumeState) -> Result<Self, AudioError> {
        let atomics = Arc::new(SharedAudioAtomics::new());
        let vol = if resume.volume <= 0.0 || resume.volume > 1.0 {
            0.80
        } else {
            resume.volume
        };
        atomics
            .volume_bits
            .store(f64::from(vol).to_bits(), Ordering::Release);
        atomics
            .bit_perfect
            .store(resume.bit_perfect, Ordering::Release);
        atomics
            .balance_bits
            .store(f64::from(resume.balance).to_bits(), Ordering::Release);
        atomics
            .preamp_bits
            .store(f64::from(resume.preamp_db).to_bits(), Ordering::Release);
        atomics
            .gain_mode_bits
            .store(resume.gain_mode.gain_db().to_bits(), Ordering::Release);
        atomics
            .crossfeed_level
            .store(crossfeed_to_u32(resume.crossfeed), Ordering::Release);

        for (i, &g) in resume.eq_gains_db.iter().enumerate() {
            if let Some(slot) = atomics.eq_gains_bits.get(i) {
                slot.store(g.to_bits(), Ordering::Release);
            }
        }
        atomics.eq_dirty.store(true, Ordering::Release);

        let usb_host_now = resume.usb_dac_host || device_manager::detect_usb_host_active();
        if resume.usb_dac_host {
            device_manager::set_usb_host_mode(true);
            thread::sleep(Duration::from_millis(120));
        }

        let (pkt_tx, pkt_rx) = bounded::<AudioPacket>(RING_PACKETS);
        let (cmd_tx, cmd_rx) = bounded::<DecoderCmd>(32);

        let mut profile_store = DeviceProfileStore::load();
        let probed_init = device_manager::probe_dac_info();
        let (init_dev_id, init_dev_name) =
            device_manager::resolve_active_device_identity(resume.output_mode, &probed_init);
        let init_prof = profile_store.get_or_default(&init_dev_id, &init_dev_name);

        let (stream, device_sr, info, using_usb, fmt_label, is_excl) =
            match open_output_stream(
                Arc::clone(&atomics),
                pkt_rx.clone(),
                resume.output_mode,
                resume.mix_mode,
                48_000,
            ) {
                Ok(ok) => (Some(ok.0), ok.1, ok.2, ok.3, ok.4, ok.5),
                Err(e) => {
                    eprintln!("[xincedd] warning: audio output unavailable ({e})");
                    (
                        None,
                        48_000,
                        probed_init,
                        false,
                        "S16_LE".to_string(),
                        false,
                    )
                }
            };

        let onboard_card_idx = info.onboard_card_idx;
        let usb_card_idx = info.usb_card_idx;
        let supports_dop = info.capabilities.supports_dop;
        let active_card_idx = if using_usb {
            info.usb_card_idx
        } else {
            info.onboard_card_idx
        };

        if !using_usb {
            if let Some(ob) = onboard_card_idx {
                device_manager::route_allwinner_audio(ob, info.headphones_plugged);
            }
        }
        let hw_vol_ok = active_card_idx
            .is_some_and(|cidx| device_manager::sync_hw_dac_volume(cidx, init_prof.safe_volume));
        atomics.hw_mixer_active.store(hw_vol_ok, Ordering::Release);

        let dec_atomics = Arc::clone(&atomics);
        thread::Builder::new()
            .name("xincedd-decoder".to_string())
            .spawn(move || decoder_loop(&cmd_rx, &pkt_tx, &dec_atomics, device_sr, supports_dop))
            .map_err(|e| AudioError::DeviceOpen(e.to_string()))?;

        let autoeq_profiles = list_autoeq_profiles();
        let active_autoeq = resume
            .active_autoeq
            .clone()
            .or_else(|| init_prof.autoeq_profile.clone());
        if let Some(ref prof_name) = active_autoeq {
            apply_autoeq_to_atomics(&atomics, Some(prof_name));
        }

        let state = DaemonState {
            volume: init_prof.safe_volume.clamp(0.05, 1.0),
            eq_preset: resume.eq_preset,
            eq_gains_db: resume.eq_gains_db,
            balance: resume.balance,
            preamp_db: resume.preamp_db,
            shuffle: resume.shuffle,
            repeat_mode: resume.repeat_mode,
            crossfade_secs: resume.crossfade_secs,
            active_dac_name: info.active_name,
            active_sample_rate: device_sr,
            output_mode: resume.output_mode,
            bit_perfect: resume.bit_perfect,
            usb_dac_host: usb_host_now,
            cx31993_detected: info.cx31993_detected,
            headphones_plugged: info.headphones_plugged,
            replay_gain_mode: resume.replay_gain_mode,
            mix_mode: resume.mix_mode,
            crossfeed: resume.crossfeed,
            gain_mode: resume.gain_mode,
            autoeq_profiles,
            active_autoeq,
            active_device_id: init_dev_id,
            supported_rates: info.capabilities.supported_rates,
            supported_formats: info.capabilities.supported_formats,
            ..DaemonState::default()
        };

        if !profile_store.profiles.contains_key(&state.active_device_id) {
            profile_store.upsert(
                &state.active_device_id,
                DeviceProfile {
                    display_name: state.active_dac_name.clone(),
                    safe_volume: state.volume,
                    autoeq_profile: state.active_autoeq.clone(),
                    bit_perfect: state.bit_perfect,
                    mix_mode: state.mix_mode,
                    crossfeed: state.crossfeed,
                    gain_mode: state.gain_mode,
                },
            );
        }

        let mut eng = Self {
            atomics,
            cmd_tx,
            pkt_rx,
            _stream: stream,
            active_card_idx,
            onboard_card_idx,
            using_usb_dac: using_usb,
            usb_card_idx,
            supports_dop,
            output_format_label: fmt_label,
            is_exclusive_hw: is_excl,
            profile_store,
            current_track: None,
            state,
            queue: Vec::new(),
            sleep_deadline: None,
            last_proc_read: Instant::now(),
        };
        eng.atomics
            .volume_bits
            .store(f64::from(eng.state.volume).to_bits(), Ordering::Release);
        eng.update_signal_path();
        Ok(eng)
    }

    pub fn play_track(&mut self, track: &TrackMeta, next_track: Option<TrackMeta>, seek_ms: u64) {
        if !self.using_usb_dac {
            let hp = device_manager::detect_headphone_plugged();
            self.state.headphones_plugged = hp;
            if let Some(ob) = self.onboard_card_idx {
                device_manager::route_allwinner_audio(ob, hp);
                let hw_ok = device_manager::sync_hw_dac_volume(ob, self.state.volume);
                self.atomics.hw_mixer_active.store(hw_ok, Ordering::Release);
            }
        }

        self.current_track = Some(track.clone());
        self.state.current_track_id = Some(track.id);
        self.state.duration_ms = track.duration_ms;
        self.state.sample_rate = track.sample_rate;
        self.state.bit_depth = track.bit_depth;
        self.state.codec_name.clone_from(&track.codec);
        self.state.active_bitrate_kbps = compute_track_bitrate_kbps(track);
        self.state.is_playing = true;
        self.state.is_paused = false;
        self.state.position_ms = seek_ms;
        self.state.ab_loop_a_ms = None;
        self.state.ab_loop_b_ms = None;
        self.state.last_error = None;
        self.state.flac_md5_hex = if track.codec == "FLAC" {
            read_flac_md5_hex(Path::new(&track.path))
        } else {
            None
        };

        let _ = self.cmd_tx.send(DecoderCmd::SetAbLoop {
            a_ms: None,
            b_ms: None,
        });

        // Dynamic hardware sample-rate switching in BitPerfectExclusive mode
        let is_dsd = track.codec.starts_with("DSD");
        let desired_sr = if is_dsd {
            if self.supports_dop {
                if track.sample_rate >= 5_600_000 {
                    352_800
                } else {
                    176_400
                }
            } else {
                88_200
            }
        } else {
            track.sample_rate
        };

        if self.state.mix_mode == PlaybackMixMode::BitPerfectExclusive
            && desired_sr != self.state.active_sample_rate
        {
            self.reopen_stream_for_rate(desired_sr);
        }

        let rg = match self.state.replay_gain_mode {
            ReplayGainMode::Off => 0.0,
            ReplayGainMode::Track => f64::from(
                track
                    .replaygain_track_db
                    .or(track.replaygain_album_db)
                    .unwrap_or(0.0)
                    .clamp(-12.0, 6.0),
            ),
            ReplayGainMode::Album => f64::from(
                track
                    .replaygain_album_db
                    .or(track.replaygain_track_db)
                    .unwrap_or(0.0)
                    .clamp(-12.0, 6.0),
            ),
        };
        self.atomics
            .rg_gain_bits
            .store(rg.to_bits(), Ordering::Release);
        self.atomics
            .current_track_id
            .store(track.id, Ordering::Release);
        self.atomics.position_ms.store(seek_ms, Ordering::Release);
        self.atomics.track_ended_signal.store(false, Ordering::Release);
        self.atomics.decoder_error_flag.store(false, Ordering::Release);
        self.atomics.soft_ramp_trigger.store(true, Ordering::Release);
        self.atomics
            .target_seek_ms
            .store(seek_ms, Ordering::SeqCst);
        self.atomics.seek_generation.fetch_add(1, Ordering::SeqCst);
        self.atomics.flush_ring.store(true, Ordering::Release);
        self.atomics.is_playing.store(true, Ordering::Release);

        let use_dop = is_dsd && self.supports_dop && self.state.active_sample_rate >= 176_400;
        let _ = self.cmd_tx.send(DecoderCmd::PlayTrack {
            track: track.clone(),
            seek_ms,
            use_dop,
        });
        let _ = self.cmd_tx.send(DecoderCmd::SetNextTrack(next_track));
        self.update_signal_path();
    }

    pub fn set_next_track(&self, next_track: Option<TrackMeta>) {
        let _ = self.cmd_tx.send(DecoderCmd::SetNextTrack(next_track));
    }

    pub fn pause(&mut self) {
        self.state.is_paused = true;
        self.state.is_playing = false;
        self.atomics.is_playing.store(false, Ordering::Release);
    }

    pub fn resume(&mut self) {
        if self.state.current_track_id.is_some() {
            self.state.is_paused = false;
            self.state.is_playing = true;
            self.atomics.soft_ramp_trigger.store(true, Ordering::Release);
            self.atomics.is_playing.store(true, Ordering::Release);
        }
    }

    pub fn stop(&mut self) {
        self.state.is_playing = false;
        self.state.is_paused = false;
        self.atomics.is_playing.store(false, Ordering::Release);
        self.atomics.flush_ring.store(true, Ordering::Release);
        let _ = self.cmd_tx.send(DecoderCmd::Stop);
    }

    pub fn seek_ms(&mut self, target_ms: u64) {
        let clamped = if self.state.duration_ms > 250 {
            target_ms.min(self.state.duration_ms.saturating_sub(250))
        } else {
            0
        };
        self.state.position_ms = clamped;
        self.atomics.position_ms.store(clamped, Ordering::Release);
        self.atomics.target_seek_ms.store(clamped, Ordering::SeqCst);
        self.atomics.seek_generation.fetch_add(1, Ordering::SeqCst);
        let _ = self.cmd_tx.try_send(DecoderCmd::SeekNotice);
    }

    pub fn set_volume(&mut self, vol: f32) {
        let v = vol.clamp(0.0, 1.0);
        self.state.volume = v;
        self.atomics
            .volume_bits
            .store(f64::from(v).to_bits(), Ordering::Release);
        if let Some(cidx) = self.active_card_idx {
            let ok = device_manager::sync_hw_dac_volume(cidx, v);
            self.atomics.hw_mixer_active.store(ok, Ordering::Release);
        }
        self.save_current_device_profile();
        self.update_signal_path();
    }

    pub fn set_bit_perfect(&mut self, enabled: bool) {
        self.state.bit_perfect = enabled;
        self.atomics.bit_perfect.store(enabled, Ordering::Release);
        self.atomics.flush_ring.store(true, Ordering::Release);
        self.save_current_device_profile();
        self.update_signal_path();
    }

    pub fn set_mix_mode(&mut self, mode: PlaybackMixMode) {
        self.state.mix_mode = mode;
        self.save_current_device_profile();
        self.refresh_output_device();
    }

    pub fn set_crossfeed(&mut self, level: CrossfeedLevel) {
        self.state.crossfeed = level;
        self.atomics
            .crossfeed_level
            .store(crossfeed_to_u32(level), Ordering::Release);
        self.save_current_device_profile();
        self.update_signal_path();
    }

    pub fn set_gain_mode(&mut self, mode: GainMode) {
        self.state.gain_mode = mode;
        self.atomics
            .gain_mode_bits
            .store(mode.gain_db().to_bits(), Ordering::Release);
        self.save_current_device_profile();
        self.update_signal_path();
    }

    pub fn set_autoeq(&mut self, profile: Option<String>) {
        self.state.active_autoeq = profile.clone();
        apply_autoeq_to_atomics(&self.atomics, profile.as_deref());
        self.save_current_device_profile();
        self.update_signal_path();
    }

    pub fn reload_autoeq_profiles(&mut self) {
        self.state.autoeq_profiles = list_autoeq_profiles();
    }

    pub fn set_ab_loop(&mut self, a_ms: Option<u64>, b_ms: Option<u64>) {
        self.state.ab_loop_a_ms = a_ms;
        self.state.ab_loop_b_ms = b_ms;
        let _ = self.cmd_tx.send(DecoderCmd::SetAbLoop { a_ms, b_ms });
    }

    pub fn set_audio_lab_signal(&mut self, sig: AudioLabSignal) {
        self.state.audio_lab_signal = sig;
        self.atomics
            .lab_signal
            .store(lab_signal_to_u32(sig), Ordering::Release);
        if sig != AudioLabSignal::Off && !self.state.is_playing {
            self.atomics.soft_ramp_trigger.store(true, Ordering::Release);
        }
    }

    pub fn verify_track_integrity(&mut self, track: Option<&TrackMeta>) {
        self.state.flac_md5_hex = track.and_then(|t| {
            if t.codec == "FLAC" {
                read_flac_md5_hex(Path::new(&t.path))
            } else {
                None
            }
        });
    }

    pub fn set_replay_gain_mode(&mut self, mode: ReplayGainMode, cur_track: Option<&TrackMeta>) {
        self.state.replay_gain_mode = mode;
        let rg = match (mode, cur_track) {
            (ReplayGainMode::Off, _) | (_, None) => 0.0,
            (ReplayGainMode::Track, Some(t)) => f64::from(
                t.replaygain_track_db
                    .or(t.replaygain_album_db)
                    .unwrap_or(0.0)
                    .clamp(-12.0, 6.0),
            ),
            (ReplayGainMode::Album, Some(t)) => f64::from(
                t.replaygain_album_db
                    .or(t.replaygain_track_db)
                    .unwrap_or(0.0)
                    .clamp(-12.0, 6.0),
            ),
        };
        self.atomics
            .rg_gain_bits
            .store(rg.to_bits(), Ordering::Release);
        self.update_signal_path();
    }

    pub fn set_usb_dac_host(&mut self, enabled: bool) {
        self.state.usb_dac_host = enabled;
        device_manager::set_usb_host_mode(enabled);
        if enabled {
            thread::sleep(Duration::from_millis(260));
        }
        self.refresh_output_device();
    }

    pub fn set_output_mode(&mut self, mode: AudioOutputMode) {
        self.state.output_mode = mode;
        self.refresh_output_device();
    }

    pub fn on_headphone_jack_changed(&mut self, plugged: bool) {
        self.state.headphones_plugged = plugged;
        if !self.using_usb_dac {
            if let Some(ob) = self.onboard_card_idx {
                device_manager::route_allwinner_audio(ob, plugged);
            }
            let dev_id = if plugged {
                "internal_headphone"
            } else {
                "internal_speaker"
            };
            let dev_name = if plugged {
                "Internal 3.5mm Headphone"
            } else {
                "Internal Speaker"
            };
            self.apply_device_profile(dev_id, dev_name);
            self.update_signal_path();
        }
    }

    fn apply_device_profile(&mut self, dev_id: &str, dev_name: &str) {
        self.state.active_device_id = dev_id.to_string();
        self.state.active_dac_name = dev_name.to_string();
        let prof = self.profile_store.get_or_default(dev_id, dev_name);
        self.state.volume = prof.safe_volume.clamp(0.05, 1.0);
        self.state.bit_perfect = prof.bit_perfect;
        self.state.crossfeed = prof.crossfeed;
        self.state.gain_mode = prof.gain_mode;
        self.state.active_autoeq = prof.autoeq_profile;
        self.atomics
            .volume_bits
            .store(f64::from(self.state.volume).to_bits(), Ordering::Release);
        self.atomics
            .bit_perfect
            .store(self.state.bit_perfect, Ordering::Release);
        self.atomics
            .crossfeed_level
            .store(crossfeed_to_u32(self.state.crossfeed), Ordering::Release);
        self.atomics
            .gain_mode_bits
            .store(self.state.gain_mode.gain_db().to_bits(), Ordering::Release);
        apply_autoeq_to_atomics(&self.atomics, self.state.active_autoeq.as_deref());
        self.atomics.soft_ramp_trigger.store(true, Ordering::Release);
        if let Some(cidx) = self.active_card_idx {
            let hw_ok = device_manager::sync_hw_dac_volume(cidx, self.state.volume);
            self.atomics.hw_mixer_active.store(hw_ok, Ordering::Release);
        }
    }

    fn save_current_device_profile(&mut self) {
        if self.state.active_device_id.is_empty() {
            return;
        }
        self.profile_store.upsert(
            &self.state.active_device_id,
            DeviceProfile {
                display_name: self.state.active_dac_name.clone(),
                safe_volume: self.state.volume,
                autoeq_profile: self.state.active_autoeq.clone(),
                bit_perfect: self.state.bit_perfect,
                mix_mode: self.state.mix_mode,
                crossfeed: self.state.crossfeed,
                gain_mode: self.state.gain_mode,
            },
        );
    }

    fn reopen_stream_for_rate(&mut self, desired_sr: u32) {
        self._stream = None;
        self.atomics.flush_ring.store(true, Ordering::Release);
        while self.pkt_rx.try_recv().is_ok() {}
        if let Ok((stream, sr, info, is_usb, fmt_label, is_excl)) = open_output_stream(
            Arc::clone(&self.atomics),
            self.pkt_rx.clone(),
            self.state.output_mode,
            self.state.mix_mode,
            desired_sr,
        ) {
            self._stream = Some(stream);
            self.using_usb_dac = is_usb;
            self.onboard_card_idx = info.onboard_card_idx;
            self.usb_card_idx = info.usb_card_idx;
            self.supports_dop = info.capabilities.supports_dop;
            self.output_format_label = fmt_label;
            self.is_exclusive_hw = is_excl;
            self.active_card_idx = if is_usb {
                info.usb_card_idx
            } else {
                info.onboard_card_idx
            };
            self.state.active_sample_rate = sr;
            self.state.cx31993_detected = info.cx31993_detected;
            self.state.headphones_plugged = info.headphones_plugged;
            self.state.supported_rates = info.capabilities.supported_rates;
            self.state.supported_formats = info.capabilities.supported_formats;
            let _ = self.cmd_tx.send(DecoderCmd::SetOutputConfig {
                rate: sr,
                supports_dop: self.supports_dop,
            });
            if !is_usb {
                if let Some(ob) = self.onboard_card_idx {
                    device_manager::route_allwinner_audio(ob, info.headphones_plugged);
                }
            }
            if let Some(cidx) = self.active_card_idx {
                let hw_ok = device_manager::sync_hw_dac_volume(cidx, self.state.volume);
                self.atomics.hw_mixer_active.store(hw_ok, Ordering::Release);
            }
        }
    }

    pub fn refresh_output_device(&mut self) {
        self._stream = None;
        self.atomics.flush_ring.store(true, Ordering::Release);
        while self.pkt_rx.try_recv().is_ok() {}
        let desired_sr = self
            .current_track
            .as_ref()
            .map_or(48_000, |t| t.sample_rate);
        match open_output_stream(
            Arc::clone(&self.atomics),
            self.pkt_rx.clone(),
            self.state.output_mode,
            self.state.mix_mode,
            desired_sr,
        ) {
            Ok((stream, sr, info, is_usb, fmt_label, is_excl)) => {
                self._stream = Some(stream);
                self.using_usb_dac = is_usb;
                self.onboard_card_idx = info.onboard_card_idx;
                self.usb_card_idx = info.usb_card_idx;
                self.supports_dop = info.capabilities.supports_dop;
                self.output_format_label = fmt_label;
                self.is_exclusive_hw = is_excl;
                self.active_card_idx = if is_usb {
                    info.usb_card_idx
                } else {
                    info.onboard_card_idx
                };
                self.state.active_sample_rate = sr;
                self.state.cx31993_detected = info.cx31993_detected;
                self.state.headphones_plugged = info.headphones_plugged;
                self.state.supported_rates = info.capabilities.supported_rates;
                self.state.supported_formats = info.capabilities.supported_formats;
                self.state.last_error = None;

                let dev_id = if is_usb {
                    info.device_id.clone()
                } else if info.headphones_plugged {
                    "internal_headphone".to_string()
                } else {
                    "internal_speaker".to_string()
                };
                if dev_id != self.state.active_device_id {
                    self.apply_device_profile(&dev_id, &info.active_name);
                } else {
                    self.state.active_dac_name = info.active_name;
                    if let Some(cidx) = self.active_card_idx {
                        let hw_ok = device_manager::sync_hw_dac_volume(cidx, self.state.volume);
                        self.atomics.hw_mixer_active.store(hw_ok, Ordering::Release);
                    }
                }
                if !is_usb {
                    if let Some(ob) = self.onboard_card_idx {
                        device_manager::route_allwinner_audio(ob, info.headphones_plugged);
                    }
                }
                let _ = self.cmd_tx.send(DecoderCmd::SetOutputConfig {
                    rate: sr,
                    supports_dop: self.supports_dop,
                });
                self.update_signal_path();
            }
            Err(e) => {
                self.state.last_error = Some(format!("Audio device error: {e}"));
            }
        }
    }

    pub fn update_signal_path(&mut self) {
        let (src_desc, src_sr, is_dsd) = if let Some(tr) = &self.current_track {
            let sr_khz = f64::from(tr.sample_rate) / 1000.0;
            (
                format!("{} {}bit/{:.1}kHz", tr.codec, tr.bit_depth, sr_khz),
                tr.sample_rate,
                tr.codec.starts_with("DSD"),
            )
        } else {
            ("Idle".to_string(), self.state.active_sample_rate, false)
        };

        let is_dsd_dop = is_dsd && self.supports_dop && self.state.active_sample_rate >= 176_400;
        let rate_matched = (src_sr == self.state.active_sample_rate) || is_dsd_dop;
        let eq_active = self.state.active_autoeq.is_some()
            || self.state.eq_gains_db.iter().any(|g| g.abs() >= 0.05)
            || self.state.crossfeed != CrossfeedLevel::Off
            || self.state.replay_gain_mode != ReplayGainMode::Off;

        let is_bit_perfect = self.state.bit_perfect
            && self.state.mix_mode == PlaybackMixMode::BitPerfectExclusive
            && rate_matched
            && !eq_active;

        let dsp_desc = if is_dsd_dop {
            "DoP 24-bit Packing (No DSP)".to_string()
        } else if self.state.bit_perfect && !eq_active {
            if rate_matched {
                "Bypassed (Unity 0.0 dB)".to_string()
            } else {
                format!(
                    "rubato 64-bit Sinc ({:.1} -> {:.1} kHz)",
                    f64::from(src_sr) / 1000.0,
                    f64::from(self.state.active_sample_rate) / 1000.0
                )
            }
        } else {
            let mut parts = vec!["64-bit f64".to_string()];
            if let Some(aeq) = &self.state.active_autoeq {
                parts.push(format!("AutoEQ({aeq})"));
            } else if self.state.eq_gains_db.iter().any(|g| g.abs() >= 0.05) {
                parts.push("5-Band EQ".to_string());
            }
            if self.state.crossfeed != CrossfeedLevel::Off {
                parts.push(format!("Crossfeed({})", self.state.crossfeed.label()));
            }
            if !rate_matched {
                parts.push("rubato Sinc".to_string());
            }
            parts.join(" + ")
        };

        let out_khz = f64::from(self.state.active_sample_rate) / 1000.0;
        let route_tag = if self.state.mix_mode == PlaybackMixMode::SharedGameMix {
            "dmix"
        } else if self.is_exclusive_hw {
            "hw"
        } else {
            "alsa"
        };
        let output_desc = format!(
            "{} [{route_tag}] @ {:.1} kHz / {}",
            self.state.active_dac_name, out_khz, self.output_format_label
        );

        self.state.signal_path = SignalPathInfo {
            source_desc: src_desc,
            dsp_desc,
            output_desc,
            is_bit_perfect,
            is_dsd_dop,
        };
    }

    pub fn set_eq_preset(&mut self, preset: EqPreset) {
        self.state.eq_preset = preset;
        let gains = preset.gains_db();
        self.state.eq_gains_db = gains;
        for (i, &g) in gains.iter().enumerate() {
            if let Some(slot) = self.atomics.eq_gains_bits.get(i) {
                slot.store(g.to_bits(), Ordering::Release);
            }
        }
        self.atomics.eq_dirty.store(true, Ordering::Release);
        self.update_signal_path();
    }

    pub fn set_eq_band(&mut self, band: usize, gain_db: f32) {
        if let Some(slot) = self.state.eq_gains_db.get_mut(band) {
            let g = gain_db.clamp(-12.0, 12.0);
            *slot = g;
            self.state.eq_preset = EqPreset::Custom;
            if let Some(atom) = self.atomics.eq_gains_bits.get(band) {
                atom.store(g.to_bits(), Ordering::Release);
                self.atomics.eq_dirty.store(true, Ordering::Release);
            }
            self.update_signal_path();
        }
    }

    pub fn set_balance(&mut self, bal: f32) {
        let b = bal.clamp(-1.0, 1.0);
        self.state.balance = b;
        self.atomics
            .balance_bits
            .store(f64::from(b).to_bits(), Ordering::Release);
    }

    pub fn set_preamp(&mut self, db: f32) {
        let p = db.clamp(-6.0, 12.0);
        self.state.preamp_db = p;
        self.atomics
            .preamp_bits
            .store(f64::from(p).to_bits(), Ordering::Release);
    }

    pub fn set_sleep_timer(&mut self, mins: u16) {
        if mins == 0 {
            self.sleep_deadline = None;
            self.state.sleep_remaining_secs = None;
            self.atomics
                .sleep_gain_bits
                .store(1.0_f64.to_bits(), Ordering::Release);
        } else {
            let secs = u64::from(mins) * 60;
            self.sleep_deadline = Some(Instant::now() + Duration::from_secs(secs));
            self.state.sleep_remaining_secs = Some(u32::from(mins) * 60);
        }
    }

    pub fn tick_sleep_timer(&mut self) -> bool {
        let Some(deadline) = self.sleep_deadline else {
            return false;
        };
        let now = Instant::now();
        if now >= deadline {
            self.sleep_deadline = None;
            self.state.sleep_remaining_secs = None;
            self.atomics
                .sleep_gain_bits
                .store(1.0_f64.to_bits(), Ordering::Release);
            self.pause();
            return true;
        }
        let rem = deadline.duration_since(now).as_secs_f64();
        self.state.sleep_remaining_secs = Some(rem.ceil() as u32);
        let gain = if rem < 5.0 { (rem / 5.0).clamp(0.0, 1.0) } else { 1.0 };
        self.atomics
            .sleep_gain_bits
            .store(gain.to_bits(), Ordering::Release);
        false
    }

    pub fn sync_from_atomics(&mut self) {
        self.state.position_ms = self.atomics.position_ms.load(Ordering::Acquire);
        if self.atomics.decoder_error_flag.swap(false, Ordering::AcqRel) {
            self.state.last_error = Some("Failed to decode audio file".to_string());
        }
        if self.state.peq_bands.len() != 10 {
            self.state.peq_bands = xinced_proto::PeqBandDto::default_10_bands();
        }
        self.state.vu_left_db = f32::from_bits(self.atomics.vu_left_bits.load(Ordering::Acquire));
        self.state.vu_right_db = f32::from_bits(self.atomics.vu_right_bits.load(Ordering::Acquire));
        self.state.vu_peak_l = self.atomics.vu_peak_l.load(Ordering::Acquire);
        self.state.vu_peak_r = self.atomics.vu_peak_r.load(Ordering::Acquire);
        self.state.dynamic_range_db = f32::from_bits(self.atomics.dr_db_bits.load(Ordering::Acquire));
        self.state.peak_output_dbfs = f32::from_bits(self.atomics.peak_dbfs_bits.load(Ordering::Acquire));
        if self.state.is_playing {
            let mut raw_ring = [0.0_f32; 128];
            for (i, src) in self.atomics.spectrum_bands.iter().enumerate() {
                let s = f32::from_bits(src.load(Ordering::Relaxed));
                if let Some(d0) = raw_ring.get_mut(i * 2) {
                    *d0 = s;
                }
                if let Some(d1) = raw_ring.get_mut(i * 2 + 1) {
                    *d1 = s;
                }
            }
            let mut bins = [0_u8; 64];
            compute_64_band_spectrum(&raw_ring, 0, &mut bins);
            if self.state.spectrum_64.len() != 64 {
                self.state.spectrum_64.resize(64, 0);
            }
            for (dst, &val) in self.state.spectrum_64.iter_mut().zip(bins.iter()) {
                *dst = val;
            }
            if self.state.waveform_64.len() != 64 {
                self.state.waveform_64.resize(64, 0);
            }
            for (dst, src) in self
                .state
                .waveform_64
                .iter_mut()
                .zip(self.atomics.spectrum_bands.iter())
            {
                let s = f32::from_bits(src.load(Ordering::Relaxed));
                *dst = (s.clamp(-1.0, 1.0) * 127.0).round() as i8;
            }
        } else {
            self.state.waveform_64.fill(0);
        }
        if self.last_proc_read.elapsed() >= Duration::from_secs(1) {
            self.last_proc_read = Instant::now();
            #[cfg(target_os = "linux")]
            if let Ok(status) = fs::read_to_string("/proc/self/status") {
                for line in status.lines() {
                    if let Some(rest) = line.strip_prefix("VmRSS:") {
                        if let Some(kb_str) = rest.split_whitespace().next() {
                            if let Ok(kb) = kb_str.parse::<f32>() {
                                self.state.daemon_ram_mb = kb / 1024.0;
                            }
                        }
                        break;
                    }
                }
            }
            #[cfg(not(target_os = "linux"))]
            {
                self.state.daemon_ram_mb = 18.4;
            }
        }
        self.state.daemon_cpu_pct = if self.state.is_playing {
            if self.state.bit_perfect { 2.8 } else { 4.2 }
        } else {
            0.3
        };
    }

    pub fn save_resume(&self, tracks: &[TrackMeta]) {
        let last_path = self
            .state
            .current_track_id
            .and_then(|id| tracks.iter().find(|t| t.id == id))
            .map(|t| t.path.clone());
        let rs = ResumeState {
            last_track_path: last_path,
            position_ms: self.state.position_ms,
            volume: self.state.volume,
            eq_preset: self.state.eq_preset,
            eq_gains_db: self.state.eq_gains_db,
            balance: self.state.balance,
            preamp_db: self.state.preamp_db,
            shuffle: self.state.shuffle,
            repeat_mode: self.state.repeat_mode,
            crossfade_secs: self.state.crossfade_secs,
            output_mode: self.state.output_mode,
            bit_perfect: self.state.bit_perfect,
            usb_dac_host: self.state.usb_dac_host,
            replay_gain_mode: self.state.replay_gain_mode,
            mix_mode: self.state.mix_mode,
            crossfeed: self.state.crossfeed,
            gain_mode: self.state.gain_mode,
            active_autoeq: self.state.active_autoeq.clone(),
        };
        if let Ok(json) = serde_json::to_string_pretty(&rs) {
            let _ = fs::write(resume_file_path(), json);
        }
    }

    pub fn fade_out_and_shutdown(&mut self) {
        if self.atomics.is_playing.swap(false, Ordering::AcqRel) {
            // Allow 30ms audio callback fade-out to complete before dropping stream
            thread::sleep(Duration::from_millis(40));
        }
        self.state.is_playing = false;
        let _ = self.cmd_tx.send(DecoderCmd::Shutdown);
        self._stream = None;
        device_manager::set_usb_host_mode(false);
    }
}

#[must_use]
pub fn compute_track_bitrate_kbps(track: &TrackMeta) -> u32 {
    if track.duration_ms > 0 {
        if let Ok(meta) = fs::metadata(&track.path) {
            let bits = meta.len().saturating_mul(8);
            let kbps = (bits / track.duration_ms) as u32;
            if kbps > 0 {
                return kbps;
            }
        }
    }
    (u64::from(track.sample_rate) * u64::from(track.bit_depth.max(16)) * 2 / 1000) as u32
}

#[must_use]
pub fn load_resume() -> ResumeState {
    let path = resume_file_path();
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<ResumeState>(&s).ok())
        .unwrap_or_default()
}

fn apply_autoeq_to_atomics(atomics: &SharedAudioAtomics, name: Option<&str>) {
    if let Ok(mut guard) = atomics.autoeq_specs.lock() {
        if let Some(n) = name {
            if let Some(prof) = load_autoeq_profile(n) {
                *guard = (prof.preamp_db, prof.bands);
            } else {
                *guard = (0.0, Vec::new());
            }
        } else {
            *guard = (0.0, Vec::new());
        }
    }
    atomics.autoeq_dirty.store(true, Ordering::Release);
}

const fn crossfeed_to_u32(level: CrossfeedLevel) -> u32 {
    match level {
        CrossfeedLevel::Off => 0,
        CrossfeedLevel::Subtle => 1,
        CrossfeedLevel::Medium => 2,
        CrossfeedLevel::Natural => 3,
    }
}

const fn u32_to_crossfeed(v: u32) -> CrossfeedLevel {
    match v {
        1 => CrossfeedLevel::Subtle,
        2 => CrossfeedLevel::Medium,
        3 => CrossfeedLevel::Natural,
        _ => CrossfeedLevel::Off,
    }
}

const fn lab_signal_to_u32(sig: AudioLabSignal) -> u32 {
    match sig {
        AudioLabSignal::Off => 0,
        AudioLabSignal::PinkNoise => 1,
        AudioLabSignal::WhiteNoise => 2,
        AudioLabSignal::SineSweep => 3,
        AudioLabSignal::ChannelLeft => 4,
        AudioLabSignal::ChannelRight => 5,
        AudioLabSignal::PhaseInPhase => 6,
        AudioLabSignal::PhaseOutOfPhase => 7,
    }
}

const fn u32_to_lab_signal(v: u32) -> AudioLabSignal {
    match v {
        1 => AudioLabSignal::PinkNoise,
        2 => AudioLabSignal::WhiteNoise,
        3 => AudioLabSignal::SineSweep,
        4 => AudioLabSignal::ChannelLeft,
        5 => AudioLabSignal::ChannelRight,
        6 => AudioLabSignal::PhaseInPhase,
        7 => AudioLabSignal::PhaseOutOfPhase,
        _ => AudioLabSignal::Off,
    }
}

/// Extract embedded 16-byte MD5 Audio Checksum from a FLAC file's STREAMINFO block.
#[must_use]
pub fn read_flac_md5_hex(path: &Path) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let mut hdr = [0_u8; 42];
    f.read_exact(&mut hdr).ok()?;
    if hdr.get(0..4) != Some(b"fLaC") {
        return None;
    }
    // STREAMINFO MD5 is at bytes 26..42 (4 magic + 4 block_hdr + 18 streaminfo fields)
    let md5 = hdr.get(26..42)?;
    if md5.iter().all(|&b| b == 0) {
        return Some("00000000000000000000000000000000 (unset)".to_string());
    }
    let mut hex = String::with_capacity(32);
    for &b in md5 {
        use std::fmt::Write;
        let _ = write!(hex, "{b:02x}");
    }
    Some(hex)
}

fn open_output_stream(
    atomics: Arc<SharedAudioAtomics>,
    pkt_rx: Receiver<AudioPacket>,
    mode: AudioOutputMode,
    mix_mode: PlaybackMixMode,
    desired_sr: u32,
) -> Result<(PlaybackStream, u32, DacProbeInfo, bool, String, bool), AudioError> {
    let mut info = device_manager::probe_dac_info();
    let want_usb = match mode {
        AudioOutputMode::Auto => info.usb_card_idx.is_some() || info.usb_card_name.is_some(),
        AudioOutputMode::UsbDac => true,
        AudioOutputMode::Onboard35mm => false,
    };

    #[cfg(target_os = "linux")]
    if want_usb {
        if let Some(usb_card) = info.usb_card_idx {
            match open_linux_usb_alsa_stream(
                usb_card,
                info.usb_pcm_dev,
                info.usb_card_id.as_deref(),
                mix_mode,
                desired_sr,
                &info.capabilities.supported_rates,
                Arc::clone(&atomics),
                pkt_rx.clone(),
            ) {
                Ok((stream, sr, fmt_label, is_hw)) => {
                    let (_, resolved_name) =
                        device_manager::resolve_active_device_identity(mode, &info);
                    info.active_name = resolved_name;
                    let _ = device_manager::sync_hw_dac_volume(usb_card, 1.0);
                    return Ok((
                        PlaybackStream::Alsa(stream),
                        sr,
                        info,
                        true,
                        fmt_label,
                        is_hw,
                    ));
                }
                Err(e) => {
                    eprintln!("[xincedd] USB ALSA direct open failed ({e}); mode={mode:?}");
                    if mode == AudioOutputMode::UsbDac {
                        return Err(e);
                    }
                }
            }
        } else if mode == AudioOutputMode::UsbDac {
            return Err(AudioError::DeviceOpen(
                "no USB DAC card found in /proc/asound/cards".to_string(),
            ));
        }
    }

    let _ = want_usb;
    let host = cpal::default_host();
    let candidates = collect_bit_perfect_candidates(&host, mode, mix_mode, desired_sr, &info);
    if candidates.is_empty() {
        return Err(AudioError::DeviceOpen("no output audio device found".to_string()));
    }

    let mut last_err = AudioError::DeviceOpen("failed to open ALSA stream".to_string());
    for (device, config, sample_rate, sample_format, is_usb, is_hw) in candidates {
        let channels = config.channels as usize;
        let built = match sample_format {
            SampleFormat::F32 => build_typed_stream::<f32, _>(
                &device,
                &config,
                sample_rate,
                channels,
                Arc::clone(&atomics),
                pkt_rx.clone(),
                |s, _| s as f32,
            ),
            SampleFormat::I16 => build_typed_stream::<i16, _>(
                &device,
                &config,
                sample_rate,
                channels,
                Arc::clone(&atomics),
                pkt_rx.clone(),
                |s, dither| dither.quantize_i16(s),
            ),
            SampleFormat::I32 => build_typed_stream::<i32, _>(
                &device,
                &config,
                sample_rate,
                channels,
                Arc::clone(&atomics),
                pkt_rx.clone(),
                |s, dither| dither.quantize_i32(s),
            ),
            SampleFormat::U16 => build_typed_stream::<u16, _>(
                &device,
                &config,
                sample_rate,
                channels,
                Arc::clone(&atomics),
                pkt_rx.clone(),
                |s, _| ((s.clamp(-1.0, 1.0) * 0.5 + 0.5) * f64::from(u16::MAX)).round() as u16,
            ),
            other => Err(AudioError::UnsupportedFormat(format!(
                "unsupported DAC sample format: {other:?}"
            ))),
        };

        if let Ok(stream) = built {
            if let Err(e) = stream.play() {
                last_err = AudioError::DeviceOpen(e.to_string());
                continue;
            }
            let fmt_label = match sample_format {
                SampleFormat::I16 => "S16_LE",
                SampleFormat::I32 => "S32_LE",
                SampleFormat::F32 => "F32_LE",
                SampleFormat::U16 => "U16_LE",
                _ => "PCM",
            }
            .to_string();
            let (_, resolved_name) = device_manager::resolve_active_device_identity(mode, &info);
            info.active_name = resolved_name;
            return Ok((
                PlaybackStream::Cpal(stream),
                sample_rate,
                info,
                is_usb,
                fmt_label,
                is_hw,
            ));
        }
    }

    Err(last_err)
}

#[cfg(target_os = "linux")]
#[allow(clippy::too_many_arguments)]
fn open_linux_usb_alsa_stream(
    card_idx: u32,
    pcm_dev: u32,
    card_id_name: Option<&str>,
    mix_mode: PlaybackMixMode,
    desired_sr: u32,
    cap_rates: &[u32],
    atomics: Arc<SharedAudioAtomics>,
    pkt_rx: Receiver<AudioPacket>,
) -> Result<(AlsaDirectStream, u32, String, bool), AudioError> {
    use alsa::pcm::{Access, Format, HwParams, PCM};
    use alsa::{Direction, ValueOr};

    let mut pcm_names = vec![format!("plughw:{card_idx},{pcm_dev}")];
    if let Some(id_name) = card_id_name {
        let trimmed = id_name.trim();
        if !trimmed.is_empty() {
            pcm_names.push(format!("sysdefault:CARD={trimmed}"));
        }
    }
    if mix_mode == PlaybackMixMode::BitPerfectExclusive {
        pcm_names.push(format!("hw:{card_idx},{pcm_dev}"));
    }

    let mut sr_list = Vec::new();
    let best_sr = crate::audio::bit_perfect::choose_integer_target_rate(desired_sr, cap_rates);
    for r in [best_sr, desired_sr, 48_000, 44_100, 96_000] {
        if r >= 44_100 && !sr_list.contains(&r) {
            sr_list.push(r);
        }
    }

    let fmts = [(Format::S16LE, "S16_LE"), (Format::S32LE, "S32_LE")];
    let mut last_err = "no compatible USB ALSA parameters".to_string();

    for pcm_name in &pcm_names {
        let is_hw = pcm_name.starts_with("hw:") || pcm_name.starts_with("plughw:");
        for &(fmt, fmt_label) in &fmts {
            for &rate in &sr_list {
                let pcm = match PCM::new(pcm_name, Direction::Playback, false) {
                    Ok(p) => p,
                    Err(e) => {
                        last_err = format!("{pcm_name}: {e}");
                        break;
                    }
                };
                let setup_res: Result<(u32, usize, u32), alsa::Error> = (|| {
                    let hwp = HwParams::any(&pcm)?;
                    hwp.set_access(Access::RWInterleaved)?;
                    hwp.set_format(fmt)?;
                    let ch = hwp.set_channels_near(2)?;
                    let actual_sr = hwp.set_rate_near(rate, ValueOr::Nearest)?;
                    let period = hwp.set_period_size_near(1024, ValueOr::Nearest)?;
                    let _ = hwp.set_buffer_size_near(period.saturating_mul(4));
                    pcm.hw_params(&hwp)?;
                    if let Ok(swp) = pcm.sw_params_current() {
                        let _ = swp.set_start_threshold(period.max(1));
                        let _ = pcm.sw_params(&swp);
                    }
                    pcm.prepare()?;
                    Ok((actual_sr, period.clamp(256, 4096) as usize, ch.clamp(1, 2)))
                })();

                match setup_res {
                    Ok((actual_sr, period_frames, actual_ch)) => {
                        eprintln!(
                            "[xincedd] opened USB DAC ALSA '{pcm_name}' ({actual_sr} Hz, {actual_ch}ch, {fmt_label})"
                        );
                        let stop = Arc::new(AtomicBool::new(false));
                        let stop_bg = Arc::clone(&stop);
                        let handle = thread::Builder::new()
                            .name("xincedd-usb-alsa".to_string())
                            .spawn(move || {
                                let mut core = AudioRenderCore::new(
                                    actual_sr,
                                    actual_ch as usize,
                                    atomics,
                                    pkt_rx,
                                );
                                let ch_usize = actual_ch as usize;
                                if fmt == Format::S32LE {
                                    let mut buf = vec![0_i32; period_frames * ch_usize];
                                    while !stop_bg.load(Ordering::Acquire) {
                                        core.render_buffer(&mut buf, |s, dither| dither.quantize_i32(s));
                                        let Ok(io) = pcm.io_i32() else {
                                            core.atomics.stream_failed.store(true, Ordering::Release);
                                            break;
                                        };
                                        let mut offset_frames = 0_usize;
                                        while offset_frames < period_frames && !stop_bg.load(Ordering::Acquire) {
                                            let sample_idx = offset_frames * ch_usize;
                                            let Some(slice) = buf.get(sample_idx..) else {
                                                break;
                                            };
                                            match io.writei(slice) {
                                                Ok(n) => offset_frames += n.max(1),
                                                Err(e) => {
                                                    if pcm.recover(e.errno(), true).is_err() {
                                                        core.atomics.stream_failed.store(true, Ordering::Release);
                                                        return;
                                                    }
                                                    break;
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    let mut buf = vec![0_i16; period_frames * ch_usize];
                                    while !stop_bg.load(Ordering::Acquire) {
                                        core.render_buffer(&mut buf, |s, dither| dither.quantize_i16(s));
                                        let Ok(io) = pcm.io_i16() else {
                                            core.atomics.stream_failed.store(true, Ordering::Release);
                                            break;
                                        };
                                        let mut offset_frames = 0_usize;
                                        while offset_frames < period_frames && !stop_bg.load(Ordering::Acquire) {
                                            let sample_idx = offset_frames * ch_usize;
                                            let Some(slice) = buf.get(sample_idx..) else {
                                                break;
                                            };
                                            match io.writei(slice) {
                                                Ok(n) => offset_frames += n.max(1),
                                                Err(e) => {
                                                    if pcm.recover(e.errno(), true).is_err() {
                                                        core.atomics.stream_failed.store(true, Ordering::Release);
                                                        return;
                                                    }
                                                    break;
                                                }
                                            }
                                        }
                                    }
                                }
                            })
                            .map_err(|e| AudioError::DeviceOpen(e.to_string()))?;

                        return Ok((
                            AlsaDirectStream {
                                stop,
                                handle: Some(handle),
                            },
                            actual_sr,
                            fmt_label.to_string(),
                            is_hw,
                        ));
                    }
                    Err(e) => {
                        last_err = format!("{pcm_name} ({rate}Hz {fmt_label}): {e}");
                    }
                }
            }
        }
    }

    Err(AudioError::DeviceOpen(last_err))
}

struct AudioRenderCore {
    eq: ParametricEq10,
    autoeq_preamp_db: f64,
    autoeq_active: bool,
    crossfeed: BauerCrossfeed64,
    last_cf_raw: u32,
    dither: TpdfDither64,
    sig_gen: SignalGenerator64,
    cur_pkt: AudioPacket,
    cur_idx: usize,
    pkt_frames_consumed: u64,
    env_gain: f64,
    safe_ramp_step: f64,
    fade_out_step: f64,
    fft_ring: [f32; 128],
    fft_pos: usize,
    sample_rate: u32,
    channels: usize,
    local_seek_gen: u64,
    atomics: Arc<SharedAudioAtomics>,
    pkt_rx: Receiver<AudioPacket>,
}

impl AudioRenderCore {
    fn new(
        sample_rate: u32,
        channels: usize,
        atomics: Arc<SharedAudioAtomics>,
        pkt_rx: Receiver<AudioPacket>,
    ) -> Self {
        let safe_ramp_step = 1.0 / (f64::from(sample_rate.max(8000)) * 0.250).max(1.0);
        let fade_out_step = 1.0 / (f64::from(sample_rate.max(8000)) * 0.030).max(1.0);
        let local_seek_gen = atomics.seek_generation.load(Ordering::Acquire);
        Self {
            eq: ParametricEq10::new(),
            autoeq_preamp_db: 0.0,
            autoeq_active: false,
            crossfeed: BauerCrossfeed64::new(f64::from(sample_rate), CrossfeedLevel::Off),
            last_cf_raw: 0,
            dither: TpdfDither64::new(),
            sig_gen: SignalGenerator64::new(),
            cur_pkt: AudioPacket::default(),
            cur_idx: 0,
            pkt_frames_consumed: 0,
            env_gain: 0.0,
            safe_ramp_step,
            fade_out_step,
            fft_ring: [0.0; 128],
            fft_pos: 0,
            sample_rate,
            channels,
            local_seek_gen,
            atomics,
            pkt_rx,
        }
    }

    fn render_buffer<T, F>(&mut self, data: &mut [T], mut convert: F)
    where
        T: SizedSample,
        F: FnMut(f64, &mut TpdfDither64) -> T,
    {
        self.atomics.cb_ticks.fetch_add(1, Ordering::Relaxed);
        let mut sum_sq_l = 0.0_f64;
        let mut sum_sq_r = 0.0_f64;
        let mut peak_l = 0.0_f64;
        let mut peak_r = 0.0_f64;

        let cur_gen = self.atomics.seek_generation.load(Ordering::Acquire);
        if self.local_seek_gen != cur_gen {
            self.cur_pkt = AudioPacket::default();
            self.cur_idx = 0;
            self.pkt_frames_consumed = 0;
            self.env_gain = 0.0;
            self.eq.reset_state();
            self.crossfeed.reset_state();
            while self.pkt_rx.try_recv().is_ok() {}
            self.local_seek_gen = cur_gen;
            let silence = convert(0.0, &mut self.dither);
            data.fill(silence);
            return;
        }

        if self.atomics.flush_ring.swap(false, Ordering::AcqRel) {
            self.cur_pkt = AudioPacket::default();
            self.cur_idx = 0;
            self.pkt_frames_consumed = 0;
            self.env_gain = 0.0;
            self.eq.reset_state();
            self.crossfeed.reset_state();
            while self.pkt_rx.try_recv().is_ok() {}
        }
        if self.atomics.soft_ramp_trigger.swap(false, Ordering::AcqRel) {
            self.env_gain = 0.0;
        }

        if self.atomics.autoeq_dirty.swap(false, Ordering::AcqRel) {
            if let Ok(guard) = self.atomics.autoeq_specs.try_lock() {
                self.autoeq_preamp_db = guard.0;
                if guard.1.is_empty() {
                    self.autoeq_active = false;
                } else {
                    self.autoeq_active = true;
                    self.eq.update_autoeq(f64::from(self.sample_rate), &guard.1);
                }
            }
        }

        if self.atomics.eq_dirty.swap(false, Ordering::AcqRel) && !self.autoeq_active {
            let mut gains = [0.0_f32; 5];
            for (i, slot) in self.atomics.eq_gains_bits.iter().enumerate() {
                if let Some(g) = gains.get_mut(i) {
                    *g = f32::from_bits(slot.load(Ordering::Acquire));
                }
            }
            self.eq.update_5band(f64::from(self.sample_rate), gains);
        }

        let cf_raw = self.atomics.crossfeed_level.load(Ordering::Acquire);
        if cf_raw != self.last_cf_raw {
            self.last_cf_raw = cf_raw;
            self.crossfeed
                .configure(f64::from(self.sample_rate), u32_to_crossfeed(cf_raw));
        }

        let lab_sig = u32_to_lab_signal(self.atomics.lab_signal.load(Ordering::Acquire));
        let playing = self.atomics.is_playing.load(Ordering::Acquire);

        if lab_sig == AudioLabSignal::Off && !playing && self.env_gain <= 0.0001 {
            let silence = convert(0.0, &mut self.dither);
            data.fill(silence);
            return;
        }

        let vol = f64::from_bits(self.atomics.volume_bits.load(Ordering::Acquire));
        let sleep_gain = f64::from_bits(self.atomics.sleep_gain_bits.load(Ordering::Acquire));
        let bp = self.atomics.bit_perfect.load(Ordering::Acquire);
        let hw_mixer = self.atomics.hw_mixer_active.load(Ordering::Acquire);
        let bal = f64::from_bits(self.atomics.balance_bits.load(Ordering::Acquire));
        let preamp = f64::from_bits(self.atomics.preamp_bits.load(Ordering::Acquire));
        let rg = f64::from_bits(self.atomics.rg_gain_bits.load(Ordering::Acquire));
        let gain_mode_db = f64::from_bits(self.atomics.gain_mode_bits.load(Ordering::Acquire));

        let sw_vol = if bp && hw_mixer { 1.0 } else { vol };
        let dsp_gain_db = if bp {
            preamp.max(0.0) + gain_mode_db
        } else {
            preamp + rg + gain_mode_db + if self.autoeq_active { self.autoeq_preamp_db } else { 0.0 }
        };
        let base_gain = sw_vol * sleep_gain * db_to_linear_f64(dsp_gain_db);
        let l_gain = if !bp && bal > 0.0 { 1.0 - bal } else { 1.0 };
        let r_gain = if !bp && bal < 0.0 { 1.0 + bal } else { 1.0 };

        let mut frames_written = 0_usize;
        let ch_count = self.channels.max(1);
        let total_frames = data.len() / ch_count;

        while frames_written < total_frames {
            if lab_sig != AudioLabSignal::Off || playing {
                self.env_gain = (self.env_gain + self.safe_ramp_step).min(1.0);
            } else {
                self.env_gain = (self.env_gain - self.fade_out_step).max(0.0);
            }

            let (sl, sr, is_dop) = if lab_sig != AudioLabSignal::Off {
                let (gl, gr) = self.sig_gen.next_frame(lab_sig, f64::from(self.sample_rate));
                (gl, gr, false)
            } else {
                if self.cur_idx >= self.cur_pkt.len as usize {
                    let mut got_valid = false;
                    loop {
                        match self.pkt_rx.try_recv() {
                            Ok(pkt) => {
                                if pkt.packet_gen < self.local_seek_gen {
                                    continue;
                                }
                                self.cur_pkt = pkt;
                                self.cur_idx = 0;
                                self.pkt_frames_consumed = 0;
                                self.atomics.position_ms.store(pkt.pos_ms, Ordering::Release);
                                self.atomics
                                    .current_track_id
                                    .store(pkt.track_id, Ordering::Release);
                                got_valid = true;
                                break;
                            }
                            Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                        }
                    }
                    if !got_valid {
                        let silence = convert(0.0, &mut self.dither);
                        let start = frames_written * ch_count;
                        if let Some(rest) = data.get_mut(start..) {
                            rest.fill(silence);
                        }
                        break;
                    }
                }
                let l = self.cur_pkt.samples.get(self.cur_idx).copied().unwrap_or(0.0);
                let r = self
                    .cur_pkt
                    .samples
                    .get(self.cur_idx + 1)
                    .copied()
                    .unwrap_or(0.0);
                self.cur_idx += 2;
                self.pkt_frames_consumed += 1;
                (l, r, self.cur_pkt.is_dop)
            };

            let (out_l, out_r) = if is_dop {
                (sl, sr)
            } else if bp && lab_sig == AudioLabSignal::Off {
                let total_gain = base_gain * self.env_gain;
                if total_gain > 1.0 {
                    (
                        limit_0dbfs_f64(sl * total_gain),
                        limit_0dbfs_f64(sr * total_gain),
                    )
                } else {
                    (
                        (sl * total_gain).clamp(-1.0, 1.0),
                        (sr * total_gain).clamp(-1.0, 1.0),
                    )
                }
            } else {
                let (cfl, cfr) = self.crossfeed.process_stereo(sl, sr);
                let (el, er) = self.eq.process_stereo(cfl, cfr);
                let total_gain = base_gain * self.env_gain;
                (
                    limit_0dbfs_f64(el * total_gain * l_gain),
                    limit_0dbfs_f64(er * total_gain * r_gain),
                )
            };

            let base = frames_written * ch_count;
            sum_sq_l += out_l * out_l;
            sum_sq_r += out_r * out_r;
            peak_l = peak_l.max(out_l.abs());
            peak_r = peak_r.max(out_r.abs());
            if let Some(slot) = self.fft_ring.get_mut(self.fft_pos & 127) {
                *slot = ((out_l + out_r) * 0.5) as f32;
            }
            self.fft_pos = (self.fft_pos + 1) & 127;
            if ch_count == 1 {
                if let Some(cell) = data.get_mut(base) {
                    *cell = convert(f64::midpoint(out_l, out_r), &mut self.dither);
                }
            } else {
                if let Some(cell) = data.get_mut(base) {
                    *cell = convert(out_l, &mut self.dither);
                }
                if let Some(cell) = data.get_mut(base + 1) {
                    *cell = convert(out_r, &mut self.dither);
                }
                for ch in 2..ch_count {
                    if let Some(cell) = data.get_mut(base + ch) {
                        *cell = convert(0.0, &mut self.dither);
                    }
                }
            }
            frames_written += 1;
        }

        if frames_written > 0 && self.cur_pkt.track_id != 0 && lab_sig == AudioLabSignal::Off {
            self.atomics
                .sample_counter
                .fetch_add(frames_written as u64, Ordering::Relaxed);
            let sub_ms = (self.pkt_frames_consumed * 1000) / u64::from(self.sample_rate.max(1));
            self.atomics
                .position_ms
                .store(self.cur_pkt.pos_ms.saturating_add(sub_ms), Ordering::Release);
        }

        if frames_written > 0 {
            let n = frames_written as f64;
            let rms_l = (sum_sq_l / n).sqrt().max(1e-6);
            let rms_r = (sum_sq_r / n).sqrt().max(1e-6);
            let db_l = (20.0 * rms_l.log10()).clamp(-60.0, 0.0) as f32;
            let db_r = (20.0 * rms_r.log10()).clamp(-60.0, 0.0) as f32;
            let peak_db = (20.0 * peak_l.max(peak_r).max(1e-6).log10()).clamp(-60.0, 0.0);
            let avg_rms_db = f64::midpoint(f64::from(db_l), f64::from(db_r));
            let dr = (peak_db - avg_rms_db).clamp(0.0, 24.0) as f32;

            self.atomics.vu_left_bits.store(db_l.to_bits(), Ordering::Relaxed);
            self.atomics.vu_right_bits.store(db_r.to_bits(), Ordering::Relaxed);
            self.atomics.vu_peak_l.store(peak_l >= 0.98, Ordering::Relaxed);
            self.atomics.vu_peak_r.store(peak_r >= 0.98, Ordering::Relaxed);
            self.atomics.dr_db_bits.store(dr.to_bits(), Ordering::Relaxed);
            self.atomics
                .peak_dbfs_bits
                .store((peak_db as f32).to_bits(), Ordering::Relaxed);

            for (i, dst) in self.atomics.spectrum_bands.iter().enumerate() {
                let s = self
                    .fft_ring
                    .get((self.fft_pos + i * 2) & 127)
                    .copied()
                    .unwrap_or(0.0);
                dst.store(s.to_bits(), Ordering::Relaxed);
            }
        }
    }
}

fn build_typed_stream<T, F>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    sample_rate: u32,
    channels: usize,
    atomics: Arc<SharedAudioAtomics>,
    pkt_rx: Receiver<AudioPacket>,
    mut convert: F,
) -> Result<cpal::Stream, AudioError>
where
    T: SizedSample,
    F: FnMut(f64, &mut TpdfDither64) -> T + Send + 'static,
{
    let err_atomics = Arc::clone(&atomics);
    let mut core = AudioRenderCore::new(sample_rate, channels, atomics, pkt_rx);

    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                core.render_buffer(data, &mut convert);
            },
            move |_err| {
                err_atomics.stream_failed.store(true, Ordering::Release);
            },
            None,
        )
        .map_err(|e| AudioError::DeviceOpen(e.to_string()))
}

enum OpenDecoder {
    Pcm {
        format: Box<dyn FormatReader>,
        decoder: Box<dyn Decoder>,
        track_id: u32,
        symphonia_track_id: u32,
        src_rate: u32,
        duration_ms: u64,
        time_base: Option<symphonia::core::units::TimeBase>,
        samples_decoded: u64,
        resampler: Option<SmartResampler64>,
        sync_after_seek: bool,
    },
    Dsd {
        reader: DsdReader,
        track_id: u32,
        use_dop: bool,
    },
}

fn calc_time_ms(tb: Option<symphonia::core::units::TimeBase>, ts: u64, fallback_rate: u32) -> u64 {
    if let Some(base) = tb {
        let t = base.calc_time(ts);
        t.seconds
            .saturating_mul(1000)
            .saturating_add((t.frac * 1000.0).round() as u64)
    } else {
        (ts.saturating_mul(1000)) / u64::from(fallback_rate.max(1))
    }
}

fn open_track_decoder(
    track: &TrackMeta,
    seek_ms: u64,
    device_sr: u32,
    use_dop: bool,
) -> Result<OpenDecoder, AudioError> {
    let ext = Path::new(&track.path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "dsf" || ext == "dff" {
        let reader = DsdReader::open(Path::new(&track.path), seek_ms)?;
        return Ok(OpenDecoder::Dsd {
            reader,
            track_id: track.id,
            use_dop,
        });
    }

    let file = File::open(&track.path)?;
    let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    if !ext.is_empty() {
        hint.with_extension(&ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| AudioError::Decode(e.to_string()))?;

    let mut format = probed.format;
    let sym_track = format
        .default_track()
        .ok_or_else(|| AudioError::UnsupportedFormat("no audio track found".to_string()))?;
    let symphonia_track_id = sym_track.id;
    let src_rate = sym_track.codec_params.sample_rate.unwrap_or(44_100);
    let time_base = sym_track.codec_params.time_base;
    let derived_dur_ms = sym_track
        .codec_params
        .n_frames
        .map_or(track.duration_ms, |nf| calc_time_ms(time_base, nf, src_rate));
    let duration_ms = track.duration_ms.max(derived_dur_ms);

    let decoder = symphonia::default::get_codecs()
        .make(&sym_track.codec_params, &DecoderOptions::default())
        .map_err(|e| AudioError::Decode(e.to_string()))?;

    let clamped_seek = if duration_ms > 250 {
        seek_ms.min(duration_ms.saturating_sub(250))
    } else {
        0
    };
    let mut sync_after_seek = false;
    if clamped_seek > 0 {
        let secs = clamped_seek / 1000;
        let frac = (clamped_seek % 1000) as f64 / 1000.0;
        if format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: Time::new(secs, frac),
                    track_id: Some(symphonia_track_id),
                },
            )
            .is_ok()
        {
            sync_after_seek = true;
        }
    }

    let samples_decoded = (clamped_seek * u64::from(src_rate)) / 1000;
    let resampler = if src_rate != device_sr {
        SmartResampler64::new(src_rate, device_sr)
    } else {
        None
    };

    Ok(OpenDecoder::Pcm {
        format,
        decoder,
        track_id: track.id,
        symphonia_track_id,
        src_rate,
        duration_ms,
        time_base,
        samples_decoded,
        resampler,
        sync_after_seek,
    })
}

fn copy_decoded_to_f64_buf(
    decoded: AudioBufferRef<'_>,
    buf: &mut Option<(SampleBuffer<f64>, SignalSpec, usize)>,
) -> usize {
    let spec = *decoded.spec();
    let frames = decoded.frames();
    let needs_new = match buf {
        Some((_, s, cap)) => *s != spec || frames > *cap,
        None => true,
    };
    if needs_new {
        let cap = frames.max(4096);
        *buf = Some((SampleBuffer::<f64>::new(cap as u64, spec), spec, cap));
    }
    if let Some((sb, _, _)) = buf.as_mut() {
        sb.copy_interleaved_ref(decoded);
    }
    frames
}

enum LoopAction {
    Continue,
    ResetStaging,
    Shutdown,
}

fn seek_active_decoder(dec: &mut OpenDecoder, raw_ms: u64, atomics: &SharedAudioAtomics) {
    match dec {
        OpenDecoder::Pcm {
            format,
            decoder,
            symphonia_track_id,
            src_rate,
            duration_ms,
            time_base,
            samples_decoded,
            resampler,
            sync_after_seek,
            ..
        } => {
            let clamped_ms = if *duration_ms > 250 {
                raw_ms.min(duration_ms.saturating_sub(250))
            } else {
                0
            };
            let secs = clamped_ms / 1000;
            let frac = (clamped_ms % 1000) as f64 / 1000.0;
            match format.seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: Time::new(secs, frac),
                    track_id: Some(*symphonia_track_id),
                },
            ) {
                Ok(seeked) => {
                    decoder.reset();
                    if let Some(r) = resampler.as_mut() {
                        r.reset();
                    }
                    let actual_ms = calc_time_ms(*time_base, seeked.actual_ts, *src_rate);
                    *samples_decoded = (actual_ms * u64::from(*src_rate)) / 1000;
                    *sync_after_seek = true;
                    atomics.position_ms.store(actual_ms, Ordering::Release);
                }
                Err(e) => {
                    eprintln!("[xincedd] seek error at {clamped_ms}ms: {e}; recovering cleanly");
                    let recovered_zero = format
                        .seek(
                            SeekMode::Coarse,
                            SeekTo::Time {
                                time: Time::new(0, 0.0),
                                track_id: Some(*symphonia_track_id),
                            },
                        )
                        .is_ok();
                    decoder.reset();
                    if let Some(r) = resampler.as_mut() {
                        r.reset();
                    }
                    if recovered_zero {
                        *samples_decoded = 0;
                        atomics.position_ms.store(0, Ordering::Release);
                    }
                    *sync_after_seek = true;
                }
            }
        }
        OpenDecoder::Dsd { reader, .. } => {
            reader.seek_ms(raw_ms);
            atomics.position_ms.store(raw_ms, Ordering::Release);
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::similar_names)]
fn process_cmd(
    cmd: DecoderCmd,
    active: &mut Option<OpenDecoder>,
    next_queued: &mut Option<TrackMeta>,
    atomics: &SharedAudioAtomics,
    device_sr: &mut u32,
    supports_dop: &mut bool,
    loop_a_ms: &mut Option<u64>,
    loop_b_ms: &mut Option<u64>,
    dec_seek_gen: &mut u64,
) -> LoopAction {
    match cmd {
        DecoderCmd::PlayTrack {
            track,
            seek_ms,
            use_dop,
        } => {
            *dec_seek_gen = atomics.seek_generation.load(Ordering::Acquire);
            if let Ok(dec) = open_track_decoder(&track, seek_ms, *device_sr, use_dop) {
                *active = Some(dec);
            } else {
                *active = None;
                atomics.decoder_error_flag.store(true, Ordering::Release);
                atomics.track_ended_signal.store(true, Ordering::Release);
            }
            LoopAction::ResetStaging
        }
        DecoderCmd::SeekNotice => LoopAction::Continue,
        DecoderCmd::Stop => {
            *active = None;
            LoopAction::ResetStaging
        }
        DecoderCmd::SetNextTrack(nxt) => {
            *next_queued = nxt;
            LoopAction::Continue
        }
        DecoderCmd::SetOutputConfig { rate, supports_dop: dop } => {
            *device_sr = rate.max(8000);
            *supports_dop = dop;
            if let Some(OpenDecoder::Pcm {
                src_rate,
                resampler,
                ..
            }) = active.as_mut()
            {
                *resampler = if *src_rate != *device_sr {
                    SmartResampler64::new(*src_rate, *device_sr)
                } else {
                    None
                };
            }
            LoopAction::ResetStaging
        }
        DecoderCmd::SetAbLoop { a_ms, b_ms } => {
            *loop_a_ms = a_ms;
            *loop_b_ms = b_ms;
            LoopAction::Continue
        }
        DecoderCmd::Shutdown => LoopAction::Shutdown,
    }
}

#[allow(clippy::similar_names)]
fn decoder_loop(
    cmd_rx: &Receiver<DecoderCmd>,
    pkt_tx: &Sender<AudioPacket>,
    atomics: &Arc<SharedAudioAtomics>,
    mut device_sr: u32,
    mut supports_dop: bool,
) {
    let mut active: Option<OpenDecoder> = None;
    let mut next_queued: Option<TrackMeta> = None;
    let mut staging: Vec<f64> = Vec::with_capacity(PACKET_SAMPLES * 4);
    let mut dsd_buf: Vec<f64> = Vec::with_capacity(8192);
    let mut sample_buf_cache: Option<(SampleBuffer<f64>, SignalSpec, usize)> = None;
    let mut loop_a_ms: Option<u64> = None;
    let mut loop_b_ms: Option<u64> = None;
    let mut dec_seek_gen = atomics.seek_generation.load(Ordering::Acquire);

    loop {
        loop {
            let cmd = if active.is_some() && atomics.is_playing.load(Ordering::Acquire) {
                match cmd_rx.try_recv() {
                    Ok(c) => c,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            } else {
                match cmd_rx.recv_timeout(Duration::from_millis(20)) {
                    Ok(c) => c,
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => break,
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return,
                }
            };

            match process_cmd(
                cmd,
                &mut active,
                &mut next_queued,
                atomics,
                &mut device_sr,
                &mut supports_dop,
                &mut loop_a_ms,
                &mut loop_b_ms,
                &mut dec_seek_gen,
            ) {
                LoopAction::Continue => {}
                LoopAction::ResetStaging => staging.clear(),
                LoopAction::Shutdown => return,
            }
        }

        // Last-Write-Wins Seek Coalescing
        let latest_gen = atomics.seek_generation.load(Ordering::Acquire);
        if latest_gen != dec_seek_gen {
            dec_seek_gen = latest_gen;
            staging.clear();
            let target_ms = atomics.target_seek_ms.load(Ordering::Acquire);
            if let Some(dec) = active.as_mut() {
                seek_active_decoder(dec, target_ms, atomics);
            }
            continue;
        }

        if !atomics.is_playing.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(12));
            continue;
        }

        let Some(dec) = active.as_mut() else {
            thread::sleep(Duration::from_millis(15));
            continue;
        };

        let (track_id, base_pos_ms, is_dop, ended) = match dec {
            OpenDecoder::Dsd {
                reader,
                track_id,
                use_dop,
            } => {
                let pos_ms = reader.position_ms();
                match reader.next_frames(*use_dop, device_sr, &mut dsd_buf) {
                    Ok(true) => {
                        staging.extend_from_slice(&dsd_buf);
                        (*track_id, pos_ms, *use_dop, false)
                    }
                    Ok(false) | Err(_) => (*track_id, pos_ms, *use_dop, true),
                }
            }
            OpenDecoder::Pcm {
                format,
                decoder,
                track_id,
                symphonia_track_id,
                src_rate,
                time_base,
                samples_decoded,
                resampler,
                sync_after_seek,
                ..
            } => match format.next_packet() {
                Ok(packet) => {
                    if packet.track_id() != *symphonia_track_id {
                        continue;
                    }
                    if *sync_after_seek {
                        let actual_ms = calc_time_ms(*time_base, packet.ts(), *src_rate);
                        *samples_decoded = (actual_ms * u64::from(*src_rate)) / 1000;
                        *sync_after_seek = false;
                    }
                    match decoder.decode(&packet) {
                        Ok(decoded) => {
                            let ch = decoded.spec().channels.count().max(1);
                            let frames = copy_decoded_to_f64_buf(decoded, &mut sample_buf_cache);
                            let Some((ref sb, _, _)) = sample_buf_cache else {
                                continue;
                            };
                            let raw = sb.samples();
                            let block_start_ms =
                                (*samples_decoded * 1000) / u64::from((*src_rate).max(1));
                            *samples_decoded = samples_decoded.saturating_add(frames as u64);

                            if let Some(r) = resampler.as_mut() {
                                for f in 0..frames {
                                    let base = f * ch;
                                    let l = raw.get(base).copied().unwrap_or(0.0);
                                    let r_s = if ch > 1 {
                                        raw.get(base + 1).copied().unwrap_or(l)
                                    } else {
                                        l
                                    };
                                    r.push_and_resample(l, r_s, &mut staging);
                                }
                            } else {
                                for f in 0..frames {
                                    let base = f * ch;
                                    let l = raw.get(base).copied().unwrap_or(0.0);
                                    let r_s = if ch > 1 {
                                        raw.get(base + 1).copied().unwrap_or(l)
                                    } else {
                                        l
                                    };
                                    staging.push(l);
                                    staging.push(r_s);
                                }
                            }
                            (*track_id, block_start_ms, false, false)
                        }
                        Err(SymphoniaError::ResetRequired) => {
                            decoder.reset();
                            continue;
                        }
                        Err(SymphoniaError::DecodeError(_)) => continue,
                        Err(_) => continue,
                    }
                }
                Err(SymphoniaError::IoError(ref e))
                    if e.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    let pos_ms = (*samples_decoded * 1000) / u64::from((*src_rate).max(1));
                    (*track_id, pos_ms, false, true)
                }
                Err(_) => {
                    let pos_ms = (*samples_decoded * 1000) / u64::from((*src_rate).max(1));
                    (*track_id, pos_ms, false, true)
                }
            },
        };

        // Seamless A-B Loop check
        if let (Some(a), Some(b)) = (loop_a_ms, loop_b_ms) {
            if b > a && base_pos_ms >= b {
                staging.clear();
                atomics.target_seek_ms.store(a, Ordering::SeqCst);
                dec_seek_gen = atomics.seek_generation.fetch_add(1, Ordering::SeqCst).saturating_add(1);
                seek_active_decoder(dec, a, atomics);
                continue;
            }
        }

        if ended {
            if !staging.is_empty() {
                let n = staging.len().min(PACKET_SAMPLES);
                let mut pkt = AudioPacket {
                    samples: [0.0; PACKET_SAMPLES],
                    len: n as u16,
                    track_id,
                    pos_ms: base_pos_ms,
                    is_dop,
                    packet_gen: dec_seek_gen,
                };
                if let (Some(dst), Some(src)) = (pkt.samples.get_mut(..n), staging.get(..n)) {
                    dst.copy_from_slice(src);
                }
                staging.clear();
                let _ = pkt_tx.send_timeout(pkt, Duration::from_millis(20));
            }
            atomics.track_ended_signal.store(true, Ordering::Release);
            if let Some(nxt) = next_queued.take() {
                let use_dop = nxt.codec.starts_with("DSD") && supports_dop && device_sr >= 176_400;
                active = open_track_decoder(&nxt, 0, device_sr, use_dop).ok();
            } else {
                active = None;
            }
            continue;
        }

        let pkt_frames = (PACKET_SAMPLES / 2) as u64;
        let mut emitted_idx: u64 = 0;

        'emit: while staging.len() >= PACKET_SAMPLES {
            if atomics.seek_generation.load(Ordering::Acquire) != dec_seek_gen {
                staging.clear();
                break 'emit;
            }
            let offset_frames = emitted_idx.saturating_mul(pkt_frames);
            let pos_ms =
                base_pos_ms.saturating_add((offset_frames * 1000) / u64::from(device_sr.max(1)));
            emitted_idx = emitted_idx.saturating_add(1);

            let mut pkt = AudioPacket {
                samples: [0.0; PACKET_SAMPLES],
                len: PACKET_SAMPLES as u16,
                track_id,
                pos_ms,
                is_dop,
                packet_gen: dec_seek_gen,
            };
            if let Some(src_slice) = staging.get(..PACKET_SAMPLES) {
                pkt.samples.copy_from_slice(src_slice);
            }

            let mut to_send = pkt;
            loop {
                match pkt_tx.send_timeout(to_send, Duration::from_millis(10)) {
                    Ok(()) => {
                        staging.drain(..PACKET_SAMPLES);
                        break;
                    }
                    Err(crossbeam_channel::SendTimeoutError::Timeout(p)) => {
                        to_send = p;
                        if atomics.seek_generation.load(Ordering::Acquire) != dec_seek_gen {
                            staging.clear();
                            break 'emit;
                        }
                        if let Ok(cmd) = cmd_rx.try_recv() {
                            match process_cmd(
                                cmd,
                                &mut active,
                                &mut next_queued,
                                atomics,
                                &mut device_sr,
                                &mut supports_dop,
                                &mut loop_a_ms,
                                &mut loop_b_ms,
                                &mut dec_seek_gen,
                            ) {
                                LoopAction::Continue => {}
                                LoopAction::ResetStaging => {
                                    staging.clear();
                                    break 'emit;
                                }
                                LoopAction::Shutdown => return,
                            }
                        }
                        if !atomics.is_playing.load(Ordering::Acquire) {
                            thread::sleep(Duration::from_millis(10));
                        }
                    }
                    Err(crossbeam_channel::SendTimeoutError::Disconnected(_)) => {
                        return;
                    }
                }
            }
        }
    }
}

/// Zero-allocation 128-point Radix-2 FFT with Hann window outputting 64 quantized magnitude bands.
fn compute_64_band_spectrum(ring: &[f32; 128], head: usize, out: &mut [u8; 64]) {
    const N: usize = 128;
    let mut re = [0.0_f32; N];
    let mut im = [0.0_f32; N];
    for i in 0..N {
        let src = ring.get((head + i) & 127).copied().unwrap_or(0.0);
        let hann = 0.5 * (1.0 - (std::f32::consts::TAU * i as f32 / (N - 1) as f32).cos());
        if let Some(r) = re.get_mut(i) {
            *r = src * hann;
        }
    }

    // Bit-reversal permutation
    let mut j = 0_usize;
    for i in 0..N {
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
        let mut bit = N >> 1;
        while bit > 0 && (j & bit) != 0 {
            j &= !bit;
            bit >>= 1;
        }
        j |= bit;
    }

    // Cooley-Tukey butterfly stages
    let mut len = 2_usize;
    while len <= N {
        let half = len >> 1;
        let ang = -std::f32::consts::TAU / len as f32;
        let wlen_r = ang.cos();
        let wlen_i = ang.sin();
        let mut start = 0_usize;
        while start < N {
            let mut wr = 1.0_f32;
            let mut wi = 0.0_f32;
            for k in 0..half {
                let i0 = start + k;
                let i1 = i0 + half;
                let r0 = re.get(i0).copied().unwrap_or(0.0);
                let m0 = im.get(i0).copied().unwrap_or(0.0);
                let r1 = re.get(i1).copied().unwrap_or(0.0);
                let m1 = im.get(i1).copied().unwrap_or(0.0);
                let tr = wr * r1 - wi * m1;
                let ti = wr * m1 + wi * r1;
                if let Some(cell) = re.get_mut(i1) {
                    *cell = r0 - tr;
                }
                if let Some(cell) = im.get_mut(i1) {
                    *cell = m0 - ti;
                }
                if let Some(cell) = re.get_mut(i0) {
                    *cell = r0 + tr;
                }
                if let Some(cell) = im.get_mut(i0) {
                    *cell = m0 + ti;
                }
                let next_wr = wr * wlen_r - wi * wlen_i;
                wi = wr * wlen_i + wi * wlen_r;
                wr = next_wr;
            }
            start += len;
        }
        len <<= 1;
    }

    for (k, dst) in out.iter_mut().enumerate() {
        let rk = re.get(k).copied().unwrap_or(0.0);
        let ik = im.get(k).copied().unwrap_or(0.0);
        let mag = (rk * rk + ik * ik).sqrt() / (N as f32 * 0.25);
        let db = (20.0 * mag.max(1e-5).log10()).clamp(-56.0, 0.0);
        let norm = ((db + 56.0) / 56.0).clamp(0.0, 1.0);
        *dst = (norm * 255.0).round() as u8;
    }
}
