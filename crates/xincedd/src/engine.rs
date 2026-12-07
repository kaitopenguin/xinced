use crate::dac::{self, DacProbeInfo};
use crate::dsp::{db_to_linear, limit_0dbfs, Biquad, FiveBandEq, TpdfDither};
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{SampleFormat, SizedSample};
use crossbeam_channel::{bounded, Receiver, Sender, TryRecvError};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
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
    AudioError, AudioOutputMode, DaemonState, EqPreset, RepeatMode, ReplayGainMode, TrackMeta,
};

const PACKET_SAMPLES: usize = 1024; // 512 stereo frames per packet

#[derive(Clone, Copy)]
pub struct AudioPacket {
    pub samples: [f32; PACKET_SAMPLES],
    pub len: u16,
    pub track_id: u32,
    pub pos_ms: u64,
}

impl Default for AudioPacket {
    fn default() -> Self {
        Self {
            samples: [0.0; PACKET_SAMPLES],
            len: 0,
            track_id: 0,
            pos_ms: 0,
        }
    }
}

pub enum DecoderCmd {
    PlayTrack {
        track: TrackMeta,
        seek_ms: u64,
    },
    SeekMs(u64),
    Stop,
    SetNextTrack(Option<TrackMeta>),
    SetOutputRate(u32),
    Shutdown,
}

pub struct SharedAudioAtomics {
    pub is_playing: AtomicBool,
    pub flush_ring: AtomicBool,
    pub bit_perfect: AtomicBool,
    pub hw_mixer_active: AtomicBool,
    pub current_track_id: AtomicU32,
    pub position_ms: AtomicU64,
    pub sample_counter: AtomicU64,
    pub cb_ticks: AtomicU64,
    pub stream_failed: AtomicBool,
    pub volume_bits: AtomicU32,
    pub sleep_gain_bits: AtomicU32,
    pub balance_bits: AtomicU32,
    pub preamp_bits: AtomicU32,
    pub rg_gain_bits: AtomicU32,
    pub eq_gains_bits: [AtomicU32; 5],
    pub eq_dirty: AtomicBool,
    pub track_ended_signal: AtomicBool,
    pub decoder_error_flag: AtomicBool,
}

