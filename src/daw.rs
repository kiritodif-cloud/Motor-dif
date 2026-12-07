use serde::{Deserialize, Serialize};
use std::f32::consts::PI;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

const SAMPLE_RATE: u32 = 44_100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    Drums,
    SubBass,
    Pad,
    LeadArp,
    Fx,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteEvent {
    pub step: usize,
    pub note_midi: u8,
    #[serde(default = "default_len")]
    pub length_steps: usize,
    #[serde(default = "default_vel")]
    pub velocity: f32,
}

fn default_len() -> usize { 1 }
fn default_vel() -> f32 { 0.85 }

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrackEq {
    pub low_db: f32,
    pub mid_db: f32,
    pub high_db: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DawTrack {
    pub id: String,
    pub name: String,
    pub kind: TrackKind,
    pub stem_layer: u8, // 0=ambient, 1=tension, 2=action
    pub volume: f32,
    pub pan: f32, // -1.0..1.0
    pub mute: bool,
    pub solo: bool,
    pub sidechain_duck: f32,
    pub cutoff_hz: f32,
    pub resonance: f32,
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    #[serde(default)]
    pub eq: TrackEq,
    #[serde(default)]
    pub notes: Vec<NoteEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DawProject {
    pub name: String,
    pub bpm: f32,
    pub bars: u32,
    pub steps_per_bar: usize,
    pub scale: String,
    pub master_gain_db: f32,
    pub tracks: Vec<DawTrack>,
}

fn midi_to_hz(midi: u8) -> f32 {
    440.0 * 2.0_f32.powf((midi as f32 - 69.0) / 12.0)
}

fn db_to_lin(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

fn scale_intervals(scale: &str) -> &'static [i32] {
    match scale.to_lowercase().as_str() {
        "phrygian" => &[0, 1, 3, 5, 7, 8, 10],
        "dorian" => &[0, 2, 3, 5, 7, 9, 10],
        "lydian" => &[0, 2, 4, 6, 7, 9, 11],
        _ => &[0, 2, 3, 5, 7, 8, 10], // aeolian
    }
}

fn note_in_scale(root_midi: u8, scale: &str, deg: usize) -> u8 {
    let ivs = scale_intervals(scale);
    let oct = (deg / ivs.len()) as i32;
    let d = ivs[deg % ivs.len()];
    (root_midi as i32 + oct * 12 + d).clamp(24, 108) as u8
}

impl DawProject {
    pub fn from_preset(name: &str, preset: &str, bpm: f32, bars: u32, seed: u32) -> Self {
        let bars = bars.clamp(1, 32);
        let steps_per_bar = 16usize;
        let total_steps = bars as usize * steps_per_bar;
        let (scale, root, default_bpm) = match preset.trim().to_lowercase().as_str() {
            "cosmic_ambient" => ("lydian", 48u8, 86.0),
            "industrial_boss" => ("phrygian", 40u8, 134.0),
            "tense_stealth" => ("phrygian", 45u8, 104.0),
            _ => ("dorian", 45u8, 118.0),
        };
        let bpm = if bpm > 20.0 { bpm.clamp(40.0, 220.0) } else { default_bpm };

        let mut pad_notes = Vec::new();
        let mut bass_notes = Vec::new();
        let mut arp_notes = Vec::new();
        let mut drum_notes = Vec::new();

        for bar in 0..bars as usize {
            let b_step = bar * steps_per_bar;
            let chord_deg = [0, 3, 2, 4][bar % 4];
            pad_notes.push(NoteEvent { step: b_step, note_midi: note_in_scale(root + 12, scale, chord_deg), length_steps: 14, velocity: 0.75 });
            pad_notes.push(NoteEvent { step: b_step, note_midi: note_in_scale(root + 12, scale, chord_deg + 2), length_steps: 14, velocity: 0.65 });

            for beat in 0..4 {
                let s = b_step + beat * 4;
                bass_notes.push(NoteEvent { step: s, note_midi: note_in_scale(root - 12, scale, chord_deg), length_steps: 3, velocity: 0.85 });
                drum_notes.push(NoteEvent { step: s, note_midi: 36, length_steps: 1, velocity: 0.95 }); // Kick
                if beat == 1 || beat == 3 {
                    drum_notes.push(NoteEvent { step: s, note_midi: 38, length_steps: 1, velocity: 0.80 }); // Snare
                }
            }
            for step in 0..16 {
                let s = b_step + step;
                if step % 2 == 1 {
                    drum_notes.push(NoteEvent { step: s, note_midi: 42, length_steps: 1, velocity: 0.45 }); // Hat
                }
                if step % 2 == 0 {
                    let deg = chord_deg + ((step / 2 + bar + seed as usize) % 5);
                    arp_notes.push(NoteEvent { step: s, note_midi: note_in_scale(root + 24, scale, deg), length_steps: 2, velocity: 0.72 });
                }
            }
        }

        let _ = total_steps;
        Self {
            name: name.to_string(),
            bpm,
            bars,
            steps_per_bar,
            scale: scale.to_string(),
            master_gain_db: -1.0,
            tracks: vec![
                DawTrack {
                    id: "pad".to_string(),
                    name: "Atmos Pad".to_string(),
                    kind: TrackKind::Pad,
                    stem_layer: 0,
                    volume: 0.55,
                    pan: 0.0,
                    mute: false,
                    solo: false,
                    sidechain_duck: 0.25,
                    cutoff_hz: 1400.0,
                    resonance: 0.2,
                    attack: 0.18,
                    decay: 0.3,
                    sustain: 0.7,
                    release: 0.35,
                    eq: TrackEq::default(),
                    notes: pad_notes,
                },
                DawTrack {
                    id: "bass".to_string(),
                    name: "Sub Bass".to_string(),
                    kind: TrackKind::SubBass,
                    stem_layer: 0,
                    volume: 0.72,
                    pan: 0.0,
                    mute: false,
                    solo: false,
                    sidechain_duck: 0.45,
                    cutoff_hz: 420.0,
                    resonance: 0.3,
                    attack: 0.01,
                    decay: 0.12,
                    sustain: 0.75,
                    release: 0.08,
                    eq: TrackEq::default(),
                    notes: bass_notes,
                },
                DawTrack {
                    id: "arp".to_string(),
                    name: "Lead Arp".to_string(),
                    kind: TrackKind::LeadArp,
                    stem_layer: 1,
                    volume: 0.58,
                    pan: -0.22,
                    mute: false,
                    solo: false,
                    sidechain_duck: 0.15,
                    cutoff_hz: 2800.0,
                    resonance: 0.35,
                    attack: 0.008,
                    decay: 0.14,
                    sustain: 0.4,
                    release: 0.10,
                    eq: TrackEq::default(),
                    notes: arp_notes,
                },
                DawTrack {
                    id: "drums".to_string(),
                    name: "Synth Drums".to_string(),
                    kind: TrackKind::Drums,
                    stem_layer: 2,
                    volume: 0.80,
                    pan: 0.05,
                    mute: false,
                    solo: false,
                    sidechain_duck: 0.0,
                    cutoff_hz: 8500.0,
                    resonance: 0.1,
                    attack: 0.002,
                    decay: 0.15,
                    sustain: 0.0,
                    release: 0.05,
                    eq: TrackEq::default(),
                    notes: drum_notes,
                },
            ],
        }
    }

    pub fn render_mix(&self) -> Vec<(f32, f32)> {
        self.render_filtered(None)
    }

    pub fn render_layer(&self, layer: u8) -> Vec<(f32, f32)> {
        self.render_filtered(Some(layer))
    }

    fn render_filtered(&self, layer_filter: Option<u8>) -> Vec<(f32, f32)> {
        let beats_total = self.bars as f32 * 4.0;
        let dur_secs = beats_total * 60.0 / self.bpm.max(40.0);
        let n_samples = ((dur_secs * SAMPLE_RATE as f32).round() as usize).max(1);
        let step_secs = dur_secs / (self.bars as usize * self.steps_per_bar.max(1)) as f32;
        let step_samples = (step_secs * SAMPLE_RATE as f32).max(1.0);

        let any_solo = self.tracks.iter().any(|t| t.solo);
        let mut mix = vec![(0.0_f32, 0.0_f32); n_samples];

        // Collect kick steps for sidechain envelope
        let mut kick_env = vec![1.0_f32; n_samples];
        for t in &self.tracks {
            if t.kind == TrackKind::Drums && !t.mute && (!any_solo || t.solo) {
                for n in &t.notes {
                    if n.note_midi <= 37 {
                        let start = (n.step as f32 * step_samples) as usize;
                        let duck_len = (0.18 * SAMPLE_RATE as f32) as usize;
                        for k in 0..duck_len {
                            if start + k < n_samples {
                                let p = k as f32 / duck_len as f32;
                                kick_env[start + k] = kick_env[start + k].min(0.25 + 0.75 * p);
                            }
                        }
                    }
                }
            }
        }

        let mut rng_state = 0x1234_5678u32;
        let mut next_noise = || -> f32 {
            rng_state ^= rng_state << 13;
            rng_state ^= rng_state >> 17;
            rng_state ^= rng_state << 5;
            (rng_state as f32 / u32::MAX as f32) * 2.0 - 1.0
        };

        for tr in &self.tracks {
            if tr.mute || (any_solo && !tr.solo) {
                continue;
            }
            if let Some(lf) = layer_filter {
                if tr.stem_layer != lf {
                    continue;
                }
            }
            let mut tr_buf = vec![0.0_f32; n_samples];
            for note in &tr.notes {
                let start = (note.step as f32 * step_samples) as usize;
                let len_s = ((note.length_steps.max(1) as f32 * step_samples) as usize).max(64);
                let hz = midi_to_hz(note.note_midi);
                let mut ph = 0.0_f32;
                let mut lp = 0.0_f32;
                let rc_alpha = (2.0 * PI * tr.cutoff_hz.clamp(60.0, 16000.0) / SAMPLE_RATE as f32).clamp(0.005, 0.95);
                for k in 0..len_s {
                    let idx = start + k;
                    if idx >= n_samples {
                        break;
                    }
                    let t = k as f32 / SAMPLE_RATE as f32;
                    let note_dur = len_s as f32 / SAMPLE_RATE as f32;
                    let env = if t < tr.attack.max(0.001) {
                        t / tr.attack.max(0.001)
                    } else if t < tr.attack + tr.decay {
                        1.0 - (1.0 - tr.sustain) * ((t - tr.attack) / tr.decay.max(0.001))
                    } else if t < (note_dur - tr.release).max(tr.attack + tr.decay) {
                        tr.sustain
                    } else {
                        tr.sustain * (1.0 - ((t - (note_dur - tr.release).max(tr.attack + tr.decay)) / tr.release.max(0.005))).clamp(0.0, 1.0)
                    };
                    let raw = match tr.kind {
                        TrackKind::Drums => {
                            if note.note_midi <= 37 {
                                let f = 140.0 * (-t * 24.0).exp() + 45.0;
                                ph += 2.0 * PI * f / SAMPLE_RATE as f32;
                                ph.sin() * (-t * 14.0).exp()
                            } else if note.note_midi <= 40 {
                                let tone = (2.0 * PI * 190.0 * t).sin() * (-t * 25.0).exp();
                                (tone * 0.5 + next_noise() * 0.6) * (-t * 18.0).exp()
                            } else {
                                next_noise() * (-t * 45.0).exp() * 0.55
                            }
                        }
                        TrackKind::SubBass => {
                            ph += 2.0 * PI * hz / SAMPLE_RATE as f32;
                            let saw = 2.0 * (ph / (2.0 * PI)).fract() - 1.0;
                            ph.sin() * 0.65 + saw * 0.35
                        }
                        TrackKind::Pad => {
                            ph += 2.0 * PI * hz / SAMPLE_RATE as f32;
                            0.5 * ((ph).sin() + (ph * 1.004).sin())
                        }
                        TrackKind::LeadArp | TrackKind::Fx => {
                            ph += 2.0 * PI * hz / SAMPLE_RATE as f32;
                            let sq = if ph.sin() >= 0.0 { 1.0 } else { -1.0 };
                            sq * 0.45 + ph.sin() * 0.55
                        }
                    };
                    lp += rc_alpha * (raw - lp);
                    let sc = 1.0 - tr.sidechain_duck.clamp(0.0, 0.9) * (1.0 - kick_env[idx]);
                    tr_buf[idx] += lp * env * note.velocity.clamp(0.0, 1.0) * sc;
                }
            }

            // Simple 3-band EQ tilt + pan
            let low_g = db_to_lin(tr.eq.low_db);
            let mid_g = db_to_lin(tr.eq.mid_db);
            let high_g = db_to_lin(tr.eq.high_db);
            let pan = tr.pan.clamp(-1.0, 1.0);
            let lg = tr.volume * (1.0 - pan.max(0.0));
            let rg = tr.volume * (1.0 + pan.min(0.0));
            let mut lp_eq = 0.0_f32;
            let mut lp_mid = 0.0_f32;
            for (i, &s) in tr_buf.iter().enumerate() {
                lp_eq += 0.03 * (s - lp_eq);
                lp_mid += 0.25 * (s - lp_mid);
                let low = lp_eq * low_g;
                let mid = (lp_mid - lp_eq) * mid_g;
                let high = (s - lp_mid) * high_g;
                let shaped = low + mid + high;
                mix[i].0 += shaped * lg;
                mix[i].1 += shaped * rg;
            }
        }

        let master = db_to_lin(self.master_gain_db);
        for s in &mut mix {
            s.0 = (s.0 * master).tanh();
            s.1 = (s.1 * master).tanh();
        }
        mix
    }

    pub fn render_and_analyze(&self) -> (Vec<(f32, f32)>, crate::audio_analysis::MixAnalysisReport) {
        let buf = self.render_mix();
        let rep = crate::audio_analysis::analyze_stereo_buffer(&buf, SAMPLE_RATE);
        (buf, rep)
    }

    pub fn auto_mix(&mut self) -> crate::audio_analysis::MixAnalysisReport {
        let (_, rep1) = self.render_and_analyze();
        self.master_gain_db = (self.master_gain_db + rep1.suggested_eq.master_trim_db).clamp(-12.0, 6.0);
        for tr in &mut self.tracks {
            match tr.kind {
                TrackKind::SubBass | TrackKind::Pad => {
                    tr.eq.low_db = (tr.eq.low_db + rep1.suggested_eq.low_gain_db).clamp(-6.0, 6.0);
                    tr.eq.mid_db = (tr.eq.mid_db + rep1.suggested_eq.mid_gain_db).clamp(-6.0, 6.0);
                    if rep1.suggested_eq.enable_sidechain {
                        tr.sidechain_duck = tr.sidechain_duck.max(0.5);
                    }
                }
                TrackKind::LeadArp | TrackKind::Fx => {
                    tr.eq.high_db = (tr.eq.high_db + rep1.suggested_eq.high_gain_db).clamp(-6.0, 6.0);
                }
                TrackKind::Drums => {}
            }
        }
        let (_, rep2) = self.render_and_analyze();
        rep2
    }

    pub fn save_project(&self) -> Result<String, String> {
        let clean = crate::path_safety::validate_name(&self.name, &[])?;
        let rel = format!("assets/audio/{}.daw.json", clean);
        let p = Path::new(&rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(p, json).map_err(|e| e.to_string())?;
        Ok(rel)
    }

    pub fn load_project(name: &str) -> Result<Self, String> {
        let clean = crate::path_safety::validate_name(name, &[])?;
        let rel = format!("assets/audio/{}.daw.json", clean);
        let raw = fs::read_to_string(&rel).map_err(|e| format!("Failed to load '{}': {}", rel, e))?;
        serde_json::from_str(&raw).map_err(|e| format!("Invalid DAW JSON '{}': {}", rel, e))
    }

    pub fn export_stems(&self) -> Result<crate::music_gen::MusicTrackResult, String> {
        let clean = crate::path_safety::validate_name(&self.name, &[])?;
        let suffixes = [("ambient", 0u8), ("tension", 1u8), ("action", 2u8)];
        let mut paths = Vec::new();
        let mut dur = 0.0_f32;
        for (suf, layer) in suffixes {
            let buf = self.render_layer(layer);
            dur = buf.len() as f32 / SAMPLE_RATE as f32;
            let rel = format!("assets/audio/{}_{}.wav", clean, suf);
            let p = Path::new(&rel);
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut f = File::create(p).map_err(|e| e.to_string())?;
            let data_bytes = (buf.len() * 4) as u32;
            f.write_all(b"RIFF").map_err(|e| e.to_string())?;
            f.write_all(&(36 + data_bytes).to_le_bytes()).map_err(|e| e.to_string())?;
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
            for (l, r) in buf {
                f.write_all(&((l.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).map_err(|e| e.to_string())?;
                f.write_all(&((r.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).map_err(|e| e.to_string())?;
            }
            paths.push(rel);
        }
        Ok(crate::music_gen::MusicTrackResult {
            name: clean,
            preset: self.scale.clone(),
            bpm: self.bpm,
            bars: self.bars,
            ambient_path: paths[0].clone(),
            tension_path: paths[1].clone(),
            action_path: paths[2].clone(),
            duration_secs: dur,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_daw_project_render_analyze_and_automix() {
        let mut proj = DawProject::from_preset("test_daw_proj", "cyber_surveillance", 120.0, 2, 42);
        let (buf, rep) = proj.render_and_analyze();
        assert!(!buf.is_empty());
        assert!(rep.peak_db > -60.0);
        assert!(rep.rms_db > -60.0);

        let rep2 = proj.auto_mix();
        assert!(rep2.peak_db <= 0.1);
        assert!(proj.save_project().is_ok());
        let loaded = DawProject::load_project("test_daw_proj").unwrap();
        assert_eq!(loaded.tracks.len(), proj.tracks.len());
        let _ = fs::remove_file("assets/audio/test_daw_proj.daw.json");
    }
}
