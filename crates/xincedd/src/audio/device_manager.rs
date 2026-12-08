use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use xinced_proto::{AudioOutputMode, CrossfeedLevel, GainMode, PlaybackMixMode};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceKind {
    InternalSpeaker,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    InternalHeadphone,
    UsbDac {
        vid: Option<String>,
        pid: Option<String>,
        commercial_name: String,
    },
}

#[derive(Debug, Clone, Default)]
pub struct DeviceCapabilities {
    pub supported_rates: Vec<u32>,
    pub supported_formats: Vec<String>,
    pub supports_dop: bool,
}

#[derive(Debug, Clone)]
pub struct DacProbeInfo {
    pub active_name: String,
    pub device_id: String,
    pub kind: DeviceKind,
    pub usb_card_idx: Option<u32>,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub usb_pcm_dev: u32,
    pub usb_card_id: Option<String>,
    pub usb_card_name: Option<String>,
    pub onboard_card_idx: Option<u32>,
    pub onboard_card_id: Option<String>,
    pub cx31993_detected: bool,
    pub headphones_plugged: bool,
    pub capabilities: DeviceCapabilities,
}

impl Default for DacProbeInfo {
    fn default() -> Self {
        Self {
            active_name: String::new(),
            device_id: "internal_speaker".to_string(),
            kind: DeviceKind::InternalSpeaker,
            usb_card_idx: None,
            usb_pcm_dev: 0,
            usb_card_id: None,
            usb_card_name: None,
            onboard_card_idx: None,
            onboard_card_id: None,
            cx31993_detected: false,
            headphones_plugged: false,
            capabilities: DeviceCapabilities::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceProfile {
    pub display_name: String,
    pub safe_volume: f32,
    pub autoeq_profile: Option<String>,
    pub bit_perfect: bool,
    pub mix_mode: PlaybackMixMode,
    pub crossfeed: CrossfeedLevel,
    pub gain_mode: GainMode,
}

impl Default for DeviceProfile {
    fn default() -> Self {
        Self {
            display_name: String::new(),
            safe_volume: 0.70,
            autoeq_profile: None,
            bit_perfect: true,
            mix_mode: PlaybackMixMode::BitPerfectExclusive,
            crossfeed: CrossfeedLevel::Off,
            gain_mode: GainMode::Normal,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeviceProfileStore {
    pub profiles: HashMap<String, DeviceProfile>,
}

impl DeviceProfileStore {
    #[must_use]
    pub fn file_path() -> PathBuf {
        #[cfg(unix)]
        {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    if dir.exists() {
                        return dir.join("device_profiles.toml");
                    }
                }
            }
            PathBuf::from("/mnt/SDCARD/Apps/Xinced/device_profiles.toml")
        }
        #[cfg(windows)]
        {
            PathBuf::from("./device_profiles.toml")
        }
    }

    #[must_use]
    pub fn load() -> Self {
        let p = Self::file_path();
        fs::read_to_string(p)
            .ok()
            .and_then(|txt| toml::from_str::<Self>(&txt).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let p = Self::file_path();
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = fs::create_dir_all(parent);
            }
        }
        if let Ok(txt) = toml::to_string_pretty(self) {
            let _ = fs::write(p, txt);
        }
    }

    #[must_use]
    pub fn get_or_default(&self, device_id: &str, display_name: &str) -> DeviceProfile {
        if let Some(prof) = self.profiles.get(device_id) {
            return prof.clone();
        }
        let safe_vol = if device_id.contains("usb:") {
            0.60
        } else if device_id == "internal_headphone" {
            0.65
        } else {
            0.80
        };
        DeviceProfile {
            display_name: display_name.to_string(),
            safe_volume: safe_vol,
            ..DeviceProfile::default()
        }
    }

    pub fn upsert(&mut self, device_id: &str, prof: DeviceProfile) {
        self.profiles.insert(device_id.to_string(), prof);
        self.save();
    }
}

/// Commercial USB DAC VID/PID name lookup table for UAC1/UAC2 dongles.
#[must_use]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn lookup_commercial_dac_name(vid: &str, pid: &str, fallback_desc: &str) -> String {
    let v = vid.trim().to_ascii_lowercase();
    let p = pid.trim().to_ascii_lowercase();
    match (v.as_str(), p.as_str()) {
        ("0572", "1808" | "1807" | "1b01") => "Conexant CX31993 USB DAC".to_string(),
        ("0572", _) => "Conexant USB-C Hi-Res DAC".to_string(),
        ("2fc6", "f002" | "f001" | "f003") => "Moondrop Dawn Pro DAC".to_string(),
        ("2fc6", _) => "Moondrop USB DAC".to_string(),
        ("05ac", "110a") => "Apple USB-C Audio Adapter".to_string(),
        ("2972", _) => "FiiO Hi-Res USB DAC".to_string(),
        ("2e71", _) => "iBasso USB DAC".to_string(),
        ("2d99", _) => "Shanling UA USB DAC".to_string(),
        ("2616", _) => "Topping USB DAC".to_string(),
        ("152a", _) => "SMSL / XMOS USB DAC".to_string(),
        ("1235", _) => "TempoTec / Focusrite DAC".to_string(),
        ("0bda", "4c55" | "49f0" | "4b50") => "Realtek ALC5686 USB DAC".to_string(),
        _ => {
            let low = fallback_desc.to_ascii_lowercase();
            if low.contains("cx31993") || low.contains("conexant") {
                "Conexant CX31993 USB DAC".to_string()
            } else {
                fallback_desc.to_string()
            }
        }
    }
}

/// Switch bottom USB-C OTG role on TrimUI Brick / Brick Pro StockOS.
pub fn set_usb_host_mode(enable: bool) {
    #[cfg(target_os = "linux")]
    {
        let base = std::path::Path::new("/sys/devices/platform/soc/usbc0");
        if !base.exists() {
            return;
        }
        let role = fs::read_to_string(base.join("otg_role")).unwrap_or_default();
        let role = role.trim();
        if enable {
            if role != "usb_host" {
                let _ = fs::read(base.join("usb_host"));
            }
        } else if role == "usb_host" {
            let _ = fs::read(base.join("usb_null"));
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = enable;
    }
}

#[must_use]
pub fn detect_usb_host_active() -> bool {
    #[cfg(target_os = "linux")]
    {
        fs::read_to_string("/sys/devices/platform/soc/usbc0/otg_role")
            .map(|s| s.trim() == "usb_host")
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Detect 3.5mm headphone jack state on TrimUI Brick Pro (Allwinner A133P).
#[must_use]
pub fn detect_headphone_plugged() -> bool {
    #[cfg(target_os = "linux")]
    {
        if let Ok(entries) = fs::read_dir("/sys/class/switch") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if name.contains("hdmi") {
                    continue;
                }
                if let Ok(raw) = fs::read_to_string(entry.path().join("state")) {
                    let t = raw.trim();
                    if t == "1" || t == "2" || t.eq_ignore_ascii_case("headphone") {
                        return true;
                    }
                }
            }
        }
        if let Ok(entries) = fs::read_dir("/sys/class/extcon") {
            for entry in entries.flatten() {
                if let Ok(st) = fs::read_to_string(entry.path().join("state")) {
                    if st.contains("HEADPHONE=1")
                        || st.contains("MICROPHONE=1")
                        || st.contains("LINE-OUT=1")
                        || st.trim() == "1"
                    {
                        return true;
                    }
                }
            }
        }
        if let Ok(cards) = fs::read_dir("/proc/asound/card0") {
            for entry in cards.flatten() {
                let n = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if n.starts_with("codec") {
                    if let Ok(txt) = fs::read_to_string(entry.path()) {
                        let lower = txt.to_ascii_lowercase();
                        if lower.contains("headphone: 1") || lower.contains("jack: 1") {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

#[cfg(target_os = "linux")]
fn read_usb_vid_pid_for_card(card_idx: u32) -> (Option<String>, Option<String>, Option<String>) {
    let usbid_p = format!("/proc/asound/card{card_idx}/usbid");
    if let Ok(raw) = fs::read_to_string(usbid_p) {
        if let Some((v, p)) = raw.trim().split_once(':') {
            return (
                Some(v.trim().to_ascii_lowercase()),
                Some(p.trim().to_ascii_lowercase()),
                None,
            );
        }
    }
    let dev_link = format!("/sys/class/sound/card{card_idx}/device");
    if let Ok(canon) = fs::canonicalize(&dev_link) {
        let mut cur = canon.as_path();
        for _ in 0..5 {
            let vid_p = cur.join("idVendor");
            let pid_p = cur.join("idProduct");
            if vid_p.exists() && pid_p.exists() {
                let vid = fs::read_to_string(vid_p).ok().map(|s| s.trim().to_ascii_lowercase());
                let pid = fs::read_to_string(pid_p).ok().map(|s| s.trim().to_ascii_lowercase());
                let prod = fs::read_to_string(cur.join("product")).ok().map(|s| s.trim().to_string());
                return (vid, pid, prod);
            }
            if let Some(p) = cur.parent() {
                cur = p;
            } else {
                break;
            }
        }
    }
    (None, None, None)
}

#[cfg(target_os = "linux")]
fn parse_alsa_stream0_caps(stream_txt: &str) -> DeviceCapabilities {
    let mut rates: Vec<u32> = Vec::new();
    let mut formats: Vec<String> = Vec::new();
    let mut in_playback = false;

    for line in stream_txt.lines() {
        let t = line.trim();
        if t.eq_ignore_ascii_case("Playback:") {
            in_playback = true;
            continue;
        }
        if t.eq_ignore_ascii_case("Capture:") {
            in_playback = false;
            continue;
        }
        if !in_playback {
            continue;
        }
        if let Some(fmt_rest) = t.strip_prefix("Format:") {
            let fmt = fmt_rest.trim().to_string();
            if !fmt.is_empty() && !formats.contains(&fmt) {
                formats.push(fmt);
            }
        }
        if let Some(rates_rest) = t.strip_prefix("Rates:") {
            for part in rates_rest.split(',') {
                let token = part.split_whitespace().next().unwrap_or("");
                if let Ok(sr) = token.parse::<u32>() {
                    if (8000..=768_000).contains(&sr) && !rates.contains(&sr) {
                        rates.push(sr);
                    }
                }
            }
        }
    }
    rates.sort_unstable();
    let supports_dop = rates.iter().any(|&r| r >= 176_400)
        && formats
            .iter()
            .any(|f| f.contains("S24") || f.contains("S32"));
    DeviceCapabilities {
        supported_rates: rates,
        supported_formats: formats,
        supports_dop,
    }
}

#[cfg(target_os = "linux")]
fn parse_proc_asound_pcm() -> HashMap<u32, u32> {
    let mut playback_devs: HashMap<u32, u32> = HashMap::new();
    if let Ok(pcm_txt) = fs::read_to_string("/proc/asound/pcm") {
        for line in pcm_txt.lines() {
            let lower = line.to_ascii_lowercase();
            if !lower.contains("playback") {
                continue;
            }
            if let Some((prefix, _)) = line.split_once(':') {
                if let Some((card_s, dev_s)) = prefix.trim().split_once('-') {
                    if let (Ok(card_id), Ok(dev_id)) =
                        (card_s.trim().parse::<u32>(), dev_s.trim().parse::<u32>())
                    {
                        playback_devs
                            .entry(card_id)
                            .and_modify(|prev| {
                                if dev_id < *prev {
                                    *prev = dev_id;
                                }
                            })
                            .or_insert(dev_id);
                    }
                }
            }
        }
    }
    playback_devs
}

/// Scan `/proc/asound/cards` & `/proc/asound/pcm` (Linux) or CPAL devices (Windows)
/// for USB DACs (`card >= 1`) & onboard audio (`card 0`).
#[must_use]
pub fn probe_dac_info() -> DacProbeInfo {
    #[cfg(target_os = "linux")]
    {
        let mut info = DacProbeInfo::default();
        let pcm_playback = parse_proc_asound_pcm();
        if let Ok(cards_txt) = fs::read_to_string("/proc/asound/cards") {
            for line in cards_txt.lines() {
                let trimmed = line.trim_start();
                let Some(first_ch) = trimmed.chars().next() else {
                    continue;
                };
                if !first_ch.is_ascii_digit() {
                    continue;
                }
                let Some((idx_part, rest)) = trimmed.split_once('[') else {
                    continue;
                };
                let Ok(card_idx) = idx_part.trim().parse::<u32>() else {
                    continue;
                };
                let Some((id_part, desc_part)) = rest.split_once("]:") else {
                    continue;
                };
                let proc_id = fs::read_to_string(format!("/proc/asound/card{card_idx}/id"))
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                let short_id = proc_id.unwrap_or_else(|| id_part.trim().to_string());
                let desc = desc_part.trim().to_string();
                let lower = format!("{short_id} {desc}").to_ascii_lowercase();

                let mixer_txt = fs::read_to_string(format!("/proc/asound/card{card_idx}/usbmixer"))
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let stream_txt = fs::read_to_string(format!("/proc/asound/card{card_idx}/stream0"))
                    .unwrap_or_default();
                let stream_lower = stream_txt.to_ascii_lowercase();

                let is_onboard = card_idx == 0
                    || lower.contains("audiocodec")
                    || lower.contains("sun50i")
                    || lower.contains("sunxi")
                    || lower.contains("hdmi");
                let has_playback = pcm_playback.contains_key(&card_idx)
                    || stream_lower.contains("playback")
                    || !mixer_txt.is_empty()
                    || lower.contains("usb");
                let is_usb = card_idx >= 1 && !is_onboard && has_playback;

                if is_usb && info.usb_card_idx.is_none() {
                    let pcm_dev = pcm_playback.get(&card_idx).copied().unwrap_or(0);
                    let (vid, pid, prod) = read_usb_vid_pid_for_card(card_idx);
                    let raw_name = prod.unwrap_or_else(|| {
                        desc.split(" - ")
                            .nth(1)
                            .unwrap_or(&desc)
                            .trim()
                            .to_string()
                    });
                    let commercial = lookup_commercial_dac_name(
                        vid.as_deref().unwrap_or(""),
                        pid.as_deref().unwrap_or(""),
                        &raw_name,
                    );
                    let is_cx = commercial.to_ascii_lowercase().contains("cx31993")
                        || lower.contains("cx31993")
                        || lower.contains("conexant")
                        || mixer_txt.contains("0572");

                    info.cx31993_detected = is_cx;
                    info.usb_card_idx = Some(card_idx);
                    info.usb_pcm_dev = pcm_dev;
                    info.usb_card_id = Some(short_id.clone());
                    info.usb_card_name = Some(commercial.clone());
                    info.capabilities = parse_alsa_stream0_caps(&stream_txt);
                    info.kind = DeviceKind::UsbDac {
                        vid: vid.clone(),
                        pid: pid.clone(),
                        commercial_name: commercial.clone(),
                    };
                    info.device_id = match (&vid, &pid) {
                        (Some(v), Some(p)) => format!("usb:{v}:{p}"),
                        _ => format!("usb:{short_id}"),
                    };
                    info.active_name = commercial;
                } else if is_onboard && info.onboard_card_idx.is_none() {
                    info.onboard_card_idx = Some(card_idx);
                    info.onboard_card_id = Some(short_id);
                }
            }
        }
        info.headphones_plugged = detect_headphone_plugged();
        if info.usb_card_idx.is_none() {
            if info.headphones_plugged {
                info.kind = DeviceKind::InternalHeadphone;
                info.device_id = "internal_headphone".to_string();
                info.active_name = "Internal 3.5mm Headphone".to_string();
            } else {
                info.kind = DeviceKind::InternalSpeaker;
                info.device_id = "internal_speaker".to_string();
                info.active_name = "Internal Speaker".to_string();
            }
            info.capabilities = DeviceCapabilities {
                supported_rates: vec![44_100, 48_000, 96_000],
                supported_formats: vec!["S16_LE".to_string(), "S24_LE".to_string()],
                supports_dop: false,
            };
        }
        info
    }

    #[cfg(not(target_os = "linux"))]
    {
        use cpal::traits::{DeviceTrait, HostTrait};
        let mut info = DacProbeInfo::default();
        let host = cpal::default_host();
        if let Ok(devs) = host.output_devices() {
            for dev in devs {
                if let Ok(name) = dev.name() {
                    let lower = name.to_ascii_lowercase();
                    if lower.contains("cx31993")
                        || lower.contains("conexant")
                        || (lower.contains("usb") && lower.contains("dac"))
                    {
                        info.cx31993_detected =
                            lower.contains("cx31993") || lower.contains("conexant");
                        info.usb_card_name = Some(name.clone());
                        info.active_name = name.clone();
                        info.device_id = format!("win_usb:{}", lower.replace(' ', "_"));
                        info.kind = DeviceKind::UsbDac {
                            vid: None,
                            pid: None,
                            commercial_name: name,
                        };
                        break;
                    }
                }
            }
        }
        if info.active_name.is_empty() {
            info.active_name = "Windows Audio Output".to_string();
            info.device_id = "win_default".to_string();
        }
        info.capabilities = DeviceCapabilities {
            supported_rates: vec![44_100, 48_000, 88_200, 96_000, 176_400, 192_000],
            supported_formats: vec!["F32".to_string(), "S24_LE".to_string(), "S16_LE".to_string()],
            supports_dop: false,
        };
        info
    }
}

/// Card 0 ALSA routing is intentionally left to TrimUI Brick Pro's firmware/tinyalsa daemon
/// so external speaker & 3.5mm headphone switching work automatically without register conflicts.
pub fn route_allwinner_audio(_onboard_card_idx: u32, _headphones_plugged: bool) {}

/// Never override card 0 hardware mixer registers. For external USB DACs (`card >= 1`),
/// inspect `amixer -c <card_id> scontrols`, unmute & set 100% playback controls on that
/// USB card only, and return `false` so precision 64-bit software volume runs linearly (`100% == 1.0`).
pub fn sync_hw_dac_volume(card_idx: u32, _vol_0_1: f32) -> bool {
    #[cfg(target_os = "linux")]
    if card_idx >= 1 {
        use std::process::Command;
        let card_s = card_idx.to_string();
        let mut controls: Vec<String> = Vec::new();
        if let Ok(out) = Command::new("amixer").args(["-c", &card_s, "scontrols"]).output() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for line in stdout.lines() {
                if let Some(q1) = line.find('\'') {
                    if let Some(q2_rel) = line[q1 + 1..].find('\'') {
                        let name = &line[q1 + 1..q1 + 1 + q2_rel];
                        let nl = name.to_ascii_lowercase();
                        let is_capture = nl.contains("mic") || nl.contains("capture") || nl.contains("agc");
                        let is_playback = nl.contains("pcm")
                            || nl.contains("headphone")
                            || nl.contains("speaker")
                            || nl.contains("master")
                            || nl.contains("dac")
                            || nl.contains("playback")
                            || nl.contains("line")
                            || nl.contains("ear");
                        if !is_capture && is_playback && !controls.iter().any(|c| c == name) {
                            controls.push(name.to_string());
                        }
                    }
                }
            }
        }
        for fallback in ["PCM", "Headphone", "Speaker", "Master", "DAC"] {
            if !controls.iter().any(|c| c.eq_ignore_ascii_case(fallback)) {
                controls.push(fallback.to_string());
            }
        }
        for ctl in controls {
            let _ = Command::new("amixer")
                .args(["-q", "-c", &card_s, "sset", &ctl, "100%", "unmute"])
                .status();
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (card_idx, _vol_0_1);
    }
    false
}

#[must_use]
pub fn resolve_active_device_identity(
    mode: AudioOutputMode,
    info: &DacProbeInfo,
) -> (String, String) {
    let want_usb = match mode {
        AudioOutputMode::Auto => info.usb_card_name.is_some() || info.usb_card_idx.is_some(),
        AudioOutputMode::UsbDac => true,
        AudioOutputMode::Onboard35mm => false,
    };
    if want_usb {
        if let Some(name) = &info.usb_card_name {
            return (info.device_id.clone(), name.clone());
        }
    }
    if info.headphones_plugged {
        ("internal_headphone".to_string(), "Internal 3.5mm Headphone".to_string())
    } else {
        ("internal_speaker".to_string(), "Internal Speaker".to_string())
    }
}
