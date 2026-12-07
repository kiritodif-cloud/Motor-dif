-- Elysia: Open-World Smooth Voxel Explorer
-- Features: Detailed animated Explorer character, grass-player physics, rivers & waterfalls,
-- 5 biomes, wandering Deer & Fox wildlife, Minecraft-style Tools (Axe/Pickaxe/Sword/Shovel/Build),
-- Hotbar + Toggleable Inventory & Crafting (I / Tab).

local initialized = false
local yaw = 0.35
local pitch = 0.04
local mouse_sens = 0.0024
local walk_speed = 9.5
local sprint_speed = 16.5
local jump_force = 9.5
local vy = 0.0
local is_grounded = false
local third_person = false
local actual_cam_dist = 5.2
local player_radius = 0.45

local walk_phase = 0.0
local idle_phase = 0.0
local chop_anim_t = 0.0

local tod = 9.5
local brush_radius = 2.4
local sculpt_cooldown = 0.0
local chop_cooldown = 0.0
local inventory_open = false
local axe_upgraded = false
local torch_seq = 0

-- Hotbar tools (1..5)
local tool_index = 1
local tools = {
    { id = "axe",    name = "Hacha",       mesh = "assets/models/tool_axe.glb",    vm = "assets/models/tool_axe.glb",    r = 0.85, g = 0.58, b = 0.30 },
    { id = "pick",   name = "Pico",        mesh = "pickaxe",                       vm = "pickaxe",                       r = 0.55, g = 0.78, b = 0.96 },
    { id = "sword",  name = "Espada",      mesh = "sword",                         vm = "sword",                         r = 0.92, g = 0.36, b = 0.38 },
    { id = "shovel", name = "Pala",        mesh = "assets/models/tool_shovel.glb", vm = "assets/models/tool_shovel.glb", r = 0.48, g = 0.86, b = 0.52 },
    { id = "build",  name = "Constructor", mesh = "cube",                          vm = "cube",                          r = 0.95, g = 0.82, b = 0.32 },
}

local mat_index = 1
local materials = {
    { id = 1, name = "Hierba",  r = 0.25, g = 0.78, b = 0.35 },
    { id = 3, name = "Piedra",  r = 0.55, g = 0.58, b = 0.64 },
    { id = 4, name = "Arena",   r = 0.90, g = 0.80, b = 0.52 },
    { id = 8, name = "Cristal", r = 0.25, g = 0.88, b = 1.00 },
}

local firefly_timer = 0.0
local chunk_props = {}
local chunk_colliders = {}
local wood_pickups = {}
local animals = {}
local waterfalls = {}
local pickup_seq = 0
local animal_seq = 0
local wf_timer = 0.0

local function hash2(x, z)
    local n = math.sin(x * 127.1 + z * 311.7) * 43758.5453
    return n - math.floor(n)
end

-- Crafting callbacks (global functions for ui_button)
function craft_reinforced_axe()
    local w = inv_count("Madera") or 0
    local s = inv_count("Piedra") or 0
    if w >= 3 and s >= 2 and not axe_upgraded then
        inv_remove("Madera", 3)
        inv_remove("Piedra", 2)
        axe_upgraded = true
        play_tone(520, 880, "sine", 0.14, 0.22)
    else
        play_tone(180, 120, "sawtooth", 0.08, 0.14)
    end
end

function craft_place_torch()
    local w = inv_count("Madera") or 0
    local p = get_entity("player")
    if w >= 1 and p then
        inv_remove("Madera", 1)
        torch_seq = torch_seq + 1
        local tid = "torch_" .. torch_seq
        local tx = p.x - math.sin(yaw) * 1.4
        local tz = p.z - math.cos(yaw) * 1.4
        local ty = (smooth_voxel_get_height(tx, tz) or p.y) + 0.45
        spawn_entity({
            id = tid,
            mesh = "cylinder",
            x = tx, y = ty, z = tz,
            sx = 0.08, sy = 0.55, sz = 0.08,
            color = { 0.45, 0.28, 0.14, 1.0 },
            emissive = 0.35
        })
        set_light(tid, 1.0, 0.68, 0.28, 3.8, 14.0)
        attach_vfx(tid, "fire", 0.0, 0.55, 0.0)
        play_tone(440, 660, "sine", 0.10, 0.18)
    else
        play_tone(180, 120, "sawtooth", 0.08, 0.14)
    end
end

function close_inv_btn()
    inventory_open = false
    ui_remove("inv_bg")
    ui_remove("inv_title")
    ui_remove("inv_res")
    ui_remove("inv_btn_axe")
    ui_remove("inv_btn_torch")
    ui_remove("inv_btn_close")
    set_pointer_lock(true)
end

local function equip_tool(idx)
    tool_index = idx
    local t = tools[tool_index]
    if not third_person then
        set_viewmodel(t.vm, nil, { 0.42, -0.36, -0.66 }, { 0.68, 0.68, 0.68 })
    end
    -- Update 3rd-person right hand tool visibility by recreating pc_tool
    destroy_entity("pc_tool")
    spawn_entity({
        id = "pc_tool", mesh = t.mesh,
        x = 0.36, y = 0.86, z = -0.26,
        rx = 0.9, ry = 0, rz = 0,
        sx = t.id == "build" and 0.22 or 0.52,
        sy = t.id == "build" and 0.22 or 0.52,
        sz = t.id == "build" and 0.22 or 0.52,
        color = { t.r, t.g, t.b, 1.0 }
    })
    set_parent("pc_tool", "player_rig_root")
end

