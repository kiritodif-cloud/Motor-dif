# Motor-dif — Agent & LLM Quick Reference Guide

## quickstart
- Execution lifecycle & rules:
  - `on_update(entity, dt)`: Called each frame during `PlayMode::Play`. `entity.x/y/z` (pos), `entity.rx/ry/rz` (Euler rot in RADIANS, not degrees! full turn = 6.283), `entity.sx/sy/sz` (scale). Method: `entity:apply_force(fx,fy,fz)`, `entity:apply_impulse(ix,iy,iz)`.
  - Init idiom: `local init=false; function on_update(e,dt) if not init then init=true; on_init(e) end ... end`.
  - Player-First Rule: Always spawn a player controller with `forge_spawn_controller({ controller_type: "fps"|"third_person"|"top_down"|"vehicle" })` before asking the user to test the scene.
  - Button callbacks: Define `function my_click() ... end` globally; referenced by name in `ui_button`.
  - File rule: Never overwrite `assets/scene.json` unless asked. Save new projects to `assets/<name>.json` and `assets/scripts/<name>.lua`, then load with `load_scene`.
  - Standalone & Export: Running with `game_config.json` auto-boots cleanly in Standalone Mode without editor chrome. Press `F11` to toggle fullscreen. Export anytime via `export_game` or `File -> Export Game...`.
  - Visual Quality Rules:
    - NEVER use `set_hud_text` for game HUDs. Always use `ui_panel`, `ui_bar`, `ui_label`, `ui_button` from `lua_ui`.
    - Use Texture Forge (`forge_create_texture`), Asset Forge (`forge_create_model`), Procedural Rig (`forge_create_rigged_character`), and VFX Forge (`forge_spawn_vfx`) instead of plain untextured grey blocks.
    - Safe lighting & bloom: `bloom_intensity: 0.25..0.45`, `bloom_threshold: 0.8`, `exposure: 1.0`. Avoid `emissive > 0.2` on large grounds/buildings to prevent washed-out white overexposure. Use gentle fog (`fog_density: 0.002..0.008`).
  - Cleanup rule: When resetting game state in scripts, always call `ui_clear()`, `clear_timers()`, and `clear_events()`.
- Mini Example: `function on_update(e,dt) e.x=e.x+5*dt; ui_panel("bg","top_left",16,16,160,42,0.1,0.12,0.16,0.85); ui_label("txt","top_left",28,28,"Score:"..score,14,0.4,0.9,1) end`

## scene_json
```json
{
  "camera": { "mode": "3d", "position": [0, 5, 12], "target": [0, 1, 0], "ortho_size": 10.0 },
  "post_process": { "bloom_enabled": true, "bloom_intensity": 0.35, "bloom_threshold": 0.8, "vignette_intensity": 0.35, "exposure": 1.0 },
  "environment": { "sky_mode": "gradient", "zenith_color": [0.07, 0.08, 0.12], "horizon_color": [0.13, 0.15, 0.21], "fog_color": [0.07, 0.08, 0.12], "fog_density": 0.005, "time_of_day": 12.0 },
  "entities": [
    {
      "id": "player", "mesh": "cube", "position": [0, 1, 0], "rotation": [0, 0, 0], "scale": [1, 1, 1],
      "color": [0.2, 0.7, 1.0, 1.0], "emissive": 0.15, "fresnel_color": [0.4, 0.8, 1.0], "fresnel_power": 2.5,
      "blend_mode": "opaque", "parent": null, "script": "assets/scripts/player.lua",
      "uv_scale": [1, 1],
      "pbr_material": { "normal_map": null, "metallic_roughness_map": null, "emissive_map": null, "metallic": 0.0, "roughness": 0.5, "normal_scale": 1.0, "emissive_intensity": 1.0 },
      "physics": { "body": "dynamic", "collider": "cuboid", "mass": 1.0, "restitution": 0.2, "is_sensor": false },
      "point_light": { "color": [0.3, 0.8, 1.0], "intensity": 2.5, "radius": 8.0 },
      "spot_light": { "color": [1.0, 0.9, 0.7], "intensity": 3.0, "radius": 12.0, "direction": [0, -1, 0], "inner_angle": 0.4, "outer_angle": 0.65 },
      "vfx_emitter": { "preset_or_recipe": "fire", "enabled": true, "looping": true, "offset": [0, 1, 0] },
      "animation_player": { "default_clip": "idle_breathe" },
      "rig_controller": { "preset": "mech_biped", "locomotion_enabled": true }
    }
  ]
}
```
Meshes: `"cube"`, `"sphere"`, `"cylinder"`, `"quad"`, `"plane"`, `"torus"`, `"ring"`, `"cone"`, `"icosphere"`, `"sword"`, `"pickaxe"`, `"basalt_pillar"`, `"jagged_rock"`, `"crystal_cluster"`, `"sci_fi_crate"`, or `"assets/models/*.glb"`.
Rotation units: Euler angles in RADIANS `[rx, ry, rz]` (e.g. `[0, 1.57, 0]` for 90° yaw).
Blend modes: `"opaque"`, `"translucent"`, `"additive"`.
Sky modes: `"gradient"`, `"space"`, `"solid"`.
Physics bodies: `"dynamic"`, `"fixed"`. Colliders: `"cuboid"`, `"ball"`.
Camera modes: `"2d"`, `"3d"`. Ortho size controls orthographic zoom in 2D.

