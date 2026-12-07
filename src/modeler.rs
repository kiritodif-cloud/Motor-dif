use glam::{EulerRot, Mat3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::path::Path;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ForgeMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

impl ForgeMesh {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(v_cap: usize, i_cap: usize) -> Self {
        Self {
            positions: Vec::with_capacity(v_cap),
            normals: Vec::with_capacity(v_cap),
            uvs: Vec::with_capacity(v_cap),
            colors: Vec::with_capacity(v_cap),
            indices: Vec::with_capacity(i_cap),
        }
    }

    pub fn merge(&mut self, other: &ForgeMesh) {
        let base_index = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.uvs.extend_from_slice(&other.uvs);
        self.colors.extend_from_slice(&other.colors);
        for &idx in &other.indices {
            self.indices.push(base_index + idx);
        }
    }

    pub fn set_color(&mut self, color: [f32; 4]) {
        for c in &mut self.colors {
            *c = color;
        }
    }

    pub fn transform(&mut self, translation: [f32; 3], rotation_deg: [f32; 3], scale: [f32; 3]) {
        let rx = rotation_deg[0].to_radians();
        let ry = rotation_deg[1].to_radians();
        let rz = rotation_deg[2].to_radians();
        let rot = Mat3::from_euler(EulerRot::YXZ, ry, rx, rz);
        let trans = Vec3::from(translation);
        let sc = Vec3::from(scale);

        for p in &mut self.positions {
            let v = Vec3::from(*p);
            let scaled = v * sc;
            let rotated = rot * scaled;
            let final_p = rotated + trans;
            *p = [final_p.x, final_p.y, final_p.z];
        }

        for n in &mut self.normals {
            let v = Vec3::from(*n);
            let rot_n = (rot * v).normalize_or_zero();
            *n = [rot_n.x, rot_n.y, rot_n.z];
        }
    }

    pub fn recompute_normals(&mut self, flat: bool) {
        if flat {
            let mut new_pos = Vec::with_capacity(self.indices.len());
            let mut new_norm = Vec::with_capacity(self.indices.len());
            let mut new_uv = Vec::with_capacity(self.indices.len());
            let mut new_col = Vec::with_capacity(self.indices.len());
            let mut new_idx = Vec::with_capacity(self.indices.len());

            for chunk in self.indices.chunks_exact(3) {
                let i0 = chunk[0] as usize;
                let i1 = chunk[1] as usize;
                let i2 = chunk[2] as usize;
                if i0 < self.positions.len() && i1 < self.positions.len() && i2 < self.positions.len() {
                    let p0 = Vec3::from(self.positions[i0]);
                    let p1 = Vec3::from(self.positions[i1]);
                    let p2 = Vec3::from(self.positions[i2]);
                    let n = (p1 - p0).cross(p2 - p0).normalize_or_zero();
                    let n_arr = [n.x, n.y, n.z];

                    let base = new_pos.len() as u32;
                    new_pos.push(self.positions[i0]);
                    new_norm.push(n_arr);
                    new_uv.push(if i0 < self.uvs.len() { self.uvs[i0] } else { [0.0, 0.0] });
                    new_col.push(if i0 < self.colors.len() { self.colors[i0] } else { [1.0, 1.0, 1.0, 1.0] });

                    new_pos.push(self.positions[i1]);
                    new_norm.push(n_arr);
                    new_uv.push(if i1 < self.uvs.len() { self.uvs[i1] } else { [0.0, 0.0] });
                    new_col.push(if i1 < self.colors.len() { self.colors[i1] } else { [1.0, 1.0, 1.0, 1.0] });

                    new_pos.push(self.positions[i2]);
                    new_norm.push(n_arr);
                    new_uv.push(if i2 < self.uvs.len() { self.uvs[i2] } else { [0.0, 0.0] });
                    new_col.push(if i2 < self.colors.len() { self.colors[i2] } else { [1.0, 1.0, 1.0, 1.0] });

                    new_idx.push(base);
                    new_idx.push(base + 1);
                    new_idx.push(base + 2);
                }
            }
            self.positions = new_pos;
            self.normals = new_norm;
            self.uvs = new_uv;
            self.colors = new_col;
            self.indices = new_idx;
        } else {
            let mut accum = vec![Vec3::ZERO; self.positions.len()];
            for chunk in self.indices.chunks_exact(3) {
                let i0 = chunk[0] as usize;
                let i1 = chunk[1] as usize;
                let i2 = chunk[2] as usize;
                if i0 < self.positions.len() && i1 < self.positions.len() && i2 < self.positions.len() {
                    let p0 = Vec3::from(self.positions[i0]);
                    let p1 = Vec3::from(self.positions[i1]);
                    let p2 = Vec3::from(self.positions[i2]);
                    let n = (p1 - p0).cross(p2 - p0);
                    accum[i0] += n;
                    accum[i1] += n;
                    accum[i2] += n;
                }
            }
            for i in 0..self.positions.len() {
                let n = accum[i].normalize_or_zero();
                self.normals[i] = [n.x, n.y, n.z];
            }
        }
    }

    pub fn normalize_pivot_bottom(&mut self) {
        if self.positions.is_empty() {
            return;
        }

        let mut min_y = f32::INFINITY;
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_z = f32::INFINITY;
        let mut max_z = f32::NEG_INFINITY;

        for p in &self.positions {
            if p[1] < min_y { min_y = p[1]; }
            if p[0] < min_x { min_x = p[0]; }
            if p[0] > max_x { max_x = p[0]; }
            if p[2] < min_z { min_z = p[2]; }
            if p[2] > max_z { max_z = p[2]; }
        }

        let cx = (min_x + max_x) * 0.5;
        let cz = (min_z + max_z) * 0.5;

        for p in &mut self.positions {
            p[0] -= cx;
            p[1] -= min_y;
            p[2] -= cz;
        }
    }

    pub fn mirror_x(&mut self) {
        let orig_v = self.positions.len();
        let orig_i = self.indices.len();
        let base = orig_v as u32;
        for i in 0..orig_v {
            let p = self.positions[i];
            self.positions.push([-p[0], p[1], p[2]]);
            let n = self.normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]);
            self.normals.push([-n[0], n[1], n[2]]);
            self.uvs.push(self.uvs.get(i).copied().unwrap_or([0.0, 0.0]));
            self.colors.push(self.colors.get(i).copied().unwrap_or([1.0, 1.0, 1.0, 1.0]));
        }
        for chunk in self.indices[..orig_i].to_vec().chunks_exact(3) {
            // Reverse winding for negative-X reflection to preserve outward normals
            self.indices.push(base + chunk[0]);
            self.indices.push(base + chunk[2]);
            self.indices.push(base + chunk[1]);
        }
    }

    pub fn bevel_mesh(&mut self, width: f32) {
        let w = width.clamp(0.002, 0.45);
        if self.indices.len() < 3 || self.positions.is_empty() {
            return;
        }
        let quant = |p: [f32; 3]| -> (i32, i32, i32) {
            ((p[0] * 10000.0).round() as i32, (p[1] * 10000.0).round() as i32, (p[2] * 10000.0).round() as i32)
        };

        let mut out = ForgeMesh::new();
        struct TriInset {
            orig_q: [(i32, i32, i32); 3],
            inset_idx: [u32; 3],
            normal: Vec3,
        }
        let mut tris = Vec::new();
        for chunk in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (chunk[0] as usize, chunk[1] as usize, chunk[2] as usize);
            if i0 >= self.positions.len() || i1 >= self.positions.len() || i2 >= self.positions.len() {
                continue;
            }
            let p = [Vec3::from(self.positions[i0]), Vec3::from(self.positions[i1]), Vec3::from(self.positions[i2])];
            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            let centroid = (p[0] + p[1] + p[2]) / 3.0;
            let mut inset_idx = [0u32; 3];
            let src_i = [i0, i1, i2];
            for k in 0..3 {
                let dir = centroid - p[k];
                let dlen = dir.length();
                let step = if dlen > 1e-5 { (w * 0.5).min(dlen * 0.45) } else { 0.0 };
                let ip = p[k] + dir.normalize_or_zero() * step;
                inset_idx[k] = out.positions.len() as u32;
                out.positions.push([ip.x, ip.y, ip.z]);
                out.normals.push([n.x, n.y, n.z]);
                out.uvs.push(self.uvs.get(src_i[k]).copied().unwrap_or([0.0, 0.0]));
                out.colors.push(self.colors.get(src_i[k]).copied().unwrap_or([1.0, 1.0, 1.0, 1.0]));
            }
            out.indices.extend_from_slice(&inset_idx);
            tris.push(TriInset {
                orig_q: [quant(self.positions[i0]), quant(self.positions[i1]), quant(self.positions[i2])],
                inset_idx,
                normal: n,
            });
        }

        // Bridge shared edges with chamfer quads
        let mut edge_map: std::collections::HashMap<((i32, i32, i32), (i32, i32, i32)), (u32, u32, Vec3)> = std::collections::HashMap::new();
        for t in &tris {
            for e in 0..3 {
                let ne = (e + 1) % 3;
                let qa = t.orig_q[e];
                let qb = t.orig_q[ne];
                let ia = t.inset_idx[e];
                let ib = t.inset_idx[ne];
                if let Some((oa, ob, _on)) = edge_map.remove(&(qb, qa)) {
                    out.indices.extend_from_slice(&[ia, ob, oa, ia, ib, ob]);
                } else {
                    edge_map.insert((qa, qb), (ia, ib, t.normal));
                }
            }
        }
        out.recompute_normals(true);
        *self = out;
    }

    pub fn subdivide_mesh(&mut self, iterations: u32, smooth: bool) {
        let iters = iterations.min(2);
        for _ in 0..iters {
            let mut new_pos = self.positions.clone();
            let mut new_norm = self.normals.clone();
            let mut new_uv = self.uvs.clone();
            let mut new_col = self.colors.clone();
            let mut new_idx = Vec::with_capacity(self.indices.len() * 4);
            let mut mid_cache: std::collections::HashMap<(u32, u32), u32> = std::collections::HashMap::new();

            let mut get_mid = |a: u32, b: u32| -> u32 {
                let key = if a < b { (a, b) } else { (b, a) };
                if let Some(&idx) = mid_cache.get(&key) {
                    return idx;
                }
                let (ia, ib) = (a as usize, b as usize);
                let pa = new_pos[ia];
                let pb = new_pos[ib];
                let na = new_norm.get(ia).copied().unwrap_or([0.0, 1.0, 0.0]);
                let nb = new_norm.get(ib).copied().unwrap_or([0.0, 1.0, 0.0]);
                let ua = new_uv.get(ia).copied().unwrap_or([0.0, 0.0]);
                let ub = new_uv.get(ib).copied().unwrap_or([0.0, 0.0]);
                let ca = new_col.get(ia).copied().unwrap_or([1.0; 4]);
                let cb = new_col.get(ib).copied().unwrap_or([1.0; 4]);
                let idx = new_pos.len() as u32;
                new_pos.push([(pa[0] + pb[0]) * 0.5, (pa[1] + pb[1]) * 0.5, (pa[2] + pb[2]) * 0.5]);
                let mn = Vec3::new(na[0] + nb[0], na[1] + nb[1], na[2] + nb[2]).normalize_or_zero();
                new_norm.push([mn.x, mn.y, mn.z]);
                new_uv.push([(ua[0] + ub[0]) * 0.5, (ua[1] + ub[1]) * 0.5]);
                new_col.push([(ca[0] + cb[0]) * 0.5, (ca[1] + cb[1]) * 0.5, (ca[2] + cb[2]) * 0.5, (ca[3] + cb[3]) * 0.5]);
                mid_cache.insert(key, idx);
                idx
            };

            for chunk in self.indices.chunks_exact(3) {
                let (i0, i1, i2) = (chunk[0], chunk[1], chunk[2]);
                let m01 = get_mid(i0, i1);
                let m12 = get_mid(i1, i2);
                let m20 = get_mid(i2, i0);
                new_idx.extend_from_slice(&[i0, m01, m20, m01, i1, m12, m20, m12, i2, m01, m12, m20]);
            }

            if smooth && !new_pos.is_empty() {
                let mut sums = vec![Vec3::ZERO; new_pos.len()];
                let mut counts = vec![0u32; new_pos.len()];
                for chunk in new_idx.chunks_exact(3) {
                    let (a, b, c) = (chunk[0] as usize, chunk[1] as usize, chunk[2] as usize);
                    let (pa, pb, pc) = (Vec3::from(new_pos[a]), Vec3::from(new_pos[b]), Vec3::from(new_pos[c]));
                    sums[a] += pb + pc; counts[a] += 2;
                    sums[b] += pa + pc; counts[b] += 2;
                    sums[c] += pa + pb; counts[c] += 2;
                }
                for i in 0..new_pos.len() {
                    if counts[i] > 0 {
                        let avg = sums[i] / counts[i] as f32;
                        let cur = Vec3::from(new_pos[i]);
                        let blended = cur * 0.72 + avg * 0.28;
                        new_pos[i] = [blended.x, blended.y, blended.z];
                    }
                }
            }

            self.positions = new_pos;
            self.normals = new_norm;
            self.uvs = new_uv;
            self.colors = new_col;
            self.indices = new_idx;
        }
        if iters > 0 {
            self.recompute_normals(!smooth);
        }
    }

    pub fn apply_taper(&mut self, factor: f32, axis: &str) {
        if self.positions.is_empty() { return; }
        let ax = axis.to_lowercase();
        let (min_v, max_v) = match ax.as_str() {
            "x" => self.positions.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(mn, mx), p| (mn.min(p[0]), mx.max(p[0]))),
            "z" => self.positions.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(mn, mx), p| (mn.min(p[2]), mx.max(p[2]))),
            _ => self.positions.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(mn, mx), p| (mn.min(p[1]), mx.max(p[1]))),
        };
        let range = (max_v - min_v).max(1e-4);

        for p in &mut self.positions {
            let t = match ax.as_str() {
                "x" => (p[0] - min_v) / range,
                "z" => (p[2] - min_v) / range,
                _ => (p[1] - min_v) / range,
            };
            let s = (1.0 + factor * t).max(0.01);
            match ax.as_str() {
                "x" => { p[1] *= s; p[2] *= s; }
                "z" => { p[0] *= s; p[1] *= s; }
                _ => { p[0] *= s; p[2] *= s; }
            }
        }
    }

    pub fn apply_twist(&mut self, angle_deg: f32, axis: &str) {
        if self.positions.is_empty() { return; }
        let ax = axis.to_lowercase();
        let (min_v, max_v) = match ax.as_str() {
            "x" => self.positions.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(mn, mx), p| (mn.min(p[0]), mx.max(p[0]))),
            "z" => self.positions.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(mn, mx), p| (mn.min(p[2]), mx.max(p[2]))),
            _ => self.positions.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(mn, mx), p| (mn.min(p[1]), mx.max(p[1]))),
        };
        let range = (max_v - min_v).max(1e-4);
        let max_rad = angle_deg.to_radians();

        for p in &mut self.positions {
            let t = match ax.as_str() {
                "x" => (p[0] - min_v) / range,
                "z" => (p[2] - min_v) / range,
                _ => (p[1] - min_v) / range,
            };
            let angle = max_rad * t;
            let cos_a = angle.cos();
            let sin_a = angle.sin();

            match ax.as_str() {
                "x" => {
                    let y = p[1]; let z = p[2];
                    p[1] = y * cos_a - z * sin_a;
                    p[2] = y * sin_a + z * cos_a;
                }
                "z" => {
                    let x = p[0]; let y = p[1];
                    p[0] = x * cos_a - y * sin_a;
                    p[1] = x * sin_a + y * cos_a;
                }
                _ => {
                    let x = p[0]; let z = p[2];
                    p[0] = x * cos_a - z * sin_a;
                    p[2] = x * sin_a + z * cos_a;
                }
            }
        }
    }

    pub fn apply_bend(&mut self, angle_deg: f32, axis: &str) {
        if self.positions.is_empty() || angle_deg.abs() < 1e-4 { return; }
        let ax = axis.to_lowercase();
        let (min_v, max_v) = match ax.as_str() {
            "x" => self.positions.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(mn, mx), p| (mn.min(p[0]), mx.max(p[0]))),
            _ => self.positions.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(mn, mx), p| (mn.min(p[1]), mx.max(p[1]))),
        };
        let range = (max_v - min_v).max(1e-4);
        let total_angle = angle_deg.to_radians();
        let radius = range / total_angle;

        for p in &mut self.positions {
            let t = (p[1] - min_v) / range;
            let theta = t * total_angle;
            let x = p[0];
            p[0] = x + (radius - radius * theta.cos());
            p[1] = min_v + radius * theta.sin();
        }
    }

    pub fn apply_noise_displace(&mut self, freq: f32, amp: f32, seed: u32) {
        let f = freq.max(0.01);
        let s = seed as f32 * 1.337;

        for i in 0..self.positions.len() {
            let p = self.positions[i];
            let n = self.normals[i];

            let noise = ((p[0] * f + s).sin() * 2.37
                + (p[1] * f + s * 1.71).cos() * 3.14
                + (p[2] * f + s * 2.11).sin() * 1.89)
                * 0.333;

            let disp = noise * amp;
            self.positions[i][0] += n[0] * disp;
            self.positions[i][1] += n[1] * disp;
            self.positions[i][2] += n[2] * disp;
        }
    }

    pub fn taper_mesh(&mut self, axis: &str, factor: f32) {
        self.apply_taper(factor, axis);
        self.recompute_normals(false);
    }

    pub fn bend_mesh(&mut self, axis: &str, bend_axis: &str, angle_deg: f32) {
        if self.positions.is_empty() || angle_deg.abs() < 1e-4 {
            return;
        }
        let a_idx = match axis.to_lowercase().as_str() {
            "x" => 0,
            "z" => 2,
            _ => 1,
        };
        let mut b_idx = match bend_axis.to_lowercase().as_str() {
            "x" => 0,
            "y" => 1,
            "z" => 2,
            _ => if a_idx == 0 { 1 } else { 0 },
        };
        if b_idx == a_idx {
            b_idx = if a_idx == 0 { 1 } else { 0 };
        }

        let (min_a, max_a) = self.positions.iter().fold(
            (f32::INFINITY, f32::NEG_INFINITY),
            |(mn, mx), p| (mn.min(p[a_idx]), mx.max(p[a_idx])),
        );
        let range = (max_a - min_a).max(1e-4);
        let total_angle = angle_deg.to_radians();
        let radius = range / total_angle;

        for p in &mut self.positions {
            let t = (p[a_idx] - min_a) / range;
            let theta = t * total_angle;
            let d = p[b_idx];
            p[b_idx] = radius - (radius - d) * theta.cos();
            p[a_idx] = min_a + (radius - d) * theta.sin();
        }
        self.recompute_normals(false);
    }

    pub fn inset_extrude(
        &mut self,
        normal_dir: [f32; 3],
        normal_threshold: f32,
        inset_amount: f32,
        extrude_depth: f32,
    ) {
        if self.positions.is_empty() || self.indices.len() < 3 {
            return;
        }
        let target = Vec3::from(normal_dir).normalize_or_zero();
        if target.length_squared() < 1e-6 {
            return;
        }
        let inset_t = inset_amount.clamp(0.02, 0.92);

        let num_tris = self.indices.len() / 3;
        let mut selected = vec![false; num_tris];
        let mut tri_normals = vec![Vec3::Y; num_tris];
        for (ti, chunk) in self.indices.chunks_exact(3).enumerate() {
            let (i0, i1, i2) = (chunk[0] as usize, chunk[1] as usize, chunk[2] as usize);
            if i0 < self.positions.len() && i1 < self.positions.len() && i2 < self.positions.len() {
                let p0 = Vec3::from(self.positions[i0]);
                let p1 = Vec3::from(self.positions[i1]);
                let p2 = Vec3::from(self.positions[i2]);
                let n = (p1 - p0).cross(p2 - p0).normalize_or_zero();
                tri_normals[ti] = n;
                if n.dot(target) >= normal_threshold {
                    selected[ti] = true;
                }
            }
        }
        if !selected.iter().any(|&s| s) {
            return;
        }

        let quant = |p: [f32; 3]| -> [i32; 3] {
            [
                (p[0] * 10000.0).round() as i32,
                (p[1] * 10000.0).round() as i32,
                (p[2] * 10000.0).round() as i32,
            ]
        };

        // Group selected triangles into connected coplanar components via shared quantized edges
        let mut visited = vec![false; num_tris];
        let mut new_indices = Vec::with_capacity(self.indices.len());
        for (ti, chunk) in self.indices.chunks_exact(3).enumerate() {
            if !selected[ti] {
                new_indices.extend_from_slice(chunk);
            }
        }

        let push_vert = |mesh: &mut ForgeMesh, pos: Vec3, norm: Vec3, uv: [f32; 2], col: [f32; 4]| -> u32 {
            let idx = mesh.positions.len() as u32;
            mesh.positions.push([pos.x, pos.y, pos.z]);
            mesh.normals.push([norm.x, norm.y, norm.z]);
            mesh.uvs.push(uv);
            mesh.colors.push(col);
            idx
        };

        for start_ti in 0..num_tris {
            if !selected[start_ti] || visited[start_ti] {
                continue;
            }
            visited[start_ti] = true;
            let mut comp = vec![start_ti];
            let base_n = tri_normals[start_ti];
            let mut changed = true;
            while changed {
                changed = false;
                let mut edge_set: std::collections::HashSet<([i32; 3], [i32; 3])> =
                    std::collections::HashSet::new();
                for &ct in &comp {
                    let c = &self.indices[ct * 3..ct * 3 + 3];
                    let q = [
                        quant(self.positions[c[0] as usize]),
                        quant(self.positions[c[1] as usize]),
                        quant(self.positions[c[2] as usize]),
                    ];
                    edge_set.insert((q[0], q[1]));
                    edge_set.insert((q[1], q[2]));
                    edge_set.insert((q[2], q[0]));
                }
                for ti in 0..num_tris {
                    if selected[ti] && !visited[ti] && tri_normals[ti].dot(base_n) > 0.98 {
                        let c = &self.indices[ti * 3..ti * 3 + 3];
                        let q = [
                            quant(self.positions[c[0] as usize]),
                            quant(self.positions[c[1] as usize]),
                            quant(self.positions[c[2] as usize]),
                        ];
                        if edge_set.contains(&(q[1], q[0]))
                            || edge_set.contains(&(q[2], q[1]))
                            || edge_set.contains(&(q[0], q[2]))
                        {
                            visited[ti] = true;
                            comp.push(ti);
                            changed = true;
                        }
                    }
                }
            }

            // Collect directed edges of component; boundary edges have no reverse in component
            let mut directed: Vec<(u32, u32)> = Vec::new();
            let mut q_directed: std::collections::HashSet<([i32; 3], [i32; 3])> =
                std::collections::HashSet::new();
            for &ct in &comp {
                let c = &self.indices[ct * 3..ct * 3 + 3];
                for &(a, b) in &[(c[0], c[1]), (c[1], c[2]), (c[2], c[0])] {
                    directed.push((a, b));
                    q_directed.insert((quant(self.positions[a as usize]), quant(self.positions[b as usize])));
                }
            }

            let boundary: Vec<(u32, u32)> = directed
                .into_iter()
                .filter(|&(a, b)| {
                    !q_directed.contains(&(quant(self.positions[b as usize]), quant(self.positions[a as usize])))
                })
                .collect();
            if boundary.is_empty() {
                continue;
            }

            let mut centroid = Vec3::ZERO;
            let mut col_acc = [0.0_f32; 4];
            let mut count = 0.0_f32;
            for &(a, _) in &boundary {
                let ia = a as usize;
                centroid += Vec3::from(self.positions[ia]);
                let c = if ia < self.colors.len() { self.colors[ia] } else { [1.0, 1.0, 1.0, 1.0] };
                for k in 0..4 {
                    col_acc[k] += c[k];
                }
                count += 1.0;
            }
            centroid /= count.max(1.0);
            let avg_col = [
                col_acc[0] / count.max(1.0),
                col_acc[1] / count.max(1.0),
                col_acc[2] / count.max(1.0),
                col_acc[3] / count.max(1.0),
            ];

            let c_ext = centroid + base_n * extrude_depth;
            let vc_ext = push_vert(self, c_ext, base_n, [0.5, 0.5], avg_col);

            for (ia_u, ib_u) in boundary {
                let ia = ia_u as usize;
                let ib = ib_u as usize;
                let pa = Vec3::from(self.positions[ia]);
                let pb = Vec3::from(self.positions[ib]);
                let ca = if ia < self.colors.len() { self.colors[ia] } else { avg_col };
                let cb = if ib < self.colors.len() { self.colors[ib] } else { avg_col };
                let uva = if ia < self.uvs.len() { self.uvs[ia] } else { [0.0, 0.0] };
                let uvb = if ib < self.uvs.len() { self.uvs[ib] } else { [1.0, 0.0] };

                let pa_in = pa.lerp(centroid, inset_t);
                let pb_in = pb.lerp(centroid, inset_t);
                let pa_ext = pa_in + base_n * extrude_depth;
                let pb_ext = pb_in + base_n * extrude_depth;

                // Rim quad (outer -> inner)
                let va_out = push_vert(self, pa, base_n, uva, ca);
                let vb_out = push_vert(self, pb, base_n, uvb, cb);
                let va_in = push_vert(self, pa_in, base_n, uva, ca);
                let vb_in = push_vert(self, pb_in, base_n, uvb, cb);
                new_indices.extend_from_slice(&[va_out, vb_out, vb_in, va_out, vb_in, va_in]);

                // Side wall quad (inner -> extruded)
                let wall_n = (pa_in - centroid).normalize_or_zero();
                let wall_n = if extrude_depth >= 0.0 { wall_n } else { -wall_n };
                let wa0 = push_vert(self, pa_in, wall_n, [0.0, 0.0], ca);
                let wb0 = push_vert(self, pb_in, wall_n, [1.0, 0.0], cb);
                let wa1 = push_vert(self, pa_ext, wall_n, [0.0, 1.0], ca);
                let wb1 = push_vert(self, pb_ext, wall_n, [1.0, 1.0], cb);
                if extrude_depth >= 0.0 {
                    new_indices.extend_from_slice(&[wa0, wb0, wb1, wa0, wb1, wa1]);
                } else {
                    new_indices.extend_from_slice(&[wa0, wb1, wb0, wa0, wa1, wb1]);
                }

                // Inner cap triangle
                let va_e = push_vert(self, pa_ext, base_n, uva, ca);
                let vb_e = push_vert(self, pb_ext, base_n, uvb, cb);
                new_indices.extend_from_slice(&[va_e, vb_e, vc_ext]);
            }
        }
        self.indices = new_indices;
    }

    pub fn normalize_mesh(&mut self, target_height: f32) {
        self.normalize_pivot_bottom();
        if self.positions.is_empty() || target_height <= 1e-6 {
            return;
        }
        let max_y = self
            .positions
            .iter()
            .fold(0.0_f32, |mx, p| mx.max(p[1]));
        if max_y > 1e-6 {
            let scale = target_height / max_y;
            for p in &mut self.positions {
                p[0] *= scale;
                p[1] *= scale;
                p[2] *= scale;
            }
        }
    }

    pub fn auto_uv_box(&mut self, uv_scale: f32) {
        let scale = if uv_scale.abs() < 1e-6 { 1.0 } else { uv_scale };
        self.uvs.resize(self.positions.len(), [0.0, 0.0]);
        for i in 0..self.positions.len() {
            let p = self.positions[i];
            let n = if i < self.normals.len() {
                self.normals[i]
            } else {
                [0.0, 1.0, 0.0]
            };
            let ax = n[0].abs();
            let ay = n[1].abs();
            let az = n[2].abs();
            self.uvs[i] = if ax >= ay && ax >= az {
                [p[2] * scale, p[1] * scale]
            } else if ay >= ax && ay >= az {
                [p[0] * scale, p[2] * scale]
            } else {
                [p[0] * scale, p[1] * scale]
            };
        }
    }

    pub fn bake_vertex_ao(&mut self, ao_strength: f32, bottom_darken: f32) {
        let n_verts = self.positions.len();
        if n_verts == 0 {
            return;
        }
        self.colors.resize(n_verts, [1.0, 1.0, 1.0, 1.0]);
        let strength = ao_strength.clamp(0.0, 1.0);
        let b_dark = bottom_darken.clamp(0.0, 0.95);

        let (mut mn, mut mx) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for &p in &self.positions {
            let v = Vec3::from(p);
            mn = mn.min(v);
            mx = mx.max(v);
        }
        let extent = mx - mn;
        let max_ext = extent.x.max(extent.y).max(extent.z).max(0.1);
        let height = extent.y.max(1e-4);
        let radius = (max_ext * 0.14).clamp(0.06, 0.6);

        let mut grid: std::collections::HashMap<(i32, i32, i32), Vec<usize>> =
            std::collections::HashMap::with_capacity(n_verts);
        let cell_of = |p: [f32; 3]| -> (i32, i32, i32) {
            (
                (p[0] / radius).floor() as i32,
                (p[1] / radius).floor() as i32,
                (p[2] / radius).floor() as i32,
            )
        };
        for (i, &p) in self.positions.iter().enumerate() {
            grid.entry(cell_of(p)).or_default().push(i);
        }

        for i in 0..n_verts {
            let pi = Vec3::from(self.positions[i]);
            let ni = if i < self.normals.len() {
                Vec3::from(self.normals[i]).normalize_or_zero()
            } else {
                Vec3::Y
            };
            let (cx, cy, cz) = cell_of(self.positions[i]);
            let mut occ = 0.0_f32;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(bucket) = grid.get(&(cx + dx, cy + dy, cz + dz)) {
                            for &j in bucket {
                                if j == i {
                                    continue;
                                }
                                let delta = Vec3::from(self.positions[j]) - pi;
                                let dist = delta.length();
                                if dist > 1e-4 && dist < radius {
                                    let facing = (delta / dist).dot(ni);
                                    if facing > 0.05 {
                                        occ += facing * (1.0 - dist / radius);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let ao = 1.0 - (occ * 0.25).clamp(0.0, 1.0) * strength;
            let h_t = ((pi.y - mn.y) / height).clamp(0.0, 1.0);
            let vert_grad = 1.0 - b_dark * (1.0 - h_t);
            let shade = (ao * vert_grad).clamp(0.08, 1.0);
            self.colors[i][0] = (self.colors[i][0] * shade).clamp(0.0, 1.0);
            self.colors[i][1] = (self.colors[i][1] * shade).clamp(0.0, 1.0);
            self.colors[i][2] = (self.colors[i][2] * shade).clamp(0.0, 1.0);
        }
    }

    pub fn weld_vertices(&mut self, epsilon: f32) {
        if self.positions.is_empty() || self.indices.is_empty() {
            return;
        }
        let eps = epsilon.max(1e-6);
        let inv = 1.0 / eps;
        let mut map: std::collections::HashMap<(i64, i64, i64), u32> =
            std::collections::HashMap::with_capacity(self.positions.len());
        let mut remap = vec![0_u32; self.positions.len()];
        let mut new_pos = Vec::new();
        let mut new_norm = Vec::new();
        let mut new_uv = Vec::new();
        let mut new_col = Vec::new();

        for (i, &p) in self.positions.iter().enumerate() {
            let key = (
                (p[0] * inv).round() as i64,
                (p[1] * inv).round() as i64,
                (p[2] * inv).round() as i64,
            );
            if let Some(&existing) = map.get(&key) {
                remap[i] = existing;
            } else {
                let idx = new_pos.len() as u32;
                map.insert(key, idx);
                remap[i] = idx;
                new_pos.push(p);
                new_norm.push(if i < self.normals.len() { self.normals[i] } else { [0.0, 1.0, 0.0] });
                new_uv.push(if i < self.uvs.len() { self.uvs[i] } else { [0.0, 0.0] });
                new_col.push(if i < self.colors.len() { self.colors[i] } else { [1.0, 1.0, 1.0, 1.0] });
            }
        }

        let mut new_idx = Vec::with_capacity(self.indices.len());
        for tri in self.indices.chunks_exact(3) {
            let a = remap[tri[0] as usize];
            let b = remap[tri[1] as usize];
            let c = remap[tri[2] as usize];
            if a != b && b != c && a != c {
                new_idx.extend_from_slice(&[a, b, c]);
            }
        }
        self.positions = new_pos;
        self.normals = new_norm;
        self.uvs = new_uv;
        self.colors = new_col;
        self.indices = new_idx;
    }

    pub fn auto_smooth(&mut self, angle_deg: f32) {
        if self.positions.is_empty() || self.indices.len() < 3 {
            return;
        }
        let cos_thresh = angle_deg.clamp(0.0, 180.0).to_radians().cos();
        let num_tris = self.indices.len() / 3;
        let mut face_normals = Vec::with_capacity(num_tris);
        for tri in self.indices.chunks_exact(3) {
            let p0 = Vec3::from(self.positions[tri[0] as usize]);
            let p1 = Vec3::from(self.positions[tri[1] as usize]);
            let p2 = Vec3::from(self.positions[tri[2] as usize]);
            face_normals.push((p1 - p0).cross(p2 - p0).normalize_or_zero());
        }

        let quant = |p: [f32; 3]| -> (i32, i32, i32) {
            (
                (p[0] * 10000.0).round() as i32,
                (p[1] * 10000.0).round() as i32,
                (p[2] * 10000.0).round() as i32,
            )
        };
        let mut pos_tris: std::collections::HashMap<(i32, i32, i32), Vec<usize>> =
            std::collections::HashMap::with_capacity(self.positions.len());
        for (ti, tri) in self.indices.chunks_exact(3).enumerate() {
            for &vi in tri {
                pos_tris.entry(quant(self.positions[vi as usize])).or_default().push(ti);
            }
        }

        let mut new_pos = Vec::with_capacity(self.indices.len());
        let mut new_norm = Vec::with_capacity(self.indices.len());
        let mut new_uv = Vec::with_capacity(self.indices.len());
        let mut new_col = Vec::with_capacity(self.indices.len());
        let mut new_idx = Vec::with_capacity(self.indices.len());

        for (ti, tri) in self.indices.chunks_exact(3).enumerate() {
            let fn_cur = face_normals[ti];
            for &vi in tri {
                let v = vi as usize;
                let p = self.positions[v];
                let mut acc = fn_cur;
                if let Some(adj) = pos_tris.get(&quant(p)) {
                    for &oti in adj {
                        if oti != ti && fn_cur.dot(face_normals[oti]) >= cos_thresh {
                            acc += face_normals[oti];
                        }
                    }
                }
                let n = acc.normalize_or_zero();
                let idx = new_pos.len() as u32;
                new_pos.push(p);
                new_norm.push([n.x, n.y, n.z]);
                new_uv.push(if v < self.uvs.len() { self.uvs[v] } else { [0.0, 0.0] });
                new_col.push(if v < self.colors.len() { self.colors[v] } else { [1.0, 1.0, 1.0, 1.0] });
                new_idx.push(idx);
            }
        }
        self.positions = new_pos;
        self.normals = new_norm;
        self.uvs = new_uv;
        self.colors = new_col;
        self.indices = new_idx;
    }

    pub fn array_linear(&mut self, count: usize, offset: [f32; 3]) {
        if count <= 1 || self.positions.is_empty() {
            return;
        }
        let base = self.clone();
        for i in 1..count.min(128) {
            let mut copy = base.clone();
            let f = i as f32;
            copy.transform([offset[0] * f, offset[1] * f, offset[2] * f], [0.0; 3], [1.0; 3]);
            self.merge(&copy);
        }
    }

    pub fn array_radial(&mut self, count: usize, axis: &str, radius_offset: f32) {
        if count <= 1 || self.positions.is_empty() {
            return;
        }
        let n = count.min(128);
        let ax = axis.to_lowercase();
        let mut base = self.clone();
        if radius_offset.abs() > 1e-6 {
            let t = match ax.as_str() {
                "x" => [0.0, radius_offset, 0.0],
                "z" => [radius_offset, 0.0, 0.0],
                _ => [radius_offset, 0.0, 0.0],
            };
            base.transform(t, [0.0; 3], [1.0; 3]);
            *self = base.clone();
        }
        for i in 1..n {
            let deg = 360.0 * (i as f32) / (n as f32);
            let rot = match ax.as_str() {
                "x" => [deg, 0.0, 0.0],
                "z" => [0.0, 0.0, deg],
                _ => [0.0, deg, 0.0],
            };
            let mut copy = base.clone();
            copy.transform([0.0; 3], rot, [1.0; 3]);
            self.merge(&copy);
        }
    }

    pub fn decimate_mesh(&mut self, target_tris: usize) {
        let target = target_tris.max(4);
        if self.indices.len() / 3 <= target || self.positions.is_empty() {
            return;
        }
        let (mut mn, mut mx) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for &p in &self.positions {
            let v = Vec3::from(p);
            mn = mn.min(v);
            mx = mx.max(v);
        }
        let max_ext = (mx - mn).max_element().max(0.01);
        let mut cell_size = max_ext / 32.0;
        for _ in 0..8 {
            if self.indices.len() / 3 <= target {
                break;
            }
            self.weld_vertices(cell_size);
            cell_size *= 1.5;
        }
        self.recompute_normals(false);
    }

    pub fn taubin_smooth(&mut self, iterations: u32, lambda: f32, mu: f32) {
        if self.positions.is_empty() || self.indices.len() < 3 {
            return;
        }
        let iters = iterations.clamp(1, 20);
        let lam = lambda.clamp(0.05, 0.9);
        let m = if mu < 0.0 { mu.clamp(-0.95, -0.05) } else { -(lam + 0.03) };
        let quant = |p: [f32; 3]| -> (i32, i32, i32) {
            ((p[0] * 10000.0).round() as i32, (p[1] * 10000.0).round() as i32, (p[2] * 10000.0).round() as i32)
        };
        let n = self.positions.len();
        let mut q_groups: std::collections::HashMap<(i32, i32, i32), Vec<usize>> = std::collections::HashMap::with_capacity(n);
        for (i, &p) in self.positions.iter().enumerate() {
            q_groups.entry(quant(p)).or_default().push(i);
        }
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
        for tri in self.indices.chunks_exact(3) {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a < n && b < n && c < n {
                adj[a].push(b); adj[a].push(c);
                adj[b].push(a); adj[b].push(c);
                adj[c].push(a); adj[c].push(b);
            }
        }
        let pass = |positions: &mut Vec<[f32; 3]>, factor: f32| {
            let src = positions.clone();
            for i in 0..n {
                let mut sum = Vec3::ZERO;
                let mut cnt = 0.0_f32;
                let p_i = Vec3::from(src[i]);
                if let Some(group) = q_groups.get(&quant(src[i])) {
                    for &gi in group {
                        for &nb in &adj[gi] {
                            let d = Vec3::from(src[nb]) - p_i;
                            if d.length_squared() > 1e-8 {
                                sum += d;
                                cnt += 1.0;
                            }
                        }
                    }
                }
                if cnt > 0.0 {
                    let next = p_i + (sum / cnt) * factor;
                    positions[i] = [next.x, next.y, next.z];
                }
            }
        };
        for _ in 0..iters {
            pass(&mut self.positions, lam);
            pass(&mut self.positions, m);
        }
        self.recompute_normals(false);
    }

    pub fn paint_gradient(&mut self, axis: &str, color_min: [f32; 4], color_max: [f32; 4]) {
        if self.positions.is_empty() {
            return;
        }
        self.colors.resize(self.positions.len(), [1.0, 1.0, 1.0, 1.0]);
        let idx = match axis.to_lowercase().as_str() {
            "x" => 0,
            "z" => 2,
            _ => 1,
        };
        let (mn, mx) = self.positions.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), p| (a.min(p[idx]), b.max(p[idx])));
        let rng = (mx - mn).max(1e-4);
        for (i, p) in self.positions.iter().enumerate() {
            let t = ((p[idx] - mn) / rng).clamp(0.0, 1.0);
            for c in 0..4 {
                self.colors[i][c] = color_min[c] + (color_max[c] - color_min[c]) * t;
            }
        }
    }

    pub fn paint_sss_blush(&mut self, center: [f32; 3], radius: f32, blush_color: [f32; 3], strength: f32) {
        if self.positions.is_empty() || radius <= 1e-4 {
            return;
        }
        self.colors.resize(self.positions.len(), [1.0, 1.0, 1.0, 1.0]);
        let c = Vec3::from(center);
        let s = strength.clamp(0.0, 1.0);
        for (i, &p) in self.positions.iter().enumerate() {
            let d = (Vec3::from(p) - c).length();
            if d < radius {
                let w = (1.0 - d / radius).powi(2) * s;
                for k in 0..3 {
                    self.colors[i][k] = (self.colors[i][k] * (1.0 - w) + blush_color[k] * w).clamp(0.0, 1.0);
                }
            }
        }
    }

    pub fn bake_vertex_ao_tinted(&mut self, ao_strength: f32, bottom_darken: f32, cavity_tint: [f32; 3]) {
        let orig = self.colors.clone();
        self.bake_vertex_ao(ao_strength, bottom_darken);
        for i in 0..self.colors.len() {
            let base = orig.get(i).copied().unwrap_or([1.0, 1.0, 1.0, 1.0]);
            let luma = (self.colors[i][0] / base[0].max(0.01)).clamp(0.0, 1.0);
            let occ = (1.0 - luma).clamp(0.0, 1.0);
            for k in 0..3 {
                self.colors[i][k] = (self.colors[i][k] + cavity_tint[k] * occ * 0.25).clamp(0.0, 1.0);
            }
        }
    }
}

// ----------------------------------------------------------------------------
// Primitives
// ----------------------------------------------------------------------------

pub fn create_box(half_x: f32, half_y: f32, half_z: f32, color: [f32; 4]) -> ForgeMesh {
    let mut mesh = ForgeMesh::with_capacity(24, 36);

    let faces = [
        // Front (+Z)
        ([0.0, 0.0, 1.0], [
            [-half_x, -half_y,  half_z],
            [ half_x, -half_y,  half_z],
            [ half_x,  half_y,  half_z],
            [-half_x,  half_y,  half_z],
        ]),
        // Back (-Z)
        ([0.0, 0.0, -1.0], [
            [ half_x, -half_y, -half_z],
            [-half_x, -half_y, -half_z],
            [-half_x,  half_y, -half_z],
            [ half_x,  half_y, -half_z],
        ]),
        // Top (+Y)
        ([0.0, 1.0, 0.0], [
            [-half_x,  half_y,  half_z],
            [ half_x,  half_y,  half_z],
            [ half_x,  half_y, -half_z],
            [-half_x,  half_y, -half_z],
        ]),
        // Bottom (-Y)
        ([0.0, -1.0, 0.0], [
            [-half_x, -half_y, -half_z],
            [ half_x, -half_y, -half_z],
            [ half_x, -half_y,  half_z],
            [-half_x, -half_y,  half_z],
        ]),
        // Right (+X)
        ([1.0, 0.0, 0.0], [
            [ half_x, -half_y,  half_z],
            [ half_x, -half_y, -half_z],
            [ half_x,  half_y, -half_z],
            [ half_x,  half_y,  half_z],
        ]),
        // Left (-X)
        ([-1.0, 0.0, 0.0], [
            [-half_x, -half_y, -half_z],
            [-half_x, -half_y,  half_z],
            [-half_x,  half_y,  half_z],
            [-half_x,  half_y, -half_z],
        ]),
    ];

    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

    for (normal, quad) in &faces {
        let base = mesh.positions.len() as u32;
        for i in 0..4 {
            mesh.positions.push(quad[i]);
            mesh.normals.push(*normal);
            mesh.uvs.push(uvs[i]);
            mesh.colors.push(color);
        }
        mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    mesh
}

pub fn create_sphere(radius: f32, segments: usize, rings: usize, color: [f32; 4]) -> ForgeMesh {
    let segs = segments.max(6);
    let r_count = rings.max(4);
    let mut mesh = ForgeMesh::new();

    for i in 0..=r_count {
        let theta = (i as f32 / r_count as f32) * PI;
        let sin_t = theta.sin();
        let cos_t = theta.cos();

        for j in 0..=segs {
            let phi = (j as f32 / segs as f32) * 2.0 * PI;
            let sin_p = phi.sin();
            let cos_p = phi.cos();

            let x = cos_p * sin_t;
            let y = cos_t;
            let z = sin_p * sin_t;

            mesh.positions.push([x * radius, y * radius, z * radius]);
            mesh.normals.push([x, y, z]);
            mesh.uvs.push([j as f32 / segs as f32, i as f32 / r_count as f32]);
            mesh.colors.push(color);
        }
    }

    for i in 0..r_count {
        for j in 0..segs {
            let first = (i * (segs + 1) + j) as u32;
            let second = first + segs as u32 + 1;

            mesh.indices.push(first);
            mesh.indices.push(second);
            mesh.indices.push(first + 1);

            mesh.indices.push(second);
            mesh.indices.push(second + 1);
            mesh.indices.push(first + 1);
        }
    }

    mesh
}

pub fn create_cylinder(radius_top: f32, radius_bottom: f32, height: f32, segments: usize, color: [f32; 4]) -> ForgeMesh {
    let segs = segments.max(5);
    let mut mesh = ForgeMesh::new();
    let half_h = height * 0.5;

    // Side vertices
    for i in 0..=segs {
        let phi = (i as f32 / segs as f32) * 2.0 * PI;
        let cos_p = phi.cos();
        let sin_p = phi.sin();
        let u = i as f32 / segs as f32;

        let n = Vec3::new(cos_p, 0.0, sin_p).normalize_or_zero();

        // Top ring
        mesh.positions.push([cos_p * radius_top, half_h, sin_p * radius_top]);
        mesh.normals.push([n.x, 0.0, n.z]);
        mesh.uvs.push([u, 1.0]);
        mesh.colors.push(color);

        // Bottom ring
        mesh.positions.push([cos_p * radius_bottom, -half_h, sin_p * radius_bottom]);
        mesh.normals.push([n.x, 0.0, n.z]);
        mesh.uvs.push([u, 0.0]);
        mesh.colors.push(color);
    }

    for i in 0..segs as u32 {
        let i0 = i * 2;
        let i1 = i0 + 1;
        let i2 = i0 + 2;
        let i3 = i0 + 3;

        mesh.indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
    }

    // Top cap
    if radius_top > 1e-4 {
        let top_center_idx = mesh.positions.len() as u32;
        mesh.positions.push([0.0, half_h, 0.0]);
        mesh.normals.push([0.0, 1.0, 0.0]);
        mesh.uvs.push([0.5, 0.5]);
        mesh.colors.push(color);

        let cap_start = mesh.positions.len() as u32;
        for i in 0..=segs {
            let phi = (i as f32 / segs as f32) * 2.0 * PI;
            mesh.positions.push([phi.cos() * radius_top, half_h, phi.sin() * radius_top]);
            mesh.normals.push([0.0, 1.0, 0.0]);
            mesh.uvs.push([(phi.cos() + 1.0) * 0.5, (phi.sin() + 1.0) * 0.5]);
            mesh.colors.push(color);
        }
        for i in 0..segs as u32 {
            mesh.indices.extend_from_slice(&[top_center_idx, cap_start + i + 1, cap_start + i]);
        }
    }

    // Bottom cap
    if radius_bottom > 1e-4 {
        let bot_center_idx = mesh.positions.len() as u32;
        mesh.positions.push([0.0, -half_h, 0.0]);
        mesh.normals.push([0.0, -1.0, 0.0]);
        mesh.uvs.push([0.5, 0.5]);
        mesh.colors.push(color);

        let cap_start = mesh.positions.len() as u32;
        for i in 0..=segs {
            let phi = (i as f32 / segs as f32) * 2.0 * PI;
            mesh.positions.push([phi.cos() * radius_bottom, -half_h, phi.sin() * radius_bottom]);
            mesh.normals.push([0.0, -1.0, 0.0]);
            mesh.uvs.push([(phi.cos() + 1.0) * 0.5, (phi.sin() + 1.0) * 0.5]);
            mesh.colors.push(color);
        }
        for i in 0..segs as u32 {
            mesh.indices.extend_from_slice(&[bot_center_idx, cap_start + i, cap_start + i + 1]);
        }
    }

    mesh
}

pub fn create_cone(radius: f32, height: f32, segments: usize, color: [f32; 4]) -> ForgeMesh {
    create_cylinder(0.001, radius, height, segments, color)
}

pub fn create_torus(major_radius: f32, minor_radius: f32, segments_r: usize, segments_t: usize, color: [f32; 4]) -> ForgeMesh {
    let seg_r = segments_r.max(6);
    let seg_t = segments_t.max(4);
    let mut mesh = ForgeMesh::new();

    for i in 0..=seg_r {
        let u = (i as f32 / seg_r as f32) * 2.0 * PI;
        let cos_u = u.cos();
        let sin_u = u.sin();

        for j in 0..=seg_t {
            let v = (j as f32 / seg_t as f32) * 2.0 * PI;
            let cos_v = v.cos();
            let sin_v = v.sin();

            let x = (major_radius + minor_radius * cos_v) * cos_u;
            let y = minor_radius * sin_v;
            let z = (major_radius + minor_radius * cos_v) * sin_u;

            let nx = cos_v * cos_u;
            let ny = sin_v;
            let nz = cos_v * sin_u;

            mesh.positions.push([x, y, z]);
            mesh.normals.push([nx, ny, nz]);
            mesh.uvs.push([i as f32 / seg_r as f32, j as f32 / seg_t as f32]);
            mesh.colors.push(color);
        }
    }

    for i in 0..seg_r {
        for j in 0..seg_t {
            let first = (i * (seg_t + 1) + j) as u32;
            let second = first + seg_t as u32 + 1;

            mesh.indices.extend_from_slice(&[first, second, first + 1, second, second + 1, first + 1]);
        }
    }

    mesh
}

pub fn create_capsule(radius: f32, height: f32, segments: usize, rings: usize, color: [f32; 4]) -> ForgeMesh {
    let mut mesh = create_cylinder(radius, radius, height, segments, color);
    let half_h = height * 0.5;

    let mut top_hemi = create_sphere(radius, segments, rings, color);
    for p in &mut top_hemi.positions {
        if p[1] < 0.0 { p[1] = 0.0; }
        p[1] += half_h;
    }
    mesh.merge(&top_hemi);

    let mut bot_hemi = create_sphere(radius, segments, rings, color);
    for p in &mut bot_hemi.positions {
        if p[1] > 0.0 { p[1] = 0.0; }
        p[1] -= half_h;
    }
    mesh.merge(&bot_hemi);

    mesh
}

pub fn create_prism(sides: usize, radius: f32, height: f32, color: [f32; 4]) -> ForgeMesh {
    create_cylinder(radius, radius, height, sides.max(3), color)
}

pub fn create_lathe(points: &[[f32; 2]], segments: usize, color: [f32; 4]) -> ForgeMesh {
    if points.len() < 2 {
        return ForgeMesh::default();
    }
    let segs = segments.max(6);
    let mut mesh = ForgeMesh::new();

    for j in 0..points.len() {
        let r = points[j][0].max(0.0);
        let y = points[j][1];
        let v = j as f32 / (points.len() - 1) as f32;

        for i in 0..=segs {
            let phi = (i as f32 / segs as f32) * 2.0 * PI;
            let cos_p = phi.cos();
            let sin_p = phi.sin();
            let u = i as f32 / segs as f32;

            let x = cos_p * r;
            let z = sin_p * r;

            mesh.positions.push([x, y, z]);
            mesh.normals.push([cos_p, 0.0, sin_p]);
            mesh.uvs.push([u, v]);
            mesh.colors.push(color);
        }
    }

    let reverse_winding = points[0][1] > points[points.len() - 1][1];
    for j in 0..points.len() - 1 {
        for i in 0..segs {
            let row1 = (j * (segs + 1) + i) as u32;
            let row2 = ((j + 1) * (segs + 1) + i) as u32;

            if reverse_winding {
                mesh.indices.extend_from_slice(&[row1, row1 + 1, row2, row2, row1 + 1, row2 + 1]);
            } else {
                mesh.indices.extend_from_slice(&[row1, row2, row1 + 1, row2, row2 + 1, row1 + 1]);
            }
        }
    }

    mesh.recompute_normals(false);
    mesh
}

// ----------------------------------------------------------------------------
// Model Recipe and Part Definitions
// ----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ModifierDef {
    Taper { factor: f32, axis: String },
    Twist { angle_deg: f32, axis: String },
    Bend { angle_deg: f32, axis: String },
    BendAxes { axis: String, bend_axis: String, angle_deg: f32 },
    NoiseDisplace { frequency: f32, amplitude: f32, seed: u32 },
    FlatShading,
    MirrorX,
    Bevel { width: f32 },
    Subdivide { iterations: u32, smooth: bool },
    InsetExtrude { normal_dir: [f32; 3], normal_threshold: f32, inset_amount: f32, extrude_depth: f32 },
    Normalize { target_height: f32 },
    AutoUv { uv_scale: f32 },
    BakeAo { ao_strength: f32, bottom_darken: f32 },
    AutoSmooth { angle_deg: f32 },
    Weld { epsilon: f32 },
    ArrayLinear { count: usize, offset: [f32; 3] },
    ArrayRadial { count: usize, axis: String, radius_offset: f32 },
    Decimate { target_tris: usize },
    TaubinSmooth { iterations: u32, lambda: f32, mu: f32 },
    PaintGradient { axis: String, color_min: [f32; 4], color_max: [f32; 4] },
    PaintSssBlush { center: [f32; 3], radius: f32, blush_color: [f32; 3], strength: f32 },
    BakeAoTinted { ao_strength: f32, bottom_darken: f32, cavity_tint: [f32; 3] },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartDef {
    pub name: String,
    pub primitive: String,
    #[serde(default)]
    pub points: Option<Vec<[f32; 2]>>,
    #[serde(default)]
    pub points_3d: Option<Vec<[f32; 3]>>,
    #[serde(default)]
    pub radii: Option<Vec<f32>>,
    #[serde(default)]
    pub ellipse_scale: Option<[f32; 2]>,
    #[serde(default)]
    pub rings: Option<Vec<Vec<[f32; 3]>>>,
    #[serde(default = "default_true_part")]
    pub closed_caps: bool,
    #[serde(default)]
    pub material: Option<crate::glb_exporter::GlbMaterialDef>,
    #[serde(default)]
    pub position: [f32; 3],
    #[serde(default)]
    pub rotation_deg: [f32; 3],
    #[serde(default = "default_scale")]
    pub scale: [f32; 3],
    #[serde(default = "default_part_color")]
    pub color: [f32; 4],
    #[serde(default)]
    pub mirror_x: bool,
    #[serde(default)]
    pub mirror_z: bool,
    #[serde(default)]
    pub modifiers: Vec<ModifierDef>,
    #[serde(default)]
    pub custom_mesh: Option<ForgeMesh>,
}

fn default_true_part() -> bool { true }
fn default_scale() -> [f32; 3] { [1.0, 1.0, 1.0] }
fn default_part_color() -> [f32; 4] { [0.8, 0.8, 0.8, 1.0] }

impl Default for PartDef {
    fn default() -> Self {
        Self {
            name: String::new(),
            primitive: "box".to_string(),
            points: None,
            points_3d: None,
            radii: None,
            ellipse_scale: None,
            rings: None,
            closed_caps: true,
            material: None,
            position: [0.0; 3],
            rotation_deg: [0.0; 3],
            scale: [1.0, 1.0, 1.0],
            color: [0.8, 0.8, 0.8, 1.0],
            mirror_x: false,
            mirror_z: false,
            modifiers: Vec::new(),
            custom_mesh: None,
        }
    }
}

impl PartDef {
    pub fn build_mesh(&self) -> ForgeMesh {
        let mut mesh = if let Some(cm) = &self.custom_mesh {
            cm.clone()
        } else {
            let prim = self.primitive.to_lowercase();
            match prim.as_str() {
                "sphere" => create_sphere(0.5, 16, 12, self.color),
                "cylinder" => create_cylinder(0.5, 0.5, 1.0, 16, self.color),
                "cone" => create_cone(0.5, 1.0, 16, self.color),
                "torus" => create_torus(0.5, 0.15, 16, 10, self.color),
                "capsule" => create_capsule(0.3, 0.8, 14, 8, self.color),
                "prism" => create_prism(6, 0.5, 1.0, self.color),
                "lathe" => {
                    if let Some(pts) = &self.points {
                        create_lathe(pts, 16, self.color)
                    } else {
                        let default_lathe = vec![[0.0, 0.0], [0.3, 0.2], [0.5, 0.6], [0.2, 1.0], [0.0, 1.0]];
                        create_lathe(&default_lathe, 16, self.color)
                    }
                }
                "sweep_tube" => {
                    let pts = self.points_3d.as_deref().unwrap_or(&[[0.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
                    let radii = self.radii.as_deref().unwrap_or(&[0.08]);
                    let ell = self.ellipse_scale.unwrap_or([1.0, 1.0]);
                    sweep_tube_elliptic(pts, radii, ell, 16, self.color)
                }
                "loft" => {
                    if let Some(rings) = &self.rings {
                        loft_profiles(rings, self.closed_caps, self.color)
                    } else {
                        create_box(0.5, 0.5, 0.5, self.color)
                    }
                }
                _ => create_box(0.5, 0.5, 0.5, self.color),
            }
        };

        for m in &self.modifiers {
            apply_modifier(&mut mesh, m);
        }

        mesh.transform(self.position, self.rotation_deg, self.scale);
        mesh
    }
}

pub fn apply_modifier(mesh: &mut ForgeMesh, modifier: &ModifierDef) {
    match modifier {
        ModifierDef::Taper { factor, axis } => mesh.taper_mesh(axis, *factor),
        ModifierDef::Twist { angle_deg, axis } => mesh.apply_twist(*angle_deg, axis),
        ModifierDef::Bend { angle_deg, axis } => mesh.apply_bend(*angle_deg, axis),
        ModifierDef::BendAxes { axis, bend_axis, angle_deg } => mesh.bend_mesh(axis, bend_axis, *angle_deg),
        ModifierDef::NoiseDisplace { frequency, amplitude, seed } => mesh.apply_noise_displace(*frequency, *amplitude, *seed),
        ModifierDef::FlatShading => mesh.recompute_normals(true),
        ModifierDef::MirrorX => mesh.mirror_x(),
        ModifierDef::Bevel { width } => mesh.bevel_mesh(*width),
        ModifierDef::Subdivide { iterations, smooth } => mesh.subdivide_mesh(*iterations, *smooth),
        ModifierDef::InsetExtrude { normal_dir, normal_threshold, inset_amount, extrude_depth } => {
            mesh.inset_extrude(*normal_dir, *normal_threshold, *inset_amount, *extrude_depth);
        }
        ModifierDef::Normalize { target_height } => mesh.normalize_mesh(*target_height),
        ModifierDef::AutoUv { uv_scale } => mesh.auto_uv_box(*uv_scale),
        ModifierDef::BakeAo { ao_strength, bottom_darken } => mesh.bake_vertex_ao(*ao_strength, *bottom_darken),
        ModifierDef::AutoSmooth { angle_deg } => mesh.auto_smooth(*angle_deg),
        ModifierDef::Weld { epsilon } => mesh.weld_vertices(*epsilon),
        ModifierDef::ArrayLinear { count, offset } => mesh.array_linear(*count, *offset),
        ModifierDef::ArrayRadial { count, axis, radius_offset } => mesh.array_radial(*count, axis, *radius_offset),
        ModifierDef::Decimate { target_tris } => mesh.decimate_mesh(*target_tris),
        ModifierDef::TaubinSmooth { iterations, lambda, mu } => mesh.taubin_smooth(*iterations, *lambda, *mu),
        ModifierDef::PaintGradient { axis, color_min, color_max } => mesh.paint_gradient(axis, *color_min, *color_max),
        ModifierDef::PaintSssBlush { center, radius, blush_color, strength } => mesh.paint_sss_blush(*center, *radius, *blush_color, *strength),
        ModifierDef::BakeAoTinted { ao_strength, bottom_darken, cavity_tint } => mesh.bake_vertex_ao_tinted(*ao_strength, *bottom_darken, *cavity_tint),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRecipe {
    pub name: String,
    #[serde(default)]
    pub parts: Vec<PartDef>,
    #[serde(default)]
    pub sdf_nodes: Vec<crate::sdf::SdfNodeDef>,
    #[serde(default)]
    pub global_modifiers: Vec<ModifierDef>,
    #[serde(default)]
    pub normalize_pivot: bool,
    #[serde(default = "default_sdf_res")]
    pub sdf_resolution: usize,
}

fn default_sdf_res() -> usize { 40 }

impl Default for ModelRecipe {
    fn default() -> Self {
        Self {
            name: "CustomModel".to_string(),
            parts: Vec::new(),
            sdf_nodes: Vec::new(),
            global_modifiers: Vec::new(),
            normalize_pivot: true,
            sdf_resolution: 40,
        }
    }
}

fn make_mirrored_part(part: &PartDef, flip_x: bool, flip_z: bool) -> PartDef {
    let mut p = part.clone();
    if flip_x {
        p.position[0] = -p.position[0];
        p.rotation_deg[1] = -p.rotation_deg[1];
        p.rotation_deg[2] = -p.rotation_deg[2];
        if let Some(pts) = &mut p.points_3d {
            for pt in pts.iter_mut() {
                pt[0] = -pt[0];
            }
        }
        if let Some(rings) = &mut p.rings {
            for ring in rings.iter_mut() {
                for pt in ring.iter_mut() {
                    pt[0] = -pt[0];
                }
            }
        }
    }
    if flip_z {
        p.position[2] = -p.position[2];
        p.rotation_deg[0] = -p.rotation_deg[0];
        if let Some(pts) = &mut p.points_3d {
            for pt in pts.iter_mut() {
                pt[2] = -pt[2];
            }
        }
        if let Some(rings) = &mut p.rings {
            for ring in rings.iter_mut() {
                for pt in ring.iter_mut() {
                    pt[2] = -pt[2];
                }
            }
        }
    }
    p
}

impl ModelRecipe {
    pub fn build_mesh(&self) -> ForgeMesh {
        let mut combined = ForgeMesh::new();

        // 1. Build primitive parts
        for part in &self.parts {
            let m = part.build_mesh();
            combined.merge(&m);

            if part.mirror_x {
                let mx_part = make_mirrored_part(part, true, false);
                combined.merge(&mx_part.build_mesh());
            }

            if part.mirror_z {
                let mz_part = make_mirrored_part(part, false, true);
                combined.merge(&mz_part.build_mesh());
            }
        }

        // 2. Build SDF mesh if any
        if !self.sdf_nodes.is_empty() {
            let res = if self.sdf_resolution == 0 { 40 } else { self.sdf_resolution.clamp(16, 80) };
            let sdf_mesh = crate::sdf::sdf_to_mesh(&self.sdf_nodes, res, 2.5);
            combined.merge(&sdf_mesh);
        }

        // 3. Global modifiers
        for m in &self.global_modifiers {
            apply_modifier(&mut combined, m);
        }

        // 4. Normalize pivot
        if self.normalize_pivot {
            combined.normalize_pivot_bottom();
        }

        combined
    }

    pub fn build_submeshes(&self) -> Vec<(ForgeMesh, Option<crate::glb_exporter::GlbMaterialDef>)> {
        let mut out: Vec<(ForgeMesh, Option<crate::glb_exporter::GlbMaterialDef>)> = Vec::new();
        for part in &self.parts {
            let mut m = part.build_mesh();
            if part.mirror_x {
                let mx_part = make_mirrored_part(part, true, false);
                m.merge(&mx_part.build_mesh());
            }
            if part.mirror_z {
                let mz_part = make_mirrored_part(part, false, true);
                m.merge(&mz_part.build_mesh());
            }
            for gm in &self.global_modifiers {
                apply_modifier(&mut m, gm);
            }
            out.push((m, part.material.clone()));
        }
        if !self.sdf_nodes.is_empty() {
            let res = if self.sdf_resolution == 0 { 40 } else { self.sdf_resolution.clamp(16, 80) };
            let mut sdf_mesh = crate::sdf::sdf_to_mesh(&self.sdf_nodes, res, 2.5);
            for gm in &self.global_modifiers {
                apply_modifier(&mut sdf_mesh, gm);
            }
            out.push((sdf_mesh, None));
        }
        out
    }
}

// ----------------------------------------------------------------------------
// Presets
// ----------------------------------------------------------------------------

pub fn preset_spaceship() -> ModelRecipe {
    ModelRecipe {
        name: "spaceship".to_string(),
        parts: vec![
            // Fuselage
            PartDef {
                name: "fuselage".to_string(),
                primitive: "cone".to_string(),
                points: None,
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [0.0, 0.25, 0.0],
                rotation_deg: [-90.0, 0.0, 0.0],
                scale: [1.2, 3.2, 0.8],
                color: [0.22, 0.35, 0.55, 1.0],
                mirror_x: false,
                mirror_z: false,
                custom_mesh: None,
                modifiers: vec![ModifierDef::Taper { factor: -0.6, axis: "y".to_string() }],
            },
            // Cockpit canopy
            PartDef {
                name: "cockpit".to_string(),
                primitive: "sphere".to_string(),
                points: None,
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [0.0, 0.5, 0.3],
                rotation_deg: [0.0, 0.0, 0.0],
                scale: [0.55, 0.4, 1.1],
                color: [0.15, 0.85, 1.0, 1.0],
                mirror_x: false,
                mirror_z: false,
                custom_mesh: None,
                modifiers: vec![],
            },
            // Swept Wings (mirrored across X)
            PartDef {
                name: "wing".to_string(),
                primitive: "prism".to_string(),
                points: None,
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [1.3, 0.1, -0.4],
                rotation_deg: [0.0, 20.0, 80.0],
                scale: [0.15, 2.2, 0.9],
                color: [0.18, 0.26, 0.42, 1.0],
                mirror_x: true,
                mirror_z: false,
                custom_mesh: None,
                modifiers: vec![ModifierDef::Taper { factor: -0.5, axis: "y".to_string() }],
            },
            // Thrusters (mirrored)
            PartDef {
                name: "thruster".to_string(),
                primitive: "cylinder".to_string(),
                points: None,
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [0.45, 0.15, -1.5],
                rotation_deg: [90.0, 0.0, 0.0],
                scale: [0.35, 0.8, 0.35],
                color: [1.0, 0.45, 0.1, 1.0],
                mirror_x: true,
                mirror_z: false,
                custom_mesh: None,
                modifiers: vec![],
            },
        ],
        sdf_nodes: Vec::new(),
        global_modifiers: vec![],
        normalize_pivot: true,
        sdf_resolution: 40,
    }
}

pub fn preset_asteroid() -> ModelRecipe {
    ModelRecipe {
        name: "asteroid".to_string(),
        parts: vec![
            PartDef {
                name: "core".to_string(),
                primitive: "sphere".to_string(),
                points: None,
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [0.0, 1.0, 0.0],
                rotation_deg: [0.0, 0.0, 0.0],
                scale: [1.8, 1.4, 1.9],
                color: [0.32, 0.30, 0.28, 1.0],
                mirror_x: false,
                mirror_z: false,
                custom_mesh: None,
                modifiers: vec![
                    ModifierDef::NoiseDisplace { frequency: 1.8, amplitude: 0.35, seed: 42 },
                    ModifierDef::FlatShading,
                ],
            },
        ],
        sdf_nodes: Vec::new(),
        global_modifiers: vec![],
        normalize_pivot: true,
        sdf_resolution: 40,
    }
}

pub fn preset_turret() -> ModelRecipe {
    ModelRecipe {
        name: "scifi_turret".to_string(),
        parts: vec![
            // Base stand
            PartDef {
                name: "base".to_string(),
                primitive: "cylinder".to_string(),
                points: None,
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [0.0, 0.3, 0.0],
                rotation_deg: [0.0, 0.0, 0.0],
                scale: [1.4, 0.6, 1.4],
                color: [0.2, 0.22, 0.26, 1.0],
                mirror_x: false,
                mirror_z: false,
                custom_mesh: None,
                modifiers: vec![ModifierDef::Taper { factor: -0.3, axis: "y".to_string() }],
            },
            // Swivel dome
            PartDef {
                name: "dome".to_string(),
                primitive: "sphere".to_string(),
                points: None,
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [0.0, 0.9, 0.0],
                rotation_deg: [0.0, 0.0, 0.0],
                scale: [0.9, 0.75, 0.9],
                color: [0.35, 0.38, 0.45, 1.0],
                mirror_x: false,
                mirror_z: false,
                custom_mesh: None,
                modifiers: vec![],
            },
            // Twin Barrels (lathe profile, mirrored X)
            PartDef {
                name: "barrel".to_string(),
                primitive: "lathe".to_string(),
                points: Some(vec![
                    [0.0, 0.0],
                    [0.15, 0.1],
                    [0.12, 0.8],
                    [0.2, 1.2],
                    [0.14, 1.3],
                    [0.0, 1.3],
                ]),
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [0.28, 0.9, 0.5],
                rotation_deg: [90.0, 0.0, 0.0],
                scale: [0.6, 1.2, 0.6],
                color: [0.25, 0.85, 1.0, 1.0],
                mirror_x: true,
                mirror_z: false,
                custom_mesh: None,
                modifiers: vec![],
            },
        ],
        sdf_nodes: Vec::new(),
        global_modifiers: vec![],
        normalize_pivot: true,
        sdf_resolution: 40,
    }
}

pub fn preset_boss() -> ModelRecipe {
    ModelRecipe {
        name: "apophis_boss".to_string(),
        parts: vec![
            // Spiky mandible / armor plates
            PartDef {
                name: "mandible_top".to_string(),
                primitive: "cone".to_string(),
                points: None,
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [0.8, 1.8, 0.8],
                rotation_deg: [35.0, 45.0, -15.0],
                scale: [0.45, 2.2, 0.45],
                color: [0.95, 0.15, 0.1, 1.0],
                mirror_x: true,
                mirror_z: true,
                custom_mesh: None,
                modifiers: vec![ModifierDef::Twist { angle_deg: 25.0, axis: "y".to_string() }],
            },
            // Outer containment ring
            PartDef {
                name: "containment_ring".to_string(),
                primitive: "torus".to_string(),
                points: None,
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [0.0, 1.2, 0.0],
                rotation_deg: [15.0, 0.0, 0.0],
                scale: [2.2, 0.25, 2.2],
                color: [0.9, 0.4, 0.05, 1.0],
                mirror_x: false,
                mirror_z: false,
                custom_mesh: None,
                modifiers: vec![],
            },
        ],
        // Organic menacing central core using SDF smooth union
        sdf_nodes: vec![
            crate::sdf::SdfNodeDef {
                name: "core_sphere".to_string(),
                primitive: crate::sdf::SdfPrimitive::Sphere { radius: 1.1 },
                op: crate::sdf::SdfOp::Union,
                position: [0.0, 1.2, 0.0],
                rotation_deg: [0.0, 0.0, 0.0],
                color: [0.12, 0.08, 0.15, 1.0], // Dark cosmic obsidian
            },
            crate::sdf::SdfNodeDef {
                name: "glowing_eye".to_string(),
                primitive: crate::sdf::SdfPrimitive::Sphere { radius: 0.55 },
                op: crate::sdf::SdfOp::SmoothUnion { k: 0.3 },
                position: [0.0, 1.3, 0.8],
                rotation_deg: [0.0, 0.0, 0.0],
                color: [1.0, 0.18, 0.15, 1.0], // Crimson incandescent eye
            },
        ],
        global_modifiers: vec![],
        normalize_pivot: true,
        sdf_resolution: 40,
    }
}

pub fn preset_dyson_ring() -> ModelRecipe {
    ModelRecipe {
        name: "dyson_ring".to_string(),
        parts: vec![
            PartDef {
                name: "main_ring".to_string(),
                primitive: "torus".to_string(),
                points: None,
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [0.0, 0.5, 0.0],
                rotation_deg: [0.0, 0.0, 0.0],
                scale: [4.0, 0.5, 4.0],
                color: [0.1, 0.85, 0.65, 1.0],
                mirror_x: false,
                mirror_z: false,
                custom_mesh: None,
                modifiers: vec![],
            },
            PartDef {
                name: "inner_ring".to_string(),
                primitive: "torus".to_string(),
                points: None,
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [0.0, 0.5, 0.0],
                rotation_deg: [0.0, 0.0, 0.0],
                scale: [3.2, 0.2, 3.2],
                color: [0.3, 0.95, 0.85, 1.0],
                mirror_x: false,
                mirror_z: false,
                custom_mesh: None,
                modifiers: vec![],
            },
            PartDef {
                name: "pylon_n".to_string(),
                primitive: "lathe".to_string(),
                points: Some(vec![
                    [0.0, 0.0],
                    [0.4, 0.1],
                    [0.25, 0.8],
                    [0.5, 1.4],
                    [0.1, 1.5],
                    [0.0, 1.5],
                ]),
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [0.0, 0.0, 3.8],
                rotation_deg: [0.0, 0.0, 0.0],
                scale: [0.8, 1.0, 0.8],
                color: [0.15, 0.22, 0.3, 1.0],
                mirror_x: false,
                mirror_z: true,
                custom_mesh: None,
                modifiers: vec![],
            },
            PartDef {
                name: "pylon_e".to_string(),
                primitive: "lathe".to_string(),
                points: Some(vec![
                    [0.0, 0.0],
                    [0.4, 0.1],
                    [0.25, 0.8],
                    [0.5, 1.4],
                    [0.1, 1.5],
                    [0.0, 1.5],
                ]),
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [3.8, 0.0, 0.0],
                rotation_deg: [0.0, 90.0, 0.0],
                scale: [0.8, 1.0, 0.8],
                color: [0.15, 0.22, 0.3, 1.0],
                mirror_x: true,
                mirror_z: false,
                custom_mesh: None,
                modifiers: vec![],
            },
        ],
        sdf_nodes: Vec::new(),
        global_modifiers: vec![],
        normalize_pivot: true,
        sdf_resolution: 40,
    }
}

pub fn preset_comet_shard() -> ModelRecipe {
    ModelRecipe {
        name: "comet_shard".to_string(),
        parts: vec![
            PartDef {
                name: "crystal_body".to_string(),
                primitive: "prism".to_string(),
                points: None,
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [0.0, 1.0, 0.0],
                rotation_deg: [15.0, 20.0, 35.0],
                scale: [0.8, 2.2, 0.8],
                color: [0.2, 0.8, 1.0, 1.0],
                mirror_x: false,
                mirror_z: false,
                custom_mesh: None,
                modifiers: vec![
                    ModifierDef::Taper { factor: 0.7, axis: "y".to_string() },
                    ModifierDef::Twist { angle_deg: 45.0, axis: "y".to_string() },
                    ModifierDef::NoiseDisplace { frequency: 2.2, amplitude: 0.15, seed: 77 },
                    ModifierDef::FlatShading,
                ],
            },
        ],
        sdf_nodes: Vec::new(),
        global_modifiers: vec![ModifierDef::FlatShading],
        normalize_pivot: true,
        sdf_resolution: 40,
    }
}

pub fn bake_all_cosmos_assets() -> Result<(), String> {
    let models = [
        preset_boss(),
        preset_spaceship(),
        preset_dyson_ring(),
        preset_comet_shard(),
    ];
    let dir = Path::new("assets/models");
    let _ = std::fs::create_dir_all(dir);

    for m in &models {
        let mesh = m.build_mesh();
        let path = dir.join(format!("{}.glb", m.name));
        crate::glb_exporter::export_glb_to_file(&mesh, &m.name, &path)
            .map_err(|e| format!("Failed to export {}: {}", m.name, e))?;
    }

    // Also bake textures
    let _ = crate::texture_forge::save_procedural_texture("planet", "planet_blue", 256, 101, [0.15, 0.45, 0.95, 1.0]);
    let _ = crate::texture_forge::save_procedural_texture("planet", "planet_lava", 256, 202, [0.95, 0.25, 0.1, 1.0]);
    let _ = crate::texture_forge::save_procedural_texture("planet", "planet_gas", 256, 303, [0.8, 0.3, 0.85, 1.0]);
    let _ = crate::texture_forge::save_procedural_texture("grid_neon", "arena_grid", 512, 404, [0.1, 0.85, 0.95, 1.0]);

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_primitives_generation() {
        let b = create_box(1.0, 1.0, 1.0, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(b.positions.len(), 24);
        assert_eq!(b.indices.len(), 36);

        let s = create_sphere(1.0, 12, 8, [0.0, 1.0, 0.0, 1.0]);
        assert!(!s.positions.is_empty());
        assert!(!s.indices.is_empty());

        let cyl = create_cylinder(0.5, 0.5, 1.0, 8, [0.0, 0.0, 1.0, 1.0]);
        assert!(!cyl.positions.is_empty());

        let lathe_pts = vec![[0.0, 0.0], [0.5, 0.5], [0.0, 1.0]];
        let lathe_mesh = create_lathe(&lathe_pts, 8, [1.0, 1.0, 0.0, 1.0]);
        assert!(!lathe_mesh.positions.is_empty());
    }

    #[test]
    fn test_modifiers_and_merge() {
        let mut m1 = create_box(1.0, 1.0, 1.0, [1.0, 1.0, 1.0, 1.0]);
        m1.apply_taper(-0.5, "y");
        m1.apply_twist(45.0, "y");
        m1.recompute_normals(true);

        let m2 = create_sphere(0.5, 8, 6, [0.5, 0.5, 0.5, 1.0]);
        m1.merge(&m2);
        assert!(m1.positions.len() > 24);
        assert!(m1.indices.len() > 36);

        m1.normalize_pivot_bottom();
        let min_y = m1.positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        assert!(min_y.abs() < 1e-4, "Bottom pivot should be 0.0");
    }

    #[test]
    fn test_recipe_build_and_presets() {
        let ship = preset_spaceship();
        let ship_mesh = ship.build_mesh();
        assert!(!ship_mesh.positions.is_empty());

        let asteroid = preset_asteroid();
        let asteroid_mesh = asteroid.build_mesh();
        assert!(!asteroid_mesh.positions.is_empty());

        let boss = preset_boss();
        let boss_mesh = boss.build_mesh();
        assert!(!boss_mesh.positions.is_empty());
    }

    #[test]
    fn test_bake_all_cosmos_assets() {
        let res = bake_all_cosmos_assets();
        assert!(res.is_ok(), "Failed to bake cosmos assets: {:?}", res.err());
        assert!(Path::new("assets/models/apophis_boss.glb").exists());
        assert!(Path::new("assets/models/spaceship.glb").exists());
        assert!(Path::new("assets/models/dyson_ring.glb").exists());
        assert!(Path::new("assets/models/comet_shard.glb").exists());
        assert!(Path::new("assets/textures/arena_grid.png").exists());
        assert!(Path::new("assets/textures/planet_blue.png").exists());
    }

    #[test]
    fn test_cylinder_and_lathe_outward_winding() {
        let cyl = create_cylinder(0.5, 0.5, 2.0, 12, [1.0, 1.0, 1.0, 1.0]);
        for tri in cyl.indices.chunks_exact(3) {
            let p0 = Vec3::from(cyl.positions[tri[0] as usize]);
            let p1 = Vec3::from(cyl.positions[tri[1] as usize]);
            let p2 = Vec3::from(cyl.positions[tri[2] as usize]);
            let face_n = (p1 - p0).cross(p2 - p0);
            let centroid = (p0 + p1 + p2) / 3.0;
            // For a convex cylinder centered at origin, face normal must point outward from origin
            assert!(face_n.dot(centroid) > 0.0, "Inward triangle on cylinder: {:?} dot {:?}", face_n, centroid);
        }

        for pts in [
            vec![[0.5, -1.0], [0.8, 0.0], [0.5, 1.0]],
            vec![[0.5, 1.0], [0.8, 0.0], [0.5, -1.0]],
        ] {
            let lathe = create_lathe(&pts, 12, [1.0, 1.0, 1.0, 1.0]);
            for tri in lathe.indices.chunks_exact(3) {
                let p0 = Vec3::from(lathe.positions[tri[0] as usize]);
                let p1 = Vec3::from(lathe.positions[tri[1] as usize]);
                let p2 = Vec3::from(lathe.positions[tri[2] as usize]);
                let face_n = (p1 - p0).cross(p2 - p0);
                let centroid_xz = Vec3::new((p0.x + p1.x + p2.x) / 3.0, 0.0, (p0.z + p1.z + p2.z) / 3.0);
                assert!(face_n.dot(centroid_xz) > 0.0, "Inward triangle on lathe: {:?} dot {:?}", face_n, centroid_xz);
            }
        }
    }

    #[test]
    fn test_mesh_operators_mirror_bevel_subdivide() {
        let mut m = create_box(1.0, 1.0, 1.0, [1.0; 4]);
        m.transform([1.5, 0.0, 0.0], [0.0; 3], [1.0; 3]);
        let orig_tris = m.indices.len() / 3;
        m.mirror_x();
        assert_eq!(m.indices.len() / 3, orig_tris * 2);

        let mut beveled = create_box(1.0, 1.0, 1.0, [1.0; 4]);
        beveled.bevel_mesh(0.08);
        assert!(beveled.indices.len() > 36);

        let mut sub = create_box(1.0, 1.0, 1.0, [1.0; 4]);
        sub.subdivide_mesh(3, true); // clamped to 2 iterations => 36 * 16 = 576 indices
        assert_eq!(sub.indices.len(), 36 * 16);
    }

    #[test]
    fn test_deformers_sweep_uv_and_ao_finite() {
        let base = create_box(0.5, 1.0, 0.5, [0.8, 0.85, 0.9, 1.0]);
        let tapered = taper_mesh(&base, "y", 0.35);
        let bent = bend_mesh(&tapered, "y", "x", 25.0);
        let inset = inset_extrude(&bent, [0.0, 0.0, 1.0], 0.5, 0.2, -0.1);
        let mut norm_m = normalize_mesh(&inset, 2.0);
        norm_m.auto_uv_box(1.0);
        norm_m.bake_vertex_ao(0.8, 0.3);

        assert!(!norm_m.positions.is_empty());
        assert_eq!(norm_m.positions.len(), norm_m.normals.len());
        assert_eq!(norm_m.positions.len(), norm_m.uvs.len());
        assert_eq!(norm_m.positions.len(), norm_m.colors.len());
        for i in 0..norm_m.positions.len() {
            assert!(norm_m.positions[i].iter().all(|v| v.is_finite()));
            assert!(norm_m.normals[i].iter().all(|v| v.is_finite()));
            assert!(norm_m.uvs[i].iter().all(|v| v.is_finite()));
            assert!(norm_m.colors[i].iter().all(|v| v.is_finite()));
        }
        let max_y = norm_m.positions.iter().fold(0.0_f32, |m, p| m.max(p[1]));
        let min_y = norm_m.positions.iter().fold(f32::INFINITY, |m, p| m.min(p[1]));
        assert!((min_y - 0.0).abs() < 1e-4);
        assert!((max_y - 2.0).abs() < 1e-3);

        let tube = sweep_tube(
            &[[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.5, 1.8, 0.3], [1.0, 2.0, 0.5]],
            &[0.12, 0.10, 0.08, 0.05],
            12,
            [0.4, 0.7, 0.9, 1.0],
        );
        assert!(!tube.positions.is_empty());
        assert!(!tube.indices.is_empty());
        assert_eq!(tube.positions.len(), tube.normals.len());
        assert_eq!(tube.positions.len(), tube.uvs.len());
        assert_eq!(tube.positions.len(), tube.colors.len());
        for i in 0..tube.positions.len() {
            assert!(tube.positions[i].iter().all(|v| v.is_finite()));
            assert!(tube.normals[i].iter().all(|v| v.is_finite()));
            assert!(tube.uvs[i].iter().all(|v| v.is_finite()));
            assert!(tube.colors[i].iter().all(|v| v.is_finite()));
        }
    }

    #[test]
    fn test_weld_autosmooth_arrays_loft_decimate_and_pipeline() {
        let mut b = create_box(0.5, 0.5, 0.5, [0.7, 0.7, 0.7, 1.0]);
        b.weld_vertices(0.001);
        assert_eq!(b.positions.len(), 8);
        b.auto_smooth(35.0);
        assert_eq!(b.indices.len(), 36);

        let mut arr_lin = create_box(0.2, 0.2, 0.2, [1.0; 4]);
        arr_lin.array_linear(4, [1.0, 0.0, 0.0]);
        assert_eq!(arr_lin.indices.len(), 36 * 4);

        let mut arr_rad = create_box(0.2, 0.2, 0.2, [1.0; 4]);
        arr_rad.array_radial(6, "y", 1.0);
        assert_eq!(arr_rad.indices.len(), 36 * 6);

        let r0 = vec![[-0.5, 0.0, -0.5], [0.5, 0.0, -0.5], [0.5, 0.0, 0.5], [-0.5, 0.0, 0.5]];
        let r1 = vec![[-0.3, 1.0, -0.3], [0.3, 1.0, -0.3], [0.3, 1.0, 0.3], [-0.3, 1.0, 0.3]];
        let loft = loft_profiles(&[r0, r1], true, [0.5, 0.8, 0.9, 1.0]);
        assert!(!loft.positions.is_empty());
        assert!(!loft.indices.is_empty());

        let mut hi = create_sphere(1.0, 24, 16, [1.0; 4]);
        let orig_tris = hi.indices.len() / 3;
        hi.decimate_mesh(120);
        assert!(hi.indices.len() / 3 < orig_tris);

        let recipe = ModelRecipe {
            name: "pipeline_test".to_string(),
            parts: vec![PartDef {
                name: "body".to_string(),
                primitive: "box".to_string(),
                points: None,
                points_3d: None,
                radii: None,
                ellipse_scale: None,
                rings: None,
                closed_caps: true,
                material: None,
                position: [0.0; 3],
                rotation_deg: [0.0; 3],
                scale: [1.0, 1.0, 1.0],
                color: [0.6, 0.7, 0.8, 1.0],
                mirror_x: false,
                mirror_z: false,
                custom_mesh: None,
                modifiers: vec![],
            }],
            sdf_nodes: vec![],
            global_modifiers: vec![
                ModifierDef::Bevel { width: 0.05 },
                ModifierDef::AutoSmooth { angle_deg: 35.0 },
                ModifierDef::AutoUv { uv_scale: 1.0 },
                ModifierDef::BakeAo { ao_strength: 0.7, bottom_darken: 0.3 },
                ModifierDef::Normalize { target_height: 1.8 },
            ],
            normalize_pivot: true,
        sdf_resolution: 40,
        };
        let built = recipe.build_mesh();
        assert!(!built.positions.is_empty());
        let max_y = built.positions.iter().fold(0.0_f32, |m, p| m.max(p[1]));
        assert!((max_y - 1.8).abs() < 1e-3);
    }

    #[test]
    fn test_pixar_modeling_elliptic_taubin_sss_and_multimat() {
        let mut s = create_sphere(0.6, 16, 12, [0.95, 0.78, 0.68, 1.0]);
        s.taubin_smooth(4, 0.5, -0.53);
        s.paint_sss_blush([0.0, 0.0, 0.5], 0.4, [0.95, 0.42, 0.38], 0.6);
        s.bake_vertex_ao_tinted(0.6, 0.2, [0.85, 0.35, 0.25]);
        assert!(s.positions.iter().all(|p| p.iter().all(|v| v.is_finite())));
        assert!(s.colors.iter().all(|c| c.iter().all(|v| v.is_finite())));

        let hair = sweep_tube_elliptic(
            &[[0.0, 0.0, 0.0], [0.2, 0.4, 0.1], [0.5, 0.6, 0.3]],
            &[0.14, 0.10, 0.03],
            [1.6, 0.5],
            12,
            [0.2, 0.15, 0.1, 1.0],
        );
        assert!(!hair.positions.is_empty());

        let recipe = ModelRecipe {
            name: "char_multi".to_string(),
            parts: vec![
                PartDef {
                    name: "hair_strand".to_string(),
                    primitive: "sweep_tube".to_string(),
                    points_3d: Some(vec![[0.0, 1.0, 0.0], [0.2, 1.2, 0.1]]),
                    radii: Some(vec![0.1, 0.03]),
                    ellipse_scale: Some([1.5, 0.6]),
                    material: Some(crate::glb_exporter::GlbMaterialDef {
                        roughness: 0.45,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                PartDef {
                    name: "collar".to_string(),
                    primitive: "loft".to_string(),
                    rings: Some(vec![
                        vec![[-0.2, 0.8, -0.2], [0.2, 0.8, -0.2], [0.2, 0.8, 0.2], [-0.2, 0.8, 0.2]],
                        vec![[-0.15, 0.95, -0.15], [0.15, 0.95, -0.15], [0.15, 0.95, 0.15], [-0.15, 0.95, 0.15]],
                    ]),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let subs = recipe.build_submeshes();
        assert_eq!(subs.len(), 2);
        assert!(subs[0].1.is_some());
        assert!(!subs[1].0.positions.is_empty());
    }
}

pub fn mirror_x(mesh: &ForgeMesh) -> ForgeMesh {
    let mut out = mesh.clone();
    out.mirror_x();
    out
}

pub fn bevel_mesh(mesh: &ForgeMesh, width: f32) -> ForgeMesh {
    let mut out = mesh.clone();
    out.bevel_mesh(width);
    out
}

pub fn subdivide_mesh(mesh: &ForgeMesh, iterations: u32, smooth: bool) -> ForgeMesh {
    let mut out = mesh.clone();
    out.subdivide_mesh(iterations, smooth);
    out
}

pub fn taper_mesh(mesh: &ForgeMesh, axis: &str, factor: f32) -> ForgeMesh {
    let mut out = mesh.clone();
    out.taper_mesh(axis, factor);
    out
}

pub fn bend_mesh(mesh: &ForgeMesh, axis: &str, bend_axis: &str, angle_deg: f32) -> ForgeMesh {
    let mut out = mesh.clone();
    out.bend_mesh(axis, bend_axis, angle_deg);
    out
}

pub fn inset_extrude(
    mesh: &ForgeMesh,
    normal_dir: [f32; 3],
    normal_threshold: f32,
    inset_amount: f32,
    extrude_depth: f32,
) -> ForgeMesh {
    let mut out = mesh.clone();
    out.inset_extrude(normal_dir, normal_threshold, inset_amount, extrude_depth);
    out
}

pub fn normalize_mesh(mesh: &ForgeMesh, target_height: f32) -> ForgeMesh {
    let mut out = mesh.clone();
    out.normalize_mesh(target_height);
    out
}

pub fn auto_uv_box(mesh: &ForgeMesh, uv_scale: f32) -> ForgeMesh {
    let mut out = mesh.clone();
    out.auto_uv_box(uv_scale);
    out
}

pub fn bake_vertex_ao(mesh: &ForgeMesh, ao_strength: f32, bottom_darken: f32) -> ForgeMesh {
    let mut out = mesh.clone();
    out.bake_vertex_ao(ao_strength, bottom_darken);
    out
}

pub fn sweep_tube(
    points: &[[f32; 3]],
    radii: &[f32],
    radial_segments: usize,
    color: [f32; 4],
) -> ForgeMesh {
    sweep_tube_elliptic(points, radii, [1.0, 1.0], radial_segments, color)
}

pub fn sweep_tube_elliptic(
    points: &[[f32; 3]],
    radii: &[f32],
    ellipse_scale: [f32; 2],
    radial_segments: usize,
    color: [f32; 4],
) -> ForgeMesh {
    let mut mesh = ForgeMesh::new();
    if points.len() < 2 {
        return mesh;
    }
    let segs = radial_segments.max(3);
    let default_r = radii.last().copied().unwrap_or(0.05).max(0.001);
    let ex = ellipse_scale[0].max(0.05);
    let ey = ellipse_scale[1].max(0.05);

    // Catmull-Rom subdivision for smooth curves when >= 3 control points
    let (smooth_pts, smooth_radii): (Vec<[f32; 3]>, Vec<f32>) = if points.len() >= 3 {
        let sub = 3usize;
        let mut out_p = Vec::with_capacity((points.len() - 1) * sub + 1);
        let mut out_r = Vec::with_capacity((points.len() - 1) * sub + 1);
        let n = points.len();
        for i in 0..(n - 1) {
            let p0 = Vec3::from(points[i.saturating_sub(1)]);
            let p1 = Vec3::from(points[i]);
            let p2 = Vec3::from(points[i + 1]);
            let p3 = Vec3::from(points[(i + 2).min(n - 1)]);
            let r1 = radii.get(i).copied().unwrap_or(default_r);
            let r2 = radii.get(i + 1).copied().unwrap_or(default_r);
            let steps = if i == n - 2 { sub + 1 } else { sub };
            for s in 0..steps {
                let t = s as f32 / sub as f32;
                let t2 = t * t;
                let t3 = t2 * t;
                let pos = 0.5 * ((2.0 * p1)
                    + (-p0 + p2) * t
                    + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                    + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3);
                out_p.push([pos.x, pos.y, pos.z]);
                out_r.push(r1 + (r2 - r1) * t);
            }
        }
        (out_p, out_r)
    } else {
        (
            points.to_vec(),
            (0..points.len()).map(|i| radii.get(i).copied().unwrap_or(default_r)).collect(),
        )
    };
    let points = &smooth_pts;
    let radii = &smooth_radii;
    let n_pts = points.len();

    let mut tangents = Vec::with_capacity(n_pts);
    for i in 0..n_pts {
        let dir = if i == 0 {
            Vec3::from(points[1]) - Vec3::from(points[0])
        } else if i == n_pts - 1 {
            Vec3::from(points[i]) - Vec3::from(points[i - 1])
        } else {
            Vec3::from(points[i + 1]) - Vec3::from(points[i - 1])
        };
        tangents.push(dir.normalize_or_zero());
    }

    let t0 = if tangents[0].length_squared() > 1e-6 { tangents[0] } else { Vec3::Y };
    let up_ref = if t0.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let mut normal_frame = t0.cross(up_ref).normalize_or_zero();
    let mut binormal_frame = t0.cross(normal_frame).normalize_or_zero();
    let start_normal = normal_frame;
    let start_binormal = binormal_frame;

    let mut ring_starts = Vec::with_capacity(n_pts);
    let mut arc_len = 0.0_f32;
    for i in 0..n_pts {
        let p = Vec3::from(points[i]);
        if i > 0 {
            arc_len += (p - Vec3::from(points[i - 1])).length();
            let prev_t = tangents[i - 1];
            let cur_t = if tangents[i].length_squared() > 1e-6 { tangents[i] } else { prev_t };
            let axis = prev_t.cross(cur_t);
            let axis_len = axis.length();
            if axis_len > 1e-5 {
                let angle = prev_t.dot(cur_t).clamp(-1.0, 1.0).acos();
                let rot = Mat3::from_axis_angle(axis / axis_len, angle);
                normal_frame = (rot * normal_frame).normalize_or_zero();
                binormal_frame = cur_t.cross(normal_frame).normalize_or_zero();
            }
        }
        let r = radii.get(i).copied().unwrap_or(default_r).max(0.001);
        let ring_base = mesh.positions.len() as u32;
        ring_starts.push(ring_base);
        for s in 0..=segs {
            let u = s as f32 / segs as f32;
            let theta = u * 2.0 * PI;
            let dir = (normal_frame * (theta.cos() * ex) + binormal_frame * (theta.sin() * ey)).normalize_or_zero();
            let offset = normal_frame * (theta.cos() * ex * r) + binormal_frame * (theta.sin() * ey * r);
            let pos = p + offset;
            mesh.positions.push([pos.x, pos.y, pos.z]);
            mesh.normals.push([dir.x, dir.y, dir.z]);
            mesh.uvs.push([u, arc_len]);
            mesh.colors.push(color);
        }
    }

    let stride = (segs + 1) as u32;
    for i in 0..(n_pts - 1) {
        let r0 = ring_starts[i];
        let r1 = ring_starts[i + 1];
        for s in 0..segs as u32 {
            let a = r0 + s;
            let b = r0 + s + 1;
            let c = r1 + s;
            let d = r1 + s + 1;
            mesh.indices.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }

    // Rounded hemispherical Start cap (3 rings)
    let p_start = Vec3::from(points[0]);
    let n_start = -t0;
    let r_start = radii.first().copied().unwrap_or(default_r).max(0.001);
    let mut prev_ring = ring_starts[0];
    for step in 1..=3 {
        let phi = (step as f32 / 3.0) * (PI * 0.5);
        let ring_r = r_start * phi.cos();
        let axial = n_start * (r_start * phi.sin() * 0.85);
        let cur_ring = mesh.positions.len() as u32;
        for s in 0..=segs {
            let theta = (s as f32 / segs as f32) * 2.0 * PI;
            let radial = start_normal * (theta.cos() * ex * ring_r) + start_binormal * (theta.sin() * ey * ring_r);
            let pos = p_start + axial + radial;
            let nrm = (axial + radial).normalize_or(n_start);
            mesh.positions.push([pos.x, pos.y, pos.z]);
            mesh.normals.push([nrm.x, nrm.y, nrm.z]);
            mesh.uvs.push([s as f32 / segs as f32, 0.0]);
            mesh.colors.push(color);
        }
        for s in 0..segs as u32 {
            let a = prev_ring + s;
            let b = prev_ring + s + 1;
            let c = cur_ring + s;
            let d = cur_ring + s + 1;
            mesh.indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
        prev_ring = cur_ring;
    }

    // Rounded hemispherical End cap (3 rings)
    let last = n_pts - 1;
    let p_end = Vec3::from(points[last]);
    let n_end = if tangents[last].length_squared() > 1e-6 { tangents[last] } else { t0 };
    let r_end = radii.get(last).copied().unwrap_or(default_r).max(0.001);
    let mut prev_end_ring = ring_starts[last];
    for step in 1..=3 {
        let phi = (step as f32 / 3.0) * (PI * 0.5);
        let ring_r = r_end * phi.cos();
        let axial = n_end * (r_end * phi.sin() * 0.85);
        let cur_ring = mesh.positions.len() as u32;
        for s in 0..=segs {
            let theta = (s as f32 / segs as f32) * 2.0 * PI;
            let radial = normal_frame * (theta.cos() * ex * ring_r) + binormal_frame * (theta.sin() * ey * ring_r);
            let pos = p_end + axial + radial;
            let nrm = (axial + radial).normalize_or(n_end);
            mesh.positions.push([pos.x, pos.y, pos.z]);
            mesh.normals.push([nrm.x, nrm.y, nrm.z]);
            mesh.uvs.push([s as f32 / segs as f32, 1.0]);
            mesh.colors.push(color);
        }
        for s in 0..segs as u32 {
            let a = prev_end_ring + s;
            let b = prev_end_ring + s + 1;
            let c = cur_ring + s;
            let d = cur_ring + s + 1;
            mesh.indices.extend_from_slice(&[a, b, c, b, d, c]);
        }
        prev_end_ring = cur_ring;
    }

    let _ = stride;
    mesh
}

pub fn weld_vertices(mesh: &ForgeMesh, epsilon: f32) -> ForgeMesh {
    let mut out = mesh.clone();
    out.weld_vertices(epsilon);
    out
}

pub fn auto_smooth(mesh: &ForgeMesh, angle_deg: f32) -> ForgeMesh {
    let mut out = mesh.clone();
    out.auto_smooth(angle_deg);
    out
}

pub fn array_linear(mesh: &ForgeMesh, count: usize, offset: [f32; 3]) -> ForgeMesh {
    let mut out = mesh.clone();
    out.array_linear(count, offset);
    out
}

pub fn array_radial(mesh: &ForgeMesh, count: usize, axis: &str, radius_offset: f32) -> ForgeMesh {
    let mut out = mesh.clone();
    out.array_radial(count, axis, radius_offset);
    out
}

pub fn decimate_mesh(mesh: &ForgeMesh, target_tris: usize) -> ForgeMesh {
    let mut out = mesh.clone();
    out.decimate_mesh(target_tris);
    out
}

pub fn loft_profiles(
    rings: &[Vec<[f32; 3]>],
    closed_caps: bool,
    color: [f32; 4],
) -> ForgeMesh {
    let mut mesh = ForgeMesh::new();
    if rings.len() < 2 {
        return mesh;
    }
    let segs = rings[0].len();
    if segs < 3 || rings.iter().any(|r| r.len() != segs) {
        return mesh;
    }

    let n_rings = rings.len();
    let mut ring_starts = Vec::with_capacity(n_rings);
    for (ri, ring) in rings.iter().enumerate() {
        let base = mesh.positions.len() as u32;
        ring_starts.push(base);
        let v = ri as f32 / (n_rings - 1) as f32;
        for s in 0..=segs {
            let p = ring[s % segs];
            let u = s as f32 / segs as f32;
            mesh.positions.push(p);
            mesh.normals.push([0.0, 1.0, 0.0]);
            mesh.uvs.push([u, v]);
            mesh.colors.push(color);
        }
    }

    for ri in 0..(n_rings - 1) {
        let r0 = ring_starts[ri];
        let r1 = ring_starts[ri + 1];
        for s in 0..segs as u32 {
            let a = r0 + s;
            let b = r0 + s + 1;
            let c = r1 + s;
            let d = r1 + s + 1;
            mesh.indices.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }

    if closed_caps {
        let add_cap = |m: &mut ForgeMesh, ring: &[[f32; 3]], flip: bool| {
            let mut center = Vec3::ZERO;
            for &p in ring {
                center += Vec3::from(p);
            }
            center /= ring.len() as f32;
            let c_idx = m.positions.len() as u32;
            m.positions.push([center.x, center.y, center.z]);
            m.normals.push([0.0, if flip { -1.0 } else { 1.0 }, 0.0]);
            m.uvs.push([0.5, 0.5]);
            m.colors.push(color);
            for (s, &p) in ring.iter().enumerate() {
                m.positions.push(p);
                m.normals.push([0.0, if flip { -1.0 } else { 1.0 }, 0.0]);
                m.uvs.push([s as f32 / ring.len() as f32, 0.5]);
                m.colors.push(color);
            }
            let n = ring.len() as u32;
            for s in 0..n {
                let next = (s + 1) % n;
                if flip {
                    m.indices.extend_from_slice(&[c_idx, c_idx + 1 + next, c_idx + 1 + s]);
                } else {
                    m.indices.extend_from_slice(&[c_idx, c_idx + 1 + s, c_idx + 1 + next]);
                }
            }
        };
        add_cap(&mut mesh, &rings[0], true);
        add_cap(&mut mesh, &rings[n_rings - 1], false);
    }

    mesh.recompute_normals(false);
    mesh
}

// ----------------------------------------------------------------------------
// Real-Time 3D Sculpting & Raycasting
// ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SculptBrush {
    Grab,
    Inflate,
    Smooth,
    Crease,
    Flatten,
    Pinch,
    ClayStrips,
    SnakeHook,
    PaintColor,
}

/// Möller-Trumbore ray-mesh intersection returning `(hit_pos, hit_normal, distance)`.
pub fn raycast_mesh(mesh: &ForgeMesh, ray_origin: Vec3, ray_dir: Vec3) -> Option<(Vec3, Vec3, f32)> {
    let dir = ray_dir.normalize_or_zero();
    if dir.length_squared() < 1e-8 || mesh.indices.len() < 3 {
        return None;
    }
    let mut best_t = f32::MAX;
    let mut best_normal = Vec3::Y;

    for tri in mesh.indices.chunks_exact(3) {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;
        if i0 >= mesh.positions.len() || i1 >= mesh.positions.len() || i2 >= mesh.positions.len() {
            continue;
        }
        let v0 = Vec3::from(mesh.positions[i0]);
        let v1 = Vec3::from(mesh.positions[i1]);
        let v2 = Vec3::from(mesh.positions[i2]);

        let e1 = v1 - v0;
        let e2 = v2 - v0;
        let pvec = dir.cross(e2);
        let det = e1.dot(pvec);
        if det.abs() < 1e-6 {
            continue;
        }
        let inv_det = 1.0 / det;
        let tvec = ray_origin - v0;
        let u = tvec.dot(pvec) * inv_det;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let qvec = tvec.cross(e1);
        let v = dir.dot(qvec) * inv_det;
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let t = e2.dot(qvec) * inv_det;
        if t > 0.001 && t < best_t {
            best_t = t;
            let mut n = e1.cross(e2).normalize_or_zero();
            if n.dot(-dir) < 0.0 {
                n = -n;
            }
            best_normal = n;
        }
    }

    if best_t < f32::MAX {
        Some((ray_origin + dir * best_t, best_normal, best_t))
    } else {
        None
    }
}

fn apply_sculpt_pass(
    mesh: &mut ForgeMesh,
    center: Vec3,
    normal: Vec3,
    drag_delta: Vec3,
    brush: SculptBrush,
    radius: f32,
    strength: f32,
    paint_color: [f32; 4],
) {
    let r = radius.max(0.02);
    let r_sq = r * r;

    let mut neighbor_avg: Vec<Vec3> = Vec::new();
    if brush == SculptBrush::Smooth {
        let n_verts = mesh.positions.len();
        let mut sums = vec![Vec3::ZERO; n_verts];
        let mut counts = vec![0u32; n_verts];
        for tri in mesh.indices.chunks_exact(3) {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a < n_verts && b < n_verts && c < n_verts {
                let pa = Vec3::from(mesh.positions[a]);
                let pb = Vec3::from(mesh.positions[b]);
                let pc = Vec3::from(mesh.positions[c]);
                sums[a] += pb + pc;
                counts[a] += 2;
                sums[b] += pa + pc;
                counts[b] += 2;
                sums[c] += pa + pb;
                counts[c] += 2;
            }
        }
        neighbor_avg = sums
            .into_iter()
            .zip(counts)
            .enumerate()
            .map(|(i, (s, cnt))| {
                if cnt > 0 {
                    s / cnt as f32
                } else {
                    Vec3::from(mesh.positions[i])
                }
            })
            .collect();
    }

    for (i, pos_arr) in mesh.positions.iter_mut().enumerate() {
        let p = Vec3::from(*pos_arr);
        let d_sq = (p - center).length_squared();
        if d_sq >= r_sq {
            continue;
        }
        let t = 1.0 - (d_sq / r_sq);
        let falloff = t * t;
        let w = falloff * strength;

        let new_p = match brush {
            SculptBrush::Grab => p + drag_delta * w,
            SculptBrush::Inflate => {
                let vn = if i < mesh.normals.len() {
                    Vec3::from(mesh.normals[i]).normalize_or_zero()
                } else {
                    normal
                };
                p + vn * (w * 0.04)
            }
            SculptBrush::Crease => {
                let to_c = (center - p) * (w * 0.15);
                p + to_c - normal * (w * 0.03)
            }
            SculptBrush::Smooth => p.lerp(neighbor_avg[i], w.clamp(0.0, 0.85)),
            SculptBrush::Flatten => {
                let plane_dist = (p - center).dot(normal);
                p - normal * (plane_dist * w.clamp(0.0, 0.75))
            }
            SculptBrush::Pinch => {
                // Pull vertices tangentially toward the brush center to sharpen creases/eyelids/lips
                let offset = center - p;
                let tangent_offset = offset - normal * offset.dot(normal);
                p + tangent_offset * (w * 0.28).clamp(0.0, 0.65)
            }
            SculptBrush::ClayStrips => {
                // Flat-topped clay build-up along hit normal (stylized cheeks, hair volume, brow ridges)
                let plateau = (t * 1.6).clamp(0.0, 1.0);
                let plane_dist = (p - center).dot(normal);
                let target_height = 0.032 * strength * plateau;
                let delta_h = (target_height - plane_dist).max(0.0) * (plateau * strength).clamp(0.0, 0.85);
                p + normal * delta_h
            }
            SculptBrush::SnakeHook => {
                // Pull out tendrils/hair strands along drag direction with tighter tip falloff
                let tip_w = (t * t * t).max(0.0) * (strength * 1.35);
                p + drag_delta * tip_w
            }
            SculptBrush::PaintColor => {
                if i < mesh.colors.len() {
                    let a = w.clamp(0.0, 1.0);
                    for k in 0..4 {
                        mesh.colors[i][k] = mesh.colors[i][k] * (1.0 - a) + paint_color[k] * a;
                    }
                }
                p
            }
        };
        *pos_arr = [new_p.x, new_p.y, new_p.z];
    }
}

/// Apply a 3D sculpting brush stroke to `mesh`, optionally mirrored across X=0.
pub fn apply_sculpt_brush(
    mesh: &mut ForgeMesh,
    hit_pos: Vec3,
    hit_normal: Vec3,
    drag_delta: Vec3,
    brush: SculptBrush,
    radius: f32,
    strength: f32,
    symmetry_x: bool,
    paint_color: [f32; 4],
) {
    apply_sculpt_pass(mesh, hit_pos, hit_normal, drag_delta, brush, radius, strength, paint_color);
    if symmetry_x && hit_pos.x.abs() > 0.01 {
        let m_pos = Vec3::new(-hit_pos.x, hit_pos.y, hit_pos.z);
        let m_norm = Vec3::new(-hit_normal.x, hit_normal.y, hit_normal.z);
        let m_delta = Vec3::new(-drag_delta.x, drag_delta.y, drag_delta.z);
        apply_sculpt_pass(mesh, m_pos, m_norm, m_delta, brush, radius, strength, paint_color);
    }
    if brush != SculptBrush::PaintColor {
        mesh.recompute_normals(false);
    }
}

/// Extract clean quad-topology wireframe edges from a triangle mesh, hiding internal quad diagonals.
/// Pairs adjacent triangles sharing an edge whose normals agree (`dot > 0.85`) and returns
/// unique boundary/quad edges slightly offset along vertex normals to avoid Z-fighting.
pub fn extract_quad_wireframe_edges(mesh: &ForgeMesh) -> Vec<([f32; 3], [f32; 3])> {
    let tri_count = mesh.indices.len() / 3;
    if tri_count == 0 || mesh.positions.is_empty() {
        return Vec::new();
    }

    let mut tri_normals: Vec<Vec3> = Vec::with_capacity(tri_count);
    for t in 0..tri_count {
        let i0 = mesh.indices[t * 3] as usize;
        let i1 = mesh.indices[t * 3 + 1] as usize;
        let i2 = mesh.indices[t * 3 + 2] as usize;
        if i0 >= mesh.positions.len() || i1 >= mesh.positions.len() || i2 >= mesh.positions.len() {
            tri_normals.push(Vec3::Y);
            continue;
        }
        let v0 = Vec3::from(mesh.positions[i0]);
        let v1 = Vec3::from(mesh.positions[i1]);
        let v2 = Vec3::from(mesh.positions[i2]);
        tri_normals.push((v1 - v0).cross(v2 - v0).normalize_or_zero());
    }

    let mut edge_to_tris: HashMap<(u32, u32), Vec<usize>> = HashMap::with_capacity(tri_count * 2);
    for t in 0..tri_count {
        let i0 = mesh.indices[t * 3];
        let i1 = mesh.indices[t * 3 + 1];
        let i2 = mesh.indices[t * 3 + 2];
        for (a, b) in [(i0, i1), (i1, i2), (i2, i0)] {
            let key = if a < b { (a, b) } else { (b, a) };
            edge_to_tris.entry(key).or_default().push(t);
        }
    }

    let mut paired = vec![false; tri_count];
    let mut hidden_diagonals: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();

    for t in 0..tri_count {
        if paired[t] {
            continue;
        }
        let i0 = mesh.indices[t * 3];
        let i1 = mesh.indices[t * 3 + 1];
        let i2 = mesh.indices[t * 3 + 2];
        let n0 = tri_normals[t];

        let mut best_partner: Option<(usize, (u32, u32), f32)> = None;
        for (a, b) in [(i0, i1), (i1, i2), (i2, i0)] {
            let key = if a < b { (a, b) } else { (b, a) };
            if let Some(tris) = edge_to_tris.get(&key) {
                for &other in tris {
                    if other == t || paired[other] {
                        continue;
                    }
                    let n1 = tri_normals[other];
                    if n0.dot(n1) > 0.85 {
                        let va = Vec3::from(mesh.positions[a as usize]);
                        let vb = Vec3::from(mesh.positions[b as usize]);
                        let edge_len_sq = (vb - va).length_squared();
                        let bonus = if other == t + 1 { 1.15 } else { 1.0 };
                        let score = edge_len_sq * bonus;
                        if best_partner.map(|(_, _, s)| score > s).unwrap_or(true) {
                            best_partner = Some((other, key, score));
                        }
                    }
                }
            }
        }
        if let Some((partner, diag_key, _)) = best_partner {
            paired[t] = true;
            paired[partner] = true;
            hidden_diagonals.insert(diag_key);
        }
    }

    let mut out = Vec::with_capacity(edge_to_tris.len());
    for (&key, _) in &edge_to_tris {
        if hidden_diagonals.contains(&key) {
            continue;
        }
        let a = key.0 as usize;
        let b = key.1 as usize;
        if a >= mesh.positions.len() || b >= mesh.positions.len() {
            continue;
        }
        let na = mesh.normals.get(a).copied().map(Vec3::from).unwrap_or(Vec3::ZERO);
        let nb = mesh.normals.get(b).copied().map(Vec3::from).unwrap_or(Vec3::ZERO);
        let pa = Vec3::from(mesh.positions[a]) + na * 0.0018;
        let pb = Vec3::from(mesh.positions[b]) + nb * 0.0018;
        out.push(([pa.x, pa.y, pa.z], [pb.x, pb.y, pb.z]));
    }
    out
}

/// Catmull-Clark style quad subdivision on a `ForgeMesh` (recovers coplanar quads and subdivides cleanly).
pub fn subdivide_mesh_quads(mesh: &mut ForgeMesh, iterations: u32) {
    let iters = iterations.min(2);
    for _ in 0..iters {
        let tri_count = mesh.indices.len() / 3;
        if tri_count == 0 {
            return;
        }
        let mut tri_normals: Vec<Vec3> = Vec::with_capacity(tri_count);
        for t in 0..tri_count {
            let i0 = mesh.indices[t * 3] as usize;
            let i1 = mesh.indices[t * 3 + 1] as usize;
            let i2 = mesh.indices[t * 3 + 2] as usize;
            let v0 = Vec3::from(mesh.positions[i0]);
            let v1 = Vec3::from(mesh.positions[i1]);
            let v2 = Vec3::from(mesh.positions[i2]);
            tri_normals.push((v1 - v0).cross(v2 - v0).normalize_or_zero());
        }
        let mut edge_to_tris: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        for t in 0..tri_count {
            let [i0, i1, i2] = [mesh.indices[t * 3], mesh.indices[t * 3 + 1], mesh.indices[t * 3 + 2]];
            for (a, b) in [(i0, i1), (i1, i2), (i2, i0)] {
                let key = if a < b { (a, b) } else { (b, a) };
                edge_to_tris.entry(key).or_default().push(t);
            }
        }

        let mut paired = vec![false; tri_count];
        let mut faces: Vec<Vec<usize>> = Vec::with_capacity(tri_count);
        for t in 0..tri_count {
            if paired[t] {
                continue;
            }
            let tri = [mesh.indices[t * 3], mesh.indices[t * 3 + 1], mesh.indices[t * 3 + 2]];
            let n0 = tri_normals[t];
            let mut best: Option<(usize, (u32, u32), f32)> = None;
            for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
                let key = if a < b { (a, b) } else { (b, a) };
                if let Some(list) = edge_to_tris.get(&key) {
                    for &o in list {
                        if o == t || paired[o] {
                            continue;
                        }
                        if n0.dot(tri_normals[o]) > 0.85 {
                            let va = Vec3::from(mesh.positions[a as usize]);
                            let vb = Vec3::from(mesh.positions[b as usize]);
                            let sc = (vb - va).length_squared() * if o == t + 1 { 1.15 } else { 1.0 };
                            if best.map(|(_, _, bs)| sc > bs).unwrap_or(true) {
                                best = Some((o, key, sc));
                            }
                        }
                    }
                }
            }
            if let Some((o, diag, _)) = best {
                paired[t] = true;
                paired[o] = true;
                let otri = [mesh.indices[o * 3], mesh.indices[o * 3 + 1], mesh.indices[o * 3 + 2]];
                let opp_t = tri.iter().copied().find(|&v| v != diag.0 && v != diag.1).unwrap_or(tri[0]);
                let opp_o = otri.iter().copied().find(|&v| v != diag.0 && v != diag.1).unwrap_or(otri[0]);
                let (e0, e1) = if tri[0] == opp_t {
                    (tri[1], tri[2])
                } else if tri[1] == opp_t {
                    (tri[2], tri[0])
                } else {
                    (tri[0], tri[1])
                };
                faces.push(vec![opp_t as usize, e0 as usize, opp_o as usize, e1 as usize]);
            } else {
                paired[t] = true;
                faces.push(vec![tri[0] as usize, tri[1] as usize, tri[2] as usize]);
            }
        }

        let v_len = mesh.positions.len();
        let mut face_points: Vec<Vec3> = Vec::with_capacity(faces.len());
        let mut face_uvs: Vec<[f32; 2]> = Vec::with_capacity(faces.len());
        let mut face_cols: Vec<[f32; 4]> = Vec::with_capacity(faces.len());
        let mut vert_faces: Vec<Vec<usize>> = vec![Vec::new(); v_len];
        let mut edge_faces: HashMap<(usize, usize), Vec<usize>> = HashMap::new();

        for (fi, f) in faces.iter().enumerate() {
            let mut p_sum = Vec3::ZERO;
            let mut uv_sum = [0.0f32; 2];
            let mut c_sum = [0.0f32; 4];
            let n = f.len() as f32;
            for k in 0..f.len() {
                let vi = f[k];
                let vj = f[(k + 1) % f.len()];
                p_sum += Vec3::from(mesh.positions[vi]);
                if vi < mesh.uvs.len() {
                    uv_sum[0] += mesh.uvs[vi][0];
                    uv_sum[1] += mesh.uvs[vi][1];
                }
                if vi < mesh.colors.len() {
                    for c in 0..4 {
                        c_sum[c] += mesh.colors[vi][c];
                    }
                }
                vert_faces[vi].push(fi);
                let ek = if vi < vj { (vi, vj) } else { (vj, vi) };
                edge_faces.entry(ek).or_default().push(fi);
            }
            face_points.push(p_sum / n);
            face_uvs.push([uv_sum[0] / n, uv_sum[1] / n]);
            face_cols.push([c_sum[0] / n, c_sum[1] / n, c_sum[2] / n, c_sum[3] / n]);
        }

        let mut vert_edges: Vec<Vec<(usize, usize)>> = vec![Vec::new(); v_len];
        let mut edge_points: HashMap<(usize, usize), (Vec3, [f32; 2], [f32; 4])> = HashMap::with_capacity(edge_faces.len());
        for (&ek @ (a, b), flist) in &edge_faces {
            vert_edges[a].push(ek);
            vert_edges[b].push(ek);
            let pa = Vec3::from(mesh.positions[a]);
            let pb = Vec3::from(mesh.positions[b]);
            let pos = if flist.len() == 2 {
                (pa + pb + face_points[flist[0]] + face_points[flist[1]]) * 0.25
            } else {
                (pa + pb) * 0.5
            };
            let uv = [
                (mesh.uvs.get(a).map(|u| u[0]).unwrap_or(0.0) + mesh.uvs.get(b).map(|u| u[0]).unwrap_or(0.0)) * 0.5,
                (mesh.uvs.get(a).map(|u| u[1]).unwrap_or(0.0) + mesh.uvs.get(b).map(|u| u[1]).unwrap_or(0.0)) * 0.5,
            ];
            let ca = mesh.colors.get(a).copied().unwrap_or([1.0; 4]);
            let cb = mesh.colors.get(b).copied().unwrap_or([1.0; 4]);
            let col = [(ca[0] + cb[0]) * 0.5, (ca[1] + cb[1]) * 0.5, (ca[2] + cb[2]) * 0.5, (ca[3] + cb[3]) * 0.5];
            edge_points.insert(ek, (pos, uv, col));
        }

        let mut new_verts: Vec<Vec3> = Vec::with_capacity(v_len);
        for vi in 0..v_len {
            let p = Vec3::from(mesh.positions[vi]);
            let n = vert_faces[vi].len();
            let m = vert_edges[vi].len();
            if n >= 3 && n == m {
                let nf = n as f32;
                let f_avg: Vec3 = vert_faces[vi].iter().map(|&fi| face_points[fi]).sum::<Vec3>() / nf;
                let r_avg: Vec3 = vert_edges[vi]
                    .iter()
                    .map(|&(a, b)| (Vec3::from(mesh.positions[a]) + Vec3::from(mesh.positions[b])) * 0.5)
                    .sum::<Vec3>()
                    / nf;
                new_verts.push((f_avg + r_avg * 2.0 + p * (nf - 3.0)) / nf);
            } else {
                new_verts.push(p);
            }
        }

        let mut out_pos: Vec<[f32; 3]> = new_verts.iter().map(|v| [v.x, v.y, v.z]).collect();
        let mut out_uv: Vec<[f32; 2]> = mesh.uvs.clone();
        if out_uv.len() < v_len {
            out_uv.resize(v_len, [0.0, 0.0]);
        }
        let mut out_col: Vec<[f32; 4]> = mesh.colors.clone();
        if out_col.len() < v_len {
            out_col.resize(v_len, [1.0; 4]);
        }

        let face_base = out_pos.len();
        for (fi, fp) in face_points.iter().enumerate() {
            out_pos.push([fp.x, fp.y, fp.z]);
            out_uv.push(face_uvs[fi]);
            out_col.push(face_cols[fi]);
        }

        let mut edge_idx_map: HashMap<(usize, usize), u32> = HashMap::with_capacity(edge_points.len());
        for (&ek, (ep, euv, ecol)) in &edge_points {
            let idx = out_pos.len() as u32;
            out_pos.push([ep.x, ep.y, ep.z]);
            out_uv.push(*euv);
            out_col.push(*ecol);
            edge_idx_map.insert(ek, idx);
        }

        let mut out_indices: Vec<u32> = Vec::with_capacity(faces.len() * 24);
        for (fi, f) in faces.iter().enumerate() {
            let fp_idx = (face_base + fi) as u32;
            let k_len = f.len();
            for k in 0..k_len {
                let v_curr = f[k];
                let v_next = f[(k + 1) % k_len];
                let v_prev = f[(k + k_len - 1) % k_len];
                let ek_next = if v_curr < v_next { (v_curr, v_next) } else { (v_next, v_curr) };
                let ek_prev = if v_prev < v_curr { (v_prev, v_curr) } else { (v_curr, v_prev) };
                let e_next = edge_idx_map[&ek_next];
                let e_prev = edge_idx_map[&ek_prev];
                out_indices.extend_from_slice(&[v_curr as u32, e_next, fp_idx, v_curr as u32, fp_idx, e_prev]);
            }
        }

        mesh.positions = out_pos;
        mesh.uvs = out_uv;
        mesh.colors = out_col;
        mesh.indices = out_indices;
        mesh.normals = vec![[0.0, 1.0, 0.0]; mesh.positions.len()];
        mesh.recompute_normals(false);
    }
}

// ----------------------------------------------------------------------------
// Stylized Character Bust Preset (Sculpt-ready with PBR Materials)
// ----------------------------------------------------------------------------

pub fn preset_character_bust() -> ModelRecipe {
    let skin_mat = crate::glb_exporter::GlbMaterialDef {
        base_color: [0.92, 0.72, 0.60, 1.0],
        metallic: 0.0,
        roughness: 0.48,
        ..Default::default()
    };
    let lips_mat = crate::glb_exporter::GlbMaterialDef {
        base_color: [0.85, 0.45, 0.43, 1.0],
        metallic: 0.0,
        roughness: 0.22,
        ..Default::default()
    };
    let eye_mat = crate::glb_exporter::GlbMaterialDef {
        base_color: [0.22, 0.28, 0.14, 1.0],
        metallic: 0.0,
        roughness: 0.04,
        ..Default::default()
    };
    let hair_mat = crate::glb_exporter::GlbMaterialDef {
        base_color: [0.18, 0.11, 0.08, 1.0],
        metallic: 0.05,
        roughness: 0.34,
        ..Default::default()
    };

    ModelRecipe {
        name: "character_bust".to_string(),
        parts: vec![
            PartDef {
                name: "head_cranium".into(),
                primitive: "sphere".into(),
                position: [0.0, 1.32, 0.0],
                scale: [0.68, 0.82, 0.74],
                color: [0.92, 0.72, 0.60, 1.0],
                material: Some(skin_mat.clone()),
                modifiers: vec![
                    ModifierDef::Subdivide { iterations: 1, smooth: true },
                    ModifierDef::Taper { factor: -0.22, axis: "y".into() },
                ],
                ..Default::default()
            },
            PartDef {
                name: "jaw_chin".into(),
                primitive: "sphere".into(),
                position: [0.0, 1.04, 0.08],
                scale: [0.46, 0.42, 0.50],
                color: [0.92, 0.72, 0.60, 1.0],
                material: Some(skin_mat.clone()),
                modifiers: vec![ModifierDef::Subdivide { iterations: 1, smooth: true }],
                ..Default::default()
            },
            PartDef {
                name: "neck_shoulders".into(),
                primitive: "lathe".into(),
                points: Some(vec![
                    [0.0, 0.0], [0.58, 0.02], [0.48, 0.18], [0.22, 0.32],
                    [0.19, 0.56], [0.21, 0.72], [0.0, 0.74],
                ]),
                position: [0.0, 0.44, -0.02],
                scale: [1.0, 1.0, 0.78],
                color: [0.90, 0.70, 0.58, 1.0],
                material: Some(skin_mat.clone()),
                modifiers: vec![ModifierDef::Subdivide { iterations: 1, smooth: true }],
                ..Default::default()
            },
            PartDef {
                name: "nose".into(),
                primitive: "capsule".into(),
                position: [0.0, 1.24, 0.36],
                rotation_deg: [-18.0, 0.0, 0.0],
                scale: [0.16, 0.22, 0.18],
                color: [0.94, 0.68, 0.56, 1.0],
                material: Some(skin_mat.clone()),
                ..Default::default()
            },
            PartDef {
                name: "lips".into(),
                primitive: "torus".into(),
                position: [0.0, 1.07, 0.31],
                rotation_deg: [75.0, 0.0, 0.0],
                scale: [0.20, 0.14, 0.12],
                color: [0.85, 0.45, 0.43, 1.0],
                material: Some(lips_mat),
                ..Default::default()
            },
            PartDef {
                name: "eye_iris".into(),
                primitive: "sphere".into(),
                position: [0.14, 1.32, 0.30],
                scale: [0.11, 0.11, 0.11],
                color: [0.24, 0.30, 0.14, 1.0],
                material: Some(eye_mat),
                mirror_x: true,
                ..Default::default()
            },
            PartDef {
                name: "eyebrow".into(),
                primitive: "capsule".into(),
                position: [0.15, 1.41, 0.31],
                rotation_deg: [0.0, -12.0, 82.0],
                scale: [0.06, 0.16, 0.05],
                color: [0.18, 0.11, 0.08, 1.0],
                material: Some(hair_mat.clone()),
                mirror_x: true,
                ..Default::default()
            },
            PartDef {
                name: "ear".into(),
                primitive: "sphere".into(),
                position: [0.34, 1.26, -0.02],
                rotation_deg: [0.0, 15.0, -10.0],
                scale: [0.07, 0.16, 0.11],
                color: [0.90, 0.68, 0.56, 1.0],
                material: Some(skin_mat),
                mirror_x: true,
                ..Default::default()
            },
            PartDef {
                name: "hair_crown".into(),
                primitive: "sphere".into(),
                position: [0.0, 1.41, -0.04],
                scale: [0.74, 0.72, 0.79],
                color: [0.18, 0.11, 0.08, 1.0],
                material: Some(hair_mat.clone()),
                modifiers: vec![ModifierDef::Subdivide { iterations: 1, smooth: true }],
                ..Default::default()
            },
            PartDef {
                name: "hair_side_sweep".into(),
                primitive: "sweep_tube".into(),
                points_3d: Some(vec![
                    [0.02, 1.72, 0.10],
                    [0.24, 1.62, 0.18],
                    [0.36, 1.38, 0.08],
                    [0.32, 1.10, -0.14],
                ]),
                radii: Some(vec![0.07, 0.09, 0.08, 0.05]),
                ellipse_scale: Some([1.4, 0.65]),
                color: [0.18, 0.11, 0.08, 1.0],
                material: Some(hair_mat),
                mirror_x: true,
                ..Default::default()
            },
        ],
        sdf_nodes: Vec::new(),
        global_modifiers: vec![
            ModifierDef::AutoSmooth { angle_deg: 55.0 },
            ModifierDef::BakeAoTinted {
                ao_strength: 0.45,
                bottom_darken: 0.18,
                cavity_tint: [0.75, 0.35, 0.28],
            },
        ],
        normalize_pivot: true,
        sdf_resolution: 40,
    }
}

pub fn preset_chibi_bunny() -> ModelRecipe {
    let vinyl_white = crate::glb_exporter::GlbMaterialDef {
        base_color: [0.97, 0.96, 0.95, 1.0],
        metallic: 0.0,
        roughness: 0.46,
        ..Default::default()
    };
    let pink_mat = crate::glb_exporter::GlbMaterialDef {
        base_color: [0.94, 0.64, 0.68, 1.0],
        metallic: 0.0,
        roughness: 0.42,
        ..Default::default()
    };
    let eye_lilac = crate::glb_exporter::GlbMaterialDef {
        base_color: [0.76, 0.66, 0.90, 1.0],
        metallic: 0.0,
        roughness: 0.04,
        ..Default::default()
    };
    let carrot_mat = crate::glb_exporter::GlbMaterialDef {
        base_color: [0.95, 0.48, 0.14, 1.0],
        metallic: 0.0,
        roughness: 0.42,
        ..Default::default()
    };
    let leaf_mat = crate::glb_exporter::GlbMaterialDef {
        base_color: [0.46, 0.72, 0.24, 1.0],
        metallic: 0.0,
        roughness: 0.50,
        ..Default::default()
    };

    ModelRecipe {
        name: "chibi_bunny".to_string(),
        parts: vec![
            // Smooth chubby head (welded lathe + Subdivide for zero vertical seam)
            PartDef {
                name: "head".into(),
                primitive: "lathe".into(),
                points: Some(vec![
                    [0.0, 0.0], [0.24, 0.03], [0.40, 0.12], [0.45, 0.23],
                    [0.42, 0.37], [0.35, 0.51], [0.21, 0.61], [0.0, 0.64],
                ]),
                position: [0.0, 0.66, 0.0],
                scale: [1.05, 1.0, 0.92],
                color: [0.97, 0.96, 0.95, 1.0],
                material: Some(vinyl_white.clone()),
                modifiers: vec![
                    ModifierDef::Weld { epsilon: 0.001 },
                    ModifierDef::Subdivide { iterations: 1, smooth: true },
                ],
                ..Default::default()
            },
            // Chubby seated torso (overlaps cleanly into head, welded + subdivided)
            PartDef {
                name: "torso".into(),
                primitive: "lathe".into(),
                points: Some(vec![
                    [0.0, 0.0], [0.34, 0.05], [0.40, 0.24], [0.34, 0.48], [0.25, 0.66], [0.0, 0.72],
                ]),
                position: [0.0, 0.05, 0.0],
                scale: [1.02, 1.0, 0.94],
                color: [0.97, 0.96, 0.95, 1.0],
                material: Some(vinyl_white.clone()),
                modifiers: vec![
                    ModifierDef::Weld { epsilon: 0.001 },
                    ModifierDef::Subdivide { iterations: 1, smooth: true },
                ],
                ..Default::default()
            },
            // Eye socket soft shadow (embedded flush in face)
            PartDef {
                name: "eye_socket".into(),
                primitive: "sphere".into(),
                position: [0.19, 0.98, 0.29],
                scale: [0.18, 0.22, 0.09],
                color: [0.85, 0.81, 0.87, 1.0],
                material: Some(vinyl_white.clone()),
                mirror_x: true,
                ..Default::default()
            },
            // Glossy lilac eyes
            PartDef {
                name: "eye".into(),
                primitive: "sphere".into(),
                position: [0.19, 0.98, 0.32],
                scale: [0.15, 0.19, 0.09],
                color: [0.76, 0.66, 0.90, 1.0],
                material: Some(eye_lilac),
                mirror_x: true,
                ..Default::default()
            },
            // Pink nose (seated flush on face surface)
            PartDef {
                name: "nose".into(),
                primitive: "sphere".into(),
                position: [0.0, 0.89, 0.375],
                scale: [0.095, 0.065, 0.06],
                color: [0.94, 0.64, 0.68, 1.0],
                material: Some(pink_mat.clone()),
                ..Default::default()
            },
            // Cute "W" smile (embedded flush on face)
            PartDef {
                name: "mouth_smile".into(),
                primitive: "sweep_tube".into(),
                points_3d: Some(vec![
                    [0.0, 0.875, 0.372],
                    [0.0, 0.84, 0.372],
                    [0.036, 0.825, 0.365],
                    [0.068, 0.842, 0.35],
                ]),
                radii: Some(vec![0.008, 0.008, 0.008, 0.006]),
                color: [0.68, 0.58, 0.62, 1.0],
                material: Some(vinyl_white.clone()),
                mirror_x: true,
                ..Default::default()
            },
            // Floppy outer ears (smooth Catmull-Rom + rounded dome caps)
            PartDef {
                name: "ear_outer".into(),
                primitive: "sweep_tube".into(),
                points_3d: Some(vec![
                    [0.18, 1.27, 0.0],
                    [0.41, 1.29, 0.02],
                    [0.55, 0.99, 0.05],
                    [0.57, 0.65, 0.07],
                    [0.51, 0.43, 0.08],
                ]),
                radii: Some(vec![0.075, 0.105, 0.13, 0.12, 0.08]),
                ellipse_scale: Some([0.45, 1.05]),
                color: [0.97, 0.96, 0.95, 1.0],
                material: Some(vinyl_white.clone()),
                mirror_x: true,
                ..Default::default()
            },
            // Pink inner ears
            PartDef {
                name: "ear_inner".into(),
                primitive: "sweep_tube".into(),
                points_3d: Some(vec![
                    [0.42, 1.17, 0.048],
                    [0.53, 0.91, 0.085],
                    [0.51, 0.55, 0.112],
                ]),
                radii: Some(vec![0.055, 0.082, 0.062]),
                ellipse_scale: Some([0.36, 0.95]),
                color: [0.94, 0.64, 0.68, 1.0],
                material: Some(pink_mat),
                mirror_x: true,
                ..Default::default()
            },
            // Arms hugging carrot
            PartDef {
                name: "arm".into(),
                primitive: "sweep_tube".into(),
                points_3d: Some(vec![
                    [0.24, 0.58, 0.04],
                    [0.32, 0.43, 0.20],
                    [0.12, 0.40, 0.34],
                ]),
                radii: Some(vec![0.09, 0.08, 0.075]),
                color: [0.97, 0.96, 0.95, 1.0],
                material: Some(vinyl_white.clone()),
                mirror_x: true,
                ..Default::default()
            },
            // Paw fingers gripping carrot
            PartDef {
                name: "paw_fingers".into(),
                primitive: "sphere".into(),
                position: [0.105, 0.42, 0.35],
                scale: [0.055, 0.045, 0.055],
                color: [0.97, 0.96, 0.95, 1.0],
                material: Some(vinyl_white.clone()),
                mirror_x: true,
                ..Default::default()
            },
            PartDef {
                name: "paw_fingers_lower".into(),
                primitive: "sphere".into(),
                position: [0.105, 0.375, 0.345],
                scale: [0.055, 0.045, 0.055],
                color: [0.97, 0.96, 0.95, 1.0],
                material: Some(vinyl_white.clone()),
                mirror_x: true,
                ..Default::default()
            },
            // Seated feet (welded + subdivided for zero seam)
            PartDef {
                name: "foot".into(),
                primitive: "capsule".into(),
                position: [0.22, 0.11, 0.24],
                rotation_deg: [82.0, -18.0, 0.0],
                scale: [0.26, 0.30, 0.22],
                color: [0.97, 0.96, 0.95, 1.0],
                material: Some(vinyl_white.clone()),
                mirror_x: true,
                modifiers: vec![
                    ModifierDef::Weld { epsilon: 0.001 },
                    ModifierDef::Subdivide { iterations: 1, smooth: true },
                ],
                ..Default::default()
            },
            // Fluffy tail
            PartDef {
                name: "tail".into(),
                primitive: "sphere".into(),
                position: [0.0, 0.18, -0.35],
                scale: [0.20, 0.20, 0.20],
                color: [0.97, 0.96, 0.95, 1.0],
                material: Some(vinyl_white),
                ..Default::default()
            },
            // Carrot body (welded + subdivided smooth)
            PartDef {
                name: "carrot_body".into(),
                primitive: "lathe".into(),
                points: Some(vec![
                    [0.0, 0.0], [0.055, 0.08], [0.115, 0.25], [0.135, 0.41], [0.08, 0.49], [0.0, 0.51],
                ]),
                position: [-0.02, 0.17, 0.32],
                rotation_deg: [10.0, 0.0, -14.0],
                color: [0.96, 0.48, 0.13, 1.0],
                material: Some(carrot_mat.clone()),
                modifiers: vec![
                    ModifierDef::Weld { epsilon: 0.001 },
                    ModifierDef::Subdivide { iterations: 1, smooth: true },
                ],
                ..Default::default()
            },
            // Carrot groove detail lines
            PartDef {
                name: "carrot_groove_top".into(),
                primitive: "sweep_tube".into(),
                points_3d: Some(vec![[-0.02, 0.48, 0.42], [0.04, 0.48, 0.44], [0.09, 0.47, 0.42]]),
                radii: Some(vec![0.008, 0.010, 0.008]),
                color: [0.78, 0.33, 0.06, 1.0],
                material: Some(carrot_mat.clone()),
                ..Default::default()
            },
            PartDef {
                name: "carrot_groove_mid".into(),
                primitive: "sweep_tube".into(),
                points_3d: Some(vec![[-0.04, 0.37, 0.40], [0.01, 0.37, 0.42], [0.06, 0.36, 0.40]]),
                radii: Some(vec![0.007, 0.009, 0.007]),
                color: [0.78, 0.33, 0.06, 1.0],
                material: Some(carrot_mat),
                ..Default::default()
            },
            // Carrot leaves (3 fanned leaves)
            PartDef {
                name: "carrot_leaf_center".into(),
                primitive: "capsule".into(),
                position: [0.045, 0.69, 0.34],
                rotation_deg: [8.0, 0.0, -12.0],
                scale: [0.07, 0.18, 0.07],
                color: [0.46, 0.74, 0.22, 1.0],
                material: Some(leaf_mat.clone()),
                ..Default::default()
            },
            PartDef {
                name: "carrot_leaf_left".into(),
                primitive: "capsule".into(),
                position: [-0.01, 0.68, 0.34],
                rotation_deg: [8.0, 0.0, 14.0],
                scale: [0.065, 0.15, 0.065],
                color: [0.46, 0.74, 0.22, 1.0],
                material: Some(leaf_mat.clone()),
                ..Default::default()
            },
            PartDef {
                name: "carrot_leaf_right".into(),
                primitive: "capsule".into(),
                position: [0.10, 0.67, 0.34],
                rotation_deg: [8.0, 0.0, -34.0],
                scale: [0.065, 0.15, 0.065],
                color: [0.46, 0.74, 0.22, 1.0],
                material: Some(leaf_mat),
                ..Default::default()
            },
        ],
        sdf_nodes: Vec::new(),
        global_modifiers: vec![
            ModifierDef::AutoSmooth { angle_deg: 180.0 },
            ModifierDef::BakeAoTinted {
                ao_strength: 0.32,
                bottom_darken: 0.10,
                cavity_tint: [0.78, 0.74, 0.80],
            },
        ],
        normalize_pivot: true,
        sdf_resolution: 40,
    }
}

#[cfg(test)]
mod sculpt_tests {
    use super::*;

    #[test]
    fn test_raycast_and_sculpt_brush() {
        let mut mesh = create_sphere(0.5, 12, 8, [1.0; 4]);
        let hit = raycast_mesh(&mesh, Vec3::new(0.0, 0.0, 2.0), Vec3::new(0.0, 0.0, -1.0));
        assert!(hit.is_some());
        let (pos, norm, dist) = hit.unwrap();
        assert!((dist - 1.5).abs() < 0.1);
        assert!(norm.z > 0.5);

        let before = mesh.positions.clone();
        apply_sculpt_brush(
            &mut mesh,
            pos,
            norm,
            Vec3::new(0.0, 0.0, 0.2),
            SculptBrush::Grab,
            0.35,
            1.0,
            false,
            [1.0; 4],
        );
        assert_ne!(mesh.positions, before);

        apply_sculpt_brush(
            &mut mesh,
            pos,
            norm,
            Vec3::ZERO,
            SculptBrush::PaintColor,
            0.35,
            1.0,
            false,
            [0.9, 0.2, 0.3, 1.0],
        );
        assert!(mesh.colors.iter().any(|c| c[1] < 0.9 && c[2] < 0.9));
    }

    #[test]
    fn test_character_bust_and_chibi_bunny_presets() {
        for recipe in [preset_character_bust(), preset_chibi_bunny()] {
            let submeshes = recipe.build_submeshes();
            for (idx, (sm, _)) in submeshes.iter().enumerate() {
                let nan_n = sm.normals.iter().filter(|n| n.iter().any(|x| !x.is_finite())).count();
                let nan_p = sm.positions.iter().filter(|p| p.iter().any(|x| !x.is_finite())).count();
                let (mut mn, mut mx) = ([f32::MAX; 3], [f32::MIN; 3]);
                for p in &sm.positions {
                    for k in 0..3 { mn[k] = mn[k].min(p[k]); mx[k] = mx[k].max(p[k]); }
                }
                assert_eq!(nan_p, 0, "NaN positions in {} part {}", recipe.name, idx);
                assert_eq!(nan_n, 0, "NaN normals in {} part {}", recipe.name, idx);
                assert!(mx[0] - mn[0] > 0.01 && mx[1] - mn[1] > 0.01, "Zero-size part {} in {}", idx, recipe.name);
            }
            let expected_subs = recipe.parts.len() + if recipe.sdf_nodes.is_empty() { 0 } else { 1 };
            assert_eq!(submeshes.len(), expected_subs);
            let full = recipe.build_mesh();
            assert!(full.positions.len() > 200);
            assert!(full.indices.len() > 300);
            // Verify mirrored sweep_tube parts produce both -X and +X geometry
            assert!(full.positions.iter().any(|p| p[0] < -0.4));
            assert!(full.positions.iter().any(|p| p[0] > 0.4));
        }
    }

    #[test]
    fn test_quad_wireframe_and_catmull_clark_subdivide() {
        // Single quad (2 coplanar triangles): 4 outer edges, 1 internal diagonal hidden
        let mut quad = ForgeMesh {
            positions: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            colors: vec![[1.0; 4]; 4],
            indices: vec![0, 1, 2, 0, 2, 3],
        };

        let edges = extract_quad_wireframe_edges(&quad);
        assert_eq!(edges.len(), 4, "Internal quad diagonal must be hidden");

        // Catmull-Clark 1 iteration turns 1 quad into 4 quads (8 triangles = 24 indices)
        subdivide_mesh_quads(&mut quad, 1);
        assert_eq!(quad.indices.len(), 24);
        assert_eq!(quad.positions.len(), 9);
        let sub_edges = extract_quad_wireframe_edges(&quad);
        assert_eq!(sub_edges.len(), 12, "4x4 quad grid has 12 quad edges without diagonals");
    }
}
