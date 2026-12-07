use glam::{EulerRot, Mat4, Quat, Vec3};
use hecs::{Entity, World};

use crate::ecs::Transform;

/// Geometric collision shape anchored to a skeleton bone (e.g. Head, Neck, Chest).
#[derive(Debug, Clone)]
pub enum ColliderShape {
    Sphere {
        offset: Vec3,
        radius: f32,
    },
    Capsule {
        offset: Vec3,
        tail: Vec3,
        radius: f32,
    },
}

#[derive(Debug, Clone)]
pub struct SpringCollider {
    pub node_entity: Entity,
    pub skel_idx: Option<usize>,
    pub shape: ColliderShape,
    /// Cached world-space positions at the start of the frame
    pub world_start: Vec3,
    pub world_end: Vec3,
    pub world_radius: f32,
}

#[derive(Debug, Clone)]
pub struct SpringSegment {
    pub head_entity: Entity,
    pub parent_entity: Option<Entity>,
    pub head_skel_idx: Option<usize>,
    pub parent_skel_idx: Option<usize>,
    pub initial_local_rot: Quat,
    /// Normalized direction toward child/tip in local space of `head_entity`
    pub bone_axis: Vec3,
    /// Segment length in local space
    pub bone_length: f32,
    /// Tip position in world space (current & previous frame for Verlet integration)
    pub current_tail: Vec3,
    pub prev_tail: Vec3,
    /// VRM physical parameters
    pub stiffness: f32,
    pub drag_force: f32,
    pub gravity_power: f32,
    pub gravity_dir: Vec3,
    pub hit_radius: f32,
    /// Indices into `VrmSpringRig::colliders` affecting this segment
    pub collider_indices: Vec<usize>,
}

pub type SpringChain = SpringSegment;

/// Precomputed topological node entry for zero-allocation world matrix cascade.
#[derive(Debug, Clone)]
pub struct SkeletonNodeCache {
    pub entity: Entity,
    pub parent_idx: Option<usize>,
    pub world_mat: Mat4,
}

/// Component attached to the VRM avatar root entity.
#[derive(Debug, Default, Clone)]
pub struct VrmSpringRig {
    pub colliders: Vec<SpringCollider>,
    pub segments: Vec<SpringSegment>,
    pub skeleton_nodes: Vec<SkeletonNodeCache>,
    pub wind_force: Vec3,
    pub initialized: bool,
}

#[inline]
pub fn quat_from_transform(tf: &Transform) -> Quat {
    Quat::from_euler(EulerRot::YXZ, tf.rotation.y, tf.rotation.x, tf.rotation.z)
}

#[inline]
pub fn set_transform_quat(tf: &mut Transform, rot: Quat) {
    let (ry, rx, rz) = rot.normalize().to_euler(EulerRot::YXZ);
    tf.rotation = Vec3::new(rx, ry, rz);
}

#[inline]
fn get_node_world_mat(rig: &VrmSpringRig, world: &World, skel_idx: Option<usize>, entity: Entity) -> Mat4 {
    if let Some(idx) = skel_idx {
        if let Some(node) = rig.skeleton_nodes.get(idx) {
            return node.world_mat;
        }
    }
    world
        .get::<&Transform>(entity)
        .map(|tf| tf.matrix())
        .unwrap_or(Mat4::IDENTITY)
}

fn update_skeleton_cache(rig: &mut VrmSpringRig, world: &World) {
    for i in 0..rig.skeleton_nodes.len() {
        let entity = rig.skeleton_nodes[i].entity;
        let parent_idx = rig.skeleton_nodes[i].parent_idx;
        let local_mat = world
            .get::<&Transform>(entity)
            .map(|tf| tf.matrix())
            .unwrap_or(Mat4::IDENTITY);
        let parent_world = parent_idx
            .and_then(|pi| rig.skeleton_nodes.get(pi))
            .map(|p| p.world_mat)
            .unwrap_or(Mat4::IDENTITY);
        rig.skeleton_nodes[i].world_mat = parent_world * local_mat;
    }
}

