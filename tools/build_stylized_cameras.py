"""Generador procedural de camaras CCTV low-poly facetadas (Flat Shading) para Proyecto PANOPTICON.

Reutiliza FacetedMesh y el atlas PBR de build_stylized_bots.py para mantener
coherencia visual exacta con los personajes (sin suavizado entre caras, biseles marcados y PBR).
"""

import json
import math
import os
import shutil

from build_stylized_bots import (
    MODEL_DIR,
    REL_MODEL_DIR,
    REL_SCENE_PATH,
    SCENE_PATH,
    FacetedMesh,
    shade,
)

# Paleta industrial cohesiva para vigilancia urbana
PAL = {
    "chassis":     [0.82, 0.85, 0.89, 1.0],
    "chassis_hi":  [0.92, 0.94, 0.97, 1.0],
    "dark_metal":  [0.18, 0.21, 0.26, 1.0],
    "gunmetal":    [0.30, 0.34, 0.40, 1.0],
    "steel":       [0.54, 0.59, 0.66, 1.0],
    "plinth":      [0.26, 0.29, 0.34, 1.0],
    "hazard":      [0.92, 0.66, 0.14, 1.0],
    "lens_glass":  [0.08, 0.12, 0.18, 1.0],
    "iris_cyan":   [0.35, 0.92, 1.00, 1.0],
    "led_white":   [1.00, 1.00, 1.00, 1.0],
}


def add_prism_y(m, y0, y1, r0, r1, sides, col_bot, col_top=None, center_x=0.0, center_z=0.0, zone="matte", rot=(0.0, 0.0, 0.0)):
    col_top = col_top or col_bot
    rings = [
        (center_x, y0, center_z, r0, r0, col_bot),
        (center_x, y1, center_z, r1, r1, col_top),
    ]
    m.add_prism(rings, sides, zone=zone, rot=rot)


def add_bevel_prism_y(m, y0, y1, r0, r1, sides, col_bot, col_top=None, bevel=0.02, center_x=0.0, center_z=0.0, zone="matte"):
    col_top = col_top or col_bot
    h = abs(y1 - y0)
    b = min(bevel, h * 0.28, r0 * 0.3, r1 * 0.3)
    rings = [
        (center_x, y0, center_z, max(0.005, r0 - b * 0.8), max(0.005, r0 - b * 0.8), shade(col_bot, 0.86)),
        (center_x, y0 + b, center_z, r0, r0, col_bot),
        (center_x, y1 - b, center_z, r1, r1, col_top),
        (center_x, y1, center_z, max(0.005, r1 - b * 0.8), max(0.005, r1 - b * 0.8), shade(col_top, 1.06)),
    ]
    m.add_prism(rings, sides, zone=zone)


def add_prism_z(m, z0, z1, r0, r1, sides, col_bot, col_top=None, center_x=0.0, center_y=0.0, zone="matte"):
    """Prisma orientado sobre eje Z usando rotacion +pi/2 en X."""
    col_top = col_top or col_bot
    rings = [
        (0.0, z0, 0.0, r0, r0, col_bot),
        (0.0, z1, 0.0, r1, r1, col_top),
    ]
    # lathe y -> +z cuando rot=(-pi/2, 0, 0): y'=-z, z'=y -> rot=(-pi/2, 0, 0) mapea y a -z o +z?
    # Usamos add_lathe_prism con rot=(pi/2, 0, 0): (x, y, z) -> (x, -z, y), luego y=cy -> z=y_in
    # Para simplicidad exacta, orientamos con rings respecto a center y trans=(center_x, center_y, 0.0)
    m.add_prism(rings, sides, zone=zone, rot=(math.pi * 0.5, 0.0, 0.0), trans=(center_x, center_y, 0.0))


