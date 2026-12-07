use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct MorphDelta {
    pub pos: [f32; 3],
    pub _pad0: f32,
    pub normal: [f32; 3],
    pub _pad1: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct SkinVertex {
    pub joints: [u32; 4],
    pub weights: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct MorphParamsUniform {
    pub vertex_count: u32,
    pub morph_count: u32,
    pub has_skin: u32,
    pub _pad: u32,
}

pub struct MorphGpuBuffer {
    pub deltas_buffer: wgpu::Buffer,
    pub weights_buffer: wgpu::Buffer,
    pub params_buffer: wgpu::Buffer,
    pub skin_vertices_buffer: wgpu::Buffer,
    pub bone_matrices_buffer: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
    pub morph_count: u32,
    pub vertex_count: u32,
    pub bone_count: usize,
}

impl MorphGpuBuffer {
    pub fn create_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("VRM Morph BindGroupLayout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        })
    }

    /// Creates GPU storage buffers for morph target deltas, weights, and optional skeletal skinning.
    pub fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        vertex_count: u32,
        morph_count: u32,
        deltas: &[MorphDelta],
        skin_vertices: &[SkinVertex],
        bone_count: usize,
    ) -> Self {
        let safe_deltas: Vec<MorphDelta> = if morph_count == 0 || deltas.is_empty() {
            vec![MorphDelta::zeroed()]
        } else {
            deltas.to_vec()
        };

        let weight_len = (morph_count as usize).max(1);
        let initial_weights = vec![0.0f32; weight_len];

        let has_skin = if bone_count > 0 && !skin_vertices.is_empty() {
            1u32
        } else {
            0u32
        };
        let safe_skin: Vec<SkinVertex> = if has_skin == 1 {
            skin_vertices.to_vec()
        } else {
            vec![SkinVertex::zeroed()]
        };
        let safe_bone_count = bone_count.max(1);
        let identity = [
            [1.0f32, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let initial_bones = vec![identity; safe_bone_count];

        let deltas_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("VRM Morph Deltas Storage"),
            contents: bytemuck::cast_slice(&safe_deltas),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let weights_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("VRM Morph Weights Storage"),
            contents: bytemuck::cast_slice(&initial_weights),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });

        let params = MorphParamsUniform {
            vertex_count,
            morph_count,
            has_skin,
            _pad: 0,
        };
        let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("VRM Morph Params Uniform"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });

        let skin_vertices_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("VRM Skin Vertices Storage"),
            contents: bytemuck::cast_slice(&safe_skin),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let bone_matrices_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("VRM Bone Matrices Storage"),
            contents: bytemuck::cast_slice(&initial_bones),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("VRM Morph BindGroup"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: deltas_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: weights_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: skin_vertices_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: bone_matrices_buffer.as_entire_binding(),
                },
            ],
        });

        Self {
            deltas_buffer,
            weights_buffer,
            params_buffer,
            skin_vertices_buffer,
            bone_matrices_buffer,
            bind_group,
            morph_count,
            vertex_count,
            bone_count,
        }
    }

    pub fn update_weights(&self, queue: &wgpu::Queue, weights: &[f32]) {
        if self.morph_count == 0 || weights.is_empty() {
            return;
        }
        let count = (self.morph_count as usize).min(weights.len());
        queue.write_buffer(&self.weights_buffer, 0, bytemuck::cast_slice(&weights[..count]));
    }

    pub fn update_bones(&self, queue: &wgpu::Queue, matrices: &[[[f32; 4]; 4]]) {
        if self.bone_count == 0 || matrices.is_empty() {
            return;
        }
        let count = self.bone_count.min(matrices.len());
        queue.write_buffer(
            &self.bone_matrices_buffer,
            0,
            bytemuck::cast_slice(&matrices[..count]),
        );
    }
}
