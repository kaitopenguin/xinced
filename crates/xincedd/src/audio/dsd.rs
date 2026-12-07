use crate::audio::dsp::Biquad64;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use xinced_proto::AudioError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsdFormat {
    Dsf,
    Dff,
}

pub struct DsdReader {
    file: File,
    format: DsdFormat,
    pub dsd_rate: u32,
    pub channels: usize,
    pub block_size_per_ch: usize,
    pub lsbf: bool,
    pub data_start: u64,
    pub data_len: u64,
    pub bytes_read: u64,
    pub dop_marker_toggle: bool,
    decim_lpf: Biquad64,
    decim_lpf_sr: u32,
}

impl DsdReader {
    pub fn open(path: &Path, seek_ms: u64) -> Result<Self, AudioError> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut file = File::open(path)?;

        if ext == "dsf" {
            let mut hdr = [0_u8; 92];
            file.read_exact(&mut hdr)
                .map_err(|e| AudioError::Decode(format!("invalid DSF header: {e}")))?;
            if hdr.get(0..4) != Some(b"DSD ") || hdr.get(28..32) != Some(b"fmt ") {
                return Err(AudioError::Decode("corrupt DSF chunks".to_string()));
            }
            let channels = u32::from_le_bytes([hdr[48], hdr[49], hdr[50], hdr[51]]).max(1) as usize;
            let dsd_rate = u32::from_le_bytes([hdr[52], hdr[53], hdr[54], hdr[55]]).max(2_822_400);
            let bits_per_sample = u32::from_le_bytes([hdr[60], hdr[61], hdr[62], hdr[63]]);
            let block_size =
                u32::from_le_bytes([hdr[64], hdr[65], hdr[66], hdr[67]]).clamp(256, 65536) as usize;
            let lsbf = bits_per_sample == 1;
            let data_size = u64::from_le_bytes([
                hdr[84], hdr[85], hdr[86], hdr[87], hdr[88], hdr[89], hdr[90], hdr[91],
            ])
            .saturating_sub(12);
            let data_start = 92_u64;

            let mut reader = Self {
                file,
                format: DsdFormat::Dsf,
                dsd_rate,
                channels,
                block_size_per_ch: block_size,
                lsbf,
                data_start,
                data_len: data_size,
                bytes_read: 0,
                dop_marker_toggle: false,
                decim_lpf: Biquad64::identity(),
                decim_lpf_sr: 0,
            };
            if seek_ms > 0 {
                reader.seek_ms(seek_ms);
            }
            Ok(reader)
        } else {
            // DFF (DSDIFF) minimal chunk scan for FRM8 -> DSD
            let mut magic = [0_u8; 16];
            file.read_exact(&mut magic)
                .map_err(|e| AudioError::Decode(format!("invalid DFF header: {e}")))?;
            if magic.get(0..4) != Some(b"FRM8") {
                return Err(AudioError::Decode("not a DFF file".to_string()));
            }
            let total_len = file.metadata().map(|m| m.len()).unwrap_or(0);
            let data_start = 128_u64.min(total_len);
            let _ = file.seek(SeekFrom::Start(data_start));
            let mut reader = Self {
                file,
                format: DsdFormat::Dff,
                dsd_rate: 2_822_400,
                channels: 2,
                block_size_per_ch: 4096,
                lsbf: false,
                data_start,
                data_len: total_len.saturating_sub(data_start),
                bytes_read: 0,
                dop_marker_toggle: false,
                decim_lpf: Biquad64::identity(),
                decim_lpf_sr: 0,
            };
            if seek_ms > 0 {
                reader.seek_ms(seek_ms);
            }
            Ok(reader)
        }
    }

    pub fn seek_ms(&mut self, ms: u64) {
        let bits_total = (ms.saturating_mul(u64::from(self.dsd_rate))) / 1000;
        let bytes_per_ch = bits_total / 8;
        let raw_off = bytes_per_ch.saturating_mul(self.channels as u64);
        let blk = (self.block_size_per_ch * self.channels).max(1) as u64;
        let aligned = (raw_off / blk) * blk;
        let clamped = aligned.min(self.data_len);
        if self.file.seek(SeekFrom::Start(self.data_start + clamped)).is_ok() {
            self.bytes_read = clamped;
        }
    }

    #[must_use]
    pub fn position_ms(&self) -> u64 {
        let ch = self.channels.max(1) as u64;
        let bits_per_ch = (self.bytes_read / ch).saturating_mul(8);
        (bits_per_ch.saturating_mul(1000)) / u64::from(self.dsd_rate.max(1))
    }

    /// Read next DSD block and output either:
    /// - `DoP` 24-bit-in-f64 normalized frames (`use_dop == true`, requires `176.4kHz` for DSD64 or `352.8kHz` for DSD128), or
    /// - 64-bit low-pass decimated PCM (`use_dop == false`) at `target_pcm_sr`.
    pub fn next_frames(
        &mut self,
        use_dop: bool,
        target_pcm_sr: u32,
        out_interleaved: &mut Vec<f64>,
    ) -> Result<bool, AudioError> {
        out_interleaved.clear();
        if self.bytes_read >= self.data_len {
            return Ok(false);
        }

        let rem = (self.data_len - self.bytes_read) as usize;
        let blk_total = match self.format {
            DsdFormat::Dsf => (self.block_size_per_ch * self.channels).min(rem),
            DsdFormat::Dff => (self.block_size_per_ch * self.channels).min(rem),
        };
        if blk_total < self.channels * 2 {
            return Ok(false);
        }

        let mut raw = vec![0_u8; blk_total];
        let n = self.file.read(&mut raw)?;
        if n < self.channels * 2 {
            return Ok(false);
        }
        self.bytes_read = self.bytes_read.saturating_add(n as u64);

        let per_ch = match self.format {
            DsdFormat::Dsf => n / self.channels,
            DsdFormat::Dff => n / self.channels,
        };
        let get_byte = |ch_idx: usize, byte_idx: usize| -> u8 {
            let b = match self.format {
                DsdFormat::Dsf => raw.get(ch_idx * per_ch + byte_idx).copied().unwrap_or(0x69),
                DsdFormat::Dff => raw
                    .get(byte_idx * self.channels + ch_idx)
                    .copied()
                    .unwrap_or(0x69),
            };
            if self.lsbf {
                b.reverse_bits()
            } else {
                b
            }
        };

        if use_dop {
            // Pack 2 DSD bytes (16 bits) per DoP frame with alternating 0x05 / 0xFA marker in bits 23..16
            let pairs = per_ch / 2;
            out_interleaved.reserve(pairs * 2);
            for i in 0..pairs {
                let marker: u32 = if self.dop_marker_toggle { 0xFA } else { 0x05 };
                self.dop_marker_toggle = !self.dop_marker_toggle;
                let l_hi = u32::from(get_byte(0, i * 2));
                let l_lo = u32::from(get_byte(0, i * 2 + 1));
                let r_hi = u32::from(get_byte(1.min(self.channels - 1), i * 2));
                let r_lo = u32::from(get_byte(1.min(self.channels - 1), i * 2 + 1));

                let word_l = ((marker << 16) | (l_hi << 8) | l_lo) << 8;
                let word_r = ((marker << 16) | (r_hi << 8) | r_lo) << 8;
                let fl = f64::from(word_l as i32) / f64::from(i32::MAX);
                let fr = f64::from(word_r as i32) / f64::from(i32::MAX);
                out_interleaved.push(fl);
                out_interleaved.push(fr);
            }
            return Ok(true);
        }

        // 64-bit DSD-to-PCM Decimation: boxcar integrate 8-bit DSD bytes + Butterworth LPF
        let pcm_sr = target_pcm_sr.max(44_100);
        if self.decim_lpf_sr != pcm_sr {
            self.decim_lpf
                .set_lowpass(f64::from(pcm_sr), (f64::from(pcm_sr) * 0.42).min(24_000.0), 0.707);
            self.decim_lpf_sr = pcm_sr;
        }
        let byte_rate = (self.dsd_rate / 8).max(pcm_sr);
        let step = byte_rate / pcm_sr;
        let step_bytes = step.max(1) as usize;
        let out_frames = per_ch / step_bytes;
        out_interleaved.reserve(out_frames * 2);

        for f in 0..out_frames {
            let mut sum_l = 0.0_f64;
            let mut sum_r = 0.0_f64;
            for k in 0..step_bytes {
                let idx = f * step_bytes + k;
                let bl = get_byte(0, idx);
                let br = get_byte(1.min(self.channels - 1), idx);
                let ones_l = f64::from(bl.count_ones());
                let ones_r = f64::from(br.count_ones());
                // Convert 0..8 set bits to -1.0..+1.0
                sum_l += (ones_l * 2.0 - 8.0) / 8.0;
                sum_r += (ones_r * 2.0 - 8.0) / 8.0;
            }
            let avg_l = (sum_l / step_bytes as f64) * 1.4;
            let avg_r = (sum_r / step_bytes as f64) * 1.4;
            let (fl, fr) = self.decim_lpf.process_stereo(avg_l, avg_r);
            out_interleaved.push(fl.clamp(-1.0, 1.0));
            out_interleaved.push(fr.clamp(-1.0, 1.0));
        }

        Ok(true)
    }
}