def add_bevel_prism_z(m, z0, z1, r0, r1, sides, col_bot, col_top=None, bevel=0.012, center_x=0.0, center_y=0.0, zone="matte"):
    col_top = col_top or col_bot
    h = abs(z1 - z0)
    b = min(bevel, h * 0.25, r0 * 0.28, r1 * 0.28)
    rings = [
        (0.0, z0, 0.0, max(0.005, r0 - b * 0.8), max(0.005, r0 - b * 0.8), shade(col_bot, 0.86)),
        (0.0, z0 + b, 0.0, r0, r0, col_bot),
        (0.0, z1 - b, 0.0, r1, r1, col_top),
        (0.0, z1, 0.0, max(0.005, r1 - b * 0.8), max(0.005, r1 - b * 0.8), shade(col_top, 1.06)),
    ]
    m.add_prism(rings, sides, zone=zone, rot=(math.pi * 0.5, 0.0, 0.0), trans=(center_x, center_y, 0.0))


def add_bevel_prism_x(m, x0, x1, r, sides, col, center_y=0.0, center_z=0.0, zone="matte"):
    lo, hi = min(x0, x1), max(x0, x1)
    h = hi - lo
    b = min(0.01, h * 0.25, r * 0.25)
    rings = [
        (0.0, lo, 0.0, max(0.005, r - b), max(0.005, r - b), shade(col, 0.88)),
        (0.0, lo + b, 0.0, r, r, col),
        (0.0, hi - b, 0.0, r, r, col),
        (0.0, hi, 0.0, max(0.005, r - b), max(0.005, r - b), shade(col, 1.06)),
    ]
    m.add_prism(rings, sides, zone=zone, rot=(0.0, 0.0, -math.pi * 0.5), trans=(0.0, center_y, center_z))


def build_cctv_pole(height: float):
    """Poste industrial octogonal de camara CCTV desde y=0 hasta y=height."""
    m = FacetedMesh()

    # Basamento octogonal de concreto/acero anclado al piso (radio exterior ~0.34m)
    add_bevel_prism_y(m, 0.0, 0.34, 0.34, 0.28, 8, PAL["plinth"], shade(PAL["plinth"], 1.15), bevel=0.03)
    add_bevel_prism_y(m, 0.32, 0.56, 0.25, 0.20, 8, PAL["dark_metal"], shade(PAL["dark_metal"], 1.25), bevel=0.025, zone="metal")
    # 4 pernos de anclaje en la base
    for ang in (0.785, 2.356, 3.927, 5.498):
        px, pz = math.cos(ang) * 0.23, math.sin(ang) * 0.23
        m.add_bevel_box((px, 0.37, pz), (0.05, 0.06, 0.05), PAL["steel"], bevel=0.008, zone="metal")

    # Mastil principal octogonal en dos tramos con brida intermedia
    mid_y = 2.55
    add_prism_y(m, 0.54, mid_y, 0.145, 0.125, 8, shade(PAL["gunmetal"], 0.85), PAL["gunmetal"], zone="metal")
    add_bevel_prism_y(m, mid_y - 0.06, mid_y + 0.08, 0.165, 0.165, 8, PAL["dark_metal"], bevel=0.015, zone="metal")
    add_prism_y(m, mid_y + 0.06, height - 0.16, 0.120, 0.098, 8, PAL["gunmetal"], PAL["steel"], zone="metal")

    # Bandas de seguridad amarilla/negra para visibilidad urbana
    add_prism_y(m, 1.05, 1.24, 0.148, 0.145, 8, PAL["hazard"], shade(PAL["hazard"], 1.12))
    add_prism_y(m, height - 0.72, height - 0.56, 0.112, 0.110, 8, PAL["hazard"], shade(PAL["hazard"], 1.12))

    # Caja electrica / modulo de telemetria lateral + ducto de cable blindado (+Z)
    m.add_bevel_box((0.0, 1.85, 0.19), (0.24, 0.46, 0.16), PAL["dark_metal"], shade(PAL["dark_metal"], 1.2), bevel=0.016, zone="metal")
    m.add_bevel_box((0.0, 1.88, 0.275), (0.16, 0.30, 0.025), PAL["gunmetal"], bevel=0.004, zone="metal")
    m.add_bevel_box((0.06, 2.00, 0.290), (0.04, 0.04, 0.015), PAL["hazard"], PAL["hazard"], bevel=0.003, zone="emis_amber")
    add_prism_y(m, 0.55, height - 0.20, 0.028, 0.026, 6, PAL["dark_metal"], center_z=0.125)

    # Brida superior de montaje + cuello de acero para alojar el cardan de la cabeza
    add_bevel_prism_y(m, height - 0.24, height - 0.06, 0.175, 0.165, 8, PAL["dark_metal"], PAL["gunmetal"], bevel=0.018, zone="metal")
    add_prism_y(m, height - 0.08, height + 0.04, 0.105, 0.100, 8, PAL["steel"], PAL["steel"], zone="metal")

    return m