-- Detailed articulated Explorer Character
local function build_player_character()
    spawn_entity({
        id = "player_rig_root",
        mesh = "cube",
        x = 0, y = 0, z = 0,
        sx = 1.0, sy = 1.0, sz = 1.0,
        color = { 1, 1, 1, 0 },
        blend_mode = "translucent"
    })
    set_parent("player_rig_root", "player")

    -- Tunic Torso + Leather Belt
    spawn_entity({
        id = "pc_torso", mesh = "cube",
        x = 0, y = 1.04, z = 0,
        sx = 0.44, sy = 0.58, sz = 0.25,
        color = { 0.14, 0.46, 0.42, 1.0 }
    })
    set_parent("pc_torso", "player_rig_root")

    spawn_entity({
        id = "pc_belt", mesh = "cube",
        x = 0, y = 0.80, z = 0,
        sx = 0.46, sy = 0.09, sz = 0.27,
        color = { 0.32, 0.20, 0.11, 1.0 }
    })
    set_parent("pc_belt", "player_rig_root")

    -- Explorer Backpack + Bedroll
    spawn_entity({
        id = "pc_pack", mesh = "cube",
        x = 0, y = 1.06, z = 0.19,
        sx = 0.34, sy = 0.42, sz = 0.17,
        color = { 0.48, 0.31, 0.18, 1.0 }
    })
    set_parent("pc_pack", "player_rig_root")

    spawn_entity({
        id = "pc_bedroll", mesh = "cylinder",
        x = 0, y = 1.32, z = 0.19,
        rx = 0, ry = 0, rz = 1.57,
        sx = 0.09, sy = 0.20, sz = 0.09,
        color = { 0.78, 0.68, 0.45, 1.0 }
    })
    set_parent("pc_bedroll", "player_rig_root")

    -- Head + Explorer Hat + Brim
    spawn_entity({
        id = "pc_head", mesh = "sphere",
        x = 0, y = 1.45, z = 0,
        sx = 0.22, sy = 0.23, sz = 0.22,
        color = { 0.92, 0.76, 0.62, 1.0 }
    })
    set_parent("pc_head", "player_rig_root")

    spawn_entity({
        id = "pc_hat", mesh = "sphere",
        x = 0, y = 1.56, z = 0.01,
        sx = 0.24, sy = 0.15, sz = 0.24,
        color = { 0.34, 0.23, 0.14, 1.0 }
    })
    set_parent("pc_hat", "player_rig_root")

    spawn_entity({
        id = "pc_brim", mesh = "cylinder",
        x = 0, y = 1.52, z = 0,
        sx = 0.34, sy = 0.02, sz = 0.34,
        color = { 0.28, 0.19, 0.11, 1.0 }
    })
    set_parent("pc_brim", "player_rig_root")

    -- Shoulders + Arms
    spawn_entity({
        id = "pc_sh_l", mesh = "sphere",
        x = -0.29, y = 1.24, z = 0,
        sx = 0.11, sy = 0.11, sz = 0.11,
        color = { 0.18, 0.54, 0.48, 1.0 }
    })
    set_parent("pc_sh_l", "player_rig_root")

    spawn_entity({
        id = "pc_sh_r", mesh = "sphere",
        x = 0.29, y = 1.24, z = 0,
        sx = 0.11, sy = 0.11, sz = 0.11,
        color = { 0.18, 0.54, 0.48, 1.0 }
    })
    set_parent("pc_sh_r", "player_rig_root")

    spawn_entity({
        id = "pc_arm_l", mesh = "cylinder",
        x = -0.31, y = 0.98, z = 0,
        sx = 0.085, sy = 0.26, sz = 0.085,
        color = { 0.16, 0.48, 0.44, 1.0 }
    })
    set_parent("pc_arm_l", "player_rig_root")

    spawn_entity({
        id = "pc_arm_r", mesh = "cylinder",
        x = 0.31, y = 0.98, z = 0,
        sx = 0.085, sy = 0.26, sz = 0.085,
        color = { 0.16, 0.48, 0.44, 1.0 }
    })
    set_parent("pc_arm_r", "player_rig_root")

    -- Legs + Boots
    spawn_entity({
        id = "pc_leg_l", mesh = "cylinder",
        x = -0.12, y = 0.44, z = 0,
        sx = 0.095, sy = 0.30, sz = 0.095,
        color = { 0.22, 0.24, 0.28, 1.0 }
    })
    set_parent("pc_leg_l", "player_rig_root")

    spawn_entity({
        id = "pc_leg_r", mesh = "cylinder",
        x = 0.12, y = 0.44, z = 0,
        sx = 0.095, sy = 0.30, sz = 0.095,
        color = { 0.22, 0.24, 0.28, 1.0 }
    })
    set_parent("pc_leg_r", "player_rig_root")

    spawn_entity({
        id = "pc_boot_l", mesh = "cube",
        x = -0.12, y = 0.10, z = -0.04,
        sx = 0.13, sy = 0.14, sz = 0.20,
        color = { 0.26, 0.17, 0.11, 1.0 }
    })
    set_parent("pc_boot_l", "player_rig_root")

    spawn_entity({
        id = "pc_boot_r", mesh = "cube",
        x = 0.12, y = 0.10, z = -0.04,
        sx = 0.13, sy = 0.14, sz = 0.20,
        color = { 0.26, 0.17, 0.11, 1.0 }
    })
    set_parent("pc_boot_r", "player_rig_root")

    equip_tool(tool_index)
end

local function update_player_character_visual(speed_ratio, dt)
    if not third_person then return end

    if speed_ratio > 0.05 then
        walk_phase = walk_phase + dt * (8.5 + speed_ratio * 4.5)
    else
        idle_phase = idle_phase + dt * 2.2
    end

    if chop_anim_t > 0.0 then
        chop_anim_t = math.max(0.0, chop_anim_t - dt * 4.8)
    end

    local stride = speed_ratio > 0.05 and math.sin(walk_phase) * 0.65 or 0.0
    local lift_l = speed_ratio > 0.05 and math.max(0, math.cos(walk_phase)) * 0.14 or 0.0
    local lift_r = speed_ratio > 0.05 and math.max(0, -math.cos(walk_phase)) * 0.14 or 0.0
    local bob = speed_ratio > 0.05 and math.abs(math.sin(walk_phase)) * 0.05 or math.sin(idle_phase) * 0.018
    local chop_swing = math.sin(chop_anim_t * 3.14159) * 1.35

    tween_position("pc_torso", 0, 1.04 + bob, 0, 0.001)
    tween_position("pc_belt", 0, 0.80 + bob, 0, 0.001)
    tween_position("pc_pack", 0, 1.06 + bob, 0.19, 0.001)
    tween_position("pc_bedroll", 0, 1.32 + bob, 0.19, 0.001)
    tween_position("pc_head", 0, 1.45 + bob, 0, 0.001)
    tween_position("pc_hat", 0, 1.56 + bob, 0.01, 0.001)
    tween_position("pc_brim", 0, 1.52 + bob, 0, 0.001)

    tween_position("pc_leg_l", -0.12, 0.44 + lift_l * 0.6, stride * 0.24, 0.001)
    tween_position("pc_leg_r", 0.12, 0.44 + lift_r * 0.6, -stride * 0.24, 0.001)
    tween_position("pc_boot_l", -0.12, 0.10 + lift_l, -0.04 + stride * 0.30, 0.001)
    tween_position("pc_boot_r", 0.12, 0.10 + lift_r, -0.04 - stride * 0.30, 0.001)

    tween_position("pc_arm_l", -0.31, 0.98 + bob, -stride * 0.22, 0.001)
    tween_position("pc_arm_r", 0.31, 0.98 + bob + chop_swing * 0.16, stride * 0.22 - chop_swing * 0.26, 0.001)
    tween_position("pc_tool", 0.36, 0.86 + bob + chop_swing * 0.22, -0.26 - chop_swing * 0.32, 0.001)
