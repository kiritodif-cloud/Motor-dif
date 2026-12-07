"""Generador procedural de bancas urbanas y vehiculos manejables low-poly facetados (Flat Shading)
para Proyecto PANOPTICON.

Reutiliza FacetedMesh, atlas PBR y utilidades de build_stylized_bots.py y build_stylized_cameras.py.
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
from build_stylized_cameras import (
    add_bevel_prism_x,
    add_bevel_prism_y,
    add_bevel_prism_z,
    add_prism_y,
)

PAL = {
    "iron":        [0.14, 0.16, 0.20, 1.0],
    "steel":       [0.46, 0.51, 0.58, 1.0],
    "alloy":       [0.74, 0.78, 0.84, 1.0],
    "wood_a":      [0.54, 0.33, 0.18, 1.0],
    "wood_b":      [0.46, 0.28, 0.15, 1.0],
    "wood_dark":   [0.34, 0.21, 0.12, 1.0],
    "tire":        [0.12, 0.13, 0.15, 1.0],
    "glass":       [0.14, 0.20, 0.28, 1.0],
    "pol_black":   [0.13, 0.15, 0.20, 1.0],
    "pol_white":   [0.88, 0.91, 0.95, 1.0],
    "tech_slate":  [0.24, 0.30, 0.38, 1.0],
    "tech_trim":   [0.16, 0.19, 0.24, 1.0],
    "civ_burg":    [0.58, 0.16, 0.22, 1.0],
    "civ_trim":    [0.17, 0.18, 0.22, 1.0],
    "amber":       [0.98, 0.68, 0.15, 1.0],
    "cyan":        [0.28, 0.92, 1.00, 1.0],
    "headlight":   [1.00, 0.94, 0.80, 1.0],
    "taillight":   [0.95, 0.22, 0.18, 1.0],
}


def build_bench_park():
    """Banca de plaza clasica industrial (1.90m x 0.86m x 0.68m, apoyada en y=0)."""
    m = FacetedMesh()

    # Patas de hierro forjado y apoyabrazos curvos en ambos extremos
    for sx in (-1, 1):
        lx = sx * 0.80
        # Patas delanteras y traseras con zapatas
        m.add_bevel_box((lx, 0.21,  0.22), (0.08, 0.42, 0.08), PAL["iron"], PAL["steel"], bevel=0.010, zone="metal")
        m.add_bevel_box((lx, 0.21, -0.22), (0.08, 0.42, 0.08), PAL["iron"], PAL["steel"], bevel=0.010, zone="metal")
        m.add_bevel_box((lx, 0.03,  0.22), (0.12, 0.05, 0.12), PAL["iron"], bevel=0.008, zone="metal")
        m.add_bevel_box((lx, 0.03, -0.22), (0.12, 0.05, 0.12), PAL["iron"], bevel=0.008, zone="metal")
        # Travesano lateral + soporte de respaldo inclinado
        m.add_bevel_box((lx, 0.36,  0.00), (0.07, 0.06, 0.56), PAL["iron"], PAL["steel"], bevel=0.008, zone="metal")
        m.add_bevel_box((lx, 0.63, -0.26), (0.07, 0.48, 0.07), PAL["iron"], PAL["steel"], bevel=0.008, rot=(-0.18, 0.0, 0.0), zone="metal")
        # Apoyabrazos biselado
        m.add_bevel_box((lx, 0.60,  0.02), (0.09, 0.05, 0.48), PAL["steel"], shade(PAL["steel"], 1.15), bevel=0.010, zone="metal")
        m.add_bevel_box((lx, 0.48,  0.20), (0.06, 0.22, 0.06), PAL["iron"], bevel=0.008, zone="metal")

    # Barra estructural inferior
    m.add_bevel_box((0.0, 0.20, 0.0), (1.58, 0.05, 0.06), PAL["iron"], bevel=0.006, zone="metal")

    # 4 listones de asiento en madera calida biselada
    seat_z = (-0.16, -0.04, 0.08, 0.20)
    for i, sz in enumerate(seat_z):
        col = PAL["wood_a"] if i % 2 == 0 else PAL["wood_b"]
        m.add_bevel_box((0.0, 0.425, sz), (1.84, 0.055, 0.095), col, shade(col, 1.12), bevel=0.010)

    # 3 listones de respaldo ligeramente inclinados
    back_specs = [(0.58, -0.22), (0.71, -0.245), (0.835, -0.27)]
    for i, (by, bz) in enumerate(back_specs):
        col = PAL["wood_a"] if i % 2 == 0 else PAL["wood_b"]
        m.add_bevel_box((0.0, by, bz), (1.82, 0.095, 0.048), col, shade(col, 1.14), bevel=0.009, rot=(-0.18, 0.0, 0.0))

    return m


def build_bench_bus():
    """Banca municipal de paradero (2.80m x 0.90m x 0.58m, apoyada en y=0)."""
    m = FacetedMesh()

    # 3 pedestales de acero cepillado + divisores anti-apoyo
    for px in (-1.12, 0.0, 1.12):
        m.add_bevel_box((px, 0.21, 0.0), (0.12, 0.42, 0.44), PAL["iron"], PAL["steel"], bevel=0.014, zone="metal")
        m.add_bevel_box((px, 0.03, 0.0), (0.18, 0.05, 0.50), PAL["iron"], bevel=0.008, zone="metal")
        m.add_bevel_box((px, 0.54, 0.02), (0.06, 0.24, 0.38), PAL["steel"], PAL["alloy"], bevel=0.010, zone="metal")

    # Viga longitudinal metalica
    m.add_bevel_box((0.0, 0.37, 0.0), (2.60, 0.06, 0.24), PAL["iron"], bevel=0.008, zone="metal")

    # Asiento y respaldo municipal largo
    for i, sz in enumerate((-0.14, -0.02, 0.10, 0.21)):
        col = PAL["wood_dark"] if i % 2 == 0 else PAL["wood_b"]
        m.add_bevel_box((0.0, 0.43, sz), (2.74, 0.05, 0.09), col, shade(col, 1.12), bevel=0.009)
    for by, bz in ((0.60, -0.21), (0.74, -0.23), (0.87, -0.25)):
        m.add_bevel_box((0.0, by, bz), (2.72, 0.09, 0.045), PAL["steel"], PAL["alloy"], bevel=0.008, rot=(-0.12, 0.0, 0.0), zone="metal")

    # Tira luminosa ambar municipal en el lateral
    m.add_bevel_box((1.38, 0.43, 0.0), (0.03, 0.05, 0.36), PAL["amber"], PAL["amber"], bevel=0.005, zone="emis_amber")
    m.add_bevel_box((-1.38, 0.43, 0.0), (0.03, 0.05, 0.36), PAL["amber"], PAL["amber"], bevel=0.005, zone="emis_amber")

    return m


def _add_wheel(m, cx, radius, cz, width=0.22):
    """Rueda facetada de 8 lados con neumatico oscuro y rin metalico."""
    hw = width * 0.5
    sign = 1.0 if cx >= 0 else -1.0
    add_bevel_prism_x(m, cx - hw, cx + hw, radius, 8, PAL["tire"], center_y=radius, center_z=cz)
    # Rin metalico exterior + tapa central
    rim_in = cx + sign * (hw * 0.55)
    rim_out = cx + sign * (hw + 0.018)
    add_bevel_prism_x(m, rim_in, rim_out, radius * 0.60, 8, PAL["alloy"], center_y=radius, center_z=cz, zone="metal")
    hub_out = rim_out + sign * 0.015
    add_bevel_prism_x(m, rim_out - sign * 0.01, hub_out, radius * 0.24, 6, PAL["iron"], center_y=radius, center_z=cz, zone="metal")


def build_veh_police():
    """Patrulla Interceptor Panopticon (orientacion +Z adelante, apoyo y=0)."""
    m = FacetedMesh()

    # 4 ruedas (radio 0.36m)
    for wx in (-0.90, 0.90):
        for wz in (-1.36, 1.36):
            _add_wheel(m, wx, 0.36, wz, width=0.24)

    # Chasis inferior y faldon oscuro
    m.add_bevel_box((0.0, 0.34, 0.0), (1.76, 0.22, 4.08), PAL["pol_black"], PAL["tech_trim"], bevel=0.025, zone="metal")

    # Cuerpo principal: frente y trasera oscuros, puertas laterales blancas tacticas
    m.add_bevel_box((0.0, 0.68, 1.34), (1.88, 0.44, 1.48), PAL["pol_black"], shade(PAL["pol_black"], 1.15), bevel=0.045)
    m.add_bevel_box((0.0, 0.72, -1.34), (1.88, 0.48, 1.44), PAL["pol_black"], shade(PAL["pol_black"], 1.15), bevel=0.045)
    m.add_bevel_box((0.0, 0.68, 0.0), (1.92, 0.46, 1.42), PAL["pol_white"], shade(PAL["pol_white"], 1.04), bevel=0.035)
    # Insignia lateral dorada en puertas
    for sx in (-1, 1):
        m.add_bevel_box((sx * 0.97, 0.70, 0.10), (0.03, 0.14, 0.24), PAL["amber"], bevel=0.004, zone="emis_amber")

    # Paso de rueda / guardabarros marcados
    for sx in (-1, 1):
        for wz in (-1.36, 1.36):
            m.add_bevel_box((sx * 0.92, 0.56, wz), (0.16, 0.28, 0.82), PAL["pol_black"], PAL["tech_trim"], bevel=0.020)

    # Defensa delantera blindada (+Z) y parrilla
    m.add_bevel_box((0.0, 0.48, 2.13), (1.72, 0.34, 0.16), PAL["iron"], PAL["steel"], bevel=0.018, zone="metal")
    m.add_bevel_box((0.0, 0.60, 2.09), (0.86, 0.22, 0.08), PAL["iron"], bevel=0.008, zone="metal")

    # Cabina angulosa (cristales oscuros + techo tactico)
    m.add_bevel_box((0.0, 1.14, -0.14), (1.58, 0.48, 1.98), PAL["glass"], shade(PAL["glass"], 1.25), bevel=0.055, zone="metal")
    m.add_bevel_box((0.0, 1.40, -0.16), (1.46, 0.08, 1.72), PAL["pol_white"], shade(PAL["pol_white"], 1.05), bevel=0.018)

    # Barra de sirena policial en techo (cian + ambar emisivos)
    m.add_bevel_box((0.0, 1.47, 0.05), (1.16, 0.05, 0.24), PAL["iron"], bevel=0.008, zone="metal")
    m.add_bevel_box((-0.34, 1.53, 0.05), (0.40, 0.09, 0.22), PAL["cyan"], PAL["cyan"], bevel=0.012, zone="emis_cyan")
    m.add_bevel_box(( 0.34, 1.53, 0.05), (0.40, 0.09, 0.22), PAL["amber"], PAL["amber"], bevel=0.012, zone="emis_amber")
    m.add_bevel_box(( 0.00, 1.53, 0.05), (0.20, 0.09, 0.22), PAL["pol_white"], bevel=0.010, zone="metal")

    # Faros delanteros (+Z) y luces traseras (-Z)
    for sx in (-1, 1):
        m.add_bevel_box((sx * 0.68, 0.66, 2.09), (0.34, 0.12, 0.06), PAL["headlight"], PAL["headlight"], bevel=0.008, zone="emis_amber")
        m.add_bevel_box((sx * 0.66, 0.72, -2.07), (0.38, 0.12, 0.06), PAL["taillight"], PAL["taillight"], bevel=0.008, zone="emis_amber")

    return m


def build_veh_tech():
    """Furgoneta utilitaria de Vigilancia del Tecnico (orientacion +Z adelante, y=0)."""
    m = FacetedMesh()

    for wx in (-0.92, 0.92):
        for wz in (-1.42, 1.42):
            _add_wheel(m, wx, 0.39, wz, width=0.26)

    # Bastidor y defensa
    m.add_bevel_box((0.0, 0.36, 0.0), (1.82, 0.22, 4.24), PAL["tech_trim"], PAL["iron"], bevel=0.024, zone="metal")
    m.add_bevel_box((0.0, 0.44, 2.16), (1.86, 0.22, 0.16), PAL["iron"], PAL["steel"], bevel=0.016, zone="metal")

    # Modulo trasero alto de equipamiento + cabina delantera inclinada
    m.add_bevel_box((0.0, 1.06, -0.45), (1.96, 1.24, 3.24), PAL["tech_slate"], shade(PAL["tech_slate"], 1.12), bevel=0.045)
    m.add_bevel_box((0.0, 0.80, 1.55), (1.90, 0.68, 1.15), PAL["tech_slate"], shade(PAL["tech_slate"], 1.10), bevel=0.045)
    # Parabrisas amplio
    m.add_bevel_box((0.0, 1.32, 1.32), (1.76, 0.56, 0.74), PAL["glass"], shade(PAL["glass"], 1.20), bevel=0.040, rot=(-0.32, 0.0, 0.0), zone="metal")

    # Bandas reflectantes ambar emisivas laterales y modulo portaequipaje con antena/radar
    for sx in (-1, 1):
        m.add_bevel_box((sx * 0.99, 0.86, -0.35), (0.04, 0.12, 2.85), PAL["amber"], PAL["amber"], bevel=0.006, zone="emis_amber")
        m.add_bevel_box((sx * 0.98, 1.22, -0.85), (0.05, 0.38, 0.82), PAL["tech_trim"], bevel=0.008, zone="metal")

    # Rack de techo + domo de telemetria
    m.add_bevel_box((0.0, 1.72, -0.45), (1.64, 0.08, 2.55), PAL["iron"], PAL["steel"], bevel=0.010, zone="metal")
    add_bevel_prism_y(m, 1.74, 1.94, 0.32, 0.22, 8, PAL["pol_white"], PAL["alloy"], bevel=0.025, center_z=-0.55)
    add_prism_y(m, 1.76, 2.26, 0.025, 0.014, 6, PAL["iron"], PAL["steel"], center_x=0.52, center_z=-1.35, zone="metal")
    m.add_bevel_box((0.0, 1.78, 0.72), (0.58, 0.08, 0.18), PAL["amber"], PAL["amber"], bevel=0.010, zone="emis_amber")

    for sx in (-1, 1):
        m.add_bevel_box((sx * 0.68, 0.68, 2.12), (0.34, 0.14, 0.06), PAL["headlight"], PAL["headlight"], bevel=0.008, zone="emis_amber")
        m.add_bevel_box((sx * 0.70, 0.72, -2.08), (0.28, 0.18, 0.06), PAL["taillight"], PAL["taillight"], bevel=0.008, zone="emis_amber")

    return m


def build_veh_civil():
    """Sedan urbano compacto retro-futurista (orientacion +Z adelante, y=0)."""
    m = FacetedMesh()

    for wx in (-0.85, 0.85):
        for wz in (-1.28, 1.28):
            _add_wheel(m, wx, 0.34, wz, width=0.22)

    m.add_bevel_box((0.0, 0.32, 0.0), (1.72, 0.18, 3.88), PAL["civ_trim"], PAL["iron"], bevel=0.022, zone="metal")
    m.add_bevel_box((0.0, 0.62, 0.0), (1.84, 0.44, 3.98), PAL["civ_burg"], shade(PAL["civ_burg"], 1.14), bevel=0.048)

    # Capot esculpido y aleron trasero
    m.add_bevel_box((0.0, 0.82, 1.12), (1.42, 0.08, 1.26), shade(PAL["civ_burg"], 0.90), PAL["civ_burg"], bevel=0.016)
    m.add_bevel_box((0.0, 0.90, -1.82), (1.64, 0.06, 0.24), PAL["civ_trim"], PAL["steel"], bevel=0.008, zone="metal")

    # Cabina deportiva de vidrio oscuro + techo del mismo color
    m.add_bevel_box((0.0, 1.06, -0.18), (1.52, 0.44, 1.88), PAL["glass"], shade(PAL["glass"], 1.25), bevel=0.055, zone="metal")
    m.add_bevel_box((0.0, 1.30, -0.24), (1.38, 0.06, 1.48), PAL["civ_burg"], shade(PAL["civ_burg"], 1.18), bevel=0.014)

    for sx in (-1, 1):
        m.add_bevel_box((sx * 0.64, 0.62, 2.00), (0.34, 0.10, 0.06), PAL["headlight"], PAL["headlight"], bevel=0.008, zone="emis_amber")
        m.add_bevel_box((sx * 0.62, 0.66, -2.00), (0.40, 0.10, 0.06), PAL["taillight"], PAL["taillight"], bevel=0.008, zone="emis_amber")

    return m


def sync_world_assets_in_scene():
    with open(SCENE_PATH, "r", encoding="utf-8") as f:
        data = json.load(f)

    ents = data.get("entities", [])
    by_id = {e.get("id"): e for e in ents if e.get("id")}

    # Bancas mejoradas apoyadas en y=0
    bench_updates = {
        "bench_1":          ("assets/models/bench_park_m3.glb", [-4.5, 0.0, 2.0],   [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
        "bench_2":          ("assets/models/bench_park_m3.glb", [ 4.5, 0.0, 2.0],   [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
        "bench_3":          ("assets/models/bench_park_m3.glb", [ 0.0, 0.0,-3.2],   [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
        "bench_4":          ("assets/models/bench_park_m3.glb", [ 0.0, 0.0, 7.2],   [0.0, 3.1416, 0.0], [1.0, 1.0, 1.0]),
        "ent_w3_bench":     ("assets/models/bench_park_m3.glb", [-23.8, 0.0, 15.0], [0.0, 0.0, 0.0], [0.95, 1.0, 1.0]),
        "street_bus_bench": ("assets/models/bench_bus_m3.glb",  [ 0.0, 0.0, 19.7],  [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
    }
    for bid, (mesh, pos, rot, scl) in bench_updates.items():
        if bid in by_id:
            e = by_id[bid]
            e["mesh"] = mesh
            e["position"] = pos
            e["rotation"] = rot
            e["scale"] = scl
            e["color"] = [1.0, 1.0, 1.0, 1.0]
            e["emissive"] = 0.0

    # 3 Vehiculos manejables estacionados en las calzadas
    veh_specs = [
        ("veh_police", "assets/models/veh_police_m3.glb", [ 14.5, 0.0,  4.5], [0.0, 0.0, 0.0],     [14.5, 1.4,  6.7], [0.0, -0.18,  1.0]),
        ("veh_tech",   "assets/models/veh_tech_m3.glb",   [-14.5, 0.0,  4.5], [0.0, 3.14159, 0.0], [-14.5, 1.5, 2.2], [0.0, -0.18, -1.0]),
        ("veh_civil",  "assets/models/veh_civil_m3.glb",  [ -6.5, 0.0, 17.0], [0.0, 1.5708, 0.0],  [-4.3, 1.3, 17.0], [1.0, -0.18,  0.0]),
    ]
    for vid, mesh, pos, rot, hl_pos, hl_dir in veh_specs:
        vent = {
            "id": vid,
            "mesh": mesh,
            "position": pos,
            "rotation": rot,
            "scale": [1.0, 1.0, 1.0],
            "color": [1.0, 1.0, 1.0, 1.0],
            "emissive": 0.0,
            "blend_mode": "opaque",
        }
        if vid in by_id:
            by_id[vid].update(vent)
        else:
            ents.append(vent)
            by_id[vid] = vent

        hl_id = f"{vid}_hl"
        hl_ent = {
            "id": hl_id,
            "mesh": "cube",
            "position": hl_pos,
            "rotation": [0.0, 0.0, 0.0],
            "scale": [0.02, 0.02, 0.02],
            "color": [1.0, 0.95, 0.85, 1.0],
            "emissive": 0.0,
            "blend_mode": "opaque",
            "spot_light": {
                "color": [1.0, 0.95, 0.82],
                "intensity": 0.0,
                "radius": 24.0,
                "direction": hl_dir,
                "inner_angle": 18.0,
                "outer_angle": 36.0,
            },
        }
        if hl_id in by_id:
            by_id[hl_id].update(hl_ent)
        else:
            ents.append(hl_ent)
            by_id[hl_id] = hl_ent

    for target in (SCENE_PATH, REL_SCENE_PATH):
        os.makedirs(os.path.dirname(target), exist_ok=True)
        with open(target, "w", encoding="utf-8") as f:
            json.dump(data, f, indent=2, ensure_ascii=False)


def main():
    os.makedirs(MODEL_DIR, exist_ok=True)
    os.makedirs(REL_MODEL_DIR, exist_ok=True)

    exports = {
        "bench_park_m3.glb": build_bench_park(),
        "bench_bus_m3.glb":  build_bench_bus(),
        "veh_police_m3.glb": build_veh_police(),
        "veh_tech_m3.glb":   build_veh_tech(),
        "veh_civil_m3.glb":  build_veh_civil(),
    }
    for fname, mesh in exports.items():
        p = os.path.join(MODEL_DIR, fname)
        mesh.export_glb(p, fname.replace(".glb", ""))
        shutil.copy2(p, os.path.join(REL_MODEL_DIR, fname))

    sync_world_assets_in_scene()
    print(f"Exported {len(exports)} world bench/vehicle GLBs and synced panopticon.json.")


if __name__ == "__main__":
    main()