def build_cctv_head():
    """Cabeza blindada PTZ Low-Poly orientacion -Z con visor solar y lente iris cian."""
    m = FacetedMesh()

    # Horquilla cardan inferior (embraga con el poste en y=0)
    add_bevel_prism_y(m, -0.08, 0.06, 0.145, 0.135, 8, PAL["dark_metal"], PAL["gunmetal"], bevel=0.014, zone="metal")
    for sx in (-1, 1):
        m.add_bevel_box((sx * 0.185, 0.12, 0.02), (0.065, 0.26, 0.14), PAL["dark_metal"], PAL["gunmetal"], bevel=0.010, zone="metal")
        add_bevel_prism_x(m, sx * 0.215, sx * 0.245, 0.075, 6, PAL["steel"], center_y=0.20, center_z=0.02, zone="metal")

    # Chasis inferior tecnico (oscuro metalizado)
    m.add_bevel_box((0.0, 0.16, 0.04), (0.31, 0.14, 0.62), PAL["dark_metal"], PAL["gunmetal"], bevel=0.018, zone="metal")

    # Carcasa blindada superior en bloques biselados (gris tactico claro)
    m.add_bevel_box((0.0, 0.28, 0.04), (0.35, 0.19, 0.64), PAL["chassis"], PAL["chassis_hi"], bevel=0.024)
    m.add_bevel_box((0.0, 0.375, -0.02), (0.28, 0.055, 0.58), PAL["chassis_hi"], PAL["chassis_hi"], bevel=0.014)

    # Visera parasol angular sobresaliendo hacia el frente (-Z)
    m.add_bevel_box((0.0, 0.385, -0.34), (0.38, 0.048, 0.26), PAL["chassis_hi"], PAL["chassis_hi"], bevel=0.010, rot=(-0.10, 0.0, 0.0))
    for sx in (-1, 1):
        m.add_bevel_box((sx * 0.178, 0.285, -0.32), (0.038, 0.20, 0.20), PAL["chassis"], shade(PAL["chassis"], 0.90), bevel=0.008)
        for rz in (-0.06, 0.06, 0.18):
            m.add_bevel_box((sx * 0.182, 0.27, rz), (0.026, 0.10, 0.055), PAL["dark_metal"], bevel=0.004, zone="metal")

    # Modulo de camara optica frontal (-Z): bisel metalico octogonal + anillo cian emisivo + lente oscuro
    add_bevel_prism_z(m, -0.42, -0.26, 0.135, 0.150, 8, PAL["dark_metal"], PAL["steel"], bevel=0.014, center_y=0.255, zone="metal")
    add_prism_z(m, -0.445, -0.405, 0.102, 0.118, 8, PAL["iris_cyan"], PAL["iris_cyan"], center_y=0.255, zone="emis_cyan")
    add_prism_z(m, -0.454, -0.432, 0.068, 0.075, 8, PAL["lens_glass"], PAL["gunmetal"], center_y=0.255, zone="metal")

    # Conector de cable blindado posterior (+Z) y antenas de telemetria
    m.add_bevel_box((0.0, 0.24, 0.385), (0.14, 0.12, 0.08), PAL["dark_metal"], bevel=0.010, zone="metal")
    add_prism_y(m, 0.39, 0.56, 0.018, 0.011, 6, PAL["dark_metal"], PAL["steel"], center_x=0.10, center_z=0.28, zone="metal")
    add_prism_y(m, 0.39, 0.51, 0.015, 0.009, 6, PAL["dark_metal"], PAL["steel"], center_x=-0.10, center_z=0.28, zone="metal")

    return m


