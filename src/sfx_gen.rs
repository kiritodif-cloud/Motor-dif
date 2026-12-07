use serde::Serialize;
use std::f32::consts::PI;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

const SAMPLE_RATE: u32 = 44_100;

#[derive(Debug, Clone, Serialize)]
pub struct SfxGenResult {
    pub name: String,
    pub preset: String,
    pub path: String,
    pub duration_secs: f32,
}

struct Rng(u64);
impl Rng {
    fn new(seed: u32) -> Self {
        Self((seed as u64).wrapping_add(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next_u32(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
    fn next_f32(&mut self) -> f32 {
        (self.next_u32() as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

fn adsr_env(t: f32, dur: f32, a: f32, d: f32, s: f32, r: f32) -> f32 {
    if t < 0.0 || t >= dur {
        return 0.0;
    }
    let rel_start = (dur - r).max(a + d);
    if t < a {
        t / a.max(1e-4)
    } else if t < a + d {
        1.0 - (1.0 - s) * ((t - a) / d.max(1e-4))
    } else if t < rel_start {
        s
    } else {
        s * (1.0 - ((t - rel_start) / r.max(1e-4))).clamp(0.0, 1.0)
    }
}

fn write_stereo_wav(path: &Path, samples: &[(f32, f32)]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create dir: {}", e))?;
    }
    let mut f = File::create(path).map_err(|e| format!("Failed to create '{}': {}", path.display(), e))?;
    let data_bytes = (samples.len() * 4) as u32;
    let riff_size = 36 + data_bytes;
    f.write_all(b"RIFF").map_err(|e| e.to_string())?;
    f.write_all(&riff_size.to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(b"WAVEfmt ").map_err(|e| e.to_string())?;
    f.write_all(&16u32.to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(&1u16.to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(&2u16.to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(&SAMPLE_RATE.to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(&(SAMPLE_RATE * 4).to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(&4u16.to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(&16u16.to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(b"data").map_err(|e| e.to_string())?;
    f.write_all(&data_bytes.to_le_bytes()).map_err(|e| e.to_string())?;
    for &(l, r) in samples {
        let li = (l.clamp(-1.0, 1.0) * 32767.0) as i16;
        let ri = (r.clamp(-1.0, 1.0) * 32767.0) as i16;
        f.write_all(&li.to_le_bytes()).map_err(|e| e.to_string())?;
        f.write_all(&ri.to_le_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn generate_sfx_wav(name: &str, preset: &str, seed: u32) -> Result<SfxGenResult, String> {
    let clean = crate::path_safety::validate_name(name, &[])?;
    let p_lower = preset.trim().to_lowercase();
    let dur = match p_lower.as_str() {
        "footstep_concrete" | "footstep_metal" => 0.22,
        "terminal_beep" => 0.18,
        "gunshot_suppressed" => 0.28,
        "door_hydraulic" => 0.85,
        "alarm_loop" => 1.00,
        "glass_break" => 0.55,
        _ => return Err(format!("Unknown SFX preset '{}'. Valid: footstep_concrete, footstep_metal, door_hydraulic, terminal_beep, alarm_loop, gunshot_suppressed, glass_break", preset)),
    };

    let n_samples = (dur * SAMPLE_RATE as f32) as usize;
    let mut out = vec![(0.0_f32, 0.0_f32); n_samples];
    let mut rng = Rng::new(seed);
    let mut lp_state = 0.0_f32;
    let mut hp_prev_in = 0.0_f32;
    let mut hp_state = 0.0_f32;
    let mut phase = 0.0_f32;
    let mut phase2 = 0.0_f32;

    for (i, sample) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let dt = 1.0 / SAMPLE_RATE as f32;
        let n = rng.next_f32();
        let val = match p_lower.as_str() {
            "footstep_concrete" => {
                let env = adsr_env(t, dur, 0.004, 0.08, 0.15, 0.10);
                lp_state += 0.14 * (n - lp_state);
                let thump = (2.0 * PI * (120.0 - 70.0 * (t / dur)) * t).sin() * adsr_env(t, 0.09, 0.002, 0.04, 0.0, 0.04);
                (lp_state * 0.75 + thump * 0.55) * env
            }
            "footstep_metal" => {
                let env = adsr_env(t, dur, 0.002, 0.07, 0.25, 0.12);
                let clang = (2.0 * PI * 420.0 * t).sin() * 0.4 + (2.0 * PI * 980.0 * t).sin() * 0.25;
                hp_state = 0.85 * (hp_state + n - hp_prev_in);
                hp_prev_in = n;
                (clang + hp_state * 0.35) * env
            }
            "terminal_beep" => {
                let env = adsr_env(t, dur, 0.005, 0.04, 0.6, 0.05);
                let f = if t < dur * 0.5 { 880.0 } else { 1320.0 };
                phase += 2.0 * PI * f * dt;
                (phase.sin() * 0.6 + (phase * 2.0).sin() * 0.15) * env
            }
            "gunshot_suppressed" => {
                let env = adsr_env(t, dur, 0.001, 0.06, 0.1, 0.16);
                lp_state += 0.22 * (n - lp_state);
                let punch = (2.0 * PI * (240.0 * (-t * 18.0).exp() + 55.0) * t).sin();
                (lp_state * 0.85 + punch * 0.45) * env
            }
            "door_hydraulic" => {
                let env = adsr_env(t, dur, 0.05, 0.15, 0.7, 0.25);
                lp_state += 0.09 * (n - lp_state);
                let motor = (2.0 * PI * (65.0 + 35.0 * (t / dur)) * t).sin();
                let hiss = n - lp_state;
                (motor * 0.45 + hiss * 0.35) * env
            }
            "alarm_loop" => {
                let env = adsr_env(t, dur, 0.02, 0.05, 0.9, 0.05);
                let sweep = 620.0 + 260.0 * (2.0 * PI * 2.0 * t).sin();
                phase += 2.0 * PI * sweep * dt;
                phase2 += 2.0 * PI * (sweep * 1.5) * dt;
                (phase.sin() * 0.5 + phase2.sin().tanh() * 0.2) * env
            }
            "glass_break" => {
                let env = adsr_env(t, dur, 0.002, 0.12, 0.2, 0.32);
                hp_state = 0.92 * (hp_state + n - hp_prev_in);
                hp_prev_in = n;
                let shards = (2.0 * PI * 2600.0 * t + rng.next_f32() * 0.5).sin() * 0.35
                    + (2.0 * PI * 4100.0 * t).sin() * 0.25;
                (hp_state * 0.7 + shards) * env
            }
            _ => 0.0,
        };
        let s = (val * 0.85).tanh();
        *sample = (s, s);
    }

    let rel = format!("assets/audio/{}.wav", clean);
    write_stereo_wav(Path::new(&rel), &out)?;
    Ok(SfxGenResult {
        name: clean,
        preset: p_lower,
        path: rel,
        duration_secs: dur,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sfx_presets_generate_valid_wav() {
        for preset in [
            "footstep_concrete",
            "footstep_metal",
            "door_hydraulic",
            "terminal_beep",
            "alarm_loop",
            "gunshot_suppressed",
            "glass_break",
        ] {
            let name = format!("test_sfx_{}", preset);
            let res = generate_sfx_wav(&name, preset, 42).expect("SFX generation failed");
            let p = Path::new(&res.path);
            assert!(p.exists());
            let bytes = fs::read(p).unwrap();
            assert_eq!(&bytes[0..4], b"RIFF");
            assert!(bytes.len() > 44);
            let _ = fs::remove_file(p);
        }
        assert!(generate_sfx_wav("../bad", "terminal_beep", 1).is_err());
    }
}