end

local function populate_chunk_props(cx, cz)
    local key = cx .. "_" .. cz
    if chunk_props[key] then return end
    local ids = {}
    local cols = {}
    local base_x = cx * 16
    local base_z = cz * 16

    for sub_x = 2, 14, 6 do
        for sub_z = 2, 14, 6 do
            local jx = base_x + sub_x + (hash2(base_x + sub_x, base_z + sub_z) - 0.5) * 4.6
            local jz = base_z + sub_z + (hash2(base_z + sub_z + 17, base_x + sub_x - 9) - 0.5) * 4.6

            if (jx * jx + jz * jz) > 20.0 then
                local h = smooth_voxel_get_height(jx, jz)
                if h and h > 11.4 and h < 25.0 then
                    local biome = smooth_voxel_get_biome(jx, jz)
                    local r = hash2(jx * 1.3, jz * 0.7)
                    local tag = key .. "_" .. sub_x .. "_" .. sub_z

                    if biome == "Emerald Meadow" or biome == "Crystal Grove" or biome == "Highland Crags" or biome == "Autumn Woods" then
                        if r < 0.34 then
                            local is_pine = (biome == "Highland Crags") or (r < 0.15)
                            local sc = 0.95 + hash2(jx + 2, jz) * 0.35
                            local num_segs = is_pine and 4 or 3
                            local seg_h = 1.75 * sc
                            local base_y = h - 0.25
                            local crown_id = "crown_" .. tag
                            local crown_mesh = is_pine and "assets/models/tree_pine_crown.glb"
                                or (biome == "Autumn Woods" and "assets/models/tree_autumn_crown.glb" or "assets/models/tree_oak_crown.glb")
                            local crown_y = base_y + num_segs * seg_h - (is_pine and (1.2 * sc) or (0.3 * sc))

                            spawn_entity({
                                id = crown_id,
                                mesh = crown_mesh,
                                x = jx, y = crown_y, z = jz,
                                rx = 0, ry = r * 6.283, rz = 0,
                                sx = sc, sy = sc, sz = sc,
                                color = { 1.0, 1.0, 1.0, 1.0 }
                            })
                            table.insert(ids, crown_id)

                            local tree_rec = {
                                crown_id = crown_id,
                                x = jx, z = jz, top_y = crown_y,
                                alive_segs = num_segs
                            }

                            for s = 1, num_segs do
                                local seg_id = "tree_" .. tag .. "_s" .. s
                                local seg_y = base_y + (s - 1) * seg_h
                                spawn_entity({
                                    id = seg_id,
                                    mesh = "assets/models/tree_log_seg.glb",
                                    x = jx, y = seg_y, z = jz,
                                    rx = 0, ry = (r + s * 0.3) * 6.283, rz = 0,
                                    sx = sc * (1.08 - s * 0.06), sy = sc, sz = sc * (1.08 - s * 0.06),
                                    color = { 1.0, 1.0, 1.0, 1.0 }
                                })
                                table.insert(ids, seg_id)
                                table.insert(cols, {
                                    kind = "tree_seg", id = seg_id,
                                    seg_idx = s, num_segs = num_segs, tree_rec = tree_rec,
                                    x = jx, z = jz, base_y = seg_y,
                                    r = 0.42 * sc, y_min = seg_y, y_max = seg_y + seg_h,
                                    hp = 2, max_hp = 2, alive = true
                                })
                            end
                        elseif r < 0.46 then
                            local rid = "rock_" .. tag
                            local rs = 0.85 + hash2(jx + 9, jz - 3) * 0.85
                            spawn_entity({
                                id = rid,
                                mesh = "assets/models/boulder_mossy.glb",
                                x = jx, y = h - 0.35, z = jz,
                                rx = r * 0.25, ry = r * 6.283, rz = 0,
                                sx = rs, sy = rs, sz = rs,
                                color = { 1.0, 1.0, 1.0, 1.0 }
                            })
                            table.insert(ids, rid)
                            table.insert(cols, {
                                kind = "rock", id = rid,
                                x = jx, z = jz, base_y = h,
                                r = 1.05 * rs, y_min = h - 1.0, y_max = h + 1.6 * rs,
                                hp = 3, max_hp = 3, alive = true
                            })
                        elseif r < 0.52 and biome == "Crystal Grove" then
                            local cid = "crystal_" .. tag
                            spawn_entity({
                                id = cid, mesh = "crystal_cluster",
                                x = jx, y = h + 0.3, z = jz,
                                rx = 0, ry = r * 6.283, rz = 0,
                                sx = 0.85, sy = 1.15, sz = 0.85,
                                color = { 0.22, 0.88, 0.98, 1.0 },
                                emissive = 0.45,
                                fresnel_color = { 0.45, 0.95, 1.0 },
                                fresnel_power = 2.2
                            })
                            table.insert(ids, cid)
                        end
                    elseif r < 0.16 then
                        local rid = "rock_" .. tag
                        local rs = 0.75 + r * 3.0
                        spawn_entity({
                            id = rid, mesh = "assets/models/boulder_mossy.glb",
                            x = jx, y = h - 0.32, z = jz,
                            rx = r * 0.3, ry = r * 6.283, rz = 0,
                            sx = rs, sy = rs, sz = rs,
                            color = biome == "Golden Dunes" and { 0.86, 0.62, 0.44, 1.0 } or { 1.0, 1.0, 1.0, 1.0 }
                        })
                        table.insert(ids, rid)
                        table.insert(cols, {
                            kind = "rock", id = rid,
                            x = jx, z = jz, base_y = h,
                            r = 1.05 * rs, y_min = h - 1.0, y_max = h + 1.5 * rs,
                            hp = 3, max_hp = 3, alive = true
                        })
                    end
                end
            end
        end
    end

    -- Check for scenic cliff-to-lake Waterfalls
    local wx_c = base_x + 8.0
    local wz_c = base_z + 8.0
    local hc = smooth_voxel_get_height(wx_c, wz_c)
    local h_n = smooth_voxel_get_height(wx_c + 5.0, wz_c)
    if hc and h_n and hc > 15.5 and h_n <= 11.2 then
        local wfid = "waterfall_" .. key
        local wf_y = (hc + 10.5) * 0.5
        spawn_entity({
            id = wfid,
            mesh = "assets/models/waterfall_ribbon.glb",
            x = wx_c + 2.5, y = wf_y, z = wz_c,
            rx = 0, ry = 1.57, rz = 0,
            sx = 1.4, sy = (hc - 10.2) / 8.0, sz = 1.0,
            color = { 0.72, 0.94, 1.0, 0.82 },
            emissive = 0.12,
            fresnel_color = { 0.85, 0.98, 1.0 },
            fresnel_power = 2.0,
            blend_mode = "translucent",
            uv_scroll = { 0.0, -1.8 }
        })
        table.insert(ids, wfid)
        table.insert(waterfalls, { id = wfid, x = wx_c + 2.5, y = 10.7, z = wz_c, key = key })
    end

    -- Spawn articulated walking Wildlife (Deer & Foxes)
    local ar = hash2(cx * 3.7, cz * 5.3)
    if ar < 0.35 and (wx_c * wx_c + wz_c * wz_c) > 400.0 then
        local ah = smooth_voxel_get_height(wx_c, wz_c)
        if ah and ah > 11.5 and ah < 23.0 then
            animal_seq = animal_seq + 1
            local is_deer = ar < 0.20
            local aid = (is_deer and "deer_" or "fox_") .. animal_seq
            local coat = is_deer and { 0.64, 0.42, 0.24, 1.0 } or { 0.84, 0.36, 0.12, 1.0 }
            local accent = is_deer and { 0.86, 0.78, 0.66, 1.0 } or { 0.94, 0.90, 0.82, 1.0 }
            local sc = is_deer and 1.0 or 0.62

            spawn_entity({
                id = aid, mesh = "cube",
                x = wx_c, y = ah, z = wz_c,
                rx = 0, ry = ar * 6.283, rz = 0,
                sx = 1.0, sy = 1.0, sz = 1.0,
                color = { 1, 1, 1, 0 }, blend_mode = "translucent"
            })
            table.insert(ids, aid)

            local function add_part(suffix, mesh, px, py, pz, rx, ry, rz, sx, sy, sz, col)
                local pid = aid .. "_" .. suffix
                spawn_entity({
                    id = pid, mesh = mesh,
                    x = px, y = py, z = pz, rx = rx, ry = ry, rz = rz,
                    sx = sx, sy = sy, sz = sz, color = col
                })
                set_parent(pid, aid)
                table.insert(ids, pid)
            end

            -- Body, Head, Tail
            add_part("body", "sphere", 0, 0.88 * sc, 0, 0, 0, 0, 0.32 * sc, 0.32 * sc, 0.62 * sc, coat)
            add_part("neck", "cylinder", 0, 1.15 * sc, -0.45 * sc, 0.45, 0, 0, 0.12 * sc, 0.26 * sc, 0.12 * sc, coat)
            add_part("head", "sphere", 0, 1.38 * sc, -0.62 * sc, 0.15, 0, 0, 0.15 * sc, 0.15 * sc, 0.24 * sc, coat)
            add_part("tail", "sphere", 0, 0.94 * sc, 0.58 * sc, -0.3, 0, 0, 0.08 * sc, 0.10 * sc, (is_deer and 0.10 or 0.32) * sc, is_deer and accent or coat)
            if is_deer then
                add_part("ant_l", "cylinder", -0.10, 1.62, -0.58, -0.25, 0, 0.35, 0.02, 0.20, 0.02, accent)
                add_part("ant_r", "cylinder", 0.10, 1.62, -0.58, -0.25, 0, -0.35, 0.02, 0.20, 0.02, accent)
            end

            -- 4 Articulated Legs
            local leg_col = is_deer and coat or { 0.22, 0.16, 0.14, 1.0 }
            add_part("fl", "cylinder", -0.16 * sc, 0.36 * sc, -0.34 * sc, 0, 0, 0, 0.055 * sc, 0.36 * sc, 0.055 * sc, leg_col)
            add_part("fr", "cylinder", 0.16 * sc, 0.36 * sc, -0.34 * sc, 0, 0, 0, 0.055 * sc, 0.36 * sc, 0.055 * sc, leg_col)
            add_part("bl", "cylinder", -0.16 * sc, 0.36 * sc, 0.34 * sc, 0, 0, 0, 0.055 * sc, 0.36 * sc, 0.055 * sc, leg_col)
            add_part("br", "cylinder", 0.16 * sc, 0.36 * sc, 0.34 * sc, 0, 0, 0, 0.055 * sc, 0.36 * sc, 0.055 * sc, leg_col)

            table.insert(animals, {
                id = aid, key = key, is_deer = is_deer, sc = sc,
                x = wx_c, y = ah, z = wz_c,
                yaw = ar * 6.283, timer = 1.5 + ar * 3.0,
                walk_phase = ar * 6.283,
                speed = is_deer and 2.4 or 3.0,
                hp = 3, alive = true
            })
        end
    end

    -- Wildflower accents
    for fx_i = 2, 13, 5 do
        for fz_i = 2, 13, 5 do
            local jx = base_x + fx_i + (hash2(base_x + fx_i + 3, base_z + fz_i) - 0.5) * 3.8
            local jz = base_z + fz_i + (hash2(base_z + fz_i + 7, base_x + fx_i) - 0.5) * 3.8
            local r = hash2(jx * 2.1, jz * 1.9)
            if r < 0.18 then
                local h = smooth_voxel_get_height(jx, jz)
                if h and h > 11.3 and h < 23.0 then
                    local biome = smooth_voxel_get_biome(jx, jz)
                    if biome == "Emerald Meadow" or biome == "Crystal Grove" or biome == "Autumn Woods" then
                        local fid = "flower_" .. key .. "_" .. fx_i .. "_" .. fz_i
                        local fs = 0.85 + r * 0.6
                        spawn_entity({
                            id = fid,
                            mesh = "assets/models/wildflower_clump.glb",
                            x = jx, y = h - 0.08, z = jz,
                            rx = 0, ry = r * 6.283, rz = 0,
                            sx = fs, sy = fs, sz = fs,
                            color = { 1.0, 1.0, 1.0, 1.0 }
                        })
                        table.insert(ids, fid)
                    end
                end
            end
        end
    end

    chunk_props[key] = ids
    chunk_colliders[key] = cols
