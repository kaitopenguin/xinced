use std::f64::consts::PI;
use std::fs;
use std::path::PathBuf;
use xinced_proto::{AudioLabSignal, CrossfeedLevel};

pub const EQ_FREQS: [f64; 5] = [60.0, 230.0, 910.0, 3600.0, 14000.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

#[derive(Debug, Clone, Copy)]
pub struct ParametricBandSpec {
    pub kind: FilterKind,
    pub freq_hz: f64,
    pub gain_db: f64,
    pub q: f64,
}

#[derive(Debug, Clone, Default)]
pub struct AutoEqProfile {
    #[allow(dead_code)]
    pub name: String,
    pub preamp_db: f64,
    pub bands: Vec<ParametricBandSpec>,
}

/// 64-bit Double-Precision Studio Biquad IIR Filter (`PK`, `LSC`, `HSC`, `LPQ`, `HPQ`).
#[derive(Debug, Clone, Copy)]
pub struct Biquad64 {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1_l: f64,
    z2_l: f64,
    z1_r: f64,
    z2_r: f64,
}

impl Biquad64 {
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1_l: 0.0,
            z2_l: 0.0,
            z1_r: 0.0,
            z2_r: 0.0,
        }
    }

    pub fn configure(&mut self, sample_rate: f64, spec: ParametricBandSpec) {
        match spec.kind {
            FilterKind::Peaking => self.set_peaking(sample_rate, spec.freq_hz, spec.q, spec.gain_db),
            FilterKind::LowShelf => self.set_low_shelf(sample_rate, spec.freq_hz, spec.q, spec.gain_db),
            FilterKind::HighShelf => self.set_high_shelf(sample_rate, spec.freq_hz, spec.q, spec.gain_db),
            FilterKind::LowPass => self.set_lowpass(sample_rate, spec.freq_hz, spec.q),
            FilterKind::HighPass => self.set_highpass(sample_rate, spec.freq_hz, spec.q),
        }
    }

    pub fn set_peaking(&mut self, sample_rate: f64, freq: f64, q: f64, gain_db: f64) {
        if gain_db.abs() < 0.02 {
            *self = Self::identity();
            return;
        }
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * (freq / sample_rate.max(8000.0)).clamp(0.0005, 0.48);
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let cos_w0 = w0.cos();

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;

        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    pub fn set_low_shelf(&mut self, sample_rate: f64, freq: f64, q: f64, gain_db: f64) {
        if gain_db.abs() < 0.02 {
            *self = Self::identity();
            return;
        }
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * (freq / sample_rate.max(8000.0)).clamp(0.0005, 0.48);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let slope_term = ((a + 1.0 / a) * (1.0 / q.clamp(0.3, 2.0) - 1.0) + 2.0).max(0.001);
        let alpha = sin_w0 / 2.0 * slope_term.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let b0 = a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
        let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0);
        let b2 = a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
        let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0);
        let a2 = (a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha;

        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    pub fn set_high_shelf(&mut self, sample_rate: f64, freq: f64, q: f64, gain_db: f64) {
        if gain_db.abs() < 0.02 {
            *self = Self::identity();
            return;
        }
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * (freq / sample_rate.max(8000.0)).clamp(0.0005, 0.48);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let slope_term = ((a + 1.0 / a) * (1.0 / q.clamp(0.3, 2.0) - 1.0) + 2.0).max(0.001);
        let alpha = sin_w0 / 2.0 * slope_term.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let b0 = a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
        let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0);
        let b2 = a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
        let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos_w0);
        let a2 = (a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha;

        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    pub fn set_lowpass(&mut self, sample_rate: f64, cutoff_hz: f64, q: f64) {
        let ratio = (cutoff_hz / sample_rate.max(8000.0)).clamp(0.005, 0.48);
        let w0 = 2.0 * PI * ratio;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));

        let b0 = (1.0 - cos_w0) * 0.5;
        let b1 = 1.0 - cos_w0;
        let b2 = (1.0 - cos_w0) * 0.5;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;

        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    pub fn set_highpass(&mut self, sample_rate: f64, cutoff_hz: f64, q: f64) {
        let ratio = (cutoff_hz / sample_rate.max(8000.0)).clamp(0.0005, 0.48);
        let w0 = 2.0 * PI * ratio;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));

        let b0 = f64::midpoint(1.0, cos_w0);
        let b1 = -(1.0 + cos_w0);
        let b2 = f64::midpoint(1.0, cos_w0);
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;

        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    #[inline]
    pub fn process_stereo(&mut self, l: f64, r: f64) -> (f64, f64) {
        let out_l = self.b0 * l + self.z1_l;
        self.z1_l = self.b1 * l - self.a1 * out_l + self.z2_l;
        self.z2_l = self.b2 * l - self.a2 * out_l;

        let out_r = self.b0 * r + self.z1_r;
        self.z1_r = self.b1 * r - self.a1 * out_r + self.z2_r;
        self.z2_r = self.b2 * r - self.a2 * out_r;

        (out_l, out_r)
    }

    pub fn reset_state(&mut self) {
        self.z1_l = 0.0;
        self.z2_l = 0.0;
        self.z1_r = 0.0;
        self.z2_r = 0.0;
    }
}

