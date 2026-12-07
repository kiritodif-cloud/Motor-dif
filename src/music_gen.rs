use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;
use std::io::Write;

pub const SAMPLE_RATE: u32 = 44100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scale {
    Phrygian,
    Dorian,
    Aeolian,
    Lydian,
}

impl Scale {
    pub fn intervals(&self) -> [i32; 7] {
        match self {
            Scale::Phrygian => [0, 1, 3, 5, 7, 8, 10],
            Scale::Dorian => [0, 2, 3, 5, 7, 9, 10],
            Scale::Aeolian => [0, 2, 3, 5, 7, 8, 10],
            Scale::Lydian => [0, 2, 4, 6, 7, 9, 11],
        }
    }

    pub fn degree_to_freq(&self, root_midi: i32, degree: i32) -> f32 {
        let iv = self.intervals();
        let oct = degree.div_euclid(7);
        let idx = degree.rem_euclid(7) as usize;
        let midi = root_midi + oct * 12 + iv[idx];
        440.0 * 2.0_f32.powf((midi as f32 - 69.0) / 12.0)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Adsr {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
}

impl Adsr {
    pub fn eval(&self, t: f32, note_len: f32) -> f32 {
        if t < 0.0 || t > note_len + self.release {
            return 0.0;
        }
        if t < self.attack {
            return (t / self.attack.max(0.001)).clamp(0.0, 1.0);
        }
        let after_a = t - self.attack;
        if after_a < self.decay && t < note_len {
            let d = after_a / self.decay.max(0.001);
            return 1.0 - (1.0 - self.sustain) * d.clamp(0.0, 1.0);
        }
        if t < note_len {
            return self.sustain;
        }
        let rel_t = t - note_len;
        let r = 1.0 - (rel_t / self.release.max(0.001)).clamp(0.0, 1.0);
        self.sustain * r
    }
}

#[derive(Debug, Clone, Copy)]
pub enum OscKind {
    Sine,
    Saw,
    Pulse(f32),
    NoiseWhite,
    NoisePink,
}

struct PinkNoise {
    b0: f32,
    b1: f32,
    b2: f32,
    state: u32,
}

impl PinkNoise {
    fn new(seed: u32) -> Self {
        Self { b0: 0.0, b1: 0.0, b2: 0.0, state: seed.max(1) }
    }

    fn next_white(&mut self) -> f32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        ((x & 0x00ff_ffff) as f32 / 8_388_607.5) - 1.0
    }

    fn next_pink(&mut self) -> f32 {
        let w = self.next_white();
        self.b0 = 0.99765 * self.b0 + w * 0.0990460;
        self.b1 = 0.96300 * self.b1 + w * 0.2965164;
        self.b2 = 0.57000 * self.b2 + w * 1.0526913;
        (self.b0 + self.b1 + self.b2 + w * 0.1848) * 0.22
    }
}

fn eval_osc(kind: OscKind, phase: f32, noise: &mut PinkNoise) -> f32 {
    let p = phase.rem_euclid(1.0);
    match kind {
        OscKind::Sine => (p * TAU).sin(),
        OscKind::Saw => 2.0 * p - 1.0,
        OscKind::Pulse(width) => {
            let w = width.clamp(0.05, 0.95);
            if p < w { 1.0 } else { -1.0 }
        }
        OscKind::NoiseWhite => noise.next_white(),
        OscKind::NoisePink => noise.next_pink(),
    }
}

struct LowPassFilter {
    low: f32,
    band: f32,
}

impl LowPassFilter {
    fn new() -> Self {
        Self { low: 0.0, band: 0.0 }
    }

