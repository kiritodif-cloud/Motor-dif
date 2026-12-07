use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};

use glam::Vec3;
use crate::assets::{EntityDef, PhysicsDef};
use crate::ecs::Transform;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct HudButtonDef {
    pub id: String,
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub callback: String,
}

pub fn lua_to_json(val: &mlua::Value) -> serde_json::Value {
    match val {
        mlua::Value::Nil => serde_json::Value::Null,
        mlua::Value::Boolean(b) => serde_json::Value::Bool(*b),
        mlua::Value::Integer(i) => serde_json::json!(*i),
        mlua::Value::Number(n) => serde_json::json!(*n),
        mlua::Value::String(s) => {
            if let Ok(str_val) = s.to_str() {
                serde_json::Value::String(str_val.to_string())
            } else {
                serde_json::Value::Null
            }
        }
        mlua::Value::Table(t) => {
            let mut is_array = true;
            let mut max_idx = 0;
            for pair in t.clone().pairs::<mlua::Value, mlua::Value>() {
                if let Ok((mlua::Value::Integer(idx), _)) = pair {
                    if idx > 0 {
                        max_idx = max_idx.max(idx as usize);
                        continue;
                    }
                }
                is_array = false;
                break;
            }
            if is_array && max_idx > 0 {
                let mut arr = Vec::with_capacity(max_idx);
                for i in 1..=max_idx {
                    let v: mlua::Value = t.get(i).unwrap_or(mlua::Value::Nil);
                    arr.push(lua_to_json(&v));
                }
                serde_json::Value::Array(arr)
            } else {
                let mut map = serde_json::Map::new();
                for pair in t.clone().pairs::<String, mlua::Value>() {
                    if let Ok((k, v)) = pair {
                        map.insert(k, lua_to_json(&v));
                    }
                }
                serde_json::Value::Object(map)
            }
        }
        _ => serde_json::Value::Null,
    }
}

pub fn json_to_lua(lua: &mlua::Lua, val: &serde_json::Value) -> mlua::Result<mlua::Value> {
    match val {
        serde_json::Value::Null => Ok(mlua::Value::Nil),
        serde_json::Value::Bool(b) => Ok(mlua::Value::Boolean(*b)),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(mlua::Value::Integer(i))
            } else {
                Ok(mlua::Value::Number(n.as_f64().unwrap_or(0.0)))
            }
        }
        serde_json::Value::String(s) => Ok(mlua::Value::String(lua.create_string(s)?)),
        serde_json::Value::Array(arr) => {
            let tbl = lua.create_table()?;
            for (idx, item) in arr.iter().enumerate() {
                tbl.set(idx + 1, json_to_lua(lua, item)?)?;
            }
            Ok(mlua::Value::Table(tbl))
        }
        serde_json::Value::Object(map) => {
            let tbl = lua.create_table()?;
            for (k, v) in map {
                tbl.set(k.as_str(), json_to_lua(lua, v)?)?;
            }
            Ok(mlua::Value::Table(tbl))
        }
    }
}

pub fn sanitize_save_slot_name(slot: &str) -> Option<String> {
    let trimmed = slot.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Only allow alphanumeric, underscore, and hyphen: [a-zA-Z0-9_-]
    // Strictly rejects path traversal characters like '..', '/', '\', ':', null bytes, etc.
    if !trimmed.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return None;
    }
    Some(trimmed.to_string())
}

pub fn get_saves_dir() -> std::path::PathBuf {
    crate::resolve_workspace_root().join("saves")
}

#[derive(Clone)]
pub struct LuaEngineContext {
    pub pressed_keys: Arc<RwLock<HashSet<String>>>,
    pub just_pressed_keys: Arc<RwLock<HashSet<String>>>,
    pub pending_spawns: Arc<Mutex<Vec<EntityDef>>>,
    pub pending_destroys: Arc<Mutex<Vec<String>>>,
    pub pending_parents: Arc<Mutex<Vec<(String, Option<String>)>>>,
    pub pending_lights: Arc<Mutex<Vec<(String, [f32; 3], f32, f32)>>>,
    pub pending_particles: Arc<Mutex<Vec<crate::particles::ParticleSpawnRequest>>>,
    pub pending_camera_sets: Arc<Mutex<Vec<([f32; 3], [f32; 3])>>>,
    pub pending_camera_follows: Arc<Mutex<Vec<(Option<String>, [f32; 3], f32)>>>,
    pub pending_camera_shakes: Arc<Mutex<Vec<(f32, f32, f32)>>>,
    pub pending_camera_lerps: Arc<Mutex<Vec<([f32; 3], [f32; 3], f32)>>>,
    pub pending_camera_orbits: Arc<Mutex<Vec<(Option<String>, f32, f32, f32)>>>,
    pub pending_tweens: Arc<Mutex<Vec<crate::tweens::TweenRequest>>>,
    pub pending_scene_load: Arc<Mutex<Option<String>>>,
    pub pending_sprite_frames: Arc<Mutex<Vec<(String, u32, u32, u32)>>>,
    pub save_data_store: Arc<RwLock<HashMap<String, serde_json::Value>>>,
    pub hud_buttons: Arc<RwLock<HashMap<String, HudButtonDef>>>,
    pub pending_button_clicks: Arc<Mutex<Vec<String>>>,
    pub hud_texts: Arc<RwLock<BTreeMap<String, String>>>,
    pub world_entities: Arc<RwLock<HashMap<String, [f32; 9]>>>,
    pub audio: Arc<Mutex<crate::audio::AudioManager>>,
    pub pending_post_process: Arc<Mutex<Option<crate::assets::PostProcessDef>>>,
    pub post_process_settings: Arc<RwLock<crate::assets::PostProcessDef>>,
    pub pending_materials: Arc<Mutex<Vec<MaterialUpdate>>>,
    pub pending_pbr_materials: Arc<Mutex<Vec<PbrMaterialUpdate>>>,
    pub pending_spot_lights: Arc<Mutex<Vec<SpotLightUpdate>>>,
    pub pending_joints: Arc<Mutex<Vec<JointCommand>>>,
    pub pending_trails: Arc<Mutex<Vec<TrailCommand>>>,
    pub debug_lines: Arc<Mutex<Vec<DebugLine3D>>>,
    pub debug_rings: Arc<Mutex<Vec<DebugRing3D>>>,
    pub world_labels: Arc<RwLock<HashMap<String, WorldLabel>>>,
    pub world_texts: Arc<RwLock<HashMap<String, WorldTextItem>>>,
    pub rtt_effects: Arc<RwLock<HashMap<String, (String, f32)>>>,
    pub pending_net_proximity_audio: Arc<Mutex<Vec<crate::net::ProximityAudioMsg>>>,
    pub blob_shadows: Arc<RwLock<HashMap<String, BlobShadowItem>>>,
    pub decals: Arc<Mutex<Vec<DecalItem>>>,
    pub pending_cam_spline: Arc<Mutex<Option<CamSplineCmd>>>,
    pub interact_prompts: Arc<RwLock<HashMap<String, InteractPromptItem>>>,
    pub objectives: Arc<RwLock<Vec<ObjectiveItem>>>,
    pub debug_draw_nav: Arc<std::sync::atomic::AtomicBool>,
    pub inventory: Arc<RwLock<HashMap<String, u32>>>,
    pub active_dialogue: Arc<RwLock<Option<DialogueState>>>,
    pub pending_dialogue_choices: Arc<Mutex<Vec<String>>>,
    pub entity_poses: Arc<RwLock<HashMap<String, ([f32; 3], [f32; 3])>>>,
    pub entity_health: Arc<RwLock<HashMap<String, (f32, f32)>>>,
    pub pending_cam_fov: Arc<Mutex<Option<(f32, f32)>>>,
    pub floating_texts: Arc<Mutex<Vec<FloatingText>>>,
    pub pending_environment: Arc<Mutex<Option<crate::assets::EnvironmentDef>>>,
    pub environment_settings: Arc<RwLock<crate::assets::EnvironmentDef>>,
    pub physics_raycaster: Arc<RwLock<Option<PhysicsRaycaster>>>,
    pub game_ui_elements: Arc<RwLock<Vec<crate::game_ui::UiElement>>>,
    pub hidden_ui_ids: Arc<RwLock<HashSet<String>>>,
    pub pointer_over_ui: Arc<std::sync::atomic::AtomicBool>,
    pub pending_anims: Arc<Mutex<Vec<AnimationCommand>>>,
    pub anim_playing_states: Arc<RwLock<HashMap<String, bool>>>,
    pub event_listeners: Arc<RwLock<HashMap<String, Vec<String>>>>,
    pub pending_events: Arc<Mutex<Vec<(String, serde_json::Value)>>>,
    pub timers: Arc<Mutex<Vec<LuaTimer>>>,
    pub next_timer_id: Arc<std::sync::atomic::AtomicU64>,
    pub input_map: Arc<RwLock<crate::input_map::InputMap>>,
    pub mouse_info: Arc<RwLock<crate::input_map::MouseInfo>>,
    pub active_camera: Arc<RwLock<crate::camera::Camera>>,
    pub nav_grid: Arc<RwLock<crate::nav::NavGrid>>,
    pub pending_nav_bake: Arc<Mutex<Option<(f32, f32, f32, Option<f32>)>>>,
    pub active_terrain: Arc<RwLock<Option<crate::level_forge::TerrainHeightmap>>>,
    pub pending_rig_commands: Arc<Mutex<Vec<RigCommand>>>,
    pub pending_vfx_commands: Arc<Mutex<Vec<VfxCommand>>>,
    pub pointer_locked: Arc<std::sync::atomic::AtomicBool>,
    pub pointer_lock_command: Arc<std::sync::atomic::AtomicI32>,
    pub active_voxel_world: Arc<RwLock<Option<crate::voxel_forge::VoxelWorld>>>,
    pub active_smooth_world: Arc<RwLock<Option<crate::smooth_voxel::SmoothVoxelWorld>>>,
    pub time_of_day: Arc<RwLock<Option<f32>>>,
    pub active_viewmodel: Arc<RwLock<Option<ViewModelDef>>>,
    pub pending_viewmodel_action: Arc<Mutex<Option<(String, f32)>>>,
    pub last_dt: Arc<std::sync::atomic::AtomicU32>,
    pub pending_entity_transforms: Arc<Mutex<Vec<(String, [f32; 4])>>>,
    pub time_scale: Arc<std::sync::atomic::AtomicU32>,
    pub hitstop_timer: Arc<std::sync::atomic::AtomicU32>,
    pub grounded_entities: Arc<RwLock<HashMap<String, bool>>>,
    pub pending_collision_groups: Arc<Mutex<Vec<(String, Option<u32>, Option<u32>)>>>,
    pub pending_character_moves: Arc<Mutex<Vec<(String, [f32; 3])>>>,
    pub gamepad_info: Arc<RwLock<crate::input_map::GamepadState>>,
    pub pending_ui_tweens: Arc<Mutex<Vec<crate::tweens::UiTween>>>,
    pub active_ui_tweens: Arc<Mutex<Vec<crate::tweens::UiTween>>>,
    pub pending_rtt_targets: Arc<Mutex<Vec<(String, u32, u32)>>>,
    pub pending_rtt_cameras: Arc<Mutex<Vec<(String, String, f32, f32)>>>,
    pub pending_rtt_materials: Arc<Mutex<Vec<(String, String, bool)>>>,
    pub pending_rtt_frozen: Arc<Mutex<Vec<(String, bool)>>>,
    pub pending_net_commands: Arc<Mutex<Vec<NetCommand>>>,
    pub net_state: Arc<RwLock<NetState>>,
    pub vrm_state: crate::vrm::lua_bindings::VrmLuaState,
}

#[derive(Debug, Clone)]
pub enum NetCommand {
    Host { port: u16 },
    Connect { addr: String },
    Disconnect,
    Send { channel: u8, message: Vec<u8> },
    Broadcast { channel: u8, message: Vec<u8> },
}

#[derive(Debug, Clone)]
pub struct NetState {
    pub is_server: bool,
    pub is_client: bool,
    pub client_id: u64,
    pub peer_count: usize,
    pub rtt_ms: f64,
}