## lua_core
- Entity management:
  - `spawn_entity(table)`: Spawns entity. Table accepts `{ id, mesh, x, y, z, rx, ry, rz, sx, sy, sz, color={r,g,b,a}, emissive, texture, script, parent, physics={body,collider,mass,restitution,is_sensor} }`.
  - `destroy_entity(id)`: Removes entity from ECS and physics world.
  - `get_entity(id) -> table|nil`: Returns `{ x, y, z, rx, ry, rz, sx, sy, sz }`.
  - `get_all_entities() -> table`: Returns `{ [id] = { id, x, y, z, ... } }`.
  - `set_parent(child_id, parent_id_or_nil)`: Hierarchical transform attachment.
  - `set_material(id, { color={r,g,b,a}, emissive=f, fresnel_color={r,g,b}, fresnel_power=f, blend_mode="opaque"|"additive", wireframe=b, uv_scroll={u,v}, uv_scale={u,v} })`
  - `set_uv_scale(id, u, v)`: Sets texture UV tiling scale.
  - `set_pbr_material(id, { metallic=f, roughness=f, normal_map=str, metallic_roughness_map=str, emissive_map=str, normal_scale=f, emissive_intensity=f })`
  - `set_light(id, r, g, b, intensity, radius)`, `set_spot_light(id, r, g, b, intensity, radius, inner_deg, outer_deg, [dx, dy, dz])`
  - `tween_position(id, x, y, z, duration)`: Smooth linear interpolation of position.
  - `tween_scale(id, sx, sy, sz, duration)`: Smooth scale interpolation.
  - `set_sprite_frame(id, cols, rows, frame_idx)`: 2D sprite sheet tile selection.
  - `load_scene(path)`: Queues scene transition on frame boundary.
  - `save_data(key, val)`, `load_data(key) -> val`: Legacy JSON persistence to `assets/save_data.json`.
  - `save_game(slot, data) -> bool`, `load_game(slot) -> table|nil`, `delete_save(slot) -> bool`, `list_saves() -> table`: Slotted JSON save/load in `saves/<slot>.json` with path traversal defense.
  - `spawn_prefab(path, x, y, z) -> str`: Instantiates prefab hierarchy from `assets/prefabs/<name>.prefab.json` (or `.json`).
