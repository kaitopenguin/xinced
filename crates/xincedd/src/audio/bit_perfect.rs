use crate::audio::device_manager::DacProbeInfo;
use cpal::traits::{DeviceTrait, HostTrait};
use cpal::{BufferSize, SampleFormat, StreamConfig};
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};
use xinced_proto::{AudioOutputMode, PlaybackMixMode};

/// High-precision 64-bit `rubato` Sinc resampler used ONLY when source rate exceeds DAC capabilities
/// or when `SharedGameMix` (`dmix`) requires rate alignment.
pub struct SmartResampler64 {
    sinc: SincFixedIn<f64>,
    in_ch0: Vec<f64>,
    in_ch1: Vec<f64>,
    out_buf: Vec<Vec<f64>>,
    chunk_size: usize,
    pub src_rate: u32,
    pub dst_rate: u32,
}

impl SmartResampler64 {
    pub fn new(src_rate: u32, dst_rate: u32) -> Option<Self> {
        let ratio = f64::from(dst_rate.max(8000)) / f64::from(src_rate.max(8000));
        let chunk_size = 512_usize;
        let params = SincInterpolationParameters {
            sinc_len: 128,
            f_cutoff: 0.94,
            interpolation: SincInterpolationType::Cubic,
            oversampling_factor: 128,
            window: WindowFunction::BlackmanHarris2,
        };
        let sinc = SincFixedIn::<f64>::new(ratio, 1.1, params, chunk_size, 2).ok()?;
        let out_frames = sinc.output_frames_max();
        Some(Self {
            sinc,
            in_ch0: Vec::with_capacity(chunk_size),
            in_ch1: Vec::with_capacity(chunk_size),
            out_buf: vec![vec![0.0_f64; out_frames], vec![0.0_f64; out_frames]],
            chunk_size,
            src_rate,
            dst_rate,
        })
    }

    pub fn reset(&mut self) {
        self.in_ch0.clear();
        self.in_ch1.clear();
        self.sinc.reset();
    }

    pub fn push_and_resample(&mut self, l: f64, r: f64, out_interleaved: &mut Vec<f64>) {
        self.in_ch0.push(l);
        self.in_ch1.push(r);
        if self.in_ch0.len() < self.chunk_size {
            return;
        }
        let waves_in = [&self.in_ch0[..], &self.in_ch1[..]];
        if let Ok((_, produced)) = self.sinc.process_into_buffer(&waves_in, &mut self.out_buf, None)
        {
            for i in 0..produced {
                let ol = self.out_buf[0].get(i).copied().unwrap_or(0.0);
                let or = self.out_buf[1].get(i).copied().unwrap_or(0.0);
                out_interleaved.push(ol.clamp(-1.0, 1.0));
                out_interleaved.push(or.clamp(-1.0, 1.0));
            }
        }
        self.in_ch0.clear();
        self.in_ch1.clear();
    }
}

/// Select the cleanest target hardware sample rate for a given `track_sr` and `supported_rates`:
/// 1. Exact 1:1 match (`track_sr`) if hardware supports it.
/// 2. Largest integer-multiple divisor (`192->96`, `176.4->88.2`, `384->192/96`, `96->48`, `88.2->44.1`).
/// 3. Nearest fallback (`48000` or `44100`).
#[must_use]
pub fn choose_integer_target_rate(track_sr: u32, supported_rates: &[u32]) -> u32 {
    if supported_rates.is_empty() {
        return track_sr.clamp(44_100, 192_000);
    }
    if supported_rates.contains(&track_sr) {
        return track_sr;
    }
    for div in [2_u32, 4, 8] {
        if track_sr.is_multiple_of(div) {
            let cand = track_sr / div;
            if supported_rates.contains(&cand) {
                return cand;
            }
        }
    }
    for mul in [2_u32, 4] {
        let cand = track_sr.saturating_mul(mul);
        if supported_rates.contains(&cand) {
            return cand;
        }
    }
    // Match 44.1kHz vs 48kHz family if possible
    let is_441_family = track_sr.is_multiple_of(44_100);
    if is_441_family {
        for &r in &[88_200, 44_100, 176_400] {
            if supported_rates.contains(&r) {
                return r;
            }
        }
    } else {
        for &r in &[96_000, 48_000, 192_000] {
            if supported_rates.contains(&r) {
                return r;
            }
        }
    }
    supported_rates
        .iter()
        .copied()
        .max()
        .unwrap_or(48_000)
}

fn is_dummy_device(name_lower: &str) -> bool {
    name_lower == "null" || name_lower.starts_with("null:") || name_lower.contains("dummy")
}