impl Default for NetState {
    fn default() -> Self {
        Self {
            is_server: false,
            is_client: false,
            client_id: 0,
            peer_count: 0,
            rtt_ms: 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ViewModelDef {
    pub mesh: String,
    pub texture: Option<String>,
    pub offset: [f32; 3],
    pub scale: [f32; 3],
}

#[derive(Debug, Clone)]
pub enum VfxCommand {
    Spawn {
        recipe_or_preset: String,
        position: [f32; 3],
    },
    Attach {
        entity_id: String,
        recipe_or_preset: String,
    },
    Stop {
        entity_id: String,
    },
}

#[derive(Debug, Clone)]
pub enum RigCommand {
    SetLookTarget {
        entity_id: String,
        target: [f32; 3],
    },
    ClearLookTarget {
        entity_id: String,
    },
    TriggerRecoil {
        entity_id: String,
        strength: f32,
    },
    AttachPart {
        entity_id: String,
        bone_name: String,
        part_entity_id: String,
        offset: [f32; 3],
    },
    DetachPart {
        entity_id: String,
        part_entity_id: String,
    },
}

#[derive(Debug, Clone)]
pub struct WorldTextItem {
    pub id: String,
    pub text: String,
    pub position: [f32; 3],
    pub color: [f32; 4],
    pub size: f32,
}

#[derive(Debug, Clone)]
pub struct BlobShadowItem {
    pub id: String,
    pub entity_id: String,
    pub radius: f32,
    pub opacity: f32,
    pub ground_y: f32,
}

#[derive(Debug, Clone)]
pub struct DecalItem {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub size: f32,
    pub color: [f32; 4],
    pub remaining: f32,
}

#[derive(Debug, Clone)]
pub enum CamSplineCmd {
    Play {
        points: Vec<[f32; 3]>,
        targets: Vec<[f32; 3]>,
        duration: f32,
        loop_spline: bool,
    },
    Stop,
}

#[derive(Debug, Clone)]
pub struct InteractPromptItem {
    pub id: String,
    pub key_hint: String,
    pub text: String,
    pub position: [f32; 3],
}

#[derive(Debug, Clone)]
pub struct ObjectiveItem {
    pub id: String,
    pub title: String,
    pub completed: bool,
}

#[derive(Debug, Clone)]
pub struct DialogueState {
    pub speaker: String,
    pub text: String,
    pub options: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct LuaTimer {
    pub id: u64,
    pub callback: String,
    pub remaining: f32,
    pub interval: Option<f32>,
}

#[derive(Debug, Clone)]
pub enum AnimationCommand {
    Play {
        entity_id: String,
        clip_name: String,
        looping: bool,
        blend_duration: f32,
    },
    Stop {
        entity_id: String,
    },
    SetSpeed {
        entity_id: String,
        speed: f32,
    },
    PlayPreset {
        entity_id: String,
        preset_name: String,
    },
}

#[derive(Clone)]
pub struct PhysicsRaycaster {
    pub broad_phase: rapier3d::geometry::DefaultBroadPhase,
    pub narrow_phase: rapier3d::geometry::NarrowPhase,
    pub rigid_body_set: rapier3d::dynamics::RigidBodySet,
    pub collider_set: rapier3d::geometry::ColliderSet,
    pub collider_to_entity: HashMap<rapier3d::geometry::ColliderHandle, String>,
}

#[derive(Debug, Clone)]
pub struct TrailCommand {
    pub entity_id: String,
    pub color: [f32; 4],
    pub lifetime: f32,
    pub width: f32,
}

#[derive(Debug, Clone)]
pub struct DebugLine3D {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub color: [f32; 4],
}

#[derive(Debug, Clone)]
pub struct DebugRing3D {
    pub center: [f32; 3],
    pub radius: f32,
    pub color: [f32; 4],
}

#[derive(Debug, Clone)]
pub struct WorldLabel {
    pub entity_id: String,
    pub text: String,
    pub offset_y: f32,
    pub color: [f32; 3],
}

#[derive(Debug, Clone)]
pub struct FloatingText {
    pub position: [f32; 3],
    pub text: String,
    pub color: [f32; 3],
    pub lifetime: f32,
    pub elapsed: f32,
}

#[derive(Debug, Clone)]
pub struct MaterialUpdate {
    pub entity_id: String,
    pub color: Option<[f32; 4]>,
    pub emissive: Option<f32>,
    pub fresnel_color: Option<[f32; 3]>,
    pub fresnel_power: Option<f32>,
    pub blend_mode: Option<String>,
    pub wireframe: Option<bool>,
    pub uv_scroll: Option<[f32; 2]>,
    pub uv_scale: Option<[f32; 2]>,
}

#[derive(Debug, Clone)]
pub struct JointCommand {
    pub entity_a: String,
    pub entity_b: String,
    pub joint_type: String,
    pub anchor_a: [f32; 3],
    pub anchor_b: [f32; 3],
    pub axis: [f32; 3],
}

pub struct SpotLightUpdate {
    pub entity_id: String,
    pub color: [f32; 3],
    pub intensity: f32,
    pub radius: f32,
    pub inner_angle: f32,
    pub outer_angle: f32,
    pub direction: Option<[f32; 3]>,
}

#[derive(Debug, Clone)]
pub struct PbrMaterialUpdate {
    pub entity_id: String,
    pub normal_map: Option<Option<String>>,
    pub metallic_roughness_map: Option<Option<String>>,
    pub emissive_map: Option<Option<String>>,
    pub metallic: Option<f32>,
    pub roughness: Option<f32>,
    pub normal_scale: Option<f32>,
    pub emissive_intensity: Option<f32>,
}

pub fn check_key_match(keys: &HashSet<String>, clean: &str) -> bool {
    if keys.contains(clean) {
        return true;
    }
    match clean {
        " " | "SPACE" => keys.contains("SPACE"),
        "SHIFT" => keys.contains("SHIFT") || keys.contains("SHIFTLEFT") || keys.contains("SHIFTRIGHT"),
        "CTRL" | "CONTROL" => keys.contains("CONTROL") || keys.contains("CONTROLLEFT") || keys.contains("CONTROLRIGHT"),
        "1" => keys.contains("DIGIT1") || keys.contains("NUMPAD1"),
        "2" => keys.contains("DIGIT2") || keys.contains("NUMPAD2"),
        "3" => keys.contains("DIGIT3") || keys.contains("NUMPAD3"),
        _ => false,
    }
}

impl LuaEngineContext {
    pub fn new(
        pressed_keys: Arc<RwLock<HashSet<String>>>,
        audio: Arc<Mutex<crate::audio::AudioManager>>,
    ) -> Self {
        let save_data_store = {
            let p = Path::new("assets/save_data.json");
            let map = if p.exists() {
                if let Ok(c) = fs::read_to_string(p) {
                    serde_json::from_str::<HashMap<String, serde_json::Value>>(&c).unwrap_or_default()
                } else {
                    HashMap::new()
                }
            } else {
                HashMap::new()
            };
            Arc::new(RwLock::new(map))
        };

        Self {
            pressed_keys,
            just_pressed_keys: Arc::new(RwLock::new(HashSet::new())),
            pending_spawns: Arc::new(Mutex::new(Vec::new())),
            pending_destroys: Arc::new(Mutex::new(Vec::new())),
            pending_parents: Arc::new(Mutex::new(Vec::new())),
            pending_lights: Arc::new(Mutex::new(Vec::new())),
            pending_particles: Arc::new(Mutex::new(Vec::new())),
            pending_camera_sets: Arc::new(Mutex::new(Vec::new())),
            pending_camera_follows: Arc::new(Mutex::new(Vec::new())),
            pending_camera_shakes: Arc::new(Mutex::new(Vec::new())),
            pending_camera_lerps: Arc::new(Mutex::new(Vec::new())),
            pending_camera_orbits: Arc::new(Mutex::new(Vec::new())),
            pending_tweens: Arc::new(Mutex::new(Vec::new())),
            pending_scene_load: Arc::new(Mutex::new(None)),
            pending_sprite_frames: Arc::new(Mutex::new(Vec::new())),
            save_data_store,
            hud_buttons: Arc::new(RwLock::new(HashMap::new())),
            pending_button_clicks: Arc::new(Mutex::new(Vec::new())),
            hud_texts: Arc::new(RwLock::new(BTreeMap::new())),
            world_entities: Arc::new(RwLock::new(HashMap::new())),
            audio,
            pending_post_process: Arc::new(Mutex::new(None)),
            post_process_settings: Arc::new(RwLock::new(crate::assets::PostProcessDef::default())),
            pending_materials: Arc::new(Mutex::new(Vec::new())),
            pending_pbr_materials: Arc::new(Mutex::new(Vec::new())),
            pending_spot_lights: Arc::new(Mutex::new(Vec::new())),
            pending_joints: Arc::new(Mutex::new(Vec::new())),
            pending_trails: Arc::new(Mutex::new(Vec::new())),
            debug_lines: Arc::new(Mutex::new(Vec::new())),
            debug_rings: Arc::new(Mutex::new(Vec::new())),
            world_labels: Arc::new(RwLock::new(HashMap::new())),
            world_texts: Arc::new(RwLock::new(HashMap::new())),
            rtt_effects: Arc::new(RwLock::new(HashMap::new())),
            pending_net_proximity_audio: Arc::new(Mutex::new(Vec::new())),
            blob_shadows: Arc::new(RwLock::new(HashMap::new())),
            decals: Arc::new(Mutex::new(Vec::new())),
            pending_cam_spline: Arc::new(Mutex::new(None)),
            interact_prompts: Arc::new(RwLock::new(HashMap::new())),
            objectives: Arc::new(RwLock::new(Vec::new())),
            debug_draw_nav: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            inventory: Arc::new(RwLock::new(HashMap::new())),
            active_dialogue: Arc::new(RwLock::new(None)),
            pending_dialogue_choices: Arc::new(Mutex::new(Vec::new())),
            entity_poses: Arc::new(RwLock::new(HashMap::new())),
            entity_health: Arc::new(RwLock::new(HashMap::new())),
            pending_cam_fov: Arc::new(Mutex::new(None)),
            floating_texts: Arc::new(Mutex::new(Vec::new())),
            pending_environment: Arc::new(Mutex::new(None)),
            environment_settings: Arc::new(RwLock::new(crate::assets::EnvironmentDef::default())),
            physics_raycaster: Arc::new(RwLock::new(None)),
            game_ui_elements: Arc::new(RwLock::new(Vec::new())),
            hidden_ui_ids: Arc::new(RwLock::new(HashSet::new())),
            pointer_over_ui: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            pending_anims: Arc::new(Mutex::new(Vec::new())),
            anim_playing_states: Arc::new(RwLock::new(HashMap::new())),
            event_listeners: Arc::new(RwLock::new(HashMap::new())),
            pending_events: Arc::new(Mutex::new(Vec::new())),
            timers: Arc::new(Mutex::new(Vec::new())),
            next_timer_id: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            input_map: {
                let p1 = std::path::Path::new("assets/input_config.json");
                let p2 = std::path::Path::new("assets/input_map.json");
                let path = if p1.exists() || !p2.exists() { p1 } else { p2 };
                Arc::new(RwLock::new(crate::input_map::InputMap::load_or_default(path)))
            },
            mouse_info: Arc::new(RwLock::new(crate::input_map::MouseInfo::default())),
            gamepad_info: Arc::new(RwLock::new(crate::input_map::GamepadState::default())),
            pending_ui_tweens: Arc::new(Mutex::new(Vec::new())),
            active_ui_tweens: Arc::new(Mutex::new(Vec::new())),
            pending_rtt_targets: Arc::new(Mutex::new(Vec::new())),
            pending_rtt_cameras: Arc::new(Mutex::new(Vec::new())),
            pending_rtt_materials: Arc::new(Mutex::new(Vec::new())),
            pending_rtt_frozen: Arc::new(Mutex::new(Vec::new())),
            pending_net_commands: Arc::new(Mutex::new(Vec::new())),
            net_state: Arc::new(RwLock::new(NetState::default())),
            vrm_state: crate::vrm::lua_bindings::VrmLuaState::new(),
            active_camera: Arc::new(RwLock::new(crate::camera::Camera::new_3d(glam::Vec3::new(0.0, 3.5, 9.0), glam::Vec3::ZERO, 16.0 / 9.0))),
            nav_grid: Arc::new(RwLock::new(crate::nav::NavGrid::new(1.0, 20.0))),
            pending_nav_bake: Arc::new(Mutex::new(None)),
            active_terrain: Arc::new(RwLock::new(None)),
            pending_rig_commands: Arc::new(Mutex::new(Vec::new())),
            pending_vfx_commands: Arc::new(Mutex::new(Vec::new())),
            pointer_locked: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            pointer_lock_command: Arc::new(std::sync::atomic::AtomicI32::new(0)),
            active_voxel_world: Arc::new(RwLock::new(None)),
            active_smooth_world: Arc::new(RwLock::new(None)),
            time_of_day: Arc::new(RwLock::new(None)),
            active_viewmodel: Arc::new(RwLock::new(None)),
            pending_viewmodel_action: Arc::new(Mutex::new(None)),
            last_dt: Arc::new(std::sync::atomic::AtomicU32::new(0.01666667f32.to_bits())),
            pending_entity_transforms: Arc::new(Mutex::new(Vec::new())),
            time_scale: Arc::new(std::sync::atomic::AtomicU32::new(1.0f32.to_bits())),
            hitstop_timer: Arc::new(std::sync::atomic::AtomicU32::new(0.0f32.to_bits())),
            grounded_entities: Arc::new(RwLock::new(HashMap::new())),
            pending_collision_groups: Arc::new(Mutex::new(Vec::new())),
            pending_character_moves: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn clear_timers_and_events(&self) {
        if let Ok(mut t) = self.timers.lock() {
            t.clear();
        }
        if let Ok(mut e) = self.pending_events.lock() {
            e.clear();
        }
        if let Ok(mut ui) = self.game_ui_elements.write() {
            ui.clear();
        }
        if let Ok(mut pt) = self.pending_ui_tweens.lock() {
            pt.clear();
        }
        if let Ok(mut at) = self.active_ui_tweens.lock() {
            at.clear();
        }
        if let Ok(mut labels) = self.world_labels.write() {
            labels.clear();
        }
        if let Ok(mut wtexts) = self.world_texts.write() {
            wtexts.clear();
        }
        if let Ok(mut reff) = self.rtt_effects.write() {
            reff.clear();
        }
        if let Ok(mut pa) = self.pending_net_proximity_audio.lock() {
            pa.clear();
        }
        if let Ok(mut bs) = self.blob_shadows.write() {
            bs.clear();
        }
        if let Ok(mut dc) = self.decals.lock() {
            dc.clear();
        }
        if let Ok(mut cs) = self.pending_cam_spline.lock() {
            *cs = Some(CamSplineCmd::Stop);
        }
        if let Ok(mut ip) = self.interact_prompts.write() {
            ip.clear();
        }
        if let Ok(mut obj) = self.objectives.write() {
            obj.clear();
        }
        self.debug_draw_nav.store(false, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut inv) = self.inventory.write() {
            inv.clear();
        }
        if let Ok(mut dlg) = self.active_dialogue.write() {
            *dlg = None;
        }
        if let Ok(mut dc) = self.pending_dialogue_choices.lock() {
            dc.clear();
        }
        if let Ok(mut ep) = self.entity_poses.write() {
            ep.clear();
        }
        if let Ok(mut eh) = self.entity_health.write() {
            eh.clear();
        }
        if let Ok(mut cf) = self.pending_cam_fov.lock() {
            *cf = None;
        }
        if let Ok(mut ft) = self.floating_texts.lock() {
            ft.clear();
        }
        if let Ok(mut hud) = self.hud_texts.write() {
            hud.clear();
        }
        if let Ok(mut btns) = self.hud_buttons.write() {
            btns.clear();
        }
    }
}

pub struct ScriptComponent {
    pub path: String,
    pub lua: Option<Arc<Mutex<mlua::Lua>>>,
    pub last_error: Option<String>,
    pub has_error: bool,
    pub pending_forces: Arc<Mutex<Vec<Vec3>>>,
    pub pending_impulses: Arc<Mutex<Vec<Vec3>>>,
}

impl ScriptComponent {
    pub fn new(path: String) -> Self {
        Self {
            path,
            lua: None,
            last_error: None,
            has_error: false,
            pending_forces: Arc::new(Mutex::new(Vec::new())),
            pending_impulses: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn init_or_reload(&mut self, ctx: LuaEngineContext) -> Result<(), String> {
        let path = Path::new(&self.path);
        if !path.exists() {
            let err = format!("Script file '{}' not found on disk", self.path);
            self.last_error = Some(err.clone());
            self.has_error = true;
            return Err(err);
        }

        let code = fs::read_to_string(path)
            .map_err(|e| format!("Error reading script '{}': {}", self.path, e))?;
        self.init_from_source(ctx, &code)
    }

    pub fn init_from_source(&mut self, ctx: LuaEngineContext, code: &str) -> Result<(), String> {
        let lua = mlua::Lua::new();
        crate::vrm::lua_bindings::register_vrm_lua_api(&lua, &ctx.vrm_state)?;

        // 1. is_key_down(key)
        let keys_ref = ctx.pressed_keys.clone();
        let is_key_down = lua
            .create_function(move |_, key: String| {
                let keys = keys_ref.read().unwrap();
                let clean = key.trim().to_uppercase();
                Ok(check_key_match(&keys, &clean))
            })
            .map_err(|e| format!("Failed to register is_key_down: {}", e))?;
        lua.globals().set("is_key_down", is_key_down).map_err(|e| e.to_string())?;

        // 1b. is_key_just_pressed(key)
        let just_pressed_ref = ctx.just_pressed_keys.clone();
        let is_key_just_pressed = lua
            .create_function(move |_, key: String| {
                let keys = just_pressed_ref.read().unwrap();
                let clean = key.trim().to_uppercase();
                Ok(check_key_match(&keys, &clean))
            })
            .map_err(|e| format!("Failed to register is_key_just_pressed: {}", e))?;
        lua.globals().set("is_key_just_pressed", is_key_just_pressed).map_err(|e| e.to_string())?;

        // 2. apply_force(fx, fy, fz) or entity:apply_force(fx, fy, fz)
        let forces_ref = self.pending_forces.clone();
        let apply_force = lua
            .create_function(move |_, args: mlua::MultiValue| {
                let mut nums = Vec::new();
                for val in args {
                    match val {
                        mlua::Value::Number(n) => nums.push(n as f32),
                        mlua::Value::Integer(i) => nums.push(i as f32),
                        _ => {}
                    }
                }
                if nums.len() >= 3 {
                    if let Ok(mut forces) = forces_ref.lock() {
                        forces.push(Vec3::new(nums[0], nums[1], nums[2]));
                    }
                    Ok(())
                } else {
                    Err(mlua::Error::runtime(
                        "Expected: apply_force(fx, fy, fz) or entity:apply_force(fx, fy, fz)",
                    ))
                }
            })
            .map_err(|e| format!("Failed to register apply_force: {}", e))?;
        lua.globals().set("apply_force", apply_force).map_err(|e| e.to_string())?;

        // 3. apply_impulse(ix, iy, iz) or entity:apply_impulse(ix, iy, iz)
        let impulses_ref = self.pending_impulses.clone();
        let apply_impulse = lua
            .create_function(move |_, args: mlua::MultiValue| {
                let mut nums = Vec::new();
                for val in args {
                    match val {
                        mlua::Value::Number(n) => nums.push(n as f32),
                        mlua::Value::Integer(i) => nums.push(i as f32),
                        _ => {}
                    }
                }
                if nums.len() >= 3 {
                    if let Ok(mut impulses) = impulses_ref.lock() {
                        impulses.push(Vec3::new(nums[0], nums[1], nums[2]));
                    }
                    Ok(())
                } else {
                    Err(mlua::Error::runtime(
                        "Expected: apply_impulse(ix, iy, iz) or entity:apply_impulse(ix, iy, iz)",
                    ))
                }
            })
            .map_err(|e| format!("Failed to register apply_impulse: {}", e))?;
        lua.globals().set("apply_impulse", apply_impulse).map_err(|e| e.to_string())?;

        // 4. spawn_entity(def_table)
        let spawns_ref = ctx.pending_spawns.clone();
        let spawn_entity = lua
            .create_function(move |_, args: mlua::MultiValue| {
                let table = match args.into_iter().find_map(|v| match v { mlua::Value::Table(t) => Some(t), _ => None }) {
                    Some(t) => t,
                    None => return Err(mlua::Error::runtime("Expected: spawn_entity({ id = \"...\", mesh = \"...\", x = 0, y = 0, z = 0, ... })")),
                };
                let id: String = table.get("id").unwrap_or_else(|_| "spawned_entity".to_string());
                let mesh: String = table.get("mesh").unwrap_or_else(|_| "cube".to_string());
                let x: f32 = table.get("x").unwrap_or(0.0);
                let y: f32 = table.get("y").unwrap_or(0.0);
                let z: f32 = table.get("z").unwrap_or(0.0);
                let rx: f32 = table.get("rx").unwrap_or(0.0);
                let ry: f32 = table.get("ry").unwrap_or(0.0);
                let rz: f32 = table.get("rz").unwrap_or(0.0);
                let sx: f32 = table.get("sx").unwrap_or(1.0);
                let sy: f32 = table.get("sy").unwrap_or(1.0);
                let sz: f32 = table.get("sz").unwrap_or(1.0);
                let color: [f32; 4] = if let Ok(col_tbl) = table.get::<mlua::Table>("color") {
                    [
                        col_tbl.get(1).unwrap_or(1.0),
                        col_tbl.get(2).unwrap_or(1.0),
                        col_tbl.get(3).unwrap_or(1.0),
                        col_tbl.get(4).unwrap_or(1.0),
                    ]
                } else {
                    [0.8, 0.8, 0.8, 1.0]
                };
                let emissive: f32 = table.get("emissive").unwrap_or(0.0);
                let texture: Option<String> = table.get("texture").ok();
                let script: Option<String> = table.get("script").ok();

                let phys_def = if let Ok(pt) = table.get::<mlua::Table>("physics") {
                    Some(PhysicsDef {
                        body: pt.get("body").unwrap_or_else(|_| "dynamic".to_string()),
                        collider: pt.get("collider").unwrap_or_else(|_| "cuboid".to_string()),
                        mass: pt.get("mass").unwrap_or(1.0),
                        restitution: pt.get("restitution").unwrap_or(0.4),
                        is_sensor: pt.get("is_sensor").ok(),
                        collision_layer: pt.get("collision_layer").ok(),
                        collision_mask: pt.get("collision_mask").ok(),
                    })
                } else {
                    None
                };

                let parent: Option<String> = table.get("parent").ok();
                let fresnel_color: Option<[f32; 3]> = table.get("fresnel_color").ok();
                let fresnel_power: Option<f32> = table.get("fresnel_power").ok();
                let blend_mode: Option<String> = table.get("blend_mode").ok();
                let wireframe: Option<bool> = table.get("wireframe").ok();
                let uv_scroll: Option<[f32; 2]> = table.get("uv_scroll").ok();
                let uv_scale: Option<[f32; 2]> = table.get("uv_scale").ok();

                let entity_def = EntityDef {
                    id,
                    mesh,
                    position: [x, y, z],
                    rotation: [rx, ry, rz],
                    scale: [sx, sy, sz],
                    texture,
                    parent,
                    color,
                    emissive,
                    fresnel_color,
                    fresnel_power,
                    blend_mode,
                    wireframe,
                    uv_scroll,
                    uv_scale,
                    pbr_material: None,
                    script,
                    physics: phys_def,
                    point_light: None,
                    spot_light: None,
                    animation_player: None,
                    procedural_rig: None,
                    vfx_emitter: None,
            camera_target: None,
            material_override_rtt: None, network_id: None, network_sync: None,
                };

                if let Ok(mut spawns) = spawns_ref.lock() {
                    spawns.push(entity_def);
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register spawn_entity: {}", e))?;
        lua.globals().set("spawn_entity", spawn_entity).map_err(|e| e.to_string())?;

        // 5. destroy_entity(id)
        let destroys_ref = ctx.pending_destroys.clone();
        let destroy_entity = lua
            .create_function(move |_, id: String| {
                if let Ok(mut list) = destroys_ref.lock() {
                    list.push(id);
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register destroy_entity: {}", e))?;
        lua.globals().set("destroy_entity", destroy_entity).map_err(|e| e.to_string())?;

        // 6. get_entity(id)
        let entities_ref = ctx.world_entities.clone();
        let get_entity = lua
            .create_function(move |lua, id: Option<String>| {
                if let Some(id) = id {
                    let map = entities_ref.read().unwrap();
                    if let Some(t) = map.get(&id) {
                        let tbl = lua.create_table()?;
                        tbl.set("x", t[0])?;
                        tbl.set("y", t[1])?;
                        tbl.set("z", t[2])?;
                        tbl.set("rx", t[3])?;
                        tbl.set("ry", t[4])?;
                        tbl.set("rz", t[5])?;
                        tbl.set("sx", t[6])?;
                        tbl.set("sy", t[7])?;
                        tbl.set("sz", t[8])?;
                        Ok(Some(tbl))
                    } else {
                        Ok(None)
                    }
                } else {
                    Ok(None)
                }
            })
            .map_err(|e| format!("Failed to register get_entity: {}", e))?;
        lua.globals().set("get_entity", get_entity).map_err(|e| e.to_string())?;

        // 6b. get_all_entities() -> table with [id] = { id, x, y, z, rx, ry, rz, sx, sy, sz }
        let entities_ref_all = ctx.world_entities.clone();
        let get_all_entities = lua
            .create_function(move |lua, ()| {
                let tbl = lua.create_table()?;
                if let Ok(map) = entities_ref_all.read() {
                    for (id, t) in map.iter() {
                        let etbl = lua.create_table()?;
                        etbl.set("id", id.as_str())?;
                        etbl.set("x", t[0])?;
                        etbl.set("y", t[1])?;
                        etbl.set("z", t[2])?;
                        etbl.set("rx", t[3])?;
                        etbl.set("ry", t[4])?;
                        etbl.set("rz", t[5])?;
                        etbl.set("sx", t[6])?;
                        etbl.set("sy", t[7])?;
                        etbl.set("sz", t[8])?;
                        tbl.set(id.as_str(), etbl)?;
                    }
                }
                Ok(tbl)
            })
            .map_err(|e| format!("Failed to register get_all_entities: {}", e))?;
        lua.globals().set("get_all_entities", get_all_entities).map_err(|e| e.to_string())?;

        // 7. set_hud_text(key, text)
        let hud_ref = ctx.hud_texts.clone();
        let set_hud_text = lua
            .create_function(move |_, (key, text): (String, String)| {
                if let Ok(mut map) = hud_ref.write() {
                    if text.trim().is_empty() {
                        map.remove(&key);
                    } else {
                        map.insert(key, text);
                    }
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register set_hud_text: {}", e))?;
        lua.globals().set("set_hud_text", set_hud_text).map_err(|e| e.to_string())?;

        // 8. play_sound(path, [volume], [bus])
        let audio_sound = ctx.audio.clone();
        let play_sound = lua
            .create_function(move |_, (path, volume, bus): (String, Option<f32>, Option<String>)| {
                let vol = volume.unwrap_or(1.0);
                let bus_str = bus.unwrap_or_else(|| "sfx".to_string());
                if let Ok(audio) = audio_sound.lock() {
                    let _ = audio.play_sound_bus(&path, vol, &bus_str);
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register play_sound: {}", e))?;
        lua.globals().set("play_sound", play_sound).map_err(|e| e.to_string())?;

        // 9. play_music(path, [volume])
        let audio_music = ctx.audio.clone();
        let play_music = lua
            .create_function(move |_, (path, volume): (String, Option<f32>)| {
                let vol = volume.unwrap_or(1.0);
                if let Ok(mut audio) = audio_music.lock() {
                    let _ = audio.play_music(&path, vol);
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register play_music: {}", e))?;
        lua.globals().set("play_music", play_music).map_err(|e| e.to_string())?;

        // 10. stop_music()
        let audio_stop = ctx.audio.clone();
        let stop_music = lua
            .create_function(move |_, ()| {
                if let Ok(mut audio) = audio_stop.lock() {
                    audio.stop_music();
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register stop_music: {}", e))?;
        lua.globals().set("stop_music", stop_music).map_err(|e| e.to_string())?;

        // 10e. play_music_preset(preset_name)
        let audio_preset = ctx.audio.clone();
        let play_music_preset = lua
            .create_function(move |_, preset_name: String| {
                if let Some(recipe) = crate::music_forge::get_music_preset(&preset_name) {
                    let source = crate::music_forge::AdaptiveMusicSource::new(&recipe, 0.5);
                    if let Ok(mut audio) = audio_preset.lock() {
                        let _ = audio.play_adaptive_music(source);
                    }
                    Ok(true)
                } else {
                    Ok(false)
                }
            })
            .map_err(|e| format!("Failed to register play_music_preset: {}", e))?;
        lua.globals().set("play_music_preset", play_music_preset).map_err(|e| e.to_string())?;

        // 10f. play_music_recipe(json_or_path)
        let audio_recipe = ctx.audio.clone();
        let play_music_recipe = lua
            .create_function(move |_, input: String| {
                let p = std::path::Path::new(&input);
                let json_str = if p.exists() {
                    std::fs::read_to_string(p).map_err(|e| mlua::Error::RuntimeError(format!("Failed to read recipe: {}", e)))?
                } else {
                    input
                };
                let recipe: crate::music_forge::MusicRecipe = serde_json::from_str(&json_str)
                    .map_err(|e| mlua::Error::RuntimeError(format!("Failed to parse MusicRecipe JSON: {}", e)))?;
                let source = crate::music_forge::AdaptiveMusicSource::new(&recipe, 0.5);
                if let Ok(mut audio) = audio_recipe.lock() {
                    let _ = audio.play_adaptive_music(source);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register play_music_recipe: {}", e))?;
        lua.globals().set("play_music_recipe", play_music_recipe).map_err(|e| e.to_string())?;

        // 10g. set_music_intensity(intensity)
        let audio_int = ctx.audio.clone();
        let set_music_intensity = lua
            .create_function(move |_, intensity: f32| {
                if let Ok(mut audio) = audio_int.lock() {
                    audio.set_music_intensity(intensity);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_music_intensity: {}", e))?;
        lua.globals().set("set_music_intensity", set_music_intensity).map_err(|e| e.to_string())?;

        // 10h. play_dynamic_music(track_name, fade_sec?)
        let audio_dyn_play = ctx.audio.clone();
        let play_dynamic_music = lua
            .create_function(move |_, (track_name, fade_sec): (String, Option<f32>)| {
                let fade = fade_sec.unwrap_or(1.0);
                if let Ok(mut audio) = audio_dyn_play.lock() {
                    match audio.play_dynamic_music(&track_name, fade) {
                        Ok(()) => Ok((true, String::new())),
                        Err(e) => Ok((false, e)),
                    }
                } else {
                    Ok((false, "Audio lock unavailable".to_string()))
                }
            })
            .map_err(|e| format!("Failed to register play_dynamic_music: {}", e))?;
        lua.globals().set("play_dynamic_music", play_dynamic_music).map_err(|e| e.to_string())?;

        // 10i. stop_dynamic_music(fade_sec?)
        let audio_dyn_stop = ctx.audio.clone();
        let stop_dynamic_music = lua
            .create_function(move |_, fade_sec: Option<f32>| {
                let fade = fade_sec.unwrap_or(0.5);
                if let Ok(mut audio) = audio_dyn_stop.lock() {
                    audio.stop_dynamic_music(fade);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register stop_dynamic_music: {}", e))?;
        lua.globals().set("stop_dynamic_music", stop_dynamic_music).map_err(|e| e.to_string())?;

        // 10h. bake_music(preset_or_json, output_wav_path)
        let bake_music = lua
            .create_function(move |_, (input, output_path): (String, String)| {
                let recipe = if let Some(p) = crate::music_forge::get_music_preset(&input) {
                    p
                } else {
                    let p = std::path::Path::new(&input);
                    let json_str = if p.exists() {
                        std::fs::read_to_string(p).map_err(|e| mlua::Error::RuntimeError(format!("Failed to read recipe: {}", e)))?
                    } else {
                        input
                    };
                    serde_json::from_str(&json_str)
                        .map_err(|e| mlua::Error::RuntimeError(format!("Failed to parse MusicRecipe JSON: {}", e)))?
                };
                crate::music_forge::bake_music_to_wav(&recipe, &output_path, Some(1.0))
                    .map_err(mlua::Error::RuntimeError)?;
                Ok(true)
            })
            .map_err(|e| format!("Failed to register bake_music: {}", e))?;
        lua.globals().set("bake_music", bake_music).map_err(|e| e.to_string())?;

        // 10b. play_sound_3d(path, x, y, z, max_dist, [volume], [bus], [curve])
        let audio_3d = ctx.audio.clone();
        let cam_3d = ctx.active_camera.clone();
        let play_sound_3d = lua
            .create_function(
                move |_,
                      (path, x, y, z, max_dist, volume, bus, curve): (
                    String,
                    f32,
                    f32,
                    f32,
                    f32,
                    Option<f32>,
                    Option<String>,
                    Option<String>,
                )| {
                    let vol = volume.unwrap_or(1.0);
                    let (listener_eye, listener_right) = {
                        let cam = cam_3d.read().unwrap();
                        let eye = [cam.eye.x, cam.eye.y, cam.eye.z];
                        let fwd = (cam.target - cam.eye).normalize_or_zero();
                        let right = fwd.cross(glam::Vec3::Y).normalize_or_zero();
                        let r = if right.length_squared() > 0.001 { right } else { glam::Vec3::X };
                        (eye, [r.x, r.y, r.z])
                    };
                    let attenuation_curve = match curve.as_deref() {
                        Some("exponential") => crate::audio::AttenuationCurve::Exponential,
                        Some("smoothstep") => crate::audio::AttenuationCurve::Smoothstep,
                        _ => crate::audio::AttenuationCurve::Linear,
                    };
                    if let Ok(audio) = audio_3d.lock() {
                        let _ = audio.play_sound_3d_spatial(
                            &path,
                            [x, y, z],
                            listener_eye,
                            listener_right,
                            max_dist,
                            vol,
                            bus.as_deref(),
                            attenuation_curve,
                        );
                    }
                    Ok(())
                },
            )
            .map_err(|e| format!("Failed to register play_sound_3d: {}", e))?;
        lua.globals().set("play_sound_3d", play_sound_3d).map_err(|e| e.to_string())?;

        // 10c. set_bus_volume(bus, volume)
        let audio_set_bus = ctx.audio.clone();
        let set_bus_volume = lua
            .create_function(move |_, (bus, vol): (String, f32)| {
                if let Ok(mut audio) = audio_set_bus.lock() {
                    audio.set_bus_volume(&bus, vol);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_bus_volume: {}", e))?;
        lua.globals().set("set_bus_volume", set_bus_volume).map_err(|e| e.to_string())?;

        // 10d. get_bus_volume(bus) -> number
        let audio_get_bus = ctx.audio.clone();
        let get_bus_volume = lua
            .create_function(move |_, bus: String| {
                if let Ok(audio) = audio_get_bus.lock() {
                    Ok(audio.get_bus_volume(&bus))
                } else {
                    Ok(1.0)
                }
            })
            .map_err(|e| format!("Failed to register get_bus_volume: {}", e))?;
        lua.globals().set("get_bus_volume", get_bus_volume).map_err(|e| e.to_string())?;

        // 11. spawn_particles(x, y, z, r, g, b, [count], [speed], [lifetime])
        let particles_ref = ctx.pending_particles.clone();
        let spawn_particles = lua
            .create_function(
                move |_,
                      (x, y, z, r, g, b, count, speed, lifetime): (
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    Option<usize>,
                    Option<f32>,
                    Option<f32>,
                )| {
                    let req = crate::particles::ParticleSpawnRequest {
                        position: [x, y, z],
                        color: [r, g, b, 1.0],
                        count: count.unwrap_or(30),
                        speed: speed.unwrap_or(4.0),
                        lifetime: lifetime.unwrap_or(1.0),
                    };
                    if let Ok(mut list) = particles_ref.lock() {
                        list.push(req);
                    }
                    Ok(())
                },
            )
            .map_err(|e| format!("Failed to register spawn_particles: {}", e))?;
        lua.globals()
            .set("spawn_particles", spawn_particles)
            .map_err(|e| e.to_string())?;

        // 12. spawn_prefab(name, [x], [y], [z])
        let spawns_ref_prefab = ctx.pending_spawns.clone();
        let spawn_prefab = lua
            .create_function(
                move |_, (name, x, y, z): (String, Option<f32>, Option<f32>, Option<f32>)| {
                    let file_path = if name.ends_with(".prefab.json") || name.ends_with(".json") {
                        if name.starts_with("assets/prefabs/") {
                            name.clone()
                        } else {
                            format!("assets/prefabs/{}", name)
                        }
                    } else {
                        let p_prefab = format!("assets/prefabs/{}.prefab.json", name);
                        if std::path::Path::new(&p_prefab).exists() {
                            p_prefab
                        } else {
                            format!("assets/prefabs/{}.json", name)
                        }
                    };

                    match crate::assets::load_prefab_def_from_file(&file_path) {
                        Ok(prefab) => {
                            let ts = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.subsec_nanos())
                                .unwrap_or(1);
                            let mut root = prefab.root;
                            let old_root_id = root.id.clone();
                            let new_root_id = format!("{}_{}", old_root_id, ts % 100000);
                            root.id = new_root_id.clone();
                            root.position = [x.unwrap_or(0.0), y.unwrap_or(0.0), z.unwrap_or(0.0)];

                            if let Ok(mut list) = spawns_ref_prefab.lock() {
                                list.push(root);
                                for mut child in prefab.children {
                                    child.id = format!("{}_{}", child.id, ts % 100000);
                                    if child.parent.as_deref() == Some(&old_root_id) {
                                        child.parent = Some(new_root_id.clone());
                                    }
                                    list.push(child);
                                }
                            }
                            Ok(true)
                        }
                        Err(e) => {
                            eprintln!("[Lua] Failed to spawn prefab '{}': {}", name, e);
                            Ok(false)
                        }
                    }
                },
            )
            .map_err(|e| format!("Failed to register spawn_prefab: {}", e))?;
        lua.globals()
            .set("spawn_prefab", spawn_prefab)
            .map_err(|e| e.to_string())?;

        // 13. set_parent(child_id, parent_id)
        let parents_ref = ctx.pending_parents.clone();
        let set_parent = lua
            .create_function(
                move |_, (child_id, parent_id): (String, Option<String>)| {
                    if let Ok(mut list) = parents_ref.lock() {
                        let clean_parent = parent_id.and_then(|p| {
                            let trimmed = p.trim().to_string();
                            if trimmed.is_empty() {
                                None
                            } else {
                                Some(trimmed)
                            }
                        });
                        list.push((child_id, clean_parent));
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register set_parent: {}", e))?;
        lua.globals()
            .set("set_parent", set_parent)
            .map_err(|e| e.to_string())?;

        // 14. set_light(entity_id, r, g, b, intensity, radius)
        let lights_ref = ctx.pending_lights.clone();
        let set_light = lua
            .create_function(
                move |_, args: mlua::MultiValue| {
                    let mut iter = args.into_iter();
                    let id_val = iter.next();
                    let id = match id_val {
                        Some(mlua::Value::String(s)) => s.to_str().map(|b| b.to_string()).unwrap_or_default(),
                        _ => return Err(mlua::Error::runtime("Expected: set_light(entity_id, r, g, b, intensity, radius)")),
                    };
                    let mut nums = Vec::new();
                    for val in iter {
                        match val {
                            mlua::Value::Number(n) => nums.push(n as f32),
                            mlua::Value::Integer(i) => nums.push(i as f32),
                            _ => {}
                        }
                    }
                    if nums.len() >= 5 {
                        if let Ok(mut list) = lights_ref.lock() {
                            list.push((id, [nums[0], nums[1], nums[2]], nums[3], nums[4]));
                        }
                        Ok(true)
                    } else {
                        Err(mlua::Error::runtime("Expected: set_light(entity_id, r, g, b, intensity, radius)"))
                    }
                },
            )
            .map_err(|e| format!("Failed to register set_light: {}", e))?;
        lua.globals()
            .set("set_light", set_light)
            .map_err(|e| e.to_string())?;

        // 14b. set_spot_light(entity_id, r, g, b, intensity, radius, inner_deg, outer_deg, [dx, dy, dz])
        let spot_lights_ref = ctx.pending_spot_lights.clone();
        let set_spot_light = lua
            .create_function(move |_, args: mlua::MultiValue| {
                let mut iter = args.into_iter();
                let id = match iter.next() {
                    Some(mlua::Value::String(s)) => s.to_str().map(|b| b.to_string()).unwrap_or_default(),
                    _ => return Err(mlua::Error::runtime("Expected: set_spot_light(entity_id, r, g, b, intensity, radius, inner_deg, outer_deg, [dx, dy, dz])")),
                };
                let mut nums = Vec::new();
                for val in iter {
                    match val {
                        mlua::Value::Number(n) => nums.push(n as f32),
                        mlua::Value::Integer(i) => nums.push(i as f32),
                        _ => {}
                    }
                }
                if nums.len() >= 7 {
                    let dir = if nums.len() >= 10 {
                        let v = glam::Vec3::new(nums[7], nums[8], nums[9]).normalize_or_zero();
                        Some(if v.length_squared() > 0.0 { [v.x, v.y, v.z] } else { [0.0, -1.0, 0.0] })
                    } else {
                        None
                    };
                    if let Ok(mut list) = spot_lights_ref.lock() {
                        list.push(SpotLightUpdate {
                            entity_id: id,
                            color: [nums[0], nums[1], nums[2]],
                            intensity: nums[3],
                            radius: nums[4],
                            inner_angle: nums[5].to_radians(),
                            outer_angle: nums[6].to_radians(),
                            direction: dir,
                        });
                    }
                    Ok(true)
                } else {
                    Err(mlua::Error::runtime("Expected: set_spot_light(entity_id, r, g, b, intensity, radius, inner_deg, outer_deg)"))
                }
            })
            .map_err(|e| format!("Failed to register set_spot_light: {}", e))?;
        lua.globals()
            .set("set_spot_light", set_spot_light)
            .map_err(|e| e.to_string())?;

        // 14c. create_joint(entity_a, entity_b, joint_type, [ax,ay,az], [bx,by,bz], [axis_x,axis_y,axis_z])
        let joints_ref = ctx.pending_joints.clone();
        let create_joint = lua
            .create_function(move |_, args: mlua::MultiValue| {
                let mut iter = args.into_iter();
                let entity_a = match iter.next() {
                    Some(mlua::Value::String(s)) => s.to_str().map(|b| b.to_string()).unwrap_or_default(),
                    _ => return Err(mlua::Error::runtime("Expected: create_joint(entity_a, entity_b, joint_type)")),
                };
                let entity_b = match iter.next() {
                    Some(mlua::Value::String(s)) => s.to_str().map(|b| b.to_string()).unwrap_or_default(),
                    _ => return Err(mlua::Error::runtime("Expected: create_joint(entity_a, entity_b, joint_type)")),
                };
                let joint_type = match iter.next() {
                    Some(mlua::Value::String(s)) => s.to_str().map(|b| b.to_string()).unwrap_or_else(|_| "fixed".to_string()),
                    _ => "fixed".to_string(),
                };
                let read_vec3 = |v: Option<mlua::Value>, def: [f32; 3]| -> [f32; 3] {
                    if let Some(mlua::Value::Table(t)) = v {
                        [t.get(1).unwrap_or(def[0]), t.get(2).unwrap_or(def[1]), t.get(3).unwrap_or(def[2])]
                    } else {
                        def
                    }
                };
                let anchor_a = read_vec3(iter.next(), [0.0, 0.0, 0.0]);
                let anchor_b = read_vec3(iter.next(), [0.0, 0.0, 0.0]);
                let axis = read_vec3(iter.next(), [0.0, 1.0, 0.0]);
                if let Ok(mut list) = joints_ref.lock() {
                    list.push(JointCommand { entity_a, entity_b, joint_type, anchor_a, anchor_b, axis });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register create_joint: {}", e))?;
        lua.globals().set("create_joint", create_joint).map_err(|e| e.to_string())?;

        // 15. set_camera(x, y, z, tx, ty, tz)
        let cam_set_ref = ctx.pending_camera_sets.clone();
        let set_camera = lua
            .create_function(
                move |_, args: mlua::MultiValue| {
                    let mut nums = Vec::new();
                    for val in args {
                        match val {
                            mlua::Value::Number(n) => nums.push(n as f32),
                            mlua::Value::Integer(i) => nums.push(i as f32),
                            _ => {}
                        }
                    }
                    if nums.len() >= 6 {
                        if let Ok(mut list) = cam_set_ref.lock() {
                            list.push(([nums[0], nums[1], nums[2]], [nums[3], nums[4], nums[5]]));
                        }
                        Ok(true)
                    } else {
                        Err(mlua::Error::runtime("Expected: set_camera(x, y, z, tx, ty, tz) with 6 numeric coordinates"))
                    }
                },
            )
            .map_err(|e| format!("Failed to register set_camera: {}", e))?;
        lua.globals()
            .set("set_camera", set_camera)
            .map_err(|e| e.to_string())?;

        // 16. follow_entity(entity_id, offset_x, offset_y, offset_z, smoothness)
        let cam_follow_ref = ctx.pending_camera_follows.clone();
        let follow_entity = lua
            .create_function(
                move |_, (entity_id, ox, oy, oz, smoothness): (Option<String>, Option<f32>, Option<f32>, Option<f32>, Option<f32>)| {
                    if let Ok(mut list) = cam_follow_ref.lock() {
                        let offset = [ox.unwrap_or(0.0), oy.unwrap_or(3.0), oz.unwrap_or(8.0)];
                        let sm = smoothness.unwrap_or(0.2);
                        list.push((entity_id, offset, sm));
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register follow_entity: {}", e))?;
        lua.globals()
            .set("follow_entity", follow_entity)
            .map_err(|e| e.to_string())?;

        // 17. camera_shake(intensity, duration, [frequency])
        let cam_shake_ref = ctx.pending_camera_shakes.clone();
        let camera_shake = lua
            .create_function(
                move |_, (intensity, duration, freq): (f32, f32, Option<f32>)| {
                    if let Ok(mut list) = cam_shake_ref.lock() {
                        list.push((intensity, duration, freq.unwrap_or(25.0)));
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register camera_shake: {}", e))?;
        lua.globals()
            .set("camera_shake", camera_shake)
            .map_err(|e| e.to_string())?;

        // 17b. camera_lerp_to(eye_x, eye_y, eye_z, target_x, target_y, target_z, duration)
        let cam_lerp_ref = ctx.pending_camera_lerps.clone();
        let camera_lerp_to = lua
            .create_function(
                move |_, (ex, ey, ez, tx, ty, tz, duration): (f32, f32, f32, f32, f32, f32, f32)| {
                    if let Ok(mut list) = cam_lerp_ref.lock() {
                        list.push(([ex, ey, ez], [tx, ty, tz], duration));
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register camera_lerp_to: {}", e))?;
        lua.globals()
            .set("camera_lerp_to", camera_lerp_to)
            .map_err(|e| e.to_string())?;

        // 17c. camera_orbit_target(entity_id, distance, pitch_deg, yaw_speed)
        let cam_orbit_ref = ctx.pending_camera_orbits.clone();
        let camera_orbit_target = lua
            .create_function(
                move |_, (target_id, distance, pitch_deg, yaw_speed): (Option<String>, f32, f32, f32)| {
                    if let Ok(mut list) = cam_orbit_ref.lock() {
                        list.push((target_id, distance, pitch_deg, yaw_speed));
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register camera_orbit_target: {}", e))?;
        lua.globals()
            .set("camera_orbit_target", camera_orbit_target)
            .map_err(|e| e.to_string())?;

        // 18. tween_position(id, x, y, z, duration)
        let tweens_pos_ref = ctx.pending_tweens.clone();
        let tween_position = lua
            .create_function(
                move |_, (id, x, y, z, duration): (String, f32, f32, f32, f32)| {
                    if let Ok(mut list) = tweens_pos_ref.lock() {
                        list.push(crate::tweens::TweenRequest {
                            entity_id: id,
                            target: glam::Vec3::new(x, y, z),
                            duration,
                            is_scale: false,
                        });
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register tween_position: {}", e))?;
        lua.globals()
            .set("tween_position", tween_position)
            .map_err(|e| e.to_string())?;

        // 19. tween_scale(id, sx, sy, sz, duration)
        let tweens_scale_ref = ctx.pending_tweens.clone();
        let tween_scale = lua
            .create_function(
                move |_, (id, sx, sy, sz, duration): (String, f32, f32, f32, f32)| {
                    if let Ok(mut list) = tweens_scale_ref.lock() {
                        list.push(crate::tweens::TweenRequest {
                            entity_id: id,
                            target: glam::Vec3::new(sx, sy, sz),
                            duration,
                            is_scale: true,
                        });
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register tween_scale: {}", e))?;
        lua.globals()
            .set("tween_scale", tween_scale)
            .map_err(|e| e.to_string())?;

        // 20. load_scene(path)
        let scene_load_ref = ctx.pending_scene_load.clone();
        let load_scene = lua
            .create_function(move |_, path: String| {
                if let Ok(mut pending) = scene_load_ref.lock() {
                    *pending = Some(path);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register load_scene: {}", e))?;
        lua.globals()
            .set("load_scene", load_scene)
            .map_err(|e| e.to_string())?;

        // 21. save_data(key, value)
        let save_store_ref = ctx.save_data_store.clone();
        let save_data = lua
            .create_function(move |_, (key, val): (String, mlua::Value)| {
                let json_val = lua_to_json(&val);
                if let Ok(mut store) = save_store_ref.write() {
                    store.insert(key, json_val);
                    if let Ok(serialized) = serde_json::to_string_pretty(&*store) {
                        let _ = std::fs::write("assets/save_data.json", serialized);
                    }
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register save_data: {}", e))?;
        lua.globals()
            .set("save_data", save_data)
            .map_err(|e| e.to_string())?;

        // 22. load_data(key)
        let load_store_ref = ctx.save_data_store.clone();
        let load_data = lua
            .create_function(move |lua, key: String| {
                if let Ok(store) = load_store_ref.read() {
                    if let Some(val) = store.get(&key) {
                        return json_to_lua(lua, val);
                    }
                }
                Ok(mlua::Value::Nil)
            })
            .map_err(|e| format!("Failed to register load_data: {}", e))?;
        lua.globals()
            .set("load_data", load_data)
            .map_err(|e| e.to_string())?;

        // 23. set_hud_button(id, text, x, y, callback_name)
        let buttons_ref = ctx.hud_buttons.clone();
        let set_hud_button = lua
            .create_function(
                move |_, (id, text, x, y, callback): (String, String, f32, f32, String)| {
                    if let Ok(mut btns) = buttons_ref.write() {
                        btns.insert(
                            id.clone(),
                            HudButtonDef {
                                id,
                                text,
                                x,
                                y,
                                callback,
                            },
                        );
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register set_hud_button: {}", e))?;
        lua.globals()
            .set("set_hud_button", set_hud_button)
            .map_err(|e| e.to_string())?;

        // 24. set_sprite_frame(entity_id, cols, rows, frame_index)
        let sprite_frames_ref = ctx.pending_sprite_frames.clone();
        let set_sprite_frame = lua
            .create_function(
                move |_, (id, cols, rows, frame): (String, u32, u32, u32)| {
                    if let Ok(mut list) = sprite_frames_ref.lock() {
                        list.push((id, cols.max(1), rows.max(1), frame));
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register set_sprite_frame: {}", e))?;
        lua.globals()
            .set("set_sprite_frame", set_sprite_frame)
            .map_err(|e| e.to_string())?;

        // 25. set_post_process(bloom_intensity, vignette_intensity, exposure)
        let pp_settings_ref = ctx.post_process_settings.clone();
        let pending_pp_ref = ctx.pending_post_process.clone();
        let set_post_process = lua
            .create_function(
                move |_, (bloom_int, vig_int, exp): (f32, Option<f32>, Option<f32>)| {
                    let mut pp = pp_settings_ref.read().map(|s| s.clone()).unwrap_or_default();
                    pp.bloom_intensity = bloom_int;
                    if let Some(v) = vig_int {
                        pp.vignette_intensity = v;
                    }
                    if let Some(e) = exp {
                        pp.exposure = e;
                    }
                    if let Ok(mut lock) = pp_settings_ref.write() {
                        *lock = pp.clone();
                    }
                    if let Ok(mut pending) = pending_pp_ref.lock() {
                        *pending = Some(pp);
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register set_post_process: {}", e))?;
        lua.globals()
            .set("set_post_process", set_post_process)
            .map_err(|e| e.to_string())?;

        // 26. get_post_process()
        let pp_settings_get_ref = ctx.post_process_settings.clone();
        let get_post_process = lua
            .create_function(move |lua, ()| {
                let pp = pp_settings_get_ref.read().map(|s| s.clone()).unwrap_or_default();
                let table = lua.create_table()?;
                table.set("bloom_enabled", pp.bloom_enabled)?;
                table.set("bloom_intensity", pp.bloom_intensity)?;
                table.set("bloom_threshold", pp.bloom_threshold)?;
                table.set("vignette_intensity", pp.vignette_intensity)?;
                table.set("exposure", pp.exposure)?;
                table.set("chromatic_aberration", pp.chromatic_aberration)?;
                Ok(table)
            })
            .map_err(|e| format!("Failed to register get_post_process: {}", e))?;
        lua.globals()
            .set("get_post_process", get_post_process)
            .map_err(|e| e.to_string())?;

        // 26b. set_vignette(intensity)
        let vig_pp_settings = ctx.post_process_settings.clone();
        let vig_pending_pp = ctx.pending_post_process.clone();
        let set_vignette = lua
            .create_function(move |_, intensity: f32| {
                let mut pp = vig_pp_settings.read().map(|s| s.clone()).unwrap_or_default();
                pp.vignette_intensity = intensity.clamp(0.0, 1.0);
                if let Ok(mut lock) = vig_pp_settings.write() {
                    *lock = pp.clone();
                }
                if let Ok(mut pending) = vig_pending_pp.lock() {
                    *pending = Some(pp);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_vignette: {}", e))?;
        lua.globals().set("set_vignette", set_vignette).map_err(|e| e.to_string())?;

        // 26c. set_chromatic_aberration(intensity)
        let ca_pp_settings = ctx.post_process_settings.clone();
        let ca_pending_pp = ctx.pending_post_process.clone();
        let set_chromatic_aberration = lua
            .create_function(move |_, intensity: f32| {
                let mut pp = ca_pp_settings.read().map(|s| s.clone()).unwrap_or_default();
                pp.chromatic_aberration = intensity.clamp(0.0, 1.0);
                if let Ok(mut lock) = ca_pp_settings.write() {
                    *lock = pp.clone();
                }
                if let Ok(mut pending) = ca_pending_pp.lock() {
                    *pending = Some(pp);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_chromatic_aberration: {}", e))?;
        lua.globals().set("set_chromatic_aberration", set_chromatic_aberration).map_err(|e| e.to_string())?;

        // 26d. set_time_scale(scale)
        let ts_ref = ctx.time_scale.clone();
        let set_time_scale = lua
            .create_function(move |_, scale: f32| {
                ts_ref.store(scale.max(0.0).to_bits(), std::sync::atomic::Ordering::Relaxed);
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_time_scale: {}", e))?;
        lua.globals().set("set_time_scale", set_time_scale).map_err(|e| e.to_string())?;

        // 26e. get_time_scale() -> f32
        let ts_get_ref = ctx.time_scale.clone();
        let get_time_scale = lua
            .create_function(move |_, ()| {
                Ok(f32::from_bits(ts_get_ref.load(std::sync::atomic::Ordering::Relaxed)))
            })
            .map_err(|e| format!("Failed to register get_time_scale: {}", e))?;
        lua.globals().set("get_time_scale", get_time_scale).map_err(|e| e.to_string())?;

        // 26f. hitstop(duration)
        let hitstop_ref = ctx.hitstop_timer.clone();
        let hitstop = lua
            .create_function(move |_, duration: f32| {
                hitstop_ref.store(duration.max(0.0).to_bits(), std::sync::atomic::Ordering::Relaxed);
                Ok(true)
            })
            .map_err(|e| format!("Failed to register hitstop: {}", e))?;
        lua.globals().set("hitstop", hitstop).map_err(|e| e.to_string())?;

        // 26g. spawn_particle_preset(preset, x, y, z, [count])
        let vfx_preset_cmd_ref = ctx.pending_vfx_commands.clone();
        let spawn_particle_preset = lua
            .create_function(move |_, (preset, x, y, z, _count_opt): (String, f32, f32, f32, Option<usize>)| {
                if let Ok(mut cmds) = vfx_preset_cmd_ref.lock() {
                    cmds.push(VfxCommand::Spawn {
                        recipe_or_preset: preset,
                        position: [x, y, z],
                    });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register spawn_particle_preset: {}", e))?;
        lua.globals().set("spawn_particle_preset", spawn_particle_preset).map_err(|e| e.to_string())?;

        // 27. set_material(entity_id, material_table)
        let materials_ref = ctx.pending_materials.clone();
        let set_material = lua
            .create_function(move |_, args: mlua::MultiValue| {
                let mut iter = args.into_iter();
                let first = iter.next();
                let second = iter.next();
                let (id, mat_table) = match (first, second) {
                    (Some(mlua::Value::String(s)), Some(mlua::Value::Table(t))) => (s.to_str().map(|b| b.to_string()).unwrap_or_default(), t),
                    (Some(mlua::Value::Table(t)), Some(mlua::Value::Table(mat))) => {
                        let id = t.get::<String>("id").unwrap_or_default();
                        (id, mat)
                    }
                    _ => return Err(mlua::Error::runtime("Expected: set_material(entity_id, { color = {r, g, b, a}, emissive = 0.0, ... })")),
                };
                let color: Option<[f32; 4]> = if let Ok(col) = mat_table.get::<mlua::Table>("color") {
                    let r: f32 = col.get(1).unwrap_or(1.0);
                    let g: f32 = col.get(2).unwrap_or(1.0);
                    let b: f32 = col.get(3).unwrap_or(1.0);
                    let a: f32 = col.get(4).unwrap_or(1.0);
                    Some([r, g, b, a])
                } else {
                    None
                };
                let emissive: Option<f32> = mat_table.get("emissive").ok();
                let fresnel_color: Option<[f32; 3]> = if let Ok(fc) = mat_table.get::<mlua::Table>("fresnel_color") {
                    let r: f32 = fc.get(1).unwrap_or(1.0);
                    let g: f32 = fc.get(2).unwrap_or(1.0);
                    let b: f32 = fc.get(3).unwrap_or(1.0);
                    Some([r, g, b])
                } else {
                    None
                };
                let fresnel_power: Option<f32> = mat_table.get("fresnel_power").ok();
                let blend_mode: Option<String> = mat_table.get("blend_mode").ok();
                let wireframe: Option<bool> = mat_table.get("wireframe").ok();
                let uv_scroll: Option<[f32; 2]> = if let Ok(uv) = mat_table.get::<mlua::Table>("uv_scroll") {
                    let x: f32 = uv.get(1).unwrap_or(0.0);
                    let y: f32 = uv.get(2).unwrap_or(0.0);
                    Some([x, y])
                } else {
                    None
                };
                let uv_scale: Option<[f32; 2]> = if let Ok(uv) = mat_table.get::<mlua::Table>("uv_scale") {
                    let u: f32 = uv.get(1).unwrap_or(1.0);
                    let v: f32 = uv.get(2).unwrap_or(1.0);
                    Some([u, v])
                } else {
                    None
                };

                if let Ok(mut list) = materials_ref.lock() {
                    list.push(MaterialUpdate {
                        entity_id: id,
                        color,
                        emissive,
                        fresnel_color,
                        fresnel_power,
                        blend_mode,
                        wireframe,
                        uv_scroll,
                        uv_scale,
                    });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_material: {}", e))?;
        lua.globals()
            .set("set_material", set_material)
            .map_err(|e| e.to_string())?;

        // 27a. set_uv_scale(entity_id, u, v)
        let uv_scale_mat_ref = ctx.pending_materials.clone();
        let set_uv_scale = lua
            .create_function(move |_, (id, u, v): (String, f32, f32)| {
                if let Ok(mut list) = uv_scale_mat_ref.lock() {
                    list.push(MaterialUpdate {
                        entity_id: id,
                        color: None,
                        emissive: None,
                        fresnel_color: None,
                        fresnel_power: None,
                        blend_mode: None,
                        wireframe: None,
                        uv_scroll: None,
                        uv_scale: Some([u, v]),
                    });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_uv_scale: {}", e))?;
        lua.globals()
            .set("set_uv_scale", set_uv_scale)
            .map_err(|e| e.to_string())?;

        // 27b. set_pbr_material(entity_id, pbr_table)
        let pbr_materials_ref = ctx.pending_pbr_materials.clone();
        let set_pbr_material = lua
            .create_function(move |_, args: mlua::MultiValue| {
                let mut iter = args.into_iter();
                let first = iter.next();
                let second = iter.next();
                let (id, mat_table) = match (first, second) {
                    (Some(mlua::Value::String(s)), Some(mlua::Value::Table(t))) => (s.to_str().map(|b| b.to_string()).unwrap_or_default(), t),
                    (Some(mlua::Value::Table(t)), Some(mlua::Value::Table(mat))) => {
                        let id = t.get::<String>("id").unwrap_or_default();
                        (id, mat)
                    }
                    _ => return Err(mlua::Error::runtime("Expected: set_pbr_material(entity_id, { metallic = 0.0, roughness = 0.5, ... })")),
                };
                let normal_map: Option<Option<String>> = mat_table.get("normal_map").ok();
                let metallic_roughness_map: Option<Option<String>> = mat_table.get("metallic_roughness_map").ok();
                let emissive_map: Option<Option<String>> = mat_table.get("emissive_map").ok();
                let metallic: Option<f32> = mat_table.get("metallic").ok();
                let roughness: Option<f32> = mat_table.get("roughness").ok();
                let normal_scale: Option<f32> = mat_table.get("normal_scale").ok();
                let emissive_intensity: Option<f32> = mat_table.get("emissive_intensity").ok();

                if let Ok(mut list) = pbr_materials_ref.lock() {
                    list.push(PbrMaterialUpdate {
                        entity_id: id,
                        normal_map,
                        metallic_roughness_map,
                        emissive_map,
                        metallic,
                        roughness,
                        normal_scale,
                        emissive_intensity,
                    });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_pbr_material: {}", e))?;
        lua.globals()
            .set("set_pbr_material", set_pbr_material)
            .map_err(|e| e.to_string())?;

        // 28. set_trail(id, r, g, b, [lifetime], [width])
        let trails_ref = ctx.pending_trails.clone();
        let set_trail = lua
            .create_function(
                move |_,
                      (id, r, g, b, lifetime, width): (
                    String,
                    f32,
                    f32,
                    f32,
                    Option<f32>,
                    Option<f32>,
                )| {
                    if let Ok(mut list) = trails_ref.lock() {
                        list.push(TrailCommand {
                            entity_id: id,
                            color: [r, g, b, 1.0],
                            lifetime: lifetime.unwrap_or(0.8),
                            width: width.unwrap_or(0.25),
                        });
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register set_trail: {}", e))?;
        lua.globals().set("set_trail", set_trail).map_err(|e| e.to_string())?;

        // 29. draw_line_3d(x1, y1, z1, x2, y2, z2, r, g, b, [a])
        let debug_lines_ref = ctx.debug_lines.clone();
        let draw_line_3d = lua
            .create_function(
                move |_,
                      (x1, y1, z1, x2, y2, z2, r, g, b, a): (
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    Option<f32>,
                )| {
                    if let Ok(mut list) = debug_lines_ref.lock() {
                        list.push(DebugLine3D {
                            start: [x1, y1, z1],
                            end: [x2, y2, z2],
                            color: [r, g, b, a.unwrap_or(1.0)],
                        });
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register draw_line_3d: {}", e))?;
        lua.globals().set("draw_line_3d", draw_line_3d).map_err(|e| e.to_string())?;

        // 30. draw_ring_3d(x, y, z, radius, r, g, b, [a])
        let debug_rings_ref = ctx.debug_rings.clone();
        let draw_ring_3d = lua
            .create_function(
                move |_,
                      (x, y, z, radius, r, g, b, a): (
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    Option<f32>,
                )| {
                    if let Ok(mut list) = debug_rings_ref.lock() {
                        list.push(DebugRing3D {
                            center: [x, y, z],
                            radius,
                            color: [r, g, b, a.unwrap_or(1.0)],
                        });
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register draw_ring_3d: {}", e))?;
        lua.globals().set("draw_ring_3d", draw_ring_3d).map_err(|e| e.to_string())?;

        // 31. set_world_label(id, text, offset_y, [r], [g], [b])
        let labels_ref = ctx.world_labels.clone();
        let set_world_label = lua
            .create_function(
                move |_,
                      (id, text, offset_y, r, g, b): (
                    String,
                    String,
                    f32,
                    Option<f32>,
                    Option<f32>,
                    Option<f32>,
                )| {
                    if let Ok(mut labels) = labels_ref.write() {
                        labels.insert(
                            id.clone(),
                            WorldLabel {
                                entity_id: id,
                                text,
                                offset_y,
                                color: [r.unwrap_or(1.0), g.unwrap_or(1.0), b.unwrap_or(1.0)],
                            },
                        );
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register set_world_label: {}", e))?;
        lua.globals().set("set_world_label", set_world_label).map_err(|e| e.to_string())?;

        // 31b. set_world_text(id, text, x, y, z, [r, g, b, a], [size])
        let wt_ref = ctx.world_texts.clone();
        let set_world_text = lua
            .create_function(
                move |_,
                      (id, text, x, y, z, r, g, b, a, size): (
                    String,
                    String,
                    f32,
                    f32,
                    f32,
                    Option<f32>,
                    Option<f32>,
                    Option<f32>,
                    Option<f32>,
                    Option<f32>,
                )| {
                    if let Ok(mut wtexts) = wt_ref.write() {
                        wtexts.insert(
                            id.clone(),
                            WorldTextItem {
                                id,
                                text,
                                position: [x, y, z],
                                color: [
                                    r.unwrap_or(1.0),
                                    g.unwrap_or(1.0),
                                    b.unwrap_or(1.0),
                                    a.unwrap_or(1.0),
                                ],
                                size: size.unwrap_or(16.0).clamp(8.0, 64.0),
                            },
                        );
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register set_world_text: {}", e))?;
        lua.globals().set("set_world_text", set_world_text).map_err(|e| e.to_string())?;

        let wt_rem_ref = ctx.world_texts.clone();
        let remove_world_text = lua
            .create_function(move |_, id: String| {
                if let Ok(mut wtexts) = wt_rem_ref.write() {
                    wtexts.remove(&id);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register remove_world_text: {}", e))?;
        lua.globals().set("remove_world_text", remove_world_text).map_err(|e| e.to_string())?;

        let wt_clr_ref = ctx.world_texts.clone();
        let clear_world_texts = lua
            .create_function(move |_, ()| {
                if let Ok(mut wtexts) = wt_clr_ref.write() {
                    wtexts.clear();
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register clear_world_texts: {}", e))?;
        lua.globals().set("clear_world_texts", clear_world_texts).map_err(|e| e.to_string())?;

        // 31c. rtt_set_effect(target_id, effect, [strength])
        let rtt_eff_ref = ctx.rtt_effects.clone();
        let rtt_set_effect = lua
            .create_function(move |_, (target_id, effect, strength): (String, String, Option<f32>)| {
                if let Ok(mut map) = rtt_eff_ref.write() {
                    let eff = effect.trim().to_lowercase();
                    if eff == "none" || eff.is_empty() {
                        map.remove(&target_id);
                    } else {
                        map.insert(target_id, (eff, strength.unwrap_or(0.8).clamp(0.0, 1.0)));
                    }
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register rtt_set_effect: {}", e))?;
        lua.globals().set("rtt_set_effect", rtt_set_effect).map_err(|e| e.to_string())?;

        // 31d. net_send_proximity_audio(x, y, z, max_dist, sound_or_tone, [freq], [dur], [vol])
        let net_pa_ref = ctx.pending_net_proximity_audio.clone();
        let net_send_proximity_audio = lua
            .create_function(
                move |_, (x, y, z, max_dist, sound_or_tone, freq, dur, vol): (f32, f32, f32, f32, String, Option<f32>, Option<f32>, Option<f32>)| {
                    if let Ok(mut q) = net_pa_ref.lock() {
                        q.push(crate::net::ProximityAudioMsg {
                            pos: [x, y, z],
                            max_dist: max_dist.max(0.5),
                            sound_or_tone,
                            freq: freq.unwrap_or(440.0),
                            dur: dur.unwrap_or(0.25),
                            vol: vol.unwrap_or(1.0).clamp(0.0, 1.0),
                        });
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register net_send_proximity_audio: {}", e))?;
        lua.globals().set("net_send_proximity_audio", net_send_proximity_audio).map_err(|e| e.to_string())?;

        // 31e. set_blob_shadow(id, entity_id, [radius], [opacity], [ground_y]) & remove_blob_shadow(id)
        let bs_ref = ctx.blob_shadows.clone();
        let set_blob_shadow = lua
            .create_function(
                move |_, (id, entity_id, radius, opacity, ground_y): (String, String, Option<f32>, Option<f32>, Option<f32>)| {
                    if let Ok(mut map) = bs_ref.write() {
                        map.insert(
                            id.clone(),
                            BlobShadowItem {
                                id,
                                entity_id,
                                radius: radius.unwrap_or(0.6).max(0.05),
                                opacity: opacity.unwrap_or(0.45).clamp(0.0, 1.0),
                                ground_y: ground_y.unwrap_or(0.0),
                            },
                        );
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register set_blob_shadow: {}", e))?;
        lua.globals().set("set_blob_shadow", set_blob_shadow).map_err(|e| e.to_string())?;

        let bs_rem_ref = ctx.blob_shadows.clone();
        let remove_blob_shadow = lua
            .create_function(move |_, id: String| {
                if let Ok(mut map) = bs_rem_ref.write() {
                    map.remove(&id);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register remove_blob_shadow: {}", e))?;
        lua.globals().set("remove_blob_shadow", remove_blob_shadow).map_err(|e| e.to_string())?;

        // 31f. spawn_decal(x, y, z, nx, ny, nz, size, [r, g, b, a], [lifetime])
        let dec_ref = ctx.decals.clone();
        let spawn_decal = lua
            .create_function(
                move |_, (x, y, z, nx, ny, nz, size, r, g, b, a, lifetime): (f32, f32, f32, f32, f32, f32, f32, Option<f32>, Option<f32>, Option<f32>, Option<f32>, Option<f32>)| {
                    if let Ok(mut list) = dec_ref.lock() {
                        if list.len() >= 256 {
                            list.remove(0);
                        }
                        list.push(DecalItem {
                            position: [x, y, z],
                            normal: [nx, ny, nz],
                            size: size.max(0.05),
                            color: [r.unwrap_or(0.1), g.unwrap_or(0.1), b.unwrap_or(0.1), a.unwrap_or(0.85)],
                            remaining: lifetime.unwrap_or(15.0).max(0.1),
                        });
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register spawn_decal: {}", e))?;
        lua.globals().set("spawn_decal", spawn_decal).map_err(|e| e.to_string())?;

        // 31g. cam_spline_play(points_tbl, targets_tbl, duration, [loop_bool]) & cam_spline_stop()
        let cs_play_ref = ctx.pending_cam_spline.clone();
        let cam_spline_play = lua
            .create_function(move |_, (pts_tbl, tgts_tbl, duration, loop_bool): (mlua::Table, mlua::Table, f32, Option<bool>)| {
                let mut points = Vec::new();
                for pair in pts_tbl.sequence_values::<mlua::Table>() {
                    if let Ok(t) = pair {
                        let x: f32 = t.get(1).unwrap_or(0.0);
                        let y: f32 = t.get(2).unwrap_or(0.0);
                        let z: f32 = t.get(3).unwrap_or(0.0);
                        points.push([x, y, z]);
                    }
                }
                let mut targets = Vec::new();
                for pair in tgts_tbl.sequence_values::<mlua::Table>() {
                    if let Ok(t) = pair {
                        let x: f32 = t.get(1).unwrap_or(0.0);
                        let y: f32 = t.get(2).unwrap_or(0.0);
                        let z: f32 = t.get(3).unwrap_or(0.0);
                        targets.push([x, y, z]);
                    }
                }
                if let Ok(mut cmd) = cs_play_ref.lock() {
                    *cmd = Some(CamSplineCmd::Play {
                        points,
                        targets,
                        duration: duration.max(0.1),
                        loop_spline: loop_bool.unwrap_or(false),
                    });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register cam_spline_play: {}", e))?;
        lua.globals().set("cam_spline_play", cam_spline_play).map_err(|e| e.to_string())?;

        let cs_stop_ref = ctx.pending_cam_spline.clone();
        let cam_spline_stop = lua
            .create_function(move |_, ()| {
                if let Ok(mut cmd) = cs_stop_ref.lock() {
                    *cmd = Some(CamSplineCmd::Stop);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register cam_spline_stop: {}", e))?;
        lua.globals().set("cam_spline_stop", cam_spline_stop).map_err(|e| e.to_string())?;

        // 31h. set_interact_prompt(id, key_hint, text, x, y, z), clear_interact_prompt(id), set_objective(id, title, [completed]), clear_objectives()
        let ip_ref = ctx.interact_prompts.clone();
        let set_interact_prompt = lua
            .create_function(move |_, (id, key_hint, text, x, y, z): (String, String, String, f32, f32, f32)| {
                if let Ok(mut map) = ip_ref.write() {
                    map.insert(id.clone(), InteractPromptItem { id, key_hint, text, position: [x, y, z] });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_interact_prompt: {}", e))?;
        lua.globals().set("set_interact_prompt", set_interact_prompt).map_err(|e| e.to_string())?;

        let ip_clr_ref = ctx.interact_prompts.clone();
        let clear_interact_prompt = lua
            .create_function(move |_, id: String| {
                if let Ok(mut map) = ip_clr_ref.write() {
                    map.remove(&id);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register clear_interact_prompt: {}", e))?;
        lua.globals().set("clear_interact_prompt", clear_interact_prompt).map_err(|e| e.to_string())?;

        let obj_ref = ctx.objectives.clone();
        let set_objective = lua
            .create_function(move |_, (id, title, completed): (String, String, Option<bool>)| {
                if let Ok(mut list) = obj_ref.write() {
                    let done = completed.unwrap_or(false);
                    if let Some(item) = list.iter_mut().find(|o| o.id == id) {
                        item.title = title;
                        item.completed = done;
                    } else {
                        list.push(ObjectiveItem { id, title, completed: done });
                    }
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_objective: {}", e))?;
        lua.globals().set("set_objective", set_objective).map_err(|e| e.to_string())?;

        let obj_clr_ref = ctx.objectives.clone();
        let clear_objectives = lua
            .create_function(move |_, ()| {
                if let Ok(mut list) = obj_clr_ref.write() {
                    list.clear();
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register clear_objectives: {}", e))?;
        lua.globals().set("clear_objectives", clear_objectives).map_err(|e| e.to_string())?;

        // 31i. debug_draw_nav(enabled)
        let dnav_ref = ctx.debug_draw_nav.clone();
        let debug_draw_nav = lua
            .create_function(move |_, enabled: bool| {
                dnav_ref.store(enabled, std::sync::atomic::Ordering::Relaxed);
                Ok(true)
            })
            .map_err(|e| format!("Failed to register debug_draw_nav: {}", e))?;
        lua.globals().set("debug_draw_nav", debug_draw_nav).map_err(|e| e.to_string())?;

        // 31j. generate_sfx(name, preset, [seed])
        let generate_sfx = lua
            .create_function(move |_, (name, preset, seed): (String, String, Option<u32>)| {
                match crate::sfx_gen::generate_sfx_wav(&name, &preset, seed.unwrap_or(42)) {
                    Ok(res) => Ok((true, res.path)),
                    Err(e) => Ok((false, e)),
                }
            })
            .map_err(|e| format!("Failed to register generate_sfx: {}", e))?;
        lua.globals().set("generate_sfx", generate_sfx).map_err(|e| e.to_string())?;

        // 31k. Inventory API: inv_add, inv_remove, inv_has, inv_count, inv_list, inv_clear
        let inv_add_ref = ctx.inventory.clone();
        let inv_add = lua
            .create_function(move |_, (item, qty): (String, Option<u32>)| {
                if let Ok(mut inv) = inv_add_ref.write() {
                    *inv.entry(item).or_insert(0) += qty.unwrap_or(1);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register inv_add: {}", e))?;
        lua.globals().set("inv_add", inv_add).map_err(|e| e.to_string())?;

        let inv_rem_ref = ctx.inventory.clone();
        let inv_remove = lua
            .create_function(move |_, (item, qty): (String, Option<u32>)| {
                let q = qty.unwrap_or(1);
                if let Ok(mut inv) = inv_rem_ref.write() {
                    if let Some(cur) = inv.get_mut(&item) {
                        if *cur >= q {
                            *cur -= q;
                            if *cur == 0 {
                                inv.remove(&item);
                            }
                            return Ok(true);
                        }
                    }
                }
                Ok(false)
            })
            .map_err(|e| format!("Failed to register inv_remove: {}", e))?;
        lua.globals().set("inv_remove", inv_remove).map_err(|e| e.to_string())?;

        let inv_has_ref = ctx.inventory.clone();
        let inv_has = lua
            .create_function(move |_, (item, qty): (String, Option<u32>)| {
                let q = qty.unwrap_or(1);
                if let Ok(inv) = inv_has_ref.read() {
                    return Ok(inv.get(&item).copied().unwrap_or(0) >= q);
                }
                Ok(false)
            })
            .map_err(|e| format!("Failed to register inv_has: {}", e))?;
        lua.globals().set("inv_has", inv_has).map_err(|e| e.to_string())?;

        let inv_cnt_ref = ctx.inventory.clone();
        let inv_count = lua
            .create_function(move |_, item: String| {
                if let Ok(inv) = inv_cnt_ref.read() {
                    return Ok(inv.get(&item).copied().unwrap_or(0));
                }
                Ok(0)
            })
            .map_err(|e| format!("Failed to register inv_count: {}", e))?;
        lua.globals().set("inv_count", inv_count).map_err(|e| e.to_string())?;

        let inv_lst_ref = ctx.inventory.clone();
        let inv_list = lua
            .create_function(move |lua, ()| {
                let tbl = lua.create_table()?;
                if let Ok(inv) = inv_lst_ref.read() {
                    for (k, &v) in inv.iter() {
                        tbl.set(k.as_str(), v)?;
                    }
                }
                Ok(tbl)
            })
            .map_err(|e| format!("Failed to register inv_list: {}", e))?;
        lua.globals().set("inv_list", inv_list).map_err(|e| e.to_string())?;

        let inv_clr_ref = ctx.inventory.clone();
        let inv_clear = lua
            .create_function(move |_, ()| {
                if let Ok(mut inv) = inv_clr_ref.write() {
                    inv.clear();
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register inv_clear: {}", e))?;
        lua.globals().set("inv_clear", inv_clear).map_err(|e| e.to_string())?;

        // 31l. Dialogue API: start_dialogue, close_dialogue, is_dialogue_open, poll_dialogue_choice
        let dlg_start_ref = ctx.active_dialogue.clone();
        let start_dialogue = lua
            .create_function(move |_, (speaker, text, opts_tbl): (String, String, Option<mlua::Table>)| {
                let mut options = Vec::new();
                if let Some(t) = opts_tbl {
                    for v in t.sequence_values::<String>().flatten() {
                        options.push(v);
                    }
                }
                if let Ok(mut dlg) = dlg_start_ref.write() {
                    *dlg = Some(DialogueState { speaker, text, options });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register start_dialogue: {}", e))?;
        lua.globals().set("start_dialogue", start_dialogue).map_err(|e| e.to_string())?;

        let dlg_close_ref = ctx.active_dialogue.clone();
        let close_dialogue = lua
            .create_function(move |_, ()| {
                if let Ok(mut dlg) = dlg_close_ref.write() {
                    *dlg = None;
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register close_dialogue: {}", e))?;
        lua.globals().set("close_dialogue", close_dialogue).map_err(|e| e.to_string())?;

        let dlg_open_ref = ctx.active_dialogue.clone();
        let is_dialogue_open = lua
            .create_function(move |_, ()| {
                Ok(dlg_open_ref.read().map(|d| d.is_some()).unwrap_or(false))
            })
            .map_err(|e| format!("Failed to register is_dialogue_open: {}", e))?;
        lua.globals().set("is_dialogue_open", is_dialogue_open).map_err(|e| e.to_string())?;

        let dlg_poll_ref = ctx.pending_dialogue_choices.clone();
        let poll_dialogue_choice = lua
            .create_function(move |_, ()| {
                if let Ok(mut q) = dlg_poll_ref.lock() {
                    if !q.is_empty() {
                        return Ok(Some(q.remove(0)));
                    }
                }
                Ok(None::<String>)
            })
            .map_err(|e| format!("Failed to register poll_dialogue_choice: {}", e))?;
        lua.globals().set("poll_dialogue_choice", poll_dialogue_choice).map_err(|e| e.to_string())?;

        // 31m. set_atmosphere_preset(preset_name)
        let env_preset_ref = ctx.pending_environment.clone();
        let set_atmosphere_preset = lua
            .create_function(move |_, preset: String| {
                let mut env = crate::assets::EnvironmentDef::default();
                match preset.trim().to_lowercase().as_str() {
                    "panopticon_night" => {
                        env.sky_mode = "night".to_string();
                        env.zenith_color = [0.02, 0.03, 0.06];
                        env.horizon_color = [0.05, 0.08, 0.14];
                        env.fog_color = [0.03, 0.05, 0.09];
                        env.fog_density = 0.018;
                        env.time_of_day = Some(23.0);
                    }
                    "cyber_rain" => {
                        env.sky_mode = "gradient".to_string();
                        env.zenith_color = [0.04, 0.05, 0.10];
                        env.horizon_color = [0.10, 0.18, 0.28];
                        env.fog_color = [0.06, 0.11, 0.18];
                        env.fog_density = 0.028;
                        env.time_of_day = Some(21.5);
                    }
                    "noon_clear" => {
                        env.sky_mode = "gradient".to_string();
                        env.zenith_color = [0.22, 0.48, 0.85];
                        env.horizon_color = [0.62, 0.78, 0.94];
                        env.fog_color = [0.65, 0.78, 0.90];
                        env.fog_density = 0.004;
                        env.time_of_day = Some(13.0);
                    }
                    "industrial_hazard" => {
                        env.sky_mode = "gradient".to_string();
                        env.zenith_color = [0.14, 0.07, 0.04];
                        env.horizon_color = [0.35, 0.16, 0.07];
                        env.fog_color = [0.24, 0.12, 0.06];
                        env.fog_density = 0.025;
                        env.time_of_day = Some(18.0);
                    }
                    "deep_space" => {
                        env.sky_mode = "stars".to_string();
                        env.zenith_color = [0.005, 0.006, 0.012];
                        env.horizon_color = [0.01, 0.015, 0.03];
                        env.fog_color = [0.005, 0.006, 0.012];
                        env.fog_density = 0.002;
                        env.time_of_day = Some(0.0);
                    }
                    _ => return Ok(false),
                }
                if let Ok(mut pending) = env_preset_ref.lock() {
                    *pending = Some(env);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_atmosphere_preset: {}", e))?;
        lua.globals().set("set_atmosphere_preset", set_atmosphere_preset).map_err(|e| e.to_string())?;

        // 31n. cam_set_fov(fov_deg, [smooth_speed])
        let fov_ref = ctx.pending_cam_fov.clone();
        let cam_set_fov = lua
            .create_function(move |_, (fov_deg, smooth_speed): (f32, Option<f32>)| {
                if let Ok(mut f) = fov_ref.lock() {
                    *f = Some((fov_deg.clamp(20.0, 120.0), smooth_speed.unwrap_or(8.0).max(0.5)));
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register cam_set_fov: {}", e))?;
        lua.globals().set("cam_set_fov", cam_set_fov).map_err(|e| e.to_string())?;

        // 31o. Health API: set_max_health, damage_entity, heal_entity, get_health
        let hp_set_ref = ctx.entity_health.clone();
        let set_max_health = lua
            .create_function(move |_, (id, max_hp): (String, f32)| {
                let m = max_hp.max(1.0);
                if let Ok(mut map) = hp_set_ref.write() {
                    map.insert(id, (m, m));
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_max_health: {}", e))?;
        lua.globals().set("set_max_health", set_max_health).map_err(|e| e.to_string())?;

        let hp_dmg_ref = ctx.entity_health.clone();
        let hp_evt_ref = ctx.pending_events.clone();
        let damage_entity = lua
            .create_function(move |_, (id, amount, source_id): (String, f32, Option<String>)| {
                let mut new_hp = 0.0_f32;
                let mut died = false;
                if let Ok(mut map) = hp_dmg_ref.write() {
                    let entry = map.entry(id.clone()).or_insert((100.0, 100.0));
                    let prev = entry.0;
                    entry.0 = (entry.0 - amount.max(0.0)).max(0.0);
                    new_hp = entry.0;
                    died = prev > 0.0 && new_hp <= 0.0;
                }
                if let Ok(mut evs) = hp_evt_ref.lock() {
                    evs.push((
                        "entity_damaged".to_string(),
                        serde_json::json!({ "id": id, "amount": amount, "hp": new_hp, "source": source_id }),
                    ));
                    if died {
                        evs.push(("entity_died".to_string(), serde_json::json!({ "id": id, "source": source_id })));
                    }
                }
                Ok(new_hp)
            })
            .map_err(|e| format!("Failed to register damage_entity: {}", e))?;
        lua.globals().set("damage_entity", damage_entity).map_err(|e| e.to_string())?;

        let hp_heal_ref = ctx.entity_health.clone();
        let heal_entity = lua
            .create_function(move |_, (id, amount): (String, f32)| {
                let mut new_hp = 0.0_f32;
                if let Ok(mut map) = hp_heal_ref.write() {
                    let entry = map.entry(id).or_insert((100.0, 100.0));
                    entry.0 = (entry.0 + amount.max(0.0)).min(entry.1);
                    new_hp = entry.0;
                }
                Ok(new_hp)
            })
            .map_err(|e| format!("Failed to register heal_entity: {}", e))?;
        lua.globals().set("heal_entity", heal_entity).map_err(|e| e.to_string())?;

        let hp_get_ref = ctx.entity_health.clone();
        let get_health = lua
            .create_function(move |_, id: String| {
                if let Ok(map) = hp_get_ref.read() {
                    if let Some(&(cur, max)) = map.get(&id) {
                        return Ok((cur, max));
                    }
                }
                Ok((0.0_f32, 0.0_f32))
            })
            .map_err(|e| format!("Failed to register get_health: {}", e))?;
        lua.globals().set("get_health", get_health).map_err(|e| e.to_string())?;

        // 31p. can_see_entity(from_id, to_id, fov_deg, max_dist) -> bool
        let cse_poses_ref = ctx.entity_poses.clone();
        let cse_ray_ref = ctx.physics_raycaster.clone();
        let can_see_entity = lua
            .create_function(move |_, (from_id, to_id, fov_deg, max_dist): (String, String, f32, f32)| {
                let (from_pos, from_rot, to_pos) = {
                    let Ok(poses) = cse_poses_ref.read() else { return Ok(false); };
                    let Some(&(fp, fr)) = poses.get(&from_id) else { return Ok(false); };
                    let Some(&(tp, _)) = poses.get(&to_id) else { return Ok(false); };
                    (fp, fr, tp)
                };
                let eye = glam::Vec3::new(from_pos[0], from_pos[1] + 1.4, from_pos[2]);
                let target = glam::Vec3::new(to_pos[0], to_pos[1] + 1.1, to_pos[2]);
                let delta = target - eye;
                let dist = delta.length();
                if dist > max_dist || dist < 1e-4 {
                    return Ok(dist < 1e-4);
                }
                let dir = delta / dist;
                let rot_mat = glam::Mat3::from_euler(glam::EulerRot::YXZ, from_rot[1], from_rot[0], from_rot[2]);
                let forward = (rot_mat * glam::Vec3::Z).normalize_or_zero();
                let half_fov_cos = (fov_deg.clamp(5.0, 360.0) * 0.5).to_radians().cos();
                if forward.dot(dir) < half_fov_cos {
                    return Ok(false);
                }
                if let Ok(guard) = cse_ray_ref.read() {
                    if let Some(raycaster) = guard.as_ref() {
                        let qp = raycaster.broad_phase.as_query_pipeline(
                            raycaster.narrow_phase.query_dispatcher(),
                            &raycaster.rigid_body_set,
                            &raycaster.collider_set,
                            rapier3d::pipeline::QueryFilter::default().exclude_sensors(),
                        );
                        let ray = rapier3d::geometry::Ray::new(eye, dir);
                        if let Some((_ch, toi)) = qp.cast_ray(&ray, dist - 0.35, true) {
                            if toi > 0.25 && toi < dist - 0.35 {
                                return Ok(false);
                            }
                        }
                    }
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register can_see_entity: {}", e))?;
        lua.globals().set("can_see_entity", can_see_entity).map_err(|e| e.to_string())?;

        // 31q. ui_minimap(id, x, y, size, [range], [player_id])
        let mm_ui_ref = ctx.game_ui_elements.clone();
        let ui_minimap = lua
            .create_function(move |_, (id, x, y, size, range, player_id): (String, f32, f32, f32, Option<f32>, Option<String>)| {
                if let Ok(mut list) = mm_ui_ref.write() {
                    let elem = crate::game_ui::UiElement::Minimap {
                        id: id.clone(),
                        x,
                        y,
                        size: size.max(48.0),
                        range: range.unwrap_or(28.0).max(5.0),
                        player_id: player_id.unwrap_or_else(|| "player".to_string()),
                    };
                    if let Some(pos) = list.iter().position(|e| e.id() == id) {
                        list[pos] = elem;
                    } else {
                        list.push(elem);
                    }
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register ui_minimap: {}", e))?;
        lua.globals().set("ui_minimap", ui_minimap).map_err(|e| e.to_string())?;

        // 32. spawn_floating_text(x, y, z, text, [r], [g], [b], [lifetime])
        let float_texts_ref = ctx.floating_texts.clone();
        let spawn_floating_text = lua
            .create_function(
                move |_,
                      (x, y, z, text, r, g, b, lifetime): (
                    f32,
                    f32,
                    f32,
                    String,
                    Option<f32>,
                    Option<f32>,
                    Option<f32>,
                    Option<f32>,
                )| {
                    if let Ok(mut list) = float_texts_ref.lock() {
                        list.push(FloatingText {
                            position: [x, y, z],
                            text,
                            color: [r.unwrap_or(1.0), g.unwrap_or(0.8), b.unwrap_or(0.2)],
                            lifetime: lifetime.unwrap_or(1.5),
                            elapsed: 0.0,
                        });
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register spawn_floating_text: {}", e))?;
        lua.globals().set("spawn_floating_text", spawn_floating_text).map_err(|e| e.to_string())?;

        // 33. set_environment(sky_mode, fog_r, fog_g, fog_b, fog_density, [zenith_table], [horizon_table])
        let env_ref = ctx.pending_environment.clone();
        let env_settings_ref = ctx.environment_settings.clone();
        let set_environment = lua
            .create_function(
                move |_,
                      (sky_mode, fog_r, fog_g, fog_b, fog_density, zenith_table, horizon_table): (
                    String,
                    f32,
                    f32,
                    f32,
                    f32,
                    Option<mlua::Table>,
                    Option<mlua::Table>,
                )| {
                    let mut current = env_settings_ref.read().map(|e| e.clone()).unwrap_or_default();
                    current.sky_mode = sky_mode;
                    current.fog_color = [fog_r, fog_g, fog_b];
                    current.fog_density = fog_density;
                    if let Some(zt) = zenith_table {
                        let r: f32 = zt.get(1).unwrap_or(current.zenith_color[0]);
                        let g: f32 = zt.get(2).unwrap_or(current.zenith_color[1]);
                        let b: f32 = zt.get(3).unwrap_or(current.zenith_color[2]);
                        current.zenith_color = [r, g, b];
                    }
                    if let Some(ht) = horizon_table {
                        let r: f32 = ht.get(1).unwrap_or(current.horizon_color[0]);
                        let g: f32 = ht.get(2).unwrap_or(current.horizon_color[1]);
                        let b: f32 = ht.get(3).unwrap_or(current.horizon_color[2]);
                        current.horizon_color = [r, g, b];
                    }
                    if let Ok(mut pending) = env_ref.lock() {
                        *pending = Some(current.clone());
                    }
                    if let Ok(mut s) = env_settings_ref.write() {
                        *s = current;
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register set_environment: {}", e))?;
        lua.globals().set("set_environment", set_environment).map_err(|e| e.to_string())?;

        // 34. get_environment()
        let env_get_ref = ctx.environment_settings.clone();
        let get_environment = lua
            .create_function(move |lua, ()| {
                let env = env_get_ref.read().map(|e| e.clone()).unwrap_or_default();
                let tbl = lua.create_table()?;
                tbl.set("sky_mode", env.sky_mode)?;
                tbl.set("fog_density", env.fog_density)?;
                let fc = lua.create_table()?;
                fc.set(1, env.fog_color[0])?;
                fc.set(2, env.fog_color[1])?;
                fc.set(3, env.fog_color[2])?;
                tbl.set("fog_color", fc)?;
                Ok(tbl)
            })
            .map_err(|e| format!("Failed to register get_environment: {}", e))?;
        lua.globals().set("get_environment", get_environment).map_err(|e| e.to_string())?;

        // 34b. set_time_of_day(hour)
        let tod_set_ref = ctx.time_of_day.clone();
        let set_time_of_day = lua
            .create_function(move |_, hour: f32| {
                if let Ok(mut lock) = tod_set_ref.write() {
                    *lock = Some(crate::day_night::normalize_hour(hour));
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register set_time_of_day: {}", e))?;
        lua.globals().set("set_time_of_day", set_time_of_day).map_err(|e| e.to_string())?;

        // 34c. get_time_of_day() -> f32
        let tod_get_ref = ctx.time_of_day.clone();
        let get_time_of_day = lua
            .create_function(move |_, ()| {
                let hour = tod_get_ref.read().ok().and_then(|h| *h).unwrap_or(12.0);
                Ok(hour)
            })
            .map_err(|e| format!("Failed to register get_time_of_day: {}", e))?;
        lua.globals().set("get_time_of_day", get_time_of_day).map_err(|e| e.to_string())?;

        // 35. raycast(ox, oy, oz, dx, dy, dz, max_dist, [layer_mask])
        let raycaster_arc = ctx.physics_raycaster.clone();
        let raycast = lua
            .create_function(
                move |lua,
                      (ox, oy, oz, dx, dy, dz, max_dist, layer_mask): (
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    Option<u32>,
                )| {
                    let hit_table = lua.create_table()?;
                    if let Ok(guard) = raycaster_arc.read() {
                        if let Some(raycaster) = guard.as_ref() {
                            let dir = glam::Vec3::new(dx, dy, dz);
                            let dir_norm = dir.normalize_or_zero();
                            if dir_norm.length_squared() >= 0.0001 {
                                let mask = layer_mask.unwrap_or(0xFFFFFFFF);
                                let groups = rapier3d::geometry::InteractionGroups::all()
                                    .with_memberships(rapier3d::geometry::Group::ALL)
                                    .with_filter(rapier3d::geometry::Group::from_bits_truncate(mask));
                                let query_pipeline = raycaster.broad_phase.as_query_pipeline(
                                    raycaster.narrow_phase.query_dispatcher(),
                                    &raycaster.rigid_body_set,
                                    &raycaster.collider_set,
                                    rapier3d::pipeline::QueryFilter::default().exclude_sensors().groups(groups),
                                );
                                let ray = rapier3d::geometry::Ray::new(
                                    glam::Vec3::new(ox, oy, oz),
                                    dir_norm,
                                );
                                if let Some((col_handle, hit)) =
                                    query_pipeline.cast_ray_and_get_normal(&ray, max_dist, true)
                                {
                                    let entity_id = raycaster
                                        .collider_to_entity
                                        .get(&col_handle)
                                        .cloned()
                                        .unwrap_or_default();
                                    let hit_pt = glam::Vec3::new(ox, oy, oz) + dir_norm * hit.time_of_impact;
                                    let pt_table = lua.create_table()?;
                                    pt_table.set("x", hit_pt.x)?;
                                    pt_table.set("y", hit_pt.y)?;
                                    pt_table.set("z", hit_pt.z)?;

                                    let norm_table = lua.create_table()?;
                                    norm_table.set("x", hit.normal.x)?;
                                    norm_table.set("y", hit.normal.y)?;
                                    norm_table.set("z", hit.normal.z)?;

                                    hit_table.set("hit", true)?;
                                    hit_table.set("entity", entity_id.clone())?;
                                    hit_table.set("entity_id", entity_id)?;
                                    hit_table.set("dist", hit.time_of_impact)?;
                                    hit_table.set("distance", hit.time_of_impact)?;
                                    hit_table.set("nx", hit.normal.x)?;
                                    hit_table.set("ny", hit.normal.y)?;
                                    hit_table.set("nz", hit.normal.z)?;
                                    hit_table.set("point", pt_table)?;
                                    hit_table.set("normal", norm_table)?;
                                    return Ok(hit_table);
                                }
                            }
                        }
                    }
                    hit_table.set("hit", false)?;
                    hit_table.set("entity", "")?;
                    hit_table.set("entity_id", "")?;
                    hit_table.set("dist", 0.0)?;
                    hit_table.set("distance", 0.0)?;
                    hit_table.set("nx", 0.0)?;
                    hit_table.set("ny", 0.0)?;
                    hit_table.set("nz", 0.0)?;
                    Ok(hit_table)
                },
            )
            .map_err(|e| format!("Failed to register raycast: {}", e))?;
        lua.globals().set("raycast", raycast).map_err(|e| e.to_string())?;

        // overlap_sphere(cx, cy, cz, radius, [layer_mask]) -> { count = n, entity_ids = { ... } }
        let overlap_raycaster_arc = ctx.physics_raycaster.clone();
        let overlap_sphere = lua
            .create_function(
                move |lua, (cx, cy, cz, radius, layer_mask): (f32, f32, f32, f32, Option<u32>)| {
                    let result_tbl = lua.create_table()?;
                    let entity_ids_tbl = lua.create_table()?;
                    let mut count = 0;

                    if let Ok(guard) = overlap_raycaster_arc.read() {
                        if let Some(raycaster) = guard.as_ref() {
                            let mask = layer_mask.unwrap_or(0xFFFFFFFF);
                            let groups = rapier3d::geometry::InteractionGroups::all()
                                .with_memberships(rapier3d::geometry::Group::ALL)
                                .with_filter(rapier3d::geometry::Group::from_bits_truncate(mask));
                            let filter = rapier3d::pipeline::QueryFilter::default().groups(groups);
                            let query_pipeline = raycaster.broad_phase.as_query_pipeline(
                                raycaster.narrow_phase.query_dispatcher(),
                                &raycaster.rigid_body_set,
                                &raycaster.collider_set,
                                filter,
                            );

                            let shape = rapier3d::geometry::Ball::new((radius as f32).max(0.01));
                            let shape_pos = rapier3d::math::Pose::from_translation(glam::Vec3::new(cx, cy, cz));

                            for (col_handle, _) in query_pipeline.intersect_shape(shape_pos, &shape) {
                                if let Some(ent_id) = raycaster.collider_to_entity.get(&col_handle) {
                                    count += 1;
                                    entity_ids_tbl.set(count, ent_id.clone())?;
                                }
                            }
                        }
                    }

                    result_tbl.set("count", count)?;
                    result_tbl.set("entity_ids", entity_ids_tbl)?;
                    Ok(result_tbl)
                },
            )
            .map_err(|e| format!("Failed to register overlap_sphere: {}", e))?;
        lua.globals().set("overlap_sphere", overlap_sphere).map_err(|e| e.to_string())?;

        // is_grounded(entity_id: string) -> bool
        let grounded_ref = ctx.grounded_entities.clone();
        let is_grounded_fn = lua
            .create_function(move |_, entity_id: String| {
                if let Ok(lock) = grounded_ref.read() {
                    Ok(lock.get(&entity_id).copied().unwrap_or(false))
                } else {
                    Ok(false)
                }
            })
            .map_err(|e| format!("Failed to register is_grounded: {}", e))?;
        lua.globals().set("is_grounded", is_grounded_fn).map_err(|e| e.to_string())?;

        // move_character(entity_id: string, dx: number, dy: number, dz: number)
        let char_moves_ref = ctx.pending_character_moves.clone();
        let move_character_fn = lua
            .create_function(move |_, (entity_id, dx, dy, dz): (String, f32, f32, f32)| {
                if let Ok(mut lock) = char_moves_ref.lock() {
                    lock.push((entity_id, [dx, dy, dz]));
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register move_character: {}", e))?;
        lua.globals().set("move_character", move_character_fn).map_err(|e| e.to_string())?;

        // move_and_slide(entity_id, vx, vy, vz, dt, [gravity]) -> { x, y, z, grounded }
        let mas_moves_ref = ctx.pending_character_moves.clone();
        let mas_we_ref = ctx.world_entities.clone();
        let mas_gr_ref = ctx.grounded_entities.clone();
        let move_and_slide_fn = lua
            .create_function(move |lua, (entity_id, vx, vy, vz, dt, gravity_opt): (String, f32, f32, f32, f32, Option<f32>)| {
                let grounded = mas_gr_ref.read().ok().and_then(|g| g.get(&entity_id).copied()).unwrap_or(false);
                let g = gravity_opt.unwrap_or(0.0);
                let vy_eff = if grounded && vy <= 0.0 { -0.05 } else { vy - g * dt };
                let dx = vx * dt;
                let dy = vy_eff * dt;
                let dz = vz * dt;
                if let Ok(mut lock) = mas_moves_ref.lock() {
                    lock.push((entity_id.clone(), [dx, dy, dz]));
                }
                let pos = mas_we_ref.read().ok().and_then(|w| w.get(&entity_id).copied()).unwrap_or([0.0; 9]);
                let tbl = lua.create_table()?;
                tbl.set("x", pos[0] + dx)?;
                tbl.set("y", pos[1] + dy)?;
                tbl.set("z", pos[2] + dz)?;
                tbl.set("grounded", grounded)?;
                Ok(tbl)
            })
            .map_err(|e| format!("Failed to register move_and_slide: {}", e))?;
        lua.globals().set("move_and_slide", move_and_slide_fn).map_err(|e| e.to_string())?;

        // set_collision_layer(entity_id: string, layer: integer)
        let col_groups_ref1 = ctx.pending_collision_groups.clone();
        let set_collision_layer_fn = lua
            .create_function(move |_, (entity_id, layer): (String, u32)| {
                if let Ok(mut lock) = col_groups_ref1.lock() {
                    lock.push((entity_id, Some(layer), None));
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register set_collision_layer: {}", e))?;
        lua.globals().set("set_collision_layer", set_collision_layer_fn).map_err(|e| e.to_string())?;

        // set_collision_mask(entity_id: string, mask: integer)
        let col_groups_ref2 = ctx.pending_collision_groups.clone();
        let set_collision_mask_fn = lua
            .create_function(move |_, (entity_id, mask): (String, u32)| {
                if let Ok(mut lock) = col_groups_ref2.lock() {
                    lock.push((entity_id, None, Some(mask)));
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register set_collision_mask: {}", e))?;
        lua.globals().set("set_collision_mask", set_collision_mask_fn).map_err(|e| e.to_string())?;

        // CollisionLayer constants table
        let col_layer_tbl = lua.create_table().map_err(|e| e.to_string())?;
        col_layer_tbl.set("DEFAULT", crate::physics::CollisionLayer::DEFAULT).map_err(|e| e.to_string())?;
        col_layer_tbl.set("PLAYER", crate::physics::CollisionLayer::PLAYER).map_err(|e| e.to_string())?;
        col_layer_tbl.set("ENEMY", crate::physics::CollisionLayer::ENEMY).map_err(|e| e.to_string())?;
        col_layer_tbl.set("WORLD", crate::physics::CollisionLayer::WORLD).map_err(|e| e.to_string())?;
        col_layer_tbl.set("PROJECTILE", crate::physics::CollisionLayer::PROJECTILE).map_err(|e| e.to_string())?;
        col_layer_tbl.set("TRIGGER", crate::physics::CollisionLayer::TRIGGER).map_err(|e| e.to_string())?;
        col_layer_tbl.set("ALL", crate::physics::CollisionLayer::ALL).map_err(|e| e.to_string())?;
        lua.globals().set("CollisionLayer", col_layer_tbl).map_err(|e| e.to_string())?;

        // 36. play_tone(f_start, f_end, wave_type, duration, vol)
        let audio_tone_ref = ctx.audio.clone();
        let play_tone = lua
            .create_function(
                move |_,
                      (f_start, f_end, wave_type, duration, vol): (
                    f32,
                    f32,
                    String,
                    f32,
                    f32,
                )| {
                    if let Ok(audio) = audio_tone_ref.lock() {
                        let _ = audio.play_tone(f_start, f_end, &wave_type, duration, vol);
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register play_tone: {}", e))?;
        lua.globals().set("play_tone", play_tone).map_err(|e| e.to_string())?;

        // 37. ui_clear()
        let ui_clear_ref = ctx.game_ui_elements.clone();
        let ui_clear = lua
            .create_function(move |_, ()| {
                if let Ok(mut list) = ui_clear_ref.write() {
                    list.clear();
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register ui_clear: {}", e))?;
        lua.globals().set("ui_clear", ui_clear).map_err(|e| e.to_string())?;

        // 38. ui_panel(id, anchor, offset_x, offset_y, width, height, r, g, b, a)
        let ui_panel_ref = ctx.game_ui_elements.clone();
        let ui_panel = lua
            .create_function(
                move |_,
                      (id, anchor, ox, oy, w, h, r, g, b, a): (
                    String,
                    String,
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                )| {
                    if let Ok(mut list) = ui_panel_ref.write() {
                        let elem = crate::game_ui::UiElement::Panel {
                            id: id.clone(),
                            anchor,
                            offset_x: ox,
                            offset_y: oy,
                            width: w,
                            height: h,
                            color: [r, g, b, a],
                        };
                        if let Some(pos) = list.iter().position(|e| e.id() == id) {
                            list[pos] = elem;
                        } else {
                            list.push(elem);
                        }
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register ui_panel: {}", e))?;
        lua.globals().set("ui_panel", ui_panel).map_err(|e| e.to_string())?;

        // 39. ui_bar(id, anchor, offset_x, offset_y, width, height, progress, label, r, g, b)
        let ui_bar_ref = ctx.game_ui_elements.clone();
        let ui_bar = lua
            .create_function(
                move |_,
                      (id, anchor, ox, oy, w, h, progress, label, r, g, b): (
                    String,
                    String,
                    f32,
                    f32,
                    f32,
                    f32,
                    f32,
                    String,
                    f32,
                    f32,
                    f32,
                )| {
                    if let Ok(mut list) = ui_bar_ref.write() {
                        let elem = crate::game_ui::UiElement::Bar {
                            id: id.clone(),
                            anchor,
                            offset_x: ox,
                            offset_y: oy,
                            width: w,
                            height: h,
                            progress,
                            label,
                            color: [r, g, b],
                        };
                        if let Some(pos) = list.iter().position(|e| e.id() == id) {
                            list[pos] = elem;
                        } else {
                            list.push(elem);
                        }
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register ui_bar: {}", e))?;
        lua.globals().set("ui_bar", ui_bar).map_err(|e| e.to_string())?;

        // 40. ui_label(id, anchor, offset_x, offset_y, text, font_size, r, g, b)
        let ui_label_ref = ctx.game_ui_elements.clone();
        let ui_label = lua
            .create_function(
                move |_,
                      (id, anchor, ox, oy, text, font_size, r, g, b): (
                    String,
                    String,
                    f32,
                    f32,
                    String,
                    f32,
                    f32,
                    f32,
                    f32,
                )| {
                    if let Ok(mut list) = ui_label_ref.write() {
                        let elem = crate::game_ui::UiElement::Label {
                            id: id.clone(),
                            anchor,
                            offset_x: ox,
                            offset_y: oy,
                            text,
                            font_size,
                            color: [r, g, b],
                        };
                        if let Some(pos) = list.iter().position(|e| e.id() == id) {
                            list[pos] = elem;
                        } else {
                            list.push(elem);
                        }
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register ui_label: {}", e))?;
        lua.globals().set("ui_label", ui_label).map_err(|e| e.to_string())?;

        // 41. ui_button(id, anchor, offset_x, offset_y, width, height, text, callback_name)
        let ui_btn_ref = ctx.game_ui_elements.clone();
        let ui_button = lua
            .create_function(
                move |_,
                      (id, anchor, ox, oy, w, h, text, callback): (
                    String,
                    String,
                    f32,
                    f32,
                    f32,
                    f32,
                    String,
                    String,
                )| {
                    if let Ok(mut list) = ui_btn_ref.write() {
                        let elem = crate::game_ui::UiElement::Button {
                            id: id.clone(),
                            anchor,
                            offset_x: ox,
                            offset_y: oy,
                            width: w,
                            height: h,
                            text,
                            callback,
                        };
                        if let Some(pos) = list.iter().position(|e| e.id() == id) {
                            list[pos] = elem;
                        } else {
                            list.push(elem);
                        }
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register ui_button: {}", e))?;
        lua.globals().set("ui_button", ui_button).map_err(|e| e.to_string())?;

        // 41b. ui_image(path, x, y, w, h, [uv_rect])
        let ui_img_ref = ctx.game_ui_elements.clone();
        let ui_image = lua
            .create_function(
                move |_,
                      (path, x, y, w, h, uv_table): (
                    String,
                    f32,
                    f32,
                    f32,
                    f32,
                    Option<mlua::Table>,
                )| {
                    let mut uv_rect = [0.0, 0.0, 1.0, 1.0];
                    if let Some(t) = uv_table {
                        let u0 = t.get(1).or_else(|_| t.get("u0")).unwrap_or(0.0);
                        let v0 = t.get(2).or_else(|_| t.get("v0")).unwrap_or(0.0);
                        let u1 = t.get(3).or_else(|_| t.get("u1")).unwrap_or(1.0);
                        let v1 = t.get(4).or_else(|_| t.get("v1")).unwrap_or(1.0);
                        uv_rect = [u0, v0, u1, v1];
                    }
                    let id = format!("img_{}_{}_{}_{}_{}", path, x as i32, y as i32, w as i32, h as i32);
                    if let Ok(mut list) = ui_img_ref.write() {
                        let elem = crate::game_ui::UiElement::Image {
                            id: id.clone(),
                            texture_path: path,
                            x,
                            y,
                            width: w,
                            height: h,
                            uv_rect,
                        };
                        if let Some(pos) = list.iter().position(|e| e.id() == id) {
                            list[pos] = elem;
                        } else {
                            list.push(elem);
                        }
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register ui_image: {}", e))?;
        lua.globals().set("ui_image", ui_image).map_err(|e| e.to_string())?;

        // 41c. ui_slot(x, y, size, [texture_path], [uv_rect], [count_text], [selected], [hotkey_label])
        let ui_slot_ref = ctx.game_ui_elements.clone();
        let ui_slot = lua
            .create_function(
                move |_,
                      (x, y, size, texture_path, uv_table, count_text, selected, hotkey_label): (
                    f32,
                    f32,
                    f32,
                    Option<String>,
                    Option<mlua::Table>,
                    Option<String>,
                    Option<bool>,
                    Option<String>,
                )| {
                    let uv_rect = uv_table.map(|t| {
                        let u0 = t.get(1).or_else(|_| t.get("u0")).unwrap_or(0.0);
                        let v0 = t.get(2).or_else(|_| t.get("v0")).unwrap_or(0.0);
                        let u1 = t.get(3).or_else(|_| t.get("u1")).unwrap_or(1.0);
                        let v1 = t.get(4).or_else(|_| t.get("v1")).unwrap_or(1.0);
                        [u0, v0, u1, v1]
                    });
                    let clean_tex = texture_path.filter(|p| !p.trim().is_empty());
                    let clean_count = count_text.filter(|c| !c.trim().is_empty());
                    let clean_hotkey = hotkey_label.filter(|h| !h.trim().is_empty());
                    let is_selected = selected.unwrap_or(false);

                    let id = format!("slot_{}_{}", x as i32, y as i32);
                    if let Ok(mut list) = ui_slot_ref.write() {
                        let elem = crate::game_ui::UiElement::Slot {
                            id: id.clone(),
                            x,
                            y,
                            size,
                            texture_path: clean_tex,
                            uv_rect,
                            count_text: clean_count,
                            selected: is_selected,
                            hotkey_label: clean_hotkey,
                        };
                        if let Some(pos) = list.iter().position(|e| e.id() == id) {
                            list[pos] = elem;
                        } else {
                            list.push(elem);
                        }
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register ui_slot: {}", e))?;
        lua.globals().set("ui_slot", ui_slot).map_err(|e| e.to_string())?;

        // 41d. set_viewmodel(mesh, [texture], [offset], [scale])
        let vm_set_ref = ctx.active_viewmodel.clone();
        let set_viewmodel = lua
            .create_function(
                move |_,
                      (mesh, texture, offset_table, scale_table): (
                    String,
                    Option<String>,
                    Option<mlua::Table>,
                    Option<mlua::Table>,
                )| {
                    let mut offset = [0.25, -0.22, 0.45];
                    if let Some(t) = offset_table {
                        let x = t.get(1).or_else(|_| t.get("x")).unwrap_or(0.25);
                        let y = t.get(2).or_else(|_| t.get("y")).unwrap_or(-0.22);
                        let z = t.get(3).or_else(|_| t.get("z")).unwrap_or(0.45);
                        offset = [x, y, z];
                    }
                    let mut scale = [0.15, 0.15, 0.15];
                    if let Some(t) = scale_table {
                        let sx = t.get(1).or_else(|_| t.get("x")).unwrap_or(0.15);
                        let sy = t.get(2).or_else(|_| t.get("y")).unwrap_or(0.15);
                        let sz = t.get(3).or_else(|_| t.get("z")).unwrap_or(0.15);
                        scale = [sx, sy, sz];
                    }
                    let clean_tex = texture.filter(|t| !t.trim().is_empty());
                    if let Ok(mut vm) = vm_set_ref.write() {
                        *vm = Some(ViewModelDef {
                            mesh,
                            texture: clean_tex,
                            offset,
                            scale,
                        });
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register set_viewmodel: {}", e))?;
        lua.globals().set("set_viewmodel", set_viewmodel).map_err(|e| e.to_string())?;

        // 41e. clear_viewmodel()
        let vm_clear_ref = ctx.active_viewmodel.clone();
        let clear_viewmodel = lua
            .create_function(move |_, ()| {
                if let Ok(mut vm) = vm_clear_ref.write() {
                    *vm = None;
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register clear_viewmodel: {}", e))?;
        lua.globals().set("clear_viewmodel", clear_viewmodel).map_err(|e| e.to_string())?;

        // 41f. trigger_viewmodel_action(action_type, [intensity])
        let vm_act_ref = ctx.pending_viewmodel_action.clone();
        let trigger_viewmodel_action = lua
            .create_function(move |_, (action_type, intensity): (String, Option<f32>)| {
                if let Ok(mut act) = vm_act_ref.lock() {
                    *act = Some((action_type, intensity.unwrap_or(1.0)));
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register trigger_viewmodel_action: {}", e))?;
        lua.globals().set("trigger_viewmodel_action", trigger_viewmodel_action).map_err(|e| e.to_string())?;

        // 42. play_anim(entity_id, clip_name, [blend_duration_or_looping], [looping])
        let anim_play_ref = ctx.pending_anims.clone();
        let play_anim = lua
            .create_function(move |_, args: mlua::MultiValue| {
                let mut iter = args.into_iter();
                let entity_id = match iter.next() {
                    Some(mlua::Value::String(s)) => s.to_str().map(|b| b.to_string()).unwrap_or_default(),
                    _ => return Err(mlua::Error::runtime("Expected: play_anim(entity_id, clip_name, [blend_duration], [looping])")),
                };
                let clip_name = match iter.next() {
                    Some(mlua::Value::String(s)) => s.to_str().map(|b| b.to_string()).unwrap_or_default(),
                    _ => return Err(mlua::Error::runtime("Expected: play_anim(entity_id, clip_name, [blend_duration], [looping])")),
                };
                let mut blend_duration = 0.0f32;
                let mut looping = true;

                if let Some(third) = iter.next() {
                    match third {
                        mlua::Value::Boolean(b) => {
                            looping = b;
                        }
                        mlua::Value::Number(n) => {
                            blend_duration = n as f32;
                            if let Some(mlua::Value::Boolean(b)) = iter.next() {
                                looping = b;
                            }
                        }
                        mlua::Value::Integer(i) => {
                            blend_duration = i as f32;
                            if let Some(mlua::Value::Boolean(b)) = iter.next() {
                                looping = b;
                            }
                        }
                        _ => {}
                    }
                }

                if let Ok(mut list) = anim_play_ref.lock() {
                    list.push(AnimationCommand::Play {
                        entity_id,
                        clip_name,
                        looping,
                        blend_duration,
                    });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register play_anim: {}", e))?;
        lua.globals().set("play_anim", play_anim).map_err(|e| e.to_string())?;

        // 42b. play_preset_anim(entity_id, preset_name)
        let anim_preset_ref = ctx.pending_anims.clone();
        let play_preset_anim = lua
            .create_function(
                move |_, (entity_id, preset_name): (String, String)| {
                    if let Ok(mut list) = anim_preset_ref.lock() {
                        list.push(AnimationCommand::PlayPreset {
                            entity_id,
                            preset_name,
                        });
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register play_preset_anim: {}", e))?;
        lua.globals().set("play_preset_anim", play_preset_anim).map_err(|e| e.to_string())?;

        // 43. stop_anim(entity_id)
        let anim_stop_ref = ctx.pending_anims.clone();
        let stop_anim = lua
            .create_function(move |_, entity_id: String| {
                if let Ok(mut list) = anim_stop_ref.lock() {
                    list.push(AnimationCommand::Stop { entity_id });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register stop_anim: {}", e))?;
        lua.globals().set("stop_anim", stop_anim).map_err(|e| e.to_string())?;

        // 43b. set_anim_speed(entity_id, speed)
        let anim_speed_ref = ctx.pending_anims.clone();
        let set_anim_speed = lua
            .create_function(move |_, (entity_id, speed): (String, f32)| {
                if let Ok(mut list) = anim_speed_ref.lock() {
                    list.push(AnimationCommand::SetSpeed { entity_id, speed });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_anim_speed: {}", e))?;
        lua.globals().set("set_anim_speed", set_anim_speed).map_err(|e| e.to_string())?;

        // 44. is_anim_playing(entity_id) -> bool
        let anim_states_ref = ctx.anim_playing_states.clone();
        let is_anim_playing = lua
            .create_function(move |_, entity_id: String| {
                if let Ok(states) = anim_states_ref.read() {
                    Ok(states.get(&entity_id).copied().unwrap_or(false))
                } else {
                    Ok(false)
                }
            })
            .map_err(|e| format!("Failed to register is_anim_playing: {}", e))?;
        lua.globals().set("is_anim_playing", is_anim_playing).map_err(|e| e.to_string())?;

        // 45. on_event(event_name, callback_name)
        let listeners_ref = ctx.event_listeners.clone();
        let on_event = lua
            .create_function(move |_, (event_name, callback): (String, String)| {
                if let Ok(mut map) = listeners_ref.write() {
                    let list = map.entry(event_name).or_insert_with(Vec::new);
                    if !list.contains(&callback) {
                        list.push(callback);
                    }
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register on_event: {}", e))?;
        lua.globals().set("on_event", on_event).map_err(|e| e.to_string())?;

        // 46. emit_event(event_name, [payload])
        let events_ref = ctx.pending_events.clone();
        let emit_event = lua
            .create_function(move |_, (event_name, payload): (String, Option<mlua::Value>)| {
                let json_val = match payload {
                    Some(v) => lua_to_json(&v),
                    None => serde_json::Value::Null,
                };
                if let Ok(mut list) = events_ref.lock() {
                    list.push((event_name, json_val));
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register emit_event: {}", e))?;
        lua.globals().set("emit_event", emit_event).map_err(|e| e.to_string())?;

        // 47. clear_events()
        let listeners_clear_ref = ctx.event_listeners.clone();
        let events_clear_ref = ctx.pending_events.clone();
        let clear_events = lua
            .create_function(move |_, ()| {
                if let Ok(mut map) = listeners_clear_ref.write() {
                    map.clear();
                }
                if let Ok(mut list) = events_clear_ref.lock() {
                    list.clear();
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register clear_events: {}", e))?;
        lua.globals().set("clear_events", clear_events).map_err(|e| e.to_string())?;

        // 48. after(delay_seconds, callback_name) -> timer_id
        let timers_ref = ctx.timers.clone();
        let next_timer_id = ctx.next_timer_id.clone();
        let after = lua
            .create_function(move |_, (delay, callback): (f32, String)| {
                let id = next_timer_id.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if let Ok(mut list) = timers_ref.lock() {
                    list.push(LuaTimer {
                        id,
                        callback,
                        remaining: delay.max(0.0),
                        interval: None,
                    });
                }
                Ok(id)
            })
            .map_err(|e| format!("Failed to register after: {}", e))?;
        lua.globals().set("after", after).map_err(|e| e.to_string())?;

        // 49. every(interval_seconds, callback_name) -> timer_id
        let timers_every_ref = ctx.timers.clone();
        let next_timer_id_every = ctx.next_timer_id.clone();
        let every = lua
            .create_function(move |_, (interval, callback): (f32, String)| {
                let id = next_timer_id_every.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let inter = interval.max(0.001);
                if let Ok(mut list) = timers_every_ref.lock() {
                    list.push(LuaTimer {
                        id,
                        callback,
                        remaining: inter,
                        interval: Some(inter),
                    });
                }
                Ok(id)
            })
            .map_err(|e| format!("Failed to register every: {}", e))?;
        lua.globals().set("every", every).map_err(|e| e.to_string())?;

        // 50. cancel_timer(timer_id) -> bool
        let timers_cancel_ref = ctx.timers.clone();
        let cancel_timer = lua
            .create_function(move |_, timer_id: u64| {
                if let Ok(mut list) = timers_cancel_ref.lock() {
                    if let Some(pos) = list.iter().position(|t| t.id == timer_id) {
                        list.remove(pos);
                        return Ok(true);
                    }
                }
                Ok(false)
            })
            .map_err(|e| format!("Failed to register cancel_timer: {}", e))?;
        lua.globals().set("cancel_timer", cancel_timer).map_err(|e| e.to_string())?;

        // 51. clear_timers()
        let timers_clear_ref = ctx.timers.clone();
        let clear_timers = lua
            .create_function(move |_, ()| {
                if let Ok(mut list) = timers_clear_ref.lock() {
                    list.clear();
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register clear_timers: {}", e))?;
        lua.globals().set("clear_timers", clear_timers).map_err(|e| e.to_string())?;

        // 52. is_action_down / is_action_pressed(action) -> bool
        let im_down_ref = ctx.input_map.clone();
        let keys_down_ref = ctx.pressed_keys.clone();
        let mouse_down_ref = ctx.mouse_info.clone();
        let pad_down_ref = ctx.gamepad_info.clone();
        let is_action_down = lua
            .create_function(move |_, action: String| {
                let map = im_down_ref.read().unwrap();
                let keys = keys_down_ref.read().unwrap();
                let mouse = mouse_down_ref.read().unwrap();
                let pad = pad_down_ref.read().unwrap();
                Ok(map.is_action_down(&action, &keys, &mouse.buttons_down, &pad))
            })
            .map_err(|e| format!("Failed to register is_action_down: {}", e))?;
        lua.globals().set("is_action_down", is_action_down.clone()).map_err(|e| e.to_string())?;
        lua.globals().set("is_action_pressed", is_action_down).map_err(|e| e.to_string())?;

        // 53. is_action_just_pressed(action) -> bool
        let im_jp_ref = ctx.input_map.clone();
        let jp_keys_ref = ctx.just_pressed_keys.clone();
        let mouse_jp_ref = ctx.mouse_info.clone();
        let pad_jp_ref = ctx.gamepad_info.clone();
        let is_action_just_pressed = lua
            .create_function(move |_, action: String| {
                let map = im_jp_ref.read().unwrap();
                let keys = jp_keys_ref.read().unwrap();
                let mouse = mouse_jp_ref.read().unwrap();
                let pad = pad_jp_ref.read().unwrap();
                Ok(map.is_action_just_pressed(&action, &keys, &mouse.buttons_just_pressed, &pad))
            })
            .map_err(|e| format!("Failed to register is_action_just_pressed: {}", e))?;
        lua.globals().set("is_action_just_pressed", is_action_just_pressed).map_err(|e| e.to_string())?;

        // get_axis(axis_name) -> f32
        let im_axis_ref = ctx.input_map.clone();
        let keys_axis_ref = ctx.pressed_keys.clone();
        let mouse_axis_ref = ctx.mouse_info.clone();
        let pad_axis_ref = ctx.gamepad_info.clone();
        let get_axis = lua
            .create_function(move |_, axis_name: String| {
                let map = im_axis_ref.read().unwrap();
                let keys = keys_axis_ref.read().unwrap();
                let mouse = mouse_axis_ref.read().unwrap();
                let pad = pad_axis_ref.read().unwrap();
                Ok(map.get_axis(&axis_name, &keys, &mouse, &pad))
            })
            .map_err(|e| format!("Failed to register get_axis: {}", e))?;
        lua.globals().set("get_axis", get_axis).map_err(|e| e.to_string())?;

        // set_axis_deadzone(deadzone)
        let pad_deadzone_ref = ctx.gamepad_info.clone();
        let set_axis_deadzone = lua
            .create_function(move |_, deadzone: f32| {
                if let Ok(mut pad) = pad_deadzone_ref.write() {
                    pad.deadzone = deadzone.clamp(0.0, 0.9);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_axis_deadzone: {}", e))?;
        lua.globals().set("set_axis_deadzone", set_axis_deadzone).map_err(|e| e.to_string())?;

        // save_input_config([path]) -> bool
        let im_save_ref = ctx.input_map.clone();
        let save_input_config = lua
            .create_function(move |_, path_opt: Option<String>| {
                let path_str = path_opt.unwrap_or_else(|| "assets/input_config.json".to_string());
                if let Ok(map) = im_save_ref.read() {
                    Ok(map.save_to_file(std::path::Path::new(&path_str)).is_ok())
                } else {
                    Ok(false)
                }
            })
            .map_err(|e| format!("Failed to register save_input_config: {}", e))?;
        lua.globals().set("save_input_config", save_input_config).map_err(|e| e.to_string())?;

        // load_input_config([path]) -> bool
        let im_load_ref = ctx.input_map.clone();
        let load_input_config = lua
            .create_function(move |_, path_opt: Option<String>| {
                let path_str = path_opt.unwrap_or_else(|| "assets/input_config.json".to_string());
                let loaded = crate::input_map::InputMap::load_or_default(std::path::Path::new(&path_str));
                if let Ok(mut map) = im_load_ref.write() {
                    *map = loaded;
                    Ok(true)
                } else {
                    Ok(false)
                }
            })
            .map_err(|e| format!("Failed to register load_input_config: {}", e))?;
        lua.globals().set("load_input_config", load_input_config).map_err(|e| e.to_string())?;

        // 54. bind_action(action, input) -> bool
        let im_bind_ref = ctx.input_map.clone();
        let bind_action = lua
            .create_function(move |_, (action, input): (String, String)| {
                if let Ok(mut map) = im_bind_ref.write() {
                    map.bind(&action, &input);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register bind_action: {}", e))?;
        lua.globals().set("bind_action", bind_action).map_err(|e| e.to_string())?;

        // tween_ui_property(element_id, property, target_val, duration, [easing]) -> bool
        let ui_tweens_ref = ctx.pending_ui_tweens.clone();
        let ui_elements_check_ref = ctx.game_ui_elements.clone();
        let tween_ui_property = lua
            .create_function(move |_, (elem_id, prop, target, duration, easing_opt): (String, String, f32, f32, Option<String>)| {
                let start_val = {
                    let mut start = 0.0f32;
                    if let Ok(elems) = ui_elements_check_ref.read() {
                        for elem in elems.iter() {
                            if elem.id() == elem_id {
                                if let Some(v) = crate::tweens::get_ui_element_prop(elem, &prop) {
                                    start = v;
                                }
                                break;
                            }
                        }
                    }
                    start
                };
                let easing = crate::tweens::Easing::from_str(&easing_opt.unwrap_or_else(|| "linear".to_string()));
                if let Ok(mut pending) = ui_tweens_ref.lock() {
                    pending.push(crate::tweens::UiTween {
                        element_id: elem_id,
                        property: prop,
                        start: start_val,
                        target,
                        duration: duration.max(0.001),
                        elapsed: 0.0,
                        easing,
                    });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register tween_ui_property: {}", e))?;
        lua.globals().set("tween_ui_property", tween_ui_property).map_err(|e| e.to_string())?;

        // Easing math helpers
        let ease_in_quad = lua
            .create_function(|_, t: f32| Ok(crate::tweens::Easing::EaseInQuad.apply(t)))
            .map_err(|e| format!("Failed to register ease_in_quad: {}", e))?;
        lua.globals().set("ease_in_quad", ease_in_quad).map_err(|e| e.to_string())?;

        let ease_out_quad = lua
            .create_function(|_, t: f32| Ok(crate::tweens::Easing::EaseOutQuad.apply(t)))
            .map_err(|e| format!("Failed to register ease_out_quad: {}", e))?;
        lua.globals().set("ease_out_quad", ease_out_quad).map_err(|e| e.to_string())?;

        let ease_in_out_cubic = lua
            .create_function(|_, t: f32| Ok(crate::tweens::Easing::EaseInOutCubic.apply(t)))
            .map_err(|e| format!("Failed to register ease_in_out_cubic: {}", e))?;
        lua.globals().set("ease_in_out_cubic", ease_in_out_cubic).map_err(|e| e.to_string())?;

        let bounce_out = lua
            .create_function(|_, t: f32| Ok(crate::tweens::Easing::BounceOut.apply(t)))
            .map_err(|e| format!("Failed to register bounce_out: {}", e))?;
        lua.globals().set("bounce_out", bounce_out).map_err(|e| e.to_string())?;

        // 55. get_mouse_world_pos([plane_y]) -> table { hit = bool, x = f32, y = f32, z = f32 }
        let mouse_pos_ref = ctx.mouse_info.clone();
        let cam_pos_ref = ctx.active_camera.clone();
        let get_mouse_world_pos = lua
            .create_function(move |lua, plane_y: Option<f32>| {
                let py = plane_y.unwrap_or(0.0);
                let mouse = mouse_pos_ref.read().unwrap();
                let cam = cam_pos_ref.read().unwrap();
                let hit_pos = cam.intersect_horizontal_plane(mouse.screen_pos, mouse.screen_size, py);
                let tbl = lua.create_table()?;
                if let Some(pos) = hit_pos {
                    tbl.set("hit", true)?;
                    tbl.set("x", pos.x)?;
                    tbl.set("y", pos.y)?;
                    tbl.set("z", pos.z)?;
                } else {
                    tbl.set("hit", false)?;
                    tbl.set("x", 0.0)?;
                    tbl.set("y", py)?;
                    tbl.set("z", 0.0)?;
                }
                Ok(tbl)
            })
            .map_err(|e| format!("Failed to register get_mouse_world_pos: {}", e))?;
        lua.globals().set("get_mouse_world_pos", get_mouse_world_pos).map_err(|e| e.to_string())?;

        // 55b. get_mouse_delta() -> table { dx, dy }
        let mouse_delta_ref = ctx.mouse_info.clone();
        let get_mouse_delta = lua
            .create_function(move |lua, ()| {
                let delta = if let Ok(m) = mouse_delta_ref.read() {
                    m.delta
                } else {
                    [0.0, 0.0]
                };
                let tbl = lua.create_table()?;
                tbl.set("dx", delta[0])?;
                tbl.set("dy", delta[1])?;
                Ok(tbl)
            })
            .map_err(|e| format!("Failed to register get_mouse_delta: {}", e))?;
        lua.globals().set("get_mouse_delta", get_mouse_delta).map_err(|e| e.to_string())?;

        // 56. nav_bake([cell_size], [half_extent]) -> bool
        let nav_grid_bake_ref = ctx.nav_grid.clone();
        let we_bake_ref = ctx.world_entities.clone();
        let pending_bake_ref = ctx.pending_nav_bake.clone();
        let nav_bake = lua
            .create_function(move |_, (cs_opt, extent_opt, radius_opt, max_y_opt): (Option<f32>, Option<f32>, Option<f32>, Option<f32>)| {
                let cs = cs_opt.unwrap_or(1.0);
                let extent = extent_opt.unwrap_or(20.0);
                let agent_radius = radius_opt.unwrap_or(0.0);
                if let Ok(mut pending) = pending_bake_ref.lock() {
                    *pending = Some((cs, extent, agent_radius, max_y_opt));
                }
                if let Ok(mut grid) = nav_grid_bake_ref.write() {
                    *grid = crate::nav::NavGrid::new(cs, extent);
                    if let Ok(entities) = we_bake_ref.read() {
                        grid.bake_from_entities_map_opts(&entities, agent_radius, max_y_opt);
                    }
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register nav_bake: {}", e))?;
        lua.globals().set("nav_bake", nav_bake).map_err(|e| e.to_string())?;

        // 56b. nav_set_rect_blocked(x0, z0, x1, z1, is_blocked)
        let nav_rect_ref = ctx.nav_grid.clone();
        let nav_set_rect_blocked = lua
            .create_function(move |_, (x0, z0, x1, z1, blocked): (f32, f32, f32, f32, bool)| {
                if let Ok(mut grid) = nav_rect_ref.write() {
                    grid.set_rect_blocked(x0, z0, x1, z1, blocked);
                    Ok(true)
                } else {
                    Ok(false)
                }
            })
            .map_err(|e| format!("Failed to register nav_set_rect_blocked: {}", e))?;
        lua.globals().set("nav_set_rect_blocked", nav_set_rect_blocked).map_err(|e| e.to_string())?;

        // 57. find_path(start_x, [start_y], start_z, goal_x, [goal_y], goal_z, [max_steps]) -> table or nil
        let nav_grid_find_ref = ctx.nav_grid.clone();
        let nav_terrain_ref = ctx.active_terrain.clone();
        let nav_voxel_ref = ctx.active_voxel_world.clone();
        let find_path = lua
            .create_function(move |lua, args: mlua::MultiValue| {
                let mut num_args = Vec::new();
                for v in args {
                    if let mlua::Value::Number(n) = v {
                        num_args.push(n as f32);
                    } else if let mlua::Value::Integer(i) = v {
                        num_args.push(i as f32);
                    }
                }

                let (start, goal, max_steps) = match num_args.len() {
                    4 => {
                        let sx = num_args[0];
                        let sz = num_args[1];
                        let gx = num_args[2];
                        let gz = num_args[3];
                        let sy = if let Ok(guard) = nav_terrain_ref.read() {
                            guard.as_ref().map(|hm| hm.sample_world_height(sx, sz)).unwrap_or(0.0)
                        } else { 0.0 };
                        let gy = if let Ok(guard) = nav_terrain_ref.read() {
                            guard.as_ref().map(|hm| hm.sample_world_height(gx, gz)).unwrap_or(0.0)
                        } else { 0.0 };
                        ([sx, sy, sz], [gx, gy, gz], 2000)
                    }
                    5 => {
                        let sx = num_args[0];
                        let sz = num_args[1];
                        let gx = num_args[2];
                        let gz = num_args[3];
                        let sy = if let Ok(guard) = nav_terrain_ref.read() {
                            guard.as_ref().map(|hm| hm.sample_world_height(sx, sz)).unwrap_or(0.0)
                        } else { 0.0 };
                        let gy = if let Ok(guard) = nav_terrain_ref.read() {
                            guard.as_ref().map(|hm| hm.sample_world_height(gx, gz)).unwrap_or(0.0)
                        } else { 0.0 };
                        ([sx, sy, sz], [gx, gy, gz], num_args[4] as usize)
                    }
                    6 => {
                        ([num_args[0], num_args[1], num_args[2]], [num_args[3], num_args[4], num_args[5]], 2000)
                    }
                    7.. => {
                        ([num_args[0], num_args[1], num_args[2]], [num_args[3], num_args[4], num_args[5]], num_args[6] as usize)
                    }
                    _ => return Ok(None),
                };

                let grid = nav_grid_find_ref.read().unwrap();
                let terrain_guard = nav_terrain_ref.read().unwrap();
                let voxel_guard = nav_voxel_ref.read().unwrap();

                let height_sampler = terrain_guard.as_ref().map(|hm| {
                    move |x: f32, z: f32| hm.sample_world_height(x, z)
                });
                let obstacle_checker = voxel_guard.as_ref().map(|vw| {
                    move |x: f32, y: f32, z: f32| vw.is_solid(x.floor() as i32, y.floor() as i32, z.floor() as i32)
                });

                let height_fn_ref = height_sampler.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32);
                let obst_fn_ref = obstacle_checker.as_ref().map(|f| f as &dyn Fn(f32, f32, f32) -> bool);

                if let Some(waypoints) = grid.find_path_3d(start, goal, max_steps, height_fn_ref, obst_fn_ref) {
                    let tbl = lua.create_table()?;
                    for (i, pt) in waypoints.iter().enumerate() {
                        let pt_tbl = lua.create_table()?;
                        pt_tbl.set("x", pt[0])?;
                        pt_tbl.set("y", pt[1])?;
                        pt_tbl.set("z", pt[2])?;
                        pt_tbl.set(1, pt[0])?;
                        pt_tbl.set(2, pt[1])?;
                        pt_tbl.set(3, pt[2])?;
                        tbl.set(i + 1, pt_tbl)?;
                    }
                    Ok(Some(tbl))
                } else {
                    Ok(None)
                }
            })
            .map_err(|e| format!("Failed to register find_path: {}", e))?;
        lua.globals().set("find_path", find_path).map_err(|e| e.to_string())?;

        // 57b. draw_path(waypoints, [r, g, b, a]) -> ()
        let draw_path_debug_lines = ctx.debug_lines.clone();
        let draw_path = lua
            .create_function(
                move |_, (path_val, r_opt, g_opt, b_opt, a_opt): (
                    mlua::Table, Option<f32>, Option<f32>, Option<f32>, Option<f32>
                )| {
                    let color = [
                        r_opt.unwrap_or(0.2),
                        g_opt.unwrap_or(1.0),
                        b_opt.unwrap_or(0.4),
                        a_opt.unwrap_or(0.9),
                    ];
                    let len = path_val.raw_len();
                    if len >= 2 {
                        if let Ok(mut lines) = draw_path_debug_lines.lock() {
                            for i in 1..len {
                                if let (Ok(p1), Ok(p2)) = (path_val.get::<mlua::Table>(i), path_val.get::<mlua::Table>(i + 1)) {
                                    let x1: f32 = p1.get("x").or_else(|_| p1.get(1)).unwrap_or(0.0);
                                    let y1: f32 = p1.get("y").or_else(|_| p1.get(2)).unwrap_or(0.0);
                                    let z1: f32 = p1.get("z").or_else(|_| p1.get(3)).unwrap_or(0.0);
                                    let x2: f32 = p2.get("x").or_else(|_| p2.get(1)).unwrap_or(0.0);
                                    let y2: f32 = p2.get("y").or_else(|_| p2.get(2)).unwrap_or(0.0);
                                    let z2: f32 = p2.get("z").or_else(|_| p2.get(3)).unwrap_or(0.0);
                                    lines.push(DebugLine3D {
                                        start: [x1, y1, z1],
                                        end: [x2, y2, z2],
                                        color,
                                    });
                                }
                            }
                        }
                    }
                    Ok(())
                },
            )
            .map_err(|e| format!("Failed to register draw_path: {}", e))?;
        lua.globals().set("draw_path", draw_path).map_err(|e| e.to_string())?;

        // 57c. steer_towards(entity_or_id, target_x, target_y, target_z, speed, [turn_speed], [dt]) -> bool
        let steer_world_entities = ctx.world_entities.clone();
        let steer_pending_transforms = ctx.pending_entity_transforms.clone();
        let steer_last_dt = ctx.last_dt.clone();
        let steer_towards = lua
            .create_function(
                move |_, (entity_val, tx, ty, tz, speed, turn_speed_opt, dt_opt): (
                    mlua::Value, f32, f32, f32, f32, Option<f32>, Option<f32>
                )| {
                    let dt = dt_opt.unwrap_or_else(|| {
                        f32::from_bits(steer_last_dt.load(std::sync::atomic::Ordering::Relaxed))
                    }).clamp(0.0001, 0.1);
                    let turn_speed = turn_speed_opt.unwrap_or(8.0);

                    match entity_val {
                        mlua::Value::Table(tbl) => {
                            let cx: f32 = tbl.get("x").unwrap_or(0.0);
                            let cy: f32 = tbl.get("y").unwrap_or(0.0);
                            let cz: f32 = tbl.get("z").unwrap_or(0.0);
                            let cry: f32 = tbl.get("ry").unwrap_or(0.0);

                            let dx = tx - cx;
                            let dy = ty - cy;
                            let dz = tz - cz;
                            let dist = (dx * dx + dz * dz).sqrt();

                            if dist < 0.2 {
                                return Ok(true);
                            }

                            let step = (speed * dt).min(dist);
                            let nx = dx / dist;
                            let nz = dz / dist;
                            let new_x = cx + nx * step;
                            let new_z = cz + nz * step;
                            let new_y = cy + (dy.signum() * (speed * dt).min(dy.abs()));

                            let target_yaw = dx.atan2(dz);
                            let mut diff = (target_yaw - cry) % (2.0 * std::f32::consts::PI);
                            if diff < -std::f32::consts::PI { diff += 2.0 * std::f32::consts::PI; }
                            if diff > std::f32::consts::PI { diff -= 2.0 * std::f32::consts::PI; }
                            let t_step = turn_speed * dt;
                            let new_ry = cry + diff.clamp(-t_step, t_step);

                            let _ = tbl.set("x", new_x);
                            let _ = tbl.set("y", new_y);
                            let _ = tbl.set("z", new_z);
                            let _ = tbl.set("ry", new_ry);

                            if let Ok(id) = tbl.get::<String>("id") {
                                if let Ok(mut we) = steer_world_entities.write() {
                                    if let Some(data) = we.get_mut(&id) {
                                        data[0] = new_x;
                                        data[1] = new_y;
                                        data[2] = new_z;
                                        data[4] = new_ry;
                                    }
                                }
                                if let Ok(mut pt) = steer_pending_transforms.lock() {
                                    pt.push((id, [new_x, new_y, new_z, new_ry]));
                                }
                            }

                            Ok(false)
                        }
                        mlua::Value::String(s) => {
                            let id = s.to_str().ok().map(|b| b.to_string()).unwrap_or_default();
                            let current = if let Ok(we) = steer_world_entities.read() {
                                we.get(&id).copied()
                            } else {
                                None
                            };

                            if let Some(data) = current {
                                let cx = data[0];
                                let cy = data[1];
                                let cz = data[2];
                                let cry = data[4];

                                let dx = tx - cx;
                                let dy = ty - cy;
                                let dz = tz - cz;
                                let dist = (dx * dx + dz * dz).sqrt();

                                if dist < 0.2 {
                                    return Ok(true);
                                }

                                let step = (speed * dt).min(dist);
                                let nx = dx / dist;
                                let nz = dz / dist;
                                let new_x = cx + nx * step;
                                let new_z = cz + nz * step;
                                let new_y = cy + (dy.signum() * (speed * dt).min(dy.abs()));

                                let target_yaw = dx.atan2(dz);
                                let mut diff = (target_yaw - cry) % (2.0 * std::f32::consts::PI);
                                if diff < -std::f32::consts::PI { diff += 2.0 * std::f32::consts::PI; }
                                if diff > std::f32::consts::PI { diff -= 2.0 * std::f32::consts::PI; }
                                let t_step = turn_speed * dt;
                                let new_ry = cry + diff.clamp(-t_step, t_step);

                                if let Ok(mut we) = steer_world_entities.write() {
                                    if let Some(entry) = we.get_mut(&id) {
                                        entry[0] = new_x;
                                        entry[1] = new_y;
                                        entry[2] = new_z;
                                        entry[4] = new_ry;
                                    }
                                }
                                if let Ok(mut pt) = steer_pending_transforms.lock() {
                                    pt.push((id, [new_x, new_y, new_z, new_ry]));
                                }

                                Ok(false)
                            } else {
                                Ok(true)
                            }
                        }
                        _ => Ok(true),
                    }
                },
            )
            .map_err(|e| format!("Failed to register steer_towards: {}", e))?;
        lua.globals().set("steer_towards", steer_towards).map_err(|e| e.to_string())?;

        // 58. nav_set_blocked(world_x, world_z, is_blocked) -> bool
        let nav_grid_set_ref = ctx.nav_grid.clone();
        let nav_set_blocked = lua
            .create_function(move |_, (wx, wz, is_blocked): (f32, f32, bool)| {
                if let Ok(mut grid) = nav_grid_set_ref.write() {
                    grid.set_world_blocked(wx, wz, is_blocked);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register nav_set_blocked: {}", e))?;
        lua.globals().set("nav_set_blocked", nav_set_blocked).map_err(|e| e.to_string())?;

        // 59. nav_is_blocked(world_x, world_z) -> bool
        let nav_grid_is_ref = ctx.nav_grid.clone();
        let nav_is_blocked = lua
            .create_function(move |_, (wx, wz): (f32, f32)| {
                let grid = nav_grid_is_ref.read().unwrap();
                Ok(grid.is_world_blocked(wx, wz))
            })
            .map_err(|e| format!("Failed to register nav_is_blocked: {}", e))?;
        lua.globals().set("nav_is_blocked", nav_is_blocked).map_err(|e| e.to_string())?;

        // 60. get_terrain_height(x, z) -> f32
        let terrain_ref = ctx.active_terrain.clone();
        let get_terrain_height = lua
            .create_function(move |_, (x, z): (f32, f32)| {
                if let Ok(guard) = terrain_ref.read() {
                    if let Some(heightmap) = guard.as_ref() {
                        return Ok(heightmap.sample_world_height(x, z));
                    }
                }
                Ok(0.0)
            })
            .map_err(|e| format!("Failed to register get_terrain_height: {}", e))?;
        lua.globals().set("get_terrain_height", get_terrain_height).map_err(|e| e.to_string())?;

        // 61. rig_set_look_target(entity_id, x, y, z)
        let rig_look_ref = ctx.pending_rig_commands.clone();
        let rig_set_look_target = lua
            .create_function(move |_, (id, x, y, z): (String, f32, f32, f32)| {
                if let Ok(mut cmds) = rig_look_ref.lock() {
                    cmds.push(RigCommand::SetLookTarget {
                        entity_id: id,
                        target: [x, y, z],
                    });
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register rig_set_look_target: {}", e))?;
        lua.globals().set("rig_set_look_target", rig_set_look_target).map_err(|e| e.to_string())?;

        // 62. rig_clear_look_target(entity_id)
        let rig_clear_ref = ctx.pending_rig_commands.clone();
        let rig_clear_look_target = lua
            .create_function(move |_, id: String| {
                if let Ok(mut cmds) = rig_clear_ref.lock() {
                    cmds.push(RigCommand::ClearLookTarget { entity_id: id });
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register rig_clear_look_target: {}", e))?;
        lua.globals().set("rig_clear_look_target", rig_clear_look_target).map_err(|e| e.to_string())?;

        // 63. rig_trigger_recoil(entity_id, strength)
        let rig_recoil_ref = ctx.pending_rig_commands.clone();
        let rig_trigger_recoil = lua
            .create_function(move |_, (id, strength): (String, f32)| {
                if let Ok(mut cmds) = rig_recoil_ref.lock() {
                    cmds.push(RigCommand::TriggerRecoil {
                        entity_id: id,
                        strength,
                    });
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register rig_trigger_recoil: {}", e))?;
        lua.globals().set("rig_trigger_recoil", rig_trigger_recoil).map_err(|e| e.to_string())?;

        // 63b. rig_attach_part(entity_id, bone_name, part_entity_id, [ox, oy, oz])
        let rig_attach_ref = ctx.pending_rig_commands.clone();
        let rig_attach_part = lua
            .create_function(
                move |_, (entity_id, bone_name, part_entity_id, ox, oy, oz): (String, String, String, Option<f32>, Option<f32>, Option<f32>)| {
                    if let Ok(mut cmds) = rig_attach_ref.lock() {
                        cmds.push(RigCommand::AttachPart {
                            entity_id,
                            bone_name,
                            part_entity_id,
                            offset: [ox.unwrap_or(0.0), oy.unwrap_or(0.0), oz.unwrap_or(0.0)],
                        });
                    }
                    Ok(true)
                },
            )
            .map_err(|e| format!("Failed to register rig_attach_part: {}", e))?;
        lua.globals().set("rig_attach_part", rig_attach_part).map_err(|e| e.to_string())?;

        // 63c. rig_detach_part(entity_id, part_entity_id)
        let rig_detach_ref = ctx.pending_rig_commands.clone();
        let rig_detach_part = lua
            .create_function(move |_, (entity_id, part_entity_id): (String, String)| {
                if let Ok(mut cmds) = rig_detach_ref.lock() {
                    cmds.push(RigCommand::DetachPart {
                        entity_id,
                        part_entity_id,
                    });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register rig_detach_part: {}", e))?;
        lua.globals().set("rig_detach_part", rig_detach_part).map_err(|e| e.to_string())?;

        // 64. solve_ik_2bone(rx, ry, rz, tx, ty, tz, len1, len2) -> table
        let solve_ik_2bone = lua
            .create_function(move |lua, (rx, ry, rz, tx, ty, tz, len1, len2): (f32, f32, f32, f32, f32, f32, f32, f32)| {
                let ik = crate::procedural_rig::solve_two_bone_ik(
                    glam::Vec3::new(rx, ry, rz),
                    glam::Vec3::new(tx, ty, tz),
                    glam::Vec3::new(0.0, 1.0, 0.0),
                    len1,
                    len2,
                );
                let tbl = lua.create_table()?;
                tbl.set("jx", ik.joint_pos[0])?;
                tbl.set("jy", ik.joint_pos[1])?;
                tbl.set("jz", ik.joint_pos[2])?;
                tbl.set("pitch1", ik.rot1_euler[0])?;
                tbl.set("yaw1", ik.rot1_euler[1])?;
                tbl.set("roll1", ik.rot1_euler[2])?;
                tbl.set("pitch2", ik.rot2_euler[0])?;
                tbl.set("yaw2", ik.rot2_euler[1])?;
                tbl.set("roll2", ik.rot2_euler[2])?;
                Ok(tbl)
            })
            .map_err(|e| format!("Failed to register solve_ik_2bone: {}", e))?;
        lua.globals().set("solve_ik_2bone", solve_ik_2bone).map_err(|e| e.to_string())?;

        // 65. spawn_vfx(preset_or_json, x, y, z)
        let vfx_spawn_ref = ctx.pending_vfx_commands.clone();
        let spawn_vfx = lua
            .create_function(move |_, (preset_or_json, x, y, z): (String, f32, f32, f32)| {
                if let Ok(mut cmds) = vfx_spawn_ref.lock() {
                    cmds.push(VfxCommand::Spawn {
                        recipe_or_preset: preset_or_json,
                        position: [x, y, z],
                    });
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register spawn_vfx: {}", e))?;
        lua.globals().set("spawn_vfx", spawn_vfx).map_err(|e| e.to_string())?;

        // 66. attach_vfx(entity_id, preset_or_json)
        let vfx_attach_ref = ctx.pending_vfx_commands.clone();
        let attach_vfx = lua
            .create_function(move |_, (id, preset_or_json): (String, String)| {
                if let Ok(mut cmds) = vfx_attach_ref.lock() {
                    cmds.push(VfxCommand::Attach {
                        entity_id: id,
                        recipe_or_preset: preset_or_json,
                    });
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register attach_vfx: {}", e))?;
        lua.globals().set("attach_vfx", attach_vfx).map_err(|e| e.to_string())?;

        // 67. stop_vfx(entity_id)
        let vfx_stop_ref = ctx.pending_vfx_commands.clone();
        let stop_vfx = lua
            .create_function(move |_, id: String| {
                if let Ok(mut cmds) = vfx_stop_ref.lock() {
                    cmds.push(VfxCommand::Stop { entity_id: id });
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register stop_vfx: {}", e))?;
        lua.globals().set("stop_vfx", stop_vfx).map_err(|e| e.to_string())?;

        // 68. set_pointer_lock(enabled: bool)
        let pl_cmd_ref = ctx.pointer_lock_command.clone();
        let set_pointer_lock = lua
            .create_function(move |lua, enabled: bool| {
                if enabled {
                    pl_cmd_ref.store(1, std::sync::atomic::Ordering::SeqCst);
                } else {
                    let line = lua.inspect_stack(1, |d| d.current_line()).flatten().unwrap_or(1).max(1) as i32;
                    pl_cmd_ref.store(-line, std::sync::atomic::Ordering::SeqCst);
                }
                Ok(())
            })
            .map_err(|e| format!("Failed to register set_pointer_lock: {}", e))?;
        lua.globals().set("set_pointer_lock", set_pointer_lock).map_err(|e| e.to_string())?;

        // 69. is_pointer_locked() -> bool
        let pl_state_ref = ctx.pointer_locked.clone();
        let is_pointer_locked = lua
            .create_function(move |_, ()| {
                Ok(pl_state_ref.load(std::sync::atomic::Ordering::SeqCst))
            })
            .map_err(|e| format!("Failed to register is_pointer_locked: {}", e))?;
        lua.globals().set("is_pointer_locked", is_pointer_locked).map_err(|e| e.to_string())?;

        // 70. voxel_get_block(x: integer, y: integer, z: integer) -> integer
        let voxel_world_ref = ctx.active_voxel_world.clone();
        let voxel_get_block = lua
            .create_function(move |_, (x, y, z): (i32, i32, i32)| {
                if let Ok(lock) = voxel_world_ref.read() {
                    if let Some(world) = lock.as_ref() {
                        return Ok(world.get_block(x, y, z) as u8);
                    }
                }
                Ok(0u8)
            })
            .map_err(|e| format!("Failed to register voxel_get_block: {}", e))?;
        lua.globals().set("voxel_get_block", voxel_get_block).map_err(|e| e.to_string())?;

        // 71. voxel_set_block(x: integer, y: integer, z: integer, id: integer)
        let voxel_world_ref2 = ctx.active_voxel_world.clone();
        let voxel_set_block = lua
            .create_function(move |_, args: mlua::MultiValue| {
                let mut ints = Vec::new();
                for val in args {
                    match val {
                        mlua::Value::Integer(i) => ints.push(i),
                        mlua::Value::Number(n) => ints.push(n as i64),
                        _ => {}
                    }
                }
                if ints.len() >= 4 {
                    let (x, y, z, id) = (ints[0] as i32, ints[1] as i32, ints[2] as i32, ints[3] as u8);
                    if let Ok(mut lock) = voxel_world_ref2.write() {
                        if let Some(world) = lock.as_mut() {
                            world.set_block(x, y, z, crate::voxel_forge::BlockId::from_u8(id));
                        }
                    }
                    Ok(())
                } else {
                    Err(mlua::Error::runtime("Expected: voxel_set_block(x, y, z, block_id)"))
                }
            })
            .map_err(|e| format!("Failed to register voxel_set_block: {}", e))?;
        lua.globals().set("voxel_set_block", voxel_set_block).map_err(|e| e.to_string())?;

        // 72. voxel_raycast(ox, oy, oz, dx, dy, dz, max_dist) -> table
        let voxel_world_ref3 = ctx.active_voxel_world.clone();
        let voxel_raycast_fn = lua
            .create_function(move |lua, (ox, oy, oz, dx, dy, dz, max_dist): (f32, f32, f32, f32, f32, f32, f32)| {
                let hit_opt = if let Ok(lock) = voxel_world_ref3.read() {
                    if let Some(world) = lock.as_ref() {
                        crate::voxel_forge::voxel_raycast(world, ox, oy, oz, dx, dy, dz, max_dist)
                    } else {
                        None
                    }
                } else {
                    None
                };

                let tbl = lua.create_table()?;
                if let Some(hit) = hit_opt {
                    tbl.set("hit", true)?;
                    tbl.set("x", hit.block_pos[0])?;
                    tbl.set("y", hit.block_pos[1])?;
                    tbl.set("z", hit.block_pos[2])?;
                    tbl.set("nx", hit.normal[0])?;
                    tbl.set("ny", hit.normal[1])?;
                    tbl.set("nz", hit.normal[2])?;
                    tbl.set("id", hit.block_id)?;
                    tbl.set("dist", hit.distance)?;
                } else {
                    tbl.set("hit", false)?;
                }
                Ok(tbl)
            })
            .map_err(|e| format!("Failed to register voxel_raycast: {}", e))?;
        lua.globals().set("voxel_raycast", voxel_raycast_fn).map_err(|e| e.to_string())?;

        // 73. voxel_is_solid(x: integer, y: integer, z: integer) -> bool
        let voxel_world_ref4 = ctx.active_voxel_world.clone();
        let voxel_is_solid = lua
            .create_function(move |_, (x, y, z): (i32, i32, i32)| {
                if let Ok(lock) = voxel_world_ref4.read() {
                    if let Some(world) = lock.as_ref() {
                        return Ok(world.is_solid(x, y, z));
                    }
                }
                Ok(false)
            })
            .map_err(|e| format!("Failed to register voxel_is_solid: {}", e))?;
        lua.globals().set("voxel_is_solid", voxel_is_solid).map_err(|e| e.to_string())?;

        // 73b. smooth_voxel_generate([width_chunks], [depth_chunks], [seed], [name])
        let smooth_ref_gen = ctx.active_smooth_world.clone();
        let smooth_voxel_generate_fn = lua
            .create_function(move |_, (w, d, seed, name): (Option<i32>, Option<i32>, Option<u32>, Option<String>)| {
                let wc = w.unwrap_or(6).clamp(1, 16);
                let dc = d.unwrap_or(6).clamp(1, 16);
                let s = seed.unwrap_or(4242);
                let n = name.unwrap_or_else(|| "elysia".to_string());
                let mut world = crate::smooth_voxel::SmoothVoxelWorld::generate(&n, wc, dc, s);
                let keys: Vec<(i32, i32)> = world.chunks.keys().copied().collect();
                for k in keys {
                    world.dirty_chunks.insert(k);
                }
                if let Ok(mut lock) = smooth_ref_gen.write() {
                    *lock = Some(world);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register smooth_voxel_generate: {}", e))?;
        lua.globals().set("smooth_voxel_generate", smooth_voxel_generate_fn).map_err(|e| e.to_string())?;

        // 73c. smooth_voxel_raycast(ox, oy, oz, dx, dy, dz, max_dist) -> table
        let smooth_ref_ray = ctx.active_smooth_world.clone();
        let smooth_voxel_raycast_fn = lua
            .create_function(move |lua, (ox, oy, oz, dx, dy, dz, max_dist): (f32, f32, f32, f32, f32, f32, f32)| {
                let hit_opt = if let Ok(lock) = smooth_ref_ray.read() {
                    lock.as_ref().and_then(|w| w.raycast(ox, oy, oz, dx, dy, dz, max_dist))
                } else {
                    None
                };
                let tbl = lua.create_table()?;
                if let Some(hit) = hit_opt {
                    tbl.set("hit", true)?;
                    tbl.set("x", hit.x)?;
                    tbl.set("y", hit.y)?;
                    tbl.set("z", hit.z)?;
                    tbl.set("nx", hit.nx)?;
                    tbl.set("ny", hit.ny)?;
                    tbl.set("nz", hit.nz)?;
                    tbl.set("dist", hit.dist)?;
                } else {
                    tbl.set("hit", false)?;
                }
                Ok(tbl)
            })
            .map_err(|e| format!("Failed to register smooth_voxel_raycast: {}", e))?;
        lua.globals().set("smooth_voxel_raycast", smooth_voxel_raycast_fn).map_err(|e| e.to_string())?;

        // 73d. smooth_voxel_sculpt(x, y, z, radius, strength, mat_id, [mode])
        let smooth_ref_sculpt = ctx.active_smooth_world.clone();
        let smooth_voxel_sculpt_fn = lua
            .create_function(move |_, (x, y, z, radius, strength, mat_id, mode): (f32, f32, f32, f32, f32, Option<u8>, Option<String>)| {
                let m_id = mat_id.unwrap_or(1);
                let mode_str = mode.unwrap_or_else(|| "dig".to_string());
                if let Ok(mut lock) = smooth_ref_sculpt.write() {
                    if let Some(world) = lock.as_mut() {
                        world.sculpt_sphere(x, y, z, radius, strength, m_id, &mode_str);
                        return Ok(true);
                    }
                }
                Ok(false)
            })
            .map_err(|e| format!("Failed to register smooth_voxel_sculpt: {}", e))?;
        lua.globals().set("smooth_voxel_sculpt", smooth_voxel_sculpt_fn).map_err(|e| e.to_string())?;

        // 73e. smooth_voxel_get_height(x, z) -> number | nil
        let smooth_ref_h = ctx.active_smooth_world.clone();
        let smooth_voxel_get_height_fn = lua
            .create_function(move |_, (x, z): (f32, f32)| {
                if let Ok(lock) = smooth_ref_h.read() {
                    if let Some(world) = lock.as_ref() {
                        return Ok(world.get_surface_height(x, z));
                    }
                }
                Ok(None::<f32>)
            })
            .map_err(|e| format!("Failed to register smooth_voxel_get_height: {}", e))?;
        lua.globals().set("smooth_voxel_get_height", smooth_voxel_get_height_fn).map_err(|e| e.to_string())?;

        // 73f. smooth_voxel_get_biome(x, z) -> string
        let smooth_ref_b = ctx.active_smooth_world.clone();
        let smooth_voxel_get_biome_fn = lua
            .create_function(move |_, (x, z): (f32, f32)| {
                if let Ok(lock) = smooth_ref_b.read() {
                    if let Some(world) = lock.as_ref() {
                        let b = crate::smooth_voxel::sample_biome(x, z, world.seed);
                        let h = world.get_surface_height(x, z).unwrap_or(12.0);
                        return Ok(crate::smooth_voxel::biome_name(b, h).to_string());
                    }
                }
                Ok("Emerald Meadow".to_string())
            })
            .map_err(|e| format!("Failed to register smooth_voxel_get_biome: {}", e))?;
        lua.globals().set("smooth_voxel_get_biome", smooth_voxel_get_biome_fn).map_err(|e| e.to_string())?;

        // 73g. smooth_voxel_stream(px, pz, [radius_chunks], [max_per_frame]) -> { loaded = {{cx,cz},...}, unloaded = {{cx,cz},...} }
        let smooth_ref_stream = ctx.active_smooth_world.clone();
        let smooth_voxel_stream_fn = lua
            .create_function(move |lua, (px, pz, radius, max_gen): (f32, f32, Option<i32>, Option<usize>)| {
                let r = radius.unwrap_or(5);
                let mg = max_gen.unwrap_or(3);
                let (loaded, unloaded) = if let Ok(mut lock) = smooth_ref_stream.write() {
                    if let Some(world) = lock.as_mut() {
                        world.stream_around(px, pz, r, mg)
                    } else {
                        (Vec::new(), Vec::new())
                    }
                } else {
                    (Vec::new(), Vec::new())
                };
                let res = lua.create_table()?;
                let l_tbl = lua.create_table()?;
                for (i, (cx, cz)) in loaded.into_iter().enumerate() {
                    let pair = lua.create_table()?;
                    pair.set(1, cx)?;
                    pair.set(2, cz)?;
                    l_tbl.set(i + 1, pair)?;
                }
                let u_tbl = lua.create_table()?;
                for (i, (cx, cz)) in unloaded.into_iter().enumerate() {
                    let pair = lua.create_table()?;
                    pair.set(1, cx)?;
                    pair.set(2, cz)?;
                    u_tbl.set(i + 1, pair)?;
                }
                res.set("loaded", l_tbl)?;
                res.set("unloaded", u_tbl)?;
                Ok(res)
            })
            .map_err(|e| format!("Failed to register smooth_voxel_stream: {}", e))?;
        lua.globals().set("smooth_voxel_stream", smooth_voxel_stream_fn).map_err(|e| e.to_string())?;

        // 74. save_game(slot_name, data_table) -> bool
        let sg_inv_ref = ctx.inventory.clone();
        let sg_obj_ref = ctx.objectives.clone();
        let save_game = lua
            .create_function(move |_, (slot_name, data): (String, mlua::Value)| {
                let Some(clean_slot) = sanitize_save_slot_name(&slot_name) else {
                    eprintln!("[SaveGame] Warning: invalid or unsafe slot name '{}'", slot_name);
                    return Ok(false);
                };
                let saves_dir = get_saves_dir();
                if let Err(e) = std::fs::create_dir_all(&saves_dir) {
                    eprintln!("[SaveGame] Error creating saves dir '{}': {}", saves_dir.display(), e);
                    return Ok(false);
                }
                let save_file = saves_dir.join(format!("{}.json", clean_slot));
                let mut json_val = lua_to_json(&data);
                if let Some(obj) = json_val.as_object_mut() {
                    if let Ok(inv) = sg_inv_ref.read() {
                        if !inv.is_empty() {
                            obj.insert("_engine_inventory".to_string(), serde_json::json!(&*inv));
                        }
                    }
                    if let Ok(objs) = sg_obj_ref.read() {
                        if !objs.is_empty() {
                            let arr: Vec<_> = objs.iter().map(|o| serde_json::json!({ "id": o.id, "title": o.title, "completed": o.completed })).collect();
                            obj.insert("_engine_objectives".to_string(), serde_json::Value::Array(arr));
                        }
                    }
                }
                match serde_json::to_string_pretty(&json_val) {
                    Ok(json_str) => {
                        if let Err(e) = std::fs::write(&save_file, json_str) {
                            eprintln!("[SaveGame] Failed to write save file '{}': {}", save_file.display(), e);
                            Ok(false)
                        } else {
                            Ok(true)
                        }
                    }
                    Err(e) => {
                        eprintln!("[SaveGame] Failed to serialize save data to JSON: {}", e);
                        Ok(false)
                    }
                }
            })
            .map_err(|e| format!("Failed to register save_game: {}", e))?;
        lua.globals().set("save_game", save_game).map_err(|e| e.to_string())?;

        // 75. load_game(slot_name) -> table|nil
        let lg_inv_ref = ctx.inventory.clone();
        let lg_obj_ref = ctx.objectives.clone();
        let load_game = lua
            .create_function(move |lua, slot_name: String| {
                let Some(clean_slot) = sanitize_save_slot_name(&slot_name) else {
                    eprintln!("[LoadGame] Warning: invalid or unsafe slot name '{}'", slot_name);
                    return Ok(mlua::Value::Nil);
                };
                let save_file = get_saves_dir().join(format!("{}.json", clean_slot));
                if !save_file.is_file() {
                    return Ok(mlua::Value::Nil);
                }
                match std::fs::read_to_string(&save_file) {
                    Ok(content) => match serde_json::from_str::<serde_json::Value>(&content) {
                        Ok(json_val) => {
                            if let Some(obj) = json_val.as_object() {
                                if let Some(inv_map) = obj.get("_engine_inventory").and_then(|v| serde_json::from_value::<HashMap<String, u32>>(v.clone()).ok()) {
                                    if let Ok(mut inv) = lg_inv_ref.write() {
                                        *inv = inv_map;
                                    }
                                }
                                if let Some(arr) = obj.get("_engine_objectives").and_then(|v| v.as_array()) {
                                    if let Ok(mut objs) = lg_obj_ref.write() {
                                        objs.clear();
                                        for item in arr {
                                            if let (Some(id), Some(title)) = (item.get("id").and_then(|x| x.as_str()), item.get("title").and_then(|x| x.as_str())) {
                                                let completed = item.get("completed").and_then(|x| x.as_bool()).unwrap_or(false);
                                                objs.push(ObjectiveItem { id: id.to_string(), title: title.to_string(), completed });
                                            }
                                        }
                                    }
                                }
                            }
                            match json_to_lua(lua, &json_val) {
                                Ok(lua_val) => Ok(lua_val),
                                Err(e) => {
                                    eprintln!("[LoadGame] Failed to convert JSON to Lua for '{}': {}", clean_slot, e);
                                    Ok(mlua::Value::Nil)
                                }
                            }
                        }
                        Err(e) => {
                            eprintln!("[LoadGame] Corrupt save file '{}': {}", save_file.display(), e);
                            Ok(mlua::Value::Nil)
                        }
                    },
                    Err(e) => {
                        eprintln!("[LoadGame] Error reading save file '{}': {}", save_file.display(), e);
                        Ok(mlua::Value::Nil)
                    }
                }
            })
            .map_err(|e| format!("Failed to register load_game: {}", e))?;
        lua.globals().set("load_game", load_game).map_err(|e| e.to_string())?;

        // 76. delete_save(slot_name) -> bool
        let delete_save = lua
            .create_function(move |_, slot_name: String| {
                let Some(clean_slot) = sanitize_save_slot_name(&slot_name) else {
                    eprintln!("[DeleteSave] Warning: invalid or unsafe slot name '{}'", slot_name);
                    return Ok(false);
                };
                let save_file = get_saves_dir().join(format!("{}.json", clean_slot));
                if save_file.is_file() {
                    match std::fs::remove_file(&save_file) {
                        Ok(_) => Ok(true),
                        Err(e) => {
                            eprintln!("[DeleteSave] Failed to remove save file '{}': {}", save_file.display(), e);
                            Ok(false)
                        }
                    }
                } else {
                    Ok(false)
                }
            })
            .map_err(|e| format!("Failed to register delete_save: {}", e))?;
        lua.globals().set("delete_save", delete_save).map_err(|e| e.to_string())?;

        // 77. list_saves() -> table
        let list_saves = lua
            .create_function(move |lua, ()| {
                let tbl = lua.create_table()?;
                let saves_dir = get_saves_dir();
                if saves_dir.is_dir() {
                    if let Ok(entries) = std::fs::read_dir(&saves_dir) {
                        let mut names = Vec::new();
                        for entry in entries.flatten() {
                            let path = entry.path();
                            if path.is_file() && path.extension().map_or(false, |ext| ext == "json") {
                                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                                    names.push(stem.to_string());
                                }
                            }
                        }
                        names.sort();
                        for (idx, name) in names.into_iter().enumerate() {
                            tbl.set(idx + 1, name)?;
                        }
                    }
                }
                Ok(tbl)
            })
            .map_err(|e| format!("Failed to register list_saves: {}", e))?;
        lua.globals().set("list_saves", list_saves).map_err(|e| e.to_string())?;

        // 78. create_render_target(id, width, height)
        let rtt_targets_ref = ctx.pending_rtt_targets.clone();
        let create_render_target = lua
            .create_function(move |_, (id, width, height): (String, u32, u32)| {
                if let Ok(mut list) = rtt_targets_ref.lock() {
                    list.push((id, width.max(1), height.max(1)));
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register create_render_target: {}", e))?;
        lua.globals().set("create_render_target", create_render_target).map_err(|e| e.to_string())?;

        // 79. attach_camera_rtt(entity_id, target_id, [fov], [update_hz])
        let rtt_cams_ref = ctx.pending_rtt_cameras.clone();
        let attach_camera_rtt = lua
            .create_function(move |_, (entity_id, target_id, fov, update_hz): (String, String, Option<f32>, Option<f32>)| {
                if let Ok(mut list) = rtt_cams_ref.lock() {
                    list.push((entity_id, target_id, fov.unwrap_or(60.0), update_hz.unwrap_or(30.0)));
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register attach_camera_rtt: {}", e))?;
        lua.globals().set("attach_camera_rtt", attach_camera_rtt).map_err(|e| e.to_string())?;

        // 80. set_material_rtt(entity_id, target_id, [as_emissive])
        let rtt_mats_ref = ctx.pending_rtt_materials.clone();
        let set_material_rtt = lua
            .create_function(move |_, (entity_id, target_id, as_emissive): (String, String, Option<bool>)| {
                if let Ok(mut list) = rtt_mats_ref.lock() {
                    list.push((entity_id, target_id, as_emissive.unwrap_or(false)));
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_material_rtt: {}", e))?;
        lua.globals().set("set_material_rtt", set_material_rtt).map_err(|e| e.to_string())?;

        // 80b. set_rtt_frozen(target_id, frozen)
        let rtt_frozen_ref = ctx.pending_rtt_frozen.clone();
        let set_rtt_frozen = lua
            .create_function(move |_, (target_id, frozen): (String, bool)| {
                if let Ok(mut q) = rtt_frozen_ref.lock() {
                    q.push((target_id, frozen));
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register set_rtt_frozen: {}", e))?;
        lua.globals().set("set_rtt_frozen", set_rtt_frozen).map_err(|e| e.to_string())?;

        // 81. ui_remove(id) & ui_set_visible(id, visible)
        let ui_rem_elems = ctx.game_ui_elements.clone();
        let ui_rem_hidden = ctx.hidden_ui_ids.clone();
        let ui_remove = lua
            .create_function(move |_, id: String| {
                if let Ok(mut elems) = ui_rem_elems.write() {
                    elems.retain(|el| el.id() != id);
                }
                if let Ok(mut h) = ui_rem_hidden.write() {
                    h.remove(&id);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register ui_remove: {}", e))?;
        lua.globals().set("ui_remove", ui_remove).map_err(|e| e.to_string())?;

        let ui_vis_hidden = ctx.hidden_ui_ids.clone();
        let ui_set_visible = lua
            .create_function(move |_, (id, visible): (String, bool)| {
                if let Ok(mut h) = ui_vis_hidden.write() {
                    if visible { h.remove(&id); } else { h.insert(id); }
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register ui_set_visible: {}", e))?;
        lua.globals().set("ui_set_visible", ui_set_visible).map_err(|e| e.to_string())?;

        // 82. is_pointer_over_ui(), get_mouse_button_down(btn), get_mouse_button_just_pressed(btn)
        let over_ui_ref = ctx.pointer_over_ui.clone();
        let is_pointer_over_ui = lua
            .create_function(move |_, ()| Ok(over_ui_ref.load(std::sync::atomic::Ordering::SeqCst)))
            .map_err(|e| format!("Failed to register is_pointer_over_ui: {}", e))?;
        lua.globals().set("is_pointer_over_ui", is_pointer_over_ui).map_err(|e| e.to_string())?;

        let parse_btn = |v: mlua::Value| -> usize {
            match v {
                mlua::Value::Integer(i) => (i.clamp(0, 2)) as usize,
                mlua::Value::Number(n) => (n.clamp(0.0, 2.0)) as usize,
                mlua::Value::String(s) => match s.to_str().map(|b| b.to_lowercase()).unwrap_or_default().as_str() {
                    "right" | "1" => 1,
                    "middle" | "2" => 2,
                    _ => 0,
                },
                _ => 0,
            }
        };
        let mb_down_ref = ctx.mouse_info.clone();
        let get_mouse_button_down = lua
            .create_function(move |_, btn: mlua::Value| {
                let idx = parse_btn(btn);
                Ok(mb_down_ref.read().map(|m| m.buttons_down[idx]).unwrap_or(false))
            })
            .map_err(|e| format!("Failed to register get_mouse_button_down: {}", e))?;
        lua.globals().set("get_mouse_button_down", get_mouse_button_down).map_err(|e| e.to_string())?;

        let mb_jp_ref = ctx.mouse_info.clone();
        let get_mouse_button_just_pressed = lua
            .create_function(move |_, btn: mlua::Value| {
                let idx = parse_btn(btn);
                Ok(mb_jp_ref.read().map(|m| m.buttons_just_pressed[idx]).unwrap_or(false))
            })
            .map_err(|e| format!("Failed to register get_mouse_button_just_pressed: {}", e))?;
        lua.globals().set("get_mouse_button_just_pressed", get_mouse_button_just_pressed).map_err(|e| e.to_string())?;

        // 81. ui_draw_rtt(target_id, x, y, width, height)
        let ui_rtt_ref = ctx.game_ui_elements.clone();
        let ui_draw_rtt = lua
            .create_function(move |_, (target_id, x, y, w, h): (String, f32, f32, f32, f32)| {
                let elem_id = format!("rtt_{}", target_id);
                if let Ok(mut list) = ui_rtt_ref.write() {
                    list.retain(|e| match e {
                        crate::game_ui::UiElement::RttView { id, .. } => id != &elem_id,
                        _ => true,
                    });
                    list.push(crate::game_ui::UiElement::RttView {
                        id: elem_id,
                        target_id,
                        x,
                        y,
                        width: w,
                        height: h,
                    });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register ui_draw_rtt: {}", e))?;
        lua.globals().set("ui_draw_rtt", ui_draw_rtt).map_err(|e| e.to_string())?;

        // 82. net_host(port) -> bool
        let net_cmd_host = ctx.pending_net_commands.clone();
        let net_host = lua
            .create_function(move |_, port: Option<u16>| {
                if let Ok(mut cmds) = net_cmd_host.lock() {
                    cmds.push(NetCommand::Host { port: port.unwrap_or(5000) });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register net_host: {}", e))?;
        lua.globals().set("net_host", net_host).map_err(|e| e.to_string())?;

        // 83. net_connect(ip_port) -> bool
        let net_cmd_conn = ctx.pending_net_commands.clone();
        let net_connect = lua
            .create_function(move |_, addr: String| {
                if let Ok(mut cmds) = net_cmd_conn.lock() {
                    cmds.push(NetCommand::Connect { addr });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register net_connect: {}", e))?;
        lua.globals().set("net_connect", net_connect).map_err(|e| e.to_string())?;

        // 84. net_disconnect() -> bool
        let net_cmd_disc = ctx.pending_net_commands.clone();
        let net_disconnect = lua
            .create_function(move |_, ()| {
                if let Ok(mut cmds) = net_cmd_disc.lock() {
                    cmds.push(NetCommand::Disconnect);
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register net_disconnect: {}", e))?;
        lua.globals().set("net_disconnect", net_disconnect).map_err(|e| e.to_string())?;

        // 85. net_is_server() -> bool
        let net_state_srv = ctx.net_state.clone();
        let net_is_server = lua
            .create_function(move |_, ()| {
                let is_srv = net_state_srv.read().map(|s| s.is_server).unwrap_or(false);
                Ok(is_srv)
            })
            .map_err(|e| format!("Failed to register net_is_server: {}", e))?;
        lua.globals().set("net_is_server", net_is_server).map_err(|e| e.to_string())?;

        // 86. net_is_client() -> bool
        let net_state_cli = ctx.net_state.clone();
        let net_is_client = lua
            .create_function(move |_, ()| {
                let is_cli = net_state_cli.read().map(|s| s.is_client).unwrap_or(false);
                Ok(is_cli)
            })
            .map_err(|e| format!("Failed to register net_is_client: {}", e))?;
        lua.globals().set("net_is_client", net_is_client).map_err(|e| e.to_string())?;

        // 87. net_client_id() -> u64
        let net_state_cid = ctx.net_state.clone();
        let net_client_id = lua
            .create_function(move |_, ()| {
                let cid = net_state_cid.read().map(|s| s.client_id).unwrap_or(0);
                Ok(cid)
            })
            .map_err(|e| format!("Failed to register net_client_id: {}", e))?;
        lua.globals().set("net_client_id", net_client_id).map_err(|e| e.to_string())?;

        // 88. net_send(channel, message) -> bool
        let net_cmd_send = ctx.pending_net_commands.clone();
        let net_send = lua
            .create_function(move |_, (channel, val): (u8, mlua::Value)| {
                let bytes = match &val {
                    mlua::Value::String(s) => s.as_bytes().to_vec(),
                    mlua::Value::Table(_) => {
                        let json = lua_to_json(&val);
                        serde_json::to_string(&json).unwrap_or_default().into_bytes()
                    }
                    _ => format!("{:?}", val).into_bytes(),
                };
                if let Ok(mut cmds) = net_cmd_send.lock() {
                    cmds.push(NetCommand::Send { channel, message: bytes });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register net_send: {}", e))?;
        lua.globals().set("net_send", net_send).map_err(|e| e.to_string())?;

        // 89. net_broadcast(channel, message) -> bool
        let net_cmd_bcast = ctx.pending_net_commands.clone();
        let net_broadcast = lua
            .create_function(move |_, (channel, val): (u8, mlua::Value)| {
                let bytes = match &val {
                    mlua::Value::String(s) => s.as_bytes().to_vec(),
                    mlua::Value::Table(_) => {
                        let json = lua_to_json(&val);
                        serde_json::to_string(&json).unwrap_or_default().into_bytes()
                    }
                    _ => format!("{:?}", val).into_bytes(),
                };
                if let Ok(mut cmds) = net_cmd_bcast.lock() {
                    cmds.push(NetCommand::Broadcast { channel, message: bytes });
                }
                Ok(true)
            })
            .map_err(|e| format!("Failed to register net_broadcast: {}", e))?;
        lua.globals().set("net_broadcast", net_broadcast).map_err(|e| e.to_string())?;


        // Execute the script chunk to define on_update, on_collision, and globals
        lua.load(code)
            .exec()
            .map_err(|e| format!("Lua syntax/runtime error in '{}': {}", self.path, e))?;

        self.lua = Some(Arc::new(Mutex::new(lua)));
        self.last_error = None;
        self.has_error = false;
        Ok(())
    }

    pub fn run_repl_snippet(ctx: LuaEngineContext, code: &str) -> Result<(), String> {
        let mut comp = ScriptComponent::new("<repl>".to_string());
        comp.init_from_source(ctx, code)
    }

    pub fn on_collision(&self, self_id: &str, other_id: &str, normal: [f32; 3]) -> Result<(), String> {
        if self.has_error {
            return Ok(());
        }

        if let Some(lua_arc) = &self.lua {
            let lua = lua_arc.lock().map_err(|e| e.to_string())?;
            let on_col_fn: mlua::Result<mlua::Function> = lua.globals().get("on_collision");
            if let Ok(func) = on_col_fn {
                let entity_tbl = lua.create_table().map_err(|e| e.to_string())?;
                entity_tbl.set("id", self_id).map_err(|e| e.to_string())?;
                func.call::<()>((entity_tbl, other_id, normal[0], normal[1], normal[2]))
                    .map_err(|e| format!("Lua on_collision error on '{}': {}", self_id, e))?;
            }
        }
        Ok(())
    }

    pub fn on_trigger_enter(&self, self_id: &str, other_id: &str) -> Result<(), String> {
        if self.has_error {
            return Ok(());
        }

        if let Some(lua_arc) = &self.lua {
            let lua = lua_arc.lock().map_err(|e| e.to_string())?;
            let on_trigger_fn: mlua::Result<mlua::Function> = lua.globals().get("on_trigger_enter");
            if let Ok(func) = on_trigger_fn {
                let entity_tbl = lua.create_table().map_err(|e| e.to_string())?;
                entity_tbl.set("id", self_id).map_err(|e| e.to_string())?;
                func.call::<()>((other_id, entity_tbl))
                    .map_err(|e| format!("Lua on_trigger_enter error on '{}': {}", self_id, e))?;
            }
        }
        Ok(())
    }

    pub fn on_trigger_exit(&self, self_id: &str, other_id: &str) -> Result<(), String> {
        if self.has_error {
            return Ok(());
        }

        if let Some(lua_arc) = &self.lua {
            let lua = lua_arc.lock().map_err(|e| e.to_string())?;
            let on_trigger_fn: mlua::Result<mlua::Function> = lua.globals().get("on_trigger_exit");
            if let Ok(func) = on_trigger_fn {
                let entity_tbl = lua.create_table().map_err(|e| e.to_string())?;
                entity_tbl.set("id", self_id).map_err(|e| e.to_string())?;
                func.call::<()>((other_id, entity_tbl))
                    .map_err(|e| format!("Lua on_trigger_exit error on '{}': {}", self_id, e))?;
            }
        }
        Ok(())
    }

    pub fn update(&mut self, transform: &mut Transform, dt: f32) -> Result<(), String> {
        if self.has_error {
            return Ok(());
        }

        if let Some(lua_arc) = &self.lua {
            let lua = lua_arc.lock().map_err(|e| e.to_string())?;
            let on_update_fn: mlua::Result<mlua::Function> = lua.globals().get("on_update");
            match on_update_fn {
                Ok(func) => {
                    let entity_table = lua
                        .create_table()
                        .map_err(|e| format!("Error creating Lua entity table: {}", e))?;

                    entity_table
                        .set("x", transform.position.x)
                        .map_err(|e| e.to_string())?;
                    entity_table
                        .set("y", transform.position.y)
                        .map_err(|e| e.to_string())?;
                    entity_table
                        .set("z", transform.position.z)
                        .map_err(|e| e.to_string())?;
                    entity_table
                        .set("rx", transform.rotation.x)
                        .map_err(|e| e.to_string())?;
                    entity_table
                        .set("ry", transform.rotation.y)
                        .map_err(|e| e.to_string())?;
                    entity_table
                        .set("rz", transform.rotation.z)
                        .map_err(|e| e.to_string())?;
                    entity_table
                        .set("sx", transform.scale.x)
                        .map_err(|e| e.to_string())?;
                    entity_table
                        .set("sy", transform.scale.y)
                        .map_err(|e| e.to_string())?;
                    entity_table
                        .set("sz", transform.scale.z)
                        .map_err(|e| e.to_string())?;

                    let forces_ref = self.pending_forces.clone();
                    let entity_apply_force = lua
                        .create_function(move |_, (fx, fy, fz): (f32, f32, f32)| {
                            if let Ok(mut forces) = forces_ref.lock() {
                                forces.push(Vec3::new(fx, fy, fz));
                            }
                            Ok(())
                        })
                        .map_err(|e| e.to_string())?;
                    entity_table
                        .set("apply_force", entity_apply_force)
                        .map_err(|e| e.to_string())?;

                    let impulses_ref = self.pending_impulses.clone();
                    let entity_apply_impulse = lua
                        .create_function(move |_, (ix, iy, iz): (f32, f32, f32)| {
                            if let Ok(mut impulses) = impulses_ref.lock() {
                                impulses.push(Vec3::new(ix, iy, iz));
                            }
                            Ok(())
                        })
                        .map_err(|e| e.to_string())?;
                    entity_table
                        .set("apply_impulse", entity_apply_impulse)
                        .map_err(|e| e.to_string())?;

                    let call_res: mlua::Result<()> = func.call((entity_table.clone(), dt));
                    match call_res {
                        Ok(()) => {
                            if let Ok(x) = entity_table.get("x") {
                                transform.position.x = x;
                            }
                            if let Ok(y) = entity_table.get("y") {
                                transform.position.y = y;
                            }
                            if let Ok(z) = entity_table.get("z") {
                                transform.position.z = z;
                            }
                            if let Ok(rx) = entity_table.get("rx") {
                                transform.rotation.x = rx;
                            }
                            if let Ok(ry) = entity_table.get("ry") {
                                transform.rotation.y = ry;
                            }
                            if let Ok(rz) = entity_table.get("rz") {
                                transform.rotation.z = rz;
                            }
                            if let Ok(sx) = entity_table.get("sx") {
                                transform.scale.x = sx;
                            }
                            if let Ok(sy) = entity_table.get("sy") {
                                transform.scale.y = sy;
                            }
                            if let Ok(sz) = entity_table.get("sz") {
                                transform.scale.z = sz;
                            }
                            Ok(())
                        }
                        Err(e) => {
                            let err_msg = format!("Lua runtime error in '{}': {}", self.path, e);
                            self.last_error = Some(err_msg.clone());
                            self.has_error = true;
                            Err(err_msg)
                        }
                    }
                }
                Err(_) => Ok(()),
            }
        } else {
            Ok(())
        }
    }
}

pub fn dispatch_net_callbacks(
    world: &mut hecs::World,
    connect_events: &[(u64, bool)],
    incoming_messages: &[(Option<u64>, u8, Vec<u8>)],
    logs: &mut Vec<String>,
) {
    if connect_events.is_empty() && incoming_messages.is_empty() {
        return;
    }

    for (_meta, script) in world.query_mut::<(&crate::ecs::EntityMeta, &mut ScriptComponent)>() {
        if let Some(lua_arc) = &script.lua {
            if let Ok(lua) = lua_arc.lock() {
                for &(cid, is_conn) in connect_events {
                    if is_conn {
                        if let Ok(func) = lua.globals().get::<mlua::Function>("on_net_connect") {
                            if let Err(e) = func.call::<()>(cid) {
                                logs.push(format!("on_net_connect error: {}", e));
                            }
                        }
                    } else {
                        if let Ok(func) = lua.globals().get::<mlua::Function>("on_net_disconnect") {
                            if let Err(e) = func.call::<()>(cid) {
                                logs.push(format!("on_net_disconnect error: {}", e));
                            }
                        }
                    }
                }

                for (from_client, channel, bytes) in incoming_messages {
                    if let Ok(func) = lua.globals().get::<mlua::Function>("on_net_message") {
                        let msg_str = String::from_utf8_lossy(bytes).to_string();
                        let sender_val = from_client.unwrap_or(0);
                        if let Err(e) = func.call::<()>((sender_val, *channel, msg_str)) {
                            logs.push(format!("on_net_message error: {}", e));
                        }
                    }
                }
            }
        }
    }
}

pub fn process_timers_and_events(
    world: &mut hecs::World,
    ctx: &LuaEngineContext,
    dt: f32,
    logs: &mut Vec<String>,
) {
    // 1. Process Timers
    let triggered_callbacks = {
        let mut triggered = Vec::new();
        if let Ok(mut list) = ctx.timers.lock() {
            let mut kept = Vec::new();
            for mut timer in list.drain(..) {
                timer.remaining -= dt;
                if timer.remaining <= 0.0 {
                    triggered.push(timer.callback.clone());
                    if let Some(interval) = timer.interval {
                        timer.remaining = interval;
                        kept.push(timer);
                    }
                } else {
                    kept.push(timer);
                }
            }
            *list = kept;
        }
        triggered
    };

    for cb in triggered_callbacks {
        for (_meta, script) in world.query_mut::<(&crate::ecs::EntityMeta, &mut ScriptComponent)>() {
            if let Some(lua_arc) = &script.lua {
                if let Ok(lua) = lua_arc.lock() {
                    if let Ok(func) = lua.globals().get::<mlua::Function>(cb.as_str()) {
                        if let Err(e) = func.call::<()>(()) {
                            logs.push(format!("Timer callback error in '{}': {}", cb, e));
                        }
                    }
                }
            }
        }
    }

    // 2. Process Events
    let events = {
        if let Ok(mut list) = ctx.pending_events.lock() {
            std::mem::take(&mut *list)
        } else {
            Vec::new()
        }
    };

    if !events.is_empty() {
        let listeners_snapshot = if let Ok(l) = ctx.event_listeners.read() {
            l.clone()
        } else {
            HashMap::new()
        };

        for (event_name, payload) in events {
            if let Some(callbacks) = listeners_snapshot.get(&event_name) {
                for cb in callbacks {
                    for (_meta, script) in world.query_mut::<(&crate::ecs::EntityMeta, &mut ScriptComponent)>() {
                        if let Some(lua_arc) = &script.lua {
                            if let Ok(lua) = lua_arc.lock() {
                                if let Ok(func) = lua.globals().get::<mlua::Function>(cb.as_str()) {
                                    let lua_payload = json_to_lua(&lua, &payload).unwrap_or(mlua::Value::Nil);
                                    if let Err(e) = func.call::<()>(lua_payload) {
                                        logs.push(format!("Event callback error on '{}' (listener '{}'): {}", event_name, cb, e));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lua_json_roundtrip() {
        let lua = mlua::Lua::new();
        let val: mlua::Value = lua.load("return { score = 100, player = 'Hero', active = true }").eval().unwrap();
        let json = lua_to_json(&val);
        assert_eq!(json["score"], 100);
        assert_eq!(json["player"], "Hero");
        assert_eq!(json["active"], true);

        let lua_back = json_to_lua(&lua, &json).unwrap();
        if let mlua::Value::Table(tbl) = lua_back {
            let score: i64 = tbl.get("score").unwrap();
            let player: String = tbl.get("player").unwrap();
            let active: bool = tbl.get("active").unwrap();
            assert_eq!(score, 100);
            assert_eq!(player, "Hero");
            assert!(active);
        } else {
            panic!("Expected Lua table");
        }
    }

    #[test]
    fn test_cosmos_script_compilation() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);
        let mut comp = ScriptComponent::new("assets/scripts/cosmos_game.lua".to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Failed to compile cosmos_game.lua: {:?}", res.err());

        // Test one update frame: verify entity transforms, declarative UI elements, and animation presets
        let mut transform = Transform::from_xyz(0.0, 0.0, 0.0);
        let update_res = comp.update(&mut transform, 0.016);
        assert!(update_res.is_ok(), "Failed to run on_update in cosmos_game.lua: {:?}", update_res.err());

        let ui_len = ctx.game_ui_elements.read().unwrap().len();
        assert!(ui_len >= 8, "Expected at least 8 declarative UI elements in cosmos_game, got {}", ui_len);

        let anims_len = ctx.pending_anims.lock().unwrap().len();
        assert!(anims_len >= 3, "Expected at least 3 animation presets triggered in cosmos_game, got {}", anims_len);
    }

    #[test]
    fn test_showcase_v11_script_compilation() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);
        let mut comp = ScriptComponent::new("assets/scripts/showcase_v11.lua".to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Failed to compile showcase_v11.lua: {:?}", res.err());
        assert_eq!(ctx.game_ui_elements.read().unwrap().len(), 10);
    }

    #[test]
    fn test_showcase_v12_script_compilation() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);
        let mut comp = ScriptComponent::new("assets/scripts/showcase_v12.lua".to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Failed to compile showcase_v12.lua: {:?}", res.err());
        assert_eq!(ctx.game_ui_elements.read().unwrap().len(), 14);
        assert_eq!(ctx.timers.lock().unwrap().len(), 1);
        assert_eq!(ctx.event_listeners.read().unwrap().len(), 2);
    }

    #[test]
    fn test_raycast_and_tone_and_trigger() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let test_script = r#"
            trigger_called = false
            other_entity_id = ""

            function on_trigger_enter(other_id)
                trigger_called = true
                other_entity_id = other_id
                play_tone(440, 880, "sine", 0.05, 0.5)
            end

            function on_update(entity, dt)
                local hit = raycast(0, 5, 0, 0, -1, 0, 10)
                assert(hit.hit == false)
            end
        "#;

        let script_path = "assets/scripts/test_trigger.lua";
        std::fs::write(script_path, test_script).unwrap();

        let mut comp = ScriptComponent::new(script_path.to_string());
        let res = comp.init_or_reload(ctx);
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        let mut transform = Transform::from_xyz(0.0, 0.0, 0.0);
        let res_update = comp.update(&mut transform, 0.016);
        assert!(res_update.is_ok(), "Update failed: {:?}", res_update.err());

        let res_trigger = comp.on_trigger_enter("sensor_zone", "player");
        assert!(res_trigger.is_ok(), "Trigger failed: {:?}", res_trigger.err());

        let _ = std::fs::remove_file(script_path);
    }

    #[test]
    fn test_declarative_ui_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let test_script = r#"
            ui_clear()
            ui_panel("hud_panel", "top_left", 20, 20, 240, 100, 0.1, 0.1, 0.15, 0.9)
            ui_bar("hp_bar", "top_left", 30, 30, 220, 24, 0.85, "HP: 85/100", 0.2, 0.8, 0.3)
            ui_label("score_lbl", "top_right", 30, 30, "Score: 9999", 18, 1.0, 0.9, 0.2)
            ui_button("btn_dash", "bottom_center", 0, 50, 140, 36, "DASH (SPACE)", "on_dash_click")

            function on_update(entity, dt)
            end
        "#;

        let script_path = "assets/scripts/test_ui_decl.lua";
        std::fs::write(script_path, test_script).unwrap();

        let mut comp = ScriptComponent::new(script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        let elements = ctx.game_ui_elements.read().unwrap();
        assert_eq!(elements.len(), 4);
        assert_eq!(elements[0].id(), "hud_panel");
        assert_eq!(elements[1].id(), "hp_bar");
        assert_eq!(elements[2].id(), "score_lbl");
        assert_eq!(elements[3].id(), "btn_dash");

        let _ = std::fs::remove_file(script_path);
    }

    #[test]
    fn test_ui_image_and_slot_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let test_script = r#"
            ui_clear()
            ui_image("assets/textures/voxel_atlas.png", 50, 50, 64, 64, {0.0, 0.0, 0.5, 0.5})
            ui_slot(120, 50, 48, "assets/textures/voxel_atlas.png", {0.5, 0.5, 1.0, 1.0}, "64", true, "1")
            ui_slot(175, 50, 48, nil, nil, nil, false, "2")
        "#;

        let script_path = "assets/scripts/test_ui_img_slot.lua";
        std::fs::write(script_path, test_script).unwrap();

        let mut comp = ScriptComponent::new(script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        let elements = ctx.game_ui_elements.read().unwrap();
        assert_eq!(elements.len(), 3);

        match &elements[0] {
            crate::game_ui::UiElement::Image { texture_path, x, y, width, height, uv_rect, .. } => {
                assert_eq!(texture_path, "assets/textures/voxel_atlas.png");
                assert_eq!(*x, 50.0);
                assert_eq!(*y, 50.0);
                assert_eq!(*width, 64.0);
                assert_eq!(*height, 64.0);
                assert_eq!(*uv_rect, [0.0, 0.0, 0.5, 0.5]);
            }
            _ => panic!("Expected UiElement::Image"),
        }

        match &elements[1] {
            crate::game_ui::UiElement::Slot { x, y, size, texture_path, uv_rect, count_text, selected, hotkey_label, .. } => {
                assert_eq!(*x, 120.0);
                assert_eq!(*y, 50.0);
                assert_eq!(*size, 48.0);
                assert_eq!(texture_path.as_deref(), Some("assets/textures/voxel_atlas.png"));
                assert_eq!(*uv_rect, Some([0.5, 0.5, 1.0, 1.0]));
                assert_eq!(count_text.as_deref(), Some("64"));
                assert!(*selected);
                assert_eq!(hotkey_label.as_deref(), Some("1"));
            }
            _ => panic!("Expected UiElement::Slot for elements[1]"),
        }

        match &elements[2] {
            crate::game_ui::UiElement::Slot { x, y, size, texture_path, count_text, selected, hotkey_label, .. } => {
                assert_eq!(*x, 175.0);
                assert_eq!(*y, 50.0);
                assert_eq!(*size, 48.0);
                assert_eq!(texture_path, &None);
                assert_eq!(count_text, &None);
                assert!(!*selected);
                assert_eq!(hotkey_label.as_deref(), Some("2"));
            }
            _ => panic!("Expected UiElement::Slot for elements[2]"),
        }

        let _ = std::fs::remove_file(script_path);
    }

    #[test]
    fn test_viewmodel_lua_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let test_script = r#"
            set_viewmodel("sword", "assets/textures/sword.png", {0.28, -0.20, 0.50}, {0.18, 0.18, 0.18})
            trigger_viewmodel_action("swing", 1.25)
        "#;

        let script_path = "assets/scripts/test_vm_script.lua";
        std::fs::write(script_path, test_script).unwrap();

        let mut comp = ScriptComponent::new(script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        // Check active viewmodel
        {
            let vm = ctx.active_viewmodel.read().unwrap();
            assert!(vm.is_some());
            let def = vm.as_ref().unwrap();
            assert_eq!(def.mesh, "sword");
            assert_eq!(def.texture.as_deref(), Some("assets/textures/sword.png"));
            assert_eq!(def.offset, [0.28, -0.20, 0.50]);
            assert_eq!(def.scale, [0.18, 0.18, 0.18]);
        }

        // Check pending action
        {
            let act = ctx.pending_viewmodel_action.lock().unwrap();
            assert_eq!(*act, Some(("swing".to_string(), 1.25)));
        }

        // Test clear viewmodel from Lua
        let clear_script = r#"
            clear_viewmodel()
        "#;
        std::fs::write(script_path, clear_script).unwrap();
        let mut comp2 = ScriptComponent::new(script_path.to_string());
        let res2 = comp2.init_or_reload(ctx.clone());
        assert!(res2.is_ok());

        {
            let vm = ctx.active_viewmodel.read().unwrap();
            assert!(vm.is_none());
        }

        let _ = std::fs::remove_file(script_path);
    }

    #[test]
    fn test_animation_lua_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let test_script = r#"
            play_anim("boss_leviathan", "rage_mode", false)
            stop_anim("boss_minion")
            play_anim("hero", "run", 0.35, true)
            set_anim_speed("hero", 1.5)
            local is_boss_playing = is_anim_playing("boss_leviathan")
            assert(is_boss_playing == false)

            function on_update(entity, dt)
            end
        "#;

        let script_path = "assets/scripts/test_anim_lua.lua";
        std::fs::write(script_path, test_script).unwrap();

        let mut comp = ScriptComponent::new(script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        let anims = ctx.pending_anims.lock().unwrap();
        assert_eq!(anims.len(), 4);
        match &anims[0] {
            AnimationCommand::Play { entity_id, clip_name, looping, blend_duration } => {
                assert_eq!(entity_id, "boss_leviathan");
                assert_eq!(clip_name, "rage_mode");
                assert_eq!(*looping, false);
                assert_eq!(*blend_duration, 0.0);
            }
            _ => panic!("Expected Play command"),
        }
        match &anims[1] {
            AnimationCommand::Stop { entity_id } => {
                assert_eq!(entity_id, "boss_minion");
            }
            _ => panic!("Expected Stop command"),
        }
        match &anims[2] {
            AnimationCommand::Play { entity_id, clip_name, looping, blend_duration } => {
                assert_eq!(entity_id, "hero");
                assert_eq!(clip_name, "run");
                assert_eq!(*looping, true);
                assert!((*blend_duration - 0.35).abs() < 0.01);
            }
            _ => panic!("Expected Play with blend command"),
        }
        match &anims[3] {
            AnimationCommand::SetSpeed { entity_id, speed } => {
                assert_eq!(entity_id, "hero");
                assert_eq!(*speed, 1.5);
            }
            _ => panic!("Expected SetSpeed command"),
        }

        let _ = std::fs::remove_file(script_path);
    }

    #[test]
    fn test_cinematics_and_preset_anim_lua_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        if let Ok(mut minfo) = ctx.mouse_info.write() {
            minfo.delta = [12.5, -7.0];
        }

        let test_script = r#"
            camera_lerp_to(0, 10, 20, 0, 0, 0, 1.5)
            camera_orbit_target("boss_entity", 15.0, 30.0, 0.8)
            play_preset_anim("player_hero", "hover_idle")

            local delta = get_mouse_delta()
            assert(delta.dx == 12.5)
            assert(delta.dy == -7.0)

            function on_update(entity, dt)
            end
        "#;

        let script_path = "assets/scripts/test_cinematics_lua.lua";
        std::fs::write(script_path, test_script).unwrap();

        let mut comp = ScriptComponent::new(script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        let lerps = ctx.pending_camera_lerps.lock().unwrap();
        assert_eq!(lerps.len(), 1);
        assert_eq!(lerps[0].0, [0.0, 10.0, 20.0]);
        assert_eq!(lerps[0].1, [0.0, 0.0, 0.0]);
        assert_eq!(lerps[0].2, 1.5);

        let orbits = ctx.pending_camera_orbits.lock().unwrap();
        assert_eq!(orbits.len(), 1);
        assert_eq!(orbits[0].0.as_deref(), Some("boss_entity"));
        assert_eq!(orbits[0].1, 15.0);

        let anims = ctx.pending_anims.lock().unwrap();
        assert_eq!(anims.len(), 1);
        match &anims[0] {
            AnimationCommand::PlayPreset { entity_id, preset_name } => {
                assert_eq!(entity_id, "player_hero");
                assert_eq!(preset_name, "hover_idle");
            }
            _ => panic!("Expected PlayPreset command"),
        }

        let _ = std::fs::remove_file(script_path);
    }

    #[test]
    fn test_signals_and_timers() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let test_script_path = "assets/scripts/temp_signal_test.lua";
        let script_code = r#"
            received_health = 0
            timer_ticks = 0
            one_shot_fired = false

            function on_damage_taken(payload)
                if payload and payload.amount then
                    received_health = payload.amount
                end
            end

            function on_tick()
                timer_ticks = timer_ticks + 1
            end

            function on_boom()
                one_shot_fired = true
            end

            on_event("player_damaged", "on_damage_taken")
            t_every = every(0.5, "on_tick")
            t_once = after(1.0, "on_boom")
        "#;
        std::fs::write(test_script_path, script_code).unwrap();

        let mut comp = ScriptComponent::new(test_script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Failed to init test script: {:?}", res.err());

        let mut world = hecs::World::new();
        let e = world.spawn((
            crate::ecs::EntityMeta {
                id: "test_entity".to_string(),
                name: "Test Entity".to_string(),
                parent: None,
            },
            Transform::default(),
            comp,
        ));

        let mut logs = Vec::new();

        // 1. Test Event emission
        {
            let script = world.get::<&ScriptComponent>(e).unwrap();
            let lua_arc = script.lua.as_ref().unwrap();
            let lua = lua_arc.lock().unwrap();
            lua.load(r#"emit_event("player_damaged", { amount = 42 })"#).exec().unwrap();
        }

        process_timers_and_events(&mut world, &ctx, 0.1, &mut logs);

        {
            let script = world.get::<&ScriptComponent>(e).unwrap();
            let lua_arc = script.lua.as_ref().unwrap();
            let lua = lua_arc.lock().unwrap();
            let received: i32 = lua.globals().get("received_health").unwrap();
            assert_eq!(received, 42);
        }

        // 2. Test Timers update
        // Advance 0.5s -> every should trigger once, after not yet
        process_timers_and_events(&mut world, &ctx, 0.5, &mut logs);
        {
            let script = world.get::<&ScriptComponent>(e).unwrap();
            let lua_arc = script.lua.as_ref().unwrap();
            let lua = lua_arc.lock().unwrap();
            let ticks: i32 = lua.globals().get("timer_ticks").unwrap();
            let fired: bool = lua.globals().get("one_shot_fired").unwrap();
            assert_eq!(ticks, 1);
            assert!(!fired);
        }

        // Advance another 0.5s (total 1.0s) -> every should be 2, after should fire
        process_timers_and_events(&mut world, &ctx, 0.5, &mut logs);
        {
            let script = world.get::<&ScriptComponent>(e).unwrap();
            let lua_arc = script.lua.as_ref().unwrap();
            let lua = lua_arc.lock().unwrap();
            let ticks: i32 = lua.globals().get("timer_ticks").unwrap();
            let fired: bool = lua.globals().get("one_shot_fired").unwrap();
            assert_eq!(ticks, 2);
            assert!(fired);
        }

        // Clean up test file
        let _ = std::fs::remove_file(test_script_path);
    }

    #[test]
    fn test_action_input_and_mouse_world_pos() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys.clone(), audio);

        // Position camera looking down from (0, 10, 0) to (0, 0, 0)
        {
            let mut cam = ctx.active_camera.write().unwrap();
            cam.eye = glam::Vec3::new(0.0, 10.0, 0.0001);
            cam.target = glam::Vec3::new(0.0, 0.0, 0.0);
            cam.up = glam::Vec3::Z;
        }

        // Mouse centered on screen 1280x720
        {
            let mut mouse = ctx.mouse_info.write().unwrap();
            mouse.screen_pos = [640.0, 360.0];
            mouse.screen_size = [1280.0, 720.0];
            mouse.buttons_down[0] = true; // Left click
        }

        let test_script_path = "assets/scripts/temp_action_test.lua";
        let script_code = r#"
            is_firing = is_action_down("fire")
            mouse_hit = get_mouse_world_pos(0.0)
            bind_action("boost", "Space")
            has_boost = is_action_down("boost")
        "#;
        std::fs::write(test_script_path, script_code).unwrap();

        let mut comp = ScriptComponent::new(test_script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        if let Some(lua_arc) = &comp.lua {
            let lua = lua_arc.lock().unwrap();
            let is_firing: bool = lua.globals().get("is_firing").unwrap();
            assert!(is_firing, "Expected is_action_down('fire') to be true with Left Click");

            let mouse_hit: mlua::Table = lua.globals().get("mouse_hit").unwrap();
            let hit: bool = mouse_hit.get("hit").unwrap();
            let y: f32 = mouse_hit.get("y").unwrap();
            assert!(hit, "Expected mouse ray to hit horizontal plane");
            assert!((y - 0.0).abs() < 1e-4);

            let has_boost: bool = lua.globals().get("has_boost").unwrap();
            assert!(!has_boost, "Boost should not be active yet");
        }

        let _ = std::fs::remove_file(test_script_path);
    }

    #[test]
    fn test_nav_lua_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let test_script_path = "assets/scripts/temp_nav_test.lua";
        let script_code = r#"
            nav_bake(1.0, 10.0)
            nav_set_blocked(0.0, 0.0, true)
            is_zero_blocked = nav_is_blocked(0.0, 0.0)

            path = find_path(-2.0, 0.0, 2.0, 0.0)
            path_len = 0
            if path then
                path_len = #path
            end
        "#;
        std::fs::write(test_script_path, script_code).unwrap();

        let mut comp = ScriptComponent::new(test_script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        if let Some(lua_arc) = &comp.lua {
            let lua = lua_arc.lock().unwrap();
            let is_blocked: bool = lua.globals().get("is_zero_blocked").unwrap();
            assert!(is_blocked, "Cell at (0, 0) should be blocked");

            let path_len: i32 = lua.globals().get("path_len").unwrap();
            assert!(path_len > 2, "Expected a valid path around the blocked cell");
        }

        let _ = std::fs::remove_file(test_script_path);
    }

    #[test]
    fn test_nav_3d_and_steering_lua_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let test_script_path = "assets/scripts/temp_nav_3d_test.lua";
        let script_code = r#"
            nav_bake(1.0, 10.0)
            -- 3D pathfinding with step budget
            path3d = find_path(-3.0, 0.0, 0.0, 3.0, 0.0, 0.0, 500)
            path3d_count = 0
            if path3d then
                path3d_count = #path3d
                draw_path(path3d, 0.0, 1.0, 0.0, 1.0)
            end

            -- Test steer_towards on a Lua entity table
            npc = { id = "guard_1", x = 0.0, y = 0.0, z = 0.0, ry = 0.0 }
            reached_1 = steer_towards(npc, 5.0, 0.0, 5.0, 2.0, 8.0, 0.1)
            npc_x = npc.x
            npc_z = npc.z
            npc_ry = npc.ry

            -- Test steer_towards arrival
            npc_close = { id = "guard_2", x = 4.95, y = 0.0, z = 4.95, ry = 0.0 }
            reached_2 = steer_towards(npc_close, 5.0, 0.0, 5.0, 2.0, 8.0, 0.1)
        "#;
        std::fs::write(test_script_path, script_code).unwrap();

        let mut comp = ScriptComponent::new(test_script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        if let Some(lua_arc) = &comp.lua {
            let lua = lua_arc.lock().unwrap();
            let count: i32 = lua.globals().get("path3d_count").unwrap();
            assert!(count >= 2, "Expected 3D path with at least 2 waypoints, got {}", count);

            let reached_1: bool = lua.globals().get("reached_1").unwrap();
            assert!(!reached_1, "Expected reached_1 to be false while traveling");
            let npc_x: f32 = lua.globals().get("npc_x").unwrap();
            let npc_z: f32 = lua.globals().get("npc_z").unwrap();
            let npc_ry: f32 = lua.globals().get("npc_ry").unwrap();
            assert!(npc_x > 0.0 && npc_z > 0.0, "Expected NPC to move toward (5, 5)");
            assert!(npc_ry > 0.0, "Expected NPC yaw to rotate toward motion vector");

            let reached_2: bool = lua.globals().get("reached_2").unwrap();
            assert!(reached_2, "Expected reached_2 to be true when within 0.2m");
        }

        // Verify debug lines were created by draw_path
        let lines = ctx.debug_lines.lock().unwrap();
        assert!(!lines.is_empty(), "Expected debug lines created by draw_path");

        let _ = std::fs::remove_file(test_script_path);
    }

    #[test]
    fn test_audio_buses_lua_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio.clone());

        let test_script_path = "assets/scripts/temp_audio_test.lua";
        let script_code = r#"
            initial_master = get_bus_volume("master")
            set_bus_volume("sfx", 0.6)
            new_sfx = get_bus_volume("sfx")
            play_sound_3d("assets/sfx/bounce.wav", 0.0, 0.0, 0.0, 25.0, 1.0, "sfx")
        "#;
        std::fs::write(test_script_path, script_code).unwrap();

        let mut comp = ScriptComponent::new(test_script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        if let Some(lua_arc) = &comp.lua {
            let lua = lua_arc.lock().unwrap();
            let initial_master: f32 = lua.globals().get("initial_master").unwrap();
            let new_sfx: f32 = lua.globals().get("new_sfx").unwrap();
            assert_eq!(initial_master, 1.0);
            assert!((new_sfx - 0.6).abs() < 1e-4);
        }

        assert_eq!(audio.lock().unwrap().get_bus_volume("sfx"), 0.6);

        let _ = std::fs::remove_file(test_script_path);
    }

    #[test]
    fn test_music_forge_lua_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio.clone());

        let test_script_path = "assets/scripts/temp_music_test.lua";
        let script_code = r#"
            p_res = play_music_preset("space_ambient")
            set_music_intensity(0.85)
            b_res = bake_music("menu_chill", "assets/music/temp_test_menu.wav")
            stop_music()
        "#;
        std::fs::write(test_script_path, script_code).unwrap();

        let mut comp = ScriptComponent::new(test_script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        if let Some(lua_arc) = &comp.lua {
            let lua = lua_arc.lock().unwrap();
            let p_res: bool = lua.globals().get("p_res").unwrap();
            let b_res: bool = lua.globals().get("b_res").unwrap();
            assert!(p_res, "Expected play_music_preset to succeed");
            assert!(b_res, "Expected bake_music to succeed");
        }

        let baked_path = std::path::Path::new("assets/music/temp_test_menu.wav");
        assert!(baked_path.exists());
        let _ = std::fs::remove_file(baked_path);
        let _ = std::fs::remove_file(test_script_path);
    }

    #[test]
    fn test_game_feel_and_post_fx_lua_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio.clone());

        let test_script_path = "assets/scripts/temp_game_feel_test.lua";
        let script_code = r#"
            -- Test Time Scale
            set_time_scale(0.5)
            ts = get_time_scale()

            -- Test Hitstop
            hitstop(0.08)

            -- Test Camera Shake with Frequency
            camera_shake(1.5, 0.4, 40.0)

            -- Test Post-FX: Vignette and Chromatic Aberration
            set_vignette(0.75)
            set_chromatic_aberration(0.45)
            pp = get_post_process()
            vig = pp.vignette_intensity
            ca = pp.chromatic_aberration

            -- Test Particle Preset Spawn
            p_res = spawn_particle_preset("explosion", 0.0, 1.0, 0.0, 50)
        "#;
        std::fs::write(test_script_path, script_code).unwrap();

        let mut comp = ScriptComponent::new(test_script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        if let Some(lua_arc) = &comp.lua {
            let lua = lua_arc.lock().unwrap();
            let ts: f32 = lua.globals().get("ts").unwrap();
            assert!((ts - 0.5).abs() < 1e-4);

            let vig: f32 = lua.globals().get("vig").unwrap();
            let ca: f32 = lua.globals().get("ca").unwrap();
            assert!((vig - 0.75).abs() < 1e-4);
            assert!((ca - 0.45).abs() < 1e-4);

            let p_res: bool = lua.globals().get("p_res").unwrap();
            assert!(p_res);
        }

        // Verify atomic values in context
        let current_ts = f32::from_bits(ctx.time_scale.load(std::sync::atomic::Ordering::Relaxed));
        assert!((current_ts - 0.5).abs() < 1e-4);

        let hitstop_val = f32::from_bits(ctx.hitstop_timer.load(std::sync::atomic::Ordering::Relaxed));
        assert!((hitstop_val - 0.08).abs() < 1e-4);

        // Verify camera shake queued with frequency 40.0
        let shakes = ctx.pending_camera_shakes.lock().unwrap();
        assert_eq!(shakes.len(), 1);
        assert_eq!(shakes[0].2, 40.0);

        // Verify post-process settings updated
        let pp_lock = ctx.post_process_settings.read().unwrap();
        assert!((pp_lock.vignette_intensity - 0.75).abs() < 1e-4);
        assert!((pp_lock.chromatic_aberration - 0.45).abs() < 1e-4);

        // Verify vfx command was queued
        let vfx_cmds = ctx.pending_vfx_commands.lock().unwrap();
        assert!(!vfx_cmds.is_empty());

        let _ = std::fs::remove_file(test_script_path);
    }

    #[test]
    fn test_terrain_height_lua_binding() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio.clone());

        // Set active terrain
        let mut recipe = crate::level_forge::TerrainRecipe::default();
        recipe.max_height = 8.0;
        recipe.noise_scale = 0.05;
        let heightmap = recipe.to_heightmap();
        *ctx.active_terrain.write().unwrap() = Some(heightmap.clone());

        let test_script_path = "assets/scripts/temp_terrain_test.lua";
        let script_code = r#"
            h = get_terrain_height(0.0, 0.0)
        "#;
        std::fs::write(test_script_path, script_code).unwrap();

        let mut comp = ScriptComponent::new(test_script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        if let Some(lua_arc) = &comp.lua {
            let lua = lua_arc.lock().unwrap();
            let h: f32 = lua.globals().get("h").unwrap();
            let expected = heightmap.sample_world_height(0.0, 0.0);
            assert!((h - expected).abs() < 1e-4, "Height mismatch: {} vs {}", h, expected);
        }

        let _ = std::fs::remove_file(test_script_path);
    }

    #[test]
    fn test_terrain_scout_script_compilation() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio.clone());

        let mut recipe = crate::level_forge::TerrainRecipe::default();
        recipe.max_height = 14.0;
        recipe.noise_scale = 0.035;
        *ctx.active_terrain.write().unwrap() = Some(recipe.to_heightmap());

        let mut comp = ScriptComponent::new("assets/scripts/terrain_scout.lua".to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        // Test one update step
        let mut transform = crate::ecs::Transform::from_xyz(0.0, 5.0, 0.0);
        let res_step = comp.update(&mut transform, 0.016);
        assert!(res_step.is_ok(), "Update error: {:?}", res_step.err());
        assert!(transform.position.y > 0.0, "Expected hover_y to be above ground, got {}", transform.position.y);
    }

    #[test]
    fn test_lua_rig_api_and_ik_binding() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let test_script_path = "assets/scripts/temp_rig_test.lua";
        let script_code = r#"
            rig_set_look_target("mech_root", 10.0, 2.5, -5.0)
            rig_trigger_recoil("mech_root", 1.5)
            rig_clear_look_target("turret_root")
            ik = solve_ik_2bone(0, 0, 0, 0, 1.2, 0.8, 1.0, 1.0)
            jx = ik.jx
            jy = ik.jy
            jz = ik.jz
        "#;
        std::fs::write(test_script_path, script_code).unwrap();

        let mut comp = ScriptComponent::new(test_script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        // Check commands queued
        let cmds = ctx.pending_rig_commands.lock().unwrap().clone();
        assert_eq!(cmds.len(), 3);
        match &cmds[0] {
            RigCommand::SetLookTarget { entity_id, target } => {
                assert_eq!(entity_id, "mech_root");
                assert_eq!(*target, [10.0, 2.5, -5.0]);
            }
            _ => panic!("Expected SetLookTarget"),
        }
        match &cmds[1] {
            RigCommand::TriggerRecoil { entity_id, strength } => {
                assert_eq!(entity_id, "mech_root");
                assert!((strength - 1.5).abs() < 1e-4);
            }
            _ => panic!("Expected TriggerRecoil"),
        }
        match &cmds[2] {
            RigCommand::ClearLookTarget { entity_id } => {
                assert_eq!(entity_id, "turret_root");
            }
            _ => panic!("Expected ClearLookTarget"),
        }

        // Check IK results in Lua
        if let Some(lua_arc) = &comp.lua {
            let lua = lua_arc.lock().unwrap();
            let jy: f32 = lua.globals().get("jy").unwrap();
            assert!(jy > 0.0, "Expected positive knee/elbow height");
        }

        let _ = std::fs::remove_file(test_script_path);
    }

    #[test]
    fn test_lua_vfx_api_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let test_script_path = "assets/scripts/temp_vfx_test.lua";
        let script_code = r#"
            spawn_vfx("explosion", 5.0, 1.0, -2.0)
            attach_vfx("torch_1", "fire")
            stop_vfx("portal_1")
        "#;
        std::fs::write(test_script_path, script_code).unwrap();

        let mut comp = ScriptComponent::new(test_script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_ok(), "Init failed: {:?}", res.err());

        let cmds = ctx.pending_vfx_commands.lock().unwrap().clone();
        assert_eq!(cmds.len(), 3);
        match &cmds[0] {
            VfxCommand::Spawn { recipe_or_preset, position } => {
                assert_eq!(recipe_or_preset, "explosion");
                assert_eq!(*position, [5.0, 1.0, -2.0]);
            }
            _ => panic!("Expected VfxCommand::Spawn"),
        }
        match &cmds[1] {
            VfxCommand::Attach { entity_id, recipe_or_preset } => {
                assert_eq!(entity_id, "torch_1");
                assert_eq!(recipe_or_preset, "fire");
            }
            _ => panic!("Expected VfxCommand::Attach"),
        }
        match &cmds[2] {
            VfxCommand::Stop { entity_id } => {
                assert_eq!(entity_id, "portal_1");
            }
            _ => panic!("Expected VfxCommand::Stop"),
        }

        let _ = std::fs::remove_file(test_script_path);
    }

    #[test]
    fn test_lua_explicit_signature_errors() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let test_script_path = "assets/scripts/temp_sig_err_test.lua";

        // 1. apply_force bad arguments
        std::fs::write(test_script_path, "apply_force(1.0)").unwrap();
        let mut comp = ScriptComponent::new(test_script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("Expected: apply_force(fx, fy, fz)"));

        // 2. set_camera bad arguments
        std::fs::write(test_script_path, "set_camera(1.0, 2.0)").unwrap();
        let mut comp2 = ScriptComponent::new(test_script_path.to_string());
        let res2 = comp2.init_or_reload(ctx.clone());
        assert!(res2.is_err());
        assert!(res2.unwrap_err().contains("Expected: set_camera(x, y, z, tx, ty, tz)"));

        // 3. voxel_set_block bad arguments
        std::fs::write(test_script_path, "voxel_set_block(1, 2)").unwrap();
        let mut comp3 = ScriptComponent::new(test_script_path.to_string());
        let res3 = comp3.init_or_reload(ctx.clone());
        assert!(res3.is_err());
        assert!(res3.unwrap_err().contains("Expected: voxel_set_block(x, y, z, block_id)"));

        let _ = std::fs::remove_file(test_script_path);
    }

    #[test]
    fn test_save_load_game_lua_bindings() {
        // 1. Test path sanitization
        assert_eq!(sanitize_save_slot_name("slot1"), Some("slot1".to_string()));
        assert_eq!(sanitize_save_slot_name("quick_save-01"), Some("quick_save-01".to_string()));
        assert_eq!(sanitize_save_slot_name("../hack"), None);
        assert_eq!(sanitize_save_slot_name("folder/save"), None);
        assert_eq!(sanitize_save_slot_name("folder\\save"), None);
        assert_eq!(sanitize_save_slot_name("with space"), None);
        assert_eq!(sanitize_save_slot_name("slot:1"), None);
        assert_eq!(sanitize_save_slot_name(""), None);
        assert_eq!(sanitize_save_slot_name("   "), None);

        // 2. Test Lua integration
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let test_script = r#"
            local data = {
                hero = "Arthur",
                level = 42,
                alive = true,
                stats = { str = 18, agi = 14 },
                items = {"sword", "potion", "map"}
            }
            local s1 = save_game("test_fase26_slot", data)
            assert(s1 == true, "save_game returned false")

            local saves = list_saves()
            local found = false
            for i = 1, #saves do
                if saves[i] == "test_fase26_slot" then
                    found = true
                end
            end
            assert(found, "list_saves did not contain test_fase26_slot")

            local loaded = load_game("test_fase26_slot")
            assert(loaded ~= nil, "loaded is nil")
            assert(loaded.hero == "Arthur", "hero mismatch")
            assert(loaded.level == 42, "level mismatch")
            assert(loaded.alive == true, "alive mismatch")
            assert(loaded.stats.str == 18, "stats.str mismatch")
            assert(loaded.items[1] == "sword", "items[1] mismatch")

            local evil_save = save_game("../evil_slot", { hack = true })
            assert(evil_save == false, "evil save should be false")
            local evil_load = load_game("../evil_slot")
            assert(evil_load == nil, "evil load should be nil")

            local del1 = delete_save("test_fase26_slot")
            assert(del1 == true, "delete_save should return true")
            local del2 = delete_save("test_fase26_slot")
            assert(del2 == false, "delete_save should return false on second attempt")
        "#;

        let script_path = "assets/scripts/temp_save_load_test.lua";
        std::fs::write(script_path, test_script).unwrap();

        let mut comp = ScriptComponent::new(script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        let _ = std::fs::remove_file(script_path);
        let saves_test_file = get_saves_dir().join("test_fase26_slot.json");
        let _ = std::fs::remove_file(saves_test_file);

        assert!(res.is_ok(), "Lua save/load execution failed: {:?}", res.err());
    }

    #[test]
    fn test_set_pbr_material_lua_binding() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let test_script = r#"
            set_pbr_material("boss_golem", {
                metallic = 0.9,
                roughness = 0.25,
                normal_scale = 1.5,
                emissive_intensity = 3.0,
                normal_map = "assets/textures/golem_norm.png",
                metallic_roughness_map = "assets/textures/golem_mr.png",
                emissive_map = "assets/textures/golem_emit.png"
            })
        "#;
        let script_path = "assets/scripts/temp_pbr_lua_test.lua";
        std::fs::write(script_path, test_script).unwrap();

        let mut comp = ScriptComponent::new(script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        let _ = std::fs::remove_file(script_path);
        assert!(res.is_ok(), "PBR lua execution failed: {:?}", res.err());

        let pending = ctx.pending_pbr_materials.lock().unwrap().clone();
        assert_eq!(pending.len(), 1);
        let update = &pending[0];
        assert_eq!(update.entity_id, "boss_golem");
        assert_eq!(update.metallic, Some(0.9));
        assert_eq!(update.roughness, Some(0.25));
        assert_eq!(update.normal_scale, Some(1.5));
        assert_eq!(update.emissive_intensity, Some(3.0));
        assert_eq!(update.normal_map, Some(Some("assets/textures/golem_norm.png".to_string())));
        assert_eq!(update.metallic_roughness_map, Some(Some("assets/textures/golem_mr.png".to_string())));
        assert_eq!(update.emissive_map, Some(Some("assets/textures/golem_emit.png".to_string())));
    }

    #[test]
    fn test_physics_fase32_lua_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        ctx.grounded_entities.write().unwrap().insert("player".to_string(), true);

        let test_script = r#"
            assert(CollisionLayer.PLAYER ~= nil)
            assert(CollisionLayer.WORLD ~= nil)
            assert(is_grounded("player") == true)
            assert(is_grounded("airborne_enemy") == false)

            move_character("player", 1.0, 0.0, 2.0)
            set_collision_layer("player", CollisionLayer.PLAYER)
            set_collision_mask("player", CollisionLayer.WORLD)

            local sphere_res = overlap_sphere(0, 0, 0, 5.0)
            assert(sphere_res.count == 0)
        "#;
        let script_path = "assets/scripts/temp_physics_lua_test.lua";
        std::fs::write(script_path, test_script).unwrap();

        let mut comp = ScriptComponent::new(script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        let _ = std::fs::remove_file(script_path);
        assert!(res.is_ok(), "Physics lua execution failed: {:?}", res.err());

        let moves = ctx.pending_character_moves.lock().unwrap();
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].0, "player");
        assert_eq!(moves[0].1, [1.0, 0.0, 2.0]);

        let groups = ctx.pending_collision_groups.lock().unwrap();
        assert_eq!(groups.len(), 2);
    }

    #[test]
    fn test_fase33_input_mapping_and_ui_tweens() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys.clone(), audio);

        ctx.game_ui_elements.write().unwrap().push(crate::game_ui::UiElement::Bar {
            id: "hp_bar".to_string(),
            anchor: "top_left".to_string(),
            offset_x: 10.0,
            offset_y: 10.0,
            width: 200.0,
            height: 20.0,
            progress: 1.0,
            label: "HP".to_string(),
            color: [1.0, 0.0, 0.0],
        });

        pressed_keys.write().unwrap().insert("D".to_string());

        let test_script = r#"
            assert(is_action_pressed("MoveRight") == true)
            assert(is_action_down("move_right") == true)
            assert(is_action_pressed("Jump") == false)

            local axis_h = get_axis("Horizontal")
            assert(axis_h == 1.0)

            local q = ease_in_quad(0.5)
            assert(math.abs(q - 0.25) < 0.001)

            local b = bounce_out(1.0)
            assert(math.abs(b - 1.0) < 0.001)

            local ok_tween = tween_ui_property("hp_bar", "progress", 0.3, 1.5, "ease_out_quad")
            assert(ok_tween == true)
        "#;
        let script_path = "assets/scripts/temp_fase33_test.lua";
        std::fs::write(script_path, test_script).unwrap();

        let mut comp = ScriptComponent::new(script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        let _ = std::fs::remove_file(script_path);
        assert!(res.is_ok(), "Fase 33 execution failed: {:?}", res.err());

        let tweens = ctx.pending_ui_tweens.lock().unwrap();
        assert_eq!(tweens.len(), 1);
        assert_eq!(tweens[0].element_id, "hp_bar");
        assert_eq!(tweens[0].property, "progress");
        assert_eq!(tweens[0].start, 1.0);
        assert_eq!(tweens[0].target, 0.3);
        assert_eq!(tweens[0].easing, crate::tweens::Easing::EaseOutQuad);
    }
    #[test]
    fn test_rtt_lua_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let test_script = r#"
            create_render_target("cctv_hallway", 640, 480)
            attach_camera_rtt("cam_ent", "cctv_hallway", 75.0, 15.0)
            set_material_rtt("monitor_ent", "cctv_hallway", true)
            ui_draw_rtt("cctv_hallway", 20.0, 20.0, 320.0, 240.0)
        "#;
        let script_path = "assets/scripts/temp_rtt_test.lua";
        std::fs::write(script_path, test_script).unwrap();

        let mut comp = ScriptComponent::new(script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        let _ = std::fs::remove_file(script_path);
        assert!(res.is_ok(), "RTT lua execution failed: {:?}", res.err());

        let targets = ctx.pending_rtt_targets.lock().unwrap();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0], ("cctv_hallway".to_string(), 640, 480));

        let cams = ctx.pending_rtt_cameras.lock().unwrap();
        assert_eq!(cams.len(), 1);
        assert_eq!(cams[0], ("cam_ent".to_string(), "cctv_hallway".to_string(), 75.0, 15.0));

        let mats = ctx.pending_rtt_materials.lock().unwrap();
        assert_eq!(mats.len(), 1);
        assert_eq!(mats[0], ("monitor_ent".to_string(), "cctv_hallway".to_string(), true));

        let ui_elems = ctx.game_ui_elements.read().unwrap();
        assert_eq!(ui_elems.len(), 1);
        match &ui_elems[0] {
            crate::game_ui::UiElement::RttView { target_id, width, height, .. } => {
                assert_eq!(target_id, "cctv_hallway");
                assert_eq!(*width, 320.0);
                assert_eq!(*height, 240.0);
            }
            _ => panic!("Expected RttView element"),
        }
    }
#[test]
    fn test_network_lua_bindings_and_callbacks() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        if let Ok(mut state) = ctx.net_state.write() {
            state.is_server = true;
            state.client_id = 999;
        }

        let test_script = r#"
            local h = net_host(8080)
            assert(h == true, "net_host failed")

            local c = net_connect("127.0.0.1:8080")
            assert(c == true, "net_connect failed")

            local srv = net_is_server()
            assert(srv == true, "net_is_server should be true")

            local cid = net_client_id()
            assert(cid == 999, "client_id should be 999")

            local s1 = net_send(1, "hello world")
            assert(s1 == true, "net_send string failed")

            local s2 = net_send(2, { type = "chat", msg = "hi" })
            assert(s2 == true, "net_send table failed")

            local b = net_broadcast(0, "all clients")
            assert(b == true, "net_broadcast failed")

            local d = net_disconnect()
            assert(d == true, "net_disconnect failed")

            _G.connected_clients = {}
            _G.received_messages = {}

            function on_net_connect(client_id)
                table.insert(_G.connected_clients, client_id)
            end

            function on_net_message(sender, channel, message)
                table.insert(_G.received_messages, { sender = sender, channel = channel, text = message })
            end
        "#;

        let script_path = "assets/scripts/temp_net_test.lua";
        std::fs::write(script_path, test_script).unwrap();

        let mut comp = ScriptComponent::new(script_path.to_string());
        let res = comp.init_or_reload(ctx.clone());
        let _ = std::fs::remove_file(script_path);
        assert!(res.is_ok(), "Net lua execution failed: {:?}", res.err());

        // Check queued commands
        let cmds = ctx.pending_net_commands.lock().unwrap();
        assert_eq!(cmds.len(), 6);
        match &cmds[0] {
            NetCommand::Host { port } => assert_eq!(*port, 8080),
            _ => panic!("Expected Host command"),
        }
        match &cmds[1] {
            NetCommand::Connect { addr } => assert_eq!(addr, "127.0.0.1:8080"),
            _ => panic!("Expected Connect command"),
        }
        match &cmds[2] {
            NetCommand::Send { channel, message } => {
                assert_eq!(*channel, 1);
                assert_eq!(String::from_utf8_lossy(message), "hello world");
            }
            _ => panic!("Expected Send command"),
        }
        match &cmds[3] {
            NetCommand::Send { channel, message } => {
                assert_eq!(*channel, 2);
                let json_str = String::from_utf8_lossy(message);
                assert!(json_str.contains("chat"));
            }
            _ => panic!("Expected Send table command"),
        }
        match &cmds[4] {
            NetCommand::Broadcast { channel, message } => {
                assert_eq!(*channel, 0);
                assert_eq!(String::from_utf8_lossy(message), "all clients");
            }
            _ => panic!("Expected Broadcast command"),
        }
        match &cmds[5] {
            NetCommand::Disconnect => {},
            _ => panic!("Expected Disconnect command"),
        }
        drop(cmds);

        // Test dispatch_net_callbacks
        let mut world = hecs::World::new();
        let entity = world.spawn((
            crate::ecs::EntityMeta::new("net_node", "net_node"),
            comp,
        ));

        let conn_events = vec![(42u64, true)];
        let incoming = vec![(Some(42u64), 1u8, b"ping payload".to_vec())];
        let mut logs = Vec::new();
        dispatch_net_callbacks(&mut world, &conn_events, &incoming, &mut logs);

        if let Ok(script) = world.get::<&ScriptComponent>(entity) {
            if let Some(lua_arc) = &script.lua {
                let lua = lua_arc.lock().unwrap();
                let clients: mlua::Table = lua.globals().get("connected_clients").unwrap();
                assert_eq!(clients.len().unwrap(), 1);
                let first_cid: u64 = clients.get(1).unwrap();
                assert_eq!(first_cid, 42);

                let msgs: mlua::Table = lua.globals().get("received_messages").unwrap();
                assert_eq!(msgs.len().unwrap(), 1);
                let first_msg: mlua::Table = msgs.get(1).unwrap();
                let txt: String = first_msg.get("text").unwrap();
                assert_eq!(txt, "ping payload");
            }
        }
    }

    #[test]
    fn test_fase43_gameplay_nav_ui_and_rtt_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        ctx.pointer_over_ui.store(true, std::sync::atomic::Ordering::SeqCst);
        {
            let mut m = ctx.mouse_info.write().unwrap();
            m.buttons_down[1] = true;
            m.buttons_just_pressed[0] = true;
        }

        let mut comp = ScriptComponent::new("<test_fase43>".to_string());
        let code = r#"
            over = is_pointer_over_ui()
            rdown = get_mouse_button_down("right")
            ljp = get_mouse_button_just_pressed("left")
            res = move_and_slide("hero", 4.0, 0.0, 0.0, 0.5, 9.8)
            ui_panel("p1", "top_left", 0, 0, 100, 40, 0, 0, 0, 1)
            ui_set_visible("p1", false)
            ui_remove("p1")
            nav_bake(1.0, 10.0, 0.4, 2.5)
            nav_set_rect_blocked(-1.0, -1.0, 1.0, 1.0, true)
            set_rtt_frozen("cam_1", true)
        "#;
        comp.init_from_source(ctx.clone(), code).expect("Fase 43 Lua script failed");
        let lua_arc = comp.lua.unwrap();
        let lua = lua_arc.lock().unwrap();
        assert!(lua.globals().get::<bool>("over").unwrap());
        assert!(lua.globals().get::<bool>("rdown").unwrap());
        assert!(lua.globals().get::<bool>("ljp").unwrap());
        let res_tbl: mlua::Table = lua.globals().get("res").unwrap();
        assert!((res_tbl.get::<f32>("x").unwrap() - 2.0).abs() < 1e-4);
        assert!(ctx.nav_grid.read().unwrap().is_world_blocked(0.0, 0.0));
        assert_eq!(ctx.pending_rtt_frozen.lock().unwrap().as_slice(), &[("cam_1".to_string(), true)]);
    }

    #[test]
    fn test_world_text_and_rig_socket_bindings() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let mut comp = ScriptComponent::new("<test_wt_rig>".to_string());
        let code = r#"
            set_world_text("sign_1", "PANOPTICON", 0.0, 5.0, -3.0, 1.0, 0.9, 0.3, 1.0, 20.0)
            rig_attach_part("guard_1", "head", "helmet_prop", 0.0, 0.15, 0.0)
            rig_detach_part("guard_1", "old_visor")
        "#;
        comp.init_from_source(ctx.clone(), code).expect("WorldText/Rig Lua failed");

        {
            let wt = ctx.world_texts.read().unwrap();
            assert_eq!(wt.get("sign_1").map(|i| i.text.as_str()), Some("PANOPTICON"));
        }
        let cmds = ctx.pending_rig_commands.lock().unwrap();
        assert_eq!(cmds.len(), 2);
    }

    #[test]
    fn test_rtt_fx_prox_audio_shadows_decals_splines_and_objectives() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let mut comp = ScriptComponent::new("<test_all_features>".to_string());
        let code = r#"
            rtt_set_effect("cam_sec", "night_vision", 0.9)
            net_send_proximity_audio(1.0, 2.0, 3.0, 25.0, "beep", 660.0, 0.2, 0.8)
            set_blob_shadow("sh_hero", "hero", 0.7, 0.5, 0.0)
            spawn_decal(0.0, 0.02, 0.0, 0.0, 1.0, 0.0, 0.5, 0.1, 0.1, 0.1, 0.9, 10.0)
            cam_spline_play({{0,2,5}, {3,3,4}, {5,2,0}}, {{0,1,0}, {0,1,0}}, 4.0, true)
            set_interact_prompt("term_1", "E", "Hackear terminal", 2.0, 1.5, -1.0)
            set_objective("obj_1", "Infiltrarse en la torre", false)
            set_objective("obj_1", "Infiltrarse en la torre", true)
        "#;
        comp.init_from_source(ctx.clone(), code).expect("Lua features script failed");

        assert_eq!(
            ctx.rtt_effects.read().unwrap().get("cam_sec"),
            Some(&("night_vision".to_string(), 0.9))
        );
        assert_eq!(ctx.pending_net_proximity_audio.lock().unwrap().len(), 1);
        assert!(ctx.blob_shadows.read().unwrap().contains_key("sh_hero"));
        assert_eq!(ctx.decals.lock().unwrap().len(), 1);
        assert!(ctx.pending_cam_spline.lock().unwrap().is_some());
        assert!(ctx.interact_prompts.read().unwrap().contains_key("term_1"));
        let objs = ctx.objectives.read().unwrap();
        assert_eq!(objs.len(), 1);
        assert!(objs[0].completed);
    }

    #[test]
    fn test_inventory_dialogue_debug_nav_and_atmosphere() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);

        let mut comp = ScriptComponent::new("<test_tools>".to_string());
        let code = r#"
            debug_draw_nav(true)
            inv_add("keycard", 2)
            inv_add("medkit", 1)
            ok_rem = inv_remove("keycard", 1)
            has_kc = inv_has("keycard", 1)
            cnt_kc = inv_count("keycard")
            start_dialogue("Guardia", "Identifícate.", {"Mostrar credencial", "Alejarse"})
            dlg_open = is_dialogue_open()
            atmo_ok = set_atmosphere_preset("panopticon_night")
        "#;
        comp.init_from_source(ctx.clone(), code).expect("Lua tools script failed");

        let lua_arc = comp.lua.unwrap();
        let lua = lua_arc.lock().unwrap();
        assert!(lua.globals().get::<bool>("ok_rem").unwrap());
        assert!(lua.globals().get::<bool>("has_kc").unwrap());
        assert_eq!(lua.globals().get::<u32>("cnt_kc").unwrap(), 1);
        assert!(lua.globals().get::<bool>("dlg_open").unwrap());
        assert!(lua.globals().get::<bool>("atmo_ok").unwrap());
        assert!(ctx.debug_draw_nav.load(std::sync::atomic::Ordering::Relaxed));
        assert!(ctx.pending_environment.lock().unwrap().is_some());
    }

    #[test]
    fn test_health_fov_minimap_can_see_and_unified_save() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = LuaEngineContext::new(pressed_keys, audio);
        {
            let mut poses = ctx.entity_poses.write().unwrap();
            poses.insert("guard".to_string(), ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
            poses.insert("player".to_string(), ([0.0, 0.0, 6.0], [0.0, 0.0, 0.0]));
            poses.insert("behind".to_string(), ([0.0, 0.0, -6.0], [0.0, 0.0, 0.0]));
        }

        let mut comp = ScriptComponent::new("<test_gameplay_pack>".to_string());
        let code = r#"
            cam_set_fov(75.0, 10.0)
            set_max_health("player", 120.0)
            hp_after = damage_entity("player", 35.0, "guard")
            hp_healed = heal_entity("player", 10.0)
            cur_hp, max_hp = get_health("player")
            sees_front = can_see_entity("guard", "player", 90.0, 20.0)
            sees_back = can_see_entity("guard", "behind", 90.0, 20.0)
            ui_minimap("mm_1", -170, 16, 150, 30.0, "player")
            inv_add("passcard", 1)
            set_objective("o1", "Escape", false)
            save_ok = save_game("test_unified_slot", { score = 42 })
            inv_clear()
            clear_objectives()
            loaded = load_game("test_unified_slot")
            has_card_after = inv_has("passcard", 1)
        "#;
        comp.init_from_source(ctx.clone(), code).expect("Gameplay pack Lua failed");

        let lua_arc = comp.lua.unwrap();
        let lua = lua_arc.lock().unwrap();
        assert!((lua.globals().get::<f32>("hp_after").unwrap() - 85.0).abs() < 1e-4);
        assert!((lua.globals().get::<f32>("hp_healed").unwrap() - 95.0).abs() < 1e-4);
        assert!((lua.globals().get::<f32>("cur_hp").unwrap() - 95.0).abs() < 1e-4);
        assert!((lua.globals().get::<f32>("max_hp").unwrap() - 120.0).abs() < 1e-4);
        assert!(lua.globals().get::<bool>("sees_front").unwrap());
        assert!(!lua.globals().get::<bool>("sees_back").unwrap());
        assert!(lua.globals().get::<bool>("save_ok").unwrap());
        assert!(lua.globals().get::<bool>("has_card_after").unwrap());
        assert_eq!(ctx.objectives.read().unwrap().len(), 1);
        let _ = std::fs::remove_file(get_saves_dir().join("test_unified_slot.json"));
    }
}