    fn process(&mut self, input: f32, cutoff_hz: f32, resonance: f32) -> f32 {
        let f = (2.0 * (std::f32::consts::PI * cutoff_hz.clamp(30.0, 18000.0) / SAMPLE_RATE as f32).sin()).clamp(0.001, 0.9);
        let q = (1.0 - resonance.clamp(0.0, 0.92)).max(0.08);
        // 2-step oversampling for stability at high cutoffs
        for _ in 0..2 {
            let high = input - self.low - q * self.band;
            self.band += f * 0.5 * high;
            self.low += f * 0.5 * self.band;
        }
        self.low
    }
}

struct StereoDelay {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    idx_l: usize,
    idx_r: usize,
    feedback: f32,
    mix: f32,
}

impl StereoDelay {
    fn new(delay_l_secs: f32, delay_r_secs: f32, feedback: f32, mix: f32) -> Self {
        let nl = ((delay_l_secs * SAMPLE_RATE as f32) as usize).max(1);
        let nr = ((delay_r_secs * SAMPLE_RATE as f32) as usize).max(1);
        Self {
            buf_l: vec![0.0; nl],
            buf_r: vec![0.0; nr],
            idx_l: 0,
            idx_r: 0,
            feedback: feedback.clamp(0.0, 0.75),
            mix: mix.clamp(0.0, 0.65),
        }
    }