impl SharedAudioAtomics {
    #[must_use]
    pub fn new() -> Self {
        Self {
            is_playing: AtomicBool::new(false),
            flush_ring: AtomicBool::new(false),
            bit_perfect: AtomicBool::new(false),
            hw_mixer_active: AtomicBool::new(false),
            current_track_id: AtomicU32::new(0),
            position_ms: AtomicU64::new(0),
            sample_counter: AtomicU64::new(0),
            cb_ticks: AtomicU64::new(0),
            stream_failed: AtomicBool::new(false),
            volume_bits: AtomicU32::new(1.0_f32.to_bits()),
            sleep_gain_bits: AtomicU32::new(1.0_f32.to_bits()),
            balance_bits: AtomicU32::new(0.0_f32.to_bits()),
            preamp_bits: AtomicU32::new(0.0_f32.to_bits()),
            rg_gain_bits: AtomicU32::new(0.0_f32.to_bits()),
            eq_gains_bits: [
                AtomicU32::new(0.0_f32.to_bits()),
                AtomicU32::new(0.0_f32.to_bits()),
                AtomicU32::new(0.0_f32.to_bits()),
                AtomicU32::new(0.0_f32.to_bits()),
                AtomicU32::new(0.0_f32.to_bits()),
            ],
            eq_dirty: AtomicBool::new(false),
            track_ended_signal: AtomicBool::new(false),
            decoder_error_flag: AtomicBool::new(false),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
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
    _stream: Option<cpal::Stream>,
    active_card_idx: Option<u32>,
    onboard_card_idx: Option<u32>,
    pub using_usb_dac: bool,
    pub usb_card_idx: Option<u32>,
    pub state: DaemonState,
    pub queue: Vec<u32>,
    pub sleep_deadline: Option<Instant>,
}

impl AudioEngine {
    pub fn new(resume: &ResumeState) -> Result<Self, AudioError> {
        let atomics = Arc::new(SharedAudioAtomics::new());
        let vol = if resume.volume <= 0.0 || resume.volume > 1.0 {
            0.85
        } else {
            resume.volume
        };
        atomics.volume_bits.store(vol.to_bits(), Ordering::Release);
        atomics
            .bit_perfect
            .store(resume.bit_perfect, Ordering::Release);
        atomics
            .balance_bits
            .store(resume.balance.to_bits(), Ordering::Release);
        atomics
            .preamp_bits
            .store(resume.preamp_db.to_bits(), Ordering::Release);
        for (i, &g) in resume.eq_gains_db.iter().enumerate() {
            if let Some(slot) = atomics.eq_gains_bits.get(i) {
                slot.store(g.to_bits(), Ordering::Release);
            }
        }
        atomics.eq_dirty.store(true, Ordering::Release);

        let usb_host_now = resume.usb_dac_host || dac::detect_usb_host_active();
        if resume.usb_dac_host {
            dac::set_usb_host_mode(true);
            thread::sleep(Duration::from_millis(120));
        }

        // 128 packets (~1.4s ring buffer) prevents underruns during game emulation
        let (pkt_tx, pkt_rx) = bounded::<AudioPacket>(128);
        let (cmd_tx, cmd_rx) = bounded::<DecoderCmd>(32);

        let (stream, device_sr, info, using_usb) = match start_cpal_stream(
            Arc::clone(&atomics),
            pkt_rx.clone(),
            resume.output_mode,
            resume.bit_perfect,
        ) {
            Ok((s, sr, info, is_usb)) => (Some(s), sr, info, is_usb),
            Err(e) => {
                eprintln!("[xincedd] warning: audio output unavailable ({e}), running headless");
                (None, 48000, DacProbeInfo::default(), false)
            }
        };

        let onboard_card_idx = info.onboard_card_idx;
        let usb_card_idx = info.usb_card_idx;
        let active_card_idx = if using_usb {
            info.usb_card_idx
        } else {
            info.onboard_card_idx
        };

        if !using_usb {
            if let Some(ob) = onboard_card_idx {
                dac::route_allwinner_audio(ob, info.headphones_plugged);
            }
        }
        let hw_vol_ok = active_card_idx.is_some_and(|cidx| dac::sync_hw_dac_volume(cidx, vol));
        atomics.hw_mixer_active.store(hw_vol_ok, Ordering::Release);

        let dec_atomics = Arc::clone(&atomics);
        thread::Builder::new()
            .name("xincedd-decoder".to_string())
            .spawn(move || decoder_loop(&cmd_rx, &pkt_tx, &dec_atomics, device_sr))
            .map_err(|e| AudioError::DeviceOpen(e.to_string()))?;

        let state = DaemonState {
            volume: vol,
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
            ..DaemonState::default()
        };

        Ok(Self {
            atomics,
            cmd_tx,
            pkt_rx,
            _stream: stream,
            active_card_idx,
            onboard_card_idx,
            using_usb_dac: using_usb,
            usb_card_idx,
            state,
            queue: Vec::new(),
            sleep_deadline: None,
        })
    }

    pub fn play_track(&mut self, track: &TrackMeta, next_track: Option<TrackMeta>, seek_ms: u64) {
        if !self.using_usb_dac {
            let hp = dac::detect_headphone_plugged();
            self.state.headphones_plugged = hp;
            if let Some(ob) = self.onboard_card_idx {
                dac::route_allwinner_audio(ob, hp);
                let hw_ok = dac::sync_hw_dac_volume(ob, self.state.volume);
                self.atomics.hw_mixer_active.store(hw_ok, Ordering::Release);
            }
        }
        self.state.current_track_id = Some(track.id);
        self.state.duration_ms = track.duration_ms;
        self.state.sample_rate = track.sample_rate;
        self.state.bit_depth = track.bit_depth;
        self.state.codec_name.clone_from(&track.codec);
        self.state.is_playing = true;
        self.state.is_paused = false;
        self.state.position_ms = seek_ms;
        self.state.last_error = None;

        let rg = match self.state.replay_gain_mode {
            ReplayGainMode::Off => 0.0,
            ReplayGainMode::Track => track
                .replaygain_track_db
                .or(track.replaygain_album_db)
                .unwrap_or(0.0)
                .clamp(-12.0, 6.0),
            ReplayGainMode::Album => track
                .replaygain_album_db
                .or(track.replaygain_track_db)
                .unwrap_or(0.0)
                .clamp(-12.0, 6.0),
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
        self.atomics.flush_ring.store(true, Ordering::Release);
        self.atomics.is_playing.store(true, Ordering::Release);

        let _ = self.cmd_tx.send(DecoderCmd::PlayTrack {
            track: track.clone(),
            seek_ms,
        });
        let _ = self.cmd_tx.send(DecoderCmd::SetNextTrack(next_track));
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
        let clamped = target_ms.min(self.state.duration_ms);
        self.state.position_ms = clamped;
        self.atomics.position_ms.store(clamped, Ordering::Release);
        self.atomics.flush_ring.store(true, Ordering::Release);
        let _ = self.cmd_tx.send(DecoderCmd::SeekMs(clamped));
    }

    pub fn set_volume(&mut self, vol: f32) {
        let v = vol.clamp(0.0, 1.0);
        self.state.volume = v;
        self.atomics
            .volume_bits
            .store(v.to_bits(), Ordering::Release);
        if let Some(cidx) = self.active_card_idx {
            let ok = dac::sync_hw_dac_volume(cidx, v);
            self.atomics.hw_mixer_active.store(ok, Ordering::Release);
        }
    }

    pub fn set_bit_perfect(&mut self, enabled: bool) {
        self.state.bit_perfect = enabled;
        self.atomics.bit_perfect.store(enabled, Ordering::Release);
        self.atomics.flush_ring.store(true, Ordering::Release);
        #[cfg(target_os = "linux")]
        self.refresh_output_device();
    }

    pub fn on_headphone_jack_changed(&mut self, plugged: bool) {
        self.state.headphones_plugged = plugged;
        if !self.using_usb_dac {
            if let Some(ob) = self.onboard_card_idx {
                dac::route_allwinner_audio(ob, plugged);
                let hw_ok = dac::sync_hw_dac_volume(ob, self.state.volume);
                self.atomics.hw_mixer_active.store(hw_ok, Ordering::Release);
            }
            self.state.active_dac_name = if plugged {
                "3.5mm Headphone".to_string()
            } else {
                "Brick Pro Speaker".to_string()
            };
        }
    }

    pub fn set_replay_gain_mode(&mut self, mode: ReplayGainMode, cur_track: Option<&TrackMeta>) {
        self.state.replay_gain_mode = mode;
        let rg = match (mode, cur_track) {
            (ReplayGainMode::Off, _) | (_, None) => 0.0,
            (ReplayGainMode::Track, Some(t)) => t
                .replaygain_track_db
                .or(t.replaygain_album_db)
                .unwrap_or(0.0)
                .clamp(-12.0, 6.0),
            (ReplayGainMode::Album, Some(t)) => t
                .replaygain_album_db
                .or(t.replaygain_track_db)
                .unwrap_or(0.0)
                .clamp(-12.0, 6.0),
        };
        self.atomics
            .rg_gain_bits
            .store(rg.to_bits(), Ordering::Release);
    }

    pub fn set_usb_dac_host(&mut self, enabled: bool) {
        self.state.usb_dac_host = enabled;
        dac::set_usb_host_mode(enabled);
        if enabled {
            thread::sleep(Duration::from_millis(220));
        }
        self.refresh_output_device();
    }

    pub fn set_output_mode(&mut self, mode: AudioOutputMode) {
        self.state.output_mode = mode;
        self.refresh_output_device();
    }

    pub fn refresh_output_device(&mut self) {
        self._stream = None;
        self.atomics.flush_ring.store(true, Ordering::Release);
        while self.pkt_rx.try_recv().is_ok() {}
        match start_cpal_stream(
            Arc::clone(&self.atomics),
            self.pkt_rx.clone(),
            self.state.output_mode,
            self.state.bit_perfect,
        ) {
            Ok((stream, sr, info, is_usb)) => {
                self._stream = Some(stream);
                self.using_usb_dac = is_usb;
                self.onboard_card_idx = info.onboard_card_idx;
                self.usb_card_idx = info.usb_card_idx;
                self.active_card_idx = if is_usb {
                    info.usb_card_idx
                } else {
                    info.onboard_card_idx
                };
                self.state.active_dac_name = info.active_name;
                self.state.active_sample_rate = sr;
                self.state.cx31993_detected = info.cx31993_detected;
                self.state.headphones_plugged = info.headphones_plugged;
                self.state.last_error = None;
                let _ = self.cmd_tx.send(DecoderCmd::SetOutputRate(sr));
                if !is_usb {
                    if let Some(ob) = self.onboard_card_idx {
                        dac::route_allwinner_audio(ob, info.headphones_plugged);
                    }
                }
                let hw_ok = self
                    .active_card_idx
                    .is_some_and(|cidx| dac::sync_hw_dac_volume(cidx, self.state.volume));
                self.atomics.hw_mixer_active.store(hw_ok, Ordering::Release);
            }
            Err(e) => {
                self.state.last_error = Some(format!("Audio device error: {e}"));
            }
        }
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
        }
    }

    pub fn set_balance(&mut self, bal: f32) {
        let b = bal.clamp(-1.0, 1.0);
        self.state.balance = b;
        self.atomics
            .balance_bits
            .store(b.to_bits(), Ordering::Release);
    }

    pub fn set_preamp(&mut self, db: f32) {
        let p = db.clamp(-6.0, 6.0);
        self.state.preamp_db = p;
        self.atomics
            .preamp_bits
            .store(p.to_bits(), Ordering::Release);
    }

    pub fn set_sleep_timer(&mut self, mins: u16) {
        if mins == 0 {
            self.sleep_deadline = None;
            self.state.sleep_remaining_secs = None;
            self.atomics
                .sleep_gain_bits
                .store(1.0_f32.to_bits(), Ordering::Release);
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
                .store(1.0_f32.to_bits(), Ordering::Release);
            self.pause();
            return true;
        }
        let rem = deadline.duration_since(now).as_secs_f32();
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
        };
        if let Ok(json) = serde_json::to_string_pretty(&rs) {
            let _ = fs::write(resume_file_path(), json);
        }
    }

    pub fn shutdown(&self) {
        let _ = self.cmd_tx.send(DecoderCmd::Shutdown);
        dac::set_usb_host_mode(false);
    }
}

#[must_use]
pub fn load_resume() -> ResumeState {
    let path = resume_file_path();
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<ResumeState>(&s).ok())
        .unwrap_or_default()
}

