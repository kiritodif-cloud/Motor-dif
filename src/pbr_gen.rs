use image::{ImageBuffer, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

pub const PBR_TEX_SIZE: u32 = 512;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PbrTextureResult {
    pub albedo_path: String,
    pub normal_path: String,
    pub roughness_path: String,
    pub preset: String,
    pub size: u32,
}

#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

#[inline]
fn hash_2d_periodic(ix: i32, iy: i32, period: i32, seed: u32) -> f32 {
    let wx = ix.rem_euclid(period) as u32;
    let wy = iy.rem_euclid(period) as u32;
    let h = hash_u32(wx.wrapping_mul(374_761_393) ^ wy.wrapping_mul(668_265_263) ^ seed.wrapping_mul(1_442_695_041));
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

#[inline]
fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn tileable_value_noise(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    let x = u * period as f32;
    let y = v * period as f32;
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = smoothstep(x - x0 as f32);
    let fy = smoothstep(y - y0 as f32);

    let v00 = hash_2d_periodic(x0, y0, period, seed);
    let v10 = hash_2d_periodic(x0 + 1, y0, period, seed);
    let v01 = hash_2d_periodic(x0, y0 + 1, period, seed);
    let v11 = hash_2d_periodic(x0 + 1, y0 + 1, period, seed);

    let a = v00 + (v10 - v00) * fx;
    let b = v01 + (v11 - v01) * fx;
    a + (b - a) * fy
}

fn tileable_fbm(u: f32, v: f32, base_period: i32, octaves: u32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut norm = 0.0;
    let mut period = base_period.max(1);
    for o in 0..octaves {
        sum += tileable_value_noise(u, v, period, seed.wrapping_add(o * 97)) * amp;
        norm += amp;
        amp *= 0.5;
        period *= 2;
    }
    if norm > 0.0 { sum / norm } else { 0.5 }
}

fn tileable_voronoi(u: f32, v: f32, cells: i32, seed: u32) -> f32 {
    let x = u * cells as f32;
    let y = v * cells as f32;
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let mut min_dist = 10.0_f32;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let cx = xi + dx;
            let cy = yi + dy;
            let jx = hash_2d_periodic(cx, cy, cells, seed);
            let jy = hash_2d_periodic(cx, cy, cells, seed ^ 0x9e37_79b9);
            let px = cx as f32 + jx;
            let py = cy as f32 + jy;
            let d = ((x - px) * (x - px) + (y - py) * (y - py)).sqrt();
            if d < min_dist {
                min_dist = d;
            }
        }
    }
    min_dist.clamp(0.0, 1.0)
}

