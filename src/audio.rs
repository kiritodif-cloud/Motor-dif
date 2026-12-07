use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, Write};
use std::path::Path;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, SpatialSink, Source};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttenuationCurve {
    Linear,
    Exponential,
    Smoothstep,
}

impl Default for AttenuationCurve {
    fn default() -> Self {
        Self::Linear
    }
}

pub fn compute_attenuation(dist: f32, max_dist: f32, curve: AttenuationCurve) -> f32 {
    let d = (dist / max_dist.max(0.1)).clamp(0.0, 1.0);
    match curve {
        AttenuationCurve::Linear => 1.0 - d,
        AttenuationCurve::Exponential => (-3.0 * d).exp(),
        AttenuationCurve::Smoothstep => {
            let x = 1.0 - d;
            x * x * (3.0 - 2.0 * x)
        }
    }
}

pub fn compute_stereo_pan(sound_pos: [f32; 3], listener_pos: [f32; 3], listener_right: [f32; 3]) -> (f32, f32) {
    let dx = sound_pos[0] - listener_pos[0];
    let dy = sound_pos[1] - listener_pos[1];
    let dz = sound_pos[2] - listener_pos[2];
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    if dist < 0.0001 {
        return (1.0, 1.0);
    }
    let dir = [dx / dist, dy / dist, dz / dist];
    let pan = (dir[0] * listener_right[0] + dir[1] * listener_right[1] + dir[2] * listener_right[2]).clamp(-1.0, 1.0);
    let left_gain = (1.0 - pan.max(0.0)).clamp(0.0, 1.0);
    let right_gain = (1.0 + pan.min(0.0)).clamp(0.0, 1.0);
    (left_gain, right_gain)
}

pub fn compute_stem_volumes(intensity: f32) -> [f32; 3] {
    let x = intensity.clamp(0.0, 1.0);
    let ambient = 1.0;
    let tension = (x * 2.0).clamp(0.0, 1.0);
    let action = ((x - 0.5) * 2.0).clamp(0.0, 1.0);
    [ambient, tension, action]
}

#[derive(Default)]
pub struct DynamicMusicMixer {
    pub stem_sinks: Option<[Sink; 3]>,
    pub active_track: Option<String>,
    pub target_intensity: f32,
    pub current_intensity: f32,
    pub master_fade: f32,
    pub fade_speed: f32,
    pub stopping: bool,
}

pub struct AudioManager {
    stream_handle: Option<OutputStreamHandle>,
    music_sink: Option<Sink>,
    pub available: bool,
    pub bus_volumes: HashMap<String, f32>,
    pub current_music_intensity: Option<std::sync::Arc<std::sync::atomic::AtomicU32>>,
    pub dynamic_music: DynamicMusicMixer,
}

impl AudioManager {
    pub fn dummy() -> Self {
        let mut bus_volumes = HashMap::new();
        bus_volumes.insert("master".to_string(), 1.0);
        bus_volumes.insert("sfx".to_string(), 1.0);
        bus_volumes.insert("music".to_string(), 1.0);
        Self {
            stream_handle: None,
            music_sink: None,
            available: false,
            bus_volumes,
            current_music_intensity: None,
            dynamic_music: DynamicMusicMixer::default(),
        }
    }

    pub fn init() -> (Option<OutputStream>, Self) {
        if cfg!(test)
            || std::env::var("CI").is_ok()
            || std::env::var("GITHUB_ACTIONS").is_ok()
        {
            return (None, Self::dummy());
        }

        let mut bus_volumes = HashMap::new();
        bus_volumes.insert("master".to_string(), 1.0);
        bus_volumes.insert("sfx".to_string(), 1.0);
        bus_volumes.insert("music".to_string(), 1.0);

        match std::panic::catch_unwind(OutputStream::try_default) {
            Ok(Ok((stream, handle))) => (
                Some(stream),
                Self {
                    stream_handle: Some(handle),
                    music_sink: None,
                    available: true,
                    bus_volumes,
                    current_music_intensity: None,
                    dynamic_music: DynamicMusicMixer::default(),
                },
            ),
            Ok(Err(e)) => {
                eprintln!(
                    "[Audio] Warning: No audio output device available ({:?}). Running in no-op audio mode.",
                    e
                );
                (None, Self::dummy())
            }
            Err(_) => {
                eprintln!("[Audio] Warning: Audio backend panicked during init. Running in no-op audio mode.");
                (None, Self::dummy())
            }
        }
    }

