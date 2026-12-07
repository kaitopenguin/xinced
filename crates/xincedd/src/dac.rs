use cpal::traits::{DeviceTrait, HostTrait};
use cpal::{BufferSize, SampleFormat, StreamConfig};
use xinced_proto::AudioOutputMode;

#[derive(Debug, Clone, Default)]
pub struct DacProbeInfo {
    pub active_name: String,
    pub usb_card_idx: Option<u32>,
    pub usb_card_id: Option<String>,
    pub usb_card_name: Option<String>,
    pub onboard_card_idx: Option<u32>,
    pub onboard_card_id: Option<String>,
    pub cx31993_detected: bool,
    pub headphones_plugged: bool,
}

/// Switch bottom USB-C OTG role on TrimUI Brick / Brick Pro StockOS.
/// Reading `usb_host` puts the port into host mode so USB-C DACs (like CX31993) enumerate.
/// Reading `usb_null` restores idle/charging mode.
pub fn set_usb_host_mode(enable: bool) {
    #[cfg(target_os = "linux")]
    {
        use std::fs;
        use std::path::Path;
        let base = Path::new("/sys/devices/platform/soc/usbc0");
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

/// Scan `/proc/asound/cards` (Linux) or CPAL devices (Windows) to detect USB DACs & Conexant CX31993.
#[must_use]
pub fn probe_dac_info() -> DacProbeInfo {
    #[cfg(target_os = "linux")]
    {
        use std::fs;
        let mut info = DacProbeInfo::default();
        if let Ok(cards_txt) = fs::read_to_string("/proc/asound/cards") {
            // Format:
            //  0 [audiocodec     ]: audiocodec - audiocodec
            //  1 [CX31993        ]: USB-Audio - CX31993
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
                let short_id = id_part.trim().to_string();
                let desc = desc_part.trim().to_string();
                let lower = format!("{short_id} {desc}").to_ascii_lowercase();

                let mixer_txt = fs::read_to_string(format!("/proc/asound/card{card_idx}/usbmixer"))
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let stream_txt = fs::read_to_string(format!("/proc/asound/card{card_idx}/stream0"))
                    .unwrap_or_default()
                    .to_ascii_lowercase();

                let is_onboard = lower.contains("audiocodec")
                    || lower.contains("sun50i")
                    || lower.contains("sunxi")
                    || lower.contains("hdmi");
                let is_usb = !is_onboard
                    || lower.contains("usb")
                    || !mixer_txt.is_empty()
                    || !stream_txt.is_empty();

                let is_cx = lower.contains("cx31993")
                    || lower.contains("conexant")
                    || mixer_txt.contains("cx31993")
                    || mixer_txt.contains("conexant")
                    || mixer_txt.contains("0572")
                    || stream_txt.contains("cx31993")
                    || stream_txt.contains("conexant");

                if is_cx {
                    info.cx31993_detected = true;
                    info.usb_card_idx = Some(card_idx);
                    info.usb_card_id = Some(short_id);
                    info.usb_card_name = Some("Conexant CX31993 USB DAC".to_string());
                } else if is_usb && info.usb_card_idx.is_none() {
                    info.usb_card_idx = Some(card_idx);
                    info.usb_card_id = Some(short_id);
                    let clean_name = desc
                        .split(" - ")
                        .nth(1)
                        .unwrap_or(&desc)
                        .trim()
                        .to_string();
                    info.usb_card_name = Some(clean_name);
                } else if is_onboard && info.onboard_card_idx.is_none() {
                    info.onboard_card_idx = Some(card_idx);
                    info.onboard_card_id = Some(short_id);
                }
            }
        }
        info.headphones_plugged = detect_headphone_plugged();
        info
    }

    #[cfg(not(target_os = "linux"))]
    {
        let mut info = DacProbeInfo::default();
        let host = cpal::default_host();
        if let Ok(devs) = host.output_devices() {
            for dev in devs {
                if let Ok(name) = dev.name() {
                    let lower = name.to_ascii_lowercase();
                    if lower.contains("cx31993") || lower.contains("conexant") {
                        info.cx31993_detected = true;
                        info.usb_card_name = Some(name);
                        break;
                    }
                    if lower.contains("usb") && lower.contains("dac") && info.usb_card_name.is_none()
                    {
                        info.usb_card_name = Some(name);
                    }
                }
            }
        }
        info
    }
}

#[must_use]
pub fn detect_usb_host_active() -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::fs;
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
        use std::fs;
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

/// Configure Allwinner A133P ALSA mixer routing for onboard Speaker vs 3.5mm Headphone.
pub fn route_allwinner_audio(onboard_card_idx: u32, headphones_plugged: bool) {
    #[cfg(target_os = "linux")]
    {
        use std::process::Command;
        let card_s = onboard_card_idx.to_string();
        let run = |args: &[&str]| {
            let _ = Command::new("amixer").args(args).status();
        };

        // Always ensure Allwinner A133P (sun50iw10) DAC and Line Out mixer stages are enabled
        for cset_arg in [
            "name='Left Output Mixer DACL' 1",
            "name='Right Output Mixer DACR' 1",
            "name='LINEOUT Output Select' 1",
            "name='LINEOUT Switch' 1",
            "name='Lineout Switch' 1",
        ] {
            run(&["-q", "-c", &card_s, "cset", cset_arg]);
        }
        for ctl in [
            "DAC",
            "Line Out",
            "Lineout",
            "DACL Mixer AIF1DA0L",
            "DACR Mixer AIF1DA0R",
        ] {
            run(&["-q", "-c", &card_s, "sset", ctl, "unmute"]);
            run(&["-q", "-c", &card_s, "sset", ctl, "on"]);
        }
        for ctl in ["DAC Volume", "DAC volume", "digital volume", "LINEOUT volume", "lineout volume"] {
            run(&["-q", "-M", "-c", &card_s, "sset", ctl, "100%"]);
        }

        if headphones_plugged {
            run(&["-q", "-c", &card_s, "cset", "name='External Speaker Switch' 0"]);
            run(&["-q", "-c", &card_s, "cset", "name='Headphone Switch' 1"]);
            for ctl in ["External Speaker", "Speaker", "SPK", "SPK Switch"] {
                run(&["-q", "-c", &card_s, "sset", ctl, "mute"]);
                run(&["-q", "-c", &card_s, "sset", ctl, "off"]);
            }
            for ctl in ["Headphone", "Headphone Switch", "HPOUT"] {
                run(&["-q", "-c", &card_s, "sset", ctl, "unmute"]);
                run(&["-q", "-c", &card_s, "sset", ctl, "on"]);
            }
            run(&["-q", "-c", &card_s, "sset", "Speaker Function", "headphone"]);
        } else {
            run(&["-q", "-c", &card_s, "cset", "name='Headphone Switch' 0"]);
            run(&["-q", "-c", &card_s, "cset", "name='External Speaker Switch' 1"]);
            for ctl in ["Headphone", "Headphone Switch", "HPOUT"] {
                run(&["-q", "-c", &card_s, "sset", ctl, "mute"]);
                run(&["-q", "-c", &card_s, "sset", ctl, "off"]);
            }
            for ctl in [
                "External Speaker",
                "Speaker",
                "SPK",
                "SPK Switch",
                "Lineout Switch",
            ] {
                run(&["-q", "-c", &card_s, "sset", ctl, "unmute"]);
                run(&["-q", "-c", &card_s, "sset", ctl, "on"]);
            }
            run(&["-q", "-M", "-c", &card_s, "sset", "Speaker", "100%"]);
            run(&["-q", "-M", "-c", &card_s, "sset", "SPK", "100%"]);
            run(&["-q", "-c", &card_s, "sset", "Speaker Function", "spk"]);
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (onboard_card_idx, headphones_plugged);
    }
}

/// Best-effort hardware ALSA mixer volume for USB DACs or Allwinner A133P DAC on TrimUI Linux.
/// Returns `true` if at least one hardware ALSA volume control was successfully updated.
pub fn sync_hw_dac_volume(card_idx: u32, vol_0_1: f32) -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::process::Command;
        let pct = (vol_0_1.clamp(0.0, 1.0) * 100.0).round() as u32;
        let card_s = card_idx.to_string();
        let mut any_ok = false;
        for ctl in [
            "PCM",
            "Headphone",
            "Speaker",
            "DAC volume",
            "DAC Volume",
            "digital volume",
            "LINEOUT volume",
            "Line Out",
            "DAC",
            "Master",
            "Soft Volume",
        ] {
            if let Ok(st) = Command::new("amixer")
                .args([
                    "-q",
                    "-M",
                    "-c",
                    &card_s,
                    "sset",
                    ctl,
                    &format!("{pct}%"),
                    "unmute",
                ])
                .status()
            {
                if st.success() {
                    any_ok = true;
                }
            }
        }
        any_ok
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (card_idx, vol_0_1);
        false
    }
}