/// Resets `current_tail` and `prev_tail` to the rest pose without sudden velocity spikes.
pub fn reset_spring_bones(rig: &mut VrmSpringRig, world: &World) {
    // Restore initial local rotations first so rest pose is accurate
    for seg in &rig.segments {
        if let Ok(mut tf) = world.get::<&mut Transform>(seg.head_entity) {
            set_transform_quat(&mut tf, seg.initial_local_rot);
        }
    }

    update_skeleton_cache(rig, world);

    for seg in &mut rig.segments {
        let world_mat = if let Some(idx) = seg.head_skel_idx {
            rig.skeleton_nodes
                .get(idx)
                .map(|n| n.world_mat)
                .unwrap_or(Mat4::IDENTITY)
        } else if let Some(parent) = seg.parent_entity {
            let p_mat = world
                .get::<&Transform>(parent)
                .map(|tf| tf.matrix())
                .unwrap_or(Mat4::IDENTITY);
            let h_mat = world
                .get::<&Transform>(seg.head_entity)
                .map(|tf| tf.matrix())
                .unwrap_or(Mat4::IDENTITY);
            p_mat * h_mat
        } else {
            world
                .get::<&Transform>(seg.head_entity)
                .map(|tf| tf.matrix())
                .unwrap_or(Mat4::IDENTITY)
        };

        let head_pos = world_mat.transform_point3(Vec3::ZERO);
        let tail_local = seg.bone_axis * seg.bone_length;
        let tail_world = world_mat.transform_point3(tail_local);

        if (tail_world - head_pos).length_squared() < 1e-8 {
            seg.current_tail = head_pos + Vec3::new(0.0, -0.07, 0.0);
        } else {
            seg.current_tail = tail_world;
        }
        seg.prev_tail = seg.current_tail;
    }
    rig.initialized = true;
}