    pub fn get_bus_volume(&self, bus: &str) -> f32 {
        let b = bus.trim().to_lowercase();
        self.bus_volumes.get(&b).copied().unwrap_or(1.0)
    }

    pub fn set_bus_volume(&mut self, bus: &str, volume: f32) {
        let b = bus.trim().to_lowercase();
        let vol = volume.clamp(0.0, 2.0);
        self.bus_volumes.insert(b.clone(), vol);
        if (b == "music" || b == "master") && self.music_sink.is_some() {
            let master = self.get_bus_volume("master");
            let music = self.get_bus_volume("music");
            if let Some(sink) = &self.music_sink {
                sink.set_volume(master * music);
            }
        }
    }

    pub fn compute_effective_volume(&self, base_volume: f32, bus: &str) -> f32 {
        let master = self.get_bus_volume("master");
        let bus_vol = self.get_bus_volume(bus);
        (base_volume * bus_vol * master).clamp(0.0, 2.0)
    }

    pub fn play_sound(&self, path: &str, volume: f32) -> Result<(), String> {
        self.play_sound_bus(path, volume, "sfx")
    }

    pub fn play_sound_bus(&self, path: &str, volume: f32, bus: &str) -> Result<(), String> {
        if !self.available {
            return Ok(());
        }
        let effective_vol = self.compute_effective_volume(volume, bus);
        if effective_vol <= 0.001 {
            return Ok(());
        }

        let handle = match &self.stream_handle {
            Some(h) => h,
            None => return Ok(()),
        };

        let file_path = Path::new(path);
        if !file_path.exists() {
            return Err(format!("Audio file '{}' not found", path));
        }

        let file = File::open(file_path).map_err(|e| format!("Failed to open '{}': {}", path, e))?;
        let reader = BufReader::new(file);
        let source = Decoder::new(reader).map_err(|e| format!("Failed to decode '{}': {}", path, e))?;

        let sink = Sink::try_new(handle).map_err(|e| format!("Failed to create audio sink: {}", e))?;
        sink.set_volume(effective_vol);
        sink.append(source);
        sink.detach();

        Ok(())
    }

    pub fn play_sound_3d(
        &self,
        path: &str,
        sound_pos: [f32; 3],
        listener_pos: [f32; 3],
        max_dist: f32,
        base_volume: f32,
        bus: Option<&str>,
    ) -> Result<(), String> {
        self.play_sound_3d_spatial(
            path,
            sound_pos,
            listener_pos,
            [1.0, 0.0, 0.0],
            max_dist,
            base_volume,
            bus,
            AttenuationCurve::Linear,
        )
    }