- Camera & Input & Game Feel:
  - `set_camera(x,y,z, tx,ty,tz)`, `follow_entity(id, ox,oy,oz, smoothness)`
  - `camera_shake(intensity, duration, [frequency])`, `camera_lerp_to(ex,ey,ez, tx,ty,tz, duration)`
  - `set_time_scale(scale)`, `get_time_scale() -> f32`, `hitstop(duration)`: Slow-mo / micro-freezes.
  - `set_vignette(intensity)`, `set_chromatic_aberration(intensity)`: Real-time WGSL Post-FX.
  - `camera_orbit_target(id, distance, pitch_deg, yaw_speed)`
  - `get_mouse_world_pos([plane_y]) -> { x, y, z }`, `get_mouse_delta() -> { dx, dy }`, `is_pointer_over_ui() -> bool`
  - `get_mouse_button_down(btn) -> bool`, `get_mouse_button_just_pressed(btn) -> bool` (`"left"|"right"|"middle"` or `0..2`)
  - `set_pointer_lock(enabled: bool)`, `is_pointer_locked() -> bool`
  - `is_key_down(key) -> bool`, `is_key_just_pressed(key) -> bool` (e.g. `"W"`, `"SPACE"`, `"LSHIFT"`)
  - `is_action_pressed(act) -> bool`, `is_action_just_pressed(act) -> bool`, `get_axis(axis) -> f32`, `bind_action(act, key)`
  - `save_input_config([path])`, `load_input_config([path])`, `set_axis_deadzone(f)`
- Physics, Spatial Queries & Character Controller:
  - `move_character(id, dx, dy, dz)`, `move_and_slide(id, vx, vy, vz, dt, [gravity]) -> { x, y, z, grounded }`: Rapier kinematic controller.
  - `is_grounded(id) -> bool`: Robust ground contact test.
  - `set_collision_layer(id, layer)`, `set_collision_mask(id, mask)`: Dynamic layer/mask filter.
  - `CollisionLayer`: `{ DEFAULT=1, PLAYER=2, ENEMY=4, WORLD=8, PROJECTILE=16, TRIGGER=32, ALL=0xFFFFFFFF }`.
  - `raycast(ox, oy, oz, dx, dy, dz, max_dist, [layer_mask]) -> { hit=bool, entity_id=str, distance=f, point={x,y,z}, normal={x,y,z} }`.
  - `overlap_sphere(cx, cy, cz, radius, [layer_mask]) -> { count=n, entity_ids={ ... } }`.
  - `apply_force(fx, fy, fz)`, `apply_impulse(ix, iy, iz)`: Operates on self entity rigid body.
  - `create_joint(entity_a, entity_b, joint_type, [ax,ay,az], [bx,by,bz], [axis_x,axis_y,axis_z])`: Joints (`"fixed"`, `"revolute"`, `"spherical"`).
  - Callbacks in scripts: `on_collision(self, other_id, nx, ny, nz)`, `on_trigger_enter(other_id, self)`, `on_trigger_exit(other_id, self)`.
- Timers & Events:
  - `after(delay_secs, callback_name) -> timer_id`, `every(interval_secs, callback_name) -> timer_id`
  - `cancel_timer(timer_id)`, `clear_timers()`
  - `on_event(name, callback_name)`, `emit_event(name, payload)`, `clear_events()`
- Atmosphere & View-Model:
  - `set_time_of_day(hour)`: Sets celestial time (0.0..24.0), updating sun/moon directional lighting, shadows, sky gradient, stars.
  - `get_time_of_day() -> f32`: Returns current celestial hour.
  - `set_viewmodel(mesh, [texture], [offset_xyz], [scale_xyz])`: Binds 1st-person viewmodel to camera with anti-clipping depth clear (presets: `"sword"`, `"pickaxe"`, `"cube"`, or `.glb`).
  - `clear_viewmodel()`: Clears active viewmodel.
  - `trigger_viewmodel_action(action_type, [intensity])`: Triggers procedural animation (`"swing"`, `"recoil"`, `"bob"`).