fn sample_preset(preset: &str, u: f32, v: f32, base_color: [f32; 3], seed: u32) -> ([f32; 3], f32, f32) {
    let fbm = tileable_fbm(u, v, 8, 4, seed);
    let micro = tileable_fbm(u, v, 32, 2, seed.wrapping_add(313));
    match preset.trim().to_lowercase().as_str() {
        "kevlar_tactical" => {
            let freq = 48.0 * std::f32::consts::TAU;
            let cell_u = (u * 48.0).floor() as i32;
            let cell_v = (v * 48.0).floor() as i32;
            let checker = (cell_u + cell_v).rem_euclid(2) == 0;
            let weave = if checker { (u * freq).sin() } else { (v * freq).sin() };
            let h = 0.5 + 0.32 * weave + 0.18 * (fbm - 0.5);
            let shade = 0.72 + 0.28 * h;
            let alb = [base_color[0] * shade, base_color[1] * shade, base_color[2] * shade];
            let rough = (0.42 + 0.22 * (1.0 - weave.abs()) + 0.1 * (micro - 0.5)).clamp(0.15, 0.92);
            (alb, h, rough)
        }
        "woven_fabric" => {
            let freq = 32.0 * std::f32::consts::TAU;
            let wx = (u * freq).sin();
            let wy = (v * freq).sin();
            let h = 0.5 + 0.22 * wx + 0.22 * wy + 0.16 * (fbm - 0.5);
            let shade = 0.78 + 0.22 * h;
            let alb = [base_color[0] * shade, base_color[1] * shade, base_color[2] * shade];
            let rough = (0.72 + 0.18 * (fbm - 0.5) + 0.08 * (1.0 - (wx * wy).abs())).clamp(0.45, 0.98);
            (alb, h, rough)
        }
        "brushed_metal" => {
            let streak = tileable_value_noise(u * 0.25, v * 4.0, 32, seed);
            let fine = tileable_value_noise(u * 0.5, v * 8.0, 64, seed.wrapping_add(17));
            let h = 0.5 + 0.28 * (streak - 0.5) + 0.14 * (fine - 0.5);
            let shade = 0.84 + 0.20 * streak;
            let alb = [base_color[0] * shade, base_color[1] * shade, base_color[2] * shade];
            let rough = (0.20 + 0.16 * streak + 0.08 * fine).clamp(0.08, 0.55);
            (alb, h, rough)
        }
        "organic_ground" => {
            let vor = tileable_voronoi(u, v, 16, seed.wrapping_add(91));
            let pebble = (1.0 - vor * 2.2).clamp(0.0, 1.0);
            let h = (0.48 * fbm + 0.34 * micro + 0.18 * pebble).clamp(0.0, 1.0);
            let shade = (0.84 + 0.22 * h).clamp(0.75, 1.04);
            let alb = [base_color[0] * shade, base_color[1] * shade, base_color[2] * shade];
            let rough = (0.80 + 0.16 * (1.0 - fbm)).clamp(0.70, 0.97);
            (alb, h, rough)
        }
        "water_ripples" => {
            let w1 = (u * 6.0 * std::f32::consts::TAU + fbm * 2.5).sin() * 0.5 + 0.5;
            let w2 = (v * 8.0 * std::f32::consts::TAU - micro * 2.0).cos() * 0.5 + 0.5;
            let h = (0.45 * w1 + 0.35 * w2 + 0.20 * fbm).clamp(0.0, 1.0);
            let alb = [base_color[0], base_color[1], base_color[2]];
            let rough = (0.08 + 0.08 * h).clamp(0.05, 0.22);
            (alb, h, rough)
        }
        _ => {
            // "worn_concrete" default
            let vor = tileable_voronoi(u, v, 12, seed.wrapping_add(77));
            let pit = if vor < 0.18 { (0.18 - vor) * 2.5 } else { 0.0 };
            let h = (0.55 * fbm + 0.25 * micro - 0.30 * pit).clamp(0.0, 1.0);
            let shade = 0.72 + 0.34 * h - 0.12 * pit;
            let alb = [base_color[0] * shade, base_color[1] * shade, base_color[2] * shade];
            let rough = (0.68 + 0.24 * (1.0 - fbm) + 0.12 * pit).clamp(0.45, 0.98);
            (alb, h, rough)
        }
    }
}

