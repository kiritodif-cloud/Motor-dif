-- vrm_demo.lua
-- Demo script for native VRM 1.0/0.x avatar loading, GPU morph targets, and MToon shading

local avatar_id = nil
local elapsed = 0.0
local bones_logged = false

function on_update(entity, dt)
    if avatar_id == nil then
        avatar_id = vrm.load("assets/models/test_avatar.vrm")
        print("Loaded VRM avatar entity id: " .. tostring(avatar_id))
    end

    elapsed = elapsed + dt

    if not bones_logged and elapsed > 0.2 then
        local bones = vrm.get_bones(avatar_id)
        if bones ~= nil then
            local count = 0
            for k, v in pairs(bones) do
                count = count + 1
            end
            if count > 0 then
                bones_logged = true
                print("VRM humanoid bones mapped: " .. tostring(count))
            end
        end
    end

    -- Animate facial expressions (aa, blink, happy)
    local aa_w = 0.5 + 0.5 * math.sin(elapsed * 4.0)
    local happy_w = 0.5 + 0.5 * math.cos(elapsed * 1.5)
    local blink_cycle = elapsed % 3.0
    local blink_w = 0.0
    if blink_cycle < 0.18 then
        blink_w = math.sin((blink_cycle / 0.18) * math.pi)
    end

    vrm.set_expression(avatar_id, "aa", aa_w)
    vrm.set_expression(avatar_id, "happy", happy_w)
    vrm.set_expression(avatar_id, "blink", blink_w)

    -- Rotate Head bone smoothly
    local yaw = math.sin(elapsed * 2.2) * 32.0
    local pitch = math.sin(elapsed * 2.1) * 10.0
    local roll = math.cos(elapsed * 1.6) * 10.0
    vrm.set_bone_rotation(avatar_id, "Head", pitch, yaw, roll)

    -- Apply gentle oscillating breeze to SpringBones
    local wind_x = math.sin(elapsed * 1.4) * 0.8
    vrm.set_wind(avatar_id, wind_x, 0.0, 0.25)
end