fn is_dummy_device(name_lower: &str) -> bool {
    name_lower == "null" || name_lower.starts_with("null:") || name_lower.contains("dummy")
}

/// Build an ordered list of candidate `(Device, StreamConfig, sample_rate, SampleFormat, is_usb)`
/// to try when opening CPAL output, preventing fallback to broken/dummy devices on TrimUI Brick Pro.
#[must_use]
pub fn collect_output_candidates(
    host: &cpal::Host,
    mode: AudioOutputMode,
    clean_dac: bool,
    info: &mut DacProbeInfo,
) -> Vec<(cpal::Device, StreamConfig, u32, SampleFormat, bool)> {
    let want_usb = match mode {
        AudioOutputMode::Auto => info.usb_card_name.is_some() || info.usb_card_idx.is_some(),
        AudioOutputMode::UsbDac => true,
        AudioOutputMode::Onboard35mm => false,
    };

    let dev_list: Vec<cpal::Device> = host
        .output_devices()
        .map(Iterator::collect)
        .unwrap_or_default();

    let mut ordered_devices: Vec<(cpal::Device, bool)> = Vec::new();
    let mut seen_names: Vec<String> = Vec::new();

    let mut push_dev = |dev: cpal::Device, is_usb: bool| {
        let name = dev.name().unwrap_or_default();
        let nl = name.to_ascii_lowercase();
        if is_dummy_device(&nl) {
            return;
        }
        if !seen_names.iter().any(|s| s == &nl) {
            seen_names.push(nl);
            ordered_devices.push((dev, is_usb));
        }
    };

    if want_usb {
        let card_id_l = info
            .usb_card_id
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase();
        let card_idx_pat = info.usb_card_idx.map(|i| format!("hw:{i}")).unwrap_or_default();
        for pref in ["plughw:", "hw:", ""] {
            for dev in &dev_list {
                let nl = dev.name().unwrap_or_default().to_ascii_lowercase();
                let matches_card = (!card_id_l.is_empty() && nl.contains(&card_id_l))
                    || (!card_idx_pat.is_empty() && nl.contains(&card_idx_pat))
                    || nl.contains("cx31993")
                    || nl.contains("conexant")
                    || (nl.contains("usb") && !nl.contains("audiocodec"));
                if matches_card && (pref.is_empty() || nl.starts_with(pref)) {
                    push_dev(dev.clone(), true);
                }
            }
        }
    }

    // Prioritize reliable Linux ALSA PCM routes for TrimUI Brick Pro Allwinner A133P
    let ob_idx = info.onboard_card_idx.unwrap_or(0);
    let ob_id_l = info
        .onboard_card_id
        .as_deref()
        .unwrap_or("audiocodec")
        .to_ascii_lowercase();
    let ob_plug = format!("plughw:{ob_idx},0");
    let ob_hw = format!("hw:{ob_idx},0");
    let ob_plug_short = format!("plughw:{ob_idx}");
    let ob_hw_short = format!("hw:{ob_idx}");

    for priority_pat in [
        ob_plug.as_str(),
        ob_plug_short.as_str(),
        "plughw:0,0",
        "default",
        "dmix",
        ob_hw.as_str(),
        ob_hw_short.as_str(),
        "hw:0,0",
        ob_id_l.as_str(),
        "sysdefault",
    ] {
        for dev in &dev_list {
            let nl = dev.name().unwrap_or_default().to_ascii_lowercase();
            if nl == priority_pat || nl.starts_with(priority_pat) || nl.contains(priority_pat) {
                push_dev(dev.clone(), false);
            }
        }
    }

    if let Some(def) = host.default_output_device() {
        push_dev(def, want_usb && info.usb_card_name.is_some());
    }
    for dev in dev_list {
        push_dev(dev, false);
    }

    let mut out = Vec::new();
    for (dev, is_usb) in ordered_devices {
        let Ok(default_cfg) = dev.default_output_config() else {
            continue;
        };
        let def_sr = default_cfg.sample_rate().0;
        let def_fmt = default_cfg.sample_format();
        let def_ch = default_cfg.channels().clamp(1, 2);

        let mut sr_candidates: Vec<u32> = if is_usb {
            vec![96_000, 48_000, 44_100, def_sr]
        } else {
            vec![48_000, 44_100, def_sr]
        };
        sr_candidates.dedup();

        // Filter sample rates against device supported ranges when possible
        let mut valid_srs: Vec<u32> = Vec::new();
        let mut valid_fmts: Vec<SampleFormat> = Vec::new();
        let mut target_ch = def_ch;

        if let Ok(ranges) = dev.supported_output_configs() {
            let range_vec: Vec<_> = ranges.collect();
            for r in &range_vec {
                if r.channels() >= 2 {
                    target_ch = 2;
                }
                if !valid_fmts.contains(&r.sample_format()) {
                    valid_fmts.push(r.sample_format());
                }
            }
            for &sr in &sr_candidates {
                if range_vec
                    .iter()
                    .any(|r| sr >= r.min_sample_rate().0 && sr <= r.max_sample_rate().0)
                {
                    if !valid_srs.contains(&sr) {
                        valid_srs.push(sr);
                    }
                }
            }
        }
        if valid_srs.is_empty() {
            valid_srs = sr_candidates;
        }
        if valid_fmts.is_empty() {
            valid_fmts = vec![def_fmt, SampleFormat::I16, SampleFormat::F32];
        } else {
            // Order preferred formats: USB prefers F32/I32/I16; Onboard A133P prefers I16/F32/I32
            let pref_order = if is_usb {
                [SampleFormat::F32, SampleFormat::I32, SampleFormat::I16]
            } else {
                [SampleFormat::I16, SampleFormat::F32, SampleFormat::I32]
            };
            let mut sorted_fmts = Vec::new();
            for pf in pref_order {
                if valid_fmts.contains(&pf) {
                    sorted_fmts.push(pf);
                }
            }
            for vf in valid_fmts {
                if !sorted_fmts.contains(&vf) {
                    sorted_fmts.push(vf);
                }
            }
            valid_fmts = sorted_fmts;
        }

        #[cfg(target_os = "linux")]
        let dev_nl = dev.name().unwrap_or_default().to_ascii_lowercase();
        #[cfg(target_os = "linux")]
        let is_dmix = dev_nl.starts_with("default") || dev_nl.starts_with("dmix");
        #[cfg(target_os = "linux")]
        let buf_candidates = if is_dmix {
            vec![BufferSize::Default, BufferSize::Fixed(2048)]
        } else if clean_dac || is_usb {
            vec![BufferSize::Fixed(2048), BufferSize::Default]
        } else {
            vec![
                BufferSize::Fixed(2048),
                BufferSize::Fixed(1024),
                BufferSize::Default,
            ]
        };
        #[cfg(not(target_os = "linux"))]
        let buf_candidates = {
            let _ = clean_dac;
            vec![BufferSize::Default]
        };

        for &fmt in &valid_fmts {
            for &sr in &valid_srs {
                for &buf_sz in &buf_candidates {
                    let cfg = StreamConfig {
                        channels: target_ch,
                        sample_rate: cpal::SampleRate(sr),
                        buffer_size: buf_sz,
                    };
                    out.push((dev.clone(), cfg, sr, fmt, is_usb));
                }
            }
        }
    }

    if info.cx31993_detected && want_usb {
        info.active_name = "Conexant CX31993 USB DAC".to_string();
    } else if want_usb && info.usb_card_name.is_some() {
        info.active_name = info.usb_card_name.clone().unwrap_or_default();
    } else if info.headphones_plugged {
        info.active_name = "3.5mm Headphone".to_string();
    } else {
        info.active_name = "Brick Pro Speaker".to_string();
    }

    out
}
