use std::f32::consts::PI;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use hecs::World;
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

use crate::vrm::loader::VrmAvatar;

/// Normalized weights (0.0..=1.0) for the 5 standard VRM vowel visemes.
#[derive(Debug, Clone, Copy, Default)]
pub struct VowelWeights {
    pub aa: f32,
    pub ih: f32,
    pub ou: f32,
    pub ee: f32,
    pub oh: f32,
}

#[derive(Debug, Clone)]
pub struct LipsyncConfig {
    pub enabled: bool,
    /// When false (e.g. external VMC tracking active), microphone yields mouth control.
    pub override_active: bool,
    /// Minimum RMS threshold to open the mouth (filters background fan/keyboard noise).
    pub noise_gate: f32,
    /// Vocal envelope amplification.
    pub gain: f32,
    /// Attack smoothing time in milliseconds.
    pub attack_ms: f32,
    /// Release smoothing time in milliseconds.
    pub release_ms: f32,
}

impl Default for LipsyncConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            override_active: true,
            noise_gate: 0.015,
            gain: 2.5,
            attack_ms: 18.0,
            release_ms: 85.0,
        }
    }
}

/// 2nd-order IIR Biquad digital filter (zero allocations, minimal state).
#[derive(Debug, Clone, Copy, Default)]
struct BiquadFilter {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl BiquadFilter {
    fn low_pass(sample_rate: f32, cutoff_hz: f32, q: f32) -> Self {
        let w0 = 2.0 * PI * (cutoff_hz / sample_rate).clamp(0.001, 0.49);
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);

        let b0 = (1.0 - cos_w0) * 0.5;
        let b1 = 1.0 - cos_w0;
        let b2 = (1.0 - cos_w0) * 0.5;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn band_pass(sample_rate: f32, center_hz: f32, q: f32) -> Self {
        let w0 = 2.0 * PI * (center_hz / sample_rate).clamp(0.001, 0.49);
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);

        let b0 = alpha;
        let b1 = 0.0;
        let b2 = -alpha;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn high_pass(sample_rate: f32, cutoff_hz: f32, q: f32) -> Self {
        let w0 = 2.0 * PI * (cutoff_hz / sample_rate).clamp(0.001, 0.49);
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);

        let b0 = (1.0 + cos_w0) * 0.5;
        let b1 = -(1.0 + cos_w0);
        let b2 = (1.0 + cos_w0) * 0.5;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Formant DSP processor independent of hardware audio thread.
pub struct LipsyncAnalyzer {
    low_filter: BiquadFilter,
    mid_filter: BiquadFilter,
    high_filter: BiquadFilter,
    current_weights: VowelWeights,
    last_rms: f32,
}

impl LipsyncAnalyzer {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        Self {
            low_filter: BiquadFilter::low_pass(sr, 500.0, 0.707),
            mid_filter: BiquadFilter::band_pass(sr, 1100.0, 1.0),
            high_filter: BiquadFilter::high_pass(sr, 1850.0, 0.707),
            current_weights: VowelWeights::default(),
            last_rms: 0.0,
        }
    }

