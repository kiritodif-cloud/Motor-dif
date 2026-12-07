use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};

use crate::assets::{load_scene_from_file, CameraDef, EntityDef};
use crate::lua_lint::{format_diagnostics, lint_lua_file, lint_lua_source, LintDiagnostic};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldInspection {
    pub camera: CameraDef,
    pub entities: Vec<EntityDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineLogsResponse {
    pub fps: f32,
    pub logs: Vec<String>,
    pub lua_errors: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneTreeNode {
    pub id: String,
    pub mesh: String,
    pub parent: Option<String>,
    pub components: Vec<String>,
    pub children: Vec<SceneTreeNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneTreeResponse {
    pub selected_entity: Option<String>,
    pub root_nodes: Vec<SceneTreeNode>,
    pub total_entities: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerformanceStatsResponse {
    pub fps: f32,
    pub frame_time_ms: f32,
    pub entities: usize,
    pub draw_calls: usize,
    pub active_particles: usize,
    pub physics_bodies: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetStatusResponse {
    pub role: String,
    pub peer_count: usize,
    pub rtt_ms: f64,
    pub tx_bytes_sec: f64,
    pub rx_bytes_sec: f64,
    pub active_replicated_entities: usize,
}

pub enum McpCommand {
    InspectWorld {
        respond_to: oneshot::Sender<WorldInspection>,
    },
    UpsertEntity {
        entity: EntityDef,
        respond_to: oneshot::Sender<Result<String, String>>,
    },
    GetEngineLogs {
        respond_to: oneshot::Sender<EngineLogsResponse>,
    },
    GetConsoleLogs {
        filter: Option<String>,
        limit: Option<usize>,
        respond_to: oneshot::Sender<Vec<String>>,
    },
    GetSceneTree {
        respond_to: oneshot::Sender<SceneTreeResponse>,
    },
    GetPerformanceStats {
        respond_to: oneshot::Sender<PerformanceStatsResponse>,
    },
    CaptureViewport {
        respond_to: oneshot::Sender<Result<String, String>>,
    },
    DeleteEntity {
        id: String,
        respond_to: oneshot::Sender<Result<String, String>>,
    },
    SetCamera {
        mode: Option<String>,
        position: Option<[f32; 3]>,
        target: Option<[f32; 3]>,
        ortho_size: Option<f32>,
        respond_to: oneshot::Sender<Result<String, String>>,
    },
    LoadScene {
        path: String,
        respond_to: oneshot::Sender<Result<Value, String>>,
    },
    SetPlayMode {
        playing: Option<bool>,
        mode: Option<String>,
        respond_to: oneshot::Sender<Result<Value, String>>,
    },
    StepSimulation {
        dt: f32,
        respond_to: oneshot::Sender<Result<String, String>>,
    },
    RunLuaSnippet {
        code: String,
        respond_to: oneshot::Sender<Result<String, String>>,
    },
    SaveScene {
        path: Option<String>,
        respond_to: oneshot::Sender<Result<String, String>>,
    },
    SpawnPrefab {
        name: String,
        position: [f32; 3],
        respond_to: oneshot::Sender<Result<String, String>>,
    },
    SavePrefab {
        entity_id: String,
        name: String,
        respond_to: oneshot::Sender<Result<String, String>>,
    },
    SelectEntity {
        id: String,
        respond_to: oneshot::Sender<Result<String, String>>,
    },
    ForgeCreateModel {
        recipe: crate::modeler::ModelRecipe,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    ForgeBakeGlb {
        recipe: crate::modeler::ModelRecipe,
        output_name: String,
        insert_in_scene: bool,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    ForgeCaptureTurnaround {
        angle: String,
        respond_to: oneshot::Sender<Result<String, String>>,
    },
    ForgeCreateTexture {
        style: String,
        filename: String,
        size: u32,
        seed: u32,
        color_tint: [f32; 4],
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    ModelerMeshOp {
        operation: String,
        recipe: Option<crate::modeler::ModelRecipe>,
        width: f32,
        iterations: u32,
        smooth: bool,
        params: serde_json::Value,
        output_name: Option<String>,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    GeneratePbrTexture {
        name: String,
        preset: String,
        base_color: [f32; 3],
        seed: u32,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    GenerateMusicTrack {
        name: String,
        preset: String,
        bpm: f32,
        bars: u32,
        seed: u32,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    ForgeCreateMusic {
        preset: Option<String>,
        recipe: Option<crate::music_forge::MusicRecipe>,
        bake_path: Option<String>,
        play_now: bool,
        intensity: Option<f32>,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    SetMusicIntensity {
        intensity: f32,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    ForgeGenerateTerrain {
        recipe: crate::level_forge::TerrainRecipe,
        output_name: String,
        insert_in_scene: bool,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    ForgeGenerateDungeon {
        recipe: crate::level_forge::DungeonRecipe,
        insert_in_scene: bool,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    ForgeScatterProps {
        recipe: crate::level_forge::ScatterRecipe,
        terrain_recipe: Option<crate::level_forge::TerrainRecipe>,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    ForgeCreateRiggedCharacter {
        preset: String,
        id_prefix: String,
        position: [f32; 3],
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    ForgeSpawnVfx {
        preset: Option<String>,
        recipe: Option<crate::vfx_forge::VfxRecipe>,
        position: Option<[f32; 3]>,
        attach_to_entity: Option<String>,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    ForgeCreateVoxelWorld {
        width_chunks: usize,
        depth_chunks: usize,
        seed: u64,
        terrain_type: String,
        name: String,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    ForgeCreateSmoothWorld {
        width_chunks: i32,
        depth_chunks: i32,
        seed: u32,
        name: String,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    ForgeSpawnController {
        controller_type: String,
        entity_id: String,
        position: [f32; 3],
        voxel_collision: bool,
        speed: Option<f32>,
        jump_force: Option<f32>,
        overwrite: bool,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    FindPath {
        from: [f32; 3],
        to: [f32; 3],
        max_steps: Option<usize>,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    ConfigureRtt {
        target_id: String,
        width: u32,
        height: u32,
        camera_entity: Option<String>,
        display_entity: Option<String>,
        fov: Option<f32>,
        update_hz: Option<f32>,
        as_emissive: Option<bool>,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    GetNetStatus {
        respond_to: oneshot::Sender<NetStatusResponse>,
    },
    GetFrameMetrics {
        respond_to: oneshot::Sender<serde_json::Value>,
    },
    RunBenchmark {
        name: String,
        iterations: usize,
        respond_to: oneshot::Sender<Result<serde_json::Value, String>>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl JsonRpcResponse {
    pub fn success(id: Option<Value>, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn error(id: Option<Value>, code: i32, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
                data: None,
            }),
        }
    }
}

pub fn mcp_param_error(tool: &str, field: &str, expected_json: &str) -> String {
    format!(
        "Invalid or missing parameter '{}' for tool '{}'. Expected minimal valid JSON:\n{}",
        field, tool, expected_json
    )
}

fn lint_result_json(label: &str, diags: &[LintDiagnostic]) -> Value {
    let error_count = diags.iter().filter(|d| d.severity == "error").count();
    let warning_count = diags.iter().filter(|d| d.severity == "warning").count();
    json!({
        "label": label,
        "error_count": error_count,
        "warning_count": warning_count,
        "diagnostics": diags,
        "text": format_diagnostics(label, diags)
    })
}

fn smoke_test_scene_json(path: &str) -> Result<Value, String> {
    let absolute = crate::path_safety::resolve_relative(path)?;
    let scene = load_scene_from_file(&absolute)?;
    let mut script_reports = Vec::new();
    let mut error_count = 0usize;
    let mut warning_count = 0usize;
    let mut player_controller_candidates = Vec::new();

    for entity in &scene.entities {
        let Some(script_path) = entity.script.as_deref() else {
            continue;
        };
        let diags = crate::path_safety::resolve_relative(script_path)
            .map_err(|e| e)
            .and_then(|script_abs| lint_lua_file(&script_abs.to_string_lossy()))
            .unwrap_or_else(|e| {
                vec![LintDiagnostic {
                    code: "LUA000_FILE_ERROR",
                    severity: "error",
                    line: 0,
                    column: 0,
                    message: e,
                    hint: "Check the script path referenced by the scene".to_string(),
                }]
            });
        error_count += diags.iter().filter(|d| d.severity == "error").count();
        warning_count += diags.iter().filter(|d| d.severity == "warning").count();
        let looks_like_player = entity.id.to_ascii_lowercase().contains("player")
            || script_path.to_ascii_lowercase().contains("controller");
        if looks_like_player {
            player_controller_candidates.push(entity.id.clone());
        }
        script_reports.push(lint_result_json(script_path, &diags));
    }

    Ok(json!({
        "path": path,
        "entities": scene.entities.len(),
        "scripts_checked": script_reports.len(),
        "error_count": error_count,
        "warning_count": warning_count,
        "player_controller_candidates": player_controller_candidates,
        "scripts": script_reports
    }))
}

fn sanitize_arg_field(
    args: &mut Value,
    tool: &str,
    key: &str,
    relative: bool,
    extensions: &[&str],
) -> Result<(), String> {
    let Some(value) = args.get(key).and_then(|v| v.as_str()) else {
        return Ok(());
    };
    let safe = if relative {
        crate::path_safety::validate_relative(value, extensions)
    } else {
        crate::path_safety::validate_name(value, extensions)
    }
    .map_err(|e| mcp_param_error(tool, key, &format!("Safe value: {}", e)))?;
    args[key] = json!(safe);
    Ok(())
}

/// Rewrites untrusted path arguments to validated workspace-relative values
/// before any tool handler runs. Returns `-32602` errors on traversal attempts.
fn sanitize_tool_paths(tool: &str, args: &mut Value) -> Result<(), String> {
    match tool {
        "export_game" => {
            sanitize_arg_field(args, tool, "title", false, &[])?;
            sanitize_arg_field(args, tool, "game_name", false, &[])?;
            sanitize_arg_field(args, tool, "scene_path", true, &["json"])?;
            sanitize_arg_field(args, tool, "entry_scene", true, &["json"])?;
            sanitize_arg_field(args, tool, "output_dir", true, &[])?;
        }
        "load_scene" | "save_scene" | "new_scene_from_template" | "smoke_test_scene" => {
            sanitize_arg_field(args, tool, "path", true, &["json"])?;
            sanitize_arg_field(args, tool, "save_path", true, &["json"])?;
        }
        "lint_lua" => sanitize_arg_field(args, tool, "path", true, &["lua"])?,
        "spawn_prefab" | "save_prefab" => sanitize_arg_field(args, tool, "name", false, &[])?,
        "forge_bake_glb" | "forge_generate_terrain" | "forge_create_voxel_world" | "forge_create_smooth_world" => {
            sanitize_arg_field(args, tool, "output_name", false, &[])?;
            sanitize_arg_field(args, tool, "name", false, &[])?;
        }
        "forge_create_texture" => sanitize_arg_field(args, tool, "filename", false, &[])?,
        "forge_create_music" => sanitize_arg_field(args, tool, "bake_path", true, &["wav"])?,
        "forge_spawn_controller" => sanitize_arg_field(args, tool, "entity_id", false, &[])?,
        "upsert_entity" => {
            if let Some(entity) = args.get_mut("entity") {
                sanitize_arg_field(entity, tool, "mesh", true, &[])?;
                sanitize_arg_field(entity, tool, "texture", true, &[])?;
                sanitize_arg_field(entity, tool, "script", true, &["lua"])?;
            }
        }
        "forge_scatter_props" => {
            if let Some(recipe) = args.get_mut("recipe") {
                sanitize_arg_field(recipe, tool, "prefab_or_mesh", true, &[])?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub const ENGINE_DOCS: &str = include_str!("../AGENT_GUIDE.md");

pub fn extract_doc_topic(full_docs: &str, topic: &str) -> String {
    let t = topic.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("all") {
        return full_docs.to_string();
    }
    let header_lower = format!("## {}", t.to_ascii_lowercase());

    let mut found_start = None;
    for (byte_offset, _) in full_docs.match_indices("## ") {
        let line = &full_docs[byte_offset..];
        let line_end = line.find('\n').unwrap_or(line.len());
        let current_header = line[..line_end].trim();
        if current_header.to_ascii_lowercase() == header_lower {
            found_start = Some(byte_offset);
            break;
        }
    }

    if let Some(start) = found_start {
        let remainder = &full_docs[start..];
        let first_nl = remainder.find('\n').unwrap_or(remainder.len());
        let body = &remainder[first_nl..];
        if let Some(next_header) = body.find("\n## ") {
            let section_end = first_nl + next_header;
            remainder[..section_end].trim().to_string()
        } else {
            remainder.trim().to_string()
        }
    } else {
        format!(
            "Error: Topic '{}' not found in engine documentation. Available topics: quickstart, scene_json, lua_core, lua_ui, lua_vfx_audio, lua_ai_rig, mcp_workflow, all",
            t
        )
    }
}

pub async fn handle_jsonrpc(
    cmd_tx: &mpsc::Sender<McpCommand>,
    req: JsonRpcRequest,
) -> Option<JsonRpcResponse> {
    let id = req.id.clone();

    match req.method.as_str() {
        "initialize" => Some(JsonRpcResponse::success(
            id,
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "motor-dif-mcp",
                    "version": "0.1.0"
                }
            }),
        )),
        "notifications/initialized" => None,
        "ping" => Some(JsonRpcResponse::success(id, json!({}))),
        "tools/list" => Some(JsonRpcResponse::success(
            id,
            json!({
                "tools": [
                    {
                        "name": "get_engine_docs",
                        "description": "CALL THIS FIRST before writing Lua scripts or scene JSONs. Returns compact, token-efficient API signatures and examples so you don't need to inspect engine source files.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "topic": {
                                    "type": "string",
                                    "enum": ["all", "quickstart", "scene_json", "lua_core", "lua_ui", "lua_vfx_audio", "lua_ai_rig", "mcp_workflow"],
                                    "description": "Topic section to retrieve ('all', 'quickstart', 'scene_json', 'lua_core', 'lua_ui', 'lua_vfx_audio', 'lua_ai_rig', 'mcp_workflow'). Default: 'all'"
                                }
                            }
                        }
                    },
                    {
                        "name": "inspect_world",
                        "description": "Devuelve la camara y todas las entidades actuales del mundo en formato JSON",
                        "inputSchema": {
                            "type": "object",
                            "properties": {}
                        }
                    },
                    {
                        "name": "upsert_entity",
                        "description": "Crea o modifica una entidad 2D/3D en tiempo real en la escena activa",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string", "description": "ID unico de la entidad" },
                                "mesh": { "type": "string", "description": "Tipo de malla ('cube', 'quad' o ruta a archivo glb)" },
                                "position": {
                                    "type": "array",
                                    "items": { "type": "number" },
                                    "minItems": 3,
                                    "maxItems": 3,
                                    "description": "Coordenadas [x, y, z]"
                                },
                                "rotation": {
                                    "type": "array",
                                    "items": { "type": "number" },
                                    "minItems": 3,
                                    "maxItems": 3,
                                    "description": "Angulos de Euler en radianes [rx, ry, rz]"
                                },
                                "scale": {
                                    "type": "array",
                                    "items": { "type": "number" },
                                    "minItems": 3,
                                    "maxItems": 3,
                                    "description": "Escala [sx, sy, sz]"
                                },
                                "color": {
                                    "type": "array",
                                    "items": { "type": "number" },
                                    "minItems": 4,
                                    "maxItems": 4,
                                    "description": "Color RGBA normalizado [r, g, b, a]"
                                },
                                "texture": { "type": "string", "description": "Ruta a textura difusa" },
                                "uv_scale": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2, "description": "Escala UV [u, v]" },
                                "pbr_material": { "type": "object", "description": "Material PBR (normal_map, metallic_roughness_map, emissive_map, metallic, roughness, normal_scale, emissive_intensity)" },
                                "spot_light": { "type": "object", "description": "Foco SpotLight (color, intensity, radius, direction, inner_angle, outer_angle)" }
                            },
                            "required": ["id", "mesh", "position", "color"]
                        }
                    },
                    {
                        "name": "get_engine_logs",
                        "description": "Devuelve los ultimos logs de ejecucion, posibles errores de scripts y FPS del motor",
                        "inputSchema": {
                            "type": "object",
                            "properties": {}
                        }
                    },
                    {
                        "name": "capture_viewport",
                        "description": "Captura un fotograma del viewport actual del motor y devuelve la imagen en formato nativo PNG Base64",
                        "inputSchema": {
                            "type": "object",
                            "properties": {}
                        }
                    },
                    {
                        "name": "export_game",
                        "description": "Export the current or specified game scene into a standalone distribution folder with executable, config and harvested assets.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "title": { "type": "string", "description": "Title of the exported game" },
                                "game_name": { "type": "string", "description": "Alias for title" },
                                "scene_path": { "type": "string", "description": "Path to the entry scene (e.g. 'assets/scene.json')" },
                                "entry_scene": { "type": "string", "description": "Alias for scene_path" },
                                "output_dir": { "type": "string", "description": "Destination directory (e.g. 'dist/my_game')" },
                                "fullscreen": { "type": "boolean", "description": "Whether to start the standalone game in fullscreen" }
                            },
                            "required": ["title"]
                        }
                    },
                    {
                        "name": "get_console_logs",
                        "description": "Retorna los ultimos logs filtrados de la consola del motor",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "filter": { "type": "string", "enum": ["all", "error", "lua", "mcp"], "description": "Filtro de logs ('all', 'error', 'lua', 'mcp')" },
                                "limit": { "type": "integer", "description": "Numero maximo de logs a retornar (por defecto 50)" }
                            }
                        }
                    },
                    {
                        "name": "get_scene_tree",
                        "description": "Retorna la jerarquia completa de la escena en formato arbol JSON y entidad seleccionada",
                        "inputSchema": {
                            "type": "object",
                            "properties": {}
                        }
                    },
                    {
                        "name": "get_performance_stats",
                        "description": "Retorna metricas en tiempo real: fps, frame_time_ms, entities, draw_calls, active_particles, physics_bodies",
                        "inputSchema": {
                            "type": "object",
                            "properties": {}
                        }
                    },
                    {
                        "name": "delete_entity",
                        "description": "Elimina una entidad del mundo ECS y sus fisicas en tiempo real",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string", "description": "ID de la entidad a eliminar" }
                            },
                            "required": ["id"]
                        }
                    },
                    {
                        "name": "set_camera",
                        "description": "Controla la camara del motor (modo 2D/3D, posicion, objetivo y tamano ortografico)",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "mode": { "type": "string", "enum": ["3d", "2d"], "description": "Modo de camara ('3d' o '2d')" },
                                "position": {
                                    "type": "array",
                                    "items": { "type": "number" },
                                    "minItems": 3,
                                    "maxItems": 3,
                                    "description": "Posicion [x, y, z]"
                                },
                                "target": {
                                    "type": "array",
                                    "items": { "type": "number" },
                                    "minItems": 3,
                                    "maxItems": 3,
                                    "description": "Punto objetivo [x, y, z]"
                                },
                                "ortho_size": { "type": "number", "description": "Tamano ortografico (modo 2D)" }
                            }
                        }
                    },
                    {
                        "name": "load_scene",
                        "description": "Carga una escena .json desde assets/ en el editor, deteniendo la simulacion previa si estaba activa",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "path": { "type": "string", "description": "Ruta de la escena ('assets/<nombre>.json' o '<nombre>.json')" }
                            },
                            "required": ["path"]
                        }
                    },
                    {
                        "name": "set_play_mode",
                        "description": "Inicia o detiene la simulacion de juego ('playing': true o false, o 'mode': 'play' | 'stop')",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "playing": { "type": "boolean", "description": "true para iniciar simulacion (Play), false para detener (Stop)" },
                                "mode": { "type": "string", "enum": ["play", "pause", "stop"], "description": "Modo deseado alternativo ('play', 'stop', 'pause')" }
                            }
                        }
                    },
                    {
                        "name": "step_simulation",
                        "description": "Ejecuta un paso determinista del motor por el delta time especificado",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "dt": { "type": "number", "description": "Paso de tiempo en segundos (por defecto 0.01666)" }
                            }
                        }
                    },
                    {
                        "name": "run_lua_snippet",
                        "description": "Ejecuta un fragmento de codigo Lua en caliente sobre el motor y devuelve el resultado",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "code": { "type": "string", "description": "Codigo Lua a evaluar" }
                            },
                            "required": ["code"]
                        }
                    },
                    {
                        "name": "save_scene",
                        "description": "Persiste la escena actual a un archivo JSON en disco",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "path": { "type": "string", "description": "Ruta del archivo (por defecto 'assets/scene.json')" }
                            }
                        }
                    },
                    {
                        "name": "spawn_prefab",
                        "description": "Instancia un prefab desde assets/prefabs/<name>.prefab.json o .json en la posicion indicada",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string", "description": "Nombre del prefab (ej. 'bouncing_orb')" },
                                "x": { "type": "number", "description": "Posicion X" },
                                "y": { "type": "number", "description": "Posicion Y" },
                                "z": { "type": "number", "description": "Posicion Z" }
                            },
                            "required": ["name"]
                        }
                    },
                    {
                        "name": "save_prefab",
                        "description": "Guarda una entidad y todos sus hijos en assets/prefabs/<name>.prefab.json",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "entity_id": { "type": "string", "description": "ID de la entidad raiz a guardar como prefab" },
                                "name": { "type": "string", "description": "Nombre del archivo de prefab sin extension" }
                            },
                            "required": ["entity_id", "name"]
                        }
                    },
                    {
                        "name": "select_entity",
                        "description": "Selecciona una entidad por ID en el editor activo para inspeccionar y mostrar sus gizmos",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string", "description": "ID de la entidad a seleccionar" }
                            },
                            "required": ["id"]
                        }
                    },
                    {
                        "name": "new_scene_from_template",
                        "description": "Genera una nueva escena a partir de una plantilla lista para usar ('empty_3d', 'top_down_2d', 'platformer_3d', 'space_arena') y la guarda en disco",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "template_name": {
                                    "type": "string",
                                    "enum": ["empty_3d", "top_down_2d", "platformer_3d", "space_arena"],
                                    "description": "Nombre de la plantilla ('empty_3d', 'top_down_2d', 'platformer_3d', 'space_arena')"
                                },
                                "save_path": {
                                    "type": "string",
                                    "description": "Ruta de guardado (por defecto 'assets/scene.json')"
                                }
                            },
                            "required": ["template_name"]
                        }
                    },
                    {
                        "name": "forge_create_model",
                        "description": "Crea o actualiza un modelo procedural 3D en el Asset Forge a partir de una receta parametrica y/o SDF",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "recipe": {
                                    "type": "object",
                                    "description": "Receta con nombre, partes, nodos SDF y modificadores globales"
                                }
                            },
                            "required": ["recipe"]
                        }
                    },
                    {
                        "name": "forge_bake_glb",
                        "description": "Hornea una receta de Asset Forge a un archivo binario glTF 2.0 (.glb) con Vertex Colors e inserta opcionalmente en la escena",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "recipe": {
                                    "type": "object",
                                    "description": "Receta del modelo (opcional si se usa la receta activa)"
                                },
                                "output_name": {
                                    "type": "string",
                                    "description": "Nombre del archivo a generar en assets/models/<output_name>.glb"
                                },
                                "insert_in_scene": {
                                    "type": "boolean",
                                    "description": "Si es true, instancia el modelo horneado como entidad en la escena activa"
                                }
                            },
                            "required": ["output_name"]
                        }
                    },
                    {
                        "name": "modeler_mesh_op",
                        "description": "Aplica operadores de malla puros (mirror_x, bevel, subdivide, taper, bend, inset_extrude, sweep_tube, normalize, auto_uv, bake_ao, auto_smooth, weld, array_linear, array_radial, loft, decimate, sdf_boolean, run_pipeline) y hornea opcionalmente a .glb con material PBR",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "operation": { "type": "string", "enum": ["mirror_x", "bevel", "subdivide", "taper", "bend", "inset_extrude", "sweep_tube", "normalize", "auto_uv", "bake_ao", "auto_smooth", "weld", "array_linear", "array_radial", "loft", "decimate", "sdf_boolean", "taubin_smooth", "paint_gradient", "paint_sss_blush", "bake_ao_tinted", "run_pipeline"], "description": "Operador de malla" },
                                "recipe": { "type": "object", "description": "Receta de modeler opcional (usa la activa si se omite; soporta global_modifiers y sdf_nodes)" },
                                "width": { "type": "number", "description": "Ancho del biselado para 'bevel' (ej. 0.06)" },
                                "iterations": { "type": "integer", "description": "Iteraciones para 'subdivide' (max 2)" },
                                "smooth": { "type": "boolean", "description": "Suavizado para 'subdivide'" },
                                "axis": { "type": "string", "description": "Eje principal ('x', 'y', 'z') para taper/bend/array_radial" },
                                "bend_axis": { "type": "string", "description": "Eje hacia donde doblar en 'bend'" },
                                "factor": { "type": "number", "description": "Factor de escala para 'taper'" },
                                "angle_deg": { "type": "number", "description": "Angulo en grados para 'bend' o 'auto_smooth' (ej. 35)" },
                                "normal_dir": { "type": "array", "items": { "type": "number" }, "description": "Direccion normal objetivo [x,y,z] para 'inset_extrude'" },
                                "normal_threshold": { "type": "number", "description": "Umbral dot product (default 0.7)" },
                                "inset_amount": { "type": "number", "description": "Fraccion de inset (0.02..0.92)" },
                                "extrude_depth": { "type": "number", "description": "Profundidad de extrusion (+/-)" },
                                "points": { "type": "array", "items": { "type": "array", "items": { "type": "number" } }, "description": "Puntos 3D [[x,y,z], ...] para 'sweep_tube'" },
                                "radii": { "type": "array", "items": { "type": "number" }, "description": "Radios por punto para 'sweep_tube'" },
                                "radial_segments": { "type": "integer", "description": "Segmentos radiales para 'sweep_tube'" },
                                "rings": { "type": "array", "description": "Anillos de puntos 3D [[[x,y,z],...], ...] para 'loft'" },
                                "closed_caps": { "type": "boolean", "description": "Tapas cerradas para 'loft'" },
                                "count": { "type": "integer", "description": "Copias para 'array_linear' / 'array_radial'" },
                                "offset": { "type": "array", "items": { "type": "number" }, "description": "Desplazamiento [x,y,z] para 'array_linear'" },
                                "radius_offset": { "type": "number", "description": "Radio de orbita para 'array_radial'" },
                                "epsilon": { "type": "number", "description": "Tolerancia de soldado para 'weld'" },
                                "target_tris": { "type": "integer", "description": "Presupuesto objetivo de triangulos para 'decimate'" },
                                "sdf_nodes": { "type": "array", "description": "Lista de SdfNodeDef para 'sdf_boolean'" },
                                "resolution": { "type": "integer", "description": "Resolucion de malla SDF (default 28, max 48)" },
                                "bounds": { "type": "number", "description": "Limites espaciales SDF (default 2.5)" },
                                "target_height": { "type": "number", "description": "Altura Y objetivo en metros para 'normalize'" },
                                "uv_scale": { "type": "number", "description": "Escala UV triplanar para 'auto_uv'" },
                                "ao_strength": { "type": "number", "description": "Fuerza AO (0..1) para 'bake_ao'" },
                                "bottom_darken": { "type": "number", "description": "Oscurecimiento vertical inferior (0..0.95) para 'bake_ao'" },
                                "material": { "type": "object", "description": "Material PBR opcional (base_color, metallic, roughness, emissive, albedo_uri, normal_uri, roughness_uri) para hornear en .glb" },
                                "output_name": { "type": "string", "description": "Nombre opcional para exportar a assets/models/<output_name>.glb" }
                            },
                            "required": ["operation"]
                        }
                    },
                    {
                        "name": "generate_pbr_texture",
                        "description": "Genera mapas PBR repetibles 512x512 en CPU (_albedo.png, _normal.png Sobel, _roughness.png) dentro de assets/textures/",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string", "description": "Nombre base de los mapas (sin extension)" },
                                "preset": { "type": "string", "enum": ["kevlar_tactical", "woven_fabric", "brushed_metal", "worn_concrete"], "description": "Preset procedural" },
                                "base_color": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "Color base RGB [r, g, b] en 0..1" },
                                "seed": { "type": "integer", "description": "Semilla determinista" }
                            },
                            "required": ["name", "preset"]
                        }
                    },
                    {
                        "name": "generate_music_track",
                        "description": "Sintetiza 3 stems WAV sincronizados (_ambient, _tension, _action) en assets/audio/ con DSP puro en Rust (ADSR, low-pass, stereo delay)",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string", "description": "Nombre base de la pista (sin extension)" },
                                "preset": { "type": "string", "enum": ["cyber_surveillance", "cosmic_ambient", "industrial_boss", "tense_stealth"], "description": "Preset atmosferico" },
                                "bpm": { "type": "number", "description": "Tempo en BPM (40..220, default segun preset)" },
                                "bars": { "type": "integer", "description": "Cantidad de compases 4/4 (1..32, default 4)" },
                                "seed": { "type": "integer", "description": "Semilla determinista" }
                            },
                            "required": ["name", "preset"]
                        }
                    },
                    {
                        "name": "generate_sfx",
                        "description": "Sintetiza un efecto de sonido Foley .wav en assets/audio/ con DSP puro en CPU",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string", "description": "Nombre del archivo .wav (sin extension)" },
                                "preset": { "type": "string", "enum": ["footstep_concrete", "footstep_metal", "door_hydraulic", "terminal_beep", "alarm_loop", "gunshot_suppressed", "glass_break"], "description": "Preset Foley" },
                                "seed": { "type": "integer", "description": "Semilla para variacion" }
                            },
                            "required": ["name", "preset"]
                        }
                    },
                    {
                        "name": "audit_scene",
                        "description": "Audita una escena JSON: entidades, luces, rutas faltantes, errores Lua (lint_lua) y alertas de presupuesto iGPU",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "path": { "type": "string", "description": "Ruta relativa en assets/ (ej. assets/panopticon.json)" }
                            },
                            "required": ["path"]
                        }
                    },
                    {
                        "name": "daw_create_project",
                        "description": "Crea un proyecto Mini-DAW multipista editable (.daw.json en assets/audio/) y devuelve analisis inicial de mezcla",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string", "description": "Nombre del proyecto DAW (sin extension)" },
                                "preset": { "type": "string", "enum": ["cyber_surveillance", "cosmic_ambient", "industrial_boss", "tense_stealth"], "description": "Preset base" },
                                "bpm": { "type": "number", "description": "Tempo BPM (40..220)" },
                                "bars": { "type": "integer", "description": "Compases 4/4 (1..32)" },
                                "seed": { "type": "integer", "description": "Semilla" }
                            },
                            "required": ["name", "preset"]
                        }
                    },
                    {
                        "name": "daw_edit_track",
                        "description": "Edita una pista de un proyecto Mini-DAW (volume, pan, mute, solo, cutoff_hz, sidechain_duck, eq, notes)",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "project_name": { "type": "string" },
                                "track_id": { "type": "string", "description": "pad, bass, arp, drums" },
                                "volume": { "type": "number" },
                                "pan": { "type": "number" },
                                "mute": { "type": "boolean" },
                                "solo": { "type": "boolean" },
                                "cutoff_hz": { "type": "number" },
                                "sidechain_duck": { "type": "number" },
                                "notes": { "type": "array", "description": "Opcional: reemplaza notas [{step, note_midi, length_steps, velocity}]" }
                            },
                            "required": ["project_name", "track_id"]
                        }
                    },
                    {
                        "name": "daw_analyze_mix",
                        "description": "Renderiza el proyecto Mini-DAW, escucha la señal con FFT/RMS/Chromagram y devuelve MixAnalysisReport; opcionalmente aplica auto_mix y exporta 3 stems",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "project_name": { "type": "string" },
                                "auto_mix": { "type": "boolean", "description": "Aplica EQ/sidechain/trim sugeridos y re-analiza" },
                                "export_stems": { "type": "boolean", "description": "Exporta _ambient/_tension/_action.wav en assets/audio/" }
                            },
                            "required": ["project_name"]
                        }
                    },
                    {
                        "name": "forge_capture_turnaround",
                        "description": "Posiciona la camara en angulos ortogonales/isometricos ('front', 'side', 'iso', 'top') y captura el viewport en PNG Base64",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "angle": {
                                    "type": "string",
                                    "enum": ["front", "side", "iso", "top"],
                                    "description": "Angulo de camara ('front', 'side', 'iso', 'top')"
                                }
                            },
                            "required": ["angle"]
                        }
                    },
                    {
                        "name": "forge_create_texture",
                        "description": "Genera una textura procedural PNG en assets/textures/ ('planet', 'scifi_panel', 'plasma', 'grid_neon', 'rock') y la carga en el motor",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "style": {
                                    "type": "string",
                                    "enum": ["planet", "scifi_panel", "plasma", "grid_neon", "rock"],
                                    "description": "Estilo procedural de la textura ('planet', 'scifi_panel', 'plasma', 'grid_neon', 'rock')"
                                },
                                "filename": {
                                    "type": "string",
                                    "description": "Nombre del archivo a guardar (ej. 'lava_world' o 'plasma_glow')"
                                },
                                "size": {
                                    "type": "integer",
                                    "description": "Tamano de la textura en pixeles (cuadrado, ej. 256 o 512, por defecto 256)"
                                },
                                "seed": {
                                    "type": "integer",
                                    "description": "Semilla determinista del generador de ruido (por defecto 42)"
                                },
                                "color_rgba": {
                                    "type": "array",
                                    "items": { "type": "number" },
                                    "minItems": 4,
                                    "maxItems": 4,
                                    "description": "Tinte de color base [r, g, b, a] normalizado 0..1"
                                }
                            },
                            "required": ["style", "filename"]
                        }
                    },
                    {
                        "name": "forge_create_music",
                        "description": "Compone musica procedural con Music Forge a partir de un preset o receta JSON, con opcion de hornear a .wav o reproducir en vivo con musica adaptativa",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "preset": { "type": "string", "description": "Nombre de preset: 'space_ambient', 'boss_battle', 'cyber_action', 'menu_chill'" },
                                "recipe": { "type": "object", "description": "Objeto MusicRecipe con bpm, scale, chord_progression y tracks" },
                                "bake_path": { "type": "string", "description": "Ruta opcional para guardar .wav, ej. 'assets/music/battle.wav'" },
                                "play_now": { "type": "boolean", "description": "Si true, reproduce la musica adaptativa en el bus de musica de inmediato" },
                                "intensity": { "type": "number", "description": "Nivel de intensidad inicial (0.0 a 1.0)" }
                            }
                        }
                    },
                    {
                        "name": "set_music_intensity",
                        "description": "Ajusta la intensidad adaptativa de la musica procedural en reproduccion (0.0 ambiente tranquilo a 1.0 batalla completa)",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "intensity": { "type": "number", "description": "Nivel de intensidad de 0.0 a 1.0" }
                            },
                            "required": ["intensity"]
                        }
                    },
                    {
                        "name": "forge_generate_terrain",
                        "description": "Genera terreno procedural 3D con altura por FBM, colores por altura/pendiente y hornea a GLB, opcionalmente instanciandolo en escena con collider trimesh estatico",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "recipe": { "type": "object", "description": "TerrainRecipe con width, depth, resolution, max_height, noise_scale, octaves, seed, island_falloff, flat_shading, palette" },
                                "output_name": { "type": "string", "description": "Nombre de archivo GLB destino (ej. 'terrain_demo')" },
                                "insert_in_scene": { "type": "boolean", "description": "Si true, instancia el terreno en la escena actual con collider trimesh estatico" }
                            },
                            "required": ["recipe", "output_name"]
                        }
                    },
                    {
                        "name": "forge_generate_dungeon",
                        "description": "Genera mazmorra procedural con salas y pasillos ortogonales conectados, puntos de spawn, boss y loot, e inserta suelo y muros con colliders estaticos",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "recipe": { "type": "object", "description": "DungeonRecipe con room_count, min_room_size, max_room_size, dungeon_size, wall_height, seed" },
                                "insert_in_scene": { "type": "boolean", "description": "Si true, instancia suelo y muros de la mazmorra en la escena actual" }
                            },
                            "required": ["recipe"]
                        }
                    },
                    {
                        "name": "forge_scatter_props",
                        "description": "Calcula distribucion procedural de props en terreno por Poisson-disc sampling respetando pendientes y limites de altura, e inserta las entidades en escena",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "recipe": { "type": "object", "description": "ScatterRecipe con prop_mesh, count, min_spacing, min_height, max_height, max_slope_deg, scale_min, scale_max, random_yaw, seed" },
                                "terrain_recipe": { "type": "object", "description": "TerrainRecipe opcional para muestreo de alturas y pendientes (si se omite usa el terreno activo)" }
                            },
                            "required": ["recipe"]
                        }
                    },
                    {
                        "name": "forge_create_rigged_character",
                        "description": "Construye e inserta un personaje o mecha modular articulado con Procedural Rig (presets: mech_biped, sci_fi_trooper, spider_drone, defense_turret)",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "preset": { "type": "string", "enum": ["mech_biped", "sci_fi_trooper", "spider_drone", "defense_turret"], "description": "Tipo de personaje modular" },
                                "id_prefix": { "type": "string", "description": "Prefijo para los IDs de las entidades hijas generadas" },
                                "position": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "Posicion [x, y, z] del personaje en el mundo" }
                            },
                            "required": ["preset"]
                        }
                    },
                    {
                        "name": "forge_spawn_vfx",
                        "description": "Dispara un efecto visual procedural o adjunta un emisor continuo (VFX) a una entidad (presets: explosion, fire, magic_portal, hit_spark, level_up)",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "preset": { "type": "string", "enum": ["explosion", "fire", "magic_portal", "hit_spark", "level_up"], "description": "Nombre de preset VFX" },
                                "recipe": { "type": "object", "description": "Receta VFX procedural personalizada (VfxRecipe)" },
                                "position": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "Posicion [x, y, z] de disparo en el mundo" },
                                "attach_to_entity": { "type": "string", "description": "ID de la entidad a la que adjuntar el emisor persistente" }
                            }
                        }
                    },
                    {
                        "name": "forge_create_voxel_world",
                        "description": "Genera un mundo voxel procedural con chunks de 16x32x16, hidden-face culling, ambient occlusion de esquinas, biomas y atlas pixel-art, y lo persiste en .voxels.json y mallas .glb",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "width_chunks": { "type": "number", "description": "Ancho en chunks (16 bloques cada uno). Por defecto 2" },
                                "depth_chunks": { "type": "number", "description": "Profundidad en chunks (16 bloques cada uno). Por defecto 2" },
                                "seed": { "type": "number", "description": "Semilla para generacion procedural" },
                                "terrain_type": { "type": "string", "description": "Tipo de terreno (ej. 'hills', 'plains', 'mountains')" },
                                "name": { "type": "string", "description": "Nombre de guardado del mundo (por defecto 'voxel_world')" }
                            }
                        }
                    },
                    {
                        "name": "forge_create_smooth_world",
                        "description": "Genera un mundo abierto Smooth Voxel (Surface Nets) con colinas orgánicas, cuevas 3D, biomas, agua translúcida y colisión trimesh en tiempo real",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "width_chunks": { "type": "number", "description": "Ancho en chunks (16m cada uno). Por defecto 6" },
                                "depth_chunks": { "type": "number", "description": "Profundidad en chunks (16m cada uno). Por defecto 6" },
                                "seed": { "type": "number", "description": "Semilla procedural" },
                                "name": { "type": "string", "description": "Nombre del mundo (por defecto 'elysia')" }
                            }
                        }
                    },
                    {
                        "name": "forge_spawn_controller",
                        "description": "Genera una plantilla de control de jugador lista para jugar ('fps', 'third_person', 'top_down', 'vehicle'), escribe el script Lua en assets/scripts/<entity_id>_controller.lua y spawnea la entidad con colisionador e inicializacion automatica",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "controller_type": { "type": "string", "enum": ["fps", "third_person", "top_down", "vehicle"], "description": "Tipo de plantilla de control ('fps', 'third_person', 'top_down', 'vehicle')" },
                                "entity_id": { "type": "string", "description": "ID de la entidad del jugador en escena (por defecto 'player')" },
                                "position": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "Posicion inicial [x, y, z] (por defecto [0, 2, 0])" },
                                "voxel_collision": { "type": "boolean", "description": "Activar soporte y raycasts para mundos voxel en el script (por defecto false)" },
                                "speed": { "type": "number", "description": "Velocidad de movimiento personalizada" },
                                "jump_force": { "type": "number", "description": "Fuerza de salto personalizada" },
                                "overwrite": { "type": "boolean", "description": "Sobreescribir el script Lua si ya existe en assets/scripts/ (por defecto false)" }
                            },
                            "required": ["controller_type"]
                        }
                    },
                    {
                        "name": "find_path",
                        "description": "Computes a 3D terrain- and voxel-aware A* path between two 3D coordinates with step budgeting.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "from": {
                                    "type": "array",
                                    "items": { "type": "number" },
                                    "minItems": 3,
                                    "maxItems": 3,
                                    "description": "Start position [x, y, z]"
                                },
                                "to": {
                                    "type": "array",
                                    "items": { "type": "number" },
                                    "minItems": 3,
                                    "maxItems": 3,
                                    "description": "Goal position [x, y, z]"
                                },
                                "max_steps": {
                                    "type": "integer",
                                    "description": "Max A* expansion budget (default: 2000)"
                                }
                            },
                            "required": ["from", "to"]
                        }
                    },
                    {
                        "name": "configure_rtt",
                        "description": "Configure off-screen Render-To-Texture (RTT) target and optionally attach to camera and/or display entity.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "target_id": { "type": "string", "description": "Unique identifier for the render target" },
                                "width": { "type": "integer", "description": "Width in pixels (default: 320)" },
                                "height": { "type": "integer", "description": "Height in pixels (default: 240)" },
                                "camera_entity": { "type": "string", "description": "Entity ID of camera to render to this target" },
                                "display_entity": { "type": "string", "description": "Entity ID of mesh to display this target on" },
                                "fov": { "type": "number", "description": "Field of view for RTT camera (default: 60.0)" },
                                "update_hz": { "type": "number", "description": "Render update frequency in Hz (default: 30.0)" },
                                "as_emissive": { "type": "boolean", "description": "Whether to map texture to emissive channel (default: false)" }
                            },
                            "required": ["target_id"]
                        }
                    },
                    {
                        "name": "net_status",
                        "description": "Inspect network role, connected peers, RTT latency, TX/RX throughput, and active replicated ECS entities.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {}
                        }
                    },
                    {
                        "name": "get_frame_metrics",
                        "description": "Read rolling per-frame CPU stage histograms (last 120 frames) with p50/p95/p99 in milliseconds.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {}
                        }
                    },
                    {
                        "name": "run_benchmark",
                        "description": "Run a deterministic in-engine micro-benchmark on the engine thread. Blocks one frame. Names: world_transforms, nav_bake, nav_find_path, json_to_lua, scene_apply_extract, voxel_raycast, all.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string", "description": "Benchmark name or 'all' to run every benchmark" },
                                "iterations": { "type": "integer", "description": "Repeat count, clamped to 1..=1000 (default: 50)" }
                            },
                            "required": ["name"]
                        }
                    },
                    {
                        "name": "lint_lua",
                        "description": "Statically lint a Lua file or source snippet against the Motor-dif engine API contract. Warnings are advisory; errors break the script at runtime.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "path": { "type": "string", "description": "Path to a .lua file to lint" },
                                "code": { "type": "string", "description": "Inline Lua source to lint" }
                            }
                        }
                    },
                    {
                        "name": "smoke_test_scene",
                        "description": "Load a scene JSON, lint every referenced Lua script and report diagnostics plus player-controller presence.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "path": { "type": "string", "description": "Path to the scene JSON" }
                            },
                            "required": ["path"]
                        }
                    }
                ]
            }),
        )),
        "tools/call" => {
            let params = req.params.unwrap_or(Value::Null);
            let tool_name = params
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or_default();
            let mut args = params.get("arguments").cloned().unwrap_or(json!({}));
            if let Err(e) = sanitize_tool_paths(tool_name, &mut args) {
                return Some(JsonRpcResponse::error(id, -32602, e));
            }

            match tool_name {
                "get_engine_docs" => {
                    let topic = args.get("topic").and_then(|v| v.as_str()).unwrap_or("all");
                    let doc_text = extract_doc_topic(ENGINE_DOCS, topic);
                    let cwd = std::env::current_dir()
                        .map(|p| p.to_string_lossy().replace('\\', "/"))
                        .unwrap_or_else(|_| ".".to_string());
                    let text = format!(
                        "Working Dir: {} | Assets Dir: {}/assets\n\n{}",
                        cwd, cwd, doc_text
                    );
                    Some(JsonRpcResponse::success(
                        id,
                        json!({
                            "content": [
                                {
                                    "type": "text",
                                    "text": text
                                }
                            ]
                        }),
                    ))
                }
                "inspect_world" => {
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::InspectWorld { respond_to: tx })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(inspection) => {
                            let text =
                                serde_json::to_string_pretty(&inspection).unwrap_or_default();
                            Some(JsonRpcResponse::success(
                                id,
                                json!({
                                    "content": [
                                        {
                                            "type": "text",
                                            "text": text
                                        }
                                    ]
                                }),
                            ))
                        }
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Fallo al inspeccionar mundo",
                        )),
                    }
                }
                "upsert_entity" => {
                    let entity_def: Result<EntityDef, _> = serde_json::from_value(args);
                    match entity_def {
                        Ok(entity) => {
                            let (tx, rx) = oneshot::channel();
                            if cmd_tx
                                .send(McpCommand::UpsertEntity {
                                    entity,
                                    respond_to: tx,
                                })
                                .await
                                .is_err()
                            {
                                return Some(JsonRpcResponse::error(
                                    id,
                                    -32000,
                                    "Motor no disponible",
                                ));
                            }
                            match rx.await {
                                Ok(Ok(msg)) => Some(JsonRpcResponse::success(
                                    id,
                                    json!({
                                        "content": [
                                            {
                                                "type": "text",
                                                "text": msg
                                            }
                                        ]
                                    }),
                                )),
                                Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                                Err(_) => Some(JsonRpcResponse::error(
                                    id,
                                    -32000,
                                    "Fallo al procesar entidad",
                                )),
                            }
                        }
                        Err(err) => {
                            let example = json!({
                                "id": "player",
                                "transform": { "position": [0.0, 1.0, 0.0] },
                                "mesh": { "primitive": "Cube" },
                                "material": { "color": [0.2, 0.8, 0.4, 1.0] }
                            });
                            let msg = mcp_param_error(
                                "upsert_entity",
                                &format!("entity_def ({})", err),
                                &serde_json::to_string_pretty(&example).unwrap_or_default(),
                            );
                            Some(JsonRpcResponse::error(id, -32602, msg))
                        }
                    }
                }
                "get_engine_logs" => {
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::GetEngineLogs { respond_to: tx })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(logs_resp) => {
                            let text = serde_json::to_string_pretty(&logs_resp).unwrap_or_default();
                            Some(JsonRpcResponse::success(
                                id,
                                json!({
                                    "content": [
                                        {
                                            "type": "text",
                                            "text": text
                                        }
                                    ]
                                }),
                            ))
                        }
                        Err(_) => Some(JsonRpcResponse::error(id, -32000, "Fallo al obtener logs")),
                    }
                }
                "capture_viewport" => {
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::CaptureViewport { respond_to: tx })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(base64_png)) => {
                            // NATIVE MCP IMAGE FORMAT: type: "image", data: base64, mimeType: "image/png"
                            Some(JsonRpcResponse::success(
                                id,
                                json!({
                                    "content": [
                                        {
                                            "type": "image",
                                            "data": base64_png,
                                            "mimeType": "image/png"
                                        }
                                    ]
                                }),
                            ))
                        }
                        Ok(Err(err)) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            format!("Error capturando viewport: {}", err),
                        )),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout o canal cerrado al capturar viewport",
                        )),
                    }
                }
                "export_game" => {
                    let title = args
                        .get("title")
                        .or_else(|| args.get("game_name"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("MotorGame");
                    let scene_path = args
                        .get("scene_path")
                        .or_else(|| args.get("entry_scene"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("assets/scene.json");
                    let output_dir = args.get("output_dir").and_then(|v| v.as_str());
                    let fullscreen = args
                        .get("fullscreen")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);

                    match crate::exporter::export_game(title, scene_path, output_dir, fullscreen) {
                        Ok(res) => Some(JsonRpcResponse::success(
                            id,
                            json!({
                                "content": [{
                                    "type": "text",
                                    "text": format!("Game exported successfully to '{}' ({} assets, {})", res.output_dir.display(), res.asset_count, res.total_mb)
                                }],
                                "success": true,
                                "output_dir": res.output_dir.to_string_lossy(),
                                "dist_path": res.output_dir.to_string_lossy(),
                                "total_bytes": res.total_bytes,
                                "total_mb": res.total_mb,
                                "asset_count": res.asset_count,
                                "exe_name": res.exe_name,
                                "status": "success"
                            }),
                        )),
                        Err(e) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            format!("Error al exportar: {}", e),
                        )),
                    }
                }
                "get_console_logs" => {
                    let filter = args
                        .get("filter")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let limit = args
                        .get("limit")
                        .and_then(|v| v.as_u64())
                        .map(|u| u as usize);
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::GetConsoleLogs {
                            filter,
                            limit,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(logs) => {
                            let text = serde_json::to_string_pretty(&logs).unwrap_or_default();
                            Some(JsonRpcResponse::success(
                                id,
                                json!({
                                    "content": [{
                                        "type": "text",
                                        "text": text
                                    }],
                                    "logs": logs
                                }),
                            ))
                        }
                        Err(_) => Some(JsonRpcResponse::error(id, -32000, "Fallo al obtener logs")),
                    }
                }
                "get_scene_tree" => {
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::GetSceneTree { respond_to: tx })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(tree) => {
                            let text = serde_json::to_string_pretty(&tree).unwrap_or_default();
                            Some(JsonRpcResponse::success(
                                id,
                                json!({
                                    "content": [{
                                        "type": "text",
                                        "text": text
                                    }],
                                    "scene_tree": tree
                                }),
                            ))
                        }
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Fallo al obtener arbol de escena",
                        )),
                    }
                }
                "get_performance_stats" => {
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::GetPerformanceStats { respond_to: tx })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(stats) => {
                            let text = serde_json::to_string_pretty(&stats).unwrap_or_default();
                            Some(JsonRpcResponse::success(
                                id,
                                json!({
                                    "content": [{
                                        "type": "text",
                                        "text": text
                                    }],
                                    "performance_stats": stats
                                }),
                            ))
                        }
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Fallo al obtener estadisticas de rendimiento",
                        )),
                    }
                }
                "delete_entity" => {
                    let entity_id = match args.get("id").and_then(|v| v.as_str()) {
                        Some(s) => s.to_string(),
                        None => {
                            let msg = mcp_param_error(
                                "delete_entity",
                                "id",
                                "{\n  \"id\": \"entity_name\"\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::DeleteEntity {
                            id: entity_id,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(msg)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": msg }] }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al eliminar entidad",
                        )),
                    }
                }
                "set_camera" => {
                    let mode = args
                        .get("mode")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let position =
                        args.get("position")
                            .and_then(|v| v.as_array())
                            .and_then(|arr| {
                                if arr.len() == 3 {
                                    Some([
                                        arr[0].as_f64()? as f32,
                                        arr[1].as_f64()? as f32,
                                        arr[2].as_f64()? as f32,
                                    ])
                                } else {
                                    None
                                }
                            });
                    let target = args
                        .get("target")
                        .and_then(|v| v.as_array())
                        .and_then(|arr| {
                            if arr.len() == 3 {
                                Some([
                                    arr[0].as_f64()? as f32,
                                    arr[1].as_f64()? as f32,
                                    arr[2].as_f64()? as f32,
                                ])
                            } else {
                                None
                            }
                        });
                    let ortho_size = args
                        .get("ortho_size")
                        .and_then(|v| v.as_f64())
                        .map(|s| s as f32);

                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::SetCamera {
                            mode,
                            position,
                            target,
                            ortho_size,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(msg)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": msg }] }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al configurar camara",
                        )),
                    }
                }
                "load_scene" => {
                    let raw_path = match args.get("path").and_then(|v| v.as_str()) {
                        Some(p) => p.to_string(),
                        None => {
                            let msg = mcp_param_error(
                                "load_scene",
                                "path",
                                "{\n  \"path\": \"assets/scene.json\"\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let norm = raw_path.trim().replace('\\', "/");
                    let path = if norm.starts_with("assets/") {
                        norm
                    } else {
                        format!("assets/{}", norm)
                    };
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::LoadScene {
                            path,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({
                                "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }],
                                "data": val
                            }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al cargar escena",
                        )),
                    }
                }
                "set_play_mode" => {
                    let playing = args.get("playing").and_then(|v| v.as_bool());
                    let mode = args
                        .get("mode")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    if playing.is_none() && mode.is_none() {
                        let msg = mcp_param_error(
                            "set_play_mode",
                            "mode | playing",
                            "{\n  \"mode\": \"play\" // or \"playing\": true\n}",
                        );
                        return Some(JsonRpcResponse::error(id, -32602, msg));
                    }
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::SetPlayMode {
                            playing,
                            mode,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({
                                "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }],
                                "data": val
                            }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al cambiar modo de simulacion",
                        )),
                    }
                }
                "step_simulation" => {
                    let dt = args
                        .get("dt")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(1.0 / 60.0) as f32;
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::StepSimulation { dt, respond_to: tx })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(msg)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": msg }] }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al avanzar simulacion",
                        )),
                    }
                }
                "run_lua_snippet" => {
                    let code = match args.get("code").and_then(|v| v.as_str()) {
                        Some(c) => c.to_string(),
                        None => {
                            let msg = mcp_param_error(
                                "run_lua_snippet",
                                "code",
                                "{\n  \"code\": \"print('hello world')\"\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::RunLuaSnippet {
                            code,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(output)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": output }] }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al ejecutar fragmento Lua",
                        )),
                    }
                }
                "save_scene" => {
                    let path = args
                        .get("path")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::SaveScene {
                            path,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(msg)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": msg }] }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al guardar escena",
                        )),
                    }
                }
                "spawn_prefab" => {
                    let name = match args.get("name").and_then(|v| v.as_str()) {
                        Some(n) => n.to_string(),
                        None => {
                            let msg = mcp_param_error(
                                "spawn_prefab",
                                "name",
                                "{\n  \"name\": \"Coin\",\n  \"x\": 0.0, \"y\": 1.0, \"z\": 0.0\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let x = args.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                    let y = args.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                    let z = args.get("z").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::SpawnPrefab {
                            name,
                            position: [x, y, z],
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(msg)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": msg }] }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al instanciar prefab",
                        )),
                    }
                }
                "save_prefab" => {
                    let entity_id = match args.get("entity_id").and_then(|v| v.as_str()) {
                        Some(e) => e.to_string(),
                        None => {
                            let msg = mcp_param_error(
                                "save_prefab",
                                "entity_id",
                                "{\n  \"entity_id\": \"player\",\n  \"name\": \"player_character\"\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let name = match args.get("name").and_then(|v| v.as_str()) {
                        Some(n) => n.to_string(),
                        None => {
                            let msg = mcp_param_error(
                                "save_prefab",
                                "name",
                                "{\n  \"entity_id\": \"player\",\n  \"name\": \"player_character\"\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::SavePrefab {
                            entity_id,
                            name,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(msg)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": msg }] }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al guardar prefab",
                        )),
                    }
                }
                "select_entity" => {
                    let id_str = match args.get("id").and_then(|v| v.as_str()) {
                        Some(s) => s.to_string(),
                        None => {
                            let msg = mcp_param_error(
                                "select_entity",
                                "id",
                                "{\n  \"id\": \"player\"\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::SelectEntity {
                            id: id_str,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(msg)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": msg }] }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al seleccionar entidad",
                        )),
                    }
                }
                "new_scene_from_template" => {
                    let template_name = match args.get("template_name").and_then(|v| v.as_str()) {
                        Some(t) => t,
                        None => {
                            let msg = mcp_param_error(
                                "new_scene_from_template",
                                "template_name",
                                "{\n  \"template_name\": \"fps_arena\",\n  \"save_path\": \"assets/scene.json\"\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let save_path = args
                        .get("save_path")
                        .and_then(|v| v.as_str())
                        .unwrap_or("assets/scene.json");
                    match crate::templates::generate_and_save_template(template_name, save_path) {
                        Ok(scene) => Some(JsonRpcResponse::success(
                            id,
                            json!({
                                "content": [{
                                    "type": "text",
                                    "text": format!("Plantilla '{}' guardada exitosamente en '{}' con {} entidades", template_name, save_path, scene.entities.len())
                                }],
                                "template": template_name,
                                "save_path": save_path,
                                "entities_count": scene.entities.len()
                            }),
                        )),
                        Err(e) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            format!("Error generando plantilla: {}", e),
                        )),
                    }
                }
                "forge_create_model" => {
                    let recipe_val = match args.get("recipe") {
                        Some(v) => v.clone(),
                        None => {
                            let msg = mcp_param_error(
                                "forge_create_model",
                                "recipe",
                                "{\n  \"recipe\": {\n    \"name\": \"sword\",\n    \"parts\": [{ \"primitive\": \"Box\", \"dimensions\": [0.2, 1.0, 0.1] }]\n  }\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let recipe: crate::modeler::ModelRecipe = match serde_json::from_value(
                        recipe_val,
                    ) {
                        Ok(r) => r,
                        Err(e) => {
                            let msg = mcp_param_error(
                                "forge_create_model",
                                &format!("recipe ({})", e),
                                "{\n  \"recipe\": {\n    \"name\": \"sword\",\n    \"parts\": [{ \"primitive\": \"Box\", \"dimensions\": [0.2, 1.0, 0.1] }]\n  }\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::ForgeCreateModel {
                            recipe,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al crear modelo en Forge",
                        )),
                    }
                }
                "forge_bake_glb" => {
                    let output_name = match args.get("output_name").and_then(|v| v.as_str()) {
                        Some(s) => s.to_string(),
                        None => {
                            let msg = mcp_param_error(
                                "forge_bake_glb",
                                "output_name",
                                "{\n  \"output_name\": \"spaceship\",\n  \"insert_in_scene\": true\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let recipe = if let Some(rv) = args.get("recipe") {
                        match serde_json::from_value::<crate::modeler::ModelRecipe>(rv.clone()) {
                            Ok(r) => r,
                            Err(e) => {
                                let msg = mcp_param_error(
                                    "forge_bake_glb",
                                    &format!("recipe ({})", e),
                                    "{\n  \"output_name\": \"item\",\n  \"recipe\": { \"name\": \"item\", \"parts\": [...] }\n}",
                                );
                                return Some(JsonRpcResponse::error(id, -32602, msg));
                            }
                        }
                    } else {
                        crate::modeler::preset_spaceship()
                    };
                    let insert_in_scene = args
                        .get("insert_in_scene")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::ForgeBakeGlb {
                            recipe,
                            output_name,
                            insert_in_scene,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al hornear modelo GLB",
                        )),
                    }
                }
                "forge_capture_turnaround" => {
                    let angle = args
                        .get("angle")
                        .and_then(|v| v.as_str())
                        .unwrap_or("iso")
                        .to_string();
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::ForgeCaptureTurnaround {
                            angle,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(base64_png)) => Some(JsonRpcResponse::success(
                            id,
                            json!({
                                "content": [
                                    {
                                        "type": "image",
                                        "data": base64_png,
                                        "mimeType": "image/png"
                                    }
                                ]
                            }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            format!("Error capturando turnaround: {}", err),
                        )),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al capturar turnaround",
                        )),
                    }
                }
                "forge_create_texture" => {
                    let style = match args.get("style").and_then(|v| v.as_str()) {
                        Some(s) => s.to_string(),
                        None => {
                            let msg = mcp_param_error(
                                "forge_create_texture",
                                "style",
                                "{\n  \"style\": \"noise\",\n  \"filename\": \"assets/textures/noise.png\",\n  \"size\": 256\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let filename = match args.get("filename").and_then(|v| v.as_str()) {
                        Some(f) => f.to_string(),
                        None => {
                            let msg = mcp_param_error(
                                "forge_create_texture",
                                "filename",
                                "{\n  \"style\": \"noise\",\n  \"filename\": \"assets/textures/noise.png\",\n  \"size\": 256\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let size = args.get("size").and_then(|v| v.as_u64()).unwrap_or(256) as u32;
                    let seed = args.get("seed").and_then(|v| v.as_u64()).unwrap_or(42) as u32;
                    let color_tint =
                        if let Some(arr) = args.get("color_rgba").and_then(|v| v.as_array()) {
                            if arr.len() == 4 {
                                [
                                    arr[0].as_f64().unwrap_or(0.3) as f32,
                                    arr[1].as_f64().unwrap_or(0.7) as f32,
                                    arr[2].as_f64().unwrap_or(0.9) as f32,
                                    arr[3].as_f64().unwrap_or(1.0) as f32,
                                ]
                            } else {
                                [0.3, 0.7, 0.9, 1.0]
                            }
                        } else {
                            [0.3, 0.7, 0.9, 1.0]
                        };

                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::ForgeCreateTexture {
                            style,
                            filename,
                            size,
                            seed,
                            color_tint,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al crear textura en Forge",
                        )),
                    }
                }
                "modeler_mesh_op" => {
                    let operation = match args.get("operation").and_then(|v| v.as_str()) {
                        Some(op) if matches!(
                            op.trim().to_lowercase().as_str(),
                            "mirror_x" | "bevel" | "subdivide" | "taper" | "bend" | "inset_extrude" | "sweep_tube" | "normalize" | "auto_uv" | "bake_ao" | "auto_smooth" | "weld" | "array_linear" | "array_radial" | "loft" | "decimate" | "sdf_boolean" | "taubin_smooth" | "paint_gradient" | "paint_sss_blush" | "bake_ao_tinted" | "run_pipeline"
                        ) => op.trim().to_lowercase(),
                        _ => {
                            let msg = mcp_param_error("modeler_mesh_op", "operation", r#"{"operation": "bevel", "width": 0.06}"#);
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let recipe: Option<crate::modeler::ModelRecipe> = args.get("recipe").and_then(|v| serde_json::from_value(v.clone()).ok());
                    let width = args.get("width").and_then(|v| v.as_f64()).unwrap_or(0.06) as f32;
                    let iterations = args.get("iterations").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
                    let smooth = args.get("smooth").and_then(|v| v.as_bool()).unwrap_or(true);
                    let params = args.clone();
                    let output_name = match args.get("output_name").and_then(|v| v.as_str()) {
                        Some(raw) => match crate::path_safety::validate_name(raw, &[]) {
                            Ok(clean) => Some(clean),
                            Err(e) => return Some(JsonRpcResponse::error(id, -32602, e)),
                        },
                        None => None,
                    };
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx.send(McpCommand::ModelerMeshOp {
                        operation, recipe, width, iterations, smooth, params, output_name, respond_to: tx
                    }).await.is_err() {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(id, json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }))),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(id, -32000, "Timeout en modeler_mesh_op")),
                    }
                }
                "generate_pbr_texture" => {
                    let name = match args.get("name").and_then(|v| v.as_str()) {
                        Some(raw) => match crate::path_safety::validate_name(raw, &[]) {
                            Ok(clean) => clean,
                            Err(e) => return Some(JsonRpcResponse::error(id, -32602, e)),
                        },
                        None => {
                            let msg = mcp_param_error("generate_pbr_texture", "name", r#"{"name": "vest_kevlar", "preset": "kevlar_tactical"}"#);
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let preset = args.get("preset").and_then(|v| v.as_str()).unwrap_or("worn_concrete").to_string();
                    let base_color = if let Some(arr) = args.get("base_color").and_then(|v| v.as_array()) {
                        if arr.len() >= 3 {
                            [arr[0].as_f64().unwrap_or(0.5) as f32, arr[1].as_f64().unwrap_or(0.5) as f32, arr[2].as_f64().unwrap_or(0.5) as f32]
                        } else { [0.5, 0.5, 0.5] }
                    } else { [0.5, 0.5, 0.5] };
                    let seed = args.get("seed").and_then(|v| v.as_u64()).unwrap_or(42) as u32;
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx.send(McpCommand::GeneratePbrTexture {
                        name, preset, base_color, seed, respond_to: tx
                    }).await.is_err() {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(id, json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }))),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(id, -32000, "Timeout en generate_pbr_texture")),
                    }
                }
                "generate_music_track" => {
                    let name = match args.get("name").and_then(|v| v.as_str()) {
                        Some(raw) => match crate::path_safety::validate_name(raw, &[]) {
                            Ok(clean) => clean,
                            Err(e) => return Some(JsonRpcResponse::error(id, -32602, e)),
                        },
                        None => {
                            let msg = mcp_param_error("generate_music_track", "name", r#"{"name": "panopticon_theme", "preset": "cyber_surveillance", "bpm": 118, "bars": 4}"#);
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let preset = args.get("preset").and_then(|v| v.as_str()).unwrap_or("cyber_surveillance").to_string();
                    let bpm = args.get("bpm").and_then(|v| v.as_f64()).unwrap_or(118.0) as f32;
                    let bars = args.get("bars").and_then(|v| v.as_u64()).unwrap_or(4) as u32;
                    let seed = args.get("seed").and_then(|v| v.as_u64()).unwrap_or(42) as u32;
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx.send(McpCommand::GenerateMusicTrack {
                        name, preset, bpm, bars, seed, respond_to: tx
                    }).await.is_err() {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(id, json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }))),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(id, -32000, "Timeout en generate_music_track")),
                    }
                }
                "generate_sfx" => {
                    let name = match args.get("name").and_then(|v| v.as_str()) {
                        Some(raw) => match crate::path_safety::validate_name(raw, &[]) {
                            Ok(clean) => clean,
                            Err(e) => return Some(JsonRpcResponse::error(id, -32602, e)),
                        },
                        None => {
                            let msg = mcp_param_error("generate_sfx", "name", r#"{"name": "step_1", "preset": "footstep_concrete"}"#);
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let preset = args.get("preset").and_then(|v| v.as_str()).unwrap_or("terminal_beep");
                    let seed = args.get("seed").and_then(|v| v.as_u64()).unwrap_or(42) as u32;
                    match crate::sfx_gen::generate_sfx_wav(&name, preset, seed) {
                        Ok(res) => {
                            let val = serde_json::to_value(&res).unwrap_or_default();
                            Some(JsonRpcResponse::success(id, json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val })))
                        }
                        Err(e) => Some(JsonRpcResponse::error(id, -32000, e)),
                    }
                }
                "audit_scene" => {
                    let raw_path = match args.get("path").and_then(|v| v.as_str()) {
                        Some(p) => p,
                        None => {
                            let msg = mcp_param_error("audit_scene", "path", r#"{"path": "assets/scene.json"}"#);
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let rel = if raw_path.starts_with("assets/") || raw_path.starts_with("assets\\") {
                        raw_path.to_string()
                    } else {
                        format!("assets/{}", raw_path)
                    };
                    if let Err(e) = crate::path_safety::validate_relative(&rel, &["json"]) {
                        return Some(JsonRpcResponse::error(id, -32602, e));
                    }
                    let safe = match crate::path_safety::resolve_relative(&rel) {
                        Ok(p) => p,
                        Err(e) => return Some(JsonRpcResponse::error(id, -32602, e)),
                    };
                    let raw_json = match std::fs::read_to_string(&safe) {
                        Ok(s) => s,
                        Err(e) => return Some(JsonRpcResponse::error(id, -32000, format!("No se pudo leer '{}': {}", rel, e))),
                    };
                    let scene: crate::assets::SceneDef = match serde_json::from_str(&raw_json) {
                        Ok(s) => s,
                        Err(e) => return Some(JsonRpcResponse::error(id, -32000, format!("JSON invalido: {}", e))),
                    };
                    let mut missing_assets: Vec<String> = Vec::new();
                    let mut script_errors: Vec<serde_json::Value> = Vec::new();
                    let mut warnings: Vec<String> = Vec::new();
                    let mut light_count = 0usize;
                    let mut checked_scripts = std::collections::HashSet::new();

                    for ent in &scene.entities {
                        if (ent.mesh.ends_with(".glb") || ent.mesh.ends_with(".gltf")) && !std::path::Path::new(&ent.mesh).exists() {
                            missing_assets.push(format!("{}: mesh '{}'", ent.id, ent.mesh));
                        }
                        if let Some(tex) = &ent.texture {
                            if !tex.is_empty() && !std::path::Path::new(tex).exists() {
                                missing_assets.push(format!("{}: texture '{}'", ent.id, tex));
                            }
                        }
                        if let Some(pl) = &ent.point_light {
                            light_count += 1;
                            if pl.radius > 45.0 {
                                warnings.push(format!("Entity '{}' PointLight radius {:.1} > 45m", ent.id, pl.radius));
                            }
                        }
                        if ent.spot_light.is_some() {
                            light_count += 1;
                        }
                        if let Some(sp) = &ent.script {
                            if !std::path::Path::new(sp).exists() {
                                missing_assets.push(format!("{}: script '{}'", ent.id, sp));
                            } else if checked_scripts.insert(sp.clone()) {
                                if let Ok(src) = std::fs::read_to_string(sp) {
                                    let diags = crate::lua_lint::lint_lua_source(&src);
                                    let errs: Vec<_> = diags.iter().filter(|d| d.severity == "error").collect();
                                    if !errs.is_empty() {
                                        script_errors.push(json!({ "script": sp, "errors": errs.len() }));
                                    }
                                }
                            }
                        }
                    }
                    if scene.entities.len() > 750 {
                        warnings.push(format!("High entity count ({}) for iGPU budget; consider GPU instancing or decimate", scene.entities.len()));
                    }
                    if light_count > 16 {
                        warnings.push(format!("{} dynamic lights (>16); light culling will keep nearest 16", light_count));
                    }
                    let ok = missing_assets.is_empty() && script_errors.is_empty();
                    let report = json!({
                        "ok": ok,
                        "path": rel,
                        "entity_count": scene.entities.len(),
                        "light_count": light_count,
                        "missing_assets": missing_assets,
                        "script_errors": script_errors,
                        "warnings": warnings,
                    });
                    Some(JsonRpcResponse::success(id, json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&report).unwrap_or_default() }], "data": report })))
                }
                "daw_create_project" => {
                    let name = match args.get("name").and_then(|v| v.as_str()) {
                        Some(raw) => match crate::path_safety::validate_name(raw, &[]) {
                            Ok(clean) => clean,
                            Err(e) => return Some(JsonRpcResponse::error(id, -32602, e)),
                        },
                        None => return Some(JsonRpcResponse::error(id, -32602, mcp_param_error("daw_create_project", "name", r#"{"name": "stage1", "preset": "cyber_surveillance"}"#))),
                    };
                    let preset = args.get("preset").and_then(|v| v.as_str()).unwrap_or("cyber_surveillance");
                    let bpm = args.get("bpm").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                    let bars = args.get("bars").and_then(|v| v.as_u64()).unwrap_or(4) as u32;
                    let seed = args.get("seed").and_then(|v| v.as_u64()).unwrap_or(42) as u32;
                    let proj = crate::daw::DawProject::from_preset(&name, preset, bpm, bars, seed);
                    if let Err(e) = proj.save_project() {
                        return Some(JsonRpcResponse::error(id, -32000, e));
                    }
                    let (_, report) = proj.render_and_analyze();
                    let val = json!({ "project": proj, "analysis": report });
                    Some(JsonRpcResponse::success(id, json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val })))
                }
                "daw_edit_track" => {
                    let pname = match args.get("project_name").and_then(|v| v.as_str()) {
                        Some(s) => s,
                        None => return Some(JsonRpcResponse::error(id, -32602, "Falta project_name")),
                    };
                    let tid = match args.get("track_id").and_then(|v| v.as_str()) {
                        Some(s) => s,
                        None => return Some(JsonRpcResponse::error(id, -32602, "Falta track_id")),
                    };
                    let mut proj = match crate::daw::DawProject::load_project(pname) {
                        Ok(p) => p,
                        Err(e) => return Some(JsonRpcResponse::error(id, -32000, e)),
                    };
                    let Some(tr) = proj.tracks.iter_mut().find(|t| t.id == tid) else {
                        return Some(JsonRpcResponse::error(id, -32602, format!("Pista '{}' no encontrada", tid)));
                    };
                    if let Some(v) = args.get("volume").and_then(|x| x.as_f64()) { tr.volume = (v as f32).clamp(0.0, 2.0); }
                    if let Some(v) = args.get("pan").and_then(|x| x.as_f64()) { tr.pan = (v as f32).clamp(-1.0, 1.0); }
                    if let Some(v) = args.get("mute").and_then(|x| x.as_bool()) { tr.mute = v; }
                    if let Some(v) = args.get("solo").and_then(|x| x.as_bool()) { tr.solo = v; }
                    if let Some(v) = args.get("cutoff_hz").and_then(|x| x.as_f64()) { tr.cutoff_hz = (v as f32).clamp(60.0, 16000.0); }
                    if let Some(v) = args.get("sidechain_duck").and_then(|x| x.as_f64()) { tr.sidechain_duck = (v as f32).clamp(0.0, 0.9); }
                    if let Some(notes_val) = args.get("notes") {
                        if let Ok(notes) = serde_json::from_value::<Vec<crate::daw::NoteEvent>>(notes_val.clone()) {
                            tr.notes = notes;
                        }
                    }
                    if let Err(e) = proj.save_project() {
                        return Some(JsonRpcResponse::error(id, -32000, e));
                    }
                    let val = json!({ "success": true, "project_name": pname, "track_id": tid });
                    Some(JsonRpcResponse::success(id, json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val })))
                }
                "daw_analyze_mix" => {
                    let pname = match args.get("project_name").and_then(|v| v.as_str()) {
                        Some(s) => s,
                        None => return Some(JsonRpcResponse::error(id, -32602, "Falta project_name")),
                    };
                    let mut proj = match crate::daw::DawProject::load_project(pname) {
                        Ok(p) => p,
                        Err(e) => return Some(JsonRpcResponse::error(id, -32000, e)),
                    };
                    let do_auto = args.get("auto_mix").and_then(|v| v.as_bool()).unwrap_or(false);
                    let do_export = args.get("export_stems").and_then(|v| v.as_bool()).unwrap_or(false);
                    let report = if do_auto {
                        let r = proj.auto_mix();
                        let _ = proj.save_project();
                        r
                    } else {
                        proj.render_and_analyze().1
                    };
                    let stems = if do_export {
                        match proj.export_stems() {
                            Ok(res) => Some(res),
                            Err(e) => return Some(JsonRpcResponse::error(id, -32000, e)),
                        }
                    } else {
                        None
                    };
                    let val = json!({ "analysis": report, "auto_mixed": do_auto, "stems": stems });
                    Some(JsonRpcResponse::success(id, json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val })))
                }
                "forge_create_music" => {
                    let preset = args
                        .get("preset")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let recipe = if let Some(rv) = args.get("recipe") {
                        match serde_json::from_value::<crate::music_forge::MusicRecipe>(rv.clone())
                        {
                            Ok(r) => Some(r),
                            Err(e) => {
                                let msg = mcp_param_error(
                                    "forge_create_music",
                                    &format!("recipe ({})", e),
                                    "{\n  \"preset\": \"action\",\n  \"bake_path\": \"assets/audio/action.wav\",\n  \"play_now\": true\n}",
                                );
                                return Some(JsonRpcResponse::error(id, -32602, msg));
                            }
                        }
                    } else {
                        None
                    };
                    let bake_path = args
                        .get("bake_path")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let play_now = args
                        .get("play_now")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let intensity = args
                        .get("intensity")
                        .and_then(|v| v.as_f64())
                        .map(|f| f as f32);

                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::ForgeCreateMusic {
                            preset,
                            recipe,
                            bake_path,
                            play_now,
                            intensity,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al crear musica en Music Forge",
                        )),
                    }
                }
                "set_music_intensity" => {
                    let intensity = match args.get("intensity").and_then(|v| v.as_f64()) {
                        Some(f) => f as f32,
                        None => {
                            let msg = mcp_param_error(
                                "set_music_intensity",
                                "intensity",
                                "{\n  \"intensity\": 0.75\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::SetMusicIntensity {
                            intensity,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al ajustar intensidad de musica",
                        )),
                    }
                }
                "forge_generate_terrain" => {
                    let recipe = match args.get("recipe") {
                        Some(v) => {
                            match serde_json::from_value::<crate::level_forge::TerrainRecipe>(
                                v.clone(),
                            ) {
                                Ok(r) => r,
                                Err(e) => {
                                    let msg = mcp_param_error(
                                        "forge_generate_terrain",
                                        &format!("recipe ({})", e),
                                        "{\n  \"recipe\": { \"biome\": \"volcanic\", \"width\": 32, \"depth\": 32 },\n  \"output_name\": \"volcanic_arena\"\n}",
                                    );
                                    return Some(JsonRpcResponse::error(id, -32602, msg));
                                }
                            }
                        }
                        None => crate::level_forge::TerrainRecipe::default(),
                    };
                    let output_name = match args.get("output_name").and_then(|v| v.as_str()) {
                        Some(s) => s.to_string(),
                        None => "terrain_demo".to_string(),
                    };
                    let insert_in_scene = args
                        .get("insert_in_scene")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::ForgeGenerateTerrain {
                            recipe,
                            output_name,
                            insert_in_scene,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al generar terreno en Level Forge",
                        )),
                    }
                }
                "forge_generate_dungeon" => {
                    let recipe = match args.get("recipe") {
                        Some(v) => {
                            match serde_json::from_value::<crate::level_forge::DungeonRecipe>(
                                v.clone(),
                            ) {
                                Ok(r) => r,
                                Err(e) => {
                                    let msg = mcp_param_error(
                                        "forge_generate_dungeon",
                                        &format!("recipe ({})", e),
                                        "{\n  \"recipe\": { \"width\": 5, \"depth\": 5 }\n}",
                                    );
                                    return Some(JsonRpcResponse::error(id, -32602, msg));
                                }
                            }
                        }
                        None => crate::level_forge::DungeonRecipe::default(),
                    };
                    let insert_in_scene = args
                        .get("insert_in_scene")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::ForgeGenerateDungeon {
                            recipe,
                            insert_in_scene,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al generar mazmorra en Level Forge",
                        )),
                    }
                }
                "forge_scatter_props" => {
                    let recipe = match args.get("recipe") {
                        Some(v) => {
                            match serde_json::from_value::<crate::level_forge::ScatterRecipe>(
                                v.clone(),
                            ) {
                                Ok(r) => r,
                                Err(e) => {
                                    let msg = mcp_param_error(
                                        "forge_scatter_props",
                                        &format!("recipe ({})", e),
                                        "{\n  \"recipe\": { \"prop_types\": [\"crystal\"], \"count\": 20 }\n}",
                                    );
                                    return Some(JsonRpcResponse::error(id, -32602, msg));
                                }
                            }
                        }
                        None => crate::level_forge::ScatterRecipe::default(),
                    };
                    let terrain_recipe = if let Some(tv) = args.get("terrain_recipe") {
                        match serde_json::from_value::<crate::level_forge::TerrainRecipe>(
                            tv.clone(),
                        ) {
                            Ok(tr) => Some(tr),
                            Err(e) => {
                                let msg = mcp_param_error(
                                    "forge_scatter_props",
                                    &format!("terrain_recipe ({})", e),
                                    "{\n  \"terrain_recipe\": { \"biome\": \"hills\", \"width\": 32, \"depth\": 32 }\n}",
                                );
                                return Some(JsonRpcResponse::error(id, -32602, msg));
                            }
                        }
                    } else {
                        None
                    };
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::ForgeScatterProps {
                            recipe,
                            terrain_recipe,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al dispersar props en Level Forge",
                        )),
                    }
                }
                "forge_create_rigged_character" => {
                    let preset = args
                        .get("preset")
                        .and_then(|v| v.as_str())
                        .unwrap_or("mech_biped")
                        .to_string();
                    let id_prefix = args
                        .get("id_prefix")
                        .and_then(|v| v.as_str())
                        .unwrap_or("char")
                        .to_string();
                    let position =
                        if let Some(arr) = args.get("position").and_then(|v| v.as_array()) {
                            [
                                arr.get(0).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                                arr.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                                arr.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                            ]
                        } else {
                            [0.0, 0.0, 0.0]
                        };
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::ForgeCreateRiggedCharacter {
                            preset,
                            id_prefix,
                            position,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al crear personaje riggeado",
                        )),
                    }
                }
                "forge_spawn_vfx" => {
                    let preset = args
                        .get("preset")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let recipe = if let Some(rv) = args.get("recipe") {
                        match serde_json::from_value::<crate::vfx_forge::VfxRecipe>(rv.clone()) {
                            Ok(r) => Some(r),
                            Err(e) => {
                                let msg = mcp_param_error(
                                    "forge_spawn_vfx",
                                    &format!("recipe ({})", e),
                                    "{\n  \"preset\": \"explosion\",\n  \"position\": [0.0, 1.0, 0.0]\n}",
                                );
                                return Some(JsonRpcResponse::error(id, -32602, msg));
                            }
                        }
                    } else {
                        None
                    };
                    if preset.is_none() && recipe.is_none() {
                        let msg = mcp_param_error(
                            "forge_spawn_vfx",
                            "preset | recipe",
                            "{\n  \"preset\": \"explosion\",\n  \"position\": [0.0, 1.0, 0.0]\n}",
                        );
                        return Some(JsonRpcResponse::error(id, -32602, msg));
                    }
                    let position = args.get("position").and_then(|v| v.as_array()).map(|arr| {
                        [
                            arr.get(0).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                            arr.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                            arr.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                        ]
                    });
                    let attach_to_entity = args
                        .get("attach_to_entity")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());

                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::ForgeSpawnVfx {
                            preset,
                            recipe,
                            position,
                            attach_to_entity,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al disparar VFX",
                        )),
                    }
                }
                "forge_create_smooth_world" => {
                    let width_chunks = args
                        .get("width_chunks")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(6) as i32;
                    let depth_chunks = args
                        .get("depth_chunks")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(6) as i32;
                    let seed = args.get("seed").and_then(|v| v.as_u64()).unwrap_or(4242) as u32;
                    let name = args
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("elysia")
                        .to_string();
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::ForgeCreateSmoothWorld {
                            width_chunks,
                            depth_chunks,
                            seed,
                            name,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(id, -32000, "Timeout al generar mundo smooth voxel")),
                    }
                }
                "forge_create_voxel_world" => {
                    let width_chunks = args
                        .get("width_chunks")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(2) as usize;
                    let depth_chunks = args
                        .get("depth_chunks")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(2) as usize;
                    let seed = args.get("seed").and_then(|v| v.as_u64()).unwrap_or(42);
                    let terrain_type = args
                        .get("terrain_type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("hills")
                        .to_string();
                    let name = args
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("voxel_world")
                        .to_string();

                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::ForgeCreateVoxelWorld {
                            width_chunks,
                            depth_chunks,
                            seed,
                            terrain_type,
                            name,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al generar mundo voxel",
                        )),
                    }
                }
                "forge_spawn_controller" => {
                    let controller_type = match args.get("controller_type").and_then(|v| v.as_str())
                    {
                        Some(t) => t.to_string(),
                        None => {
                            let msg = mcp_param_error(
                                "forge_spawn_controller",
                                "controller_type",
                                "{\n  \"controller_type\": \"fps\", // 'fps' | 'third_person' | 'top_down' | 'vehicle'\n  \"entity_id\": \"player\",\n  \"position\": [0.0, 2.0, 0.0]\n}",
                            );
                            return Some(JsonRpcResponse::error(id, -32602, msg));
                        }
                    };
                    let entity_id = args
                        .get("entity_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("player")
                        .to_string();
                    let position =
                        if let Some(arr) = args.get("position").and_then(|v| v.as_array()) {
                            [
                                arr.get(0).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                                arr.get(1).and_then(|v| v.as_f64()).unwrap_or(2.0) as f32,
                                arr.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                            ]
                        } else {
                            [0.0, 2.0, 0.0]
                        };
                    let voxel_collision = args
                        .get("voxel_collision")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let speed = args.get("speed").and_then(|v| v.as_f64()).map(|f| f as f32);
                    let jump_force = args
                        .get("jump_force")
                        .and_then(|v| v.as_f64())
                        .map(|f| f as f32);
                    let overwrite = args
                        .get("overwrite")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);

                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::ForgeSpawnController {
                            controller_type,
                            entity_id,
                            position,
                            voxel_collision,
                            speed,
                            jump_force,
                            overwrite,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }], "data": val }),
                        )),
                        Ok(Err(err)) => Some(JsonRpcResponse::error(id, -32000, err)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al instanciar controlador de jugador",
                        )),
                    }
                }
                "find_path" => {
                    let from_arr = match args.get("from").and_then(|v| v.as_array()) {
                        Some(arr) if arr.len() == 3 => [
                            arr[0].as_f64().unwrap_or(0.0) as f32,
                            arr[1].as_f64().unwrap_or(0.0) as f32,
                            arr[2].as_f64().unwrap_or(0.0) as f32,
                        ],
                        _ => {
                            return Some(JsonRpcResponse::error(
                                id,
                                -32602,
                                mcp_param_error(
                                    "find_path",
                                    "from",
                                    "{\n  \"from\": [0.0, 0.0, 0.0],\n  \"to\": [10.0, 0.0, 10.0]\n}",
                                ),
                            ));
                        }
                    };
                    let to_arr = match args.get("to").and_then(|v| v.as_array()) {
                        Some(arr) if arr.len() == 3 => [
                            arr[0].as_f64().unwrap_or(0.0) as f32,
                            arr[1].as_f64().unwrap_or(0.0) as f32,
                            arr[2].as_f64().unwrap_or(0.0) as f32,
                        ],
                        _ => {
                            return Some(JsonRpcResponse::error(
                                id,
                                -32602,
                                mcp_param_error(
                                    "find_path",
                                    "to",
                                    "{\n  \"from\": [0.0, 0.0, 0.0],\n  \"to\": [10.0, 0.0, 10.0]\n}",
                                ),
                            ));
                        }
                    };
                    let max_steps = args
                        .get("max_steps")
                        .and_then(|v| v.as_u64())
                        .map(|s| s as usize);

                    let (resp_tx, resp_rx) = oneshot::channel();
                    let send_res = cmd_tx
                        .send(McpCommand::FindPath {
                            from: from_arr,
                            to: to_arr,
                            max_steps,
                            respond_to: resp_tx,
                        })
                        .await;

                    if send_res.is_err() {
                        return Some(JsonRpcResponse::error(id, -32000, "Engine channel closed"));
                    }

                    match resp_rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(id, val)),
                        Ok(Err(e)) => Some(JsonRpcResponse::error(id, -32000, e)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Engine dropped response",
                        )),
                    }
                }
                "configure_rtt" => {
                    let target_id = match args.get("target_id").and_then(|v| v.as_str()) {
                        Some(s) if !s.is_empty() => s.to_string(),
                        _ => {
                            return Some(JsonRpcResponse::error(
                                id,
                                -32602,
                                mcp_param_error(
                                    "configure_rtt",
                                    "target_id",
                                    "{\n  \"target_id\": \"cctv1\",\n  \"width\": 640,\n  \"height\": 480\n}",
                                ),
                            ));
                        }
                    };
                    let width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(320) as u32;
                    let height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(240) as u32;
                    let camera_entity = args
                        .get("camera_entity")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let display_entity = args
                        .get("display_entity")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let fov = args.get("fov").and_then(|v| v.as_f64()).map(|f| f as f32);
                    let update_hz = args
                        .get("update_hz")
                        .and_then(|v| v.as_f64())
                        .map(|f| f as f32);
                    let as_emissive = args.get("as_emissive").and_then(|v| v.as_bool());

                    let (resp_tx, resp_rx) = oneshot::channel();
                    let send_res = cmd_tx
                        .send(McpCommand::ConfigureRtt {
                            target_id,
                            width,
                            height,
                            camera_entity,
                            display_entity,
                            fov,
                            update_hz,
                            as_emissive,
                            respond_to: resp_tx,
                        })
                        .await;

                    if send_res.is_err() {
                        return Some(JsonRpcResponse::error(id, -32000, "Engine channel closed"));
                    }

                    match resp_rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(id, val)),
                        Ok(Err(e)) => Some(JsonRpcResponse::error(id, -32000, e)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Engine dropped response",
                        )),
                    }
                }
                "net_status" => {
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::GetNetStatus { respond_to: tx })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(status) => Some(JsonRpcResponse::success(
                            id,
                            json!({
                                "content": [{
                                    "type": "text",
                                    "text": serde_json::to_string_pretty(&status).unwrap_or_default()
                                }],
                                "data": status
                            }),
                        )),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al consultar net_status",
                        )),
                    }
                }
                "get_frame_metrics" => {
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::GetFrameMetrics { respond_to: tx })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(metrics) => Some(JsonRpcResponse::success(
                            id,
                            json!({
                                "content": [{
                                    "type": "text",
                                    "text": serde_json::to_string_pretty(&metrics).unwrap_or_default()
                                }],
                                "data": metrics
                            }),
                        )),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al consultar frame_metrics",
                        )),
                    }
                }
                "run_benchmark" => {
                    let name = match args.get("name").and_then(|v| v.as_str()) {
                        Some(s) if !s.trim().is_empty() => s.trim().to_string(),
                        _ => {
                            return Some(JsonRpcResponse::error(
                                id,
                                -32602,
                                mcp_param_error(
                                    "run_benchmark",
                                    "name",
                                    "{\n  \"name\": \"world_transforms\",\n  \"iterations\": 50\n}",
                                ),
                            ));
                        }
                    };
                    let iterations = args
                        .get("iterations")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(50) as usize;
                    let (tx, rx) = oneshot::channel();
                    if cmd_tx
                        .send(McpCommand::RunBenchmark {
                            name,
                            iterations,
                            respond_to: tx,
                        })
                        .await
                        .is_err()
                    {
                        return Some(JsonRpcResponse::error(id, -32000, "Motor no disponible"));
                    }
                    match rx.await {
                        Ok(Ok(val)) => Some(JsonRpcResponse::success(
                            id,
                            json!({
                                "content": [{
                                    "type": "text",
                                    "text": serde_json::to_string_pretty(&val).unwrap_or_default()
                                }],
                                "data": val
                            }),
                        )),
                        Ok(Err(e)) => Some(JsonRpcResponse::error(id, -32000, e)),
                        Err(_) => Some(JsonRpcResponse::error(
                            id,
                            -32000,
                            "Timeout al ejecutar benchmark",
                        )),
                    }
                }
                "lint_lua" => {
                    let (label, diags) =
                        if let Some(path) = args.get("path").and_then(|v| v.as_str()) {
                            let absolute = match crate::path_safety::resolve_relative(path) {
                                Ok(p) => p,
                                Err(e) => return Some(JsonRpcResponse::error(id, -32602, e)),
                            };
                            match lint_lua_file(&absolute.to_string_lossy()) {
                                Ok(d) => (path.to_string(), d),
                                Err(e) => return Some(JsonRpcResponse::error(id, -32000, e)),
                            }
                        } else if let Some(code) = args.get("code").and_then(|v| v.as_str()) {
                            ("<inline>".to_string(), lint_lua_source(code))
                        } else {
                            return Some(JsonRpcResponse::error(
                                id,
                                -32602,
                                mcp_param_error(
                                    "lint_lua",
                                    "path or code",
                                    "{\n  \"path\": \"assets/scripts/player.lua\"\n}",
                                ),
                            ));
                        };
                    let val = lint_result_json(&label, &diags);
                    Some(JsonRpcResponse::success(
                        id,
                        json!({
                            "content": [{
                                "type": "text",
                                "text": format_diagnostics(&label, &diags)
                            }],
                            "data": val
                        }),
                    ))
                }
                "smoke_test_scene" => {
                    let path = match args.get("path").and_then(|v| v.as_str()) {
                        Some(s) if !s.trim().is_empty() => s.trim().to_string(),
                        _ => {
                            return Some(JsonRpcResponse::error(
                                id,
                                -32602,
                                mcp_param_error(
                                    "smoke_test_scene",
                                    "path",
                                    "{\n  \"path\": \"assets/scene.json\"\n}",
                                ),
                            ));
                        }
                    };
                    match smoke_test_scene_json(&path) {
                        Ok(val) => Some(JsonRpcResponse::success(
                            id,
                            json!({
                                "content": [{
                                    "type": "text",
                                    "text": serde_json::to_string_pretty(&val).unwrap_or_default()
                                }],
                                "data": val
                            }),
                        )),
                        Err(e) => Some(JsonRpcResponse::error(id, -32000, e)),
                    }
                }
                _ => Some(JsonRpcResponse::error(
                    id,
                    -32601,
                    format!("Herramienta desconocida: {}", tool_name),
                )),
            }
        }
        _ => Some(JsonRpcResponse::error(
            id,
            -32601,
            format!("Metodo desconocido: {}", req.method),
        )),
    }
}