## lua_ui
- Declarative In-Game HUD & Responsive UI:
  - Anchors (9): `"top_left"`, `"top_center"`, `"top_right"`, `"center_left"`, `"center"`, `"center_right"`, `"bottom_left"`, `"bottom_center"`, `"bottom_right"`.
  - `tween_ui_property(id, prop, target, duration, [easing])`: Animated UI properties (`"progress"`, `"offset_x"`, `"offset_y"`, `"width"`, `"height"`, `"font_size"`). Easing: `"linear"`, `"ease_in_quad"`, `"ease_out_quad"`, `"ease_in_out_cubic"`, `"bounce_out"`.
  - Easing helpers: `ease_in_quad(t)`, `ease_out_quad(t)`, `ease_in_out_cubic(t)`, `bounce_out(t)`.
  - `ui_clear()`, `ui_remove(id)`, `ui_set_visible(id, visible)`: Manage HUD widgets.
  - `set_rtt_frozen(target_id, frozen)`: Freeze/unfreeze RTT camera updates.
  - `ui_panel(id, anchor, x, y, w, h, r, g, b, a)`: Background container card.
  - `ui_bar(id, anchor, x, y, w, h, value_0_to_1, r, g, b, a)`: Dynamic progress/health bar.
  - `ui_label(id, anchor, x, y, text, size, r, g, b)`: Text label (re-call with same ID to update text; no alpha argument).
  - `ui_button(id, anchor, x, y, w, h, text, callback_name)`: Interactive button triggering global Lua function.
  - `ui_image(path, x, y, w, h, [uv_rect])`: Draws 2D texture/sprite from `assets/`. `uv_rect` optional `{u0,v0,u1,v1}` for atlas slicing.
  - `ui_slot(x, y, size, [texture_path], [uv_rect], [count_text], [selected], [hotkey_label])`: Styled inventory/hotbar slot with gold highlight, icon, count, and hotkey.
- 3D Overlays & Visual Debug:
  - `set_world_label(entity_id, text, r, g, b, [a])`: Floating 3D billboarded text above entity.
  - `spawn_floating_text(x, y, z, text, r, g, b, [duration])`: Floating combat damage/status text.
  - `draw_line_3d(x1, y1, z1, x2, y2, z2, r, g, b, [a])`: 3D debug line.
  - `draw_ring_3d(cx, cy, cz, radius, r, g, b, [a])`: Horizontal circle in XZ.
  - `set_trail(id, r, g, b, [lifetime], [width])`: Ribbon trail trailing behind moving entity.

## lua_vfx_audio
- VFX Forge (Hardware Quad Instancing with HDR Bloom):
  - `spawn_vfx(preset_or_json, x, y, z)`: Spawns one-shot or burst particle effect at world position.
  - `attach_vfx(entity_id, preset_or_json, [ox, oy, oz])`: Attaches continuous emitter to entity.
  - `stop_vfx(entity_id)`: Detaches and removes emitter from entity.
  - `spawn_particle_preset(preset, x, y, z, [count])`: Spawns GPU instanced preset particles.
  - Built-in presets: `"explosion"`, `"fire"`, `"smoke"`, `"sparks"`, `"rain"`, `"magic_portal"`, `"level_up"`.
  - `spawn_particles(x, y, z, r, g, b, [count], [speed], [lifetime])`: Legacy particle burst.
- Audio System:
  - `play_sound(path, [vol], [bus])`: Buses: `"master"`, `"sfx"`, `"music"`.
  - `play_sound_3d(path, x, y, z, max_dist, [vol], [bus], [curve])`: Attenuated 3D audio with camera stereo panning (curves: `"linear"`, `"exponential"`, `"smoothstep"`).
  - `play_tone(f_start, f_end, wave_type, duration_secs, vol)`: Wave types: `"sine"`, `"square"`, `"triangle"`, `"sawtooth"`.
  - `set_bus_volume(bus, vol)`, `get_bus_volume(bus) -> vol`
