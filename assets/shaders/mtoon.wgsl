struct CameraUniform {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    fog_color: vec4<f32>,
    zenith_color: vec4<f32>,
    horizon_color: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    fog_params: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var t_diffuse: texture_2d<f32>;
@group(1) @binding(1)
var s_diffuse: sampler;
@group(1) @binding(2)
var t_normal: texture_2d<f32>;
@group(1) @binding(3)
var t_metallic_roughness: texture_2d<f32>;
@group(1) @binding(4)
var t_emissive: texture_2d<f32>;

struct MorphDelta {
    pos: vec3<f32>,
    _pad0: f32,
    normal: vec3<f32>,
    _pad1: f32,
};

struct MorphParamsUniform {
    vertex_count: u32,
    morph_count: u32,
    has_skin: u32,
    _pad1: u32,
};

struct SkinVertex {
    joints: vec4<u32>,
    weights: vec4<f32>,
};

@group(3) @binding(0)
var<storage, read> morph_deltas: array<MorphDelta>;
@group(3) @binding(1)
var<storage, read> morph_weights: array<f32>;
@group(3) @binding(2)
var<uniform> morph_params: MorphParamsUniform;
@group(3) @binding(3)
var<storage, read> skin_vertices: array<SkinVertex>;
@group(3) @binding(4)
var<storage, read> bone_matrices: array<mat4x4<f32>>;

struct MToonMaterialUniform {
    base_color: vec4<f32>,
    shade_color: vec4<f32>,
    rim_color_power: vec4<f32>, // xyz = rim_color, w = rim_power
    outline_color: vec4<f32>,
    params: vec4<f32>, // x = shade_shift, y = shade_toony, z = outline_width, w = alpha_cutoff
    flags: vec4<u32>,  // x = alpha_mode (0=Opaque, 1=Mask, 2=Blend)
};

@group(2) @binding(0)
var<uniform> mtoon: MToonMaterialUniform;

struct VertexInput {
    @builtin(vertex_index) vid: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

struct InstanceInput {
    @location(4) model_0: vec4<f32>,
    @location(5) model_1: vec4<f32>,
    @location(6) model_2: vec4<f32>,
    @location(7) model_3: vec4<f32>,
    @location(8) color: vec4<f32>,
    @location(9) extra: vec4<f32>,
    @location(10) uv_offset: vec2<f32>,
    @location(11) uv_scale: vec2<f32>,
    @location(12) fresnel: vec4<f32>,
    @location(13) pbr_params: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) vcolor: vec4<f32>,
};

struct MorphResult {
    pos: vec3<f32>,
    normal: vec3<f32>,
};

fn evaluate_morph(vid: u32, base_pos: vec3<f32>, base_norm: vec3<f32>) -> MorphResult {
    var pos = base_pos;
    var norm = base_norm;
    let m_count = morph_params.morph_count;
    let v_count = morph_params.vertex_count;
    for (var m: u32 = 0u; m < m_count; m = m + 1u) {
        let w = morph_weights[m];
        if (abs(w) > 0.0001) {
            let delta = morph_deltas[m * v_count + vid];
            pos = pos + delta.pos * w;
            norm = norm + delta.normal * w;
        }
    }
    let n_len = length(norm);
    if (n_len > 0.0001) {
        norm = norm / n_len;
    }
    return MorphResult(pos, norm);
}

fn apply_skin(vid: u32, pos: vec3<f32>, norm: vec3<f32>) -> MorphResult {
    if (morph_params.has_skin == 0u) {
        return MorphResult(pos, norm);
    }
    let sv = skin_vertices[vid];
    let w_sum = sv.weights.x + sv.weights.y + sv.weights.z + sv.weights.w;
    if (w_sum < 0.0001) {
        return MorphResult(pos, norm);
    }
    let skin_mat = bone_matrices[sv.joints.x] * sv.weights.x
                 + bone_matrices[sv.joints.y] * sv.weights.y
                 + bone_matrices[sv.joints.z] * sv.weights.z
                 + bone_matrices[sv.joints.w] * sv.weights.w;
    let s_pos = (skin_mat * vec4<f32>(pos, 1.0)).xyz;
    let s_norm_raw = (skin_mat * vec4<f32>(norm, 0.0)).xyz;
    let n_len = length(s_norm_raw);
    let s_norm = select(norm, s_norm_raw / n_len, n_len > 0.0001);
    return MorphResult(s_pos, s_norm);
}

@vertex
fn vs_main(v: VertexInput, inst: InstanceInput) -> VertexOutput {
    let morphed = evaluate_morph(v.vid, v.position, v.normal);
    let skinned = apply_skin(v.vid, morphed.pos, morphed.normal);
    let model = mat4x4<f32>(inst.model_0, inst.model_1, inst.model_2, inst.model_3);
    let world_pos = model * vec4<f32>(skinned.pos, 1.0);
    let world_normal = normalize((model * vec4<f32>(skinned.normal, 0.0)).xyz);

    var out: VertexOutput;
    out.clip_position = camera.view_proj * world_pos;
    out.world_pos = world_pos.xyz;
    out.world_normal = world_normal;
    out.uv = v.uv * inst.uv_scale + inst.uv_offset;
    out.vcolor = v.color * inst.color;
    return out;
}

@vertex
fn vs_outline(v: VertexInput, inst: InstanceInput) -> VertexOutput {
    let morphed = evaluate_morph(v.vid, v.position, v.normal);
    let skinned = apply_skin(v.vid, morphed.pos, morphed.normal);
    let outline_w = mtoon.params.z;
    let extruded_pos = skinned.pos + skinned.normal * outline_w;

    let model = mat4x4<f32>(inst.model_0, inst.model_1, inst.model_2, inst.model_3);
    let world_pos = model * vec4<f32>(extruded_pos, 1.0);
    let world_normal = normalize((model * vec4<f32>(skinned.normal, 0.0)).xyz);

    var out: VertexOutput;
    out.clip_position = camera.view_proj * world_pos;
    out.world_pos = world_pos.xyz;
    out.world_normal = world_normal;
    out.uv = v.uv * inst.uv_scale + inst.uv_offset;
    out.vcolor = v.color * inst.color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let tex_sample = textureSample(t_diffuse, s_diffuse, in.uv);
    let lit_albedo = tex_sample.rgb * mtoon.base_color.rgb * in.vcolor.rgb;
    let alpha = tex_sample.a * mtoon.base_color.a * in.vcolor.a;

    // AlphaMode::Mask = 1u
    if (mtoon.flags.x == 1u && alpha < mtoon.params.w) {
        discard;
    }

    let N = normalize(in.world_normal);
    let V = normalize(camera.camera_pos.xyz - in.world_pos);

    // Primary directional sun light
    let L = normalize(-camera.sun_dir.xyz);
    let NdotL = dot(N, L);

    // MToon cel-shading step
    let shade_shift = mtoon.params.x;
    let shade_toony = clamp(mtoon.params.y, 0.0, 0.999);
    let feather = (1.0 - shade_toony) * 0.5;
    let light_intensity = smoothstep(shade_shift - feather, shade_shift + feather, NdotL);

    let shade_rgb = tex_sample.rgb * mtoon.shade_color.rgb * in.vcolor.rgb;
    var color = mix(shade_rgb, lit_albedo, light_intensity) * max(camera.sun_color.rgb, vec3<f32>(0.75));

    // Parametric rim lighting
    let rim_power = max(mtoon.rim_color_power.w, 0.5);
    let rim_term = pow(clamp(1.0 - max(dot(N, V), 0.0), 0.0, 1.0), rim_power);
    color = color + mtoon.rim_color_power.rgb * rim_term;

    return vec4<f32>(color, alpha);
}

@fragment
fn fs_outline(in: VertexOutput) -> @location(0) vec4<f32> {
    if (mtoon.params.z <= 0.00001) {
        discard;
    }
    let tex_sample = textureSample(t_diffuse, s_diffuse, in.uv);
    let alpha = tex_sample.a * mtoon.base_color.a * in.vcolor.a;
    if (mtoon.flags.x == 1u && alpha < mtoon.params.w) {
        discard;
    }
    return vec4<f32>(mtoon.outline_color.rgb, mtoon.outline_color.a * alpha);
}