def build_cctv_led():
    """Baliza de estado superior independiente para tinte dinamico via set_material en Lua."""
    m = FacetedMesh()
    m.add_bevel_box((0.0, 0.425, -0.10), (0.15, 0.055, 0.16), PAL["led_white"], PAL["led_white"], bevel=0.010, zone="matte")
    m.add_bevel_box((0.0, 0.378, -0.455), (0.085, 0.030, 0.034), PAL["led_white"], PAL["led_white"], bevel=0.005, zone="matte")
    return m


def build_cctv_micro():
    """Micro-camara desplegable tripode del Tecnico (reemplaza esfera cian en cctv_5_head)."""
    m = FacetedMesh()

    # Hub central del tripode (y=0.0)
    add_bevel_prism_y(m, -0.04, 0.08, 0.095, 0.085, 6, PAL["dark_metal"], PAL["gunmetal"], bevel=0.012, zone="metal")

    # 3 patas tacticas desplegadas con zapatas
    for k in range(3):
        ang = k * (2.0 * math.pi / 3.0) + math.pi / 6.0
        dx, dz = math.sin(ang), math.cos(ang)
        m.add_bevel_box(
            (dx * 0.11, -0.09, dz * 0.11),
            (0.042, 0.22, 0.042),
            PAL["dark_metal"],
            PAL["gunmetal"],
            bevel=0.006,
            rot=(dz * 0.58, 0.0, -dx * 0.58),
            zone="metal",
        )
        add_bevel_prism_y(m, -0.20, -0.16, 0.036, 0.028, 6, PAL["hazard"], bevel=0.005)

    # Cabezal sensor hexagonal compactado (-Z)
    m.add_bevel_box((0.0, 0.15, 0.0), (0.21, 0.15, 0.26), PAL["gunmetal"], PAL["chassis"], bevel=0.016, zone="metal")
    m.add_bevel_box((0.0, 0.225, -0.08), (0.22, 0.032, 0.16), PAL["chassis_hi"], bevel=0.006)
    add_prism_z(m, -0.175, -0.12, 0.072, 0.080, 6, PAL["iris_cyan"], PAL["iris_cyan"], center_y=0.145, zone="emis_cyan")
    add_prism_z(m, -0.184, -0.168, 0.045, 0.050, 6, PAL["lens_glass"], center_y=0.145, zone="metal")

    # Mini antena trasera
    add_prism_y(m, 0.22, 0.36, 0.014, 0.008, 6, PAL["dark_metal"], PAL["steel"], center_x=0.06, center_z=0.08, zone="metal")
    return m


def build_cctv_micro_led():
    """Baliza de estado compacta sobre la micro-camara (cctv_5_led)."""
    m = FacetedMesh()
    m.add_bevel_box((0.0, 0.255, 0.02), (0.09, 0.042, 0.09), PAL["led_white"], PAL["led_white"], bevel=0.008, zone="matte")
    return m


