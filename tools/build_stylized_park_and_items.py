"""Generador procedural de parque urbano mejorado, objetos de inventario y props interactivos
para Proyecto PANOPTICON (Flat Shading / Low-Poly estilizado).
"""

import json
import math
import os
import shutil
import struct
import zlib

from build_stylized_bots import (
    MODEL_DIR,
    REL_MODEL_DIR,
    ROOT_DIR,
    FacetedMesh,
    shade,
)
from build_stylized_cameras import (
    add_bevel_prism_x,
    add_bevel_prism_y,
    add_bevel_prism_z,
    add_prism_y,
)

TEX_DIR = os.path.join(ROOT_DIR, "assets", "textures")
REL_TEX_DIR = os.path.join(ROOT_DIR, "target", "release", "assets", "textures")

PAL = {
    "stone":       [0.64, 0.67, 0.70, 1.0],
    "stone_dark":  [0.44, 0.47, 0.52, 1.0],
    "stone_light": [0.78, 0.80, 0.84, 1.0],
    "water":       [0.18, 0.78, 0.94, 1.0],
    "iron":        [0.14, 0.16, 0.20, 1.0],
    "steel":       [0.52, 0.57, 0.64, 1.0],
    "alloy":       [0.78, 0.82, 0.88, 1.0],
    "brass":       [0.86, 0.66, 0.24, 1.0],
    "wood":        [0.52, 0.32, 0.17, 1.0],
    "wood_dark":   [0.34, 0.20, 0.11, 1.0],
    "slate_roof":  [0.20, 0.26, 0.33, 1.0],
    "foliage_a":   [0.20, 0.50, 0.24, 1.0],
    "foliage_b":   [0.28, 0.60, 0.28, 1.0],
    "foliage_c":   [0.15, 0.40, 0.20, 1.0],
    "cypress_a":   [0.14, 0.38, 0.22, 1.0],
    "cypress_b":   [0.19, 0.46, 0.26, 1.0],
    "flower_red":  [0.92, 0.24, 0.30, 1.0],
    "flower_gold": [0.98, 0.78, 0.18, 1.0],
    "flower_cyan": [0.28, 0.84, 0.96, 1.0],
    "amber":       [0.98, 0.68, 0.15, 1.0],
    "cyan":        [0.24, 0.92, 1.00, 1.0],
    "magenta":     [0.94, 0.24, 0.66, 1.0],
    "crimson":     [0.86, 0.18, 0.20, 1.0],
    "yellow":      [0.95, 0.76, 0.14, 1.0],
    "charcoal":    [0.16, 0.18, 0.22, 1.0],
    "leather":     [0.30, 0.20, 0.14, 1.0],
}


