pub mod anim_player;
pub mod lipsync;
pub mod loader;
pub mod lua_bindings;
pub mod morph_gpu;
pub mod spring_bone;
pub mod studio_ui;
pub mod vmc_receiver;
pub mod webcam_tracker;

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::renderer::{InstanceRaw, TextureGpu, Vertex};
use loader::{MToonMaterialDef, VrmAlphaMode};
use morph_gpu::MorphGpuBuffer;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct MToonMaterialUniform {
    pub base_color: [f32; 4],
    pub shade_color: [f32; 4],
    pub rim_color_power: [f32; 4],
    pub outline_color: [f32; 4],
    pub params: [f32; 4], // [shade_shift, shade_toony, outline_width, alpha_cutoff]
    pub flags: [u32; 4],  // [alpha_mode, 0, 0, 0]
}

pub struct MToonMaterialGpu {
    pub uniform_buffer: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
    pub texture_key: Option<String>,
    pub alpha_mode: VrmAlphaMode,
    pub outline_width: f32,
}

impl MToonMaterialGpu {
    pub fn create_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("MToon Material BindGroupLayout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        })
    }

    pub fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        def: &MToonMaterialDef,
        texture_key: Option<String>,
    ) -> Self {
        let uniform = MToonMaterialUniform {
            base_color: def.base_color,
            shade_color: def.shade_color,
            rim_color_power: [def.rim_color[0], def.rim_color[1], def.rim_color[2], def.rim_power],
            outline_color: def.outline_color,
            params: [def.shade_shift, def.shade_toony, def.outline_width, def.alpha_cutoff],
            flags: [def.alpha_mode as u32, 0, 0, 0],
        };
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("MToon Material Uniform"),
            contents: bytemuck::bytes_of(&uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("MToon Material BindGroup"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });
        Self {
            uniform_buffer,
            bind_group,
            texture_key,
            alpha_mode: def.alpha_mode,
            outline_width: def.outline_width,
        }
    }
}

pub struct VrmGpuMesh {
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub num_indices: u32,
    pub morph_gpu: MorphGpuBuffer,
}