pub struct McpServerHandle {
    pub bound_addr: SocketAddr,
    pub _rt: Arc<tokio::runtime::Runtime>,
}

pub fn verify_mcp_auth(headers: &str, expected_token: Option<&str>) -> bool {
    let Some(token) = expected_token else {
        return true;
    };
    let clean_token = token.trim();
    if clean_token.is_empty() {
        return true;
    }
    for line in headers.lines() {
        let line_trim = line.trim();
        if line_trim.to_ascii_lowercase().starts_with("authorization:") {
            if let Some((_, val)) = line_trim.split_once(':') {
                let token_part = val.trim();
                if let Some(bearer) = token_part.strip_prefix("Bearer ") {
                    if bearer.trim() == clean_token {
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub fn start_mcp_server(
    cmd_tx: mpsc::Sender<McpCommand>,
    port: u16,
    auth_token: Option<String>,
) -> McpServerHandle {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let std_listener = match std::net::TcpListener::bind(addr) {
        Ok(l) => l,
        Err(_) => std::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .expect("Failed to bind TCP port for MCP server"),
    };
    std_listener
        .set_nonblocking(true)
        .expect("Failed to set nonblocking on MCP TCP listener");
    let bound_addr = std_listener.local_addr().expect("Failed to get local addr");

    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("Failed to build tokio runtime for MCP server"),
    );

    let _guard = rt.enter();

    // Spawn async tasks on Tokio runtime
    let cmd_tx_http = cmd_tx.clone();
    let token_bg = auth_token.clone();
    rt.spawn(async move {
        let listener = match TcpListener::from_std(std_listener) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("Failed to convert std TcpListener to tokio: {}", e);
                return;
            }
        };
        let listener_arc = Arc::new(listener);

        loop {
            if let Ok((mut socket, _)) = listener_arc.accept().await {
                let cmd_tx_conn = cmd_tx_http.clone();
                let token_conn = token_bg.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut temp = [0u8; 1024];
                    let mut header_end = None;

                    loop {
                        let n = match socket.read(&mut temp).await {
                            Ok(n) if n > 0 => n,
                            _ => break,
                        };
                        buf.extend_from_slice(&temp[..n]);
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = Some(pos);
                            break;
                        }
                    }

                    let header_pos = match header_end {
                        Some(pos) => pos,
                        None => return,
                    };

                    let headers_str = String::from_utf8_lossy(&buf[..header_pos]).to_string();

                    // Handle CORS pre-flight
                    if headers_str.starts_with("OPTIONS") {
                        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: POST, GET, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization\r\n\r\n";
                        let _ = socket.write_all(resp.as_bytes()).await;
                        return;
                    }

                    // Optional Bearer Token Authentication
                    if !verify_mcp_auth(&headers_str, token_conn.as_deref()) {
                        let resp = "HTTP/1.1 401 Unauthorized\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n401 Unauthorized: Missing or invalid Authorization Bearer token\r\n";
                        let _ = socket.write_all(resp.as_bytes()).await;
                        return;
                    }

                    let mut content_length: usize = 0;
                    for line in headers_str.lines() {
                        if line.to_ascii_lowercase().starts_with("content-length:") {
                            if let Some(val) = line.split(':').nth(1) {
                                content_length = val.trim().parse::<usize>().unwrap_or(0);
                            }
                        }
                    }

                    let body_start = header_pos + 4;
                    let mut body_bytes = buf[body_start..].to_vec();
                    while body_bytes.len() < content_length {
                        let n = match socket.read(&mut temp).await {
                            Ok(n) if n > 0 => n,
                            _ => break,
                        };
                        body_bytes.extend_from_slice(&temp[..n]);
                    }

                    let body_str = String::from_utf8_lossy(&body_bytes).to_string();

                    if let Ok(req) = serde_json::from_str::<JsonRpcRequest>(body_str.trim()) {
                        let maybe_resp = handle_jsonrpc(&cmd_tx_conn, req).await;
                        if let Some(resp) = maybe_resp {
                            let resp_json = serde_json::to_string(&resp).unwrap_or_default();
                            let http_resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\n\r\n{}",
                                resp_json.len(),
                                resp_json
                            );
                            let _ = socket.write_all(http_resp.as_bytes()).await;
                        }
                    } else {
                        let err_resp = json!({
                            "jsonrpc": "2.0",
                            "error": { "code": -32700, "message": "Parse error: expected valid JSON-RPC 2.0" }
                        });
                        let resp_json = err_resp.to_string();
                        let http_resp = format!(
                            "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\n\r\n{}",
                            resp_json.len(),
                            resp_json
                        );
                        let _ = socket.write_all(http_resp.as_bytes()).await;
                    }
                });
            }
        }
    });

    // Also spawn stdio listener in background
    let cmd_tx_stdio = cmd_tx.clone();
    rt.spawn(async move {
        let stdin = tokio::io::stdin();
        let reader = BufReader::new(stdin);
        let mut lines = reader.lines();

        while let Ok(Some(line)) = lines.next_line().await {
            let trimmed = line.trim();
            if trimmed.is_empty() || !trimmed.starts_with('{') {
                continue;
            }
            if let Ok(req) = serde_json::from_str::<JsonRpcRequest>(trimmed) {
                if let Some(resp) = handle_jsonrpc(&cmd_tx_stdio, req).await {
                    if let Ok(resp_json) = serde_json::to_string(&resp) {
                        let mut stdout = tokio::io::stdout();
                        let _ = stdout.write_all(resp_json.as_bytes()).await;
                        let _ = stdout.write_all(b"\n").await;
                        let _ = stdout.flush().await;
                    }
                }
            }
        }
    });

    McpServerHandle {
        bound_addr,
        _rt: rt,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mcp_v3_structs_serialization() {
        let stats = PerformanceStatsResponse {
            fps: 60.5,
            frame_time_ms: 16.52,
            entities: 42,
            draw_calls: 3,
            active_particles: 150,
            physics_bodies: 12,
        };
        let json_str = serde_json::to_string(&stats).unwrap();
        assert!(json_str.contains("\"fps\":60.5"));
        assert!(json_str.contains("\"draw_calls\":3"));

        let child = SceneTreeNode {
            id: "child_sword".to_string(),
            mesh: "cube".to_string(),
            parent: Some("player".to_string()),
            components: vec!["Transform".to_string(), "MeshRender".to_string()],
            children: Vec::new(),
        };

        let root = SceneTreeNode {
            id: "player".to_string(),
            mesh: "sphere".to_string(),
            parent: None,
            components: vec![
                "Transform".to_string(),
                "MeshRender".to_string(),
                "ScriptComponent".to_string(),
            ],
            children: vec![child],
        };

        let tree = SceneTreeResponse {
            selected_entity: Some("player".to_string()),
            root_nodes: vec![root],
            total_entities: 2,
        };

        let tree_json = serde_json::to_string_pretty(&tree).unwrap();
        assert!(tree_json.contains("\"selected_entity\": \"player\""));
        assert!(tree_json.contains("\"child_sword\""));
    }

    #[test]
    fn test_mcp_forge_tools_schema_and_commands() {
        let recipe = crate::modeler::preset_spaceship();
        let recipe_json = serde_json::to_value(&recipe).unwrap();
        assert_eq!(recipe.name, "spaceship");
        assert!(recipe_json.get("parts").is_some());

        // Test tools/list contains forge tools
        let req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "tools/list".to_string(),
            params: None,
        };
        let (cmd_tx, _cmd_rx) = mpsc::channel(1);
        let resp = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(async { handle_jsonrpc(&cmd_tx, req).await })
            .unwrap();
        let resp_json = serde_json::to_value(&resp).unwrap();
        let resp_str = resp_json.to_string();
        assert!(resp_str.contains("forge_create_model"));
        assert!(resp_str.contains("forge_bake_glb"));
        assert!(resp_str.contains("forge_capture_turnaround"));
        assert!(resp_str.contains("forge_create_music"));
        assert!(resp_str.contains("set_music_intensity"));
        assert!(resp_str.contains("forge_generate_terrain"));
        assert!(resp_str.contains("forge_generate_dungeon"));
        assert!(resp_str.contains("forge_scatter_props"));
        assert!(resp_str.contains("forge_create_rigged_character"));
        assert!(resp_str.contains("forge_spawn_vfx"));
        assert!(resp_str.contains("forge_create_voxel_world"));
        assert!(resp_str.contains("forge_spawn_controller"));
        assert!(resp_str.contains("get_engine_docs"));
        assert!(resp_str.contains("load_scene"));
        assert!(resp_str.contains("set_play_mode"));
    }

    #[test]
    fn test_get_engine_docs_all_sections() {
        let (cmd_tx, _cmd_rx) = mpsc::channel(1);
        let rt = tokio::runtime::Runtime::new().unwrap();

        // 1. With topic: "all"
        let req_all = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(101)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "get_engine_docs",
                "arguments": { "topic": "all" }
            })),
        };
        let resp = rt
            .block_on(async { handle_jsonrpc(&cmd_tx, req_all).await })
            .expect("Response expected");

        let resp_json = serde_json::to_value(&resp).unwrap();
        let content_text = resp_json["result"]["content"][0]["text"].as_str().unwrap();

        assert!(content_text.contains("Working Dir:"));
        assert!(content_text.contains("Assets Dir:"));
        assert!(content_text.contains("## quickstart"));
        assert!(content_text.contains("## scene_json"));
        assert!(content_text.contains("## lua_core"));
        assert!(content_text.contains("## lua_ui"));
        assert!(content_text.contains("## lua_vfx_audio"));
        assert!(content_text.contains("## lua_ai_rig"));
        assert!(content_text.contains("## mcp_workflow"));

        // 2. Default without arguments
        let req_default = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(102)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "get_engine_docs"
            })),
        };
        let resp_default = rt
            .block_on(async { handle_jsonrpc(&cmd_tx, req_default).await })
            .expect("Response expected");
        let resp_default_json = serde_json::to_value(&resp_default).unwrap();
        let default_text = resp_default_json["result"]["content"][0]["text"]
            .as_str()
            .unwrap();
        assert_eq!(content_text, default_text);
    }

    #[test]
    fn test_get_engine_docs_topic_filtering() {
        let (cmd_tx, _cmd_rx) = mpsc::channel(1);
        let rt = tokio::runtime::Runtime::new().unwrap();

        // Topic: "lua_ui"
        let req_ui = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(103)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "get_engine_docs",
                "arguments": { "topic": "lua_ui" }
            })),
        };
        let resp_ui = rt
            .block_on(async { handle_jsonrpc(&cmd_tx, req_ui).await })
            .expect("Response expected");
        let resp_ui_json = serde_json::to_value(&resp_ui).unwrap();
        let ui_text = resp_ui_json["result"]["content"][0]["text"]
            .as_str()
            .unwrap();

        assert!(ui_text.contains("Working Dir:"));
        assert!(ui_text.contains("## lua_ui"));
        assert!(ui_text.contains("ui_button"));
        assert!(ui_text.contains("ui_panel"));
        assert!(!ui_text.contains("## scene_json"));
        assert!(!ui_text.contains("## quickstart"));
        assert!(!ui_text.contains("## lua_ai_rig"));
        assert!(ui_text.len() < ENGINE_DOCS.len() / 2);

        // Topic: "scene_json"
        let req_scene = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(104)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "get_engine_docs",
                "arguments": { "topic": "scene_json" }
            })),
        };
        let resp_scene = rt
            .block_on(async { handle_jsonrpc(&cmd_tx, req_scene).await })
            .expect("Response expected");
        let resp_scene_json = serde_json::to_value(&resp_scene).unwrap();
        let scene_text = resp_scene_json["result"]["content"][0]["text"]
            .as_str()
            .unwrap();

        assert!(scene_text.contains("## scene_json"));
        assert!(scene_text.contains("\"camera\""));
        assert!(scene_text.contains("\"post_process\""));
        assert!(scene_text.contains("\"environment\""));
        assert!(!scene_text.contains("## lua_ui"));

        // Topic: invalid/unknown
        let req_unknown = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(105)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "get_engine_docs",
                "arguments": { "topic": "non_existent_topic" }
            })),
        };
        let resp_unknown = rt
            .block_on(async { handle_jsonrpc(&cmd_tx, req_unknown).await })
            .expect("Response expected");
        let resp_unknown_json = serde_json::to_value(&resp_unknown).unwrap();
        let unknown_text = resp_unknown_json["result"]["content"][0]["text"]
            .as_str()
            .unwrap();
        assert!(unknown_text.contains("Error: Topic 'non_existent_topic' not found"));
    }

    #[test]
    fn test_mcp_load_scene_and_set_play_mode_dispatch() {
        let (cmd_tx, mut cmd_rx) = mpsc::channel(2);
        let rt = tokio::runtime::Runtime::new().unwrap();

        // 1. Test load_scene dispatch
        let req_load = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(201)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "load_scene",
                "arguments": { "path": "my_level.json" }
            })),
        };

        let handle = rt.spawn(async move {
            if let Some(cmd) = cmd_rx.recv().await {
                match cmd {
                    McpCommand::LoadScene { path, respond_to } => {
                        assert_eq!(path, "assets/my_level.json");
                        let _ = respond_to.send(Ok(json!({
                            "success": true,
                            "scene": path,
                            "entities": 10
                        })));
                    }
                    _ => panic!("Expected LoadScene command"),
                }
            }
            if let Some(cmd) = cmd_rx.recv().await {
                match cmd {
                    McpCommand::SetPlayMode {
                        playing,
                        mode: _,
                        respond_to,
                    } => {
                        assert_eq!(playing, Some(true));
                        let _ = respond_to.send(Ok(json!({
                            "success": true,
                            "playing": true
                        })));
                    }
                    _ => panic!("Expected SetPlayMode command"),
                }
            }
        });

        let resp_load = rt
            .block_on(async { handle_jsonrpc(&cmd_tx, req_load).await })
            .expect("Response expected");
        let resp_load_val = serde_json::to_value(&resp_load).unwrap();
        assert_eq!(resp_load_val["result"]["data"]["success"], true);
        assert_eq!(
            resp_load_val["result"]["data"]["scene"],
            "assets/my_level.json"
        );
        assert_eq!(resp_load_val["result"]["data"]["entities"], 10);

        // 2. Test set_play_mode dispatch
        let req_play = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(202)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "set_play_mode",
                "arguments": { "playing": true }
            })),
        };
        let resp_play = rt
            .block_on(async { handle_jsonrpc(&cmd_tx, req_play).await })
            .expect("Response expected");
        let resp_play_val = serde_json::to_value(&resp_play).unwrap();
        assert_eq!(resp_play_val["result"]["data"]["success"], true);
        assert_eq!(resp_play_val["result"]["data"]["playing"], true);

        rt.block_on(handle).unwrap();
    }

    #[test]
    fn test_mcp_param_error_hints_and_validation() {
        let err_msg = mcp_param_error(
            "load_scene",
            "path",
            "{\n  \"path\": \"assets/scene.json\"\n}",
        );
        assert!(err_msg.contains("Invalid or missing parameter 'path' for tool 'load_scene'"));
        assert!(err_msg.contains("\"path\": \"assets/scene.json\""));

        let (cmd_tx, _cmd_rx) = mpsc::channel(2);
        let rt = tokio::runtime::Runtime::new().unwrap();

        // 1. Missing 'path' in load_scene
        let req_missing = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(301)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "load_scene",
                "arguments": {}
            })),
        };
        let resp = rt
            .block_on(async { handle_jsonrpc(&cmd_tx, req_missing).await })
            .expect("Response expected");
        let val = serde_json::to_value(&resp).unwrap();
        assert_eq!(val["error"]["code"], -32602);
        let msg = val["error"]["message"].as_str().unwrap();
        assert!(msg.contains("Invalid or missing parameter 'path'"));
        assert!(msg.contains("Expected minimal valid JSON"));

        // 2. Missing 'id' in delete_entity
        let req_del = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(302)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "delete_entity",
                "arguments": {}
            })),
        };
        let resp_del = rt
            .block_on(async { handle_jsonrpc(&cmd_tx, req_del).await })
            .expect("Response expected");
        let val_del = serde_json::to_value(&resp_del).unwrap();
        assert_eq!(val_del["error"]["code"], -32602);
        assert!(val_del["error"]["message"]
            .as_str()
            .unwrap()
            .contains("parameter 'id'"));
    }

    #[test]
    fn test_mcp_forge_spawn_controller_dispatch() {
        let rt = tokio::runtime::Runtime::new().unwrap();

        for ctype in &["fps", "third_person", "top_down", "vehicle"] {
            let (cmd_tx, mut cmd_rx) = mpsc::channel(1);
            let req = JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(json!(401)),
                method: "tools/call".to_string(),
                params: Some(json!({
                    "name": "forge_spawn_controller",
                    "arguments": {
                        "controller_type": ctype,
                        "entity_id": format!("{}_hero", ctype),
                        "position": [0.0, 3.0, 0.0],
                        "voxel_collision": true,
                        "speed": 12.5,
                        "jump_force": 8.0,
                        "overwrite": true
                    }
                })),
            };

            let ctype_clone = ctype.to_string();
            let handle = rt.spawn(async move {
                if let Some(cmd) = cmd_rx.recv().await {
                    match cmd {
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
                            assert_eq!(controller_type, ctype_clone);
                            assert_eq!(entity_id, format!("{}_hero", ctype_clone));
                            assert_eq!(position, [0.0, 3.0, 0.0]);
                            assert_eq!(voxel_collision, true);
                            assert_eq!(speed, Some(12.5));
                            assert_eq!(jump_force, Some(8.0));
                            assert_eq!(overwrite, true);
                            let _ = respond_to.send(Ok(json!({
                                "success": true,
                                "controller_type": controller_type,
                                "entity_id": entity_id
                            })));
                        }
                        _ => panic!("Expected ForgeSpawnController command"),
                    }
                }
            });

            let resp = rt
                .block_on(async { handle_jsonrpc(&cmd_tx, req).await })
                .expect("Response expected");
            let val = serde_json::to_value(&resp).unwrap();
            assert_eq!(val["result"]["data"]["success"], true);
            assert_eq!(val["result"]["data"]["controller_type"], *ctype);

            rt.block_on(handle).unwrap();
        }
    }

    #[test]
    fn test_mcp_auth_bearer_token() {
        assert!(verify_mcp_auth("Host: localhost\r\n", None));
        assert!(!verify_mcp_auth("Host: localhost\r\n", Some("secret123")));
        assert!(!verify_mcp_auth(
            "Authorization: Bearer wrong\r\n",
            Some("secret123")
        ));
        assert!(verify_mcp_auth(
            "Host: localhost\r\nAuthorization: Bearer secret123\r\n",
            Some("secret123")
        ));
        assert!(verify_mcp_auth(
            "authorization: Bearer secret123\r\n",
            Some("secret123")
        ));
    }

    #[test]
    fn test_mcp_find_path_dispatch() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (cmd_tx, mut cmd_rx) = mpsc::channel(1);

        let req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(42)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "find_path",
                "arguments": {
                    "from": [1.0, 0.0, 2.0],
                    "to": [5.0, 0.0, 6.0],
                    "max_steps": 1000
                }
            })),
        };

        let handle = rt.spawn(async move {
            if let Some(cmd) = cmd_rx.recv().await {
                match cmd {
                    McpCommand::FindPath {
                        from,
                        to,
                        max_steps,
                        respond_to,
                    } => {
                        assert_eq!(from, [1.0, 0.0, 2.0]);
                        assert_eq!(to, [5.0, 0.0, 6.0]);
                        assert_eq!(max_steps, Some(1000));
                        let _ = respond_to.send(Ok(json!({
                            "found": true,
                            "count": 2,
                            "waypoints": [[1.0, 0.0, 2.0], [5.0, 0.0, 6.0]]
                        })));
                    }
                    _ => panic!("Expected FindPath command"),
                }
            }
        });

        let resp = rt
            .block_on(async { handle_jsonrpc(&cmd_tx, req).await })
            .expect("Response expected");
        let val = serde_json::to_value(&resp).unwrap();
        assert_eq!(val["result"]["found"], true);
        assert_eq!(val["result"]["count"], 2);

        rt.block_on(handle).unwrap();
    }
    #[test]
    fn test_mcp_configure_rtt_dispatch() {
        let (cmd_tx, mut cmd_rx) = mpsc::channel(1);
        let rt = tokio::runtime::Runtime::new().unwrap();

        let req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(99)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "configure_rtt",
                "arguments": {
                    "target_id": "cctv_plaza",
                    "width": 640,
                    "height": 480,
                    "camera_entity": "cam1",
                    "display_entity": "screen1",
                    "fov": 70.0,
                    "update_hz": 20.0,
                    "as_emissive": true
                }
            })),
        };

        let handle = rt.spawn(async move {
            if let Some(cmd) = cmd_rx.recv().await {
                match cmd {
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
                        assert_eq!(target_id, "cctv_plaza");
                        assert_eq!(width, 640);
                        assert_eq!(height, 480);
                        assert_eq!(camera_entity, Some("cam1".to_string()));
                        assert_eq!(display_entity, Some("screen1".to_string()));
                        assert_eq!(fov, Some(70.0));
                        assert_eq!(update_hz, Some(20.0));
                        assert_eq!(as_emissive, Some(true));
                        let _ = respond_to.send(Ok(json!({
                            "status": "success",
                            "target_id": target_id
                        })));
                    }
                    _ => panic!("Expected ConfigureRtt command"),
                }
            }
        });

        let resp = rt
            .block_on(async { handle_jsonrpc(&cmd_tx, req).await })
            .expect("Response expected");
        let val = serde_json::to_value(&resp).unwrap();
        assert_eq!(val["result"]["status"], "success");
        assert_eq!(val["result"]["target_id"], "cctv_plaza");

        rt.block_on(handle).unwrap();
    }
    #[test]
    fn test_mcp_net_status_dispatch() {
        let (cmd_tx, mut cmd_rx) = mpsc::channel(1);
        let rt = tokio::runtime::Runtime::new().unwrap();

        let req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(101)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "net_status",
                "arguments": {}
            })),
        };

        let handle_task = rt.spawn(async move { handle_jsonrpc(&cmd_tx, req).await });

        let cmd = rt.block_on(async { cmd_rx.recv().await }).unwrap();
        match cmd {
            McpCommand::GetNetStatus { respond_to } => {
                let _ = respond_to.send(NetStatusResponse {
                    role: "Server".to_string(),
                    peer_count: 2,
                    rtt_ms: 18.5,
                    tx_bytes_sec: 1024.0,
                    rx_bytes_sec: 512.0,
                    active_replicated_entities: 4,
                });
            }
            _ => panic!("Expected GetNetStatus command"),
        }

        let resp = rt.block_on(handle_task).unwrap().unwrap();
        assert_eq!(resp.id, Some(json!(101)));
        assert!(resp.result.is_some());
        let res_json = resp.result.unwrap();
        assert!(res_json.to_string().contains("Server"));
        assert!(res_json.to_string().contains("18.5"));
    }

    #[test]
    fn test_mcp_profiling_tools_dispatch_and_listing() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (cmd_tx, mut cmd_rx) = mpsc::channel(2);

        let list_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(200)),
            method: "tools/list".to_string(),
            params: None,
        };
        let list_resp = rt.block_on(handle_jsonrpc(&cmd_tx, list_req)).unwrap();
        let list_json = serde_json::to_value(list_resp.result.unwrap()).unwrap();
        let tool_names: Vec<&str> = list_json["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(tool_names.contains(&"get_frame_metrics"));
        assert!(tool_names.contains(&"run_benchmark"));

        let metrics_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(201)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "get_frame_metrics",
                "arguments": {}
            })),
        };
        let metrics_tx = cmd_tx.clone();
        let metrics_task = rt.spawn(async move { handle_jsonrpc(&metrics_tx, metrics_req).await });
        let metrics_cmd = rt.block_on(async { cmd_rx.recv().await }).unwrap();
        match metrics_cmd {
            McpCommand::GetFrameMetrics { respond_to } => {
                let _ = respond_to.send(json!({
                    "lua_update": { "p50_ms": 1.0, "p95_ms": 1.5, "p99_ms": 2.0 }
                }));
            }
            _ => panic!("Expected GetFrameMetrics command"),
        }
        let metrics_resp = rt.block_on(metrics_task).unwrap().unwrap();
        let metrics_json = serde_json::to_value(metrics_resp.result.unwrap()).unwrap();
        assert_eq!(metrics_json["data"]["lua_update"]["p95_ms"], 1.5);

        let bench_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(202)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "run_benchmark",
                "arguments": { "name": "world_transforms", "iterations": 3 }
            })),
        };
        let bench_tx = cmd_tx.clone();
        let bench_task = rt.spawn(async move { handle_jsonrpc(&bench_tx, bench_req).await });
        let bench_cmd = rt.block_on(async { cmd_rx.recv().await }).unwrap();
        match bench_cmd {
            McpCommand::RunBenchmark {
                name,
                iterations,
                respond_to,
            } => {
                assert_eq!(name, "world_transforms");
                assert_eq!(iterations, 3);
                let _ = respond_to.send(Ok(json!({
                    "name": name,
                    "iterations": iterations,
                    "stats": { "count": 3 }
                })));
            }
            _ => panic!("Expected RunBenchmark command"),
        }
        let bench_resp = rt.block_on(bench_task).unwrap().unwrap();
        let bench_json = serde_json::to_value(bench_resp.result.unwrap()).unwrap();
        assert_eq!(bench_json["data"]["stats"]["count"], 3);
    }

    #[test]
    fn test_mcp_lint_and_smoke_tools() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (cmd_tx, _cmd_rx) = mpsc::channel(2);

        let list_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(210)),
            method: "tools/list".to_string(),
            params: None,
        };
        let list_resp = rt.block_on(handle_jsonrpc(&cmd_tx, list_req)).unwrap();
        let list_json = serde_json::to_value(list_resp.result.unwrap()).unwrap();
        let tool_names: Vec<&str> = list_json["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(tool_names.contains(&"lint_lua"));
        assert!(tool_names.contains(&"smoke_test_scene"));

        let lint_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(211)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "lint_lua",
                "arguments": {
                    "code": "function on_update(dt) set_hud_text('x') end\n"
                }
            })),
        };
        let lint_resp = rt.block_on(handle_jsonrpc(&cmd_tx, lint_req)).unwrap();
        let lint_json = serde_json::to_value(lint_resp.result.unwrap()).unwrap();
        assert!(lint_json["data"]["error_count"].as_u64().unwrap() >= 2);

        let smoke_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(212)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "smoke_test_scene",
                "arguments": { "path": "assets/showcase_v22_visual.json" }
            })),
        };
        let smoke_resp = rt.block_on(handle_jsonrpc(&cmd_tx, smoke_req)).unwrap();
        let smoke_json = serde_json::to_value(smoke_resp.result.unwrap()).unwrap();
        assert!(smoke_json["data"]["entities"].as_u64().unwrap() > 0);
        assert_eq!(smoke_json["data"]["error_count"], 0);
    }

    #[test]
    fn test_main_scene_smoke_has_no_lint_errors() {
        let report = smoke_test_scene_json("assets/scene.json").unwrap();
        assert_eq!(report["scripts_checked"].as_u64().unwrap(), 8);
        assert_eq!(
            report["error_count"].as_u64().unwrap(),
            0,
            "{}",
            report["scripts"].to_string()
        );
        assert_eq!(report["warning_count"].as_u64().unwrap(), 0);
    }

    #[test]
    fn test_mcp_path_traversal_rejected_before_engine() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (cmd_tx, mut cmd_rx) = mpsc::channel(4);
        let cases = vec![
            ("load_scene", json!({ "path": "assets/../../evil.json" })),
            ("save_scene", json!({ "path": "C:\\evil.json" })),
            (
                "forge_spawn_controller",
                json!({ "controller_type": "fps", "entity_id": "../../evil" }),
            ),
            (
                "forge_create_music",
                json!({ "preset": "ambient", "bake_path": "C:\\evil.wav" }),
            ),
            ("lint_lua", json!({ "path": "assets/../evil.lua" })),
            (
                "smoke_test_scene",
                json!({ "path": "\\\\server\\share\\evil.json" }),
            ),
            (
                "export_game",
                json!({ "title": "Game", "output_dir": "C:\\evil" }),
            ),
        ];

        for (tool, arguments) in cases {
            let req = JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(json!(220)),
                method: "tools/call".to_string(),
                params: Some(json!({ "name": tool, "arguments": arguments })),
            };
            let resp = rt.block_on(handle_jsonrpc(&cmd_tx, req)).unwrap();
            let err = resp
                .error
                .unwrap_or_else(|| panic!("{} accepted unsafe path", tool));
            assert_eq!(err.code, -32602, "{}: {}", tool, err.message);
        }
        assert!(
            cmd_rx.try_recv().is_err(),
            "unsafe request reached the engine"
        );
    }

    #[test]
    fn test_mcp_server_reports_actual_bound_port() {
        let (tx, _rx) = mpsc::channel(1);
        let handle = start_mcp_server(tx, 0, None);
        assert_ne!(handle.bound_addr.port(), 0);
    }
}