fn start_cpal_stream(
    atomics: Arc<SharedAudioAtomics>,
    pkt_rx: Receiver<AudioPacket>,
    mode: AudioOutputMode,
    clean_dac: bool,
) -> Result<(cpal::Stream, u32, DacProbeInfo, bool), AudioError> {
    let host = cpal::default_host();
    let mut info = dac::probe_dac_info();
    let candidates = dac::collect_output_candidates(&host, mode, clean_dac, &mut info);
    if candidates.is_empty() {
        return Err(AudioError::DeviceOpen(
            "no output audio device found".to_string(),
        ));
    }

    let mut last_err = AudioError::DeviceOpen("failed to open any ALSA output stream".to_string());
    for (device, config, sample_rate, sample_format, is_usb) in candidates {
        let channels = config.channels as usize;
        let built = match sample_format {
            SampleFormat::F32 => build_typed_stream::<f32, _>(
                &device,
                &config,
                sample_rate,
                channels,
                Arc::clone(&atomics),
                pkt_rx.clone(),
                |s, _| s,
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
                |s, _| (s.clamp(-1.0, 1.0) * (i32::MAX as f32)).round() as i32,
            ),
            SampleFormat::U16 => build_typed_stream::<u16, _>(
                &device,
                &config,
                sample_rate,
                channels,
                Arc::clone(&atomics),
                pkt_rx.clone(),
                |s, _| ((s.clamp(-1.0, 1.0) * 0.5 + 0.5) * f32::from(u16::MAX)).round() as u16,
            ),
            other => Err(AudioError::UnsupportedFormat(format!(
                "unsupported DAC sample format: {other:?}"
            ))),
        };

        match built {
            Ok(stream) => {
                if let Err(e) = stream.play() {
                    last_err = AudioError::DeviceOpen(e.to_string());
                    continue;
                }
                let dev_n = device.name().unwrap_or_default();
                eprintln!(
                    "[xincedd] opened ALSA device={dev_n:?} sr={sample_rate} fmt={sample_format:?} is_usb={is_usb}"
                );
                if is_usb {
                    if info.cx31993_detected {
                        info.active_name = "Conexant CX31993 USB DAC".to_string();
                    } else if let Some(n) = &info.usb_card_name {
                        info.active_name = n.clone();
                    }
                } else {
                    info.active_name = if info.headphones_plugged {
                        "3.5mm Headphone".to_string()
                    } else {
                        "Brick Pro Speaker".to_string()
                    };
                }
                return Ok((stream, sample_rate, info, is_usb));
            }
            Err(e) => {
                last_err = e;
            }
        }
    }

    Err(last_err)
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
    F: FnMut(f32, &mut TpdfDither) -> T + Send + 'static,
{
    let mut eq = FiveBandEq::new(f64::from(sample_rate));
    let mut dither = TpdfDither::new();
    let mut cur_pkt = AudioPacket::default();
    let mut cur_idx: usize = 0;
    let mut pkt_frames_consumed: u64 = 0;
    let mut env_gain: f32 = 0.0;
    let env_step: f32 = 1.0 / (f32::from(sample_rate.min(192_000) as u16) * 0.012).max(1.0); // 12ms anti-pop ramp (CX31993 / A133P safe)

    let cb_atomics = Arc::clone(&atomics);
    let err_atomics = Arc::clone(&atomics);

    // REAL-TIME AUDIO CALLBACK:
    // Strictly ZERO Mutex::lock(), ZERO heap allocations, ZERO println!, ZERO I/O.
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                cb_atomics.cb_ticks.fetch_add(1, Ordering::Relaxed);
                if atomics.flush_ring.swap(false, Ordering::AcqRel) {
                    cur_pkt = AudioPacket::default();
                    cur_idx = 0;
                    pkt_frames_consumed = 0;
                    env_gain = 0.0;
                    while pkt_rx.try_recv().is_ok() {}
                }

                if atomics.eq_dirty.swap(false, Ordering::AcqRel) {
                    let mut gains = [0.0_f32; 5];
                    for (i, slot) in atomics.eq_gains_bits.iter().enumerate() {
                        if let Some(g) = gains.get_mut(i) {
                            *g = f32::from_bits(slot.load(Ordering::Acquire));
                        }
                    }
                    eq.update(f64::from(sample_rate), gains);
                }

                let playing = atomics.is_playing.load(Ordering::Acquire);
                if !playing && env_gain <= 0.0001 {
                    let silence = convert(0.0, &mut dither);
                    data.fill(silence);
                    return;
                }

                let vol = f32::from_bits(atomics.volume_bits.load(Ordering::Acquire));
                let sleep_gain = f32::from_bits(atomics.sleep_gain_bits.load(Ordering::Acquire));
                let bp = atomics.bit_perfect.load(Ordering::Acquire);
                let hw_mixer = atomics.hw_mixer_active.load(Ordering::Acquire);
                let bal = f32::from_bits(atomics.balance_bits.load(Ordering::Acquire));
                let preamp = f32::from_bits(atomics.preamp_bits.load(Ordering::Acquire));
                let rg = f32::from_bits(atomics.rg_gain_bits.load(Ordering::Acquire));

                // Clean DAC / Bit-Perfect: unity gain 1.0 when hardware ALSA mixer controls volume,
                // bypassing EQ, Balance, Preamp, ReplayGain, and Soft Limiter.
                let base_gain = if bp {
                    if hw_mixer {
                        sleep_gain
                    } else {
                        vol * sleep_gain
                    }
                } else {
                    vol * sleep_gain * db_to_linear(preamp + rg)
                };
                let l_gain = if !bp && bal > 0.0 { 1.0 - bal } else { 1.0 };
                let r_gain = if !bp && bal < 0.0 { 1.0 + bal } else { 1.0 };

                let mut frames_written = 0_usize;
                let ch_count = channels.max(1);
                let total_frames = data.len() / ch_count;

                while frames_written < total_frames {
                    if playing {
                        env_gain = (env_gain + env_step).min(1.0);
                    } else {
                        env_gain = (env_gain - env_step).max(0.0);
                    }

                    if cur_idx >= cur_pkt.len as usize {
                        match pkt_rx.try_recv() {
                            Ok(pkt) => {
                                cur_pkt = pkt;
                                cur_idx = 0;
                                pkt_frames_consumed = 0;
                                atomics.position_ms.store(pkt.pos_ms, Ordering::Release);
                                atomics
                                    .current_track_id
                                    .store(pkt.track_id, Ordering::Release);
                            }
                            Err(TryRecvError::Empty | TryRecvError::Disconnected) => {
                                let silence = convert(0.0, &mut dither);
                                let start = frames_written * ch_count;
                                if let Some(rest) = data.get_mut(start..) {
                                    rest.fill(silence);
                                }
                                break;
                            }
                        }
                    }

                    let sl = cur_pkt.samples.get(cur_idx).copied().unwrap_or(0.0);
                    let sr = cur_pkt.samples.get(cur_idx + 1).copied().unwrap_or(0.0);
                    cur_idx += 2;
                    pkt_frames_consumed += 1;

                    let (out_l, out_r) = if bp {
                        let total_gain = base_gain * env_gain;
                        (
                            (sl * total_gain).clamp(-1.0, 1.0),
                            (sr * total_gain).clamp(-1.0, 1.0),
                        )
                    } else {
                        let (el, er) = eq.process_stereo(sl, sr);
                        let total_gain = base_gain * env_gain;
                        (
                            limit_0dbfs(el * total_gain * l_gain),
                            limit_0dbfs(er * total_gain * r_gain),
                        )
                    };

                    let base = frames_written * ch_count;
                    if ch_count == 1 {
                        if let Some(cell) = data.get_mut(base) {
                            *cell = convert(f32::midpoint(out_l, out_r), &mut dither);
                        }
                    } else {
                        if let Some(cell) = data.get_mut(base) {
                            *cell = convert(out_l, &mut dither);
                        }
                        if let Some(cell) = data.get_mut(base + 1) {
                            *cell = convert(out_r, &mut dither);
                        }
                        for ch in 2..ch_count {
                            if let Some(cell) = data.get_mut(base + ch) {
                                *cell = convert(0.0, &mut dither);
                            }
                        }
                    }
                    frames_written += 1;
                }

                if frames_written > 0 && cur_pkt.track_id != 0 {
                    atomics
                        .sample_counter
                        .fetch_add(frames_written as u64, Ordering::Relaxed);
                    let sub_ms = (pkt_frames_consumed * 1000) / u64::from(sample_rate.max(1));
                    atomics
                        .position_ms
                        .store(cur_pkt.pos_ms.saturating_add(sub_ms), Ordering::Release);
                }
            },
            move |_err| {
                err_atomics.stream_failed.store(true, Ordering::Release);
            },
            None,
        )
        .map_err(|e| AudioError::DeviceOpen(e.to_string()))
}

