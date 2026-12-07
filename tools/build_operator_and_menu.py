"""Generador del avatar 3D del Operador (para Vista en 3ra Persona) y emblema del Menu de Inicio
para Proyecto PANOPTICON.
"""

import json
import math
import os
import shutil

from build_stylized_bots import (
    MODEL_DIR,
    REL_MODEL_DIR,
    REL_SCENE_PATH,
    ROOT_DIR,
    SCENE_PATH,
    FacetedMesh,
    build_arm,
    build_head_base,
    build_leg,
    build_torso,
    shade,
)
from build_stylized_park_and_items import REL_TEX_DIR, TEX_DIR, _write_png_rgba


def build_operator_head(filename):
    m = FacetedMesh()
    skin = [0.85, 0.72, 0.62, 1.0]
    hair = [0.12, 0.14, 0.19, 1.0]
    visor_frame = [0.16, 0.20, 0.28, 1.0]
    build_head_base(m, skin)

    # Cabello corto tactico estilizado
    m.add_prism([
        (0.0, 0.224, -0.014, 0.114, 0.118, shade(hair, 0.85)),
        (0.0, 0.296, -0.008, 0.110, 0.116, hair),
        (0.0, 0.352, -0.006, 0.074, 0.080, shade(hair, 1.15)),
    ], segs=8)
    m.add_bevel_box((0.0, 0.292, 0.045), (0.165, 0.064, 0.108), hair, shade(hair, 1.18), bevel=0.010, rot=(-0.18, 0.0, 0.0))

    # Diadema de comunicaciones + gafas HUD cian emisivas
    for sx in (-1, 1):
        m.add_bevel_box((sx * 0.118, 0.184, -0.004), (0.028, 0.068, 0.064), visor_frame, [0.30, 0.36, 0.44, 1.0], bevel=0.006, zone="metal")
    m.add_bevel_box((0.0, 0.188, 0.112), (0.182, 0.056, 0.042), [0.18, 0.88, 1.0, 1.0], [0.46, 0.98, 1.0, 1.0], bevel=0.007, zone="emis_cyan")
    m.add_bevel_box((0.0, 0.214, 0.106), (0.196, 0.018, 0.052), visor_frame, bevel=0.004, zone="metal")
    m.add_bevel_box((-0.095, 0.116, 0.064), (0.015, 0.015, 0.105), [0.35, 0.40, 0.48, 1.0], bevel=0.003, rot=(0.20, 0.40, 0.0), zone="metal")

    m.export_glb(os.path.join(MODEL_DIR, filename), filename)


def build_operator_torso(filename):
    # Chaqueta tactica oscura con acento cian Panopticon en pecho y hombros
    coat = [0.15, 0.20, 0.28, 1.0]
    shirt = [0.10, 0.12, 0.17, 1.0]
    belt = [0.22, 0.26, 0.34, 1.0]
    build_torso(filename, coat, shirt, belt, style="coat")

    # Re-exportar con franja pectoral cian emisiva para leer al Operador al instante en 3ra persona
    m = FacetedMesh()
    # Reutilizamos estilo tactico limpio usando build_torso base + detalles extra
    m_base = FacetedMesh()
    # Torso en V robusto + cuello alto
    m.add_prism([
        (0.0, -0.225, 0.000, 0.168, 0.112, shade(coat, 0.72)),
        (0.0, -0.150, 0.002, 0.162, 0.108, shade(coat, 0.85)),
        (0.0, -0.025, 0.004, 0.186, 0.122, coat),
        (0.0,  0.145, 0.006, 0.232, 0.138, shade(coat, 1.08)),
        (0.0,  0.225, 0.002, 0.218, 0.126, shade(coat, 1.02)),
        (0.0,  0.275, 0.000, 0.124, 0.108, shade(coat, 0.90)),
    ], segs=8)
    # Cuello alto y chaleco tactico frontal
    m.add_prism([
        (0.0, 0.250, -0.006, 0.132, 0.116, shade(shirt, 0.85)),
        (0.0, 0.325, -0.006, 0.122, 0.108, shirt),
    ], segs=8)
    m.add_bevel_box((0.0, 0.08, 0.125), (0.295, 0.24, 0.048), [0.11, 0.14, 0.20, 1.0], [0.20, 0.25, 0.34, 1.0], bevel=0.012, zone="metal")
    # Barra luminosa cian en pecho y espalda
    m.add_bevel_box((0.0, 0.14, 0.152), (0.16, 0.042, 0.018), [0.22, 0.92, 1.0, 1.0], [0.45, 0.98, 1.0, 1.0], bevel=0.004, zone="emis_cyan")
    m.add_bevel_box((0.0, 0.13, -0.140), (0.18, 0.052, 0.020), [0.22, 0.92, 1.0, 1.0], [0.45, 0.98, 1.0, 1.0], bevel=0.004, zone="emis_cyan")
    # Cinturon tactico con hebilla ambar
    m.add_bevel_box((0.0, -0.152, 0.0), (0.355, 0.068, 0.238), belt, shade(belt, 1.15), bevel=0.010, zone="metal")
    m.add_bevel_box((0.0, -0.152, 0.124), (0.082, 0.064, 0.026), [0.95, 0.72, 0.18, 1.0], bevel=0.006, zone="emis_amber")
    for sx in (-1, 1):
        m.add_bevel_box((sx * 0.235, 0.218, 0.004), (0.122, 0.080, 0.172), [0.12, 0.15, 0.22, 1.0], [0.22, 0.28, 0.38, 1.0], bevel=0.012, rot=(0.0, 0.0, sx * -0.12), zone="metal")

    m.export_glb(os.path.join(MODEL_DIR, filename), filename)


