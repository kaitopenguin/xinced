use std::f64::consts::PI;

pub const EQ_FREQS: [f64; 5] = [60.0, 230.0, 910.0, 3600.0, 14000.0];

/// High-precision 64-bit Biquad IIR filter to eliminate quantization noise
/// at low frequencies (60Hz) on 96kHz/192kHz Hi-Res DAC streams.
#[derive(Debug, Clone, Copy)]
pub struct Biquad {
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

impl Biquad {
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

    pub fn set_peaking(&mut self, sample_rate: f64, freq: f64, q: f64, gain_db: f64) {
        if gain_db.abs() < 0.05 {
            self.b0 = 1.0;
            self.b1 = 0.0;
            self.b2 = 0.0;
            self.a1 = 0.0;
            self.a2 = 0.0;
            return;
        }
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * (freq / sample_rate.max(8000.0)).min(0.45);
        let alpha = w0.sin() / (2.0 * q);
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

    pub fn set_low_shelf(&mut self, sample_rate: f64, freq: f64, gain_db: f64) {
        if gain_db.abs() < 0.05 {
            self.b0 = 1.0;
            self.b1 = 0.0;
            self.b2 = 0.0;
            self.a1 = 0.0;
            self.a2 = 0.0;
            return;
        }
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * (freq / sample_rate.max(8000.0)).min(0.45);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / 2.0 * ((a + 1.0 / a) * (1.0 / 0.707 - 1.0) + 2.0).sqrt();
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

    pub fn set_high_shelf(&mut self, sample_rate: f64, freq: f64, gain_db: f64) {
        if gain_db.abs() < 0.05 {
            self.b0 = 1.0;
            self.b1 = 0.0;
            self.b2 = 0.0;
            self.a1 = 0.0;
            self.a2 = 0.0;
            return;
        }
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * (freq / sample_rate.max(8000.0)).min(0.45);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / 2.0 * ((a + 1.0 / a) * (1.0 / 0.707 - 1.0) + 2.0).sqrt();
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

    /// 2nd-order Butterworth low-pass filter for clean Hi-Res downsampling without aliasing noise.
    pub fn set_lowpass(&mut self, sample_rate: f64, cutoff_hz: f64, q: f64) {
        let ratio = (cutoff_hz / sample_rate.max(8000.0)).clamp(0.01, 0.48);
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
}

#[derive(Debug, Clone, Copy)]
pub struct FiveBandEq {
    bands: [Biquad; 5],
    sample_rate: f64,
}

impl FiveBandEq {
    #[must_use]
    pub const fn new(sample_rate: f64) -> Self {
        Self {
            bands: [Biquad::identity(); 5],
            sample_rate,
        }
    }

    pub fn update(&mut self, sample_rate: f64, gains_db: [f32; 5]) {
        self.sample_rate = sample_rate;
        self.bands[0].set_low_shelf(sample_rate, EQ_FREQS[0], f64::from(gains_db[0]));
        self.bands[1].set_peaking(sample_rate, EQ_FREQS[1], 1.1, f64::from(gains_db[1]));
        self.bands[2].set_peaking(sample_rate, EQ_FREQS[2], 1.1, f64::from(gains_db[2]));
        self.bands[3].set_peaking(sample_rate, EQ_FREQS[3], 1.1, f64::from(gains_db[3]));
        self.bands[4].set_high_shelf(sample_rate, EQ_FREQS[4], f64::from(gains_db[4]));
    }

    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        let mut dl = f64::from(l);
        let mut dr = f64::from(r);
        for band in &mut self.bands {
            (dl, dr) = band.process_stereo(dl, dr);
        }
        (dl as f32, dr as f32)
    }
}

/// Fast lock-free TPDF (Triangular Probability Density Function) dither state
/// for clean 16-bit DAC / 3.5mm jack output.
#[derive(Debug, Clone, Copy)]
pub struct TpdfDither {
    rng: u32,
}

impl TpdfDither {
    #[must_use]
    pub const fn new() -> Self {
        Self { rng: 0x1234_5678 }
    }

    #[inline]
    fn next_unit(&mut self) -> f32 {
        // xorshift32
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x as f32) / (u32::MAX as f32) - 0.5
    }

    #[inline]
    pub fn quantize_i16(&mut self, sample: f32) -> i16 {
        let dither = (self.next_unit() + self.next_unit()) / 32768.0;
        let scaled = ((sample + dither).clamp(-1.0, 1.0)) * 32767.0;
        scaled.round() as i16
    }
}

/// Soft-knee 0dBFS limiter to prevent digital clipping when EQ/ReplayGain boosts peaks.
#[inline]
#[must_use]
pub fn limit_0dbfs(sample: f32) -> f32 {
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
pub fn db_to_linear(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}