struct OpenDecoder {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    symphonia_track_id: u32,
    src_rate: u32,
    samples_decoded: u64,
    phase: f64,
    hist_l: [f32; 4],
    hist_r: [f32; 4],
    aa_filter: Biquad,
    aa_rate: u32,
}

fn open_track_decoder(track: &TrackMeta, seek_ms: u64) -> Result<OpenDecoder, AudioError> {
    let file = File::open(&track.path)?;
    let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    if let Some(ext) = Path::new(&track.path).extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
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
    let src_rate = sym_track.codec_params.sample_rate.unwrap_or(44100);

    let decoder = symphonia::default::get_codecs()
        .make(&sym_track.codec_params, &DecoderOptions::default())
        .map_err(|e| AudioError::Decode(e.to_string()))?;

    if seek_ms > 0 {
        let secs = seek_ms / 1000;
        let frac = (seek_ms % 1000) as f64 / 1000.0;
        let _ = format.seek(
            SeekMode::Accurate,
            SeekTo::Time {
                time: Time::new(secs, frac),
                track_id: Some(symphonia_track_id),
            },
        );
    }

    let samples_decoded = (seek_ms * u64::from(src_rate)) / 1000;

    let dec = OpenDecoder {
        format,
        decoder,
        track_id: track.id,
        symphonia_track_id,
        src_rate,
        samples_decoded,
        phase: 0.0,
        hist_l: [0.0; 4],
        hist_r: [0.0; 4],
        aa_filter: Biquad::identity(),
        aa_rate: 0,
    };
    Ok(dec)
}

