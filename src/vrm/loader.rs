use std::collections::HashMap;
use std::path::Path;

use glam::{Mat4, Quat, Vec3};
use serde_json::Value;

use crate::ecs::{EntityMeta, Transform};
use crate::renderer::{GpuContext, TextureGpu, Vertex};
use crate::vrm::morph_gpu::{MorphDelta, MorphGpuBuffer, SkinVertex};
use crate::vrm::spring_bone::{
    ColliderShape, SkeletonNodeCache, SpringCollider, SpringSegment, VrmSpringRig,
    quat_from_transform, reset_spring_bones,
};
use crate::vrm::{MToonMaterialGpu, VrmGpuMesh, VrmRenderSystem};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HumanoidBone {
    Hips,
    Spine,
    Chest,
    UpperChest,
    Neck,
    Head,
    LeftEye,
    RightEye,
    Jaw,
    LeftShoulder,
    RightShoulder,
    LeftUpperArm,
    RightUpperArm,
    LeftLowerArm,
    RightLowerArm,
    LeftHand,
    RightHand,
    LeftUpperLeg,
    RightUpperLeg,
    LeftLowerLeg,
    RightLowerLeg,
    LeftFoot,
    RightFoot,
    LeftToes,
    RightToes,
    LeftThumbProximal,
    LeftThumbIntermediate,
    LeftThumbDistal,
    LeftIndexProximal,
    LeftIndexIntermediate,
    LeftIndexDistal,
    LeftMiddleProximal,
    LeftMiddleIntermediate,
    LeftMiddleDistal,
    LeftRingProximal,
    LeftRingIntermediate,
    LeftRingDistal,
    LeftLittleProximal,
    LeftLittleIntermediate,
    LeftLittleDistal,
    RightThumbProximal,
    RightThumbIntermediate,
    RightThumbDistal,
    RightIndexProximal,
    RightIndexIntermediate,
    RightIndexDistal,
    RightMiddleProximal,
    RightMiddleIntermediate,
    RightMiddleDistal,
    RightRingProximal,
    RightRingIntermediate,
    RightRingDistal,
    RightLittleProximal,
    RightLittleIntermediate,
    RightLittleDistal,
}

impl HumanoidBone {
    pub fn from_vrm_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "hips" => Some(Self::Hips),
            "spine" => Some(Self::Spine),
            "chest" => Some(Self::Chest),
            "upperchest" => Some(Self::UpperChest),
            "neck" => Some(Self::Neck),
            "head" => Some(Self::Head),
            "lefteye" => Some(Self::LeftEye),
            "righteye" => Some(Self::RightEye),
            "jaw" => Some(Self::Jaw),
            "leftshoulder" => Some(Self::LeftShoulder),
            "rightshoulder" => Some(Self::RightShoulder),
            "leftupperarm" => Some(Self::LeftUpperArm),
            "rightupperarm" => Some(Self::RightUpperArm),
            "leftlowerarm" => Some(Self::LeftLowerArm),
            "rightlowerarm" => Some(Self::RightLowerArm),
            "lefthand" => Some(Self::LeftHand),
            "righthand" => Some(Self::RightHand),
            "leftupperleg" => Some(Self::LeftUpperLeg),
            "rightupperleg" => Some(Self::RightUpperLeg),
            "leftlowerleg" => Some(Self::LeftLowerLeg),
            "rightlowerleg" => Some(Self::RightLowerLeg),
            "leftfoot" => Some(Self::LeftFoot),
            "rightfoot" => Some(Self::RightFoot),
            "lefttoes" => Some(Self::LeftToes),
            "righttoes" => Some(Self::RightToes),
            "leftthumbproximal" | "leftthumbmetacarpal" => Some(Self::LeftThumbProximal),
            "leftthumbintermediate" => Some(Self::LeftThumbIntermediate),
            "leftthumbdistal" => Some(Self::LeftThumbDistal),
            "leftindexproximal" => Some(Self::LeftIndexProximal),
            "leftindexintermediate" => Some(Self::LeftIndexIntermediate),
            "leftindexdistal" => Some(Self::LeftIndexDistal),
            "leftmiddleproximal" => Some(Self::LeftMiddleProximal),
            "leftmiddleintermediate" => Some(Self::LeftMiddleIntermediate),
            "leftmiddledistal" => Some(Self::LeftMiddleDistal),
            "leftringproximal" => Some(Self::LeftRingProximal),
            "leftringintermediate" => Some(Self::LeftRingIntermediate),
            "leftringdistal" => Some(Self::LeftRingDistal),
            "leftlittleproximal" => Some(Self::LeftLittleProximal),
            "leftlittleintermediate" => Some(Self::LeftLittleIntermediate),
            "leftlittledistal" => Some(Self::LeftLittleDistal),
            "rightthumbproximal" | "rightthumbmetacarpal" => Some(Self::RightThumbProximal),
            "rightthumbintermediate" => Some(Self::RightThumbIntermediate),
            "rightthumbdistal" => Some(Self::RightThumbDistal),
            "rightindexproximal" => Some(Self::RightIndexProximal),
            "rightindexintermediate" => Some(Self::RightIndexIntermediate),
            "rightindexdistal" => Some(Self::RightIndexDistal),
            "rightmiddleproximal" => Some(Self::RightMiddleProximal),
            "rightmiddleintermediate" => Some(Self::RightMiddleIntermediate),
            "rightmiddledistal" => Some(Self::RightMiddleDistal),
            "rightringproximal" => Some(Self::RightRingProximal),
            "rightringintermediate" => Some(Self::RightRingIntermediate),
            "rightringdistal" => Some(Self::RightRingDistal),
            "rightlittleproximal" => Some(Self::RightLittleProximal),
            "rightlittleintermediate" => Some(Self::RightLittleIntermediate),
            "rightlittledistal" => Some(Self::RightLittleDistal),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Hips => "Hips",
            Self::Spine => "Spine",
            Self::Chest => "Chest",
            Self::UpperChest => "UpperChest",
            Self::Neck => "Neck",
            Self::Head => "Head",
            Self::LeftEye => "LeftEye",
            Self::RightEye => "RightEye",
            Self::Jaw => "Jaw",
            Self::LeftShoulder => "LeftShoulder",
            Self::RightShoulder => "RightShoulder",
            Self::LeftUpperArm => "LeftUpperArm",
            Self::RightUpperArm => "RightUpperArm",
            Self::LeftLowerArm => "LeftLowerArm",
            Self::RightLowerArm => "RightLowerArm",
            Self::LeftHand => "LeftHand",
            Self::RightHand => "RightHand",
            Self::LeftUpperLeg => "LeftUpperLeg",
            Self::RightUpperLeg => "RightUpperLeg",
            Self::LeftLowerLeg => "LeftLowerLeg",
            Self::RightLowerLeg => "RightLowerLeg",
            Self::LeftFoot => "LeftFoot",
            Self::RightFoot => "RightFoot",
            Self::LeftToes => "LeftToes",
            Self::RightToes => "RightToes",
            Self::LeftThumbProximal => "LeftThumbProximal",
            Self::LeftThumbIntermediate => "LeftThumbIntermediate",
            Self::LeftThumbDistal => "LeftThumbDistal",
            Self::LeftIndexProximal => "LeftIndexProximal",
            Self::LeftIndexIntermediate => "LeftIndexIntermediate",
            Self::LeftIndexDistal => "LeftIndexDistal",
            Self::LeftMiddleProximal => "LeftMiddleProximal",
            Self::LeftMiddleIntermediate => "LeftMiddleIntermediate",
            Self::LeftMiddleDistal => "LeftMiddleDistal",
            Self::LeftRingProximal => "LeftRingProximal",
            Self::LeftRingIntermediate => "LeftRingIntermediate",
            Self::LeftRingDistal => "LeftRingDistal",
            Self::LeftLittleProximal => "LeftLittleProximal",
            Self::LeftLittleIntermediate => "LeftLittleIntermediate",
            Self::LeftLittleDistal => "LeftLittleDistal",
            Self::RightThumbProximal => "RightThumbProximal",
            Self::RightThumbIntermediate => "RightThumbIntermediate",
            Self::RightThumbDistal => "RightThumbDistal",
            Self::RightIndexProximal => "RightIndexProximal",
            Self::RightIndexIntermediate => "RightIndexIntermediate",
            Self::RightIndexDistal => "RightIndexDistal",
            Self::RightMiddleProximal => "RightMiddleProximal",
            Self::RightMiddleIntermediate => "RightMiddleIntermediate",
            Self::RightMiddleDistal => "RightMiddleDistal",
            Self::RightRingProximal => "RightRingProximal",
            Self::RightRingIntermediate => "RightRingIntermediate",
            Self::RightRingDistal => "RightRingDistal",
            Self::RightLittleProximal => "RightLittleProximal",
            Self::RightLittleIntermediate => "RightLittleIntermediate",
            Self::RightLittleDistal => "RightLittleDistal",
        }
    }
}

