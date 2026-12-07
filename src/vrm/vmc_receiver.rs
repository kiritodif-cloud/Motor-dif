use std::collections::HashMap;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use glam::{Quat, Vec3};
use hecs::World;
use rosc::{OscMessage, OscPacket, OscType};

use crate::ecs::Transform;
use crate::vrm::lipsync::MicrophoneLipsync;
use crate::vrm::loader::{HumanoidBone, VrmAvatar};
use crate::vrm::spring_bone::{quat_from_transform, set_transform_quat};

#[derive(Debug, Clone)]
pub struct VmcConfig {
    pub enabled: bool,
    pub port: u16,
    /// SLERP smoothing factor per second.
    pub smoothing_speed: f32,
    /// When true, VMC facial expressions override microphone vowel lipsync.
    pub override_mic_lipsync: bool,
    /// Allows `/VMC/Ext/Root/Pos` to drive the avatar root entity transform.
    pub apply_root_transform: bool,
}

impl Default for VmcConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 39539,
            smoothing_speed: 28.0,
            override_mic_lipsync: true,
            apply_root_transform: false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BonePose {
    pub position: Vec3,
    pub rotation: Quat,
}

#[derive(Default)]
struct VmcSharedState {
    root_pose: Option<BonePose>,
    bone_poses: HashMap<HumanoidBone, BonePose>,
    staged_blends: HashMap<String, f32>,
    active_blends: HashMap<String, f32>,
    last_packet_time: Option<Instant>,
    packets_received: u64,
    rate_window_start: Option<Instant>,
    rate_window_count: u32,
    packets_per_sec: f32,
}

/// Background UDP/OSC receiver for the Virtual Motion Capture (VMC) protocol.
pub struct VmcReceiver {
    shared: Arc<Mutex<VmcSharedState>>,
    running: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    pub config: VmcConfig,
}