/// Zero-allocation Verlet SpringBone simulation system.
/// Should be called once per frame before rendering / computing joint matrices.
pub fn update_spring_bones_system(world: &mut World, raw_dt: f32) {
    let dt = raw_dt.clamp(0.0001, 0.033);

    for rig in world.query::<&mut VrmSpringRig>().iter() {
        if rig.segments.is_empty() {
            continue;
        }

        if !rig.initialized {
            reset_spring_bones(rig, world);
        } else {
            update_skeleton_cache(rig, world);
        }

        // 1. Update collider world-space bounds
        for i in 0..rig.colliders.len() {
            let node_entity = rig.colliders[i].node_entity;
            let skel_idx = rig.colliders[i].skel_idx;
            let mat = get_node_world_mat(rig, world, skel_idx, node_entity);
            let scale = extract_uniform_scale(&mat);
            let col = &mut rig.colliders[i];
            match col.shape {
                ColliderShape::Sphere { offset, radius } => {
                    col.world_start = mat.transform_point3(offset);
                    col.world_end = col.world_start;
                    col.world_radius = radius * scale;
                }
                ColliderShape::Capsule {
                    offset,
                    tail,
                    radius,
                } => {
                    col.world_start = mat.transform_point3(offset);
                    col.world_end = mat.transform_point3(tail);
                    col.world_radius = radius * scale;
                }
            }
        }

        let wind = rig.wind_force;

        // 2. Solve each segment in topological order (parent -> child)
        for seg_idx in 0..rig.segments.len() {
            let (
                head_entity,
                parent_entity,
                head_skel_idx,
                parent_skel_idx,
                initial_local_rot,
                bone_axis,
                bone_length,
                current_tail,
                prev_tail,
                stiffness,
                drag_force,
                gravity_power,
                gravity_dir,
                hit_radius,
            ) = {
                let s = &rig.segments[seg_idx];
                (
                    s.head_entity,
                    s.parent_entity,
                    s.head_skel_idx,
                    s.parent_skel_idx,
                    s.initial_local_rot,
                    s.bone_axis,
                    s.bone_length,
                    s.current_tail,
                    s.prev_tail,
                    s.stiffness,
                    s.drag_force,
                    s.gravity_power,
                    s.gravity_dir,
                    s.hit_radius,
                )
            };

            let parent_world_mat = if let Some(p_idx) = parent_skel_idx {
                rig.skeleton_nodes
                    .get(p_idx)
                    .map(|n| n.world_mat)
                    .unwrap_or(Mat4::IDENTITY)
            } else if let Some(parent) = parent_entity {
                world
                    .get::<&Transform>(parent)
                    .map(|t| t.matrix())
                    .unwrap_or(Mat4::IDENTITY)
            } else {
                Mat4::IDENTITY
            };

            let (parent_scale, parent_world_rot, _) =
                parent_world_mat.to_scale_rotation_translation();
            let uniform_scale = ((parent_scale.x + parent_scale.y + parent_scale.z) / 3.0).max(1e-5);
            let world_bone_length = bone_length * uniform_scale;

            let head_local_pos = match world.get::<&Transform>(head_entity) {
                Ok(t) => t.position,
                Err(_) => continue,
            };

            let head_world_pos = parent_world_mat.transform_point3(head_local_pos);
            let rest_world_rot = (parent_world_rot * initial_local_rot).normalize();
            let rest_world_dir = (rest_world_rot * bone_axis).normalize_or(Vec3::NEG_Y);

            // Step A: Verlet integration (inertia + stiffness + gravity + wind)
            let damping = 1.0 - drag_force.clamp(0.0, 1.0);
            let inertia = (current_tail - prev_tail) * damping;
            let stiffness_force = rest_world_dir * (stiffness * dt);
            let external_force = (gravity_dir * gravity_power + wind) * dt;

            let mut next_tail = current_tail + inertia + stiffness_force + external_force;

            // Step B: Constrain to bone length
            next_tail = constrain_length(head_world_pos, next_tail, world_bone_length, rest_world_dir);

            // Step C: Resolve sphere & capsule collisions and re-constrain length (up to 4 iterations for convergence)
            for _iter in 0..4 {
                let mut any_hit = false;
                for &col_idx in &rig.segments[seg_idx].collider_indices {
                    if let Some(col) = rig.colliders.get(col_idx) {
                        let closest = match col.shape {
                            ColliderShape::Sphere { .. } => col.world_start,
                            ColliderShape::Capsule { .. } => {
                                closest_point_on_segment(col.world_start, col.world_end, next_tail)
                            }
                        };

                        let min_dist = hit_radius * uniform_scale + col.world_radius;
                        let delta = next_tail - closest;
                        let dist_sq = delta.length_squared();

                        if dist_sq < min_dist * min_dist {
                            any_hit = true;
                            let dist = dist_sq.sqrt();
                            let push_dir = if dist > 1e-5 {
                                delta / dist
                            } else {
                                rest_world_dir
                            };
                            next_tail = closest + push_dir * min_dist;
                            next_tail = constrain_length(
                                head_world_pos,
                                next_tail,
                                world_bone_length,
                                rest_world_dir,
                            );
                        }
                    }
                }
                if !any_hit {
                    break;
                }
            }

            // Step D: Compute new local rotation and cascade world matrix to child bones
            let to_dir = (next_tail - head_world_pos).normalize_or(rest_world_dir);
            let delta_world_rot = Quat::from_rotation_arc(rest_world_dir, to_dir);
            let new_world_rot = (delta_world_rot * rest_world_rot).normalize();
            let new_local_rot = (parent_world_rot.inverse() * new_world_rot).normalize();

            if let Ok(mut head_tf) = world.get::<&mut Transform>(head_entity) {
                set_transform_quat(&mut head_tf, new_local_rot);
                if let Some(h_idx) = head_skel_idx {
                    if let Some(node) = rig.skeleton_nodes.get_mut(h_idx) {
                        node.world_mat = parent_world_mat * head_tf.matrix();
                    }
                }
            }

            let seg_mut = &mut rig.segments[seg_idx];
            seg_mut.prev_tail = current_tail;
            seg_mut.current_tail = next_tail;
        }
    }
}

