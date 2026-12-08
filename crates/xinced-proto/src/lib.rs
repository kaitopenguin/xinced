// Copyright (c) 2026 Lâm Hải Thắng. Licensed under the PolyForm Noncommercial License 1.0.0.

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use thiserror::Error;

pub const WINDOWS_IPC_ADDR: &str = "127.0.0.1:47391";
pub const UNIX_IPC_PATH: &str = "/tmp/xinced.sock";
const MAX_FRAME_LEN: usize = 16 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("failed to open audio device: {0}")]
    DeviceOpen(String),
    #[error("failed to decode audio file: {0}")]
    Decode(String),
    #[error("unsupported audio format: {0}")]
    UnsupportedFormat(String),
    #[error("I/O error in audio engine: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Error)]
pub enum LibraryError {
    #[error("library path not accessible: {0}")]
    PathUnavailable(String),
    #[error("failed to read/write library cache: {0}")]
    Cache(String),
    #[error("metadata parse error: {0}")]
    Metadata(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Error)]
pub enum LyricsError {
    #[error("lyrics file not found")]
    NotFound,
    #[error("invalid LRC syntax: {0}")]
    Parse(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Error)]
pub enum IpcError {
    #[error("connection failed: {0}")]
    Connection(String),
    #[error("serialization failed: {0}")]
    Codec(String),
    #[error("frame too large: {0} bytes")]
    FrameTooLarge(usize),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    #[must_use]
    pub const fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::All => "Repeat All",
            Self::One => "Repeat One",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum EqPreset {
    #[default]
    Flat,
    BassBoost,
    Vocal,
    VShape,
    IemNeutral,
    Custom,
}

impl EqPreset {
    pub const ALL: [Self; 5] = [
        Self::Flat,
        Self::BassBoost,
        Self::Vocal,
        Self::VShape,
        Self::IemNeutral,
    ];