def sync_cameras_in_scene():
    with open(SCENE_PATH, "r", encoding="utf-8") as f:
        data = json.load(f)

    ents = data.get("entities", [])
    by_id = {e.get("id"): e for e in ents if e.get("id")}

    pole_specs = {
        "cctv_1_pole": ("assets/models/cctv_pole_82_m3.glb", [-12.0, 0.0, -10.0], [0.0, -2.356, 0.0]),
        "cctv_2_pole": ("assets/models/cctv_pole_82_m3.glb", [12.0, 0.0, 13.0],   [0.0, 0.829, 0.0]),
        "cctv_3_pole": ("assets/models/cctv_pole_72_m3.glb", [-16.5, 0.0, -4.0],  [0.0, 2.539, 0.0]),
        "cctv_4_pole": ("assets/models/cctv_pole_72_m3.glb", [16.5, 0.0, -11.0],  [0.0, -0.748, 0.0]),
    }
    for pid, (mesh, pos, rot) in pole_specs.items():
        if pid in by_id:
            e = by_id[pid]
            e["mesh"] = mesh
            e["position"] = pos
            e["rotation"] = rot
            e["scale"] = [1.0, 1.0, 1.0]
            e["color"] = [1.0, 1.0, 1.0, 1.0]
            e["emissive"] = 0.0

    head_ids = ["cctv_1_head", "cctv_2_head", "cctv_3_head", "cctv_4_head"]
    for idx, hid in enumerate(head_ids, start=1):
        if hid in by_id:
            he = by_id[hid]
            he["mesh"] = "assets/models/cctv_head_m3.glb"
            he["scale"] = [1.0, 1.0, 1.0]
            he["color"] = [1.0, 1.0, 1.0, 1.0]
            he["emissive"] = 0.0

            led_id = f"cctv_{idx}_led"
            led_ent = {
                "id": led_id,
                "mesh": "assets/models/cctv_led_m3.glb",
                "position": list(he["position"]),
                "rotation": list(he["rotation"]),
                "scale": [1.0, 1.0, 1.0],
                "color": [0.15, 0.95, 0.45, 1.0],
                "emissive": 0.75,
                "blend_mode": "opaque",
            }
            if led_id in by_id:
                by_id[led_id].update(led_ent)
            else:
                ents.append(led_ent)
                by_id[led_id] = led_ent

    if "cctv_5_head" in by_id:
        h5 = by_id["cctv_5_head"]
        h5["mesh"] = "assets/models/cctv_micro_m3.glb"
        h5["scale"] = [1.0, 1.0, 1.0]
        h5["color"] = [1.0, 1.0, 1.0, 1.0]
        h5["emissive"] = 0.0
        led5 = {
            "id": "cctv_5_led",
            "mesh": "assets/models/cctv_micro_led_m3.glb",
            "position": list(h5["position"]),
            "rotation": list(h5["rotation"]),
            "scale": [1.0, 1.0, 1.0],
            "color": [0.2, 0.9, 1.0, 1.0],
            "emissive": 0.75,
            "blend_mode": "opaque",
        }
        if "cctv_5_led" in by_id:
            by_id["cctv_5_led"].update(led5)
        else:
            ents.append(led5)
            by_id["cctv_5_led"] = led5

    for target in (SCENE_PATH, REL_SCENE_PATH):
        os.makedirs(os.path.dirname(target), exist_ok=True)
        with open(target, "w", encoding="utf-8") as f:
            json.dump(data, f, indent=2, ensure_ascii=False)


def main():
    os.makedirs(MODEL_DIR, exist_ok=True)
    os.makedirs(REL_MODEL_DIR, exist_ok=True)

    exports = {
        "cctv_pole_82_m3.glb": build_cctv_pole(8.2),
        "cctv_pole_72_m3.glb": build_cctv_pole(7.2),
        "cctv_head_m3.glb": build_cctv_head(),
        "cctv_led_m3.glb": build_cctv_led(),
        "cctv_micro_m3.glb": build_cctv_micro(),
        "cctv_micro_led_m3.glb": build_cctv_micro_led(),
    }
    for fname, mesh in exports.items():
        p = os.path.join(MODEL_DIR, fname)
        mesh.export_glb(p, fname.replace(".glb", ""))
        shutil.copy2(p, os.path.join(REL_MODEL_DIR, fname))

    sync_cameras_in_scene()
    print(f"Exported {len(exports)} stylized CCTV GLB assets and synced panopticon.json.")


if __name__ == "__main__":
    main()