impl VmcReceiver {
    pub fn start(config: VmcConfig) -> Result<Self, String> {
        let bind_addr = format!("0.0.0.0:{}", config.port);
        let socket = UdpSocket::bind(&bind_addr)
            .map_err(|e| format!("Failed to bind VMC UDP socket on {bind_addr}: {e}"))?;

        socket
            .set_read_timeout(Some(Duration::from_millis(50)))
            .map_err(|e| format!("Failed to configure VMC UDP read timeout: {e}"))?;

        let shared = Arc::new(Mutex::new(VmcSharedState::default()));
        let running = Arc::new(AtomicBool::new(true));

        let shared_thread = Arc::clone(&shared);
        let running_thread = Arc::clone(&running);

        let worker = thread::Builder::new()
            .name("vmc-udp-receiver".to_string())
            .spawn(move || {
                let mut buf = [0u8; 8192];
                while running_thread.load(Ordering::Relaxed) {
                    match socket.recv_from(&mut buf) {
                        Ok((size, _src)) => {
                            if let Ok((_, packet)) = rosc::decoder::decode_udp(&buf[..size]) {
                                if let Ok(mut state) = shared_thread.lock() {
                                    process_osc_packet(&packet, &mut state);
                                    let now = Instant::now();
                                    state.last_packet_time = Some(now);
                                    state.packets_received = state.packets_received.wrapping_add(1);

                                    match state.rate_window_start {
                                        Some(start) => {
                                            state.rate_window_count += 1;
                                            let elapsed = now.duration_since(start).as_secs_f32();
                                            if elapsed >= 0.5 {
                                                state.packets_per_sec =
                                                    state.rate_window_count as f32 / elapsed;
                                                state.rate_window_start = Some(now);
                                                state.rate_window_count = 0;
                                            }
                                        }
                                        None => {
                                            state.rate_window_start = Some(now);
                                            state.rate_window_count = 1;
                                        }
                                    }
                                }
                            }
                        }
                        Err(ref e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                || e.kind() == std::io::ErrorKind::TimedOut =>
                        {
                            // Expected timeout so we can check `running` periodically
                        }
                        Err(e) => {
                            eprintln!("[vrm::vmc] UDP read error: {e}");
                            thread::sleep(Duration::from_millis(10));
                        }
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn VMC receiver thread: {e}"))?;

        Ok(Self {
            shared,
            running,
            worker: Some(worker),
            config,
        })
    }

    /// Returns `true` if VMC packets were received within the last 500 ms.
    pub fn is_connected(&self) -> bool {
        if !self.config.enabled {
            return false;
        }
        self.shared
            .lock()
            .ok()
            .and_then(|s| s.last_packet_time)
            .map(|t| t.elapsed() < Duration::from_millis(500))
            .unwrap_or(false)
    }

    /// Returns the measured incoming packet rate in Hz when connected.
    pub fn packets_per_sec(&self) -> f32 {
        if !self.is_connected() {
            return 0.0;
        }
        self.shared
            .lock()
            .map(|s| s.packets_per_sec)
            .unwrap_or(0.0)
    }
}

impl Drop for VmcReceiver {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn process_osc_packet(packet: &OscPacket, state: &mut VmcSharedState) {
    match packet {
        OscPacket::Message(msg) => process_osc_message(msg, state),
        OscPacket::Bundle(bundle) => {
            for content in &bundle.content {
                process_osc_packet(content, state);
            }
        }
    }
}

fn process_osc_message(msg: &OscMessage, state: &mut VmcSharedState) {
    match msg.addr.as_str() {
        "/VMC/Ext/Root/Pos" => {
            if let Some((_, pose)) = parse_bone_pose(&msg.args) {
                state.root_pose = Some(pose);
            }
        }
        "/VMC/Ext/Bone/Pos" => {
            if let Some((bone_name, pose)) = parse_bone_pose(&msg.args) {
                if let Some(human_bone) = parse_vmc_humanoid_bone(&bone_name) {
                    state.bone_poses.insert(human_bone, pose);
                }
            }
        }
        "/VMC/Ext/Blend/Val" => {
            if msg.args.len() >= 2 {
                if let (Some(raw_name), Some(val)) =
                    (osc_as_string(&msg.args[0]), osc_as_f32(&msg.args[1]))
                {
                    let normalized = normalize_vmc_blend_name(&raw_name);
                    state.staged_blends.insert(normalized, val.clamp(0.0, 1.0));
                }
            }
        }
        "/VMC/Ext/Blend/Apply" => {
            for (k, v) in state.staged_blends.drain() {
                state.active_blends.insert(k, v);
            }
        }
        _ => {}
    }
}

fn parse_bone_pose(args: &[OscType]) -> Option<(String, BonePose)> {
    if args.len() < 8 {
        return None;
    }
    let name = osc_as_string(&args[0])?;
    let px = osc_as_f32(&args[1])?;
    let py = osc_as_f32(&args[2])?;
    let pz = osc_as_f32(&args[3])?;
    let qx = osc_as_f32(&args[4])?;
    let qy = osc_as_f32(&args[5])?;
    let qz = osc_as_f32(&args[6])?;
    let qw = osc_as_f32(&args[7])?;

    Some((
        name,
        BonePose {
            position: unity_pos_to_gltf(Vec3::new(px, py, pz)),
            rotation: unity_quat_to_gltf(Quat::from_xyzw(qx, qy, qz, qw)),
        },
    ))
}

#[inline]
fn osc_as_string(arg: &OscType) -> Option<String> {
    match arg {
        OscType::String(s) => Some(s.clone()),
        _ => None,
    }
}

#[inline]
fn osc_as_f32(arg: &OscType) -> Option<f32> {
    match arg {
        OscType::Float(f) => Some(*f),
        OscType::Double(d) => Some(*d as f32),
        OscType::Int(i) => Some(*i as f32),
        _ => None,
    }
}

/// Converts a position from Unity Left-Handed (+X right, +Y up, +Z forward)
/// to glTF 2.0 / VRM 1.0 Right-Handed (+X character-left, +Y up, +Z forward).
#[inline]
pub fn unity_pos_to_gltf(p: Vec3) -> Vec3 {
    Vec3::new(-p.x, p.y, p.z)
}

/// Converts a local rotation quaternion from Unity Left-Handed to glTF 2.0 / VRM 1.0 Right-Handed.
#[inline]
pub fn unity_quat_to_gltf(q: Quat) -> Quat {
    Quat::from_xyzw(q.x, -q.y, -q.z, q.w).normalize()
}

/// Maps standard `UnityEngine.HumanBodyBones` names sent over VMC.
pub fn parse_vmc_humanoid_bone(name: &str) -> Option<HumanoidBone> {
    HumanoidBone::from_vrm_name(name)
}

/// Normalizes VRM 0.x / VMC / ARKit expression names to unified `VrmAvatar` presets.
pub fn normalize_vmc_blend_name(raw: &str) -> String {
    match raw {
        "A" | "a" | "aa" => "aa".to_string(),
        "I" | "i" | "ih" => "ih".to_string(),
        "U" | "u" | "ou" => "ou".to_string(),
        "E" | "e" | "ee" => "ee".to_string(),
        "O" | "o" | "oh" => "oh".to_string(),
        "Blink" | "blink" => "blink".to_string(),
        "Blink_L" | "blink_l" | "blinkLeft" | "eyeBlinkLeft" => "blinkLeft".to_string(),
        "Blink_R" | "blink_r" | "blinkRight" | "eyeBlinkRight" => "blinkRight".to_string(),
        "Joy" | "joy" | "happy" => "happy".to_string(),
        "Angry" | "angry" => "angry".to_string(),
        "Sorrow" | "sorrow" | "sad" => "sad".to_string(),
        "Fun" | "fun" | "relaxed" => "relaxed".to_string(),
        "Surprised" | "surprised" => "surprised".to_string(),
        other => other.to_string(),
    }
}

/// ECS system that applies VMC bone poses (with SLERP) and expressions,
/// and arbitrates mouth control with `MicrophoneLipsync`.
pub fn update_vmc_system(
    world: &mut World,
    vmc: &mut VmcReceiver,
    lipsync: Option<&mut MicrophoneLipsync>,
    dt: f32,
) {
    let connected = vmc.is_connected();

    // Arbitrate mouth control with microphone lipsync
    if let Some(ls) = lipsync {
        ls.config.override_active = !(connected && vmc.config.override_mic_lipsync);
    }

    if !connected {
        return;
    }

    let (root_pose, bone_poses, active_blends) = match vmc.shared.lock() {
        Ok(state) => (
            state.root_pose,
            state.bone_poses.clone(),
            state.active_blends.clone(),
        ),
        Err(_) => return,
    };

    let clamped_dt = dt.clamp(0.0001, 0.05);
    let slerp_t = (1.0 - (-vmc.config.smoothing_speed * clamped_dt).exp()).clamp(0.0, 1.0);

    for er in world.iter() {
        let Some(mut avatar) = er.get::<&mut VrmAvatar>() else {
            continue;
        };

        // 1. Apply humanoid bone rotations with smooth SLERP
        for (bone, target_pose) in &bone_poses {
            if let Some(&bone_entity) = avatar.humanoid_bones.get(bone) {
                if let Ok(mut tf) = world.get::<&mut Transform>(bone_entity) {
                    let current = quat_from_transform(&tf);
                    let blended = current.slerp(target_pose.rotation, slerp_t);
                    set_transform_quat(&mut tf, blended);
                }
            }
        }

        // 2. Apply optional root position & rotation
        if vmc.config.apply_root_transform {
            if let Some(root) = root_pose {
                if let Some(mut root_tf) = er.get::<&mut Transform>() {
                    root_tf.position = root_tf.position.lerp(root.position, slerp_t);
                    let current = quat_from_transform(&root_tf);
                    set_transform_quat(&mut root_tf, current.slerp(root.rotation, slerp_t));
                }
            }
        }

        // 3. Apply received facial blendshapes
        let mut changed = false;
        for (expr_name, &weight) in &active_blends {
            if let Some(existing) = avatar.expression_weights.get_mut(expr_name.as_str()) {
                if (*existing - weight).abs() > 1e-4 {
                    *existing = weight;
                    changed = true;
                }
            } else if weight.abs() > 1e-4 {
                avatar.expression_weights.insert(expr_name.clone(), weight);
                changed = true;
            }
        }
        if changed {
            avatar.weights_dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rosc::{OscBundle, OscTime};

    #[test]
    fn test_unity_quat_to_gltf_yaw_and_roll() {
        let angle = 0.7_f32;

        // Pure yaw around Y: Unity (+qy) -> glTF (-qy)
        let unity_yaw = Quat::from_rotation_y(angle);
        let gltf_yaw = unity_quat_to_gltf(unity_yaw);
        let expected_yaw = Quat::from_rotation_y(-angle);
        assert!(
            gltf_yaw.dot(expected_yaw).abs() > 0.9999,
            "Yaw conversion mismatch: got {:?}, expected {:?}",
            gltf_yaw,
            expected_yaw
        );

        // Pure roll around Z: Unity (+qz) -> glTF (-qz)
        let unity_roll = Quat::from_rotation_z(angle);
        let gltf_roll = unity_quat_to_gltf(unity_roll);
        let expected_roll = Quat::from_rotation_z(-angle);
        assert!(
            gltf_roll.dot(expected_roll).abs() > 0.9999,
            "Roll conversion mismatch: got {:?}, expected {:?}",
            gltf_roll,
            expected_roll
        );

        // Position X reflection
        let pos = unity_pos_to_gltf(Vec3::new(1.5, 2.0, -3.0));
        assert_eq!(pos, Vec3::new(-1.5, 2.0, -3.0));
    }

    #[test]
    fn test_osc_bundle_decode_vmc_bone_and_blends() {
        let q_head = Quat::from_rotation_y(0.5);
        let bundle = OscPacket::Bundle(OscBundle {
            timetag: OscTime::from((0, 1)),
            content: vec![
                OscPacket::Message(OscMessage {
                    addr: "/VMC/Ext/Bone/Pos".to_string(),
                    args: vec![
                        OscType::String("Head".to_string()),
                        OscType::Float(0.1),
                        OscType::Float(1.5),
                        OscType::Float(0.2),
                        OscType::Float(q_head.x),
                        OscType::Float(q_head.y),
                        OscType::Float(q_head.z),
                        OscType::Float(q_head.w),
                    ],
                }),
                OscPacket::Message(OscMessage {
                    addr: "/VMC/Ext/Blend/Val".to_string(),
                    args: vec![OscType::String("A".to_string()), OscType::Float(0.85)],
                }),
                OscPacket::Message(OscMessage {
                    addr: "/VMC/Ext/Blend/Val".to_string(),
                    args: vec![OscType::String("Joy".to_string()), OscType::Float(0.6)],
                }),
                OscPacket::Message(OscMessage {
                    addr: "/VMC/Ext/Blend/Val".to_string(),
                    args: vec![OscType::String("Blink".to_string()), OscType::Float(1.0)],
                }),
                OscPacket::Message(OscMessage {
                    addr: "/VMC/Ext/Blend/Apply".to_string(),
                    args: vec![],
                }),
            ],
        });

        let encoded = rosc::encoder::encode(&bundle).expect("OSC bundle encode should succeed");
        let (_, decoded) = rosc::decoder::decode_udp(&encoded).expect("OSC bundle decode should succeed");

        let mut state = VmcSharedState::default();
        process_osc_packet(&decoded, &mut state);

        let head_pose = state
            .bone_poses
            .get(&HumanoidBone::Head)
            .expect("Head bone pose should be decoded");
        assert!((head_pose.position.x - (-0.1)).abs() < 1e-5);
        assert!(head_pose.rotation.dot(Quat::from_rotation_y(-0.5)).abs() > 0.9999);

        assert!((state.active_blends["aa"] - 0.85).abs() < 1e-5);
        assert!((state.active_blends["happy"] - 0.6).abs() < 1e-5);
        assert!((state.active_blends["blink"] - 1.0).abs() < 1e-5);
    }
}
