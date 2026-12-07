use std::collections::HashMap;
use std::path::Path;

use glam::{Quat, Vec3};
use hecs::World;

use crate::ecs::Transform;
use crate::vrm::loader::{HumanoidBone, VrmAvatar};
use crate::vrm::spring_bone::{quat_from_transform, set_transform_quat};

#[derive(Debug, Clone)]
pub struct VrmBoneChannel {
    pub bone: HumanoidBone,
    pub rot_times: Vec<f32>,
    pub rot_values: Vec<Quat>,
    pub pos_times: Vec<f32>,
    pub pos_values: Vec<Vec3>,
}

#[derive(Debug, Clone)]
pub struct VrmAnimationClip {
    pub name: String,
    pub duration: f32,
    pub channels: Vec<VrmBoneChannel>,
}

impl VrmAnimationClip {
    pub fn sample_bone_rot(&self, channel: &VrmBoneChannel, time: f32) -> Option<Quat> {
        let n = channel.rot_times.len();
        if n == 0 || channel.rot_values.is_empty() {
            return None;
        }
        if n == 1 || time <= channel.rot_times[0] {
            return Some(channel.rot_values[0]);
        }
        if time >= channel.rot_times[n - 1] {
            return Some(channel.rot_values[n - 1]);
        }
        let idx = channel.rot_times.partition_point(|&t| t <= time).saturating_sub(1);
        let next = (idx + 1).min(n - 1);
        let t0 = channel.rot_times[idx];
        let t1 = channel.rot_times[next];
        let span = (t1 - t0).max(1e-6);
        let alpha = ((time - t0) / span).clamp(0.0, 1.0);
        Some(channel.rot_values[idx].slerp(channel.rot_values[next], alpha))
    }

    pub fn sample_bone_pos(&self, channel: &VrmBoneChannel, time: f32) -> Option<Vec3> {
        let n = channel.pos_times.len();
        if n == 0 || channel.pos_values.is_empty() {
            return None;
        }
        if n == 1 || time <= channel.pos_times[0] {
            return Some(channel.pos_values[0]);
        }
        if time >= channel.pos_times[n - 1] {
            return Some(channel.pos_values[n - 1]);
        }
        let idx = channel.pos_times.partition_point(|&t| t <= time).saturating_sub(1);
        let next = (idx + 1).min(n - 1);
        let t0 = channel.pos_times[idx];
        let t1 = channel.pos_times[next];
        let span = (t1 - t0).max(1e-6);
        let alpha = ((time - t0) / span).clamp(0.0, 1.0);
        Some(channel.pos_values[idx].lerp(channel.pos_values[next], alpha))
    }
}

#[derive(Debug, Default, Clone)]
pub struct VrmAnimationPlayer {
    pub clips: HashMap<String, VrmAnimationClip>,
    pub active_clip: Option<String>,
    pub time: f32,
    pub looping: bool,
    pub playing: bool,
    pub prev_clip: Option<String>,
    pub prev_time: f32,
    pub blend_elapsed: f32,
    pub blend_duration: f32,
}

impl VrmAnimationPlayer {
    pub fn add_clip(&mut self, clip: VrmAnimationClip) {
        self.clips.insert(clip.name.clone(), clip);
    }

    pub fn play(&mut self, clip_name: &str, looping: bool, blend_secs: f32) -> bool {
        if !self.clips.contains_key(clip_name) {
            return false;
        }
        if self.playing && blend_secs > 0.001 {
            self.prev_clip = self.active_clip.clone();
            self.prev_time = self.time;
            self.blend_elapsed = 0.0;
            self.blend_duration = blend_secs;
        } else {
            self.prev_clip = None;
            self.blend_duration = 0.0;
        }
        self.active_clip = Some(clip_name.to_string());
        self.time = 0.0;
        self.looping = looping;
        self.playing = true;
        true
    }

    pub fn stop(&mut self) {
        self.playing = false;
        self.prev_clip = None;
    }
}

fn map_gltf_bone_name(raw: &str) -> Option<HumanoidBone> {
    let clean = raw
        .strip_prefix("mixamorig:")
        .or_else(|| raw.strip_prefix("mixamorig_"))
        .unwrap_or(raw);
    HumanoidBone::from_vrm_name(clean).or_else(|| match clean.to_ascii_lowercase().as_str() {
        "headtop_end" => None,
        "leftarm" => Some(HumanoidBone::LeftUpperArm),
        "rightarm" => Some(HumanoidBone::RightUpperArm),
        "leftforearm" => Some(HumanoidBone::LeftLowerArm),
        "rightforearm" => Some(HumanoidBone::RightLowerArm),
        "leftupleg" => Some(HumanoidBone::LeftUpperLeg),
        "rightupleg" => Some(HumanoidBone::RightUpperLeg),
        "leftleg" => Some(HumanoidBone::LeftLowerLeg),
        "rightleg" => Some(HumanoidBone::RightLowerLeg),
        "spine1" => Some(HumanoidBone::Chest),
        "spine2" => Some(HumanoidBone::UpperChest),
        _ => None,
    })
}