/// 10-Band 64-bit Parametric Equalizer (used for both 5-band manual EQ and 10-band AutoEQ).
#[derive(Debug, Clone, Copy)]
pub struct ParametricEq10 {
    bands: [Biquad64; 10],
    active_count: usize,
}

impl ParametricEq10 {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bands: [Biquad64::identity(); 10],
            active_count: 0,
        }
    }

    pub fn update_5band(&mut self, sample_rate: f64, gains_db: [f32; 5]) {
        self.bands[0].set_low_shelf(sample_rate, EQ_FREQS[0], 0.707, f64::from(gains_db[0]));
        self.bands[1].set_peaking(sample_rate, EQ_FREQS[1], 1.1, f64::from(gains_db[1]));
        self.bands[2].set_peaking(sample_rate, EQ_FREQS[2], 1.1, f64::from(gains_db[2]));
        self.bands[3].set_peaking(sample_rate, EQ_FREQS[3], 1.1, f64::from(gains_db[3]));
        self.bands[4].set_high_shelf(sample_rate, EQ_FREQS[4], 0.707, f64::from(gains_db[4]));
        for band in self.bands.iter_mut().skip(5) {
            *band = Biquad64::identity();
        }
        self.active_count = 5;
    }

    pub fn update_autoeq(&mut self, sample_rate: f64, specs: &[ParametricBandSpec]) {
        for (i, slot) in self.bands.iter_mut().enumerate() {
            if let Some(&spec) = specs.get(i) {
                slot.configure(sample_rate, spec);
            } else {
                *slot = Biquad64::identity();
            }
        }
        self.active_count = specs.len().min(10);
    }

    #[inline]
    pub fn process_stereo(&mut self, mut l: f64, mut r: f64) -> (f64, f64) {
        for i in 0..self.active_count {
            if let Some(b) = self.bands.get_mut(i) {
                (l, r) = b.process_stereo(l, r);
            }
        }
        (l, r)
    }

    pub fn reset_state(&mut self) {
        for b in &mut self.bands {
            b.reset_state();
        }
    }
}

/// Bauer Stereophonic-to-Binaural Crossfeed (64-bit) for fatigue-free IEM listening.
#[derive(Debug, Clone, Copy)]
pub struct BauerCrossfeed64 {
    level: CrossfeedLevel,
    fc_hz: f64,
    feed_gain: f64,
    lp_l: f64,
    lp_r: f64,
    alpha: f64,
}

impl BauerCrossfeed64 {
    #[must_use]
    pub fn new(sample_rate: f64, level: CrossfeedLevel) -> Self {
        let mut s = Self {
            level,
            fc_hz: 700.0,
            feed_gain: 0.0,
            lp_l: 0.0,
            lp_r: 0.0,
            alpha: 0.0,
        };
        s.configure(sample_rate, level);
        s
    }

    pub fn configure(&mut self, sample_rate: f64, level: CrossfeedLevel) {
        self.level = level;
        let (fc, db) = match level {
            CrossfeedLevel::Off => {
                self.feed_gain = 0.0;
                return;
            }
            CrossfeedLevel::Subtle => (700.0, -9.5),
            CrossfeedLevel::Medium => (700.0, -6.0),
            CrossfeedLevel::Natural => (650.0, -4.5),
        };
        self.fc_hz = fc;
        self.feed_gain = 10.0_f64.powf(db / 20.0);
        let dt = 1.0 / sample_rate.max(8000.0);
        let rc = 1.0 / (2.0 * PI * self.fc_hz);
        self.alpha = dt / (rc + dt);
    }

    #[inline]
    pub fn process_stereo(&mut self, l: f64, r: f64) -> (f64, f64) {
        if self.level == CrossfeedLevel::Off {
            return (l, r);
        }
        self.lp_l += self.alpha * (l - self.lp_l);
        self.lp_r += self.alpha * (r - self.lp_r);
        let norm = 1.0 / (1.0 + self.feed_gain);
        let out_l = (l + self.lp_r * self.feed_gain) * norm;
        let out_r = (r + self.lp_l * self.feed_gain) * norm;
        (out_l, out_r)
    }

    pub fn reset_state(&mut self) {
        self.lp_l = 0.0;
        self.lp_r = 0.0;
    }
}

/// Lock-free 64-bit TPDF Dither for bit-depth reduction (`i16`, `i32`).
#[derive(Debug, Clone, Copy)]
pub struct TpdfDither64 {
    rng: u64,
}