    /// Processes a batch of mono samples and updates smoothed vowel visemes.
    pub fn process_samples(
        &mut self,
        samples: &[f32],
        config: &LipsyncConfig,
        dt: f32,
    ) -> VowelWeights {
        if samples.is_empty() {
            self.smooth_towards(VowelWeights::default(), config, dt);
            return self.current_weights;
        }

        let mut sum_sq = 0.0_f32;
        let mut low_sq = 0.0_f32;
        let mut mid_sq = 0.0_f32;
        let mut high_sq = 0.0_f32;

        for &s in samples {
            sum_sq += s * s;
            let l = self.low_filter.process(s);
            let m = self.mid_filter.process(s);
            let h = self.high_filter.process(s);

            low_sq += l * l;
            mid_sq += m * m;
            high_sq += h * h;
        }

        let inv_n = 1.0 / (samples.len() as f32);
        let rms = (sum_sq * inv_n).sqrt();
        self.last_rms = rms;

        let target = if !config.enabled || rms < config.noise_gate {
            VowelWeights::default()
        } else {
            let effective_level = ((rms - config.noise_gate) * config.gain).clamp(0.0, 1.0);
            let total_band = (low_sq + mid_sq + high_sq).max(1e-9);

            let r_low = low_sq / total_band;
            let r_mid = mid_sq / total_band;
            let r_high = high_sq / total_band;

            let raw_aa = (r_mid * 1.45).clamp(0.0, 1.0);
            let raw_oh = (r_low * 0.85 + r_mid * 0.45).clamp(0.0, 1.0);
            let raw_ou = (r_low * 1.35 - r_mid * 0.30).clamp(0.0, 1.0);
            let raw_ee = (r_high * 1.15 + r_mid * 0.30).clamp(0.0, 1.0);
            let raw_ih = (r_high * 1.45 - r_low * 0.25).clamp(0.0, 1.0);

            let sum_v = (raw_aa + raw_oh + raw_ou + raw_ee + raw_ih).max(1.0);
            let norm = effective_level / sum_v;

            VowelWeights {
                aa: raw_aa * norm,
                ih: raw_ih * norm,
                ou: raw_ou * norm,
                ee: raw_ee * norm,
                oh: raw_oh * norm,
            }
        };

        self.smooth_towards(target, config, dt);
        self.current_weights
    }

    fn smooth_towards(&mut self, target: VowelWeights, config: &LipsyncConfig, dt: f32) {
        let clamped_dt = dt.clamp(0.0001, 0.05);
        self.current_weights.aa = smooth_value(self.current_weights.aa, target.aa, config, clamped_dt);
        self.current_weights.ih = smooth_value(self.current_weights.ih, target.ih, config, clamped_dt);
        self.current_weights.ou = smooth_value(self.current_weights.ou, target.ou, config, clamped_dt);
        self.current_weights.ee = smooth_value(self.current_weights.ee, target.ee, config, clamped_dt);
        self.current_weights.oh = smooth_value(self.current_weights.oh, target.oh, config, clamped_dt);
    }

    pub fn last_rms(&self) -> f32 {
        self.last_rms
    }

    pub fn weights(&self) -> VowelWeights {
        self.current_weights
    }
}

#[inline]
fn smooth_value(current: f32, target: f32, config: &LipsyncConfig, dt: f32) -> f32 {
    let time_ms = if target > current {
        config.attack_ms.max(1.0)
    } else {
        config.release_ms.max(1.0)
    };
    let tau = time_ms * 0.001;
    let alpha = 1.0 - (-dt / tau).exp();
    current + (target - current) * alpha
}

/// Lock-free `cpal` + `ringbuf` microphone capture and formant analyzer.
pub struct MicrophoneLipsync {
    _stream: Stream,
    consumer: HeapCons<f32>,
    scratch_buf: Vec<f32>,
    pub analyzer: LipsyncAnalyzer,
    pub config: LipsyncConfig,
    pub device_name: String,
}

impl MicrophoneLipsync {
    /// Lists available audio input device names on the host.
    pub fn list_input_devices() -> Vec<String> {
        let host = cpal::default_host();
        let Ok(devices) = host.input_devices() else {
            return Vec::new();
        };
        devices
            .enumerate()
            .map(|(idx, d)| d.name().unwrap_or_else(|_| format!("Mic {}", idx + 1)))
            .collect()
    }

    /// Opens the default system microphone with a lock-free ring buffer.
    pub fn start_default() -> Result<Self, String> {
        Self::start_by_name(None)
    }

    /// Opens a specific input device by name, or the default input device if `None`.
    pub fn start_by_name(target_name: Option<&str>) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = if let Some(name) = target_name {
            host.input_devices()
                .ok()
                .and_then(|mut devs| devs.find(|d| d.name().ok().as_deref() == Some(name)))
                .or_else(|| host.default_input_device())
        } else {
            host.default_input_device()
        }
        .ok_or_else(|| "No audio input device found".to_string())?;