    pub fn play_sound_3d_spatial(
        &self,
        path: &str,
        sound_pos: [f32; 3],
        listener_pos: [f32; 3],
        listener_right: [f32; 3],
        max_dist: f32,
        base_volume: f32,
        bus: Option<&str>,
        curve: AttenuationCurve,
    ) -> Result<(), String> {
        if !self.available {
            return Ok(());
        }
        let max_d = max_dist.max(0.1);
        let dx = sound_pos[0] - listener_pos[0];
        let dy = sound_pos[1] - listener_pos[1];
        let dz = sound_pos[2] - listener_pos[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();

        if dist >= max_d {
            return Ok(());
        }

        let attenuation = compute_attenuation(dist, max_d, curve);
        let bus_name = bus.unwrap_or("sfx");
        let effective_vol = self.compute_effective_volume(base_volume * attenuation, bus_name);

        if effective_vol <= 0.001 {
            return Ok(());
        }

        let handle = match &self.stream_handle {
            Some(h) => h,
            None => return Ok(()),
        };

        let file_path = Path::new(path);
        if !file_path.exists() {
            return Err(format!("Audio file '{}' not found", path));
        }

        let file = File::open(file_path).map_err(|e| format!("Failed to open '{}': {}", path, e))?;
        let reader = BufReader::new(file);
        let source = Decoder::new(reader).map_err(|e| format!("Failed to decode '{}': {}", path, e))?;

        let ear_dist = 0.25;
        let left_ear = [
            listener_pos[0] - listener_right[0] * ear_dist,
            listener_pos[1] - listener_right[1] * ear_dist,
            listener_pos[2] - listener_right[2] * ear_dist,
        ];
        let right_ear = [
            listener_pos[0] + listener_right[0] * ear_dist,
            listener_pos[1] + listener_right[1] * ear_dist,
            listener_pos[2] + listener_right[2] * ear_dist,
        ];

        let spatial_sink = SpatialSink::try_new(handle, sound_pos, left_ear, right_ear)
            .map_err(|e| format!("Failed to create SpatialSink: {}", e))?;
        spatial_sink.set_volume(effective_vol);
        spatial_sink.append(source);
        spatial_sink.detach();

        Ok(())
    }

    pub fn play_music(&mut self, path: &str, volume: f32) -> Result<(), String> {
        if !self.available {
            return Ok(());
        }
        let effective_vol = self.compute_effective_volume(volume, "music");
        if effective_vol <= 0.001 {
            if let Some(existing) = self.music_sink.take() {
                existing.stop();
            }
            return Ok(());
        }

        let handle = match &self.stream_handle {
            Some(h) => h,
            None => return Ok(()),
        };

        let file_path = Path::new(path);
        if !file_path.exists() {
            return Err(format!("Music file '{}' not found", path));
        }

        let file = File::open(file_path).map_err(|e| format!("Failed to open '{}': {}", path, e))?;
        let reader = BufReader::new(file);
        let source = Decoder::new(reader).map_err(|e| format!("Failed to decode '{}': {}", path, e))?;

        // Stop existing music sink if playing
        if let Some(existing) = self.music_sink.take() {
            existing.stop();
        }

        let sink = Sink::try_new(handle).map_err(|e| format!("Failed to create music sink: {}", e))?;
        sink.set_volume(effective_vol);
        sink.append(source.repeat_infinite());

        self.music_sink = Some(sink);
        Ok(())
    }

    pub fn play_adaptive_music(
        &mut self,
        source: crate::music_forge::AdaptiveMusicSource,
    ) -> Result<std::sync::Arc<std::sync::atomic::AtomicU32>, String> {
        let intensity_handle = source.intensity_handle();
        self.current_music_intensity = Some(intensity_handle.clone());

        if !self.available {
            return Ok(intensity_handle);
        }

        let handle = match &self.stream_handle {
            Some(h) => h,
            None => return Ok(intensity_handle),
        };

        if let Some(existing) = self.music_sink.take() {
            existing.stop();
        }

        let effective_vol = self.compute_effective_volume(1.0, "music");
        let sink = Sink::try_new(handle).map_err(|e| format!("Failed to create music sink: {}", e))?;
        sink.set_volume(effective_vol);
        sink.append(source);

        self.music_sink = Some(sink);
        Ok(intensity_handle)
    }

    pub fn set_music_intensity(&mut self, intensity: f32) {
        let clamped = intensity.clamp(0.0, 1.0);
        self.dynamic_music.target_intensity = clamped;
        if let Some(handle) = &self.current_music_intensity {
            handle.store(clamped.to_bits(), std::sync::atomic::Ordering::Relaxed);
        }
    }

    pub fn play_dynamic_music(&mut self, track_name: &str, fade_sec: f32) -> Result<(), String> {
        let clean = crate::path_safety::validate_name(track_name, &[])?;
        self.stop_dynamic_music(0.0);

        self.dynamic_music.active_track = Some(clean.clone());
        self.dynamic_music.stopping = false;
        self.dynamic_music.current_intensity = self.dynamic_music.target_intensity.clamp(0.0, 1.0);
        if fade_sec <= 0.001 {
            self.dynamic_music.master_fade = 1.0;
            self.dynamic_music.fade_speed = 100.0;
        } else {
            self.dynamic_music.master_fade = 0.0;
            self.dynamic_music.fade_speed = 1.0 / fade_sec.max(0.05);
        }

        if !self.available {
            return Ok(());
        }
        let handle = match &self.stream_handle {
            Some(h) => h,
            None => return Ok(()),
        };

        let suffixes = ["ambient", "tension", "action"];
        let mut decoders = Vec::with_capacity(3);
        for suffix in suffixes {
            let rel = format!("assets/audio/{}_{}.wav", clean, suffix);
            let path = Path::new(&rel);
            if !path.exists() {
                return Err(format!("Dynamic music stem '{}' not found", rel));
            }
            let file = File::open(path).map_err(|e| format!("Failed to open '{}': {}", rel, e))?;
            let reader = BufReader::new(file);
            let dec = Decoder::new(reader).map_err(|e| format!("Failed to decode '{}': {}", rel, e))?;
            decoders.push(dec);
        }

        let vols = compute_stem_volumes(self.dynamic_music.current_intensity);
        let fade = self.dynamic_music.master_fade;
        let s0 = Sink::try_new(handle).map_err(|e| format!("Failed to create ambient sink: {}", e))?;
        let s1 = Sink::try_new(handle).map_err(|e| format!("Failed to create tension sink: {}", e))?;
        let s2 = Sink::try_new(handle).map_err(|e| format!("Failed to create action sink: {}", e))?;

        let mut it = decoders.into_iter();
        let d0 = it.next().unwrap();
        let d1 = it.next().unwrap();
        let d2 = it.next().unwrap();

        s0.pause();
        s1.pause();
        s2.pause();
        s0.set_volume(self.compute_effective_volume(vols[0] * fade, "music"));
        s1.set_volume(self.compute_effective_volume(vols[1] * fade, "music"));
        s2.set_volume(self.compute_effective_volume(vols[2] * fade, "music"));
        s0.append(d0.repeat_infinite());
        s1.append(d1.repeat_infinite());
        s2.append(d2.repeat_infinite());
        s0.play();
        s1.play();
        s2.play();

        self.dynamic_music.stem_sinks = Some([s0, s1, s2]);
        Ok(())
    }

    pub fn stop_dynamic_music(&mut self, fade_sec: f32) {
        if fade_sec <= 0.001 || !self.available || self.dynamic_music.stem_sinks.is_none() {
            if let Some([s0, s1, s2]) = self.dynamic_music.stem_sinks.take() {
                s0.stop();
                s1.stop();
                s2.stop();
            }
            self.dynamic_music.active_track = None;
            self.dynamic_music.stopping = false;
            self.dynamic_music.master_fade = 0.0;
        } else {
            self.dynamic_music.stopping = true;
            self.dynamic_music.fade_speed = 1.0 / fade_sec.max(0.05);
        }
    }

    pub fn update_dynamic_music(&mut self, dt: f32) {
        if self.dynamic_music.active_track.is_none() && self.dynamic_music.stem_sinks.is_none() {
            return;
        }
        let dt = dt.clamp(0.0, 0.25);
        let alpha = (dt * 3.0).clamp(0.0, 1.0);
        self.dynamic_music.current_intensity +=
            (self.dynamic_music.target_intensity - self.dynamic_music.current_intensity) * alpha;

        if self.dynamic_music.stopping {
            self.dynamic_music.master_fade =
                (self.dynamic_music.master_fade - dt * self.dynamic_music.fade_speed).max(0.0);
            if self.dynamic_music.master_fade <= 0.0001 {
                self.stop_dynamic_music(0.0);
                return;
            }
        } else if self.dynamic_music.master_fade < 1.0 {
            self.dynamic_music.master_fade =
                (self.dynamic_music.master_fade + dt * self.dynamic_music.fade_speed).min(1.0);
        }

        let vols = compute_stem_volumes(self.dynamic_music.current_intensity);
        let fade = self.dynamic_music.master_fade;
        let eff = [
            self.compute_effective_volume(vols[0] * fade, "music"),
            self.compute_effective_volume(vols[1] * fade, "music"),
            self.compute_effective_volume(vols[2] * fade, "music"),
        ];
        if let Some(sinks) = &self.dynamic_music.stem_sinks {
            sinks[0].set_volume(eff[0]);
            sinks[1].set_volume(eff[1]);
            sinks[2].set_volume(eff[2]);
        }
    }

    pub fn stop_music(&mut self) {
        if let Some(sink) = self.music_sink.take() {
            sink.stop();
        }
        self.current_music_intensity = None;
        self.stop_dynamic_music(0.0);
    }

    pub fn play_tone(
        &self,
        f_start: f32,
        f_end: f32,
        wave_type: &str,
        duration_secs: f32,
        vol: f32,
    ) -> Result<(), String> {
        self.play_tone_bus(f_start, f_end, wave_type, duration_secs, vol, "sfx")
    }

    pub fn play_tone_bus(
        &self,
        f_start: f32,
        f_end: f32,
        wave_type: &str,
        duration_secs: f32,
        vol: f32,
        bus: &str,
    ) -> Result<(), String> {
        if !self.available {
            return Ok(());
        }
        let effective_vol = self.compute_effective_volume(vol, bus);
        if effective_vol <= 0.001 {
            return Ok(());
        }
        let handle = match &self.stream_handle {
            Some(h) => h,
            None => return Ok(()),
        };

        let wav_bytes = generate_tone_wav_bytes(f_start, f_end, wave_type, duration_secs, 1.0);
        let cursor = std::io::Cursor::new(wav_bytes);
        let source = Decoder::new(cursor).map_err(|e| format!("Failed to decode synthesized tone: {}", e))?;

        let sink = Sink::try_new(handle).map_err(|e| format!("Failed to create audio sink: {}", e))?;
        sink.set_volume(effective_vol);
        sink.append(source);
        sink.detach();

        Ok(())
    }

    pub fn is_available(&self) -> bool {
        self.available
    }
}

/// Generates a synthesized tone as WAV PCM 16-bit bytes in memory
pub fn generate_tone_wav_bytes(
    f_start: f32,
    f_end: f32,
    wave_type: &str,
    duration_secs: f32,
    vol: f32,
) -> Vec<u8> {
    let sample_rate: u32 = 44100;
    let dur = duration_secs.clamp(0.01, 5.0);
    let num_samples = (sample_rate as f32 * dur) as usize;
    let mut pcm_data = Vec::with_capacity(num_samples);

    let mut phase: f32 = 0.0;
    let kind = wave_type.to_lowercase();
    let two_pi = 2.0 * std::f32::consts::PI;

    for i in 0..num_samples {
        let t = i as f32 / sample_rate as f32;
        let progress = (t / dur).clamp(0.0, 1.0);
        let freq = (f_start + (f_end - f_start) * progress).max(1.0);
        phase += two_pi * freq / sample_rate as f32;
        if phase > two_pi {
            phase -= two_pi;
        }

        let w = match kind.as_str() {
            "square" => if phase.sin() >= 0.0 { 1.0 } else { -1.0 },
            "sawtooth" | "saw" => 2.0 * (phase / two_pi) - 1.0,
            "noise" => {
                let pseudo = ((i as u32).wrapping_mul(1103515245).wrapping_add(12345) & 0x7FFFFFFF) as f32;
                (pseudo / 1073741824.0) - 1.0
            }
            _ => phase.sin(),
        };

        let attack_time = 0.005;
        let attack = if t < attack_time { t / attack_time } else { 1.0 };
        let decay = if progress > 0.85 { (1.0 - progress) / 0.15 } else { 1.0 };
        let env = (attack * decay).clamp(0.0, 1.0);

        let sample = (w * env * vol.clamp(0.0, 1.0)).clamp(-1.0, 1.0);
        let sample_i16 = (sample * 28000.0) as i16;
        pcm_data.push(sample_i16);
    }

    let data_len = (pcm_data.len() * 2) as u32;
    let total_len = 36 + data_len;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);

    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&total_len.to_le_bytes());
    bytes.extend_from_slice(b"WAVE");

    bytes.extend_from_slice(b"fmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    let byte_rate = sample_rate * 2;
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());

    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for s in pcm_data {
        bytes.extend_from_slice(&s.to_le_bytes());
    }

    bytes
}