#[derive(Debug, Clone)]
pub struct MorphBinding {
    pub mesh_entity: hecs::Entity,
    pub morph_index: usize,
    pub weight_multiplier: f32,
}

#[derive(Debug, Clone)]
pub struct VrmAvatar {
    pub humanoid_bones: HashMap<HumanoidBone, hecs::Entity>,
    pub expressions: HashMap<String, Vec<MorphBinding>>,
    pub expression_weights: HashMap<String, f32>,
    pub weights_dirty: bool,
    pub source_path: String,
    pub is_vrm_0x: bool,
}

#[derive(Debug, Clone)]
pub struct VrmSkin {
    pub joint_entities: Vec<hecs::Entity>,
    pub inverse_bind_matrices: Vec<Mat4>,
}

#[derive(Debug, Clone)]
pub struct VrmMeshPart {
    pub vrm_mesh_key: String,
    pub material_key: String,
    pub morph_count: usize,
    pub morph_weights: Vec<f32>,
    pub weights_dirty: bool,
    pub skin: Option<VrmSkin>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VrmAlphaMode {
    Opaque = 0,
    Mask = 1,
    Blend = 2,
}

#[derive(Debug, Clone)]
pub struct MToonMaterialDef {
    pub base_color: [f32; 4],
    pub shade_color: [f32; 4],
    pub shade_shift: f32,
    pub shade_toony: f32,
    pub rim_color: [f32; 3],
    pub rim_power: f32,
    pub outline_width: f32,
    pub outline_color: [f32; 4],
    pub alpha_cutoff: f32,
    pub alpha_mode: VrmAlphaMode,
    pub base_texture_index: Option<usize>,
}

impl Default for MToonMaterialDef {
    fn default() -> Self {
        Self {
            base_color: [1.0, 1.0, 1.0, 1.0],
            shade_color: [0.75, 0.72, 0.78, 1.0],
            shade_shift: 0.0,
            shade_toony: 0.9,
            rim_color: [0.0, 0.0, 0.0],
            rim_power: 1.0,
            outline_width: 0.002,
            outline_color: [0.05, 0.05, 0.07, 1.0],
            alpha_cutoff: 0.5,
            alpha_mode: VrmAlphaMode::Opaque,
            base_texture_index: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RawMorphBind {
    pub node_index: Option<usize>,
    pub mesh_index: Option<usize>,
    pub morph_index: usize,
    pub weight_multiplier: f32,
}

#[derive(Debug, Clone)]
pub struct RawSpringCollider {
    pub node_index: usize,
    pub shape: ColliderShape,
}

#[derive(Debug, Clone)]
pub struct RawSpringSegment {
    pub head_node: usize,
    pub tail_node: Option<usize>,
    pub stiffness: f32,
    pub drag_force: f32,
    pub gravity_power: f32,
    pub gravity_dir: Vec3,
    pub hit_radius: f32,
    pub collider_indices: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct VrmExtensionData {
    pub is_vrm_0x: bool,
    pub humanoid_bones: HashMap<HumanoidBone, usize>,
    pub expressions: HashMap<String, Vec<RawMorphBind>>,
    pub materials: Vec<MToonMaterialDef>,
    pub spring_colliders: Vec<RawSpringCollider>,
    pub spring_segments: Vec<RawSpringSegment>,
}

pub fn normalize_vrm0_preset_name(raw: &str) -> String {
    match raw.to_ascii_lowercase().as_str() {
        "a" => "aa".to_string(),
        "i" => "ih".to_string(),
        "u" => "ou".to_string(),
        "e" => "ee".to_string(),
        "o" => "oh".to_string(),
        "joy" => "happy".to_string(),
        "sorrow" => "sad".to_string(),
        "fun" => "relaxed".to_string(),
        "blink_l" => "blinkLeft".to_string(),
        "blink_r" => "blinkRight".to_string(),
        "blink" => "blink".to_string(),
        "angry" => "angry".to_string(),
        "surprised" => "surprised".to_string(),
        "neutral" => "neutral".to_string(),
        _ => raw.to_string(),
    }
}

fn read_f32_array4(v: Option<&Value>, default: [f32; 4]) -> [f32; 4] {
    if let Some(arr) = v.and_then(|x| x.as_array()) {
        if arr.len() >= 4 {
            return [
                arr[0].as_f64().unwrap_or(default[0] as f64) as f32,
                arr[1].as_f64().unwrap_or(default[1] as f64) as f32,
                arr[2].as_f64().unwrap_or(default[2] as f64) as f32,
                arr[3].as_f64().unwrap_or(default[3] as f64) as f32,
            ];
        }
        if arr.len() == 3 {
            return [
                arr[0].as_f64().unwrap_or(default[0] as f64) as f32,
                arr[1].as_f64().unwrap_or(default[1] as f64) as f32,
                arr[2].as_f64().unwrap_or(default[2] as f64) as f32,
                default[3],
            ];
        }
    }
    default
}

fn read_f32_array3(v: Option<&Value>, default: [f32; 3]) -> [f32; 3] {
    if let Some(arr) = v.and_then(|x| x.as_array()) {
        if arr.len() >= 3 {
            return [
                arr[0].as_f64().unwrap_or(default[0] as f64) as f32,
                arr[1].as_f64().unwrap_or(default[1] as f64) as f32,
                arr[2].as_f64().unwrap_or(default[2] as f64) as f32,
            ];
        }
    }
    default
}

fn read_vec3_any(v: Option<&Value>, default: Vec3) -> Vec3 {
    let Some(val) = v else {
        return default;
    };
    if let Some(arr) = val.as_array() {
        if arr.len() >= 3 {
            return Vec3::new(
                arr[0].as_f64().unwrap_or(default.x as f64) as f32,
                arr[1].as_f64().unwrap_or(default.y as f64) as f32,
                arr[2].as_f64().unwrap_or(default.z as f64) as f32,
            );
        }
    } else if let Some(obj) = val.as_object() {
        return Vec3::new(
            obj.get("x").and_then(|x| x.as_f64()).unwrap_or(default.x as f64) as f32,
            obj.get("y").and_then(|y| y.as_f64()).unwrap_or(default.y as f64) as f32,
            obj.get("z").and_then(|z| z.as_f64()).unwrap_or(default.z as f64) as f32,
        );
    }
    default
}

fn expand_vrm0_bone_subtree(
    nodes_json: Option<&Vec<Value>>,
    node_idx: usize,
    stiffness: f32,
    drag_force: f32,
    gravity_power: f32,
    gravity_dir: Vec3,
    hit_radius: f32,
    collider_indices: &[usize],
    out: &mut Vec<RawSpringSegment>,
) {
    let children: Vec<usize> = nodes_json
        .and_then(|arr| arr.get(node_idx))
        .and_then(|n| n.get("children"))
        .and_then(|c| c.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_u64().map(|u| u as usize))
                .collect()
        })
        .unwrap_or_default();

    if children.is_empty() {
        // Leaf bone: add 0.07m virtual tip
        out.push(RawSpringSegment {
            head_node: node_idx,
            tail_node: None,
            stiffness,
            drag_force,
            gravity_power,
            gravity_dir,
            hit_radius,
            collider_indices: collider_indices.to_vec(),
        });
    } else {
        for child_idx in children {
            out.push(RawSpringSegment {
                head_node: node_idx,
                tail_node: Some(child_idx),
                stiffness,
                drag_force,
                gravity_power,
                gravity_dir,
                hit_radius,
                collider_indices: collider_indices.to_vec(),
            });
            expand_vrm0_bone_subtree(
                nodes_json,
                child_idx,
                stiffness,
                drag_force,
                gravity_power,
                gravity_dir,
                hit_radius,
                collider_indices,
                out,
            );
        }
    }
}

pub fn parse_vrm_extensions(root_json: &Value) -> Result<VrmExtensionData, String> {
    let extensions = root_json
        .get("extensions")
        .and_then(|e| e.as_object())
        .ok_or_else(|| "glTF JSON has no 'extensions' object".to_string())?;

    let mut humanoid_bones: HashMap<HumanoidBone, usize> = HashMap::new();
    let mut expressions: HashMap<String, Vec<RawMorphBind>> = HashMap::new();
    let mut is_vrm_0x = false;

    if let Some(vrm1) = extensions.get("VRMC_vrm") {
        // VRM 1.0 humanoid.humanBones.{boneName}.node
        if let Some(bones_obj) = vrm1
            .get("humanoid")
            .and_then(|h| h.get("humanBones"))
            .and_then(|b| b.as_object())
        {
            for (bone_name, info) in bones_obj {
                if let (Some(bone), Some(node_idx)) = (
                    HumanoidBone::from_vrm_name(bone_name),
                    info.get("node").and_then(|n| n.as_u64()),
                ) {
                    humanoid_bones.insert(bone, node_idx as usize);
                }
            }
        }

        // VRM 1.0 expressions.preset.{aa, ih, ...}.morphTargetBinds
        if let Some(presets) = vrm1
            .get("expressions")
            .and_then(|ex| ex.get("preset"))
            .and_then(|p| p.as_object())
        {
            for (preset_name, preset_obj) in presets {
                let mut binds = Vec::new();
                if let Some(arr) = preset_obj.get("morphTargetBinds").and_then(|b| b.as_array()) {
                    for bind in arr {
                        let node_idx = bind.get("node").and_then(|n| n.as_u64()).map(|n| n as usize);
                        let morph_idx = bind.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                        let weight = bind.get("weight").and_then(|w| w.as_f64()).unwrap_or(1.0) as f32;
                        binds.push(RawMorphBind {
                            node_index: node_idx,
                            mesh_index: None,
                            morph_index: morph_idx,
                            weight_multiplier: weight,
                        });
                    }
                }
                expressions.insert(preset_name.clone(), binds);
            }
        }
    } else if let Some(vrm0) = extensions.get("VRM") {
        is_vrm_0x = true;
        // VRM 0.x humanoid.humanBones: [{ bone: "hips", node: 0 }, ...]
        if let Some(bones_arr) = vrm0
            .get("humanoid")
            .and_then(|h| h.get("humanBones"))
            .and_then(|b| b.as_array())
        {
            for entry in bones_arr {
                if let (Some(bname), Some(node_idx)) = (
                    entry.get("bone").and_then(|b| b.as_str()),
                    entry.get("node").and_then(|n| n.as_u64()),
                ) {
                    if let Some(bone) = HumanoidBone::from_vrm_name(bname) {
                        humanoid_bones.insert(bone, node_idx as usize);
                    }
                }
            }
        }

        // VRM 0.x blendShapeMaster.blendShapeGroups
        if let Some(groups) = vrm0
            .get("blendShapeMaster")
            .and_then(|m| m.get("blendShapeGroups"))
            .and_then(|g| g.as_array())
        {
            for grp in groups {
                let raw_name = grp
                    .get("presetName")
                    .and_then(|n| n.as_str())
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
                    .or_else(|| grp.get("name").and_then(|n| n.as_str()))
                    .unwrap_or("unknown");
                let norm_name = normalize_vrm0_preset_name(raw_name);
                let mut binds = Vec::new();
                if let Some(arr) = grp.get("binds").and_then(|b| b.as_array()) {
                    for bind in arr {
                        let mesh_idx = bind.get("mesh").and_then(|m| m.as_u64()).map(|m| m as usize);
                        let morph_idx = bind.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                        let raw_w = bind.get("weight").and_then(|w| w.as_f64()).unwrap_or(100.0) as f32;
                        let weight = if raw_w > 1.0 { raw_w / 100.0 } else { raw_w };
                        binds.push(RawMorphBind {
                            node_index: None,
                            mesh_index: mesh_idx,
                            morph_index: morph_idx,
                            weight_multiplier: weight,
                        });
                    }
                }
                expressions.entry(norm_name).or_default().extend(binds);
            }
        }
    } else {
        return Err("Neither 'VRMC_vrm' (1.0) nor 'VRM' (0.x) extension found".to_string());
    }

    // Parse materials (standard glTF PBR + VRMC_materials_mtoon or VRM 0.x materialProperties)
    let mut materials = Vec::new();
    let vrm0_mats = extensions
        .get("VRM")
        .and_then(|v| v.get("materialProperties"))
        .and_then(|m| m.as_array());

    if let Some(gltf_mats) = root_json.get("materials").and_then(|m| m.as_array()) {
        for (mi, mat_json) in gltf_mats.iter().enumerate() {
            let mut mdef = MToonMaterialDef::default();

            // Standard glTF baseColor & alphaMode
            if let Some(pbr) = mat_json.get("pbrMetallicRoughness") {
                mdef.base_color = read_f32_array4(pbr.get("baseColorFactor"), mdef.base_color);
                mdef.base_texture_index = pbr
                    .get("baseColorTexture")
                    .and_then(|t| t.get("index"))
                    .and_then(|i| i.as_u64())
                    .map(|i| i as usize);
            }
            if let Some(am) = mat_json.get("alphaMode").and_then(|a| a.as_str()) {
                mdef.alpha_mode = match am {
                    "MASK" => VrmAlphaMode::Mask,
                    "BLEND" => VrmAlphaMode::Blend,
                    _ => VrmAlphaMode::Opaque,
                };
            }
            if let Some(ac) = mat_json.get("alphaCutoff").and_then(|a| a.as_f64()) {
                mdef.alpha_cutoff = ac as f32;
            }

            // VRM 1.0 VRMC_materials_mtoon
            if let Some(mtoon1) = mat_json
                .get("extensions")
                .and_then(|e| e.get("VRMC_materials_mtoon"))
            {
                mdef.shade_color = read_f32_array4(mtoon1.get("shadeColorFactor"), mdef.shade_color);
                if let Some(ss) = mtoon1.get("shadingShiftFactor").and_then(|v| v.as_f64()) {
                    mdef.shade_shift = ss as f32;
                }
                if let Some(st) = mtoon1.get("shadingToonyFactor").and_then(|v| v.as_f64()) {
                    mdef.shade_toony = st as f32;
                }
                mdef.rim_color = read_f32_array3(mtoon1.get("parametricRimColorFactor"), mdef.rim_color);
                if let Some(rp) = mtoon1.get("parametricRimFresnelPowerFactor").and_then(|v| v.as_f64()) {
                    mdef.rim_power = rp as f32;
                }
                if let Some(ow) = mtoon1.get("outlineWidthFactor").and_then(|v| v.as_f64()) {
                    mdef.outline_width = ow as f32;
                }
                mdef.outline_color = read_f32_array4(mtoon1.get("outlineColorFactor"), mdef.outline_color);
            } else if let Some(v0_list) = vrm0_mats {
                // VRM 0.x materialProperties[mi]
                if let Some(v0_mat) = v0_list.get(mi) {
                    if let Some(vp) = v0_mat.get("vectorProperties") {
                        mdef.base_color = read_f32_array4(vp.get("_Color"), mdef.base_color);
                        mdef.shade_color = read_f32_array4(vp.get("_ShadeColor"), mdef.shade_color);
                        mdef.rim_color = read_f32_array3(vp.get("_RimColor"), mdef.rim_color);
                        mdef.outline_color = read_f32_array4(vp.get("_OutlineColor"), mdef.outline_color);
                    }
                    if let Some(fp) = v0_mat.get("floatProperties") {
                        if let Some(ss) = fp.get("_ShadeShift").and_then(|v| v.as_f64()) {
                            mdef.shade_shift = ss as f32;
                        }
                        if let Some(st) = fp.get("_ShadeToony").and_then(|v| v.as_f64()) {
                            mdef.shade_toony = st as f32;
                        }
                        if let Some(rp) = fp.get("_RimFresnelPower").and_then(|v| v.as_f64()) {
                            mdef.rim_power = rp as f32;
                        }
                        if let Some(ow) = fp.get("_OutlineWidth").and_then(|v| v.as_f64()) {
                            // VRM 0.x outline width is often in cm-ish units (e.g. 0.2 -> 0.002m)
                            mdef.outline_width = (ow as f32) * 0.01;
                        }
                        if let Some(ac) = fp.get("_Cutoff").and_then(|v| v.as_f64()) {
                            mdef.alpha_cutoff = ac as f32;
                        }
                        if let Some(bm) = fp.get("_BlendMode").and_then(|v| v.as_f64()) {
                            mdef.alpha_mode = match bm as i32 {
                                1 => VrmAlphaMode::Mask,
                                2 | 3 => VrmAlphaMode::Blend,
                                _ => VrmAlphaMode::Opaque,
                            };
                        }
                    }
                }
            }

            materials.push(mdef);
        }
    }

    // Parse SpringBones: VRM 1.0 (VRMC_springBone) or VRM 0.x (VRM.secondaryAnimation)
    let mut spring_colliders: Vec<RawSpringCollider> = Vec::new();
    let mut spring_segments: Vec<RawSpringSegment> = Vec::new();

    if let Some(sb1) = extensions.get("VRMC_springBone") {
        // Colliders
        if let Some(cols) = sb1.get("colliders").and_then(|c| c.as_array()) {
            for col in cols {
                let Some(node_idx) = col.get("node").and_then(|n| n.as_u64()).map(|n| n as usize) else {
                    continue;
                };
                let shape_obj = col.get("shape");
                let shape = if let Some(sp) = shape_obj.and_then(|s| s.get("sphere")) {
                    ColliderShape::Sphere {
                        offset: read_vec3_any(sp.get("offset"), Vec3::ZERO),
                        radius: sp.get("radius").and_then(|r| r.as_f64()).unwrap_or(0.05) as f32,
                    }
                } else if let Some(cap) = shape_obj.and_then(|s| s.get("capsule")) {
                    ColliderShape::Capsule {
                        offset: read_vec3_any(cap.get("offset"), Vec3::ZERO),
                        tail: read_vec3_any(cap.get("tail"), Vec3::new(0.0, 0.1, 0.0)),
                        radius: cap.get("radius").and_then(|r| r.as_f64()).unwrap_or(0.05) as f32,
                    }
                } else {
                    continue;
                };
                spring_colliders.push(RawSpringCollider {
                    node_index: node_idx,
                    shape,
                });
            }
        }

        // ColliderGroups -> flat indices into spring_colliders
        let mut group_to_cols: Vec<Vec<usize>> = Vec::new();
        if let Some(groups) = sb1.get("colliderGroups").and_then(|g| g.as_array()) {
            for g in groups {
                let idxs = g
                    .get("colliders")
                    .and_then(|c| c.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_u64().map(|u| u as usize))
                            .filter(|&i| i < spring_colliders.len())
                            .collect()
                    })
                    .unwrap_or_default();
                group_to_cols.push(idxs);
            }
        }

        // Springs
        if let Some(springs) = sb1.get("springs").and_then(|s| s.as_array()) {
            for sp in springs {
                let mut col_indices: Vec<usize> = Vec::new();
                if let Some(cgs) = sp.get("colliderGroups").and_then(|c| c.as_array()) {
                    for cg_idx in cgs.iter().filter_map(|v| v.as_u64()).map(|u| u as usize) {
                        if let Some(list) = group_to_cols.get(cg_idx) {
                            col_indices.extend_from_slice(list);
                        }
                    }
                }

                let joints = sp.get("joints").and_then(|j| j.as_array());
                if let Some(joints_arr) = joints {
                    if joints_arr.len() == 1 {
                        let j = &joints_arr[0];
                        if let Some(head_node) = j.get("node").and_then(|n| n.as_u64()).map(|u| u as usize) {
                            spring_segments.push(RawSpringSegment {
                                head_node,
                                tail_node: None,
                                stiffness: j.get("stiffness").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                                drag_force: j.get("dragForce").and_then(|v| v.as_f64()).unwrap_or(0.4) as f32,
                                gravity_power: j.get("gravityPower").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                                gravity_dir: read_vec3_any(j.get("gravityDir"), Vec3::NEG_Y).normalize_or(Vec3::NEG_Y),
                                hit_radius: j.get("hitRadius").and_then(|v| v.as_f64()).unwrap_or(0.02) as f32,
                                collider_indices: col_indices.clone(),
                            });
                        }
                    } else if joints_arr.len() > 1 {
                        for i in 0..(joints_arr.len() - 1) {
                            let j = &joints_arr[i];
                            let j_next = &joints_arr[i + 1];
                            let Some(head_node) = j.get("node").and_then(|n| n.as_u64()).map(|u| u as usize) else {
                                continue;
                            };
                            let tail_node = j_next.get("node").and_then(|n| n.as_u64()).map(|u| u as usize);
                            spring_segments.push(RawSpringSegment {
                                head_node,
                                tail_node,
                                stiffness: j.get("stiffness").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                                drag_force: j.get("dragForce").and_then(|v| v.as_f64()).unwrap_or(0.4) as f32,
                                gravity_power: j.get("gravityPower").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                                gravity_dir: read_vec3_any(j.get("gravityDir"), Vec3::NEG_Y).normalize_or(Vec3::NEG_Y),
                                hit_radius: j.get("hitRadius").and_then(|v| v.as_f64()).unwrap_or(0.02) as f32,
                                collider_indices: col_indices.clone(),
                            });
                        }
                    }
                }
            }
        }
    } else if let Some(sec0) = extensions
        .get("VRM")
        .and_then(|v| v.get("secondaryAnimation"))
    {
        let mut group_to_cols: Vec<Vec<usize>> = Vec::new();
        if let Some(cgs) = sec0.get("colliderGroups").and_then(|c| c.as_array()) {
            for cg in cgs {
                let mut indices = Vec::new();
                let node_idx = cg.get("node").and_then(|n| n.as_u64()).map(|u| u as usize);
                if let (Some(n_idx), Some(cols)) = (node_idx, cg.get("colliders").and_then(|c| c.as_array())) {
                    for col in cols {
                        let offset = read_vec3_any(col.get("offset"), Vec3::ZERO);
                        let radius = col.get("radius").and_then(|r| r.as_f64()).unwrap_or(0.05) as f32;
                        let flat_idx = spring_colliders.len();
                        spring_colliders.push(RawSpringCollider {
                            node_index: n_idx,
                            shape: ColliderShape::Sphere { offset, radius },
                        });
                        indices.push(flat_idx);
                    }
                }
                group_to_cols.push(indices);
            }
        }

        let nodes_json = root_json.get("nodes").and_then(|n| n.as_array());
        if let Some(bgs) = sec0.get("boneGroups").and_then(|b| b.as_array()) {
            for bg in bgs {
                // Note: VRM 0.x spec uses "stiffiness" (typo in spec)
                let stiffness = bg
                    .get("stiffiness")
                    .or_else(|| bg.get("stiffness"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1.0) as f32;
                let gravity_power = bg.get("gravityPower").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                let gravity_dir = read_vec3_any(bg.get("gravityDir"), Vec3::NEG_Y).normalize_or(Vec3::NEG_Y);
                let drag_force = bg.get("dragForce").and_then(|v| v.as_f64()).unwrap_or(0.4) as f32;
                let hit_radius = bg.get("hitRadius").and_then(|v| v.as_f64()).unwrap_or(0.02) as f32;

                let mut col_indices: Vec<usize> = Vec::new();
                if let Some(cgs) = bg.get("colliderGroups").and_then(|c| c.as_array()) {
                    for cg_idx in cgs.iter().filter_map(|v| v.as_u64()).map(|u| u as usize) {
                        if let Some(list) = group_to_cols.get(cg_idx) {
                            col_indices.extend_from_slice(list);
                        }
                    }
                }

                if let Some(bones) = bg.get("bones").and_then(|b| b.as_array()) {
                    for b_idx in bones.iter().filter_map(|v| v.as_u64()).map(|u| u as usize) {
                        expand_vrm0_bone_subtree(
                            nodes_json,
                            b_idx,
                            stiffness,
                            drag_force,
                            gravity_power,
                            gravity_dir,
                            hit_radius,
                            &col_indices,
                            &mut spring_segments,
                        );
                    }
                }
            }
        }
    }

    Ok(VrmExtensionData {
        is_vrm_0x,
        humanoid_bones,
        expressions,
        materials,
        spring_colliders,
        spring_segments,
    })
}

fn read_raw_gltf_json(path: &Path) -> Result<Value, String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("Failed to read VRM '{}': {}", path.display(), e))?;
    if bytes.len() >= 20 && &bytes[0..4] == b"glTF" {
        let json_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
        if &bytes[16..20] == b"JSON" && bytes.len() >= 20 + json_len {
            return serde_json::from_slice(&bytes[20..20 + json_len])
                .map_err(|e| format!("Failed to parse GLB JSON chunk: {}", e));
        }
    }
    serde_json::from_slice(&bytes).map_err(|e| format!("Failed to parse glTF JSON: {}", e))
}

