use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use mlua::Lua;

#[derive(Clone, Default)]
pub struct VrmLuaState {
    pub next_id: Arc<AtomicU64>,
    pub pending_loads: Arc<Mutex<Vec<(String, String)>>>, // (path, assigned_entity_id)
    pub pending_expressions: Arc<Mutex<Vec<(String, String, f32)>>>, // (entity_id, expr_name, weight)
    pub pending_bone_rotations: Arc<Mutex<Vec<(String, String, f32, f32, f32)>>>, // (entity_id, bone_name, pitch, yaw, roll)
    pub pending_winds: Arc<Mutex<Vec<(String, f32, f32, f32)>>>, // (entity_id, x, y, z)
    pub pending_spring_resets: Arc<Mutex<Vec<String>>>, // entity_id
    pub pending_lipsync_enabled: Arc<Mutex<Option<bool>>>,
    pub pending_lipsync_config: Arc<Mutex<Option<(f32, f32)>>>, // (gain, noise_gate)
    pub mic_rms_bits: Arc<AtomicU32>,
    pub pending_vmc_enabled: Arc<Mutex<Option<(bool, Option<u16>)>>>,
    pub vmc_connected: Arc<AtomicBool>,
    pub pending_anim_loads: Arc<Mutex<Vec<(String, String)>>>, // (entity_id, glb_path)
    pub pending_anim_plays: Arc<Mutex<Vec<(String, String, bool, f32)>>>, // (entity_id, clip_name, looping, blend_secs)
    pub pending_anim_stops: Arc<Mutex<Vec<String>>>, // entity_id
    pub bones_snapshot: Arc<RwLock<HashMap<String, HashMap<String, String>>>>,
}

impl VrmLuaState {
    pub fn new() -> Self {
        Self::default()
    }
}