/// Build an ordered list of CPAL `(Device, StreamConfig, sample_rate, SampleFormat, is_usb, is_exclusive_hw)`
/// honoring `PlaybackMixMode::BitPerfectExclusive` (direct `hw:X,0` + dynamic sample rate) vs
/// `PlaybackMixMode::SharedGameMix` (`default` / `dmix` shared mixing).
#[must_use]
pub fn collect_bit_perfect_candidates(
    host: &cpal::Host,
    mode: AudioOutputMode,
    mix_mode: PlaybackMixMode,
    desired_sr: u32,
    info: &DacProbeInfo,
) -> Vec<(cpal::Device, StreamConfig, u32, SampleFormat, bool, bool)> {
    let want_usb = match mode {
        AudioOutputMode::Auto => info.usb_card_name.is_some() || info.usb_card_idx.is_some(),
        AudioOutputMode::UsbDac => true,
        AudioOutputMode::Onboard35mm => false,
    };

    let dev_list: Vec<cpal::Device> = host
        .output_devices()
        .map(Iterator::collect)
        .unwrap_or_default();

    let mut ordered_devices: Vec<(cpal::Device, bool, bool)> = Vec::new();
    let mut seen_names: Vec<String> = Vec::new();

    let mut push_dev = |dev: cpal::Device, is_usb: bool, is_hw: bool| {
        let name = dev.name().unwrap_or_default();
        let nl = name.to_ascii_lowercase();
        if is_dummy_device(&nl) {
            return;
        }
        if !seen_names.iter().any(|s| s == &nl) {
            seen_names.push(nl);
            ordered_devices.push((dev, is_usb, is_hw));
        }
    };

    if want_usb {
        let card_id_l = info
            .usb_card_id
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase();
        let card_idx_pat = info.usb_card_idx.map(|i| format!("hw:{i}")).unwrap_or_default();
        let prefixes = match mix_mode {
            PlaybackMixMode::BitPerfectExclusive => ["hw:", "plughw:", ""],
            PlaybackMixMode::SharedGameMix => ["plughw:", "default", ""],
        };
        for pref in prefixes {
            for dev in &dev_list {
                let nl = dev.name().unwrap_or_default().to_ascii_lowercase();
                let matches_card = (!card_id_l.is_empty() && nl.contains(&card_id_l))
                    || (!card_idx_pat.is_empty() && nl.contains(&card_idx_pat))
                    || nl.contains("cx31993")
                    || nl.contains("conexant")
                    || (nl.contains("usb") && !nl.contains("audiocodec"));
                if matches_card && (pref.is_empty() || nl.starts_with(pref)) {
                    let is_hw = nl.starts_with("hw:") || nl.starts_with("plughw:");
                    push_dev(dev.clone(), true, is_hw);
                }
            }
        }
    }

    let ob_idx = info.onboard_card_idx.unwrap_or(0);
    let ob_id_l = info
        .onboard_card_id
        .as_deref()
        .unwrap_or("audiocodec")
        .to_ascii_lowercase();
    let ob_hw = format!("hw:{ob_idx},0");
    let ob_plug = format!("plughw:{ob_idx},0");

    let onboard_pats: Vec<&str> = match mix_mode {
        PlaybackMixMode::BitPerfectExclusive => vec![
            ob_hw.as_str(),
            ob_plug.as_str(),
            "hw:0,0",
            "plughw:0,0",
            ob_id_l.as_str(),
            "default",
            "dmix",
        ],
        PlaybackMixMode::SharedGameMix => vec![
            "default",
            "dmix",
            ob_plug.as_str(),
            "plughw:0,0",
            ob_hw.as_str(),
            "hw:0,0",
        ],
    };

    for pat in onboard_pats {
        for dev in &dev_list {
            let nl = dev.name().unwrap_or_default().to_ascii_lowercase();
            if nl == pat || nl.starts_with(pat) || nl.contains(pat) {
                let is_hw = nl.starts_with("hw:") || nl.starts_with("plughw:");
                push_dev(dev.clone(), false, is_hw);
            }
        }
    }

    if let Some(def) = host.default_output_device() {
        push_dev(def, want_usb && info.usb_card_name.is_some(), false);
    }
    for dev in dev_list {
        push_dev(dev, false, false);
    }

    let mut out = Vec::new();
    for (dev, is_usb, is_hw) in ordered_devices {
        let Ok(default_cfg) = dev.default_output_config() else {
            continue;
        };
        let def_sr = default_cfg.sample_rate().0;
        let def_fmt = default_cfg.sample_format();
        let def_ch = default_cfg.channels().clamp(1, 2);

        let mut sr_candidates: Vec<u32> = Vec::new();
        if desired_sr >= 44_100 {
            let best_int = choose_integer_target_rate(desired_sr, &info.capabilities.supported_rates);
            sr_candidates.push(best_int);
            if desired_sr != best_int {
                sr_candidates.push(desired_sr);
            }
        }
        for &r in &[96_000, 48_000, 44_100, def_sr] {
            if !sr_candidates.contains(&r) {
                sr_candidates.push(r);
            }
        }

        let mut valid_srs = Vec::new();
        let mut valid_fmts = Vec::new();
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
            valid_fmts = vec![def_fmt, SampleFormat::I32, SampleFormat::I16, SampleFormat::F32];
        } else {
            let pref = if is_usb {
                [SampleFormat::I32, SampleFormat::F32, SampleFormat::I16]
            } else {
                [SampleFormat::I16, SampleFormat::I32, SampleFormat::F32]
            };
            let mut sorted = Vec::new();
            for p in pref {
                if valid_fmts.contains(&p) {
                    sorted.push(p);
                }
            }
            for vf in valid_fmts {
                if !sorted.contains(&vf) {
                    sorted.push(vf);
                }
            }
            valid_fmts = sorted;
        }

        #[cfg(target_os = "linux")]
        let buf_candidates = if mix_mode == PlaybackMixMode::SharedGameMix || !is_hw {
            vec![BufferSize::Default, BufferSize::Fixed(2048)]
        } else {
            vec![BufferSize::Fixed(2048), BufferSize::Default]
        };
        #[cfg(not(target_os = "linux"))]
        let buf_candidates = vec![BufferSize::Default];

        for &fmt in &valid_fmts {
            for &sr in &valid_srs {
                for &buf_sz in &buf_candidates {
                    let cfg = StreamConfig {
                        channels: target_ch,
                        sample_rate: cpal::SampleRate(sr),
                        buffer_size: buf_sz,
                    };
                    out.push((dev.clone(), cfg, sr, fmt, is_usb, is_hw));
                }
            }
        }
    }

    out
}