/// Loads all skeletal animation clips from a `.glb`/`.gltf` file mapped to VRM `HumanoidBone`s.
pub fn load_gltf_vrm_animations(path_str: &str) -> Result<Vec<VrmAnimationClip>, String> {
    let path = Path::new(path_str);
    let (document, buffers, _) =
        gltf::import(path).map_err(|e| format!("Failed to import glTF animations '{}': {}", path_str, e))?;

    let mut clips = Vec::new();
    for (ai, anim) in document.animations().enumerate() {
        let name = anim
            .name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("clip_{}", ai));
        let mut by_bone: HashMap<HumanoidBone, VrmBoneChannel> = HashMap::new();
        let mut max_time = 0.0_f32;

        for channel in anim.channels() {
            let target = channel.target();
            let node = target.node();
            let Some(bone) = node.name().and_then(map_gltf_bone_name) else {
                continue;
            };
            let reader = channel.reader(|buffer| Some(&buffers[buffer.index()]));
            let Some(inputs) = reader.read_inputs() else {
                continue;
            };
            let times: Vec<f32> = inputs.collect();
            if let Some(&last_t) = times.last() {
                max_time = max_time.max(last_t);
            }

            let entry = by_bone.entry(bone).or_insert_with(|| VrmBoneChannel {
                bone,
                rot_times: Vec::new(),
                rot_values: Vec::new(),
                pos_times: Vec::new(),
                pos_values: Vec::new(),
            });

            if let Some(outputs) = reader.read_outputs() {
                match outputs {
                    gltf::animation::util::ReadOutputs::Rotations(rots) => {
                        entry.rot_times = times;
                        entry.rot_values = rots
                            .into_f32()
                            .map(|q| Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize())
                            .collect();
                    }
                    gltf::animation::util::ReadOutputs::Translations(trans) => {
                        if bone == HumanoidBone::Hips {
                            entry.pos_times = times;
                            entry.pos_values = trans.map(Vec3::from).collect();
                        }
                    }
                    _ => {}
                }
            }
        }

        if !by_bone.is_empty() {
            clips.push(VrmAnimationClip {
                name,
                duration: max_time.max(0.01),
                channels: by_bone.into_values().collect(),
            });
        }
    }

    Ok(clips)
}

/// ECS system updating all active `VrmAnimationPlayer` components with crossfade blending.
pub fn update_vrm_animations_system(world: &mut World, dt: f32) {
    let dt = dt.clamp(0.0, 0.05);

    for er in world.iter() {
        let (Some(avatar), Some(mut player)) =
            (er.get::<&VrmAvatar>(), er.get::<&mut VrmAnimationPlayer>())
        else {
            continue;
        };
        if !player.playing {
            continue;
        }
        let Some(active_name) = player.active_clip.clone() else {
            continue;
        };
        let Some(active_clip) = player.clips.get(&active_name).cloned() else {
            continue;
        };

        player.time += dt;
        if player.time >= active_clip.duration {
            if player.looping {
                player.time %= active_clip.duration;
            } else {
                player.time = active_clip.duration;
                player.playing = false;
            }
        }

        let mut crossfade_alpha = 1.0_f32;
        let prev_clip_opt = if let Some(prev_name) = player.prev_clip.clone() {
            if player.blend_duration > 0.001 && player.blend_elapsed < player.blend_duration {
                player.blend_elapsed += dt;
                player.prev_time += dt;
                crossfade_alpha = (player.blend_elapsed / player.blend_duration).clamp(0.0, 1.0);
                player.clips.get(&prev_name).cloned()
            } else {
                player.prev_clip = None;
                None
            }
        } else {
            None
        };

        for ch in &active_clip.channels {
            let Some(&bone_ent) = avatar.humanoid_bones.get(&ch.bone) else {
                continue;
            };
            let Ok(mut tf) = world.get::<&mut Transform>(bone_ent) else {
                continue;
            };
            if let Some(mut rot) = active_clip.sample_bone_rot(ch, player.time) {
                if let Some(prev_clip) = &prev_clip_opt {
                    if let Some(prev_ch) = prev_clip.channels.iter().find(|c| c.bone == ch.bone) {
                        if let Some(prev_rot) = prev_clip.sample_bone_rot(prev_ch, player.prev_time % prev_clip.duration) {
                            rot = prev_rot.slerp(rot, crossfade_alpha);
                        }
                    } else {
                        rot = quat_from_transform(&tf).slerp(rot, crossfade_alpha);
                    }
                }
                set_transform_quat(&mut tf, rot);
            }
            if let Some(pos) = active_clip.sample_bone_pos(ch, player.time) {
                tf.position = pos;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vrm_animation_clip_slerp_and_crossfade() {
        let clip_a = VrmAnimationClip {
            name: "idle".to_string(),
            duration: 1.0,
            channels: vec![VrmBoneChannel {
                bone: HumanoidBone::Head,
                rot_times: vec![0.0, 1.0],
                rot_values: vec![Quat::IDENTITY, Quat::from_rotation_y(0.0)],
                pos_times: vec![],
                pos_values: vec![],
            }],
        };
        let clip_b = VrmAnimationClip {
            name: "look".to_string(),
            duration: 1.0,
            channels: vec![VrmBoneChannel {
                bone: HumanoidBone::Head,
                rot_times: vec![0.0, 1.0],
                rot_values: vec![Quat::IDENTITY, Quat::from_rotation_y(1.0)],
                pos_times: vec![],
                pos_values: vec![],
            }],
        };

        let mid = clip_b.sample_bone_rot(&clip_b.channels[0], 0.5).unwrap();
        assert!(mid.dot(Quat::from_rotation_y(0.5)).abs() > 0.999);

        let mut player = VrmAnimationPlayer::default();
        player.add_clip(clip_a);
        player.add_clip(clip_b);
        assert!(player.play("idle", true, 0.0));
        assert!(player.play("look", true, 0.25));
        assert_eq!(player.prev_clip.as_deref(), Some("idle"));
    }
}
