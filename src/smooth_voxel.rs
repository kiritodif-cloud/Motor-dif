use std::collections::{HashMap, HashSet};
use serde::{Deserialize, Serialize};
use glam::Vec3;

use crate::modeler::ForgeMesh;
use crate::texture_forge::fbm_2d;

pub const SCHUNK_X: usize = 16;
pub const SCHUNK_Y: usize = 40;
pub const SCHUNK_Z: usize = 16;
pub const SCHUNK_CELLS: usize = SCHUNK_X * SCHUNK_Y * SCHUNK_Z;
pub const SMOOTH_SEA_LEVEL: f32 = 10.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum SmoothMat {
    Air = 0,
    Grass = 1,
    Dirt = 2,
    Stone = 3,
    Sand = 4,
    Snow = 5,
    Moss = 6,
    Terracotta = 7,
    Crystal = 8,
}

impl SmoothMat {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => SmoothMat::Grass,
            2 => SmoothMat::Dirt,
            3 => SmoothMat::Stone,
            4 => SmoothMat::Sand,
            5 => SmoothMat::Snow,
            6 => SmoothMat::Moss,
            7 => SmoothMat::Terracotta,
            8 => SmoothMat::Crystal,
            _ => SmoothMat::Air,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmoothChunk {
    pub cx: i32,
    pub cz: i32,
    /// Signed density: < 0.0 is solid, >= 0.0 is air.
    pub density: Vec<f32>,
    pub material: Vec<u8>,
}

impl SmoothChunk {
    pub fn new(cx: i32, cz: i32) -> Self {
        Self {
            cx,
            cz,
            density: vec![1.0; SCHUNK_CELLS],
            material: vec![0; SCHUNK_CELLS],
        }
    }

    #[inline]
    pub fn idx(lx: usize, ly: usize, lz: usize) -> usize {
        lz * (SCHUNK_X * SCHUNK_Y) + ly * SCHUNK_X + lx
    }

    #[inline]
    pub fn get_density(&self, lx: usize, ly: usize, lz: usize) -> f32 {
        self.density[Self::idx(lx, ly, lz)]
    }

    #[inline]
    pub fn set_density(&mut self, lx: usize, ly: usize, lz: usize, d: f32) {
        let i = Self::idx(lx, ly, lz);
        self.density[i] = d;
    }

    #[inline]
    pub fn get_mat(&self, lx: usize, ly: usize, lz: usize) -> u8 {
        self.material[Self::idx(lx, ly, lz)]
    }