pub fn load_vrm_into_world(
    path_str: &str,
    world: &mut hecs::World,
    gpu: &GpuContext,
    vrm_sys: &mut VrmRenderSystem,
    base_id: &str,
) -> Result<hecs::Entity, String> {
    let path = Path::new(path_str);
    let (document, buffers, images) =
        gltf::import(path).map_err(|e| format!("Failed to import VRM '{}': {}", path_str, e))?;

    let root_json = read_raw_gltf_json(path)?;
    let ext_data = parse_vrm_extensions(&root_json)?;

    // Upload embedded textures into gpu cache under unique vrm texture keys
    let mut tex_keys: Vec<String> = Vec::with_capacity(document.textures().len());
    for (ti, tex) in document.textures().enumerate() {
        let src_idx = tex.source().index();
        let key = format!("vrm_tex://{}:{}", path_str, ti);
        if let Some(img) = images.get(src_idx) {
            let rgba: Vec<u8> = match img.format {
                gltf::image::Format::R8G8B8A8 => img.pixels.clone(),
                gltf::image::Format::R8G8B8 => img
                    .pixels
                    .chunks_exact(3)
                    .flat_map(|c| [c[0], c[1], c[2], 255])
                    .collect(),
                gltf::image::Format::R8 => img.pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
                gltf::image::Format::R8G8 => img
                    .pixels
                    .chunks_exact(2)
                    .flat_map(|c| [c[0], c[1], c[1], 255])
                    .collect(),
                _ => vec![255; (img.width * img.height * 4) as usize],
            };
            if let Ok(tgpu) = TextureGpu::from_rgba_pbr(
                &gpu.device,
                &gpu.queue,
                &gpu.texture_bind_group_layout,
                &rgba,
                img.width,
                img.height,
                &gpu.dummy_normal.view,
                &gpu.dummy_mr.view,
                &gpu.dummy_black.view,
                &key,
            ) {
                vrm_sys.textures.insert(key.clone(), tgpu);
            }
        }
        tex_keys.push(key);
    }

    // Register MToon GPU materials
    let mut mat_keys: Vec<String> = Vec::with_capacity(ext_data.materials.len().max(1));
    if ext_data.materials.is_empty() {
        let mkey = format!("vrm_mat://{}:default", path_str);
        vrm_sys.materials.insert(
            mkey.clone(),
            MToonMaterialGpu::new(&gpu.device, &vrm_sys.mtoon_bind_group_layout, &MToonMaterialDef::default(), None),
        );
        mat_keys.push(mkey);
    } else {
        for (mi, mdef) in ext_data.materials.iter().enumerate() {
            let mkey = format!("vrm_mat://{}:{}", path_str, mi);
            let tex_key = mdef.base_texture_index.and_then(|ti| tex_keys.get(ti).cloned());
            vrm_sys.materials.insert(
                mkey.clone(),
                MToonMaterialGpu::new(&gpu.device, &vrm_sys.mtoon_bind_group_layout, mdef, tex_key),
            );
            mat_keys.push(mkey);
        }
    }

    // Root avatar entity (rotates 180 deg around Y if VRM 0.x so it faces +Z)
    let root_rot = if ext_data.is_vrm_0x {
        Vec3::new(0.0, std::f32::consts::PI, 0.0)
    } else {
        Vec3::ZERO
    };
    let root_entity = world.spawn((
        EntityMeta {
            id: base_id.to_string(),
            name: base_id.to_string(),
            parent: None,
        },
        Transform {
            position: Vec3::ZERO,
            rotation: root_rot,
            scale: Vec3::ONE,
        },
    ));

    // Build node parent map from glTF hierarchy
    let node_count = document.nodes().len();
    let mut parent_of: Vec<Option<usize>> = vec![None; node_count];
    for node in document.nodes() {
        for child in node.children() {
            if child.index() < node_count {
                parent_of[child.index()] = Some(node.index());
            }
        }
    }

    // Pre-generate IDs for all nodes so EntityMeta.parent resolves cleanly
    let node_ids: Vec<String> = document
        .nodes()
        .map(|n| {
            let nname = n.name().unwrap_or("node");
            format!("{}_n{}_{}", base_id, n.index(), nname)
        })
        .collect();

    let mut node_entities: HashMap<usize, hecs::Entity> = HashMap::new();
    let mut mesh_to_entities: HashMap<usize, Vec<hecs::Entity>> = HashMap::new();
    let mut node_to_mesh_entities: HashMap<usize, Vec<hecs::Entity>> = HashMap::new();
    let mut pending_skins: Vec<(hecs::Entity, usize)> = Vec::new();

    for node in document.nodes() {
        let idx = node.index();
        let parent_id = match parent_of[idx] {
            Some(pidx) => node_ids[pidx].clone(),
            None => base_id.to_string(),
        };
        let (t, r, s) = node.transform().decomposed();
        let q = Quat::from_xyzw(r[0], r[1], r[2], r[3]);
        let (ry, rx, rz) = q.to_euler(glam::EulerRot::YXZ);

        let ent = world.spawn((
            EntityMeta {
                id: node_ids[idx].clone(),
                name: node.name().unwrap_or("vrm_node").to_string(),
                parent: Some(parent_id),
            },
            Transform {
                position: Vec3::from(t),
                rotation: Vec3::new(rx, ry, rz),
                scale: Vec3::from(s),
            },
        ));
        node_entities.insert(idx, ent);

        // If node has a mesh, upload each primitive with MorphGpuBuffer
        if let Some(mesh) = node.mesh() {
            let mesh_idx = mesh.index();
            for (pi, prim) in mesh.primitives().enumerate() {
                let reader = prim.reader(|b| Some(&buffers[b.index()].0[..]));
                let positions: Vec<[f32; 3]> = reader
                    .read_positions()
                    .map(|it| it.collect())
                    .unwrap_or_default();
                if positions.is_empty() {
                    continue;
                }
                let v_count = positions.len();
                let normals: Vec<[f32; 3]> = reader
                    .read_normals()
                    .map(|it| it.collect())
                    .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; v_count]);
                let uvs: Vec<[f32; 2]> = reader
                    .read_tex_coords(0)
                    .map(|tc| tc.into_f32().collect())
                    .unwrap_or_else(|| vec![[0.0, 0.0]; v_count]);
                let colors: Vec<[f32; 4]> = reader
                    .read_colors(0)
                    .map(|c| c.into_rgba_f32().collect())
                    .unwrap_or_else(|| vec![[1.0, 1.0, 1.0, 1.0]; v_count]);
                let indices: Vec<u32> = reader
                    .read_indices()
                    .map(|ind| ind.into_u32().collect())
                    .unwrap_or_else(|| (0..v_count as u32).collect());

                let vertices: Vec<Vertex> = (0..v_count)
                    .map(|vi| Vertex {
                        position: positions[vi],
                        normal: normals[vi],
                        uv: uvs[vi],
                        color: colors[vi],
                    })
                    .collect();

                // Extract morph target deltas: indexed as morph_idx * vertex_count + vertex_idx
                let mut morph_count = 0u32;
                let mut deltas: Vec<MorphDelta> = Vec::new();
                for (pos_iter, norm_iter, _tan_iter) in reader.read_morph_targets() {
                    morph_count += 1;
                    let p_deltas: Vec<[f32; 3]> = pos_iter
                        .map(|it| it.collect())
                        .unwrap_or_else(|| vec![[0.0; 3]; v_count]);
                    let n_deltas: Vec<[f32; 3]> = norm_iter
                        .map(|it| it.collect())
                        .unwrap_or_else(|| vec![[0.0; 3]; v_count]);
                    for vi in 0..v_count {
                        deltas.push(MorphDelta {
                            pos: p_deltas.get(vi).copied().unwrap_or([0.0; 3]),
                            _pad0: 0.0,
                            normal: n_deltas.get(vi).copied().unwrap_or([0.0; 3]),
                            _pad1: 0.0,
                        });
                    }
                }

                let skin_opt = node.skin();
                let skin_bone_count = skin_opt.as_ref().map(|s| s.joints().len()).unwrap_or(0);
                let mut skin_vertices: Vec<SkinVertex> = Vec::new();
                if skin_bone_count > 0 {
                    let joints: Vec<[u16; 4]> = reader
                        .read_joints(0)
                        .map(|j| j.into_u16().collect())
                        .unwrap_or_else(|| vec![[0; 4]; v_count]);
                    let weights: Vec<[f32; 4]> = reader
                        .read_weights(0)
                        .map(|w| w.into_f32().collect())
                        .unwrap_or_else(|| vec![[1.0, 0.0, 0.0, 0.0]; v_count]);
                    skin_vertices.reserve(v_count);
                    for vi in 0..v_count {
                        let j = joints.get(vi).copied().unwrap_or([0; 4]);
                        let w = weights.get(vi).copied().unwrap_or([1.0, 0.0, 0.0, 0.0]);
                        skin_vertices.push(SkinVertex {
                            joints: [j[0] as u32, j[1] as u32, j[2] as u32, j[3] as u32],
                            weights: w,
                        });
                    }
                }

                let vrm_mesh_key = format!("vrm_mesh://{}:m{}p{}", path_str, mesh_idx, pi);
                let morph_gpu = MorphGpuBuffer::new(
                    &gpu.device,
                    &vrm_sys.morph_bind_group_layout,
                    v_count as u32,
                    morph_count,
                    &deltas,
                    &skin_vertices,
                    skin_bone_count,
                );
                let gpu_mesh = VrmGpuMesh::new(&gpu.device, &vertices, &indices, morph_gpu);
                vrm_sys.meshes.insert(vrm_mesh_key.clone(), gpu_mesh);

                let mat_idx = prim.material().index().unwrap_or(0);
                let mat_key = mat_keys
                    .get(mat_idx)
                    .cloned()
                    .unwrap_or_else(|| mat_keys[0].clone());

                let part_comp = VrmMeshPart {
                    vrm_mesh_key,
                    material_key: mat_key,
                    morph_count: morph_count as usize,
                    morph_weights: vec![0.0; morph_count as usize],
                    weights_dirty: false,
                    skin: None,
                };

                let prim_ent = if pi == 0 {
                    let _ = world.insert_one(ent, part_comp);
                    ent
                } else {
                    world.spawn((
                        EntityMeta {
                            id: format!("{}_p{}", node_ids[idx], pi),
                            name: format!("{}_p{}", node.name().unwrap_or("prim"), pi),
                            parent: Some(node_ids[idx].clone()),
                        },
                        Transform {
                            position: Vec3::ZERO,
                            rotation: Vec3::ZERO,
                            scale: Vec3::ONE,
                        },
                        part_comp,
                    ))
                };

                if let Some(sk) = skin_opt {
                    pending_skins.push((prim_ent, sk.index()));
                }

                mesh_to_entities.entry(mesh_idx).or_default().push(prim_ent);
                node_to_mesh_entities.entry(idx).or_default().push(prim_ent);
            }
        }
    }

    // Resolve glTF skins onto spawned VrmMeshPart entities
    for (part_ent, skin_idx) in pending_skins {
        if let Some(sk) = document.skins().nth(skin_idx) {
            let joint_entities: Vec<hecs::Entity> = sk
                .joints()
                .map(|jn| {
                    node_entities
                        .get(&jn.index())
                        .copied()
                        .unwrap_or(root_entity)
                })
                .collect();
            let reader = sk.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));
            let mut ibms: Vec<Mat4> = reader
                .read_inverse_bind_matrices()
                .map(|it| it.map(|m| Mat4::from_cols_array_2d(&m)).collect())
                .unwrap_or_default();
            if ibms.len() < joint_entities.len() {
                ibms.resize(joint_entities.len(), Mat4::IDENTITY);
            }
            if let Ok(mut part) = world.get::<&mut VrmMeshPart>(part_ent) {
                part.skin = Some(VrmSkin {
                    joint_entities,
                    inverse_bind_matrices: ibms,
                });
            }
        }
    }

    // Resolve humanoid bones
    let mut humanoid_bones = HashMap::new();
    for (bone, nidx) in ext_data.humanoid_bones {
        if let Some(&ent) = node_entities.get(&nidx) {
            humanoid_bones.insert(bone, ent);
        }
    }

    // Resolve expression morph bindings
    let mut expressions: HashMap<String, Vec<MorphBinding>> = HashMap::new();
    let mut expression_weights: HashMap<String, f32> = HashMap::new();
    for (expr_name, raw_binds) in ext_data.expressions {
        let mut resolved = Vec::new();
        for rb in raw_binds {
            let targets = if let Some(nidx) = rb.node_index {
                node_to_mesh_entities.get(&nidx).cloned().unwrap_or_default()
            } else if let Some(midx) = rb.mesh_index {
                mesh_to_entities.get(&midx).cloned().unwrap_or_default()
            } else {
                Vec::new()
            };
            for mesh_ent in targets {
                resolved.push(MorphBinding {
                    mesh_entity: mesh_ent,
                    morph_index: rb.morph_index,
                    weight_multiplier: rb.weight_multiplier,
                });
            }
        }
        expression_weights.insert(expr_name.clone(), 0.0);
        expressions.insert(expr_name, resolved);
    }

    let _ = world.insert_one(
        root_entity,
        VrmAvatar {
            humanoid_bones,
            expressions,
            expression_weights,
            weights_dirty: false,
            source_path: path_str.to_string(),
            is_vrm_0x: ext_data.is_vrm_0x,
        },
    );

    // Build topologically sorted skeleton cache + VrmSpringRig
    let mut node_depth: Vec<usize> = vec![0; node_count];
    for idx in 0..node_count {
        let mut d = 0usize;
        let mut cur = parent_of[idx];
        let mut guard = 0usize;
        while let Some(p) = cur {
            d += 1;
            guard += 1;
            if guard > node_count {
                break;
            }
            cur = parent_of[p];
        }
        node_depth[idx] = d;
    }

    let mut topo_nodes: Vec<usize> = (0..node_count).collect();
    topo_nodes.sort_by_key(|&idx| (node_depth[idx], idx));

    let mut skeleton_nodes: Vec<SkeletonNodeCache> = Vec::with_capacity(node_count + 1);
    skeleton_nodes.push(SkeletonNodeCache {
        entity: root_entity,
        parent_idx: None,
        world_mat: Mat4::IDENTITY,
    });
    let mut node_to_skel_idx: HashMap<usize, usize> = HashMap::with_capacity(node_count);
    for &nidx in &topo_nodes {
        if let Some(&ent) = node_entities.get(&nidx) {
            let skel_i = skeleton_nodes.len();
            node_to_skel_idx.insert(nidx, skel_i);
            skeleton_nodes.push(SkeletonNodeCache {
                entity: ent,
                parent_idx: Some(0), // patched below once all nodes are inserted
                world_mat: Mat4::IDENTITY,
            });
        }
    }
    for &nidx in &topo_nodes {
        if let Some(&skel_i) = node_to_skel_idx.get(&nidx) {
            let p_skel = parent_of[nidx]
                .and_then(|p| node_to_skel_idx.get(&p).copied())
                .unwrap_or(0);
            skeleton_nodes[skel_i].parent_idx = Some(p_skel);
        }
    }

    // Build colliders
    let mut colliders: Vec<SpringCollider> = Vec::with_capacity(ext_data.spring_colliders.len());
    let mut raw_col_to_final: Vec<Option<usize>> = vec![None; ext_data.spring_colliders.len()];
    for (ci, rc) in ext_data.spring_colliders.iter().enumerate() {
        if let Some(&ent) = node_entities.get(&rc.node_index) {
            let final_idx = colliders.len();
            raw_col_to_final[ci] = Some(final_idx);
            colliders.push(SpringCollider {
                node_entity: ent,
                skel_idx: node_to_skel_idx.get(&rc.node_index).copied(),
                shape: rc.shape.clone(),
                world_start: Vec3::ZERO,
                world_end: Vec3::ZERO,
                world_radius: 0.0,
            });
        }
    }

    // Sort spring segments topologically (parent -> child)
    let mut sorted_raw_segs = ext_data.spring_segments;
    sorted_raw_segs.sort_by_key(|s| (node_depth.get(s.head_node).copied().unwrap_or(0), s.head_node));

    let mut segments: Vec<SpringSegment> = Vec::with_capacity(sorted_raw_segs.len());
    for rs in sorted_raw_segs {
        let Some(&head_entity) = node_entities.get(&rs.head_node) else {
            continue;
        };
        let parent_entity = parent_of
            .get(rs.head_node)
            .and_then(|p| *p)
            .and_then(|p| node_entities.get(&p).copied())
            .or(Some(root_entity));
        let head_skel_idx = node_to_skel_idx.get(&rs.head_node).copied();
        let parent_skel_idx = parent_of
            .get(rs.head_node)
            .and_then(|p| *p)
            .and_then(|p| node_to_skel_idx.get(&p).copied())
            .or(Some(0));

        let initial_local_rot = world
            .get::<&Transform>(head_entity)
            .map(|tf| quat_from_transform(&tf))
            .unwrap_or(Quat::IDENTITY);

        let (bone_axis, bone_length) = if let Some(tail_idx) = rs.tail_node {
            if let Some(&tail_ent) = node_entities.get(&tail_idx) {
                let tail_pos = world
                    .get::<&Transform>(tail_ent)
                    .map(|tf| tf.position)
                    .unwrap_or(Vec3::ZERO);
                let len = tail_pos.length();
                if len > 1e-4 {
                    (tail_pos / len, len)
                } else {
                    (Vec3::NEG_Y, 0.07)
                }
            } else {
                (Vec3::NEG_Y, 0.07)
            }
        } else {
            // Leaf bone virtual tip of 0.07m
            (Vec3::NEG_Y, 0.07)
        };

        let col_indices: Vec<usize> = rs
            .collider_indices
            .iter()
            .filter_map(|&ci| raw_col_to_final.get(ci).and_then(|o| *o))
            .collect();

        segments.push(SpringSegment {
            head_entity,
            parent_entity,
            head_skel_idx,
            parent_skel_idx,
            initial_local_rot,
            bone_axis,
            bone_length,
            current_tail: Vec3::ZERO,
            prev_tail: Vec3::ZERO,
            stiffness: rs.stiffness,
            drag_force: rs.drag_force,
            gravity_power: rs.gravity_power,
            gravity_dir: rs.gravity_dir,
            hit_radius: rs.hit_radius,
            collider_indices: col_indices,
        });
    }

    let mut spring_rig = VrmSpringRig {
        colliders,
        segments,
        skeleton_nodes,
        wind_force: Vec3::ZERO,
        initialized: false,
    };
    reset_spring_bones(&mut spring_rig, world);
    let _ = world.insert_one(root_entity, spring_rig);

    let _ = Mat4::IDENTITY;
    Ok(root_entity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_parse_vrm_1_0_extensions_and_mtoon() {
        let json_v1 = json!({
            "materials": [
                {
                    "name": "FaceMat",
                    "alphaMode": "MASK",
                    "alphaCutoff": 0.45,
                    "pbrMetallicRoughness": {
                        "baseColorFactor": [1.0, 0.9, 0.85, 1.0],
                        "baseColorTexture": { "index": 0 }
                    },
                    "extensions": {
                        "VRMC_materials_mtoon": {
                            "shadeColorFactor": [0.8, 0.65, 0.6, 1.0],
                            "shadingShiftFactor": -0.1,
                            "shadingToonyFactor": 0.92,
                            "parametricRimColorFactor": [1.0, 0.95, 0.9],
                            "parametricRimFresnelPowerFactor": 3.5,
                            "outlineWidthFactor": 0.003,
                            "outlineColorFactor": [0.1, 0.05, 0.05, 1.0]
                        }
                    }
                }
            ],
            "extensions": {
                "VRMC_vrm": {
                    "specVersion": "1.0",
                    "humanoid": {
                        "humanBones": {
                            "hips": { "node": 1 },
                            "head": { "node": 5 },
                            "leftHand": { "node": 10 }
                        }
                    },
                    "expressions": {
                        "preset": {
                            "aa": { "morphTargetBinds": [{ "node": 2, "index": 0, "weight": 1.0 }] },
                            "blink": { "morphTargetBinds": [{ "node": 2, "index": 1, "weight": 1.0 }] },
                            "happy": { "morphTargetBinds": [{ "node": 2, "index": 2, "weight": 0.8 }] }
                        }
                    }
                }
            }
        });

        let parsed = parse_vrm_extensions(&json_v1).expect("VRM 1.0 parse should succeed");
        assert!(!parsed.is_vrm_0x);
        assert_eq!(parsed.humanoid_bones.get(&HumanoidBone::Hips), Some(&1));
        assert_eq!(parsed.humanoid_bones.get(&HumanoidBone::Head), Some(&5));
        assert_eq!(parsed.humanoid_bones.get(&HumanoidBone::LeftHand), Some(&10));
        assert_eq!(parsed.expressions["aa"][0].morph_index, 0);
        assert_eq!(parsed.expressions["blink"][0].morph_index, 1);
        assert!((parsed.expressions["happy"][0].weight_multiplier - 0.8).abs() < 1e-5);
        assert_eq!(parsed.materials.len(), 1);
        assert_eq!(parsed.materials[0].alpha_mode, VrmAlphaMode::Mask);
        assert!((parsed.materials[0].outline_width - 0.003).abs() < 1e-6);
    }

    #[test]
    fn test_parse_vrm_0x_extensions_and_preset_normalization() {
        let json_v0 = json!({
            "materials": [
                {
                    "name": "BodyMat",
                    "pbrMetallicRoughness": { "baseColorFactor": [1.0, 1.0, 1.0, 1.0] }
                }
            ],
            "extensions": {
                "VRM": {
                    "exporterVersion": "UniVRM-0.99",
                    "humanoid": {
                        "humanBones": [
                            { "bone": "hips", "node": 0 },
                            { "bone": "spine", "node": 1 },
                            { "bone": "head", "node": 4 },
                            { "bone": "rightUpperArm", "node": 7 }
                        ]
                    },
                    "blendShapeMaster": {
                        "blendShapeGroups": [
                            { "name": "A", "presetName": "a", "binds": [{ "mesh": 0, "index": 0, "weight": 100 }] },
                            { "name": "I", "presetName": "i", "binds": [{ "mesh": 0, "index": 1, "weight": 100 }] },
                            { "name": "U", "presetName": "u", "binds": [{ "mesh": 0, "index": 2, "weight": 100 }] },
                            { "name": "E", "presetName": "e", "binds": [{ "mesh": 0, "index": 3, "weight": 100 }] },
                            { "name": "O", "presetName": "o", "binds": [{ "mesh": 0, "index": 4, "weight": 100 }] },
                            { "name": "Joy", "presetName": "joy", "binds": [{ "mesh": 0, "index": 5, "weight": 100 }] },
                            { "name": "Sorrow", "presetName": "sorrow", "binds": [{ "mesh": 0, "index": 6, "weight": 100 }] },
                            { "name": "Fun", "presetName": "fun", "binds": [{ "mesh": 0, "index": 7, "weight": 50 }] }
                        ]
                    },
                    "materialProperties": [
                        {
                            "name": "BodyMat",
                            "vectorProperties": {
                                "_Color": [1.0, 0.95, 0.9, 1.0],
                                "_ShadeColor": [0.7, 0.6, 0.65, 1.0],
                                "_OutlineColor": [0.1, 0.1, 0.1, 1.0]
                            },
                            "floatProperties": {
                                "_ShadeShift": -0.05,
                                "_ShadeToony": 0.85,
                                "_OutlineWidth": 0.25,
                                "_BlendMode": 1,
                                "_Cutoff": 0.5
                            }
                        }
                    ]
                }
            }
        });

        let parsed = parse_vrm_extensions(&json_v0).expect("VRM 0.x parse should succeed");
        assert!(parsed.is_vrm_0x);
        assert_eq!(parsed.humanoid_bones.get(&HumanoidBone::Hips), Some(&0));
        assert_eq!(parsed.humanoid_bones.get(&HumanoidBone::Head), Some(&4));
        assert_eq!(parsed.humanoid_bones.get(&HumanoidBone::RightUpperArm), Some(&7));

        for key in ["aa", "ih", "ou", "ee", "oh", "happy", "sad", "relaxed"] {
            assert!(parsed.expressions.contains_key(key), "Missing normalized preset {}", key);
        }
        assert!((parsed.expressions["relaxed"][0].weight_multiplier - 0.5).abs() < 1e-5);
        assert_eq!(parsed.materials[0].alpha_mode, VrmAlphaMode::Mask);
        assert!((parsed.materials[0].outline_width - 0.0025).abs() < 1e-6);
    }
}