- Music Forge (Procedural Adaptive Synthesis):
  - `play_music_preset(preset_name)`: Presets: `"space_ambient"`, `"boss_battle"`, `"cyber_action"`, `"menu_chill"`, `"synthwave"`.
  - `play_music_recipe(json_str)`: Plays serialized `MusicRecipe`.
  - `play_dynamic_music(track_name, [fade_sec])`, `stop_dynamic_music([fade_sec])`: Plays/fades 3 synchronized stems (`_ambient`, `_tension`, `_action`) blended by `set_music_intensity(0..1)`.
  - `set_music_intensity(0.0_to_1.0)`: Dynamic adaptive layer blending (0=ambient, 0.5=+tension, 1=+action).
  - **Audio Rule:** Never generate music/SFX with raw sine waves without an ADSR envelope; use `generate_music_track` or `forge_create_music` with a preset matching the scene.
  - `stop_music()`: Stops adaptive music stream.

## lua_ai_rig
- Navigation & Pathfinding:
  - `nav_bake([cell_size], [extent], [agent_radius], [max_floor_y])`: Bakes 2D collision grid over colliders.
  - `nav_set_rect_blocked(x0, z0, x1, z1, blocked)`: Toggle dynamic rectangular obstacles (doors).
  - `find_path(sx, [sy], sz, gx, [gy], gz, [budget]) -> { {x, y, z}, ... }|nil`: 2D/3D voxel & terrain-aware A* path with step budget.
  - `steer_towards(entity_or_id, tx, ty, tz, speed, [turn_speed], [dt]) -> bool`: Moves entity towards target at `speed*dt` with smooth yaw rotation. Returns `true` if arrived (<0.2m).
  - `draw_path(waypoints, [r, g, b, a])`: Renders 3D path debug lines in viewport.
  - `nav_set_blocked(wx, wz, is_blocked)`, `nav_is_blocked(wx, wz) -> bool`
- Level Forge:
  - `get_terrain_height(x, z) -> f32`: Evaluates procedural heightmap elevation at world coordinates.
- Voxel Forge:
  - `voxel_get_block(x, y, z) -> id: int`, `voxel_set_block(x, y, z, id: int)`: Reads/writes blocks in active voxel world.
  - `voxel_is_solid(x, y, z) -> bool`: Fast collision check for voxel physics/navigation.
  - `voxel_raycast(ox, oy, oz, dx, dy, dz, max_dist) -> { hit=bool, x, y, z, nx, ny, nz, id, dist }`: DDA grid raycast for block break/place.
- AnimationPlayer:
  - `play_anim(entity_id, clip_name, [blend_sec], [loop])`: Plays clip with linear crossfade blending.
  - `play_preset_anim(entity_id, preset_name, [loop])`: Presets: `"idle_breathe"`, `"walk_bob"`, `"spin_continuous"`.
  - `stop_anim(entity_id)`, `set_anim_speed(entity_id, speed)`, `is_anim_playing(entity_id) -> bool`
- Procedural Rig (Biomechanical Locomotion & Aiming):
  - `rig_set_look_target(entity_id, x, y, z)`, `rig_clear_look_target(entity_id)`, `rig_trigger_recoil(entity_id, strength)`
  - `rig_attach_part(entity_id, bone_name, part_entity_id, [ox, oy, oz])`, `rig_detach_part(entity_id, part_entity_id)`: Attaches/detaches `.glb` or modeler props to rig bones (`"head"`, `"torso"`, `"arm_l"`, `"arm_r"`, `"leg_l"`, `"leg_r"`, `"weapon"`).
  - `solve_ik_2bone(rx, ry, rz, tx, ty, tz, len1, len2) -> { jx, jy, jz, ... }|nil`: 2-bone analytical IK.
  - `set_world_text(id, text, x, y, z, [r, g, b, a], [size])`, `remove_world_text(id)`, `clear_world_texts()`: 3D projected world-space labels.
  - `rtt_set_effect(target_id, effect, [strength])` (`"night_vision"`, `"scanlines"`, `"static"`, `"alert"`, `"none"`), `cam_spline_play(points, targets, duration, [loop])`, `cam_spline_stop()`.
  - `set_blob_shadow(id, entity_id, [radius], [opacity], [ground_y])`, `remove_blob_shadow(id)`, `spawn_decal(x, y, z, nx, ny, nz, size, [r, g, b, a], [lifetime])`.
  - `set_interact_prompt(id, key_hint, text, x, y, z)`, `clear_interact_prompt(id)`, `set_objective(id, title, [completed])`, `clear_objectives()`, `net_send_proximity_audio(x, y, z, max_dist, sound_or_tone, [freq], [dur], [vol])`.
  - `generate_sfx(name, preset, [seed])`, `debug_draw_nav(bool)` (`F4`), `set_atmosphere_preset(name)` (`"panopticon_night"`, `"cyber_rain"`, `"noon_clear"`, `"industrial_hazard"`, `"deep_space"`).
  - `inv_add(item, [qty])`, `inv_remove(item, [qty])`, `inv_has(item, [qty])`, `inv_count(item)`, `inv_list()`, `inv_clear()`, `start_dialogue(speaker, text, [options])`, `close_dialogue()`, `is_dialogue_open()`, `poll_dialogue_choice()`.
  - `can_see_entity(from_id, to_id, fov_deg, max_dist) -> bool`, `set_max_health(id, max_hp)`, `damage_entity(id, amount, [src])`, `heal_entity(id, amount)`, `get_health(id)`, `cam_set_fov(deg, [speed])`, `ui_minimap(id, x, y, size, [range], [player_id])`.

