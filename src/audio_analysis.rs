use serde::Serialize;
use std::f32::consts::PI;
use std::fs::File;
use std::io::Read;

#[derive(Debug, Clone, Serialize)]
pub struct BandEnergiesDb {
    pub sub_20_80: f32,
    pub bass_80_250: f32,
    pub low_mid_250_800: f32,
    pub high_mid_800_4k: f32,
    pub air_4k_14k: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct SuggestedEq {
    pub low_gain_db: f32,
    pub mid_gain_db: f32,
    pub high_gain_db: f32,
    pub master_trim_db: f32,
    pub enable_sidechain: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MixAnalysisReport {
    pub duration_secs: f32,
    pub peak_db: f32,
    pub rms_db: f32,
    pub crest_factor_db: f32,
    pub stereo_correlation: f32,
    pub clipping_samples: usize,
    pub band_energies_db: BandEnergiesDb,
    pub onset_density_per_sec: f32,
    pub dominant_pitch_classes: Vec<String>,
    pub warnings: Vec<String>,
    pub suggested_eq: SuggestedEq,
}

#[derive(Clone, Copy)]
struct Complex {
    re: f32,
    im: f32,
}

impl Complex {
    fn add(self, o: Self) -> Self {
        Self { re: self.re + o.re, im: self.im + o.im }
    }
    fn sub(self, o: Self) -> Self {
        Self { re: self.re - o.re, im: self.im - o.im }
    }
    fn mul(self, o: Self) -> Self {
        Self { re: self.re * o.re - self.im * o.im, im: self.re * o.im + self.im * o.re }
    }
    fn mag(self) -> f32 {
        (self.re * self.re + self.im * self.im).sqrt()
    }
}

fn fft_radix2(buf: &mut [Complex]) {
    let n = buf.len();
    if n <= 1 || !n.is_power_of_two() {
        return;
    }
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            buf.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let ang = -2.0 * PI / len as f32;
        let wlen = Complex { re: ang.cos(), im: ang.sin() };
        for i in (0..n).step_by(len) {
            let mut w = Complex { re: 1.0, im: 0.0 };
            for k in 0..(len / 2) {
                let u = buf[i + k];
                let v = buf[i + k + len / 2].mul(w);
                buf[i + k] = u.add(v);
                buf[i + k + len / 2] = u.sub(v);
                w = w.mul(wlen);
            }
        }
        len <<= 1;
    }
}

fn lin_to_db(x: f32) -> f32 {
    20.0 * x.max(1e-6).log10()
}

pub fn analyze_stereo_buffer(samples: &[(f32, f32)], sample_rate: u32) -> MixAnalysisReport {
    let n = samples.len();
    let sr = sample_rate.max(8000) as f32;
    let duration_secs = n as f32 / sr;
    if n == 0 {
        return MixAnalysisReport {
            duration_secs: 0.0,
            peak_db: -120.0,
            rms_db: -120.0,
            crest_factor_db: 0.0,
            stereo_correlation: 1.0,
            clipping_samples: 0,
            band_energies_db: BandEnergiesDb {
                sub_20_80: -120.0,
                bass_80_250: -120.0,
                low_mid_250_800: -120.0,
                high_mid_800_4k: -120.0,
                air_4k_14k: -120.0,
            },
            onset_density_per_sec: 0.0,
            dominant_pitch_classes: Vec::new(),
            warnings: vec!["EMPTY_BUFFER".to_string()],
            suggested_eq: SuggestedEq {
                low_gain_db: 0.0,
                mid_gain_db: 0.0,
                high_gain_db: 0.0,
                master_trim_db: 0.0,
                enable_sidechain: false,
            },
        };
    }

    let mut peak = 0.0_f32;
    let mut sum_sq = 0.0_f64;
    let mut lr_dot = 0.0_f64;
    let mut l_sq = 0.0_f64;
    let mut r_sq = 0.0_f64;
    let mut clipping_samples = 0usize;

    for &(l, r) in samples {
        let al = l.abs();
        let ar = r.abs();
        peak = peak.max(al).max(ar);
        if al >= 0.995 || ar >= 0.995 {
            clipping_samples += 1;
        }
        let mono = 0.5 * (l + r) as f64;
        sum_sq += mono * mono;
        lr_dot += (l as f64) * (r as f64);
        l_sq += (l as f64) * (l as f64);
        r_sq += (r as f64) * (r as f64);
    }

    let rms = ((sum_sq / n as f64).sqrt()) as f32;
    let peak_db = lin_to_db(peak);
    let rms_db = lin_to_db(rms);
    let crest_factor_db = (peak_db - rms_db).max(0.0);
    let denom = (l_sq * r_sq).sqrt();
    let stereo_correlation = if denom > 1e-9 { (lr_dot / denom) as f32 } else { 1.0 };

    // Onset density via 20ms RMS blocks
    let hop = ((sr * 0.02) as usize).max(64);
    let mut prev_e = 0.0_f32;
    let mut onsets = 0usize;
    let mut cooldown = 0usize;
    for chunk in samples.chunks(hop) {
        let e = (chunk.iter().map(|&(l, r)| {
            let m = 0.5 * (l + r);
            m * m
        }).sum::<f32>() / chunk.len() as f32).sqrt();
        if cooldown == 0 && e > prev_e * 1.45 && e > 0.04 {
            onsets += 1;
            cooldown = 4;
        } else if cooldown > 0 {
            cooldown -= 1;
        }
        prev_e = prev_e * 0.7 + e * 0.3;
    }
    let onset_density_per_sec = if duration_secs > 0.01 { onsets as f32 / duration_secs } else { 0.0 };

    // Spectral + Chromagram analysis using 4096-point Hann-windowed FFT frames
    const FFT_N: usize = 4096;
    let mut band_sum = [0.0_f64; 5];
    let mut chroma = [0.0_f64; 12];
    let mut frames = 0usize;
    let step = (n / 8).max(FFT_N / 2);
    let mut pos = 0usize;
    while pos + FFT_N <= n && frames < 16 {
        let mut buf: Vec<Complex> = (0..FFT_N)
            .map(|k| {
                let win = 0.5 * (1.0 - (2.0 * PI * k as f32 / (FFT_N - 1) as f32).cos());
                let (l, r) = samples[pos + k];
                Complex { re: 0.5 * (l + r) * win, im: 0.0 }
            })
            .collect();
        fft_radix2(&mut buf);
        for bin in 1..(FFT_N / 2) {
            let freq = bin as f32 * sr / FFT_N as f32;
            let mag = buf[bin].mag() / (FFT_N as f32 * 0.5);
            let pwr = (mag * mag) as f64;
            if freq >= 20.0 && freq < 80.0 {
                band_sum[0] += pwr;
            } else if freq >= 80.0 && freq < 250.0 {
                band_sum[1] += pwr;
            } else if freq >= 250.0 && freq < 800.0 {
                band_sum[2] += pwr;
            } else if freq >= 800.0 && freq < 4000.0 {
                band_sum[3] += pwr;
            } else if freq >= 4000.0 && freq <= 14000.0 {
                band_sum[4] += pwr;
            }
            if freq >= 55.0 && freq <= 2000.0 {
                let midi = 69.0 + 12.0 * (freq / 440.0).log2();
                let pc = (midi.round() as i32).rem_euclid(12) as usize;
                chroma[pc] += mag as f64;
            }
        }
        frames += 1;
        pos += step;
    }

    let f_div = frames.max(1) as f64;
    let band_db = |idx: usize| -> f32 { lin_to_db((band_sum[idx] / f_div).sqrt() as f32) };
    let band_energies_db = BandEnergiesDb {
        sub_20_80: band_db(0),
        bass_80_250: band_db(1),
        low_mid_250_800: band_db(2),
        high_mid_800_4k: band_db(3),
        air_4k_14k: band_db(4),
    };

    const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    let mut chroma_ranked: Vec<(usize, f64)> = chroma.iter().copied().enumerate().collect();
    chroma_ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let dominant_pitch_classes: Vec<String> = chroma_ranked
        .into_iter()
        .take(4)
        .filter(|&(_, v)| v > 1e-4)
        .map(|(idx, _)| NOTE_NAMES[idx].to_string())
        .collect();

    let mut warnings = Vec::new();
    let mut low_gain_db = 0.0_f32;
    let mut mid_gain_db = 0.0_f32;
    let mut high_gain_db = 0.0_f32;
    let mut enable_sidechain = false;

    if clipping_samples > 0 || peak_db > -0.3 {
        warnings.push("CLIPPING_OR_HOT_PEAK".to_string());
    }
    if band_energies_db.sub_20_80 > band_energies_db.high_mid_800_4k + 6.0 {
        warnings.push("SUB_MUD_BUILDUP".to_string());
        low_gain_db = -2.5;
        enable_sidechain = true;
    }
    if band_energies_db.low_mid_250_800 > band_energies_db.high_mid_800_4k + 5.0 {
        warnings.push("BOXINESS_LOW_MIDS".to_string());
        mid_gain_db = -2.0;
    }
    if band_energies_db.air_4k_14k < band_energies_db.low_mid_250_800 - 18.0 {
        warnings.push("DARK_LACKS_AIR".to_string());
        high_gain_db = 2.5;
    }
    if crest_factor_db < 4.0 && rms_db > -40.0 {
        warnings.push("OVER_COMPRESSED_LOW_PUNCH".to_string());
    }
    if stereo_correlation < 0.1 {
        warnings.push("STEREO_PHASE_ISSUE".to_string());
    }
    let master_trim_db = if peak_db > -1.0 { (-1.0 - peak_db).clamp(-12.0, 0.0) } else if peak_db < -9.0 && peak_db > -60.0 { (-1.5 - peak_db).clamp(0.0, 9.0) } else { 0.0 };

    MixAnalysisReport {
        duration_secs,
        peak_db,
        rms_db,
        crest_factor_db,
        stereo_correlation,
        clipping_samples,
        band_energies_db,
        onset_density_per_sec,
        dominant_pitch_classes,
        warnings,
        suggested_eq: SuggestedEq {
            low_gain_db,
            mid_gain_db,
            high_gain_db,
            master_trim_db,
            enable_sidechain,
        },
    }
}

pub fn analyze_wav_file(rel_path: &str) -> Result<MixAnalysisReport, String> {
    crate::path_safety::validate_relative(rel_path, &["wav"])?;
    let safe = crate::path_safety::resolve_relative(rel_path)?;
    let mut f = File::open(&safe).map_err(|e| format!("Failed to open '{}': {}", rel_path, e))?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).map_err(|e| format!("Failed to read '{}': {}", rel_path, e))?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("Invalid WAV header".to_string());
    }
    let channels = u16::from_le_bytes([bytes[22], bytes[23]]) as usize;
    let sample_rate = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
    let mut samples = Vec::new();
    let mut i = 44usize;
    if channels == 2 {
        while i + 3 < bytes.len() {
            let l = i16::from_le_bytes([bytes[i], bytes[i + 1]]) as f32 / 32768.0;
            let r = i16::from_le_bytes([bytes[i + 2], bytes[i + 3]]) as f32 / 32768.0;
            samples.push((l, r));
            i += 4;
        }
    } else if channels == 1 {
        while i + 1 < bytes.len() {
            let m = i16::from_le_bytes([bytes[i], bytes[i + 1]]) as f32 / 32768.0;
            samples.push((m, m));
            i += 2;
        }
    }
    Ok(analyze_stereo_buffer(&samples, sample_rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_audio_analysis_detects_pitch_and_clipping() {
        let sr = 44100u32;
        let n = 44100usize;
        let mut clean = Vec::with_capacity(n);
        let mut hot = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f32 / sr as f32;
            let s = (2.0 * PI * 440.0 * t).sin() * 0.4; // A4
            clean.push((s, s));
            hot.push((s * 3.0, s * 3.0));
        }
        let rep_clean = analyze_stereo_buffer(&clean, sr);
        assert!(rep_clean.dominant_pitch_classes.iter().any(|p| p == "A"));
        assert_eq!(rep_clean.clipping_samples, 0);

        let rep_hot = analyze_stereo_buffer(&hot, sr);
        assert!(rep_hot.clipping_samples > 0);
        assert!(rep_hot.warnings.iter().any(|w| w == "CLIPPING_OR_HOT_PEAK"));
    }
}