end

local function unload_chunk_props(cx, cz)
    local key = cx .. "_" .. cz
    local ids = chunk_props[key]
    if ids then
        for _, id in ipairs(ids) do
            destroy_entity(id)
        end
        chunk_props[key] = nil
    end
    chunk_colliders[key] = nil
    local kept_a = {}
    for _, a in ipairs(animals) do
        if a.key ~= key then table.insert(kept_a, a) end
    end
    animals = kept_a
    local kept_w = {}
    for _, w in ipairs(waterfalls) do
        if w.key ~= key then table.insert(kept_w, w) end
    end
    waterfalls = kept_w
end

local function update_animals(px, pz, dt)
    for _, a in ipairs(animals) do
        if a.alive then
            local dx = a.x - px
            local dz = a.z - pz
            local d_sq = dx * dx + dz * dz
            local spd = a.speed
            if d_sq < 49.0 and d_sq > 0.01 then
                -- Flee away from player
                a.yaw = math.atan2(-dx, -dz)
                spd = a.speed * 2.1
            else
                a.timer = a.timer - dt
                if a.timer <= 0.0 then
                    a.timer = 2.0 + math.random() * 3.5
                    a.yaw = a.yaw + (math.random() - 0.5) * 2.4
                end
            end

            local nx = a.x - math.sin(a.yaw) * spd * dt
            local nz = a.z - math.cos(a.yaw) * spd * dt
            local nh = smooth_voxel_get_height(nx, nz)
            if nh and nh > 11.2 then
                -- steer_towards moves & rotates the animal to face its walking direction
                steer_towards(a.id, nx, nh, nz, spd, 7.0, dt)
                a.x = nx
                a.z = nz
                a.y = nh

                -- Animate quadruped diagonal walking gait
                a.walk_phase = a.walk_phase + dt * spd * 3.6
                local s1 = math.sin(a.walk_phase) * 0.22 * a.sc
                local l1 = math.max(0.0, math.cos(a.walk_phase)) * 0.12 * a.sc
                local s2 = -s1
                local l2 = math.max(0.0, -math.cos(a.walk_phase)) * 0.12 * a.sc
                local bob = math.abs(math.sin(a.walk_phase)) * 0.04 * a.sc

                tween_position(a.id .. "_body", 0, 0.88 * a.sc + bob, 0, 0.001)
                tween_position(a.id .. "_head", 0, 1.38 * a.sc + bob * 1.2, -0.62 * a.sc, 0.001)
                tween_position(a.id .. "_fl", -0.16 * a.sc, 0.36 * a.sc + l1, -0.34 * a.sc + s1, 0.001)
                tween_position(a.id .. "_br", 0.16 * a.sc, 0.36 * a.sc + l1, 0.34 * a.sc + s1, 0.001)
                tween_position(a.id .. "_fr", 0.16 * a.sc, 0.36 * a.sc + l2, -0.34 * a.sc + s2, 0.001)
                tween_position(a.id .. "_bl", -0.16 * a.sc, 0.36 * a.sc + l2, 0.34 * a.sc + s2, 0.001)
            else
                a.yaw = a.yaw + 2.2
            end
        end
    end