## player_templates
- `forge_spawn_controller({ controller_type, [entity_id], [position], [voxel_collision], [speed], [jump_force], [overwrite] })`:
  - Instantly spawns a player entity with mesh, dynamic collider, and complete Lua controller script in `assets/scripts/<entity_id>_controller.lua`.
  - Types:
    - `"fps"`: Pointer lock, mouse look (yaw/pitch), WASD camera-relative movement, Space jump, optional voxel collision.
    - `"third_person"`: Smooth chase camera, WASD movement, turning towards heading, Space jump, 'V' perspective toggle.
    - `"top_down"`: Isometric/overhead elevated follow camera, WASD XZ movement, character facing movement/cursor.
    - `"vehicle"`: Forward/reverse acceleration, steering with yaw accumulation, natural drag/friction, dynamic follow camera.
  - Template source files persist in `assets/scripts/templates/<type>_controller.lua`.

## mcp_workflow
Recommended 4-step autonomous loop for AI agents (default `http://127.0.0.1:3030/mcp`; the real bound port is printed at startup and shown in the UI):
1. **Query Docs:** Call `get_engine_docs({ topic: "all" })` (or specific topic) to verify signatures and workspace root without exploring source files.
2. **Author Content:**
   - Save new scene to `assets/<name>.json` and Lua scripts to `assets/scripts/<name>.lua`.
   - Or use procedural forges: `forge_create_model`, `forge_bake_glb`, `forge_create_texture`, `forge_create_music`, `forge_generate_terrain`, `forge_generate_dungeon`, `forge_scatter_props`, `forge_create_rigged_character`, `forge_spawn_vfx`.
3. **Load & Run:**
   - Call `load_scene({ path: "assets/<name>.json" })` (or bare `<name>.json`).
   - Call `set_play_mode({ playing: true })` to start simulation, initialize scripts, and hide editor gizmos.
4. **Inspect & Validate:**
   - Query `get_console_logs({ filter: "error" })` or `get_engine_logs` to ensure 0 Lua runtime errors.
   - Call `lint_lua({ path } | { code })` to catch deprecated APIs before running (generated controllers are linted automatically), then `smoke_test_scene({ path })` to parse a scene, lint every referenced script and check player-controller candidates.
   - Call `capture_viewport` to visually inspect scene composition, lighting, and HUD in Base64 PNG.
   - Call `get_performance_stats` to verify 60+ FPS, draw calls, and entity counts.
   - To stop or reset: call `set_play_mode({ playing: false })`.

### 3D Assets & Visual QA Rules
- **Native-First Modeling:** Always create props, buildings, and characters using native MCP `forge_*` generators, `procedural_rig`, or `src/modeler.rs`. Never write external Python or Blender generator scripts unless explicitly requested.
- **Close-Up Viewport Verification:** After creating or modifying 3D models or materials, disable `Colliders` and move the editor camera within 1.5–2.0 m of the target entity in Edit mode before calling `capture_viewport`.