/// Generates a procedural impact/bounce WAV audio file
pub fn generate_bounce_wav(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let sample_rate: u32 = 44100;
    let duration_secs: f32 = 0.22;
    let num_samples = (sample_rate as f32 * duration_secs) as usize;
    let mut pcm_data = Vec::with_capacity(num_samples);

    let mut phase: f32 = 0.0;
    for i in 0..num_samples {
        let t = i as f32 / sample_rate as f32;
        let progress = t / duration_secs;

        // Pitch drops from 480 Hz to 90 Hz
        let freq = 480.0 * (1.0 - progress * 0.8).max(0.1);
        phase += 2.0 * std::f32::consts::PI * freq / sample_rate as f32;

        // Exponential decay envelope
        let env = (-16.0 * progress).exp();
        let sample = (phase.sin() * env).clamp(-1.0, 1.0);
        let sample_i16 = (sample * 30000.0) as i16;
        pcm_data.push(sample_i16);
    }

    let data_len = (pcm_data.len() * 2) as u32;
    let total_len = 36 + data_len;

    let mut file = File::create(path)?;
    // RIFF header
    file.write_all(b"RIFF")?;
    file.write_all(&total_len.to_le_bytes())?;
    file.write_all(b"WAVE")?;

    // fmt subchunk
    file.write_all(b"fmt ")?;
    file.write_all(&16u32.to_le_bytes())?; // Subchunk1Size (16 for PCM)
    file.write_all(&1u16.to_le_bytes())?;  // AudioFormat (1 = PCM)
    file.write_all(&1u16.to_le_bytes())?;  // NumChannels (1 = Mono)
    file.write_all(&sample_rate.to_le_bytes())?;
    let byte_rate = sample_rate * 2;
    file.write_all(&byte_rate.to_le_bytes())?;
    file.write_all(&2u16.to_le_bytes())?;  // BlockAlign (NumChannels * BitsPerSample/8)
    file.write_all(&16u16.to_le_bytes())?; // BitsPerSample (16)

    // data subchunk
    file.write_all(b"data")?;
    file.write_all(&data_len.to_le_bytes())?;
    for sample in pcm_data {
        file.write_all(&sample.to_le_bytes())?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_bounce_wav() {
        let path = Path::new("assets/sfx/bounce.wav");
        generate_bounce_wav(path).expect("Failed to generate bounce.wav");
        assert!(path.exists());
    }

    #[test]
    fn test_generate_tone_wav_bytes() {
        let sine_bytes = generate_tone_wav_bytes(440.0, 880.0, "sine", 0.1, 0.8);
        assert!(sine_bytes.len() > 44);
        assert_eq!(&sine_bytes[0..4], b"RIFF");
        assert_eq!(&sine_bytes[8..12], b"WAVE");

        let square_bytes = generate_tone_wav_bytes(200.0, 100.0, "square", 0.05, 0.5);
        assert!(square_bytes.len() > 44);

        let noise_bytes = generate_tone_wav_bytes(500.0, 100.0, "noise", 0.05, 0.5);
        assert!(noise_bytes.len() > 44);
    }

    #[test]
    fn test_audio_buses_and_spatial_math() {
        let (_, mut audio) = AudioManager::init();
        assert_eq!(audio.get_bus_volume("master"), 1.0);
        assert_eq!(audio.get_bus_volume("sfx"), 1.0);
        assert_eq!(audio.get_bus_volume("music"), 1.0);

        audio.set_bus_volume("master", 0.8);
        audio.set_bus_volume("sfx", 0.5);
        assert_eq!(audio.get_bus_volume("master"), 0.8);
        assert_eq!(audio.get_bus_volume("sfx"), 0.5);

        // Effective volume = 1.0 * 0.5 (sfx) * 0.8 (master) = 0.4
        let eff = audio.compute_effective_volume(1.0, "sfx");
        assert!((eff - 0.4).abs() < 1e-4);

        // Test spatial attenuation calculation
        let _listener = [0.0_f32, 0.0, 0.0];
        let max_dist = 20.0_f32;
        let dist = 10.0_f32;
        let att = (1.0_f32 - (dist / max_dist)).clamp(0.0_f32, 1.0_f32);
        assert!((att - 0.5_f32).abs() < 1e-4);

        let att_out_of_range = (1.0_f32 - (30.0_f32 / max_dist)).clamp(0.0_f32, 1.0_f32);
        assert_eq!(att_out_of_range, 0.0_f32);

        // Test Attenuation Curves
        let att_lin = compute_attenuation(10.0, 20.0, AttenuationCurve::Linear);
        assert!((att_lin - 0.5).abs() < 1e-4);

        let att_exp = compute_attenuation(0.0, 20.0, AttenuationCurve::Exponential);
        assert!((att_exp - 1.0).abs() < 1e-4);

        let att_smooth = compute_attenuation(10.0, 20.0, AttenuationCurve::Smoothstep);
        assert!((att_smooth - 0.5).abs() < 1e-4);

        // Test Stereo Panning
        let listener = [0.0, 0.0, 0.0];
        let right_axis = [1.0, 0.0, 0.0];

        // Sound directly on the right (x = 5.0)
        let (left_g, right_g) = compute_stereo_pan([5.0, 0.0, 0.0], listener, right_axis);
        assert_eq!(left_g, 0.0);
        assert_eq!(right_g, 1.0);

        // Sound directly on the left (x = -5.0)
        let (left_g, right_g) = compute_stereo_pan([-5.0, 0.0, 0.0], listener, right_axis);
        assert_eq!(left_g, 1.0);
        assert_eq!(right_g, 0.0);

        // Sound straight ahead (z = 5.0)
        let (left_g, right_g) = compute_stereo_pan([0.0, 0.0, 5.0], listener, right_axis);
        assert_eq!(left_g, 1.0);
        assert_eq!(right_g, 1.0);
    }

    #[test]
    fn test_dynamic_music_mixer_stems_and_cleanup() {
        assert_eq!(compute_stem_volumes(0.0), [1.0, 0.0, 0.0]);
        assert_eq!(compute_stem_volumes(0.5), [1.0, 1.0, 0.0]);
        assert_eq!(compute_stem_volumes(1.0), [1.0, 1.0, 1.0]);

        let (_, mut audio) = AudioManager::init();
        assert!(audio.play_dynamic_music("../bad", 0.5).is_err());
        assert!(audio.play_dynamic_music("cyber_theme", 0.5).is_ok());
        assert_eq!(audio.dynamic_music.active_track.as_deref(), Some("cyber_theme"));

        audio.set_music_intensity(1.0);
        for _ in 0..30 {
            audio.update_dynamic_music(0.1);
        }
        assert!(audio.dynamic_music.current_intensity > 0.95);
        assert!((audio.dynamic_music.master_fade - 1.0).abs() < 1e-4);

        audio.stop_music();
        assert!(audio.dynamic_music.active_track.is_none());
        assert_eq!(audio.dynamic_music.master_fade, 0.0);
    }
}