        let device_name = device.name().unwrap_or_else(|_| "Default Mic".to_string());
        let supported = device
            .default_input_config()
            .map_err(|e| format!("Failed to get default input config: {e}"))?;

        let sample_rate = supported.sample_rate().0 as f32;
        let channels = supported.channels() as usize;
        let sample_format = supported.sample_format();
        let stream_config: StreamConfig = supported.into();

        let rb = HeapRb::<f32>::new(4096);
        let (mut producer, consumer) = rb.split();

        let err_fn = |err| eprintln!("[vrm::lipsync] Audio input stream error: {err}");

        let stream = match sample_format {
            SampleFormat::F32 => device.build_input_stream(
                &stream_config,
                move |data: &[f32], _| push_interleaved_f32(data, channels, &mut producer),
                err_fn,
                None,
            ),
            SampleFormat::I16 => device.build_input_stream(
                &stream_config,
                move |data: &[i16], _| {
                    push_interleaved_converted(data, channels, &mut producer, |s| {
                        s as f32 / i16::MAX as f32
                    })
                },
                err_fn,
                None,
            ),
            SampleFormat::U16 => device.build_input_stream(
                &stream_config,
                move |data: &[u16], _| {
                    push_interleaved_converted(data, channels, &mut producer, |s| {
                        (s as f32 - 32768.0) / 32768.0
                    })
                },
                err_fn,
                None,
            ),
            other => return Err(format!("Unsupported sample format: {other:?}")),
        }
        .map_err(|e| format!("Failed to build input stream: {e}"))?;

        stream
            .play()
            .map_err(|e| format!("Failed to start microphone capture: {e}"))?;

        Ok(Self {
            _stream: stream,
            consumer,
            scratch_buf: Vec::with_capacity(4096),
            analyzer: LipsyncAnalyzer::new(sample_rate),
            config: LipsyncConfig::default(),
            device_name,
        })
    }

    /// Drains all available samples from the ring buffer and updates vowel weights.
    pub fn update(&mut self, dt: f32) -> VowelWeights {
        self.scratch_buf.clear();
        while let Some(sample) = self.consumer.try_pop() {
            self.scratch_buf.push(sample);
        }
        self.analyzer
            .process_samples(&self.scratch_buf, &self.config, dt)
    }
}

#[inline]
fn push_interleaved_f32(data: &[f32], channels: usize, producer: &mut HeapProd<f32>) {
    if channels <= 1 {
        for &s in data {
            let _ = producer.try_push(s);
        }
    } else {
        let inv_ch = 1.0 / (channels as f32);
        for frame in data.chunks_exact(channels) {
            let mono: f32 = frame.iter().sum::<f32>() * inv_ch;
            let _ = producer.try_push(mono);
        }
    }
}

#[inline]
fn push_interleaved_converted<T: Copy, F: Fn(T) -> f32>(
    data: &[T],
    channels: usize,
    producer: &mut HeapProd<f32>,
    convert: F,
) {
    if channels <= 1 {
        for &s in data {
            let _ = producer.try_push(convert(s));
        }
    } else {
        let inv_ch = 1.0 / (channels as f32);
        for frame in data.chunks_exact(channels) {
            let mono: f32 = frame.iter().map(|&s| convert(s)).sum::<f32>() * inv_ch;
            let _ = producer.try_push(mono);
        }
    }
}

#[inline]
fn set_expr_weight(avatar: &mut VrmAvatar, key: &str, val: f32) -> bool {
    if let Some(existing) = avatar.expression_weights.get_mut(key) {
        if (*existing - val).abs() > 1e-4 {
            *existing = val;
            return true;
        }
        false
    } else if val.abs() > 1e-4 {
        avatar.expression_weights.insert(key.to_string(), val);
        true
    } else {
        false
    }
}