/// 4-point Cubic Hermite (Catmull-Rom) interpolation for clean DAC resampling.
#[inline]
fn hermite4(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let c0 = y1;
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * t + c2) * t + c1) * t + c0
}

fn copy_decoded_to_buf(
    decoded: AudioBufferRef<'_>,
    buf: &mut Option<(SampleBuffer<f32>, SignalSpec, usize)>,
) -> usize {
    let spec = *decoded.spec();
    let frames = decoded.frames();
    let needs_new = match buf {
        Some((_, s, cap)) => *s != spec || frames > *cap,
        None => true,
    };
    if needs_new {
        let cap = frames.max(4096);
        *buf = Some((SampleBuffer::<f32>::new(cap as u64, spec), spec, cap));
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

fn process_cmd(
    cmd: DecoderCmd,
    active: &mut Option<OpenDecoder>,
    next_queued: &mut Option<TrackMeta>,
    atomics: &SharedAudioAtomics,
    device_sr: &mut u32,
) -> LoopAction {
    match cmd {
        DecoderCmd::PlayTrack { track, seek_ms } => {
            if let Ok(dec) = open_track_decoder(&track, seek_ms) {
                *active = Some(dec);
            } else {
                *active = None;
                atomics.decoder_error_flag.store(true, Ordering::Release);
                atomics.track_ended_signal.store(true, Ordering::Release);
            }
            LoopAction::ResetStaging
        }
        DecoderCmd::SeekMs(ms) => {
            if let Some(dec) = active.as_mut() {
                let secs = ms / 1000;
                let frac = (ms % 1000) as f64 / 1000.0;
                let _ = dec.format.seek(
                    SeekMode::Accurate,
                    SeekTo::Time {
                        time: Time::new(secs, frac),
                        track_id: Some(dec.symphonia_track_id),
                    },
                );
                dec.decoder.reset();
                dec.samples_decoded = (ms * u64::from(dec.src_rate)) / 1000;
                dec.phase = 0.0;
                dec.hist_l = [0.0; 4];
                dec.hist_r = [0.0; 4];
                dec.aa_rate = 0;
            }
            LoopAction::ResetStaging
        }
        DecoderCmd::Stop => {
            *active = None;
            LoopAction::ResetStaging
        }
        DecoderCmd::SetNextTrack(nxt) => {
            *next_queued = nxt;
            LoopAction::Continue
        }
        DecoderCmd::SetOutputRate(sr) => {
            *device_sr = sr.max(8000);
            LoopAction::ResetStaging
        }
        DecoderCmd::Shutdown => LoopAction::Shutdown,
    }
}

fn decoder_loop(
    cmd_rx: &Receiver<DecoderCmd>,
    pkt_tx: &Sender<AudioPacket>,
    atomics: &Arc<SharedAudioAtomics>,
    mut device_sr: u32,
) {
    let mut active: Option<OpenDecoder> = None;
    let mut next_queued: Option<TrackMeta> = None;
    let mut staging: Vec<f32> = Vec::with_capacity(PACKET_SAMPLES * 4);
    let mut sample_buf_cache: Option<(SampleBuffer<f32>, SignalSpec, usize)> = None;

    loop {
        loop {
            let cmd = if active.is_some() && atomics.is_playing.load(Ordering::Acquire) {
                match cmd_rx.try_recv() {
                    Ok(c) => c,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            } else {
                match cmd_rx.recv() {
                    Ok(c) => c,
                    Err(_) => return,
                }
            };

            match process_cmd(cmd, &mut active, &mut next_queued, atomics, &mut device_sr) {
                LoopAction::Continue => {}
                LoopAction::ResetStaging => staging.clear(),
                LoopAction::Shutdown => return,
            }
        }

        if !atomics.is_playing.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(12));
            continue;
        }

        let Some(dec) = active.as_mut() else {
            thread::sleep(Duration::from_millis(15));
            continue;
        };

        match dec.format.next_packet() {
            Ok(packet) => {
                if packet.track_id() != dec.symphonia_track_id {
                    continue;
                }
                if let Ok(decoded) = dec.decoder.decode(&packet) {
                    let ch = decoded.spec().channels.count().max(1);
                    let frames = copy_decoded_to_buf(decoded, &mut sample_buf_cache);
                    let Some((ref sb, _, _)) = sample_buf_cache else {
                        continue;
                    };
                    let raw = sb.samples();
                    let block_start_ms =
                        (dec.samples_decoded * 1000) / u64::from(dec.src_rate.max(1));
                    dec.samples_decoded = dec.samples_decoded.saturating_add(frames as u64);
                    let pre_staging_frames = staging.len() / 2;

                    if dec.src_rate == device_sr {
                        for f in 0..frames {
                            let base = f * ch;
                            let l = raw.get(base).copied().unwrap_or(0.0);
                            let r = if ch > 1 {
                                raw.get(base + 1).copied().unwrap_or(l)
                            } else {
                                l
                            };
                            staging.push(l);
                            staging.push(r);
                        }
                    } else if frames > 0 {
                        // Phase-exact 4-point Cubic Hermite Resampler + Butterworth Anti-Aliasing LPF
                        if dec.src_rate > device_sr && dec.aa_rate != device_sr {
                            let cutoff = f64::from(device_sr.max(8000)) * 0.43;
                            dec.aa_filter
                                .set_lowpass(f64::from(dec.src_rate), cutoff, 0.707);
                            dec.aa_rate = device_sr;
                        }
                        let use_aa = dec.src_rate > device_sr;
                        let step = f64::from(dec.src_rate) / f64::from(device_sr.max(8000));
                        let mut in_idx = 0_usize;

                        loop {
                            while dec.phase >= 1.0 && in_idx < frames {
                                let base = in_idx * ch;
                                let raw_l = raw.get(base).copied().unwrap_or(0.0);
                                let raw_r = if ch > 1 {
                                    raw.get(base + 1).copied().unwrap_or(raw_l)
                                } else {
                                    raw_l
                                };
                                let (nl, nr) = if use_aa {
                                    let (fl, fr) = dec
                                        .aa_filter
                                        .process_stereo(f64::from(raw_l), f64::from(raw_r));
                                    (fl as f32, fr as f32)
                                } else {
                                    (raw_l, raw_r)
                                };
                                dec.hist_l.rotate_left(1);
                                dec.hist_l[3] = nl;
                                dec.hist_r.rotate_left(1);
                                dec.hist_r[3] = nr;
                                in_idx += 1;
                                dec.phase -= 1.0;
                            }
                            if dec.phase >= 1.0 {
                                break;
                            }
                            let t = dec.phase as f32;
                            let out_l = hermite4(
                                dec.hist_l[0],
                                dec.hist_l[1],
                                dec.hist_l[2],
                                dec.hist_l[3],
                                t,
                            );
                            let out_r = hermite4(
                                dec.hist_r[0],
                                dec.hist_r[1],
                                dec.hist_r[2],
                                dec.hist_r[3],
                                t,
                            );
                            staging.push(out_l.clamp(-1.0, 1.0));
                            staging.push(out_r.clamp(-1.0, 1.0));
                            dec.phase += step;
                        }
                    }

                    let track_id = dec.track_id;
                    let pkt_frames = (PACKET_SAMPLES / 2) as u64;
                    let mut emitted_idx: u64 = 0;

                    'emit: while staging.len() >= PACKET_SAMPLES {
                        let offset_frames =
                            emitted_idx.saturating_mul(pkt_frames).saturating_sub(pre_staging_frames as u64);
                        let pos_ms = block_start_ms
                            .saturating_add((offset_frames * 1000) / u64::from(device_sr.max(1)));
                        emitted_idx = emitted_idx.saturating_add(1);
                        let mut pkt = AudioPacket {
                            samples: [0.0; PACKET_SAMPLES],
                            len: PACKET_SAMPLES as u16,
                            track_id,
                            pos_ms,
                        };
                        if let Some(src_slice) = staging.get(..PACKET_SAMPLES) {
                            pkt.samples.copy_from_slice(src_slice);
                        }

                        // Zero-drop send: only abort if an interrupting command arrives
                        let mut to_send = pkt;
                        loop {
                            match pkt_tx.send_timeout(to_send, Duration::from_millis(20)) {
                                Ok(()) => {
                                    staging.drain(..PACKET_SAMPLES);
                                    break;
                                }
                                Err(crossbeam_channel::SendTimeoutError::Timeout(p)) => {
                                    to_send = p;
                                    if let Ok(cmd) = cmd_rx.try_recv() {
                                        match process_cmd(
                                            cmd,
                                            &mut active,
                                            &mut next_queued,
                                            atomics,
                                            &mut device_sr,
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
                                        thread::sleep(Duration::from_millis(12));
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
            Err(SymphoniaError::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                if !staging.is_empty() {
                    let n = staging.len().min(PACKET_SAMPLES);
                    let mut pkt = AudioPacket {
                        samples: [0.0; PACKET_SAMPLES],
                        len: n as u16,
                        track_id: dec.track_id,
                        pos_ms: (dec.samples_decoded * 1000) / u64::from(dec.src_rate.max(1)),
                    };
                    if let (Some(dst), Some(src)) = (pkt.samples.get_mut(..n), staging.get(..n)) {
                        dst.copy_from_slice(src);
                    }
                    staging.clear();
                    let _ = pkt_tx.send_timeout(pkt, Duration::from_millis(100));
                }

                atomics.track_ended_signal.store(true, Ordering::Release);
                if let Some(nxt) = next_queued.take() {
                    active = open_track_decoder(&nxt, 0).ok();
                } else {
                    active = None;
                }
            }
            Err(_) => {
                atomics.track_ended_signal.store(true, Ordering::Release);
                active = None;
            }
        }
    }
}