def generate_menu_logo():
    """Genera el emblema grafico 320x96 del Sistema Panopticon para ui_image en el Menu."""
    os.makedirs(TEX_DIR, exist_ok=True)
    os.makedirs(REL_TEX_DIR, exist_ok=True)
    W, H = 320, 96
    buf = [[(12, 18, 30, 235) for _ in range(W)] for _ in range(H)]

    def blend_px(x, y, col):
        if 0 <= x < W and 0 <= y < H:
            r, g, b, a = col
            buf[y][x] = (r, g, b, a)

    def circle(cx, cy, r0, r1, col):
        for y in range(max(0, int(cy - r1 - 2)), min(H, int(cy + r1 + 3))):
            for x in range(max(0, int(cx - r1 - 2)), min(W, int(cx + r1 + 3))):
                d = math.hypot(x - cx, y - cy)
                if r0 <= d <= r1:
                    blend_px(x, y, col)

    def line(x0, y0, x1, y1, th, col):
        steps = max(4, int(math.hypot(x1 - x0, y1 - y0) * 2))
        rad = th * 0.5
        for i in range(steps + 1):
            t = i / steps
            px, py = x0 + (x1 - x0) * t, y0 + (y1 - y0) * t
            for y in range(int(py - rad), int(py + rad) + 1):
                for x in range(int(px - rad), int(px + rad) + 1):
                    if math.hypot(x - px, y - py) <= rad:
                        blend_px(x, y, col)

    CYAN = (46, 228, 255, 255)
    CYAN_DIM = (22, 118, 156, 255)
    AMBER = (250, 178, 42, 255)
    BORDER = (52, 180, 230, 255)
    WHITE = (236, 244, 255, 255)

    # Marco exterior con esquinas tecnologicas
    for x in range(W):
        blend_px(x, 0, BORDER); blend_px(x, 1, BORDER)
        blend_px(x, H - 1, BORDER); blend_px(x, H - 2, BORDER)
    for y in range(H):
        blend_px(0, y, BORDER); blend_px(1, y, BORDER)
        blend_px(W - 1, y, BORDER); blend_px(W - 2, y, BORDER)

    # Acentos ambar en las 4 esquinas
    for sx, sy in ((2, 2), (W - 18, 2), (2, H - 6), (W - 18, H - 6)):
        for dy in range(4):
            for dx in range(16):
                blend_px(sx + dx, sy + dy, AMBER)

    # Ojo Panopticon / Reticula hexagonal a la izquierda (cx=54, cy=48)
    cx, cy = 54, 48
    circle(cx, cy, 30, 34, CYAN_DIM)
    circle(cx, cy, 22, 25, CYAN)
    circle(cx, cy, 8, 14, AMBER)
    circle(cx, cy, 0, 5, WHITE)
    # Pestanas / arcos de ojo estilizados
    line(cx - 38, cy, cx - 18, cy - 20, 3.5, CYAN)
    line(cx - 18, cy - 20, cx + 18, cy - 20, 3.5, CYAN)
    line(cx + 18, cy - 20, cx + 38, cy, 3.5, CYAN)
    line(cx - 38, cy, cx - 18, cy + 20, 3.5, CYAN_DIM)
    line(cx - 18, cy + 20, cx + 18, cy + 20, 3.5, CYAN_DIM)
    line(cx + 18, cy + 20, cx + 38, cy, 3.5, CYAN_DIM)
    # Mirillas de camara
    line(cx - 42, cy, cx - 28, cy, 2.5, AMBER)
    line(cx + 28, cy, cx + 42, cy, 2.5, AMBER)
    line(cx, cy - 38, cx, cy - 26, 2.5, AMBER)
    line(cx, cy + 26, cx, cy + 38, 2.5, AMBER)

    # Barras graficas tecnicas a la derecha simulando espectro/radar CCTV
    bars = [18, 28, 14, 34, 24, 38, 20, 30, 16, 26, 36, 22, 14, 28]
    bx0 = 114
    for i, bh in enumerate(bars):
        bx = bx0 + i * 14
        col = AMBER if (i in (5, 10)) else CYAN
        for y in range(68 - bh, 68):
            for x in range(bx, bx + 8):
                blend_px(x, y, col if y < 68 - bh + 5 else CYAN_DIM)
    # Linea base y etiqueta visual
    line(112, 74, 304, 74, 2.0, BORDER)
    for x in range(114, 210):
        for y in range(79, 85):
            blend_px(x, y, CYAN)
    for x in range(218, 266):
        for y in range(79, 85):
            blend_px(x, y, AMBER)

    path = os.path.join(TEX_DIR, "panopticon_logo.png")
    _write_png_rgba(path, W, H, lambda x, y, w, h: buf[y][x])
    shutil.copy2(path, os.path.join(REL_TEX_DIR, "panopticon_logo.png"))
    print("Generated panopticon_logo.png")