MCP Tools Directory:
- `get_engine_docs({ topic })`: Compact API signatures and schemas (topics: all, quickstart, scene_json, lua_core, lua_ui, lua_vfx_audio, lua_ai_rig, mcp_workflow).
- `inspect_world()`: Returns active camera and entity definitions JSON.
- `upsert_entity(entity_def)`: Dynamically adds or modifies an entity in active scene.
- `delete_entity({ id })`: Removes entity by ID.
- `run_lua_snippet({ code })`: Runs Lua code immediately in active environment.
- `get_console_logs({ filter })`: Retrieves engine/script log buffer.
- `get_engine_logs()`: Compact diagnostic metrics (FPS, logs, Lua error string).
- `capture_viewport()`: Captures rendered frame as Base64 PNG data.
- `load_scene({ path })`: Loads `.json` scene from `assets/` into editor, safely stopping simulation if active.
- `set_play_mode({ playing: bool })`: Starts (`playing: true`) or stops (`playing: false`) gameplay simulation.
- `save_scene({ path })`: Serializes active scene to `assets/<path>.json`.
- `get_scene_tree()`: Hierarchical parent-child tree and entity components.
- `get_performance_stats()`: Profiler metrics (FPS, frame_time_ms, entities, draw_calls, particles, bodies).
- `forge_create_model({ name, mesh, color, ... })`: Spawns 3D mesh with procedural material.
- `modeler_mesh_op({ operation, [recipe], [material], [output_name], ... })`: Pure mesh operators (`"mirror_x"`, `"bevel"`, `"subdivide"`, `"taper"`, `"bend"`, `"inset_extrude"`, `"sweep_tube"`, `"loft"`, `"array_linear"`, `"array_radial"`, `"auto_smooth"`, `"weld"`, `"decimate"`, `"sdf_boolean"` res<=96, `"taubin_smooth"`, `"paint_gradient"`, `"paint_sss_blush"`, `"bake_ao_tinted"`, `"normalize"`, `"auto_uv"`, `"bake_ao"`, `"run_pipeline"` multi-material `.glb`).
- `forge_bake_glb({ mesh_type, path })`: Exports procedural geometric mesh as GLB.
- `forge_create_texture({ style, filename, size, seed, color_tint })`: Generates procedural texture PNG.
- `generate_pbr_texture({ name, preset, [base_color], [seed] })`: Generates 512x512 tileable `_albedo.png`, `_normal.png` (Sobel), `_roughness.png` (`"kevlar_tactical"`, `"woven_fabric"`, `"brushed_metal"`, `"worn_concrete"`).
- `forge_create_music({ preset, recipe, bake_path, play_now, intensity })`: Synthesizes procedural adaptive music.
- `generate_music_track({ name, preset, [bpm], [bars], [seed] })`: Synthesizes 3 synced WAV stems (`_ambient`, `_tension`, `_action`) in `assets/audio/` (`"cyber_surveillance"`, `"cosmic_ambient"`, `"industrial_boss"`, `"tense_stealth"`).
- `generate_sfx({ name, preset, [seed] })`: Synthesizes Foley WAV (`"footstep_concrete"`, `"footstep_metal"`, `"door_hydraulic"`, `"terminal_beep"`, `"alarm_loop"`, `"gunshot_suppressed"`, `"glass_break"`).
- `daw_create_project({ name, preset, [bpm], [bars], [seed] })`, `daw_edit_track({ project_name, track_id, ... })`, `daw_analyze_mix({ project_name, [auto_mix], [export_stems] })`: Multi-track Mini-DAW with FFT/RMS/Chromagram mix listening & auto-mix feedback.
- `audit_scene({ path })`: Audits scene JSON for missing assets, `lint_lua` errors, light count, and iGPU entity budget warnings.
- `set_music_intensity({ intensity })`: Blends adaptive music intensity layers (0.0 to 1.0).
- `forge_generate_terrain({ recipe, bake_path, add_to_scene })`: Generates procedural heightmap terrain.
- `forge_generate_dungeon({ recipe, add_to_scene })`: Generates procedural grid dungeon.
- `forge_scatter_props({ recipe, positions })`: Poisson-disc prop scattering (presets: `"basalt_pillar"`, `"jagged_rock"`, `"crystal_cluster"`, `"sci_fi_crate"`, or custom `.glb`).
- `forge_create_rigged_character({ preset, id_prefix, position })`: Spawns modular rigged character.
- `forge_spawn_vfx({ preset, recipe, position, attach_to_entity })`: Spawns or attaches procedural VFX emitter.
- `forge_create_voxel_world({ width_chunks, depth_chunks, seed, terrain_type, name })`: Generates procedural voxel world (16x32x16 chunks) with culling, AO, and pixel atlas.
- `forge_spawn_controller({ controller_type, entity_id, position, voxel_collision, speed, jump_force, overwrite })`: Generates ready-to-play controller template script and spawns player entity.
- `export_game({ title, scene_path, output_dir, fullscreen })`: 1-Click standalone exporter with smart asset dependency harvesting, `game_config.json`, and executable bundle.
- `spawn_prefab({ name, position })`: Instantiates `.prefab.json` or `.json` prefab hierarchy with root and children.
- `save_prefab({ entity_id, path })`: Exports entity hierarchy to `assets/prefabs/<name>.prefab.json`.
- `find_path({ from, to, max_steps })`: Computes 3D A* path between coordinates.
- `configure_rtt({ target_id, width, height, camera_entity, display_entity, fov, update_hz, as_emissive })`: Configures RTT target and camera projection.
- `net_status()`: Inspects network role, peer count, RTT latency, throughput TX/RX, and replicated entities.
- `get_frame_metrics()`: Rolling CPU stage histograms (last 120 frames) with count/avg/min/p50/p95/p99/max in ms. Keys: `mcp_hot_reload`, `physics_snapshot`, `lua_update`, `timers_events`, `forces_and_moves`, `physics_step`, `collision_callbacks`, `scene_drains`, `transforms`, `batch_build`, `render_submit`, `frame`. `run_benchmark({ name, iterations })`: Runs an in-engine micro-benchmark on the engine thread (blocks one frame; iterations clamped to 1..=1000). Names: `world_transforms`, `nav_bake`, `nav_find_path`, `json_to_lua`, `scene_apply_extract`, `voxel_raycast`, `all`. Returns the same stats shape as `get_frame_metrics`; use `all` for a baseline sweep before optimizing.
- `lint_lua({ path } | { code })`: Static Lua contract linter (forbidden `set_hud_text`, `on_update` signature, legacy transform globals, degree rotations, reset cleanup, mouse-delta shape, `hit.block_y`), returning `error_count`, `warning_count` and line/column diagnostics. `smoke_test_scene({ path })`: Parses a scene JSON, lints every referenced script, reports diagnostics and lists `player_controller_candidates`.
- Path safety: all MCP path arguments must be workspace-relative. Absolute paths, Windows drive/UNC prefixes and `..` components are rejected with `-32602`; symlinks pointing outside the workspace are rejected too. Names used to build paths (`entity_id`, `output_name`, `filename`, etc.) cannot contain separators.
- Editor Shortcuts: `F3` (Profiler), `F4` (NavMesh Debug Overlay), `F5` (Play Quick-Save), `F6` (Play QA Flycam), `F11` (Fullscreen), `Ctrl+Z` (Undo), `Ctrl+Y` (Redo), `Ctrl+S` (Save), `W`/`E`/`R` (Gizmos), `🧲 Snap`. CLI: `--server [port]` (headless UDP game server), `--port <p>` (also headless UDP), `--mcp-port <p>` or `MOTOR_MCP_PORT` (MCP TCP port, default 3030), `--connect <ip:p>`.
- Auth: Optional `--mcp-token <TOKEN>` (or `MOTOR_MCP_TOKEN`), requires `Authorization: Bearer <TOKEN>` header.