/// ECS system that drains microphone samples and updates VRM vowel expression weights.
pub fn update_lipsync_system(world: &mut World, lipsync: &mut MicrophoneLipsync, dt: f32) {
    let weights = lipsync.update(dt);
    if !lipsync.config.enabled || !lipsync.config.override_active {
        return;
    }

    for avatar in world.query_mut::<&mut VrmAvatar>() {
        let mut changed = false;
        changed |= set_expr_weight(avatar, "aa", weights.aa);
        changed |= set_expr_weight(avatar, "ih", weights.ih);
        changed |= set_expr_weight(avatar, "ou", weights.ou);
        changed |= set_expr_weight(avatar, "ee", weights.ee);
        changed |= set_expr_weight(avatar, "oh", weights.oh);
        if changed {
            avatar.weights_dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gen_sine(freq_hz: f32, sample_rate: f32, amplitude: f32, count: usize) -> Vec<f32> {
        (0..count)
            .map(|i| amplitude * (2.0 * PI * freq_hz * (i as f32) / sample_rate).sin())
            .collect()
    }

    #[test]
    fn test_lipsync_formant_bands_and_noise_gate() {
        let sr = 48000.0;
        let cfg = LipsyncConfig {
            enabled: true,
            override_active: true,
            noise_gate: 0.015,
            gain: 2.5,
            attack_ms: 18.0,
            release_ms: 85.0,
        };

        // 1. 300 Hz -> Low band (<500 Hz) => ou / oh predominate
        let mut analyzer_low = LipsyncAnalyzer::new(sr);
        let low_sig = gen_sine(300.0, sr, 0.5, 2048);
        let mut w_low = VowelWeights::default();
        for _ in 0..8 {
            w_low = analyzer_low.process_samples(&low_sig, &cfg, 1.0 / 60.0);
        }
        assert!(
            w_low.ou > w_low.aa && w_low.ou > w_low.ih && w_low.oh > w_low.ih,
            "300Hz should favor ou/oh, got {:?}",
            w_low
        );

        // 2. 1000 Hz -> Mid band (500-1850 Hz) => aa predominates
        let mut analyzer_mid = LipsyncAnalyzer::new(sr);
        let mid_sig = gen_sine(1000.0, sr, 0.5, 2048);
        let mut w_mid = VowelWeights::default();
        for _ in 0..8 {
            w_mid = analyzer_mid.process_samples(&mid_sig, &cfg, 1.0 / 60.0);
        }
        assert!(
            w_mid.aa > w_mid.ou && w_mid.aa > w_mid.ih && w_mid.aa > w_mid.ee,
            "1000Hz should favor aa, got {:?}",
            w_mid
        );

        // 3. 2800 Hz -> High band (>1850 Hz) => ih / ee predominate
        let mut analyzer_high = LipsyncAnalyzer::new(sr);
        let high_sig = gen_sine(2800.0, sr, 0.5, 2048);
        let mut w_high = VowelWeights::default();
        for _ in 0..8 {
            w_high = analyzer_high.process_samples(&high_sig, &cfg, 1.0 / 60.0);
        }
        assert!(
            w_high.ih > w_high.aa && w_high.ih > w_high.ou && w_high.ee > w_high.ou,
            "2800Hz should favor ih/ee, got {:?}",
            w_high
        );

        // 4. Signal below noise_gate -> weights remain 0.0
        let mut analyzer_quiet = LipsyncAnalyzer::new(sr);
        let quiet_sig = gen_sine(1000.0, sr, 0.005, 2048);
        let w_quiet = analyzer_quiet.process_samples(&quiet_sig, &cfg, 1.0 / 60.0);
        assert!(
            w_quiet.aa == 0.0
                && w_quiet.ih == 0.0
                && w_quiet.ou == 0.0
                && w_quiet.ee == 0.0
                && w_quiet.oh == 0.0,
            "Quiet signal below noise_gate should yield zero weights, got {:?}",
            w_quiet
        );
    }
}