impl VrmGpuMesh {
    pub fn new(
        device: &wgpu::Device,
        vertices: &[Vertex],
        indices: &[u32],
        morph_gpu: MorphGpuBuffer,
    ) -> Self {
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("VRM Vertex Buffer"),
            contents: bytemuck::cast_slice(vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("VRM Index Buffer"),
            contents: bytemuck::cast_slice(indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        Self {
            vertex_buffer,
            index_buffer,
            num_indices: indices.len() as u32,
            morph_gpu,
        }
    }
}

pub struct VrmDrawItem {
    pub mesh_key: String,
    pub material_key: String,
    pub instance: InstanceRaw,
}

pub struct VrmRenderSystem {
    pub meshes: HashMap<String, VrmGpuMesh>,
    pub materials: HashMap<String, MToonMaterialGpu>,
    pub textures: HashMap<String, TextureGpu>,
    pub morph_bind_group_layout: wgpu::BindGroupLayout,
    pub mtoon_bind_group_layout: wgpu::BindGroupLayout,
    pub main_opaque_pipeline: wgpu::RenderPipeline,
    pub main_blend_pipeline: wgpu::RenderPipeline,
    pub outline_pipeline: wgpu::RenderPipeline,
    pub outlines_enabled: bool,
}

impl VrmRenderSystem {
    pub fn new(
        device: &wgpu::Device,
        camera_bgl: &wgpu::BindGroupLayout,
        texture_bgl: &wgpu::BindGroupLayout,
        _lights_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let morph_bind_group_layout = MorphGpuBuffer::create_bind_group_layout(device);
        let mtoon_bind_group_layout = MToonMaterialGpu::create_bind_group_layout(device);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("MToon Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../../assets/shaders/mtoon.wgsl").into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("MToon Pipeline Layout"),
            bind_group_layouts: &[
                Some(camera_bgl),
                Some(texture_bgl),
                Some(&mtoon_bind_group_layout),
                Some(&morph_bind_group_layout),
            ],
            immediate_size: 0,
        });

        let make_pipeline = |label: &str,
                             fs_entry: &str,
                             vs_entry: &str,
                             cull: Option<wgpu::Face>,
                             blend: Option<wgpu::BlendState>,
                             depth_write: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs_entry),
                    buffers: &[Some(Vertex::desc()), Some(InstanceRaw::desc())],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs_entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: cull,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };

        let main_opaque_pipeline = make_pipeline(
            "MToon Main Opaque/Mask Pipeline",
            "fs_main",
            "vs_main",
            Some(wgpu::Face::Back),
            None,
            true,
        );
        let main_blend_pipeline = make_pipeline(
            "MToon Main Blend Pipeline",
            "fs_main",
            "vs_main",
            Some(wgpu::Face::Back),
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
        );
        let outline_pipeline = make_pipeline(
            "MToon Outline Pipeline",
            "fs_outline",
            "vs_outline",
            Some(wgpu::Face::Front),
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
        );

        Self {
            meshes: HashMap::new(),
            materials: HashMap::new(),
            textures: HashMap::new(),
            morph_bind_group_layout,
            mtoon_bind_group_layout,
            main_opaque_pipeline,
            main_blend_pipeline,
            outline_pipeline,
            outlines_enabled: true,
        }
    }

    pub fn render_draws<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        device: &wgpu::Device,
        camera_bg: &'a wgpu::BindGroup,
        _lights_bg: &'a wgpu::BindGroup,
        default_white_bg: &'a wgpu::BindGroup,
        draws: &[VrmDrawItem],
    ) {
        if draws.is_empty() {
            return;
        }

        // Pre-build one instance buffer per draw (small draw counts per VRM avatar)
        let mut prepared: Vec<(&VrmGpuMesh, &MToonMaterialGpu, &'a wgpu::BindGroup, wgpu::Buffer)> =
            Vec::with_capacity(draws.len());
        for d in draws {
            let Some(mesh) = self.meshes.get(&d.mesh_key) else {
                continue;
            };
            let Some(mat) = self.materials.get(&d.material_key) else {
                continue;
            };
            let tex_bg = mat
                .texture_key
                .as_ref()
                .and_then(|k| self.textures.get(k))
                .map(|t| &t.bind_group)
                .unwrap_or(default_white_bg);
            let inst_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("VRM Instance Buffer"),
                contents: bytemuck::bytes_of(&d.instance),
                usage: wgpu::BufferUsages::VERTEX,
            });
            prepared.push((mesh, mat, tex_bg, inst_buf));
        }

        // Stage 1a: Opaque & Mask Main Pass (Face::Back)
        render_pass.set_pipeline(&self.main_opaque_pipeline);
        render_pass.set_bind_group(0, camera_bg, &[]);
        for (mesh, mat, tex_bg, inst_buf) in &prepared {
            if mat.alpha_mode == VrmAlphaMode::Blend {
                continue;
            }
            render_pass.set_bind_group(1, *tex_bg, &[]);
            render_pass.set_bind_group(2, &mat.bind_group, &[]);
            render_pass.set_bind_group(3, &mesh.morph_gpu.bind_group, &[]);
            render_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            render_pass.set_vertex_buffer(1, inst_buf.slice(..));
            render_pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..mesh.num_indices, 0, 0..1);
        }

        // Stage 2: Outline Pass (Face::Front, extruded along deformed normal)
        if self.outlines_enabled {
            render_pass.set_pipeline(&self.outline_pipeline);
            render_pass.set_bind_group(0, camera_bg, &[]);
            for (mesh, mat, tex_bg, inst_buf) in &prepared {
                if mat.outline_width <= 0.00001 {
                    continue;
                }
                render_pass.set_bind_group(1, *tex_bg, &[]);
                render_pass.set_bind_group(2, &mat.bind_group, &[]);
                render_pass.set_bind_group(3, &mesh.morph_gpu.bind_group, &[]);
                render_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                render_pass.set_vertex_buffer(1, inst_buf.slice(..));
                render_pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..mesh.num_indices, 0, 0..1);
            }
        }

        // Stage 1b: Blend Main Pass (Face::Back)
        render_pass.set_pipeline(&self.main_blend_pipeline);
        render_pass.set_bind_group(0, camera_bg, &[]);
        for (mesh, mat, tex_bg, inst_buf) in &prepared {
            if mat.alpha_mode != VrmAlphaMode::Blend {
                continue;
            }
            render_pass.set_bind_group(1, *tex_bg, &[]);
            render_pass.set_bind_group(2, &mat.bind_group, &[]);
            render_pass.set_bind_group(3, &mesh.morph_gpu.bind_group, &[]);
            render_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            render_pass.set_vertex_buffer(1, inst_buf.slice(..));
            render_pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..mesh.num_indices, 0, 0..1);
        }
    }
}