end

local function resolve_prop_collisions(px, py, pz)
    local pcx = math.floor(px / 16.0)
    local pcz = math.floor(pz / 16.0)
    local out_x, out_z = px, pz

    for dz = -1, 1 do
        for dx = -1, 1 do
            local cols = chunk_colliders[(pcx + dx) .. "_" .. (pcz + dz)]
            if cols then
                for _, c in ipairs(cols) do
                    if c.alive and py >= c.y_min and py <= c.y_max then
                        local vx = out_x - c.x
                        local vz = out_z - c.z
                        local min_d = c.r + player_radius
                        local d_sq = vx * vx + vz * vz
                        if d_sq < min_d * min_d then
                            local d = math.sqrt(d_sq)
                            if d > 0.0001 then
                                local push = (min_d - d) / d
                                out_x = out_x + vx * push
                                out_z = out_z + vz * push
                            else
                                out_x = out_x + min_d
                            end
                        end
                    end
                end
            end
        end
    end
    return out_x, out_z
end

local function raycast_prop(ox, oy, oz, dx, dy, dz, max_dist)
    local pcx = math.floor(ox / 16.0)
    local pcz = math.floor(oz / 16.0)
    local best_t = max_dist
    local best_prop = nil
    local best_y = oy

    local xz_len_sq = dx * dx + dz * dz
    if xz_len_sq < 1e-6 then return nil end

    for cz = -1, 1 do
        for cx = -1, 1 do
            local cols = chunk_colliders[(pcx + cx) .. "_" .. (pcz + cz)]
            if cols then
                for _, c in ipairs(cols) do
                    if c.alive then
                        local fx = ox - c.x
                        local fz = oz - c.z
                        local hit_r = c.r + 0.35
                        local b = fx * dx + fz * dz
                        local c_val = fx * fx + fz * fz - hit_r * hit_r
                        local disc = b * b - xz_len_sq * c_val
                        if disc >= 0.0 then
                            local t = (-b - math.sqrt(disc)) / xz_len_sq
                            if t >= 0.2 and t < best_t then
                                local hy = oy + dy * t
                                if hy >= c.y_min and hy <= c.y_max then
                                    best_t = t
                                    best_prop = c
                                    best_y = hy
                                end
                            end
                        end
                    end
                end
            end
        end
    end

    if best_prop then
        return { prop = best_prop, dist = best_t, hx = ox + dx * best_t, hy = best_y, hz = oz + dz * best_t }
    end
    return nil
end

local function spawn_item_drop(item_name, tx, ty, tz, count, col)
    for i = 1, count do
        pickup_seq = pickup_seq + 1
        local pid = "drop_" .. pickup_seq
        local ang = (i / count) * 6.283 + math.random() * 0.5
        local px = tx + math.cos(ang) * 1.1
        local pz = tz + math.sin(ang) * 1.1
        local py = (smooth_voxel_get_height(px, pz) or ty) + 0.45
        spawn_entity({
            id = pid,
            mesh = item_name == "Madera" and "cylinder" or "icosphere",
            x = px, y = py, z = pz,
            rx = 1.57, ry = ang, rz = 0,
            sx = 0.22, sy = 0.32, sz = 0.22,
            color = col
        })
        table.insert(wood_pickups, { id = pid, item = item_name, x = px, y = py, z = pz, base_y = py, age = 0.0 })
    end