    #[must_use]
    pub const fn gains_db(self) -> [f32; 5] {
        // Bands: 60Hz, 230Hz, 910Hz, 3.6kHz, 14kHz
        match self {
            Self::Flat | Self::Custom => [0.0, 0.0, 0.0, 0.0, 0.0],
            Self::BassBoost => [5.5, 3.0, 0.0, 0.5, 1.0],
            Self::Vocal => [-1.5, 0.5, 3.5, 3.0, 1.0],
            Self::VShape => [4.5, 1.0, -2.0, 2.5, 4.0],
            Self::IemNeutral => [1.5, -1.0, 0.5, 1.5, 2.0],
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat",
            Self::BassBoost => "Bass Boost",
            Self::Vocal => "Vocal",
            Self::VShape => "V-Shape",
            Self::IemNeutral => "IEM Neutral",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AudioOutputMode {
    #[default]
    Auto,
    UsbDac,
    Onboard35mm,
}

impl AudioOutputMode {
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::UsbDac,
            Self::UsbDac => Self::Onboard35mm,
            Self::Onboard35mm => Self::Auto,
        }
    }

    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Auto => Self::Onboard35mm,
            Self::UsbDac => Self::Auto,
            Self::Onboard35mm => Self::UsbDac,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (USB DAC First)",
            Self::UsbDac => "USB DAC Only",
            Self::Onboard35mm => "Onboard 3.5mm",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ReplayGainMode {
    #[default]
    Off,
    Track,
    Album,
}

impl ReplayGainMode {
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::Track,
            Self::Track => Self::Album,
            Self::Album => Self::Off,
        }
    }

    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Off => Self::Album,
            Self::Track => Self::Off,
            Self::Album => Self::Track,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Track => "Track",
            Self::Album => "Album",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PlaybackMixMode {
    #[default]
    BitPerfectExclusive,
    SharedGameMix,
}

impl PlaybackMixMode {
    #[must_use]
    pub const fn toggle(self) -> Self {
        match self {
            Self::BitPerfectExclusive => Self::SharedGameMix,
            Self::SharedGameMix => Self::BitPerfectExclusive,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::BitPerfectExclusive => "Bit-Perfect Exclusive",
            Self::SharedGameMix => "Shared Game-Mix (dmix)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CrossfeedLevel {
    #[default]
    Off,
    Subtle,
    Medium,
    Natural,
}

impl CrossfeedLevel {
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::Subtle,
            Self::Subtle => Self::Medium,
            Self::Medium => Self::Natural,
            Self::Natural => Self::Off,
        }
    }

    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Off => Self::Natural,
            Self::Subtle => Self::Off,
            Self::Medium => Self::Subtle,
            Self::Natural => Self::Medium,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Subtle => "Subtle",
            Self::Medium => "Medium",
            Self::Natural => "Natural",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GainMode {
    LowIem,
    #[default]
    Normal,
    HighHeadphone,
}

impl GainMode {
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::LowIem => Self::Normal,
            Self::Normal => Self::HighHeadphone,
            Self::HighHeadphone => Self::LowIem,
        }
    }

    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::LowIem => Self::HighHeadphone,
            Self::Normal => Self::LowIem,
            Self::HighHeadphone => Self::Normal,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LowIem => "Low (Sensitive IEM)",
            Self::Normal => "Normal",
            Self::HighHeadphone => "High (High-Z)",
        }
    }

    #[must_use]
    pub const fn gain_db(self) -> f64 {
        match self {
            Self::LowIem => -6.0,
            Self::Normal => 0.0,
            Self::HighHeadphone => 3.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AudioLabSignal {
    #[default]
    Off,
    PinkNoise,
    WhiteNoise,
    SineSweep,
    ChannelLeft,
    ChannelRight,
    PhaseInPhase,
    PhaseOutOfPhase,
}

impl AudioLabSignal {
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::PinkNoise,
            Self::PinkNoise => Self::WhiteNoise,
            Self::WhiteNoise => Self::SineSweep,
            Self::SineSweep => Self::ChannelLeft,
            Self::ChannelLeft => Self::ChannelRight,
            Self::ChannelRight => Self::PhaseInPhase,
            Self::PhaseInPhase => Self::PhaseOutOfPhase,
            Self::PhaseOutOfPhase => Self::Off,
        }
    }

    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Off => Self::PhaseOutOfPhase,
            Self::PinkNoise => Self::Off,
            Self::WhiteNoise => Self::PinkNoise,
            Self::SineSweep => Self::WhiteNoise,
            Self::ChannelLeft => Self::SineSweep,
            Self::ChannelRight => Self::ChannelLeft,
            Self::PhaseInPhase => Self::ChannelRight,
            Self::PhaseOutOfPhase => Self::PhaseInPhase,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::PinkNoise => "Pink Noise",
            Self::WhiteNoise => "White Noise",
            Self::SineSweep => "20Hz-20kHz Sweep",
            Self::ChannelLeft => "Left Channel",
            Self::ChannelRight => "Right Channel",
            Self::PhaseInPhase => "Phase: In-Phase",
            Self::PhaseOutOfPhase => "Phase: Out-of-Phase",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ResamplerQuality {
    #[default]
    SincHigh,
    Linear,
    IntegerMultipleOnly,
}

impl ResamplerQuality {
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::SincHigh => Self::Linear,
            Self::Linear => Self::IntegerMultipleOnly,
            Self::IntegerMultipleOnly => Self::SincHigh,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::SincHigh => "Sinc High",
            Self::Linear => "Linear Fast",
            Self::IntegerMultipleOnly => "Integer-Multiple Only",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DitherMode {
    None,
    #[default]
    Tpdf,
    NoiseShaping,
}

impl DitherMode {
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::None => Self::Tpdf,
            Self::Tpdf => Self::NoiseShaping,
            Self::NoiseShaping => Self::None,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Tpdf => "TPDF",
            Self::NoiseShaping => "Noise Shaping",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PeqBandDto {
    pub freq_hz: f32,
    pub gain_db: f32,
    pub q: f32,
}

impl PeqBandDto {
    #[must_use]
    pub fn default_10_bands() -> Vec<Self> {
        [
            31.0_f32, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
        ]
        .into_iter()
        .map(|freq_hz| Self {
            freq_hz,
            gain_db: 0.0,
            q: 1.41,
        })
        .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SignalPathInfo {
    pub source_desc: String,
    pub dsp_desc: String,
    pub output_desc: String,
    pub is_bit_perfect: bool,
    pub is_dsd_dop: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackMeta {
    pub id: u32,
    pub path: String,
    pub title: String,
    pub display_artist: String,
    pub artists: Vec<String>,
    pub album: String,
    pub album_artist: String,
    pub year: Option<u32>,
    pub disc_number: u32,
    pub track_number: u32,
    pub duration_ms: u64,
    pub sample_rate: u32,
    pub bit_depth: u8,
    pub codec: String,
    pub is_hires: bool,
    pub replaygain_track_db: Option<f32>,
    pub replaygain_album_db: Option<f32>,
    pub play_count: u32,
    pub added_ts: u64,
    pub last_played_ts: u64,
    pub is_favorite: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LibraryCache {
    pub version: u32,
    pub tracks: Vec<TrackMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct DaemonState {
    pub is_playing: bool,
    pub is_paused: bool,
    pub current_track_id: Option<u32>,
    pub queue_index: usize,
    pub queue_len: usize,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub sample_rate: u32,
    pub bit_depth: u8,
    pub codec_name: String,
    pub shuffle: bool,
    pub repeat_mode: RepeatMode,
    pub eq_preset: EqPreset,
    pub eq_gains_db: [f32; 5],
    pub balance: f32,
    pub preamp_db: f32,
    pub crossfade_secs: u8,
    pub sleep_remaining_secs: Option<u32>,
    pub volume: f32,
    pub library_count: u32,
    #[serde(default)]
    pub library_rev: u64,
    pub active_dac_name: String,
    pub active_sample_rate: u32,
    pub output_mode: AudioOutputMode,
    pub bit_perfect: bool,
    pub usb_dac_host: bool,
    pub cx31993_detected: bool,
    #[serde(default)]
    pub headphones_plugged: bool,
    pub replay_gain_mode: ReplayGainMode,
    #[serde(default)]
    pub mix_mode: PlaybackMixMode,
    #[serde(default)]
    pub crossfeed: CrossfeedLevel,
    #[serde(default)]
    pub gain_mode: GainMode,
    #[serde(default)]
    pub autoeq_profiles: Vec<String>,
    #[serde(default)]
    pub active_autoeq: Option<String>,
    #[serde(default)]
    pub active_device_id: String,
    #[serde(default)]
    pub supported_rates: Vec<u32>,
    #[serde(default)]
    pub supported_formats: Vec<String>,
    #[serde(default)]
    pub ab_loop_a_ms: Option<u64>,
    #[serde(default)]
    pub ab_loop_b_ms: Option<u64>,
    #[serde(default)]
    pub audio_lab_signal: AudioLabSignal,
    #[serde(default)]
    pub signal_path: SignalPathInfo,
    #[serde(default)]
    pub flac_md5_hex: Option<String>,
    #[serde(default)]
    pub spectrum_64: Vec<u8>,
    #[serde(default)]
    pub vu_left_db: f32,
    #[serde(default)]
    pub vu_right_db: f32,
    #[serde(default)]
    pub vu_peak_l: bool,
    #[serde(default)]
    pub vu_peak_r: bool,
    #[serde(default)]
    pub daemon_cpu_pct: f32,
    #[serde(default)]
    pub daemon_ram_mb: f32,
    #[serde(default)]
    pub dynamic_range_db: f32,
    #[serde(default)]
    pub peq_bands: Vec<PeqBandDto>,
    #[serde(default)]
    pub resampler_quality: ResamplerQuality,
    #[serde(default)]
    pub dither_mode: DitherMode,
    #[serde(default)]
    pub per_device_memory: bool,
    #[serde(default)]
    pub prevent_clipping: bool,
    #[serde(default)]
    pub resume_on_startup: bool,
    #[serde(default)]
    pub smart_shuffle_bias: bool,
    #[serde(default)]
    pub peak_output_dbfs: f32,
    #[serde(default)]
    pub active_bitrate_kbps: u32,
    #[serde(default)]
    pub waveform_64: Vec<i8>,
    #[serde(default)]
    pub scan_active: bool,
    #[serde(default)]
    pub scan_phase: u8,
    #[serde(default)]
    pub scan_done: u32,
    #[serde(default)]
    pub scan_total: u32,
    #[serde(default)]
    pub scan_current_file: String,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ClientRequest {
    Ping,
    GetState,
    GetLibrary,
    RescanLibrary,
    PlayQueue { track_ids: Vec<u32>, start_index: usize },
    TogglePlayPause,
    Pause,
    Resume,
    Next,
    Prev,
    SeekMs(u64),
    SeekRelativeMs(i64),
    SetVolume(f32),
    SetEqPreset(EqPreset),
    SetEqBand { band: usize, gain_db: f32 },
    SetBalance(f32),
    SetPreamp(f32),
    SetShuffle(bool),
    CycleRepeat,
    SetCrossfadeSecs(u8),
    SetSleepTimerMins(u16),
    ToggleFavorite(u32),
    SetOutputMode(AudioOutputMode),
    SetBitPerfect(bool),
    SetUsbDacHost(bool),
    SetReplayGainMode(ReplayGainMode),
    SetMixMode(PlaybackMixMode),
    SetCrossfeed(CrossfeedLevel),
    SetGainMode(GainMode),
    SetAutoEq(Option<String>),
    ReloadAutoEqProfiles,
    SetAbLoopA(Option<u64>),
    SetAbLoopB(Option<u64>),
    ClearAbLoop,
    SetAudioLabSignal(AudioLabSignal),
    SetPeqBand { idx: usize, freq_hz: f32, gain_db: f32, q: f32 },
    SetResamplerQuality(ResamplerQuality),
    SetDitherMode(DitherMode),
    SetPerDeviceMemory(bool),
    SetPreventClipping(bool),
    SetResumeOnStartup(bool),
    SetSmartShuffleBias(bool),
    VerifyTrackIntegrity(u32),
    RefreshDac,
    Shutdown,
    ShutdownDaemon,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)]
pub enum DaemonResponse {
    Pong,
    Ack,
    State(DaemonState),
    Library(Vec<TrackMeta>),
    Error(String),
}

pub fn write_frame<W: Write, T: Serialize>(writer: &mut W, msg: &T) -> Result<(), IpcError> {
    let payload = bincode::serialize(msg).map_err(|e| IpcError::Codec(e.to_string()))?;
    if payload.len() > MAX_FRAME_LEN {
        return Err(IpcError::FrameTooLarge(payload.len()));
    }
    let len = payload.len() as u32;
    writer.write_all(&len.to_le_bytes())?;
    writer.write_all(&payload)?;
    writer.flush()?;
    Ok(())
}

pub fn read_frame<R: Read, T: for<'de> Deserialize<'de>>(reader: &mut R) -> Result<T, IpcError> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf)?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len > MAX_FRAME_LEN {
        return Err(IpcError::FrameTooLarge(len));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    bincode::deserialize(&buf).map_err(|e| IpcError::Codec(e.to_string()))
}
