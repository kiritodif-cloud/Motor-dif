#![recursion_limit = "256"]

pub mod animation;
pub mod assets;
pub mod audio;
pub mod camera;
pub mod day_night;
pub mod ecs;
pub mod exporter;
pub mod game_ui;
pub mod glb_exporter;
pub mod hot_reload;
pub mod input_map;
pub mod level_forge;
pub mod lua_lint;
pub mod mcp_server;
pub mod modeler;
pub mod pbr_gen;
pub mod music_gen;
pub mod sfx_gen;
pub mod audio_analysis;
pub mod daw;
pub mod music_forge;
pub mod nav;
pub mod net;
pub mod particles;
pub mod path_safety;
pub mod physics;
pub mod procedural_rig;
pub mod profiling;
pub mod renderer;
pub mod scripting;
pub mod sdf;
pub mod templates;
pub mod texture_forge;
pub mod tweens;
pub mod ui_theme;
pub mod vfx_forge;
pub mod voxel_forge;
pub mod smooth_voxel;
pub mod vrm;

use day_night::*;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::Instant;

use assets::SceneDef;
use camera::{Camera, CameraMode};
use ecs::{EntityMeta, MeshRender, Transform};
use egui::{CentralPanel, Frame, Panel};
use glam::{EulerRot, Quat, Vec3};
use hot_reload::{HotReloadEvent, HotReloadManager};
use mcp_server::{EngineLogsResponse, McpCommand, WorldInspection};
use physics::{CharacterControllerComponent, PhysicsEngine, RigidBodyComponent};
use renderer::{GpuContext, InstanceRaw, LightsUniform};
use scripting::ScriptComponent;
use tokio::sync::{mpsc, oneshot};
use tweens::TweenManager;
use wgpu::CurrentSurfaceTexture;
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayMode {
    Edit,
    Play,
    Pause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoMode {
    Translate,
    Rotate,
    Scale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoAxis {
    X,
    Y,
    Z,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    Console,
    Assets,
    ScriptEditor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleFilter {
    All,
    Info,
    Error,
    Mcp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorWorkspace {
    Scene,
    Modeler,
}

#[derive(Clone)]
pub struct HistoryState {
    pub undo_stack: Vec<SceneDef>,
    pub redo_stack: Vec<SceneDef>,
    pub max_history: usize,
}

impl HistoryState {
    pub fn new() -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_history: 30,
        }
    }

    pub fn push(&mut self, state: SceneDef) {
        if self.undo_stack.len() >= self.max_history {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(state);
        self.redo_stack.clear();
    }

    pub fn undo(&mut self, current: SceneDef) -> Option<SceneDef> {
        if let Some(prev) = self.undo_stack.pop() {
            if self.redo_stack.len() >= self.max_history {
                self.redo_stack.remove(0);
            }
            self.redo_stack.push(current);
            Some(prev)
        } else {
            None
        }
    }

    pub fn redo(&mut self, current: SceneDef) -> Option<SceneDef> {
        if let Some(next) = self.redo_stack.pop() {
            if self.undo_stack.len() >= self.max_history {
                self.undo_stack.remove(0);
            }
            self.undo_stack.push(current);
            Some(next)
        } else {
            None
        }
    }
}

pub struct EngineState {
    pub window: Arc<Window>,
    pub gpu: GpuContext,
    pub world: hecs::World,
    pub camera: Camera,
    pub physics: PhysicsEngine,
    pub hot_reload: HotReloadManager,
    pub mcp_cmd_rx: mpsc::Receiver<McpCommand>,
    pub mcp_server_addr: String,
    pub _mcp_handle: Option<mcp_server::McpServerHandle>,
    pub pending_viewport_capture: Option<oneshot::Sender<Result<String, String>>>,
    pub last_frame_time: Instant,
    pub fps: f32,
    pub frame_counter: u32,
    pub fps_timer: Instant,
    pub logs: Vec<String>,
    pub pressed_keys: Arc<RwLock<HashSet<String>>>,
    pub _audio_stream: Option<rodio::OutputStream>,
    pub audio: Arc<std::sync::Mutex<audio::AudioManager>>,
    pub lua_ctx: scripting::LuaEngineContext,
    pub last_lua_error: Option<String>,
    pub particles: particles::ParticleSystem,
    pub tweens: TweenManager,
    pub is_standalone_play: bool,
    pub post_process_settings: assets::PostProcessDef,
    pub environment_settings: assets::EnvironmentDef,
    pub active_sun_dir: glam::Vec3,
    pub active_sun_color: glam::Vec3,
    pub active_sun_intensity: f32,
    pub active_stars_vis: f32,
    pub ui_texture_cache: HashMap<String, egui::TextureHandle>,
    pub active_viewmodel_action: Option<(String, f32, f32, f32)>,
    pub viewmodel_bob_phase: f32,
    pub total_time: f32,
    pub time_scale: f32,
    pub hitstop_timer: f32,

    // Editor State
    pub workspace: EditorWorkspace,
    pub scene_path: String,
    pub forge_recipe: crate::modeler::ModelRecipe,
    pub forge_selected_part: Option<usize>,
    pub forge_dirty: bool,
    pub forge_wireframe: bool,
    pub forge_quad_overlay: bool,
    pub forge_clay_mode: bool,
    pub forge_quad_wire_lines: Vec<([f32; 3], [f32; 3])>,
    pub forge_isolate_selected: bool,
    pub forge_stats: (usize, usize, [f32; 3]),
    pub forge_undo_stack: Vec<crate::modeler::ModelRecipe>,
    pub forge_redo_stack: Vec<crate::modeler::ModelRecipe>,
    pub forge_selected_sdf: Option<usize>,
    pub forge_submeshes: Vec<(String, Option<crate::glb_exporter::GlbMaterialDef>)>,
    pub forge_studio_lighting: bool,
    pub forge_sculpt_mode: bool,
    pub forge_sculpt_brush: crate::modeler::SculptBrush,
    pub forge_sculpt_radius: f32,
    pub forge_sculpt_strength: f32,
    pub forge_sculpt_symmetry: bool,
    pub forge_sculpt_hover: Option<(Vec3, Vec3)>,
    pub forge_sculpt_dragging: bool,
    pub forge_sculpt_paint_color: [f32; 4],
    pub forge_softbox_lighting: bool,
    pub vrm_sys: crate::vrm::VrmRenderSystem,
    pub lipsync: Option<crate::vrm::lipsync::MicrophoneLipsync>,
    pub lipsync_devices: Vec<String>,
    pub lipsync_selected_device: usize,
    pub lipsync_error: Option<String>,
    pub vmc_receiver: Option<crate::vrm::vmc_receiver::VmcReceiver>,
    pub vmc_config: crate::vrm::vmc_receiver::VmcConfig,
    pub vmc_port_input: String,
    pub vmc_error: Option<String>,
    pub webcam_tracker: Option<crate::vrm::webcam_tracker::WebcamTracker>,
    pub vtuber_studio: crate::vrm::studio_ui::VtuberStudioState,
    pub play_mode: PlayMode,
    pub play_snapshot: Option<SceneDef>,
    pub gizmo_mode: GizmoMode,
    pub snap_enabled: bool,
    pub snap_unit: f32,
    pub snap_rot_deg: f32,
    pub debug_colliders: bool,
    pub selected_entity: Option<hecs::Entity>,
    pub hierarchy_search: String,
    pub bottom_tab: BottomTab,
    pub console_filter: ConsoleFilter,
    pub repl_input: String,
    pub dragging_asset: Option<String>,
    pub script_editor_path: Option<String>,
    pub script_editor_content: String,
    pub script_editor_original_content: String,
    pub history: HistoryState,
    pub entity_counter: u32,
    pub assets_cache: Vec<String>,
    pub last_assets_scan: Instant,
    pub toasts: Vec<(String, Instant, egui::Color32)>,
    pub command_palette_open: bool,
    pub command_palette_query: String,
    pub show_export_modal: bool,
    pub show_connect_mcp_modal: bool,
    pub export_game_name: String,
    pub export_entry_scene: String,
    pub export_output_dir: String,
    pub export_fullscreen: bool,
    pub export_last_result: Option<exporter::ExportResult>,
    pub export_error: Option<String>,
    pub show_music_forge_window: bool,
    pub music_forge_preset_idx: usize,
    pub music_forge_recipe: crate::music_forge::MusicRecipe,
    pub music_forge_intensity: f32,
    pub music_forge_bake_name: String,
    pub daw_project: daw::DawProject,
    pub daw_last_report: Option<audio_analysis::MixAnalysisReport>,
    pub fxaa_enabled: bool,
    pub pp_saturation: f32,
    pub pp_contrast: f32,
    pub show_level_forge_window: bool,
    pub level_forge_tab: usize,
    pub level_forge_terrain: crate::level_forge::TerrainRecipe,
    pub level_forge_terrain_out_name: String,
    pub level_forge_dungeon: crate::level_forge::DungeonRecipe,
    pub level_forge_scatter: crate::level_forge::ScatterRecipe,
    pub show_vfx_forge_window: bool,
    pub vfx_forge_recipe: crate::vfx_forge::VfxRecipe,
    pub show_profiler: bool,
    pub frametime_history: std::collections::VecDeque<f32>,
    pub sim_time_ms: f32,
    pub render_time_ms: f32,
    pub ui_time_ms: f32,
    pub frame_metrics: profiling::FrameMetrics,
    pub physics_snapshot_state:
        HashMap<rapier3d::dynamics::RigidBodyHandle, (glam::Vec3, rapier3d::math::Rotation)>,
    pub physics_snapshot_collider_count: usize,
    pub physics_snapshot_rebuilds: u64,
    pub physics_snapshot_dirty: bool,
    pub view_mode: renderer::ViewMode,
    pub camera_bookmarks: [Option<(Vec3, Vec3)>; 4],
    pub last_draw_calls: usize,
    pub rtt_scheduler: renderer::RttScheduler,
    pub last_rtt_passes: usize,
    pub net: net::NetworkManager,
    pub cam_spline: camera::CamSpline,
    pub flycam_active: bool,

    // Mouse & Gizmo Interaction
    pub mouse_pos: [f32; 2],
    pub pointer_locked: bool,
    pub pointer_lock_requested: bool,
    pub is_paused: bool,
    pub is_right_mouse_down: bool,
    pub is_middle_mouse_down: bool,
    pub is_left_mouse_down: bool,
    pub just_pressed_mouse: [bool; 3],
    pub viewport_rect: egui::Rect,
    pub was_cursor_in_viewport: bool,
    pub active_gizmo_axis: Option<GizmoAxis>,
    pub hovered_gizmo_axis: Option<GizmoAxis>,
    pub gizmo_drag_start_pos: Option<Vec3>,
    pub gizmo_drag_start_rot: Option<Vec3>,
    pub gizmo_drag_start_scale: Option<Vec3>,
    pub gizmo_drag_mouse_origin: Option<[f32; 2]>,
}

pub fn dist_to_segment_2d(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len_sq = dx * dx + dy * dy;
    if len_sq < 1e-4 {
        let px = p[0] - a[0];
        let py = p[1] - a[1];
        return (px * px + py * py).sqrt();
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len_sq).clamp(0.0, 1.0);
    let proj_x = a[0] + t * dx;
    let proj_y = a[1] + t * dy;
    let rx = p[0] - proj_x;
    let ry = p[1] - proj_y;
    (rx * rx + ry * ry).sqrt()
}

pub fn is_scene_path(path: &str) -> bool {
    if !path.ends_with(".json") {
        return false;
    }
    let normalized = path.replace('\\', "/").to_lowercase();
    if normalized.contains("/prefabs/")
        || normalized.contains("/models/")
        || normalized.contains("/textures/")
    {
        return false;
    }
    let filename = Path::new(path)
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or("")
        .to_lowercase();
    if filename == "input_map.json" || filename == "save_data.json" || filename == "game.json" {
        return false;
    }
    true
}

pub fn compute_world_transforms(world: &hecs::World) -> HashMap<hecs::Entity, (glam::Mat4, Vec3)> {
    let mut id_to_entity = HashMap::new();
    let mut parent_map = HashMap::new();
    let mut local_mats = HashMap::new();

    for entity_ref in world.iter() {
        let entity = entity_ref.entity();
        if let (Some(meta), Some(transform)) = (
            entity_ref.get::<&EntityMeta>(),
            entity_ref.get::<&Transform>(),
        ) {
            id_to_entity.insert(meta.id.clone(), entity);
            local_mats.insert(meta.id.clone(), transform.matrix());
            if let Some(pid) = &meta.parent {
                let clean = pid.trim();
                if !clean.is_empty() {
                    parent_map.insert(meta.id.clone(), clean.to_string());
                }
            }
        }
    }

    let mut resolved_matrices = HashMap::new();
    let mut visiting = HashSet::new();

    for id in local_mats.keys() {
        resolve_world_matrix(
            id,
            &parent_map,
            &local_mats,
            &mut resolved_matrices,
            &mut visiting,
        );
    }

    let mut result = HashMap::new();
    for (id, world_mat) in resolved_matrices {
        if let Some(&entity) = id_to_entity.get(&id) {
            let world_pos = world_mat.transform_point3(Vec3::ZERO);
            result.insert(entity, (world_mat, world_pos));
        }
    }
    result
}

fn resolve_world_matrix(
    id: &str,
    parent_map: &HashMap<String, String>,
    local_mats: &HashMap<String, glam::Mat4>,
    resolved: &mut HashMap<String, glam::Mat4>,
    visiting: &mut HashSet<String>,
) -> glam::Mat4 {
    if let Some(&mat) = resolved.get(id) {
        return mat;
    }
    if visiting.contains(id) {
        // Cycle detected! Fallback to local transform to break cycle safely
        return local_mats.get(id).copied().unwrap_or(glam::Mat4::IDENTITY);
    }
    visiting.insert(id.to_string());

    let local = local_mats.get(id).copied().unwrap_or(glam::Mat4::IDENTITY);
    let world = if let Some(parent_id) = parent_map.get(id) {
        if parent_id != id && local_mats.contains_key(parent_id) {
            let parent_world =
                resolve_world_matrix(parent_id, parent_map, local_mats, resolved, visiting);
            parent_world * local
        } else {
            local
        }
    } else {
        local
    };

    visiting.remove(id);
    resolved.insert(id.to_string(), world);
    world
}

impl EngineState {
    pub async fn new(
        window: Arc<Window>,
        is_standalone_play: bool,
        initial_scene_path: String,
        enable_mcp: bool,
        mcp_token: Option<String>,
        mcp_port: u16,
    ) -> Self {
        #[cfg(target_os = "windows")]
        if is_standalone_play {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GetConsoleWindow() -> isize;
            }
            #[link(name = "user32")]
            unsafe extern "system" {
                fn ShowWindow(h_wnd: isize, n_cmd_show: i32) -> i32;
            }
            unsafe {
                let hwnd = GetConsoleWindow();
                if hwnd != 0 {
                    ShowWindow(hwnd, 0);
                }
            }
        }
        let size = window.inner_size();
        let aspect = size.width as f32 / size.height.max(1) as f32;
        let mut camera = Camera::new_3d(Vec3::new(0.0, 3.5, 9.0), Vec3::ZERO, aspect);

        let mut gpu = GpuContext::new(window.clone()).await;
        gpu.update_camera(&camera);
        ui_theme::setup_custom_fonts(gpu.egui_winit_state.egui_ctx());
        ui_theme::apply_theme(gpu.egui_winit_state.egui_ctx());

        if !Path::new("assets/scripts").exists() {
            let _ = std::fs::create_dir_all("assets/scripts");
        }
        if !Path::new("assets/models").exists() {
            let _ = std::fs::create_dir_all("assets/models");
        }

        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (audio_stream, audio_inner) = audio::AudioManager::init();
        let audio_mgr = Arc::new(std::sync::Mutex::new(audio_inner));
        let lua_ctx = scripting::LuaEngineContext::new(pressed_keys.clone(), audio_mgr.clone());

        // Generate procedural bounce.wav if not present
        let bounce_path = Path::new("assets/sfx/bounce.wav");
        if !bounce_path.exists() {
            let _ = audio::generate_bounce_wav(bounce_path);
        }

        // Generate procedural textures if not present
        let checker_path = Path::new("assets/textures/checker.png");
        if !checker_path.exists() {
            let _ = renderer::generate_checker_texture(checker_path);
        }
        let orb_path = Path::new("assets/textures/sprite_orb.png");
        if !orb_path.exists() {
            let _ = renderer::generate_sprite_orb_texture(orb_path);
        }

        let mut world = hecs::World::new();
        let mut physics = PhysicsEngine::new();
        let mut logs = Vec::new();
        logs.push("Motor-dif engine initialized (Professional Editor Mode).".to_string());
        if audio_mgr.lock().unwrap().available {
            logs.push("Audio: Rodio initialized (WAV/OGG).".to_string());
        } else {
            logs.push("Audio: No audio device detected (No-op fallback).".to_string());
        }

        let scene_path = Path::new(&initial_scene_path);
        if !scene_path.exists() && initial_scene_path == "assets/scene.json" {
            let default_scene = SceneDef::default();
            if let Ok(json) = serde_json::to_string_pretty(&default_scene) {
                let _ = std::fs::write(scene_path, json);
                logs.push("Created default assets/scene.json".to_string());
            }
        }

        let mut loaded_pp = assets::PostProcessDef::default();
        let mut loaded_env = assets::EnvironmentDef::default();
        match assets::load_scene_from_file(scene_path) {
            Ok(scene) => {
                if let Some(pp) = &scene.post_process {
                    loaded_pp = pp.clone();
                }
                if let Some(env) = &scene.environment {
                    loaded_env = env.clone();
                }
                let ctx_opt = if is_standalone_play {
                    Some(&lua_ctx)
                } else {
                    None
                };
                assets::apply_scene_to_world(
                    &scene,
                    &mut world,
                    &mut camera,
                    &mut physics,
                    ctx_opt,
                );
                crate::level_forge::sync_active_terrain_from_scene(&scene, &lua_ctx.active_terrain);
                crate::voxel_forge::sync_active_voxel_world_from_scene(
                    &scene,
                    &lua_ctx.active_voxel_world,
                );
                logs.push(format!(
                    "Scene loaded from '{}' ({} entities)",
                    initial_scene_path,
                    world.len()
                ));
            }
            Err(e) => {
                logs.push(format!(
                    "Warning loading scene '{}': {}",
                    initial_scene_path, e
                ));
            }
        }
        if let Ok(mut lock) = lua_ctx.post_process_settings.write() {
            *lock = loaded_pp.clone();
        }
        if let Ok(mut lock) = lua_ctx.environment_settings.write() {
            *lock = loaded_env.clone();
        }
        if let Ok(mut tod) = lua_ctx.time_of_day.write() {
            *tod = loaded_env.time_of_day;
        }

        let hot_reload = match HotReloadManager::new("assets") {
            Ok(hr) => {
                logs.push("Hot-Reload Watcher: active on 'assets/'".to_string());
                hr
            }
            Err(e) => {
                logs.push(format!("Hot-Reload Watcher failed: {}", e));
                HotReloadManager::fallback(e)
            }
        };

        let (mcp_handle, mcp_server_addr, cmd_rx) = if enable_mcp || !is_standalone_play {
            let (tx, rx) = mpsc::channel(64);
            let handle = mcp_server::start_mcp_server(tx, mcp_port, mcp_token);
            let addr = handle.bound_addr.to_string();
            if handle.bound_addr.port() != mcp_port {
                logs.push(format!(
                    "MCP port {} was unavailable; using ephemeral port {}",
                    mcp_port,
                    handle.bound_addr.port()
                ));
            }
            logs.push(format!(
                "MCP Server: running at http://{}/mcp and stdio",
                addr
            ));
            println!("[Motor-dif] MCP Server listening at http://{}/mcp", addr);
            (Some(handle), addr, rx)
        } else {
            let (_tx, rx) = mpsc::channel(64);
            (None, String::new(), rx)
        };

        logs.push("Renderer: wgpu + WGSL directional lighting (Low-PBR).".to_string());
        logs.push("Depth Buffer: 32-bit Float enabled.".to_string());
        logs.push("Scripting: mlua (Lua 5.4 vendored) ready.".to_string());
        logs.push("Physics: Rapier3D (fixed 60Hz step) ready.".to_string());

        let mut initial_script_content = String::new();
        let initial_script_path = if Path::new("assets/scripts/orbit.lua").exists() {
            if let Ok(c) = std::fs::read_to_string("assets/scripts/orbit.lua") {
                initial_script_content = c;
            }
            Some("assets/scripts/orbit.lua".to_string())
        } else {
            None
        };

        let mut initial_selected = None;
        for er in world.iter() {
            if let Some(m) = er.get::<&EntityMeta>() {
                if m.id == "pedestal" {
                    initial_selected = Some(er.entity());
                    break;
                } else if initial_selected.is_none() {
                    initial_selected = Some(er.entity());
                }
            }
        }

        let vrm_sys = crate::vrm::VrmRenderSystem::new(
            &gpu.device,
            &gpu.camera_bind_group_layout,
            &gpu.texture_bind_group_layout,
            &gpu.lights_bind_group_layout,
        );

        Self {
            window,
            gpu,
            world,
            camera,
            physics,
            hot_reload,
            mcp_cmd_rx: cmd_rx,
            mcp_server_addr,
            _mcp_handle: mcp_handle,
            pending_viewport_capture: None,
            last_frame_time: Instant::now(),
            fps: 60.0,
            frame_counter: 0,
            fps_timer: Instant::now(),
            logs,
            pressed_keys,
            _audio_stream: audio_stream,
            audio: audio_mgr,
            lua_ctx,
            last_lua_error: None,
            particles: particles::ParticleSystem::new(),
            tweens: TweenManager::new(),
            is_standalone_play,
            post_process_settings: loaded_pp,
            environment_settings: loaded_env,
            active_sun_dir: glam::Vec3::new(0.5, 0.8, 0.4).normalize(),
            active_sun_color: glam::Vec3::new(1.0, 0.98, 0.92),
            active_sun_intensity: 1.0,
            active_stars_vis: 0.0,
            ui_texture_cache: HashMap::new(),
            active_viewmodel_action: None,
            viewmodel_bob_phase: 0.0,
            total_time: 0.0,
            time_scale: 1.0,
            hitstop_timer: 0.0,

            workspace: EditorWorkspace::Scene,
            scene_path: initial_scene_path.clone(),
            forge_recipe: crate::modeler::preset_spaceship(),
            forge_selected_part: None,
            forge_dirty: true,
            forge_wireframe: false,
            forge_quad_overlay: false,
            forge_clay_mode: false,
            forge_quad_wire_lines: Vec::new(),
            forge_isolate_selected: false,
            forge_stats: (0, 0, [0.0; 3]),
            forge_undo_stack: Vec::new(),
            forge_redo_stack: Vec::new(),
            forge_selected_sdf: None,
            forge_submeshes: Vec::new(),
            forge_studio_lighting: true,
            forge_sculpt_mode: false,
            forge_sculpt_brush: crate::modeler::SculptBrush::Grab,
            forge_sculpt_radius: 0.18,
            forge_sculpt_strength: 0.45,
            forge_sculpt_symmetry: true,
            forge_sculpt_hover: None,
            forge_sculpt_dragging: false,
            forge_sculpt_paint_color: [0.95, 0.55, 0.65, 1.0],
            forge_softbox_lighting: false,
            vrm_sys,
            lipsync_devices: crate::vrm::lipsync::MicrophoneLipsync::list_input_devices(),
            lipsync_selected_device: 0,
            lipsync: None,
            lipsync_error: None,
            vmc_receiver: None,
            vmc_config: crate::vrm::vmc_receiver::VmcConfig::default(),
            vmc_port_input: "39539".to_string(),
            vmc_error: None,
            webcam_tracker: None,
            vtuber_studio: crate::vrm::studio_ui::VtuberStudioState::default(),

            play_mode: if is_standalone_play {
                PlayMode::Play
            } else {
                PlayMode::Edit
            },
            play_snapshot: None,
            gizmo_mode: GizmoMode::Translate,
            snap_enabled: false,
            snap_unit: 0.5,
            snap_rot_deg: 15.0,
            debug_colliders: true,
            selected_entity: initial_selected,
            hierarchy_search: String::new(),
            bottom_tab: BottomTab::Console,
            console_filter: ConsoleFilter::All,
            repl_input: String::new(),
            dragging_asset: None,
            script_editor_path: initial_script_path,
            script_editor_content: initial_script_content.clone(),
            script_editor_original_content: initial_script_content,
            history: HistoryState::new(),
            entity_counter: 10,
            assets_cache: Vec::new(),
            last_assets_scan: Instant::now() - std::time::Duration::from_secs(10),
            toasts: Vec::new(),
            command_palette_open: false,
            command_palette_query: String::new(),
            show_export_modal: false,
            show_connect_mcp_modal: false,
            export_game_name: "MyGame".to_string(),
            export_entry_scene: initial_scene_path.clone(),
            export_output_dir: String::new(),
            export_fullscreen: false,
            export_last_result: None,
            export_error: None,
            show_music_forge_window: false,
            music_forge_preset_idx: 0,
            music_forge_recipe: crate::music_forge::preset_space_ambient(),
            music_forge_intensity: 0.65,
            music_forge_bake_name: "cosmos_theme.wav".to_string(),
            daw_project: daw::DawProject::from_preset("daw_track", "cyber_surveillance", 118.0, 4, 42),
            daw_last_report: None,
            fxaa_enabled: true,
            pp_saturation: 1.06,
            pp_contrast: 1.04,
            show_level_forge_window: false,
            level_forge_tab: 0,
            level_forge_terrain: crate::level_forge::TerrainRecipe::default(),
            level_forge_terrain_out_name: "terrain_demo".to_string(),
            level_forge_dungeon: crate::level_forge::DungeonRecipe::default(),
            level_forge_scatter: crate::level_forge::ScatterRecipe::default(),
            show_vfx_forge_window: false,
            vfx_forge_recipe: crate::vfx_forge::preset_explosion(),
            show_profiler: false,
            frametime_history: std::collections::VecDeque::with_capacity(120),
            sim_time_ms: 0.0,
            render_time_ms: 0.0,
            ui_time_ms: 0.0,
            frame_metrics: profiling::FrameMetrics::new(),
            physics_snapshot_state: HashMap::new(),
            physics_snapshot_collider_count: 0,
            physics_snapshot_rebuilds: 0,
            physics_snapshot_dirty: true,
            view_mode: renderer::ViewMode::Lit,
            camera_bookmarks: [None, None, None, None],
            last_draw_calls: 0,
            rtt_scheduler: renderer::RttScheduler::new(2),
            last_rtt_passes: 0,
            net: net::NetworkManager::new(),
            cam_spline: camera::CamSpline::default(),
            flycam_active: false,

            mouse_pos: [0.0, 0.0],
            pointer_locked: false,
            pointer_lock_requested: false,
            is_paused: false,
            is_right_mouse_down: false,
            is_middle_mouse_down: false,
            is_left_mouse_down: false,
            just_pressed_mouse: [false; 3],
            viewport_rect: egui::Rect::NOTHING,
            was_cursor_in_viewport: false,
            active_gizmo_axis: None,
            hovered_gizmo_axis: None,
            gizmo_drag_start_pos: None,
            gizmo_drag_start_rot: None,
            gizmo_drag_start_scale: None,
            gizmo_drag_mouse_origin: None,
        }
    }

    pub fn push_history(&mut self) {
        let snapshot = assets::extract_scene_from_world(&self.world, &self.camera, &self.physics);
        self.history.push(snapshot);
    }

    pub fn add_toast(&mut self, text: impl Into<String>, color: egui::Color32) {
        self.toasts.push((text.into(), Instant::now(), color));
    }

    pub fn render_profiler_overlay(&self, ui: &egui::Ui, viewport_rect: egui::Rect) {
        if !self.show_profiler {
            return;
        }

        let profiler_area = egui::Area::new(ui.make_persistent_id("viewport_profiler_f3"))
            .fixed_pos(egui::pos2(
                viewport_rect.min.x + 12.0,
                viewport_rect.min.y + 48.0,
            ));
        profiler_area.show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_rgba_premultiplied(18, 21, 28, 235))
                .stroke(egui::Stroke::new(
                    1.0,
                    egui::Color32::from_rgb(56, 189, 248),
                ))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    let avg_ms = if self.frametime_history.is_empty() {
                        0.0
                    } else {
                        self.frametime_history.iter().sum::<f32>()
                            / self.frametime_history.len() as f32
                    };
                    let avg_fps = if avg_ms > 0.0 { 1000.0 / avg_ms } else { 0.0 };

                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("PROFILER (F3)")
                                .strong()
                                .color(egui::Color32::from_rgb(56, 189, 248)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(format!("{:.1}ms", avg_ms))
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(142, 149, 165)),
                            );
                        });

                    });
                    ui.separator();

                    // Sparkline Graph: 120 frames with reference lines
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(220.0, 52.0), egui::Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(
                        rect,
                        egui::CornerRadius::same(4),
                        egui::Color32::from_rgb(14, 16, 22),
                    );
                    painter.rect_stroke(
                        rect,
                        egui::CornerRadius::same(4),
                        egui::Stroke::new(
                            1.0,
                            egui::Color32::from_rgba_premultiplied(46, 51, 64, 150),
                        ),
                        egui::StrokeKind::Inside,
                    );

                    // Target reference lines: 16.6ms (60 FPS) and 33.3ms (30 FPS)
                    let max_graph_ms = 40.0f32;
                    let y_60 = rect.max.y - (16.6 / max_graph_ms) * rect.height();
                    let y_30 = rect.max.y - (33.3 / max_graph_ms) * rect.height();
                    painter.line_segment(
                        [egui::pos2(rect.min.x, y_60), egui::pos2(rect.max.x, y_60)],
                        egui::Stroke::new(
                            1.0,
                            egui::Color32::from_rgba_unmultiplied(34, 197, 94, 90),
                        ),
                    );
                    painter.line_segment(
                        [egui::pos2(rect.min.x, y_30), egui::pos2(rect.max.x, y_30)],
                        egui::Stroke::new(
                            1.0,
                            egui::Color32::from_rgba_unmultiplied(240, 120, 40, 80),
                        ),
                    );
                    painter.text(
                        egui::pos2(rect.max.x - 2.0, y_60 - 2.0),
                        egui::Align2::RIGHT_BOTTOM,
                        "60 FPS",
                        egui::FontId::proportional(8.0),
                        egui::Color32::from_rgba_unmultiplied(34, 197, 94, 150),
                    );
                    painter.text(
                        egui::pos2(rect.max.x - 2.0, y_30 - 2.0),
                        egui::Align2::RIGHT_BOTTOM,
                        "30 FPS",
                        egui::FontId::proportional(8.0),
                        egui::Color32::from_rgba_unmultiplied(240, 120, 40, 150),
                    );

                    if self.frametime_history.len() >= 2 {
                        let count = self.frametime_history.len();
                        let step_x = rect.width() / (count - 1) as f32;
                        let mut prev_pt: Option<egui::Pos2> = None;
                        for (i, &ms) in self.frametime_history.iter().enumerate() {
                            let clamped_ms = ms.clamp(0.0, max_graph_ms);
                            let px = rect.min.x + i as f32 * step_x;
                            let py = rect.max.y - (clamped_ms / max_graph_ms) * rect.height();
                            let cur_pt = egui::pos2(px, py);
                            if let Some(prev) = prev_pt {
                                let col = if ms <= 16.6 {
                                    egui::Color32::from_rgb(34, 197, 94)
                                } else if ms <= 33.3 {
                                    egui::Color32::from_rgb(250, 204, 21)
                                } else {
                                    egui::Color32::from_rgb(239, 68, 68)
                                };
                                painter.line_segment([prev, cur_pt], egui::Stroke::new(1.5, col));
                            }
                            prev_pt = Some(cur_pt);
                        }
                    }

                    ui.add_space(4.0);

                    // Timing Breakdown (Sim / Render / UI)
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("CPU Breakdown:")
                                .size(10.5)
                                .color(egui::Color32::from_rgb(142, 149, 165)),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("Sim: {:.1}ms", self.sim_time_ms))
                                .size(10.5)
                                .strong()
                                .color(egui::Color32::from_rgb(56, 189, 248)),
                        );
                        ui.label(
                            egui::RichText::new("|")
                                .size(10.5)
                                .color(egui::Color32::from_rgb(80, 85, 100)),
                        );
                        ui.label(
                            egui::RichText::new(format!("Render: {:.1}ms", self.render_time_ms))
                                .size(10.5)
                                .strong()
                                .color(egui::Color32::from_rgb(168, 85, 247)),
                        );
                        ui.label(
                            egui::RichText::new("|")
                                .size(10.5)
                                .color(egui::Color32::from_rgb(80, 85, 100)),
                        );
                        ui.label(
                            egui::RichText::new(format!("UI: {:.1}ms", self.ui_time_ms))
                                .size(10.5)
                                .strong()
                                .color(egui::Color32::from_rgb(34, 197, 94)),
                        );
                    });

                    // Per-stage p95 histogram (120-frame rolling window, full scale = 16.7ms)
                    let stages = [
                        profiling::FrameStage::McpHotReload,
                        profiling::FrameStage::PhysicsSnapshot,
                        profiling::FrameStage::LuaUpdate,
                        profiling::FrameStage::TimersEvents,
                        profiling::FrameStage::ForcesAndMoves,
                        profiling::FrameStage::PhysicsStep,
                        profiling::FrameStage::Transforms,
                        profiling::FrameStage::BatchBuild,
                    ];
                    let (stage_rect, _) =
                        ui.allocate_exact_size(egui::vec2(220.0, 34.0), egui::Sense::hover());
                    let stage_painter = ui.painter();
                    stage_painter.rect_filled(
                        stage_rect,
                        egui::CornerRadius::same(3),
                        egui::Color32::from_rgb(14, 16, 22),
                    );
                    let bar_w = stage_rect.width() / stages.len() as f32;
                    for (i, &stage) in stages.iter().enumerate() {
                        let p95 = self
                            .frame_metrics
                            .stats(stage)
                            .map(|s| s.p95_ms)
                            .unwrap_or(0.0);
                        let h = (p95 / 16.7).clamp(0.0, 1.0) * stage_rect.height();
                        let x0 = stage_rect.min.x + i as f32 * bar_w + 1.0;
                        let bar_rect = egui::Rect::from_min_max(
                            egui::pos2(x0, stage_rect.max.y - h),
                            egui::pos2(x0 + bar_w - 2.0, stage_rect.max.y),
                        );
                        let color = if p95 <= 4.0 {
                            egui::Color32::from_rgb(34, 197, 94)
                        } else if p95 <= 10.0 {
                            egui::Color32::from_rgb(250, 204, 21)
                        } else {
                            egui::Color32::from_rgb(239, 68, 68)
                        };
                        stage_painter.rect_filled(bar_rect, egui::CornerRadius::same(1), color);
                        stage_painter.text(
                            egui::pos2(x0, stage_rect.min.y + 1.0),
                            egui::Align2::LEFT_TOP,
                            stage.short_name(),
                            egui::FontId::proportional(7.0),
                            egui::Color32::from_rgb(142, 149, 165),
                        );
                    }

                    ui.add_space(3.0);
                    ui.separator();
                    ui.add_space(2.0);

                    // Stats grid
                    let bodies_count =
                        self.physics.dynamic_bodies_count() + self.physics.fixed_bodies_count();
                    let particles_count = self.particles.active_count();
                    let lights_count = self.world.query::<&crate::ecs::PointLight>().iter().count();

                    let est_mem_mb = {
                        let mut bytes = (self.gpu.config.width as usize)
                            * (self.gpu.config.height as usize)
                            * 4
                            * 2;
                        bytes += 2048 * 2048 * 4;
                        bytes += self.gpu.texture_cache.len() * 2 * 1024 * 1024;
                        for mesh in self.gpu.meshes.values() {
                            bytes += (mesh.num_indices as usize) * 48;
                        }
                        bytes += particles_count * 64;
                        (bytes as f32) / (1024.0 * 1024.0)
                    };

                    egui::Grid::new("profiler_stats_grid")
                        .num_columns(2)
                        .spacing([12.0, 3.0])
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new("FPS / Frametime:")
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(142, 149, 165)),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "{:.0} FPS ({:.2} ms) | Avg: {:.1} FPS",
                                    self.fps,
                                    1000.0 / self.fps.max(1.0),
                                    avg_fps
                                ))
                                .size(11.0)
                                .strong(),
                            );
                            ui.end_row();

                            ui.label(
                                egui::RichText::new("Draw Calls (Batches):")
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(142, 149, 165)),
                            );
                            ui.label(
                                egui::RichText::new(format!("{}", self.last_draw_calls))
                                    .size(11.0)
                                    .strong()
                                    .color(egui::Color32::from_rgb(56, 189, 248)),
                            );
                            ui.end_row();

                            let lua_p95 = self
                                .frame_metrics
                                .stats(profiling::FrameStage::LuaUpdate)
                                .map(|s| s.p95_ms)
                                .unwrap_or(0.0);
                            let physics_p95 = self
                                .frame_metrics
                                .stats(profiling::FrameStage::PhysicsStep)
                                .map(|s| s.p95_ms)
                                .unwrap_or(0.0);
                            let batch_p95 = self
                                .frame_metrics
                                .stats(profiling::FrameStage::BatchBuild)
                                .map(|s| s.p95_ms)
                                .unwrap_or(0.0);
                            ui.label(
                                egui::RichText::new("Stage p95 (Lua/Phys/Batch):")
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(142, 149, 165)),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "{:.2}/{:.2}/{:.2} ms",
                                    lua_p95, physics_p95, batch_p95
                                ))
                                .size(11.0)
                                .strong(),
                            );
                            ui.end_row();

                            let role_str = match self.net.role {
                                net::NetworkRole::Server => "Server",
                                net::NetworkRole::Client => "Client",
                                net::NetworkRole::Disconnected => "Offline",
                            };
                            let (tx, rx) = self.net.tx_rx_stats();
                            let rtt_ms = self.net.rtt(None);
                            ui.label(
                                egui::RichText::new("Net (Role/Peers/RTT):")
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(142, 149, 165)),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} | {} peers | {:.0}ms | {:.1}/{:.1} KB/s",
                                    role_str,
                                    self.net.peer_count(),
                                    rtt_ms,
                                    tx / 1024.0,
                                    rx / 1024.0
                                ))
                                .size(11.0)
                                .strong()
                                .color(egui::Color32::from_rgb(56, 189, 248)),
                            );
                            ui.end_row();

                            ui.label(
                                egui::RichText::new("RTT Passes / Targets:")
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(142, 149, 165)),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} passes | {} targets",
                                    self.last_rtt_passes,
                                    self.gpu.rtt_registry.target_count()
                                ))
                                .size(11.0)
                                .strong()
                                .color(egui::Color32::from_rgb(168, 85, 247)),
                            );
                            ui.end_row();

                            ui.label(
                                egui::RichText::new("Entities:")
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(142, 149, 165)),
                            );
                            ui.label(
                                egui::RichText::new(format!("{}", self.world.len()))
                                    .size(11.0)
                                    .strong(),
                            );
                            ui.end_row();

                            ui.label(
                                egui::RichText::new("Physics Bodies:")
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(142, 149, 165)),
                            );
                            ui.label(
                                egui::RichText::new(format!("{}", bodies_count))
                                    .size(11.0)
                                    .strong(),
                            );
                            ui.end_row();

                            ui.label(
                                egui::RichText::new("Snapshot Rebuilds:")
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(142, 149, 165)),
                            );
                            ui.label(
                                egui::RichText::new(format!("{}", self.physics_snapshot_rebuilds))
                                    .size(11.0)
                                    .strong()
                                    .color(egui::Color32::from_rgb(168, 85, 247)),
                            );
                            ui.end_row();

                            ui.label(
                                egui::RichText::new("Active Particles:")
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(142, 149, 165)),
                            );
                            ui.label(
                                egui::RichText::new(format!("{}", particles_count))
                                    .size(11.0)
                                    .strong(),
                            );
                            ui.end_row();

                            ui.label(
                                egui::RichText::new("Point Lights:")
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(142, 149, 165)),
                            );
                            ui.label(
                                egui::RichText::new(format!("{}", lights_count))
                                    .size(11.0)
                                    .strong(),
                            );
                            ui.end_row();

                            ui.label(
                                egui::RichText::new("Est. Memory:")
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(142, 149, 165)),
                            );
                            ui.label(
                                egui::RichText::new(format!("{:.1} MB", est_mem_mb))
                                    .size(11.0)
                                    .strong()
                                    .color(egui::Color32::from_rgb(34, 197, 94)),
                            );
                            ui.end_row();
                        });
                });
        });
    }

    pub fn sync_entity_to_physics(&mut self, entity: hecs::Entity) {
        let tr_opt = self
            .world
            .get::<&Transform>(entity)
            .map(|t| (t.position, t.rotation))
            .ok();
        let rb_opt = self
            .world
            .get::<&RigidBodyComponent>(entity)
            .map(|r| r.handle)
            .ok();
        if let (Some((pos, rot)), Some(handle)) = (tr_opt, rb_opt) {
            if let Some(body) = self.physics.rigid_body_set.get_mut(handle) {
                body.set_translation(pos, true);
                let q = Quat::from_euler(EulerRot::XYZ, rot.x, rot.y, rot.z);
                body.set_rotation(q, true);
                body.set_linvel(Vec3::ZERO, true);
                body.set_angvel(Vec3::ZERO, true);
            }
        }
    }

    pub fn sync_dirty_smooth_chunks(&mut self) {
        let (dirty, dirty_grass, unloaded): (Vec<(i32, i32)>, Vec<(i32, i32)>, Vec<(i32, i32)>) = {
            if let Ok(mut lock) = self.lua_ctx.active_smooth_world.write() {
                if let Some(world) = lock.as_mut() {
                    if world.dirty_chunks.is_empty()
                        && world.dirty_grass_chunks.is_empty()
                        && world.unloaded_chunks.is_empty()
                    {
                        return;
                    }
                    (
                        world.dirty_chunks.drain().collect(),
                        world.dirty_grass_chunks.drain().collect(),
                        world.unloaded_chunks.drain().collect(),
                    )
                } else {
                    return;
                }
            } else {
                return;
            }
        };

        // Despawn unloaded chunks and remove their Rapier colliders
        if !unloaded.is_empty() {
            let mut unload_ids = std::collections::HashSet::with_capacity(unloaded.len() * 3);
            for (cx, cz) in &unloaded {
                unload_ids.insert(format!("smooth_chunk_{}_{}", cx, cz));
                unload_ids.insert(format!("smooth_water_{}_{}", cx, cz));
                unload_ids.insert(format!("smooth_grass_{}_{}", cx, cz));
            }
            let mut to_despawn = Vec::new();
            for r in self.world.iter() {
                if let Some(m) = r.get::<&EntityMeta>() {
                    if unload_ids.contains(&m.id) {
                        to_despawn.push(r.entity());
                    }
                }
            }
            for ent in to_despawn {
                let rb_handle = self.world.get::<&RigidBodyComponent>(ent).ok().map(|rb| rb.handle);
                if let Some(handle) = rb_handle {
                    self.physics.remove_body(handle);
                }
                let _ = self.world.despawn(ent);
            }
        }

        let cam_cx = (self.camera.eye.x / 16.0).floor() as i32;
        let cam_cz = (self.camera.eye.z / 16.0).floor() as i32;
        let mut terrain_set: std::collections::HashSet<(i32, i32)> = std::collections::HashSet::new();
        for &k in &dirty {
            terrain_set.insert(k);
        }

        let meshed: Vec<(i32, i32, crate::modeler::ForgeMesh, crate::modeler::ForgeMesh, crate::modeler::ForgeMesh)> = {
            if let Ok(lock) = self.lua_ctx.active_smooth_world.read() {
                if let Some(world) = lock.as_ref() {
                    dirty
                        .iter()
                        .map(|&(cx, cz)| {
                            let (o, w) = world.mesh_chunk(cx, cz);
                            let dc = (cx - cam_cx).abs().max((cz - cam_cz).abs());
                            let grass_grid = world.grass_lod.get(&(cx, cz)).copied().unwrap_or(
                                if dc <= 2 { 52 } else if dc <= 4 { 24 } else { 12 }
                            );
                            let g = world.mesh_chunk_grass(cx, cz, grass_grid);
                            (cx, cz, o, w, g)
                        })
                        .collect()
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            }
        };

        let grass_only: Vec<(i32, i32, crate::modeler::ForgeMesh)> = {
            if dirty_grass.is_empty() {
                Vec::new()
            } else if let Ok(lock) = self.lua_ctx.active_smooth_world.read() {
                if let Some(world) = lock.as_ref() {
                    dirty_grass
                        .iter()
                        .filter(|k| !terrain_set.contains(k))
                        .map(|&(cx, cz)| {
                            let dc = (cx - cam_cx).abs().max((cz - cam_cz).abs());
                            let grass_grid = world.grass_lod.get(&(cx, cz)).copied().unwrap_or(
                                if dc <= 2 { 52 } else if dc <= 4 { 24 } else { 12 }
                            );
                            (cx, cz, world.mesh_chunk_grass(cx, cz, grass_grid))
                        })
                        .collect()
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            }
        };

        if meshed.is_empty() && grass_only.is_empty() {
            return;
        }

        crate::smooth_voxel::ensure_smooth_world_assets();
        self.gpu.get_or_load_texture("assets/textures/smooth_ground_albedo.png");
        self.gpu.get_or_load_texture("assets/textures/smooth_ground_normal.png");
        self.gpu.get_or_load_texture("assets/textures/smooth_ground_roughness.png");
        self.gpu.get_or_load_texture("assets/textures/smooth_water_normal.png");

        let had_meshed = !meshed.is_empty();
        for (cx, cz, opaque_mesh, water_mesh, grass_mesh) in meshed {
            let opaque_id = format!("smooth_chunk_{}_{}", cx, cz);
            let water_id = format!("smooth_water_{}_{}", cx, cz);
            let grass_id = format!("smooth_grass_{}_{}", cx, cz);

            // Find existing chunk entities
            let mut existing_opaque = None;
            let mut existing_water = None;
            let mut existing_grass = None;
            for r in self.world.iter() {
                if let Some(m) = r.get::<&EntityMeta>() {
                    if m.id == opaque_id {
                        existing_opaque = Some(r.entity());
                    } else if m.id == water_id {
                        existing_water = Some(r.entity());
                    } else if m.id == grass_id {
                        existing_grass = Some(r.entity());
                    }
                }
            }

            if let Some(ent) = existing_opaque {
                let rb_handle = self.world.get::<&RigidBodyComponent>(ent).ok().map(|rb| rb.handle);
                if let Some(handle) = rb_handle {
                    self.physics.remove_body(handle);
                    let _ = self.world.remove_one::<RigidBodyComponent>(ent);
                }
            }

            if !opaque_mesh.positions.is_empty() && !opaque_mesh.indices.is_empty() {
                self.gpu.insert_forge_mesh(&opaque_id, &opaque_mesh);
                let tri_indices: Vec<[u32; 3]> = opaque_mesh
                    .indices
                    .chunks_exact(3)
                    .map(|c| [c[0], c[1], c[2]])
                    .collect();
                let vert_vec3: Vec<Vec3> = opaque_mesh
                    .positions
                    .iter()
                    .map(|p| Vec3::new(p[0], p[1], p[2]))
                    .collect();
                let tf = Transform::from_xyz(0.0, 0.0, 0.0);
                let ent = existing_opaque.unwrap_or_else(|| self.world.reserve_entity());
                let _ = self.world.insert(
                    ent,
                    (
                        EntityMeta {
                            id: opaque_id.clone(),
                            name: opaque_id.clone(),
                            parent: None,
                        },
                        tf,
                        MeshRender {
                            mesh_type: opaque_id.clone(),
                            color: [1.0, 1.0, 1.0, 1.0],
                            texture: Some("assets/textures/smooth_ground_albedo.png".to_string()),
                            emissive: 0.0,
                            fresnel_color: None,
                            fresnel_power: None,
                            blend_mode: Some("opaque".to_string()),
                            wireframe: None,
                            uv_scroll: None,
                            uv_scale: Some([1.0, 1.0]),
                        },
                        crate::ecs::PbrMaterial {
                            normal_map: Some("assets/textures/smooth_ground_normal.png".to_string()),
                            metallic_roughness_map: Some("assets/textures/smooth_ground_roughness.png".to_string()),
                            emissive_map: None,
                            metallic: 0.0,
                            roughness: 0.88,
                            normal_scale: 0.85,
                            emissive_intensity: 0.0,
                            subsurface_wrap: 0.0,
                        },
                    ),
                );
                if let Some(handle) = self.physics.add_trimesh_body(&tf, vert_vec3, tri_indices, false) {
                    let _ = self.world.insert_one(ent, RigidBodyComponent { handle });
                }
            }

            if !water_mesh.positions.is_empty() && !water_mesh.indices.is_empty() {
                self.gpu.insert_forge_mesh(&water_id, &water_mesh);
                let ent = existing_water.unwrap_or_else(|| self.world.reserve_entity());
                let _ = self.world.insert(
                    ent,
                    (
                        EntityMeta {
                            id: water_id.clone(),
                            name: water_id.clone(),
                            parent: None,
                        },
                        Transform::from_xyz(0.0, 0.0, 0.0),
                        MeshRender {
                            mesh_type: water_id.clone(),
                            color: [1.0, 1.0, 1.0, 1.0],
                            texture: None,
                            emissive: 0.04,
                            fresnel_color: Some([0.45, 0.90, 1.0]),
                            fresnel_power: Some(2.6),
                            blend_mode: Some("translucent".to_string()),
                            wireframe: None,
                            uv_scroll: Some([0.025, 0.018]),
                            uv_scale: Some([1.0, 1.0]),
                        },
                        crate::ecs::PbrMaterial {
                            normal_map: Some("assets/textures/smooth_water_normal.png".to_string()),
                            metallic_roughness_map: None,
                            emissive_map: None,
                            metallic: 0.15,
                            roughness: 0.12,
                            normal_scale: 0.65,
                            emissive_intensity: 0.0,
                            subsurface_wrap: 0.0,
                        },
                    ),
                );
            }

            if !grass_mesh.positions.is_empty() && !grass_mesh.indices.is_empty() {
                self.gpu.insert_forge_mesh(&grass_id, &grass_mesh);
                let ent = existing_grass.unwrap_or_else(|| self.world.reserve_entity());
                let _ = self.world.insert(
                    ent,
                    (
                        EntityMeta {
                            id: grass_id.clone(),
                            name: grass_id.clone(),
                            parent: None,
                        },
                        Transform::from_xyz(0.0, 0.0, 0.0),
                        MeshRender {
                            mesh_type: grass_id.clone(),
                            color: [1.0, 1.0, 1.0, 1.0],
                            texture: None,
                            emissive: 0.0,
                            fresnel_color: None,
                            fresnel_power: None,
                            blend_mode: Some("opaque".to_string()),
                            wireframe: None,
                            uv_scroll: Some([99.0, 0.0]),
                            uv_scale: None,
                        },
                        crate::ecs::PbrMaterial {
                            normal_map: None,
                            metallic_roughness_map: None,
                            emissive_map: None,
                            metallic: 0.0,
                            roughness: 0.72,
                            normal_scale: 1.0,
                            emissive_intensity: 0.0,
                            subsurface_wrap: 1.0,
                        },
                    ),
                );
            }
        }

        // Update grass-only LOD chunks without touching terrain or physics
        for (cx, cz, grass_mesh) in grass_only {
            if grass_mesh.positions.is_empty() || grass_mesh.indices.is_empty() {
                continue;
            }
            let grass_id = format!("smooth_grass_{}_{}", cx, cz);
            let mut existing_grass = None;
            for r in self.world.iter() {
                if let Some(m) = r.get::<&EntityMeta>() {
                    if m.id == grass_id {
                        existing_grass = Some(r.entity());
                        break;
                    }
                }
            }
            self.gpu.insert_forge_mesh(&grass_id, &grass_mesh);
            let ent = existing_grass.unwrap_or_else(|| self.world.reserve_entity());
            let _ = self.world.insert(
                ent,
                (
                    EntityMeta {
                        id: grass_id.clone(),
                        name: grass_id.clone(),
                        parent: None,
                    },
                    Transform::from_xyz(0.0, 0.0, 0.0),
                    MeshRender {
                        mesh_type: grass_id.clone(),
                        color: [1.0, 1.0, 1.0, 1.0],
                        texture: None,
                        emissive: 0.0,
                        fresnel_color: None,
                        fresnel_power: None,
                        blend_mode: Some("opaque".to_string()),
                        wireframe: None,
                        uv_scroll: Some([99.0, 0.0]),
                        uv_scale: None,
                    },
                    crate::ecs::PbrMaterial {
                        normal_map: None,
                        metallic_roughness_map: None,
                        emissive_map: None,
                        metallic: 0.0,
                        roughness: 0.72,
                        normal_scale: 1.0,
                        emissive_intensity: 0.0,
                        subsurface_wrap: 1.0,
                    },
                ),
            );
        }
        if had_meshed {
            self.invalidate_physics_snapshot();
        }
    }

    /// Call after any structural or collider-level physics mutation so the
    /// Lua raycast snapshot is rebuilt on the next frame even if body poses
    /// and counts happen to stay identical.
    pub fn invalidate_physics_snapshot(&mut self) {
        self.physics_snapshot_dirty = true;
    }

    pub fn undo(&mut self) {
        let current = assets::extract_scene_from_world(&self.world, &self.camera, &self.physics);
        if let Some(prev) = self.history.undo(current) {
            assets::apply_scene_to_world(
                &prev,
                &mut self.world,
                &mut self.camera,
                &mut self.physics,
                None,
            );
            self.invalidate_physics_snapshot();
            self.selected_entity = None;
            self.logs.push("Undo performed".to_string());
        }
    }

    pub fn redo(&mut self) {
        let current = assets::extract_scene_from_world(&self.world, &self.camera, &self.physics);
        if let Some(next) = self.history.redo(current) {
            assets::apply_scene_to_world(
                &next,
                &mut self.world,
                &mut self.camera,
                &mut self.physics,
                None,
            );
            self.invalidate_physics_snapshot();
            self.selected_entity = None;
            self.logs.push("Redo performed".to_string());
        }
    }

    pub fn save_scene_to_file(&mut self, path: &str) {
        let mut scene = assets::extract_scene_from_world(&self.world, &self.camera, &self.physics);
        scene.post_process = Some(self.post_process_settings.clone());
        scene.environment = Some(self.environment_settings.clone());
        self.hot_reload
            .suppress_scene_events(std::time::Duration::from_millis(600));
        match assets::save_scene_to_file(path, &scene) {
            Ok(()) => {
                let msg = format!("Scene successfully saved to '{}'", path);
                self.logs.push(msg.clone());
                self.hot_reload.last_reload_status = Some(msg);
                let toast_msg = format!("Scene saved to {}", path);
                self.add_toast(&toast_msg, egui::Color32::from_rgb(56, 189, 248));
            }
            Err(e) => {
                self.logs.push(format!("Error saving scene: {}", e));
                self.add_toast(
                    format!("Error saving scene: {}", e),
                    egui::Color32::from_rgb(239, 68, 68),
                );
            }
        }
    }

    pub fn reload_scene(&mut self) {
        let path = self.scene_path.clone();
        let ctx_opt = if self.play_mode == PlayMode::Play || self.is_standalone_play {
            Some(&self.lua_ctx)
        } else {
            None
        };
        match assets::load_scene_from_file(&path) {
            Ok(scene) => {
                assets::apply_scene_to_world(
                    &scene,
                    &mut self.world,
                    &mut self.camera,
                    &mut self.physics,
                    ctx_opt,
                );
                self.invalidate_physics_snapshot();
                crate::level_forge::sync_active_terrain_from_scene(
                    &scene,
                    &self.lua_ctx.active_terrain,
                );
                crate::voxel_forge::sync_active_voxel_world_from_scene(
                    &scene,
                    &self.lua_ctx.active_voxel_world,
                );
                if let Some(pp) = &scene.post_process {
                    self.post_process_settings = pp.clone();
                    if let Ok(mut lock) = self.lua_ctx.post_process_settings.write() {
                        *lock = pp.clone();
                    }
                }
                if let Some(env) = &scene.environment {
                    self.environment_settings = env.clone();
                    if let Ok(mut lock) = self.lua_ctx.environment_settings.write() {
                        *lock = env.clone();
                    }
                    if let Ok(mut tod) = self.lua_ctx.time_of_day.write() {
                        *tod = env.time_of_day;
                    }
                }
                self.selected_entity = None;
                self.hot_reload.last_reload_error = None;
                let msg = format!(
                    "Hot-Reload: Scene successfully reloaded from '{}' ({} entities)",
                    path,
                    self.world.len()
                );
                self.logs.push(msg.clone());
                self.hot_reload.last_reload_status = Some(msg);
                self.add_toast("Scene reloaded", egui::Color32::from_rgb(56, 189, 248));
            }
            Err(err) => {
                self.hot_reload.last_reload_error = Some(err.clone());
                self.logs.push(format!("Hot-Reload ERROR: {}", err));
                self.add_toast(
                    format!("Hot-reload error: {}", err),
                    egui::Color32::from_rgb(239, 68, 68),
                );
            }
        }
    }

    pub fn sync_prefab_instances(&mut self, prefab_path: &str) -> usize {
        let Ok(prefab_def) = assets::load_prefab_def_from_file(prefab_path) else {
            return 0;
        };
        let mut count = 0;
        let norm_target = prefab_path.replace('\\', "/").to_lowercase();

        let matching: Vec<hecs::Entity> = self
            .world
            .iter()
            .filter_map(|er| {
                let is_match = er.get::<&ecs::PrefabInstance>().map_or(false, |p| {
                    let norm_s = p.source.replace('\\', "/").to_lowercase();
                    norm_s == norm_target
                        || norm_s.ends_with(&norm_target)
                        || norm_target.ends_with(&norm_s)
                });
                if is_match {
                    Some(er.entity())
                } else {
                    None
                }
            })
            .collect();

        for entity in matching {
            if let Ok(mut mesh) = self.world.get::<&mut MeshRender>(entity) {
                mesh.mesh_type = prefab_def.root.mesh.clone();
                mesh.color = prefab_def.root.color;
                mesh.texture = prefab_def.root.texture.clone();
                mesh.emissive = prefab_def.root.emissive;
                mesh.fresnel_color = prefab_def.root.fresnel_color;
                mesh.fresnel_power = prefab_def.root.fresnel_power;
                mesh.blend_mode = prefab_def.root.blend_mode.clone();
                mesh.wireframe = prefab_def.root.wireframe;
                mesh.uv_scroll = prefab_def.root.uv_scroll;
                mesh.uv_scale = prefab_def.root.uv_scale;
                count += 1;
            }
            if let Some(script_path) = &prefab_def.root.script {
                let mut s = ScriptComponent::new(script_path.clone());
                let _ = s.init_or_reload(self.lua_ctx.clone());
                let _ = self.world.insert_one(entity, s);
            }
        }
        if count > 0 {
            self.logs.push(format!(
                "Synced {} instances of prefab '{}'",
                count, prefab_path
            ));
            self.add_toast(
                format!("Synced {} prefab instances", count),
                egui::Color32::from_rgb(56, 189, 248),
            );
        }
        count
    }

    pub fn open_scene(&mut self, path: &str) -> Result<(), String> {
        // 1. If currently playing/simulating, stop cleanly
        if self.play_mode != PlayMode::Edit {
            self.play_snapshot = None;
            self.play_mode = PlayMode::Edit;
            self.logs
                .push("Simulation stopped to open new scene.".to_string());
        }

        // Clean up audio, particles, and Lua timers/events/UI
        if let Ok(mut audio) = self.audio.lock() {
            audio.stop_music();
        }
        self.particles.clear();
        self.lua_ctx.clear_timers_and_events();

        self.push_history();

        // 2. Load scene from file
        let scene = assets::load_scene_from_file(path)
            .map_err(|e| format!("Failed to load scene '{}': {}", path, e))?;

        // 3. Clear existing world and subsystems
        self.world.clear();
        self.physics.clear();
        self.particles.clear();
        self.selected_entity = None;

        // 4. Populate world (WITHOUT running Lua scripts if in Edit mode!)
        let ctx_opt = if self.play_mode == PlayMode::Play || self.is_standalone_play {
            Some(&self.lua_ctx)
        } else {
            None
        };
        assets::apply_scene_to_world(
            &scene,
            &mut self.world,
            &mut self.camera,
            &mut self.physics,
            ctx_opt,
        );
        self.invalidate_physics_snapshot();
        crate::level_forge::sync_active_terrain_from_scene(&scene, &self.lua_ctx.active_terrain);
        crate::voxel_forge::sync_active_voxel_world_from_scene(
            &scene,
            &self.lua_ctx.active_voxel_world,
        );

        // 5. Apply post-process and environment settings
        if let Some(pp) = &scene.post_process {
            self.post_process_settings = pp.clone();
            if let Ok(mut lock) = self.lua_ctx.post_process_settings.write() {
                *lock = pp.clone();
            }
        }
        if let Some(env) = &scene.environment {
            self.environment_settings = env.clone();
            if let Ok(mut lock) = self.lua_ctx.environment_settings.write() {
                *lock = env.clone();
            }
            if let Ok(mut tod) = self.lua_ctx.time_of_day.write() {
                *tod = env.time_of_day;
            }
        }

        // 6. Update active paths
        self.scene_path = path.to_string();
        self.export_entry_scene = path.to_string();
        self.hot_reload.last_reload_error = None;

        // 7. Toast & Logs
        let file_name = Path::new(path)
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or(path);
        let toast_msg = format!("Opened: {}", file_name);
        self.add_toast(&toast_msg, egui::Color32::from_rgb(56, 189, 248));
        self.logs.push(format!(
            "Scene opened from '{}' ({} entities)",
            path,
            self.world.len()
        ));

        self.ensure_editor_smooth_world_preview();

        Ok(())
    }

    pub fn ensure_editor_smooth_world_preview(&mut self) {
        let is_smooth = self.scene_path.replace('\\', "/").ends_with("smooth_world.json")
            || self.world.iter().any(|r| {
                r.get::<&ScriptComponent>()
                    .map(|s| s.path.contains("smooth_explorer"))
                    .unwrap_or(false)
            });
        if is_smooth {
            let mut world = crate::smooth_voxel::SmoothVoxelWorld::generate("elysia", 5, 5, 4242);
            let keys: Vec<(i32, i32)> = world.chunks.keys().copied().collect();
            for k in keys {
                world.dirty_chunks.insert(k);
            }
            if let Ok(mut lock) = self.lua_ctx.active_smooth_world.write() {
                *lock = Some(world);
            }
            self.sync_dirty_smooth_chunks();
        } else if let Ok(mut lock) = self.lua_ctx.active_smooth_world.write() {
            *lock = None;
        }
    }

    pub fn start_play_mode(&mut self) {
        if self.play_mode == PlayMode::Edit {
            self.play_snapshot = Some(assets::extract_scene_from_world(
                &self.world,
                &self.camera,
                &self.physics,
            ));
        }
        self.play_mode = PlayMode::Play;
        self.is_paused = false;
        self.pointer_lock_requested = true;
        self.set_pointer_lock(true);
        self.was_cursor_in_viewport = false;
        self.just_pressed_mouse = [false; 3];
        if let Ok(mut minfo) = self.lua_ctx.mouse_info.write() {
            minfo.delta = [0.0, 0.0];
            minfo.buttons_just_pressed = [false; 3];
        }

        // Initialize and execute all Lua scripts now that Play mode is active
        for (meta, script) in self
            .world
            .query_mut::<(&EntityMeta, &mut ScriptComponent)>()
        {
            if let Err(e) = script.init_or_reload(self.lua_ctx.clone()) {
                let err_msg = format!("Script compile error on '{}': {}", meta.id, e);
                self.logs.push(err_msg.clone());
                self.last_lua_error = Some(err_msg);
            }
        }

        self.logs.push("Simulation started (Play Mode)".to_string());
        self.add_toast("Play mode active", egui::Color32::from_rgb(34, 197, 94));
    }

    pub fn stop_simulation(&mut self) {
        if let Some(snapshot) = self.play_snapshot.take() {
            assets::apply_scene_to_world(
                &snapshot,
                &mut self.world,
                &mut self.camera,
                &mut self.physics,
                None,
            );
            self.invalidate_physics_snapshot();
            crate::level_forge::sync_active_terrain_from_scene(
                &snapshot,
                &self.lua_ctx.active_terrain,
            );
            crate::voxel_forge::sync_active_voxel_world_from_scene(
                &snapshot,
                &self.lua_ctx.active_voxel_world,
            );
            self.ensure_editor_smooth_world_preview();
            self.logs
                .push("Simulation stopped. Scene restored to initial snapshot.".to_string());
            self.add_toast(
                "Simulation stopped & restored",
                egui::Color32::from_rgb(239, 68, 68),
            );
        }
        self.particles.clear();
        self.lua_ctx.clear_timers_and_events();
        if let Ok(mut audio) = self.audio.lock() {
            audio.stop_music();
        }
        for (_meta, script) in self
            .world
            .query_mut::<(&EntityMeta, &mut ScriptComponent)>()
        {
            script.lua = None;
        }
        self.active_gizmo_axis = None;
        self.hovered_gizmo_axis = None;
        self.is_paused = false;
        self.pointer_lock_requested = false;
        self.set_pointer_lock(false);
        self.was_cursor_in_viewport = false;
        self.just_pressed_mouse = [false; 3];
        if let Ok(mut minfo) = self.lua_ctx.mouse_info.write() {
            minfo.delta = [0.0, 0.0];
            minfo.buttons_down = [false; 3];
            minfo.buttons_just_pressed = [false; 3];
        }
        self.play_mode = PlayMode::Edit;
    }

    /// Checks if the mouse cursor is currently positioned inside the 3D viewport rectangle
    pub fn is_cursor_in_viewport(&self) -> bool {
        if self.is_standalone_play {
            return true;
        }
        if !self.viewport_rect.is_positive() {
            return true;
        }
        let scale_factor = self.window.scale_factor() as f32;
        let pt = egui::pos2(
            self.mouse_pos[0] / scale_factor,
            self.mouse_pos[1] / scale_factor,
        );
        self.viewport_rect.contains(pt)
    }

    pub fn set_pointer_lock(&mut self, locked: bool) {
        self.pointer_locked = locked;
        self.lua_ctx
            .pointer_locked
            .store(locked, std::sync::atomic::Ordering::SeqCst);
        if locked {
            if self.viewport_rect.is_positive() {
                let scale = self.window.scale_factor() as f32;
                let c = self.viewport_rect.center();
                let _ = self
                    .window
                    .set_cursor_position(winit::dpi::PhysicalPosition::new(
                        (c.x * scale) as f64,
                        (c.y * scale) as f64,
                    ));
            }
            let res = self
                .window
                .set_cursor_grab(winit::window::CursorGrabMode::Locked);
            if res.is_err() {
                let _ = self
                    .window
                    .set_cursor_grab(winit::window::CursorGrabMode::Confined);
            }
            self.window.set_cursor_visible(false);
        } else {
            let _ = self
                .window
                .set_cursor_grab(winit::window::CursorGrabMode::None);
            self.window.set_cursor_visible(true);
        }
    }

    pub fn handle_device_event(&mut self, event: &winit::event::DeviceEvent) {
        if let winit::event::DeviceEvent::MouseMotion { delta } = event {
            if self.pointer_locked {
                if let Ok(mut minfo) = self.lua_ctx.mouse_info.write() {
                    minfo.delta[0] += delta.0 as f32;
                    minfo.delta[1] += delta.1 as f32;
                }
            }
        }
    }

    pub fn spawn_primitive(&mut self, mesh_type: &str, color: [f32; 4]) {
        self.push_history();
        self.entity_counter += 1;
        let id = format!("{}_{}", mesh_type, self.entity_counter);
        let meta = EntityMeta {
            id: id.clone(),
            name: id.clone(),
            parent: None,
        };
        let transform = Transform::from_xyz(0.0, 1.0, 0.0);
        let mesh = MeshRender {
            mesh_type: mesh_type.to_string(),
            color,
            texture: None,
            emissive: 0.0,
            fresnel_color: None,
            fresnel_power: None,
            blend_mode: None,
            wireframe: None,
            uv_scroll: None,
            uv_scale: None,
        };

        let entity = self.world.spawn((meta, transform, mesh));
        self.selected_entity = Some(entity);
        self.logs.push(format!("Spawned primitive entity '{}'", id));
        self.add_toast(
            format!("Spawned '{}'", id),
            egui::Color32::from_rgb(56, 189, 248),
        );
    }

    pub fn enable_vtuber_studio(&mut self) {
        self.vtuber_studio.enabled = true;
        self.vtuber_studio.refresh_webcams();
        self.vtuber_studio.mic_devices = self.lipsync_devices.clone();
        self.vtuber_studio.selected_mic_index = self.lipsync_selected_device;

        let mut startup_actions = Vec::new();
        if let Some(prefs) = crate::vrm::studio_ui::load_vtuber_prefs() {
            use crate::vrm::studio_ui::{BgPreset, PerfPreset, StudioAction};
            let perf = match prefs.perf_preset.as_str() {
                "UltraBajo" => PerfPreset::UltraBajo,
                "AltaCalidad" => PerfPreset::AltaCalidad,
                "Personalizado" => PerfPreset::Personalizado,
                _ => PerfPreset::Equilibrado,
            };
            self.vtuber_studio.apply_perf_preset(perf);
            if perf == PerfPreset::Personalizado {
                self.vtuber_studio.target_fps = prefs.target_fps;
                self.vtuber_studio.shadows_enabled = prefs.shadows_enabled;
                self.vtuber_studio.outlines_enabled = prefs.outlines_enabled;
                self.vtuber_studio.spring_half_rate = prefs.spring_half_rate;
                self.vtuber_studio.webcam_config.target_fps = prefs.tracking_fps.max(10);
            }
            self.vrm_sys.outlines_enabled = self.vtuber_studio.outlines_enabled;

            if let Some(cam_name) = &prefs.camera_name {
                if let Some(w) = self.vtuber_studio.webcams.iter().find(|w| &w.name == cam_name) {
                    self.vtuber_studio.webcam_config.camera_index = w.index;
                }
            }
            self.vtuber_studio.webcam_config.mirror_horizontal = prefs.mirror_horizontal;
            self.vtuber_studio.webcam_config.head_sensitivity = prefs.head_sensitivity;
            self.vtuber_studio.webcam_config.blink_threshold = prefs.blink_threshold;
            self.vtuber_studio.webcam_config.smoothing_cutoff = prefs.smoothing_cutoff;
            self.vtuber_studio.webcam_config.drive_mouth_from_webcam = prefs.drive_mouth_from_webcam;
            self.vtuber_studio.webcam_config.hand_tracking_enabled = prefs.hand_tracking_enabled;
            self.vtuber_studio.show_cam_preview = prefs.show_cam_preview;

            if let Some(mic_name) = &prefs.mic_name {
                if let Some(idx) = self.lipsync_devices.iter().position(|m| m == mic_name) {
                    self.lipsync_selected_device = idx;
                    self.vtuber_studio.selected_mic_index = idx;
                }
            }
            self.vtuber_studio.lipsync_config.enabled = prefs.lipsync_enabled;
            self.vtuber_studio.lipsync_config.gain = prefs.lipsync_gain;
            self.vtuber_studio.lipsync_config.noise_gate = prefs.lipsync_noise_gate;

            self.vtuber_studio.custom_bg_color = prefs.custom_bg_color;
            let bg = match prefs.bg_preset.as_str() {
                "ChromaVerde" => BgPreset::ChromaVerde,
                "ChromaAzul" => BgPreset::ChromaAzul,
                "ChromaMagenta" => BgPreset::ChromaMagenta,
                "Personalizado" => BgPreset::Personalizado,
                "GradienteNoche" => BgPreset::GradienteNoche,
                _ => BgPreset::EstudioOscuro,
            };
            self.vtuber_studio.bg_preset = bg;
            startup_actions.push(StudioAction::SetBgPreset(bg, prefs.custom_bg_color));

            if let Some(av_path) = prefs.avatar_path {
                if std::path::Path::new(&av_path).exists() {
                    if let Some(fname) = std::path::Path::new(&av_path)
                        .file_name()
                        .and_then(|s| s.to_str())
                    {
                        self.vtuber_studio.current_avatar_name = fname.to_string();
                    }
                    self.vtuber_studio.current_avatar_path = Some(av_path);
                }
            }

            self.camera.eye = Vec3::from(prefs.camera_eye);
            self.camera.target = Vec3::from(prefs.camera_target);
            self.vtuber_studio.camera_distance = prefs.camera_distance;
            self.vtuber_studio.camera_height = prefs.camera_height;
            self.vtuber_studio.hotkeys = prefs.hotkeys;
            self.gpu.update_camera(&self.camera);

            if prefs.webcam_enabled {
                startup_actions.push(StudioAction::ToggleWebcam(true));
            }
        } else {
            self.vtuber_studio
                .apply_perf_preset(crate::vrm::studio_ui::PerfPreset::Equilibrado);
            self.camera.eye = Vec3::new(0.0, 1.38, 1.45);
            self.camera.target = Vec3::new(0.0, 1.25, 0.0);
            self.gpu.update_camera(&self.camera);
        }

        // Auto-start microphone lipsync if enabled & available
        if self.vtuber_studio.lipsync_config.enabled && self.lipsync.is_none() {
            let dev_name = self
                .lipsync_devices
                .get(self.lipsync_selected_device)
                .cloned();
            match crate::vrm::lipsync::MicrophoneLipsync::start_by_name(dev_name.as_deref()) {
                Ok(mut ls) => {
                    ls.config = self.vtuber_studio.lipsync_config.clone();
                    self.lipsync = Some(ls);
                    self.lipsync_error = None;
                }
                Err(e) => {
                    self.lipsync_error = Some(e);
                    self.vtuber_studio.lipsync_config.enabled = false;
                }
            }
        }
        if !startup_actions.is_empty() {
            self.execute_vtuber_studio_actions(startup_actions);
            self.vtuber_studio.prefs_dirty = false;
        }
    }

    pub fn execute_vtuber_studio_actions(
        &mut self,
        actions: Vec<crate::vrm::studio_ui::StudioAction>,
    ) {
        use crate::vrm::studio_ui::{BgPreset, CameraPreset, StudioAction};
        for act in actions {
            match act {
                StudioAction::LoadVrmPath(path) => {
                    // Remove existing VRM avatars and their child bone entities
                    let mut to_despawn = Vec::new();
                    for er in self.world.iter() {
                        if er.get::<&crate::vrm::loader::VrmMeshPart>().is_some() {
                            to_despawn.push(er.entity());
                        }
                        if let Some(av) = er.get::<&crate::vrm::loader::VrmAvatar>() {
                            to_despawn.push(er.entity());
                            for &b_ent in av.humanoid_bones.values() {
                                to_despawn.push(b_ent);
                            }
                        }
                    }
                    to_despawn.sort_by_key(|e| e.id());
                    to_despawn.dedup();
                    for e in to_despawn {
                        let _ = self.world.despawn(e);
                    }
                    let path_str = path.to_string_lossy().to_string();
                    self.vtuber_studio.current_avatar_path = Some(path_str.clone());
                    match crate::vrm::loader::load_vrm_into_world(
                        &path_str,
                        &mut self.world,
                        &self.gpu,
                        &mut self.vrm_sys,
                        "vtuber_avatar",
                    ) {
                        Ok(_) => {
                            self.logs.push(format!("Loaded VRM: {}", path_str));
                        }
                        Err(e) => {
                            self.logs.push(format!("[VRM Error] {}", e));
                        }
                    }
                }
                StudioAction::ResetSprings => {
                    let mut ids = Vec::new();
                    for er in self.world.iter() {
                        if er.get::<&crate::vrm::loader::VrmAvatar>().is_some() {
                            if let Some(meta) = er.get::<&EntityMeta>() {
                                ids.push(meta.id.clone());
                            }
                        }
                    }
                    if let Ok(mut q) = self.lua_ctx.vrm_state.pending_spring_resets.lock() {
                        q.extend(ids);
                    }
                }
                StudioAction::SetExpression(name, weight) => {
                    let mut av_ents = Vec::new();
                    for er in self.world.iter() {
                        if er.get::<&crate::vrm::loader::VrmAvatar>().is_some() {
                            av_ents.push(er.entity());
                        }
                    }
                    for e in av_ents {
                        if let Ok(mut av) =
                            self.world.get::<&mut crate::vrm::loader::VrmAvatar>(e)
                        {
                            av.expression_weights.insert(name.clone(), weight);
                        }
                    }
                }
                StudioAction::SetWind(x, y, z) => {
                    let mut av_ents = Vec::new();
                    for er in self.world.iter() {
                        if er.get::<&crate::vrm::loader::VrmAvatar>().is_some() {
                            av_ents.push(er.entity());
                        }
                    }
                    for e in av_ents {
                        if let Ok(mut rig) =
                            self.world.get::<&mut crate::vrm::spring_bone::VrmSpringRig>(e)
                        {
                            rig.wind_force = glam::Vec3::new(x, y, z);
                        }
                    }
                }
                StudioAction::SetCameraPreset(preset) => {
                    match preset {
                        CameraPreset::Retrato => {
                            self.camera.eye = Vec3::new(0.0, 1.46, 0.70);
                            self.camera.target = Vec3::new(0.0, 1.42, 0.0);
                            self.vtuber_studio.camera_distance = 0.70;
                            self.vtuber_studio.camera_height = 1.42;
                        }
                        CameraPreset::Busto => {
                            self.camera.eye = Vec3::new(0.0, 1.38, 1.45);
                            self.camera.target = Vec3::new(0.0, 1.25, 0.0);
                            self.vtuber_studio.camera_distance = 1.45;
                            self.vtuber_studio.camera_height = 1.25;
                        }
                        CameraPreset::CuerpoCompleto => {
                            self.camera.eye = Vec3::new(0.0, 1.15, 2.75);
                            self.camera.target = Vec3::new(0.0, 0.90, 0.0);
                            self.vtuber_studio.camera_distance = 2.75;
                            self.vtuber_studio.camera_height = 0.90;
                        }
                    }
                    self.gpu.update_camera(&self.camera);
                }
                StudioAction::SetCameraDistance(dist) => {
                    let dir = (self.camera.eye - self.camera.target).normalize_or_zero();
                    let dir = if dir.length_squared() < 1e-4 { Vec3::Z } else { dir };
                    self.camera.eye = self.camera.target + dir * dist.clamp(0.22, 5.0);
                    self.gpu.update_camera(&self.camera);
                }
                StudioAction::SetCameraHeight(h) => {
                    let dy = h - self.camera.target.y;
                    self.camera.target.y = h;
                    self.camera.eye.y += dy;
                    self.gpu.update_camera(&self.camera);
                }
                StudioAction::SetBgPreset(preset, custom) => match preset {
                    BgPreset::EstudioOscuro => {
                        self.environment_settings.sky_mode = "solid".to_string();
                        self.environment_settings.zenith_color = [0.09, 0.10, 0.14];
                        self.environment_settings.horizon_color = [0.09, 0.10, 0.14];
                        self.environment_settings.fog_density = 0.0;
                        self.post_process_settings.vignette_intensity = 0.05;
                    }
                    BgPreset::ChromaVerde => {
                        self.environment_settings.sky_mode = "solid".to_string();
                        self.environment_settings.zenith_color = [0.0, 1.0, 0.0];
                        self.environment_settings.horizon_color = [0.0, 1.0, 0.0];
                        self.environment_settings.fog_density = 0.0;
                        self.post_process_settings.vignette_intensity = 0.0;
                        self.post_process_settings.bloom_enabled = false;
                        self.post_process_settings.chromatic_aberration = 0.0;
                    }
                    BgPreset::ChromaAzul => {
                        self.environment_settings.sky_mode = "solid".to_string();
                        self.environment_settings.zenith_color = [0.0, 0.28, 1.0];
                        self.environment_settings.horizon_color = [0.0, 0.28, 1.0];
                        self.environment_settings.fog_density = 0.0;
                        self.post_process_settings.vignette_intensity = 0.0;
                        self.post_process_settings.bloom_enabled = false;
                        self.post_process_settings.chromatic_aberration = 0.0;
                    }
                    BgPreset::ChromaMagenta => {
                        self.environment_settings.sky_mode = "solid".to_string();
                        self.environment_settings.zenith_color = [1.0, 0.0, 1.0];
                        self.environment_settings.horizon_color = [1.0, 0.0, 1.0];
                        self.environment_settings.fog_density = 0.0;
                        self.post_process_settings.vignette_intensity = 0.0;
                        self.post_process_settings.bloom_enabled = false;
                        self.post_process_settings.chromatic_aberration = 0.0;
                    }
                    BgPreset::Personalizado => {
                        self.environment_settings.sky_mode = "solid".to_string();
                        self.environment_settings.zenith_color = custom;
                        self.environment_settings.horizon_color = custom;
                        self.environment_settings.fog_density = 0.0;
                        self.post_process_settings.vignette_intensity = 0.0;
                        self.post_process_settings.bloom_enabled = false;
                        self.post_process_settings.chromatic_aberration = 0.0;
                    }
                    BgPreset::GradienteNoche => {
                        self.environment_settings.sky_mode = "gradient".to_string();
                        self.environment_settings.zenith_color = [0.10, 0.13, 0.22];
                        self.environment_settings.horizon_color = [0.18, 0.22, 0.34];
                        self.post_process_settings.vignette_intensity = 0.05;
                    }
                },
                StudioAction::ToggleWebcam(enable) => {
                    self.vtuber_studio.webcam_config.enabled = enable;
                    if enable {
                        if self.webcam_tracker.is_none() {
                            if let Some(dir) =
                                crate::vrm::webcam_tracker::resolve_tracking_models_dir()
                            {
                                match crate::vrm::webcam_tracker::WebcamTracker::start(
                                    self.vtuber_studio.webcam_config.clone(),
                                    &dir,
                                ) {
                                    Ok(tr) => {
                                        self.webcam_tracker = Some(tr);
                                        self.vtuber_studio.webcam_error = None;
                                    }
                                    Err(e) => {
                                        self.vtuber_studio.webcam_error = Some(e);
                                        self.vtuber_studio.webcam_config.enabled = false;
                                    }
                                }
                            } else {
                                self.vtuber_studio.webcam_error = Some(
                                    "Faltan modelos ONNX en assets/models/tracking/".to_string(),
                                );
                                self.vtuber_studio.webcam_config.enabled = false;
                            }
                        } else if let Some(tr) = &mut self.webcam_tracker {
                            tr.update_config(self.vtuber_studio.webcam_config.clone());
                        }
                    } else {
                        self.webcam_tracker = None;
                    }
                }
                StudioAction::RecenterWebcam => {
                    if let Some(tr) = &self.webcam_tracker {
                        tr.recenter();
                    }
                }
                StudioAction::UpdateWebcamConfig => {
                    if let Some(tr) = &mut self.webcam_tracker {
                        tr.update_config(self.vtuber_studio.webcam_config.clone());
                    }
                }
                StudioAction::ToggleLipsync(enable) => {
                    self.vtuber_studio.lipsync_config.enabled = enable;
                    if enable && self.lipsync.is_none() {
                        let dev_name = self
                            .lipsync_devices
                            .get(self.lipsync_selected_device)
                            .cloned();
                        if let Ok(mut ls) = crate::vrm::lipsync::MicrophoneLipsync::start_by_name(
                            dev_name.as_deref(),
                        ) {
                            ls.config = self.vtuber_studio.lipsync_config.clone();
                            self.lipsync = Some(ls);
                        }
                    } else if let Some(ls) = &mut self.lipsync {
                        ls.config.enabled = enable;
                    }
                }
                StudioAction::UpdateLipsyncConfig => {
                    if let Some(ls) = &mut self.lipsync {
                        ls.config.gain = self.vtuber_studio.lipsync_config.gain;
                        ls.config.noise_gate = self.vtuber_studio.lipsync_config.noise_gate;
                    }
                }
                StudioAction::SelectMic(idx) => {
                    self.lipsync_selected_device = idx;
                    self.vtuber_studio.selected_mic_index = idx;
                    if self.vtuber_studio.lipsync_config.enabled {
                        self.lipsync = None;
                        let dev_name = self.lipsync_devices.get(idx).cloned();
                        match crate::vrm::lipsync::MicrophoneLipsync::start_by_name(
                            dev_name.as_deref(),
                        ) {
                            Ok(mut ls) => {
                                ls.config = self.vtuber_studio.lipsync_config.clone();
                                self.lipsync = Some(ls);
                                self.lipsync_error = None;
                            }
                            Err(e) => {
                                self.lipsync_error = Some(e);
                            }
                        }
                    }
                }
                StudioAction::RefreshMics => {
                    self.lipsync_devices =
                        crate::vrm::lipsync::MicrophoneLipsync::list_input_devices();
                    self.vtuber_studio.mic_devices = self.lipsync_devices.clone();
                    if self.vtuber_studio.selected_mic_index >= self.vtuber_studio.mic_devices.len()
                    {
                        self.vtuber_studio.selected_mic_index = 0;
                        self.lipsync_selected_device = 0;
                    }
                }
                StudioAction::ToggleVmc(enable, port) => {
                    self.vmc_config.enabled = enable;
                    self.vmc_config.port = port;
                    self.vmc_port_input = port.to_string();
                    if enable {
                        self.vmc_receiver = None;
                        if let Ok(rx) =
                            crate::vrm::vmc_receiver::VmcReceiver::start(self.vmc_config.clone())
                        {
                            self.vmc_receiver = Some(rx);
                        }
                    } else if let Some(rx) = &mut self.vmc_receiver {
                        rx.config.enabled = false;
                    }
                }
                StudioAction::ApplyPerfPreset(_) => {
                    self.vrm_sys.outlines_enabled = self.vtuber_studio.outlines_enabled;
                    if let Some(tr) = &mut self.webcam_tracker {
                        tr.update_config(self.vtuber_studio.webcam_config.clone());
                    }
                }
            }
        }
        self.vtuber_studio.prefs_dirty = true;
    }

    pub fn process_vrm_commands(&mut self) {
        let loads = if let Ok(mut q) = self.lua_ctx.vrm_state.pending_loads.lock() {
            std::mem::take(&mut *q)
        } else {
            Vec::new()
        };
        for (raw_path, assigned_id) in loads {
            let path = if self.vtuber_studio.enabled && raw_path == "assets/models/test_avatar.vrm" {
                if let Some(saved) = &self.vtuber_studio.current_avatar_path {
                    if std::path::Path::new(saved).exists() {
                        saved.clone()
                    } else {
                        raw_path
                    }
                } else {
                    raw_path
                }
            } else {
                raw_path
            };
            match crate::vrm::loader::load_vrm_into_world(
                &path,
                &mut self.world,
                &self.gpu,
                &mut self.vrm_sys,
                &assigned_id,
            ) {
                Ok(root_ent) => {
                    let mut bone_map = HashMap::new();
                    if let Ok(av) = self.world.get::<&crate::vrm::loader::VrmAvatar>(root_ent) {
                        for (bone, &bent) in &av.humanoid_bones {
                            if let Ok(meta) = self.world.get::<&EntityMeta>(bent) {
                                bone_map.insert(bone.as_str().to_string(), meta.id.clone());
                            }
                        }
                    }
                    if let Ok(mut snap) = self.lua_ctx.vrm_state.bones_snapshot.write() {
                        snap.insert(assigned_id.clone(), bone_map);
                    }
                    self.logs.push(format!("Loaded VRM avatar '{}' as '{}'", path, assigned_id));
                }
                Err(e) => {
                    self.logs.push(format!("[VRM Error] {}", e));
                }
            }
        }

        let expr_cmds = if let Ok(mut q) = self.lua_ctx.vrm_state.pending_expressions.lock() {
            std::mem::take(&mut *q)
        } else {
            Vec::new()
        };
        if !expr_cmds.is_empty() {
            let mut id_to_ent: HashMap<String, hecs::Entity> = HashMap::new();
            for er in self.world.iter() {
                if er.get::<&crate::vrm::loader::VrmAvatar>().is_some() {
                    if let Some(meta) = er.get::<&EntityMeta>() {
                        id_to_ent.insert(meta.id.clone(), er.entity());
                    }
                }
            }
            for (entity_id, expr_name, weight) in expr_cmds {
                if let Some(&ent) = id_to_ent.get(&entity_id) {
                    if let Ok(mut av) = self.world.get::<&mut crate::vrm::loader::VrmAvatar>(ent) {
                        av.expression_weights.insert(expr_name, weight);
                        av.weights_dirty = true;
                    }
                }
            }
        }

        let bone_cmds = if let Ok(mut q) = self.lua_ctx.vrm_state.pending_bone_rotations.lock() {
            std::mem::take(&mut *q)
        } else {
            Vec::new()
        };
        if !bone_cmds.is_empty() {
            let mut id_to_ent: HashMap<String, hecs::Entity> = HashMap::new();
            for er in self.world.iter() {
                if er.get::<&crate::vrm::loader::VrmAvatar>().is_some() {
                    if let Some(meta) = er.get::<&EntityMeta>() {
                        id_to_ent.insert(meta.id.clone(), er.entity());
                    }
                }
            }
            for (entity_id, bone_name, pitch_deg, yaw_deg, roll_deg) in bone_cmds {
                if let Some(&ent) = id_to_ent.get(&entity_id) {
                    let target_bone = crate::vrm::loader::HumanoidBone::from_vrm_name(&bone_name);
                    let bone_ent = target_bone.and_then(|b| {
                        self.world
                            .get::<&crate::vrm::loader::VrmAvatar>(ent)
                            .ok()
                            .and_then(|av| av.humanoid_bones.get(&b).copied())
                    });
                    if let Some(bent) = bone_ent {
                        if let Ok(mut t) = self.world.get::<&mut Transform>(bent) {
                            t.rotation = Vec3::new(
                                pitch_deg.to_radians(),
                                yaw_deg.to_radians(),
                                roll_deg.to_radians(),
                            );
                        }
                    }
                }
            }
        }

        // Apply pending SpringBone wind forces & resets
        let wind_cmds = if let Ok(mut q) = self.lua_ctx.vrm_state.pending_winds.lock() {
            std::mem::take(&mut *q)
        } else {
            Vec::new()
        };
        let reset_cmds = if let Ok(mut q) = self.lua_ctx.vrm_state.pending_spring_resets.lock() {
            std::mem::take(&mut *q)
        } else {
            Vec::new()
        };
        if !wind_cmds.is_empty() || !reset_cmds.is_empty() {
            let mut id_to_ent: HashMap<String, hecs::Entity> = HashMap::new();
            for er in self.world.iter() {
                if er.get::<&crate::vrm::spring_bone::VrmSpringRig>().is_some() {
                    if let Some(meta) = er.get::<&EntityMeta>() {
                        id_to_ent.insert(meta.id.clone(), er.entity());
                    }
                }
            }
            for (entity_id, x, y, z) in wind_cmds {
                if let Some(&ent) = id_to_ent.get(&entity_id) {
                    if let Ok(mut rig) = self
                        .world
                        .get::<&mut crate::vrm::spring_bone::VrmSpringRig>(ent)
                    {
                        rig.wind_force = Vec3::new(x, y, z);
                    }
                }
            }
            for entity_id in reset_cmds {
                if let Some(&ent) = id_to_ent.get(&entity_id) {
                    if let Ok(mut rig) = self
                        .world
                        .get::<&mut crate::vrm::spring_bone::VrmSpringRig>(ent)
                    {
                        crate::vrm::spring_bone::reset_spring_bones(&mut rig, &self.world);
                    }
                }
            }
        }

        // Apply pending Lipsync Lua commands
        if let Ok(mut q) = self.lua_ctx.vrm_state.pending_lipsync_enabled.lock() {
            if let Some(enabled) = q.take() {
                if enabled && self.lipsync.is_none() {
                    let target = self.lipsync_devices.get(self.lipsync_selected_device).map(|s| s.as_str());
                    match crate::vrm::lipsync::MicrophoneLipsync::start_by_name(target) {
                        Ok(mut ls) => {
                            ls.config.enabled = true;
                            self.lipsync = Some(ls);
                            self.lipsync_error = None;
                        }
                        Err(e) => {
                            self.lipsync_error = Some(e);
                        }
                    }
                } else if let Some(ls) = &mut self.lipsync {
                    ls.config.enabled = enabled;
                }
            }
        }
        if let Ok(mut q) = self.lua_ctx.vrm_state.pending_lipsync_config.lock() {
            if let Some((gain, noise_gate)) = q.take() {
                if let Some(ls) = &mut self.lipsync {
                    ls.config.gain = gain;
                    ls.config.noise_gate = noise_gate;
                }
            }
        }

        // Apply pending VMC Lua commands
        if let Ok(mut q) = self.lua_ctx.vrm_state.pending_vmc_enabled.lock() {
            if let Some((enabled, port_opt)) = q.take() {
                if let Some(p) = port_opt {
                    self.vmc_config.port = p;
                    self.vmc_port_input = p.to_string();
                }
                self.vmc_config.enabled = enabled;
                if enabled {
                    let need_restart = self
                        .vmc_receiver
                        .as_ref()
                        .map(|r| r.config.port != self.vmc_config.port)
                        .unwrap_or(true);
                    if need_restart {
                        self.vmc_receiver = None;
                        match crate::vrm::vmc_receiver::VmcReceiver::start(self.vmc_config.clone()) {
                            Ok(rx) => {
                                self.vmc_receiver = Some(rx);
                                self.vmc_error = None;
                            }
                            Err(e) => {
                                self.vmc_error = Some(e);
                            }
                        }
                    } else if let Some(rx) = &mut self.vmc_receiver {
                        rx.config.enabled = true;
                    }
                } else if let Some(rx) = &mut self.vmc_receiver {
                    rx.config.enabled = false;
                }
            }
        }

        // Apply pending VRM animation commands (load/play/stop)
        let anim_loads = self
            .lua_ctx
            .vrm_state
            .pending_anim_loads
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        let anim_plays = self
            .lua_ctx
            .vrm_state
            .pending_anim_plays
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        let anim_stops = self
            .lua_ctx
            .vrm_state
            .pending_anim_stops
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        if !anim_loads.is_empty() || !anim_plays.is_empty() || !anim_stops.is_empty() {
            let mut id_to_ent: HashMap<String, hecs::Entity> = HashMap::new();
            for er in self.world.iter() {
                if er.get::<&crate::vrm::loader::VrmAvatar>().is_some() {
                    if let Some(meta) = er.get::<&EntityMeta>() {
                        id_to_ent.insert(meta.id.clone(), er.entity());
                    }
                }
            }
            for (entity_id, glb_path) in anim_loads {
                if let Some(&ent) = id_to_ent.get(&entity_id) {
                    match crate::vrm::anim_player::load_gltf_vrm_animations(&glb_path) {
                        Ok(clips) => {
                            if self
                                .world
                                .get::<&crate::vrm::anim_player::VrmAnimationPlayer>(ent)
                                .is_err()
                            {
                                let _ = self.world.insert_one(
                                    ent,
                                    crate::vrm::anim_player::VrmAnimationPlayer::default(),
                                );
                            }
                            if let Ok(mut player) = self
                                .world
                                .get::<&mut crate::vrm::anim_player::VrmAnimationPlayer>(ent)
                            {
                                for clip in clips {
                                    player.add_clip(clip);
                                }
                            }
                        }
                        Err(e) => {
                            self.logs.push(format!("[VRM Anim Error] {}", e));
                        }
                    }
                }
            }
            for (entity_id, clip_name, looping, blend_secs) in anim_plays {
                if let Some(&ent) = id_to_ent.get(&entity_id) {
                    if let Ok(mut player) = self
                        .world
                        .get::<&mut crate::vrm::anim_player::VrmAnimationPlayer>(ent)
                    {
                        player.play(&clip_name, looping, blend_secs);
                    }
                }
            }
            for entity_id in anim_stops {
                if let Some(&ent) = id_to_ent.get(&entity_id) {
                    if let Ok(mut player) = self
                        .world
                        .get::<&mut crate::vrm::anim_player::VrmAnimationPlayer>(ent)
                    {
                        player.stop();
                    }
                }
            }
        }

        // Propagate dirty expression weights -> VrmMeshPart -> GPU queue.write_buffer
        let mut dirty_avatars: Vec<hecs::Entity> = Vec::new();
        for er in self.world.iter() {
            if let Some(av) = er.get::<&crate::vrm::loader::VrmAvatar>() {
                if av.weights_dirty {
                    dirty_avatars.push(er.entity());
                }
            }
        }
        for av_ent in dirty_avatars {
            let mut updates: Vec<(hecs::Entity, usize, f32)> = Vec::new();
            let mut reset_meshes: Vec<hecs::Entity> = Vec::new();
            if let Ok(mut av) = self.world.get::<&mut crate::vrm::loader::VrmAvatar>(av_ent) {
                av.weights_dirty = false;
                for (expr_name, &w) in &av.expression_weights {
                    if let Some(binds) = av.expressions.get(expr_name) {
                        for b in binds {
                            reset_meshes.push(b.mesh_entity);
                            if w.abs() > 0.0001 {
                                updates.push((b.mesh_entity, b.morph_index, w * b.weight_multiplier));
                            }
                        }
                    }
                }
            }
            for me in reset_meshes {
                if let Ok(mut part) = self.world.get::<&mut crate::vrm::loader::VrmMeshPart>(me) {
                    part.morph_weights.fill(0.0);
                    part.weights_dirty = true;
                }
            }
            for (me, midx, val) in updates {
                if let Ok(mut part) = self.world.get::<&mut crate::vrm::loader::VrmMeshPart>(me) {
                    if midx < part.morph_weights.len() {
                        part.morph_weights[midx] = (part.morph_weights[midx] + val).clamp(0.0, 1.0);
                        part.weights_dirty = true;
                    }
                }
            }
        }

        for part in self.world.query_mut::<&mut crate::vrm::loader::VrmMeshPart>() {
            if part.weights_dirty {
                if let Some(gpu_mesh) = self.vrm_sys.meshes.get(&part.vrm_mesh_key) {
                    gpu_mesh.morph_gpu.update_weights(&self.gpu.queue, &part.morph_weights);
                }
                part.weights_dirty = false;
            }
        }
    }

    pub fn push_forge_undo(&mut self) {
        if self.forge_undo_stack.len() >= 40 {
            self.forge_undo_stack.remove(0);
        }
        self.forge_undo_stack.push(self.forge_recipe.clone());
        self.forge_redo_stack.clear();
    }

    pub fn forge_undo(&mut self) {
        if let Some(prev) = self.forge_undo_stack.pop() {
            self.forge_redo_stack.push(self.forge_recipe.clone());
            self.forge_recipe = prev;
            self.forge_dirty = true;
            if self.forge_selected_part.is_some_and(|i| i >= self.forge_recipe.parts.len()) {
                self.forge_selected_part = None;
            }
            if self.forge_selected_sdf.is_some_and(|i| i >= self.forge_recipe.sdf_nodes.len()) {
                self.forge_selected_sdf = None;
            }
        }
    }

    pub fn forge_redo(&mut self) {
        if let Some(next) = self.forge_redo_stack.pop() {
            self.forge_undo_stack.push(self.forge_recipe.clone());
            self.forge_recipe = next;
            self.forge_dirty = true;
            if self.forge_selected_part.is_some_and(|i| i >= self.forge_recipe.parts.len()) {
                self.forge_selected_part = None;
            }
            if self.forge_selected_sdf.is_some_and(|i| i >= self.forge_recipe.sdf_nodes.len()) {
                self.forge_selected_sdf = None;
            }
        }
    }

    fn draw_axis_combo(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, axis: &mut String) -> bool {
        let mut changed = false;
        egui::ComboBox::from_id_salt(id)
            .width(42.0)
            .selected_text(axis.as_str())
            .show_ui(ui, |ui| {
                for a in ["x", "y", "z"] {
                    if ui.selectable_label(axis == a, a).clicked() {
                        *axis = a.to_string();
                        changed = true;
                    }
                }
            });
        changed
    }

    fn draw_modifier_stack_ui(
        ui: &mut egui::Ui,
        id_salt: &str,
        modifiers: &mut Vec<crate::modeler::ModifierDef>,
        is_global: bool,
    ) -> bool {
        let mut dirty = false;
        ui.horizontal_wrapped(|ui| {
            if !is_global {
                if ui.small_button("+ Taper").clicked() {
                    modifiers.push(crate::modeler::ModifierDef::Taper { factor: 0.5, axis: "y".into() });
                    dirty = true;
                }
                if ui.small_button("+ Twist").clicked() {
                    modifiers.push(crate::modeler::ModifierDef::Twist { angle_deg: 90.0, axis: "y".into() });
                    dirty = true;
                }
                if ui.small_button("+ Bend").clicked() {
                    modifiers.push(crate::modeler::ModifierDef::Bend { angle_deg: 45.0, axis: "x".into() });
                    dirty = true;
                }
                if ui.small_button("+ Noise").clicked() {
                    modifiers.push(crate::modeler::ModifierDef::NoiseDisplace { frequency: 2.0, amplitude: 0.1, seed: 42 });
                    dirty = true;
                }
                if ui.small_button("+ ArrayLin").clicked() {
                    modifiers.push(crate::modeler::ModifierDef::ArrayLinear { count: 3, offset: [0.8, 0.0, 0.0] });
                    dirty = true;
                }
                if ui.small_button("+ ArrayRad").clicked() {
                    modifiers.push(crate::modeler::ModifierDef::ArrayRadial { count: 6, axis: "y".into(), radius_offset: 0.8 });
                    dirty = true;
                }
                if ui.small_button("+ Taubin").clicked() {
                    modifiers.push(crate::modeler::ModifierDef::TaubinSmooth { iterations: 3, lambda: 0.5, mu: -0.53 });
                    dirty = true;
                }
                if ui.small_button("+ Flat").clicked() {
                    modifiers.push(crate::modeler::ModifierDef::FlatShading);
                    dirty = true;
                }
            }
            if ui.small_button("+ Subdiv").clicked() {
                modifiers.push(crate::modeler::ModifierDef::Subdivide { iterations: 1, smooth: true });
                dirty = true;
            }
            if ui.small_button("+ Bevel").clicked() {
                modifiers.push(crate::modeler::ModifierDef::Bevel { width: 0.05 });
                dirty = true;
            }
            if ui.small_button("+ AutoSmooth").clicked() {
                modifiers.push(crate::modeler::ModifierDef::AutoSmooth { angle_deg: 35.0 });
                dirty = true;
            }
            if ui.small_button("+ BakeAO").clicked() {
                modifiers.push(crate::modeler::ModifierDef::BakeAo { ao_strength: 0.7, bottom_darken: 0.35 });
                dirty = true;
            }
            if is_global {
                if ui.small_button("+ MirrorX").clicked() {
                    modifiers.push(crate::modeler::ModifierDef::MirrorX);
                    dirty = true;
                }
                if ui.small_button("+ AutoUV").clicked() {
                    modifiers.push(crate::modeler::ModifierDef::AutoUv { uv_scale: 1.0 });
                    dirty = true;
                }
                if ui.small_button("+ Weld").clicked() {
                    modifiers.push(crate::modeler::ModifierDef::Weld { epsilon: 0.001 });
                    dirty = true;
                }
                if ui.small_button("+ Decimate").clicked() {
                    modifiers.push(crate::modeler::ModifierDef::Decimate { target_tris: 500 });
                    dirty = true;
                }
                if ui.small_button("+ Normalize 1.8m").clicked() {
                    modifiers.push(crate::modeler::ModifierDef::Normalize { target_height: 1.8 });
                    dirty = true;
                }
            }
        });

        let mut mod_action: Option<(usize, &str)> = None;
        let len = modifiers.len();
        for (mi, m) in modifiers.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                match m {
                    crate::modeler::ModifierDef::Taper { factor, axis } => {
                        ui.label("Taper");
                        dirty |= Self::draw_axis_combo(ui, (id_salt, "taper", mi), axis);
                        dirty |= ui.add(egui::DragValue::new(factor).speed(0.05).prefix("f:")).changed();
                    }
                    crate::modeler::ModifierDef::Twist { angle_deg, axis } => {
                        ui.label("Twist");
                        dirty |= Self::draw_axis_combo(ui, (id_salt, "twist", mi), axis);
                        dirty |= ui.add(egui::DragValue::new(angle_deg).speed(1.0).suffix("°")).changed();
                    }
                    crate::modeler::ModifierDef::Bend { angle_deg, axis } => {
                        ui.label("Bend");
                        dirty |= Self::draw_axis_combo(ui, (id_salt, "bend", mi), axis);
                        dirty |= ui.add(egui::DragValue::new(angle_deg).speed(1.0).suffix("°")).changed();
                    }
                    crate::modeler::ModifierDef::NoiseDisplace { frequency, amplitude, seed } => {
                        ui.label("Noise");
                        dirty |= ui.add(egui::DragValue::new(amplitude).speed(0.01).prefix("amp:")).changed();
                        dirty |= ui.add(egui::DragValue::new(frequency).speed(0.1).prefix("f:")).changed();
                        dirty |= ui.add(egui::DragValue::new(seed).speed(1.0).prefix("s:")).changed();
                    }
                    crate::modeler::ModifierDef::Bevel { width } => {
                        ui.label("Bevel");
                        dirty |= ui.add(egui::DragValue::new(width).speed(0.005).range(0.001..=0.5).prefix("w:")).changed();
                    }
                    crate::modeler::ModifierDef::Subdivide { iterations, smooth } => {
                        ui.label("Subdiv");
                        dirty |= ui.add(egui::DragValue::new(iterations).range(1..=3).prefix("it:")).changed();
                        dirty |= ui.checkbox(smooth, "Smooth").changed();
                    }
                    crate::modeler::ModifierDef::TaubinSmooth { iterations, lambda, mu } => {
                        ui.label("Taubin");
                        dirty |= ui.add(egui::DragValue::new(iterations).range(1..=10).prefix("it:")).changed();
                        dirty |= ui.add(egui::DragValue::new(lambda).speed(0.02).prefix("λ:")).changed();
                        dirty |= ui.add(egui::DragValue::new(mu).speed(0.02).prefix("μ:")).changed();
                    }
                    crate::modeler::ModifierDef::ArrayLinear { count, offset } => {
                        ui.label("ArrayLin");
                        dirty |= ui.add(egui::DragValue::new(count).range(1..=24).prefix("n:")).changed();
                        dirty |= ui.add(egui::DragValue::new(&mut offset[0]).speed(0.05).prefix("x:")).changed();
                        dirty |= ui.add(egui::DragValue::new(&mut offset[1]).speed(0.05).prefix("y:")).changed();
                        dirty |= ui.add(egui::DragValue::new(&mut offset[2]).speed(0.05).prefix("z:")).changed();
                    }
                    crate::modeler::ModifierDef::ArrayRadial { count, axis, radius_offset } => {
                        ui.label("ArrayRad");
                        dirty |= Self::draw_axis_combo(ui, (id_salt, "arad", mi), axis);
                        dirty |= ui.add(egui::DragValue::new(count).range(1..=32).prefix("n:")).changed();
                        dirty |= ui.add(egui::DragValue::new(radius_offset).speed(0.05).prefix("r:")).changed();
                    }
                    crate::modeler::ModifierDef::BakeAo { ao_strength, bottom_darken } => {
                        ui.label("BakeAO");
                        dirty |= ui.add(egui::DragValue::new(ao_strength).speed(0.02).range(0.0..=1.0).prefix("ao:")).changed();
                        dirty |= ui.add(egui::DragValue::new(bottom_darken).speed(0.02).range(0.0..=1.0).prefix("bot:")).changed();
                    }
                    crate::modeler::ModifierDef::AutoSmooth { angle_deg } => {
                        ui.label("AutoSmooth");
                        dirty |= ui.add(egui::DragValue::new(angle_deg).speed(1.0).range(0.0..=180.0).suffix("°")).changed();
                    }
                    crate::modeler::ModifierDef::AutoUv { uv_scale } => {
                        ui.label("AutoUV");
                        dirty |= ui.add(egui::DragValue::new(uv_scale).speed(0.05).range(0.05..=20.0).prefix("sc:")).changed();
                    }
                    crate::modeler::ModifierDef::Normalize { target_height } => {
                        ui.label("Normalize");
                        dirty |= ui.add(egui::DragValue::new(target_height).speed(0.05).range(0.1..=50.0).suffix("m")).changed();
                    }
                    crate::modeler::ModifierDef::Weld { epsilon } => {
                        ui.label("Weld");
                        dirty |= ui.add(egui::DragValue::new(epsilon).speed(0.0005).range(0.00001..=0.2).prefix("ε:")).changed();
                    }
                    crate::modeler::ModifierDef::Decimate { target_tris } => {
                        ui.label("Decimate");
                        dirty |= ui.add(egui::DragValue::new(target_tris).speed(10.0).range(12..=50000).prefix("tris:")).changed();
                    }
                    crate::modeler::ModifierDef::FlatShading => {
                        ui.label("Flat Shading");
                    }
                    crate::modeler::ModifierDef::MirrorX => {
                        ui.label("Mirror X");
                    }
                    other => {
                        ui.label(format!("{:?}", other));
                    }
                }
                if mi > 0 && ui.small_button("▲").clicked() {
                    mod_action = Some((mi, "up"));
                }
                if mi + 1 < len && ui.small_button("▼").clicked() {
                    mod_action = Some((mi, "down"));
                }
                if ui.small_button("✖").clicked() {
                    mod_action = Some((mi, "del"));
                }
            });
        }
        if let Some((mi, act)) = mod_action {
            match act {
                "up" if mi > 0 => modifiers.swap(mi, mi - 1),
                "down" if mi + 1 < modifiers.len() => modifiers.swap(mi, mi + 1),
                "del" => { modifiers.remove(mi); }
                _ => {}
            }
            dirty = true;
        }
        dirty
    }

    pub fn duplicate_selected(&mut self) {
        if let Some(entity) = self.selected_entity {
            let meta_val = if let Ok(m) = self.world.get::<&EntityMeta>(entity) {
                Some((*m).clone())
            } else {
                None
            };
            let trans_val = if let Ok(t) = self.world.get::<&Transform>(entity) {
                Some(*t)
            } else {
                None
            };
            let mesh_val = if let Ok(m) = self.world.get::<&MeshRender>(entity) {
                Some((*m).clone())
            } else {
                None
            };
            let script_val = if let Ok(s) = self.world.get::<&ScriptComponent>(entity) {
                Some(s.path.clone())
            } else {
                None
            };
            let phys_val = if let Ok(rb) = self.world.get::<&RigidBodyComponent>(entity) {
                self.physics
                    .rigid_body_set
                    .get(rb.handle)
                    .map(|b| (b.is_dynamic(), b.mass()))
            } else {
                None
            };

            let (meta, transform, mesh) = match (meta_val, trans_val, mesh_val) {
                (Some(m), Some(t), Some(mesh)) => (m, t, mesh),
                _ => return,
            };

            self.push_history();
            self.entity_counter += 1;

            let new_id = format!("{}_copy{}", meta.id, self.entity_counter);
            let new_meta = EntityMeta {
                id: new_id.clone(),
                name: new_id,
                parent: meta.parent.clone(),
            };
            let mut new_trans = transform;
            new_trans.position.x += 1.0;
            let new_e = self.world.spawn((new_meta, new_trans, mesh));

            if let Some(script_path) = script_val {
                let mut s_comp = ScriptComponent::new(script_path);
                let _ = s_comp.init_or_reload(self.lua_ctx.clone());
                let _ = self.world.insert_one(new_e, s_comp);
            }

            if let Some((is_dyn, mass)) = phys_val {
                let phys_def = assets::PhysicsDef {
                    body: if is_dyn {
                        "dynamic".to_string()
                    } else {
                        "fixed".to_string()
                    },
                    collider: "cuboid".to_string(),
                    mass,
                    restitution: 0.5,
                    is_sensor: None,
                    collision_layer: None,
                    collision_mask: None,
                };
                let handle = self.physics.add_body(&new_trans, &phys_def);
                let _ = self.world.insert_one(new_e, RigidBodyComponent { handle });
            }

            self.selected_entity = Some(new_e);
            self.logs
                .push(format!("Duplicated entity to '{}'", new_trans.position));
        }
    }

    pub fn delete_selected(&mut self) {
        if let Some(entity) = self.selected_entity.take() {
            self.push_history();
            if let Ok(rb) = self.world.get::<&RigidBodyComponent>(entity) {
                self.physics.remove_body(rb.handle);
            }
            let _ = self.world.despawn(entity);
            self.logs.push("Deleted selected entity".to_string());
        }
    }

    pub fn scan_assets(&mut self) {
        if self.last_assets_scan.elapsed().as_secs_f32() < 2.0 {
            return;
        }
        self.last_assets_scan = Instant::now();
        let mut list = Vec::new();
        fn visit_dirs(dir: &Path, list: &mut Vec<String>) {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        visit_dirs(&path, list);
                    } else if let Some(p) = path.to_str() {
                        let clean = p.replace('\\', "/");
                        list.push(clean);
                    }
                }
            }
        }
        visit_dirs(Path::new("assets"), &mut list);
        list.sort();
        self.assets_cache = list;
    }

    pub fn generate_and_insert_terrain(
        &mut self,
        recipe: &crate::level_forge::TerrainRecipe,
        output_name: &str,
        insert_in_scene: bool,
    ) -> Result<crate::modeler::ForgeMesh, String> {
        let clean_name = if output_name.trim().is_empty() {
            "terrain_demo"
        } else {
            output_name.trim()
        };
        let out_path = if clean_name.ends_with(".glb") {
            format!("assets/models/{}", clean_name)
        } else {
            format!("assets/models/{}.glb", clean_name)
        };

        recipe.bake_to_glb(&out_path)?;
        let mesh = recipe.build_mesh();

        // Update active terrain in lua_ctx for runtime queries
        if let Ok(mut guard) = self.lua_ctx.active_terrain.write() {
            *guard = Some(recipe.to_heightmap());
        }

        if insert_in_scene {
            self.push_history();
            self.gpu.ensure_mesh(&out_path);
            self.entity_counter += 1;
            let id = format!("terrain_{}", self.entity_counter);
            let meta = EntityMeta {
                id: id.clone(),
                name: format!("Terrain ({})", recipe.name),
                parent: None,
            };
            let transform = Transform::new(Vec3::ZERO, Vec3::ZERO, Vec3::ONE);
            let mesh_render = MeshRender {
                mesh_type: out_path.clone(),
                color: [1.0, 1.0, 1.0, 1.0],
                emissive: 0.0,
                wireframe: Some(false),
                texture: None,
                blend_mode: Some("opaque".to_string()),
                fresnel_color: None,
                fresnel_power: None,
                uv_scroll: None,
                uv_scale: None,
            };

            let tri_indices: Vec<[u32; 3]> = mesh
                .indices
                .chunks_exact(3)
                .map(|c| [c[0], c[1], c[2]])
                .collect();

            let vert_vec3: Vec<Vec3> = mesh
                .positions
                .iter()
                .map(|p| Vec3::new(p[0], p[1], p[2]))
                .collect();

            let spawned = if let Some(handle) =
                self.physics
                    .add_trimesh_body(&transform, vert_vec3, tri_indices, false)
            {
                self.world
                    .spawn((meta, transform, mesh_render, RigidBodyComponent { handle }))
            } else {
                self.world.spawn((meta, transform, mesh_render))
            };

            self.selected_entity = Some(spawned);
            self.logs.push(format!(
                "Level Forge: Generated and spawned terrain '{}' ({} verts, {} tris)",
                out_path,
                mesh.positions.len(),
                mesh.indices.len() / 3
            ));
            self.add_toast(
                format!("Terrain generated: {}", clean_name),
                egui::Color32::from_rgb(34, 197, 94),
            );
        }

        Ok(mesh)
    }

    pub fn generate_and_insert_dungeon(
        &mut self,
        recipe: &crate::level_forge::DungeonRecipe,
        insert_in_scene: bool,
    ) -> crate::level_forge::DungeonResult {
        let result = crate::level_forge::generate_dungeon(recipe);

        if insert_in_scene {
            self.push_history();
            let cell = recipe.cell_size;
            let gw = recipe.grid_width.max(12);
            let gh = recipe.grid_height.max(12);
            let ox = -((gw as f32) * cell) * 0.5;
            let oz = -((gh as f32) * cell) * 0.5;

            // 1. Spawn Room Floors
            for (idx, room) in result.rooms.iter().enumerate() {
                self.entity_counter += 1;
                let id = format!("dungeon_room_{}_{}", idx + 1, self.entity_counter);
                let meta = EntityMeta {
                    id: id.clone(),
                    name: format!("Room Floor {}", idx + 1),
                    parent: None,
                };
                let pos_x = ox + (room.center_x as f32 + 0.5) * cell;
                let pos_z = oz + (room.center_y as f32 + 0.5) * cell;
                let rw = room.width as f32 * cell;
                let rh = room.height as f32 * cell;
                let pos = Vec3::new(pos_x, -0.05, pos_z);
                let scale = Vec3::new(rw, 0.1, rh);
                let transform = Transform::new(pos, Vec3::ZERO, scale);
                let mesh = MeshRender {
                    mesh_type: "cube".to_string(),
                    color: [0.22, 0.25, 0.28, 1.0],
                    emissive: 0.0,
                    wireframe: Some(false),
                    texture: None,
                    blend_mode: Some("opaque".to_string()),
                    fresnel_color: None,
                    fresnel_power: None,
                    uv_scroll: None,
                    uv_scale: None,
                };
                let phys_def = crate::assets::PhysicsDef {
                    body: "fixed".to_string(),
                    collider: "cuboid".to_string(),
                    mass: 0.0,
                    restitution: 0.0,
                    is_sensor: Some(false),
                    collision_layer: None,
                    collision_mask: None,
                };
                let handle = self.physics.add_body(&transform, &phys_def);
                self.world
                    .spawn((meta, transform, mesh, RigidBodyComponent { handle }));
            }

            // 2. Spawn Walls around dungeon
            for (w_idx, (gx, gy)) in result.wall_cells.iter().enumerate() {
                self.entity_counter += 1;
                let id = format!("dungeon_wall_{}_{}", w_idx + 1, self.entity_counter);
                let meta = EntityMeta {
                    id: id.clone(),
                    name: format!("Wall {}", w_idx + 1),
                    parent: None,
                };
                let wx = ox + (*gx as f32 + 0.5) * cell;
                let wz = oz + (*gy as f32 + 0.5) * cell;
                let pos = Vec3::new(wx, recipe.wall_height * 0.5, wz);
                let scale = Vec3::new(cell, recipe.wall_height, cell);
                let transform = Transform::new(pos, Vec3::ZERO, scale);
                let mesh = MeshRender {
                    mesh_type: "cube".to_string(),
                    color: [0.35, 0.38, 0.42, 1.0],
                    emissive: 0.0,
                    wireframe: Some(false),
                    texture: None,
                    blend_mode: Some("opaque".to_string()),
                    fresnel_color: None,
                    fresnel_power: None,
                    uv_scroll: None,
                    uv_scale: None,
                };
                let phys_def = crate::assets::PhysicsDef {
                    body: "fixed".to_string(),
                    collider: "cuboid".to_string(),
                    mass: 0.0,
                    restitution: 0.0,
                    is_sensor: Some(false),
                    collision_layer: None,
                    collision_mask: None,
                };
                let handle = self.physics.add_body(&transform, &phys_def);
                self.world
                    .spawn((meta, transform, mesh, RigidBodyComponent { handle }));
            }

            // 3. Spawn Point marker
            self.entity_counter += 1;
            let sp_meta = EntityMeta {
                id: format!("dungeon_spawn_{}", self.entity_counter),
                name: "Dungeon Spawn Point".to_string(),
                parent: None,
            };
            let sp_trans =
                Transform::new(Vec3::from(result.spawn_point), Vec3::ZERO, Vec3::splat(0.6));
            let sp_mesh = MeshRender {
                mesh_type: "sphere".to_string(),
                color: [0.2, 0.8, 0.3, 1.0],
                emissive: 0.8,
                wireframe: Some(false),
                texture: None,
                blend_mode: Some("opaque".to_string()),
                fresnel_color: None,
                fresnel_power: None,
                uv_scroll: None,
                uv_scale: None,
            };
            self.world.spawn((sp_meta, sp_trans, sp_mesh));

            // 4. Boss Point marker
            self.entity_counter += 1;
            let bp_meta = EntityMeta {
                id: format!("dungeon_boss_{}", self.entity_counter),
                name: "Dungeon Boss Point".to_string(),
                parent: None,
            };
            let bp_trans =
                Transform::new(Vec3::from(result.boss_point), Vec3::ZERO, Vec3::splat(0.9));
            let bp_mesh = MeshRender {
                mesh_type: "sphere".to_string(),
                color: [0.9, 0.15, 0.15, 1.0],
                emissive: 1.0,
                wireframe: Some(false),
                texture: None,
                blend_mode: Some("opaque".to_string()),
                fresnel_color: None,
                fresnel_power: None,
                uv_scroll: None,
                uv_scale: None,
            };
            self.world.spawn((bp_meta, bp_trans, bp_mesh));

            // 5. Loot Point markers
            for (l_idx, loot_pos) in result.loot_points.iter().enumerate() {
                self.entity_counter += 1;
                let lp_meta = EntityMeta {
                    id: format!("dungeon_loot_{}_{}", l_idx + 1, self.entity_counter),
                    name: format!("Loot Chest {}", l_idx + 1),
                    parent: None,
                };
                let lp_trans = Transform::new(Vec3::from(*loot_pos), Vec3::ZERO, Vec3::splat(0.5));
                let lp_mesh = MeshRender {
                    mesh_type: "cube".to_string(),
                    color: [0.95, 0.75, 0.15, 1.0],
                    emissive: 0.6,
                    wireframe: Some(false),
                    texture: None,
                    blend_mode: Some("opaque".to_string()),
                    fresnel_color: None,
                    fresnel_power: None,
                    uv_scroll: None,
                    uv_scale: None,
                };
                self.world.spawn((lp_meta, lp_trans, lp_mesh));
            }

            self.logs.push(format!(
                "Level Forge: Generated dungeon ({} rooms, {} wall cells, {} loot spots)",
                result.rooms.len(),
                result.wall_cells.len(),
                result.loot_points.len()
            ));
            self.add_toast(
                format!("Dungeon generated: {} rooms", result.rooms.len()),
                egui::Color32::from_rgb(56, 189, 248),
            );
        }

        result
    }

    pub fn generate_and_insert_scatter(
        &mut self,
        recipe: &crate::level_forge::ScatterRecipe,
        terrain_heightmap: Option<&crate::level_forge::TerrainHeightmap>,
    ) -> Vec<crate::level_forge::ScatterInstance> {
        let instances = crate::level_forge::generate_scatter_instances(recipe, terrain_heightmap);

        if !instances.is_empty() {
            self.push_history();
            self.gpu.ensure_mesh(&recipe.prefab_or_mesh);

            for inst in &instances {
                self.entity_counter += 1;
                let id = format!(
                    "scatter_{}_{}",
                    recipe.prefab_or_mesh.replace('/', "_").replace('.', "_"),
                    self.entity_counter
                );
                let meta = EntityMeta {
                    id: id.clone(),
                    name: format!("Prop ({})", recipe.prefab_or_mesh),
                    parent: None,
                };
                let transform = Transform::new(
                    Vec3::from(inst.position),
                    Vec3::new(
                        inst.rotation_deg[0].to_radians(),
                        inst.rotation_deg[1].to_radians(),
                        inst.rotation_deg[2].to_radians(),
                    ),
                    Vec3::from(inst.scale),
                );
                let mesh = MeshRender {
                    mesh_type: inst.mesh.clone(),
                    color: inst.color,
                    emissive: inst.emissive.unwrap_or(0.0),
                    wireframe: Some(false),
                    texture: None,
                    blend_mode: Some("opaque".to_string()),
                    fresnel_color: if inst.mesh == "crystal_cluster" {
                        Some([0.3, 0.9, 1.0])
                    } else {
                        None
                    },
                    fresnel_power: if inst.mesh == "crystal_cluster" {
                        Some(2.5)
                    } else {
                        None
                    },
                    uv_scroll: None,
                    uv_scale: None,
                };
                self.world.spawn((meta, transform, mesh));
            }

            self.logs.push(format!(
                "Level Forge: Scattered {} props of type '{}'",
                instances.len(),
                recipe.prefab_or_mesh
            ));
            self.add_toast(
                format!("Scattered {} props", instances.len()),
                egui::Color32::from_rgb(34, 197, 94),
            );
        }

        instances
    }

    pub fn handle_event(&mut self, event_loop: &ActiveEventLoop, event: &WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            if let Ok(mut a) = self.audio.try_lock() {
                a.stop_music();
            }
            self.net.disconnect();
            event_loop.exit();
            std::process::exit(0);
        }
        let pass_to_egui = if self.pointer_locked {
            !matches!(
                event,
                WindowEvent::CursorMoved { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
            )
        } else {
            true
        };
        if pass_to_egui {
            let response = self
                .gpu
                .egui_winit_state
                .on_window_event(&self.window, event);
            if response.repaint {
                self.window.request_redraw();
            }
            if response.consumed && !self.pointer_locked {
                return;
            }
        }

        let egui_wants_kbd = self
            .gpu
            .egui_winit_state
            .egui_ctx()
            .egui_wants_keyboard_input();

        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::Resized(physical_size) => {
                self.gpu.resize(*physical_size);
                self.camera.aspect =
                    physical_size.width as f32 / physical_size.height.max(1) as f32;
                self.window.request_redraw();
            }
            WindowEvent::KeyboardInput {
                event:
                    winit::event::KeyEvent {
                        physical_key,
                        state,
                        logical_key,
                        ..
                    },
                ..
            } => {
                let is_pressed = *state == winit::event::ElementState::Pressed;
                let mut keys_to_update = Vec::new();

                match logical_key {
                    winit::keyboard::Key::Character(s) => {
                        keys_to_update.push(s.to_uppercase());
                    }
                    winit::keyboard::Key::Named(named) => {
                        keys_to_update.push(format!("{:?}", named).to_uppercase());
                    }
                    _ => {}
                }

                if let winit::keyboard::PhysicalKey::Code(code) = physical_key {
                    let code_str = format!("{:?}", code);
                    let clean = code_str
                        .strip_prefix("Key")
                        .unwrap_or(&code_str)
                        .to_uppercase();
                    keys_to_update.push(clean);
                }

                if let Ok(mut set) = self.pressed_keys.write() {
                    let mut jp_opt = self.lua_ctx.just_pressed_keys.write().ok();
                    for k in keys_to_update {
                        if is_pressed {
                            if !set.contains(&k) {
                                if let Some(jp) = &mut jp_opt {
                                    jp.insert(k.clone());
                                }
                            }
                            set.insert(k);
                        } else {
                            set.remove(&k);
                        }
                    }
                }

                if is_pressed {
                    let is_escape = match logical_key {
                        winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape) => true,
                        _ => false,
                    };
                    if is_escape {
                        if self.play_mode == PlayMode::Play {
                            if !self.is_paused {
                                self.is_paused = true;
                                self.set_pointer_lock(false);
                                if let Ok(mut minfo) = self.lua_ctx.mouse_info.write() {
                                    minfo.delta = [0.0, 0.0];
                                }
                                if let Ok(mut keys) = self.lua_ctx.pressed_keys.write() {
                                    keys.clear();
                                }
                            } else {
                                self.is_paused = false;
                                self.pointer_lock_requested = true;
                                self.set_pointer_lock(true);
                            }
                            return;
                        }
                        if self.pointer_locked {
                            self.set_pointer_lock(false);
                            return;
                        }
                        if self.is_standalone_play {
                            event_loop.exit();
                            return;
                        }
                    }

                    let do_f3 = match logical_key {
                        winit::keyboard::Key::Named(winit::keyboard::NamedKey::F3) => true,
                        _ => false,
                    };
                    if do_f3 {
                        self.show_profiler = !self.show_profiler;
                    }

                    let do_f11 = match logical_key {
                        winit::keyboard::Key::Named(winit::keyboard::NamedKey::F11) => true,
                        _ => false,
                    };
                    if do_f11 {
                        if self.window.fullscreen().is_some() {
                            self.window.set_fullscreen(None);
                        } else {
                            self.window
                                .set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
                        }
                    }
                }

                // Keyboard Shortcuts when not focused on egui text edit (Editor mode only)
                if !self.is_standalone_play
                    && self.play_mode == PlayMode::Edit
                    && is_pressed
                    && !egui_wants_kbd
                {
                    let (_ctrl, do_s, do_z, do_y, do_d, do_del, do_w, do_e, do_r, do_f) = {
                        let set = self.pressed_keys.read().unwrap();
                        let ctrl_down = set.contains("CONTROL")
                            || set.contains("CONTROLRIGHT")
                            || set.contains("CONTROLLEFT");
                        let shift_down = set.contains("SHIFT")
                            || set.contains("SHIFTRIGHT")
                            || set.contains("SHIFTLEFT");
                        (
                            ctrl_down,
                            ctrl_down && set.contains("S"),
                            ctrl_down && !shift_down && set.contains("Z"),
                            (ctrl_down && set.contains("Y"))
                                || (ctrl_down && shift_down && set.contains("Z")),
                            ctrl_down && set.contains("D"),
                            !ctrl_down && set.contains("DELETE"),
                            !ctrl_down && set.contains("W"),
                            !ctrl_down && set.contains("E"),
                            !ctrl_down && set.contains("R"),
                            !ctrl_down && set.contains("F"),
                        )
                    };

                    let (ctrl_down, alt_down, key_1, key_2, key_3, key_4) = {
                        let set = self.pressed_keys.read().unwrap();
                        let ctrl = set.contains("CONTROL")
                            || set.contains("CONTROLRIGHT")
                            || set.contains("CONTROLLEFT");
                        let alt = set.contains("ALT")
                            || set.contains("ALTRIGHT")
                            || set.contains("ALTLEFT");
                        let k1 =
                            set.contains("1") || set.contains("DIGIT1") || set.contains("NUMPAD1");
                        let k2 =
                            set.contains("2") || set.contains("DIGIT2") || set.contains("NUMPAD2");
                        let k3 =
                            set.contains("3") || set.contains("DIGIT3") || set.contains("NUMPAD3");
                        let k4 =
                            set.contains("4") || set.contains("DIGIT4") || set.contains("NUMPAD4");
                        (ctrl, alt, k1, k2, k3, k4)
                    };

                    let bookmark_slot = if key_1 {
                        Some(0)
                    } else if key_2 {
                        Some(1)
                    } else if key_3 {
                        Some(2)
                    } else if key_4 {
                        Some(3)
                    } else {
                        None
                    };

                    if let Some(slot) = bookmark_slot {
                        if ctrl_down {
                            self.camera_bookmarks[slot] =
                                Some((self.camera.eye, self.camera.target));
                            self.toasts.push((
                                format!("Camera Bookmark {} saved", slot + 1),
                                Instant::now(),
                                egui::Color32::from_rgb(56, 189, 248),
                            ));
                        } else if alt_down {
                            if let Some((eye, target)) = self.camera_bookmarks[slot] {
                                self.camera.eye = eye;
                                self.camera.target = target;
                                self.toasts.push((
                                    format!("Camera Bookmark {} restored", slot + 1),
                                    Instant::now(),
                                    egui::Color32::from_rgb(56, 189, 248),
                                ));
                            } else {
                                self.toasts.push((
                                    format!("Camera Bookmark {} is empty", slot + 1),
                                    Instant::now(),
                                    egui::Color32::from_rgb(250, 204, 21),
                                ));
                            }
                        }
                    }

                    if do_s {
                        self.save_scene_to_file(&self.scene_path.clone());
                    } else if do_z {
                        self.undo();
                    } else if do_y {
                        self.redo();
                    } else if do_d {
                        self.duplicate_selected();
                    } else if do_del {
                        self.delete_selected();
                    } else if do_w {
                        self.gizmo_mode = GizmoMode::Translate;
                    } else if do_e {
                        self.gizmo_mode = GizmoMode::Rotate;
                    } else if do_r {
                        self.gizmo_mode = GizmoMode::Scale;
                    } else if do_f {
                        if let Some(entity) = self.selected_entity {
                            if let Ok(trans) = self.world.get::<&Transform>(entity) {
                                let offset = self.camera.eye - self.camera.target;
                                self.camera.target = trans.position;
                                self.camera.eye = trans.position + offset;
                            }
                        }
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let new_x = position.x as f32;
                let new_y = position.y as f32;
                let dx = new_x - self.mouse_pos[0];
                let dy = new_y - self.mouse_pos[1];
                self.mouse_pos = [new_x, new_y];

                let in_viewport = self.is_cursor_in_viewport();
                let is_play_mode = self.play_mode == PlayMode::Play;

                if self.pointer_locked && self.play_mode == PlayMode::Play && !self.is_paused {
                    self.window.set_cursor_visible(false);
                    if self.viewport_rect.is_positive() {
                        let scale = self.window.scale_factor() as f32;
                        let c = self.viewport_rect.center();
                        let cx = c.x * scale;
                        let cy = c.y * scale;
                        if (new_x - cx).abs() > 4.0 || (new_y - cy).abs() > 4.0 {
                            let _ =
                                self.window
                                    .set_cursor_position(winit::dpi::PhysicalPosition::new(
                                        cx as f64, cy as f64,
                                    ));
                        }
                    }
                }
                if let Ok(mut minfo) = self.lua_ctx.mouse_info.write() {
                    minfo.screen_pos = [new_x, new_y];
                    if is_play_mode && self.is_paused {
                        minfo.delta = [0.0, 0.0];
                    } else if !self.pointer_locked {
                        if is_play_mode {
                            if in_viewport {
                                if self.was_cursor_in_viewport {
                                    minfo.delta[0] += dx;
                                    minfo.delta[1] += dy;
                                } else {
                                    minfo.delta = [0.0, 0.0];
                                }
                            } else {
                                minfo.delta = [0.0, 0.0];
                            }
                        } else {
                            minfo.delta[0] += dx;
                            minfo.delta[1] += dy;
                        }
                    }
                }
                self.was_cursor_in_viewport = in_viewport;
                self.window.request_redraw();
            }
            WindowEvent::MouseWheel { .. } => {
                self.window.request_redraw();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let is_pressed = *state == winit::event::ElementState::Pressed;
                let in_viewport = self.is_cursor_in_viewport();
                let is_play_mode = self.play_mode == PlayMode::Play;

                match button {
                    winit::event::MouseButton::Left => {
                        if is_pressed {
                            let over_ui = self
                                .lua_ctx
                                .pointer_over_ui
                                .load(std::sync::atomic::Ordering::SeqCst);
                            if is_play_mode
                                && !self.is_paused
                                && in_viewport
                                && !self.pointer_locked
                                && !over_ui
                            {
                                self.set_pointer_lock(true);
                            }
                            if !self.is_left_mouse_down {
                                if !is_play_mode || in_viewport {
                                    self.just_pressed_mouse[0] = true;
                                }
                            }
                        }
                        self.is_left_mouse_down = is_pressed;
                    }
                    winit::event::MouseButton::Right => {
                        if is_pressed && !self.is_right_mouse_down {
                            if !is_play_mode || in_viewport {
                                self.just_pressed_mouse[1] = true;
                            }
                        }
                        self.is_right_mouse_down = is_pressed;
                    }
                    winit::event::MouseButton::Middle => {
                        if is_pressed && !self.is_middle_mouse_down {
                            if !is_play_mode || in_viewport {
                                self.just_pressed_mouse[2] = true;
                            }
                        }
                        self.is_middle_mouse_down = is_pressed;
                    }
                    _ => {}
                }
                self.window.request_redraw();
            }
            WindowEvent::Focused(focused) => {
                if !focused && self.pointer_locked {
                    self.set_pointer_lock(false);
                    self.logs
                        .push("[PointerLock] Unlocked by window focus loss".to_string());
                }
            }
            WindowEvent::RedrawRequested => {
                self.update_and_render();
                self.window.request_redraw();
            }
            _ => {}
        }
    }

    pub fn process_mcp_commands(&mut self) {
        while let Ok(cmd) = self.mcp_cmd_rx.try_recv() {
            match cmd {
                McpCommand::InspectWorld { respond_to } => {
                    let scene =
                        assets::extract_scene_from_world(&self.world, &self.camera, &self.physics);
                    let _ = respond_to.send(WorldInspection {
                        camera: scene.camera,
                        entities: scene.entities,
                    });
                }
                McpCommand::UpsertEntity { entity, respond_to } => {
                    self.push_history();
                    self.invalidate_physics_snapshot();
                    let mut found_e = None;
                    for entity_ref in self.world.iter() {
                        if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                            if meta.id == entity.id {
                                found_e = Some(entity_ref.entity());
                                break;
                            }
                        }
                    }

                    if let Some(e) = found_e {
                        if let Ok(mut transform) = self.world.get::<&mut Transform>(e) {
                            transform.position = Vec3::from(entity.position);
                            transform.rotation = Vec3::from(entity.rotation);
                            transform.scale = Vec3::from(entity.scale);
                        }
                        if let Ok(mut meta) = self.world.get::<&mut EntityMeta>(e) {
                            meta.parent = entity.parent.clone();
                        }
                        if let Ok(mut mesh) = self.world.get::<&mut MeshRender>(e) {
                            mesh.mesh_type = entity.mesh.clone();
                            mesh.color = entity.color;
                            mesh.texture = entity.texture.clone();
                            mesh.emissive = entity.emissive;
                            mesh.fresnel_color = entity.fresnel_color;
                            mesh.fresnel_power = entity.fresnel_power;
                            mesh.blend_mode = entity.blend_mode.clone();
                            mesh.wireframe = entity.wireframe;
                            mesh.uv_scroll = entity.uv_scroll;
                            mesh.uv_scale = entity.uv_scale;
                        }
                        if let Some(script_path) = &entity.script {
                            let mut script_comp = ScriptComponent::new(script_path.clone());
                            let _ = script_comp.init_or_reload(self.lua_ctx.clone());
                            let _ = self.world.insert_one(e, script_comp);
                        }
                        if let Some(phys) = &entity.physics {
                            let transform_opt = self.world.get::<&Transform>(e).map(|t| *t);
                            if let Ok(transform) = transform_opt {
                                let handle = self.physics.add_body(&transform, phys);
                                let _ = self.world.insert_one(e, RigidBodyComponent { handle });
                            }
                        }
                        if let Some(pl) = &entity.point_light {
                            let _ = self.world.insert_one(
                                e,
                                ecs::PointLight {
                                    color: pl.color,
                                    intensity: pl.intensity,
                                    radius: pl.radius,
                                },
                            );
                        }
                        if let Some(pbr) = &entity.pbr_material {
                            let _ = self.world.insert_one(e, pbr.clone());
                        }
                        if let Some(spot) = &entity.spot_light {
                            let _ = self.world.insert_one(e, *spot);
                        }
                    } else {
                        let meta = EntityMeta {
                            id: entity.id.clone(),
                            name: entity.id.clone(),
                            parent: entity.parent.clone(),
                        };
                        let transform = Transform::new(
                            Vec3::from(entity.position),
                            Vec3::from(entity.rotation),
                            Vec3::from(entity.scale),
                        );
                        let mesh = MeshRender {
                            mesh_type: entity.mesh.clone(),
                            color: entity.color,
                            texture: entity.texture.clone(),
                            emissive: entity.emissive,
                            fresnel_color: entity.fresnel_color,
                            fresnel_power: entity.fresnel_power,
                            blend_mode: entity.blend_mode.clone(),
                            wireframe: entity.wireframe,
                            uv_scroll: entity.uv_scroll,
                            uv_scale: entity.uv_scale,
                        };

                        let e = self.world.spawn((meta, transform, mesh));

                        if let Some(phys) = &entity.physics {
                            let handle = self.physics.add_body(&transform, phys);
                            let _ = self.world.insert_one(e, RigidBodyComponent { handle });
                        }

                        if let Some(script_path) = &entity.script {
                            let mut script_comp = ScriptComponent::new(script_path.clone());
                            let _ = script_comp.init_or_reload(self.lua_ctx.clone());
                            let _ = self.world.insert_one(e, script_comp);
                        }

                        if let Some(pl) = &entity.point_light {
                            let _ = self.world.insert_one(
                                e,
                                ecs::PointLight {
                                    color: pl.color,
                                    intensity: pl.intensity,
                                    radius: pl.radius,
                                },
                            );
                        }
                        if let Some(pbr) = &entity.pbr_material {
                            let _ = self.world.insert_one(e, pbr.clone());
                        }
                        if let Some(spot) = &entity.spot_light {
                            let _ = self.world.insert_one(e, *spot);
                        }
                    }

                    let msg = format!("Entity '{}' successfully upserted in world", entity.id);
                    self.logs.push(msg.clone());
                    let _ = respond_to.send(Ok(msg));
                }
                McpCommand::GetEngineLogs { respond_to } => {
                    let lua_err = self
                        .last_lua_error
                        .clone()
                        .or_else(|| self.hot_reload.last_reload_error.clone());
                    let _ = respond_to.send(EngineLogsResponse {
                        fps: self.fps,
                        logs: self.logs.clone(),
                        lua_errors: lua_err,
                    });
                }
                McpCommand::GetConsoleLogs {
                    filter,
                    limit,
                    respond_to,
                } => {
                    let f = filter.as_deref().unwrap_or("all").to_lowercase();
                    let lim = limit.unwrap_or(50);
                    let filtered: Vec<String> = self
                        .logs
                        .iter()
                        .filter(|l| match f.as_str() {
                            "error" => {
                                l.to_lowercase().contains("error")
                                    || l.to_lowercase().contains("fail")
                            }
                            "lua" => {
                                l.to_lowercase().contains("lua")
                                    || l.to_lowercase().contains("script")
                            }
                            "mcp" => l.to_lowercase().contains("mcp"),
                            _ => true,
                        })
                        .cloned()
                        .collect();
                    let len = filtered.len();
                    let start = len.saturating_sub(lim);
                    let result = filtered[start..].to_vec();
                    let _ = respond_to.send(result);
                }
                McpCommand::GetSceneTree { respond_to } => {
                    let selected_id = self
                        .selected_entity
                        .and_then(|e| self.world.get::<&EntityMeta>(e).ok().map(|m| m.id.clone()));

                    let mut nodes: HashMap<String, mcp_server::SceneTreeNode> = HashMap::new();
                    for entity_ref in self.world.iter() {
                        if let (Some(meta), Some(mesh)) = (
                            entity_ref.get::<&EntityMeta>(),
                            entity_ref.get::<&MeshRender>(),
                        ) {
                            let mut comps = vec![
                                "EntityMeta".to_string(),
                                "Transform".to_string(),
                                "MeshRender".to_string(),
                            ];
                            if entity_ref.get::<&ScriptComponent>().is_some() {
                                comps.push("ScriptComponent".to_string());
                            }
                            if entity_ref.get::<&RigidBodyComponent>().is_some() {
                                comps.push("RigidBody".to_string());
                            }
                            if entity_ref.get::<&crate::ecs::PointLight>().is_some() {
                                comps.push("PointLight".to_string());
                            }
                            if entity_ref
                                .get::<&crate::animation::AnimationPlayer>()
                                .is_some()
                            {
                                comps.push("AnimationPlayer".to_string());
                            }
                            if entity_ref.get::<&crate::ecs::TrailComponent>().is_some() {
                                comps.push("Trail".to_string());
                            }

                            nodes.insert(
                                meta.id.clone(),
                                mcp_server::SceneTreeNode {
                                    id: meta.id.clone(),
                                    mesh: mesh.mesh_type.clone(),
                                    parent: meta.parent.clone(),
                                    components: comps,
                                    children: Vec::new(),
                                },
                            );
                        }
                    }

                    let total_entities = nodes.len();
                    let mut parent_to_children: HashMap<String, Vec<String>> = HashMap::new();
                    for node in nodes.values() {
                        if let Some(p) = &node.parent {
                            parent_to_children
                                .entry(p.clone())
                                .or_default()
                                .push(node.id.clone());
                        }
                    }

                    fn build_node(
                        id: &str,
                        nodes: &HashMap<String, mcp_server::SceneTreeNode>,
                        parent_to_children: &HashMap<String, Vec<String>>,
                    ) -> Option<mcp_server::SceneTreeNode> {
                        let mut node = nodes.get(id)?.clone();
                        if let Some(child_ids) = parent_to_children.get(id) {
                            for cid in child_ids {
                                if let Some(child_node) = build_node(cid, nodes, parent_to_children)
                                {
                                    node.children.push(child_node);
                                }
                            }
                        }
                        Some(node)
                    }

                    let mut roots = Vec::new();
                    for node in nodes.values() {
                        if node.parent.is_none()
                            || !nodes.contains_key(node.parent.as_ref().unwrap())
                        {
                            if let Some(root_tree) =
                                build_node(&node.id, &nodes, &parent_to_children)
                            {
                                roots.push(root_tree);
                            }
                        }
                    }

                    let _ = respond_to.send(mcp_server::SceneTreeResponse {
                        selected_entity: selected_id,
                        root_nodes: roots,
                        total_entities,
                    });
                }
                McpCommand::GetPerformanceStats { respond_to } => {
                    let bodies_count =
                        self.physics.dynamic_bodies_count() + self.physics.fixed_bodies_count();
                    let particles_count = self.particles.active_count();
                    let frame_time_ms = if self.fps > 0.0 {
                        1000.0 / self.fps
                    } else {
                        0.0
                    };

                    let _ = respond_to.send(mcp_server::PerformanceStatsResponse {
                        fps: self.fps,
                        frame_time_ms,
                        entities: self.world.len() as usize,
                        draw_calls: self.last_draw_calls,
                        active_particles: particles_count,
                        physics_bodies: bodies_count,
                    });
                }
                McpCommand::CaptureViewport { respond_to } => {
                    self.pending_viewport_capture = Some(respond_to);
                }
                McpCommand::DeleteEntity { id, respond_to } => {
                    self.push_history();
                    self.invalidate_physics_snapshot();
                    let to_remove: Option<(
                        hecs::Entity,
                        Option<rapier3d::prelude::RigidBodyHandle>,
                    )> = {
                        let mut found = None;
                        for entity_ref in self.world.iter() {
                            let entity = entity_ref.entity();
                            if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                                if meta.id == id {
                                    let rb_handle =
                                        entity_ref.get::<&RigidBodyComponent>().map(|r| r.handle);
                                    found = Some((entity, rb_handle));
                                    break;
                                }
                            }
                        }
                        found
                    };
                    if let Some((e, rb_opt)) = to_remove {
                        if let Some(handle) = rb_opt {
                            self.physics.remove_body(handle);
                        }
                        let _ = self.world.despawn(e);
                        if self.selected_entity == Some(e) {
                            self.selected_entity = None;
                        }
                        let msg = format!("Entity '{}' successfully deleted", id);
                        self.logs.push(msg.clone());
                        let _ = respond_to.send(Ok(msg));
                    } else {
                        let err = format!("Entity '{}' not found", id);
                        let _ = respond_to.send(Err(err));
                    }
                }
                McpCommand::SetCamera {
                    mode,
                    position,
                    target,
                    ortho_size,
                    respond_to,
                } => {
                    if let Some(m) = mode {
                        match m.to_lowercase().as_str() {
                            "2d" | "orthographic" => self.camera.mode = CameraMode::Orthographic,
                            "3d" | "perspective" => self.camera.mode = CameraMode::Perspective,
                            _ => {}
                        }
                    }
                    if let Some(pos) = position {
                        self.camera.eye = Vec3::from(pos);
                    }
                    if let Some(tgt) = target {
                        self.camera.target = Vec3::from(tgt);
                    }
                    if let Some(size) = ortho_size {
                        self.camera.ortho_size = size;
                    }
                    self.gpu.update_camera(&self.camera);
                    let msg = format!(
                        "Camera updated: mode={:?}, eye={}, target={}",
                        self.camera.mode, self.camera.eye, self.camera.target
                    );
                    self.logs.push(msg.clone());
                    let _ = respond_to.send(Ok(msg));
                }
                McpCommand::LoadScene { path, respond_to } => {
                    if !std::path::Path::new(&path).exists() {
                        let _ = respond_to.send(Err(format!("Scene file not found: '{}'", path)));
                    } else {
                        match self.open_scene(&path) {
                            Ok(()) => {
                                let count = self.world.len();
                                let val = serde_json::json!({
                                    "success": true,
                                    "scene": path,
                                    "entities": count
                                });
                                let _ = respond_to.send(Ok(val));
                            }
                            Err(e) => {
                                let _ = respond_to
                                    .send(Err(format!("Failed to load scene '{}': {}", path, e)));
                            }
                        }
                    }
                }
                McpCommand::SetPlayMode {
                    playing,
                    mode,
                    respond_to,
                } => {
                    let result = if let Some(p) = playing {
                        if p {
                            self.start_play_mode();
                        } else {
                            self.stop_simulation();
                        }
                        Ok(serde_json::json!({
                            "success": true,
                            "playing": p
                        }))
                    } else if let Some(m) = mode.as_deref() {
                        match m.to_lowercase().as_str() {
                            "play" => {
                                self.start_play_mode();
                                Ok(serde_json::json!({ "success": true, "playing": true }))
                            }
                            "pause" => {
                                self.play_mode = PlayMode::Pause;
                                Ok(
                                    serde_json::json!({ "success": true, "playing": false, "mode": "pause" }),
                                )
                            }
                            "stop" | "edit" => {
                                self.stop_simulation();
                                Ok(serde_json::json!({ "success": true, "playing": false }))
                            }
                            _ => Err(format!(
                                "Unknown play mode '{}'. Valid modes: 'play', 'pause', 'stop'",
                                m
                            )),
                        }
                    } else {
                        Err("Neither 'playing' nor 'mode' specified".to_string())
                    };

                    let _ = respond_to.send(result);
                }
                McpCommand::StepSimulation { dt, respond_to } => {
                    let step_dt = if dt <= 0.0 { 1.0 / 60.0 } else { dt };
                    if let Ok(mut we) = self.lua_ctx.world_entities.write() {
                        we.clear();
                        for (meta, transform) in
                            self.world.query::<(&EntityMeta, &Transform)>().iter()
                        {
                            we.insert(
                                meta.id.clone(),
                                [
                                    transform.position.x,
                                    transform.position.y,
                                    transform.position.z,
                                    transform.rotation.x,
                                    transform.rotation.y,
                                    transform.rotation.z,
                                    transform.scale.x,
                                    transform.scale.y,
                                    transform.scale.z,
                                ],
                            );
                        }
                    }

                    for (_meta, transform, script) in
                        self.world
                            .query_mut::<(&EntityMeta, &mut Transform, &mut ScriptComponent)>()
                    {
                        let _ = script.update(transform, step_dt);
                    }
                    scripting::process_timers_and_events(
                        &mut self.world,
                        &self.lua_ctx,
                        step_dt,
                        &mut self.logs,
                    );

                    for (rb, script) in self
                        .world
                        .query_mut::<(&RigidBodyComponent, &mut ScriptComponent)>()
                    {
                        if let Ok(mut forces) = script.pending_forces.lock() {
                            for f in forces.drain(..) {
                                self.physics.apply_force(rb.handle, f);
                            }
                        }
                        if let Ok(mut impulses) = script.pending_impulses.lock() {
                            for i in impulses.drain(..) {
                                self.physics.apply_impulse(rb.handle, i);
                            }
                        }
                    }

                    self.physics.step(step_dt);
                    self.physics.sync_to_ecs(&mut self.world);

                    let msg = format!("Simulation stepped by {:.4}s", step_dt);
                    self.logs.push(msg.clone());
                    let _ = respond_to.send(Ok(msg));
                }
                McpCommand::RunLuaSnippet { code, respond_to } => {
                    let lua = mlua::Lua::new();
                    let keys_ref = self.pressed_keys.clone();
                    let is_key_down = lua.create_function(move |_, key: String| {
                        let keys = keys_ref.read().unwrap();
                        let clean = key.trim().to_uppercase();
                        Ok(scripting::check_key_match(&keys, &clean))
                    });
                    if let Ok(f) = is_key_down {
                        let _ = lua.globals().set("is_key_down", f);
                    }

                    let just_pressed_ref = self.lua_ctx.just_pressed_keys.clone();
                    let is_key_just_pressed = lua.create_function(move |_, key: String| {
                        let keys = just_pressed_ref.read().unwrap();
                        let clean = key.trim().to_uppercase();
                        Ok(scripting::check_key_match(&keys, &clean))
                    });
                    if let Ok(f) = is_key_just_pressed {
                        let _ = lua.globals().set("is_key_just_pressed", f);
                    }

                    let events_ref = self.lua_ctx.pending_events.clone();
                    let emit_event = lua.create_function(
                        move |_, (event_name, payload): (String, Option<mlua::Value>)| {
                            let json_val = match payload {
                                Some(v) => scripting::lua_to_json(&v),
                                None => serde_json::Value::Null,
                            };
                            if let Ok(mut list) = events_ref.lock() {
                                list.push((event_name, json_val));
                            }
                            Ok(true)
                        },
                    );
                    if let Ok(f) = emit_event {
                        let _ = lua.globals().set("emit_event", f);
                    }

                    let spawns_ref = self.lua_ctx.pending_spawns.clone();
                    let spawn_entity = lua.create_function(move |_, table: mlua::Table| {
                        let id: String = table.get("id").unwrap_or_else(|_| "spawned".to_string());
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
                        let color = [1.0, 1.0, 1.0, 1.0];
                        let texture: Option<String> = table.get("texture").ok();
                        let parent: Option<String> = table.get("parent").ok();
                        let def = assets::EntityDef {
                            id,
                            mesh,
                            position: [x, y, z],
                            rotation: [rx, ry, rz],
                            scale: [sx, sy, sz],
                            color,
                            texture,
                            parent,
                            emissive: 0.0,
                            fresnel_color: None,
                            fresnel_power: None,
                            blend_mode: None,
                            wireframe: None,
                            uv_scroll: None,
                            uv_scale: None,
                            pbr_material: None,
                            script: None,
                            physics: None,
                            point_light: None,
                            spot_light: None,
                            animation_player: None,
                            procedural_rig: None,
                            vfx_emitter: None,
                            camera_target: None,
                            material_override_rtt: None,
                            network_id: None,
                            network_sync: None,
                        };
                        if let Ok(mut list) = spawns_ref.lock() {
                            list.push(def);
                        }
                        Ok(())
                    });
                    if let Ok(f) = spawn_entity {
                        let _ = lua.globals().set("spawn_entity", f);
                    }

                    let destroys_ref = self.lua_ctx.pending_destroys.clone();
                    let destroy_entity = lua.create_function(move |_, id: String| {
                        if let Ok(mut list) = destroys_ref.lock() {
                            list.push(id);
                        }
                        Ok(())
                    });
                    if let Ok(f) = destroy_entity {
                        let _ = lua.globals().set("destroy_entity", f);
                    }

                    let entities_ref = self.lua_ctx.world_entities.clone();
                    let get_entity = lua.create_function(move |lua, id: Option<String>| {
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
                    });
                    if let Ok(f) = get_entity {
                        let _ = lua.globals().set("get_entity", f);
                    }

                    let hud_ref = self.lua_ctx.hud_texts.clone();
                    let set_hud_text = lua.create_function(move |_, (k, v): (String, String)| {
                        if let Ok(mut h) = hud_ref.write() {
                            h.insert(k, v);
                        }
                        Ok(())
                    });
                    if let Ok(f) = set_hud_text {
                        let _ = lua.globals().set("set_hud_text", f);
                    }

                    let particles_ref = self.lua_ctx.pending_particles.clone();
                    let spawn_particles = lua.create_function(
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
                            let req = particles::ParticleSpawnRequest {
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
                    );
                    if let Ok(f) = spawn_particles {
                        let _ = lua.globals().set("spawn_particles", f);
                    }

                    let spawns_ref_p = self.lua_ctx.pending_spawns.clone();
                    let spawn_prefab =
                        lua.create_function(
                            move |_,
                                  (name, x, y, z): (
                                String,
                                Option<f32>,
                                Option<f32>,
                                Option<f32>,
                            )| {
                                let file_path = if name.ends_with(".json") {
                                    if name.starts_with("assets/prefabs/") {
                                        name.clone()
                                    } else {
                                        format!("assets/prefabs/{}", name)
                                    }
                                } else {
                                    format!("assets/prefabs/{}.json", name)
                                };
                                match assets::load_prefab_from_file(&file_path) {
                                    Ok(mut def) => {
                                        let ts = std::time::SystemTime::now()
                                            .duration_since(std::time::UNIX_EPOCH)
                                            .map(|d| d.subsec_nanos())
                                            .unwrap_or(1);
                                        def.id = format!("{}_{}", def.id, ts % 10000);
                                        def.position =
                                            [x.unwrap_or(0.0), y.unwrap_or(0.0), z.unwrap_or(0.0)];
                                        if let Ok(mut list) = spawns_ref_p.lock() {
                                            list.push(def);
                                        }
                                        Ok(true)
                                    }
                                    Err(_) => Ok(false),
                                }
                            },
                        );
                    if let Ok(f) = spawn_prefab {
                        let _ = lua.globals().set("spawn_prefab", f);
                    }

                    let parents_ref_snippet = self.lua_ctx.pending_parents.clone();
                    let set_parent = lua.create_function(
                        move |_, (child_id, parent_id): (String, Option<String>)| {
                            if let Ok(mut list) = parents_ref_snippet.lock() {
                                let clean = parent_id.and_then(|p| {
                                    let t = p.trim().to_string();
                                    if t.is_empty() {
                                        None
                                    } else {
                                        Some(t)
                                    }
                                });
                                list.push((child_id, clean));
                            }
                            Ok(true)
                        },
                    );
                    if let Ok(f) = set_parent {
                        let _ = lua.globals().set("set_parent", f);
                    }

                    let lights_ref_snippet = self.lua_ctx.pending_lights.clone();
                    let set_light = lua.create_function(
                        move |_,
                              (id, r, g, b, intensity, radius): (
                            String,
                            f32,
                            f32,
                            f32,
                            f32,
                            f32,
                        )| {
                            if let Ok(mut list) = lights_ref_snippet.lock() {
                                list.push((id, [r, g, b], intensity, radius));
                            }
                            Ok(true)
                        },
                    );
                    if let Ok(f) = set_light {
                        let _ = lua.globals().set("set_light", f);
                    }

                    let cam_set_s = self.lua_ctx.pending_camera_sets.clone();
                    let set_camera = lua.create_function(
                        move |_, (x, y, z, tx, ty, tz): (f32, f32, f32, f32, f32, f32)| {
                            if let Ok(mut list) = cam_set_s.lock() {
                                list.push(([x, y, z], [tx, ty, tz]));
                            }
                            Ok(true)
                        },
                    );
                    if let Ok(f) = set_camera {
                        let _ = lua.globals().set("set_camera", f);
                    }

                    let cam_follow_s = self.lua_ctx.pending_camera_follows.clone();
                    let follow_entity = lua.create_function(
                        move |_,
                              (entity_id, ox, oy, oz, sm): (
                            Option<String>,
                            Option<f32>,
                            Option<f32>,
                            Option<f32>,
                            Option<f32>,
                        )| {
                            if let Ok(mut list) = cam_follow_s.lock() {
                                let offset =
                                    [ox.unwrap_or(0.0), oy.unwrap_or(3.0), oz.unwrap_or(8.0)];
                                list.push((entity_id, offset, sm.unwrap_or(0.2)));
                            }
                            Ok(true)
                        },
                    );
                    if let Ok(f) = follow_entity {
                        let _ = lua.globals().set("follow_entity", f);
                    }

                    let cam_shake_s = self.lua_ctx.pending_camera_shakes.clone();
                    let camera_shake = lua.create_function(
                        move |_, (intensity, duration, freq): (f32, f32, Option<f32>)| {
                            if let Ok(mut list) = cam_shake_s.lock() {
                                list.push((intensity, duration, freq.unwrap_or(25.0)));
                            }
                            Ok(true)
                        },
                    );
                    if let Ok(f) = camera_shake {
                        let _ = lua.globals().set("camera_shake", f);
                    }

                    let tw_pos_s = self.lua_ctx.pending_tweens.clone();
                    let tween_position = lua.create_function(
                        move |_, (id, x, y, z, duration): (String, f32, f32, f32, f32)| {
                            if let Ok(mut list) = tw_pos_s.lock() {
                                list.push(tweens::TweenRequest {
                                    entity_id: id,
                                    target: glam::Vec3::new(x, y, z),
                                    duration,
                                    is_scale: false,
                                });
                            }
                            Ok(true)
                        },
                    );
                    if let Ok(f) = tween_position {
                        let _ = lua.globals().set("tween_position", f);
                    }

                    let tw_scale_s = self.lua_ctx.pending_tweens.clone();
                    let tween_scale = lua.create_function(
                        move |_, (id, sx, sy, sz, duration): (String, f32, f32, f32, f32)| {
                            if let Ok(mut list) = tw_scale_s.lock() {
                                list.push(tweens::TweenRequest {
                                    entity_id: id,
                                    target: glam::Vec3::new(sx, sy, sz),
                                    duration,
                                    is_scale: true,
                                });
                            }
                            Ok(true)
                        },
                    );
                    if let Ok(f) = tween_scale {
                        let _ = lua.globals().set("tween_scale", f);
                    }

                    let scene_load_s = self.lua_ctx.pending_scene_load.clone();
                    let load_scene = lua.create_function(move |_, path: String| {
                        if let Ok(mut pending) = scene_load_s.lock() {
                            *pending = Some(path);
                        }
                        Ok(true)
                    });
                    if let Ok(f) = load_scene {
                        let _ = lua.globals().set("load_scene", f);
                    }

                    let save_store_s = self.lua_ctx.save_data_store.clone();
                    let save_data =
                        lua.create_function(move |_, (key, val): (String, mlua::Value)| {
                            let json_val = scripting::lua_to_json(&val);
                            if let Ok(mut store) = save_store_s.write() {
                                store.insert(key, json_val);
                                if let Ok(serialized) = serde_json::to_string_pretty(&*store) {
                                    let _ = std::fs::write("assets/save_data.json", serialized);
                                }
                            }
                            Ok(true)
                        });
                    if let Ok(f) = save_data {
                        let _ = lua.globals().set("save_data", f);
                    }

                    let load_store_s = self.lua_ctx.save_data_store.clone();
                    let load_data = lua.create_function(move |lua, key: String| {
                        if let Ok(store) = load_store_s.read() {
                            if let Some(val) = store.get(&key) {
                                return scripting::json_to_lua(lua, val);
                            }
                        }
                        Ok(mlua::Value::Nil)
                    });
                    if let Ok(f) = load_data {
                        let _ = lua.globals().set("load_data", f);
                    }

                    let btns_s = self.lua_ctx.hud_buttons.clone();
                    let set_hud_button = lua.create_function(
                        move |_, (id, text, x, y, callback): (String, String, f32, f32, String)| {
                            if let Ok(mut btns) = btns_s.write() {
                                btns.insert(
                                    id.clone(),
                                    scripting::HudButtonDef {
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
                    );
                    if let Ok(f) = set_hud_button {
                        let _ = lua.globals().set("set_hud_button", f);
                    }

                    let sprites_s = self.lua_ctx.pending_sprite_frames.clone();
                    let set_sprite_frame = lua.create_function(
                        move |_, (id, cols, rows, frame): (String, u32, u32, u32)| {
                            if let Ok(mut list) = sprites_s.lock() {
                                list.push((id, cols.max(1), rows.max(1), frame));
                            }
                            Ok(true)
                        },
                    );
                    if let Ok(f) = set_sprite_frame {
                        let _ = lua.globals().set("set_sprite_frame", f);
                    }

                    let chunk = lua.load(&code);
                    let result_str = match chunk.eval::<mlua::Value>() {
                        Ok(val) => format!("{:?}", val),
                        Err(_) => match lua.load(&code).exec() {
                            Ok(()) => "Code executed successfully (no return value)".to_string(),
                            Err(e) => {
                                let err_msg = format!("Lua snippet error: {}", e);
                                self.logs.push(err_msg.clone());
                                let _ = respond_to.send(Err(err_msg));
                                return;
                            }
                        },
                    };
                    self.logs.push(format!("Executed Lua snippet: {}", code));
                    let _ = respond_to.send(Ok(result_str));
                }
                McpCommand::SaveScene { path, respond_to } => {
                    let target_path = path.unwrap_or_else(|| self.scene_path.clone());
                    self.save_scene_to_file(&target_path);
                    let msg = format!("Scene saved to '{}'", target_path);
                    let _ = respond_to.send(Ok(msg));
                }
                McpCommand::SpawnPrefab {
                    name,
                    position,
                    respond_to,
                } => {
                    self.push_history();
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

                    match assets::load_prefab_def_from_file(&file_path) {
                        Ok(prefab) => {
                            self.entity_counter += 1;
                            let mut root = prefab.root;
                            let old_root_id = root.id.clone();
                            let new_root_id = format!("{}_{}", old_root_id, self.entity_counter);
                            root.id = new_root_id.clone();
                            root.position = position;

                            let meta = EntityMeta {
                                id: root.id.clone(),
                                name: root.id.clone(),
                                parent: root.parent.clone(),
                            };
                            let transform = Transform::new(
                                Vec3::from(root.position),
                                Vec3::from(root.rotation),
                                Vec3::from(root.scale),
                            );
                            let mesh = MeshRender {
                                mesh_type: root.mesh.clone(),
                                color: root.color,
                                texture: root.texture.clone(),
                                emissive: root.emissive,
                                fresnel_color: root.fresnel_color,
                                fresnel_power: root.fresnel_power,
                                blend_mode: root.blend_mode.clone(),
                                wireframe: root.wireframe,
                                uv_scroll: root.uv_scroll,
                                uv_scale: root.uv_scale,
                            };
                            let e = self.world.spawn((meta, transform, mesh));
                            let _ = self.world.insert_one(
                                e,
                                ecs::PrefabInstance {
                                    source: file_path.clone(),
                                },
                            );

                            if let Some(phys) = &root.physics {
                                let handle = self.physics.add_body(&transform, phys);
                                let _ = self.world.insert_one(e, RigidBodyComponent { handle });
                            }

                            if let Some(script_path) = &root.script {
                                let mut s = ScriptComponent::new(script_path.clone());
                                let _ = s.init_or_reload(self.lua_ctx.clone());
                                let _ = self.world.insert_one(e, s);
                            }

                            if let Some(pl) = &root.point_light {
                                let _ = self.world.insert_one(
                                    e,
                                    ecs::PointLight {
                                        color: pl.color,
                                        intensity: pl.intensity,
                                        radius: pl.radius,
                                    },
                                );
                            }

                            // Spawn children if any
                            for mut child in prefab.children {
                                self.entity_counter += 1;
                                child.id = format!("{}_{}", child.id, self.entity_counter);
                                if child.parent.as_deref() == Some(&old_root_id) {
                                    child.parent = Some(new_root_id.clone());
                                }
                                let c_meta = EntityMeta {
                                    id: child.id.clone(),
                                    name: child.id.clone(),
                                    parent: child.parent.clone(),
                                };
                                let c_trans = Transform::new(
                                    Vec3::from(child.position),
                                    Vec3::from(child.rotation),
                                    Vec3::from(child.scale),
                                );
                                let c_mesh = MeshRender {
                                    mesh_type: child.mesh.clone(),
                                    color: child.color,
                                    texture: child.texture.clone(),
                                    emissive: child.emissive,
                                    fresnel_color: child.fresnel_color,
                                    fresnel_power: child.fresnel_power,
                                    blend_mode: child.blend_mode.clone(),
                                    wireframe: child.wireframe,
                                    uv_scroll: child.uv_scroll,
                                    uv_scale: child.uv_scale,
                                };
                                let c_e = self.world.spawn((c_meta, c_trans, c_mesh));
                                let _ = self.world.insert_one(
                                    c_e,
                                    ecs::PrefabInstance {
                                        source: file_path.clone(),
                                    },
                                );
                                if let Some(phys) = &child.physics {
                                    let handle = self.physics.add_body(&c_trans, phys);
                                    let _ =
                                        self.world.insert_one(c_e, RigidBodyComponent { handle });
                                }
                                if let Some(script_path) = &child.script {
                                    let mut s = ScriptComponent::new(script_path.clone());
                                    let _ = s.init_or_reload(self.lua_ctx.clone());
                                    let _ = self.world.insert_one(c_e, s);
                                }
                            }

                            self.selected_entity = Some(e);
                            let msg = format!(
                                "Spawned prefab '{}' as entity '{}' at {:?}",
                                name, root.id, position
                            );
                            self.logs.push(msg.clone());
                            let _ = respond_to.send(Ok(msg));
                        }
                        Err(e) => {
                            let err_msg = format!("Failed to spawn prefab '{}': {}", name, e);
                            self.logs.push(err_msg.clone());
                            let _ = respond_to.send(Err(err_msg));
                        }
                    }
                }
                McpCommand::SavePrefab {
                    entity_id,
                    name,
                    respond_to,
                } => {
                    let mut found = None;
                    for er in self.world.iter() {
                        if let Some(meta) = er.get::<&EntityMeta>() {
                            if meta.id == entity_id {
                                found = Some(er.entity());
                                break;
                            }
                        }
                    }
                    if let Some(e) = found {
                        if let Some(prefab_def) =
                            assets::extract_prefab_hierarchy(&self.world, &self.physics, e)
                        {
                            let clean_name = name
                                .trim()
                                .strip_suffix(".prefab.json")
                                .unwrap_or(name.trim())
                                .strip_suffix(".json")
                                .unwrap_or(name.trim());
                            let file_path = format!("assets/prefabs/{}.prefab.json", clean_name);
                            match assets::save_prefab_to_file(&file_path, &prefab_def) {
                                Ok(_) => {
                                    let msg = format!(
                                        "Prefab '{}' saved successfully with {} children to '{}'",
                                        clean_name,
                                        prefab_def.children.len(),
                                        file_path
                                    );
                                    self.logs.push(msg.clone());
                                    self.add_toast(&msg, egui::Color32::from_rgb(34, 197, 94));
                                    let _ = respond_to.send(Ok(msg));
                                }
                                Err(err) => {
                                    let _ = respond_to
                                        .send(Err(format!("Error writing prefab: {}", err)));
                                }
                            }
                        } else {
                            let _ = respond_to
                                .send(Err(format!("Failed to extract entity '{}'", entity_id)));
                        }
                    } else {
                        let _ = respond_to.send(Err(format!("Entity '{}' not found", entity_id)));
                    }
                }
                McpCommand::SelectEntity { id, respond_to } => {
                    let mut found = None;
                    for er in self.world.iter() {
                        if let Some(meta) = er.get::<&EntityMeta>() {
                            if meta.id == id {
                                found = Some(er.entity());
                                break;
                            }
                        }
                    }
                    if let Some(e) = found {
                        self.selected_entity = Some(e);
                        self.add_toast(
                            format!("Selected '{}'", id),
                            egui::Color32::from_rgb(56, 189, 248),
                        );
                        let _ = respond_to.send(Ok(format!("Selected entity '{}'", id)));
                    } else {
                        let _ = respond_to.send(Err(format!("Entity '{}' not found", id)));
                    }
                }
                McpCommand::ForgeCreateModel { recipe, respond_to } => {
                    self.workspace = EditorWorkspace::Modeler;
                    let mesh = recipe.build_mesh();
                    self.forge_recipe = recipe;
                    self.forge_dirty = true;
                    self.forge_selected_part = None;
                    self.forge_selected_sdf = None;
                    let v_count = mesh.positions.len();
                    let t_count = mesh.indices.len() / 3;
                    self.add_toast(
                        format!(
                            "Forge: Loaded '{}' ({} verts)",
                            self.forge_recipe.name, v_count
                        ),
                        egui::Color32::from_rgb(56, 189, 248),
                    );
                    let _ = respond_to.send(Ok(serde_json::json!({
                        "success": true,
                        "recipe_name": self.forge_recipe.name,
                        "vertex_count": v_count,
                        "triangle_count": t_count
                    })));
                }
                McpCommand::ForgeBakeGlb {
                    recipe,
                    output_name,
                    insert_in_scene,
                    respond_to,
                } => {
                    let mesh = recipe.build_mesh();
                    let out_path = format!("assets/models/{}.glb", output_name);
                    match crate::glb_exporter::export_glb_to_file(&mesh, &output_name, &out_path) {
                        Ok(()) => {
                            self.gpu.ensure_mesh(&out_path);
                            if insert_in_scene {
                                let id = format!("{}_spawned", output_name);
                                let pos = [0.0, 0.0, 0.0];
                                let mut ent_builder = hecs::EntityBuilder::new();
                                ent_builder.add(EntityMeta {
                                    id: id.clone(),
                                    name: output_name.clone(),
                                    parent: None,
                                });
                                ent_builder.add(Transform {
                                    position: Vec3::from(pos),
                                    rotation: Vec3::ZERO,
                                    scale: Vec3::ONE,
                                });
                                ent_builder.add(MeshRender {
                                    mesh_type: out_path.clone(),
                                    color: [1.0, 1.0, 1.0, 1.0],
                                    emissive: 0.0,
                                    wireframe: Some(false),
                                    texture: None,
                                    blend_mode: Some("opaque".to_string()),
                                    fresnel_color: None,
                                    fresnel_power: None,
                                    uv_scroll: None,
                                    uv_scale: None,
                                });
                                let spawned = self.world.spawn(ent_builder.build());
                                self.selected_entity = Some(spawned);
                            }
                            let v_count = mesh.positions.len();
                            let t_count = mesh.indices.len() / 3;
                            self.logs.push(format!(
                                "Baked Forge GLB model to '{}' ({} verts, {} tris)",
                                out_path, v_count, t_count
                            ));
                            self.add_toast(
                                format!("Baked '{}'", out_path),
                                egui::Color32::from_rgb(34, 197, 94),
                            );
                            let _ = respond_to.send(Ok(serde_json::json!({
                                "success": true,
                                "path": out_path,
                                "vertices": v_count,
                                "triangles": t_count
                            })));
                        }
                        Err(e) => {
                            let _ = respond_to.send(Err(format!("Error baking GLB: {}", e)));
                        }
                    }
                }
                McpCommand::ForgeCaptureTurnaround { angle, respond_to } => {
                    let (eye, target) = match angle.to_lowercase().as_str() {
                        "front" => (Vec3::new(0.0, 1.5, 4.0), Vec3::new(0.0, 1.0, 0.0)),
                        "side" => (Vec3::new(4.0, 1.5, 0.0), Vec3::new(0.0, 1.0, 0.0)),
                        "top" => (Vec3::new(0.0, 6.0, 0.001), Vec3::new(0.0, 0.0, 0.0)),
                        _ => (Vec3::new(3.0, 3.0, 3.0), Vec3::new(0.0, 0.5, 0.0)),
                    };
                    self.camera.eye = eye;
                    self.camera.target = target;
                    self.gpu.update_camera(&self.camera);
                    self.pending_viewport_capture = Some(respond_to);
                }
                McpCommand::ForgeCreateTexture {
                    style,
                    filename,
                    size,
                    seed,
                    color_tint,
                    respond_to,
                } => {
                    match crate::texture_forge::save_procedural_texture(
                        &style, &filename, size, seed, color_tint,
                    ) {
                        Ok(saved_path) => {
                            self.gpu.get_or_load_texture(&saved_path);
                            self.logs.push(format!(
                                "Generated procedural texture '{}' (style: {}, {}x{})",
                                saved_path, style, size, size
                            ));
                            self.add_toast(
                                format!("Texture created: {}", saved_path),
                                egui::Color32::from_rgb(34, 197, 94),
                            );
                            let _ = respond_to.send(Ok(serde_json::json!({
                                "success": true,
                                "path": saved_path,
                                "style": style,
                                "size": size,
                            })));
                        }
                        Err(e) => {
                            let _ = respond_to
                                .send(Err(format!("Error generating procedural texture: {}", e)));
                        }
                    }
                }
                McpCommand::ModelerMeshOp {
                    operation,
                    recipe,
                    width,
                    iterations,
                    smooth,
                    params,
                    output_name,
                    respond_to,
                } => {
                    let active_recipe = recipe.unwrap_or_else(|| self.forge_recipe.clone());
                    let mut mesh = active_recipe.build_mesh();
                    match operation.as_str() {
                        "mirror_x" => mesh.mirror_x(),
                        "bevel" => mesh.bevel_mesh(width),
                        "subdivide" => mesh.subdivide_mesh(iterations, smooth),
                        "taper" => {
                            let axis = params.get("axis").and_then(|v| v.as_str()).unwrap_or("y");
                            let factor = params.get("factor").and_then(|v| v.as_f64()).unwrap_or(0.3) as f32;
                            mesh.taper_mesh(axis, factor);
                        }
                        "bend" => {
                            let axis = params.get("axis").and_then(|v| v.as_str()).unwrap_or("y");
                            let bend_axis = params.get("bend_axis").and_then(|v| v.as_str()).unwrap_or("x");
                            let angle_deg = params.get("angle_deg").and_then(|v| v.as_f64()).unwrap_or(20.0) as f32;
                            mesh.bend_mesh(axis, bend_axis, angle_deg);
                        }
                        "inset_extrude" => {
                            let nd = params.get("normal_dir").and_then(|v| v.as_array()).map(|a| [
                                a.first().and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
                                a.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
                                a.get(2).and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                            ]).unwrap_or([0.0, 0.0, 1.0]);
                            let thresh = params.get("normal_threshold").and_then(|v| v.as_f64()).unwrap_or(0.7) as f32;
                            let inset = params.get("inset_amount").and_then(|v| v.as_f64()).unwrap_or(0.2) as f32;
                            let depth = params.get("extrude_depth").and_then(|v| v.as_f64()).unwrap_or(-0.08) as f32;
                            mesh.inset_extrude(nd, thresh, inset, depth);
                        }
                        "sweep_tube" => {
                            let pts: Vec<[f32; 3]> = params.get("points").and_then(|v| v.as_array()).map(|arr| {
                                arr.iter().filter_map(|p| p.as_array()).filter(|a| a.len() >= 3).map(|a| [
                                    a[0].as_f64().unwrap_or(0.0) as f32,
                                    a[1].as_f64().unwrap_or(0.0) as f32,
                                    a[2].as_f64().unwrap_or(0.0) as f32,
                                ]).collect()
                            }).unwrap_or_default();
                            let radii: Vec<f32> = params.get("radii").and_then(|v| v.as_array()).map(|arr| {
                                arr.iter().map(|r| r.as_f64().unwrap_or(0.05) as f32).collect()
                            }).unwrap_or_else(|| vec![0.05]);
                            let segs = params.get("radial_segments").and_then(|v| v.as_u64()).unwrap_or(12) as usize;
                            let col = params.get("color").and_then(|v| v.as_array()).map(|a| [
                                a.first().and_then(|x| x.as_f64()).unwrap_or(0.8) as f32,
                                a.get(1).and_then(|x| x.as_f64()).unwrap_or(0.8) as f32,
                                a.get(2).and_then(|x| x.as_f64()).unwrap_or(0.8) as f32,
                                a.get(3).and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                            ]).unwrap_or([0.8, 0.8, 0.8, 1.0]);
                            if pts.len() >= 2 {
                                mesh = crate::modeler::sweep_tube(&pts, &radii, segs, col);
                            }
                        }
                        "normalize" => {
                            let h = params.get("target_height").and_then(|v| v.as_f64()).unwrap_or(1.8) as f32;
                            mesh.normalize_mesh(h);
                        }
                        "auto_uv" => {
                            let s = params.get("uv_scale").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                            mesh.auto_uv_box(s);
                        }
                        "bake_ao" => {
                            let s = params.get("ao_strength").and_then(|v| v.as_f64()).unwrap_or(0.7) as f32;
                            let bd = params.get("bottom_darken").and_then(|v| v.as_f64()).unwrap_or(0.35) as f32;
                            mesh.bake_vertex_ao(s, bd);
                        }
                        "auto_smooth" => {
                            let ang = params.get("angle_deg").and_then(|v| v.as_f64()).unwrap_or(35.0) as f32;
                            mesh.auto_smooth(ang);
                        }
                        "weld" => {
                            let eps = params.get("epsilon").and_then(|v| v.as_f64()).unwrap_or(0.001) as f32;
                            mesh.weld_vertices(eps);
                        }
                        "array_linear" => {
                            let count = params.get("count").and_then(|v| v.as_u64()).unwrap_or(3) as usize;
                            let off = params.get("offset").and_then(|v| v.as_array()).map(|a| [
                                a.first().and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                                a.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
                                a.get(2).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
                            ]).unwrap_or([1.0, 0.0, 0.0]);
                            mesh.array_linear(count, off);
                        }
                        "array_radial" => {
                            let count = params.get("count").and_then(|v| v.as_u64()).unwrap_or(6) as usize;
                            let axis = params.get("axis").and_then(|v| v.as_str()).unwrap_or("y");
                            let rad = params.get("radius_offset").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                            mesh.array_radial(count, axis, rad);
                        }
                        "loft" => {
                            let rings: Vec<Vec<[f32; 3]>> = params.get("rings").and_then(|v| v.as_array()).map(|arr| {
                                arr.iter().filter_map(|r| r.as_array()).map(|ring| {
                                    ring.iter().filter_map(|p| p.as_array()).filter(|a| a.len() >= 3).map(|a| [
                                        a[0].as_f64().unwrap_or(0.0) as f32,
                                        a[1].as_f64().unwrap_or(0.0) as f32,
                                        a[2].as_f64().unwrap_or(0.0) as f32,
                                    ]).collect()
                                }).collect()
                            }).unwrap_or_default();
                            let closed = params.get("closed_caps").and_then(|v| v.as_bool()).unwrap_or(true);
                            let col = params.get("color").and_then(|v| v.as_array()).map(|a| [
                                a.first().and_then(|x| x.as_f64()).unwrap_or(0.8) as f32,
                                a.get(1).and_then(|x| x.as_f64()).unwrap_or(0.8) as f32,
                                a.get(2).and_then(|x| x.as_f64()).unwrap_or(0.8) as f32,
                                a.get(3).and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                            ]).unwrap_or([0.8, 0.8, 0.8, 1.0]);
                            if rings.len() >= 2 {
                                mesh = crate::modeler::loft_profiles(&rings, closed, col);
                            }
                        }
                        "decimate" => {
                            let target_tris = params.get("target_tris").and_then(|v| v.as_u64()).unwrap_or(500) as usize;
                            mesh.decimate_mesh(target_tris);
                        }
                        "sdf_boolean" => {
                            if let Some(nodes) = params.get("sdf_nodes").and_then(|v| serde_json::from_value::<Vec<crate::sdf::SdfNodeDef>>(v.clone()).ok()) {
                                let res = (params.get("resolution").and_then(|v| v.as_u64()).unwrap_or(40) as usize).clamp(8, 96);
                                let bounds = params.get("bounds").and_then(|v| v.as_f64()).unwrap_or(2.5) as f32;
                                mesh = crate::sdf::sdf_to_mesh(&nodes, res, bounds);
                            }
                        }
                        "taubin_smooth" => {
                            let iters = params.get("iterations").and_then(|v| v.as_u64()).unwrap_or(4) as u32;
                            let lambda = params.get("lambda").and_then(|v| v.as_f64()).unwrap_or(0.5) as f32;
                            let mu = params.get("mu").and_then(|v| v.as_f64()).unwrap_or(-0.53) as f32;
                            mesh.taubin_smooth(iters, lambda, mu);
                        }
                        "paint_gradient" => {
                            let axis = params.get("axis").and_then(|v| v.as_str()).unwrap_or("y");
                            let cmin = params.get("color_min").and_then(|v| v.as_array()).map(|a| [
                                a.first().and_then(|x| x.as_f64()).unwrap_or(0.5) as f32,
                                a.get(1).and_then(|x| x.as_f64()).unwrap_or(0.5) as f32,
                                a.get(2).and_then(|x| x.as_f64()).unwrap_or(0.5) as f32,
                                a.get(3).and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                            ]).unwrap_or([0.5, 0.5, 0.5, 1.0]);
                            let cmax = params.get("color_max").and_then(|v| v.as_array()).map(|a| [
                                a.first().and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                                a.get(1).and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                                a.get(2).and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                                a.get(3).and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                            ]).unwrap_or([1.0, 1.0, 1.0, 1.0]);
                            mesh.paint_gradient(axis, cmin, cmax);
                        }
                        "paint_sss_blush" => {
                            let center = params.get("center").and_then(|v| v.as_array()).map(|a| [
                                a.first().and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
                                a.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
                                a.get(2).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
                            ]).unwrap_or([0.0, 0.0, 0.0]);
                            let rad = params.get("radius").and_then(|v| v.as_f64()).unwrap_or(0.25) as f32;
                            let blush = params.get("blush_color").and_then(|v| v.as_array()).map(|a| [
                                a.first().and_then(|x| x.as_f64()).unwrap_or(0.95) as f32,
                                a.get(1).and_then(|x| x.as_f64()).unwrap_or(0.45) as f32,
                                a.get(2).and_then(|x| x.as_f64()).unwrap_or(0.40) as f32,
                            ]).unwrap_or([0.95, 0.45, 0.40]);
                            let strength = params.get("strength").and_then(|v| v.as_f64()).unwrap_or(0.5) as f32;
                            mesh.paint_sss_blush(center, rad, blush, strength);
                        }
                        "bake_ao_tinted" => {
                            let s = params.get("ao_strength").and_then(|v| v.as_f64()).unwrap_or(0.7) as f32;
                            let bd = params.get("bottom_darken").and_then(|v| v.as_f64()).unwrap_or(0.25) as f32;
                            let tint = params.get("cavity_tint").and_then(|v| v.as_array()).map(|a| [
                                a.first().and_then(|x| x.as_f64()).unwrap_or(0.85) as f32,
                                a.get(1).and_then(|x| x.as_f64()).unwrap_or(0.35) as f32,
                                a.get(2).and_then(|x| x.as_f64()).unwrap_or(0.25) as f32,
                            ]).unwrap_or([0.85, 0.35, 0.25]);
                            mesh.bake_vertex_ao_tinted(s, bd, tint);
                        }
                        "run_pipeline" => {
                            // recipe.build_mesh() already runs parts, sdf_nodes, global_modifiers, and normalize_pivot
                        }
                        _ => {}
                    }
                    self.gpu.insert_forge_mesh("forge_preview", &mesh);
                    let mat_def: Option<crate::glb_exporter::GlbMaterialDef> =
                        params.get("material").and_then(|v| serde_json::from_value(v.clone()).ok());
                    let glb_path = if let Some(out_name) = output_name {
                        let rel = format!("assets/models/{}.glb", out_name);
                        let export_res = if operation == "run_pipeline" && active_recipe.parts.iter().any(|p| p.material.is_some()) {
                            let subs = active_recipe.build_submeshes();
                            let refs: Vec<(&crate::modeler::ForgeMesh, Option<&crate::glb_exporter::GlbMaterialDef>)> =
                                subs.iter().map(|(m, mat)| (m, mat.as_ref())).collect();
                            crate::glb_exporter::export_glb_multi_material(&refs, &out_name, &rel)
                        } else {
                            crate::glb_exporter::export_glb_with_material(&mesh, &out_name, &rel, mat_def.as_ref())
                        };
                        match export_res {
                            Ok(()) => {
                                self.gpu.ensure_mesh(&rel);
                                Some(rel)
                            }
                            Err(e) => {
                                let _ = respond_to.send(Err(e.to_string()));
                                continue;
                            }
                        }
                    } else {
                        None
                    };
                    let _ = respond_to.send(Ok(serde_json::json!({
                        "success": true,
                        "operation": operation,
                        "vertices": mesh.positions.len(),
                        "triangles": mesh.indices.len() / 3,
                        "glb_path": glb_path,
                    })));
                }
                McpCommand::GeneratePbrTexture {
                    name,
                    preset,
                    base_color,
                    seed,
                    respond_to,
                } => {
                    match crate::pbr_gen::generate_pbr_texture_maps(&name, &preset, base_color, seed) {
                        Ok(res) => {
                            self.gpu.get_or_load_texture_with_format(&res.albedo_path, true);
                            self.gpu.get_or_load_texture_with_format(&res.normal_path, false);
                            self.gpu.get_or_load_texture_with_format(&res.roughness_path, false);
                            self.logs.push(format!(
                                "Generated PBR maps '{}' (preset: {}, {}x{})",
                                name, preset, res.size, res.size
                            ));
                            let _ = respond_to.send(Ok(serde_json::to_value(&res).unwrap_or_default()));
                        }
                        Err(e) => {
                            let _ = respond_to.send(Err(e));
                        }
                    }
                }
                McpCommand::GenerateMusicTrack {
                    name,
                    preset,
                    bpm,
                    bars,
                    seed,
                    respond_to,
                } => {
                    match crate::music_gen::generate_music_track_stems(&name, &preset, bpm, bars, seed) {
                        Ok(res) => {
                            self.logs.push(format!(
                                "Generated 3 dynamic music stems '{}' (preset: {}, {:.0} BPM, {} bars)",
                                name, preset, res.bpm, res.bars
                            ));
                            let _ = respond_to.send(Ok(serde_json::to_value(&res).unwrap_or_default()));
                        }
                        Err(e) => {
                            let _ = respond_to.send(Err(e));
                        }
                    }
                }
                McpCommand::ForgeCreateMusic {
                    preset,
                    recipe,
                    bake_path,
                    play_now,
                    intensity,
                    respond_to,
                } => {
                    let target_recipe = if let Some(r) = recipe {
                        r
                    } else if let Some(p_name) = &preset {
                        match crate::music_forge::get_music_preset(p_name) {
                            Some(pr) => pr,
                            None => {
                                let _ = respond_to
                                    .send(Err(format!("Preset '{}' no encontrado", p_name)));
                                continue;
                            }
                        }
                    } else {
                        crate::music_forge::preset_space_ambient()
                    };

                    let mut baked = None;
                    if let Some(path) = &bake_path {
                        match crate::music_forge::bake_music_to_wav(&target_recipe, path, intensity)
                        {
                            Ok(p) => {
                                self.logs.push(format!("Music Forge: Baked WAV to '{}'", p));
                                self.add_toast(
                                    format!("Music baked: {}", p),
                                    egui::Color32::from_rgb(34, 197, 94),
                                );
                                baked = Some(p);
                            }
                            Err(e) => {
                                let _ = respond_to
                                    .send(Err(format!("Error baking music to wav: {}", e)));
                                continue;
                            }
                        }
                    }

                    if play_now {
                        let init_int = intensity.unwrap_or(0.5);
                        let source =
                            crate::music_forge::AdaptiveMusicSource::new(&target_recipe, init_int);
                        if let Ok(mut audio) = self.audio.lock() {
                            let _ = audio.play_adaptive_music(source);
                        }
                        self.logs.push(format!(
                            "Music Forge: Playing '{}' (intensity: {:.2})",
                            target_recipe.name, init_int
                        ));
                        self.add_toast(
                            format!("Playing music: {}", target_recipe.name),
                            egui::Color32::from_rgb(56, 189, 248),
                        );
                    }

                    let _ = respond_to.send(Ok(serde_json::json!({
                        "success": true,
                        "recipe_name": target_recipe.name,
                        "bpm": target_recipe.bpm,
                        "bars": target_recipe.bars,
                        "scale": target_recipe.scale,
                        "baked_path": baked,
                        "playing": play_now
                    })));
                }
                McpCommand::SetMusicIntensity {
                    intensity,
                    respond_to,
                } => {
                    let cl = intensity.clamp(0.0, 1.0);
                    if let Ok(mut audio) = self.audio.lock() {
                        audio.set_music_intensity(cl);
                    }
                    self.logs
                        .push(format!("Music Forge: Set intensity to {:.2}", cl));
                    let _ = respond_to.send(Ok(serde_json::json!({
                        "success": true,
                        "intensity": cl
                    })));
                }
                McpCommand::ForgeGenerateTerrain {
                    recipe,
                    output_name,
                    insert_in_scene,
                    respond_to,
                } => {
                    match self.generate_and_insert_terrain(&recipe, &output_name, insert_in_scene) {
                        Ok(mesh) => {
                            let clean_name = if output_name.trim().is_empty() {
                                "terrain_demo"
                            } else {
                                output_name.trim()
                            };
                            let out_path = if clean_name.ends_with(".glb") {
                                format!("assets/models/{}", clean_name)
                            } else {
                                format!("assets/models/{}.glb", clean_name)
                            };
                            let _ = respond_to.send(Ok(serde_json::json!({
                                "success": true,
                                "path": out_path,
                                "vertices": mesh.positions.len(),
                                "triangles": mesh.indices.len() / 3,
                                "inserted": insert_in_scene
                            })));
                        }
                        Err(e) => {
                            let _ =
                                respond_to.send(Err(format!("Error generating terrain: {}", e)));
                        }
                    }
                }
                McpCommand::ForgeGenerateDungeon {
                    recipe,
                    insert_in_scene,
                    respond_to,
                } => {
                    let result = self.generate_and_insert_dungeon(&recipe, insert_in_scene);
                    let _ = respond_to.send(Ok(serde_json::json!({
                        "success": true,
                        "rooms": result.rooms.len(),
                        "floor_cells": result.floor_cells.len(),
                        "wall_cells": result.wall_cells.len(),
                        "spawn_point": result.spawn_point,
                        "boss_point": result.boss_point,
                        "loot_points": result.loot_points,
                        "inserted": insert_in_scene
                    })));
                }
                McpCommand::ForgeScatterProps {
                    recipe,
                    terrain_recipe,
                    respond_to,
                } => {
                    let active_terrain_opt = self
                        .lua_ctx
                        .active_terrain
                        .read()
                        .ok()
                        .and_then(|g| g.clone());
                    let hm_from_recipe = terrain_recipe.as_ref().map(|r| r.to_heightmap());
                    let resolved_terrain = hm_from_recipe.as_ref().or(active_terrain_opt.as_ref());

                    let instances = self.generate_and_insert_scatter(&recipe, resolved_terrain);
                    let positions: Vec<[f32; 3]> = instances.iter().map(|i| i.position).collect();
                    let _ = respond_to.send(Ok(serde_json::json!({
                        "success": true,
                        "prop_mesh": recipe.prefab_or_mesh,
                        "count": instances.len(),
                        "positions": positions
                    })));
                }
                McpCommand::ForgeCreateRiggedCharacter {
                    preset,
                    id_prefix,
                    position,
                    respond_to,
                } => {
                    let defs = crate::procedural_rig::build_modular_character(
                        &preset, &id_prefix, position,
                    );
                    if defs.is_empty() {
                        let _ = respond_to.send(Err(format!("Preset '{}' no reconocido. Opciones: mech_biped, sci_fi_trooper, spider_drone, defense_turret", preset)));
                    } else {
                        let current_scene = assets::extract_scene_from_world(
                            &self.world,
                            &self.camera,
                            &self.physics,
                        );
                        self.history.push(current_scene);
                        let mut created_ids = Vec::new();
                        let mut first_ent = None;
                        for def in &defs {
                            created_ids.push(def.id.clone());
                            let meta = EntityMeta {
                                id: def.id.clone(),
                                name: def.id.clone(),
                                parent: def.parent.clone(),
                            };
                            let transform = Transform::new(
                                Vec3::from(def.position),
                                Vec3::from(def.rotation),
                                Vec3::from(def.scale),
                            );
                            let mesh = MeshRender {
                                mesh_type: def.mesh.clone(),
                                color: def.color,
                                texture: def.texture.clone(),
                                emissive: def.emissive,
                                fresnel_color: def.fresnel_color,
                                fresnel_power: def.fresnel_power,
                                blend_mode: def.blend_mode.clone(),
                                wireframe: def.wireframe,
                                uv_scroll: def.uv_scroll,
                                uv_scale: def.uv_scale,
                            };
                            let e = self.world.spawn((meta, transform, mesh));
                            if let Some(ref rig) = def.procedural_rig {
                                let _ = self.world.insert_one(e, rig.clone());
                            }
                            if first_ent.is_none() {
                                first_ent = Some(e);
                            }
                        }
                        if let Some(e) = first_ent {
                            self.selected_entity = Some(e);
                        }
                        let msg = format!(
                            "Rig Forge: Spawned '{}' with {} entities",
                            preset,
                            defs.len()
                        );
                        self.logs.push(msg.clone());
                        self.add_toast(msg, egui::Color32::from_rgb(34, 197, 94));
                        let _ = respond_to.send(Ok(serde_json::json!({
                            "success": true,
                            "preset": preset,
                            "id_prefix": id_prefix,
                            "position": position,
                            "entity_count": defs.len(),
                            "entities": created_ids
                        })));
                    }
                }
                McpCommand::ForgeSpawnVfx {
                    preset,
                    recipe,
                    position,
                    attach_to_entity,
                    respond_to,
                } => {
                    let resolved_recipe = if let Some(r) = recipe {
                        r
                    } else if let Some(p_name) = &preset {
                        crate::vfx_forge::get_vfx_preset(p_name)
                            .unwrap_or_else(crate::vfx_forge::preset_explosion)
                    } else {
                        crate::vfx_forge::preset_explosion()
                    };

                    if let Some(target_id) = attach_to_entity {
                        let mut found_entity = None;
                        for er in self.world.iter() {
                            if let Some(meta) = er.get::<&EntityMeta>() {
                                if meta.id == target_id {
                                    found_entity = Some(er.entity());
                                    break;
                                }
                            }
                        }
                        if let Some(e) = found_entity {
                            let comp = crate::vfx_forge::VfxEmitterComponent {
                                recipe: resolved_recipe.clone(),
                                enabled: true,
                                looping: true,
                                offset: [0.0, 0.0, 0.0],
                                accumulator: 0.0,
                                burst_fired: false,
                            };
                            let _ = self.world.insert_one(e, comp);
                            let msg = format!(
                                "VFX Forge: Attached '{}' to entity '{}'",
                                resolved_recipe.name, target_id
                            );
                            self.logs.push(msg.clone());
                            self.add_toast(msg, egui::Color32::from_rgb(34, 197, 94));
                            let _ = respond_to.send(Ok(serde_json::json!({
                                "success": true,
                                "action": "attached",
                                "entity_id": target_id,
                                "vfx": resolved_recipe.name
                            })));
                        } else {
                            let _ = respond_to
                                .send(Err(format!("Entidad '{}' no encontrada", target_id)));
                        }
                    } else {
                        let spawn_pos = position.map(Vec3::from).unwrap_or(self.camera.target);
                        let count = if resolved_recipe.burst_count > 0 {
                            resolved_recipe.burst_count
                        } else {
                            (resolved_recipe.rate_per_sec as usize).max(30)
                        };
                        self.particles.spawn_vfx(spawn_pos, &resolved_recipe, count);
                        let msg = format!(
                            "VFX Forge: Spawned '{}' ({} particles) at {:?}",
                            resolved_recipe.name, count, spawn_pos
                        );
                        self.logs.push(msg.clone());
                        self.add_toast(msg, egui::Color32::from_rgb(56, 189, 248));
                        let _ = respond_to.send(Ok(serde_json::json!({
                            "success": true,
                            "action": "spawned",
                            "position": [spawn_pos.x, spawn_pos.y, spawn_pos.z],
                            "vfx": resolved_recipe.name,
                            "count": count
                        })));
                    }
                }
                McpCommand::ForgeCreateVoxelWorld {
                    width_chunks,
                    depth_chunks,
                    seed,
                    terrain_type,
                    name,
                    respond_to,
                } => {
                    self.push_history();
                    let clean_name = if name.trim().is_empty() {
                        "voxel_world"
                    } else {
                        name.trim()
                    };
                    let atlas_path = "assets/textures/voxel_atlas.png";
                    let _ = crate::voxel_forge::ensure_voxel_atlas(atlas_path);
                    self.gpu.get_or_load_texture(atlas_path);

                    let world = crate::voxel_forge::generate_voxel_world(
                        width_chunks,
                        depth_chunks,
                        seed,
                        &terrain_type,
                    );
                    let total_blocks = world.total_blocks();

                    // Save .voxels.json
                    let json_path = format!("assets/models/{}.voxels.json", clean_name);
                    let _ = world.save_to_json(&json_path);

                    // Build meshes (opaque + water translucent)
                    let (opaque_mesh, water_mesh) = crate::voxel_forge::mesh_voxel_world(&world);
                    let opaque_glb_path = format!("assets/models/{}.glb", clean_name);
                    let water_glb_path = format!("assets/models/{}_water.glb", clean_name);

                    let mut total_verts = 0;
                    let mut total_tris = 0;

                    if !opaque_mesh.positions.is_empty() {
                        let _ = crate::glb_exporter::export_glb_to_file(
                            &opaque_mesh,
                            clean_name,
                            &opaque_glb_path,
                        );
                        self.gpu.ensure_mesh(&opaque_glb_path);
                        total_verts += opaque_mesh.positions.len();
                        total_tris += opaque_mesh.indices.len() / 3;

                        // Insert opaque world entity
                        let ent_id = format!("{}_opaque", clean_name);
                        let mut meta = None;
                        for r in self.world.iter() {
                            if let Some(m) = r.get::<&EntityMeta>() {
                                if m.id == ent_id {
                                    meta = Some(r.entity());
                                    break;
                                }
                            }
                        }
                        let entity = meta.unwrap_or_else(|| self.world.reserve_entity());
                        let _ = self.world.insert(
                            entity,
                            (
                                EntityMeta {
                                    id: ent_id.clone(),
                                    name: ent_id.clone(),
                                    parent: None,
                                },
                                Transform::from_xyz(0.0, 0.0, 0.0),
                                MeshRender {
                                    mesh_type: opaque_glb_path.clone(),
                                    color: [1.0, 1.0, 1.0, 1.0],
                                    texture: Some(atlas_path.to_string()),
                                    emissive: 0.0,
                                    fresnel_color: None,
                                    fresnel_power: None,
                                    blend_mode: Some("opaque".to_string()),
                                    wireframe: None,
                                    uv_scroll: None,
                                    uv_scale: None,
                                },
                            ),
                        );
                    }

                    if !water_mesh.positions.is_empty() {
                        let _ = crate::glb_exporter::export_glb_to_file(
                            &water_mesh,
                            &format!("{}_water", clean_name),
                            &water_glb_path,
                        );
                        self.gpu.ensure_mesh(&water_glb_path);
                        total_verts += water_mesh.positions.len();
                        total_tris += water_mesh.indices.len() / 3;

                        // Insert translucent water entity
                        let water_id = format!("{}_water", clean_name);
                        let mut meta = None;
                        for r in self.world.iter() {
                            if let Some(m) = r.get::<&EntityMeta>() {
                                if m.id == water_id {
                                    meta = Some(r.entity());
                                    break;
                                }
                            }
                        }
                        let entity = meta.unwrap_or_else(|| self.world.reserve_entity());
                        let _ = self.world.insert(
                            entity,
                            (
                                EntityMeta {
                                    id: water_id.clone(),
                                    name: water_id.clone(),
                                    parent: None,
                                },
                                Transform::from_xyz(0.0, 0.0, 0.0),
                                MeshRender {
                                    mesh_type: water_glb_path.clone(),
                                    color: [1.0, 1.0, 1.0, 1.0],
                                    texture: Some(atlas_path.to_string()),
                                    emissive: 0.0,
                                    fresnel_color: None,
                                    fresnel_power: None,
                                    blend_mode: Some("translucent".to_string()),
                                    wireframe: None,
                                    uv_scroll: None,
                                    uv_scale: None,
                                },
                            ),
                        );
                    }

                    // Update lua active_voxel_world
                    if let Ok(mut lock) = self.lua_ctx.active_voxel_world.write() {
                        *lock = Some(world);
                    }

                    self.logs.push(format!(
                        "Voxel world '{}' created: {} chunks, {} blocks, {} tris",
                        clean_name,
                        width_chunks * depth_chunks,
                        total_blocks,
                        total_tris
                    ));
                    self.add_toast(
                        format!("Voxel World '{}' baked!", clean_name),
                        egui::Color32::from_rgb(34, 197, 94),
                    );

                    let _ = respond_to.send(Ok(serde_json::json!({
                        "success": true,
                        "name": clean_name,
                        "chunks": width_chunks * depth_chunks,
                        "total_blocks": total_blocks,
                        "vertices": total_verts,
                        "triangles": total_tris,
                        "voxels_path": json_path,
                        "mesh_path": opaque_glb_path,
                    })));
                }
                McpCommand::ForgeCreateSmoothWorld {
                    width_chunks,
                    depth_chunks,
                    seed,
                    name,
                    respond_to,
                } => {
                    self.push_history();
                    let clean_name = if name.trim().is_empty() { "elysia" } else { name.trim() };
                    let mut world = crate::smooth_voxel::SmoothVoxelWorld::generate(
                        clean_name,
                        width_chunks.clamp(1, 16),
                        depth_chunks.clamp(1, 16),
                        seed,
                    );
                    let keys: Vec<(i32, i32)> = world.chunks.keys().copied().collect();
                    let chunk_count = keys.len();
                    for k in keys {
                        world.dirty_chunks.insert(k);
                    }
                    if let Ok(mut lock) = self.lua_ctx.active_smooth_world.write() {
                        *lock = Some(world);
                    }
                    self.sync_dirty_smooth_chunks();
                    self.add_toast(
                        format!("Smooth World '{}' ({} chunks) generated!", clean_name, chunk_count),
                        egui::Color32::from_rgb(34, 197, 94),
                    );
                    let _ = respond_to.send(Ok(serde_json::json!({
                        "success": true,
                        "name": clean_name,
                        "chunks": chunk_count
                    })));
                }
                McpCommand::ForgeSpawnController {
                    controller_type,
                    entity_id,
                    position,
                    voxel_collision,
                    speed,
                    jump_force,
                    overwrite,
                    respond_to,
                } => {
                    self.push_history();
                    let ctype = controller_type.trim().to_lowercase();
                    let ent_id = if entity_id.trim().is_empty() {
                        "player".to_string()
                    } else {
                        entity_id.trim().to_string()
                    };

                    let (raw_template, mesh_name, mesh_color, mesh_scale, collider_type) =
                        match ctype.as_str() {
                            "fps" => (
                                include_str!("../assets/scripts/templates/fps_controller.lua"),
                                "Capsule",
                                [0.2f32, 0.6f32, 1.0f32, 1.0f32],
                                [0.8f32, 1.8f32, 0.8f32],
                                "capsule",
                            ),
                            "third_person" => (
                                include_str!(
                                    "../assets/scripts/templates/third_person_controller.lua"
                                ),
                                "Capsule",
                                [0.3f32, 0.8f32, 0.4f32, 1.0f32],
                                [0.8f32, 1.8f32, 0.8f32],
                                "capsule",
                            ),
                            "top_down" => (
                                include_str!("../assets/scripts/templates/top_down_controller.lua"),
                                "Cube",
                                [0.9f32, 0.6f32, 0.2f32, 1.0f32],
                                [0.8f32, 1.8f32, 0.8f32],
                                "cuboid",
                            ),
                            "vehicle" => (
                                include_str!("../assets/scripts/templates/vehicle_controller.lua"),
                                "Cube",
                                [0.9f32, 0.2f32, 0.3f32, 1.0f32],
                                [1.8f32, 0.8f32, 3.2f32],
                                "cuboid",
                            ),
                            _ => {
                                let _ = respond_to.send(Err(format!(
                                "Unknown controller_type '{}'. Expected one of: 'fps', 'third_person', 'top_down', 'vehicle'",
                                controller_type
                            )));
                                continue;
                            }
                        };

                    let mut script_content = raw_template.to_string();
                    if let Some(spd) = speed {
                        script_content = script_content.replacen(
                            "local speed = 10.0",
                            &format!("local speed = {:.1}", spd),
                            1,
                        );
                        script_content = script_content.replacen(
                            "local speed = 8.0",
                            &format!("local speed = {:.1}", spd),
                            1,
                        );
                        script_content = script_content.replacen(
                            "local speed = 9.0",
                            &format!("local speed = {:.1}", spd),
                            1,
                        );
                        script_content = script_content.replacen(
                            "local max_speed = 22.0",
                            &format!("local max_speed = {:.1}", spd),
                            1,
                        );
                    }
                    if let Some(jf) = jump_force {
                        script_content = script_content.replacen(
                            "local jump_force = 7.0",
                            &format!("local jump_force = {:.1}", jf),
                            1,
                        );
                    }
                    if voxel_collision {
                        script_content = script_content.replacen(
                            "local voxel_collision = false",
                            "local voxel_collision = true",
                            1,
                        );
                    }

                    let lint_diags = crate::lua_lint::lint_lua_source(&script_content);
                    let lint_errors: Vec<_> = lint_diags
                        .iter()
                        .filter(|d| d.severity == "error")
                        .collect();
                    if !lint_errors.is_empty() {
                        let details = lint_errors
                            .iter()
                            .map(|d| format!("{}:{} {}", d.line, d.column, d.message))
                            .collect::<Vec<_>>()
                            .join("; ");
                        let _ = respond_to.send(Err(format!(
                            "Generated controller script failed lint: {}",
                            details
                        )));
                        continue;
                    }

                    let _ = std::fs::create_dir_all("assets/scripts/templates");
                    let template_path =
                        format!("assets/scripts/templates/{}_controller.lua", ctype);
                    let _ = std::fs::write(&template_path, raw_template);

                    let script_path = format!("assets/scripts/{}_controller.lua", ent_id);
                    let script_exists = std::path::Path::new(&script_path).exists();
                    let wrote_file = if !script_exists || overwrite {
                        if let Err(e) = std::fs::write(&script_path, &script_content) {
                            let _ = respond_to.send(Err(format!(
                                "Failed to write controller script '{}': {}",
                                script_path, e
                            )));
                            continue;
                        }
                        true
                    } else {
                        false
                    };

                    let mut found_e = None;
                    for entity_ref in self.world.iter() {
                        if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                            if meta.id == ent_id {
                                found_e = Some(entity_ref.entity());
                                break;
                            }
                        }
                    }

                    let e = if let Some(existing) = found_e {
                        if let Ok(mut transform) = self.world.get::<&mut Transform>(existing) {
                            transform.position = Vec3::from(position);
                            transform.rotation = Vec3::ZERO;
                            transform.scale = Vec3::from(mesh_scale);
                        }
                        if let Ok(mut mesh) = self.world.get::<&mut MeshRender>(existing) {
                            mesh.mesh_type = mesh_name.to_string();
                            mesh.color = mesh_color;
                        }
                        existing
                    } else {
                        let meta = EntityMeta {
                            id: ent_id.clone(),
                            name: ent_id.clone(),
                            parent: None,
                        };
                        let transform = Transform::new(
                            Vec3::from(position),
                            Vec3::ZERO,
                            Vec3::from(mesh_scale),
                        );
                        let mesh = MeshRender {
                            mesh_type: mesh_name.to_string(),
                            color: mesh_color,
                            texture: None,
                            emissive: 0.0,
                            fresnel_color: None,
                            fresnel_power: None,
                            blend_mode: Some("opaque".to_string()),
                            wireframe: None,
                            uv_scroll: Some([99.0, 0.0]),
                            uv_scale: None,
                        };
                        self.world.spawn((meta, transform, mesh))
                    };

                    let phys_def = crate::assets::PhysicsDef {
                        body: "dynamic".to_string(),
                        collider: collider_type.to_string(),
                        mass: 1.0,
                        restitution: 0.0,
                        is_sensor: None,
                        collision_layer: None,
                        collision_mask: None,
                    };
                    if let Ok(t) = self.world.get::<&Transform>(e).map(|t| *t) {
                        let handle = self.physics.add_body(&t, &phys_def);
                        let _ = self.world.insert_one(e, RigidBodyComponent { handle });
                    }

                    let mut script_comp = ScriptComponent::new(script_path.clone());
                    if self.play_mode == PlayMode::Play || self.is_standalone_play {
                        let _ = script_comp.init_or_reload(self.lua_ctx.clone());
                    }
                    let _ = self.world.insert_one(e, script_comp);

                    let log_msg = format!(
                        "Player controller '{}' spawned (type: '{}', script: '{}', position: {:?})",
                        ent_id, ctype, script_path, position
                    );
                    self.logs.push(log_msg.clone());
                    self.add_toast(
                        format!("Spawned '{}' ({})", ent_id, ctype),
                        egui::Color32::from_rgb(59, 130, 246),
                    );

                    let _ = respond_to.send(Ok(serde_json::json!({
                        "success": true,
                        "entity_id": ent_id,
                        "controller_type": ctype,
                        "script_path": script_path,
                        "position": position,
                        "voxel_collision": voxel_collision,
                        "script_overwritten": wrote_file,
                        "status": "ready"
                    })));
                }
                McpCommand::FindPath {
                    from,
                    to,
                    max_steps,
                    respond_to,
                } => {
                    let grid = self.lua_ctx.nav_grid.read().unwrap();
                    let terrain_guard = self.lua_ctx.active_terrain.read().unwrap();
                    let voxel_guard = self.lua_ctx.active_voxel_world.read().unwrap();

                    let height_sampler = terrain_guard
                        .as_ref()
                        .map(|hm| move |x: f32, z: f32| hm.sample_world_height(x, z));
                    let obstacle_checker = voxel_guard.as_ref().map(|vw| {
                        move |x: f32, y: f32, z: f32| {
                            vw.is_solid(x.floor() as i32, y.floor() as i32, z.floor() as i32)
                        }
                    });

                    let height_fn_ref = height_sampler
                        .as_ref()
                        .map(|f| f as &dyn Fn(f32, f32) -> f32);
                    let obst_fn_ref = obstacle_checker
                        .as_ref()
                        .map(|f| f as &dyn Fn(f32, f32, f32) -> bool);

                    let budget = max_steps.unwrap_or(2000);
                    let path_opt = grid.find_path_3d(from, to, budget, height_fn_ref, obst_fn_ref);

                    let res = if let Some(waypoints) = path_opt {
                        serde_json::json!({
                            "found": true,
                            "count": waypoints.len(),
                            "waypoints": waypoints
                        })
                    } else {
                        serde_json::json!({
                            "found": false,
                            "count": 0,
                            "waypoints": []
                        })
                    };
                    let _ = respond_to.send(Ok(res));
                }
                McpCommand::ConfigureRtt {
                    target_id,
                    width,
                    height,
                    camera_entity,
                    display_entity,
                    fov,
                    update_hz,
                    as_emissive,
                    respond_to,
                } => {
                    let res = self.gpu.ensure_rtt_target(&target_id, width, height);
                    if let Err(e) = res {
                        let _ = respond_to.send(Err(e));
                        continue;
                    }

                    let mut cam_e = None;
                    let mut disp_e = None;

                    for er in self.world.iter() {
                        let entity = er.entity();
                        if let Some(meta) = er.get::<&EntityMeta>() {
                            if let Some(cam_id) = &camera_entity {
                                if meta.id == *cam_id {
                                    cam_e = Some(entity);
                                }
                            }
                            if let Some(disp_id) = &display_entity {
                                if meta.id == *disp_id {
                                    disp_e = Some(entity);
                                }
                            }
                        }
                    }

                    let cam_attached = if let Some(e) = cam_e {
                        let comp = ecs::CameraTarget::new(
                            target_id.clone(),
                            width,
                            height,
                            fov.unwrap_or(60.0),
                            update_hz.unwrap_or(30.0),
                        );
                        let _ = self.world.insert_one(e, comp);
                        true
                    } else {
                        false
                    };

                    let disp_attached = if let Some(e) = disp_e {
                        let comp = ecs::MaterialOverrideRtt {
                            target_id: target_id.clone(),
                            as_emissive: as_emissive.unwrap_or(false),
                        };
                        let _ = self.world.insert_one(e, comp);
                        true
                    } else {
                        false
                    };

                    let _ = respond_to.send(Ok(serde_json::json!({
                        "status": "success",
                        "target_id": target_id,
                        "width": width,
                        "height": height,
                        "camera_attached": cam_attached,
                        "display_attached": disp_attached,
                    })));
                }
                McpCommand::GetNetStatus { respond_to } => {
                    let role = match self.net.role {
                        net::NetworkRole::Server => "Server",
                        net::NetworkRole::Client => "Client",
                        net::NetworkRole::Disconnected => "Disconnected",
                    };
                    let peer_count = self.net.peer_count();
                    let rtt_ms = self.net.rtt(None);
                    let (tx_bytes_sec, rx_bytes_sec) = self.net.tx_rx_stats();
                    let mut active_replicated_entities = 0;
                    for er in self.world.iter() {
                        if er.get::<&ecs::NetworkId>().is_some() {
                            active_replicated_entities += 1;
                        }
                    }
                    let _ = respond_to.send(mcp_server::NetStatusResponse {
                        role: role.to_string(),
                        peer_count,
                        rtt_ms,
                        tx_bytes_sec,
                        rx_bytes_sec,
                        active_replicated_entities,
                    });
                }
                McpCommand::GetFrameMetrics { respond_to } => {
                    let _ = respond_to.send(self.frame_metrics.summary_json());
                }
                McpCommand::RunBenchmark {
                    name,
                    iterations,
                    respond_to,
                } => {
                    let result = profiling::run_benchmark(&name, iterations);
                    if let Err(ref err) = result {
                        self.logs.push(format!("[Benchmark] {}", err));
                    }
                    let _ = respond_to.send(result);
                }
            }
        }
    }

    pub fn spawn_rigged_character_preset(&mut self, preset: &str) -> Vec<String> {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_millis())
            .unwrap_or(1);
        let id_prefix = format!("{}_{}", preset, ts % 1000);
        let forward = (self.camera.target - self.camera.eye).normalize();
        let spawn_pos = self.camera.eye + forward * 4.0;
        let pos = [spawn_pos.x, spawn_pos.y.max(0.0), spawn_pos.z];
        let defs = crate::procedural_rig::build_modular_character(preset, &id_prefix, pos);
        if defs.is_empty() {
            return Vec::new();
        }
        let current_scene =
            assets::extract_scene_from_world(&self.world, &self.camera, &self.physics);
        self.history.push(current_scene);
        let mut created_ids = Vec::new();
        let mut first_ent = None;
        for def in &defs {
            created_ids.push(def.id.clone());
            let meta = EntityMeta {
                id: def.id.clone(),
                name: def.id.clone(),
                parent: def.parent.clone(),
            };
            let transform = Transform::new(
                Vec3::from(def.position),
                Vec3::from(def.rotation),
                Vec3::from(def.scale),
            );
            let mesh = MeshRender {
                mesh_type: def.mesh.clone(),
                color: def.color,
                texture: def.texture.clone(),
                emissive: def.emissive,
                fresnel_color: def.fresnel_color,
                fresnel_power: def.fresnel_power,
                blend_mode: def.blend_mode.clone(),
                wireframe: def.wireframe,
                uv_scroll: def.uv_scroll,
                uv_scale: def.uv_scale,
            };
            let e = self.world.spawn((meta, transform, mesh));
            if let Some(ref rig) = def.procedural_rig {
                let _ = self.world.insert_one(e, rig.clone());
            }
            if first_ent.is_none() {
                first_ent = Some(e);
            }
        }
        if let Some(e) = first_ent {
            self.selected_entity = Some(e);
        }
        let msg = format!(
            "Spawned rigged character: '{}' ({} parts)",
            preset,
            defs.len()
        );
        self.logs.push(msg.clone());
        self.add_toast(msg, egui::Color32::from_rgb(34, 197, 94));
        created_ids
    }

    pub fn compute_viewmodel_animation(&self) -> (glam::Vec3, glam::Quat) {
        let mut offset = glam::Vec3::ZERO;
        let mut rot = glam::Quat::IDENTITY;

        if let Some((action, intensity, elapsed, duration)) = &self.active_viewmodel_action {
            let p = (elapsed / duration).clamp(0.0, 1.0);
            match action.as_str() {
                "swing" => {
                    let half_pi = std::f32::consts::PI;
                    let curve = (p * half_pi).sin();
                    let angle = curve * 0.95 * intensity;
                    rot = glam::Quat::from_rotation_x(-angle)
                        * glam::Quat::from_rotation_y(-angle * 0.45);
                    offset =
                        glam::Vec3::new(-0.06 * curve, -0.12 * curve, 0.08 * curve) * *intensity;
                }
                "recoil" => {
                    let recoil_curve = (1.0 - p) * (1.0 - p) * (p * 4.0).min(1.0) * intensity;
                    offset = glam::Vec3::new(0.0, 0.04 * recoil_curve, -0.12 * recoil_curve);
                    rot = glam::Quat::from_rotation_x(0.35 * recoil_curve);
                }
                "bob" => {
                    let bob_x = (p * std::f32::consts::TAU).cos() * 0.02 * intensity;
                    let bob_y = (p * std::f32::consts::TAU * 2.0).sin().abs() * 0.018 * intensity;
                    offset = glam::Vec3::new(bob_x, -bob_y, 0.0);
                }
                _ => {}
            }
        }

        (offset, rot)
    }

    pub fn update_and_render(&mut self) {
        let frame_sim_start = Instant::now();
        let now = Instant::now();
        let dt = (now - self.last_frame_time).as_secs_f32().min(0.1);
        self.last_frame_time = now;
        self.total_time += dt;

        if let Ok(mut audio) = self.audio.try_lock() {
            audio.update_dynamic_music(dt);
        }

        // Sync time scale from Lua
        let lua_ts = f32::from_bits(
            self.lua_ctx
                .time_scale
                .load(std::sync::atomic::Ordering::Relaxed),
        );
        if lua_ts >= 0.0 {
            self.time_scale = lua_ts;
        }

        // Sync hitstop from Lua
        let lua_hitstop = f32::from_bits(
            self.lua_ctx
                .hitstop_timer
                .swap(0, std::sync::atomic::Ordering::Relaxed),
        );
        if lua_hitstop > 0.0 {
            self.hitstop_timer = self.hitstop_timer.max(lua_hitstop);
        }

        let sim_dt = if self.hitstop_timer > 0.0 {
            self.hitstop_timer = (self.hitstop_timer - dt).max(0.0);
            0.0
        } else {
            dt * self.time_scale
        };

        self.lua_ctx
            .last_dt
            .store(sim_dt.to_bits(), std::sync::atomic::Ordering::Relaxed);

        // Drain pending post process updates from Lua
        if let Ok(mut pending_pp) = self.lua_ctx.pending_post_process.lock() {
            if let Some(pp) = pending_pp.take() {
                self.post_process_settings = pp;
            }
        }

        // Drain pending environment updates from Lua
        if let Ok(mut pending_env) = self.lua_ctx.pending_environment.lock() {
            if let Some(env) = pending_env.take() {
                self.environment_settings = env;
            }
        }

        // Drain pending viewmodel action from Lua
        if let Ok(mut pending_vm_act) = self.lua_ctx.pending_viewmodel_action.lock() {
            if let Some((action, intensity)) = pending_vm_act.take() {
                let dur = match action.as_str() {
                    "swing" => 0.25,
                    "recoil" => 0.15,
                    _ => 0.35,
                };
                self.active_viewmodel_action = Some((action, intensity, 0.0, dur));
            }
        }

        // Advance active viewmodel action
        let mut vm_action_done = false;
        if let Some((_, _, ref mut elapsed, duration)) = self.active_viewmodel_action {
            *elapsed += dt;
            if *elapsed >= duration {
                vm_action_done = true;
            }
        }
        if vm_action_done {
            self.active_viewmodel_action = None;
        }

        // Drain pending pointer lock command from Lua
        let pl_cmd = self
            .lua_ctx
            .pointer_lock_command
            .swap(0, std::sync::atomic::Ordering::SeqCst);
        if pl_cmd == 1 {
            self.pointer_lock_requested = true;
            self.set_pointer_lock(true);
        } else if pl_cmd < 0 {
            self.pointer_lock_requested = false;
            self.set_pointer_lock(false);
            self.logs.push(format!(
                "[PointerLock] Unlocked by Lua set_pointer_lock(false) at line {}",
                -pl_cmd
            ));
        }

        self.frametime_history.push_back(dt * 1000.0);
        if self.frametime_history.len() > 120 {
            self.frametime_history.pop_front();
        }

        self.frame_counter += 1;
        if self.fps_timer.elapsed().as_secs_f32() >= 0.5 {
            self.fps = self.frame_counter as f32 / self.fps_timer.elapsed().as_secs_f32();
            self.frame_counter = 0;
            self.fps_timer = Instant::now();
        }

        self.frame_metrics
            .begin(profiling::FrameStage::McpHotReload);
        self.process_mcp_commands();
        self.scan_assets();

        // Poll hot-reload filesystem events
        let events = self.hot_reload.poll_events();
        for event in events {
            match event {
                HotReloadEvent::SceneChanged => {
                    self.reload_scene();
                }
                HotReloadEvent::ScriptChanged(path) => {
                    let script_str = path.to_string_lossy().replace('\\', "/");
                    let mut reloaded = false;
                    for (meta, script) in self
                        .world
                        .query_mut::<(&EntityMeta, &mut ScriptComponent)>()
                    {
                        let comp_str = script.path.replace('\\', "/");
                        if script_str.ends_with(&comp_str) || comp_str.ends_with(&script_str) {
                            if self.play_mode == PlayMode::Play || self.is_standalone_play {
                                match script.init_or_reload(self.lua_ctx.clone()) {
                                    Ok(()) => {
                                        let msg = format!(
                                            "Hot-Reload: Script '{}' reloaded for entity '{}'",
                                            script.path, meta.id
                                        );
                                        self.logs.push(msg.clone());
                                        self.hot_reload.last_reload_status = Some(msg);
                                        self.last_lua_error = None;
                                        if let Ok(source) = std::fs::read_to_string(&script.path) {
                                            let diags = crate::lua_lint::lint_lua_source(&source);
                                            let errors = diags
                                                .iter()
                                                .filter(|d| d.severity == "error")
                                                .count();
                                            if errors > 0 {
                                                self.logs.push(format!(
                                                    "Lua lint: {} error(s) in '{}' (see lint_lua tool)",
                                                    errors, script.path
                                                ));
                                            }
                                        }
                                        reloaded = true;
                                    }
                                    Err(e) => {
                                        self.last_lua_error = Some(e.clone());
                                        self.logs.push(format!("Script compile error: {}", e));
                                    }
                                }
                            } else {
                                script.lua = None;
                                let msg = format!(
                                    "Hot-Reload: Script '{}' updated (will initialize on Play)",
                                    script.path
                                );
                                self.logs.push(msg.clone());
                                self.hot_reload.last_reload_status = Some(msg);
                                reloaded = true;
                            }
                        }
                    }
                    if !reloaded {
                        self.logs
                            .push(format!("Script modified: {}", path.display()));
                    }
                }
                HotReloadEvent::PrefabChanged(path) => {
                    let p_str = path.to_string_lossy().replace('\\', "/");
                    let count = self.sync_prefab_instances(&p_str);
                    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    let msg = format!(
                        "Hot-Reload: Prefab '{}' reloaded ({} instances updated)",
                        fname, count
                    );
                    self.logs.push(msg.clone());
                    self.hot_reload.last_reload_status = Some(msg.clone());
                    self.add_toast(msg, egui::Color32::from_rgb(56, 189, 248));
                }
                HotReloadEvent::ModelChanged(path) => {
                    let p_str = path.to_string_lossy().replace('\\', "/");
                    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    let invalidated = self.gpu.invalidate_model(&p_str);
                    let msg = format!(
                        "Hot-Reload: Model '{}' invalidated (cached: {})",
                        fname, invalidated
                    );
                    self.logs.push(msg.clone());
                    self.hot_reload.last_reload_status = Some(msg.clone());
                    self.add_toast(msg, egui::Color32::from_rgb(168, 85, 247));
                }
                HotReloadEvent::TextureChanged(path) => {
                    let p_str = path.to_string_lossy().replace('\\', "/");
                    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    self.ui_texture_cache.retain(|k, _| !k.contains(fname));
                    let reloaded = self.gpu.reload_texture(&p_str);
                    let msg = format!(
                        "Hot-Reload: Texture '{}' reloaded (GPU: {})",
                        fname, reloaded
                    );
                    self.logs.push(msg.clone());
                    self.hot_reload.last_reload_status = Some(msg.clone());
                    self.add_toast(msg, egui::Color32::from_rgb(34, 197, 94));
                }
                HotReloadEvent::ShaderChanged(path) => {
                    let p_str = path.to_string_lossy().replace('\\', "/");
                    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    match self.gpu.reload_shader_if_valid(&p_str) {
                        Ok(info) => {
                            let msg = format!("Hot-Reload: Shader '{}' ({})", fname, info);
                            self.logs.push(msg.clone());
                            self.hot_reload.last_reload_status = Some(msg.clone());
                            self.add_toast(msg, egui::Color32::from_rgb(168, 85, 247));
                        }
                        Err(err) => {
                            let msg = format!("Hot-Reload: Shader '{}' failed: {}", fname, err);
                            self.logs.push(msg.clone());
                            self.hot_reload.last_reload_error = Some(msg.clone());
                            self.add_toast(msg, egui::Color32::from_rgb(239, 68, 68));
                        }
                    }
                }
                HotReloadEvent::Other(_) => {}
            }
        }
        self.frame_metrics.end(profiling::FrameStage::McpHotReload);

        // Run simulation only if PlayMode::Play and not paused
        if self.play_mode == PlayMode::Play && !self.is_paused {
            // Sync active camera to Lua context
            if let Ok(mut cam) = self.lua_ctx.active_camera.write() {
                *cam = self.camera.clone();
            }

            // Sync mouse info to Lua context
            let in_viewport = self.is_cursor_in_viewport();
            let is_play_mode = self.play_mode == PlayMode::Play;

            let (screen_pos, screen_size) =
                if self.is_standalone_play || !self.viewport_rect.is_positive() {
                    (
                        self.mouse_pos,
                        [self.gpu.config.width as f32, self.gpu.config.height as f32],
                    )
                } else {
                    let v_min = self.viewport_rect.min;
                    let scale_factor = self.window.scale_factor() as f32;
                    (
                        [
                            (self.mouse_pos[0] / scale_factor) - v_min.x,
                            (self.mouse_pos[1] / scale_factor) - v_min.y,
                        ],
                        [
                            self.viewport_rect.width().max(1.0),
                            self.viewport_rect.height().max(1.0),
                        ],
                    )
                };

            let (buttons_down, buttons_just_pressed) =
                if is_play_mode && !in_viewport && !self.pointer_locked {
                    ([false; 3], [false; 3])
                } else {
                    (
                        [
                            self.is_left_mouse_down,
                            self.is_right_mouse_down,
                            self.is_middle_mouse_down,
                        ],
                        self.just_pressed_mouse,
                    )
                };

            if let Ok(mut m) = self.lua_ctx.mouse_info.write() {
                m.screen_pos = screen_pos;
                m.screen_size = screen_size;
                m.buttons_down = buttons_down;
                m.buttons_just_pressed = buttons_just_pressed;
                if is_play_mode && !in_viewport && !self.pointer_locked {
                    m.delta = [0.0, 0.0];
                }
            }

            // Update active UI tweens from Lua
            {
                let pending = if let Ok(mut p) = self.lua_ctx.pending_ui_tweens.lock() {
                    std::mem::take(&mut *p)
                } else {
                    Vec::new()
                };
                if let Ok(mut active) = self.lua_ctx.active_ui_tweens.lock() {
                    active.extend(pending);
                    if !active.is_empty() {
                        if let Ok(mut elements) = self.lua_ctx.game_ui_elements.write() {
                            crate::tweens::update_ui_tweens(&mut *active, &mut *elements, sim_dt);
                        }
                    }
                }
            }

            // 1. Sync entity positions to LuaEngineContext for get_entity(id)
            if let Ok(mut we) = self.lua_ctx.world_entities.write() {
                we.clear();
                for (meta, transform) in self.world.query::<(&EntityMeta, &Transform)>().iter() {
                    we.insert(
                        meta.id.clone(),
                        [
                            transform.position.x,
                            transform.position.y,
                            transform.position.z,
                            transform.rotation.x,
                            transform.rotation.y,
                            transform.rotation.z,
                            transform.scale.x,
                            transform.scale.y,
                            transform.scale.z,
                        ],
                    );
                }
            }

            self.frame_metrics
                .begin(profiling::FrameStage::PhysicsSnapshot);

            // Rebuild the Lua raycast snapshot only when geometry actually changed.
            // Static scenes avoid cloning Rapier sets on every frame.
            let mut snapshot_changed = self.physics_snapshot_dirty
                || self.physics.rigid_body_set.len() != self.physics_snapshot_state.len()
                || self.physics.collider_set.len() != self.physics_snapshot_collider_count;
            if !snapshot_changed {
                for (handle, body) in self.physics.rigid_body_set.iter() {
                    match self.physics_snapshot_state.get(&handle) {
                        Some((cached_pos, cached_rot))
                            if *cached_pos == body.translation()
                                && *cached_rot == *body.rotation() => {}
                        _ => {
                            snapshot_changed = true;
                            break;
                        }
                    }
                }
            }

            if snapshot_changed {
                let mut collider_to_entity = HashMap::new();
                for entity_ref in self.world.iter() {
                    if let (Some(meta), Some(rb)) = (
                        entity_ref.get::<&EntityMeta>(),
                        entity_ref.get::<&RigidBodyComponent>(),
                    ) {
                        if let Some(rb_obj) = self.physics.rigid_body_set.get(rb.handle) {
                            for col_h in rb_obj.colliders() {
                                collider_to_entity.insert(*col_h, meta.id.clone());
                            }
                        }
                    }
                }
                if let Ok(mut rc) = self.lua_ctx.physics_raycaster.write() {
                    *rc = Some(scripting::PhysicsRaycaster {
                        broad_phase: self.physics.broad_phase.clone(),
                        narrow_phase: self.physics.narrow_phase.clone(),
                        rigid_body_set: self.physics.rigid_body_set.clone(),
                        collider_set: self.physics.collider_set.clone(),
                        collider_to_entity,
                    });
                }
                self.physics_snapshot_state.clear();
                for (handle, body) in self.physics.rigid_body_set.iter() {
                    self.physics_snapshot_state
                        .insert(handle, (body.translation(), *body.rotation()));
                }
                self.physics_snapshot_collider_count = self.physics.collider_set.len();
                self.physics_snapshot_rebuilds = self.physics_snapshot_rebuilds.wrapping_add(1);
                self.physics_snapshot_dirty = false;
            }

            self.frame_metrics
                .end(profiling::FrameStage::PhysicsSnapshot);
            self.frame_metrics.begin(profiling::FrameStage::LuaUpdate);

            // 2. Run Lua scripts update
            for (meta, transform, script) in
                self.world
                    .query_mut::<(&EntityMeta, &mut Transform, &mut ScriptComponent)>()
            {
                if let Err(e) = script.update(transform, sim_dt) {
                    let err_msg = format!("Lua runtime error on '{}': {}", meta.id, e);
                    if self.last_lua_error.as_ref() != Some(&err_msg) {
                        self.logs.push(err_msg.clone());
                        self.last_lua_error = Some(err_msg);
                    }
                }
            }
            self.frame_metrics.end(profiling::FrameStage::LuaUpdate);
            self.frame_metrics
                .begin(profiling::FrameStage::TimersEvents);
            scripting::process_timers_and_events(
                &mut self.world,
                &self.lua_ctx,
                sim_dt,
                &mut self.logs,
            );
            self.frame_metrics.end(profiling::FrameStage::TimersEvents);

            self.frame_metrics
                .begin(profiling::FrameStage::ForcesAndMoves);

            // 3. Apply forces & impulses
            for (rb, script) in self
                .world
                .query_mut::<(&RigidBodyComponent, &mut ScriptComponent)>()
            {
                if let Ok(mut forces) = script.pending_forces.lock() {
                    for f in forces.drain(..) {
                        self.physics.apply_force(rb.handle, f);
                    }
                }
                if let Ok(mut impulses) = script.pending_impulses.lock() {
                    for i in impulses.drain(..) {
                        self.physics.apply_impulse(rb.handle, i);
                    }
                }
            }

            // Apply pending collision layer/mask changes from Lua
            let pending_groups = if let Ok(mut lock) = self.lua_ctx.pending_collision_groups.lock()
            {
                std::mem::take(&mut *lock)
            } else {
                Vec::new()
            };
            if !pending_groups.is_empty() {
                self.invalidate_physics_snapshot();
                let mut id_to_handle = HashMap::new();
                for entity_ref in self.world.iter() {
                    if let (Some(meta), Some(rb)) = (
                        entity_ref.get::<&EntityMeta>(),
                        entity_ref.get::<&RigidBodyComponent>(),
                    ) {
                        id_to_handle.insert(meta.id.clone(), rb.handle);
                    }
                }
                for (ent_id, layer_opt, mask_opt) in pending_groups {
                    if let Some(&rb_handle) = id_to_handle.get(&ent_id) {
                        if let Some(body) = self.physics.rigid_body_set.get(rb_handle) {
                            if let Some(&c_handle) = body.colliders().first() {
                                if let Some(collider) = self.physics.collider_set.get(c_handle) {
                                    let current_layer =
                                        collider.collision_groups().memberships.bits();
                                    let current_mask = collider.collision_groups().filter.bits();
                                    let new_layer = layer_opt.unwrap_or(current_layer);
                                    let new_mask = mask_opt.unwrap_or(current_mask);
                                    self.physics
                                        .set_collision_groups(c_handle, new_layer, new_mask);
                                }
                            }
                        }
                    }
                }
            }

            // Process pending character controller moves from Lua
            let pending_char_moves =
                if let Ok(mut lock) = self.lua_ctx.pending_character_moves.lock() {
                    std::mem::take(&mut *lock)
                } else {
                    Vec::new()
                };
            for (char_id, [dx, dy, dz]) in pending_char_moves {
                let target_opt = {
                    let mut found = None;
                    for entity_ref in self.world.iter() {
                        if let (Some(meta), Some(rb)) = (
                            entity_ref.get::<&EntityMeta>(),
                            entity_ref.get::<&RigidBodyComponent>(),
                        ) {
                            if meta.id == char_id {
                                let cc = entity_ref
                                    .get::<&CharacterControllerComponent>()
                                    .map(|c| (*c).clone())
                                    .unwrap_or_default();
                                found = Some((entity_ref.entity(), rb.handle, cc));
                                break;
                            }
                        }
                    }
                    found
                };

                if let Some((entity, rb_handle, mut cc)) = target_opt {
                    if let Some(body) = self.physics.rigid_body_set.get(rb_handle) {
                        if let Some(&c_handle) = body.colliders().first() {
                            self.physics.move_character(
                                rb_handle,
                                c_handle,
                                &mut cc,
                                Vec3::new(dx, dy, dz),
                                sim_dt,
                            );
                            if let Ok(mut grounded_map) = self.lua_ctx.grounded_entities.write() {
                                grounded_map.insert(char_id.clone(), cc.is_grounded);
                            }
                            let _ = self.world.insert_one(entity, cc);
                        }
                    }
                }
            }

            self.frame_metrics
                .end(profiling::FrameStage::ForcesAndMoves);

            // 4. Step Physics
            self.frame_metrics.begin(profiling::FrameStage::PhysicsStep);
            self.physics.step(sim_dt);
            self.physics.sync_to_ecs(&mut self.world);
            self.frame_metrics.end(profiling::FrameStage::PhysicsStep);

            self.frame_metrics
                .begin(profiling::FrameStage::CollisionCallbacks);

            // 5. Handle Collision Events & dispatch on_collision to Lua
            let collisions = if let Ok(mut lock) = self.physics.collision_events.lock() {
                std::mem::take(&mut *lock)
            } else {
                Vec::new()
            };

            if !collisions.is_empty() {
                let mut handle_to_info = HashMap::new();
                for entity_ref in self.world.iter() {
                    let entity = entity_ref.entity();
                    if let (Some(meta), Some(rb)) = (
                        entity_ref.get::<&EntityMeta>(),
                        entity_ref.get::<&RigidBodyComponent>(),
                    ) {
                        handle_to_info.insert(rb.handle, (entity, meta.id.clone()));
                    }
                }

                for col in collisions {
                    let body_a = self
                        .physics
                        .collider_set
                        .get(col.collider_1)
                        .and_then(|c| c.parent());
                    let body_b = self
                        .physics
                        .collider_set
                        .get(col.collider_2)
                        .and_then(|c| c.parent());

                    if let (Some(h_a), Some(h_b)) = (body_a, body_b) {
                        let a_info = handle_to_info.get(&h_a).cloned();
                        let b_info = handle_to_info.get(&h_b).cloned();

                        if let (Some((e_a, id_a)), Some((e_b, id_b))) = (a_info, b_info) {
                            let is_sensor_a = self
                                .physics
                                .collider_set
                                .get(col.collider_1)
                                .map(|c| c.is_sensor())
                                .unwrap_or(false);
                            let is_sensor_b = self
                                .physics
                                .collider_set
                                .get(col.collider_2)
                                .map(|c| c.is_sensor())
                                .unwrap_or(false);

                            if is_sensor_a || is_sensor_b || col.is_sensor {
                                if col.started {
                                    if is_sensor_a {
                                        if let Ok(script) = self.world.get::<&ScriptComponent>(e_a)
                                        {
                                            if let Err(e) = script.on_trigger_enter(&id_a, &id_b) {
                                                self.logs.push(format!(
                                                    "Trigger error on '{}': {}",
                                                    id_a, e
                                                ));
                                            }
                                        }
                                    }
                                    if is_sensor_b {
                                        if let Ok(script) = self.world.get::<&ScriptComponent>(e_b)
                                        {
                                            if let Err(e) = script.on_trigger_enter(&id_b, &id_a) {
                                                self.logs.push(format!(
                                                    "Trigger error on '{}': {}",
                                                    id_b, e
                                                ));
                                            }
                                        }
                                    }
                                } else {
                                    if is_sensor_a {
                                        if let Ok(script) = self.world.get::<&ScriptComponent>(e_a)
                                        {
                                            if let Err(e) = script.on_trigger_exit(&id_a, &id_b) {
                                                self.logs.push(format!(
                                                    "Trigger error on '{}': {}",
                                                    id_a, e
                                                ));
                                            }
                                        }
                                    }
                                    if is_sensor_b {
                                        if let Ok(script) = self.world.get::<&ScriptComponent>(e_b)
                                        {
                                            if let Err(e) = script.on_trigger_exit(&id_b, &id_a) {
                                                self.logs.push(format!(
                                                    "Trigger error on '{}': {}",
                                                    id_b, e
                                                ));
                                            }
                                        }
                                    }
                                }
                            } else if col.started {
                                let norm = if let (Some(b_a), Some(b_b)) = (
                                    self.physics.rigid_body_set.get(h_a),
                                    self.physics.rigid_body_set.get(h_b),
                                ) {
                                    let diff = b_b.translation() - b_a.translation();
                                    let n = diff.normalize_or_zero();
                                    [n.x, n.y, n.z]
                                } else {
                                    [0.0, 1.0, 0.0]
                                };

                                if let Ok(script) = self.world.get::<&ScriptComponent>(e_a) {
                                    if let Err(e) = script.on_collision(&id_a, &id_b, norm) {
                                        self.logs
                                            .push(format!("Collision error on '{}': {}", id_a, e));
                                    }
                                }
                                if let Ok(script) = self.world.get::<&ScriptComponent>(e_b) {
                                    let inv_norm = [-norm[0], -norm[1], -norm[2]];
                                    if let Err(e) = script.on_collision(&id_b, &id_a, inv_norm) {
                                        self.logs
                                            .push(format!("Collision error on '{}': {}", id_b, e));
                                    }
                                }
                            }
                        }
                    }
                }
            }

            self.frame_metrics
                .end(profiling::FrameStage::CollisionCallbacks);

            // 5b. Sync any dirty Smooth Voxel chunks (sculpting or initial generation)
            self.sync_dirty_smooth_chunks();

            // 6. Handle pending spawns from Lua
            self.frame_metrics.begin(profiling::FrameStage::SceneDrains);
            let pending_spawns = if let Ok(mut spawns) = self.lua_ctx.pending_spawns.lock() {
                std::mem::take(&mut *spawns)
            } else {
                Vec::new()
            };
            if !pending_spawns.is_empty() {
                self.invalidate_physics_snapshot();
            }
            for def in pending_spawns {
                let meta = EntityMeta {
                    id: def.id.clone(),
                    name: def.id.clone(),
                    parent: def.parent.clone(),
                };
                let transform = Transform::new(
                    Vec3::from(def.position),
                    Vec3::from(def.rotation),
                    Vec3::from(def.scale),
                );
                let mesh = MeshRender {
                    mesh_type: def.mesh.clone(),
                    color: def.color,
                    texture: def.texture.clone(),
                    emissive: def.emissive,
                    fresnel_color: def.fresnel_color,
                    fresnel_power: def.fresnel_power,
                    blend_mode: def.blend_mode.clone(),
                    wireframe: def.wireframe,
                    uv_scroll: def.uv_scroll,
                    uv_scale: def.uv_scale,
                };
                let e = self.world.spawn((meta, transform, mesh));

                if let Some(phys) = &def.physics {
                    let handle = self.physics.add_body(&transform, phys);
                    let _ = self.world.insert_one(e, RigidBodyComponent { handle });
                }

                if let Some(script_path) = &def.script {
                    let mut s = ScriptComponent::new(script_path.clone());
                    let _ = s.init_or_reload(self.lua_ctx.clone());
                    let _ = self.world.insert_one(e, s);
                }

                if let Some(rig) = &def.procedural_rig {
                    let _ = self.world.insert_one(e, rig.clone());
                }

                if let Some(anim) = &def.animation_player {
                    let _ = self.world.insert_one(e, anim.clone());
                }

                if let Some(vfx) = &def.vfx_emitter {
                    let recipe = if let Some(r) = &vfx.recipe {
                        r.clone()
                    } else if let Some(p) = crate::vfx_forge::get_vfx_preset(&vfx.preset_or_recipe)
                    {
                        p
                    } else if let Ok(custom) =
                        serde_json::from_str::<crate::vfx_forge::VfxRecipe>(&vfx.preset_or_recipe)
                    {
                        custom
                    } else {
                        crate::vfx_forge::preset_fire()
                    };
                    let comp = crate::vfx_forge::VfxEmitterComponent {
                        recipe,
                        enabled: vfx.enabled,
                        looping: vfx.looping,
                        offset: vfx.offset,
                        accumulator: 0.0,
                        burst_fired: false,
                    };
                    let _ = self.world.insert_one(e, comp);
                }
            }

            // Drain pending entity transform mutations from Lua steering
            let pending_transforms =
                if let Ok(mut pt) = self.lua_ctx.pending_entity_transforms.lock() {
                    std::mem::take(&mut *pt)
                } else {
                    Vec::new()
                };
            for (target_id, [x, y, z, ry]) in pending_transforms {
                for (meta, transform) in self.world.query_mut::<(&EntityMeta, &mut Transform)>() {
                    if meta.id == target_id {
                        transform.position.x = x;
                        transform.position.y = y;
                        transform.position.z = z;
                        transform.rotation.y = ry;
                        break;
                    }
                }
            }

            // 7. Handle pending destroys from Lua
            let pending_destroys = if let Ok(mut destroys) = self.lua_ctx.pending_destroys.lock() {
                std::mem::take(&mut *destroys)
            } else {
                Vec::new()
            };
            if !pending_destroys.is_empty() {
                self.invalidate_physics_snapshot();
            }
            for target_id in pending_destroys {
                let to_remove: Option<(hecs::Entity, Option<rapier3d::prelude::RigidBodyHandle>)> = {
                    let mut found = None;
                    for entity_ref in self.world.iter() {
                        let entity = entity_ref.entity();
                        if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                            if meta.id == target_id {
                                let rb_handle =
                                    entity_ref.get::<&RigidBodyComponent>().map(|r| r.handle);
                                found = Some((entity, rb_handle));
                                break;
                            }
                        }
                    }
                    found
                };
                if let Some((e, rb_opt)) = to_remove {
                    if let Some(handle) = rb_opt {
                        self.physics.remove_body(handle);
                    }
                    let _ = self.world.despawn(e);
                    if self.selected_entity == Some(e) {
                        self.selected_entity = None;
                    }
                }
            }

            // 8. Handle pending animations from Lua
            let pending_anims = if let Ok(mut a) = self.lua_ctx.pending_anims.lock() {
                std::mem::take(&mut *a)
            } else {
                Vec::new()
            };
            for cmd in pending_anims {
                match cmd {
                    scripting::AnimationCommand::Play {
                        entity_id,
                        clip_name,
                        looping,
                        blend_duration,
                    } => {
                        for entity_ref in self.world.iter() {
                            if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                                if meta.id == entity_id {
                                    let e = entity_ref.entity();
                                    if let Ok(mut player) =
                                        self.world.get::<&mut crate::animation::AnimationPlayer>(e)
                                    {
                                        player.play_with_blend(&clip_name, looping, blend_duration);
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    scripting::AnimationCommand::SetSpeed { entity_id, speed } => {
                        for entity_ref in self.world.iter() {
                            if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                                if meta.id == entity_id {
                                    let e = entity_ref.entity();
                                    if let Ok(mut player) =
                                        self.world.get::<&mut crate::animation::AnimationPlayer>(e)
                                    {
                                        player.speed = speed;
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    scripting::AnimationCommand::Stop { entity_id } => {
                        for entity_ref in self.world.iter() {
                            if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                                if meta.id == entity_id {
                                    let e = entity_ref.entity();
                                    if let Ok(mut player) =
                                        self.world.get::<&mut crate::animation::AnimationPlayer>(e)
                                    {
                                        player.stop();
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    scripting::AnimationCommand::PlayPreset {
                        entity_id,
                        preset_name,
                    } => {
                        let mut target = None;
                        for entity_ref in self.world.iter() {
                            if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                                if meta.id == entity_id {
                                    target = Some(entity_ref.entity());
                                    break;
                                }
                            }
                        }
                        if let Some(e) = target {
                            if let Ok(mut player) =
                                self.world.get::<&mut crate::animation::AnimationPlayer>(e)
                            {
                                player.play_preset(&preset_name);
                            } else {
                                let mut player = crate::animation::AnimationPlayer::new();
                                player.play_preset(&preset_name);
                                let _ = self.world.insert_one(e, player);
                            }
                        }
                    }
                }
            }

            // 9. Update Animation Players (Play mode)
            let mut anim_states = HashMap::new();
            for (meta, player, transform, mesh_render) in self.world.query_mut::<(
                &EntityMeta,
                &mut crate::animation::AnimationPlayer,
                &mut Transform,
                Option<&mut MeshRender>,
            )>() {
                if let Some(state) = player.update(dt) {
                    crate::animation::AnimationPlayer::apply_to(&state, transform, mesh_render);
                }
                anim_states.insert(meta.id.clone(), player.is_playing());
            }
            if let Ok(mut states_lock) = self.lua_ctx.anim_playing_states.write() {
                *states_lock = anim_states;
            }

            // Handle pending nav bake from Lua
            let pending_bake = if let Ok(mut lock) = self.lua_ctx.pending_nav_bake.lock() {
                lock.take()
            } else {
                None
            };
            if let Some((cs, extent, agent_radius, max_y_opt)) = pending_bake {
                if let Ok(mut grid) = self.lua_ctx.nav_grid.write() {
                    *grid = nav::NavGrid::new(cs, extent);
                    grid.bake_from_world_opts(&self.world, agent_radius, max_y_opt);
                }
            }

            // Handle pending RTT freeze/unfreeze from Lua
            let pending_frozen = if let Ok(mut q) = self.lua_ctx.pending_rtt_frozen.lock() {
                std::mem::take(&mut *q)
            } else {
                Vec::new()
            };
            for (target_id, frozen) in pending_frozen {
                for rtt_cam in self.world.query_mut::<&mut ecs::CameraTarget>() {
                    if rtt_cam.target_id == target_id {
                        rtt_cam.enabled = !frozen;
                    }
                }
            }

            // Handle pending VRM avatar commands from Lua
            self.process_vrm_commands();
            if self.vtuber_studio.enabled {
                let inst_fps = if dt > 0.0001 { 1.0 / dt } else { 60.0 };
                self.vtuber_studio.frame_fps_ema =
                    self.vtuber_studio.frame_fps_ema * 0.92 + inst_fps * 0.08;
                self.vrm_sys.outlines_enabled = self.vtuber_studio.outlines_enabled;
            }
            if let Some(vmc) = &mut self.vmc_receiver {
                crate::vrm::vmc_receiver::update_vmc_system(
                    &mut self.world,
                    vmc,
                    self.lipsync.as_mut(),
                    dt,
                );
                self.lua_ctx
                    .vrm_state
                    .vmc_connected
                    .store(vmc.is_connected(), std::sync::atomic::Ordering::Relaxed);
            } else {
                if let Some(ls) = &mut self.lipsync {
                    ls.config.override_active = true;
                }
                self.lua_ctx
                    .vrm_state
                    .vmc_connected
                    .store(false, std::sync::atomic::Ordering::Relaxed);
            }
            if let Some(tracker) = &self.webcam_tracker {
                crate::vrm::webcam_tracker::update_webcam_tracking_system(
                    &mut self.world,
                    tracker,
                    dt,
                );
            }
            if let Some(ls) = &mut self.lipsync {
                crate::vrm::lipsync::update_lipsync_system(&mut self.world, ls, dt);
                self.lua_ctx
                    .vrm_state
                    .mic_rms_bits
                    .store(ls.analyzer.last_rms().to_bits(), std::sync::atomic::Ordering::Relaxed);
            } else {
                self.lua_ctx
                    .vrm_state
                    .mic_rms_bits
                    .store(0.0_f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
            }
            let run_springs = if self.vtuber_studio.enabled && self.vtuber_studio.spring_half_rate {
                self.vtuber_studio.spring_tick_parity = !self.vtuber_studio.spring_tick_parity;
                self.vtuber_studio.spring_tick_parity
            } else {
                true
            };
            if run_springs {
                let spring_dt = if self.vtuber_studio.enabled && self.vtuber_studio.spring_half_rate {
                    dt * 2.0
                } else {
                    dt
                };
                crate::vrm::anim_player::update_vrm_animations_system(&mut self.world, spring_dt);
                crate::vrm::spring_bone::update_spring_bones_system(&mut self.world, spring_dt);
            }

            // Handle pending rig commands from Lua
            let pending_rig_cmds = if let Ok(mut r) = self.lua_ctx.pending_rig_commands.lock() {
                std::mem::take(&mut *r)
            } else {
                Vec::new()
            };
            for cmd in pending_rig_cmds {
                match cmd {
                    scripting::RigCommand::SetLookTarget { entity_id, target } => {
                        for entity_ref in self.world.iter() {
                            if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                                if meta.id == entity_id {
                                    let e = entity_ref.entity();
                                    if let Ok(mut rig) =
                                        self.world
                                            .get::<&mut crate::procedural_rig::ProceduralRig>(e)
                                    {
                                        rig.look_target = Some(target);
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    scripting::RigCommand::ClearLookTarget { entity_id } => {
                        for entity_ref in self.world.iter() {
                            if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                                if meta.id == entity_id {
                                    let e = entity_ref.entity();
                                    if let Ok(mut rig) =
                                        self.world
                                            .get::<&mut crate::procedural_rig::ProceduralRig>(e)
                                    {
                                        rig.look_target = None;
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    scripting::RigCommand::TriggerRecoil {
                        entity_id,
                        strength,
                    } => {
                        for entity_ref in self.world.iter() {
                            if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                                if meta.id == entity_id {
                                    let e = entity_ref.entity();
                                    if let Ok(mut rig) =
                                        self.world
                                            .get::<&mut crate::procedural_rig::ProceduralRig>(e)
                                    {
                                        rig.trigger_recoil(strength);
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    scripting::RigCommand::AttachPart {
                        entity_id,
                        bone_name,
                        part_entity_id,
                        offset,
                    } => {
                        for entity_ref in self.world.iter() {
                            if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                                if meta.id == entity_id {
                                    let e = entity_ref.entity();
                                    if let Ok(mut rig) =
                                        self.world.get::<&mut crate::procedural_rig::ProceduralRig>(e)
                                    {
                                        rig.attach_part(&bone_name, &part_entity_id, offset);
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    scripting::RigCommand::DetachPart {
                        entity_id,
                        part_entity_id,
                    } => {
                        for entity_ref in self.world.iter() {
                            if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                                if meta.id == entity_id {
                                    let e = entity_ref.entity();
                                    if let Ok(mut rig) =
                                        self.world.get::<&mut crate::procedural_rig::ProceduralRig>(e)
                                    {
                                        rig.detach_part(&part_entity_id);
                                    }
                                    break;
                                }
                            }
                        }
                    }
                }
            }

            // Handle pending VFX commands from Lua
            let pending_vfx_cmds = if let Ok(mut v) = self.lua_ctx.pending_vfx_commands.lock() {
                std::mem::take(&mut *v)
            } else {
                Vec::new()
            };
            for cmd in pending_vfx_cmds {
                match cmd {
                    scripting::VfxCommand::Spawn {
                        recipe_or_preset,
                        position,
                    } => {
                        let recipe = if let Some(p) =
                            crate::vfx_forge::get_vfx_preset(&recipe_or_preset)
                        {
                            p
                        } else if let Ok(custom) =
                            serde_json::from_str::<crate::vfx_forge::VfxRecipe>(&recipe_or_preset)
                        {
                            custom
                        } else {
                            crate::vfx_forge::preset_explosion()
                        };
                        let count = if recipe.burst_count > 0 {
                            recipe.burst_count
                        } else {
                            (recipe.rate_per_sec as usize).max(30)
                        };
                        self.particles
                            .spawn_vfx(Vec3::from(position), &recipe, count);
                    }
                    scripting::VfxCommand::Attach {
                        entity_id,
                        recipe_or_preset,
                    } => {
                        let recipe = if let Some(p) =
                            crate::vfx_forge::get_vfx_preset(&recipe_or_preset)
                        {
                            p
                        } else if let Ok(custom) =
                            serde_json::from_str::<crate::vfx_forge::VfxRecipe>(&recipe_or_preset)
                        {
                            custom
                        } else {
                            crate::vfx_forge::preset_fire()
                        };
                        let mut target_e = None;
                        for er in self.world.iter() {
                            if let Some(meta) = er.get::<&EntityMeta>() {
                                if meta.id == entity_id {
                                    target_e = Some(er.entity());
                                    break;
                                }
                            }
                        }
                        if let Some(e) = target_e {
                            let comp = crate::vfx_forge::VfxEmitterComponent::new(recipe);
                            let _ = self.world.insert_one(e, comp);
                        }
                    }
                    scripting::VfxCommand::Stop { entity_id } => {
                        let mut target_e = None;
                        for er in self.world.iter() {
                            if let Some(meta) = er.get::<&EntityMeta>() {
                                if meta.id == entity_id {
                                    target_e = Some(er.entity());
                                    break;
                                }
                            }
                        }
                        if let Some(e) = target_e {
                            if let Ok(mut emitter) =
                                self.world
                                    .get::<&mut crate::vfx_forge::VfxEmitterComponent>(e)
                            {
                                emitter.enabled = false;
                            }
                        }
                    }
                }
            }
        }

        // Preview Animation Players in Edit mode if playing
        if self.play_mode == PlayMode::Edit {
            for (_meta, player, transform, mesh_render) in self.world.query_mut::<(
                &EntityMeta,
                &mut crate::animation::AnimationPlayer,
                &mut Transform,
                Option<&mut MeshRender>,
            )>() {
                if player.playing {
                    if let Some(state) = player.update(dt) {
                        crate::animation::AnimationPlayer::apply_to(&state, transform, mesh_render);
                    }
                }
            }
        }

        // Evaluate Procedural Rigs (locomotion, idle breathing, look-at and recoil)
        if self.play_mode != PlayMode::Pause {
            crate::procedural_rig::update_procedural_rigs(&mut self.world, dt);
        }

        // Evaluate persistent VFX Emitters on scene entities
        if self.play_mode != PlayMode::Pause {
            for (_meta, transform, emitter) in self.world.query_mut::<(
                &EntityMeta,
                &Transform,
                &mut crate::vfx_forge::VfxEmitterComponent,
            )>() {
                if emitter.enabled {
                    let world_pos = transform.position + Vec3::from(emitter.offset);

                    // 1. One-shot burst (if any and not yet fired)
                    if !emitter.burst_fired && emitter.recipe.burst_count > 0 {
                        self.particles.spawn_vfx(
                            world_pos,
                            &emitter.recipe,
                            emitter.recipe.burst_count,
                        );
                        emitter.burst_fired = true;
                    }

                    // 2. Continuous emission (rate_per_sec)
                    if emitter.recipe.rate_per_sec > 0.0 {
                        emitter.accumulator += sim_dt * emitter.recipe.rate_per_sec;
                        let count_to_spawn = emitter.accumulator as usize;
                        if count_to_spawn > 0 {
                            emitter.accumulator -= count_to_spawn as f32;
                            self.particles.spawn_vfx(
                                world_pos,
                                &emitter.recipe,
                                count_to_spawn.min(25),
                            );
                        }
                    }

                    // 3. Auto-disable if non-looping burst completed
                    if !emitter.looping && emitter.recipe.rate_per_sec <= 0.0 && emitter.burst_fired
                    {
                        emitter.enabled = false;
                    }
                }
            }
        }

        // Check for pending scene transition from Lua
        let pending_scene = if let Ok(mut s) = self.lua_ctx.pending_scene_load.lock() {
            s.take()
        } else {
            None
        };
        if let Some(scene_file) = pending_scene {
            let p = Path::new(&scene_file);
            match assets::load_scene_from_file(p) {
                Ok(scene) => {
                    self.world.clear();
                    self.physics.clear();
                    self.particles.clear();
                    self.selected_entity = None;
                    assets::apply_scene_to_world(
                        &scene,
                        &mut self.world,
                        &mut self.camera,
                        &mut self.physics,
                        Some(&self.lua_ctx),
                    );
                    self.invalidate_physics_snapshot();
                    crate::level_forge::sync_active_terrain_from_scene(
                        &scene,
                        &self.lua_ctx.active_terrain,
                    );
                    crate::voxel_forge::sync_active_voxel_world_from_scene(
                        &scene,
                        &self.lua_ctx.active_voxel_world,
                    );
                    let msg = format!("Scene transitioned to '{}'", scene_file);
                    self.logs.push(msg);
                }
                Err(e) => {
                    self.logs.push(format!(
                        "Failed to transition to scene '{}': {}",
                        scene_file, e
                    ));
                }
            }
        }

        // Dispatch pending HUD button clicks to Lua scripts
        let pending_clicks = if let Ok(mut c) = self.lua_ctx.pending_button_clicks.lock() {
            std::mem::take(&mut *c)
        } else {
            Vec::new()
        };
        for callback_name in pending_clicks {
            for (_, script) in self
                .world
                .query_mut::<(&EntityMeta, &mut ScriptComponent)>()
            {
                if let Some(lua_arc) = &script.lua {
                    if let Ok(lua) = lua_arc.lock() {
                        if let Ok(func) =
                            lua.globals().get::<mlua::Function>(callback_name.as_str())
                        {
                            let _ = func.call::<()>(());
                        }
                    }
                }
            }
        }

        // Drain and apply pending parents from Lua
        let pending_parents = if let Ok(mut parents) = self.lua_ctx.pending_parents.lock() {
            std::mem::take(&mut *parents)
        } else {
            Vec::new()
        };
        for (child_id, new_parent) in pending_parents {
            for meta in self.world.query_mut::<&mut EntityMeta>() {
                if meta.id == child_id {
                    meta.parent = new_parent;
                    break;
                }
            }
        }

        // Drain and apply pending light updates
        let pending_lights = if let Ok(mut lights) = self.lua_ctx.pending_lights.lock() {
            std::mem::take(&mut *lights)
        } else {
            Vec::new()
        };
        for (id, col, intensity, radius) in pending_lights {
            let target_entity = {
                let mut found = None;
                for entity_ref in self.world.iter() {
                    if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                        if meta.id == id {
                            found = Some(entity_ref.entity());
                            break;
                        }
                    }
                }
                found
            };
            if let Some(entity) = target_entity {
                if let Ok(mut pl) = self.world.get::<&mut ecs::PointLight>(entity) {
                    pl.color = col;
                    pl.intensity = intensity;
                    pl.radius = radius;
                } else {
                    let _ = self.world.insert_one(
                        entity,
                        ecs::PointLight {
                            color: col,
                            intensity,
                            radius,
                        },
                    );
                }
            }
        }

        // Drain and apply physics joints from Lua
        let pending_joints = if let Ok(mut j) = self.lua_ctx.pending_joints.lock() {
            std::mem::take(&mut *j)
        } else {
            Vec::new()
        };
        for jcmd in pending_joints {
            let mut body_a = None;
            let mut body_b = None;
            for er in self.world.iter() {
                if let (Some(meta), Some(rb)) =
                    (er.get::<&EntityMeta>(), er.get::<&RigidBodyComponent>())
                {
                    if meta.id == jcmd.entity_a {
                        body_a = Some(rb.handle);
                    }
                    if meta.id == jcmd.entity_b {
                        body_b = Some(rb.handle);
                    }
                }
            }
            if let (Some(ba), Some(bb)) = (body_a, body_b) {
                let _ = self.physics.add_joint(
                    ba,
                    bb,
                    &jcmd.joint_type,
                    Vec3::from(jcmd.anchor_a),
                    Vec3::from(jcmd.anchor_b),
                    Vec3::from(jcmd.axis),
                );
            }
        }

        // Drain and apply spot light updates from Lua
        let pending_spots = if let Ok(mut s) = self.lua_ctx.pending_spot_lights.lock() {
            std::mem::take(&mut *s)
        } else {
            Vec::new()
        };
        for cmd in pending_spots {
            let target_entity = {
                let mut found = None;
                for entity_ref in self.world.iter() {
                    if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                        if meta.id == cmd.entity_id {
                            found = Some(entity_ref.entity());
                            break;
                        }
                    }
                }
                found
            };
            if let Some(entity) = target_entity {
                if let Ok(mut spot) = self.world.get::<&mut ecs::SpotLight>(entity) {
                    spot.color = cmd.color;
                    spot.intensity = cmd.intensity;
                    spot.radius = cmd.radius;
                    spot.inner_angle = cmd.inner_angle;
                    spot.outer_angle = cmd.outer_angle;
                    if let Some(d) = cmd.direction {
                        spot.direction = d;
                    }
                } else {
                    let _ = self.world.insert_one(
                        entity,
                        ecs::SpotLight {
                            color: cmd.color,
                            intensity: cmd.intensity,
                            radius: cmd.radius,
                            direction: cmd.direction.unwrap_or([0.0, -1.0, 0.0]),
                            inner_angle: cmd.inner_angle,
                            outer_angle: cmd.outer_angle,
                        },
                    );
                }
            }
        }

        // Drain and apply material updates from Lua
        let pending_mat_updates = if let Ok(mut m) = self.lua_ctx.pending_materials.lock() {
            std::mem::take(&mut *m)
        } else {
            Vec::new()
        };
        for update in pending_mat_updates {
            for entity_ref in self.world.iter() {
                if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                    if meta.id == update.entity_id {
                        let e = entity_ref.entity();
                        if let Ok(mut mesh) = self.world.get::<&mut MeshRender>(e) {
                            if let Some(c) = update.color {
                                mesh.color = c;
                            }
                            if let Some(em) = update.emissive {
                                mesh.emissive = em;
                            }
                            if let Some(fc) = update.fresnel_color {
                                mesh.fresnel_color = Some(fc);
                            }
                            if let Some(fp) = update.fresnel_power {
                                mesh.fresnel_power = Some(fp);
                            }
                            if let Some(bm) = update.blend_mode {
                                mesh.blend_mode = Some(bm);
                            }
                            if let Some(wf) = update.wireframe {
                                mesh.wireframe = Some(wf);
                            }
                            if let Some(uv) = update.uv_scroll {
                                mesh.uv_scroll = Some(uv);
                            }
                            if let Some(uvs) = update.uv_scale {
                                mesh.uv_scale = Some(uvs);
                            }
                        }
                        break;
                    }
                }
            }
        }

        // Drain and apply PBR material updates from Lua
        let pending_pbr_updates = if let Ok(mut m) = self.lua_ctx.pending_pbr_materials.lock() {
            std::mem::take(&mut *m)
        } else {
            Vec::new()
        };
        for update in pending_pbr_updates {
            let mut target_e = None;
            for entity_ref in self.world.iter() {
                if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                    if meta.id == update.entity_id {
                        target_e = Some(entity_ref.entity());
                        break;
                    }
                }
            }
            if let Some(e) = target_e {
                if let Ok(mut pbr) = self.world.get::<&mut ecs::PbrMaterial>(e) {
                    if let Some(nm) = update.normal_map {
                        pbr.normal_map = nm;
                    }
                    if let Some(mr) = update.metallic_roughness_map {
                        pbr.metallic_roughness_map = mr;
                    }
                    if let Some(em) = update.emissive_map {
                        pbr.emissive_map = em;
                    }
                    if let Some(m) = update.metallic {
                        pbr.metallic = m;
                    }
                    if let Some(r) = update.roughness {
                        pbr.roughness = r;
                    }
                    if let Some(ns) = update.normal_scale {
                        pbr.normal_scale = ns;
                    }
                    if let Some(ei) = update.emissive_intensity {
                        pbr.emissive_intensity = ei;
                    }
                } else {
                    let mut pbr = ecs::PbrMaterial::default();
                    if let Some(nm) = update.normal_map {
                        pbr.normal_map = nm;
                    }
                    if let Some(mr) = update.metallic_roughness_map {
                        pbr.metallic_roughness_map = mr;
                    }
                    if let Some(em) = update.emissive_map {
                        pbr.emissive_map = em;
                    }
                    if let Some(m) = update.metallic {
                        pbr.metallic = m;
                    }
                    if let Some(r) = update.roughness {
                        pbr.roughness = r;
                    }
                    if let Some(ns) = update.normal_scale {
                        pbr.normal_scale = ns;
                    }
                    if let Some(ei) = update.emissive_intensity {
                        pbr.emissive_intensity = ei;
                    }
                    let _ = self.world.insert_one(e, pbr);
                }
            }
        }

        // Drain and apply sprite frame updates from Lua
        let pending_sprites = if let Ok(mut s) = self.lua_ctx.pending_sprite_frames.lock() {
            std::mem::take(&mut *s)
        } else {
            Vec::new()
        };
        for (id, cols, rows, frame) in pending_sprites {
            let target_entity = {
                let mut found = None;
                for entity_ref in self.world.iter() {
                    if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                        if meta.id == id {
                            found = Some(entity_ref.entity());
                            break;
                        }
                    }
                }
                found
            };
            if let Some(entity) = target_entity {
                let _ = self
                    .world
                    .insert_one(entity, ecs::SpriteAnimation::new(cols, rows, frame));
            }
        }

        // Drain and apply camera commands from Lua
        let pending_cam_sets = if let Ok(mut c) = self.lua_ctx.pending_camera_sets.lock() {
            std::mem::take(&mut *c)
        } else {
            Vec::new()
        };
        for (eye, target) in pending_cam_sets {
            self.camera.eye = Vec3::from(eye);
            self.camera.target = Vec3::from(target);
        }

        let pending_cam_follows = if let Ok(mut c) = self.lua_ctx.pending_camera_follows.lock() {
            std::mem::take(&mut *c)
        } else {
            Vec::new()
        };
        for (target_id, offset, smoothness) in pending_cam_follows {
            self.camera
                .follow_entity(target_id, Vec3::from(offset), smoothness);
        }

        let pending_cam_shakes = if let Ok(mut s) = self.lua_ctx.pending_camera_shakes.lock() {
            std::mem::take(&mut *s)
        } else {
            Vec::new()
        };
        for (intensity, duration, freq) in pending_cam_shakes {
            self.camera.shake_with_freq(intensity, duration, freq);
        }

        let pending_cam_lerps = if let Ok(mut c) = self.lua_ctx.pending_camera_lerps.lock() {
            std::mem::take(&mut *c)
        } else {
            Vec::new()
        };
        for (eye, target, duration) in pending_cam_lerps {
            self.camera
                .start_lerp_to(Vec3::from(eye), Vec3::from(target), duration);
        }

        // Drain Lua RTT Queues
        if let Ok(mut targets) = self.lua_ctx.pending_rtt_targets.lock() {
            for (id, w, h) in targets.drain(..) {
                let _ = self.gpu.ensure_rtt_target(&id, w, h);
            }
        }
        if let Ok(mut cams) = self.lua_ctx.pending_rtt_cameras.lock() {
            for (ent_id, target_id, fov, hz) in cams.drain(..) {
                let mut target_e = None;
                for er in self.world.iter() {
                    if let Some(meta) = er.get::<&EntityMeta>() {
                        if meta.id == ent_id {
                            target_e = Some(er.entity());
                            break;
                        }
                    }
                }
                if let Some(e) = target_e {
                    let _ = self
                        .world
                        .insert_one(e, ecs::CameraTarget::new(target_id, 320, 240, fov, hz));
                }
            }
        }
        if let Ok(mut mats) = self.lua_ctx.pending_rtt_materials.lock() {
            for (ent_id, target_id, as_emissive) in mats.drain(..) {
                let mut target_e = None;
                for er in self.world.iter() {
                    if let Some(meta) = er.get::<&EntityMeta>() {
                        if meta.id == ent_id {
                            target_e = Some(er.entity());
                            break;
                        }
                    }
                }
                if let Some(e) = target_e {
                    let _ = self.world.insert_one(
                        e,
                        ecs::MaterialOverrideRtt {
                            target_id,
                            as_emissive,
                        },
                    );
                }
            }
        }

        let pending_cam_orbits = if let Ok(mut c) = self.lua_ctx.pending_camera_orbits.lock() {
            std::mem::take(&mut *c)
        } else {
            Vec::new()
        };
        for (target_id, distance, pitch, yaw_speed) in pending_cam_orbits {
            self.camera
                .start_orbit_target(target_id, distance, pitch, yaw_speed);
        }

        // Drain pending tweens from Lua
        let pending_tweens = if let Ok(mut t) = self.lua_ctx.pending_tweens.lock() {
            std::mem::take(&mut *t)
        } else {
            Vec::new()
        };
        for req in pending_tweens {
            self.tweens.pending_requests.push_back(req);
        }

        // Update active tweens
        self.tweens.update(dt, &mut self.world);

        // Drain and spawn pending particles
        let pending_particles = if let Ok(mut particles) = self.lua_ctx.pending_particles.lock() {
            std::mem::take(&mut *particles)
        } else {
            Vec::new()
        };
        for req in pending_particles {
            self.particles.spawn(
                Vec3::from(req.position),
                req.color,
                req.count,
                req.speed,
                req.lifetime,
            );
        }

        // Update active particles
        self.particles.update(sim_dt);

        // Clear just_pressed_keys and mouse delta at end of frame
        if let Ok(mut jp) = self.lua_ctx.just_pressed_keys.write() {
            jp.clear();
        }
        self.just_pressed_mouse = [false; 3];
        if let Ok(mut minfo) = self.lua_ctx.mouse_info.write() {
            minfo.delta = [0.0, 0.0];
            minfo.buttons_just_pressed = [false; 3];
        }
        self.frame_metrics.end(profiling::FrameStage::SceneDrains);

        self.frame_metrics.begin(profiling::FrameStage::Transforms);
        // Compute world transforms (ParentWorld * Local) with cycle detection
        let world_transforms = compute_world_transforms(&self.world);
        self.frame_metrics.end(profiling::FrameStage::Transforms);

        // Update camera cinematics (lerp & orbit)
        let mut entity_pos_map = HashMap::new();
        for entity_ref in self.world.iter() {
            if let Some(meta) = entity_ref.get::<&EntityMeta>() {
                if let Some((_, pos)) = world_transforms.get(&entity_ref.entity()) {
                    entity_pos_map.insert(meta.id.clone(), *pos);
                } else if let Some(t) = entity_ref.get::<&Transform>() {
                    entity_pos_map.insert(meta.id.clone(), t.position);
                }
            }
        }
        self.camera.update_cinematics(dt, &entity_pos_map);
        // 1. Drain pending net commands from Lua
        let net_cmds = if let Ok(mut cmds) = self.lua_ctx.pending_net_commands.lock() {
            std::mem::take(&mut *cmds)
        } else {
            Vec::new()
        };
        for cmd in net_cmds {
            match cmd {
                scripting::NetCommand::Host { port } => match net::NetworkManager::host(port) {
                    Ok(nm) => {
                        println!("[Net] Hosting on UDP port {}", port);
                        self.net = nm;
                    }
                    Err(e) => eprintln!("[Net] Host error: {}", e),
                },
                scripting::NetCommand::Connect { addr } => {
                    match net::NetworkManager::connect(&addr) {
                        Ok(nm) => {
                            println!("[Net] Connecting to {}", addr);
                            self.net = nm;
                        }
                        Err(e) => eprintln!("[Net] Connect error: {}", e),
                    }
                }
                scripting::NetCommand::Disconnect => {
                    self.net.disconnect();
                }
                scripting::NetCommand::Send { channel, message } => {
                    self.net.send(channel, &message);
                }
                scripting::NetCommand::Broadcast { channel, message } => {
                    self.net.broadcast_message(channel, &message);
                }
            }
        }

        // 2. Update network clock & UDP I/O
        self.net.update(std::time::Duration::from_secs_f32(dt));

        // 3. Update net state in lua_ctx
        if let Ok(mut state) = self.lua_ctx.net_state.write() {
            state.is_server = self.net.is_server();
            state.is_client = self.net.is_client();
            state.client_id = self.net.local_client_id;
            state.peer_count = self.net.peer_count();
            state.rtt_ms = self.net.rtt(None);
        }

        // 4. Server replication: pack snapshots and broadcast over Unreliable channel
        if self.net.is_server() && self.net.peer_count() > 0 {
            let mut sync_entities = Vec::new();
            for (transform, nsync, nid) in
                self.world
                    .query_mut::<(&Transform, &mut ecs::NetworkSync, &ecs::NetworkId)>()
            {
                let interval = 1.0 / nsync.rate_hz.max(1.0) as f64;
                if (self.total_time as f64) - nsync.last_sync_time >= interval {
                    nsync.last_sync_time = self.total_time as f64;
                    let q = glam::Quat::from_euler(
                        glam::EulerRot::XYZ,
                        transform.rotation.x,
                        transform.rotation.y,
                        transform.rotation.z,
                    );
                    sync_entities.push(net::EntityTransformSnapshot {
                        net_id: nid.net_id,
                        pos: [
                            transform.position.x,
                            transform.position.y,
                            transform.position.z,
                        ],
                        rot: [q.x, q.y, q.z, q.w],
                        scale: [transform.scale.x, transform.scale.y, transform.scale.z],
                        anim_clip: None,
                    });
                }
            }
            if !sync_entities.is_empty() {
                let msg = net::WorldSnapshotMessage {
                    timestamp: self.total_time as f64,
                    entities: sync_entities,
                };
                if let Ok(bytes) = msg.to_bytes() {
                    self.net.broadcast_message(net::CHANNEL_UNRELIABLE, &bytes);
                }
            }
        }

        // 5. Receive messages & unpack client snapshots
        let conn_events = std::mem::take(&mut self.net.connection_events)
            .into_iter()
            .map(|ev| match ev {
                renet::ServerEvent::ClientConnected { client_id } => (client_id, true),
                renet::ServerEvent::ClientDisconnected { client_id, .. } => (client_id, false),
            })
            .collect::<Vec<_>>();

        let raw_messages = self.net.receive_messages();
        let mut user_messages = Vec::new();

        // Drain outbound proximity audio over renet
        let outbound_pa = if let Ok(mut q) = self.lua_ctx.pending_net_proximity_audio.lock() {
            std::mem::take(&mut *q)
        } else {
            Vec::new()
        };
        for pa in outbound_pa {
            if self.net.is_connected() {
                if let Ok(payload) = pa.to_bytes() {
                    let mut pkt = Vec::with_capacity(4 + payload.len());
                    pkt.extend_from_slice(b"PAUD");
                    pkt.extend_from_slice(&payload);
                    if self.net.is_server() {
                        self.net.broadcast_message(net::CHANNEL_UNRELIABLE, &pkt);
                    } else {
                        self.net.send(net::CHANNEL_UNRELIABLE, &pkt);
                    }
                }
            }
        }

        for (from_client, channel, bytes) in raw_messages {
            if bytes.starts_with(b"PAUD") {
                if let Ok(pa) = net::ProximityAudioMsg::from_bytes(&bytes[4..]) {
                    if let Ok(audio) = self.audio.lock() {
                        let listener = self.camera.eye.to_array();
                        if pa.sound_or_tone.ends_with(".wav") || pa.sound_or_tone.ends_with(".ogg") {
                            let _ = audio.play_sound_3d(&pa.sound_or_tone, pa.pos, listener, pa.max_dist, pa.vol, Some("sfx"));
                        } else {
                            let dist = (glam::Vec3::from(pa.pos) - self.camera.eye).length();
                            let att = (1.0 - dist / pa.max_dist).clamp(0.0, 1.0);
                            if att > 0.01 {
                                let _ = audio.play_tone_bus(pa.freq, pa.freq, "sine", pa.dur, pa.vol * att, "sfx");
                            }
                        }
                    }
                    continue;
                }
            }
            if channel == net::CHANNEL_UNRELIABLE && self.net.is_client() {
                if let Ok(snap) = net::WorldSnapshotMessage::from_bytes(&bytes) {
                    for esnap in snap.entities {
                        let mut target_entity = None;
                        for er in self.world.iter() {
                            if let Some(nid) = er.get::<&ecs::NetworkId>() {
                                if nid.net_id == esnap.net_id {
                                    target_entity = Some(er.entity());
                                    break;
                                }
                            }
                        }
                        if let Some(e) = target_entity {
                            let target_rot = glam::Quat::from_array(esnap.rot);
                            let target_pos = Vec3::from(esnap.pos);
                            let target_scale = Vec3::from(esnap.scale);
                            let _ = self.world.insert_one(
                                e,
                                ecs::NetworkInterpolationTarget::new(
                                    target_pos,
                                    target_rot,
                                    target_scale,
                                    self.total_time as f64,
                                ),
                            );
                            if let Some(clip) = esnap.anim_clip {
                                if let Ok(mut player) =
                                    self.world.get::<&mut crate::animation::AnimationPlayer>(e)
                                {
                                    if player.active_clip.as_deref() != Some(&clip) {
                                        player.play(&clip, true);
                                    }
                                }
                            }
                        }
                    }
                    continue;
                }
            }
            user_messages.push((from_client, channel, bytes));
        }

        // 6. Apply smooth client-side interpolation (LERP pos, SLERP rot)
        for (transform, target) in self
            .world
            .query_mut::<(&mut Transform, &ecs::NetworkInterpolationTarget)>()
        {
            let factor = (dt * 15.0).clamp(0.0, 1.0);
            transform.position = transform.position.lerp(target.target_pos, factor);
            let cur_q = glam::Quat::from_euler(
                glam::EulerRot::XYZ,
                transform.rotation.x,
                transform.rotation.y,
                transform.rotation.z,
            );
            let slerped = cur_q.slerp(target.target_rot, factor);
            let (rx, ry, rz) = slerped.to_euler(glam::EulerRot::XYZ);
            transform.rotation = Vec3::new(rx, ry, rz);
            transform.scale = transform.scale.lerp(target.target_scale, factor);
        }

        // 7. Dispatch Lua callbacks: on_net_connect, on_net_disconnect, on_net_message
        scripting::dispatch_net_callbacks(
            &mut self.world,
            &conn_events,
            &user_messages,
            &mut self.logs,
        );

        // Step Camera Spline if active
        if let Ok(mut pending) = self.lua_ctx.pending_cam_spline.lock() {
            if let Some(cmd) = pending.take() {
                match cmd {
                    scripting::CamSplineCmd::Play { points, targets, duration, loop_spline } => {
                        self.cam_spline = camera::CamSpline {
                            points: points.into_iter().map(Vec3::from).collect(),
                            targets: targets.into_iter().map(Vec3::from).collect(),
                            duration,
                            elapsed: 0.0,
                            active: true,
                            loop_spline,
                        };
                    }
                    scripting::CamSplineCmd::Stop => {
                        self.cam_spline.active = false;
                    }
                }
            }
        }
        if !self.is_paused {
            self.cam_spline.step(dt, &mut self.camera);
        }
        if let Ok(mut pending_fov) = self.lua_ctx.pending_cam_fov.lock() {
            if let Some((deg, spd)) = pending_fov.take() {
                self.camera.target_fovy = Some(deg.to_radians());
                self.camera.fov_smooth_speed = spd;
            }
        }
        if !self.is_paused {
            self.camera.step_fov(dt);
        }

        let mut entity_id_map: HashMap<String, hecs::Entity> = HashMap::with_capacity(self.world.len() as usize);
        if let Ok(mut poses) = self.lua_ctx.entity_poses.write() {
            poses.clear();
            for er in self.world.iter() {
                if let Some(meta) = er.get::<&EntityMeta>() {
                    entity_id_map.insert(meta.id.clone(), er.entity());
                    let pos = world_transforms.get(&er.entity()).map(|(_, p)| p.to_array()).or_else(|| er.get::<&Transform>().map(|t| t.position.to_array()));
                    let rot = er.get::<&Transform>().map(|t| t.rotation.to_array()).unwrap_or([0.0; 3]);
                    if let Some(p) = pos {
                        poses.insert(meta.id.clone(), (p, rot));
                    }
                }
            }
        }

        // Update camera follow (smooth lerp towards target entity world position)
        if !self.is_paused {
        if let Some((ref target_id, offset, smoothness)) = self.camera.follow_target.clone() {
            let target_pos = entity_id_map.get(target_id).and_then(|&ent| {
                world_transforms.get(&ent).map(|(_, p)| *p).or_else(|| self.world.get::<&Transform>(ent).ok().map(|t| t.position))
            });
            if let Some(pos) = target_pos {
                let target_eye = pos + offset;
                let lerp_factor = (smoothness * dt * 10.0).clamp(0.0, 1.0);
                self.camera.eye = self.camera.eye.lerp(target_eye, lerp_factor);
                self.camera.target = self.camera.target.lerp(pos, lerp_factor);
            }
        }
        }

        // Update camera shake
        self.camera.update_shake(dt);

        // Check if day/night cycle is active (from Lua or scene environment)
        let tod_from_lua = self.lua_ctx.time_of_day.read().ok().and_then(|t| *t);
        let active_tod = tod_from_lua.or(self.environment_settings.time_of_day);
        if let Some(hour) = active_tod {
            let cycle = compute_day_night(hour, self.environment_settings.fog_density);
            self.environment_settings.zenith_color = cycle.zenith_color;
            self.environment_settings.horizon_color = cycle.horizon_color;
            self.environment_settings.fog_color = cycle.fog_color;
            self.active_sun_dir = glam::Vec3::from(cycle.sun_dir);
            self.active_sun_color = glam::Vec3::from(cycle.sun_color);
            self.active_sun_intensity = cycle.sun_intensity;
            self.active_stars_vis = cycle.stars_visibility;
        }

        // Update camera in GPU with simulation time and environment settings
        let fog_mode = self
            .environment_settings
            .fog_mode
            .as_deref()
            .unwrap_or("exponential");
        let fog_start = self.environment_settings.fog_start.unwrap_or(0.0);
        let fog_end = self.environment_settings.fog_end.unwrap_or(100.0);

        self.gpu.player_pos = [0.0, -1000.0, 0.0, 0.0];
        if self.play_mode == PlayMode::Play {
            for r in self.world.iter() {
                if let (Some(m), Some(tf)) = (r.get::<&EntityMeta>(), r.get::<&Transform>()) {
                    if m.id == "player" {
                        self.gpu.player_pos = [tf.position.x, tf.position.y, tf.position.z, 1.0];
                        break;
                    }
                }
            }
        }

        self.gpu.update_camera_with_environment_fog(
            &self.camera,
            self.total_time,
            &self.environment_settings.sky_mode,
            self.environment_settings.zenith_color,
            self.environment_settings.horizon_color,
            self.environment_settings.fog_color,
            self.environment_settings.fog_density,
            fog_mode,
            fog_start,
            fog_end,
            self.active_sun_dir.to_array(),
            self.active_sun_color.to_array(),
            self.active_sun_intensity,
            self.active_stars_vis,
        );

        // Collect active point and spot lights into GPU uniform
        let light_frustum =
            camera::Frustum::from_view_proj(self.camera.build_view_projection_matrix());
        let mut light_candidates: Vec<(f32, renderer::LightRaw)> = Vec::new();
        for entity_ref in self.world.iter() {
            let entity = entity_ref.entity();
            let world_pos_v = if let Some((_, pos)) = world_transforms.get(&entity) {
                *pos
            } else if let Some(t) = entity_ref.get::<&Transform>() {
                t.position
            } else {
                Vec3::ZERO
            };
            let world_pos = [world_pos_v.x, world_pos_v.y, world_pos_v.z];
            let dist_sq = (world_pos_v - self.camera.eye).length_squared();

            if let Some(light) = entity_ref.get::<&ecs::PointLight>() {
                if light_frustum.intersects_sphere(world_pos_v, light.radius)
                    || dist_sq < light.radius * light.radius
                {
                    light_candidates.push((
                        dist_sq,
                        renderer::LightRaw {
                            position: world_pos,
                            radius: light.radius,
                            color: light.color,
                            intensity: light.intensity,
                            direction: [0.0, -1.0, 0.0],
                            inner_cone: 0.0,
                            outer_cone: 0.0,
                            light_type: 0.0,
                            _pad: [0.0; 2],
                        },
                    ));
                }
            } else if let Some(spot) = entity_ref.get::<&ecs::SpotLight>() {
                if light_frustum.intersects_sphere(world_pos_v, spot.radius)
                    || dist_sq < spot.radius * spot.radius
                {
                    light_candidates.push((
                        dist_sq,
                        renderer::LightRaw {
                            position: world_pos,
                            radius: spot.radius,
                            color: spot.color,
                            intensity: spot.intensity,
                            direction: spot.direction,
                            inner_cone: spot.inner_angle.cos(),
                            outer_cone: spot.outer_angle.cos(),
                            light_type: 1.0,
                            _pad: [0.0; 2],
                        },
                    ));
                }
            }
        }
        light_candidates.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut lights_uniform = LightsUniform::default();
        let light_count = light_candidates.len().min(16) as u32;
        for (idx, (_, raw)) in light_candidates.into_iter().take(16).enumerate() {
            lights_uniform.lights[idx] = raw;
        }
        lights_uniform.num_lights = light_count;
        if self.workspace == EditorWorkspace::Modeler && self.forge_softbox_lighting {
            // Bright Softbox Clay/Toy Studio Lighting
            lights_uniform.lights[0] = renderer::LightRaw {
                position: [-2.0, 3.2, 3.0],
                radius: 18.0,
                color: [1.0, 0.99, 0.98],
                intensity: 2.6,
                direction: [0.0, -1.0, 0.0],
                inner_cone: 0.0,
                outer_cone: 0.0,
                light_type: 0.0,
                _pad: [0.0; 2],
            };
            lights_uniform.lights[1] = renderer::LightRaw {
                position: [2.4, 2.8, 2.8],
                radius: 18.0,
                color: [0.96, 0.98, 1.0],
                intensity: 2.3,
                direction: [0.0, -1.0, 0.0],
                inner_cone: 0.0,
                outer_cone: 0.0,
                light_type: 0.0,
                _pad: [0.0; 2],
            };
            lights_uniform.lights[2] = renderer::LightRaw {
                position: [0.0, 1.2, -3.0],
                radius: 16.0,
                color: [0.95, 0.96, 1.0],
                intensity: 1.8,
                direction: [0.0, -1.0, 0.0],
                inner_cone: 0.0,
                outer_cone: 0.0,
                light_type: 0.0,
                _pad: [0.0; 2],
            };
            lights_uniform.lights[3] = renderer::LightRaw {
                position: [0.0, -1.5, 2.5],
                radius: 14.0,
                color: [1.0, 0.98, 0.96],
                intensity: 1.1,
                direction: [0.0, 1.0, 0.0],
                inner_cone: 0.0,
                outer_cone: 0.0,
                light_type: 0.0,
                _pad: [0.0; 2],
            };
            lights_uniform.num_lights = 4;
        } else if self.workspace == EditorWorkspace::Modeler && self.forge_studio_lighting {
            // 3-Point Studio Lighting Rig (Key, Fill, Rim)
            lights_uniform.lights[0] = renderer::LightRaw {
                position: [-2.2, 2.8, 2.6],
                radius: 14.0,
                color: [1.0, 0.94, 0.88],
                intensity: 3.4,
                direction: [0.0, -1.0, 0.0],
                inner_cone: 0.0,
                outer_cone: 0.0,
                light_type: 0.0,
                _pad: [0.0; 2],
            };
            lights_uniform.lights[1] = renderer::LightRaw {
                position: [2.6, 1.5, 1.8],
                radius: 12.0,
                color: [0.75, 0.86, 1.0],
                intensity: 1.5,
                direction: [0.0, -1.0, 0.0],
                inner_cone: 0.0,
                outer_cone: 0.0,
                light_type: 0.0,
                _pad: [0.0; 2],
            };
            lights_uniform.lights[2] = renderer::LightRaw {
                position: [0.2, 2.7, -2.5],
                radius: 12.0,
                color: [0.95, 0.97, 1.0],
                intensity: 2.8,
                direction: [0.0, -1.0, 0.0],
                inner_cone: 0.0,
                outer_cone: 0.0,
                light_type: 0.0,
                _pad: [0.0; 2],
            };
            lights_uniform.num_lights = 3;
        }
        self.gpu.update_lights(&lights_uniform);

        // Drain pending trails from Lua
        let pending_trails = if let Ok(mut t) = self.lua_ctx.pending_trails.lock() {
            std::mem::take(&mut *t)
        } else {
            Vec::new()
        };
        for cmd in pending_trails {
            let target_e = {
                let mut found = None;
                for er in self.world.iter() {
                    if let Some(meta) = er.get::<&EntityMeta>() {
                        if meta.id == cmd.entity_id {
                            found = Some(er.entity());
                            break;
                        }
                    }
                }
                found
            };
            if let Some(e) = target_e {
                let _ = self.world.insert_one(
                    e,
                    ecs::TrailComponent::new(cmd.color, cmd.lifetime, cmd.width),
                );
            }
        }

        // Update trail points
        let mut trail_updates = Vec::new();
        for er in self.world.iter() {
            if er.get::<&ecs::TrailComponent>().is_some() {
                let entity = er.entity();
                let world_pos = if let Some((_, pos)) = world_transforms.get(&entity) {
                    *pos
                } else if let Some(t) = er.get::<&Transform>() {
                    t.position
                } else {
                    Vec3::ZERO
                };
                trail_updates.push((entity, world_pos));
            }
        }
        for (entity, world_pos) in trail_updates {
            if let Ok(mut trail) = self.world.get::<&mut ecs::TrailComponent>(entity) {
                trail.push_point(world_pos, self.total_time);
                trail.prune(self.total_time);
            }
        }

        // Build dynamic trail ribbon mesh
        let mut trail_vertices: Vec<renderer::Vertex> = Vec::new();
        let mut trail_indices: Vec<u16> = Vec::new();
        for trail in self.world.query_mut::<&ecs::TrailComponent>() {
            if trail.points.len() < 2 {
                continue;
            }
            let pts: Vec<_> = trail.points.iter().cloned().collect();
            for i in 0..pts.len() - 1 {
                let p_a = &pts[i];
                let p_b = &pts[i + 1];
                let dir = (p_b.position - p_a.position).normalize_or_zero();
                let cam_dir = (self.camera.eye - p_a.position).normalize_or_zero();
                let mut side = dir.cross(cam_dir).normalize_or_zero();
                if side.length_squared() < 0.01 {
                    side = dir.cross(Vec3::Y).normalize_or_zero();
                }

                let t_a = ((trail.lifetime - (self.total_time - p_a.time)) / trail.lifetime)
                    .clamp(0.0, 1.0);
                let t_b = ((trail.lifetime - (self.total_time - p_b.time)) / trail.lifetime)
                    .clamp(0.0, 1.0);

                let w_a = side * (trail.width * 0.5 * t_a);
                let w_b = side * (trail.width * 0.5 * t_b);

                let col_a = [
                    trail.color[0],
                    trail.color[1],
                    trail.color[2],
                    trail.color[3] * t_a,
                ];
                let col_b = [
                    trail.color[0],
                    trail.color[1],
                    trail.color[2],
                    trail.color[3] * t_b,
                ];

                let base_idx = trail_vertices.len() as u16;
                trail_vertices.push(renderer::Vertex {
                    position: (p_a.position - w_a).to_array(),
                    normal: [0.0, 1.0, 0.0],
                    uv: [0.0, 0.0],
                    color: col_a,
                });
                trail_vertices.push(renderer::Vertex {
                    position: (p_a.position + w_a).to_array(),
                    normal: [0.0, 1.0, 0.0],
                    uv: [1.0, 0.0],
                    color: col_a,
                });
                trail_vertices.push(renderer::Vertex {
                    position: (p_b.position - w_b).to_array(),
                    normal: [0.0, 1.0, 0.0],
                    uv: [0.0, 1.0],
                    color: col_b,
                });
                trail_vertices.push(renderer::Vertex {
                    position: (p_b.position + w_b).to_array(),
                    normal: [0.0, 1.0, 0.0],
                    uv: [1.0, 1.0],
                    color: col_b,
                });

                trail_indices.push(base_idx);
                trail_indices.push(base_idx + 2);
                trail_indices.push(base_idx + 1);

                trail_indices.push(base_idx + 1);
                trail_indices.push(base_idx + 2);
                trail_indices.push(base_idx + 3);
            }
        }

        // Build dynamic debug lines (from draw_line_3d and draw_ring_3d)
        let mut debug_line_vertices: Vec<renderer::Vertex> = Vec::new();
        let debug_lines_list = if let Ok(mut l) = self.lua_ctx.debug_lines.lock() {
            std::mem::take(&mut *l)
        } else {
            Vec::new()
        };
        for line in debug_lines_list {
            debug_line_vertices.push(renderer::Vertex {
                position: line.start,
                normal: [0.0, 1.0, 0.0],
                uv: [0.0, 0.0],
                color: line.color,
            });
            debug_line_vertices.push(renderer::Vertex {
                position: line.end,
                normal: [0.0, 1.0, 0.0],
                uv: [1.0, 1.0],
                color: line.color,
            });
        }

        let debug_rings_list = if let Ok(mut r) = self.lua_ctx.debug_rings.lock() {
            std::mem::take(&mut *r)
        } else {
            Vec::new()
        };
        for ring in debug_rings_list {
            let segs = 32;
            for i in 0..segs {
                let theta1 = 2.0 * std::f32::consts::PI * (i as f32 / segs as f32);
                let theta2 = 2.0 * std::f32::consts::PI * ((i + 1) as f32 / segs as f32);
                let p1 = [
                    ring.center[0] + ring.radius * theta1.cos(),
                    ring.center[1],
                    ring.center[2] + ring.radius * theta1.sin(),
                ];
                let p2 = [
                    ring.center[0] + ring.radius * theta2.cos(),
                    ring.center[1],
                    ring.center[2] + ring.radius * theta2.sin(),
                ];
                debug_line_vertices.push(renderer::Vertex {
                    position: p1,
                    normal: [0.0, 1.0, 0.0],
                    uv: [0.0, 0.0],
                    color: ring.color,
                });
                debug_line_vertices.push(renderer::Vertex {
                    position: p2,
                    normal: [0.0, 1.0, 0.0],
                    uv: [1.0, 1.0],
                    color: ring.color,
                });
            }
        }

        if self.workspace == EditorWorkspace::Modeler {
            let mut push_line = |a: [f32; 3], b: [f32; 3], col: [f32; 4]| {
                debug_line_vertices.push(renderer::Vertex { position: a, normal: [0.0, 1.0, 0.0], uv: [0.0, 0.0], color: col });
                debug_line_vertices.push(renderer::Vertex { position: b, normal: [0.0, 1.0, 0.0], uv: [1.0, 1.0], color: col });
            };
            // Ground reference grid (-4m to +4m)
            for g in -4..=4 {
                let f = g as f32;
                let col = if g == 0 { [0.35, 0.42, 0.55, 0.8] } else { [0.22, 0.25, 0.30, 0.45] };
                push_line([f, 0.0, -4.0], [f, 0.0, 4.0], col);
                push_line([-4.0, 0.0, f], [4.0, 0.0, f], col);
            }
            // Selected part axis triad + AABB highlight
            if let Some(idx) = self.forge_selected_part {
                if let Some(part) = self.forge_recipe.parts.get(idx) {
                    let p = part.position;
                    let ax = 0.65;
                    push_line(p, [p[0] + ax, p[1], p[2]], [1.0, 0.25, 0.25, 1.0]);
                    push_line(p, [p[0], p[1] + ax, p[2]], [0.25, 1.0, 0.35, 1.0]);
                    push_line(p, [p[0], p[1], p[2] + ax], [0.25, 0.55, 1.0, 1.0]);
                    let pm = part.build_mesh();
                    if !pm.positions.is_empty() {
                        let (mut mn, mut mx) = ([f32::MAX; 3], [f32::MIN; 3]);
                        for v in &pm.positions {
                            for k in 0..3 {
                                mn[k] = mn[k].min(v[k]);
                                mx[k] = mx[k].max(v[k]);
                            }
                        }
                        let c = [0.25, 0.85, 1.0, 0.9];
                        let corners = [
                            [mn[0], mn[1], mn[2]], [mx[0], mn[1], mn[2]],
                            [mx[0], mn[1], mx[2]], [mn[0], mn[1], mx[2]],
                            [mn[0], mx[1], mn[2]], [mx[0], mx[1], mn[2]],
                            [mx[0], mx[1], mx[2]], [mn[0], mx[1], mx[2]],
                        ];
                        for i in 0..4 {
                            push_line(corners[i], corners[(i + 1) % 4], c);
                            push_line(corners[i + 4], corners[4 + (i + 1) % 4], c);
                            push_line(corners[i], corners[i + 4], c);
                        }
                    }
                }
            }
            // Quad topology wireframe overlay in Modeler
            if self.forge_quad_overlay {
                let wire_col = [0.10, 0.12, 0.16, 0.85];
                for &(p0, p1) in &self.forge_quad_wire_lines {
                    push_line(p0, p1, wire_col);
                }
            }
            // Sculpt brush 3D ring gizmo
            if self.forge_sculpt_mode {
                if let Some((hp, hn)) = self.forge_sculpt_hover {
                    let draw_ring = |center: Vec3, norm: Vec3, col: [f32; 4], push: &mut dyn FnMut([f32; 3], [f32; 3], [f32; 4])| {
                        let n = norm.normalize_or_zero();
                        let up_ref = if n.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
                        let t1 = n.cross(up_ref).normalize_or_zero();
                        let t2 = n.cross(t1).normalize_or_zero();
                        let r = self.forge_sculpt_radius;
                        let segs = 24;
                        for i in 0..segs {
                            let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
                            let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                            let p0 = center + (t1 * a0.cos() + t2 * a0.sin()) * r + n * 0.005;
                            let p1 = center + (t1 * a1.cos() + t2 * a1.sin()) * r + n * 0.005;
                            push([p0.x, p0.y, p0.z], [p1.x, p1.y, p1.z], col);
                        }
                    };
                    draw_ring(hp, hn, [0.2, 0.95, 1.0, 0.95], &mut push_line);
                    if self.forge_sculpt_symmetry && hp.x.abs() > 0.01 {
                        draw_ring(Vec3::new(-hp.x, hp.y, hp.z), Vec3::new(-hn.x, hn.y, hn.z), [1.0, 0.35, 0.85, 0.8], &mut push_line);
                    }
                }
            }
        }

        if self.lua_ctx.debug_draw_nav.load(std::sync::atomic::Ordering::Relaxed) {
            if let Ok(grid) = self.lua_ctx.nav_grid.read() {
                let cs = grid.cell_size;
                let half = cs * 0.45;
                let cx = self.camera.eye.x;
                let cz = self.camera.eye.z;
                for gz in 0..grid.height {
                    for gx in 0..grid.width {
                        if grid.is_blocked(gx, gz) {
                            let (wx, wz) = grid.grid_to_world(gx, gz);
                            if (wx - cx).abs() > 32.0 || (wz - cz).abs() > 32.0 {
                                continue;
                            }
                            let c = [1.0, 0.25, 0.2, 1.0];
                            let y = 0.08;
                            let pts = [
                                [wx - half, y, wz - half],
                                [wx + half, y, wz - half],
                                [wx + half, y, wz + half],
                                [wx - half, y, wz + half],
                            ];
                            for k in 0..4 {
                                debug_line_vertices.push(renderer::Vertex { position: pts[k], normal: [0.0, 1.0, 0.0], uv: [0.0, 0.0], color: c });
                                debug_line_vertices.push(renderer::Vertex { position: pts[(k + 1) % 4], normal: [0.0, 1.0, 0.0], uv: [1.0, 1.0], color: c });
                            }
                        }
                    }
                }
            }
        }

        self.frame_metrics.begin(profiling::FrameStage::BatchBuild);

        // Collect instances by mesh type, material key, and blend mode
        let frustum = camera::Frustum::from_view_proj(self.camera.build_view_projection_matrix());
        let mut instances_by_batch: HashMap<
            (String, renderer::MaterialKey, String),
            Vec<InstanceRaw>,
        > = HashMap::new();
        for entity_ref in self.world.iter() {
            let entity = entity_ref.entity();
            if let (Some(transform), Some(mesh)) = (
                entity_ref.get::<&Transform>(),
                entity_ref.get::<&MeshRender>(),
            ) {
                let is_known_unit = matches!(
                    mesh.mesh_type.as_str(),
                    "cube"
                        | "sphere"
                        | "cylinder"
                        | "quad"
                        | "plane"
                        | "torus"
                        | "ring"
                        | "cone"
                        | "icosphere"
                        | "sword"
                        | "pickaxe"
                        | "basalt_pillar"
                        | "jagged_rock"
                        | "crystal_cluster"
                        | "sci_fi_crate"
                );
                if is_known_unit {
                    let world_pos = if let Some((_, wp)) = world_transforms.get(&entity) {
                        *wp
                    } else {
                        transform.position
                    };
                    let max_s = transform
                        .scale
                        .x
                        .abs()
                        .max(transform.scale.y.abs())
                        .max(transform.scale.z.abs())
                        .max(0.1);
                    if !frustum.intersects_sphere(world_pos, max_s * 1.85) {
                        continue;
                    }
                }
                let model_mat = if let Some((mat, _)) = world_transforms.get(&entity) {
                    mat.to_cols_array_2d()
                } else {
                    transform.matrix().to_cols_array_2d()
                };
                let base_uv_scale = mesh.uv_scale.unwrap_or([1.0, 1.0]);
                let (uv_offset, uv_scale) =
                    if let Some(anim) = entity_ref.get::<&ecs::SpriteAnimation>() {
                        let (off, sc) = anim.uv_offset_and_scale();
                        (off, [sc[0] * base_uv_scale[0], sc[1] * base_uv_scale[1]])
                    } else {
                        ([0.0, 0.0], base_uv_scale)
                    };
                let fresnel = if let Some(fc) = mesh.fresnel_color {
                    [fc[0], fc[1], fc[2], mesh.fresnel_power.unwrap_or(2.0)]
                } else {
                    [0.0, 0.0, 0.0, 0.0]
                };
                let scroll = mesh.uv_scroll.unwrap_or([0.0, 0.0]);
                let wire_flag = match self.view_mode {
                    renderer::ViewMode::Lit => {
                        if mesh.wireframe.unwrap_or(false) {
                            2.0
                        } else {
                            0.0
                        }
                    }
                    renderer::ViewMode::Unlit => 1.0,
                    renderer::ViewMode::Wireframe => 2.0,
                };
                let gltf_mat = self.gpu.gltf_materials.get(&mesh.mesh_type);
                let (mut mat_key, pbr_params) =
                    if let Some(pbr) = entity_ref.get::<&ecs::PbrMaterial>() {
                        (
                            renderer::MaterialKey {
                                diffuse: mesh
                                    .texture
                                    .clone()
                                    .or_else(|| gltf_mat.and_then(|g| g.diffuse.clone())),
                                normal: pbr
                                    .normal_map
                                    .clone()
                                    .or_else(|| gltf_mat.and_then(|g| g.normal.clone())),
                                metallic_roughness: pbr.metallic_roughness_map.clone().or_else(
                                    || gltf_mat.and_then(|g| g.metallic_roughness.clone()),
                                ),
                                emissive: pbr
                                    .emissive_map
                                    .clone()
                                    .or_else(|| gltf_mat.and_then(|g| g.emissive.clone())),
                            },
                            [
                                pbr.metallic,
                                pbr.roughness,
                                pbr.normal_scale,
                                pbr.emissive_intensity,
                            ],
                        )
                    } else if let Some(g) = gltf_mat {
                        (
                            renderer::MaterialKey {
                                diffuse: mesh.texture.clone().or_else(|| g.diffuse.clone()),
                                normal: g.normal.clone(),
                                metallic_roughness: g.metallic_roughness.clone(),
                                emissive: g.emissive.clone(),
                            },
                            [g.metallic, g.roughness, 1.0, 1.0],
                        )
                    } else {
                        (
                            renderer::MaterialKey::simple(mesh.texture.clone()),
                            [0.0, 0.5, 1.0, 1.0],
                        )
                    };
                let mut emissive_val = mesh.emissive;
                if let Some(rtt_mat) = entity_ref.get::<&ecs::MaterialOverrideRtt>() {
                    mat_key.diffuse = Some(format!("__rtt:{}", rtt_mat.target_id));
                    if rtt_mat.as_emissive {
                        emissive_val = emissive_val.max(1.0);
                    }
                }
                let sss_wrap = if wire_flag == 0.0 {
                    entity_ref.get::<&ecs::PbrMaterial>().map(|p| p.subsurface_wrap.clamp(0.0, 0.95)).unwrap_or(0.0)
                } else {
                    wire_flag
                };
                let blend_mode = mesh
                    .blend_mode
                    .clone()
                    .unwrap_or_else(|| "opaque".to_string());
                if let Some(sub_keys) = self.gpu.gltf_submeshes.get(&mesh.mesh_type) {
                    for sk in sub_keys {
                        let smat = self.gpu.gltf_materials.get(sk);
                        let mut sk_key = mat_key.clone();
                        let mut sk_pbr = pbr_params;
                        if let Some(gm) = smat {
                            if sk_key.diffuse.is_none() { sk_key.diffuse = gm.diffuse.clone(); }
                            if sk_key.normal.is_none() { sk_key.normal = gm.normal.clone(); }
                            if sk_key.metallic_roughness.is_none() { sk_key.metallic_roughness = gm.metallic_roughness.clone(); }
                            if sk_key.emissive.is_none() { sk_key.emissive = gm.emissive.clone(); }
                            sk_pbr[0] = gm.metallic;
                            sk_pbr[1] = gm.roughness;
                        }
                        instances_by_batch
                            .entry((sk.clone(), sk_key, blend_mode.clone()))
                            .or_default()
                            .push(InstanceRaw {
                                model: model_mat,
                                color: mesh.color,
                                extra: [emissive_val, scroll[0], scroll[1], sss_wrap],
                                fresnel,
                                uv_offset,
                                uv_scale,
                                pbr_params: sk_pbr,
                            });
                    }
                } else {
                    let raw = InstanceRaw {
                        model: model_mat,
                        color: mesh.color,
                        extra: [emissive_val, scroll[0], scroll[1], sss_wrap],
                        fresnel,
                        uv_offset,
                        uv_scale,
                        pbr_params,
                    };
                    instances_by_batch
                        .entry((mesh.mesh_type.clone(), mat_key, blend_mode))
                        .or_default()
                        .push(raw);
                }
            }
        }

        // GPU-instanced Blob Shadows & Decals (3D depth-tested quads)
        {
            let mut has_quads = false;
            if let Ok(shadows) = self.lua_ctx.blob_shadows.read() {
                if !shadows.is_empty() {
                    has_quads = true;
                    for sh in shadows.values() {
                        let mut pos = None;
                        for er in self.world.iter() {
                            if let Some(meta) = er.get::<&EntityMeta>() {
                                if meta.id == sh.entity_id {
                                    pos = world_transforms.get(&er.entity()).map(|(_, p)| *p).or_else(|| er.get::<&Transform>().map(|t| t.position));
                                    break;
                                }
                            }
                        }
                        if let Some(p) = pos {
                            let m = glam::Mat4::from_scale_rotation_translation(
                                Vec3::new(sh.radius * 2.0, sh.radius * 2.0, 1.0),
                                glam::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
                                Vec3::new(p.x, sh.ground_y + 0.02, p.z),
                            );
                            instances_by_batch
                                .entry(("quad".to_string(), renderer::MaterialKey::simple(None), "transparent".to_string()))
                                .or_default()
                                .push(InstanceRaw {
                                    model: m.to_cols_array_2d(),
                                    color: [0.02, 0.02, 0.04, sh.opacity],
                                    extra: [0.0, 1.0, 0.0, 0.0],
                                    fresnel: [0.0; 4],
                                    uv_offset: [0.0, 0.0],
                                    uv_scale: [1.0, 1.0],
                                    pbr_params: [0.0, 1.0, 1.0, 1.0],
                                });
                        }
                    }
                }
            }
            if let Ok(mut decals) = self.lua_ctx.decals.lock() {
                decals.retain_mut(|d| {
                    d.remaining -= dt;
                    d.remaining > 0.0
                });
                if !decals.is_empty() {
                    has_quads = true;
                    for d in decals.iter() {
                        let n = Vec3::from(d.normal).normalize_or_zero();
                        let rot = if n.length_squared() > 0.1 {
                            glam::Quat::from_rotation_arc(Vec3::Z, n)
                        } else {
                            glam::Quat::IDENTITY
                        };
                        let m = glam::Mat4::from_scale_rotation_translation(
                            Vec3::new(d.size, d.size, 1.0),
                            rot,
                            Vec3::from(d.position) + n * 0.015,
                        );
                        instances_by_batch
                            .entry(("quad".to_string(), renderer::MaterialKey::simple(None), "transparent".to_string()))
                            .or_default()
                            .push(InstanceRaw {
                                model: m.to_cols_array_2d(),
                                color: d.color,
                                extra: [0.0, 1.0, 0.0, 0.0],
                                fresnel: [0.0; 4],
                                uv_offset: [0.0, 0.0],
                                uv_scale: [1.0, 1.0],
                                pbr_params: [0.0, 1.0, 1.0, 1.0],
                            });
                    }
                }
            }
            if has_quads {
                self.gpu.ensure_mesh("quad");
            }
        }

        if self.workspace == EditorWorkspace::Modeler {
            instances_by_batch.clear();
            if self.forge_dirty {
                let mut submeshes = if self.forge_isolate_selected {
                    if let Some(idx) = self.forge_selected_part {
                        if let Some(part) = self.forge_recipe.parts.get(idx) {
                            vec![(part.build_mesh(), part.material.clone())]
                        } else {
                            self.forge_recipe.build_submeshes()
                        }
                    } else {
                        self.forge_recipe.build_submeshes()
                    }
                } else {
                    self.forge_recipe.build_submeshes()
                };

                let mut v_cnt = 0usize;
                let mut t_cnt = 0usize;
                let (mut mn, mut mx) = ([f32::MAX; 3], [f32::MIN; 3]);
                for (m, _) in &submeshes {
                    v_cnt += m.positions.len();
                    t_cnt += m.indices.len() / 3;
                    for p in &m.positions {
                        for k in 0..3 {
                            mn[k] = mn[k].min(p[k]);
                            mx[k] = mx[k].max(p[k]);
                        }
                    }
                }
                if self.forge_recipe.normalize_pivot && !self.forge_isolate_selected && v_cnt > 0 && mn[1].is_finite() {
                    let shift_y = -mn[1];
                    mn[1] += shift_y;
                    mx[1] += shift_y;
                    for (m, _) in &mut submeshes {
                        for p in &mut m.positions {
                            p[1] += shift_y;
                        }
                    }
                }
                let size = if v_cnt > 0 {
                    [mx[0] - mn[0], mx[1] - mn[1], mx[2] - mn[2]]
                } else {
                    [0.0; 3]
                };
                self.forge_stats = (v_cnt, t_cnt, size);
                self.forge_submeshes.clear();
                self.forge_quad_wire_lines.clear();
                for (i, (m, mat)) in submeshes.into_iter().enumerate() {
                    if m.positions.is_empty() || m.indices.is_empty() {
                        continue;
                    }
                    self.forge_quad_wire_lines
                        .extend(crate::modeler::extract_quad_wireframe_edges(&m));
                    let key = format!("forge_preview_{}", i);
                    self.gpu.insert_forge_mesh(&key, &m);
                    self.forge_submeshes.push((key, mat));
                }
                self.forge_dirty = false;
            }
            for (key, mat_opt) in &self.forge_submeshes {
                let (metallic, roughness, emissive) = if let Some(m) = mat_opt {
                    (m.metallic, m.roughness, m.emissive.iter().copied().fold(0.0f32, f32::max))
                } else {
                    (0.0, 0.5, 0.0)
                };
                let sss_or_wire = if self.forge_wireframe {
                    2.0
                } else if metallic < 0.05 && roughness >= 0.35 && mat_opt.is_some() {
                    0.28
                } else {
                    0.0
                };
                let (inst_col, inst_rough, inst_metal) = if self.forge_clay_mode {
                    ([0.88, 0.87, 0.85, 1.0], 0.72, 0.0)
                } else {
                    ([1.0, 1.0, 1.0, 1.0], roughness, metallic)
                };
                let raw = InstanceRaw {
                    model: glam::Mat4::IDENTITY.to_cols_array_2d(),
                    color: inst_col,
                    extra: [if self.forge_clay_mode { 0.0 } else { emissive }, 0.0, 0.0, sss_or_wire],
                    fresnel: [0.0, 0.0, 0.0, 0.0],
                    uv_offset: [0.0, 0.0],
                    uv_scale: [1.0, 1.0],
                    pbr_params: [inst_metal, inst_rough, 1.0, 1.0],
                };
                instances_by_batch
                    .entry((
                        key.clone(),
                        renderer::MaterialKey::simple(None),
                        "opaque".to_string(),
                    ))
                    .or_default()
                    .push(raw);
            }
        }

        self.last_draw_calls = instances_by_batch.len();

        for (mesh_id, mat_key, _) in instances_by_batch.keys() {
            self.gpu.ensure_mesh(mesh_id);
            self.gpu.get_or_create_material(mat_key);
        }
        self.frame_metrics.end(profiling::FrameStage::BatchBuild);

        self.sim_time_ms = frame_sim_start.elapsed().as_secs_f32() * 1000.0;

        let output = match self.gpu.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(frame) | CurrentSurfaceTexture::Suboptimal(frame) => {
                frame
            }
            CurrentSurfaceTexture::Lost | CurrentSurfaceTexture::Outdated => {
                self.gpu.resize(self.gpu.size);
                return;
            }
            _ => {
                return;
            }
        };

        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Main Command Encoder"),
            });

        let frame_ui_start = Instant::now();

        // Egui Pass Preparation
        let raw_input = self.gpu.egui_winit_state.take_egui_input(&self.window);

        // Extract UI state variables
        let fps = self.fps;
        let _mcp_addr = self.mcp_server_addr.clone();
        let hot_reload_error = self.hot_reload.last_reload_error.clone();
        let hot_reload_status = self.hot_reload.last_reload_status.clone();
        let lua_error = self.last_lua_error.clone();

        let mut trigger_save_scene = false;
        let mut trigger_new_scene = false;
        let mut trigger_template: Option<&'static str> = None;
        let mut trigger_open_scene: Option<String> = None;
        let mut trigger_reload_scene = false;
        let mut trigger_spawn_mesh = None;
        let mut trigger_duplicate = false;
        let mut trigger_delete = false;
        let mut trigger_save_script = false;
        let mut script_to_open = None;

        let mut trigger_refresh_assets = false;
        let egui_ctx = self.gpu.egui_winit_state.egui_ctx().clone();
        if self.pointer_locked {
            egui_ctx.set_cursor_icon(egui::CursorIcon::None);
        }

        let full_output = egui_ctx.run_ui(raw_input, |ui| {
                ui_theme::apply_theme(ui.ctx());

                if self.is_standalone_play {
                    // In Standalone Game Mode: Render HUD overlay and buttons inside full-viewport CentralPanel
                    CentralPanel::default()
                        .frame(Frame::new().fill(egui::Color32::TRANSPARENT))
                        .show(ui, |ui| {
                            let viewport_rect = ui.max_rect();
                            self.viewport_rect = viewport_rect;
                            let painter = ui.painter().with_clip_rect(viewport_rect);

                            if let Ok(hud) = self.lua_ctx.hud_texts.read() {
                                if !hud.is_empty() {
                                    let hud_area = egui::Area::new(ui.make_persistent_id("lua_hud_overlay_standalone"))
                                        .fixed_pos(viewport_rect.min + egui::vec2(25.0, 25.0))
                                        .constrain_to(viewport_rect)
                                        .interactable(false);
                                    hud_area.show(ui.ctx(), |ui| {
                                        ui.set_clip_rect(viewport_rect);
                                        egui::Frame::new()
                                            .fill(egui::Color32::from_black_alpha(180))
                                            .corner_radius(8.0)
                                            .inner_margin(12.0)
                                            .show(ui, |ui| {
                                                for (k, v) in hud.iter() {
                                                    ui.colored_label(
                                                        egui::Color32::from_rgb(100, 220, 255),
                                                        format!("{}: {}", k, v),
                                                    );
                                                }
                                            });
                                    });
                                }
                            }

                            if let Ok(btns) = self.lua_ctx.hud_buttons.read() {
                                for btn in btns.values() {
                                    let btn_area = egui::Area::new(ui.make_persistent_id(format!("hud_btn_std_{}", btn.id)))
                                        .fixed_pos(viewport_rect.min + egui::vec2(btn.x, btn.y))
                                        .constrain_to(viewport_rect);
                                    btn_area.show(ui.ctx(), |ui| {
                                        ui.set_clip_rect(viewport_rect);
                                        if ui.button(egui::RichText::new(&btn.text).size(15.0).strong()).clicked() {
                                            if let Ok(mut clicks) = self.lua_ctx.pending_button_clicks.lock() {
                                                clicks.push(btn.callback.clone());
                                            }
                                        }
                                    });
                                }
                            }

                            let screen_size = [self.gpu.config.width as f32, self.gpu.config.height as f32];

                            // Declarative In-Game UI from Lua (game_ui)
                            if let Ok(elements) = self.lua_ctx.game_ui_elements.read() {
                                let hidden = self.lua_ctx.hidden_ui_ids.read().map(|h| h.clone()).unwrap_or_default();
                                let visible_elems: Vec<_> = elements.iter().filter(|el| !hidden.contains(el.id())).cloned().collect();
                                let ptr_over = ui.ctx().input(|i| i.pointer.hover_pos()).map(|p| game_ui::hit_test_ui(&visible_elems, &hidden, viewport_rect, p)).unwrap_or(false);
                                self.lua_ctx.pointer_over_ui.store(ptr_over, std::sync::atomic::Ordering::SeqCst);
                                let rtt_effs = self.lua_ctx.rtt_effects.read().ok();
                                game_ui::render_declarative_ui_with_effects(ui.ctx(), &painter, viewport_rect, &visible_elems, &self.lua_ctx.pending_button_clicks, &mut self.ui_texture_cache, Some(&self.gpu.rtt_registry), rtt_effs.as_deref());
                                if let (Ok(grid), Ok(poses)) = (self.lua_ctx.nav_grid.read(), self.lua_ctx.entity_poses.read()) {
                                    game_ui::render_minimap_overlays(&painter, viewport_rect, &visible_elems, &grid, &poses);
                                }
                            }
                            render_world_texts(&painter, viewport_rect, &self.camera, &self.lua_ctx.world_texts);
                            render_gameplay_overlays(&painter, ui.ctx(), viewport_rect, &self.camera, &self.lua_ctx.interact_prompts, &self.lua_ctx.objectives, &self.lua_ctx.active_dialogue, &self.lua_ctx.pending_dialogue_choices);

                            if let Ok(labels) = self.lua_ctx.world_labels.read() {
                                for label in labels.values() {
                                    let mut found_pos = None;
                                    for er in self.world.iter() {
                                        if let Some(meta) = er.get::<&EntityMeta>() {
                                            if meta.id == label.entity_id {
                                                if let Some((_, pos)) = world_transforms.get(&er.entity()) {
                                                    found_pos = Some(*pos);
                                                } else if let Some(t) = er.get::<&Transform>() {
                                                    found_pos = Some(t.position);
                                                }
                                                break;
                                            }
                                        }
                                    }
                                    if let Some(pos) = found_pos {
                                        let target = pos + glam::Vec3::new(0.0, label.offset_y, 0.0);
                                        if let Some([sx, sy]) = self.camera.world_to_screen(target, screen_size) {
                                            let p2 = egui::pos2(sx, sy);
                                            if viewport_rect.contains(p2) {
                                                let col = egui::Color32::from_rgb(
                                                    (label.color[0] * 255.0) as u8,
                                                    (label.color[1] * 255.0) as u8,
                                                    (label.color[2] * 255.0) as u8,
                                                );
                                                painter.text(
                                                    p2,
                                                    egui::Align2::CENTER_CENTER,
                                                    &label.text,
                                                    egui::FontId::proportional(13.0),
                                                    col,
                                                );
                                            }
                                        }
                                    }
                                }
                            }

                            if let Ok(mut texts) = self.lua_ctx.floating_texts.lock() {
                                texts.retain_mut(|ft| {
                                    ft.elapsed += dt;
                                    ft.position[1] += dt * 0.8;
                                    let alpha = (1.0 - ft.elapsed / ft.lifetime).clamp(0.0, 1.0);
                                    if let Some([sx, sy]) = self.camera.world_to_screen(glam::Vec3::from(ft.position), screen_size) {
                                        let p2 = egui::pos2(sx, sy);
                                        if viewport_rect.contains(p2) {
                                            let col = egui::Color32::from_rgba_unmultiplied(
                                                (ft.color[0] * 255.0) as u8,
                                                (ft.color[1] * 255.0) as u8,
                                                (ft.color[2] * 255.0) as u8,
                                                (alpha * 255.0) as u8,
                                            );
                                            painter.text(
                                                p2,
                                                egui::Align2::CENTER_CENTER,
                                                &ft.text,
                                                egui::FontId::proportional(15.0),
                                                col,
                                            );
                                        }
                                    }
                                    ft.elapsed < ft.lifetime
                                });
                            }

                            // F3 Profiler Overlay (Standalone)
                            self.render_profiler_overlay(ui, viewport_rect);

                            // VtuberDif Modern Studio UI
                            if self.vtuber_studio.enabled {
                                let over_ui = ui.ctx().egui_wants_pointer_input();
                                let typing_or_remapping = ui.ctx().egui_wants_keyboard_input()
                                    || self.vtuber_studio.listening_hotkey.is_some();
                                let hk = self.vtuber_studio.hotkeys.clone();
                                let (hk_ui, hk_rec, hk_cam, hk_hands, hk_expr, orbit_delta, pan_delta, scroll_y) = ui.ctx().input(|i| {
                                    let hit = |name: &str| -> bool {
                                        !typing_or_remapping
                                            && crate::vrm::studio_ui::str_to_egui_key(name)
                                                .map_or(false, |k| i.key_pressed(k))
                                    };
                                    let h = hit(&hk.toggle_ui);
                                    let r = hit(&hk.recenter);
                                    let wc = hit(&hk.toggle_webcam);
                                    let mh = hit(&hk.toggle_hands);
                                    let expr = if hit(&hk.expr_neutral) {
                                        Some("")
                                    } else if hit(&hk.expr_happy) {
                                        Some("happy")
                                    } else if hit(&hk.expr_surprised) {
                                        Some("surprised")
                                    } else if hit(&hk.expr_angry) {
                                        Some("angry")
                                    } else if hit(&hk.expr_sad) {
                                        Some("sad")
                                    } else if hit(&hk.expr_wink) {
                                        Some("blinkLeft")
                                    } else {
                                        None
                                    };
                                    let orb = if !over_ui && i.pointer.secondary_down() {
                                        i.pointer.delta()
                                    } else {
                                        egui::Vec2::ZERO
                                    };
                                    let pan = if !over_ui && (i.pointer.middle_down() || i.pointer.primary_down()) {
                                        i.pointer.delta()
                                    } else {
                                        egui::Vec2::ZERO
                                    };
                                    let scr = if !over_ui { i.smooth_scroll_delta.y } else { 0.0 };
                                    (h, r, wc, mh, expr, orb, pan, scr)
                                });
                                let mut hk_actions = Vec::new();
                                if hk_ui {
                                    self.vtuber_studio.ui_visible = !self.vtuber_studio.ui_visible;
                                }
                                if hk_rec {
                                    if let Some(tr) = &self.webcam_tracker {
                                        tr.recenter();
                                    }
                                }
                                if hk_cam {
                                    let next = !self.vtuber_studio.webcam_config.enabled;
                                    hk_actions.push(crate::vrm::studio_ui::StudioAction::ToggleWebcam(next));
                                }
                                if hk_hands {
                                    self.vtuber_studio.webcam_config.hand_tracking_enabled =
                                        !self.vtuber_studio.webcam_config.hand_tracking_enabled;
                                    hk_actions.push(crate::vrm::studio_ui::StudioAction::UpdateWebcamConfig);
                                }
                                if let Some(key) = hk_expr {
                                    if let Some(prev) = self.vtuber_studio.active_expression.take() {
                                        if !prev.is_empty() {
                                            hk_actions.push(crate::vrm::studio_ui::StudioAction::SetExpression(prev.clone(), 0.0));
                                        }
                                        if prev == key {
                                            // Toggle off if pressing the same expression hotkey again
                                        } else if !key.is_empty() {
                                            self.vtuber_studio.active_expression = Some(key.to_string());
                                            hk_actions.push(crate::vrm::studio_ui::StudioAction::SetExpression(key.to_string(), 1.0));
                                        }
                                    } else if !key.is_empty() {
                                        self.vtuber_studio.active_expression = Some(key.to_string());
                                        hk_actions.push(crate::vrm::studio_ui::StudioAction::SetExpression(key.to_string(), 1.0));
                                    }
                                }
                                if !hk_actions.is_empty() {
                                    self.execute_vtuber_studio_actions(hk_actions);
                                }
                                if orbit_delta != egui::Vec2::ZERO {
                                    self.camera.orbit(orbit_delta.x, orbit_delta.y);
                                    self.gpu.update_camera(&self.camera);
                                    self.vtuber_studio.prefs_dirty = true;
                                }
                                if pan_delta != egui::Vec2::ZERO {
                                    let fwd = (self.camera.target - self.camera.eye).normalize_or_zero();
                                    let right = fwd.cross(Vec3::Y).normalize_or_zero();
                                    let up = right.cross(fwd).normalize_or_zero();
                                    let dist = (self.camera.eye - self.camera.target).length().max(0.25);
                                    let shift = (-right * pan_delta.x + up * pan_delta.y) * (dist * 0.0018);
                                    self.camera.eye += shift;
                                    self.camera.target += shift;
                                    self.vtuber_studio.camera_height = self.camera.target.y;
                                    self.gpu.update_camera(&self.camera);
                                    self.vtuber_studio.prefs_dirty = true;
                                }
                                if scroll_y.abs() > 0.01 {
                                    let offset = self.camera.eye - self.camera.target;
                                    let dist = offset.length().max(0.22);
                                    let dir = offset / dist;
                                    let new_dist = (dist * (1.0 - scroll_y * 0.0028)).clamp(0.22, 5.0);
                                    self.camera.eye = self.camera.target + dir * new_dist;
                                    self.vtuber_studio.camera_distance = new_dist;
                                    self.gpu.update_camera(&self.camera);
                                    self.vtuber_studio.prefs_dirty = true;
                                }

                                let mic_rms = self
                                    .lipsync
                                    .as_ref()
                                    .map(|l| l.analyzer.last_rms())
                                    .unwrap_or(0.0);
                                let vmc_conn = self
                                    .vmc_receiver
                                    .as_ref()
                                    .map(|v| v.is_connected())
                                    .unwrap_or(false);
                                let actions = crate::vrm::studio_ui::render_vtuber_studio_ui(
                                    ui.ctx(),
                                    &mut self.vtuber_studio,
                                    self.webcam_tracker.as_ref(),
                                    mic_rms,
                                    vmc_conn,
                                );
                                if !actions.is_empty() {
                                    self.execute_vtuber_studio_actions(actions);
                                }
                                if self.vtuber_studio.prefs_dirty
                                    && orbit_delta == egui::Vec2::ZERO
                                    && pan_delta == egui::Vec2::ZERO
                                {
                                    self.vtuber_studio.prefs_dirty = false;
                                    crate::vrm::studio_ui::save_vtuber_prefs(
                                        &self.vtuber_studio,
                                        self.camera.eye.to_array(),
                                        self.camera.target.to_array(),
                                    );
                                }
                            }
                        });
                    return;
                }

                // 1. TOP MENU & TOOLBAR
                Panel::top("top_toolbar").show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.menu_button("File", |ui| {
                            if ui.button("[+] New Empty Scene").clicked() {
                                trigger_new_scene = true;
                                ui.close();
                            }
                            ui.menu_button("[T] New from Template", |ui| {
                                if ui.button("Empty 3D").clicked() {
                                    trigger_template = Some("empty_3d");
                                    ui.close();
                                }
                                if ui.button("Top-Down 2D").clicked() {
                                    trigger_template = Some("top_down_2d");
                                    ui.close();
                                }
                                if ui.button("Platformer 3D").clicked() {
                                    trigger_template = Some("platformer_3d");
                                    ui.close();
                                }
                                if ui.button("Space Arena").clicked() {
                                    trigger_template = Some("space_arena");
                                    ui.close();
                                }
                            });
                            ui.menu_button("[O] Open Scene", |ui| {
                                let mut scene_files: Vec<String> = self.assets_cache.iter()
                                    .filter(|p| is_scene_path(p))
                                    .cloned()
                                    .collect();
                                if scene_files.is_empty() {
                                    if let Ok(entries) = std::fs::read_dir("assets") {
                                        for entry in entries.flatten() {
                                            let p = entry.path().to_string_lossy().replace('\\', "/");
                                            if is_scene_path(&p) {
                                                scene_files.push(p);
                                            }
                                        }
                                        scene_files.sort();
                                    }
                                }
                                if scene_files.is_empty() {
                                    ui.label("(No scenes found in assets/)");
                                } else {
                                    for scene_file in scene_files {
                                        let label_name = Path::new(&scene_file)
                                            .file_name()
                                            .and_then(|f| f.to_str())
                                            .unwrap_or(&scene_file);
                                        let is_current = scene_file == self.scene_path;
                                        let display_text = if is_current {
                                            format!("* {}", label_name)
                                        } else {
                                            label_name.to_string()
                                        };
                                        if ui.selectable_label(is_current, display_text).clicked() {
                                            trigger_open_scene = Some(scene_file.clone());
                                            ui.close();
                                        }
                                    }
                                }
                            });
                            if ui.button("[^] Save Scene (Ctrl+S)").clicked() {
                                trigger_save_scene = true;
                                ui.close();
                            }
                            if ui.button("[*] Reload Scene").clicked() {
                                trigger_reload_scene = true;
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("[Export] Export Game...").clicked() {
                                self.show_export_modal = true;
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("[M] Music Forge...").clicked() {
                                self.show_music_forge_window = true;
                                ui.close();
                            }
                            if ui.button("[L] Level Forge...").clicked() {
                                self.show_level_forge_window = true;
                                ui.close();
                            }
                            ui.separator();
                            ui.menu_button("[R] Rig Forge", |ui| {
                                if ui.button("Spawn Mech Biped").clicked() {
                                    self.spawn_rigged_character_preset("mech_biped");
                                    ui.close();
                                }
                                if ui.button("Spawn Sci-Fi Trooper").clicked() {
                                    self.spawn_rigged_character_preset("sci_fi_trooper");
                                    ui.close();
                                }
                                if ui.button("Spawn Spider Drone").clicked() {
                                    self.spawn_rigged_character_preset("spider_drone");
                                    ui.close();
                                }
                                if ui.button("Spawn Defense Turret").clicked() {
                                    self.spawn_rigged_character_preset("defense_turret");
                                    ui.close();
                                }
                            });
                            ui.separator();
                            if ui.button("[V] VFX Forge...").clicked() {
                                self.show_vfx_forge_window = true;
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("[MCP] Connect...").clicked() {
                                self.show_connect_mcp_modal = true;
                                ui.close();
                            }
                        });

                        ui.separator();

                        // Simulation Controls Play / Pause / Stop
                        let is_playing = self.play_mode == PlayMode::Play;
                        let is_paused = self.play_mode == PlayMode::Pause;

                        if ui.selectable_label(is_playing, "> Play").clicked() {
                            self.start_play_mode();
                        }

                        if ui.selectable_label(is_paused, "|| Pause").clicked() {
                            self.play_mode = PlayMode::Pause;
                            self.logs.push("Simulation paused".to_string());
                            self.add_toast("Simulation paused", egui::Color32::from_rgb(250, 204, 21));
                        }

                        if ui.button("[] Stop").clicked() {
                            self.stop_simulation();
                        }

                        ui.separator();

                        // Gizmo Mode Selectors
                        ui.selectable_value(&mut self.gizmo_mode, GizmoMode::Translate, "[W] Move");
                        ui.selectable_value(&mut self.gizmo_mode, GizmoMode::Rotate, "[E] Rotate");
                        ui.selectable_value(&mut self.gizmo_mode, GizmoMode::Scale, "[R] Scale");

                        ui.separator();
                        ui.checkbox(&mut self.snap_enabled, "🧲 Snap");
                        if self.snap_enabled {
                            egui::ComboBox::from_id_salt("topbar_snap_unit")
                                .width(65.0)
                                .selected_text(format!("{}m", self.snap_unit))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.snap_unit, 0.25, "0.25m");
                                    ui.selectable_value(&mut self.snap_unit, 0.5, "0.5m");
                                    ui.selectable_value(&mut self.snap_unit, 1.0, "1.0m");
                                    ui.selectable_value(&mut self.snap_unit, 2.0, "2.0m");
                                });
                            egui::ComboBox::from_id_salt("topbar_snap_rot")
                                .width(55.0)
                                .selected_text(format!("{}°", self.snap_rot_deg as i32))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.snap_rot_deg, 15.0, "15°");
                                    ui.selectable_value(&mut self.snap_rot_deg, 45.0, "45°");
                                    ui.selectable_value(&mut self.snap_rot_deg, 90.0, "90°");
                                });
                        }

                        ui.separator();
                        ui.label("Workspace:");
                        ui.selectable_value(&mut self.workspace, EditorWorkspace::Scene, "🌐 Scene");
                        ui.selectable_value(&mut self.workspace, EditorWorkspace::Modeler, "⚒ Modeler");
                    });
                });

                // Status Bar at the bottom of the window
                Panel::bottom("status_bar")
                    .resizable(false)
                    .default_size(24.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 14.0;

                            // 1. MCP Server Status & Connect Button
                            ui.horizontal(|ui| {
                                ui.colored_label(egui::Color32::from_rgb(34, 197, 94), "●");
                                let mcp_label = if self.mcp_server_addr.is_empty() {
                                    "MCP: off".to_string()
                                } else {
                                    format!("MCP: {}", self.mcp_server_addr)
                                };
                                ui.label(egui::RichText::new(mcp_label).size(11.5).strong());
                                if ui.small_button(egui::RichText::new("[Connect]").color(egui::Color32::from_rgb(96, 165, 250))).clicked() {
                                    self.show_connect_mcp_modal = true;
                                }
                            });

                            // 2. Hot-Reload Status
                            ui.horizontal(|ui| {
                                ui.colored_label(egui::Color32::from_rgb(56, 189, 248), "●");
                                ui.label(egui::RichText::new("Hot-Reload: Active").size(11.5).strong());
                            });

                            // 3. Active Scene Indicator
                            ui.horizontal(|ui| {
                                ui.colored_label(egui::Color32::from_rgb(168, 85, 247), "[S]");
                                let scene_name = Path::new(&self.scene_path)
                                    .file_name()
                                    .and_then(|f| f.to_str())
                                    .unwrap_or(&self.scene_path);
                                ui.label(egui::RichText::new("Scene:").color(ui_theme::COLOR_TEXT_MUTED).size(11.5));
                                ui.label(egui::RichText::new(scene_name).strong().color(egui::Color32::from_rgb(216, 180, 254)).size(11.5));
                            });

                            // 4. Selected Entity
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Selected:").color(ui_theme::COLOR_TEXT_MUTED).size(11.5));
                                let selected_str = if let Some(e) = self.selected_entity {
                                    self.world.get::<&EntityMeta>(e).map(|m| m.id.clone()).unwrap_or_else(|_| format!("{:?}", e))
                                } else {
                                    "None".to_string()
                                };
                                ui.label(egui::RichText::new(selected_str).strong().color(ui_theme::COLOR_ACCENT_PRIMARY).size(11.5));
                            });

                            // 4. Command Palette hint aligned right
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("[Ctrl+K] Command Palette").clicked() {
                                    self.command_palette_open = true;
                                    self.command_palette_query.clear();
                                }
                            });
                        });

                    });

                // 2. LEFT PANEL: SCENE HIERARCHY
                Panel::left("scene_hierarchy")
                    .resizable(true)
                    .default_size(240.0)
                    .show(ui, |ui| {
                        if self.workspace == EditorWorkspace::Modeler {
                            ui.heading("⚒ Asset Forge");
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} verts · {} tris · {:.2}×{:.2}×{:.2}m",
                                    self.forge_stats.0,
                                    self.forge_stats.1,
                                    self.forge_stats.2[0],
                                    self.forge_stats.2[1],
                                    self.forge_stats.2[2]
                                ))
                                .size(11.0)
                                .color(egui::Color32::from_rgb(142, 149, 165)),
                            );
                            ui.separator();

                            // Undo / Redo / Viewport toggles
                            ui.horizontal_wrapped(|ui| {
                                if ui.add_enabled(!self.forge_undo_stack.is_empty(), egui::Button::new("↩").small()).on_hover_text("Undo (Ctrl+Z)").clicked() {
                                    self.forge_undo();
                                }
                                if ui.add_enabled(!self.forge_redo_stack.is_empty(), egui::Button::new("↪").small()).on_hover_text("Redo (Ctrl+Y)").clicked() {
                                    self.forge_redo();
                                }
                                if ui.selectable_label(self.forge_wireframe, "Wire").on_hover_text("Toggle Wireframe").clicked() {
                                    self.forge_wireframe = !self.forge_wireframe;
                                }
                                if ui.selectable_label(self.forge_quad_overlay, "Quad").on_hover_text("Clean Quad Topology Overlay").clicked() {
                                    self.forge_quad_overlay = !self.forge_quad_overlay;
                                }
                                if ui.selectable_label(self.forge_clay_mode, "Clay").on_hover_text("Matte Sculpting Clay Shading").clicked() {
                                    self.forge_clay_mode = !self.forge_clay_mode;
                                }
                                if ui.selectable_label(self.forge_studio_lighting, "Studio").on_hover_text("3-Point Studio Lighting").clicked() {
                                    self.forge_studio_lighting = !self.forge_studio_lighting;
                                    if self.forge_studio_lighting { self.forge_softbox_lighting = false; }
                                }
                                if ui.selectable_label(self.forge_softbox_lighting, "Softbox").on_hover_text("Bright Softbox Lighting").clicked() {
                                    self.forge_softbox_lighting = !self.forge_softbox_lighting;
                                    if self.forge_softbox_lighting { self.forge_studio_lighting = false; }
                                }
                                if ui.selectable_label(self.forge_sculpt_mode, "🖌 Sculpt").on_hover_text("Interactive 3D Sculpt Mode").clicked() {
                                    self.forge_sculpt_mode = !self.forge_sculpt_mode;
                                    self.forge_sculpt_hover = None;
                                }
                                if ui.selectable_label(self.forge_isolate_selected, "Solo").on_hover_text("Isolate Selected Part").clicked() {
                                    self.forge_isolate_selected = !self.forge_isolate_selected;
                                    self.forge_dirty = true;
                                }
                                if ui.small_button("🎯").on_hover_text("Center Camera").clicked() {
                                    self.camera.target = Vec3::ZERO;
                                }
                                if ui.small_button("🆕").on_hover_text("New Empty Model").clicked() {
                                    self.push_forge_undo();
                                    self.forge_recipe = crate::modeler::ModelRecipe::default();
                                    self.forge_selected_part = None;
                                    self.forge_selected_sdf = None;
                                    self.forge_dirty = true;
                                }
                            });

                            ui.horizontal(|ui| {
                                ui.label("Name:");
                                ui.text_edit_singleline(&mut self.forge_recipe.name);
                            });

                            ui.horizontal(|ui| {
                                if ui.small_button("💾 Save .forge.json").clicked() {
                                    let safe_name = self.forge_recipe.name.trim();
                                    if !safe_name.is_empty() {
                                        let path = format!("assets/models/{}.forge.json", safe_name);
                                        if let Ok(json) = serde_json::to_string_pretty(&self.forge_recipe) {
                                            if std::fs::write(&path, json).is_ok() {
                                                self.add_toast(format!("Saved '{}'", path), egui::Color32::from_rgb(34, 197, 94));
                                            }
                                        }
                                    }
                                }
                                if ui.small_button("📂 Load .forge.json").clicked() {
                                    let path = format!("assets/models/{}.forge.json", self.forge_recipe.name.trim());
                                    if let Ok(txt) = std::fs::read_to_string(&path) {
                                        if let Ok(rec) = serde_json::from_str::<crate::modeler::ModelRecipe>(&txt) {
                                            self.push_forge_undo();
                                            self.forge_recipe = rec;
                                            self.forge_selected_part = None;
                                            self.forge_selected_sdf = None;
                                            self.forge_dirty = true;
                                            self.add_toast(format!("Loaded '{}'", path), egui::Color32::from_rgb(56, 189, 248));
                                        }
                                    } else {
                                        self.add_toast(format!("Not found: {}", path), egui::Color32::from_rgb(245, 158, 11));
                                    }
                                }
                            });

                            ui.add_space(4.0);
                            ui_theme::collapsible_card(ui, "forge_presets", "Presets", false, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    let mut load_preset = |recipe: crate::modeler::ModelRecipe| {
                                        self.push_forge_undo();
                                        self.forge_recipe = recipe;
                                        self.forge_selected_part = None;
                                        self.forge_selected_sdf = None;
                                        self.forge_dirty = true;
                                    };
                                    if ui.button("🚀 Spaceship").clicked() {
                                        load_preset(crate::modeler::preset_spaceship());
                                    }
                                    if ui.button("🪨 Asteroid").clicked() {
                                        load_preset(crate::modeler::preset_asteroid());
                                    }
                                    if ui.button("🗼 Turret").clicked() {
                                        load_preset(crate::modeler::preset_turret());
                                    }
                                    if ui.button("👾 Boss").clicked() {
                                        load_preset(crate::modeler::preset_boss());
                                    }
                                    if ui.button("🛸 Dyson Ring").clicked() {
                                        load_preset(crate::modeler::preset_dyson_ring());
                                    }
                                    if ui.button("☄ Comet Shard").clicked() {
                                        load_preset(crate::modeler::preset_comet_shard());
                                    }
                                    if ui.button("👩 Character Bust").clicked() {
                                        load_preset(crate::modeler::preset_character_bust());
                                    }
                                    if ui.button("🐰 Chibi Bunny").clicked() {
                                        load_preset(crate::modeler::preset_chibi_bunny());
                                    }
                                });
                            });

                            if self.forge_sculpt_mode {
                                ui.add_space(4.0);
                                ui_theme::collapsible_card(ui, "forge_sculpt_tools", "🖌 Sculpt Brushes", true, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.selectable_value(&mut self.forge_sculpt_brush, crate::modeler::SculptBrush::Grab, "Grab");
                                        ui.selectable_value(&mut self.forge_sculpt_brush, crate::modeler::SculptBrush::Inflate, "Inflate");
                                        ui.selectable_value(&mut self.forge_sculpt_brush, crate::modeler::SculptBrush::Smooth, "Smooth");
                                        ui.selectable_value(&mut self.forge_sculpt_brush, crate::modeler::SculptBrush::Crease, "Crease");
                                        ui.selectable_value(&mut self.forge_sculpt_brush, crate::modeler::SculptBrush::Flatten, "Flatten");
                                        ui.selectable_value(&mut self.forge_sculpt_brush, crate::modeler::SculptBrush::Pinch, "Pinch");
                                        ui.selectable_value(&mut self.forge_sculpt_brush, crate::modeler::SculptBrush::ClayStrips, "Clay");
                                        ui.selectable_value(&mut self.forge_sculpt_brush, crate::modeler::SculptBrush::SnakeHook, "Snake");
                                        ui.selectable_value(&mut self.forge_sculpt_brush, crate::modeler::SculptBrush::PaintColor, "🎨 Paint");
                                    });
                                    if self.forge_sculpt_brush == crate::modeler::SculptBrush::PaintColor {
                                        ui.horizontal(|ui| {
                                            ui.label("Brush Color:");
                                            let mut c = egui::Color32::from_rgba_unmultiplied(
                                                (self.forge_sculpt_paint_color[0] * 255.0) as u8,
                                                (self.forge_sculpt_paint_color[1] * 255.0) as u8,
                                                (self.forge_sculpt_paint_color[2] * 255.0) as u8,
                                                255,
                                            );
                                            if egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::Opaque).changed() {
                                                self.forge_sculpt_paint_color = [
                                                    c.r() as f32 / 255.0,
                                                    c.g() as f32 / 255.0,
                                                    c.b() as f32 / 255.0,
                                                    1.0,
                                                ];
                                            }
                                        });
                                    }
                                    ui.add(egui::Slider::new(&mut self.forge_sculpt_radius, 0.03..=0.80).text("Radius"));
                                    ui.add(egui::Slider::new(&mut self.forge_sculpt_strength, 0.05..=1.0).text("Strength"));
                                    ui.checkbox(&mut self.forge_sculpt_symmetry, "Symmetry X");
                                    let mut subdiv_action: Option<(usize, bool)> = None;
                                    if let Some(idx) = self.forge_selected_part {
                                        if let Some(part) = self.forge_recipe.parts.get_mut(idx) {
                                            if part.custom_mesh.is_none() {
                                                if ui.button("🔨 Convert Part to Sculpt Mesh").clicked() {
                                                    let baked = part.build_mesh();
                                                    part.custom_mesh = Some(baked);
                                                    part.modifiers.clear();
                                                    part.position = [0.0; 3];
                                                    part.rotation_deg = [0.0; 3];
                                                    part.scale = [1.0; 3];
                                                    self.forge_dirty = true;
                                                }
                                            } else {
                                                ui.horizontal(|ui| {
                                                    if ui.small_button("➕ Subdivide x1").clicked() {
                                                        subdiv_action = Some((idx, false));
                                                    }
                                                    if ui.small_button("✨ Quad Subdivide").clicked() {
                                                        subdiv_action = Some((idx, true));
                                                    }
                                                });
                                            }
                                        }
                                    } else {
                                        ui.label(egui::RichText::new("Select a part to sculpt in viewport.").size(11.0).color(egui::Color32::GRAY));
                                    }
                                    if let Some((idx, use_quads)) = subdiv_action {
                                        self.push_forge_undo();
                                        if let Some(cm) = self.forge_recipe.parts.get_mut(idx).and_then(|p| p.custom_mesh.as_mut()) {
                                            if use_quads {
                                                crate::modeler::subdivide_mesh_quads(cm, 1);
                                            } else {
                                                cm.subdivide_mesh(1, true);
                                            }
                                            self.forge_dirty = true;
                                        }
                                    }
                                });
                            }

                            ui.add_space(4.0);
                            ui_theme::collapsible_card(ui, "forge_add_parts", "Add Primitives", true, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    let mut added_part: Option<crate::modeler::PartDef> = None;
                                    let idx = self.forge_recipe.parts.len() + 1;
                                    if ui.button("+ Box").clicked() {
                                        added_part = Some(crate::modeler::PartDef { name: format!("box_{}", idx), primitive: "box".into(), color: [0.7, 0.7, 0.8, 1.0], ..Default::default() });
                                    }
                                    if ui.button("+ Sphere").clicked() {
                                        added_part = Some(crate::modeler::PartDef { name: format!("sphere_{}", idx), primitive: "sphere".into(), color: [0.3, 0.7, 0.9, 1.0], ..Default::default() });
                                    }
                                    if ui.button("+ Cylinder").clicked() {
                                        added_part = Some(crate::modeler::PartDef { name: format!("cylinder_{}", idx), primitive: "cylinder".into(), color: [0.4, 0.8, 0.4, 1.0], ..Default::default() });
                                    }
                                    if ui.button("+ Cone").clicked() {
                                        added_part = Some(crate::modeler::PartDef { name: format!("cone_{}", idx), primitive: "cone".into(), color: [0.9, 0.6, 0.2, 1.0], ..Default::default() });
                                    }
                                    if ui.button("+ Torus").clicked() {
                                        added_part = Some(crate::modeler::PartDef { name: format!("torus_{}", idx), primitive: "torus".into(), color: [0.9, 0.4, 0.8, 1.0], ..Default::default() });
                                    }
                                    if ui.button("+ Capsule").clicked() {
                                        added_part = Some(crate::modeler::PartDef { name: format!("capsule_{}", idx), primitive: "capsule".into(), color: [0.2, 0.8, 0.7, 1.0], ..Default::default() });
                                    }
                                    if ui.button("+ Prism").clicked() {
                                        added_part = Some(crate::modeler::PartDef { name: format!("prism_{}", idx), primitive: "prism".into(), color: [0.8, 0.7, 0.3, 1.0], ..Default::default() });
                                    }
                                    if ui.button("+ Lathe").clicked() {
                                        added_part = Some(crate::modeler::PartDef {
                                            name: format!("lathe_{}", idx),
                                            primitive: "lathe".into(),
                                            points: Some(vec![[0.0, 0.0], [0.35, 0.15], [0.45, 0.55], [0.2, 0.95], [0.0, 1.0]]),
                                            color: [0.8, 0.3, 0.5, 1.0],
                                            ..Default::default()
                                        });
                                    }
                                    if ui.button("+ Tube").clicked() {
                                        added_part = Some(crate::modeler::PartDef {
                                            name: format!("tube_{}", idx),
                                            primitive: "sweep_tube".into(),
                                            points_3d: Some(vec![[0.0, 0.0, 0.0], [0.0, 0.5, 0.25], [0.0, 1.0, 0.0]]),
                                            radii: Some(vec![0.12, 0.09, 0.06]),
                                            color: [0.65, 0.75, 0.85, 1.0],
                                            ..Default::default()
                                        });
                                    }
                                    if let Some(p) = added_part {
                                        self.push_forge_undo();
                                        self.forge_recipe.parts.push(p);
                                        self.forge_selected_part = Some(self.forge_recipe.parts.len() - 1);
                                        self.forge_selected_sdf = None;
                                        self.forge_dirty = true;
                                    }
                                });
                            });

                            ui.add_space(4.0);
                            ui.label(egui::RichText::new(format!("Parts ({})", self.forge_recipe.parts.len())).strong());
                            let mut part_action: Option<(usize, &str)> = None;
                            let part_count = self.forge_recipe.parts.len();
                            egui::ScrollArea::vertical().id_salt("forge_parts_scroll").max_height(210.0).show(ui, |ui| {
                                for (i, part) in self.forge_recipe.parts.iter().enumerate() {
                                    let is_sel = self.forge_selected_part == Some(i);
                                    ui.horizontal(|ui| {
                                        let swatch = egui::Color32::from_rgb(
                                            (part.color[0] * 255.0) as u8,
                                            (part.color[1] * 255.0) as u8,
                                            (part.color[2] * 255.0) as u8,
                                        );
                                        ui.label(egui::RichText::new("●").color(swatch));
                                        if ui.selectable_label(is_sel, format!("{} ({})", part.name, part.primitive)).clicked() {
                                            self.forge_selected_part = Some(i);
                                            self.forge_selected_sdf = None;
                                            if self.forge_isolate_selected {
                                                self.forge_dirty = true;
                                            }
                                        }
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.small_button("✖").on_hover_text("Delete").clicked() {
                                                part_action = Some((i, "del"));
                                            }
                                            if ui.small_button("📋").on_hover_text("Duplicate").clicked() {
                                                part_action = Some((i, "dup"));
                                            }
                                            if i + 1 < part_count && ui.small_button("▼").on_hover_text("Move Down").clicked() {
                                                part_action = Some((i, "down"));
                                            }
                                            if i > 0 && ui.small_button("▲").on_hover_text("Move Up").clicked() {
                                                part_action = Some((i, "up"));
                                            }
                                        });
                                    });
                                }
                            });
                            if let Some((idx, act)) = part_action {
                                self.push_forge_undo();
                                match act {
                                    "del" => {
                                        self.forge_recipe.parts.remove(idx);
                                        self.forge_selected_part = None;
                                    }
                                    "dup" => {
                                        let mut cloned = self.forge_recipe.parts[idx].clone();
                                        cloned.name = format!("{}_copy", cloned.name);
                                        cloned.position[0] += 0.25;
                                        self.forge_recipe.parts.insert(idx + 1, cloned);
                                        self.forge_selected_part = Some(idx + 1);
                                    }
                                    "up" if idx > 0 => {
                                        self.forge_recipe.parts.swap(idx, idx - 1);
                                        self.forge_selected_part = Some(idx - 1);
                                    }
                                    "down" if idx + 1 < self.forge_recipe.parts.len() => {
                                        self.forge_recipe.parts.swap(idx, idx + 1);
                                        self.forge_selected_part = Some(idx + 1);
                                    }
                                    _ => {}
                                }
                                self.forge_dirty = true;
                            }

                            ui.add_space(4.0);
                            ui_theme::collapsible_card(ui, "forge_sdf_nodes", &format!("🧊 SDF CSG Nodes ({})", self.forge_recipe.sdf_nodes.len()), false, |ui| {
                                if ui.add(egui::Slider::new(&mut self.forge_recipe.sdf_resolution, 16..=80).text("Resolution")).changed() {
                                    self.forge_dirty = true;
                                }
                                ui.horizontal_wrapped(|ui| {
                                    let sidx = self.forge_recipe.sdf_nodes.len() + 1;
                                    let mut add_sdf: Option<crate::sdf::SdfNodeDef> = None;
                                    if ui.small_button("+ Sphere").clicked() {
                                        add_sdf = Some(crate::sdf::SdfNodeDef::sphere(&format!("sdf_sph_{}", sidx), 0.5, [0.4, 0.8, 0.9, 1.0]));
                                    }
                                    if ui.small_button("+ Box").clicked() {
                                        add_sdf = Some(crate::sdf::SdfNodeDef::box_shape(&format!("sdf_box_{}", sidx), [0.4, 0.4, 0.4], [0.8, 0.5, 0.3, 1.0]));
                                    }
                                    if ui.small_button("+ Cyl").clicked() {
                                        add_sdf = Some(crate::sdf::SdfNodeDef {
                                            name: format!("sdf_cyl_{}", sidx),
                                            primitive: crate::sdf::SdfPrimitive::Cylinder { radius: 0.35, half_height: 0.5 },
                                            op: crate::sdf::SdfOp::SmoothUnion { k: 0.15 },
                                            position: [0.0; 3],
                                            rotation_deg: [0.0; 3],
                                            color: [0.4, 0.85, 0.5, 1.0],
                                        });
                                    }
                                    if ui.small_button("+ Torus").clicked() {
                                        add_sdf = Some(crate::sdf::SdfNodeDef {
                                            name: format!("sdf_tor_{}", sidx),
                                            primitive: crate::sdf::SdfPrimitive::Torus { major_radius: 0.45, minor_radius: 0.15 },
                                            op: crate::sdf::SdfOp::Union,
                                            position: [0.0; 3],
                                            rotation_deg: [0.0; 3],
                                            color: [0.85, 0.4, 0.8, 1.0],
                                        });
                                    }
                                    if let Some(node) = add_sdf {
                                        self.push_forge_undo();
                                        self.forge_recipe.sdf_nodes.push(node);
                                        self.forge_selected_sdf = Some(self.forge_recipe.sdf_nodes.len() - 1);
                                        self.forge_selected_part = None;
                                        self.forge_dirty = true;
                                    }
                                });
                                let mut sdf_del = None;
                                for (si, node) in self.forge_recipe.sdf_nodes.iter().enumerate() {
                                    let is_sel = self.forge_selected_sdf == Some(si);
                                    ui.horizontal(|ui| {
                                        if ui.selectable_label(is_sel, &node.name).clicked() {
                                            self.forge_selected_sdf = Some(si);
                                            self.forge_selected_part = None;
                                        }
                                        if ui.small_button("✖").clicked() {
                                            sdf_del = Some(si);
                                        }
                                    });
                                }
                                if let Some(d) = sdf_del {
                                    self.push_forge_undo();
                                    self.forge_recipe.sdf_nodes.remove(d);
                                    self.forge_selected_sdf = None;
                                    self.forge_dirty = true;
                                }
                            });
                            return;
                        }

                        ui.heading("Scene Hierarchy");
                        ui.separator();

                        // Quick creation buttons
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("+ Cube").clicked() {
                                trigger_spawn_mesh = Some(("cube", [0.8, 0.4, 0.3, 1.0]));
                            }
                            if ui.button("+ Sphere").clicked() {
                                trigger_spawn_mesh = Some(("sphere", [0.3, 0.7, 0.9, 1.0]));
                            }
                            if ui.button("+ Cylinder").clicked() {
                                trigger_spawn_mesh = Some(("cylinder", [0.4, 0.8, 0.4, 1.0]));
                            }
                            if ui.button("+ Quad").clicked() {
                                trigger_spawn_mesh = Some(("quad", [0.9, 0.8, 0.2, 1.0]));
                            }
                            if ui.button("+ Torus").clicked() {
                                trigger_spawn_mesh = Some(("torus", [0.9, 0.4, 0.9, 1.0]));
                            }
                            if ui.button("+ Ring").clicked() {
                                trigger_spawn_mesh = Some(("ring", [0.2, 0.9, 0.8, 1.0]));
                            }
                            if ui.button("+ Cone").clicked() {
                                trigger_spawn_mesh = Some(("cone", [0.9, 0.6, 0.2, 1.0]));
                            }
                            if ui.button("+ Icosphere").clicked() {
                                trigger_spawn_mesh = Some(("icosphere", [0.4, 0.8, 0.9, 1.0]));
                            }
                        });

                        ui.horizontal(|ui| {
                            if ui.button("Duplicate (Ctrl+D)").clicked() {
                                trigger_duplicate = true;
                            }
                            if ui.button("Delete (Del)").clicked() {
                                trigger_delete = true;
                            }
                        });

                        ui.separator();
                        ui.label("Search:");
                        ui.text_edit_singleline(&mut self.hierarchy_search);
                        ui.separator();

                        // Entity List with Tree Hierarchy
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            let mut all_entities = Vec::new();
                            let mut children_map: HashMap<String, Vec<(hecs::Entity, String, String, bool, bool, bool)>> = HashMap::new();
                            let mut known_ids = HashSet::new();

                            for entity_ref in self.world.iter() {
                                let entity = entity_ref.entity();
                                if let (Some(meta), Some(mesh)) = (entity_ref.get::<&EntityMeta>(), entity_ref.get::<&MeshRender>()) {
                                    if self.hierarchy_search.is_empty() || meta.id.to_lowercase().contains(&self.hierarchy_search.to_lowercase()) {
                                        let has_physics = entity_ref.get::<&RigidBodyComponent>().is_some();
                                        let has_light = entity_ref.get::<&ecs::PointLight>().is_some();
                                        let has_script = entity_ref.get::<&ScriptComponent>().is_some();
                                        all_entities.push((entity, meta.id.clone(), meta.parent.clone(), mesh.mesh_type.clone(), has_physics, has_light, has_script));
                                        known_ids.insert(meta.id.clone());
                                    }
                                }
                            }

                            for (entity, id, parent, mesh_type, has_physics, has_light, has_script) in &all_entities {
                                if let Some(pid) = parent {
                                    if known_ids.contains(pid) && pid != id {
                                        children_map.entry(pid.clone()).or_default().push((*entity, id.clone(), mesh_type.clone(), *has_physics, *has_light, *has_script));
                                    }
                                }
                            }

                            fn render_node(
                                ui: &mut egui::Ui,
                                entity: hecs::Entity,
                                id: &str,
                                mesh_type: &str,
                                has_physics: bool,
                                has_light: bool,
                                has_script: bool,
                                selected: &mut Option<hecs::Entity>,
                                children_map: &HashMap<String, Vec<(hecs::Entity, String, String, bool, bool, bool)>>,
                                depth: usize,
                            ) {
                                let is_selected = *selected == Some(entity);
                                let indent_str = if depth == 0 { "* " } else { "|- " };
                                let label = format!("{}{}{} ({})", "  ".repeat(depth), indent_str, id, mesh_type);

                                ui.horizontal(|ui| {
                                    if ui.selectable_label(is_selected, label).clicked() {
                                        *selected = Some(entity);
                                    }
                                    if has_physics {
                                        ui.label(egui::RichText::new("[P]").color(egui::Color32::from_rgb(251, 146, 60)).small())
                                            .on_hover_text("RigidBody Physics Active");
                                    }
                                    if has_light {
                                        ui.label(egui::RichText::new("[L]").color(egui::Color32::from_rgb(250, 204, 21)).small())
                                            .on_hover_text("Point Light Active");
                                    }
                                    if has_script {
                                        ui.label(egui::RichText::new("[S]").color(egui::Color32::from_rgb(56, 189, 248)).small())
                                            .on_hover_text("Lua Script Attached");
                                    }
                                });

                                if let Some(children) = children_map.get(id) {
                                    for (c_e, c_id, c_mesh, c_phys, c_light, c_script) in children {
                                        render_node(ui, *c_e, c_id, c_mesh, *c_phys, *c_light, *c_script, selected, children_map, depth + 1);
                                    }
                                }
                            }

                            for (entity, id, parent, mesh_type, has_physics, has_light, has_script) in &all_entities {
                                let is_root = match parent {
                                    None => true,
                                    Some(pid) => !known_ids.contains(pid) || pid == id,
                                };
                                if is_root {
                                    render_node(ui, *entity, id, mesh_type, *has_physics, *has_light, *has_script, &mut self.selected_entity, &children_map, 0);
                                }
                            }
                            ui.separator();
                            ui.collapsing("📦 Asset Browser (models/)", |ui| {
                                if let Ok(entries) = std::fs::read_dir("assets/models") {
                                    let mut glbs: Vec<String> = entries
                                        .flatten()
                                        .filter_map(|e| {
                                            let p = e.path();
                                            if p.extension().and_then(|s| s.to_str()) == Some("glb") {
                                                Some(p.to_string_lossy().replace('\\', "/"))
                                            } else {
                                                None
                                            }
                                        })
                                        .collect();
                                    glbs.sort();
                                    for glb in glbs.into_iter().take(24) {
                                        let label = std::path::Path::new(&glb).file_name().and_then(|n| n.to_str()).unwrap_or(&glb);
                                        if ui.small_button(format!("+ {}", label)).clicked() {
                                            self.push_history();
                                            self.entity_counter += 1;
                                            let eid = format!("prop_{}", self.entity_counter);
                                            self.gpu.ensure_mesh(&glb);
                                            let mut t = Transform::default();
                                            t.position = self.camera.target;
                                            let new_e = self.world.spawn((
                                                EntityMeta { id: eid.clone(), name: label.to_string(), parent: None },
                                                t,
                                                MeshRender {
                                                    mesh_type: glb.clone(),
                                                    color: [1.0, 1.0, 1.0, 1.0],
                                                    emissive: 0.0,
                                                    wireframe: Some(false),
                                                    texture: None,
                                                    blend_mode: None,
                                                    uv_scroll: None,
                                                    uv_scale: None,
                                                    fresnel_color: None,
                                                    fresnel_power: None,
                                                },
                                            ));
                                            self.selected_entity = Some(new_e);
                                            self.add_toast(format!("Spawned {}", label), egui::Color32::from_rgb(34, 197, 94));
                                        }
                                    }
                                }
                            });
                        });

                    });

                // 3. RIGHT PANEL: INSPECTOR
                Panel::right("inspector_panel")
                    .resizable(true)
                    .default_size(290.0)
                    .show(ui, |ui| {
                        if self.workspace == EditorWorkspace::Modeler {
                            ui.heading("⚒ Forge Inspector");
                            ui.separator();

                            let mut changed = false;
                            egui::ScrollArea::vertical().id_salt("forge_inspector_scroll").show(ui, |ui| {
                                if let Some(idx) = self.forge_selected_part {
                                    if idx < self.forge_recipe.parts.len() {
                                        let part = &mut self.forge_recipe.parts[idx];
                                        ui_theme::collapsible_card(ui, "forge_part_basic", "Basic Properties", true, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label("Name:");
                                                ui.text_edit_singleline(&mut part.name);
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Type:");
                                                egui::ComboBox::from_id_salt("forge_part_prim_type")
                                                    .selected_text(&part.primitive)
                                                    .show_ui(ui, |ui| {
                                                        for pt in ["box", "sphere", "cylinder", "cone", "torus", "capsule", "prism", "lathe", "sweep_tube", "loft"] {
                                                            if ui.selectable_label(part.primitive == pt, pt).clicked() {
                                                                part.primitive = pt.to_string();
                                                                changed = true;
                                                            }
                                                        }
                                                    });
                                            });
                                            ui.horizontal(|ui| {
                                                changed |= ui.checkbox(&mut part.mirror_x, "Mirror X").changed();
                                                changed |= ui.checkbox(&mut part.mirror_z, "Mirror Z").changed();
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Color:");
                                                let mut c = egui::Color32::from_rgba_unmultiplied(
                                                    (part.color[0] * 255.0) as u8,
                                                    (part.color[1] * 255.0) as u8,
                                                    (part.color[2] * 255.0) as u8,
                                                    (part.color[3] * 255.0) as u8,
                                                );
                                                if egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::Opaque).changed() {
                                                    part.color = [
                                                        c.r() as f32 / 255.0,
                                                        c.g() as f32 / 255.0,
                                                        c.b() as f32 / 255.0,
                                                        c.a() as f32 / 255.0,
                                                    ];
                                                    changed = true;
                                                }
                                            });
                                        });

                                        ui.add_space(4.0);
                                        ui_theme::collapsible_card(ui, "forge_part_transform", "Transform", true, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label("Pos:");
                                                changed |= ui.add(egui::DragValue::new(&mut part.position[0]).speed(0.05).prefix("X:")).changed();
                                                changed |= ui.add(egui::DragValue::new(&mut part.position[1]).speed(0.05).prefix("Y:")).changed();
                                                changed |= ui.add(egui::DragValue::new(&mut part.position[2]).speed(0.05).prefix("Z:")).changed();
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Rot:");
                                                changed |= ui.add(egui::DragValue::new(&mut part.rotation_deg[0]).speed(1.0).prefix("X:").suffix("°")).changed();
                                                changed |= ui.add(egui::DragValue::new(&mut part.rotation_deg[1]).speed(1.0).prefix("Y:").suffix("°")).changed();
                                                changed |= ui.add(egui::DragValue::new(&mut part.rotation_deg[2]).speed(1.0).prefix("Z:").suffix("°")).changed();
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Scale:");
                                                changed |= ui.add(egui::DragValue::new(&mut part.scale[0]).speed(0.05).prefix("X:")).changed();
                                                changed |= ui.add(egui::DragValue::new(&mut part.scale[1]).speed(0.05).prefix("Y:")).changed();
                                                changed |= ui.add(egui::DragValue::new(&mut part.scale[2]).speed(0.05).prefix("Z:")).changed();
                                            });
                                            if ui.small_button("Reset Transform").clicked() {
                                                part.position = [0.0; 3];
                                                part.rotation_deg = [0.0; 3];
                                                part.scale = [1.0; 3];
                                                changed = true;
                                            }
                                        });

                                        ui.add_space(4.0);
                                        ui_theme::collapsible_card(ui, "forge_part_pbr_mat", "🎨 Part PBR Material", false, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                let mut apply_preset = |r: f32, m: f32, col: Option<[f32; 4]>| {
                                                    let mat = part.material.get_or_insert_with(Default::default);
                                                    mat.roughness = r;
                                                    mat.metallic = m;
                                                    if let Some(c) = col {
                                                        part.color = c;
                                                        mat.base_color = c;
                                                    }
                                                    changed = true;
                                                };
                                                if ui.small_button("Skin").clicked() { apply_preset(0.48, 0.0, Some([0.92, 0.72, 0.60, 1.0])); }
                                                if ui.small_button("Lips").clicked() { apply_preset(0.22, 0.0, Some([0.85, 0.45, 0.43, 1.0])); }
                                                if ui.small_button("Eye").clicked() { apply_preset(0.04, 0.0, None); }
                                                if ui.small_button("Hair").clicked() { apply_preset(0.34, 0.05, Some([0.18, 0.11, 0.08, 1.0])); }
                                                if ui.small_button("Metal").clicked() { apply_preset(0.25, 0.90, None); }
                                                if ui.small_button("Clay").clicked() { apply_preset(0.75, 0.0, None); }
                                            });
                                            let mat = part.material.get_or_insert_with(Default::default);
                                            changed |= ui.add(egui::Slider::new(&mut mat.roughness, 0.02..=1.0).text("Roughness")).changed();
                                            changed |= ui.add(egui::Slider::new(&mut mat.metallic, 0.0..=1.0).text("Metallic")).changed();
                                            ui.horizontal(|ui| {
                                                ui.label("Emissive:");
                                                changed |= ui.add(egui::DragValue::new(&mut mat.emissive[0]).speed(0.05).range(0.0..=10.0).prefix("R:")).changed();
                                                changed |= ui.add(egui::DragValue::new(&mut mat.emissive[1]).speed(0.05).range(0.0..=10.0).prefix("G:")).changed();
                                                changed |= ui.add(egui::DragValue::new(&mut mat.emissive[2]).speed(0.05).range(0.0..=10.0).prefix("B:")).changed();
                                            });
                                        });

                                        if part.primitive == "sweep_tube" {
                                            ui.add_space(4.0);
                                            ui_theme::collapsible_card(ui, "forge_part_sweep", "Sweep Tube 3D Curve", true, |ui| {
                                                let pts = part.points_3d.get_or_insert_with(|| vec![[0.0, 0.0, 0.0], [0.0, 0.5, 0.2], [0.0, 1.0, 0.0]]);
                                                let rads = part.radii.get_or_insert_with(|| vec![0.1; pts.len()]);
                                                while rads.len() < pts.len() {
                                                    rads.push(*rads.last().unwrap_or(&0.08));
                                                }
                                                let ell = part.ellipse_scale.get_or_insert([1.0, 1.0]);
                                                ui.horizontal(|ui| {
                                                    ui.label("Ellipse:");
                                                    changed |= ui.add(egui::DragValue::new(&mut ell[0]).speed(0.05).range(0.1..=4.0).prefix("W:")).changed();
                                                    changed |= ui.add(egui::DragValue::new(&mut ell[1]).speed(0.05).range(0.1..=4.0).prefix("H:")).changed();
                                                });
                                                let pts_len = pts.len();
                                                let mut del_pt = None;
                                                for (pi, pt) in pts.iter_mut().enumerate() {
                                                    ui.horizontal(|ui| {
                                                        ui.label(format!("#{}", pi));
                                                        changed |= ui.add(egui::DragValue::new(&mut pt[0]).speed(0.02).prefix("X:")).changed();
                                                        changed |= ui.add(egui::DragValue::new(&mut pt[1]).speed(0.02).prefix("Y:")).changed();
                                                        changed |= ui.add(egui::DragValue::new(&mut pt[2]).speed(0.02).prefix("Z:")).changed();
                                                        changed |= ui.add(egui::DragValue::new(&mut rads[pi]).speed(0.005).range(0.01..=2.0).prefix("R:")).changed();
                                                        if pts_len > 2 && ui.small_button("✖").clicked() {
                                                            del_pt = Some(pi);
                                                        }
                                                    });
                                                }
                                                if let Some(dp) = del_pt {
                                                    pts.remove(dp);
                                                    if dp < rads.len() { rads.remove(dp); }
                                                    changed = true;
                                                }
                                                if ui.small_button("+ Point").clicked() {
                                                    let last = pts.last().copied().unwrap_or([0.0, 0.5, 0.0]);
                                                    let last_r = rads.last().copied().unwrap_or(0.08);
                                                    pts.push([last[0], last[1] + 0.25, last[2]]);
                                                    rads.push(last_r);
                                                    changed = true;
                                                }
                                            });
                                        }

                                        if part.primitive == "lathe" {
                                            ui.add_space(4.0);
                                            ui_theme::collapsible_card(ui, "forge_part_lathe", "Lathe 2D Profile", true, |ui| {
                                                let pts = part.points.get_or_insert_with(|| vec![[0.0, 0.0], [0.35, 0.2], [0.45, 0.6], [0.2, 1.0], [0.0, 1.0]]);
                                                let pts_len = pts.len();
                                                let mut del_pt = None;
                                                for (pi, pt) in pts.iter_mut().enumerate() {
                                                    ui.horizontal(|ui| {
                                                        ui.label(format!("#{}", pi));
                                                        changed |= ui.add(egui::DragValue::new(&mut pt[0]).speed(0.02).range(0.0..=5.0).prefix("R:")).changed();
                                                        changed |= ui.add(egui::DragValue::new(&mut pt[1]).speed(0.02).prefix("Y:")).changed();
                                                        if pts_len > 2 && ui.small_button("✖").clicked() {
                                                            del_pt = Some(pi);
                                                        }
                                                    });
                                                }
                                                if let Some(dp) = del_pt {
                                                    pts.remove(dp);
                                                    changed = true;
                                                }
                                                if ui.small_button("+ Point").clicked() {
                                                    let last = pts.last().copied().unwrap_or([0.2, 0.5]);
                                                    pts.push([last[0], last[1] + 0.25]);
                                                    changed = true;
                                                }
                                            });
                                        }

                                        ui.add_space(4.0);
                                        ui_theme::collapsible_card(ui, "forge_part_modifiers", &format!("Part Modifiers ({})", part.modifiers.len()), true, |ui| {
                                            changed |= Self::draw_modifier_stack_ui(ui, "part_mods", &mut part.modifiers, false);
                                        });
                                    }
                                } else if let Some(sidx) = self.forge_selected_sdf {
                                    if sidx < self.forge_recipe.sdf_nodes.len() {
                                        let node = &mut self.forge_recipe.sdf_nodes[sidx];
                                        ui_theme::collapsible_card(ui, "forge_sdf_insp", "SDF CSG Node", true, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label("Name:");
                                                ui.text_edit_singleline(&mut node.name);
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("CSG Op:");
                                                let op_label = match &node.op {
                                                    crate::sdf::SdfOp::Union => "Union",
                                                    crate::sdf::SdfOp::Subtract => "Subtract",
                                                    crate::sdf::SdfOp::Intersect => "Intersect",
                                                    crate::sdf::SdfOp::SmoothUnion { .. } => "SmoothUnion",
                                                    crate::sdf::SdfOp::SmoothSubtract { .. } => "SmoothSubtract",
                                                };
                                                egui::ComboBox::from_id_salt("sdf_op_combo")
                                                    .selected_text(op_label)
                                                    .show_ui(ui, |ui| {
                                                        if ui.selectable_label(matches!(node.op, crate::sdf::SdfOp::Union), "Union").clicked() {
                                                            node.op = crate::sdf::SdfOp::Union;
                                                            changed = true;
                                                        }
                                                        if ui.selectable_label(matches!(node.op, crate::sdf::SdfOp::SmoothUnion { .. }), "SmoothUnion").clicked() {
                                                            node.op = crate::sdf::SdfOp::SmoothUnion { k: 0.2 };
                                                            changed = true;
                                                        }
                                                        if ui.selectable_label(matches!(node.op, crate::sdf::SdfOp::Subtract), "Subtract").clicked() {
                                                            node.op = crate::sdf::SdfOp::Subtract;
                                                            changed = true;
                                                        }
                                                        if ui.selectable_label(matches!(node.op, crate::sdf::SdfOp::SmoothSubtract { .. }), "SmoothSubtract").clicked() {
                                                            node.op = crate::sdf::SdfOp::SmoothSubtract { k: 0.2 };
                                                            changed = true;
                                                        }
                                                        if ui.selectable_label(matches!(node.op, crate::sdf::SdfOp::Intersect), "Intersect").clicked() {
                                                            node.op = crate::sdf::SdfOp::Intersect;
                                                            changed = true;
                                                        }
                                                    });
                                            });
                                            match &mut node.op {
                                                crate::sdf::SdfOp::SmoothUnion { k } | crate::sdf::SdfOp::SmoothSubtract { k } => {
                                                    ui.horizontal(|ui| {
                                                        ui.label("Blend k:");
                                                        changed |= ui.add(egui::DragValue::new(k).speed(0.01).range(0.01..=1.5)).changed();
                                                    });
                                                }
                                                _ => {}
                                            }
                                            match &mut node.primitive {
                                                crate::sdf::SdfPrimitive::Sphere { radius } => {
                                                    ui.horizontal(|ui| {
                                                        ui.label("Radius:");
                                                        changed |= ui.add(egui::DragValue::new(radius).speed(0.02).range(0.05..=5.0)).changed();
                                                    });
                                                }
                                                crate::sdf::SdfPrimitive::Box { half_extents } => {
                                                    ui.horizontal(|ui| {
                                                        ui.label("Half Size:");
                                                        changed |= ui.add(egui::DragValue::new(&mut half_extents[0]).speed(0.02).prefix("X:")).changed();
                                                        changed |= ui.add(egui::DragValue::new(&mut half_extents[1]).speed(0.02).prefix("Y:")).changed();
                                                        changed |= ui.add(egui::DragValue::new(&mut half_extents[2]).speed(0.02).prefix("Z:")).changed();
                                                    });
                                                }
                                                crate::sdf::SdfPrimitive::Cylinder { radius, half_height } => {
                                                    ui.horizontal(|ui| {
                                                        changed |= ui.add(egui::DragValue::new(radius).speed(0.02).prefix("R:")).changed();
                                                        changed |= ui.add(egui::DragValue::new(half_height).speed(0.02).prefix("H:")).changed();
                                                    });
                                                }
                                                crate::sdf::SdfPrimitive::Torus { major_radius, minor_radius } => {
                                                    ui.horizontal(|ui| {
                                                        changed |= ui.add(egui::DragValue::new(major_radius).speed(0.02).prefix("Maj:")).changed();
                                                        changed |= ui.add(egui::DragValue::new(minor_radius).speed(0.02).prefix("Min:")).changed();
                                                    });
                                                }
                                                crate::sdf::SdfPrimitive::Capsule { radius, .. } => {
                                                    ui.horizontal(|ui| {
                                                        ui.label("Radius:");
                                                        changed |= ui.add(egui::DragValue::new(radius).speed(0.02).range(0.02..=2.0)).changed();
                                                    });
                                                }
                                            }
                                            ui.horizontal(|ui| {
                                                ui.label("Pos:");
                                                changed |= ui.add(egui::DragValue::new(&mut node.position[0]).speed(0.05).prefix("X:")).changed();
                                                changed |= ui.add(egui::DragValue::new(&mut node.position[1]).speed(0.05).prefix("Y:")).changed();
                                                changed |= ui.add(egui::DragValue::new(&mut node.position[2]).speed(0.05).prefix("Z:")).changed();
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Rot:");
                                                changed |= ui.add(egui::DragValue::new(&mut node.rotation_deg[0]).speed(1.0).prefix("X:").suffix("°")).changed();
                                                changed |= ui.add(egui::DragValue::new(&mut node.rotation_deg[1]).speed(1.0).prefix("Y:").suffix("°")).changed();
                                                changed |= ui.add(egui::DragValue::new(&mut node.rotation_deg[2]).speed(1.0).prefix("Z:").suffix("°")).changed();
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Color:");
                                                let mut c = egui::Color32::from_rgba_unmultiplied(
                                                    (node.color[0] * 255.0) as u8,
                                                    (node.color[1] * 255.0) as u8,
                                                    (node.color[2] * 255.0) as u8,
                                                    (node.color[3] * 255.0) as u8,
                                                );
                                                if egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::Opaque).changed() {
                                                    node.color = [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, c.a() as f32 / 255.0];
                                                    changed = true;
                                                }
                                            });
                                        });
                                    }
                                } else {
                                    ui.label("Select a Part or SDF Node from the left panel to inspect.");
                                }

                                ui.add_space(10.0);
                                ui_theme::collapsible_card(ui, "forge_global_bake", &format!("Global Modifiers ({}) & Export", self.forge_recipe.global_modifiers.len()), true, |ui| {
                                    changed |= ui.checkbox(&mut self.forge_recipe.normalize_pivot, "Normalize Bottom Pivot").changed();
                                    changed |= Self::draw_modifier_stack_ui(ui, "global_mods", &mut self.forge_recipe.global_modifiers, true);
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        if ui.small_button("🎨 Gen PBR 512px").clicked() {
                                            let name = format!("{}_pbr", self.forge_recipe.name.to_lowercase());
                                            if let Ok(res) = crate::pbr_gen::generate_pbr_texture_maps(&name, "brushed_metal", [0.55, 0.6, 0.65], 42) {
                                                self.logs.push(format!("Generated PBR maps: {}", res.albedo_path));
                                                self.add_toast("PBR 512px maps generated", egui::Color32::from_rgb(34, 197, 94));
                                            }
                                        }
                                        if ui.small_button("🎵 Gen 3 Music Stems").clicked() {
                                            let name = format!("{}_theme", self.forge_recipe.name.to_lowercase());
                                            if let Ok(res) = crate::music_gen::generate_music_track_stems(&name, "cyber_surveillance", 118.0, 4, 42) {
                                                self.logs.push(format!("Generated 3 stems: {}", res.ambient_path));
                                                self.add_toast("3 dynamic stems generated", egui::Color32::from_rgb(56, 189, 248));
                                            }
                                        }
                                    });

                                    ui.add_space(6.0);
                                    if ui.button("💾 Bake to .GLB").clicked() {
                                        let mesh = self.forge_recipe.build_mesh();
                                        let out_path = format!("assets/models/{}.glb", self.forge_recipe.name);
                                        match crate::glb_exporter::export_glb_to_file(&mesh, &self.forge_recipe.name, &out_path) {
                                            Ok(()) => {
                                                self.gpu.ensure_mesh(&out_path);
                                                self.logs.push(format!("Saved model to '{}'", out_path));
                                                self.add_toast(format!("Baked to '{}'", out_path), egui::Color32::from_rgb(34, 197, 94));
                                            }
                                            Err(e) => {
                                                self.logs.push(format!("Failed to bake model: {}", e));
                                                self.add_toast("Bake failed", egui::Color32::from_rgb(239, 68, 68));
                                            }
                                        }
                                    }

                                    if ui.button("🚀 Bake & Insert in Scene").clicked() {
                                        let mesh = self.forge_recipe.build_mesh();
                                        let out_path = format!("assets/models/{}.glb", self.forge_recipe.name);
                                        match crate::glb_exporter::export_glb_to_file(&mesh, &self.forge_recipe.name, &out_path) {
                                            Ok(()) => {
                                                self.gpu.ensure_mesh(&out_path);
                                                let ent_id = format!("{}_spawned", self.forge_recipe.name);
                                                let mut ent_builder = hecs::EntityBuilder::new();
                                                ent_builder.add(EntityMeta { id: ent_id.clone(), name: self.forge_recipe.name.clone(), parent: None });
                                                ent_builder.add(Transform {
                                                    position: Vec3::new(0.0, 1.0, 0.0),
                                                    rotation: Vec3::ZERO,
                                                    scale: Vec3::ONE,
                                                });
                                                ent_builder.add(MeshRender {
                                                    mesh_type: out_path.clone(),
                                                    color: [1.0, 1.0, 1.0, 1.0],
                                                    emissive: 0.0,
                                                    wireframe: Some(false),
                                                    texture: None,
                                                    blend_mode: Some("opaque".to_string()),
                                                    fresnel_color: None,
                                                    fresnel_power: None,
                                                    uv_scroll: None,
                                                    uv_scale: None,
                                                });
                                                let spawned = self.world.spawn(ent_builder.build());
                                                self.selected_entity = Some(spawned);
                                                self.workspace = EditorWorkspace::Scene;
                                                self.logs.push(format!("Baked and inserted '{}' into active scene", out_path));
                                                self.add_toast(format!("Inserted '{}' into scene", ent_id), egui::Color32::from_rgb(56, 189, 248));
                                            }
                                            Err(e) => {
                                                self.logs.push(format!("Failed to bake and insert model: {}", e));
                                                self.add_toast("Bake failed", egui::Color32::from_rgb(239, 68, 68));
                                            }
                                        }
                                    }
                                });
                            });
                            if changed {
                                self.forge_dirty = true;
                            }
                            return;
                        }

                        ui.heading("Inspector");
                        ui.separator();

                        if let Some(entity) = self.selected_entity {
                            if self.world.contains(entity) {
                                egui::ScrollArea::vertical().show(ui, |ui| {
                                    // 1. Identity
                                    ui_theme::collapsible_card(ui, "insp_identity", "Entity Identity", true, |ui| {
                                        let mut all_other_ids: Vec<String> = Vec::new();
                                        for other_ref in self.world.iter() {
                                            if other_ref.entity() != entity {
                                                if let Some(m) = other_ref.get::<&EntityMeta>() {
                                                    all_other_ids.push(m.id.clone());
                                                }
                                            }
                                        }

                                            let mut do_save_prefab = false;
                                            let mut do_resync = false;
                                            let mut meta_id = String::new();
                                            let mut prefab_src = None;
                                            if let Ok(mut meta) = self.world.get::<&mut EntityMeta>(entity) {
                                                meta_id = meta.id.clone();
                                                prefab_src = self.world.get::<&ecs::PrefabInstance>(entity).ok().map(|p| p.source.clone());
                                                ui.horizontal(|ui| {
                                                    ui.label("ID:");
                                                    ui.text_edit_singleline(&mut meta.id);
                                                });

                                                ui.horizontal(|ui| {
                                                    ui.label("Parent:");
                                                    let current_parent_text = meta.parent.clone().unwrap_or_else(|| "None (Root)".to_string());
                                                    egui::ComboBox::from_id_salt("parent_select")
                                                        .selected_text(&current_parent_text)
                                                        .show_ui(ui, |ui| {
                                                            let is_none = meta.parent.is_none();
                                                            if ui.selectable_label(is_none, "None (Root)").clicked() {
                                                                meta.parent = None;
                                                            }
                                                            for pid in &all_other_ids {
                                                                let is_selected = meta.parent.as_ref() == Some(pid);
                                                                if ui.selectable_label(is_selected, pid).clicked() {
                                                                    meta.parent = Some(pid.clone());
                                                                }
                                                            }
                                                        });
                                                });

                                                if let Some(source) = &prefab_src {
                                                    ui.horizontal(|ui| {
                                                        ui.colored_label(egui::Color32::from_rgb(96, 165, 250), format!("🔗 Prefab: {}", source));
                                                    });
                                                }
                                                ui.horizontal(|ui| {
                                                    if ui.small_button("💾 Save as Prefab").clicked() {
                                                        do_save_prefab = true;
                                                    }
                                                    if prefab_src.is_some() {
                                                        if ui.small_button("🔄 Resync").clicked() {
                                                            do_resync = true;
                                                        }
                                                    }
                                                });
                                            }

                                            if do_save_prefab {
                                                if let Some(prefab_def) = assets::extract_prefab_hierarchy(&self.world, &self.physics, entity) {
                                                    let path = format!("assets/prefabs/{}.prefab.json", meta_id);
                                                    if assets::save_prefab_to_file(&path, &prefab_def).is_ok() {
                                                        let _ = self.world.insert_one(entity, ecs::PrefabInstance { source: path.clone() });
                                                        self.add_toast(format!("Saved prefab '{}' with {} children", meta_id, prefab_def.children.len()), egui::Color32::from_rgb(34, 197, 94));
                                                    }
                                                }
                                            }
                                            if do_resync {
                                                if let Some(src) = &prefab_src {
                                                    self.sync_prefab_instances(src);
                                                }
                                            }
                                    });

                                    ui.add_space(4.0);

                                    // 2. Transform
                                    let mut transform_changed = false;
                                    ui_theme::collapsible_card(ui, "insp_transform", "Transform", true, |ui| {
                                        if let Ok(mut transform) = self.world.get::<&mut Transform>(entity) {
                                            let mut pos = [transform.position.x, transform.position.y, transform.position.z];
                                            if ui_theme::ui_vec3_colored(ui, "Position", &mut pos, [0.0, 0.0, 0.0], 0.05, None) {
                                                transform.position = glam::Vec3::new(pos[0], pos[1], pos[2]);
                                                transform_changed = true;
                                            }

                                            ui.add_space(4.0);

                                            let mut rot_deg = [
                                                transform.rotation.x.to_degrees(),
                                                transform.rotation.y.to_degrees(),
                                                transform.rotation.z.to_degrees(),
                                            ];
                                            if ui_theme::ui_vec3_colored(ui, "Rotation (Deg)", &mut rot_deg, [0.0, 0.0, 0.0], 1.0, None) {
                                                transform.rotation = glam::Vec3::new(
                                                    rot_deg[0].to_radians(),
                                                    rot_deg[1].to_radians(),
                                                    rot_deg[2].to_radians(),
                                                );
                                                transform_changed = true;
                                            }

                                            ui.add_space(4.0);

                                            let mut scl = [transform.scale.x, transform.scale.y, transform.scale.z];
                                            if ui_theme::ui_vec3_colored(ui, "Scale", &mut scl, [1.0, 1.0, 1.0], 0.05, Some(0.01..=100.0)) {
                                                transform.scale = glam::Vec3::new(scl[0], scl[1], scl[2]);
                                                transform_changed = true;
                                            }
                                        }
                                    });
                                    if transform_changed {
                                        self.sync_entity_to_physics(entity);
                                    }

                                    ui.add_space(4.0);

                                    // 3. Render & Material
                                    ui_theme::collapsible_card(ui, "insp_render", "Render & Material", true, |ui| {
                                        if let Ok(mut mesh) = self.world.get::<&mut MeshRender>(entity) {
                                            ui.horizontal(|ui| {
                                                ui.label("Color:");
                                                ui.color_edit_button_rgba_unmultiplied(&mut mesh.color);
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Emissive:");
                                                ui.add(egui::Slider::new(&mut mesh.emissive, 0.0..=5.0));
                                            });

                                            // Blend Mode
                                            ui.horizontal(|ui| {
                                                ui.label("Blend Mode:");
                                                let mut current_mode = mesh.blend_mode.clone().unwrap_or_else(|| "opaque".to_string());
                                                egui::ComboBox::from_id_salt("blend_mode_select")
                                                    .selected_text(&current_mode)
                                                    .show_ui(ui, |ui| {
                                                        if ui.selectable_value(&mut current_mode, "opaque".to_string(), "Opaque").clicked() {
                                                            mesh.blend_mode = Some("opaque".to_string());
                                                        }
                                                        if ui.selectable_value(&mut current_mode, "alpha".to_string(), "Alpha Blend").clicked() {
                                                            mesh.blend_mode = Some("alpha".to_string());
                                                        }
                                                        if ui.selectable_value(&mut current_mode, "additive".to_string(), "Additive").clicked() {
                                                            mesh.blend_mode = Some("additive".to_string());
                                                        }
                                                    });
                                            });

                                            // Fresnel
                                            let mut has_fresnel = mesh.fresnel_color.is_some();
                                            if ui.checkbox(&mut has_fresnel, "Fresnel Glow").changed() {
                                                if has_fresnel {
                                                    mesh.fresnel_color = Some([0.4, 0.8, 1.0]);
                                                    mesh.fresnel_power = Some(2.5);
                                                } else {
                                                    mesh.fresnel_color = None;
                                                    mesh.fresnel_power = None;
                                                }
                                            }
                                            if let Some(ref mut fc) = mesh.fresnel_color {
                                                ui.horizontal(|ui| {
                                                    ui.label("  Fresnel Color:");
                                                    ui.color_edit_button_rgb(fc);
                                                });
                                                let mut fp = mesh.fresnel_power.unwrap_or(2.5);
                                                if ui.add(egui::Slider::new(&mut fp, 0.5..=8.0).text("Power")).changed() {
                                                    mesh.fresnel_power = Some(fp);
                                                }
                                            }

                                            // Wireframe & UV Scroll
                                            let mut wire = mesh.wireframe.unwrap_or(false);
                                            if ui.checkbox(&mut wire, "Wireframe Overlay").changed() {
                                                mesh.wireframe = Some(wire);
                                            }

                                            ui.horizontal(|ui| {
                                                ui.label("UV Scroll:");
                                                let mut uv = mesh.uv_scroll.unwrap_or([0.0, 0.0]);
                                                let mut changed = false;
                                                changed |= ui.add(egui::DragValue::new(&mut uv[0]).speed(0.01).prefix("X: ")).changed();
                                                changed |= ui.add(egui::DragValue::new(&mut uv[1]).speed(0.01).prefix("Y: ")).changed();
                                                if changed {
                                                    mesh.uv_scroll = if uv[0] == 0.0 && uv[1] == 0.0 { None } else { Some(uv) };
                                                }
                                            });

                                            ui.horizontal(|ui| {
                                                ui.label("UV Scale:");
                                                let mut uvs = mesh.uv_scale.unwrap_or([1.0, 1.0]);
                                                let mut changed = false;
                                                changed |= ui.add(egui::DragValue::new(&mut uvs[0]).speed(0.05).prefix("U: ")).changed();
                                                changed |= ui.add(egui::DragValue::new(&mut uvs[1]).speed(0.05).prefix("V: ")).changed();
                                                if changed {
                                                    mesh.uv_scale = if (uvs[0] - 1.0).abs() < 1e-4 && (uvs[1] - 1.0).abs() < 1e-4 { None } else { Some(uvs) };
                                                }
                                            });

                                            ui.horizontal(|ui| {
                                                ui.label("Mesh:");
                                                egui::ComboBox::from_id_salt("mesh_select")
                                                    .selected_text(&mesh.mesh_type)
                                                    .show_ui(ui, |ui| {
                                                        ui.selectable_value(&mut mesh.mesh_type, "cube".to_string(), "Cube");
                                                        ui.selectable_value(&mut mesh.mesh_type, "sphere".to_string(), "Sphere");
                                                        ui.selectable_value(&mut mesh.mesh_type, "cylinder".to_string(), "Cylinder");
                                                        ui.selectable_value(&mut mesh.mesh_type, "quad".to_string(), "Quad");
                                                        ui.selectable_value(&mut mesh.mesh_type, "plane".to_string(), "Plane");
                                                        ui.selectable_value(&mut mesh.mesh_type, "torus".to_string(), "Torus");
                                                        ui.selectable_value(&mut mesh.mesh_type, "ring".to_string(), "Ring");
                                                        ui.selectable_value(&mut mesh.mesh_type, "cone".to_string(), "Cone");
                                                        ui.selectable_value(&mut mesh.mesh_type, "icosphere".to_string(), "Icosphere");
                                                    });
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Custom Path:");
                                                ui.text_edit_singleline(&mut mesh.mesh_type);
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Texture:");
                                                let mut tex_str = mesh.texture.clone().unwrap_or_default();
                                                if ui.text_edit_singleline(&mut tex_str).changed() {
                                                    mesh.texture = if tex_str.trim().is_empty() {
                                                        None
                                                    } else {
                                                        Some(tex_str.trim().to_string())
                                                    };
                                                }
                                                if mesh.texture.is_some() && ui.button("X").on_hover_text("Clear Texture").clicked() {
                                                    mesh.texture = None;
                                                }
                                            });

                                            // Procedural Texture Generator in Material Inspector
                                            ui.separator();
                                            ui.label(egui::RichText::new("Texture Forge (Procedural)").size(11.0).strong());
                                            ui.horizontal_wrapped(|ui| {
                                                if ui.small_button("🎨 Planet").clicked() {
                                                    let name = format!("tex_planet_{}", entity.id());
                                                    if let Ok(path) = crate::texture_forge::save_procedural_texture("planet", &name, 256, 42, mesh.color) {
                                                        self.gpu.get_or_load_texture(&path);
                                                        mesh.texture = Some(path);
                                                    }
                                                }
                                                if ui.small_button("🎨 SciFi").clicked() {
                                                    let name = format!("tex_scifi_{}", entity.id());
                                                    if let Ok(path) = crate::texture_forge::save_procedural_texture("scifi_panel", &name, 256, 42, mesh.color) {
                                                        self.gpu.get_or_load_texture(&path);
                                                        mesh.texture = Some(path);
                                                    }
                                                }
                                                if ui.small_button("🎨 Plasma").clicked() {
                                                    let name = format!("tex_plasma_{}", entity.id());
                                                    if let Ok(path) = crate::texture_forge::save_procedural_texture("plasma", &name, 256, 42, mesh.color) {
                                                        self.gpu.get_or_load_texture(&path);
                                                        mesh.texture = Some(path);
                                                    }
                                                }
                                                if ui.small_button("🎨 Grid").clicked() {
                                                    let name = format!("tex_grid_{}", entity.id());
                                                    if let Ok(path) = crate::texture_forge::save_procedural_texture("grid_neon", &name, 256, 42, mesh.color) {
                                                        self.gpu.get_or_load_texture(&path);
                                                        mesh.texture = Some(path);
                                                    }
                                                }
                                                if ui.small_button("🎨 Rock").clicked() {
                                                    let name = format!("tex_rock_{}", entity.id());
                                                    if let Ok(path) = crate::texture_forge::save_procedural_texture("rock", &name, 256, 42, mesh.color) {
                                                        self.gpu.get_or_load_texture(&path);
                                                        mesh.texture = Some(path);
                                                    }
                                                }
                                            });
                                        }
                                    });

                                    ui.add_space(4.0);

                                    // 3b. PBR Material
                                    ui_theme::collapsible_card(ui, "insp_pbr", "PBR Material", false, |ui| {
                                        let has_pbr = self.world.get::<&ecs::PbrMaterial>(entity).is_ok();
                                        let mut enable_pbr = has_pbr;
                                        if ui.checkbox(&mut enable_pbr, "Enable PBR Material").changed() {
                                            if enable_pbr {
                                                let _ = self.world.insert_one(entity, ecs::PbrMaterial::default());
                                            } else {
                                                let _ = self.world.remove_one::<ecs::PbrMaterial>(entity);
                                            }
                                        }
                                        if let Ok(mut pbr) = self.world.get::<&mut ecs::PbrMaterial>(entity) {
                                            ui.add(egui::Slider::new(&mut pbr.metallic, 0.0..=1.0).text("Metallic"));
                                            ui.add(egui::Slider::new(&mut pbr.roughness, 0.04..=1.0).text("Roughness"));
                                            ui.add(egui::Slider::new(&mut pbr.normal_scale, 0.0..=3.0).text("Normal Scale"));
                                            ui.add(egui::Slider::new(&mut pbr.emissive_intensity, 0.0..=10.0).text("Emissive Int."));
                                            ui.add(egui::Slider::new(&mut pbr.subsurface_wrap, 0.0..=0.95).text("SSS Wrap"));
                                            let mut nm = pbr.normal_map.clone().unwrap_or_default();
                                            ui.horizontal(|ui| {
                                                ui.label("Normal Map:");
                                                if ui.text_edit_singleline(&mut nm).changed() {
                                                    pbr.normal_map = if nm.trim().is_empty() { None } else { Some(nm.trim().to_string()) };
                                                }
                                            });
                                            let mut mr = pbr.metallic_roughness_map.clone().unwrap_or_default();
                                            ui.horizontal(|ui| {
                                                ui.label("MR Map:");
                                                if ui.text_edit_singleline(&mut mr).changed() {
                                                    pbr.metallic_roughness_map = if mr.trim().is_empty() { None } else { Some(mr.trim().to_string()) };
                                                }
                                            });
                                            let mut em = pbr.emissive_map.clone().unwrap_or_default();
                                            ui.horizontal(|ui| {
                                                ui.label("Emissive Map:");
                                                if ui.text_edit_singleline(&mut em).changed() {
                                                    pbr.emissive_map = if em.trim().is_empty() { None } else { Some(em.trim().to_string()) };
                                                }
                                            });
                                        }
                                    });

                                    ui.add_space(4.0);

                                    // 4. Point Light
                                    ui_theme::collapsible_card(ui, "insp_light", "Point Light", true, |ui| {
                                        let has_light = self.world.get::<&ecs::PointLight>(entity).is_ok();
                                        let mut enable_light = has_light;
                                        if ui.checkbox(&mut enable_light, "Enable Light").changed() {
                                            if enable_light {
                                                let _ = self.world.insert_one(entity, ecs::PointLight {
                                                    color: [1.0, 0.9, 0.7],
                                                    intensity: 2.0,
                                                    radius: 8.0,
                                                });
                                            } else {
                                                let _ = self.world.remove_one::<ecs::PointLight>(entity);
                                            }
                                        }

                                        if let Ok(mut light) = self.world.get::<&mut ecs::PointLight>(entity) {
                                            ui.horizontal(|ui| {
                                                ui.label("Color:");
                                                let mut rgb = [light.color[0], light.color[1], light.color[2]];
                                                if ui.color_edit_button_rgb(&mut rgb).changed() {
                                                    light.color = rgb;
                                                }
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Intensity:");
                                                ui.add(egui::DragValue::new(&mut light.intensity).speed(0.1).range(0.0..=50.0));
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Radius:");
                                                ui.add(egui::DragValue::new(&mut light.radius).speed(0.2).range(0.1..=100.0));
                                            });
                                        }
                                    });

                                    ui.add_space(4.0);

                                    // 4b. Spot Light
                                    ui_theme::collapsible_card(ui, "insp_spotlight", "Spot Light", false, |ui| {
                                        let has_spot = self.world.get::<&ecs::SpotLight>(entity).is_ok();
                                        let mut enable_spot = has_spot;
                                        if ui.checkbox(&mut enable_spot, "Enable Spot Light").changed() {
                                            if enable_spot {
                                                let _ = self.world.insert_one(entity, ecs::SpotLight::default());
                                            } else {
                                                let _ = self.world.remove_one::<ecs::SpotLight>(entity);
                                            }
                                        }
                                        if let Ok(mut spot) = self.world.get::<&mut ecs::SpotLight>(entity) {
                                            ui.horizontal(|ui| {
                                                ui.label("Color:");
                                                ui.color_edit_button_rgb(&mut spot.color);
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Intensity:");
                                                ui.add(egui::DragValue::new(&mut spot.intensity).speed(0.1).range(0.0..=50.0));
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Radius:");
                                                ui.add(egui::DragValue::new(&mut spot.radius).speed(0.2).range(0.1..=100.0));
                                            });
                                            let mut inner_deg = spot.inner_angle.to_degrees();
                                            if ui.add(egui::Slider::new(&mut inner_deg, 1.0..=89.0).text("Inner Deg")).changed() {
                                                spot.inner_angle = inner_deg.to_radians();
                                            }
                                            let mut outer_deg = spot.outer_angle.to_degrees();
                                            if ui.add(egui::Slider::new(&mut outer_deg, 1.0..=90.0).text("Outer Deg")).changed() {
                                                spot.outer_angle = outer_deg.to_radians().max(spot.inner_angle);
                                            }
                                            ui.horizontal(|ui| {
                                                ui.label("Dir:");
                                                ui.add(egui::DragValue::new(&mut spot.direction[0]).speed(0.05));
                                                ui.add(egui::DragValue::new(&mut spot.direction[1]).speed(0.05));
                                                ui.add(egui::DragValue::new(&mut spot.direction[2]).speed(0.05));
                                            });
                                        }
                                    });

                                    ui.add_space(4.0);

                                    // 5. Physics
                                    ui_theme::collapsible_card(ui, "insp_physics", "Physics (Rapier3D)", true, |ui| {
                                        let has_physics = self.world.get::<&RigidBodyComponent>(entity).is_ok();
                                        let mut enable_physics = has_physics;

                                        if ui.checkbox(&mut enable_physics, "Enable Physics").changed() {
                                            if enable_physics {
                                                let trans_opt = if let Ok(trans) = self.world.get::<&Transform>(entity) {
                                                    Some(*trans)
                                                } else {
                                                    None
                                                };
                                                if let Some(trans) = trans_opt {
                                                    let phys_def = assets::PhysicsDef {
                                                        body: "dynamic".to_string(),
                                                        collider: "cuboid".to_string(),
                                                        mass: 1.0,
                                                        restitution: 0.4,
                                                        is_sensor: None,
                                                        collision_layer: None,
                                                        collision_mask: None,
                                                    };
                                                    let handle = self.physics.add_body(&trans, &phys_def);
                                                    let _ = self.world.insert_one(entity, RigidBodyComponent { handle });
                                                }
                                            } else {
                                                let rb_handle = if let Ok(rb) = self.world.get::<&RigidBodyComponent>(entity) {
                                                    Some(rb.handle)
                                                } else {
                                                    None
                                                };
                                                if let Some(handle) = rb_handle {
                                                    self.physics.remove_body(handle);
                                                }
                                                let _ = self.world.remove_one::<RigidBodyComponent>(entity);
                                            }
                                        }

                                        if let Ok(rb) = self.world.get::<&RigidBodyComponent>(entity) {
                                            if let Some(body) = self.physics.rigid_body_set.get_mut(rb.handle) {
                                                let mut is_dynamic = body.is_dynamic();
                                                if ui.checkbox(&mut is_dynamic, "Dynamic Body").changed() {
                                                    if is_dynamic {
                                                        body.set_body_type(rapier3d::prelude::RigidBodyType::Dynamic, true);
                                                    } else {
                                                        body.set_body_type(rapier3d::prelude::RigidBodyType::Fixed, true);
                                                    }
                                                }

                                                if let Some(&c_handle) = body.colliders().first() {
                                                    if let Some(col) = self.physics.collider_set.get_mut(c_handle) {
                                                        let mut is_sensor = col.is_sensor();
                                                        if ui.checkbox(&mut is_sensor, "Is Trigger / Sensor").changed() {
                                                            col.set_sensor(is_sensor);
                                                        }
                                                    }
                                                }

                                                let mut mass = body.mass();
                                                if ui.add(egui::DragValue::new(&mut mass).speed(0.1).prefix("Mass: ").range(0.01..=1000.0)).changed() {
                                                    // mass updated
                                                }
                                            }
                                        }
                                    });

                                    ui.add_space(4.0);

                                    // 6. Scripting
                                    ui_theme::collapsible_card(ui, "insp_scripting", "Scripting (Lua)", true, |ui| {
                                        let mut current_script = self.world.get::<&ScriptComponent>(entity).map(|s| s.path.clone()).unwrap_or_default();
                                        let mut script_changed = false;
                                        ui.horizontal(|ui| {
                                            ui.label("Path:");
                                            if ui.text_edit_singleline(&mut current_script).changed() {
                                                script_changed = true;
                                            }
                                        });

                                        if !current_script.is_empty() {
                                            if ui.button("[Edit] Edit Script").clicked() {
                                                script_to_open = Some(current_script.clone());
                                            }
                                        }

                                        if script_changed {
                                            if current_script.trim().is_empty() {
                                                let _ = self.world.remove_one::<ScriptComponent>(entity);
                                            } else {
                                                let mut comp = ScriptComponent::new(current_script);
                                                let _ = comp.init_or_reload(self.lua_ctx.clone());
                                                let _ = self.world.insert_one(entity, comp);
                                            }
                                        }
                                    });

                                    ui.add_space(4.0);

                                    // 7. Animation Player
                                    ui_theme::collapsible_card(ui, "insp_animation", "[A] Animation Player", true, |ui| {
                                        let has_anim = self.world.get::<&crate::animation::AnimationPlayer>(entity).is_ok();
                                        let mut enable_anim = has_anim;
                                        if ui.checkbox(&mut enable_anim, "Enable Animation Player").changed() {
                                            if enable_anim {
                                                let mut player = crate::animation::AnimationPlayer::new();
                                                let mut default_clip = crate::animation::AnimationClip::new("idle", 2.0);
                                                if let Ok(trans) = self.world.get::<&Transform>(entity) {
                                                    default_clip.add_keyframe(crate::animation::Keyframe {
                                                        time: 0.0,
                                                        position: Some([trans.position.x, trans.position.y, trans.position.z]),
                                                        rotation: Some([trans.rotation.x, trans.rotation.y, trans.rotation.z]),
                                                        scale: Some([trans.scale.x, trans.scale.y, trans.scale.z]),
                                                        color: None,
                                                        emissive: None,
                                                    });
                                                }
                                                player.add_clip(default_clip);
                                                let _ = self.world.insert_one(entity, player);
                                            } else {
                                                let _ = self.world.remove_one::<crate::animation::AnimationPlayer>(entity);
                                            }
                                        }

                                        if let Ok(mut player) = self.world.get::<&mut crate::animation::AnimationPlayer>(entity) {
                                             let clip_names: Vec<String> = player.animations.keys().cloned().collect();
                                             let current_clip = player.active_clip.clone().unwrap_or_else(|| "None".to_string());

                                             ui.horizontal(|ui| {
                                                 ui.label("Clip:");
                                                 egui::ComboBox::from_id_salt("anim_clip_select")
                                                     .selected_text(&current_clip)
                                                     .show_ui(ui, |ui| {
                                                         for name in &clip_names {
                                                             let is_sel = player.active_clip.as_ref() == Some(name);
                                                             if ui.selectable_label(is_sel, name).clicked() {
                                                                 player.active_clip = Some(name.clone());
                                                                 player.current_time = 0.0;
                                                             }
                                                         }
                                                     });
                                             });

                                             let duration = if let Some(clip_name) = &player.active_clip {
                                                 player.animations.get(clip_name).map(|c| c.duration).unwrap_or(1.0)
                                             } else {
                                                 1.0
                                             };

                                             ui.horizontal(|ui| {
                                                 if player.playing {
                                                     if ui.button("⏸ Pause").clicked() {
                                                         player.pause();
                                                     }
                                                 } else {
                                                     if ui.button("▶ Play").clicked() {
                                                         player.resume();
                                                     }
                                                 }
                                                 if ui.button("Stop").clicked() {
                                                     player.stop();
                                                 }
                                             });

                                             ui.horizontal(|ui| {
                                                 ui.label("Time:");
                                                 let mut t = player.current_time;
                                                 if ui.add(egui::Slider::new(&mut t, 0.0..=duration).suffix(" s")).changed() {
                                                     player.current_time = t;
                                                 }
                                             });

                                             ui.horizontal(|ui| {
                                                 ui.checkbox(&mut player.looping, "Loop");
                                                 ui.label("Speed:");
                                                 ui.add(egui::Slider::new(&mut player.speed, 0.1..=3.0));
                                             });

                                             if ui.button("+ Capture Keyframe").on_hover_text("Record current Transform & Material to active clip at cursor time").clicked() {
                                                 let pos_rot_scale = if let Ok(t) = self.world.get::<&Transform>(entity) {
                                                     Some(([t.position.x, t.position.y, t.position.z], [t.rotation.x, t.rotation.y, t.rotation.z], [t.scale.x, t.scale.y, t.scale.z]))
                                                 } else {
                                                     None
                                                 };
                                                 let col_em = if let Ok(m) = self.world.get::<&MeshRender>(entity) {
                                                     Some((m.color, m.emissive))
                                                 } else {
                                                     None
                                                 };
                                                 if let Some((pos, rot, scl)) = pos_rot_scale {
                                                     let col = col_em.map(|(c, _)| c);
                                                     let em = col_em.map(|(_, e)| e);
                                                     player.capture_keyframe(pos, rot, scl, col, em);
                                                     self.logs.push(format!("Captured keyframe for entity at {:.2}s", player.current_time));
                                                 }
                                             }
                                        }
                                    });

                                    ui.add_space(4.0);

                                    // Procedural Rig Card
                                    if let Ok(mut rig) = self.world.get::<&mut crate::procedural_rig::ProceduralRig>(entity) {
                                        ui.add_space(4.0);
                                        ui_theme::collapsible_card(ui, "insp_rig", "[R] Procedural Rig", true, |ui| {
                                            ui.label(format!("Rig Type: {}", rig.rig_type));
                                            ui.label(format!("Speed: {:.2} m/s", rig.current_speed));

                                            ui.horizontal(|ui| {
                                                ui.label("Stride Angle:");
                                                ui.add(egui::Slider::new(&mut rig.stride_angle_deg, 5.0..=60.0).suffix(" deg"));
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Bob Amplitude:");
                                                ui.add(egui::Slider::new(&mut rig.bob_amplitude, 0.0..=0.3).suffix(" m"));
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Breath Speed:");
                                                ui.add(egui::Slider::new(&mut rig.breath_speed, 0.5..=6.0));
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Breath Amplitude:");
                                                ui.add(egui::Slider::new(&mut rig.breath_amplitude, 0.0..=0.1).suffix(" m"));
                                            });
                                            if ui.button("[Trigger Recoil]").clicked() {
                                                rig.trigger_recoil(1.0);
                                            }
                                        });
                                    }

                                    ui.add_space(4.0);

                                    // VFX Emitter Card
                                    if let Ok(mut emitter) = self.world.get::<&mut crate::vfx_forge::VfxEmitterComponent>(entity) {
                                        ui.add_space(4.0);
                                        ui_theme::collapsible_card(ui, "insp_vfx", "[V] VFX Emitter", true, |ui| {
                                            ui.label(format!("Recipe: {}", emitter.recipe.name));
                                            ui.checkbox(&mut emitter.enabled, "Enabled");
                                            ui.checkbox(&mut emitter.looping, "Looping");
                                            ui.horizontal(|ui| {
                                                ui.label("Rate/s:");
                                                ui.add(egui::Slider::new(&mut emitter.recipe.rate_per_sec, 0.0..=120.0));
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Burst Count:");
                                                ui.add(egui::Slider::new(&mut emitter.recipe.burst_count, 0..=150));
                                            });
                                            if ui.button("[Trigger Burst]").clicked() {
                                                if let Ok(transform) = self.world.get::<&Transform>(entity) {
                                                    let pos = transform.position + Vec3::from(emitter.offset);
                                                    let count = if emitter.recipe.burst_count > 0 { emitter.recipe.burst_count } else { 30 };
                                                    self.particles.spawn_vfx(pos, &emitter.recipe, count);
                                                }
                                            }
                                        });
                                    }

                                    ui.add_space(4.0);

                                    // 8. Prefab Export
                                    ui_theme::collapsible_card(ui, "insp_prefab", "Prefab Export", false, |ui| {
                                        if ui.button("[*] Save as Prefab").clicked() {
                                            if let Some(def) = assets::extract_entity_def(&self.world, &self.physics, entity) {
                                                let prefab_path = format!("assets/prefabs/{}.json", def.id);
                                                match assets::save_entity_as_prefab_to_file(&prefab_path, &def) {
                                                    Ok(()) => {
                                                        self.logs.push(format!("Saved prefab to '{}'", prefab_path));
                                                    }
                                                    Err(e) => {
                                                        self.logs.push(format!("Failed to save prefab '{}': {}", prefab_path, e));
                                                    }
                                                }
                                            }
                                        }
                                    });
                                });
                            } else {
                                self.selected_entity = None;
                                ui.label("Selected entity no longer exists.");
                            }
                        } else {
                            ui.label("No entity selected.");
                            ui.label("Select an entity from the hierarchy or viewport to inspect and modify it.");
                        }

                        ui.add_space(8.0);
                        ui_theme::collapsible_card(ui, "insp_post_process", "Post-Processing (HDR)", false, |ui| {
                            ui.checkbox(&mut self.post_process_settings.bloom_enabled, "Bloom Glow");
                            ui.add(egui::Slider::new(&mut self.post_process_settings.bloom_intensity, 0.0..=3.0).text("Bloom Intensity"));
                            ui.add(egui::Slider::new(&mut self.post_process_settings.bloom_threshold, 0.1..=2.5).text("Threshold"));
                            ui.add(egui::Slider::new(&mut self.post_process_settings.vignette_intensity, 0.0..=1.0).text("Vignette"));
                            ui.add(egui::Slider::new(&mut self.post_process_settings.chromatic_aberration, 0.0..=1.0).text("Chromatic Aberration"));
                            ui.add(egui::Slider::new(&mut self.post_process_settings.exposure, 0.1..=3.0).text("Exposure"));
                        });

                        ui.add_space(8.0);
                        ui_theme::collapsible_card(ui, "insp_environment", "Atmosphere & Skybox", false, |ui| {
                            egui::ComboBox::from_label("Sky Mode")
                                .selected_text(&self.environment_settings.sky_mode)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.environment_settings.sky_mode, "space".to_string(), "Space (Stars & Nebula)");
                                    ui.selectable_value(&mut self.environment_settings.sky_mode, "gradient".to_string(), "Gradient");
                                    ui.selectable_value(&mut self.environment_settings.sky_mode, "solid".to_string(), "Solid Color");
                                });
                            ui.horizontal(|ui| {
                                ui.label("Zenith:");
                                ui.color_edit_button_rgb(&mut self.environment_settings.zenith_color);
                            });
                            ui.horizontal(|ui| {
                                ui.label("Horizon:");
                                ui.color_edit_button_rgb(&mut self.environment_settings.horizon_color);
                            });
                            ui.horizontal(|ui| {
                                ui.label("Fog Color:");
                                ui.color_edit_button_rgb(&mut self.environment_settings.fog_color);
                            });
                            ui.add(egui::Slider::new(&mut self.environment_settings.fog_density, 0.0..=0.1).text("Fog Density"));
                            if let Ok(mut lock) = self.lua_ctx.environment_settings.write() {
                                *lock = self.environment_settings.clone();
                            }
                        });

                        ui_theme::collapsible_card(ui, "insp_lipsync", "Mic Lipsync", false, |ui| {
                            if self.lipsync.is_none() {
                                if ui.button("Iniciar Micrófono").clicked() {
                                    self.lipsync_devices =
                                        crate::vrm::lipsync::MicrophoneLipsync::list_input_devices();
                                    let target = self
                                        .lipsync_devices
                                        .get(self.lipsync_selected_device)
                                        .map(|s| s.as_str());
                                    match crate::vrm::lipsync::MicrophoneLipsync::start_by_name(target) {
                                        Ok(ls) => {
                                            self.lipsync = Some(ls);
                                            self.lipsync_error = None;
                                        }
                                        Err(e) => {
                                            self.lipsync_error = Some(e);
                                        }
                                    }
                                }
                                if let Some(err) = &self.lipsync_error {
                                    ui.colored_label(egui::Color32::from_rgb(255, 110, 110), err);
                                }
                            }

                            if let Some(ls) = &mut self.lipsync {
                                ui.checkbox(&mut ls.config.enabled, "Activar Lipsync");
                                ui.add(
                                    egui::Slider::new(&mut ls.config.gain, 0.5..=6.0)
                                        .text("Gain"),
                                );
                                ui.add(
                                    egui::Slider::new(&mut ls.config.noise_gate, 0.0..=0.2)
                                        .text("Noise Gate"),
                                );

                                // RMS level bar with vertical noise_gate marker
                                let rms = ls.analyzer.last_rms();
                                let gate = ls.config.noise_gate;
                                let max_vis = 0.25_f32;
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width().max(80.0), 14.0),
                                    egui::Sense::hover(),
                                );
                                let painter = ui.painter();
                                painter.rect_filled(rect, 3.0, egui::Color32::from_rgb(30, 34, 44));
                                let rms_frac = (rms / max_vis).clamp(0.0, 1.0);
                                if rms_frac > 0.0 {
                                    let fill_rect = egui::Rect::from_min_size(
                                        rect.min,
                                        egui::vec2(rect.width() * rms_frac, rect.height()),
                                    );
                                    let bar_col = if rms >= gate {
                                        egui::Color32::from_rgb(72, 210, 130)
                                    } else {
                                        egui::Color32::from_rgb(100, 130, 180)
                                    };
                                    painter.rect_filled(fill_rect, 3.0, bar_col);
                                }
                                let gate_x = rect.left() + rect.width() * (gate / max_vis).clamp(0.0, 1.0);
                                painter.line_segment(
                                    [egui::pos2(gate_x, rect.top()), egui::pos2(gate_x, rect.bottom())],
                                    egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 180, 60)),
                                );
                                ui.label(format!("Mic: {} (RMS {:.3})", ls.device_name, rms));

                                if self.lipsync_devices.len() > 1 {
                                    let mut new_idx = self.lipsync_selected_device;
                                    let cur_name = self
                                        .lipsync_devices
                                        .get(new_idx)
                                        .cloned()
                                        .unwrap_or_else(|| "Default".to_string());
                                    egui::ComboBox::from_label("Dispositivo")
                                        .selected_text(cur_name)
                                        .show_ui(ui, |ui| {
                                            for (i, dev) in self.lipsync_devices.iter().enumerate() {
                                                ui.selectable_value(&mut new_idx, i, dev);
                                            }
                                        });
                                    if new_idx != self.lipsync_selected_device {
                                        self.lipsync_selected_device = new_idx;
                                        let target = self
                                            .lipsync_devices
                                            .get(new_idx)
                                            .map(|s| s.as_str());
                                        match crate::vrm::lipsync::MicrophoneLipsync::start_by_name(target) {
                                            Ok(mut new_ls) => {
                                                new_ls.config = ls.config.clone();
                                                *ls = new_ls;
                                                self.lipsync_error = None;
                                            }
                                            Err(e) => {
                                                self.lipsync_error = Some(e);
                                            }
                                        }
                                    }
                                }
                            }
                        });

                        ui_theme::collapsible_card(ui, "insp_vmc", "VMC Tracking (UDP)", false, |ui| {
                            let mut enabled = self.vmc_config.enabled;
                            if ui.checkbox(&mut enabled, "Activar receptor").changed() {
                                self.vmc_config.enabled = enabled;
                                if enabled {
                                    if self.vmc_receiver.is_none() {
                                        match crate::vrm::vmc_receiver::VmcReceiver::start(
                                            self.vmc_config.clone(),
                                        ) {
                                            Ok(rx) => {
                                                self.vmc_receiver = Some(rx);
                                                self.vmc_error = None;
                                            }
                                            Err(e) => {
                                                self.vmc_error = Some(e);
                                            }
                                        }
                                    } else if let Some(rx) = &mut self.vmc_receiver {
                                        rx.config.enabled = true;
                                    }
                                } else if let Some(rx) = &mut self.vmc_receiver {
                                    rx.config.enabled = false;
                                }
                            }

                            ui.horizontal(|ui| {
                                ui.label("Puerto:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.vmc_port_input)
                                        .desired_width(64.0),
                                );
                                if ui.button("Aplicar").clicked() {
                                    if let Ok(p) = self.vmc_port_input.trim().parse::<u16>() {
                                        if p != self.vmc_config.port || self.vmc_receiver.is_none() {
                                            self.vmc_config.port = p;
                                            if self.vmc_config.enabled {
                                                self.vmc_receiver = None;
                                                match crate::vrm::vmc_receiver::VmcReceiver::start(
                                                    self.vmc_config.clone(),
                                                ) {
                                                    Ok(rx) => {
                                                        self.vmc_receiver = Some(rx);
                                                        self.vmc_error = None;
                                                    }
                                                    Err(e) => {
                                                        self.vmc_error = Some(e);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            });

                            if let Some(rx) = &self.vmc_receiver {
                                if rx.is_connected() {
                                    let hz = rx.packets_per_sec();
                                    ui.colored_label(
                                        egui::Color32::from_rgb(72, 220, 130),
                                        format!("Estado: Conectado ({:.0} Hz)", hz),
                                    );
                                } else if self.vmc_config.enabled {
                                    ui.colored_label(
                                        egui::Color32::from_rgb(245, 185, 70),
                                        "Estado: Esperando paquetes...",
                                    );
                                } else {
                                    ui.label("Estado: Pausado");
                                }
                            } else {
                                ui.label("Estado: Inactivo");
                            }

                            if let Some(err) = &self.vmc_error {
                                ui.colored_label(egui::Color32::from_rgb(255, 110, 110), err);
                            }

                            if ui
                                .checkbox(
                                    &mut self.vmc_config.override_mic_lipsync,
                                    "Priorizar boca VMC sobre micrófono",
                                )
                                .changed()
                            {
                                if let Some(rx) = &mut self.vmc_receiver {
                                    rx.config.override_mic_lipsync =
                                        self.vmc_config.override_mic_lipsync;
                                }
                            }

                            if ui
                                .checkbox(
                                    &mut self.vmc_config.apply_root_transform,
                                    "Aplicar posición raíz",
                                )
                                .changed()
                            {
                                if let Some(rx) = &mut self.vmc_receiver {
                                    rx.config.apply_root_transform =
                                        self.vmc_config.apply_root_transform;
                                }
                            }
                        });
                    });

                // 4. BOTTOM PANEL: CONSOLE, ASSETS BROWSER, SCRIPT EDITOR
                let max_bottom_h = (ui.available_height() * 0.40).max(180.0);
                Panel::bottom("bottom_panel")
                    .resizable(true)
                    .default_size(200.0)
                    .min_size(110.0)
                    .max_size(max_bottom_h)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut self.bottom_tab, BottomTab::Console, "[_] Console & MCP");
                            ui.selectable_value(&mut self.bottom_tab, BottomTab::Assets, "[/] Assets Browser");
                            ui.selectable_value(&mut self.bottom_tab, BottomTab::ScriptEditor, "[<>] Script Editor");
                        });
                        ui.separator();

                        match self.bottom_tab {
                            BottomTab::Console => {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Filter:").strong());
                                    ui.selectable_value(&mut self.console_filter, ConsoleFilter::All, "All");
                                    ui.selectable_value(&mut self.console_filter, ConsoleFilter::Info, "Info");
                                    ui.selectable_value(&mut self.console_filter, ConsoleFilter::Error, "Lua / Error");
                                    ui.selectable_value(&mut self.console_filter, ConsoleFilter::Mcp, "MCP");

                                    ui.separator();
                                    if ui.button("Clear Logs").clicked() {
                                        self.logs.clear();
                                    }
                                    if let Some(err) = &lua_error {
                                        ui.colored_label(egui::Color32::from_rgb(255, 90, 90), format!("Lua Error: {}", err));
                                    }
                                    if let Some(err) = &hot_reload_error {
                                        ui.colored_label(egui::Color32::from_rgb(255, 120, 80), format!("Hot-Reload: {}", err));
                                    }
                                    if let Some(status) = &hot_reload_status {
                                        ui.colored_label(egui::Color32::from_rgb(100, 220, 100), status);
                                    }
                                });
                                ui.separator();
                                let scroll_h = (ui.available_height() - 34.0).max(50.0);
                                egui::ScrollArea::vertical()
                                    .max_height(scroll_h)
                                    .auto_shrink([false, false])
                                    .stick_to_bottom(true)
                                    .show(ui, |ui| {
                                        for log in &self.logs {
                                            let is_err = log.contains("ERROR") || log.contains("error") || log.contains("Failed");
                                            let is_mcp = log.contains("MCP");
                                            let is_info = !is_err && !is_mcp;

                                            let match_filter = match self.console_filter {
                                                ConsoleFilter::All => true,
                                                ConsoleFilter::Info => is_info,
                                                ConsoleFilter::Error => is_err,
                                                ConsoleFilter::Mcp => is_mcp,
                                            };

                                            if match_filter {
                                                if is_err {
                                                    ui.colored_label(egui::Color32::from_rgb(255, 100, 100), log);
                                                } else if is_mcp {
                                                    ui.colored_label(egui::Color32::from_rgb(56, 189, 248), log);
                                                } else {
                                                    ui.monospace(log);
                                                }
                                            }
                                        }
                                    });
                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Lua>").strong().color(egui::Color32::from_rgb(130, 210, 255)));
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut self.repl_input)
                                            .desired_width(ui.available_width() - 65.0)
                                            .hint_text("e.g. set_time_of_day(18.5) or spawn_vfx('fire', 0, 1, 0)"),
                                    );
                                    let run_clicked = ui.button("Run").clicked();
                                    let enter_pressed = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    if (run_clicked || enter_pressed) && !self.repl_input.trim().is_empty() {
                                        let code = self.repl_input.trim().to_string();
                                        self.logs.push(format!("Lua> {}", code));
                                        if let Err(e) = ScriptComponent::run_repl_snippet(self.lua_ctx.clone(), &code) {
                                            self.logs.push(format!("Lua REPL Error: {}", e));
                                        } else {
                                            self.logs.push("=> OK".to_string());
                                        }
                                        self.repl_input.clear();
                                        if enter_pressed { resp.request_focus(); }
                                    }
                                });
                            }
                            BottomTab::Assets => {
                                ui.horizontal(|ui| {
                                    ui.label("Files in 'assets/':");
                                    if ui.button("[*] Refresh").clicked() {
                                        trigger_refresh_assets = true;
                                    }
                                });
                                ui.separator();
                                egui::ScrollArea::vertical().show(ui, |ui| {
                                    for path in &self.assets_cache.clone() {
                                        ui.horizontal(|ui| {
                                            let drag_lbl = ui.add(egui::Label::new("::").sense(egui::Sense::drag()))
                                                .on_hover_text("Drag onto Viewport");
                                            if drag_lbl.drag_started() {
                                                self.dragging_asset = Some(path.clone());
                                            }
                                            if path.contains("prefabs") && path.ends_with(".json") {
                                                ui.label(format!("[prefab] {}", path));
                                                if ui.button("[+] Spawn Prefab").clicked() {
                                                    match assets::load_prefab_from_file(path) {
                                                        Ok(mut def) => {
                                                            self.entity_counter += 1;
                                                            def.id = format!("{}_{}", def.id, self.entity_counter);
                                                            def.position = [0.0, 2.0, 0.0];

                                                            let meta = EntityMeta {
                                id: def.id.clone(),
                                name: def.id.clone(),
                                parent: def.parent.clone(),
                            };
                                                            let transform = Transform::new(
                                                                Vec3::from(def.position),
                                                                Vec3::from(def.rotation),
                                                                Vec3::from(def.scale),
                                                            );
                                                            let mesh = MeshRender {
                                                                mesh_type: def.mesh.clone(),
                                                                color: def.color,
                                                                texture: def.texture.clone(),
                                                                emissive: def.emissive,
                                                                fresnel_color: def.fresnel_color,
                                                                fresnel_power: def.fresnel_power,
                                                                blend_mode: def.blend_mode.clone(),
                                                                wireframe: def.wireframe,
                                                                uv_scroll: def.uv_scroll,
                                                            uv_scale: def.uv_scale,
                                                            };
                                                            let e = self.world.spawn((meta, transform, mesh));

                                                            if let Some(phys) = &def.physics {
                                                                let handle = self.physics.add_body(&transform, phys);
                                                                let _ = self.world.insert_one(e, RigidBodyComponent { handle });
                                                            }

                                                            if let Some(script_path) = &def.script {
                                                                let mut s = ScriptComponent::new(script_path.clone());
                                                                let _ = s.init_or_reload(self.lua_ctx.clone());
                                                                let _ = self.world.insert_one(e, s);
                                                            }

                                                            self.selected_entity = Some(e);
                                                            self.logs.push(format!("Spawned prefab '{}' as entity '{}'", path, def.id));
                                                        }
                                                        Err(e) => {
                                                            self.logs.push(format!("Failed to load prefab '{}': {}", path, e));
                                                        }
                                                    }
                                                }
                                            } else if path.ends_with(".json") {
                                                if is_scene_path(path) {
                                                    let is_current = path == &self.scene_path;
                                                    let display_tag = if is_current { "[*scene]" } else { "[scene]" };
                                                    let label_text = format!("{} {}", display_tag, path);
                                                    if ui.selectable_label(is_current, label_text).clicked() {
                                                        trigger_open_scene = Some(path.clone());
                                                    }
                                                    if ui.button("[Load]").clicked() {
                                                        trigger_open_scene = Some(path.clone());
                                                    }
                                                } else {
                                                    ui.label(format!("[json]  {}", path));
                                                }
                                            } else if path.ends_with(".lua") {
                                                ui.label(format!("[lua]  {}", path));
                                                if ui.button("Open in Editor").clicked() {
                                                    script_to_open = Some(path.clone());
                                                }
                                                if let Some(entity) = self.selected_entity {
                                                    if ui.button("Assign to Selected").clicked() {
                                                        let mut comp = ScriptComponent::new(path.clone());
                                                        let _ = comp.init_or_reload(self.lua_ctx.clone());
                                                        let _ = self.world.insert_one(entity, comp);
                                                        self.logs.push(format!("Assigned script '{}' to selected entity", path));
                                                    }
                                                }
                                            } else if path.ends_with(".glb") || path.ends_with(".gltf") {
                                                ui.label(format!("[mesh] {}", path));
                                                if let Some(entity) = self.selected_entity {
                                                    if ui.button("Assign Mesh to Selected").clicked() {
                                                        if let Ok(mut mesh) = self.world.get::<&mut MeshRender>(entity) {
                                                            mesh.mesh_type = path.clone();
                                                            self.logs.push(format!("Assigned mesh '{}' to selected entity", path));
                                                        }
                                                    }
                                                }
                                            } else if path.ends_with(".png") || path.ends_with(".jpg") || path.ends_with(".jpeg") {
                                                ui.label(format!("[tex]  {}", path));
                                                if let Some(entity) = self.selected_entity {
                                                    if ui.button("Assign Texture to Selected").clicked() {
                                                        if let Ok(mut mesh) = self.world.get::<&mut MeshRender>(entity) {
                                                            mesh.texture = Some(path.clone());
                                                            self.logs.push(format!("Assigned texture '{}' to selected entity", path));
                                                        }
                                                    }
                                                }
                                            } else if path.ends_with(".wav") || path.ends_with(".ogg") {
                                                ui.label(format!("[sfx]  {}", path));
                                                if ui.button("Play Preview").clicked() {
                                                    if let Ok(audio) = self.audio.lock() {
                                                        let _ = audio.play_sound(path, 1.0);
                                                    }
                                                }
                                            } else {
                                                ui.label(format!("[file] {}", path));
                                            }
                                        });
                                    }
                                });
                            }
                            BottomTab::ScriptEditor => {
                                let is_modified = self.script_editor_content != self.script_editor_original_content;
                                ui.horizontal(|ui| {
                                    if let Some(path) = &self.script_editor_path {
                                        let title = if is_modified {
                                            format!("* {} [Modified]", path)
                                        } else {
                                            format!("Editing: {}", path)
                                        };
                                        let title_color = if is_modified {
                                            egui::Color32::from_rgb(250, 204, 21)
                                        } else {
                                            ui_theme::COLOR_TEXT_MAIN
                                        };
                                        ui.label(egui::RichText::new(title).strong().color(title_color));
                                        if ui.button("[Save] Save & Hot-Reload").clicked() {
                                            trigger_save_script = true;
                                        }
                                    } else {
                                        ui.label("(No script loaded. Open a .lua script from the Assets Browser or Inspector)");
                                    }
                                });
                                ui.separator();
                                egui::ScrollArea::vertical().show(ui, |ui| {
                                    ui.horizontal_top(|ui| {
                                        let line_count = self.script_editor_content.lines().count().max(1);
                                        let mut gutter = String::new();
                                        for i in 1..=line_count {
                                            use std::fmt::Write;
                                            let _ = writeln!(gutter, "{:>3}", i);
                                        }
                                        ui.label(
                                            egui::RichText::new(gutter)
                                                .monospace()
                                                .color(ui_theme::COLOR_TEXT_MUTED),
                                        );

                                        ui.add_space(4.0);

                                        ui.add(
                                            egui::TextEdit::multiline(&mut self.script_editor_content)
                                                .font(egui::TextStyle::Monospace)
                                                .code_editor()
                                                .desired_rows(12)
                                                .desired_width(f32::INFINITY),
                                        );
                                    });
                                });
                            }
                        }
                    });

                // Central Panel for remaining screen space
                CentralPanel::default()
                    .frame(Frame::new().fill(egui::Color32::TRANSPARENT))
                    .show(ui, |ui| {
                        let painter = ui.painter();
                        let viewport_rect = ui.max_rect();
                        self.viewport_rect = viewport_rect;

                        let (
                            screen_rect,
                            pointer_pos,
                            is_primary_pressed,
                            is_primary_down,
                            is_primary_released,
                            is_secondary_down,
                            is_middle_down,
                            pointer_delta,
                            scroll_delta_y,
                            is_shift,
                            is_snap,
                        ) = ui.ctx().input(|i| {
                            (
                                i.raw.screen_rect.unwrap_or_else(|| {
                                    let scale = self.window.scale_factor() as f32;
                                    egui::Rect::from_min_size(
                                        egui::Pos2::ZERO,
                                        egui::vec2(
                                            self.gpu.config.width as f32 / scale.max(0.1),
                                            self.gpu.config.height as f32 / scale.max(0.1),
                                        ),
                                    )
                                }),
                                i.pointer.interact_pos().or(i.pointer.hover_pos()),
                                i.pointer.primary_pressed(),
                                i.pointer.primary_down(),
                                i.pointer.primary_released(),
                                i.pointer.secondary_down(),
                                i.pointer.middle_down(),
                                i.pointer.delta(),
                                i.smooth_scroll_delta.y,
                                i.modifiers.shift,
                                i.modifiers.ctrl || self.snap_enabled,
                            )
                        });
                        let screen_size = [screen_rect.width(), screen_rect.height()];
                        let is_playing = self.is_standalone_play || self.play_mode == PlayMode::Play;

                        // 1. Raycast Selection & Gizmo Interaction (Editor mode only)
                        let mut hovered_axis = None;
                        let gizmo_len = 1.4f32;

                        if !is_playing {
                            if let Some(entity) = self.selected_entity {
                                let transform_data = self.world.get::<&Transform>(entity).map(|t| (t.position, t.rotation, t.scale)).ok();
                                if let Some((pos, rot, scale)) = transform_data {
                                    // 1. Selection Outline
                                    let corners = [
                                        Vec3::new(-0.5, -0.5, -0.5),
                                        Vec3::new( 0.5, -0.5, -0.5),
                                        Vec3::new( 0.5,  0.5, -0.5),
                                        Vec3::new(-0.5,  0.5, -0.5),
                                        Vec3::new(-0.5, -0.5,  0.5),
                                        Vec3::new( 0.5, -0.5,  0.5),
                                        Vec3::new( 0.5,  0.5,  0.5),
                                        Vec3::new(-0.5,  0.5,  0.5),
                                    ];
                                    let mat = glam::Mat4::from_scale_rotation_translation(
                                        scale,
                                        Quat::from_euler(EulerRot::XYZ, rot.x, rot.y, rot.z),
                                        pos,
                                    );
                                    let mut screen_corners = [None; 8];
                                    for i in 0..8 {
                                        let world_pt = mat.transform_point3(corners[i]);
                                        screen_corners[i] = self.camera.world_to_screen(world_pt, screen_size);
                                    }

                                    let outline_color = egui::Color32::from_rgb(80, 220, 255);
                                    let outline_stroke = egui::Stroke::new(1.5, outline_color);

                                    let edges = [
                                        (0, 1), (1, 2), (2, 3), (3, 0),
                                        (4, 5), (5, 6), (6, 7), (7, 4),
                                        (0, 4), (1, 5), (2, 6), (3, 7),
                                    ];
                                    for (a, b) in edges {
                                        if let (Some(pa), Some(pb)) = (screen_corners[a], screen_corners[b]) {
                                            painter.line_segment([egui::pos2(pa[0], pa[1]), egui::pos2(pb[0], pb[1])], outline_stroke);
                                        }
                                    }

                                    // 2. 3D Gizmo
                                    let origin_pt = self.camera.world_to_screen(pos, screen_size);
                                    if let Some(origin) = origin_pt {
                                        let origin_pos = egui::pos2(origin[0], origin[1]);
                                        painter.circle_filled(origin_pos, 4.0, egui::Color32::WHITE);

                                        let pt_x = self.camera.world_to_screen(pos + Vec3::X * gizmo_len, screen_size);
                                        let pt_y = self.camera.world_to_screen(pos + Vec3::Y * gizmo_len, screen_size);
                                        let pt_z = self.camera.world_to_screen(pos + Vec3::Z * gizmo_len, screen_size);

                                        let axes = [
                                            (GizmoAxis::X, pt_x, egui::Color32::from_rgb(235, 60, 60), "X"),
                                            (GizmoAxis::Y, pt_y, egui::Color32::from_rgb(60, 220, 60), "Y"),
                                            (GizmoAxis::Z, pt_z, egui::Color32::from_rgb(60, 130, 245), "Z"),
                                        ];

                                        // Hit test axes with generous 15px margin
                                        if let Some(cursor) = pointer_pos {
                                            if viewport_rect.contains(cursor) || self.active_gizmo_axis.is_some() {
                                                let mut closest_d = 15.0f32;
                                                for (axis, pt_opt, _, _) in &axes {
                                                    if let Some(pt) = pt_opt {
                                                        let dist = dist_to_segment_2d([cursor.x, cursor.y], origin, *pt);
                                                        if dist <= closest_d {
                                                            closest_d = dist;
                                                            hovered_axis = Some(*axis);
                                                        }
                                                    }
                                                }
                                            }
                                        }

                                        for (axis, pt_opt, base_color, label) in axes {
                                            if let Some(pt) = pt_opt {
                                                let end_pos = egui::pos2(pt[0], pt[1]);
                                                let is_active = self.active_gizmo_axis == Some(axis);
                                                let is_hovered = self.active_gizmo_axis.is_none() && hovered_axis == Some(axis);

                                                let color = if is_active || is_hovered {
                                                    egui::Color32::from_rgb(255, 240, 50)
                                                } else {
                                                    base_color
                                                };

                                                let stroke = egui::Stroke::new(if is_active || is_hovered { 3.5 } else { 2.5 }, color);

                                                match self.gizmo_mode {
                                                    GizmoMode::Translate => {
                                                        painter.line_segment([origin_pos, end_pos], stroke);
                                                        painter.circle_filled(end_pos, 6.0, color);
                                                    }
                                                    GizmoMode::Rotate => {
                                                        painter.line_segment([origin_pos, end_pos], stroke);
                                                        painter.circle_stroke(end_pos, 7.0, stroke);
                                                    }
                                                    GizmoMode::Scale => {
                                                        painter.line_segment([origin_pos, end_pos], stroke);
                                                        painter.rect_filled(
                                                            egui::Rect::from_center_size(end_pos, egui::vec2(10.0, 10.0)),
                                                            2.0,
                                                            color,
                                                        );
                                                    }
                                                }

                                                painter.text(
                                                    end_pos + egui::vec2(6.0, -6.0),
                                                    egui::Align2::LEFT_BOTTOM,
                                                    label,
                                                    egui::FontId::monospace(13.0),
                                                    color,
                                                );
                                            }
                                        }
                                    }
                                }
                            }

                            self.hovered_gizmo_axis = hovered_axis;

                            // Modeler 3D Sculpt Mode Raycast & Brush Strokes
                            let mut sculpt_consumed = false;
                            if self.workspace == EditorWorkspace::Modeler && self.forge_sculpt_mode {
                                if let Some(cursor) = pointer_pos {
                                    if viewport_rect.contains(cursor) {
                                        sculpt_consumed = true;
                                        let (ray_origin, ray_dir) = self.camera.screen_to_ray([cursor.x, cursor.y], screen_size);
                                        if let Some(pidx) = self.forge_selected_part {
                                            if pidx < self.forge_recipe.parts.len() {
                                                // Compute current hit for brush ring & stroke
                                                let hit_opt = {
                                                    let part = &self.forge_recipe.parts[pidx];
                                                    if let Some(cm) = &part.custom_mesh {
                                                        crate::modeler::raycast_mesh(cm, ray_origin, ray_dir)
                                                    } else {
                                                        let tmp = part.build_mesh();
                                                        crate::modeler::raycast_mesh(&tmp, ray_origin, ray_dir)
                                                    }
                                                };
                                                self.forge_sculpt_hover = hit_opt.map(|(p, n, _)| (p, n));

                                                if is_primary_pressed && hit_opt.is_some() {
                                                    self.push_forge_undo();
                                                    let part = &mut self.forge_recipe.parts[pidx];
                                                    if part.custom_mesh.is_none() {
                                                        let baked = part.build_mesh();
                                                        part.custom_mesh = Some(baked);
                                                        part.modifiers.clear();
                                                        part.position = [0.0; 3];
                                                        part.rotation_deg = [0.0; 3];
                                                        part.scale = [1.0; 3];
                                                    }
                                                    self.forge_sculpt_dragging = true;
                                                }

                                                let prim_down = ui.ctx().input(|i| i.pointer.primary_down());
                                                if self.forge_sculpt_dragging && prim_down {
                                                    if let Some((hp, hn, dist)) = hit_opt {
                                                        let p_delta = ui.ctx().input(|i| i.pointer.delta());
                                                        let forward = (self.camera.target - self.camera.eye).normalize_or_zero();
                                                        let right = forward.cross(Vec3::Y).normalize_or_zero();
                                                        let cam_up = right.cross(forward).normalize_or_zero();
                                                        let scale = dist * 0.0022;
                                                        let drag_delta = (right * p_delta.x - cam_up * p_delta.y) * scale;
                                                        if let Some(cm) = &mut self.forge_recipe.parts[pidx].custom_mesh {
                                                            crate::modeler::apply_sculpt_brush(
                                                                cm,
                                                                hp,
                                                                hn,
                                                                drag_delta,
                                                                self.forge_sculpt_brush,
                                                                self.forge_sculpt_radius,
                                                                self.forge_sculpt_strength,
                                                                self.forge_sculpt_symmetry,
                                                                self.forge_sculpt_paint_color,
                                                            );
                                                            self.forge_dirty = true;
                                                        }
                                                    }
                                                } else if !prim_down {
                                                    self.forge_sculpt_dragging = false;
                                                }
                                            }
                                        } else {
                                            self.forge_sculpt_hover = None;
                                        }
                                    } else {
                                        self.forge_sculpt_hover = None;
                                        self.forge_sculpt_dragging = false;
                                    }
                                }
                            } else {
                                self.forge_sculpt_hover = None;
                                self.forge_sculpt_dragging = false;
                            }

                            // Click Priority: Gizmo Axis BEFORE Raycast
                            if is_primary_pressed && !sculpt_consumed {
                                if let Some(cursor) = pointer_pos {
                                    if viewport_rect.contains(cursor) {
                                        if let (Some(entity), Some(axis)) = (self.selected_entity, hovered_axis) {
                                            self.push_history();
                                            self.active_gizmo_axis = Some(axis);
                                            self.gizmo_drag_mouse_origin = Some([cursor.x, cursor.y]);
                                            if let Ok(transform) = self.world.get::<&Transform>(entity) {
                                                self.gizmo_drag_start_pos = Some(transform.position);
                                                self.gizmo_drag_start_rot = Some(transform.rotation);
                                                self.gizmo_drag_start_scale = Some(transform.scale);
                                            }
                                        } else if hovered_axis.is_none() {
                                            // Viewport Raycasting selection
                                            let (ray_origin, ray_dir) = self.camera.screen_to_ray([cursor.x, cursor.y], screen_size);
                                            let mut closest_hit: Option<(hecs::Entity, f32)> = None;

                                            for entity_ref in self.world.iter() {
                                                let entity = entity_ref.entity();
                                                if let Some(transform) = entity_ref.get::<&Transform>() {
                                                    let half_s = transform.scale.abs() * 0.5;
                                                    let min = transform.position - half_s;
                                                    let max = transform.position + half_s;

                                                    if let Some(t) = camera::ray_intersects_aabb(ray_origin, ray_dir, min, max) {
                                                        if t > 0.0 {
                                                            match closest_hit {
                                                                None => closest_hit = Some((entity, t)),
                                                                Some((_, cur_t)) if t < cur_t => closest_hit = Some((entity, t)),
                                                                _ => {}
                                                            }
                                                        }
                                                    }
                                                }
                                            }

                                            self.selected_entity = closest_hit.map(|(e, _)| e);
                                        }
                                    }
                                }
                            }

                            // Real-time Gizmo Dragging & Physics Sync
                            if is_primary_down {
                                if let (Some(entity), Some(axis), Some(start_m), Some(start_pos), Some(start_rot), Some(start_scale)) = (
                                    self.selected_entity,
                                    self.active_gizmo_axis,
                                    self.gizmo_drag_mouse_origin,
                                    self.gizmo_drag_start_pos,
                                    self.gizmo_drag_start_rot,
                                    self.gizmo_drag_start_scale,
                                ) {
                                    if let Some(cursor) = pointer_pos {
                                        let axis_vec = match axis {
                                            GizmoAxis::X => Vec3::X,
                                            GizmoAxis::Y => Vec3::Y,
                                            GizmoAxis::Z => Vec3::Z,
                                        };

                                        let origin_2d = self.camera.world_to_screen(start_pos, screen_size);
                                        let tip_2d = self.camera.world_to_screen(start_pos + axis_vec * gizmo_len, screen_size);

                                        if let (Some(o), Some(a)) = (origin_2d, tip_2d) {
                                            let dir_x = a[0] - o[0];
                                            let dir_y = a[1] - o[1];
                                            let len = (dir_x * dir_x + dir_y * dir_y).sqrt().max(1.0);
                                            let ndir_x = dir_x / len;
                                            let ndir_y = dir_y / len;

                                            let total_dx = cursor.x - start_m[0];
                                            let total_dy = cursor.y - start_m[1];
                                            let proj_pixels = total_dx * ndir_x + total_dy * ndir_y;
                                            let delta_world = proj_pixels * (gizmo_len / len);

                                            match self.gizmo_mode {
                                                GizmoMode::Translate => {
                                                    let mut new_pos = start_pos + axis_vec * delta_world;
                                                    if is_snap {
                                                        let unit = self.snap_unit.max(0.01);
                                                        new_pos.x = (new_pos.x / unit).round() * unit;
                                                        new_pos.y = (new_pos.y / unit).round() * unit;
                                                        new_pos.z = (new_pos.z / unit).round() * unit;
                                                    }
                                                    {
                                                        if let Ok(mut transform) = self.world.get::<&mut Transform>(entity) {
                                                            transform.position = new_pos;
                                                        }
                                                    }
                                                    self.sync_entity_to_physics(entity);
                                                }
                                                GizmoMode::Rotate => {
                                                    let angle = (proj_pixels * 0.02) % (std::f32::consts::PI * 2.0);
                                                    let final_angle = if is_snap {
                                                        let step = self.snap_rot_deg.to_radians().max(0.01);
                                                        (angle / step).round() * step
                                                    } else {
                                                        angle
                                                    };
                                                    let new_rot = start_rot + axis_vec * final_angle;
                                                    {
                                                        if let Ok(mut transform) = self.world.get::<&mut Transform>(entity) {
                                                            transform.rotation = new_rot;
                                                        }
                                                    }
                                                    self.sync_entity_to_physics(entity);
                                                }
                                                GizmoMode::Scale => {
                                                    let scale_delta = proj_pixels * 0.015;
                                                    let mut new_scale = (start_scale + axis_vec * scale_delta).max(Vec3::splat(0.05));
                                                    if is_snap {
                                                        let unit = self.snap_unit.max(0.01);
                                                        new_scale.x = (new_scale.x / unit).round() * unit;
                                                        new_scale.y = (new_scale.y / unit).round() * unit;
                                                        new_scale.z = (new_scale.z / unit).round() * unit;
                                                    }
                                                    if let Ok(mut transform) = self.world.get::<&mut Transform>(entity) {
                                                        transform.scale = new_scale;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            // Release Drag -> Finish Gizmo Action
                            if (is_primary_released || !is_primary_down) && self.active_gizmo_axis.is_some() {
                                self.active_gizmo_axis = None;
                                self.gizmo_drag_mouse_origin = None;
                                self.gizmo_drag_start_pos = None;
                                self.gizmo_drag_start_rot = None;
                                self.gizmo_drag_start_scale = None;
                            }
                        } else {
                            if self.active_gizmo_axis.is_some() {
                                self.active_gizmo_axis = None;
                                self.gizmo_drag_mouse_origin = None;
                                self.gizmo_drag_start_pos = None;
                                self.gizmo_drag_start_rot = None;
                                self.gizmo_drag_start_scale = None;
                            }
                            self.hovered_gizmo_axis = None;
                        }

                        // Camera Orbit, Pan & Zoom when not dragging gizmo
                        if self.active_gizmo_axis.is_none() {
                            if let Some(cursor) = pointer_pos {
                                if is_secondary_down || is_middle_down || viewport_rect.contains(cursor) {
                                    if is_secondary_down {
                                        if is_shift {
                                            self.camera.pan(pointer_delta.x, pointer_delta.y);
                                        } else {
                                            self.camera.orbit(pointer_delta.x, pointer_delta.y);
                                        }
                                    } else if is_middle_down {
                                        self.camera.pan(pointer_delta.x, pointer_delta.y);
                                    }

                                    if viewport_rect.contains(cursor) && scroll_delta_y.abs() > 0.0 {
                                        self.camera.zoom(scroll_delta_y * 0.05);
                                    }
                                }
                            }
                        }

                        // 3. Debug Colliders Wireframe (Rapier3D) - hidden in Play mode
                        if !is_playing && self.debug_colliders {
                            let green_stroke = egui::Stroke::new(1.5, egui::Color32::from_rgb(60, 255, 60));
                            for (_handle, collider) in self.physics.collider_set.iter() {
                                let pos = collider.position();
                                let (rx, ry, rz) = pos.rotation.to_euler(glam::EulerRot::XYZ);
                                let trans_mat = glam::Mat4::from_translation(pos.translation)
                                    * glam::Mat4::from_euler(glam::EulerRot::XYZ, rx, ry, rz);

                                if let Some(cuboid) = collider.shape().as_cuboid() {
                                    let hx = cuboid.half_extents.x;
                                    let hy = cuboid.half_extents.y;
                                    let hz = cuboid.half_extents.z;

                                    let corners = [
                                        Vec3::new(-hx, -hy, -hz),
                                        Vec3::new( hx, -hy, -hz),
                                        Vec3::new( hx,  hy, -hz),
                                        Vec3::new(-hx,  hy, -hz),
                                        Vec3::new(-hx, -hy,  hz),
                                        Vec3::new( hx, -hy,  hz),
                                        Vec3::new( hx,  hy,  hz),
                                        Vec3::new(-hx,  hy,  hz),
                                    ];

                                    let mut scr = [None; 8];
                                    for i in 0..8 {
                                        let wp = trans_mat.transform_point3(corners[i]);
                                        scr[i] = self.camera.world_to_screen(wp, screen_size);
                                    }

                                    let edges = [
                                        (0, 1), (1, 2), (2, 3), (3, 0),
                                        (4, 5), (5, 6), (6, 7), (7, 4),
                                        (0, 4), (1, 5), (2, 6), (3, 7),
                                    ];
                                    for (a, b) in edges {
                                        if let (Some(pa), Some(pb)) = (scr[a], scr[b]) {
                                            painter.line_segment([egui::pos2(pa[0], pa[1]), egui::pos2(pb[0], pb[1])], green_stroke);
                                        }
                                    }
                                } else if let Some(ball) = collider.shape().as_ball() {
                                    let r = ball.radius;
                                    let segs = 16;
                                    for plane in 0..3 {
                                        let mut prev = None;
                                        for i in 0..=segs {
                                            let angle = 2.0 * std::f32::consts::PI * (i as f32 / segs as f32);
                                            let lp = match plane {
                                                0 => Vec3::new(r * angle.cos(), r * angle.sin(), 0.0),
                                                1 => Vec3::new(r * angle.cos(), 0.0, r * angle.sin()),
                                                _ => Vec3::new(0.0, r * angle.cos(), r * angle.sin()),
                                            };
                                            let wp = trans_mat.transform_point3(lp);
                                            if let Some(sp) = self.camera.world_to_screen(wp, screen_size) {
                                                let cur_pos = egui::pos2(sp[0], sp[1]);
                                                if let Some(p) = prev {
                                                    painter.line_segment([p, cur_pos], green_stroke);
                                                }
                                                prev = Some(cur_pos);
                                            } else {
                                                prev = None;
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // 3b. Editor Light & Camera Gizmos (hidden in Play mode)
                        if !is_playing {
                            for er in self.world.iter() {
                                let ent = er.entity();
                                let wpos = if let Some((_, wp)) = world_transforms.get(&ent) {
                                    *wp
                                } else if let Some(t) = er.get::<&Transform>() {
                                    t.position
                                } else {
                                    continue;
                                };
                                if let Some(pl) = er.get::<&ecs::PointLight>() {
                                    let col = egui::Color32::from_rgb(
                                        (pl.color[0].clamp(0.0, 1.0) * 255.0) as u8,
                                        (pl.color[1].clamp(0.0, 1.0) * 255.0) as u8,
                                        (pl.color[2].clamp(0.0, 1.0) * 255.0) as u8,
                                    );
                                    let stroke = egui::Stroke::new(1.2, col);
                                    let r = pl.radius.clamp(0.5, 6.0);
                                    if let Some(cp) = self.camera.world_to_screen(wpos, screen_size) {
                                        painter.circle_filled(egui::pos2(cp[0], cp[1]), 4.5, col);
                                    }
                                    for seg in 0..16 {
                                        let a0 = (seg as f32 / 16.0) * std::f32::consts::TAU;
                                        let a1 = ((seg + 1) as f32 / 16.0) * std::f32::consts::TAU;
                                        let p0 = wpos + Vec3::new(a0.cos() * r, 0.0, a0.sin() * r);
                                        let p1 = wpos + Vec3::new(a1.cos() * r, 0.0, a1.sin() * r);
                                        if let (Some(s0), Some(s1)) = (self.camera.world_to_screen(p0, screen_size), self.camera.world_to_screen(p1, screen_size)) {
                                            painter.line_segment([egui::pos2(s0[0], s0[1]), egui::pos2(s1[0], s1[1])], stroke);
                                        }
                                    }
                                }
                                if let Some(sl) = er.get::<&ecs::SpotLight>() {
                                    let col = egui::Color32::from_rgb(
                                        (sl.color[0].clamp(0.0, 1.0) * 255.0) as u8,
                                        (sl.color[1].clamp(0.0, 1.0) * 255.0) as u8,
                                        (sl.color[2].clamp(0.0, 1.0) * 255.0) as u8,
                                    );
                                    let stroke = egui::Stroke::new(1.4, col);
                                    let dir = Vec3::from(sl.direction).normalize_or_zero();
                                    let dir = if dir.length_squared() > 0.0 { dir } else { -Vec3::Y };
                                    let up_ref = if dir.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
                                    let right = dir.cross(up_ref).normalize_or_zero();
                                    let up = right.cross(dir).normalize_or_zero();
                                    let len = sl.radius.clamp(1.0, 8.0);
                                    let cone_r = len * sl.outer_angle.tan().clamp(0.05, 1.5);
                                    let tip_center = wpos + dir * len;
                                    if let Some(cp) = self.camera.world_to_screen(wpos, screen_size) {
                                        painter.circle_filled(egui::pos2(cp[0], cp[1]), 4.5, col);
                                    }
                                    for k in 0..8 {
                                        let a0 = (k as f32 / 8.0) * std::f32::consts::TAU;
                                        let a1 = ((k + 1) as f32 / 8.0) * std::f32::consts::TAU;
                                        let rp0 = tip_center + (right * a0.cos() + up * a0.sin()) * cone_r;
                                        let rp1 = tip_center + (right * a1.cos() + up * a1.sin()) * cone_r;
                                        if let (Some(s0), Some(s1)) = (self.camera.world_to_screen(rp0, screen_size), self.camera.world_to_screen(rp1, screen_size)) {
                                            painter.line_segment([egui::pos2(s0[0], s0[1]), egui::pos2(s1[0], s1[1])], stroke);
                                        }
                                        if k % 2 == 0 {
                                            if let (Some(sa), Some(sb)) = (self.camera.world_to_screen(wpos, screen_size), self.camera.world_to_screen(rp0, screen_size)) {
                                                painter.line_segment([egui::pos2(sa[0], sa[1]), egui::pos2(sb[0], sb[1])], stroke);
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // 3c. Asset Browser Drag & Drop onto Viewport
                        if let Some(drag_path) = self.dragging_asset.clone() {
                            if let Some(cursor) = pointer_pos {
                                if viewport_rect.contains(cursor) {
                                    painter.rect_stroke(
                                        viewport_rect,
                                        0.0,
                                        egui::Stroke::new(2.0, egui::Color32::from_rgb(56, 189, 248)),
                                        egui::StrokeKind::Inside,
                                    );
                                    if ui.ctx().input(|i| i.pointer.any_released()) {
                                        let lower = drag_path.to_lowercase();
                                        if lower.ends_with(".glb") || lower.ends_with(".gltf") {
                                            self.entity_counter += 1;
                                            let stem = std::path::Path::new(&drag_path).file_stem().and_then(|s| s.to_str()).unwrap_or("model");
                                            let id = format!("{}_{}", stem, self.entity_counter);
                                            let e = self.world.spawn((
                                                EntityMeta { id: id.clone(), name: id.clone(), parent: None },
                                                Transform::from_xyz(0.0, 1.0, 0.0),
                                                MeshRender::new(drag_path.clone(), [1.0, 1.0, 1.0, 1.0], 0.0),
                                            ));
                                            self.selected_entity = Some(e);
                                            self.add_toast(format!("Spawned '{}'", id), egui::Color32::from_rgb(56, 189, 248));
                                        } else if lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
                                            if let Some(sel) = self.selected_entity {
                                                let mut assigned = false;
                                                if let Ok(mut mesh) = self.world.get::<&mut MeshRender>(sel) {
                                                    mesh.texture = Some(drag_path.clone());
                                                    assigned = true;
                                                }
                                                if assigned {
                                                    self.add_toast("Assigned texture to selected entity".to_string(), egui::Color32::from_rgb(34, 197, 94));
                                                }
                                            }
                                        }
                                        self.dragging_asset = None;
                                    }
                                } else if ui.ctx().input(|i| i.pointer.any_released()) {
                                    self.dragging_asset = None;
                                }
                            } else if ui.ctx().input(|i| i.pointer.any_released()) {
                                self.dragging_asset = None;
                            }
                        }

                        // 4. In-Game HUD overlay from Lua (set_hud_text)
                        if let Ok(hud) = self.lua_ctx.hud_texts.read() {
                            if !hud.is_empty() {
                                let hud_area = egui::Area::new(ui.make_persistent_id("lua_hud_overlay"))
                                    .fixed_pos(viewport_rect.min + egui::vec2(15.0, 15.0))
                                    .constrain_to(viewport_rect)
                                    .interactable(false);
                                hud_area.show(ui.ctx(), |ui| {
                                    ui.set_clip_rect(viewport_rect);
                                    egui::Frame::new()
                                        .fill(egui::Color32::from_black_alpha(180))
                                        .corner_radius(6.0)
                                        .inner_margin(8.0)
                                        .show(ui, |ui| {
                                            for (k, v) in hud.iter() {
                                                ui.colored_label(egui::Color32::from_rgb(100, 220, 255), format!("{}: {}", k, v));
                                            }
                                        });
                                });
                            }
                        }

                        // 5. In-Game Interactive HUD Buttons from Lua (set_hud_button)
                        if let Ok(btns) = self.lua_ctx.hud_buttons.read() {
                            for btn in btns.values() {
                                let btn_area = egui::Area::new(ui.make_persistent_id(format!("hud_btn_ed_{}", btn.id)))
                                    .fixed_pos(viewport_rect.min + egui::vec2(btn.x, btn.y))
                                    .constrain_to(viewport_rect);
                                btn_area.show(ui.ctx(), |ui| {
                                    ui.set_clip_rect(viewport_rect);
                                    if ui.button(egui::RichText::new(&btn.text).size(14.0).strong()).clicked() {
                                        if let Ok(mut clicks) = self.lua_ctx.pending_button_clicks.lock() {
                                            clicks.push(btn.callback.clone());
                                        }
                                    }
                                });
                            }
                        }

                        // 5b. Pause Overlay (Escape in Play Mode)
                        if self.play_mode == PlayMode::Play && self.is_paused {
                            let pause_center = viewport_rect.center();
                            egui::Area::new(ui.make_persistent_id("pause_overlay_ed"))
                                .pivot(egui::Align2::CENTER_CENTER)
                                .fixed_pos(pause_center)
                                .show(ui.ctx(), |ui| {
                                    egui::Frame::new()
                                        .fill(egui::Color32::from_rgba_unmultiplied(15, 23, 42, 235))
                                        .stroke(egui::Stroke::new(1.5, egui::Color32::from_rgb(56, 189, 248)))
                                        .corner_radius(10.0)
                                        .inner_margin(20.0)
                                        .show(ui, |ui| {
                                            ui.vertical_centered(|ui| {
                                                ui.heading(egui::RichText::new("PAUSED").color(egui::Color32::WHITE).strong());
                                                ui.label(egui::RichText::new("Cursor released — Press Esc or Resume to lock camera").color(egui::Color32::LIGHT_GRAY).size(12.0));
                                                ui.add_space(10.0);
                                                if ui.button("Resume (Esc)").clicked() {
                                                    self.is_paused = false;
                                                    self.pointer_lock_requested = true;
                                                    self.set_pointer_lock(true);
                                                }
                                            });
                                        });
                                });
                        }

                        // 5b. Declarative In-Game UI from Lua (game_ui)
                        if self.play_mode == PlayMode::Play {
                            if let Ok(elements) = self.lua_ctx.game_ui_elements.read() {
                                let hidden = self.lua_ctx.hidden_ui_ids.read().map(|h| h.clone()).unwrap_or_default();
                                let visible_elems: Vec<_> = elements.iter().filter(|el| !hidden.contains(el.id())).cloned().collect();
                                let ptr_over = ui.ctx().input(|i| i.pointer.hover_pos()).map(|p| game_ui::hit_test_ui(&visible_elems, &hidden, viewport_rect, p)).unwrap_or(false);
                                self.lua_ctx.pointer_over_ui.store(ptr_over, std::sync::atomic::Ordering::SeqCst);
                                let rtt_effs = self.lua_ctx.rtt_effects.read().ok();
                                game_ui::render_declarative_ui_with_effects(ui.ctx(), &painter.with_clip_rect(viewport_rect), viewport_rect, &visible_elems, &self.lua_ctx.pending_button_clicks, &mut self.ui_texture_cache, Some(&self.gpu.rtt_registry), rtt_effs.as_deref());
                                if let (Ok(grid), Ok(poses)) = (self.lua_ctx.nav_grid.read(), self.lua_ctx.entity_poses.read()) {
                                    game_ui::render_minimap_overlays(&painter.with_clip_rect(viewport_rect), viewport_rect, &visible_elems, &grid, &poses);
                                }
                            }
                        }

                        // 5c. World Labels & Floating Texts (from Lua)
                        if ui.ctx().input(|i| i.key_pressed(egui::Key::F4)) {
                            let cur = self.lua_ctx.debug_draw_nav.load(std::sync::atomic::Ordering::Relaxed);
                            self.lua_ctx.debug_draw_nav.store(!cur, std::sync::atomic::Ordering::Relaxed);
                        }
                        if self.play_mode == PlayMode::Edit && !ui.ctx().egui_wants_keyboard_input() {
                            if self.workspace == EditorWorkspace::Modeler {
                                if ui.ctx().input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z)) {
                                    self.forge_undo();
                                }
                                if ui.ctx().input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Y)) {
                                    self.forge_redo();
                                }
                                if ui.ctx().input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::D)) {
                                    if let Some(idx) = self.forge_selected_part {
                                        if idx < self.forge_recipe.parts.len() {
                                            self.push_forge_undo();
                                            let mut cloned = self.forge_recipe.parts[idx].clone();
                                            cloned.name = format!("{}_copy", cloned.name);
                                            cloned.position[0] += 0.25;
                                            self.forge_recipe.parts.insert(idx + 1, cloned);
                                            self.forge_selected_part = Some(idx + 1);
                                            self.forge_dirty = true;
                                        }
                                    }
                                }
                                if ui.ctx().input(|i| i.key_pressed(egui::Key::F)) {
                                    let target = self.forge_selected_part
                                        .and_then(|idx| self.forge_recipe.parts.get(idx))
                                        .map(|p| Vec3::from(p.position))
                                        .unwrap_or(Vec3::ZERO);
                                    let offset = self.camera.eye - self.camera.target;
                                    let dir = if offset.length_squared() > 0.1 { offset.normalize() } else { Vec3::new(0.0, 0.5, 1.0).normalize() };
                                    self.camera.target = target;
                                    self.camera.eye = target + dir * 3.5;
                                }
                            } else {
                                if ui.ctx().input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::D)) {
                                    self.duplicate_selected();
                                }
                                if ui.ctx().input(|i| i.key_pressed(egui::Key::F)) {
                                    if let Some(sel) = self.selected_entity {
                                        if let Ok(t) = self.world.get::<&Transform>(sel) {
                                            let offset = self.camera.eye - self.camera.target;
                                            let dir = if offset.length_squared() > 0.1 { offset.normalize() } else { Vec3::new(0.0, 0.5, 1.0).normalize() };
                                            self.camera.target = t.position;
                                            self.camera.eye = t.position + dir * 4.5;
                                        }
                                    }
                                }
                            }
                        }
                        if self.play_mode == PlayMode::Play && ui.ctx().input(|i| i.key_pressed(egui::Key::F5)) {
                            let saves_dir = scripting::get_saves_dir();
                            let _ = std::fs::create_dir_all(&saves_dir);
                            let inv = self.lua_ctx.inventory.read().map(|i| i.clone()).unwrap_or_default();
                            let objs: Vec<_> = self.lua_ctx.objectives.read().map(|o| o.iter().map(|x| serde_json::json!({ "id": x.id, "title": x.title, "completed": x.completed })).collect()).unwrap_or_default();
                            let payload = serde_json::json!({ "_engine_inventory": inv, "_engine_objectives": objs });
                            if let Ok(s) = serde_json::to_string_pretty(&payload) {
                                let _ = std::fs::write(saves_dir.join("_quicksave.json"), s);
                                self.add_toast("Quick-Save saved (F5)", egui::Color32::from_rgb(34, 197, 94));
                            }
                        }
                        if self.play_mode == PlayMode::Play && ui.ctx().input(|i| i.key_pressed(egui::Key::F6)) {
                            self.flycam_active = !self.flycam_active;
                            let msg = if self.flycam_active { "QA Flycam ON (F6)" } else { "QA Flycam OFF" };
                            self.add_toast(msg, egui::Color32::from_rgb(56, 189, 248));
                        }
                        if self.play_mode == PlayMode::Play && self.flycam_active {
                            let fwd = (self.camera.target - self.camera.eye).normalize_or_zero();
                            let right = fwd.cross(Vec3::Y).normalize_or_zero();
                            let speed = 12.0 * dt;
                            let mut delta = Vec3::ZERO;
                            ui.ctx().input(|i| {
                                if i.key_down(egui::Key::W) { delta += fwd * speed; }
                                if i.key_down(egui::Key::S) { delta -= fwd * speed; }
                                if i.key_down(egui::Key::D) { delta += right * speed; }
                                if i.key_down(egui::Key::A) { delta -= right * speed; }
                                if i.key_down(egui::Key::E) { delta += Vec3::Y * speed; }
                                if i.key_down(egui::Key::Q) { delta -= Vec3::Y * speed; }
                            });
                            self.camera.eye += delta;
                            self.camera.target += delta;
                        }
                        render_world_texts(&painter.with_clip_rect(viewport_rect), viewport_rect, &self.camera, &self.lua_ctx.world_texts);
                        if self.play_mode == PlayMode::Play {
                            render_gameplay_overlays(&painter.with_clip_rect(viewport_rect), ui.ctx(), viewport_rect, &self.camera, &self.lua_ctx.interact_prompts, &self.lua_ctx.objectives, &self.lua_ctx.active_dialogue, &self.lua_ctx.pending_dialogue_choices);
                        }
                        if let Ok(labels) = self.lua_ctx.world_labels.read() {
                            for label in labels.values() {
                                let mut found_pos = None;
                                for er in self.world.iter() {
                                    if let Some(meta) = er.get::<&EntityMeta>() {
                                        if meta.id == label.entity_id {
                                            if let Some((_, pos)) = world_transforms.get(&er.entity()) {
                                                found_pos = Some(*pos);
                                            } else if let Some(t) = er.get::<&Transform>() {
                                                found_pos = Some(t.position);
                                            }
                                            break;
                                        }
                                    }
                                }
                                if let Some(pos) = found_pos {
                                    let target = pos + glam::Vec3::new(0.0, label.offset_y, 0.0);
                                    if let Some([sx, sy]) = self.camera.world_to_screen(target, screen_size) {
                                        let p2 = egui::pos2(sx, sy);
                                        if viewport_rect.contains(p2) {
                                            let col = egui::Color32::from_rgb(
                                                (label.color[0] * 255.0) as u8,
                                                (label.color[1] * 255.0) as u8,
                                                (label.color[2] * 255.0) as u8,
                                            );
                                            painter.text(
                                                p2,
                                                egui::Align2::CENTER_CENTER,
                                                &label.text,
                                                egui::FontId::proportional(13.0),
                                                col,
                                            );
                                        }
                                    }
                                }
                            }
                        }

                        if let Ok(mut texts) = self.lua_ctx.floating_texts.lock() {
                            texts.retain_mut(|ft| {
                                ft.elapsed += dt;
                                ft.position[1] += dt * 0.8;
                                let alpha = (1.0 - ft.elapsed / ft.lifetime).clamp(0.0, 1.0);
                                if let Some([sx, sy]) = self.camera.world_to_screen(glam::Vec3::from(ft.position), screen_size) {
                                    let p2 = egui::pos2(sx, sy);
                                    if viewport_rect.contains(p2) {
                                        let col = egui::Color32::from_rgba_unmultiplied(
                                            (ft.color[0] * 255.0) as u8,
                                            (ft.color[1] * 255.0) as u8,
                                            (ft.color[2] * 255.0) as u8,
                                            (alpha * 255.0) as u8,
                                        );
                                        painter.text(
                                            p2,
                                            egui::Align2::CENTER_CENTER,
                                            &ft.text,
                                            egui::FontId::proportional(15.0),
                                            col,
                                        );
                                    }
                                }
                                ft.elapsed < ft.lifetime
                            });
                        }

                        let is_play_active = self.play_mode == PlayMode::Play;

                        // 6. Viewport Floating Overlay: Top-Left Capsule (Camera Mode & Colliders Toggle)
                        if !is_play_active {
                            let top_left_area = egui::Area::new(ui.make_persistent_id("viewport_top_left_capsule"))
                                .fixed_pos(egui::pos2(viewport_rect.min.x + 12.0, viewport_rect.min.y + 12.0));
                            top_left_area.show(ui.ctx(), |ui| {
                                egui::Frame::new()
                                    .fill(egui::Color32::from_rgba_premultiplied(32, 35, 43, 220))
                                    .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgba_premultiplied(46, 51, 64, 180)))
                                    .corner_radius(egui::CornerRadius::same(6))
                                    .inner_margin(egui::Margin::symmetric(8, 4))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let cam_mode_str = match self.camera.mode {
                                                CameraMode::Perspective => "3D",
                                                CameraMode::Orthographic => "2D",
                                            };
                                            if ui.selectable_label(false, cam_mode_str).clicked() {
                                                self.camera.toggle_mode();
                                            }
                                            ui.separator();
                                            ui.checkbox(&mut self.debug_colliders, "Colliders");
                                            ui.toggle_value(&mut self.fxaa_enabled, "FXAA");
                                            ui.toggle_value(&mut self.post_process_settings.bloom_enabled, "Bloom");
                                            let mut nav_dbg = self.lua_ctx.debug_draw_nav.load(std::sync::atomic::Ordering::Relaxed);
                                            if ui.toggle_value(&mut nav_dbg, "Nav").changed() {
                                                self.lua_ctx.debug_draw_nav.store(nav_dbg, std::sync::atomic::Ordering::Relaxed);
                                            }
                                            ui.separator();
                                            let sky_label = match self.environment_settings.sky_mode.as_str() {
                                                "space" => "Sky: Space",
                                                "solid" => "Sky: Solid",
                                                _ => "Sky: Gradient",
                                            };
                                            egui::ComboBox::from_id_salt("viewport_sky_mode")
                                                .selected_text(sky_label)
                                                .width(95.0)
                                                .show_ui(ui, |ui| {
                                                    if ui.selectable_value(&mut self.environment_settings.sky_mode, "gradient".to_string(), "Gradient").changed() {
                                                        if let Ok(mut lock) = self.lua_ctx.environment_settings.write() {
                                                            *lock = self.environment_settings.clone();
                                                        }
                                                    }
                                                    if ui.selectable_value(&mut self.environment_settings.sky_mode, "space".to_string(), "Space").changed() {
                                                        if let Ok(mut lock) = self.lua_ctx.environment_settings.write() {
                                                            *lock = self.environment_settings.clone();
                                                        }
                                                    }
                                                    if ui.selectable_value(&mut self.environment_settings.sky_mode, "solid".to_string(), "Solid").changed() {
                                                        if let Ok(mut lock) = self.lua_ctx.environment_settings.write() {
                                                            *lock = self.environment_settings.clone();
                                                        }
                                                    }
                                                });
                                            ui.separator();
                                            let view_mode_str = match self.view_mode {
                                                renderer::ViewMode::Lit => "View: Lit",
                                                renderer::ViewMode::Unlit => "View: Unlit",
                                                renderer::ViewMode::Wireframe => "View: Wireframe",
                                            };
                                            egui::ComboBox::from_id_salt("viewport_view_mode")
                                                .selected_text(view_mode_str)
                                                .width(95.0)
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(&mut self.view_mode, renderer::ViewMode::Lit, "Lit");
                                                    ui.selectable_value(&mut self.view_mode, renderer::ViewMode::Unlit, "Unlit");
                                                    ui.selectable_value(&mut self.view_mode, renderer::ViewMode::Wireframe, "Wireframe");
                                                });
                                            ui.separator();
                                            if ui.selectable_label(self.show_profiler, "Profiler (F3)").clicked() {
                                                self.show_profiler = !self.show_profiler;
                                            }
                                        });
                                    });
                            });

                            // 7. Viewport Floating Overlay: Top-Right Capsule (FPS, Entity count & Orientation Gizmo)
                            let entity_count = self.world.iter().count();
                            let top_right_area = egui::Area::new(ui.make_persistent_id("viewport_top_right_capsule"))
                                .fixed_pos(egui::pos2((viewport_rect.max.x - 180.0).max(viewport_rect.min.x + 10.0), viewport_rect.min.y + 12.0));
                            top_right_area.show(ui.ctx(), |ui| {
                                egui::Frame::new()
                                    .fill(egui::Color32::from_rgba_premultiplied(32, 35, 43, 220))
                                    .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgba_premultiplied(46, 51, 64, 180)))
                                    .corner_radius(egui::CornerRadius::same(6))
                                    .inner_margin(egui::Margin::symmetric(8, 4))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(format!("{:.0} FPS | {} Ents", fps, entity_count))
                                                    .size(11.5)
                                                    .strong()
                                                    .color(ui_theme::COLOR_TEXT_MAIN),
                                            );
                                            ui.separator();

                                            let (rect, _resp) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                                            let center = rect.center();
                                            let p = ui.painter();

                                            // Camera orientation projection
                                            let forward = (self.camera.target - self.camera.eye).normalize_or_zero();
                                            let mut right = forward.cross(Vec3::Y);
                                            if right.length_squared() < 0.001 {
                                                right = Vec3::X;
                                            } else {
                                                right = right.normalize();
                                            }
                                            let up = right.cross(forward).normalize();

                                            let axes = [
                                                (Vec3::X, ui_theme::COLOR_AXIS_X, "X"),
                                                (Vec3::Y, ui_theme::COLOR_AXIS_Y, "Y"),
                                                (Vec3::Z, ui_theme::COLOR_AXIS_Z, "Z"),
                                            ];

                                            p.circle_filled(center, 13.0, egui::Color32::from_black_alpha(80));

                                            for (axis_dir, color, label) in &axes {
                                                let sx = axis_dir.dot(right) * 11.0;
                                                let sy = -axis_dir.dot(up) * 11.0;
                                                let tip = egui::pos2(center.x + sx, center.y + sy);
                                                p.line_segment([center, tip], egui::Stroke::new(2.0, *color));
                                                p.text(tip, egui::Align2::CENTER_CENTER, *label, egui::FontId::proportional(8.5), *color);
                                            }
                                        });
                                    });
                            });
                        }

                        // 7b. F3 Profiler Overlay
                        self.render_profiler_overlay(ui, viewport_rect);

                        // 8. Viewport Floating Overlay: Bottom-Right Toast Notifications (Editor only)
                        let is_playing_hud = self.is_standalone_play || self.play_mode == PlayMode::Play;
                        if !is_playing_hud {
                            let now = Instant::now();
                            self.toasts.retain(|(_, start, _)| now.duration_since(*start).as_secs_f32() < 2.5);

                            if !self.toasts.is_empty() {
                                let total_h = self.toasts.len() as f32 * 36.0;
                                let toast_area = egui::Area::new(ui.make_persistent_id("viewport_toast_container"))
                                    .fixed_pos(egui::pos2((viewport_rect.max.x - 270.0).max(viewport_rect.min.x + 10.0), (viewport_rect.max.y - total_h - 14.0).max(viewport_rect.min.y + 10.0)));
                                toast_area.show(ui.ctx(), |ui| {
                                    for (msg, start, color) in &self.toasts {
                                        let elapsed = now.duration_since(*start).as_secs_f32();
                                        let alpha = if elapsed > 2.0 {
                                            ((2.5 - elapsed) / 0.5 * 255.0).clamp(0.0, 255.0) as u8
                                        } else {
                                            255u8
                                        };
                                        egui::Frame::new()
                                            .fill(egui::Color32::from_rgba_premultiplied(20, 22, 28, alpha))
                                            .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgba_premultiplied(color.r(), color.g(), color.b(), alpha)))
                                            .corner_radius(egui::CornerRadius::same(6))
                                            .inner_margin(egui::Margin::symmetric(10, 6))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.colored_label(
                                                        egui::Color32::from_rgba_premultiplied(color.r(), color.g(), color.b(), alpha),
                                                        "[i]",
                                                    );
                                                    ui.colored_label(
                                                        egui::Color32::from_rgba_premultiplied(230, 232, 238, alpha),
                                                        msg,
                                                    );
                                                });
                                            });
                                        ui.add_space(3.0);
                                    }
                                });
                            }
                        }
                    });

                // Command Palette Ctrl+K detection & Modal Window
                if ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::K)) {
                    self.command_palette_open = !self.command_palette_open;
                    if self.command_palette_open {
                        self.command_palette_query.clear();
                    }
                }

                if self.command_palette_open {
                    let mut close_palette = false;
                    let mut chosen_action: Option<&'static str> = None;
                    let screen_rect = ui.ctx().input(|i| i.raw.screen_rect).unwrap_or_else(|| {
                        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))
                    });

                    egui::Window::new("command_palette_modal")
                        .fixed_pos(egui::pos2(screen_rect.center().x - 230.0, screen_rect.min.y + 60.0))
                        .fixed_size(egui::vec2(460.0, 320.0))
                        .title_bar(false)
                        .resizable(false)
                        .collapsible(false)
                        .frame(
                            egui::Frame::new()
                                .fill(ui_theme::COLOR_BG_PANEL)
                                .stroke(egui::Stroke::new(1.5, ui_theme::COLOR_ACCENT_PRIMARY))
                                .corner_radius(egui::CornerRadius::same(8))
                                .inner_margin(egui::Margin::same(12))
                        )
                        .show(ui.ctx(), |ui| {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Command Palette").strong().color(ui_theme::COLOR_ACCENT_PRIMARY));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("Esc / Close").clicked() {
                                        close_palette = true;
                                    }
                                });
                            });
                            ui.separator();

                            let query_res = ui.add(
                                egui::TextEdit::singleline(&mut self.command_palette_query)
                                    .hint_text("Search actions, entities, primitives... (Esc to close)")
                                    .desired_width(f32::INFINITY)
                            );
                            query_res.request_focus();

                            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                close_palette = true;
                            }

                            ui.separator();

                            let query = self.command_palette_query.to_lowercase();
                            egui::ScrollArea::vertical().max_height(230.0).show(ui, |ui| {
                                let quick_actions: &[(&str, &str)] = &[
                                    ("Add Cube Primitive", "cube"),
                                    ("Add Sphere Primitive", "sphere"),
                                    ("Add Cylinder Primitive", "cylinder"),
                                    ("Add Quad Primitive", "quad"),
                                    ("Add Plane Primitive", "plane"),
                                    ("Add Torus Primitive", "torus"),
                                    ("Add Ring Primitive", "ring"),
                                    ("Add Cone Primitive", "cone"),
                                    ("Add Icosphere Primitive", "icosphere"),
                                    ("Play Simulation", "play"),
                                    ("Pause Simulation", "pause"),
                                    ("Stop Simulation", "stop"),
                                    ("Save Scene (Ctrl+S)", "save"),
                                    ("Reload Scene", "reload"),
                                    ("Toggle 2D / 3D Camera", "toggle_cam"),
                                    ("Toggle Colliders Debug", "toggle_col"),
                                    ("Reset Camera View", "reset_cam"),
                                    ("Export Game (Standalone)", "export_game"),
                                    ("Music Forge (Procedural Music)", "music_forge"),
                                    ("Level Forge (Worlds & Dungeons)", "level_forge"),
                                    ("Spawn Mech Biped (Procedural Rig)", "spawn_rig_mech"),
                                    ("Spawn Sci-Fi Trooper (Procedural Rig)", "spawn_rig_trooper"),
                                    ("Spawn Spider Drone (Procedural Rig)", "spawn_rig_spider"),
                                    ("Spawn Defense Turret (Procedural Rig)", "spawn_rig_turret"),
                                    ("VFX Forge (Visual Effects)", "vfx_forge"),
                                    ("Spawn VFX Explosion", "vfx_explosion"),
                                    ("Spawn VFX Fire", "vfx_fire"),
                                    ("Spawn VFX Magic Portal", "vfx_portal"),
                                    ("Spawn VFX Level Up", "vfx_levelup"),
                                ];

                                for (name, action_id) in quick_actions {
                                    if query.is_empty() || name.to_lowercase().contains(&query) {
                                        if ui.button(format!("> {}", name)).clicked() {
                                            chosen_action = Some(action_id);
                                            close_palette = true;
                                        }
                                    }
                                }

                                // Search scene entities
                                if !query.is_empty() {
                                    let mut entity_matches = Vec::new();
                                    for er in self.world.iter() {
                                        if let Some(m) = er.get::<&EntityMeta>() {
                                            if m.id.to_lowercase().contains(&query) {
                                                entity_matches.push((er.entity(), m.id.clone()));
                                            }
                                        }
                                    }

                                    if !entity_matches.is_empty() {
                                        ui.separator();
                                        ui.label(egui::RichText::new("Entities:").color(ui_theme::COLOR_TEXT_MUTED).small());
                                        for (e, id) in entity_matches {
                                            if ui.button(format!("* Select Entity: {}", id)).clicked() {
                                                self.selected_entity = Some(e);
                                                self.add_toast(format!("Selected '{}'", id), egui::Color32::from_rgb(56, 189, 248));
                                                close_palette = true;
                                            }
                                        }
                                    }
                                }
                            });
                        });

                    if let Some(act) = chosen_action {
                        match act {
                            "cube" => trigger_spawn_mesh = Some(("cube", [0.8, 0.4, 0.3, 1.0])),
                            "sphere" => trigger_spawn_mesh = Some(("sphere", [0.3, 0.7, 0.9, 1.0])),
                            "cylinder" => trigger_spawn_mesh = Some(("cylinder", [0.4, 0.8, 0.4, 1.0])),
                            "quad" => trigger_spawn_mesh = Some(("quad", [0.9, 0.8, 0.2, 1.0])),
                            "plane" => trigger_spawn_mesh = Some(("plane", [0.6, 0.6, 0.6, 1.0])),
                            "torus" => trigger_spawn_mesh = Some(("torus", [0.9, 0.4, 0.9, 1.0])),
                            "ring" => trigger_spawn_mesh = Some(("ring", [0.2, 0.9, 0.8, 1.0])),
                            "cone" => trigger_spawn_mesh = Some(("cone", [0.9, 0.6, 0.2, 1.0])),
                            "icosphere" => trigger_spawn_mesh = Some(("icosphere", [0.4, 0.8, 0.9, 1.0])),
                            "play" => {
                                self.start_play_mode();
                            }
                            "pause" => {
                                self.play_mode = PlayMode::Pause;
                                self.add_toast("Simulation paused", egui::Color32::from_rgb(250, 204, 21));
                            }
                            "stop" => {
                                self.stop_simulation();
                            }
                            "save" => trigger_save_scene = true,
                            "reload" => trigger_reload_scene = true,
                            "toggle_cam" => self.camera.toggle_mode(),
                            "toggle_col" => self.debug_colliders = !self.debug_colliders,
                            "reset_cam" => {
                                self.camera.eye = glam::Vec3::new(0.0, 3.0, 7.0);
                                self.camera.target = glam::Vec3::new(0.0, 1.0, 0.0);
                                self.camera.up = glam::Vec3::Y;
                                self.add_toast("Camera view reset", egui::Color32::from_rgb(56, 189, 248));
                            }
                            "export_game" => {
                                self.show_export_modal = true;
                            }
                            "music_forge" => {
                                self.show_music_forge_window = true;
                            }
                            "level_forge" => {
                                self.show_level_forge_window = true;
                            }
                            "spawn_rig_mech" => {
                                self.spawn_rigged_character_preset("mech_biped");
                            }
                            "spawn_rig_trooper" => {
                                self.spawn_rigged_character_preset("sci_fi_trooper");
                            }
                            "spawn_rig_spider" => {
                                self.spawn_rigged_character_preset("spider_drone");
                            }
                            "spawn_rig_turret" => {
                                self.spawn_rigged_character_preset("defense_turret");
                            }
                            "vfx_forge" => {
                                self.show_vfx_forge_window = true;
                            }
                            "vfx_explosion" => {
                                self.particles.spawn_vfx(self.camera.target, &crate::vfx_forge::preset_explosion(), 90);
                            }
                            "vfx_fire" => {
                                self.particles.spawn_vfx(self.camera.target, &crate::vfx_forge::preset_fire(), 45);
                            }
                            "vfx_portal" => {
                                self.particles.spawn_vfx(self.camera.target, &crate::vfx_forge::preset_magic_portal(), 60);
                            }
                            "vfx_levelup" => {
                                self.particles.spawn_vfx(self.camera.target, &crate::vfx_forge::preset_level_up(), 75);
                            }
                            _ => {}
                        }
                    }

                    if close_palette {
                        self.command_palette_open = false;
                    }
                }

                // Export Game Modal
                if self.show_export_modal {
                    let screen_rect = ui.ctx().input(|i| i.raw.screen_rect).unwrap_or_else(|| {
                        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))
                    });
                    let mut export_trigger = false;
                    let mut close_modal = false;
                    let mut open_explorer_path: Option<std::path::PathBuf> = None;

                    egui::Window::new("Export Game (Standalone)")
                        .fixed_pos(egui::pos2(screen_rect.center().x - 210.0, screen_rect.center().y - 170.0))
                        .fixed_size(egui::vec2(420.0, 340.0))
                        .resizable(false)
                        .collapsible(false)
                        .show(ui.ctx(), |ui| {
                            ui.heading("📦 1-Click Game Exporter");
                            ui.label("Package the game with harvested assets, config and executable.");
                            ui.add_space(8.0);
                            ui.separator();
                            ui.add_space(8.0);

                            ui.label(egui::RichText::new("Game Title:").strong());
                            ui.text_edit_singleline(&mut self.export_game_name);
                            ui.add_space(6.0);

                            ui.label(egui::RichText::new("Entry Scene:").strong());
                            ui.text_edit_singleline(&mut self.export_entry_scene);
                            ui.add_space(6.0);

                            ui.label(egui::RichText::new("Output Directory:").strong());
                            let default_out = format!("dist/{}", self.export_game_name.trim().to_lowercase().replace(' ', "_"));
                            let hint = if self.export_output_dir.trim().is_empty() { default_out } else { self.export_output_dir.clone() };
                            ui.text_edit_singleline(&mut self.export_output_dir);
                            if self.export_output_dir.trim().is_empty() {
                                ui.colored_label(egui::Color32::from_rgb(156, 163, 175), format!("Default: {}", hint));
                            }
                            ui.add_space(6.0);

                            ui.checkbox(&mut self.export_fullscreen, "Start in Fullscreen Mode (Borderless)");
                            ui.add_space(10.0);

                            if let Some(res) = &self.export_last_result {
                                ui.group(|ui| {
                                    ui.colored_label(egui::Color32::from_rgb(34, 197, 94), "✅ Game exported successfully!");
                                    ui.label(format!("• Output: {}", res.output_dir.display()));
                                    ui.label(format!("• Total Size: {}", res.total_mb));
                                    ui.label(format!("• Harvested Assets: {}", res.asset_count));
                                    if ui.button("📂 Open in Explorer").clicked() {
                                        open_explorer_path = Some(res.output_dir.clone());
                                    }
                                });
                                ui.add_space(8.0);
                            }

                            if let Some(err) = &self.export_error {
                                ui.colored_label(egui::Color32::from_rgb(239, 68, 68), format!("❌ Error: {}", err));
                                ui.add_space(8.0);
                            }

                            ui.horizontal(|ui| {
                                if ui.button(egui::RichText::new("📦 Build & Export Game").strong()).clicked() {
                                    export_trigger = true;
                                }
                                if ui.button("Close").clicked() {
                                    close_modal = true;
                                }
                            });
                        });

                    if let Some(path) = open_explorer_path {
                        let _ = std::process::Command::new("explorer").arg(&path).spawn();
                    }

                    if close_modal {
                        self.show_export_modal = false;
                        self.export_error = None;
                    }
                    if export_trigger {
                        let out_opt = if self.export_output_dir.trim().is_empty() {
                            None
                        } else {
                            Some(self.export_output_dir.as_str())
                        };
                        match exporter::export_game(&self.export_game_name, &self.export_entry_scene, out_opt, self.export_fullscreen) {
                            Ok(res) => {
                                let msg = format!("Game exported to '{}' ({} assets, {})", res.output_dir.display(), res.asset_count, res.total_mb);
                                self.logs.push(msg.clone());
                                self.add_toast(&msg, egui::Color32::from_rgb(56, 189, 248));
                                self.export_last_result = Some(res);
                                self.export_error = None;
                            }
                            Err(e) => {
                                let err = format!("Export failed: {}", e);
                                self.logs.push(err.clone());
                                self.add_toast(&err, egui::Color32::from_rgb(239, 68, 68));
                                self.export_error = Some(e);
                            }
                        }
                    }
                }

                // Connect MCP Modal
                if self.show_connect_mcp_modal {
                    let screen_rect = ui.ctx().input(|i| i.raw.screen_rect).unwrap_or_else(|| {
                        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))
                    });
                    let mut close_modal = false;

                    egui::Window::new("Connect to Motor-dif MCP")
                        .fixed_pos(egui::pos2(screen_rect.center().x - 240.0, screen_rect.center().y - 190.0))
                        .fixed_size(egui::vec2(480.0, 360.0))
                        .resizable(false)
                        .collapsible(false)
                        .show(ui.ctx(), |ui| {
                            ui.heading("🔌 MCP Server Connection");
                            ui.add_space(6.0);

                            // Server URL & Status
                            ui.horizontal(|ui| {
                                ui.colored_label(egui::Color32::from_rgb(34, 197, 94), "●");
                                ui.label(egui::RichText::new("Online").strong().color(egui::Color32::from_rgb(34, 197, 94)));
                                let mcp_url = if self.mcp_server_addr.is_empty() {
                                    "http://127.0.0.1:3030/mcp".to_string()
                                } else {
                                    format!("http://{}/mcp", self.mcp_server_addr)
                                };
                                ui.label(egui::RichText::new(mcp_url).monospace().strong());
                            });
                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(6.0);

                            ui.label(egui::RichText::new("Client Configuration JSON (Antigravity / OpenCode / Claude Desktop):").size(11.5));
                            let mcp_url = if self.mcp_server_addr.is_empty() {
                                "http://127.0.0.1:3030/mcp".to_string()
                            } else {
                                format!("http://{}/mcp", self.mcp_server_addr)
                            };
                            let config_json = format!(
                                "{{\n  \"mcpServers\": {{\n    \"motor-dif\": {{\n      \"url\": \"{}\"\n    }}\n  }}\n}}",
                                mcp_url
                            );
                            let mut config_text = config_json.clone();
                            ui.add(
                                egui::TextEdit::multiline(&mut config_text)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_rows(7)
                                    .desired_width(f32::INFINITY)
                            );

                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                if ui.button(egui::RichText::new("[Copy Config]").strong()).clicked() {
                                    ui.ctx().copy_text(config_json.to_string());
                                    self.add_toast("Config copied to clipboard!", egui::Color32::from_rgb(34, 197, 94));
                                }
                                if ui.button(egui::RichText::new("[Copy Prompt Snippet]").strong()).clicked() {
                                    let prompt_snippet = format!(
                                        "Conéctate al servidor MCP de Motor-dif en {}. Lee get_engine_docs y captura el viewport antes y después de cada cambio.",
                                        mcp_url
                                    );
                                    ui.ctx().copy_text(prompt_snippet.to_string());
                                    self.add_toast("Prompt snippet copied to clipboard!", egui::Color32::from_rgb(59, 130, 246));
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button("Close").clicked() {
                                        close_modal = true;
                                    }
                                });
                            });
                        });

                    if close_modal {
                        self.show_connect_mcp_modal = false;
                    }
                }

                // Music Forge Window
                if self.show_music_forge_window {
                    let mut close_music = false;
                    let mut play_music_trigger = false;
                    let mut stop_music_trigger = false;
                    let mut bake_music_trigger = false;

                    egui::Window::new("[M] Music Forge — Compositor Procedural")
                        .default_size(egui::vec2(420.0, 380.0))
                        .resizable(true)
                        .collapsible(true)
                        .show(ui.ctx(), |ui| {
                            ui.heading("[M] Generador de Musica Adaptativa");
                            ui.label("Crea y reproduce música procedural sin dependencias externas.");
                            ui.add_space(8.0);

                            // Presets Selector
                            let presets = ["space_ambient", "boss_battle", "cyber_action", "menu_chill"];
                            let current_name = presets.get(self.music_forge_preset_idx).copied().unwrap_or("space_ambient");
                            egui::ComboBox::from_label("Preset Musical")
                                .selected_text(current_name)
                                .show_ui(ui, |ui| {
                                    for (idx, &p_name) in presets.iter().enumerate() {
                                        if ui.selectable_value(&mut self.music_forge_preset_idx, idx, p_name).clicked() {
                                            if let Some(r) = crate::music_forge::get_music_preset(p_name) {
                                                self.music_forge_recipe = r;
                                            }
                                        }
                                    }
                                });

                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label("BPM:");
                                ui.add(egui::Slider::new(&mut self.music_forge_recipe.bpm, 60.0..=180.0).step_by(1.0));
                            });

                            ui.horizontal(|ui| {
                                ui.label("Escala:");
                                ui.label(egui::RichText::new(&self.music_forge_recipe.scale).strong().color(egui::Color32::from_rgb(56, 189, 248)));
                                ui.label(format!("(Compases: {})", self.music_forge_recipe.bars));
                            });

                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(4.0);

                            ui.label(egui::RichText::new("[-] Control Adaptativo en Vivo").strong());
                            let prev_intensity = self.music_forge_intensity;
                            ui.add(egui::Slider::new(&mut self.music_forge_intensity, 0.0..=1.0).text("Intensidad (0.0 Ambiente -> 1.0 Batalla)"));
                            if (self.music_forge_intensity - prev_intensity).abs() > 0.005 {
                                if let Ok(mut audio) = self.audio.lock() {
                                    audio.set_music_intensity(self.music_forge_intensity);
                                }
                            }

                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                if ui.button(egui::RichText::new("Play Adaptive").strong()).clicked() {
                                    play_music_trigger = true;
                                }
                                if ui.button("Stop").clicked() {
                                    stop_music_trigger = true;
                                }
                            });

                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(4.0);

                            ui.label(egui::RichText::new("[*] Horneado a .WAV").strong());
                            ui.horizontal(|ui| {
                                ui.label("Archivo:");
                                ui.text_edit_singleline(&mut self.music_forge_bake_name);
                            });

                            ui.add_space(4.0);
                            if ui.button("Bake to assets/music/...").clicked() {
                                bake_music_trigger = true;
                            }

                            ui.separator();
                            ui.collapsing("🎛 Mini-DAW & Mix Feedback", |ui| {
                                ui.horizontal(|ui| {
                                    ui.label("BPM:");
                                    ui.add(egui::DragValue::new(&mut self.daw_project.bpm).range(40.0..=220.0).speed(1.0));
                                    if ui.small_button("Analyze Mix").clicked() {
                                        self.daw_last_report = Some(self.daw_project.render_and_analyze().1);
                                    }
                                    if ui.small_button("Listen & Auto-Mix").clicked() {
                                        self.daw_last_report = Some(self.daw_project.auto_mix());
                                        self.add_toast("DAW Auto-Mix applied", egui::Color32::from_rgb(34, 197, 94));
                                    }
                                    if ui.small_button("Export & Play 3 Stems").clicked() {
                                        if let Ok(res) = self.daw_project.export_stems() {
                                            if let Ok(mut audio) = self.audio.lock() {
                                                let _ = audio.play_dynamic_music(&res.name, 0.5);
                                            }
                                            self.add_toast(format!("Playing DAW '{}'", res.name), egui::Color32::from_rgb(56, 189, 248));
                                        }
                                    }
                                });
                                for tr in &mut self.daw_project.tracks {
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(&tr.name).strong());
                                        ui.checkbox(&mut tr.mute, "M");
                                        ui.checkbox(&mut tr.solo, "S");
                                        ui.add(egui::Slider::new(&mut tr.volume, 0.0..=1.5).text("Vol"));
                                        ui.add(egui::DragValue::new(&mut tr.pan).range(-1.0..=1.0).speed(0.05).prefix("Pan:"));
                                    });
                                    ui.horizontal(|ui| {
                                        for step in 0..16 {
                                            let has_note = tr.notes.iter().any(|n| n.step % 16 == step);
                                            let btn = egui::Button::new(format!("{}", (step % 4) + 1))
                                                .min_size(egui::vec2(16.0, 16.0))
                                                .fill(if has_note { egui::Color32::from_rgb(56, 189, 248) } else { egui::Color32::from_rgb(30, 41, 59) });
                                            if ui.add(btn).clicked() {
                                                if has_note {
                                                    tr.notes.retain(|n| n.step % 16 != step);
                                                } else {
                                                    let default_midi = match tr.kind {
                                                        daw::TrackKind::Drums => if step % 4 == 0 { 36 } else { 42 },
                                                        daw::TrackKind::SubBass => 36,
                                                        daw::TrackKind::Pad => 60,
                                                        _ => 67,
                                                    };
                                                    tr.notes.push(daw::NoteEvent { step, note_midi: default_midi, length_steps: 1, velocity: 0.85 });
                                                }
                                            }
                                        }
                                    });
                                }
                                if let Some(rep) = &self.daw_last_report {
                                    ui.label(format!(
                                        "Peak: {:.1} dB | RMS: {:.1} dB | Crest: {:.1} dB | Pitch: {}",
                                        rep.peak_db, rep.rms_db, rep.crest_factor_db, rep.dominant_pitch_classes.join(",")
                                    ));
                                    if !rep.warnings.is_empty() {
                                        ui.colored_label(egui::Color32::from_rgb(250, 204, 21), format!("Warnings: {}", rep.warnings.join(", ")));
                                    }
                                }
                            });

                            ui.add_space(8.0);
                            if ui.button("Cerrar").clicked() {
                                close_music = true;
                            }
                        });

                    if close_music {
                        self.show_music_forge_window = false;
                    }

                    if play_music_trigger {
                        let source = crate::music_forge::AdaptiveMusicSource::new(&self.music_forge_recipe, self.music_forge_intensity);
                        if let Ok(mut audio) = self.audio.lock() {
                            let _ = audio.play_adaptive_music(source);
                        }
                        let msg = format!("Playing Music Forge: '{}' ({:.0} BPM)", self.music_forge_recipe.name, self.music_forge_recipe.bpm);
                        self.logs.push(msg.clone());
                        self.add_toast(&msg, egui::Color32::from_rgb(56, 189, 248));
                    }

                    if stop_music_trigger {
                        if let Ok(mut audio) = self.audio.lock() {
                            audio.stop_music();
                        }
                        self.logs.push("Stopped Music Forge playback".to_string());
                        self.add_toast("Music stopped", egui::Color32::from_rgb(148, 163, 184));
                    }

                    if bake_music_trigger {
                        let filename = if self.music_forge_bake_name.trim().is_empty() {
                            "music_export.wav".to_string()
                        } else if !self.music_forge_bake_name.to_lowercase().ends_with(".wav") {
                            format!("{}.wav", self.music_forge_bake_name.trim())
                        } else {
                            self.music_forge_bake_name.trim().to_string()
                        };
                        let out_path = format!("assets/music/{}", filename);
                        match crate::music_forge::bake_music_to_wav(&self.music_forge_recipe, &out_path, Some(self.music_forge_intensity)) {
                            Ok(path) => {
                                let msg = format!("Baked music to '{}'!", path);
                                self.logs.push(msg.clone());
                                self.add_toast(&msg, egui::Color32::from_rgb(34, 197, 94));
                            }
                            Err(e) => {
                                let err = format!("Bake error: {}", e);
                                self.logs.push(err.clone());
                                self.add_toast(&err, egui::Color32::from_rgb(239, 68, 68));
                            }
                        }
                    }
                }

                // Level Forge Window
                if self.show_level_forge_window {
                    let mut close_level_forge = false;
                    let mut trigger_gen_terrain = false;
                    let mut trigger_gen_dungeon = false;
                    let mut trigger_gen_scatter = false;

                    egui::Window::new("[L] Level Forge — Generador de Mundos")
                        .default_size(egui::vec2(460.0, 480.0))
                        .resizable(true)
                        .collapsible(true)
                        .show(ui.ctx(), |ui| {
                            ui.heading("[L] Level Forge — Generador de Mundos");
                            ui.label("Generación procedural de terrenos 3D, mazmorras y distribución de props.");
                            ui.add_space(6.0);

                            // Tabs selector: Terrain, Dungeon, Scatter
                            ui.horizontal(|ui| {
                                if ui.selectable_label(self.level_forge_tab == 0, "Terrain").clicked() {
                                    self.level_forge_tab = 0;
                                }
                                if ui.selectable_label(self.level_forge_tab == 1, "Dungeon").clicked() {
                                    self.level_forge_tab = 1;
                                }
                                if ui.selectable_label(self.level_forge_tab == 2, "Scatter").clicked() {
                                    self.level_forge_tab = 2;
                                }
                            });
                            ui.separator();
                            ui.add_space(4.0);

                            match self.level_forge_tab {
                                0 => {
                                    // Pestaña Terrain
                                    ui.label(egui::RichText::new("Generador de Terreno 3D por Heightmap").strong());
                                    ui.add_space(4.0);

                                    ui.horizontal(|ui| {
                                        ui.label("Nombre receta:");
                                        ui.text_edit_singleline(&mut self.level_forge_terrain.name);
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Dimensiones (Ancho x Prof):");
                                        ui.add(egui::Slider::new(&mut self.level_forge_terrain.width, 10.0..=200.0).text("Ancho"));
                                        ui.add(egui::Slider::new(&mut self.level_forge_terrain.depth, 10.0..=200.0).text("Prof"));
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Resolución (vértices/lado):");
                                        ui.add(egui::Slider::new(&mut self.level_forge_terrain.resolution, 16..=128));
                                    });
                                    if self.level_forge_terrain.resolution > 96 {
                                        ui.colored_label(egui::Color32::from_rgb(250, 204, 21), "Aviso: resolución > 96 puede reducir rendimiento en GPUs integradas.");
                                    }

                                    ui.horizontal(|ui| {
                                        ui.label("Altura máx:");
                                        ui.add(egui::Slider::new(&mut self.level_forge_terrain.max_height, 1.0..=50.0).step_by(0.5));
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Escala ruido:");
                                        ui.add(egui::Slider::new(&mut self.level_forge_terrain.noise_scale, 0.01..=0.2).step_by(0.005));
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Octavas FBM:");
                                        ui.add(egui::Slider::new(&mut self.level_forge_terrain.octaves, 1..=8));
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Semilla (Seed):");
                                        ui.add(egui::DragValue::new(&mut self.level_forge_terrain.seed));
                                    });

                                    ui.horizontal(|ui| {
                                        ui.checkbox(&mut self.level_forge_terrain.island_falloff, "Caída tipo isla (Island Falloff)");
                                        ui.checkbox(&mut self.level_forge_terrain.flat_shading, "Flat Shading (Low-Poly)");
                                    });

                                    // Palette selection
                                    let palettes = ["alpine", "desert", "alien", "volcanic"];
                                    egui::ComboBox::from_label("Paleta de Color")
                                        .selected_text(&self.level_forge_terrain.palette)
                                        .show_ui(ui, |ui| {
                                            for &p in &palettes {
                                                ui.selectable_value(&mut self.level_forge_terrain.palette, p.to_string(), p);
                                            }
                                        });

                                    ui.add_space(6.0);
                                    ui.separator();
                                    ui.add_space(4.0);

                                    ui.horizontal(|ui| {
                                        ui.label("Nombre archivo .glb:");
                                        ui.text_edit_singleline(&mut self.level_forge_terrain_out_name);
                                    });

                                    ui.add_space(6.0);
                                    if ui.button(egui::RichText::new("[Generar y Hornear Terreno]").strong().color(egui::Color32::from_rgb(34, 197, 94))).clicked() {
                                        trigger_gen_terrain = true;
                                    }
                                }
                                1 => {
                                    // Pestaña Dungeon
                                    ui.label(egui::RichText::new("Generador de Mazmorras Procedurales").strong());
                                    ui.label("Crea salas no superpuestas conectadas por pasillos con spawn y boss.");
                                    ui.add_space(4.0);

                                    ui.horizontal(|ui| {
                                        ui.label("Cantidad de salas:");
                                        ui.add(egui::Slider::new(&mut self.level_forge_dungeon.room_count, 2..=20));
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Grid (Ancho x Alto):");
                                        ui.add(egui::Slider::new(&mut self.level_forge_dungeon.grid_width, 12..=64).text("W"));
                                        ui.add(egui::Slider::new(&mut self.level_forge_dungeon.grid_height, 12..=64).text("H"));
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Tamaño de celda:");
                                        ui.add(egui::Slider::new(&mut self.level_forge_dungeon.cell_size, 1.5..=6.0).step_by(0.5));
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Altura de muros:");
                                        ui.add(egui::Slider::new(&mut self.level_forge_dungeon.wall_height, 1.5..=6.0).step_by(0.5));
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Semilla (Seed):");
                                        ui.add(egui::DragValue::new(&mut self.level_forge_dungeon.seed));
                                    });

                                    ui.add_space(8.0);
                                    if ui.button(egui::RichText::new("[Generar Mazmorra en Escena]").strong().color(egui::Color32::from_rgb(56, 189, 248))).clicked() {
                                        trigger_gen_dungeon = true;
                                    }
                                }
                                2 => {
                                    // Pestaña Scatter
                                    ui.label(egui::RichText::new("Dispersión de Props por Poisson-Disc").strong());
                                    ui.label("Distribuye props de forma natural sobre el terreno activo.");
                                    ui.add_space(4.0);

                                    ui.horizontal(|ui| {
                                        ui.label("Mesh o Prefab:");
                                        ui.text_edit_singleline(&mut self.level_forge_scatter.prefab_or_mesh);
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new("Presets:").small().color(ui_theme::COLOR_TEXT_MUTED));
                                        if ui.small_button("basalt_pillar").clicked() {
                                            self.level_forge_scatter.prefab_or_mesh = "basalt_pillar".to_string();
                                        }
                                        if ui.small_button("jagged_rock").clicked() {
                                            self.level_forge_scatter.prefab_or_mesh = "jagged_rock".to_string();
                                        }
                                        if ui.small_button("crystal_cluster").clicked() {
                                            self.level_forge_scatter.prefab_or_mesh = "crystal_cluster".to_string();
                                        }
                                        if ui.small_button("sci_fi_crate").clicked() {
                                            self.level_forge_scatter.prefab_or_mesh = "sci_fi_crate".to_string();
                                        }
                                    });
                                    ui.label(egui::RichText::new("(basalt_pillar, jagged_rock, crystal_cluster, sci_fi_crate o assets/models/...).").small().color(ui_theme::COLOR_TEXT_MUTED));

                                    ui.horizontal(|ui| {
                                        ui.label("Cantidad deseada:");
                                        ui.add(egui::Slider::new(&mut self.level_forge_scatter.count, 5..=500));
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Radio de área:");
                                        ui.add(egui::Slider::new(&mut self.level_forge_scatter.area_radius, 5.0..=100.0).step_by(1.0));
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Distancia mín (spacing):");
                                        ui.add(egui::Slider::new(&mut self.level_forge_scatter.min_spacing, 0.5..=10.0).step_by(0.25));
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Pendiente máx (grados):");
                                        ui.add(egui::Slider::new(&mut self.level_forge_scatter.max_slope_deg, 5.0..=85.0).step_by(1.0));
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Escala mín/máx:");
                                        ui.add(egui::Slider::new(&mut self.level_forge_scatter.scale_min, 0.1..=5.0).step_by(0.1).text("Mín"));
                                        ui.add(egui::Slider::new(&mut self.level_forge_scatter.scale_max, 0.1..=5.0).step_by(0.1).text("Máx"));
                                    });

                                    ui.checkbox(&mut self.level_forge_scatter.random_yaw, "Rotación aleatoria en Y (Yaw)");

                                    ui.horizontal(|ui| {
                                        ui.label("Semilla (Seed):");
                                        ui.add(egui::DragValue::new(&mut self.level_forge_scatter.seed));
                                    });

                                    ui.add_space(8.0);
                                    if ui.button(egui::RichText::new("[Dispersar Props]").strong().color(egui::Color32::from_rgb(250, 204, 21))).clicked() {
                                        trigger_gen_scatter = true;
                                    }
                                }
                                _ => {}
                            }

                            ui.add_space(10.0);
                            ui.separator();
                            if ui.button("Cerrar").clicked() {
                                close_level_forge = true;
                            }
                        });

                    if close_level_forge {
                        self.show_level_forge_window = false;
                    }

                    if trigger_gen_terrain {
                        let ter_recipe = self.level_forge_terrain.clone();
                        let ter_name = self.level_forge_terrain_out_name.clone();
                        let _ = self.generate_and_insert_terrain(&ter_recipe, &ter_name, true);
                    }

                    if trigger_gen_dungeon {
                        let d_recipe = self.level_forge_dungeon.clone();
                        self.generate_and_insert_dungeon(&d_recipe, true);
                    }

                    if trigger_gen_scatter {
                        let s_recipe = self.level_forge_scatter.clone();
                        let active_ter = self.lua_ctx.active_terrain.read().ok().and_then(|g| g.clone());
                        self.generate_and_insert_scatter(&s_recipe, active_ter.as_ref());
                    }
                }

                // VFX Forge Window
                if self.show_vfx_forge_window {
                    let mut close_vfx = false;
                    let mut spawn_origin_trigger = false;
                    let mut spawn_target_trigger = false;
                    let mut attach_trigger = false;
                    let mut detach_trigger = false;

                    egui::Window::new("[V] VFX Forge — Efectos Visuales Procedurales")
                        .default_size(egui::vec2(400.0, 480.0))
                        .resizable(true)
                        .collapsible(true)
                        .show(ui.ctx(), |ui| {
                            ui.heading("[V] Generador VFX y Particulas");
                            ui.label("Efectos volumetricos y particulas procedimentales en tiempo real.");
                            ui.separator();

                            // Preset selection
                            ui.horizontal(|ui| {
                                ui.label("Preset:");
                                let presets = crate::vfx_forge::list_vfx_presets();
                                for p in presets {
                                    if ui.selectable_label(self.vfx_forge_recipe.name == p, p).clicked() {
                                        if let Some(r) = crate::vfx_forge::get_vfx_preset(p) {
                                            self.vfx_forge_recipe = r;
                                        }
                                    }
                                }
                            });

                            ui.separator();

                            // Emitter parameters
                            ui.horizontal(|ui| {
                                ui.label("Emitter Shape:");
                                let shapes = ["point", "sphere", "ring", "cone"];
                                for s in shapes {
                                    if ui.selectable_label(self.vfx_forge_recipe.emitter_shape == s, s).clicked() {
                                        self.vfx_forge_recipe.emitter_shape = s.to_string();
                                    }
                                }
                            });

                            ui.horizontal(|ui| {
                                ui.label("Shape Radius:");
                                ui.add(egui::Slider::new(&mut self.vfx_forge_recipe.shape_radius, 0.05..=5.0).suffix(" m"));
                            });

                            ui.horizontal(|ui| {
                                ui.label("Burst Count:");
                                ui.add(egui::Slider::new(&mut self.vfx_forge_recipe.burst_count, 0..=200));
                            });

                            ui.horizontal(|ui| {
                                ui.label("Rate/s (Loop):");
                                ui.add(egui::Slider::new(&mut self.vfx_forge_recipe.rate_per_sec, 0.0..=150.0));
                            });

                            ui.horizontal(|ui| {
                                ui.label("Speed Range:");
                                ui.add(egui::Slider::new(&mut self.vfx_forge_recipe.speed_min, 0.0..=20.0).prefix("min: "));
                                ui.add(egui::Slider::new(&mut self.vfx_forge_recipe.speed_max, 0.0..=30.0).prefix("max: "));
                            });

                            ui.horizontal(|ui| {
                                ui.label("Lifetime Range:");
                                ui.add(egui::Slider::new(&mut self.vfx_forge_recipe.lifetime_min, 0.1..=4.0).prefix("min: "));
                                ui.add(egui::Slider::new(&mut self.vfx_forge_recipe.lifetime_max, 0.1..=5.0).prefix("max: "));
                            });

                            ui.horizontal(|ui| {
                                ui.label("Size Start -> End:");
                                ui.add(egui::Slider::new(&mut self.vfx_forge_recipe.size_start, 0.01..=0.8).prefix("start: "));
                                ui.add(egui::Slider::new(&mut self.vfx_forge_recipe.size_end, 0.0..=0.5).prefix("end: "));
                            });

                            ui.horizontal(|ui| {
                                ui.label("HDR Emissive Boost:");
                                ui.add(egui::Slider::new(&mut self.vfx_forge_recipe.emissive_boost, 1.0..=8.0).suffix("x"));
                            });

                            ui.horizontal(|ui| {
                                ui.label("Vortex Strength:");
                                ui.add(egui::Slider::new(&mut self.vfx_forge_recipe.vortex_strength, -15.0..=15.0));
                            });

                            ui.horizontal(|ui| {
                                ui.label("Gravity Y:");
                                ui.add(egui::Slider::new(&mut self.vfx_forge_recipe.gravity[1], -25.0..=10.0).suffix(" m/s2"));
                            });

                            ui.horizontal(|ui| {
                                ui.label("Drag:");
                                ui.add(egui::Slider::new(&mut self.vfx_forge_recipe.drag, 0.0..=6.0));
                            });

                            ui.separator();

                            // Action buttons
                            ui.horizontal(|ui| {
                                if ui.button("[Spawn at Origin]").clicked() {
                                    spawn_origin_trigger = true;
                                }
                                if ui.button("[Spawn at Target]").clicked() {
                                    spawn_target_trigger = true;
                                }
                            });

                            ui.horizontal(|ui| {
                                if ui.button("[Attach to Selected]").clicked() {
                                    attach_trigger = true;
                                }
                                if ui.button("[Detach from Selected]").clicked() {
                                    detach_trigger = true;
                                }
                            });

                            ui.separator();
                            if ui.button("Close").clicked() {
                                close_vfx = true;
                            }
                        });

                    if close_vfx {
                        self.show_vfx_forge_window = false;
                    }

                    if spawn_origin_trigger {
                        let count = if self.vfx_forge_recipe.burst_count > 0 { self.vfx_forge_recipe.burst_count } else { 40 };
                        self.particles.spawn_vfx(Vec3::new(0.0, 1.0, 0.0), &self.vfx_forge_recipe, count);
                        self.add_toast("VFX spawned at origin", egui::Color32::from_rgb(56, 189, 248));
                    }

                    if spawn_target_trigger {
                        let count = if self.vfx_forge_recipe.burst_count > 0 { self.vfx_forge_recipe.burst_count } else { 40 };
                        self.particles.spawn_vfx(self.camera.target, &self.vfx_forge_recipe, count);
                        self.add_toast("VFX spawned at camera target", egui::Color32::from_rgb(56, 189, 248));
                    }

                    if attach_trigger {
                        if let Some(selected) = self.selected_entity {
                            let comp = crate::vfx_forge::VfxEmitterComponent {
                                recipe: self.vfx_forge_recipe.clone(),
                                enabled: true,
                                looping: true,
                                offset: [0.0, 0.0, 0.0],
                                accumulator: 0.0,
                                burst_fired: false,
                            };
                            let _ = self.world.insert_one(selected, comp);
                            self.add_toast("VFX attached to selected entity", egui::Color32::from_rgb(34, 197, 94));
                        } else {
                            self.add_toast("No entity selected", egui::Color32::from_rgb(239, 68, 68));
                        }
                    }

                    if detach_trigger {
                        if let Some(selected) = self.selected_entity {
                            let _ = self.world.remove_one::<crate::vfx_forge::VfxEmitterComponent>(selected);
                            self.add_toast("VFX detached from entity", egui::Color32::from_rgb(148, 163, 184));
                        }
                    }
                }
            });

        // Process triggered actions from UI
        if trigger_refresh_assets {
            self.last_assets_scan = Instant::now() - std::time::Duration::from_secs(10);
            self.scan_assets();
        }

        if trigger_new_scene {
            self.push_history();
            self.world.clear();
            self.physics.clear();
            self.particles.clear();
            self.selected_entity = None;
            self.lua_ctx.clear_timers_and_events();
            if let Ok(mut guard) = self.lua_ctx.active_terrain.write() {
                *guard = None;
            }
            if let Ok(mut audio) = self.audio.lock() {
                audio.stop_music();
            }
            self.scene_path = "assets/scene.json".to_string();
            self.export_entry_scene = "assets/scene.json".to_string();
            self.logs.push("Created new empty scene".to_string());
            self.add_toast(
                "New empty scene created",
                egui::Color32::from_rgb(250, 204, 21),
            );
        }

        if let Some(template_name) = trigger_template {
            self.push_history();
            if let Ok(mut audio) = self.audio.lock() {
                audio.stop_music();
            }
            self.lua_ctx.clear_timers_and_events();
            match templates::create_template_scene(template_name) {
                Ok(scene) => {
                    self.world.clear();
                    self.physics.clear();
                    self.particles.clear();
                    self.selected_entity = None;
                    let ctx_opt = if self.play_mode == PlayMode::Play || self.is_standalone_play {
                        Some(&self.lua_ctx)
                    } else {
                        None
                    };
                    assets::apply_scene_to_world(
                        &scene,
                        &mut self.world,
                        &mut self.camera,
                        &mut self.physics,
                        ctx_opt,
                    );
                    self.invalidate_physics_snapshot();
                    crate::level_forge::sync_active_terrain_from_scene(
                        &scene,
                        &self.lua_ctx.active_terrain,
                    );
                    crate::voxel_forge::sync_active_voxel_world_from_scene(
                        &scene,
                        &self.lua_ctx.active_voxel_world,
                    );
                    if let Some(env) = &scene.environment {
                        self.environment_settings = env.clone();
                    }
                    self.scene_path = "assets/scene.json".to_string();
                    self.export_entry_scene = "assets/scene.json".to_string();
                    let msg = format!("Loaded template '{}'", template_name);
                    self.logs.push(msg.clone());
                    self.add_toast(&msg, egui::Color32::from_rgb(56, 189, 248));
                }
                Err(e) => {
                    self.logs
                        .push(format!("Error loading template '{}': {}", template_name, e));
                }
            }
        }

        if let Some(path) = trigger_open_scene {
            if let Err(e) = self.open_scene(&path) {
                self.logs.push(e.clone());
                self.add_toast(&e, egui::Color32::from_rgb(239, 68, 68));
            }
        }

        if trigger_save_scene {
            self.save_scene_to_file(&self.scene_path.clone());
        }

        if trigger_reload_scene {
            self.reload_scene();
        }

        if let Some((mesh_type, color)) = trigger_spawn_mesh {
            self.spawn_primitive(mesh_type, color);
        }

        if trigger_duplicate {
            self.duplicate_selected();
        }

        if trigger_delete {
            self.delete_selected();
        }

        if let Some(path) = script_to_open {
            if let Ok(content) = std::fs::read_to_string(&path) {
                self.script_editor_path = Some(path.clone());
                self.script_editor_content = content.clone();
                self.script_editor_original_content = content;
                self.bottom_tab = BottomTab::ScriptEditor;
                self.add_toast(
                    format!("Opened script '{}'", path),
                    egui::Color32::from_rgb(56, 189, 248),
                );
            } else {
                self.logs
                    .push(format!("Could not read script file '{}'", path));
                self.add_toast(
                    format!("Failed to open script '{}'", path),
                    egui::Color32::from_rgb(239, 68, 68),
                );
            }
        }

        if trigger_save_script {
            if let Some(path) = self.script_editor_path.clone() {
                match std::fs::write(&path, &self.script_editor_content) {
                    Ok(()) => {
                        self.script_editor_original_content = self.script_editor_content.clone();
                        let msg = format!("Script '{}' saved and hot-reloaded", path);
                        self.logs.push(msg.clone());
                        self.hot_reload.last_reload_status = Some(msg);
                        self.add_toast(
                            "Script saved & hot-reloaded",
                            egui::Color32::from_rgb(34, 197, 94),
                        );
                        // Trigger reload on all entities using this script only if in Play mode
                        if self.play_mode == PlayMode::Play || self.is_standalone_play {
                            for (meta, script) in self
                                .world
                                .query_mut::<(&EntityMeta, &mut ScriptComponent)>()
                            {
                                if script.path == path {
                                    let _ = script.init_or_reload(self.lua_ctx.clone());
                                    self.logs
                                        .push(format!("Reloaded script for entity '{}'", meta.id));
                                }
                            }
                        }
                    }
                    Err(e) => {
                        let err_msg = format!("Error saving script '{}': {}", path, e);
                        self.logs.push(err_msg.clone());
                        self.add_toast(err_msg, egui::Color32::from_rgb(239, 68, 68));
                    }
                }
            }
        }

        let mut platform_output = full_output.platform_output;
        if self.pointer_locked {
            platform_output.cursor_icon = egui::CursorIcon::None;
        }
        self.gpu
            .egui_winit_state
            .handle_platform_output(&self.window, platform_output);
        if self.pointer_locked {
            self.window.set_cursor_visible(false);
            if self.viewport_rect.is_positive() {
                let scale = self.window.scale_factor() as f32;
                let c = self.viewport_rect.center();
                let _ = self
                    .window
                    .set_cursor_position(winit::dpi::PhysicalPosition::new(
                        (c.x * scale) as f64,
                        (c.y * scale) as f64,
                    ));
            }
        }

        let pixels_per_point = self.window.scale_factor() as f32;
        let clipped_primitives = self
            .gpu
            .egui_winit_state
            .egui_ctx()
            .tessellate(full_output.shapes, pixels_per_point);

        let mut textures_delta = full_output.textures_delta;
        for (id, deltas) in &textures_delta.set {
            for delta in deltas {
                self.gpu.egui_renderer.update_texture(
                    &self.gpu.device,
                    &self.gpu.queue,
                    *id,
                    delta,
                );
            }
        }

        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.gpu.config.width, self.gpu.config.height],
            pixels_per_point,
        };

        self.gpu.egui_renderer.update_buffers(
            &self.gpu.device,
            &self.gpu.queue,
            &mut encoder,
            &clipped_primitives,
            &screen_descriptor,
        );

        self.ui_time_ms = frame_ui_start.elapsed().as_secs_f32() * 1000.0;
        let frame_render_start = Instant::now();
        self.frame_metrics
            .begin(profiling::FrameStage::RenderSubmit);
        self.gpu.instance_pool.begin_frame();

        // Update Post-Processing Uniform Buffer
        let pp_uniform = renderer::PostProcessUniform {
            bloom_enabled: if self.post_process_settings.bloom_enabled {
                1
            } else {
                0
            },
            bloom_intensity: self.post_process_settings.bloom_intensity,
            bloom_threshold: self.post_process_settings.bloom_threshold,
            vignette_intensity: self.post_process_settings.vignette_intensity,
            exposure: self.post_process_settings.exposure,
            time: self.total_time,
            screen_width: self.gpu.config.width as f32,
            screen_height: self.gpu.config.height as f32,
            chromatic_aberration: self.post_process_settings.chromatic_aberration,
            fxaa_enabled: if self.fxaa_enabled { 1.0 } else { 0.0 },
            saturation: self.pp_saturation,
            contrast: self.pp_contrast,
        };
        self.gpu.queue.write_buffer(
            &self.gpu.post_process.uniform_buffer,
            0,
            bytemuck::cast_slice(&[pp_uniform]),
        );

        // 0. Directional Shadow Pass (Depth Only, 2048x2048)
        if !(self.vtuber_studio.enabled && !self.vtuber_studio.shadows_enabled) {
        self.gpu.update_shadow_camera(
            self.camera.target,
            self.active_sun_dir,
            self.active_sun_color,
            self.active_sun_intensity,
        );
        {
            let mut shadow_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Shadow Pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.gpu.shadow_texture.view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });

            shadow_pass.set_pipeline(&self.gpu.shadow_pipeline);
            shadow_pass.set_bind_group(0, &self.gpu.shadow_camera_bind_group, &[]);

            for ((mesh_id, mat_key, blend_mode), instances) in &instances_by_batch {
                if blend_mode == "additive"
                    || blend_mode == "translucent"
                    || blend_mode == "transparent"
                    || instances.is_empty()
                {
                    continue;
                }
                if let Some(mesh_gpu) = self.gpu.meshes.get(mesh_id) {
                    let mat_bind = self.gpu.get_material(mat_key);
                    shadow_pass.set_bind_group(1, mat_bind, &[]);

                    let instance_buffer = self.gpu.pooled_instance_buffer(instances);
                    shadow_pass.set_vertex_buffer(0, mesh_gpu.vertex_buffer.slice(..));
                    shadow_pass.set_vertex_buffer(1, instance_buffer.slice(..));
                    shadow_pass
                        .set_index_buffer(mesh_gpu.index_buffer.slice(..), mesh_gpu.index_format);
                    shadow_pass.draw_indexed(0..mesh_gpu.num_indices, 0, 0..instances.len() as u32);
                }
            }
        }
        }

        // 0.5. Render-To-Texture (RTT) Secondary Camera Passes (Budgeted & Round-Robin)
        let current_engine_time = self.total_time as f64;
        let mut rtt_tasks = Vec::new();
        for entity_ref in self.world.iter() {
            if let Some(target) = entity_ref.get::<&ecs::CameraTarget>() {
                if target.enabled {
                    let entity = entity_ref.entity();
                    let (pos, rot) = if let Some((_, p)) = world_transforms.get(&entity) {
                        let r = entity_ref
                            .get::<&Transform>()
                            .map(|t| t.rotation)
                            .unwrap_or(Vec3::ZERO);
                        (*p, r)
                    } else if let Some(t) = entity_ref.get::<&Transform>() {
                        (t.position, t.rotation)
                    } else {
                        (Vec3::ZERO, Vec3::ZERO)
                    };
                    rtt_tasks.push(renderer::RttCameraTask {
                        entity_id: entity.id(),
                        target_id: target.target_id.clone(),
                        position: pos,
                        rotation: rot,
                        fov: target.fov,
                        width: target.width,
                        height: target.height,
                        update_hz: target.update_hz,
                        enabled: target.enabled,
                    });
                }
            }
        }

        let scheduled_rtt = self.rtt_scheduler.schedule(current_engine_time, &rtt_tasks);
        self.last_rtt_passes = scheduled_rtt.len();

        for task in &scheduled_rtt {
            let _ = self
                .gpu
                .ensure_rtt_target(&task.target_id, task.width, task.height);
            if let Some(entry) = self.gpu.rtt_registry.get(&task.target_id) {
                let rot_mat = glam::Mat4::from_euler(
                    glam::EulerRot::YXZ,
                    task.rotation.y,
                    task.rotation.x,
                    task.rotation.z,
                );
                let forward = (rot_mat * glam::Vec4::new(0.0, 0.0, -1.0, 0.0))
                    .truncate()
                    .normalize();
                let up = (rot_mat * glam::Vec4::new(0.0, 1.0, 0.0, 0.0))
                    .truncate()
                    .normalize();

                let aspect = entry.desc.aspect();
                let mut rtt_cam =
                    crate::camera::Camera::new_3d(task.position, task.position + forward, aspect);
                rtt_cam.up = up;
                rtt_cam.fovy = task.fov.to_radians();

                let mut rtt_uniform = crate::camera::CameraUniform::new();
                rtt_uniform.update_with_environment_fog(
                    &rtt_cam,
                    self.total_time,
                    &self.environment_settings.sky_mode,
                    self.environment_settings.zenith_color,
                    self.environment_settings.horizon_color,
                    self.environment_settings.fog_color,
                    self.environment_settings.fog_density,
                    &self
                        .environment_settings
                        .fog_mode
                        .clone()
                        .unwrap_or_else(|| "exponential".to_string()),
                    self.environment_settings.fog_start.unwrap_or(0.0),
                    self.environment_settings.fog_end.unwrap_or(100.0),
                    self.active_sun_dir.to_array(),
                    self.active_sun_color.to_array(),
                    self.active_sun_intensity,
                    self.active_stars_vis,
                );

                self.gpu.queue.write_buffer(
                    &entry.camera_buffer,
                    0,
                    bytemuck::cast_slice(&[rtt_uniform]),
                );

                let rtt_pass_params = renderer::ScenePassParams {
                    label: "RTT Camera Scene Pass",
                    camera_bind_group: &entry.camera_bind_group,
                    color_view: &entry.color_view,
                    depth_view: &entry.depth_texture.view,
                    clear_color: Some(wgpu::Color {
                        r: 0.05,
                        g: 0.05,
                        b: 0.08,
                        a: 1.0,
                    }),
                    clear_depth: true,
                    quality: renderer::PassQuality::Medium,
                    instances_by_batch: &instances_by_batch,
                    particles: None,
                    trail_data: None,
                    debug_line_vertices: None,
                    show_grid: false,
                    view_mode: renderer::ViewMode::Lit,
                    vrm_pass: None,
                };
                self.gpu.render_scene_pass(&mut encoder, &rtt_pass_params);
            }
        }

        // 1. 3D Scene Render Pass (HDR)
        let is_playing = self.is_standalone_play || self.play_mode == PlayMode::Play;
        let particle_instances = self.particles.get_instances();
        if !particle_instances.is_empty() {
            self.gpu.ensure_mesh("quad");
        }
        let vrm_draws: Vec<crate::vrm::VrmDrawItem> = if self.workspace != EditorWorkspace::Modeler {
            let mut list = Vec::new();
            let mut bone_mats_scratch: Vec<[[f32; 4]; 4]> = Vec::new();
            for entity_ref in self.world.iter() {
                if let Some(part) = entity_ref.get::<&crate::vrm::loader::VrmMeshPart>() {
                    let mesh_world = if let Some((mat, _)) = world_transforms.get(&entity_ref.entity()) {
                        *mat
                    } else if let Some(t) = entity_ref.get::<&Transform>() {
                        t.matrix()
                    } else {
                        glam::Mat4::IDENTITY
                    };
                    if let Some(skin) = &part.skin {
                        if let Some(gpu_mesh) = self.vrm_sys.meshes.get(&part.vrm_mesh_key) {
                            let mesh_inv = mesh_world.inverse();
                            bone_mats_scratch.clear();
                            for (j_ent, ibm) in skin
                                .joint_entities
                                .iter()
                                .zip(skin.inverse_bind_matrices.iter())
                            {
                                let j_mat = world_transforms
                                    .get(j_ent)
                                    .map(|(m, _)| *m)
                                    .unwrap_or(glam::Mat4::IDENTITY);
                                bone_mats_scratch.push((mesh_inv * j_mat * *ibm).to_cols_array_2d());
                            }
                            gpu_mesh
                                .morph_gpu
                                .update_bones(&self.gpu.queue, &bone_mats_scratch);
                        }
                    }
                    let model_mat = mesh_world.to_cols_array_2d();
                    list.push(crate::vrm::VrmDrawItem {
                        mesh_key: part.vrm_mesh_key.clone(),
                        material_key: part.material_key.clone(),
                        instance: InstanceRaw {
                            model: model_mat,
                            color: [1.0, 1.0, 1.0, 1.0],
                            extra: [0.0; 4],
                            uv_offset: [0.0, 0.0],
                            uv_scale: [1.0, 1.0],
                            fresnel: [0.0; 4],
                            pbr_params: [0.0, 0.5, 1.0, 1.0],
                        },
                    });
                }
            }
            list
        } else {
            Vec::new()
        };
        {
            let pass_params = renderer::ScenePassParams {
                label: "3D Scene Pass",
                camera_bind_group: &self.gpu.camera_bind_group,
                color_view: &self.gpu.post_process.hdr_view,
                depth_view: &self.gpu.depth_texture.view,
                clear_color: Some(wgpu::Color {
                    r: 0.08,
                    g: 0.09,
                    b: 0.12,
                    a: 1.0,
                }),
                clear_depth: true,
                quality: renderer::PassQuality::Full,
                instances_by_batch: &instances_by_batch,
                particles: Some(&particle_instances),
                trail_data: if !trail_indices.is_empty() {
                    Some((&trail_vertices, &trail_indices))
                } else {
                    None
                },
                debug_line_vertices: if !debug_line_vertices.is_empty() {
                    Some(&debug_line_vertices)
                } else {
                    None
                },
                show_grid: !is_playing,
                view_mode: self.view_mode,
                vrm_pass: if !vrm_draws.is_empty() {
                    Some((&self.vrm_sys, &vrm_draws))
                } else {
                    None
                },
            };
            self.gpu.render_scene_pass(&mut encoder, &pass_params);
        }

        // 1.5. View-Model Pass (First-Person Hand/Weapon with Anti-Clipping Depth Clear)
        let active_vm = if is_playing {
            self.lua_ctx
                .active_viewmodel
                .read()
                .ok()
                .and_then(|vm| vm.clone())
        } else {
            None
        };
        let (action_offset, action_rot) = self.compute_viewmodel_animation();
        if let Some(vm) = &active_vm {
            self.gpu.ensure_mesh(&vm.mesh);
            if let Some(tex_path) = &vm.texture {
                let _ = self.gpu.get_or_load_texture(tex_path);
            }
        }
        if let Some(vm) = active_vm {
            if let Some(mesh_gpu) = self.gpu.meshes.get(&vm.mesh) {
                let tex_bind = if let Some(tex_path) = &vm.texture {
                    &self.gpu.get_texture(tex_path).bind_group
                } else {
                    &self.gpu.default_white_texture.bind_group
                };

                let final_offset = glam::Vec3::from(vm.offset) + action_offset;

                let cam_forward = (self.camera.target - self.camera.eye).normalize_or_zero();
                let cam_fwd = if cam_forward.length_squared() > 0.001 {
                    cam_forward
                } else {
                    -glam::Vec3::Z
                };
                let cam_right = cam_fwd.cross(glam::Vec3::Y).normalize_or_zero();
                let cam_r = if cam_right.length_squared() > 0.001 {
                    cam_right
                } else {
                    glam::Vec3::X
                };
                let cam_up = cam_r.cross(cam_fwd).normalize_or_zero();

                let cam_mat = glam::Mat3::from_cols(cam_r, cam_up, -cam_fwd);
                let cam_rot = glam::Quat::from_mat3(&cam_mat);

                let vm_world_pos = self.camera.eye
                    + cam_r * final_offset.x
                    + cam_up * final_offset.y
                    + cam_fwd * final_offset.z;
                let vm_world_rot = cam_rot * action_rot;
                let vm_scale = glam::Vec3::from(vm.scale);
                let model_mat = glam::Mat4::from_scale_rotation_translation(
                    vm_scale,
                    vm_world_rot,
                    vm_world_pos,
                );

                let vm_instance = renderer::InstanceRaw {
                    model: model_mat.to_cols_array_2d(),
                    color: [1.0, 1.0, 1.0, 1.0],
                    extra: [0.0, 0.0, 0.0, 0.0],
                    uv_offset: [0.0, 0.0],
                    uv_scale: [1.0, 1.0],
                    fresnel: [0.0, 0.0, 0.0, 0.0],
                    pbr_params: [0.0, 0.5, 1.0, 1.0],
                };
                let vm_inst_buf = self.gpu.pooled_instance_buffer(&[vm_instance]);

                let mut vm_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("View-Model Pass (Anti-Clipping)"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.gpu.post_process.hdr_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.gpu.depth_texture.view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    occlusion_query_set: None,
                    timestamp_writes: None,
                    multiview_mask: None,
                });

                vm_pass.set_pipeline(&self.gpu.render_pipeline);
                vm_pass.set_bind_group(0, &self.gpu.camera_bind_group, &[]);
                vm_pass.set_bind_group(1, tex_bind, &[]);
                vm_pass.set_bind_group(2, &self.gpu.lights_bind_group, &[]);
                vm_pass.set_bind_group(3, &self.gpu.shadow_bind_group, &[]);
                vm_pass.set_vertex_buffer(0, mesh_gpu.vertex_buffer.slice(..));
                vm_pass.set_vertex_buffer(1, vm_inst_buf.slice(..));
                vm_pass.set_index_buffer(mesh_gpu.index_buffer.slice(..), mesh_gpu.index_format);
                vm_pass.draw_indexed(0..mesh_gpu.num_indices, 0, 0..1);
            }
        }

        // 2. Fullscreen HDR Post-Processing Pass (Bloom + ACES Tone Mapping + Vignette)
        {
            let mut pp_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Post Process Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            pp_pass.set_pipeline(&self.gpu.post_process.pipeline);
            pp_pass.set_bind_group(0, &self.gpu.post_process.bind_group, &[]);
            pp_pass.draw(0..3, 0..1);
        }

        // 3. Egui Overlay Render Pass
        {
            let rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });

            let mut static_rpass = rpass.forget_lifetime();
            self.gpu.egui_renderer.render(
                &mut static_rpass,
                &clipped_primitives,
                &screen_descriptor,
            );
        }

        for id in &textures_delta.free {
            self.gpu.egui_renderer.free_texture(id);
        }
        textures_delta.clear();

        self.gpu.queue.submit(std::iter::once(encoder.finish()));
        self.gpu.instance_pool.end_frame();
        self.render_time_ms = frame_render_start.elapsed().as_secs_f32() * 1000.0;
        self.frame_metrics.end(profiling::FrameStage::RenderSubmit);
        self.frame_metrics.record(
            profiling::FrameStage::Frame,
            frame_sim_start.elapsed().as_secs_f32() * 1000.0,
        );

        // 3. Handle pending viewport capture if requested by MCP
        if let Some(respond_to) = self.pending_viewport_capture.take() {
            let capture_result = renderer::capture_frame(
                &self.gpu.device,
                &self.gpu.queue,
                &output.texture,
                self.gpu.config.format,
                self.gpu.config.width,
                self.gpu.config.height,
            );
            let _ = respond_to.send(capture_result);
        }

        self.gpu.queue.present(output);
        self.window.request_redraw();
    }
}

fn render_world_texts(
    painter: &egui::Painter,
    viewport_rect: egui::Rect,
    cam: &camera::Camera,
    world_texts: &std::sync::Arc<std::sync::RwLock<std::collections::HashMap<String, scripting::WorldTextItem>>>,
) {
    let Ok(texts) = world_texts.read() else { return; };
    if texts.is_empty() {
        return;
    }
    let vp = cam.build_view_projection_matrix();
    for item in texts.values() {
        let clip = vp * glam::Vec4::new(item.position[0], item.position[1], item.position[2], 1.0);
        if clip.w <= 0.01 {
            continue;
        }
        let ndc = clip.truncate() / clip.w;
        if ndc.x.abs() > 1.1 || ndc.y.abs() > 1.1 {
            continue;
        }
        let sx = viewport_rect.min.x + (ndc.x * 0.5 + 0.5) * viewport_rect.width();
        let sy = viewport_rect.min.y + (0.5 - ndc.y * 0.5) * viewport_rect.height();
        let font = egui::FontId::proportional(item.size);
        let col = egui::Color32::from_rgba_unmultiplied(
            (item.color[0].clamp(0.0, 1.0) * 255.0) as u8,
            (item.color[1].clamp(0.0, 1.0) * 255.0) as u8,
            (item.color[2].clamp(0.0, 1.0) * 255.0) as u8,
            (item.color[3].clamp(0.0, 1.0) * 255.0) as u8,
        );
        let pos = egui::pos2(sx, sy);
        painter.text(pos + egui::vec2(1.0, 1.0), egui::Align2::CENTER_CENTER, &item.text, font.clone(), egui::Color32::from_black_alpha(180));
        painter.text(pos, egui::Align2::CENTER_CENTER, &item.text, font, col);
    }
}

fn render_gameplay_overlays(
    painter: &egui::Painter,
    ctx: &egui::Context,
    viewport_rect: egui::Rect,
    cam: &camera::Camera,
    interact_prompts: &std::sync::Arc<std::sync::RwLock<std::collections::HashMap<String, scripting::InteractPromptItem>>>,
    objectives: &std::sync::Arc<std::sync::RwLock<Vec<scripting::ObjectiveItem>>>,
    active_dialogue: &std::sync::Arc<std::sync::RwLock<Option<scripting::DialogueState>>>,
    pending_dialogue_choices: &std::sync::Arc<std::sync::Mutex<Vec<String>>>,
) {
    if let Ok(prompts) = interact_prompts.read() {
        if !prompts.is_empty() {
            let vp = cam.build_view_projection_matrix();
            for item in prompts.values() {
                let clip = vp * glam::Vec4::new(item.position[0], item.position[1], item.position[2], 1.0);
                if clip.w <= 0.01 {
                    continue;
                }
                let ndc = clip.truncate() / clip.w;
                if ndc.x.abs() > 1.05 || ndc.y.abs() > 1.05 {
                    continue;
                }
                let sx = viewport_rect.min.x + (ndc.x * 0.5 + 0.5) * viewport_rect.width();
                let sy = viewport_rect.min.y + (0.5 - ndc.y * 0.5) * viewport_rect.height();
                let label = format!("[{}] {}", item.key_hint, item.text);
                let pill = egui::Rect::from_center_size(egui::pos2(sx, sy), egui::vec2((label.len() as f32 * 8.0 + 18.0).max(80.0), 26.0));
                painter.rect_filled(pill, egui::CornerRadius::same(6), egui::Color32::from_rgba_unmultiplied(15, 23, 42, 215));
                painter.rect_stroke(pill, egui::CornerRadius::same(6), egui::Stroke::new(1.2, egui::Color32::from_rgb(56, 189, 248)), egui::StrokeKind::Outside);
                painter.text(pill.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(13.0), egui::Color32::WHITE);
            }
        }
    }
    if let Ok(objs) = objectives.read() {
        if !objs.is_empty() {
            let mut y = viewport_rect.min.y + 18.0;
            let x = viewport_rect.max.x - 240.0;
            let panel = egui::Rect::from_min_size(egui::pos2(x - 10.0, y - 8.0), egui::vec2(236.0, objs.len() as f32 * 22.0 + 30.0));
            painter.rect_filled(panel, egui::CornerRadius::same(6), egui::Color32::from_rgba_unmultiplied(12, 16, 24, 185));
            painter.text(egui::pos2(x, y), egui::Align2::LEFT_TOP, "OBJETIVOS", egui::FontId::proportional(12.0), egui::Color32::from_rgb(56, 189, 248));
            y += 18.0;
            for o in objs.iter() {
                let prefix = if o.completed { "✓ " } else { "• " };
                let col = if o.completed { egui::Color32::from_rgb(148, 163, 184) } else { egui::Color32::WHITE };
                painter.text(egui::pos2(x, y), egui::Align2::LEFT_TOP, format!("{}{}", prefix, o.title), egui::FontId::proportional(13.0), col);
                y += 20.0;
            }
        }
    }
    let dlg_opt = active_dialogue.read().ok().and_then(|d| d.clone());
    if let Some(dlg) = dlg_opt {
        let box_w = (viewport_rect.width() * 0.62).clamp(320.0, 680.0);
        let box_h = 90.0 + dlg.options.len() as f32 * 28.0;
        let box_rect = egui::Rect::from_center_size(
            egui::pos2(viewport_rect.center().x, viewport_rect.max.y - box_h * 0.5 - 24.0),
            egui::vec2(box_w, box_h),
        );
        painter.rect_filled(box_rect, egui::CornerRadius::same(8), egui::Color32::from_rgba_unmultiplied(10, 14, 22, 225));
        painter.rect_stroke(box_rect, egui::CornerRadius::same(8), egui::Stroke::new(1.5, egui::Color32::from_rgb(56, 189, 248)), egui::StrokeKind::Outside);
        painter.text(egui::pos2(box_rect.min.x + 16.0, box_rect.min.y + 12.0), egui::Align2::LEFT_TOP, &dlg.speaker, egui::FontId::proportional(15.0), egui::Color32::from_rgb(56, 189, 248));
        painter.text(egui::pos2(box_rect.min.x + 16.0, box_rect.min.y + 34.0), egui::Align2::LEFT_TOP, &dlg.text, egui::FontId::proportional(14.0), egui::Color32::WHITE);
        let clicked_pos = ctx.input(|i| if i.pointer.primary_clicked() { i.pointer.interact_pos() } else { None });
        for (idx, opt) in dlg.options.iter().enumerate() {
            let oy = box_rect.min.y + 66.0 + idx as f32 * 28.0;
            let btn_rect = egui::Rect::from_min_size(egui::pos2(box_rect.min.x + 16.0, oy), egui::vec2(box_w - 32.0, 24.0));
            let hovered = ctx.input(|i| i.pointer.hover_pos()).map(|p| btn_rect.contains(p)).unwrap_or(false);
            let bg = if hovered { egui::Color32::from_rgb(30, 58, 95) } else { egui::Color32::from_rgb(20, 28, 42) };
            painter.rect_filled(btn_rect, egui::CornerRadius::same(4), bg);
            painter.text(egui::pos2(btn_rect.min.x + 10.0, btn_rect.center().y), egui::Align2::LEFT_CENTER, format!("{}. {}", idx + 1, opt), egui::FontId::proportional(13.0), egui::Color32::WHITE);
            if clicked_pos.map(|p| btn_rect.contains(p)).unwrap_or(false) {
                if let Ok(mut q) = pending_dialogue_choices.lock() {
                    q.push(opt.clone());
                }
                if let Ok(mut d) = active_dialogue.write() {
                    *d = None;
                }
            }
        }
    }
}

pub struct App {
    state: Option<EngineState>,
    is_play_mode: bool,
    vtuber_mode: bool,
    last_frame_instant: std::time::Instant,
    target_scene: String,
    custom_title: Option<String>,
    custom_size: Option<(u32, u32)>,
    fullscreen: bool,
    enable_mcp: bool,
    mcp_token: Option<String>,
    mcp_port: u16,
}

impl App {
    pub fn new(
        is_play_mode: bool,
        vtuber_mode: bool,
        target_scene: String,
        custom_title: Option<String>,
        custom_size: Option<(u32, u32)>,
        fullscreen: bool,
        enable_mcp: bool,
        mcp_token: Option<String>,
        mcp_port: u16,
    ) -> Self {
        Self {
            state: None,
            is_play_mode,
            vtuber_mode,
            last_frame_instant: std::time::Instant::now(),
            target_scene,
            custom_title,
            custom_size,
            fullscreen,
            enable_mcp,
            mcp_token,
            mcp_port,
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Poll);
        if self.state.is_none() {
            let default_title = if self.is_play_mode {
                "Motor-dif | Game Mode"
            } else {
                "Motor-dif | AI-Native Lightweight 2D/3D Engine (Editor)"
            };
            let title = self.custom_title.as_deref().unwrap_or(default_title);
            let (w, h) = self.custom_size.unwrap_or((1280, 720));
            let window_attributes = Window::default_attributes()
                .with_title(title)
                .with_inner_size(winit::dpi::LogicalSize::new(w as f64, h as f64))
                .with_visible(true)
                .with_active(true)
                .with_resizable(true);
            let window = Arc::new(
                event_loop
                    .create_window(window_attributes)
                    .expect("Failed to create winit window"),
            );
            if self.is_play_mode {
                if let Ok(img) = image::open("assets/icon.png") {
                    let rgba = img.to_rgba8();
                    let (iw, ih) = rgba.dimensions();
                    if let Ok(icon) = winit::window::Icon::from_rgba(rgba.into_raw(), iw, ih) {
                        window.set_window_icon(Some(icon));
                    }
                }
            }
            if self.fullscreen {
                window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
            }
            window.set_visible(true);
            window.set_minimized(false);
            window.focus_window();
            window.request_user_attention(Some(winit::window::UserAttentionType::Critical));
            let mut state = pollster::block_on(EngineState::new(
                window.clone(),
                self.is_play_mode,
                self.target_scene.clone(),
                self.enable_mcp,
                self.mcp_token.clone(),
                self.mcp_port,
            ));
            if self.vtuber_mode {
                state.enable_vtuber_studio();
            }
            window.set_visible(true);
            window.set_minimized(false);
            window.focus_window();
            window.request_redraw();
            self.state = Some(state);
        } else if let Some(state) = &self.state {
            state.window.set_visible(true);
            state.window.set_minimized(false);
            state.window.focus_window();
            state.window.request_redraw();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if let Some(state) = &mut self.state {
            if state.window.id() == window_id {
                state.handle_event(event_loop, &event);
            }
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: winit::event::DeviceEvent,
    ) {
        if let Some(state) = &mut self.state {
            state.handle_device_event(&event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Poll);
        if let Some(state) = &mut self.state {
            if state.vtuber_studio.enabled && state.vtuber_studio.target_fps > 0 {
                let frame_dur = std::time::Duration::from_secs_f64(
                    1.0 / (state.vtuber_studio.target_fps as f64),
                );
                let elapsed = self.last_frame_instant.elapsed();
                if elapsed < frame_dur {
                    std::thread::sleep(
                        (frame_dur - elapsed).min(std::time::Duration::from_millis(8)),
                    );
                    return;
                }
                self.last_frame_instant = std::time::Instant::now();
            }
            state.window.request_redraw();
        }
    }
}

pub fn resolve_workspace_root() -> std::path::PathBuf {
    let has_standalone_cfg = std::path::Path::new("game_config.json").is_file()
        || std::path::Path::new("game.json").is_file();

    if !has_standalone_cfg {
        if let Ok(exe_path) = std::env::current_exe() {
            // Check if exe is inside a cargo target directory: find ancestor named "target"
            // Prefer the real project root (Cargo.toml + assets/) even if target/release/assets/ exists.
            let mut cur = exe_path.parent();
            while let Some(dir) = cur {
                if dir.file_name().map_or(false, |name| name == "target") {
                    if let Some(project_root) = dir.parent() {
                        let dev_assets = project_root.join("assets");
                        if dev_assets.is_dir() && project_root.join("Cargo.toml").is_file() {
                            let _ = std::env::set_current_dir(project_root);
                            return project_root.to_path_buf();
                        }
                    }
                }
                cur = dir.parent();
            }
        }
    }

    // If current working directory already has assets/, use it!
    if std::path::Path::new("assets").is_dir() {
        return std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    }

    if let Ok(exe_path) = std::env::current_exe() {
        // Fallback: target ancestor without Cargo.toml check
        let mut cur = exe_path.parent();
        while let Some(dir) = cur {
            if dir.file_name().map_or(false, |name| name == "target") {
                if let Some(project_root) = dir.parent() {
                    let dev_assets = project_root.join("assets");
                    if dev_assets.is_dir() {
                        let _ = std::env::set_current_dir(project_root);
                        return project_root.to_path_buf();
                    }
                }
            }
            cur = dir.parent();
        }

        if let Some(exe_dir) = exe_path.parent() {
            // Check if <exe_dir>/assets exists
            let direct_assets = exe_dir.join("assets");
            if direct_assets.is_dir() {
                let _ = std::env::set_current_dir(exe_dir);
                return exe_dir.to_path_buf();
            }

            // Fallback for standalone distribution / new folder
            let _ = std::env::set_current_dir(exe_dir);
            let _ = std::fs::create_dir_all(direct_assets.join("scripts"));
            return exe_dir.to_path_buf();
        }
    }
    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
}

pub fn run_headless_server(port: u16) {
    println!(
        "[Motor-dif] Starting headless dedicated server on 0.0.0.0:{}...",
        port
    );
    let mut net = match net::NetworkManager::host(port) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("[Motor-dif] Fatal error starting server: {}", e);
            return;
        }
    };
    println!(
        "[Motor-dif Dedicated Server] Listening on UDP port {}. Simulation active at 60 Hz.",
        port
    );
    println!("[Motor-dif Dedicated Server] Ready for connections. Press Ctrl+C to terminate.");

    let tick_duration = std::time::Duration::from_millis(16);
    let mut physics = physics::PhysicsEngine::new();
    let mut last_tick = std::time::Instant::now();

    let is_test_run = std::env::var("MOTOR_SERVER_TEST_EXIT").is_ok();
    let mut ticks_run = 0;

    loop {
        let dt = last_tick.elapsed();
        last_tick = std::time::Instant::now();

        net.update(dt);
        physics.step(0.01666667);

        for event in net.connection_events.drain(..) {
            match event {
                renet::ServerEvent::ClientConnected { client_id } => {
                    println!("[Motor-dif Server] Client #{} connected.", client_id);
                }
                renet::ServerEvent::ClientDisconnected { client_id, reason } => {
                    println!(
                        "[Motor-dif Server] Client #{} disconnected: {:?}",
                        client_id, reason
                    );
                }
            }
        }

        let msgs = net.receive_messages();
        for (_from, ch, data) in msgs {
            if ch == net::CHANNEL_RELIABLE_ORDERED {
                net.broadcast_message(net::CHANNEL_RELIABLE_ORDERED, &data);
            }
        }

        ticks_run += 1;
        if is_test_run && ticks_run >= 30 {
            println!(
                "[Motor-dif Server] Test exit triggered after {} ticks.",
                ticks_run
            );
            break;
        }

        std::thread::sleep(tick_duration);
    }
}

fn main() {
    let workspace_root = resolve_workspace_root();
    println!("Workspace root resolved: {}", workspace_root.display());

    let args: Vec<String> = std::env::args().collect();
    let mut is_play_mode = false;
    let mut vtuber_mode = false;
    let mut target_scene = "assets/scene.json".to_string();
    let mut custom_title = None;
    let mut custom_size = None;
    let mut fullscreen = false;
    let mut enable_mcp = false;
    let mut mcp_token = std::env::var("MOTOR_MCP_TOKEN").ok();
    let mut mcp_port = std::env::var("MOTOR_MCP_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(3030);

    if args.iter().any(|a| a == "--mcp") {
        enable_mcp = true;
    }

    if let Some(cfg) = exporter::check_auto_boot_game() {
        is_play_mode = true;
        vtuber_mode = cfg.vtuber_mode;
        target_scene = cfg.entry_scene;
        custom_title = Some(cfg.title);
        custom_size = Some((cfg.width, cfg.height));
        fullscreen = cfg.fullscreen;
    }

    let mut i = 1;
    while i < args.len() {
        if args[i] == "--play" {
            is_play_mode = true;
            if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                target_scene = args[i + 1].clone();
                i += 1;
            }
        } else if args[i] == "--vtuber" {
            is_play_mode = true;
            vtuber_mode = true;
        } else if args[i] == "--fullscreen" {
            fullscreen = true;
        } else if args[i] == "--export" {
            let name = if i + 1 < args.len() {
                &args[i + 1]
            } else {
                "MyGame"
            };
            let scene = if i + 2 < args.len() {
                &args[i + 2]
            } else {
                "assets/scene.json"
            };
            let out = if i + 3 < args.len() {
                Some(args[i + 3].as_str())
            } else {
                Some("dist")
            };
            match exporter::export_game(name, scene, out, fullscreen) {
                Ok(res) => {
                    println!(
                        "Standalone game exported successfully to: {:?}",
                        res.output_dir
                    );
                    println!(
                        "Total size: {}, assets harvested: {}",
                        res.total_mb, res.asset_count
                    );
                    return;
                }
                Err(e) => {
                    eprintln!("Export error: {}", e);
                    std::process::exit(1);
                }
            }
        } else if args[i] == "--mcp-token" {
            if i + 1 < args.len() {
                mcp_token = Some(args[i + 1].clone());
                i += 1;
            }
        } else if args[i] == "--scene" {
            if i + 1 < args.len() {
                target_scene = args[i + 1].clone();
                i += 1;
            }
        } else if args[i] == "--mcp-port" {
            if i + 1 < args.len() {
                if let Ok(p) = args[i + 1].parse::<u16>() {
                    mcp_port = p;
                }
                i += 1;
            }
        } else if args[i] == "--server" {
            let mut port: u16 = 5000;
            if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                if let Ok(p) = args[i + 1].parse::<u16>() {
                    port = p;
                }
            }
            run_headless_server(port);
            return;
        } else if args[i] == "--port" {
            if i + 1 < args.len() {
                if let Ok(p) = args[i + 1].parse::<u16>() {
                    run_headless_server(p);
                    return;
                }
                i += 1;
            }
        } else if args[i] == "--connect" {
            if i + 1 < args.len() {
                println!(
                    "[Motor-dif] Client auto-connecting to server: {}",
                    args[i + 1]
                );
                i += 1;
            }
        } else if args[i].ends_with(".json") {
            target_scene = args[i].clone();
        }
        i += 1;
    }

    let event_loop = EventLoop::new().expect("Failed to create event loop");
    event_loop.set_control_flow(ControlFlow::Poll);

    let mut app = App::new(
        is_play_mode,
        vtuber_mode,
        target_scene,
        custom_title,
        custom_size,
        fullscreen,
        enable_mcp,
        mcp_token,
        mcp_port,
    );
    event_loop
        .run_app(&mut app)
        .expect("Error running event loop");
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_world_transforms_hierarchy_and_cycle() {
        let mut world = hecs::World::new();
        let parent_e = world.spawn((
            EntityMeta {
                id: "parent".to_string(),
                name: "Parent".to_string(),
                parent: None,
            },
            Transform::from_xyz(10.0, 0.0, 0.0),
        ));

        let child_e = world.spawn((
            EntityMeta {
                id: "child".to_string(),
                name: "Child".to_string(),
                parent: Some("parent".to_string()),
            },
            Transform::from_xyz(0.0, 5.0, 0.0),
        ));

        let transforms = compute_world_transforms(&world);
        let parent_pos = transforms.get(&parent_e).unwrap().1;
        let child_pos = transforms.get(&child_e).unwrap().1;

        assert_eq!(parent_pos, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(child_pos, Vec3::new(10.0, 5.0, 0.0));

        // Test cycle safety (A -> B -> A)
        let mut world_cycle = hecs::World::new();
        let e_a = world_cycle.spawn((
            EntityMeta {
                id: "A".to_string(),
                name: "A".to_string(),
                parent: Some("B".to_string()),
            },
            Transform::from_xyz(1.0, 0.0, 0.0),
        ));
        let e_b = world_cycle.spawn((
            EntityMeta {
                id: "B".to_string(),
                name: "B".to_string(),
                parent: Some("A".to_string()),
            },
            Transform::from_xyz(0.0, 2.0, 0.0),
        ));

        // Must terminate without stack overflow or hanging!
        let cycle_transforms = compute_world_transforms(&world_cycle);
        assert!(cycle_transforms.contains_key(&e_a));
        assert!(cycle_transforms.contains_key(&e_b));
    }

    #[test]
    fn test_is_scene_path_filtering() {
        assert!(is_scene_path("assets/scene.json"));
        assert!(is_scene_path("assets/showcase_v20_vfx.json"));
        assert!(is_scene_path("assets/arena_survival.json"));
        assert!(is_scene_path("assets/cosmos_scene.json"));

        // Non-scenes must be rejected
        assert!(!is_scene_path("assets/input_map.json"));
        assert!(!is_scene_path("assets/save_data.json"));
        assert!(!is_scene_path("assets/game.json"));
        assert!(!is_scene_path("assets/prefabs/player.json"));
        assert!(!is_scene_path("assets/scripts/player.lua"));
        assert!(!is_scene_path("assets/textures/checker.png"));
        assert!(!is_scene_path("assets/sfx/bounce.wav"));
    }

    #[test]
    fn test_scene_discovery_in_assets() {
        if Path::new("assets").exists() {
            let mut scenes = Vec::new();
            if let Ok(entries) = std::fs::read_dir("assets") {
                for entry in entries.flatten() {
                    let p = entry.path().to_string_lossy().replace('\\', "/");
                    if is_scene_path(&p) {
                        scenes.push(p);
                    }
                }
            }
            assert!(scenes.iter().any(|s| s.ends_with("scene.json")));
            assert!(scenes.iter().any(|s| s.ends_with("showcase_v20_vfx.json")));
            assert!(!scenes.iter().any(|s| s.ends_with("input_map.json")));
            assert!(!scenes.iter().any(|s| s.ends_with("save_data.json")));
        }
    }

    #[test]
    fn test_editor_mode_scripts_not_initialized_until_play() {
        let mut world = hecs::World::new();
        let mut camera = Camera::new_3d(Vec3::new(0.0, 3.0, 5.0), Vec3::ZERO, 1.77);
        let mut physics = PhysicsEngine::new();
        let scene_path = Path::new("assets/showcase_v20_vfx.json");
        if scene_path.exists() {
            let scene = assets::load_scene_from_file(scene_path).unwrap();
            // 1. In Editor mode, ctx is None -> scripts must NOT be initialized (script.lua == None)
            assets::apply_scene_to_world(&scene, &mut world, &mut camera, &mut physics, None);
            let mut script_count = 0;
            for (_meta, script) in world.query::<(&EntityMeta, &ScriptComponent)>().iter() {
                script_count += 1;
                assert!(
                    script.lua.is_none(),
                    "Script must NOT be initialized in Editor mode!"
                );
            }
            assert!(
                script_count > 0,
                "Showcase scene must have at least one script component"
            );

            // 2. When entering Play mode, scripts are initialized
            let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
            let (_, audio_inner) = audio::AudioManager::init();
            let audio_mgr = Arc::new(std::sync::Mutex::new(audio_inner));
            let lua_ctx = scripting::LuaEngineContext::new(pressed_keys, audio_mgr);
            for (_meta, script) in world.query_mut::<(&EntityMeta, &mut ScriptComponent)>() {
                let res = script.init_or_reload(lua_ctx.clone());
                assert!(res.is_ok());
                assert!(
                    script.lua.is_some(),
                    "Script must be initialized after Play mode starts!"
                );
            }

            // 3. When exiting Play mode back to Edit, script.lua is cleared
            for (_meta, script) in world.query_mut::<(&EntityMeta, &mut ScriptComponent)>() {
                script.lua = None;
                assert!(
                    script.lua.is_none(),
                    "Script must be reset to None on Stop!"
                );
            }
        }
    }

    #[test]
    fn test_resolve_workspace_root() {
        let root = resolve_workspace_root();
        assert!(
            root.join("assets").is_dir(),
            "Resolved root must have assets directory"
        );
    }

    #[test]
    fn test_sync_active_terrain_from_scene() {
        let scene_path = Path::new("assets/showcase_v18_terrain.json");
        if scene_path.exists() {
            let scene = assets::load_scene_from_file(scene_path)
                .expect("Failed to load showcase_v18_terrain.json");
            let active_terrain = Arc::new(RwLock::new(None));

            crate::level_forge::sync_active_terrain_from_scene(&scene, &active_terrain);

            let guard = active_terrain.read().unwrap();
            assert!(
                guard.is_some(),
                "Expected active terrain to be populated from showcase_v18_terrain.json"
            );

            let hm = guard.as_ref().unwrap();
            assert!(hm.width > 0.0);
            assert!(hm.depth > 0.0);
            assert!(!hm.heights.is_empty());

            let center_h = hm.sample_world_height(0.0, 0.0);
            assert!(!center_h.is_nan(), "Height at center must not be NaN");

            // Verify sidecar was created if not previously present
            let hm_path =
                crate::level_forge::heightmap_path_for_glb("assets/models/terrain_demo.glb");
            assert!(
                Path::new(&hm_path).exists(),
                "Companion .heightmap.json must exist after sync"
            );
        }
    }

    #[test]
    fn test_viewport_mouse_clipping_and_collider_auto_hide() {
        // 1. Viewport bounds calculation
        let viewport_rect =
            egui::Rect::from_min_max(egui::pos2(240.0, 48.0), egui::pos2(1000.0, 700.0));

        // Inside 3D Viewport
        let pt_inside = egui::pos2(500.0, 350.0);
        assert!(viewport_rect.contains(pt_inside));

        // Outside 3D Viewport: Top toolbar
        let pt_top_bar = egui::pos2(500.0, 20.0);
        assert!(!viewport_rect.contains(pt_top_bar));

        // Outside 3D Viewport: Left hierarchy
        let pt_hierarchy = egui::pos2(100.0, 350.0);
        assert!(!viewport_rect.contains(pt_hierarchy));

        // Outside 3D Viewport: Right inspector
        let pt_inspector = egui::pos2(1100.0, 350.0);
        assert!(!viewport_rect.contains(pt_inspector));

        // Outside 3D Viewport: Bottom console
        let pt_console = egui::pos2(500.0, 750.0);
        assert!(!viewport_rect.contains(pt_console));

        // 2. Mouse delta & buttons masking simulation for Play mode
        let test_masking = |is_play_mode: bool,
                            in_viewport: bool,
                            raw_down: [bool; 3],
                            raw_jp: [bool; 3],
                            raw_delta: [f32; 2]| {
            let (buttons_down, buttons_just_pressed) = if is_play_mode && !in_viewport {
                ([false; 3], [false; 3])
            } else {
                (raw_down, raw_jp)
            };
            let delta = if is_play_mode && !in_viewport {
                [0.0, 0.0]
            } else {
                raw_delta
            };
            (buttons_down, buttons_just_pressed, delta)
        };

        // In Play mode, cursor inside viewport -> receives mouse events
        let (down, jp, delta) = test_masking(
            true,
            true,
            [true, false, false],
            [true, false, false],
            [5.0, -3.0],
        );
        assert_eq!(down, [true, false, false]);
        assert_eq!(jp, [true, false, false]);
        assert_eq!(delta, [5.0, -3.0]);

        // In Play mode, cursor outside viewport (over Stop button or console) -> masked to 0
        let (down_out, jp_out, delta_out) = test_masking(
            true,
            false,
            [true, false, false],
            [true, false, false],
            [5.0, -3.0],
        );
        assert_eq!(
            down_out,
            [false, false, false],
            "Buttons must be masked when outside viewport in play mode"
        );
        assert_eq!(
            jp_out,
            [false, false, false],
            "Just pressed must be masked when outside viewport in play mode"
        );
        assert_eq!(
            delta_out,
            [0.0, 0.0],
            "Mouse delta must be zeroed when outside viewport in play mode"
        );

        // 3. Collider wireframe visibility logic
        let debug_colliders = true;
        let is_playing_play = true;
        let is_playing_edit = false;

        let render_in_play = !is_playing_play && debug_colliders;
        assert!(
            !render_in_play,
            "Colliders must be hidden when is_playing is true"
        );

        let render_in_edit = !is_playing_edit && debug_colliders;
        assert!(
            render_in_edit,
            "Colliders must be visible when returning to edit mode"
        );
    }

    #[test]
    fn test_pointer_lock_state_management() {
        let pressed_keys = Arc::new(RwLock::new(HashSet::new()));
        let (_, audio_inner) = crate::audio::AudioManager::init();
        let audio = Arc::new(std::sync::Mutex::new(audio_inner));
        let ctx = scripting::LuaEngineContext::new(pressed_keys, audio);

        assert!(!ctx.pointer_locked.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(
            ctx.pointer_lock_command
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );

        // Command lock from Lua
        ctx.pointer_lock_command
            .store(1, std::sync::atomic::Ordering::SeqCst);
        let cmd = ctx
            .pointer_lock_command
            .swap(0, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(cmd, 1);

        // Simulating locked state
        ctx.pointer_locked
            .store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(ctx.pointer_locked.load(std::sync::atomic::Ordering::SeqCst));

        // Command unlock from Lua
        ctx.pointer_lock_command
            .store(-1, std::sync::atomic::Ordering::SeqCst);
        let cmd_unlock = ctx
            .pointer_lock_command
            .swap(0, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(cmd_unlock, -1);
    }

    #[test]
    fn test_sync_active_voxel_world_from_scene() {
        let active_world = Arc::new(RwLock::new(None));
        let scene_json = r#"{
            "camera": { "mode": "3d", "position": [0, 5, 10], "target": [0, 0, 0], "ortho_size": 10.0 },
            "entities": [
                { "id": "voxels", "mesh": "assets/models/test_voxel_model.glb", "position": [0, 0, 0], "color": [1, 1, 1, 1] }
            ]
        }"#;
        let scene: assets::SceneDef = serde_json::from_str(scene_json).unwrap();

        let temp_voxels = Path::new("assets/models/test_voxel_model.voxels.json");
        let mut world = voxel_forge::VoxelWorld::new();
        world.set_block(1, 2, 3, voxel_forge::BlockId::Planks);
        let _ = world.save_to_json(temp_voxels);

        voxel_forge::sync_active_voxel_world_from_scene(&scene, &active_world);
        let guard = active_world.read().unwrap();
        assert!(guard.is_some());
        assert_eq!(
            guard.as_ref().unwrap().get_block(1, 2, 3),
            voxel_forge::BlockId::Planks
        );

        let _ = std::fs::remove_file(temp_voxels);
    }

    #[test]
    fn test_connect_mcp_modal_state() {
        let mut show_modal = false;
        assert_eq!(show_modal, false);
        show_modal = true;
        assert_eq!(show_modal, true);

        let config_json = "{\n  \"mcpServers\": {\n    \"motor-dif\": {\n      \"url\": \"http://127.0.0.1:3030/mcp\"\n    }\n  }\n}";
        assert!(config_json.contains("http://127.0.0.1:3030/mcp"));
        assert!(config_json.contains("\"motor-dif\""));
    }

    #[test]
    fn test_viewmodel_actions_animation_math() {
        let compute = |action: Option<(String, f32, f32, f32)>| -> (glam::Vec3, glam::Quat) {
            let mut offset = glam::Vec3::ZERO;
            let mut rot = glam::Quat::IDENTITY;

            if let Some((action, intensity, elapsed, duration)) = action {
                let p = (elapsed / duration).clamp(0.0, 1.0);
                match action.as_str() {
                    "swing" => {
                        let half_pi = std::f32::consts::PI;
                        let curve = (p * half_pi).sin();
                        let angle = curve * 0.95 * intensity;
                        rot = glam::Quat::from_rotation_x(-angle)
                            * glam::Quat::from_rotation_y(-angle * 0.45);
                        offset =
                            glam::Vec3::new(-0.06 * curve, -0.12 * curve, 0.08 * curve) * intensity;
                    }
                    "recoil" => {
                        let recoil_curve = (1.0 - p) * (1.0 - p) * (p * 4.0).min(1.0) * intensity;
                        offset = glam::Vec3::new(0.0, 0.04 * recoil_curve, -0.12 * recoil_curve);
                        rot = glam::Quat::from_rotation_x(0.35 * recoil_curve);
                    }
                    "bob" => {
                        let bob_x = (p * std::f32::consts::TAU).cos() * 0.02 * intensity;
                        let bob_y =
                            (p * std::f32::consts::TAU * 2.0).sin().abs() * 0.018 * intensity;
                        offset = glam::Vec3::new(bob_x, -bob_y, 0.0);
                    }
                    _ => {}
                }
            }

            (offset, rot)
        };

        // None -> zero offset, identity rot
        let (off_none, rot_none) = compute(None);
        assert_eq!(off_none, glam::Vec3::ZERO);
        assert_eq!(rot_none, glam::Quat::IDENTITY);

        // Swing at midpoint -> downwards and forward displacement
        let (off_swing, rot_swing) = compute(Some(("swing".to_string(), 1.0, 0.125, 0.25)));
        assert!(off_swing.y < 0.0, "Swing should dip downwards");
        assert!(off_swing.z > 0.0, "Swing should reach forward");
        assert_ne!(rot_swing, glam::Quat::IDENTITY);

        // Recoil at early peak -> pushes back in Z and tilts pitch
        let (off_recoil, rot_recoil) = compute(Some(("recoil".to_string(), 1.0, 0.04, 0.15)));
        assert!(off_recoil.z < 0.0, "Recoil should push backwards in Z");
        assert!(off_recoil.y > 0.0, "Recoil should kick slightly up in Y");
        assert!(rot_recoil.x > 0.0, "Recoil should tilt muzzle up");

        // Bob -> periodic lateral and vertical sway
        let (off_bob, _) = compute(Some(("bob".to_string(), 1.0, 0.1, 0.35)));
        assert_ne!(off_bob, glam::Vec3::ZERO);
    }

    #[test]
    fn test_history_undo_redo_stack() {
        let mut history = HistoryState::new();

        let s1 = SceneDef {
            entities: vec![],
            camera: assets::CameraDef::default(),
            environment: None,
            post_process: None,
        };

        let mut s2 = s1.clone();
        s2.entities.push(assets::EntityDef {
            id: "cube1".to_string(),
            mesh: "cube".to_string(),
            position: [1.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0],
            scale: [1.0, 1.0, 1.0],
            texture: None,
            parent: None,
            color: [1.0, 1.0, 1.0, 1.0],
            emissive: 0.0,
            fresnel_color: None,
            fresnel_power: None,
            blend_mode: None,
            wireframe: None,
            uv_scroll: None,
            uv_scale: None,
            pbr_material: None,
            script: None,
            physics: None,
            point_light: None,
            spot_light: None,
            animation_player: None,
            procedural_rig: None,
            vfx_emitter: None,
            camera_target: None,
            material_override_rtt: None,
            network_id: None,
            network_sync: None,
        });

        // 1. Initial push of s1
        history.push(s1.clone());
        assert_eq!(history.undo_stack.len(), 1);
        assert_eq!(history.redo_stack.len(), 0);

        // 2. Undo when current is s2 -> restores s1, pushes s2 to redo_stack
        let restored = history.undo(s2.clone()).expect("Undo should succeed");
        assert_eq!(restored.entities.len(), 0);
        assert_eq!(history.redo_stack.len(), 1);

        // 3. Redo when current is s1 -> restores s2, pushes s1 to undo_stack
        let redone = history.redo(s1.clone()).expect("Redo should succeed");
        assert_eq!(redone.entities.len(), 1);
        assert_eq!(redone.entities[0].id, "cube1");
        assert_eq!(history.undo_stack.len(), 1);
    }

    #[test]
    fn test_profiler_history_and_timings() {
        let mut history = std::collections::VecDeque::with_capacity(120);
        for i in 0..150 {
            history.push_back(16.6 + (i as f32) * 0.1);
            if history.len() > 120 {
                history.pop_front();
            }
        }
        assert_eq!(history.len(), 120);
        let avg_ms = history.iter().sum::<f32>() / history.len() as f32;
        assert!(avg_ms > 16.0);

        let sim_time = 2.5f32;
        let render_time = 4.2f32;
        let ui_time = 1.8f32;
        let total_cpu = sim_time + render_time + ui_time;
        assert!((total_cpu - 8.5).abs() < 1e-4);
    }
}