end

local function update_pickups(px, py, pz, dt)
    local kept = {}
    for _, p in ipairs(wood_pickups) do
        p.age = p.age + dt
        local dx = px - p.x
        local dy = (py + 0.8) - p.y
        local dz = pz - p.z
        local dist = math.sqrt(dx * dx + dy * dy + dz * dz)

        if dist < 1.35 then
            destroy_entity(p.id)
            inv_add(p.item, 1)
            spawn_floating_text(px, py + 1.8, pz, "+1 " .. p.item, 0.96, 0.85, 0.36, 1.3)
            play_tone(540, 820, "sine", 0.09, 0.18)
        elseif dist < 3.8 and p.age > 0.35 then
            local pull = 9.5 * dt / dist
            p.x = p.x + dx * pull
            p.y = p.y + dy * pull
            p.z = p.z + dz * pull
            tween_position(p.id, p.x, p.y, p.z, 0.001)
            table.insert(kept, p)
        else
            local bob = math.sin(p.age * 3.5) * 0.12
            tween_position(p.id, p.x, p.base_y + bob, p.z, 0.001)
            table.insert(kept, p)
        end
    end
    wood_pickups = kept
end

function on_init(entity)
    ui_clear()
    clear_timers()
    clear_events()
    inv_clear()
    chunk_props = {}
    chunk_colliders = {}
    wood_pickups = {}
    animals = {}
    waterfalls = {}

    smooth_voxel_generate(7, 7, 4242, "elysia")

    local spawn_h = smooth_voxel_get_height(0.0, 0.0)
    if spawn_h then
        entity.x = 0.0
        entity.y = spawn_h + 2.0
        entity.z = 0.0
    else
        entity.x = 0.0
        entity.y = 16.0
        entity.z = 0.0
    end

    for cz = -3, 3 do
        for cx = -3, 3 do
            populate_chunk_props(cx, cz)
        end
    end

    build_player_character()
    if third_person then
        clear_viewmodel()
        tween_position("player_rig_root", 0, 0, 0, 0.001)
    else
        tween_position("player_rig_root", 0, -200, 0, 0.001)
        set_viewmodel(tools[tool_index].vm, nil, { 0.42, -0.36, -0.66 }, { 0.68, 0.68, 0.68 })
    end

    set_time_of_day(tod)
    set_pointer_lock(true)
    play_music_preset("menu_chill")
end