impl TpdfDither64 {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            rng: 0x1234_5678_9ABC_DEF0,
        }
    }

    #[inline]
    fn next_unit(&mut self) -> f64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        (x as f64) / (u64::MAX as f64) - 0.5
    }

    #[inline]
    pub fn quantize_i16(&mut self, sample: f64) -> i16 {
        let dither = (self.next_unit() + self.next_unit()) / 32768.0;
        let scaled = ((sample + dither).clamp(-1.0, 1.0)) * 32767.0;
        scaled.round() as i16
    }

    #[inline]
    pub fn quantize_i32(&mut self, sample: f64) -> i32 {
        // 24-bit TPDF dither in 32-bit container preserves 144dB dynamic range cleanly
        let dither = (self.next_unit() + self.next_unit()) / 8_388_608.0;
        let scaled = ((sample + dither).clamp(-1.0, 1.0)) * f64::from(i32::MAX);
        scaled.round() as i32
    }
}

/// Real-time zero-alloc Audio Lab signal generator for IEM / Headphone testing.
#[derive(Debug, Clone, Copy)]
pub struct SignalGenerator64 {
    rng: u64,
    phase: f64,
    sweep_t: f64,
    pink_b: [f64; 7],
}

impl SignalGenerator64 {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            rng: 0xDEAD_BEEF_CAFE_BABE,
            phase: 0.0,
            sweep_t: 0.0,
            pink_b: [0.0; 7],
        }
    }

    #[inline]
    fn next_white(&mut self) -> f64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        ((x as f64) / (u64::MAX as f64) * 2.0 - 1.0) * 0.25
    }

    #[inline]
    pub fn next_frame(&mut self, sig: AudioLabSignal, sample_rate: f64) -> (f64, f64) {
        let sr = sample_rate.max(8000.0);
        match sig {
            AudioLabSignal::Off => (0.0, 0.0),
            AudioLabSignal::WhiteNoise => {
                let w = self.next_white();
                (w, w)
            }
            AudioLabSignal::PinkNoise => {
                let w = self.next_white();
                self.pink_b[0] = 0.99886 * self.pink_b[0] + w * 0.055_517_9;
                self.pink_b[1] = 0.99332 * self.pink_b[1] + w * 0.075_075_9;
                self.pink_b[2] = 0.96900 * self.pink_b[2] + w * 0.153_852_0;
                self.pink_b[3] = 0.86650 * self.pink_b[3] + w * 0.310_485_6;
                self.pink_b[4] = 0.55000 * self.pink_b[4] + w * 0.532_952_2;
                self.pink_b[5] = -0.7616 * self.pink_b[5] - w * 0.016_898_0;
                let pink = (self.pink_b[0]
                    + self.pink_b[1]
                    + self.pink_b[2]
                    + self.pink_b[3]
                    + self.pink_b[4]
                    + self.pink_b[5]
                    + self.pink_b[6]
                    + w * 0.5362)
                    * 0.16;
                self.pink_b[6] = w * 0.115_926;
                (pink, pink)
            }
            AudioLabSignal::SineSweep => {
                // 6-second logarithmic sweep 20 Hz -> 20,000 Hz
                let dur = 6.0_f64;
                let ratio = (20_000.0_f64 / 20.0_f64).powf(self.sweep_t / dur);
                let freq = 20.0 * ratio;
                self.phase = (self.phase + 2.0 * PI * freq / sr) % (2.0 * PI);
                self.sweep_t += 1.0 / sr;
                if self.sweep_t >= dur {
                    self.sweep_t = 0.0;
                }
                let s = self.phase.sin() * 0.25;
                (s, s)
            }
            AudioLabSignal::ChannelLeft => {
                self.phase = (self.phase + 2.0 * PI * 440.0 / sr) % (2.0 * PI);
                (self.phase.sin() * 0.28, 0.0)
            }
            AudioLabSignal::ChannelRight => {
                self.phase = (self.phase + 2.0 * PI * 440.0 / sr) % (2.0 * PI);
                (0.0, self.phase.sin() * 0.28)
            }
            AudioLabSignal::PhaseInPhase => {
                self.phase = (self.phase + 2.0 * PI * 220.0 / sr) % (2.0 * PI);
                let s = self.phase.sin() * 0.25;
                (s, s)
            }
            AudioLabSignal::PhaseOutOfPhase => {
                self.phase = (self.phase + 2.0 * PI * 220.0 / sr) % (2.0 * PI);
                let s = self.phase.sin() * 0.25;
                (s, -s)
            }
        }
    }
}