pub fn register_vrm_lua_api(lua: &Lua, state: &VrmLuaState) -> Result<(), String> {
    let vrm_table = lua.create_table().map_err(|e| e.to_string())?;

    // vrm.load(path: string) -> entity_id
    {
        let st = state.clone();
        let f = lua
            .create_function(move |_, path: String| {
                let n = st.next_id.fetch_add(1, Ordering::Relaxed) + 1;
                let entity_id = format!("vrm_avatar_{}", n);
                if let Ok(mut q) = st.pending_loads.lock() {
                    q.push((path, entity_id.clone()));
                }
                Ok(entity_id)
            })
            .map_err(|e| e.to_string())?;
        vrm_table.set("load", f).map_err(|e| e.to_string())?;
    }

    // vrm.set_expression(entity_id, name: string, weight: number)
    {
        let st = state.clone();
        let f = lua
            .create_function(move |_, (entity_id, name, weight): (String, String, f32)| {
                if let Ok(mut q) = st.pending_expressions.lock() {
                    q.push((entity_id, name, weight.clamp(0.0, 1.0)));
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        vrm_table
            .set("set_expression", f)
            .map_err(|e| e.to_string())?;
    }

    // vrm.set_bone_rotation(entity_id, bone_name: string, pitch_deg, yaw_deg, roll_deg)
    {
        let st = state.clone();
        let f = lua
            .create_function(
                move |_, (entity_id, bone_name, pitch_deg, yaw_deg, roll_deg): (String, String, f32, f32, f32)| {
                    if let Ok(mut q) = st.pending_bone_rotations.lock() {
                        q.push((entity_id, bone_name, pitch_deg, yaw_deg, roll_deg));
                    }
                    Ok(())
                },
            )
            .map_err(|e| e.to_string())?;
        vrm_table
            .set("set_bone_rotation", f)
            .map_err(|e| e.to_string())?;
    }

    // vrm.get_bones(entity_id) -> table { BoneName = bone_entity_id, ... }
    {
        let st = state.clone();
        let f = lua
            .create_function(move |lua, entity_id: String| {
                let tbl = lua.create_table()?;
                if let Ok(map) = st.bones_snapshot.read() {
                    if let Some(bones) = map.get(&entity_id) {
                        for (bname, bent_id) in bones {
                            tbl.set(bname.as_str(), bent_id.as_str())?;
                        }
                    }
                }
                Ok(tbl)
            })
            .map_err(|e| e.to_string())?;
        vrm_table.set("get_bones", f).map_err(|e| e.to_string())?;
    }

    // vrm.set_wind(entity_id, x, y, z)
    {
        let st = state.clone();
        let f = lua
            .create_function(move |_, (entity_id, x, y, z): (String, f32, f32, f32)| {
                if let Ok(mut q) = st.pending_winds.lock() {
                    q.push((entity_id, x, y, z));
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        vrm_table.set("set_wind", f).map_err(|e| e.to_string())?;
    }

    // vrm.reset_springs(entity_id)
    {
        let st = state.clone();
        let f = lua
            .create_function(move |_, entity_id: String| {
                if let Ok(mut q) = st.pending_spring_resets.lock() {
                    q.push(entity_id);
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        vrm_table
            .set("reset_springs", f)
            .map_err(|e| e.to_string())?;
    }

    // vrm.set_lipsync_enabled(enabled: bool)
    {
        let st = state.clone();
        let f = lua
            .create_function(move |_, enabled: bool| {
                if let Ok(mut q) = st.pending_lipsync_enabled.lock() {
                    *q = Some(enabled);
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        vrm_table
            .set("set_lipsync_enabled", f)
            .map_err(|e| e.to_string())?;
    }

    // vrm.set_lipsync_config(gain: number, noise_gate: number)
    {
        let st = state.clone();
        let f = lua
            .create_function(move |_, (gain, noise_gate): (f32, f32)| {
                if let Ok(mut q) = st.pending_lipsync_config.lock() {
                    *q = Some((gain.clamp(0.1, 10.0), noise_gate.clamp(0.0, 0.5)));
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        vrm_table
            .set("set_lipsync_config", f)
            .map_err(|e| e.to_string())?;
    }

    // vrm.get_mic_rms() -> number
    {
        let st = state.clone();
        let f = lua
            .create_function(move |_, ()| {
                let rms = f32::from_bits(st.mic_rms_bits.load(Ordering::Relaxed));
                Ok(rms)
            })
            .map_err(|e| e.to_string())?;
        vrm_table.set("get_mic_rms", f).map_err(|e| e.to_string())?;
    }

    // vrm.set_vmc_enabled(enabled: bool, port?: number)
    {
        let st = state.clone();
        let f = lua
            .create_function(move |_, (enabled, port): (bool, Option<u16>)| {
                if let Ok(mut q) = st.pending_vmc_enabled.lock() {
                    *q = Some((enabled, port));
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        vrm_table
            .set("set_vmc_enabled", f)
            .map_err(|e| e.to_string())?;
    }

    // vrm.is_vmc_connected() -> boolean
    {
        let st = state.clone();
        let f = lua
            .create_function(move |_, ()| Ok(st.vmc_connected.load(Ordering::Relaxed)))
            .map_err(|e| e.to_string())?;
        vrm_table
            .set("is_vmc_connected", f)
            .map_err(|e| e.to_string())?;
    }

    // vrm.load_animation(entity_id, glb_path)
    {
        let st = state.clone();
        let f = lua
            .create_function(move |_, (entity_id, glb_path): (String, String)| {
                if let Ok(mut q) = st.pending_anim_loads.lock() {
                    q.push((entity_id, glb_path));
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        vrm_table
            .set("load_animation", f)
            .map_err(|e| e.to_string())?;
    }

    // vrm.play_animation(entity_id, clip_name, looping?, blend_secs?)
    {
        let st = state.clone();
        let f = lua
            .create_function(
                move |_, (entity_id, clip_name, looping, blend_secs): (String, String, Option<bool>, Option<f32>)| {
                    if let Ok(mut q) = st.pending_anim_plays.lock() {
                        q.push((
                            entity_id,
                            clip_name,
                            looping.unwrap_or(true),
                            blend_secs.unwrap_or(0.2),
                        ));
                    }
                    Ok(())
                },
            )
            .map_err(|e| e.to_string())?;
        vrm_table
            .set("play_animation", f)
            .map_err(|e| e.to_string())?;
    }

    // vrm.stop_animation(entity_id)
    {
        let st = state.clone();
        let f = lua
            .create_function(move |_, entity_id: String| {
                if let Ok(mut q) = st.pending_anim_stops.lock() {
                    q.push(entity_id);
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        vrm_table
            .set("stop_animation", f)
            .map_err(|e| e.to_string())?;
    }

    lua.globals()
        .set("vrm", vrm_table)
        .map_err(|e| e.to_string())?;
    Ok(())
}