#[inline]
fn constrain_length(origin: Vec3, tip: Vec3, length: f32, fallback_dir: Vec3) -> Vec3 {
    let dir = (tip - origin).normalize_or(fallback_dir);
    origin + dir * length
}

#[inline]
fn closest_point_on_segment(a: Vec3, b: Vec3, p: Vec3) -> Vec3 {
    let ab = b - a;
    let len_sq = ab.length_squared();
    if len_sq < 1e-8 {
        return a;
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    a + ab * t
}

#[inline]
fn extract_uniform_scale(mat: &Mat4) -> f32 {
    let sx = mat.x_axis.truncate().length();
    let sy = mat.y_axis.truncate().length();
    let sz = mat.z_axis.truncate().length();
    (sx + sy + sz) / 3.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_spring_bone_gravity_and_sphere_collision() {
        let mut world = World::new();

        // Head bone at origin, pointing along +Z initially (so gravity -Y pulls it downward)
        let head_ent = world.spawn((Transform::from_xyz(0.0, 1.0, 0.0),));
        // Sphere collider directly below head at (0, 0.65, 0) with radius 0.25
        let collider_ent = world.spawn((Transform::from_xyz(0.0, 0.65, 0.0),));

        let bone_length = 0.4;
        let hit_radius = 0.05;
        let collider_radius = 0.25;

        let rig = VrmSpringRig {
            colliders: vec![SpringCollider {
                node_entity: collider_ent,
                skel_idx: None,
                shape: ColliderShape::Sphere {
                    offset: Vec3::ZERO,
                    radius: collider_radius,
                },
                world_start: Vec3::ZERO,
                world_end: Vec3::ZERO,
                world_radius: collider_radius,
            }],
            segments: vec![SpringSegment {
                head_entity: head_ent,
                parent_entity: None,
                head_skel_idx: None,
                parent_skel_idx: None,
                initial_local_rot: Quat::IDENTITY,
                bone_axis: Vec3::Z, // Rest pose points forward (+Z)
                bone_length,
                current_tail: Vec3::ZERO,
                prev_tail: Vec3::ZERO,
                stiffness: 0.0,
                drag_force: 0.2,
                gravity_power: 1.0,
                gravity_dir: Vec3::NEG_Y,
                hit_radius,
                collider_indices: vec![0],
            }],
            skeleton_nodes: Vec::new(),
            wind_force: Vec3::ZERO,
            initialized: false,
        };

        let avatar_ent = world.spawn((rig,));

        // Step simulation for 30 frames at 60Hz
        for _ in 0..30 {
            update_spring_bones_system(&mut world, 1.0 / 60.0);
        }

        let rig_ref = world.get::<&VrmSpringRig>(avatar_ent).unwrap();
        let seg = &rig_ref.segments[0];
        let head_pos = Vec3::new(0.0, 1.0, 0.0);
        let collider_center = Vec3::new(0.0, 0.65, 0.0);

        // 1. Verify gravity pulled tail downward (-Y) from initial y=1.0
        assert!(
            seg.current_tail.y < 1.0,
            "Expected tail to fall toward -Y under gravity, got y={}",
            seg.current_tail.y
        );

        // 2. Verify bone length remained constant
        let actual_len = (seg.current_tail - head_pos).length();
        assert!(
            (actual_len - bone_length).abs() < 1e-4,
            "Bone length drifted: expected {}, got {}",
            bone_length,
            actual_len
        );

        // 3. Verify tail did not penetrate the sphere collider
        let dist_to_collider = (seg.current_tail - collider_center).length();
        let min_allowed = hit_radius + collider_radius - 1e-4;
        assert!(
            dist_to_collider >= min_allowed,
            "Tail penetrated sphere collider: dist={} < min_allowed={}",
            dist_to_collider,
            min_allowed
        );
    }
}