def _write_png_rgba(path, w, h, px_fn):
    raw = bytearray()
    for y in range(h):
        raw.append(0)
        for x in range(w):
            r, g, b, a = px_fn(x, y, w, h)
            raw.extend((
                max(0, min(255, int(r))),
                max(0, min(255, int(g))),
                max(0, min(255, int(b))),
                max(0, min(255, int(a))),
            ))

    def chunk(tag, data):
        return (
            struct.pack("!I", len(data))
            + tag
            + data
            + struct.pack("!I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    ihdr = struct.pack("!IIBBBBB", w, h, 8, 6, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(raw), 6)) + chunk(b"IEND", b"")
    with open(path, "wb") as f:
        f.write(png)


def _write_png_rgb(path, w, h, px_fn):
    raw = bytearray()
    for y in range(h):
        raw.append(0)
        for x in range(w):
            r, g, b = px_fn(x, y, w, h)
            raw.extend((max(0, min(255, int(r))), max(0, min(255, int(g))), max(0, min(255, int(b)))))

    def chunk(tag, data):
        return (
            struct.pack("!I", len(data))
            + tag
            + data
            + struct.pack("!I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    ihdr = struct.pack("!IIBBBBB", w, h, 8, 2, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(raw), 6)) + chunk(b"IEND", b"")
    with open(path, "wb") as f:
        f.write(png)


# ============================================================================
# 1. MODELOS ESTILIZADOS DEL PARQUE
# ============================================================================

def build_park_fountain():
    """Fuente octagonal monumental de 2 niveles con agua luminosa y chorros (y=0)."""
    m = FacetedMesh()
    # Escalon exterior octagonal y brocal tallado
    add_bevel_prism_y(m, 0.0, 0.16, 2.25, 2.15, 8, PAL["stone_dark"], PAL["stone"], bevel=0.03)
    add_bevel_prism_y(m, 0.14, 0.56, 1.95, 1.88, 8, PAL["stone"], PAL["stone_light"], bevel=0.04)
    # Anillo superior del brocal (moldura)
    add_bevel_prism_y(m, 0.52, 0.62, 2.02, 2.02, 8, PAL["stone_light"], shade(PAL["stone_light"], 1.06), bevel=0.025)
    # Espejo de agua inferior
    add_prism_y(m, 0.42, 0.54, 1.72, 1.72, 8, PAL["water"], shade(PAL["water"], 1.12), zone="emis_cyan")

    # Pedestal central estriado + cuenco medio
    add_bevel_prism_y(m, 0.45, 1.28, 0.46, 0.34, 8, PAL["stone_dark"], PAL["stone"], bevel=0.03)
    add_bevel_prism_y(m, 1.24, 1.48, 0.88, 1.04, 8, PAL["stone"], PAL["stone_light"], bevel=0.04)
    add_prism_y(m, 1.44, 1.51, 0.86, 0.86, 8, PAL["water"], shade(PAL["water"], 1.15), zone="emis_cyan")

    # Remate superior + boquillas metalicas
    add_bevel_prism_y(m, 1.46, 2.05, 0.24, 0.14, 8, PAL["stone_dark"], PAL["stone"], bevel=0.02)
    add_prism_y(m, 2.04, 2.22, 0.12, 0.05, 6, PAL["brass"], PAL["amber"], zone="metal")

    # 4 chorros arqueados facetados cayendo al espejo de agua
    for k in range(4):
        ang = k * (math.pi * 0.5) + 0.39
        for s in range(4):
            t = (s + 0.5) / 4.0
            rad = 0.24 + t * 0.92
            hy = 2.08 - 1.42 * (t * t) + 0.22 * math.sin(t * math.pi)
            m.add_bevel_box(
                (math.cos(ang) * rad, hy, math.sin(ang) * rad),
                (0.08, 0.18, 0.08),
                PAL["cyan"], shade(PAL["cyan"], 1.12), bevel=0.015,
                rot=(0.0, -ang, 0.35 * t), zone="emis_cyan",
            )
    return m


def build_park_tree():
    """Arbol de parque facetado con raices, ramas y copa en 3 volumenes (y=0, h~4.7m)."""
    m = FacetedMesh()
    # Raices y tronco hexagonal bifurcado
    add_bevel_prism_y(m, 0.0, 0.42, 0.38, 0.24, 6, PAL["wood_dark"], PAL["wood"], bevel=0.03)
    add_bevel_prism_y(m, 0.38, 2.25, 0.23, 0.16, 6, PAL["wood_dark"], PAL["wood"], bevel=0.02)
    # Ramas principales
    for bx, bz, rotz, rotx in ((0.42, 0.15, -0.58, 0.12), (-0.45, -0.18, 0.62, -0.15), (0.05, -0.42, 0.08, 0.60)):
        m.add_bevel_box((bx, 2.35, bz), (0.18, 1.15, 0.18), PAL["wood_dark"], PAL["wood"], bevel=0.02, rot=(rotx, 0.0, rotz))

    # Copas low-poly en 3 cumulos superpuestos
    m.add_bevel_box((0.0, 3.35, 0.0), (2.55, 1.65, 2.45), PAL["foliage_c"], PAL["foliage_a"], bevel=0.38)
    m.add_bevel_box((-0.72, 3.05, 0.45), (1.65, 1.35, 1.60), PAL["foliage_a"], PAL["foliage_b"], bevel=0.30, rot=(0.1, 0.4, 0.1))
    m.add_bevel_box((0.68, 3.12, -0.35), (1.70, 1.35, 1.65), PAL["foliage_a"], PAL["foliage_b"], bevel=0.30, rot=(-0.1, -0.3, -0.1))
    m.add_bevel_box((0.0, 4.25, 0.05), (1.55, 1.05, 1.50), PAL["foliage_b"], shade(PAL["foliage_b"], 1.12), bevel=0.28)
    return m


def build_park_cypress():
    """Cipres/pino ornamental escalonado de 3 pisos (y=0, h~4.4m)."""
    m = FacetedMesh()
    add_prism_y(m, 0.0, 1.10, 0.22, 0.16, 6, PAL["wood_dark"], PAL["wood"])
    add_bevel_prism_y(m, 0.90, 2.15, 1.12, 0.42, 7, PAL["cypress_a"], PAL["cypress_b"], bevel=0.05)
    add_bevel_prism_y(m, 1.85, 3.25, 0.90, 0.30, 7, PAL["cypress_b"], shade(PAL["cypress_b"], 1.08), bevel=0.04)
    add_bevel_prism_y(m, 2.90, 4.35, 0.62, 0.08, 7, PAL["foliage_b"], shade(PAL["foliage_b"], 1.14), bevel=0.03)
    return m


def build_park_bush():
    """Jardinera de piedra con seto ornamental y flores (1.65m x 0.72m x 0.78m, y=0)."""
    m = FacetedMesh()
    # Borde de jardinera en piedra
    m.add_bevel_box((0.0, 0.14, 0.0), (1.65, 0.28, 0.78), PAL["stone_dark"], PAL["stone"], bevel=0.025)
    # Tierra
    m.add_bevel_box((0.0, 0.26, 0.0), (1.46, 0.08, 0.58), PAL["wood_dark"], bevel=0.01)
    # Tres cumulos de arbusto
    for bx, sx, sy, col in ((-0.44, 0.56, 0.42, PAL["foliage_c"]), (0.0, 0.72, 0.52, PAL["foliage_a"]), (0.44, 0.56, 0.44, PAL["foliage_b"])):
        m.add_bevel_box((bx, 0.46, 0.0), (sx, sy, 0.58), col, shade(col, 1.12), bevel=0.11)
    # Brotes de flores
    flowers = [
        (-0.48, 0.64,  0.14, PAL["flower_red"]),
        (-0.18, 0.72, -0.12, PAL["flower_gold"]),
        ( 0.12, 0.73,  0.14, PAL["flower_cyan"]),
        ( 0.46, 0.65, -0.10, PAL["flower_red"]),
        ( 0.00, 0.74,  0.00, PAL["flower_gold"]),
    ]
    for fx, fy, fz, fc in flowers:
        m.add_bevel_box((fx, fy, fz), (0.11, 0.09, 0.11), fc, shade(fc, 1.15), bevel=0.02)
    return m


def build_park_pergola():
    """Pergola de madera y hierro con enredaderas (paso libre 2.9m ancho x 2.75m alto)."""
    m = FacetedMesh()
    for sx in (-1.65, 1.65):
        for sz in (-0.55, 0.55):
            m.add_bevel_box((sx, 0.14, sz), (0.28, 0.28, 0.28), PAL["stone_dark"], PAL["stone"], bevel=0.02)
            m.add_bevel_box((sx, 1.50, sz), (0.18, 2.55, 0.18), PAL["wood_dark"], PAL["wood"], bevel=0.018)
        m.add_bevel_box((sx, 2.84, 0.0), (0.22, 0.18, 1.55), PAL["iron"], PAL["steel"], bevel=0.015, zone="metal")

    # Vigas superiores longitudinales y listones
    for sz in (-0.55, 0.55):
        m.add_bevel_box((0.0, 2.92, sz), (3.85, 0.18, 0.18), PAL["wood"], shade(PAL["wood"], 1.12), bevel=0.018)
    for rx in (-1.50, -0.90, -0.30, 0.30, 0.90, 1.50):
        m.add_bevel_box((rx, 3.06, 0.0), (0.12, 0.11, 1.52), PAL["wood_dark"], PAL["wood"], bevel=0.012)

    # Enredaderas colgantes en las esquinas superiores
    for sx in (-1.45, 1.45):
        m.add_bevel_box((sx, 2.95, 0.0), (0.65, 0.34, 1.15), PAL["foliage_a"], PAL["foliage_b"], bevel=0.08)
        m.add_bevel_box((sx * 1.05, 2.38, 0.56), (0.28, 0.85, 0.14), PAL["foliage_b"], bevel=0.04)
    return m


def build_park_gazebo():
    """Cenador / kiosco octagonal abierto para refugio urbano (diametro ~3.6m, h~3.4m, y=0)."""
    m = FacetedMesh()
    add_bevel_prism_y(m, 0.0, 0.20, 1.95, 1.88, 6, PAL["stone_dark"], PAL["stone"], bevel=0.03)
    # 6 columnas perimetrales en radio 1.58m (deja paso abierto al frente +Z y atras -Z)
    R = 1.58
    pts = []
    for i in range(6):
        ang = i * (math.pi / 3.0) + math.pi / 6.0
        px, pz = math.cos(ang) * R, math.sin(ang) * R
        pts.append((px, pz, ang))
        add_prism_y(m, 0.20, 2.45, 0.09, 0.08, 6, PAL["iron"], PAL["steel"], center_x=px, center_z=pz, zone="metal")

    # Barandillas laterales (no en las aberturas N/S)
    for i in (0, 2, 3, 5):
        ax, az, _ = pts[i]
        bx, bz, _ = pts[(i + 1) % 6]
        mx, mz = (ax + bx) * 0.5, (az + bz) * 0.5
        ang = math.atan2(bz - az, bx - ax)
        length = math.hypot(bx - ax, bz - az) - 0.14
        m.add_bevel_box((mx, 0.88, mz), (length, 0.10, 0.10), PAL["wood"], bevel=0.01, rot=(0.0, -ang, 0.0))
        m.add_bevel_box((mx, 0.52, mz), (length, 0.56, 0.06), PAL["wood_dark"], PAL["wood"], bevel=0.01, rot=(0.0, -ang, 0.0))

    # Cornisa y techo hexagonal inclinado
    add_bevel_prism_y(m, 2.40, 2.60, 1.88, 2.02, 6, PAL["wood_dark"], PAL["wood"], bevel=0.03)
    add_bevel_prism_y(m, 2.58, 3.35, 2.06, 0.24, 6, PAL["slate_roof"], shade(PAL["slate_roof"], 1.18), bevel=0.04)
    add_prism_y(m, 3.34, 3.58, 0.12, 0.04, 6, PAL["brass"], PAL["amber"], zone="metal")
    # Farol colgante interior
    add_prism_y(m, 2.15, 2.42, 0.04, 0.04, 6, PAL["iron"], zone="metal")
    m.add_bevel_box((0.0, 2.05, 0.0), (0.24, 0.24, 0.24), PAL["amber"], PAL["amber"], bevel=0.04, zone="emis_amber")
    return m


def build_park_lamp():
    """Farola ornamental de parque en hierro oscuro y globo calido (h=3.6m, y=0)."""
    m = FacetedMesh()
    add_bevel_prism_y(m, 0.0, 0.45, 0.22, 0.15, 8, PAL["iron"], PAL["steel"], bevel=0.02, zone="metal")
    add_prism_y(m, 0.44, 3.05, 0.09, 0.06, 8, PAL["iron"], PAL["steel"], zone="metal")
    add_bevel_prism_y(m, 2.98, 3.12, 0.18, 0.22, 8, PAL["steel"], PAL["alloy"], bevel=0.02, zone="metal")
    add_bevel_prism_y(m, 3.10, 3.48, 0.22, 0.26, 8, PAL["amber"], PAL["amber"], bevel=0.04, zone="emis_amber")
    add_bevel_prism_y(m, 3.46, 3.65, 0.28, 0.06, 8, PAL["iron"], PAL["steel"], bevel=0.02, zone="metal")
    return m


def build_park_picnic():
    """Mesa urbana de ajedrez/picnic en madera y acero (2.0m x 0.78m x 1.46m, y=0)."""
    m = FacetedMesh()
    for sx in (-0.68, 0.68):
        m.add_bevel_box((sx, 0.36, 0.0), (0.10, 0.72, 0.85), PAL["iron"], PAL["steel"], bevel=0.012, zone="metal")
        m.add_bevel_box((sx, 0.22, 0.0), (0.10, 0.08, 1.44), PAL["iron"], PAL["steel"], bevel=0.01, zone="metal")
    m.add_bevel_box((0.0, 0.75, 0.0), (1.96, 0.07, 0.86), PAL["wood"], shade(PAL["wood"], 1.12), bevel=0.015)
    # Tablero de ajedrez incrustado en el centro
    m.add_bevel_box((0.0, 0.79, 0.0), (0.52, 0.02, 0.52), PAL["stone_light"], PAL["stone"], bevel=0.004)
    m.add_bevel_box((0.0, 0.795, 0.0), (0.44, 0.02, 0.44), PAL["charcoal"], bevel=0.002)
    for sz in (-0.58, 0.58):
        m.add_bevel_box((0.0, 0.43, sz), (1.88, 0.06, 0.28), PAL["wood_dark"], PAL["wood"], bevel=0.012)
    return m


def build_park_trashbin():
    """Papelera urbana metalica con aro superior cian (y=0, h=0.92m)."""
    m = FacetedMesh()
    add_bevel_prism_y(m, 0.0, 0.78, 0.26, 0.28, 8, PAL["iron"], PAL["steel"], bevel=0.02, zone="metal")
    add_bevel_prism_y(m, 0.76, 0.88, 0.30, 0.30, 8, PAL["foliage_a"], PAL["foliage_b"], bevel=0.015)
    add_bevel_prism_y(m, 0.88, 0.94, 0.24, 0.22, 8, PAL["alloy"], bevel=0.01, zone="metal")
    return m


def build_park_sign():
    """Totem informativo de mapa del parque con pantalla iluminada (y=0, h=2.05m)."""
    m = FacetedMesh()
    for sx in (-0.52, 0.52):
        m.add_bevel_box((sx, 0.95, 0.0), (0.12, 1.90, 0.14), PAL["iron"], PAL["steel"], bevel=0.014, zone="metal")
    m.add_bevel_box((0.0, 1.38, 0.0), (1.16, 0.92, 0.14), PAL["charcoal"], PAL["steel"], bevel=0.02, zone="metal")
    m.add_bevel_box((0.0, 1.38, 0.0), (0.98, 0.74, 0.17), PAL["cyan"], shade(PAL["cyan"], 0.9), bevel=0.008, zone="emis_cyan")
    m.add_bevel_box((0.0, 1.94, 0.0), (1.26, 0.14, 0.22), PAL["amber"], bevel=0.015, zone="emis_amber")
    return m


# ============================================================================
# 2. OBJETOS DE INVENTARIO Y PROPS INTERACTIVOS (y=0 en su centro/base)
# ============================================================================

def build_item_ladder():
    """Escalera telescopica plegada para recoger/sostener en inventario (1.55m)."""
    m = FacetedMesh()
    # Estabilizador inferior
    m.add_bevel_box((0.0, 0.04, 0.0), (0.76, 0.07, 0.14), PAL["amber"], PAL["yellow"], bevel=0.01)
    for sx in (-0.28, 0.28):
        m.add_bevel_box((sx, 0.78, 0.0), (0.07, 1.52, 0.11), PAL["alloy"], PAL["steel"], bevel=0.01, zone="metal")
        m.add_bevel_box((sx * 0.86, 0.84, 0.055), (0.055, 1.38, 0.07), PAL["steel"], PAL["alloy"], bevel=0.008, zone="metal")
    for ry in (0.22, 0.48, 0.74, 1.00, 1.26, 1.46):
        m.add_bevel_box((0.0, ry, 0.0), (0.54, 0.05, 0.065), PAL["amber"], PAL["yellow"], bevel=0.008)
    return m


def build_world_ladder():
    """Escalera extensible industrial de 2 tramos (7.45m altura) para alcanzar camaras CCTV (7.2m-8.2m)."""
    m = FacetedMesh()
    # Barra estabilizadora ancha en la base con zapatas antideslizantes
    m.add_bevel_box((0.0, 0.045, 0.0), (1.16, 0.08, 0.16), PAL["iron"], PAL["steel"], bevel=0.012, zone="metal")
    for sx in (-0.56, 0.56):
        m.add_bevel_box((sx, 0.05, 0.0), (0.14, 0.10, 0.20), PAL["amber"], PAL["yellow"], bevel=0.014)

    # Tramo inferior robusto (0.0m -> 4.30m) ligeramente inclinado o vertical en +/-0.39m
    for sx in (-0.39, 0.39):
        m.add_bevel_box((sx, 2.16, 0.0), (0.09, 4.30, 0.13), PAL["alloy"], PAL["steel"], bevel=0.014, zone="metal")
        # Pestillos de bloqueo entre tramos
        m.add_bevel_box((sx, 3.95, 0.05), (0.12, 0.22, 0.16), PAL["amber"], PAL["yellow"], bevel=0.014)

    # Tramo superior telescopico (3.65m -> 7.45m)
    for sx in (-0.31, 0.31):
        m.add_bevel_box((sx, 5.55, 0.07), (0.075, 3.80, 0.11), PAL["steel"], PAL["alloy"], bevel=0.012, zone="metal")
        # Topes superiores de apoyo en muro/poste
        m.add_bevel_box((sx, 7.42, 0.07), (0.11, 0.12, 0.18), PAL["amber"], PAL["yellow"], bevel=0.012)

    # 19 peldanos antideslizantes cada ~0.38m desde 0.32m hasta 7.16m
    for i in range(19):
        ry = 0.32 + i * 0.38
        is_upper = (ry > 4.10)
        w = 0.58 if is_upper else 0.72
        rz = 0.07 if is_upper else 0.0
        col = PAL["amber"] if (i % 4 == 0 or i >= 17) else PAL["steel"]
        m.add_bevel_box((0.0, ry, rz), (w, 0.06, 0.075), col, shade(col, 1.12), bevel=0.010, zone="metal")
    return m


def build_item_spray():
    """Bote de pintura en spray rebelde (bicolor cian/magenta con boquilla)."""
    m = FacetedMesh()
    add_bevel_prism_y(m, 0.0, 0.42, 0.14, 0.14, 8, PAL["charcoal"], PAL["steel"], bevel=0.018, zone="metal")
    add_bevel_prism_y(m, 0.14, 0.32, 0.146, 0.146, 8, PAL["magenta"], PAL["cyan"], bevel=0.01, zone="emis_cyan")
    add_bevel_prism_y(m, 0.40, 0.50, 0.12, 0.06, 8, PAL["alloy"], PAL["steel"], bevel=0.01, zone="metal")
    add_prism_y(m, 0.50, 0.58, 0.045, 0.045, 6, PAL["stone_light"], PAL["stone_light"])
    m.add_bevel_box((0.0, 0.54, 0.055), (0.04, 0.04, 0.04), PAL["cyan"], bevel=0.005, zone="emis_cyan")
    return m


def build_item_lockpick():
    """Kit de ganzua tactica (estuche + llave de tension + gancho de acero)."""
    m = FacetedMesh()
    m.add_bevel_box((0.0, 0.08, 0.0), (0.34, 0.07, 0.24), PAL["leather"], shade(PAL["leather"], 1.2), bevel=0.015)
    m.add_bevel_box((-0.07, 0.14, 0.0), (0.05, 0.04, 0.34), PAL["alloy"], PAL["steel"], bevel=0.008, zone="metal")
    m.add_bevel_box((-0.07, 0.14, 0.19), (0.11, 0.035, 0.045), PAL["amber"], bevel=0.006, zone="metal")
    m.add_bevel_box((0.08, 0.14, -0.02), (0.04, 0.035, 0.36), PAL["steel"], PAL["alloy"], bevel=0.006, zone="metal")
    m.add_bevel_box((0.11, 0.14, 0.17), (0.08, 0.035, 0.04), PAL["cyan"], bevel=0.005, zone="emis_cyan")
    return m


def build_item_pliers():
    """Alicate cortacables aislado con mangos rojos y mordaza de acero."""
    m = FacetedMesh()
    m.add_bevel_box((-0.07, 0.06, -0.11), (0.065, 0.05, 0.26), PAL["crimson"], shade(PAL["crimson"], 1.15), bevel=0.012, rot=(0.0, -0.22, 0.0))
    m.add_bevel_box(( 0.07, 0.06, -0.11), (0.065, 0.05, 0.26), PAL["crimson"], shade(PAL["crimson"], 1.15), bevel=0.012, rot=(0.0,  0.22, 0.0))
    add_prism_y(m, 0.03, 0.10, 0.075, 0.075, 6, PAL["steel"], PAL["alloy"], center_z=0.04, zone="metal")
    m.add_bevel_box((-0.04, 0.06, 0.16), (0.045, 0.045, 0.18), PAL["alloy"], PAL["steel"], bevel=0.008, rot=(0.0,  0.14, 0.0), zone="metal")
    m.add_bevel_box(( 0.04, 0.06, 0.16), (0.045, 0.045, 0.18), PAL["alloy"], PAL["steel"], bevel=0.008, rot=(0.0, -0.14, 0.0), zone="metal")
    return m


def build_item_screwdriver():
    """Destornillador industrial de mango amarillo y vastago cromado."""
    m = FacetedMesh()
    add_bevel_prism_y(m, 0.0, 0.24, 0.075, 0.065, 6, PAL["yellow"], PAL["amber"], bevel=0.014)
    add_bevel_prism_y(m, 0.07, 0.16, 0.082, 0.082, 6, PAL["charcoal"], bevel=0.008)
    add_prism_y(m, 0.24, 0.48, 0.024, 0.022, 6, PAL["alloy"], PAL["steel"], zone="metal")
    m.add_bevel_box((0.0, 0.50, 0.0), (0.05, 0.06, 0.018), PAL["iron"], PAL["steel"], bevel=0.004, zone="metal")
    return m


def build_item_radio():
    """Radio tactica pirata con antena y pantalla luminosa cian."""
    m = FacetedMesh()
    m.add_bevel_box((0.0, 0.22, 0.0), (0.24, 0.36, 0.12), PAL["charcoal"], PAL["steel"], bevel=0.02, zone="metal")
    m.add_bevel_box((0.0, 0.28, 0.058), (0.16, 0.10, 0.025), PAL["cyan"], PAL["cyan"], bevel=0.005, zone="emis_cyan")
    m.add_bevel_box((0.0, 0.13, 0.056), (0.15, 0.10, 0.02), PAL["iron"], PAL["steel"], bevel=0.004, zone="metal")
    add_prism_y(m, 0.39, 0.64, 0.024, 0.014, 6, PAL["iron"], PAL["steel"], center_x=0.07, zone="metal")
    add_prism_y(m, 0.39, 0.45, 0.032, 0.032, 6, PAL["amber"], PAL["amber"], center_x=-0.06, zone="emis_amber")
    return m


def build_item_flashlight():
    """Linterna tactica anodizada con haz LED brillante."""
    m = FacetedMesh()
    add_bevel_prism_y(m, 0.0, 0.30, 0.055, 0.058, 8, PAL["charcoal"], PAL["steel"], bevel=0.01, zone="metal")
    add_bevel_prism_y(m, 0.28, 0.42, 0.065, 0.095, 8, PAL["steel"], PAL["alloy"], bevel=0.012, zone="metal")
    add_prism_y(m, 0.41, 0.44, 0.082, 0.082, 8, PAL["amber"], PAL["amber"], zone="emis_amber")
    m.add_bevel_box((0.0, 0.22, 0.058), (0.04, 0.06, 0.02), PAL["cyan"], bevel=0.004, zone="emis_cyan")
    return m


def build_item_keycard():
    """Tarjeta magnetica de acceso nivel Panopticon."""
    m = FacetedMesh()
    m.add_bevel_box((0.0, 0.12, 0.0), (0.38, 0.24, 0.035), PAL["stone_light"], PAL["alloy"], bevel=0.008)
    m.add_bevel_box((0.0, 0.18, 0.0), (0.37, 0.06, 0.042), PAL["cyan"], PAL["cyan"], bevel=0.004, zone="emis_cyan")
    m.add_bevel_box((-0.10, 0.09, 0.0), (0.08, 0.07, 0.044), PAL["amber"], PAL["brass"], bevel=0.004, zone="emis_amber")
    return m


def build_item_battery():
    """Celula de energia portatil con indicador cian."""
    m = FacetedMesh()
    m.add_bevel_box((0.0, 0.16, 0.0), (0.28, 0.30, 0.20), PAL["charcoal"], PAL["steel"], bevel=0.02, zone="metal")
    m.add_bevel_box((0.0, 0.17, 0.0), (0.30, 0.10, 0.22), PAL["cyan"], PAL["cyan"], bevel=0.01, zone="emis_cyan")
    for sx in (-0.08, 0.08):
        add_prism_y(m, 0.30, 0.36, 0.035, 0.035, 6, PAL["brass"], PAL["amber"], center_x=sx, zone="metal")
    return m


def build_item_tablet():
    """Tableta tactica portatil para visualizar camaras CCTV en tiempo real."""
    m = FacetedMesh()
    # Carcasa blindada y protectores de goma en esquinas
    m.add_bevel_box((0.0, 0.08, 0.0), (0.48, 0.045, 0.34), PAL["charcoal"], PAL["steel"], bevel=0.014, zone="metal")
    for sx in (-0.23, 0.23):
        for sz in (-0.16, 0.16):
            m.add_bevel_box((sx, 0.08, sz), (0.06, 0.055, 0.06), PAL["iron"], bevel=0.008)
    # Pantalla iluminada con icono de cuadrante CCTV cian y LED ambar de grabacion
    m.add_bevel_box((0.0, 0.106, 0.0), (0.38, 0.012, 0.25), PAL["slate_roof"], shade(PAL["slate_roof"], 1.25), bevel=0.004)
    m.add_bevel_box((-0.09, 0.112, -0.055), (0.16, 0.008, 0.10), PAL["cyan"], PAL["cyan"], bevel=0.003, zone="emis_cyan")
    m.add_bevel_box(( 0.09, 0.112, -0.055), (0.16, 0.008, 0.10), PAL["cyan"], PAL["cyan"], bevel=0.003, zone="emis_cyan")
    m.add_bevel_box((-0.09, 0.112,  0.055), (0.16, 0.008, 0.10), PAL["cyan"], PAL["cyan"], bevel=0.003, zone="emis_cyan")
    m.add_bevel_box(( 0.09, 0.112,  0.055), (0.16, 0.008, 0.10), PAL["amber"], PAL["amber"], bevel=0.003, zone="emis_amber")
    # Antena receptora lateral y boton home
    add_prism_y(m, 0.08, 0.20, 0.014, 0.010, 6, PAL["steel"], PAL["alloy"], center_x=0.22, center_z=-0.14, zone="metal")
    return m


def build_world_locker():
    """Taquilla tactica cerrada con candado ambar (para forzar con ganzua)."""
    m = FacetedMesh()
    m.add_bevel_box((0.0, 0.68, 0.0), (0.86, 1.36, 0.58), PAL["slate_roof"], PAL["steel"], bevel=0.025, zone="metal")
    m.add_bevel_box((0.0, 0.68, 0.28), (0.74, 1.20, 0.05), PAL["charcoal"], PAL["steel"], bevel=0.012, zone="metal")
    m.add_bevel_box((0.28, 0.72, 0.32), (0.10, 0.16, 0.06), PAL["amber"], PAL["amber"], bevel=0.01, zone="emis_amber")
    return m


def build_world_graffiti():
    """Mural de graffiti rebelde estilizado 'OJO TACHADO'."""
    m = FacetedMesh()
    m.add_bevel_box((0.0, 0.0, 0.0), (1.15, 0.72, 0.04), PAL["charcoal"], bevel=0.01)
    m.add_bevel_box((0.0, 0.04, 0.022), (0.86, 0.28, 0.02), PAL["cyan"], PAL["cyan"], bevel=0.01, zone="emis_cyan")
    m.add_bevel_box((0.0, 0.04, 0.032), (0.20, 0.20, 0.02), PAL["charcoal"], bevel=0.008)
    m.add_bevel_box((0.0, 0.0, 0.042), (0.96, 0.11, 0.02), PAL["magenta"], PAL["magenta"], bevel=0.006, rot=(0.0, 0.0, 0.42), zone="emis_amber")
    return m


# ============================================================================
# 3. TEXTURAS PROCEDURALES (CESPED DE PARQUE + ATLAS DE ICONOS 3x3)
# ============================================================================

def generate_park_textures():
    os.makedirs(TEX_DIR, exist_ok=True)
    os.makedirs(REL_TEX_DIR, exist_ok=True)

    N = 256
    def grass_alb(x, y, w, h):
        stripe = 8 if ((x // 32) % 2 == 0) else -6
        noise = int(10 * math.sin(x * 0.47 + y * 0.23) + 7 * math.cos(x * 0.19 - y * 0.61))
        r = 56 + stripe // 2 + noise
        g = 128 + stripe + noise
        b = 54 + stripe // 3 + noise // 2
        if ((x * 73 + y * 139) % 401) == 0:
            return (195, 210, 95)
        return (r, g, b)

    def grass_nrm(x, y, w, h):
        nx = 128 + int(16 * math.sin(x * 0.7 + y * 0.4))
        ny = 128 + int(16 * math.cos(x * 0.5 - y * 0.8))
        return (nx, ny, 246)

    def grass_mr(x, y, w, h):
        return (230, 232, 0)

    files = {}
    for suffix, fn in (("albedo", grass_alb), ("normal", grass_nrm), ("mr", grass_mr)):
        fname = f"park_grass_{suffix}.png"
        p = os.path.join(TEX_DIR, fname)
        _write_png_rgb(p, N, N, fn)
        shutil.copy2(p, os.path.join(REL_TEX_DIR, fname))
        files[suffix] = p

    # Atlas de iconos 512x384 (4x3 celdas de 128x128) para ui_slot
    # (0,0) Escalera, (1,0) Spray,          (2,0) Ganzua,   (3,0) Tableta CCTV
    # (0,1) Alicate,  (1,1) Destornillador, (2,1) Radio,    (3,1) Libre
    # (0,2) Linterna, (1,2) Tarjeta,        (2,2) Bateria,  (3,2) Libre
    W, H = 512, 384
    cell = 128
    buf = [[(0, 0, 0, 0) for _ in range(W)] for _ in range(H)]

    def plot(cx, cy, x, y, col):
        px = cx * cell + int(x)
        py = cy * cell + int(y)
        if 0 <= px < W and 0 <= py < H:
            buf[py][px] = col

    def fill_rect(cx, cy, x0, y0, x1, y1, col):
        for py in range(max(0, int(y0)), min(cell, int(y1))):
            for px in range(max(0, int(x0)), min(cell, int(x1))):
                plot(cx, cy, px, py, col)

    def fill_circle(cx, cy, ox, oy, rad, col):
        r2 = rad * rad
        for py in range(max(0, int(oy - rad)), min(cell, int(oy + rad) + 1)):
            for px in range(max(0, int(ox - rad)), min(cell, int(ox + rad) + 1)):
                if (px - ox) ** 2 + (py - oy) ** 2 <= r2:
                    plot(cx, cy, px, py, col)

    def draw_line(cx, cy, x0, y0, x1, y1, thickness, col):
        steps = max(4, int(math.hypot(x1 - x0, y1 - y0) * 2))
        rad = thickness * 0.5
        for i in range(steps + 1):
            t = i / steps
            fill_circle(cx, cy, x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, rad, col)

    # Fondo suave circular en cada celda para contraste sobre slot oscuro
    for cy in range(3):
        for cx in range(4):
            fill_circle(cx, cy, 64, 64, 52, (28, 36, 50, 215))

    C_STEEL = (205, 218, 232, 255)
    C_DARK = (40, 46, 58, 255)
    C_AMBER = (248, 178, 38, 255)
    C_CYAN = (64, 235, 255, 255)
    C_MAG = (240, 62, 168, 255)
    C_RED = (230, 52, 56, 255)
    C_GOLD = (255, 210, 60, 255)
    C_WHITE = (248, 250, 255, 255)

    # (0,0) Escalera
    draw_line(0, 0, 34, 108, 56, 20, 9, C_STEEL)
    draw_line(0, 0, 72, 108, 94, 20, 9, C_STEEL)
    for k in range(5):
        t = (k + 0.6) / 5.4
        lx = 34 + 22 * t
        rx = 72 + 22 * t
        yy = 108 - 88 * t
        draw_line(0, 0, lx, yy, rx, yy, 6, C_AMBER)

    # (1,0) Pintura en Spray
    fill_rect(1, 0, 42, 44, 82, 108, C_DARK)
    fill_rect(1, 0, 42, 60, 82, 90, C_MAG)
    fill_rect(1, 0, 48, 34, 76, 44, C_STEEL)
    fill_rect(1, 0, 54, 22, 70, 34, C_WHITE)
    fill_circle(1, 0, 92, 26, 7, C_CYAN)
    fill_circle(1, 0, 102, 20, 5, C_CYAN)
    fill_circle(1, 0, 98, 36, 4, C_MAG)

    # (2,0) Ganzua
    draw_line(2, 0, 28, 98, 76, 36, 7, C_STEEL)
    draw_line(2, 0, 76, 36, 94, 42, 6, C_CYAN)
    draw_line(2, 0, 46, 102, 92, 56, 7, C_AMBER)
    draw_line(2, 0, 92, 56, 102, 44, 6, C_GOLD)

    # (0,1) Alicate
    draw_line(0, 1, 34, 102, 58, 60, 11, C_RED)
    draw_line(0, 1, 94, 102, 70, 60, 11, C_RED)
    fill_circle(0, 1, 64, 56, 12, C_STEEL)
    draw_line(0, 1, 58, 52, 48, 22, 9, C_STEEL)
    draw_line(0, 1, 70, 52, 80, 22, 9, C_STEEL)

    # (1,1) Destornillador
    draw_line(1, 1, 28, 100, 56, 72, 16, C_AMBER)
    draw_line(1, 1, 36, 92, 48, 80, 18, C_DARK)
    draw_line(1, 1, 56, 72, 98, 30, 6, C_STEEL)
    fill_circle(1, 1, 100, 28, 5, C_WHITE)

    # (2,1) Radio
    fill_rect(2, 1, 40, 42, 84, 108, C_DARK)
    fill_rect(2, 1, 46, 50, 78, 68, C_CYAN)
    fill_rect(2, 1, 72, 18, 80, 44, C_STEEL)
    fill_circle(2, 1, 50, 36, 5, C_AMBER)
    draw_line(2, 1, 92, 22, 98, 34, 4, C_CYAN)
    draw_line(2, 1, 102, 16, 108, 38, 4, C_CYAN)

    # (0,2) Linterna
    draw_line(0, 2, 26, 98, 72, 52, 15, C_DARK)
    draw_line(0, 2, 68, 56, 86, 38, 22, C_STEEL)
    draw_line(0, 2, 86, 38, 108, 20, 18, C_AMBER)
    fill_circle(0, 2, 88, 36, 9, C_GOLD)

    # (1,2) Tarjeta
    fill_rect(1, 2, 22, 40, 106, 92, C_WHITE)
    fill_rect(1, 2, 22, 50, 106, 62, C_CYAN)
    fill_rect(1, 2, 32, 68, 52, 82, C_GOLD)

    # (2,2) Bateria
    fill_rect(2, 2, 36, 34, 92, 104, C_DARK)
    fill_rect(2, 2, 42, 24, 54, 34, C_AMBER)
    fill_rect(2, 2, 74, 24, 86, 34, C_AMBER)
    fill_rect(2, 2, 36, 56, 92, 80, C_CYAN)
    draw_line(2, 2, 68, 42, 56, 68, 6, C_WHITE)
    draw_line(2, 2, 56, 68, 70, 68, 6, C_WHITE)
    draw_line(2, 2, 70, 68, 58, 92, 6, C_WHITE)

    # (3,0) Tableta CCTV
    fill_rect(3, 0, 20, 32, 108, 96, C_DARK)
    fill_rect(3, 0, 26, 38, 102, 84, C_STEEL)
    fill_rect(3, 0, 30, 42, 62, 60, C_CYAN)
    fill_rect(3, 0, 66, 42, 98, 60, C_CYAN)
    fill_rect(3, 0, 30, 64, 62, 80, C_CYAN)
    fill_rect(3, 0, 66, 64, 98, 80, C_AMBER)
    fill_circle(3, 0, 64, 90, 4, C_WHITE)
    fill_rect(3, 0, 94, 18, 100, 34, C_STEEL)

    atlas_path = os.path.join(TEX_DIR, "panopticon_items_atlas.png")
    _write_png_rgba(atlas_path, W, H, lambda x, y, w, h: buf[y][x])
    shutil.copy2(atlas_path, os.path.join(REL_TEX_DIR, "panopticon_items_atlas.png"))
    print("Generated park_grass_* and panopticon_items_atlas.png")


def sync_park_and_items_in_scene():
    scene_path = os.path.join(ROOT_DIR, "assets", "panopticon.json")
    rel_scene_path = os.path.join(ROOT_DIR, "target", "release", "assets", "panopticon.json")
    with open(scene_path, "r", encoding="utf-8") as f:
        data = json.load(f)

    ents = data.get("entities", [])
    remove_ids = {
        "city_park_water",
        "city_tree_1_tr", "city_tree_1_cr", "city_tree_2_tr", "city_tree_2_cr",
        "city_tree_3_tr", "city_tree_3_cr", "city_tree_4_tr", "city_tree_4_cr",
        "city_tree_5_tr", "city_tree_5_cr", "city_tree_6_tr", "city_tree_6_cr",
        "city_tree_7_tr", "city_tree_7_cr", "city_tree_8_tr", "city_tree_8_cr",
    }
    ents = [
        e for e in ents
        if e.get("id") not in remove_ids
        and not e.get("id", "").startswith("city_park_extra_")
        and not e.get("id", "").startswith("pickup_")
        and not e.get("id", "").startswith("locker_")
        and not e.get("id", "").startswith("deployed_ladder_")
        and not e.get("id", "").startswith("graffiti_tag_")
        and not e.get("id", "").startswith("service_panel_")
        and e.get("id") != "player_flashlight_spot"
    ]
    by_id = {e.get("id"): e for e in ents if e.get("id")}

    def upsert(ent):
        eid = ent["id"]
        if eid in by_id:
            by_id[eid].update(ent)
        else:
            ents.append(ent)
            by_id[eid] = ent

    def std_ent(eid, mesh, pos, rot=(0.0, 0.0, 0.0), scale=(1.0, 1.0, 1.0), col=(1.0, 1.0, 1.0, 1.0), emissive=0.0):
        return {
            "id": eid,
            "mesh": mesh,
            "position": list(pos),
            "rotation": list(rot),
            "scale": list(scale),
            "color": list(col),
            "emissive": emissive,
            "blend_mode": "opaque",
        }

    # Cesped del Parque Sur con textura PBR
    upsert({
        "id": "city_park_lawn",
        "mesh": "cube",
        "position": [0.0, 0.06, 50.5],
        "rotation": [0.0, 0.0, 0.0],
        "scale": [24.5, 0.05, 16.5],
        "color": [0.95, 0.98, 0.95, 1.0],
        "emissive": 0.0,
        "blend_mode": "opaque",
        "texture": "assets/textures/park_grass_albedo.png",
        "uv_scale": [8.0, 5.5],
        "pbr_material": {
            "normal_map": "assets/textures/park_grass_normal.png",
            "metallic_roughness_map": "assets/textures/park_grass_mr.png",
            "metallic": 0.0,
            "roughness": 0.9,
            "normal_scale": 1.1,
            "emissive_intensity": 0.0,
        },
    })

    # Fuente monumental + plazoleta central
    upsert(std_ent("city_park_fount", "assets/models/park_fountain_m3.glb", [0.0, 0.08, 50.5]))
    upsert({
        "id": "city_park_extra_fount_pad",
        "mesh": "cylinder",
        "position": [0.0, 0.082, 50.5],
        "rotation": [0.0, 0.0, 0.0],
        "scale": [6.4, 0.04, 6.4],
        "color": [0.76, 0.78, 0.82, 1.0],
        "emissive": 0.0,
        "blend_mode": "opaque",
        "texture": "assets/textures/sidewalk_albedo.png",
        "uv_scale": [3.0, 3.0],
    })
    upsert({
        "id": "city_park_extra_fount_light",
        "mesh": "cube",
        "position": [0.0, 1.25, 50.5],
        "rotation": [0.0, 0.0, 0.0],
        "scale": [0.02, 0.02, 0.02],
        "color": [0.25, 0.85, 1.0, 1.0],
        "emissive": 0.0,
        "blend_mode": "opaque",
        "point_light": {"color": [0.22, 0.84, 1.0], "intensity": 2.2, "radius": 9.0},
    })

    # Bordillos de piedra delimitando el parque (con pasos libres N/S/E/W)
    curb_specs = [
        ("city_park_extra_curb_nw", [-7.0, 0.14, 42.15], [10.8, 0.16, 0.30]),
        ("city_park_extra_curb_ne", [ 7.0, 0.14, 42.15], [10.8, 0.16, 0.30]),
        ("city_park_extra_curb_sw", [-7.0, 0.14, 58.85], [10.8, 0.16, 0.30]),
        ("city_park_extra_curb_se", [ 7.0, 0.14, 58.85], [10.8, 0.16, 0.30]),
        ("city_park_extra_curb_wn", [-12.35, 0.14, 45.4], [0.30, 0.16, 6.6]),
        ("city_park_extra_curb_ws", [-12.35, 0.14, 55.6], [0.30, 0.16, 6.6]),
        ("city_park_extra_curb_en", [ 12.35, 0.14, 45.4], [0.30, 0.16, 6.6]),
        ("city_park_extra_curb_es", [ 12.35, 0.14, 55.6], [0.30, 0.16, 6.6]),
    ]
    for cid, cpos, cscl in curb_specs:
        upsert(std_ent(cid, "cube", cpos, scale=cscl, col=(0.56, 0.59, 0.63, 1.0)))

    # Pergolas de entrada, Cenador, Mesas de ajedrez, Jardineras, Farolas, Papeleras, Cartel
    upsert(std_ent("city_park_extra_pergola_n", "assets/models/park_pergola_m3.glb", [0.0, 0.06, 42.4]))
    upsert(std_ent("city_park_extra_pergola_s", "assets/models/park_pergola_m3.glb", [0.0, 0.06, 58.6]))
    upsert(std_ent("city_park_extra_gazebo", "assets/models/park_gazebo_m3.glb", [-7.6, 0.06, 54.8]))
    upsert({
        "id": "city_park_extra_gazebo_lamp",
        "mesh": "cube",
        "position": [-7.6, 2.05, 54.8],
        "rotation": [0.0, 0.0, 0.0],
        "scale": [0.02, 0.02, 0.02],
        "color": [1.0, 0.85, 0.55, 1.0],
        "emissive": 0.0,
        "blend_mode": "opaque",
        "point_light": {"color": [1.0, 0.82, 0.52], "intensity": 2.4, "radius": 8.5},
    })
    upsert(std_ent("city_park_extra_picnic_1", "assets/models/park_picnic_m3.glb", [7.6, 0.06, 54.6]))
    upsert(std_ent("city_park_extra_picnic_2", "assets/models/park_picnic_m3.glb", [7.6, 0.06, 46.4]))
    upsert(std_ent("city_park_extra_bin_1", "assets/models/park_trashbin_m3.glb", [-2.2, 0.06, 46.8]))
    upsert(std_ent("city_park_extra_bin_2", "assets/models/park_trashbin_m3.glb", [2.2, 0.06, 54.2]))
    upsert(std_ent("city_park_extra_sign", "assets/models/park_sign_m3.glb", [-2.6, 0.06, 42.2], rot=(0.0, 0.28, 0.0)))

    bush_coords = [
        (-5.5, 43.4, 0.0), (5.5, 43.4, 0.0),
        (-10.4, 48.0, 1.5708), (10.4, 48.0, 1.5708),
        (-10.4, 53.0, 1.5708), (10.4, 53.0, 1.5708),
    ]
    for bi, (bx, bz, brot) in enumerate(bush_coords, 1):
        upsert(std_ent(f"city_park_extra_bush_{bi}", "assets/models/park_bush_m3.glb", [bx, 0.06, bz], rot=(0.0, brot, 0.0)))

    lamp_coords = [(-2.9, 47.4), (2.9, 47.4), (-2.9, 53.6), (2.9, 53.6)]
    for li, (lx, lz) in enumerate(lamp_coords, 1):
        upsert(std_ent(f"city_park_extra_lamp_{li}", "assets/models/park_lamp_m3.glb", [lx, 0.06, lz]))
        upsert({
            "id": f"city_park_extra_lamp_{li}_bulb",
            "mesh": "cube",
            "position": [lx, 3.35, lz],
            "rotation": [0.0, 0.0, 0.0],
            "scale": [0.02, 0.02, 0.02],
            "color": [1.0, 0.88, 0.62, 1.0],
            "emissive": 0.0,
            "blend_mode": "opaque",
            "point_light": {"color": [1.0, 0.86, 0.58], "intensity": 1.6, "radius": 11.0},
        })

    # Arboles mejorados en parque y avenidas
    for ti, (tx, tz) in enumerate(((-9.5, 44.5), (9.5, 44.5), (-9.5, 56.5), (9.5, 56.5)), 1):
        upsert(std_ent(f"city_tree_{ti}", "assets/models/park_tree_m3.glb", [tx, 0.06, tz]))
    for ti, (tx, tz) in enumerate(((-28.0, -33.2), (28.0, -33.2), (-42.2, -6.0), (42.2, 10.0)), 5):
        upsert(std_ent(f"city_tree_{ti}", "assets/models/park_cypress_m3.glb", [tx, 0.05, tz]))
    upsert(std_ent("city_park_extra_cyp_1", "assets/models/park_cypress_m3.glb", [-11.8, 0.06, 42.3]))
    upsert(std_ent("city_park_extra_cyp_2", "assets/models/park_cypress_m3.glb", [ 11.8, 0.06, 42.3]))

    # Keycards mejoradas a modelo 3D
    if "keycard_1" in by_id:
        by_id["keycard_1"]["mesh"] = "assets/models/item_keycard_m3.glb"
        by_id["keycard_1"]["scale"] = [1.5, 1.5, 1.5]
        by_id["keycard_1"]["color"] = [1.0, 1.0, 1.0, 1.0]
        by_id["keycard_1"]["emissive"] = 0.0
    if "keycard_2" in by_id:
        by_id["keycard_2"]["mesh"] = "assets/models/item_keycard_m3.glb"
        by_id["keycard_2"]["scale"] = [1.5, 1.5, 1.5]
        by_id["keycard_2"]["color"] = [1.0, 1.0, 1.0, 1.0]
        by_id["keycard_2"]["emissive"] = 0.0

    # Pickups del mundo (Escalera, Spray, Ganzua, Alicate, Destornillador, Radio, Linterna, Bateria)
    pickups = [
        ("pickup_ladder_1",      "assets/models/item_ladder_m3.glb",      [-7.6, 0.28, 54.8],  [1.0, 1.0, 1.0]),
        ("pickup_ladder_2",      "assets/models/item_ladder_m3.glb",      [-44.0, 0.08, -24.5],[1.0, 1.0, 1.0]),
        ("pickup_spray_1",       "assets/models/item_spray_m3.glb",       [-20.8, 0.10, 3.2],  [1.25, 1.25, 1.25]),
        ("pickup_spray_2",       "assets/models/item_spray_m3.glb",       [-3.2, 0.10, 51.8],  [1.25, 1.25, 1.25]),
        ("pickup_lockpick_1",    "assets/models/item_lockpick_m3.glb",    [-29.0, 0.12, 8.2],  [1.45, 1.45, 1.45]),
        ("pickup_lockpick_2",    "assets/models/item_lockpick_m3.glb",    [7.6, 0.86, 54.6],   [1.45, 1.45, 1.45]),
        ("pickup_pliers_1",      "assets/models/item_pliers_m3.glb",      [21.2, 0.10, -19.5], [1.45, 1.45, 1.45]),
        ("pickup_pliers_2",      "assets/models/item_pliers_m3.glb",      [-20.5, 0.12, 13.8], [1.45, 1.45, 1.45]),
        ("pickup_screwdriver_1", "assets/models/item_screwdriver_m3.glb", [29.5, 0.12, -7.2],  [1.40, 1.40, 1.40]),
        ("pickup_screwdriver_2", "assets/models/item_screwdriver_m3.glb", [-18.8, 0.10, -6.0], [1.40, 1.40, 1.40]),
        ("pickup_radio_1",       "assets/models/item_radio_m3.glb",       [-21.2, 0.88, -11.4],[1.35, 1.35, 1.35]),
        ("pickup_radio_2",       "assets/models/item_radio_m3.glb",       [21.5, 0.12, 12.0],  [1.35, 1.35, 1.35]),
        ("pickup_flashlight_1",  "assets/models/item_flashlight_m3.glb",  [-5.0, 0.10, -18.5], [1.40, 1.40, 1.40]),
        ("pickup_flashlight_2",  "assets/models/item_flashlight_m3.glb",  [-6.6, 0.28, 55.2],  [1.40, 1.40, 1.40]),
        ("pickup_battery_1",     "assets/models/item_battery_m3.glb",     [25.5, 0.10, -22.5], [1.35, 1.35, 1.35]),
        ("pickup_battery_2",     "assets/models/item_battery_m3.glb",     [-47.5, 0.10, -26.5],[1.35, 1.35, 1.35]),
        ("pickup_tablet_1",      "assets/models/item_tablet_m3.glb",      [23.2, 0.88, 11.8],  [1.25, 1.25, 1.25]),
        ("pickup_tablet_2",      "assets/models/item_tablet_m3.glb",      [-7.2, 0.28, 54.4],  [1.25, 1.25, 1.25]),
    ]
    for pid, pmesh, ppos, pscl in pickups:
        upsert(std_ent(pid, pmesh, ppos, scale=pscl))

    # Taquillas cerradas (forzar con Ganzua)
    lockers = [
        ("locker_1", [25.0, 0.06, 10.2],   [0.0, -1.5708, 0.0]),
        ("locker_2", [-52.0, 0.06, -19.5], [0.0,  0.0,    0.0]),
        ("locker_3", [-16.2, 0.08, 25.0],  [0.0,  1.5708, 0.0]),
    ]
    for lid, lpos, lrot in lockers:
        upsert(std_ent(lid, "assets/models/world_locker_m3.glb", lpos, rot=lrot))

    # Escaleras desplegables (ocultas hasta que el jugador las coloca en el mundo)
    for idx in range(1, 4):
        upsert(std_ent(f"deployed_ladder_{idx}", "assets/models/world_ladder_m3.glb", [0.0, -25.0, 0.0]))

    # Murales de graffiti rebelde (ocultos hasta pintar con Spray)
    for idx in range(1, 7):
        upsert(std_ent(f"graffiti_tag_{idx}", "assets/models/world_graffiti_m3.glb", [0.0, -25.0, 0.0]))

    # Linterna dinamica del jugador (spot_light controlado desde Lua)
    upsert({
        "id": "player_flashlight_spot",
        "mesh": "cube",
        "position": [0.0, -20.0, 0.0],
        "rotation": [0.0, 0.0, 0.0],
        "scale": [0.02, 0.02, 0.02],
        "color": [1.0, 0.96, 0.86, 1.0],
        "emissive": 0.0,
        "blend_mode": "opaque",
        "spot_light": {
            "color": [1.0, 0.96, 0.85],
            "intensity": 0.0,
            "radius": 26.0,
            "direction": [0.0, -0.1, 1.0],
            "inner_angle": 16.0,
            "outer_angle": 34.0,
        },
    })

    data["entities"] = ents
    for target in (scene_path, rel_scene_path):
        os.makedirs(os.path.dirname(target), exist_ok=True)
        with open(target, "w", encoding="utf-8") as f:
            json.dump(data, f, indent=2, ensure_ascii=False)
    print(f"Synced park & item entities into panopticon.json (total={len(ents)} entities).")


def main():
    os.makedirs(MODEL_DIR, exist_ok=True)
    os.makedirs(REL_MODEL_DIR, exist_ok=True)

    exports = {
        "park_fountain_m3.glb": build_park_fountain(),
        "park_tree_m3.glb": build_park_tree(),
        "park_cypress_m3.glb": build_park_cypress(),
        "park_bush_m3.glb": build_park_bush(),
        "park_pergola_m3.glb": build_park_pergola(),
        "park_gazebo_m3.glb": build_park_gazebo(),
        "park_lamp_m3.glb": build_park_lamp(),
        "park_picnic_m3.glb": build_park_picnic(),
        "park_trashbin_m3.glb": build_park_trashbin(),
        "park_sign_m3.glb": build_park_sign(),
        "item_ladder_m3.glb": build_item_ladder(),
        "world_ladder_m3.glb": build_world_ladder(),
        "item_spray_m3.glb": build_item_spray(),
        "item_lockpick_m3.glb": build_item_lockpick(),
        "item_pliers_m3.glb": build_item_pliers(),
        "item_screwdriver_m3.glb": build_item_screwdriver(),
        "item_radio_m3.glb": build_item_radio(),
        "item_flashlight_m3.glb": build_item_flashlight(),
        "item_keycard_m3.glb": build_item_keycard(),
        "item_battery_m3.glb": build_item_battery(),
        "item_tablet_m3.glb": build_item_tablet(),
        "world_locker_m3.glb": build_world_locker(),
        "world_graffiti_m3.glb": build_world_graffiti(),
    }

    for fname, mesh in exports.items():
        p = os.path.join(MODEL_DIR, fname)
        mesh.export_glb(p, fname.replace(".glb", ""))
        shutil.copy2(p, os.path.join(REL_MODEL_DIR, fname))

    generate_park_textures()
    sync_park_and_items_in_scene()
    print(f"Exported {len(exports)} stylized park & item GLBs.")


if __name__ == "__main__":
    main()