#[inline]
#[must_use]
pub fn limit_0dbfs_f64(sample: f64) -> f64 {
    if !sample.is_finite() {
        return 0.0;
    }
    if sample > 0.94 {
        0.94 + 0.06 * ((sample - 0.94) / 0.06).tanh()
    } else if sample < -0.94 {
        -0.94 + 0.06 * ((sample + 0.94) / 0.06).tanh()
    } else {
        sample
    }
}

#[inline]
#[must_use]
pub fn db_to_linear_f64(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0)
}

#[must_use]
pub fn eq_profiles_dir() -> PathBuf {
    #[cfg(unix)]
    {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let p = dir.join("eq_profiles");
                if p.is_dir() {
                    return p;
                }
            }
        }
        PathBuf::from("/mnt/SDCARD/Apps/Xinced/eq_profiles")
    }
    #[cfg(windows)]
    {
        PathBuf::from("./eq_profiles")
    }
}

#[must_use]
pub fn list_autoeq_profiles() -> Vec<String> {
    let dir = eq_profiles_dir();
    if !dir.exists() {
        let _ = fs::create_dir_all(&dir);
        return Vec::new();
    }
    let mut names = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                    if ext.eq_ignore_ascii_case("txt") {
                        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                            names.push(stem.to_string());
                        }
                    }
                }
            }
        }
    }
    names.sort();
    names
}

#[must_use]
pub fn load_autoeq_profile(name: &str) -> Option<AutoEqProfile> {
    let p = eq_profiles_dir().join(format!("{name}.txt"));
    let raw = fs::read_to_string(p).ok()?;
    parse_autoeq_txt(name, &raw)
}

/// Parse AutoEQ / Oratory1990 / Squiglink ParametricEQ `.txt` files.
#[must_use]
pub fn parse_autoeq_txt(name: &str, raw: &str) -> Option<AutoEqProfile> {
    let mut preamp_db = 0.0_f64;
    let mut bands = Vec::new();

    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(rest) = t.strip_prefix("Preamp:") {
            let num_s = rest
                .trim()
                .trim_end_matches("dB")
                .trim_end_matches("db")
                .trim();
            if let Ok(v) = num_s.parse::<f64>() {
                preamp_db = v.clamp(-24.0, 12.0);
            }
            continue;
        }
        if !t.starts_with("Filter") {
            continue;
        }
        let tokens: Vec<&str> = t.split_whitespace().collect();
        let Some(on_idx) = tokens.iter().position(|&tok| tok == "ON") else {
            continue;
        };
        let Some(&kind_s) = tokens.get(on_idx + 1) else {
            continue;
        };
        let kind = match kind_s {
            "PK" => FilterKind::Peaking,
            "LSC" | "LS" => FilterKind::LowShelf,
            "HSC" | "HS" => FilterKind::HighShelf,
            "LPQ" | "LP" => FilterKind::LowPass,
            "HPQ" | "HP" => FilterKind::HighPass,
            _ => continue,
        };

        let mut freq_hz = 1000.0_f64;
        let mut gain_db = 0.0_f64;
        let mut q = 1.0_f64;

        for (i, &tok) in tokens.iter().enumerate() {
            match tok {
                "Fc" => {
                    if let Some(v) = tokens.get(i + 1).and_then(|s| s.parse::<f64>().ok()) {
                        freq_hz = v.clamp(10.0, 24_000.0);
                    }
                }
                "Gain" => {
                    if let Some(v) = tokens.get(i + 1).and_then(|s| s.parse::<f64>().ok()) {
                        gain_db = v.clamp(-24.0, 24.0);
                    }
                }
                "Q" => {
                    if let Some(v) = tokens.get(i + 1).and_then(|s| s.parse::<f64>().ok()) {
                        q = v.clamp(0.1, 20.0);
                    }
                }
                _ => {}
            }
        }
        if bands.len() < 10 {
            bands.push(ParametricBandSpec {
                kind,
                freq_hz,
                gain_db,
                q,
            });
        }
    }

    Some(AutoEqProfile {
        name: name.to_string(),
        preamp_db,
        bands,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_autoeq_oratory() {
        let sample = "\
Preamp: -6.2 dB
Filter 1: ON LSC Fc 105 Hz Gain 5.5 dB Q 0.71
Filter 2: ON PK Fc 2400 Hz Gain -3.1 dB Q 1.85
Filter 3: ON HSC Fc 10000 Hz Gain 2.0 dB Q 0.70
";
        let prof = parse_autoeq_txt("TestIEM", sample);
        assert!(prof.is_some());
        if let Some(p) = prof {
            assert!((p.preamp_db + 6.2).abs() < 1e-6);
            assert_eq!(p.bands.len(), 3);
            assert_eq!(p.bands[0].kind, FilterKind::LowShelf);
            assert_eq!(p.bands[1].kind, FilterKind::Peaking);
            assert_eq!(p.bands[2].kind, FilterKind::HighShelf);
        }
    }
}