    fn process(&mut self, in_l: f32, in_r: f32) -> (f32, f32) {
        let dl = self.buf_l[self.idx_l];
        let dr = self.buf_r[self.idx_r];
        self.buf_l[self.idx_l] = (in_l + dr * self.feedback).clamp(-1.5, 1.5);
        self.buf_r[self.idx_r] = (in_r + dl * self.feedback).clamp(-1.5, 1.5);
        self.idx_l = (self.idx_l + 1) % self.buf_l.len();
        self.idx_r = (self.idx_r + 1) % self.buf_r.len();
        (
            in_l * (1.0 - self.mix) + dl * self.mix,
            in_r * (1.0 - self.mix) + dr * self.mix,
        )
    }
}

#[derive(Debug, Clone)]
pub struct TrackPresetConfig {
    pub scale: Scale,
    pub root_midi: i32,
    pub pad_cutoff: f32,
    pub pulse_width: f32,
    pub delay_mix: f32,
}

pub fn get_track_preset(preset: &str) -> TrackPresetConfig {
    match preset.trim().to_lowercase().as_str() {
        "cyber_surveillance" => TrackPresetConfig {
            scale: Scale::Dorian,
            root_midi: 45, // A2
            pad_cutoff: 900.0,
            pulse_width: 0.32,
            delay_mix: 0.25,
        },
        "cosmic_ambient" => TrackPresetConfig {
            scale: Scale::Lydian,
            root_midi: 48, // C3
            pad_cutoff: 1250.0,
            pulse_width: 0.45,
            delay_mix: 0.38,
        },
        "industrial_boss" => TrackPresetConfig {
            scale: Scale::Phrygian,
            root_midi: 40, // E2
            pad_cutoff: 1400.0,
            pulse_width: 0.22,
            delay_mix: 0.18,
        },
        _ => TrackPresetConfig {
            // "tense_stealth"
            scale: Scale::Aeolian,
            root_midi: 43, // G2
            pad_cutoff: 750.0,
            pulse_width: 0.35,
            delay_mix: 0.30,
        },
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MusicTrackResult {
    pub name: String,
    pub preset: String,
    pub bpm: f32,
    pub bars: u32,
    pub ambient_path: String,
    pub tension_path: String,
    pub action_path: String,
    pub duration_secs: f32,
}

pub fn write_stereo_wav(path: &std::path::Path, stereo: &[(f32, f32)]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Dir create error: {}", e))?;
    }
    let num_channels: u16 = 2;
    let bits_per_sample: u16 = 16;
    let byte_rate = SAMPLE_RATE * num_channels as u32 * (bits_per_sample as u32 / 8);
    let block_align = num_channels * (bits_per_sample / 8);
    let data_len = (stereo.len() * 4) as u32;
    let total_len = 36 + data_len;

    let mut buf = Vec::with_capacity(44 + data_len as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&total_len.to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&num_channels.to_le_bytes());
    buf.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    buf.extend_from_slice(&byte_rate.to_le_bytes());
    buf.extend_from_slice(&block_align.to_le_bytes());
    buf.extend_from_slice(&bits_per_sample.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());

    for &(l, r) in stereo {
        let sl = (l.clamp(-1.0, 1.0) * 32000.0) as i16;
        let sr = (r.clamp(-1.0, 1.0) * 32000.0) as i16;
        buf.extend_from_slice(&sl.to_le_bytes());
        buf.extend_from_slice(&sr.to_le_bytes());
    }

    let mut f = std::fs::File::create(path).map_err(|e| format!("Failed to create WAV '{}': {}", path.display(), e))?;
    f.write_all(&buf).map_err(|e| format!("Failed to write WAV '{}': {}", path.display(), e))
}

pub fn generate_music_track_stems(
    name: &str,
    preset: &str,
    bpm: f32,
    bars: u32,
    seed: u32,
) -> Result<MusicTrackResult, String> {
    let clean_name = crate::path_safety::validate_name(name, &[])?;
    let ambient_rel = crate::path_safety::validate_relative(&format!("assets/audio/{}_ambient.wav", clean_name), &["wav"])?;
    let tension_rel = crate::path_safety::validate_relative(&format!("assets/audio/{}_tension.wav", clean_name), &["wav"])?;
    let action_rel = crate::path_safety::validate_relative(&format!("assets/audio/{}_action.wav", clean_name), &["wav"])?;

    let cfg = get_track_preset(preset);
    let bpm_clamped = bpm.clamp(40.0, 220.0);
    let bars_clamped = bars.clamp(1, 32);
    let beat_secs = 60.0 / bpm_clamped;
    let total_beats = (bars_clamped * 4) as f32;
    let duration_secs = total_beats * beat_secs;
    let num_frames = (duration_secs * SAMPLE_RATE as f32).round() as usize;

    let mut ambient_buf = vec![(0.0_f32, 0.0_f32); num_frames];
    let mut tension_buf = vec![(0.0_f32, 0.0_f32); num_frames];
    let mut action_buf = vec![(0.0_f32, 0.0_f32); num_frames];

    let mut noise_amb = PinkNoise::new(seed.wrapping_add(1));
    let mut noise_ten = PinkNoise::new(seed.wrapping_add(2));
    let mut noise_act = PinkNoise::new(seed.wrapping_add(3));

    let mut lpf_pad_l = LowPassFilter::new();
    let mut lpf_pad_r = LowPassFilter::new();
    let mut lpf_sub = LowPassFilter::new();
    let mut lpf_arp = LowPassFilter::new();
    let mut lpf_snare = LowPassFilter::new();
    let mut lpf_lead = LowPassFilter::new();

    let mut delay_amb = StereoDelay::new(beat_secs * 0.75, beat_secs * 0.5, 0.35, cfg.delay_mix);
    let mut delay_ten = StereoDelay::new(beat_secs * 0.5, beat_secs * 0.375, 0.32, cfg.delay_mix * 0.85);
    let mut delay_act = StereoDelay::new(beat_secs * 0.375, beat_secs * 0.25, 0.25, cfg.delay_mix * 0.65);

    let pad_adsr = Adsr { attack: 0.45, decay: 0.4, sustain: 0.75, release: 0.5 };
    let arp_adsr = Adsr { attack: 0.01, decay: 0.12, sustain: 0.25, release: 0.08 };
    let lead_adsr = Adsr { attack: 0.02, decay: 0.18, sustain: 0.55, release: 0.14 };

    let bar_secs = beat_secs * 4.0;
    let eighth_secs = beat_secs * 0.5;
    let sixteenth_secs = beat_secs * 0.25;
    let chord_roots = [0, 3, 5, 4];
    let arp_degrees = [0, 2, 4, 6, 4, 2, 3, 5];
    let lead_degrees = [7, 9, 8, 7, 11, 10, 9, 7];

    let mut ph_pad1 = 0.0_f32;
    let mut ph_pad2 = 0.0_f32;
    let mut ph_sub = 0.0_f32;
    let mut ph_arp = 0.0_f32;
    let mut ph_pulse = 0.0_f32;
    let mut ph_lead = 0.0_f32;
    let mut ph_kick = 0.0_f32;

    for i in 0..num_frames {
        let t = i as f32 / SAMPLE_RATE as f32;
        let bar_idx = (t / bar_secs).floor() as usize;
        let t_in_bar = t - bar_idx as f32 * bar_secs;
        let root_deg = chord_roots[bar_idx % chord_roots.len()];

        // 1. AMBIENT STEM: detuned warm pad + slow sub-bass
        let f_pad = cfg.scale.degree_to_freq(cfg.root_midi + 12, root_deg);
        let f_sub = cfg.scale.degree_to_freq(cfg.root_midi - 12, root_deg);
        ph_pad1 += f_pad / SAMPLE_RATE as f32;
        ph_pad2 += (f_pad * 1.004) / SAMPLE_RATE as f32;
        ph_sub += f_sub / SAMPLE_RATE as f32;

        let pad_env = pad_adsr.eval(t_in_bar, (bar_secs - 0.55).max(0.5));
        let raw_pad_l = (eval_osc(OscKind::Saw, ph_pad1, &mut noise_amb) * 0.55
            + eval_osc(OscKind::NoisePink, 0.0, &mut noise_amb) * 0.06) * pad_env;
        let raw_pad_r = (eval_osc(OscKind::Saw, ph_pad2, &mut noise_amb) * 0.55
            + eval_osc(OscKind::NoisePink, 0.0, &mut noise_amb) * 0.06) * pad_env;
        let pad_l = lpf_pad_l.process(raw_pad_l, cfg.pad_cutoff, 0.35);
        let pad_r = lpf_pad_r.process(raw_pad_r, cfg.pad_cutoff, 0.35);
        let sub_sig = lpf_sub.process(eval_osc(OscKind::Sine, ph_sub, &mut noise_amb) * 0.42 * pad_env, 180.0, 0.2);
        let (amb_l, amb_r) = delay_amb.process((pad_l + sub_sig) * 0.55, (pad_r + sub_sig) * 0.55);
        ambient_buf[i] = (amb_l.clamp(-0.95, 0.95), amb_r.clamp(-0.95, 0.95));

        // 2. TENSION STEM: filtered rhythmic pulse + scale arpeggio
        let step8 = (t / eighth_secs).floor() as usize;
        let t_in_8 = t - step8 as f32 * eighth_secs;
        let arp_deg = root_deg + arp_degrees[(step8 + (seed as usize)) % arp_degrees.len()];
        let f_arp = cfg.scale.degree_to_freq(cfg.root_midi + 12, arp_deg);
        ph_arp += f_arp / SAMPLE_RATE as f32;
        ph_pulse += (f_sub * 2.0) / SAMPLE_RATE as f32;

        let arp_env = arp_adsr.eval(t_in_8, eighth_secs * 0.72);
        let pulse_env = arp_adsr.eval(t % sixteenth_secs, sixteenth_secs * 0.55);
        let arp_sig = lpf_arp.process(eval_osc(OscKind::Pulse(cfg.pulse_width), ph_arp, &mut noise_ten) * arp_env * 0.42, 1600.0 + arp_env * 1400.0, 0.45);
        let pulse_sig = eval_osc(OscKind::Pulse(0.25), ph_pulse, &mut noise_ten) * pulse_env * 0.20;
        let (ten_l, ten_r) = delay_ten.process(arp_sig * 0.8 + pulse_sig, arp_sig * 1.0 + pulse_sig);
        tension_buf[i] = (ten_l.clamp(-0.95, 0.95), ten_r.clamp(-0.95, 0.95));

        // 3. ACTION STEM: synthesized kick, snare, hi-hat + lead melody
        let step16 = (t / sixteenth_secs).floor() as usize;
        let t_in_16 = t - step16 as f32 * sixteenth_secs;
        let pat_idx = step16 % 16;

        // Kick on beats 0, 4, 8, 12 (+ syncopation 10)
        let t_kick = t % beat_secs;
        let kick = if t_kick < 0.18 {
            let f_k = 48.0 + 135.0 * (-t_kick * 32.0).exp();
            ph_kick += f_k / SAMPLE_RATE as f32;
            (ph_kick * TAU).sin() * (-t_kick * 16.0).exp() * 0.65
        } else {
            ph_kick = 0.0;
            0.0
        };

        // Snare on beats 4 and 12 (2 & 4)
        let snare = if (pat_idx == 4 || pat_idx == 12) && t_in_16 < 0.14 {
            let sn = eval_osc(OscKind::NoiseWhite, 0.0, &mut noise_act);
            lpf_snare.process(sn, 2800.0, 0.3) * (-t_in_16 * 22.0).exp() * 0.45
        } else {
            0.0
        };

        // Hi-hat on offbeats
        let hat = if pat_idx % 2 == 1 && t_in_16 < 0.05 {
            eval_osc(OscKind::NoiseWhite, 0.0, &mut noise_act) * (-t_in_16 * 65.0).exp() * 0.18
        } else {
            0.0
        };

        // Lead melody
        let lead_step = (t / beat_secs).floor() as usize;
        let t_in_beat = t - lead_step as f32 * beat_secs;
        let lead_deg = root_deg + lead_degrees[(lead_step + (seed as usize)) % lead_degrees.len()];
        let f_lead = cfg.scale.degree_to_freq(cfg.root_midi + 24, lead_deg);
        ph_lead += f_lead / SAMPLE_RATE as f32;
        let lead_env = lead_adsr.eval(t_in_beat, beat_secs * 0.75);
        let lead_sig = lpf_lead.process(eval_osc(OscKind::Saw, ph_lead, &mut noise_act) * lead_env * 0.30, 2600.0, 0.35);

        let (dl, dr) = delay_act.process(lead_sig + snare * 0.5, lead_sig * 0.85 + snare * 0.5);
        let act_l = (kick + hat + dl).clamp(-0.95, 0.95);
        let act_r = (kick + hat + dr).clamp(-0.95, 0.95);
        action_buf[i] = (act_l, act_r);
    }

    let amb_abs = crate::path_safety::resolve_relative(&ambient_rel)?;
    let ten_abs = crate::path_safety::resolve_relative(&tension_rel)?;
    let act_abs = crate::path_safety::resolve_relative(&action_rel)?;
    write_stereo_wav(&amb_abs, &ambient_buf)?;
    write_stereo_wav(&ten_abs, &tension_buf)?;
    write_stereo_wav(&act_abs, &action_buf)?;

    Ok(MusicTrackResult {
        name: clean_name,
        preset: preset.to_string(),
        bpm: bpm_clamped,
        bars: bars_clamped,
        ambient_path: ambient_rel,
        tension_path: tension_rel,
        action_path: action_rel,
        duration_secs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn test_music_gen_path_traversal_rejected() {
        assert!(generate_music_track_stems("../evil", "cyber_surveillance", 120.0, 2, 1).is_err());
        assert!(generate_music_track_stems("sub/evil", "cosmic_ambient", 120.0, 2, 1).is_err());
    }

    #[test]
    fn test_music_gen_three_synced_stems_and_scales() {
        assert_eq!(Scale::Phrygian.intervals(), [0, 1, 3, 5, 7, 8, 10]);
        assert_eq!(Scale::Dorian.intervals(), [0, 2, 3, 5, 7, 9, 10]);
        assert_eq!(Scale::Aeolian.intervals(), [0, 2, 3, 5, 7, 8, 10]);
        assert_eq!(Scale::Lydian.intervals(), [0, 2, 4, 6, 7, 9, 11]);

        let res = generate_music_track_stems("test_synth_track", "cyber_surveillance", 120.0, 1, 7)
            .expect("Music stem generation should succeed");
        let p_amb = Path::new(&res.ambient_path);
        let p_ten = Path::new(&res.tension_path);
        let p_act = Path::new(&res.action_path);
        assert!(p_amb.exists() && p_ten.exists() && p_act.exists());
        let b_amb = std::fs::read(p_amb).unwrap();
        let b_ten = std::fs::read(p_ten).unwrap();
        let b_act = std::fs::read(p_act).unwrap();
        assert_eq!(&b_amb[0..4], b"RIFF");
        assert_eq!(&b_amb[8..12], b"WAVE");
        assert_eq!(b_amb.len(), b_ten.len());
        assert_eq!(b_amb.len(), b_act.len());
        let _ = std::fs::remove_file(p_amb);
        let _ = std::fs::remove_file(p_ten);
        let _ = std::fs::remove_file(p_act);
    }
}