function on_update(entity, dt)
    if not initialized then
        initialized = true
        on_init(entity)
    end

    if dt > 0.05 then dt = 0.05 end

    -- Infinite chunk & grass streaming
    local stream_res = smooth_voxel_stream(entity.x, entity.z, 6, 3)
    if stream_res then
        if stream_res.loaded then
            for _, pair in ipairs(stream_res.loaded) do
                populate_chunk_props(pair[1], pair[2])
            end
        end
        if stream_res.unloaded then
            for _, pair in ipairs(stream_res.unloaded) do
                unload_chunk_props(pair[1], pair[2])
            end
        end
    end

    -- Day/Night cycle
    tod = (tod + dt * 0.05) % 24.0
    if is_key_just_pressed("T") then tod = (tod + 3.0) % 24.0 end
    set_time_of_day(tod)

    -- Inventory toggle (I or TAB)
    if is_key_just_pressed("I") or is_key_just_pressed("TAB") then
        inventory_open = not inventory_open
        if inventory_open then
            set_pointer_lock(false)
        else
            close_inv_btn()
        end
    end

    -- 1st / 3rd person toggle (V)
    if is_key_just_pressed("V") then
        third_person = not third_person
        if third_person then
            clear_viewmodel()
            tween_position("player_rig_root", 0, 0, 0, 0.001)
        else
            tween_position("player_rig_root", 0, -200, 0, 0.001)
            set_viewmodel(tools[tool_index].vm, nil, { 0.42, -0.36, -0.66 }, { 0.68, 0.68, 0.68 })
        end
    end

    -- Hotbar tool keys (1..5) and build material cycle (M)
    if is_key_just_pressed("1") then equip_tool(1) end
    if is_key_just_pressed("2") then equip_tool(2) end
    if is_key_just_pressed("3") then equip_tool(3) end
    if is_key_just_pressed("4") then equip_tool(4) end
    if is_key_just_pressed("5") then equip_tool(5) end
    if is_key_just_pressed("M") then mat_index = (mat_index % #materials) + 1 end
    if is_key_just_pressed("Q") then brush_radius = math.max(1.2, brush_radius - 0.4) end
    if is_key_just_pressed("R") then brush_radius = math.min(5.0, brush_radius + 0.4) end

    if not inventory_open and not is_pointer_locked() and get_mouse_button_just_pressed(0) then
        set_pointer_lock(true)
    end

    if not inventory_open and is_pointer_locked() then
        local md = get_mouse_delta()
        yaw = yaw - md.dx * mouse_sens
        pitch = pitch - md.dy * mouse_sens
        if pitch > 1.42 then pitch = 1.42 end
        if pitch < -1.42 then pitch = -1.42 end
    end

    -- Movement
    local fx = -math.sin(yaw)
    local fz = -math.cos(yaw)
    local rx = math.cos(yaw)
    local rz = -math.sin(yaw)

    local mx, mz = 0.0, 0.0
    if not inventory_open then
        if is_key_down("W") then mx = mx + fx; mz = mz + fz end
        if is_key_down("S") then mx = mx - fx; mz = mz - fz end
        if is_key_down("D") then mx = mx + rx; mz = mz + rz end
        if is_key_down("A") then mx = mx - rx; mz = mz - rz end
    end

    local len = math.sqrt(mx * mx + mz * mz)
    local is_sprinting = is_key_down("LSHIFT")
    local spd = is_sprinting and sprint_speed or walk_speed
    local move_dx, move_dz = 0.0, 0.0
    if len > 0.001 then
        move_dx = (mx / len) * spd * dt
        move_dz = (mz / len) * spd * dt
    end

    local next_x = entity.x + move_dx
    local next_z = entity.z + move_dz
    if len > 0.001 then
        local dir_x = mx / len
        local dir_z = mz / len
        local wall_hit = smooth_voxel_raycast(entity.x, entity.y + 0.9, entity.z, dir_x, 0.0, dir_z, 0.85)
        if wall_hit and wall_hit.hit then
            local dot = move_dx * wall_hit.nx + move_dz * wall_hit.nz
            if dot < 0.0 then
                move_dx = move_dx - wall_hit.nx * dot
                move_dz = move_dz - wall_hit.nz * dot
            end
            next_x = entity.x + move_dx
            next_z = entity.z + move_dz
        end
    end

    next_x, next_z = resolve_prop_collisions(next_x, entity.y, next_z)

    local ground_hit = smooth_voxel_raycast(next_x, entity.y + 1.35, next_z, 0.0, -1.0, 0.0, 2.5)
    local floor_y = ground_hit and ground_hit.hit and ground_hit.y or smooth_voxel_get_height(next_x, next_z)

    if floor_y and (entity.y <= floor_y + 0.35) and vy <= 0.0 then
        is_grounded = true
        entity.y = floor_y + 0.05
        vy = 0.0
    else
        is_grounded = false
        vy = vy - 22.0 * dt
        entity.y = entity.y + vy * dt
        if floor_y and entity.y < floor_y + 0.05 then
            entity.y = floor_y + 0.05
            vy = 0.0
            is_grounded = true
        end
    end

    if not inventory_open and is_grounded and is_key_just_pressed("SPACE") then
        vy = jump_force
        is_grounded = false
        entity.y = entity.y + 0.08
    end

    entity.x = next_x
    entity.z = next_z
    if entity.y < 1.5 then entity.y = 18.0; vy = 0.0 end
    entity.ry = yaw

    local speed_ratio = len > 0.001 and (is_sprinting and 1.35 or 1.0) or 0.0
    update_player_character_visual(speed_ratio, dt)
    update_pickups(entity.x, entity.y, entity.z, dt)
    update_animals(entity.x, entity.z, dt)

    -- Waterfall mist particles
    wf_timer = wf_timer + dt
    if wf_timer > 0.25 then
        wf_timer = 0.0
        for _, w in ipairs(waterfalls) do
            spawn_particles(w.x, w.y, w.z, 0.85, 0.96, 1.0, 3, 2.2, 0.8)
        end
    end

    -- Camera
    local cos_p = math.cos(pitch)
    local look_x = -math.sin(yaw) * cos_p
    local look_y = math.sin(pitch)
    local look_z = -math.cos(yaw) * cos_p
    local eye_x, eye_y, eye_z = entity.x, entity.y + 1.65, entity.z

    if third_person then
        local desired_dist = 5.2
        local pivot_y = entity.y + 1.35
        local arm_dx = -look_x
        local arm_dy = -look_y * 0.65 + 0.18
        local arm_dz = -look_z
        local arm_len = math.sqrt(arm_dx * arm_dx + arm_dy * arm_dy + arm_dz * arm_dz)
        if arm_len > 0.001 then
            arm_dx, arm_dy, arm_dz = arm_dx / arm_len, arm_dy / arm_len, arm_dz / arm_len
        end

        -- Spring-arm collision against terrain & props so camera never clips inside objects
        local safe_dist = desired_dist
        local t_hit = smooth_voxel_raycast(eye_x, pivot_y, eye_z, arm_dx, arm_dy, arm_dz, desired_dist)
        if t_hit and t_hit.hit then
            safe_dist = math.min(safe_dist, math.max(0.75, t_hit.dist - 0.40))
        end
        local p_hit = raycast_prop(eye_x, pivot_y, eye_z, arm_dx, arm_dy, arm_dz, desired_dist)
        if p_hit then
            safe_dist = math.min(safe_dist, math.max(0.75, p_hit.dist - 0.40))
        end

        actual_cam_dist = actual_cam_dist + (safe_dist - actual_cam_dist) * math.min(1.0, dt * 16.0)
        local cx = eye_x + arm_dx * actual_cam_dist
        local cy = pivot_y + arm_dy * actual_cam_dist
        local cz = eye_z + arm_dz * actual_cam_dist

        -- Never dip below ground height at camera XZ
        local cam_ground = smooth_voxel_get_height(cx, cz)
        if cam_ground and cy < cam_ground + 0.45 then
            cy = cam_ground + 0.45
        end
        set_camera(cx, cy, cz, eye_x + look_x * 1.4, entity.y + 0.95 + look_y * 1.4, eye_z + look_z * 1.4)
    else
        set_camera(eye_x, eye_y, eye_z, eye_x + look_x * 10.0, eye_y + look_y * 10.0, eye_z + look_z * 10.0)
    end

    -- Tool Actions
    if sculpt_cooldown > 0.0 then sculpt_cooldown = sculpt_cooldown - dt end
    if chop_cooldown > 0.0 then chop_cooldown = chop_cooldown - dt end

    local active_tool = tools[tool_index]
    local prop_hit = raycast_prop(eye_x, eye_y, eye_z, look_x, look_y, look_z, 5.0)
    local mat = materials[mat_index]

    if not inventory_open and prop_hit then
        local p = prop_hit.prop
        draw_ring_3d(p.x, prop_hit.hy, p.z, p.r + 0.22, 1.0, 0.78, 0.22, 0.92)
        ui_panel("chop_prompt", "center", -130, 60, 260, 32, 0.07, 0.09, 0.13, 0.80)
        local lbl = p.kind == "tree_seg"
            and string.format("[Click Izq] Talar Tronco %d/%d (%d/%d)", p.seg_idx, p.num_segs, p.hp, p.max_hp)
            or string.format("[Click Izq] Picar Roca (%d/%d)", p.hp, p.max_hp)
        ui_label("chop_lbl", "center", -118, 68, lbl, 13, 1.0, 0.84, 0.35)

        if chop_cooldown <= 0.0 and is_pointer_locked() and get_mouse_button_down(0) then
            chop_cooldown = 0.25
            chop_anim_t = 1.0
            trigger_viewmodel_action("swing", 1.0)
            local dmg = 1
            if p.kind == "tree_seg" and active_tool.id == "axe" then dmg = axe_upgraded and 2 or 2 end
            if p.kind == "rock" and active_tool.id == "pick" then dmg = 2 end

            spawn_particles(prop_hit.hx, prop_hit.hy, prop_hit.hz, 0.55, 0.42, 0.24, 12, 4.0, 0.45)
            play_tone(p.kind == "tree_seg" and 145 or 260, 72, "triangle", 0.08, 0.22)
            camera_shake(0.04, 0.07, 22.0)

            p.hp = p.hp - dmg
            if p.hp <= 0 then
                p.alive = false
                destroy_entity(p.id)
                if p.kind == "tree_seg" then
                    spawn_item_drop("Madera", p.x, p.base_y, p.z, 1, { 0.46, 0.29, 0.16, 1.0 })
                    p.tree_rec.alive_segs = p.tree_rec.alive_segs - 1
                    if p.tree_rec.alive_segs <= 0 then
                        destroy_entity(p.tree_rec.crown_id)
                        spawn_particles(p.tree_rec.x, p.tree_rec.top_y + 1.5, p.tree_rec.z, 0.18, 0.48, 0.16, 26, 5.5, 0.9)
                    end
                else
                    spawn_item_drop("Piedra", p.x, p.base_y, p.z, 2, { 0.52, 0.55, 0.60, 1.0 })
                end
            end
        end
    else
        ui_remove("chop_prompt")
        ui_remove("chop_lbl")

        if not inventory_open then
            local hit = smooth_voxel_raycast(eye_x, eye_y, eye_z, look_x, look_y, look_z, 18.0)
            if hit and hit.hit then
                draw_ring_3d(hit.x, hit.y + 0.06, hit.z, brush_radius * 0.5, active_tool.r, active_tool.g, active_tool.b, 0.85)
                if sculpt_cooldown <= 0.0 and is_pointer_locked() then
                    if get_mouse_button_down(0) then
                        trigger_viewmodel_action("swing", 0.8)
                        chop_anim_t = 0.8
                        if active_tool.id == "shovel" then
                            smooth_voxel_sculpt(hit.x, hit.y, hit.z, brush_radius * 1.15, 0.55, 0, "smooth")
                        elseif active_tool.id == "build" then
                            local bx = hit.x + hit.nx * 0.4
                            local by = hit.y + hit.ny * 0.4
                            local bz = hit.z + hit.nz * 0.4
                            smooth_voxel_sculpt(bx, by, bz, brush_radius, 1.35, mat.id, "build")
                        else
                            smooth_voxel_sculpt(hit.x, hit.y, hit.z, brush_radius, 1.35, 0, "dig")
                            spawn_particles(hit.x, hit.y, hit.z, 0.45, 0.35, 0.25, 8, 3.2, 0.4)
                        end
                        play_tone(180, 95, "triangle", 0.07, 0.14)
                        sculpt_cooldown = 0.09
                    elseif get_mouse_button_down(1) then
                        trigger_viewmodel_action("swing", 0.7)
                        local bx = hit.x + hit.nx * 0.4
                        local by = hit.y + hit.ny * 0.4
                        local bz = hit.z + hit.nz * 0.4
                        smooth_voxel_sculpt(bx, by, bz, brush_radius, 1.35, mat.id, "build")
                        spawn_particles(bx, by, bz, mat.r, mat.g, mat.b, 8, 3.0, 0.4)
                        play_tone(320, 480, "sine", 0.07, 0.14)
                        sculpt_cooldown = 0.09
                    end
                end
            end
        end
    end

    -- Night fireflies
    if tod > 18.2 or tod < 5.8 then
        firefly_timer = firefly_timer + dt
        if firefly_timer > 0.45 then
            firefly_timer = 0.0
            spawn_particles(entity.x + (math.random() - 0.5) * 16.0, entity.y + 1.4, entity.z + (math.random() - 0.5) * 16.0, 0.4, 0.95, 0.85, 2, 0.6, 1.6)
        end
    end

    -- Top-Left Compact HUD
    local biome = smooth_voxel_get_biome(entity.x, entity.z)
    local hh = math.floor(tod)
    local mm = math.floor((tod - hh) * 60)
    local wood_cnt = inv_count("Madera") or 0
    local stone_cnt = inv_count("Piedra") or 0

    ui_panel("hud_top", "top_left", 16, 16, 336, 108, 0.07, 0.09, 0.13, 0.78)
    ui_label("hud_title", "top_left", 28, 24, "ELYSIA  |  " .. biome, 15, 0.45, 0.92, 0.88)
    ui_label("hud_time", "top_left", 28, 48, string.format("%02d:%02d [T]  |  Pos: %d, %d", hh, mm, math.floor(entity.x), math.floor(entity.z)), 13, 0.95, 0.86, 0.55)
    ui_label("hud_res", "top_left", 28, 72, string.format("Madera: %d   Piedra: %d   |   [I] Inventario", wood_cnt, stone_cnt), 13, 0.92, 0.78, 0.42)
    ui_label("hud_mat", "top_left", 28, 94, string.format("Material [M]: %s   |   [V] %s", mat.name, third_person and "3ra Pers" or "1ra Pers"), 12, mat.r, mat.g, mat.b)

    -- Bottom Minecraft-style Hotbar (Slots 1..5)
    local start_x = -140
    for i = 1, #tools do
        local t = tools[i]
        ui_slot(start_x + (i - 1) * 58, -68, 52, nil, nil, t.name:sub(1, 4), i == tool_index, tostring(i))
    end

    -- Full Inventory & Crafting Modal (I / Tab)
    if inventory_open then
        ui_panel("inv_bg", "center", -190, -140, 380, 260, 0.06, 0.08, 0.12, 0.92)
        ui_label("inv_title", "center", -170, -122, "INVENTARIO Y CRAFTEO", 16, 0.45, 0.92, 0.88)
        ui_label("inv_res", "center", -170, -90, string.format("Madera: %d   |   Piedra: %d   |   Hacha: %s", wood_cnt, stone_cnt, axe_upgraded and "Reforzada" or "Basica"), 14, 0.95, 0.86, 0.55)
        ui_button("inv_btn_axe", "center", -170, -48, 340, 38, "Mejorar Hacha (3 Madera + 2 Piedra)", "craft_reinforced_axe")
        ui_button("inv_btn_torch", "center", -170, 2, 340, 38, "Colocar Antorcha (1 Madera)", "craft_place_torch")
        ui_button("inv_btn_close", "center", -80, 62, 160, 34, "Cerrar [I]", "close_inv_btn")
    else
        ui_remove("inv_bg")
        ui_remove("inv_title")
        ui_remove("inv_res")
        ui_remove("inv_btn_axe")
        ui_remove("inv_btn_torch")
        ui_remove("inv_btn_close")
    end
end