pub fn generate_pbr_texture_maps(
    name: &str,
    preset: &str,
    base_color: [f32; 3],
    seed: u32,
) -> Result<PbrTextureResult, String> {
    let clean_name = crate::path_safety::validate_name(name, &[])?;
    let albedo_rel = crate::path_safety::validate_relative(&format!("assets/textures/{}_albedo.png", clean_name), &["png"])?;
    let normal_rel = crate::path_safety::validate_relative(&format!("assets/textures/{}_normal.png", clean_name), &["png"])?;
    let rough_rel = crate::path_safety::validate_relative(&format!("assets/textures/{}_roughness.png", clean_name), &["png"])?;

    let w = PBR_TEX_SIZE;
    let h = PBR_TEX_SIZE;
    let mut albedo_img: RgbaImage = ImageBuffer::new(w, h);
    let mut rough_img: RgbaImage = ImageBuffer::new(w, h);
    let mut normal_img: RgbaImage = ImageBuffer::new(w, h);
    let mut heights = vec![0.0_f32; (w * h) as usize];

    for y in 0..h {
        let v = y as f32 / h as f32;
        for x in 0..w {
            let u = x as f32 / w as f32;
            let (alb, height, rough) = sample_preset(preset, u, v, base_color, seed);
            heights[(y * w + x) as usize] = height;
            let to_u8 = |c: f32| -> u8 { (c.clamp(0.0, 1.0) * 255.0).round() as u8 };
            albedo_img.put_pixel(x, y, Rgba([to_u8(alb[0]), to_u8(alb[1]), to_u8(alb[2]), 255]));
            let r_u8 = to_u8(rough);
            // Store roughness in G channel (and R/B for grayscale preview) per glTF metallic-roughness convention
            rough_img.put_pixel(x, y, Rgba([255, r_u8, 0, 255]));
        }
    }

    // 3x3 Sobel filter with periodic wrap-around for seamless tileable normal maps
    let strength = 3.5_f32;
    let sample_h = |ix: i32, iy: i32| -> f32 {
        let wx = ix.rem_euclid(w as i32) as usize;
        let wy = iy.rem_euclid(h as i32) as usize;
        heights[wy * w as usize + wx]
    };
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let tl = sample_h(x - 1, y - 1);
            let t  = sample_h(x,     y - 1);
            let tr = sample_h(x + 1, y - 1);
            let l  = sample_h(x - 1, y);
            let r  = sample_h(x + 1, y);
            let bl = sample_h(x - 1, y + 1);
            let b  = sample_h(x,     y + 1);
            let br = sample_h(x + 1, y + 1);

            let dx = (tr + 2.0 * r + br) - (tl + 2.0 * l + bl);
            let dy = (bl + 2.0 * b + br) - (tl + 2.0 * t + tr);
            let nx = -dx * strength;
            let ny = -dy * strength;
            let nz = 1.0_f32;
            let inv_len = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt();
            let to_n = |v: f32| -> u8 { ((v * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8 };
            normal_img.put_pixel(x as u32, y as u32, Rgba([to_n(nx * inv_len), to_n(ny * inv_len), to_n(nz * inv_len), 255]));
        }
    }

    let albedo_abs = crate::path_safety::resolve_relative(&albedo_rel)?;
    let normal_abs = crate::path_safety::resolve_relative(&normal_rel)?;
    let rough_abs = crate::path_safety::resolve_relative(&rough_rel)?;
    if let Some(parent) = albedo_abs.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    albedo_img.save_with_format(&albedo_abs, image::ImageFormat::Png)
        .map_err(|e| format!("Failed to save albedo PNG: {}", e))?;
    normal_img.save_with_format(&normal_abs, image::ImageFormat::Png)
        .map_err(|e| format!("Failed to save normal PNG: {}", e))?;
    rough_img.save_with_format(&rough_abs, image::ImageFormat::Png)
        .map_err(|e| format!("Failed to save roughness PNG: {}", e))?;

    Ok(PbrTextureResult {
        albedo_path: albedo_rel,
        normal_path: normal_rel,
        roughness_path: rough_rel,
        preset: preset.to_string(),
        size: PBR_TEX_SIZE,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn test_pbr_gen_path_traversal_rejected() {
        assert!(generate_pbr_texture_maps("../evil", "worn_concrete", [0.5; 3], 1).is_err());
        assert!(generate_pbr_texture_maps("sub/evil", "worn_concrete", [0.5; 3], 1).is_err());
    }

    #[test]
    fn test_pbr_gen_all_presets_512x512() {
        for preset in ["kevlar_tactical", "woven_fabric", "brushed_metal", "worn_concrete"] {
            let name = format!("test_pbr_{}", preset);
            let res = generate_pbr_texture_maps(&name, preset, [0.4, 0.45, 0.5], 42)
                .expect("PBR generation should succeed");
            assert_eq!(res.size, 512);
            for rel in [&res.albedo_path, &res.normal_path, &res.roughness_path] {
                let p = Path::new(rel);
                assert!(p.exists(), "Expected generated map {}", rel);
                let img = image::open(p).expect("Valid PNG");
                assert_eq!((img.width(), img.height()), (512, 512));
                let _ = std::fs::remove_file(p);
            }
        }
    }
}