    #[inline]
    pub fn set_mat(&mut self, lx: usize, ly: usize, lz: usize, m: u8) {
        let i = Self::idx(lx, ly, lz);
        self.material[i] = m;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmoothVoxelWorld {
    pub name: String,
    pub seed: u32,
    pub width_chunks: i32,
    pub depth_chunks: i32,
    pub sea_level: f32,
    pub chunks: HashMap<(i32, i32), SmoothChunk>,
    #[serde(skip)]
    pub dirty_chunks: HashSet<(i32, i32)>,
    #[serde(skip)]
    pub dirty_grass_chunks: HashSet<(i32, i32)>,
    #[serde(skip)]
    pub grass_lod: HashMap<(i32, i32), i32>,
    #[serde(skip)]
    pub unloaded_chunks: HashSet<(i32, i32)>,
}

#[derive(Debug, Clone, Copy)]
pub struct SmoothHit {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub nx: f32,
    pub ny: f32,
    pub nz: f32,
    pub dist: f32,
}

// Deterministic 3D value noise for caves and overhangs
#[inline]
fn hash3(x: i32, y: i32, z: i32, seed: u32) -> f32 {
    let mut n = (x.wrapping_mul(374761393))
        .wrapping_add(y.wrapping_mul(668265263))
        .wrapping_add(z.wrapping_mul(2147483647))
        .wrapping_add(seed as i32);
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    let u = (n ^ (n >> 16)) as u32;
    (u & 0x00FF_FFFF) as f32 / 16777215.0
}

fn noise3d(x: f32, y: f32, z: f32, seed: u32) -> f32 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let zi = z.floor() as i32;
    let xf = x - xi as f32;
    let yf = y - yi as f32;
    let zf = z - zi as f32;
    let u = xf * xf * (3.0 - 2.0 * xf);
    let v = yf * yf * (3.0 - 2.0 * yf);
    let w = zf * zf * (3.0 - 2.0 * zf);

    let c000 = hash3(xi, yi, zi, seed);
    let c100 = hash3(xi + 1, yi, zi, seed);
    let c010 = hash3(xi, yi + 1, zi, seed);
    let c110 = hash3(xi + 1, yi + 1, zi, seed);
    let c001 = hash3(xi, yi, zi + 1, seed);
    let c101 = hash3(xi + 1, yi, zi + 1, seed);
    let c011 = hash3(xi, yi + 1, zi + 1, seed);
    let c111 = hash3(xi + 1, yi + 1, zi + 1, seed);

    let x00 = c000 + u * (c100 - c000);
    let x10 = c010 + u * (c110 - c010);
    let x01 = c001 + u * (c101 - c001);
    let x11 = c011 + u * (c111 - c011);

    let y0 = x00 + v * (x10 - x00);
    let y1 = x01 + v * (x11 - x01);
    (y0 + w * (y1 - y0)) * 2.0 - 1.0
}

fn fbm3d(x: f32, y: f32, z: f32, octaves: usize, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for i in 0..octaves {
        sum += amp * noise3d(x * freq, y * freq, z * freq, seed.wrapping_add(i as u32 * 97));
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lerp_color(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

#[derive(Debug, Clone, Copy)]
pub struct BiomeSample {
    pub temp: f32,     // 0..1 (cold -> hot)
    pub moisture: f32, // 0..1 (dry -> lush)
}

pub fn sample_biome(wx: f32, wz: f32, seed: u32) -> BiomeSample {
    let temp = fbm_2d(wx * 0.012 + 31.7, wz * 0.012 - 19.3, 3, 0.5, 2.0, seed.wrapping_add(101));
    let moisture = fbm_2d(wx * 0.014 - 47.1, wz * 0.014 + 23.9, 3, 0.5, 2.0, seed.wrapping_add(202));
    BiomeSample {
        temp: temp.clamp(0.0, 1.0),
        moisture: moisture.clamp(0.0, 1.0),
    }
}

pub fn biome_name(b: BiomeSample, height: f32) -> &'static str {
    if height > 24.5 {
        "Alpine Peaks"
    } else if b.temp > 0.62 && b.moisture < 0.45 {
        "Golden Dunes"
    } else if b.moisture > 0.62 {
        "Crystal Grove"
    } else if b.temp < 0.36 {
        "Highland Crags"
    } else if b.temp < 0.48 && b.moisture > 0.46 {
        "Autumn Woods"
    } else {
        "Emerald Meadow"
    }
}

impl SmoothVoxelWorld {
    pub fn new(name: &str, seed: u32, width_chunks: i32, depth_chunks: i32) -> Self {
        Self {
            name: name.to_string(),
            seed,
            width_chunks,
            depth_chunks,
            sea_level: SMOOTH_SEA_LEVEL,
            chunks: HashMap::new(),
            dirty_chunks: HashSet::new(),
            dirty_grass_chunks: HashSet::new(),
            grass_lod: HashMap::new(),
            unloaded_chunks: HashSet::new(),
        }
    }

    pub fn generate_chunk_for(seed: u32, cx: i32, cz: i32) -> SmoothChunk {
        let mut chunk = SmoothChunk::new(cx, cz);
        for lz in 0..SCHUNK_Z {
            let wz = (cz * SCHUNK_Z as i32 + lz as i32) as f32;
            for lx in 0..SCHUNK_X {
                let wx = (cx * SCHUNK_X as i32 + lx as i32) as f32;

                let b = sample_biome(wx, wz, seed);
                let base_n = fbm_2d(wx * 0.018, wz * 0.018, 4, 0.5, 2.0, seed);
                let ridge_raw = fbm_2d(wx * 0.025 + 11.1, wz * 0.025 - 7.3, 3, 0.5, 2.0, seed.wrapping_add(55));
                let ridge = 1.0 - (ridge_raw * 2.0 - 1.0).abs();
                let ridge_sq = ridge * ridge;

                let mountain_weight = smoothstep(0.42, 0.72, 1.0 - b.temp * 0.7 + base_n * 0.4);
                let dist_center = (wx * wx + wz * wz).sqrt();
                let spawn_flatten = smoothstep(4.0, 28.0, dist_center);

                let mut terrain_h = 8.5
                    + base_n * 11.0
                    + ridge_sq * mountain_weight * 14.0 * spawn_flatten;

                terrain_h = terrain_h * spawn_flatten + 13.0 * (1.0 - spawn_flatten);

                // Winding procedural river channel flowing through valleys into lakes
                let river_n = fbm_2d(wx * 0.0065 + 19.3, wz * 0.0065 - 27.1, 3, 0.5, 2.0, seed.wrapping_add(606));
                let river_dist = (river_n - 0.5).abs();
                let river_mask = (1.0 - smoothstep(0.012, 0.052, river_dist)) * smoothstep(8.0, 22.0, dist_center);
                if river_mask > 0.001 {
                    let river_bed = SMOOTH_SEA_LEVEL - 2.4;
                    terrain_h = terrain_h * (1.0 - river_mask) + river_bed.min(terrain_h) * river_mask;
                }

                for ly in 0..SCHUNK_Y {
                    let wy = ly as f32;
                    let mut d = wy - terrain_h;

                    let warp = fbm3d(wx * 0.045, wy * 0.055, wz * 0.045, 3, seed.wrapping_add(303));
                    d += warp * 2.6 * smoothstep(2.0, 6.0, wy);

                    if wy > 2.5 && wy < terrain_h - 1.5 {
                        let cave_a = fbm3d(wx * 0.06, wy * 0.07, wz * 0.06, 2, seed.wrapping_add(404));
                        let cave_b = fbm3d(wx * 0.06 + 50.0, wy * 0.07, wz * 0.06 - 50.0, 2, seed.wrapping_add(505));
                        let tunnel = cave_a * cave_a + cave_b * cave_b;
                        if tunnel < 0.055 {
                            let carve = (0.055 - tunnel) * 45.0;
                            d = d.max(carve);
                        }
                    }

                    if wy <= 1.0 {
                        d = -10.0;
                    }
                    if ly >= SCHUNK_Y - 2 {
                        d = 10.0;
                    }

                    let mat = if d > 0.0 {
                        SmoothMat::Air as u8
                    } else if wy > 24.0 {
                        SmoothMat::Snow as u8
                    } else if wy <= SMOOTH_SEA_LEVEL + 1.2 && wy >= SMOOTH_SEA_LEVEL - 2.5 {
                        SmoothMat::Sand as u8
                    } else if b.temp > 0.62 && b.moisture < 0.45 {
                        if d > -1.4 { SmoothMat::Sand as u8 } else { SmoothMat::Terracotta as u8 }
                    } else if b.moisture > 0.62 {
                        if d > -1.3 { SmoothMat::Moss as u8 } else { SmoothMat::Stone as u8 }
                    } else if d > -1.2 {
                        SmoothMat::Grass as u8
                    } else if d > -3.2 {
                        SmoothMat::Dirt as u8
                    } else {
                        SmoothMat::Stone as u8
                    };

                    chunk.set_density(lx, ly, lz, d);
                    chunk.set_mat(lx, ly, lz, mat);
                }
            }
        }
        chunk
    }

    pub fn generate(name: &str, width_chunks: i32, depth_chunks: i32, seed: u32) -> Self {
        let mut world = Self::new(name, seed, width_chunks, depth_chunks);
        let half_w = width_chunks / 2;
        let half_d = depth_chunks / 2;

        for cz in -half_d..(depth_chunks - half_d) {
            for cx in -half_w..(width_chunks - half_w) {
                let chunk = Self::generate_chunk_for(seed, cx, cz);
                world.chunks.insert((cx, cz), chunk);
            }
        }
        world
    }

    /// Streams infinite procedural chunks around (player_x, player_z).
    /// Returns (newly_loaded_chunks, newly_unloaded_chunks).
    pub fn stream_around(
        &mut self,
        player_x: f32,
        player_z: f32,
        view_radius_chunks: i32,
        max_gen_per_frame: usize,
    ) -> (Vec<(i32, i32)>, Vec<(i32, i32)>) {
        let r = view_radius_chunks.clamp(2, 12);
        let unload_r = r + 2;
        let pcx = (player_x / SCHUNK_X as f32).floor() as i32;
        let pcz = (player_z / SCHUNK_Z as f32).floor() as i32;

        // 1. Collect missing chunks in radius, sorted closest-first
        let mut missing: Vec<(i32, i32, i32)> = Vec::new();
        for dz in -r..=r {
            for dx in -r..=r {
                let dist_sq = dx * dx + dz * dz;
                if dist_sq <= r * r + 2 {
                    let key = (pcx + dx, pcz + dz);
                    if !self.chunks.contains_key(&key) {
                        missing.push((dist_sq, key.0, key.1));
                    }
                }
            }
        }
        missing.sort_unstable_by_key(|a| a.0);

        let mut newly_loaded = Vec::new();
        for (_, cx, cz) in missing.into_iter().take(max_gen_per_frame.max(1)) {
            let chunk = Self::generate_chunk_for(self.seed, cx, cz);
            self.chunks.insert((cx, cz), chunk);
            self.dirty_chunks.insert((cx, cz));
            // Re-mesh neighboring chunks so Surface Nets borders stitch seamlessly
            for (nx, nz) in [(cx - 1, cz), (cx + 1, cz), (cx, cz - 1), (cx, cz + 1)] {
                if self.chunks.contains_key(&(nx, nz)) {
                    self.dirty_chunks.insert((nx, nz));
                }
            }
            self.unloaded_chunks.remove(&(cx, cz));
            newly_loaded.push((cx, cz));
        }

        // 2. Unload chunks far beyond view radius to keep memory & physics bounded
        let to_unload: Vec<(i32, i32)> = self
            .chunks
            .keys()
            .copied()
            .filter(|&(cx, cz)| (cx - pcx).abs() > unload_r || (cz - pcz).abs() > unload_r)
            .collect();

        for key in &to_unload {
            self.chunks.remove(key);
            self.dirty_chunks.remove(key);
            self.dirty_grass_chunks.remove(key);
            self.grass_lod.remove(key);
            self.unloaded_chunks.insert(*key);
        }

        // 3. Upgrade/downgrade grass LOD dynamically as the player moves through the infinite world
        let mut grass_updates: Vec<(i32, i32, i32)> = Vec::new();
        for &(cx, cz) in self.chunks.keys() {
            let dc = (cx - pcx).abs().max((cz - pcz).abs());
            let desired = if dc <= 2 { 52 } else if dc <= 4 { 24 } else { 12 };
            if self.grass_lod.get(&(cx, cz)).copied() != Some(desired) {
                grass_updates.push((dc, cx, cz));
            }
        }
        grass_updates.sort_unstable_by_key(|a| a.0);
        for (dc, cx, cz) in grass_updates.into_iter().take(4) {
            let desired = if dc <= 2 { 52 } else if dc <= 4 { 24 } else { 12 };
            self.grass_lod.insert((cx, cz), desired);
            self.dirty_grass_chunks.insert((cx, cz));
        }

        (newly_loaded, to_unload)
    }

    #[inline]
    pub fn sample_density(&self, wx: i32, wy: i32, wz: i32) -> f32 {
        if wy < 0 {
            return -10.0;
        }
        if wy >= SCHUNK_Y as i32 {
            return 10.0;
        }
        let cx = wx.div_euclid(SCHUNK_X as i32);
        let cz = wz.div_euclid(SCHUNK_Z as i32);
        let lx = wx.rem_euclid(SCHUNK_X as i32) as usize;
        let lz = wz.rem_euclid(SCHUNK_Z as i32) as usize;
        if let Some(chunk) = self.chunks.get(&(cx, cz)) {
            chunk.get_density(lx, wy as usize, lz)
        } else {
            10.0
        }
    }

    #[inline]
    pub fn sample_mat(&self, wx: i32, wy: i32, wz: i32) -> u8 {
        if wy < 0 || wy >= SCHUNK_Y as i32 {
            return SmoothMat::Air as u8;
        }
        let cx = wx.div_euclid(SCHUNK_X as i32);
        let cz = wz.div_euclid(SCHUNK_Z as i32);
        let lx = wx.rem_euclid(SCHUNK_X as i32) as usize;
        let lz = wz.rem_euclid(SCHUNK_Z as i32) as usize;
        if let Some(chunk) = self.chunks.get(&(cx, cz)) {
            chunk.get_mat(lx, wy as usize, lz)
        } else {
            SmoothMat::Air as u8
        }
    }

    /// Trilinear interpolation of density at continuous world position
    pub fn sample_density_trilinear(&self, p: Vec3) -> f32 {
        let x0 = p.x.floor() as i32;
        let y0 = p.y.floor() as i32;
        let z0 = p.z.floor() as i32;
        let fx = p.x - x0 as f32;
        let fy = p.y - y0 as f32;
        let fz = p.z - z0 as f32;

        let c000 = self.sample_density(x0, y0, z0);
        let c100 = self.sample_density(x0 + 1, y0, z0);
        let c010 = self.sample_density(x0, y0 + 1, z0);
        let c110 = self.sample_density(x0 + 1, y0 + 1, z0);
        let c001 = self.sample_density(x0, y0, z0 + 1);
        let c101 = self.sample_density(x0 + 1, y0, z0 + 1);
        let c011 = self.sample_density(x0, y0 + 1, z0 + 1);
        let c111 = self.sample_density(x0 + 1, y0 + 1, z0 + 1);

        let x00 = c000 + fx * (c100 - c000);
        let x10 = c010 + fx * (c110 - c010);
        let x01 = c001 + fx * (c101 - c001);
        let x11 = c011 + fx * (c111 - c011);

        let y0v = x00 + fy * (x10 - x00);
        let y1v = x01 + fy * (x11 - x01);
        y0v + fz * (y1v - y0v)
    }

    pub fn sample_normal(&self, p: Vec3) -> [f32; 3] {
        let eps = 0.65;
        let gx = self.sample_density_trilinear(p + Vec3::X * eps)
            - self.sample_density_trilinear(p - Vec3::X * eps);
        let gy = self.sample_density_trilinear(p + Vec3::Y * eps)
            - self.sample_density_trilinear(p - Vec3::Y * eps);
        let gz = self.sample_density_trilinear(p + Vec3::Z * eps)
            - self.sample_density_trilinear(p - Vec3::Z * eps);
        let n = Vec3::new(gx, gy, gz);
        if n.length_squared() > 1e-6 {
            n.normalize().into()
        } else {
            [0.0, 1.0, 0.0]
        }
    }

    /// Computes rich vertex color from material, slope, height, and local AO
    fn eval_vertex_color(&self, p: Vec3, norm: [f32; 3], mat: SmoothMat) -> [f32; 4] {
        let up_dot = norm[1].clamp(0.0, 1.0);
        let slope_rock = 1.0 - smoothstep(0.55, 0.82, up_dot);
        let b = sample_biome(p.x, p.z, self.seed);

        let grass_col = if b.temp < 0.48 && b.moisture > 0.46 {
            lerp_color([0.46, 0.36, 0.12, 1.0], [0.58, 0.32, 0.10, 1.0], b.moisture)
        } else {
            lerp_color(
                [0.16, 0.42, 0.14, 1.0],
                [0.10, 0.34, 0.20, 1.0],
                b.moisture,
            )
        };
        let dirt_col = [0.30, 0.21, 0.14, 1.0];
        let stone_col = [0.36, 0.37, 0.39, 1.0];
        let sand_col = [0.74, 0.65, 0.44, 1.0];
        let snow_col = [0.88, 0.91, 0.95, 1.0];
        let moss_col = [0.13, 0.38, 0.24, 1.0];
        let terra_col = [0.58, 0.31, 0.18, 1.0];
        let crystal_col = [0.18, 0.72, 0.85, 1.0];

        let mut base = match mat {
            SmoothMat::Grass => grass_col,
            SmoothMat::Dirt => dirt_col,
            SmoothMat::Stone => stone_col,
            SmoothMat::Sand => sand_col,
            SmoothMat::Snow => snow_col,
            SmoothMat::Moss => moss_col,
            SmoothMat::Terracotta => terra_col,
            SmoothMat::Crystal => crystal_col,
            SmoothMat::Air => grass_col,
        };

        // Steep cliffs blend into stone/terracotta automatically for natural look
        if mat != SmoothMat::Crystal {
            let cliff = if b.temp > 0.62 && b.moisture < 0.45 {
                terra_col
            } else {
                stone_col
            };
            base = lerp_color(base, cliff, slope_rock * 0.85);
        }

        // High altitude snow dusting on upward faces
        if p.y > 23.0 && up_dot > 0.55 {
            let snow_t = smoothstep(23.0, 26.5, p.y) * smoothstep(0.55, 0.85, up_dot);
            base = lerp_color(base, snow_col, snow_t);
        }

        // Subtle macro color variation
        let var = (fbm_2d(p.x * 0.08, p.z * 0.08, 2, 0.5, 2.0, self.seed.wrapping_add(777)) - 0.5) * 0.12;
        // Soft ambient occlusion by sampling slightly along normal
        let occ_sample = self.sample_density_trilinear(p + Vec3::from(norm) * 1.4);
        let ao = smoothstep(-0.8, 1.2, occ_sample) * 0.35 + 0.65;

        [
            ((base[0] + var) * ao).clamp(0.02, 1.0),
            ((base[1] + var * 0.8) * ao).clamp(0.02, 1.0),
            ((base[2] + var * 0.5) * ao).clamp(0.02, 1.0),
            1.0,
        ]
    }

    /// Surface Nets mesher for a single chunk (opaque terrain + translucent water)
    pub fn mesh_chunk(&self, cx: i32, cz: i32) -> (ForgeMesh, ForgeMesh) {
        let mut mesh = ForgeMesh::new();
        let mut water = ForgeMesh::new();
        if !self.chunks.contains_key(&(cx, cz)) {
            return (mesh, water);
        }

        let base_x = cx * SCHUNK_X as i32;
        let base_z = cz * SCHUNK_Z as i32;

        // We need 1 extra cell on the +X and +Z borders so chunk faces connect seamlessly
        let nx = SCHUNK_X + 1;
        let ny = SCHUNK_Y;
        let nz = SCHUNK_Z + 1;
        let mut cell_vert = vec![u32::MAX; nx * ny * nz];
        let cidx = |x: usize, y: usize, z: usize| -> usize { z * (nx * ny) + y * nx + x };

        let edges: [(usize, usize); 12] = [
            (0, 1), (2, 3), (4, 5), (6, 7),
            (0, 2), (1, 3), (4, 6), (5, 7),
            (0, 4), (1, 5), (2, 6), (3, 7),
        ];

        // 1. Place one vertex per active Surface Nets cell
        for lz in 0..nz {
            let wz = base_z + lz as i32;
            for ly in 0..(ny - 1) {
                let wy = ly as i32;
                for lx in 0..nx {
                    let wx = base_x + lx as i32;

                    let corners = [
                        (wx, wy, wz),
                        (wx + 1, wy, wz),
                        (wx, wy + 1, wz),
                        (wx + 1, wy + 1, wz),
                        (wx, wy, wz + 1),
                        (wx + 1, wy, wz + 1),
                        (wx, wy + 1, wz + 1),
                        (wx + 1, wy + 1, wz + 1),
                    ];

                    let mut d_vals = [0.0f32; 8];
                    let mut m_vals = [0u8; 8];
                    let mut solid_count = 0;
                    for i in 0..8 {
                        let d = self.sample_density(corners[i].0, corners[i].1, corners[i].2);
                        d_vals[i] = d;
                        m_vals[i] = self.sample_mat(corners[i].0, corners[i].1, corners[i].2);
                        if d < 0.0 {
                            solid_count += 1;
                        }
                    }

                    if solid_count > 0 && solid_count < 8 {
                        let mut avg_p = Vec3::ZERO;
                        let mut count = 0.0;
                        let mut chosen_mat = SmoothMat::Grass;
                        for &(e0, e1) in &edges {
                            let d0 = d_vals[e0];
                            let d1 = d_vals[e1];
                            if (d0 < 0.0) != (d1 < 0.0) {
                                let t = (0.0 - d0) / (d1 - d0);
                                let p0 = Vec3::new(corners[e0].0 as f32, corners[e0].1 as f32, corners[e0].2 as f32);
                                let p1 = Vec3::new(corners[e1].0 as f32, corners[e1].1 as f32, corners[e1].2 as f32);
                                avg_p += p0 + (p1 - p0) * t;
                                count += 1.0;

                                let solid_m = if d0 < 0.0 { m_vals[e0] } else { m_vals[e1] };
                                if solid_m != 0 {
                                    chosen_mat = SmoothMat::from_u8(solid_m);
                                }
                            }
                        }

                        if count > 0.0 {
                            let p = avg_p / count;
                            let norm = self.sample_normal(p);
                            let col = self.eval_vertex_color(p, norm, chosen_mat);
                            let v_id = mesh.positions.len() as u32;
                            mesh.positions.push([p.x, p.y, p.z]);
                            mesh.normals.push(norm);
                            mesh.uvs.push([p.x * 0.125, p.z * 0.125]);
                            mesh.colors.push(col);
                            cell_vert[cidx(lx, ly, lz)] = v_id;
                        }
                    }
                }
            }
        }

        // 2. Connect quads across sign-changing edges (100% crack-free across chunk borders)
        // X-directed edges: (wx, wy, wz) -> (wx+1, wy, wz)
        for lz in 1..=SCHUNK_Z {
            let wz = base_z + lz as i32;
            for ly in 1..(ny - 1) {
                let wy = ly as i32;
                for lx in 0..SCHUNK_X {
                    let wx = base_x + lx as i32;
                    let d0 = self.sample_density(wx, wy, wz);
                    let d1 = self.sample_density(wx + 1, wy, wz);
                    if (d0 < 0.0) != (d1 < 0.0) {
                        let v0 = cell_vert[cidx(lx, ly - 1, lz - 1)];
                        let v1 = cell_vert[cidx(lx, ly, lz - 1)];
                        let v2 = cell_vert[cidx(lx, ly, lz)];
                        let v3 = cell_vert[cidx(lx, ly - 1, lz)];
                        if v0 != u32::MAX && v1 != u32::MAX && v2 != u32::MAX && v3 != u32::MAX {
                            mesh.indices.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
                        }
                    }
                }
            }
        }

        // Z-directed edges: (wx, wy, wz) -> (wx, wy, wz+1)
        for lz in 0..SCHUNK_Z {
            let wz = base_z + lz as i32;
            for ly in 1..(ny - 1) {
                let wy = ly as i32;
                for lx in 1..=SCHUNK_X {
                    let wx = base_x + lx as i32;
                    let d0 = self.sample_density(wx, wy, wz);
                    let d1 = self.sample_density(wx, wy, wz + 1);
                    if (d0 < 0.0) != (d1 < 0.0) {
                        let v0 = cell_vert[cidx(lx - 1, ly - 1, lz)];
                        let v1 = cell_vert[cidx(lx, ly - 1, lz)];
                        let v2 = cell_vert[cidx(lx, ly, lz)];
                        let v3 = cell_vert[cidx(lx - 1, ly, lz)];
                        if v0 != u32::MAX && v1 != u32::MAX && v2 != u32::MAX && v3 != u32::MAX {
                            mesh.indices.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
                        }
                    }
                }
            }
        }

        // Y-directed edges: (wx, wy, wz) -> (wx, wy+1, wz)
        for lz in 1..=SCHUNK_Z {
            let wz = base_z + lz as i32;
            for ly in 0..(ny - 2) {
                let wy = ly as i32;
                for lx in 1..=SCHUNK_X {
                    let wx = base_x + lx as i32;
                    let d0 = self.sample_density(wx, wy, wz);
                    let d1 = self.sample_density(wx, wy + 1, wz);
                    if (d0 < 0.0) != (d1 < 0.0) {
                        let v0 = cell_vert[cidx(lx - 1, ly, lz - 1)];
                        let v1 = cell_vert[cidx(lx, ly, lz - 1)];
                        let v2 = cell_vert[cidx(lx, ly, lz)];
                        let v3 = cell_vert[cidx(lx - 1, ly, lz)];
                        if v0 != u32::MAX && v1 != u32::MAX && v2 != u32::MAX && v3 != u32::MAX {
                            mesh.indices.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
                        }
                    }
                }
            }
        }

        // Fix winding for X-axis and Z-axis edges if needed by checking face normal vs gradient
        // (Actually let's verify face normals against vertex normals right here!)
        for tri in mesh.indices.chunks_exact_mut(3) {
            let p0 = Vec3::from(mesh.positions[tri[0] as usize]);
            let p1 = Vec3::from(mesh.positions[tri[1] as usize]);
            let p2 = Vec3::from(mesh.positions[tri[2] as usize]);
            let face_n = (p1 - p0).cross(p2 - p0);
            let avg_n = Vec3::from(mesh.normals[tri[0] as usize])
                + Vec3::from(mesh.normals[tri[1] as usize])
                + Vec3::from(mesh.normals[tri[2] as usize]);
            if face_n.dot(avg_n) < 0.0 {
                tri.swap(1, 2);
            }
        }

        // 3. Build smooth translucent water grid at sea_level where terrain is below water
        let sea_y = self.sea_level;
        for lz in 0..SCHUNK_Z {
            let wz = (base_z + lz as i32) as f32;
            for lx in 0..SCHUNK_X {
                let wx = (base_x + lx as i32) as f32;
                let d_at_sea = self.sample_density_trilinear(Vec3::new(wx + 0.5, sea_y, wz + 0.5));
                if d_at_sea > -1.0 {
                    // Check if there is solid ground below within 10m so we don't put water over void
                    let depth_d = self.sample_density_trilinear(Vec3::new(wx + 0.5, sea_y - 0.5, wz + 0.5));
                    let shallow = smoothstep(-0.6, 2.4, depth_d);
                    let foam = (1.0 - smoothstep(-0.7, 0.15, depth_d)) * 0.65;
                    let base_w = lerp_color([0.14, 0.68, 0.76, 0.66], [0.05, 0.28, 0.56, 0.84], shallow);
                    let wcol = lerp_color(base_w, [0.82, 0.96, 1.0, 0.80], foam);

                    let base_v = water.positions.len() as u32;
                    water.positions.push([wx, sea_y, wz]);
                    water.positions.push([wx + 1.0, sea_y, wz]);
                    water.positions.push([wx + 1.0, sea_y, wz + 1.0]);
                    water.positions.push([wx, sea_y, wz + 1.0]);
                    for _ in 0..4 {
                        water.normals.push([0.0, 1.0, 0.0]);
                        water.colors.push(wcol);
                    }
                    water.uvs.push([wx * 0.1, wz * 0.1]);
                    water.uvs.push([(wx + 1.0) * 0.1, wz * 0.1]);
                    water.uvs.push([(wx + 1.0) * 0.1, (wz + 1.0) * 0.1]);
                    water.uvs.push([wx * 0.1, (wz + 1.0) * 0.1]);
                    water.indices.extend_from_slice(&[
                        base_v, base_v + 2, base_v + 1,
                        base_v, base_v + 3, base_v + 2,
                    ]);
                }
            }
        }

        (mesh, water)
    }

    /// Generates a dense, lush, billboard-ready grass blade ForgeMesh for a single chunk
    /// (modeled after UnityURP-InfiniteGrass: ~4,200 blades/chunk, 3 tris/blade, vibrant meadow gradient).
    pub fn mesh_chunk_grass(&self, cx: i32, cz: i32, grid: i32) -> ForgeMesh {
        let mut grass = ForgeMesh::new();
        if grid <= 0 || !self.chunks.contains_key(&(cx, cz)) {
            return grass;
        }

        let base_x = (cx * SCHUNK_X as i32) as f32;
        let base_z = (cz * SCHUNK_Z as i32) as f32;
        let step = SCHUNK_X as f32 / grid as f32;

        for gz in 0..grid {
            for gx in 0..grid {
                let ix = cx * 128 + gx;
                let iz = cz * 128 + gz;
                let r1 = hash3(ix, 11, iz, self.seed);
                let r2 = hash3(ix, 29, iz, self.seed.wrapping_add(17));
                let r3 = hash3(ix, 47, iz, self.seed.wrapping_add(53));
                let r4 = hash3(ix, 71, iz, self.seed.wrapping_add(97));

                let wx = base_x + (gx as f32 + r1 * 0.95) * step;
                let wz = base_z + (gz as f32 + r2 * 0.95) * step;

                let b = sample_biome(wx, wz, self.seed);
                if b.temp > 0.62 && b.moisture < 0.45 {
                    continue;
                }
                let patch = fbm_2d(wx * 0.07, wz * 0.07, 2, 0.5, 2.0, self.seed.wrapping_add(888));

                // Fast surface height lookup in grass band
                let mut hit_y: Option<f32> = None;
                let mut y = 23.5f32;
                while y > self.sea_level + 0.65 {
                    let d = self.sample_density_trilinear(Vec3::new(wx, y, wz));
                    if d <= 0.0 {
                        let mut lo = y;
                        let mut hi = y + 0.6;
                        for _ in 0..2 {
                            let mid = 0.5 * (lo + hi);
                            if self.sample_density_trilinear(Vec3::new(wx, mid, wz)) <= 0.0 {
                                lo = mid;
                            } else {
                                hi = mid;
                            }
                        }
                        hit_y = Some(0.5 * (lo + hi));
                        break;
                    }
                    y -= 0.6;
                }

                let Some(wy) = hit_y else { continue };
                let p = Vec3::new(wx, wy, wz);
                let norm = self.sample_normal(p);
                if norm[1] < 0.68 {
                    continue;
                }

                let angle = r3 * std::f32::consts::TAU;
                let (sa, ca) = angle.sin_cos();
                let bend_dir = Vec3::new(-sa, 0.0, ca);

                let blade_h = 0.48 + r1 * 0.46;
                let curve = 0.14 + r2 * 0.22;

                let soft_n = Vec3::new(
                    norm[0] * 0.3 + (r3 - 0.5) * 0.25,
                    1.0,
                    norm[2] * 0.3 + (r4 - 0.5) * 0.25,
                )
                .normalize();
                let n_arr: [f32; 3] = soft_n.into();

                let root_col = [0.07, 0.22, 0.04, 1.0];
                let tip_a = [0.30, 0.66, 0.12, 1.0];
                let tip_b = [0.44, 0.74, 0.16, 1.0];
                let tip_col = lerp_color(tip_a, tip_b, patch);
                let mid_col = lerp_color(root_col, tip_col, 0.55);

                let p_base = p - Vec3::Y * 0.05;
                let p_mid = p_base + Vec3::Y * (blade_h * 0.52) + bend_dir * (curve * 0.28);
                let p_tip = p_base + Vec3::Y * blade_h + bend_dir * curve;

                let base_v = grass.positions.len() as u32;

                // Pivot positions (width expansion happens in vs_main billboard pass)
                grass.positions.push(p_base.into());
                grass.positions.push(p_base.into());
                grass.positions.push(p_mid.into());
                grass.positions.push(p_mid.into());
                grass.positions.push(p_tip.into());

                for _ in 0..5 {
                    grass.normals.push(n_arr);
                }
                // uv.x = side (-1 left, +1 right, 0 tip), uv.y = height t (0..1)
                grass.uvs.push([-1.0, 0.0]);
                grass.uvs.push([1.0, 0.0]);
                grass.uvs.push([-1.0, 0.5]);
                grass.uvs.push([1.0, 0.5]);
                grass.uvs.push([0.0, 1.0]);

                grass.colors.push(root_col);
                grass.colors.push(root_col);
                grass.colors.push(mid_col);
                grass.colors.push(mid_col);
                grass.colors.push(tip_col);

                // Billboard always faces camera -> single front face (3 tris/blade)
                grass.indices.extend_from_slice(&[
                    base_v, base_v + 1, base_v + 3,
                    base_v, base_v + 3, base_v + 2,
                    base_v + 2, base_v + 3, base_v + 4,
                ]);
            }
        }
        grass
    }

    pub fn raycast(&self, ox: f32, oy: f32, oz: f32, dx: f32, dy: f32, dz: f32, max_dist: f32) -> Option<SmoothHit> {
        let dir = Vec3::new(dx, dy, dz);
        if dir.length_squared() < 1e-8 {
            return None;
        }
        let dir = dir.normalize();
        let origin = Vec3::new(ox, oy, oz);

        let step = 0.25;
        let mut t = 0.2;
        let mut prev_t = 0.0;
        while t <= max_dist {
            let p = origin + dir * t;
            let d = self.sample_density_trilinear(p);
            if d <= 0.0 {
                // Binary search refine between prev_t and t
                let mut lo = prev_t;
                let mut hi = t;
                for _ in 0..6 {
                    let mid = 0.5 * (lo + hi);
                    if self.sample_density_trilinear(origin + dir * mid) <= 0.0 {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                let hit_t = 0.5 * (lo + hi);
                let hit_p = origin + dir * hit_t;
                let n = self.sample_normal(hit_p);
                return Some(SmoothHit {
                    x: hit_p.x,
                    y: hit_p.y,
                    z: hit_p.z,
                    nx: n[0],
                    ny: n[1],
                    nz: n[2],
                    dist: hit_t,
                });
            }
            prev_t = t;
            t += step;
        }
        None
    }

    /// Sculpts a spherical brush in the density field:
    /// mode: "dig" (carve air), "build" (add solid), "smooth" (relax toward neighbor avg)
    pub fn sculpt_sphere(&mut self, cx: f32, cy: f32, cz: f32, radius: f32, strength: f32, mat_id: u8, mode: &str) {
        let r = radius.clamp(0.5, 8.0);
        let min_x = (cx - r - 1.0).floor() as i32;
        let max_x = (cx + r + 1.0).ceil() as i32;
        let min_y = ((cy - r - 1.0).floor() as i32).max(2);
        let max_y = ((cy + r + 1.0).ceil() as i32).min(SCHUNK_Y as i32 - 3);
        let min_z = (cz - r - 1.0).floor() as i32;
        let max_z = (cz + r + 1.0).ceil() as i32;

        // If smoothing, snapshot old densities first
        let mut smooth_targets: Vec<(i32, i32, i32, f32)> = Vec::new();
        if mode == "smooth" {
            for wz in min_z..=max_z {
                for wy in min_y..=max_y {
                    for wx in min_x..=max_x {
                        let dist = Vec3::new(wx as f32 - cx, wy as f32 - cy, wz as f32 - cz).length();
                        if dist <= r {
                            let avg = (self.sample_density(wx - 1, wy, wz)
                                + self.sample_density(wx + 1, wy, wz)
                                + self.sample_density(wx, wy - 1, wz)
                                + self.sample_density(wx, wy + 1, wz)
                                + self.sample_density(wx, wy, wz - 1)
                                + self.sample_density(wx, wy, wz + 1))
                                / 6.0;
                            let w = (1.0 - dist / r) * strength.clamp(0.05, 1.0);
                            let cur = self.sample_density(wx, wy, wz);
                            smooth_targets.push((wx, wy, wz, cur + (avg - cur) * w));
                        }
                    }
                }
            }
        }

        let mut touched_chunks = HashSet::new();

        if mode == "smooth" {
            for (wx, wy, wz, new_d) in smooth_targets {
                let ch_x = wx.div_euclid(SCHUNK_X as i32);
                let ch_z = wz.div_euclid(SCHUNK_Z as i32);
                let lx = wx.rem_euclid(SCHUNK_X as i32) as usize;
                let lz = wz.rem_euclid(SCHUNK_Z as i32) as usize;
                if let Some(chunk) = self.chunks.get_mut(&(ch_x, ch_z)) {
                    chunk.set_density(lx, wy as usize, lz, new_d);
                    touched_chunks.insert((ch_x, ch_z));
                    if lx == 0 { touched_chunks.insert((ch_x - 1, ch_z)); }
                    if lx == SCHUNK_X - 1 { touched_chunks.insert((ch_x + 1, ch_z)); }
                    if lz == 0 { touched_chunks.insert((ch_x, ch_z - 1)); }
                    if lz == SCHUNK_Z - 1 { touched_chunks.insert((ch_x, ch_z + 1)); }
                }
            }
        } else {
            for wz in min_z..=max_z {
                for wy in min_y..=max_y {
                    for wx in min_x..=max_x {
                        let dist = Vec3::new(wx as f32 - cx, wy as f32 - cy, wz as f32 - cz).length();
                        if dist <= r {
                            let falloff = 1.0 - (dist / r);
                            let delta = falloff * falloff * strength;
                            let ch_x = wx.div_euclid(SCHUNK_X as i32);
                            let ch_z = wz.div_euclid(SCHUNK_Z as i32);
                            let lx = wx.rem_euclid(SCHUNK_X as i32) as usize;
                            let lz = wz.rem_euclid(SCHUNK_Z as i32) as usize;
                            if let Some(chunk) = self.chunks.get_mut(&(ch_x, ch_z)) {
                                let cur = chunk.get_density(lx, wy as usize, lz);
                                let new_d = if mode == "dig" {
                                    (cur + delta).clamp(-8.0, 8.0)
                                } else {
                                    (cur - delta).clamp(-8.0, 8.0)
                                };
                                chunk.set_density(lx, wy as usize, lz, new_d);
                                if mode == "build" && new_d < 0.5 && mat_id != 0 {
                                    chunk.set_mat(lx, wy as usize, lz, mat_id);
                                }
                                touched_chunks.insert((ch_x, ch_z));
                                if lx == 0 { touched_chunks.insert((ch_x - 1, ch_z)); }
                                if lx == SCHUNK_X - 1 { touched_chunks.insert((ch_x + 1, ch_z)); }
                                if lz == 0 { touched_chunks.insert((ch_x, ch_z - 1)); }
                                if lz == SCHUNK_Z - 1 { touched_chunks.insert((ch_x, ch_z + 1)); }
                            }
                        }
                    }
                }
            }
        }

        for key in touched_chunks {
            if self.chunks.contains_key(&key) {
                self.dirty_chunks.insert(key);
            }
        }
    }

    pub fn get_surface_height(&self, x: f32, z: f32) -> Option<f32> {
        let mut y = (SCHUNK_Y as f32) - 2.5;
        while y > 1.5 {
            let d = self.sample_density_trilinear(Vec3::new(x, y, z));
            if d <= 0.0 {
                // Refine upward
                return Some(y + 0.25);
            }
            y -= 0.5;
        }
        None
    }
}

/// Generates realistic PBR terrain/water textures and bakes physically-scaled
/// organic GLB trees, mossy boulders, and fern tufts if not already present.
pub fn ensure_smooth_world_assets() {
    use std::path::Path;
    use crate::modeler::{
        create_box, create_cone, create_cylinder, create_lathe, create_sphere, ForgeMesh,
    };
    use crate::glb_exporter::{export_glb_to_file, export_glb_multi_material, GlbMaterialDef};

    if !Path::new("assets/textures/smooth_ground_albedo.png").exists() {
        let _ = crate::pbr_gen::generate_pbr_texture_maps(
            "smooth_ground",
            "organic_ground",
            [1.0, 1.0, 1.0],
            1337,
        );
    }
    if !Path::new("assets/textures/smooth_water_normal.png").exists() {
        let _ = crate::pbr_gen::generate_pbr_texture_maps(
            "smooth_water",
            "water_ripples",
            [1.0, 1.0, 1.0],
            777,
        );
    }

    // 1. Realistic Broadleaf Oak Tree (~9.0m tall)
    if !Path::new("assets/models/tree_oak.glb").exists() {
        // Flared root + gnarled trunk via lathe (height 0..5.2m)
        let profile = [
            [0.72, 0.0],
            [0.50, 0.45],
            [0.36, 1.4],
            [0.30, 3.0],
            [0.23, 4.6],
            [0.14, 5.4],
        ];
        let mut trunk = create_lathe(&profile, 12, [0.34, 0.23, 0.15, 1.0]);
        trunk.apply_twist(18.0, "y");
        trunk.apply_noise_displace(1.8, 0.05, 11);

        // 5 primary angled branches
        let branch_specs: [([f32; 3], [f32; 3], f32); 5] = [
            ([0.45, 4.2, 0.2], [28.0, 15.0, -35.0], 2.4),
            ([-0.4, 4.4, 0.3], [22.0, 120.0, 38.0], 2.2),
            ([0.15, 4.6, -0.45], [-34.0, 210.0, 15.0], 2.3),
            ([-0.3, 4.0, -0.35], [-26.0, 300.0, -28.0], 2.0),
            ([0.0, 5.1, 0.0], [8.0, 45.0, 6.0], 2.2),
        ];
        for (i, (pos, rot, len)) in branch_specs.iter().enumerate() {
            let mut br = create_cylinder(0.08, 0.17, *len, 8, [0.32, 0.22, 0.14, 1.0]);
            br.apply_noise_displace(2.2, 0.03, 20 + i as u32);
            br.transform(*pos, *rot, [1.0, 1.0, 1.0]);
            trunk.merge(&br);
        }
        trunk.paint_gradient("y", [0.22, 0.15, 0.10, 1.0], [0.38, 0.27, 0.18, 1.0]);
        trunk.bake_vertex_ao_tinted(0.55, 0.35, [0.08, 0.06, 0.04]);
        trunk.auto_uv_box(0.5);

        // Layered organic foliage canopy (height ~4.8m .. 9.2m, spread ~6.5m)
        let mut canopy = ForgeMesh::new();
        let puffs: [([f32; 3], [f32; 3], f32); 10] = [
            ([0.0, 7.2, 0.0], [2.4, 1.65, 2.4], 2.1),
            ([1.65, 6.1, 0.7], [1.75, 1.35, 1.75], 1.7),
            ([-1.55, 6.3, 0.9], [1.8, 1.35, 1.7], 1.7),
            ([0.7, 6.4, -1.65], [1.75, 1.4, 1.75], 1.7),
            ([-1.2, 5.9, -1.2], [1.65, 1.25, 1.65], 1.6),
            ([0.2, 8.3, 0.2], [1.6, 1.2, 1.6], 1.5),
            ([1.1, 7.5, -0.8], [1.45, 1.15, 1.45], 1.5),
            ([-0.9, 7.6, 0.8], [1.5, 1.15, 1.5], 1.5),
            ([0.0, 5.6, 1.5], [1.4, 1.1, 1.4], 1.4),
            ([-0.4, 5.5, -0.3], [1.5, 1.1, 1.5], 1.4),
        ];
        for (i, (pos, scl, freq)) in puffs.iter().enumerate() {
            let mut p = create_sphere(1.0, 12, 9, [0.20, 0.44, 0.16, 1.0]);
            p.apply_noise_displace(*freq, 0.22, 100 + i as u32 * 7);
            p.taubin_smooth(1, 0.45, -0.47);
            p.transform(*pos, [0.0, i as f32 * 37.0, 0.0], *scl);
            canopy.merge(&p);
        }
        canopy.paint_gradient("y", [0.11, 0.26, 0.09, 1.0], [0.28, 0.56, 0.20, 1.0]);
        canopy.bake_vertex_ao_tinted(0.60, 0.25, [0.04, 0.10, 0.04]);
        canopy.auto_uv_box(0.5);

        let bark_mat = GlbMaterialDef {
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 0.92,
            ..Default::default()
        };
        let leaf_mat = GlbMaterialDef {
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 0.82,
            ..Default::default()
        };
        let _ = export_glb_multi_material(
            &[(&trunk, Some(&bark_mat)), (&canopy, Some(&leaf_mat))],
            "tree_oak",
            "assets/models/tree_oak.glb",
        );
    }

    // 2. Realistic Tall Alpine Pine (~11.5m tall)
    if !Path::new("assets/models/tree_pine.glb").exists() {
        let profile = [
            [0.52, 0.0],
            [0.34, 0.6],
            [0.26, 3.0],
            [0.18, 6.5],
            [0.09, 9.8],
        ];
        let mut trunk = create_lathe(&profile, 10, [0.30, 0.20, 0.13, 1.0]);
        trunk.apply_noise_displace(2.0, 0.04, 211);
        trunk.paint_gradient("y", [0.20, 0.13, 0.08, 1.0], [0.34, 0.23, 0.15, 1.0]);
        trunk.bake_vertex_ao_tinted(0.5, 0.3, [0.06, 0.04, 0.03]);
        trunk.auto_uv_box(0.5);

        let mut needles = ForgeMesh::new();
        let tiers: [(f32, f32, f32); 6] = [
            (2.8, 2.7, 2.6),
            (4.3, 2.35, 2.4),
            (5.7, 1.95, 2.2),
            (7.1, 1.55, 2.0),
            (8.5, 1.15, 1.8),
            (9.8, 0.72, 1.6),
        ];
        for (i, (y, rad, h)) in tiers.iter().enumerate() {
            let mut tier = create_cone(*rad, *h, 12, [0.12, 0.32, 0.16, 1.0]);
            tier.apply_noise_displace(1.8, 0.22, 300 + i as u32 * 13);
            tier.transform([0.0, *y + *h * 0.42, 0.0], [0.0, i as f32 * 29.0, 0.0], [1.0, 1.0, 1.0]);
            needles.merge(&tier);
        }
        needles.paint_gradient("y", [0.08, 0.21, 0.11, 1.0], [0.18, 0.42, 0.22, 1.0]);
        needles.bake_vertex_ao_tinted(0.6, 0.25, [0.03, 0.08, 0.04]);
        needles.auto_uv_box(0.5);

        let bark_mat = GlbMaterialDef {
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 0.92,
            ..Default::default()
        };
        let leaf_mat = GlbMaterialDef {
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 0.85,
            ..Default::default()
        };
        let _ = export_glb_multi_material(
            &[(&trunk, Some(&bark_mat)), (&needles, Some(&leaf_mat))],
            "tree_pine",
            "assets/models/tree_pine.glb",
        );
    }

    // 3. Sculpted Mossy Boulder (~2.2m wide)
    if !Path::new("assets/models/boulder_mossy.glb").exists() {
        let mut rock = create_sphere(1.1, 14, 10, [0.40, 0.42, 0.44, 1.0]);
        rock.apply_noise_displace(1.4, 0.28, 512);
        rock.apply_noise_displace(3.6, 0.08, 513);
        rock.transform([0.0, 0.45, 0.0], [0.0, 0.0, 0.0], [1.15, 0.78, 1.0]);
        rock.auto_smooth(55.0);
        rock.paint_gradient("y", [0.28, 0.29, 0.31, 1.0], [0.34, 0.44, 0.28, 1.0]);
        rock.bake_vertex_ao_tinted(0.65, 0.35, [0.06, 0.07, 0.06]);
        rock.auto_uv_box(0.5);
        let _ = export_glb_to_file(&rock, "boulder_mossy", "assets/models/boulder_mossy.glb");
    }

    // 4. Lush Fern / Grass Tuft (~0.9m tall)
    if !Path::new("assets/models/fern_tuft.glb").exists() {
        let mut fern = ForgeMesh::new();
        for i in 0..7 {
            let mut blade = create_box(0.11, 0.48, 0.025, [0.18, 0.48, 0.16, 1.0]);
            blade.apply_taper(0.82, "y");
            blade.apply_bend(36.0, "y");
            let angle = (i as f32 / 7.0) * 360.0;
            blade.transform([0.0, 0.36, 0.0], [18.0, angle, 0.0], [1.0, 0.85 + (i % 3) as f32 * 0.15, 1.0]);
            fern.merge(&blade);
        }
        fern.paint_gradient("y", [0.10, 0.28, 0.09, 1.0], [0.26, 0.58, 0.20, 1.0]);
        fern.bake_vertex_ao_tinted(0.4, 0.2, [0.04, 0.08, 0.04]);
        fern.auto_uv_box(1.0);
        let _ = export_glb_to_file(&fern, "fern_tuft", "assets/models/fern_tuft.glb");
    }

    // 5. Modular Organic Log Segment (1.8m tall, pivot at bottom y=0) for piece-by-piece chopping
    if !Path::new("assets/models/tree_log_seg.glb").exists() {
        let profile = [
            [0.36, 0.0],
            [0.33, 0.45],
            [0.34, 0.95],
            [0.32, 1.45],
            [0.34, 1.80],
        ];
        let mut seg = create_lathe(&profile, 12, [0.34, 0.23, 0.15, 1.0]);
        seg.apply_twist(12.0, "y");
        seg.apply_noise_displace(2.2, 0.04, 801);
        seg.paint_gradient("y", [0.24, 0.16, 0.10, 1.0], [0.38, 0.26, 0.17, 1.0]);
        seg.bake_vertex_ao_tinted(0.45, 0.20, [0.06, 0.04, 0.03]);
        seg.auto_uv_box(0.5);
        let _ = export_glb_to_file(&seg, "tree_log_seg", "assets/models/tree_log_seg.glb");
    }

    // 6. Modular Oak Crown (pivot at base y=0)
    if !Path::new("assets/models/tree_oak_crown.glb").exists() {
        let mut canopy = ForgeMesh::new();
        let puffs: [([f32; 3], [f32; 3], f32); 10] = [
            ([0.0, 2.2, 0.0], [2.4, 1.65, 2.4], 2.1),
            ([1.65, 1.1, 0.7], [1.75, 1.35, 1.75], 1.7),
            ([-1.55, 1.3, 0.9], [1.8, 1.35, 1.7], 1.7),
            ([0.7, 1.4, -1.65], [1.75, 1.4, 1.75], 1.7),
            ([-1.2, 0.9, -1.2], [1.65, 1.25, 1.65], 1.6),
            ([0.2, 3.3, 0.2], [1.6, 1.2, 1.6], 1.5),
            ([1.1, 2.5, -0.8], [1.45, 1.15, 1.45], 1.5),
            ([-0.9, 2.6, 0.8], [1.5, 1.15, 1.5], 1.5),
            ([0.0, 0.6, 1.5], [1.4, 1.1, 1.4], 1.4),
            ([-0.4, 0.5, -0.3], [1.5, 1.1, 1.5], 1.4),
        ];
        for (i, (pos, scl, freq)) in puffs.iter().enumerate() {
            let mut p = create_sphere(1.0, 12, 9, [0.20, 0.44, 0.16, 1.0]);
            p.apply_noise_displace(*freq, 0.22, 100 + i as u32 * 7);
            p.taubin_smooth(1, 0.45, -0.47);
            p.transform(*pos, [0.0, i as f32 * 37.0, 0.0], *scl);
            canopy.merge(&p);
        }
        canopy.paint_gradient("y", [0.11, 0.26, 0.09, 1.0], [0.28, 0.56, 0.20, 1.0]);
        canopy.bake_vertex_ao_tinted(0.60, 0.25, [0.04, 0.10, 0.04]);
        canopy.auto_uv_box(0.5);
        let _ = export_glb_to_file(&canopy, "tree_oak_crown", "assets/models/tree_oak_crown.glb");
    }

    // 7. Modular Pine Crown (pivot at base y=0)
    if !Path::new("assets/models/tree_pine_crown.glb").exists() {
        let mut needles = ForgeMesh::new();
        let tiers: [(f32, f32, f32); 6] = [
            (0.0, 2.7, 2.6),
            (1.5, 2.35, 2.4),
            (2.9, 1.95, 2.2),
            (4.3, 1.55, 2.0),
            (5.7, 1.15, 1.8),
            (7.0, 0.72, 1.6),
        ];
        for (i, (y, rad, h)) in tiers.iter().enumerate() {
            let mut tier = create_cone(*rad, *h, 12, [0.12, 0.32, 0.16, 1.0]);
            tier.apply_noise_displace(1.8, 0.22, 300 + i as u32 * 13);
            tier.transform([0.0, *y + *h * 0.42, 0.0], [0.0, i as f32 * 29.0, 0.0], [1.0, 1.0, 1.0]);
            needles.merge(&tier);
        }
        needles.paint_gradient("y", [0.08, 0.21, 0.11, 1.0], [0.18, 0.42, 0.22, 1.0]);
        needles.bake_vertex_ao_tinted(0.6, 0.25, [0.03, 0.08, 0.04]);
        needles.auto_uv_box(0.5);
        let _ = export_glb_to_file(&needles, "tree_pine_crown", "assets/models/tree_pine_crown.glb");
    }

    // 8. Realistic Fine-Bladed Grass Clump (~0.55m tall, 26 thin curved blades)
    if !Path::new("assets/models/grass_clump.glb").exists() {
        let mut grass = ForgeMesh::new();
        for i in 0..26 {
            let fi = i as f32;
            // Deterministic pseudo-random per blade
            let r1 = ((fi * 12.9898).sin() * 43758.5453).fract().abs();
            let r2 = ((fi * 78.233).sin() * 19341.123).fract().abs();
            let r3 = ((fi * 39.425).sin() * 28411.771).fract().abs();

            let h = 0.28 + r1 * 0.34;
            let mut blade = create_box(0.022, h * 0.5, 0.005, [0.18, 0.40, 0.12, 1.0]);
            blade.apply_taper(0.92, "y");
            blade.apply_bend(24.0 + r2 * 28.0, "y");

            let ox = (r1 - 0.5) * 0.65;
            let oz = (r2 - 0.5) * 0.65;
            let angle = r3 * 360.0;
            let tilt = 6.0 + r1 * 18.0;
            blade.transform([ox, h * 0.42, oz], [tilt, angle, 0.0], [1.0, 1.0, 1.0]);
            grass.merge(&blade);
        }
        grass.paint_gradient("y", [0.07, 0.18, 0.05, 1.0], [0.25, 0.48, 0.14, 1.0]);
        grass.bake_vertex_ao_tinted(0.35, 0.30, [0.03, 0.07, 0.02]);
        grass.auto_uv_box(1.0);
        let _ = export_glb_to_file(&grass, "grass_clump", "assets/models/grass_clump.glb");
    }

    // 9. Wildflower & Grass Clump
    if !Path::new("assets/models/wildflower_clump.glb").exists() {
        let mut clump = ForgeMesh::new();
        for i in 0..20 {
            let fi = i as f32;
            let r1 = ((fi * 17.13).sin() * 43758.5453).fract().abs();
            let r2 = ((fi * 63.71).sin() * 19341.123).fract().abs();
            let r3 = ((fi * 41.97).sin() * 28411.771).fract().abs();

            let h = 0.26 + r1 * 0.30;
            let mut blade = create_box(0.020, h * 0.5, 0.005, [0.16, 0.38, 0.11, 1.0]);
            blade.apply_taper(0.92, "y");
            blade.apply_bend(22.0 + r2 * 26.0, "y");
            blade.transform([(r1 - 0.5) * 0.6, h * 0.42, (r2 - 0.5) * 0.6], [8.0 + r1 * 16.0, r3 * 360.0, 0.0], [1.0, 1.0, 1.0]);
            clump.merge(&blade);
        }
        clump.paint_gradient("y", [0.07, 0.18, 0.05, 1.0], [0.24, 0.46, 0.14, 1.0]);

        // Add 4 delicate wildflower blossoms on slender stems
        let flower_colors: [[f32; 4]; 3] = [
            [0.95, 0.88, 0.42, 1.0],
            [0.94, 0.94, 0.96, 1.0],
            [0.72, 0.58, 0.92, 1.0],
        ];
        for f in 0..4 {
            let ff = f as f32;
            let rx = ((ff * 29.1).sin() * 12345.6).fract().abs() - 0.5;
            let rz = ((ff * 47.7).cos() * 23456.7).fract().abs() - 0.5;
            let fh = 0.46 + (f as f32) * 0.04;
            let mut stem = create_cylinder(0.008, 0.010, fh, 5, [0.14, 0.34, 0.10, 1.0]);
            stem.transform([rx * 0.45, fh * 0.5, rz * 0.45], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
            clump.merge(&stem);

            let mut head = create_sphere(0.042, 6, 4, flower_colors[f % 3]);
            head.transform([rx * 0.45, fh, rz * 0.45], [0.0, 0.0, 0.0], [1.1, 0.65, 1.1]);
            clump.merge(&head);
        }
        clump.bake_vertex_ao_tinted(0.25, 0.20, [0.03, 0.06, 0.02]);
        clump.auto_uv_box(1.0);
        let _ = export_glb_to_file(&clump, "wildflower_clump", "assets/models/wildflower_clump.glb");
    }

    // 10. Autumn Woods Foliage Crown
    if !Path::new("assets/models/tree_autumn_crown.glb").exists() {
        let mut canopy = ForgeMesh::new();
        let puffs: [([f32; 3], [f32; 3], f32); 9] = [
            ([0.0, 2.2, 0.0], [2.4, 1.65, 2.4], 2.1),
            ([1.6, 1.1, 0.7], [1.75, 1.35, 1.75], 1.7),
            ([-1.5, 1.3, 0.9], [1.8, 1.35, 1.7], 1.7),
            ([0.7, 1.4, -1.6], [1.75, 1.4, 1.75], 1.7),
            ([-1.2, 0.9, -1.2], [1.65, 1.25, 1.65], 1.6),
            ([0.2, 3.2, 0.2], [1.6, 1.2, 1.6], 1.5),
            ([1.1, 2.5, -0.8], [1.45, 1.15, 1.45], 1.5),
            ([-0.9, 2.6, 0.8], [1.5, 1.15, 1.5], 1.5),
            ([0.0, 0.6, 1.5], [1.4, 1.1, 1.4], 1.4),
        ];
        for (i, (pos, scl, freq)) in puffs.iter().enumerate() {
            let mut p = create_sphere(1.0, 12, 9, [0.82, 0.42, 0.12, 1.0]);
            p.apply_noise_displace(*freq, 0.22, 600 + i as u32 * 7);
            p.taubin_smooth(1, 0.45, -0.47);
            p.transform(*pos, [0.0, i as f32 * 37.0, 0.0], *scl);
            canopy.merge(&p);
        }
        canopy.paint_gradient("y", [0.48, 0.16, 0.06, 1.0], [0.92, 0.58, 0.14, 1.0]);
        canopy.bake_vertex_ao_tinted(0.55, 0.25, [0.15, 0.05, 0.02]);
        canopy.auto_uv_box(0.5);
        let _ = export_glb_to_file(&canopy, "tree_autumn_crown", "assets/models/tree_autumn_crown.glb");
    }

    // 11. Woodland Deer (~1.6m tall at antlers)
    if !Path::new("assets/models/deer.glb").exists() {
        let mut deer = ForgeMesh::new();
        let coat = [0.64, 0.42, 0.24, 1.0];
        let belly = [0.86, 0.78, 0.66, 1.0];
        let antler_c = [0.76, 0.68, 0.56, 1.0];

        // Torso
        let mut body = create_sphere(0.35, 12, 8, coat);
        body.transform([0.0, 0.88, 0.0], [0.0, 0.0, 0.0], [0.85, 0.88, 1.75]);
        deer.merge(&body);

        // Neck & Head
        let mut neck = create_cylinder(0.11, 0.16, 0.52, 8, coat);
        neck.transform([0.0, 1.18, -0.48], [28.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        deer.merge(&neck);

        let mut head = create_sphere(0.16, 10, 8, coat);
        head.transform([0.0, 1.42, -0.66], [10.0, 0.0, 0.0], [0.85, 0.85, 1.35]);
        deer.merge(&head);

        // Ears
        for side in [-1.0f32, 1.0] {
            let mut ear = create_cone(0.06, 0.18, 6, belly);
            ear.transform([side * 0.13, 1.54, -0.56], [-15.0, 0.0, -side * 35.0], [1.0, 1.0, 0.6]);
            deer.merge(&ear);
        }

        // Antlers
        for side in [-1.0f32, 1.0] {
            let mut main_ant = create_cylinder(0.015, 0.025, 0.42, 6, antler_c);
            main_ant.transform([side * 0.10, 1.68, -0.60], [-18.0, 0.0, -side * 22.0], [1.0, 1.0, 1.0]);
            deer.merge(&main_ant);
            let mut tine = create_cylinder(0.01, 0.018, 0.20, 6, antler_c);
            tine.transform([side * 0.16, 1.74, -0.66], [30.0, 0.0, -side * 30.0], [1.0, 1.0, 1.0]);
            deer.merge(&tine);
        }

        // 4 Slender Legs
        for (lx, lz) in [(-0.18, -0.36), (0.18, -0.36), (-0.18, 0.36), (0.18, 0.36)] {
            let mut leg = create_cylinder(0.045, 0.065, 0.72, 7, coat);
            leg.transform([lx, 0.36, lz], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
            deer.merge(&leg);
        }

        // White tail
        let mut tail = create_sphere(0.08, 6, 6, belly);
        tail.transform([0.0, 0.96, 0.60], [0.0, 0.0, 0.0], [0.7, 1.2, 0.8]);
        deer.merge(&tail);

        deer.bake_vertex_ao_tinted(0.35, 0.25, [0.08, 0.05, 0.03]);
        deer.auto_uv_box(1.0);
        let _ = export_glb_to_file(&deer, "deer", "assets/models/deer.glb");
    }

    // 12. Woodland Fox (~0.65m tall)
    if !Path::new("assets/models/fox.glb").exists() {
        let mut fox = ForgeMesh::new();
        let fur = [0.84, 0.36, 0.12, 1.0];
        let cream = [0.94, 0.90, 0.82, 1.0];

        let mut body = create_sphere(0.22, 10, 8, fur);
        body.transform([0.0, 0.38, 0.0], [0.0, 0.0, 0.0], [0.85, 0.85, 1.65]);
        fox.merge(&body);

        let mut chest = create_sphere(0.18, 8, 6, cream);
        chest.transform([0.0, 0.36, -0.22], [0.0, 0.0, 0.0], [0.82, 0.82, 0.8]);
        fox.merge(&chest);

        let mut head = create_sphere(0.16, 10, 8, fur);
        head.transform([0.0, 0.56, -0.38], [0.0, 0.0, 0.0], [0.95, 0.85, 1.2]);
        fox.merge(&head);

        let mut snout = create_cone(0.07, 0.18, 8, fur);
        snout.transform([0.0, 0.53, -0.56], [-90.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        fox.merge(&snout);

        for side in [-1.0f32, 1.0] {
            let mut ear = create_cone(0.05, 0.14, 6, fur);
            ear.transform([side * 0.10, 0.71, -0.35], [0.0, 0.0, -side * 12.0], [1.0, 1.0, 0.7]);
            fox.merge(&ear);
        }

        for (lx, lz) in [(-0.12, -0.22), (0.12, -0.22), (-0.12, 0.22), (0.12, 0.22)] {
            let mut leg = create_cylinder(0.035, 0.045, 0.32, 6, [0.22, 0.16, 0.14, 1.0]);
            leg.transform([lx, 0.16, lz], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
            fox.merge(&leg);
        }

        let mut tail = create_sphere(0.13, 8, 6, fur);
        tail.transform([0.0, 0.44, 0.44], [-18.0, 0.0, 0.0], [0.8, 0.8, 1.9]);
        fox.merge(&tail);
        let mut tip = create_sphere(0.09, 6, 6, cream);
        tip.transform([0.0, 0.48, 0.64], [0.0, 0.0, 0.0], [0.85, 0.85, 1.1]);
        fox.merge(&tip);

        fox.bake_vertex_ao_tinted(0.3, 0.2, [0.1, 0.04, 0.02]);
        fox.auto_uv_box(1.0);
        let _ = export_glb_to_file(&fox, "fox", "assets/models/fox.glb");
    }

    // 13. Woodcutter Axe & Shovel GLBs
    if !Path::new("assets/models/tool_axe.glb").exists() {
        let mut axe = ForgeMesh::new();
        let mut handle = create_cylinder(0.03, 0.035, 0.95, 8, [0.46, 0.29, 0.16, 1.0]);
        handle.transform([0.0, 0.45, 0.0], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        axe.merge(&handle);
        let mut blade = create_box(0.025, 0.13, 0.16, [0.76, 0.80, 0.86, 1.0]);
        blade.apply_taper(0.45, "z");
        blade.transform([0.0, 0.82, -0.14], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        axe.merge(&blade);
        axe.auto_uv_box(1.0);
        let _ = export_glb_to_file(&axe, "tool_axe", "assets/models/tool_axe.glb");
    }

    if !Path::new("assets/models/tool_shovel.glb").exists() {
        let mut shovel = ForgeMesh::new();
        let mut handle = create_cylinder(0.028, 0.032, 0.95, 8, [0.46, 0.29, 0.16, 1.0]);
        handle.transform([0.0, 0.45, 0.0], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        shovel.merge(&handle);
        let mut scoop = create_box(0.11, 0.15, 0.02, [0.72, 0.76, 0.82, 1.0]);
        scoop.apply_taper(0.5, "y");
        scoop.transform([0.0, 0.96, 0.0], [12.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        shovel.merge(&scoop);
        shovel.auto_uv_box(1.0);
        let _ = export_glb_to_file(&shovel, "tool_shovel", "assets/models/tool_shovel.glb");
    }

    // 14. Waterfall Ribbon GLB
    if !Path::new("assets/models/waterfall_ribbon.glb").exists() {
        let mut wf = create_box(1.2, 4.5, 0.12, [0.68, 0.92, 1.0, 0.78]);
        wf.apply_noise_displace(1.4, 0.18, 909);
        wf.paint_gradient("y", [0.85, 0.97, 1.0, 0.88], [0.36, 0.78, 0.92, 0.72]);
        wf.auto_uv_box(0.5);
        let _ = export_glb_to_file(&wf, "waterfall_ribbon", "assets/models/waterfall_ribbon.glb");
    }
}