def sync_operator_rig_in_scene():
    with open(SCENE_PATH, "r", encoding="utf-8") as f:
        data = json.load(f)

    ents = [e for e in data.get("entities", []) if not e.get("id", "").startswith("op_")]
    op_entities = [
        {
            "id": "op_root",
            "mesh": "cube",
            "position": [0.0, -25.0, 0.0],
            "rotation": [0.0, 0.0, 0.0],
            "scale": [1.0, 1.0, 1.0],
            "color": [0.0, 0.0, 0.0, 0.0],
            "emissive": 0.0,
            "blend_mode": "translucent",
            "procedural_rig": {
                "rig_type": "biped",
                "head": "op_head",
                "torso": "op_torso",
                "arm_l": "op_arm_l",
                "arm_r": "op_arm_r",
                "leg_l": "op_leg_l",
                "leg_r": "op_leg_r",
                "walk_speed_scale": 2.4,
                "stride_angle_deg": 24.0,
                "bob_amplitude": 0.045,
                "breath_speed": 2.2,
                "breath_amplitude": 0.018,
            },
        },
        {"id": "op_torso", "mesh": "assets/models/op_torso_m3.glb", "position": [0.0, 1.09, 0.0], "rotation": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0], "color": [1.0, 1.0, 1.0, 1.0], "emissive": 0.02, "blend_mode": "opaque", "parent": "op_root"},
        {"id": "op_head",  "mesh": "assets/models/op_head_m3.glb",  "position": [0.0, 0.27, 0.0], "rotation": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0], "color": [1.0, 1.0, 1.0, 1.0], "emissive": 0.02, "blend_mode": "opaque", "parent": "op_torso"},
        {"id": "op_arm_l", "mesh": "assets/models/op_arm_l_m3.glb", "position": [-0.23, 0.19, 0.0], "rotation": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0], "color": [1.0, 1.0, 1.0, 1.0], "emissive": 0.0, "blend_mode": "opaque", "parent": "op_torso"},
        {"id": "op_arm_r", "mesh": "assets/models/op_arm_r_m3.glb", "position": [ 0.23, 0.19, 0.0], "rotation": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0], "color": [1.0, 1.0, 1.0, 1.0], "emissive": 0.0, "blend_mode": "opaque", "parent": "op_torso"},
        {"id": "op_leg_l", "mesh": "assets/models/op_leg_m3.glb",   "position": [-0.11, 0.86, 0.0], "rotation": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0], "color": [1.0, 1.0, 1.0, 1.0], "emissive": 0.0, "blend_mode": "opaque", "parent": "op_root"},
        {"id": "op_leg_r", "mesh": "assets/models/op_leg_m3.glb",   "position": [ 0.11, 0.86, 0.0], "rotation": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0], "color": [1.0, 1.0, 1.0, 1.0], "emissive": 0.0, "blend_mode": "opaque", "parent": "op_root"},
        {"id": "op_item",  "mesh": "cube", "position": [0.0, -0.54, 0.12], "rotation": [0.0, 0.0, 0.0], "scale": [0.001, 0.001, 0.001], "color": [0.22, 0.92, 1.0, 1.0], "emissive": 0.65, "blend_mode": "opaque", "parent": "op_arm_r"},
    ]
    ents.extend(op_entities)
    data["entities"] = ents

    for target in (SCENE_PATH, REL_SCENE_PATH):
        os.makedirs(os.path.dirname(target), exist_ok=True)
        with open(target, "w", encoding="utf-8") as f:
            json.dump(data, f, indent=2, ensure_ascii=False)
    print(f"Synced op_root character rig into panopticon.json (total={len(ents)} entities).")


def main():
    build_operator_head("op_head_m3.glb")
    build_operator_torso("op_torso_m3.glb")
    build_arm("op_arm_l_m3.glb", [0.15, 0.20, 0.28, 1.0], [0.10, 0.12, 0.17, 1.0], [0.85, 0.72, 0.62, 1.0], side=1, glove=True)
    build_arm("op_arm_r_m3.glb", [0.15, 0.20, 0.28, 1.0], [0.10, 0.12, 0.17, 1.0], [0.85, 0.72, 0.62, 1.0], side=-1, glove=True)
    build_leg("op_leg_m3.glb",   [0.12, 0.15, 0.21, 1.0], [0.08, 0.09, 0.13, 1.0], [0.04, 0.05, 0.07, 1.0], knee_pad=True, metal_buckle=True)
    generate_menu_logo()
    sync_operator_rig_in_scene()
    print("Exported Operator 3D character GLBs and Menu Logo.")


if __name__ == "__main__":
    main()
