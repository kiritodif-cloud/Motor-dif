"""Generador procedural de personajes low-poly facetados (Flat Shading) para Proyecto PANOPTICON.

Exporta mallas glTF 2.0 (.glb) con triangulos no compartidos (normales duras por cara),
cero rasgos faciales pintados y un atlas PBR embebido (albedo, normal, metallicRoughness, emissive).
"""

import json
import math
import os
import random
import shutil
import struct
import zlib

ROOT_DIR = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
MODEL_DIR = os.path.join(ROOT_DIR, "assets", "models")
REL_MODEL_DIR = os.path.join(ROOT_DIR, "target", "release", "assets", "models")
SCENE_PATH = os.path.join(ROOT_DIR, "assets", "panopticon.json")
REL_SCENE_PATH = os.path.join(ROOT_DIR, "target", "release", "assets", "panopticon.json")


def _png_bytes(w, h, rgb_fn):
    raw = bytearray()
    for y in range(h):
        raw.append(0)
        for x in range(w):
            r, g, b = rgb_fn(x, y, w, h)
            raw.extend((max(0, min(255, int(r))), max(0, min(255, int(g))), max(0, min(255, int(b)))))

    def chunk(tag, data):
        return (
            struct.pack("!I", len(data))
            + tag
            + data
            + struct.pack("!I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    ihdr = struct.pack("!IIBBBBB", w, h, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 5))
        + chunk(b"IEND", b"")
    )


def _build_pbr_atlas():
    """Atlas 128x128 con 4 zonas UV: matte, metal, emis_cyan, emis_amber."""
    rng = random.Random(42)
    N = 128
    noise = [[rng.randint(-4, 4) for _ in range(N)] for _ in range(N)]

    def alb_fn(x, y, w, h):
        n = noise[y][x]
        if x < w // 2 and y < h // 2:
            v = 244 + n
            return (v, v, v)
        if x >= w // 2 and y < h // 2:
            return (248 + n // 2, 250 + n // 2, 255)
        if x < w // 2 and y >= h // 2:
            return (215, 245, 255)
        return (255, 232, 185)

    def nrm_fn(x, y, w, h):
        # Normal plana limpia para conservar aristas facetadas nitidas
        return (128, 128, 255)

    def mr_fn(x, y, w, h):
        # wgpu: G = Roughness, B = Metallic
        if x < w // 2 and y < h // 2:
            return (220, 214, 0)   # Ropa/piel mate: roughness 0.84, metallic 0.0
        if x >= w // 2 and y < h // 2:
            return (220, 62, 217)  # Metal cepillado: roughness 0.24, metallic 0.85
        if x < w // 2 and y >= h // 2:
            return (220, 42, 217)  # Visor cian: roughness 0.16, metallic 0.85
        return (220, 56, 217)      # Visor/banda ambar: roughness 0.22, metallic 0.85

    def em_fn(x, y, w, h):
        if y >= h // 2:
            if x < w // 2:
                return (34, 196, 240)  # Cian tactico sutil
            return (235, 162, 36)      # Ambar tecnico sutil
        return (0, 0, 0)

    return (
        _png_bytes(N, N, alb_fn),
        _png_bytes(N, N, nrm_fn),
        _png_bytes(N, N, mr_fn),
        _png_bytes(N, N, em_fn),
    )


ALB_PNG, NORM_PNG, MR_PNG, EMIS_PNG = _build_pbr_atlas()

# Centros UV dentro de cada cuadrante (alejados de los bordes 0.0/0.5/1.0)
UV_ZONES = {
    "matte": ((0.12, 0.12), (0.38, 0.12), (0.25, 0.38)),
    "metal": ((0.62, 0.12), (0.88, 0.12), (0.75, 0.38)),
    "emis_cyan": ((0.12, 0.62), (0.38, 0.62), (0.25, 0.88)),
    "emis_amber": ((0.62, 0.62), (0.88, 0.62), (0.75, 0.88)),
}


def shade(c, f):
    return [max(0.0, min(1.0, c[0] * f)), max(0.0, min(1.0, c[1] * f)), max(0.0, min(1.0, c[2] * f)), 1.0]


def xform_pt(p, rot=(0.0, 0.0, 0.0), trans=(0.0, 0.0, 0.0)):
    x, y, z = p
    rx, ry, rz = rot
    if rx:
        y, z = y * math.cos(rx) - z * math.sin(rx), y * math.sin(rx) + z * math.cos(rx)
    if rz:
        x, y = x * math.cos(rz) - y * math.sin(rz), x * math.sin(rz) + y * math.cos(rz)
    if ry:
        x, z = x * math.cos(ry) + z * math.sin(ry), -x * math.sin(ry) + z * math.cos(ry)
    return (x + trans[0], y + trans[1], z + trans[2])


class FacetedMesh:
    """Constructor de geometria 100% facetada (3 vertices unicos por triangulo)."""

    def __init__(self):
        self.pos = []
        self.norm = []
        self.col = []
        self.uv = []
        self.idx = []

    def add_tri(self, p0, p1, p2, c0, c1=None, c2=None, zone="matte"):
        c1 = c1 or c0
        c2 = c2 or c0
        ux, uy, uz = p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]
        vx, vy, vz = p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]
        nx = uy * vz - uz * vy
        ny = uz * vx - ux * vz
        nz = ux * vy - uy * vx
        length = math.sqrt(nx * nx + ny * ny + nz * nz)
        if length < 1e-8:
            return
        fn = [nx / length, ny / length, nz / length]
        uv0, uv1, uv2 = UV_ZONES[zone]
        base = len(self.pos)
        for p, c, uv in ((p0, c0, uv0), (p1, c1, uv1), (p2, c2, uv2)):
            self.pos.append(list(p))
            self.norm.append(fn)
            self.col.append(list(c))
            self.uv.append(list(uv))
        self.idx.extend((base, base + 1, base + 2))

    def add_quad(self, p0, p1, p2, p3, c0, c1=None, c2=None, c3=None, zone="matte"):
        c1 = c1 or c0
        c2 = c2 or c1
        c3 = c3 or c0
        self.add_tri(p0, p1, p2, c0, c1, c2, zone=zone)
        self.add_tri(p0, p2, p3, c0, c2, c3, zone=zone)

    def add_prism(self, rings, segs=8, cap_bottom=True, cap_top=True, rot=(0.0, 0.0, 0.0), trans=(0.0, 0.0, 0.0), zone="matte", front_flat=0.0):
        """rings: [(cx, y, cz, rx, rz, rgba, [rot_bias_z])]. Sin suavizado entre caras."""
        ring_pts = []
        for ring in rings:
            cx, y, cz, radx, radz, col = ring[:6]
            row = []
            for s in range(segs):
                a = ((s + 0.5) / segs) * 2.0 * math.pi
                ca, sa = math.cos(a), math.sin(a)
                # Ligero aplanamiento frontal en +Z para rasgos cincelados estilo Deus Ex
                if front_flat > 0.0 and ca > 0.45:
                    ca = ca * (1.0 - front_flat)
                pt = xform_pt((cx + sa * radx, y, cz + ca * radz), rot=rot, trans=trans)
                row.append((pt, col))
            ring_pts.append(row)

        for ri in range(len(ring_pts) - 1):
            r0, r1 = ring_pts[ri], ring_pts[ri + 1]
            for s in range(segs):
                sn = (s + 1) % segs
                p00, c00 = r0[s]
                p10, c10 = r0[sn]
                p11, c11 = r1[sn]
                p01, c01 = r1[s]
                # Winding CCW hacia afuera (+X x +Y = +Z)
                self.add_quad(p00, p10, p11, p01, c00, c10, c11, c01, zone=zone)

        if cap_bottom and ring_pts:
            r0 = ring_pts[0]
            center = tuple(sum(p[0][k] for p in r0) / segs for k in range(3))
            col = r0[0][1]
            for s in range(segs):
                sn = (s + 1) % segs
                self.add_tri(center, r0[sn][0], r0[s][0], col, r0[sn][1], r0[s][1], zone=zone)

        if cap_top and ring_pts:
            rt = ring_pts[-1]
            center = tuple(sum(p[0][k] for p in rt) / segs for k in range(3))
            col = rt[0][1]
            for s in range(segs):
                sn = (s + 1) % segs
                self.add_tri(center, rt[s][0], rt[sn][0], col, rt[s][1], rt[sn][1], zone=zone)

    def add_bevel_box(self, center, size, col_bot, col_top=None, bevel=0.012, rot=(0.0, 0.0, 0.0), zone="matte"):
        """Caja facetada con biseles superior e inferior marcados."""
        col_top = col_top or col_bot
        cx, cy, cz = center
        hx, hy, hz = size[0] * 0.5, size[1] * 0.5, size[2] * 0.5
        b = min(bevel, hx * 0.35, hy * 0.35, hz * 0.35)
        if b < 0.002:
            b = 0.002
        pts_rings = []
        levels = [
            (-hy, hx - b, hz - b, shade(col_bot, 0.85)),
            (-hy + b, hx, hz, col_bot),
            (hy - b, hx, hz, col_top),
            (hy, hx - b, hz - b, shade(col_top, 1.05)),
        ]
        for ly, rx, rz, lc in levels:
            quad = [
                xform_pt((-rx, ly, rz), rot, center),
                xform_pt((rx, ly, rz), rot, center),
                xform_pt((rx, ly, -rz), rot, center),
                xform_pt((-rx, ly, -rz), rot, center),
            ]
            pts_rings.append((quad, lc))

        for i in range(3):
            q0, c0 = pts_rings[i]
            q1, c1 = pts_rings[i + 1]
            for s in range(4):
                sn = (s + 1) % 4
                self.add_quad(q0[s], q0[sn], q1[sn], q1[s], c0, c0, c1, c1, zone=zone)
        # Tapas inferior y superior
        qb, cb = pts_rings[0]
        self.add_quad(qb[3], qb[2], qb[1], qb[0], cb, zone=zone)
        qt, ct = pts_rings[3]
        self.add_quad(qt[0], qt[1], qt[2], qt[3], ct, zone=zone)

    def export_glb(self, path, name):
        n_v = len(self.pos)
        min_p = [min(p[i] for p in self.pos) for i in range(3)]
        max_p = [max(p[i] for p in self.pos) for i in range(3)]

        bin_buf = bytearray()
        for p in self.pos:
            bin_buf.extend(struct.pack("<fff", *p))
        for n in self.norm:
            bin_buf.extend(struct.pack("<fff", *n))
        for c in self.col:
            bin_buf.extend(struct.pack("<ffff", *c))
        for u in self.uv:
            bin_buf.extend(struct.pack("<ff", *u))
        for ix in self.idx:
            bin_buf.extend(struct.pack("<I", ix))

        img_views = []
        for img_bytes in (ALB_PNG, NORM_PNG, MR_PNG, EMIS_PNG):
            off = len(bin_buf)
            bin_buf.extend(img_bytes)
            img_views.append((off, len(img_bytes)))
            while len(bin_buf) % 4:
                bin_buf.append(0)

        pos_len = n_v * 12
        norm_len = n_v * 12
        col_len = n_v * 16
        uv_len = n_v * 8
        idx_len = len(self.idx) * 4

        gltf = {
            "asset": {"version": "2.0", "generator": "Panopticon Stylized LowPoly Forge v4"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"name": name, "mesh": 0}],
            "meshes": [{
                "name": name,
                "primitives": [{
                    "attributes": {"POSITION": 0, "NORMAL": 1, "COLOR_0": 2, "TEXCOORD_0": 3},
                    "indices": 4,
                    "material": 0,
                    "mode": 4,
                }],
            }],
            "materials": [{
                "name": f"{name}_mat",
                "pbrMetallicRoughness": {
                    "baseColorTexture": {"index": 0},
                    "metallicRoughnessTexture": {"index": 2},
                    "metallicFactor": 1.0,
                    "roughnessFactor": 1.0,
                },
                "normalTexture": {"index": 1},
                "emissiveTexture": {"index": 3},
                "emissiveFactor": [1.0, 1.0, 1.0],
            }],
            "textures": [{"source": 0}, {"source": 1}, {"source": 2}, {"source": 3}],
            "images": [
                {"bufferView": 5, "mimeType": "image/png"},
                {"bufferView": 6, "mimeType": "image/png"},
                {"bufferView": 7, "mimeType": "image/png"},
                {"bufferView": 8, "mimeType": "image/png"},
            ],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": pos_len, "target": 34962},
                {"buffer": 0, "byteOffset": pos_len, "byteLength": norm_len, "target": 34962},
                {"buffer": 0, "byteOffset": pos_len + norm_len, "byteLength": col_len, "target": 34962},
                {"buffer": 0, "byteOffset": pos_len + norm_len + col_len, "byteLength": uv_len, "target": 34962},
                {"buffer": 0, "byteOffset": pos_len + norm_len + col_len + uv_len, "byteLength": idx_len, "target": 34963},
                {"buffer": 0, "byteOffset": img_views[0][0], "byteLength": img_views[0][1]},
                {"buffer": 0, "byteOffset": img_views[1][0], "byteLength": img_views[1][1]},
                {"buffer": 0, "byteOffset": img_views[2][0], "byteLength": img_views[2][1]},
                {"buffer": 0, "byteOffset": img_views[3][0], "byteLength": img_views[3][1]},
            ],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": n_v, "type": "VEC3", "min": min_p, "max": max_p},
                {"bufferView": 1, "componentType": 5126, "count": n_v, "type": "VEC3"},
                {"bufferView": 2, "componentType": 5126, "count": n_v, "type": "VEC4"},
                {"bufferView": 3, "componentType": 5126, "count": n_v, "type": "VEC2"},
                {"bufferView": 4, "componentType": 5125, "count": len(self.idx), "type": "SCALAR"},
            ],
            "buffers": [{"byteLength": len(bin_buf)}],
        }
        jb = json.dumps(gltf, separators=(",", ":")).encode("utf-8")
        while len(jb) % 4:
            jb += b" "
        total_len = 12 + 8 + len(jb) + 8 + len(bin_buf)
        glb = bytearray()
        glb.extend(struct.pack("<III", 0x46546C67, 2, total_len))
        glb.extend(struct.pack("<II", len(jb), 0x4E4F534A))
        glb.extend(jb)
        glb.extend(struct.pack("<II", len(bin_buf), 0x004E4942))
        glb.extend(bin_buf)

        os.makedirs(MODEL_DIR, exist_ok=True)
        os.makedirs(REL_MODEL_DIR, exist_ok=True)
        with open(path, "wb") as f:
            f.write(glb)
        shutil.copy2(path, os.path.join(REL_MODEL_DIR, os.path.basename(path)))


# ---------------------------------------------------------------------------
# 1. Cabezas Faceless Estilizadas (0 ojos, 0 boca, siluetas geometricas claras)
# ---------------------------------------------------------------------------
def build_head_base(m, skin):
    # Cuello robusto octogonal con AO oscuro en la base + mandibula cincelada
    m.add_prism([
        (0.0, -0.045, 0.00, 0.072, 0.068, shade(skin, 0.68)),
        (0.0,  0.030, 0.00, 0.066, 0.064, shade(skin, 0.78)),
        (0.0,  0.068, 0.012, 0.078, 0.088, shade(skin, 0.90)),  # menton angular
        (0.0,  0.145, 0.008, 0.102, 0.106, skin),               # pomulos planos
        (0.0,  0.228, 0.002, 0.108, 0.112, shade(skin, 1.03)),  # frente
        (0.0,  0.295,-0.005, 0.094, 0.102, shade(skin, 0.95)),
        (0.0,  0.340,-0.008, 0.060, 0.068, shade(skin, 0.90)),
    ], segs=8, front_flat=0.14)
    # Orejas hexagonales simples de silueta limpia
    for sx in (-1, 1):
        m.add_bevel_box((sx * 0.108, 0.165, -0.005), (0.022, 0.048, 0.032), shade(skin, 0.85), skin, bevel=0.006)


def build_police_head(filename):
    m = FacetedMesh()
    skin = [0.76, 0.62, 0.54, 1.0]
    helmet_dark = [0.12, 0.16, 0.25, 1.0]
    helmet_mid = [0.19, 0.25, 0.38, 1.0]
    collar_col = [0.10, 0.13, 0.20, 1.0]

    # Cuello y mandibula faceless
    m.add_prism([
        (0.0, -0.045, 0.00, 0.074, 0.070, shade(collar_col, 0.85)),
        (0.0,  0.035, 0.00, 0.070, 0.068, collar_col),
        (0.0,  0.072, 0.010, 0.082, 0.090, shade(skin, 0.82)),
        (0.0,  0.145, 0.006, 0.098, 0.102, skin),
        (0.0,  0.220, 0.000, 0.102, 0.106, shade(skin, 0.92)),
    ], segs=8, front_flat=0.14)

    # Protector de mandibula / mentonera táctica
    m.add_bevel_box((0.0, 0.088, 0.065), (0.145, 0.048, 0.095), shade(collar_col, 0.9), helmet_dark, bevel=0.010)

    # Casco tactico angular de 8 caras con bisel superior marcado
    m.add_prism([
        (0.0, 0.185, -0.012, 0.128, 0.132, shade(helmet_dark, 0.85)),
        (0.0, 0.255, -0.008, 0.132, 0.136, helmet_mid),
        (0.0, 0.325, -0.006, 0.112, 0.118, shade(helmet_mid, 1.12)),
        (0.0, 0.365, -0.006, 0.070, 0.076, shade(helmet_mid, 1.18)),
    ], segs=8)
    # Visera superior del casco
    m.add_bevel_box((0.0, 0.242, 0.092), (0.210, 0.030, 0.105), helmet_dark, helmet_mid, bevel=0.008, rot=(0.14, 0.0, 0.0))
    # Visor tactico opaco cian emisivo (100% faceless, legible desde CCTV)
    m.add_bevel_box((0.0, 0.182, 0.112), (0.194, 0.068, 0.048), [0.18, 0.82, 0.98, 1.0], [0.42, 0.96, 1.0, 1.0], bevel=0.008, zone="emis_cyan")
    # Pods laterales metalicos y microfono de comunicaciones
    for sx in (-1, 1):
        m.add_bevel_box((sx * 0.126, 0.175, -0.006), (0.030, 0.072, 0.068), [0.22, 0.25, 0.32, 1.0], [0.34, 0.38, 0.46, 1.0], bevel=0.006, zone="metal")
    m.add_bevel_box((0.096, 0.115, 0.068), (0.016, 0.016, 0.115), [0.30, 0.34, 0.40, 1.0], bevel=0.003, rot=(0.22, -0.42, 0.0), zone="metal")

    m.export_glb(os.path.join(MODEL_DIR, filename), filename)


def build_tech_head(filename):
    m = FacetedMesh()
    skin = [0.82, 0.67, 0.56, 1.0]
    hair = [0.16, 0.15, 0.18, 1.0]
    frame = [0.20, 0.24, 0.28, 1.0]
    build_head_base(m, skin)

    # Cabello corto facetado + casco/diadema de ingeniero
    m.add_prism([
        (0.0, 0.228, -0.014, 0.114, 0.118, shade(hair, 0.88)),
        (0.0, 0.295, -0.008, 0.110, 0.116, hair),
        (0.0, 0.352, -0.006, 0.076, 0.082, shade(hair, 1.12)),
    ], segs=8)
    m.add_bevel_box((0.0, 0.325, -0.005), (0.232, 0.036, 0.056), shade(frame, 0.9), [0.32, 0.38, 0.44, 1.0], bevel=0.006, zone="metal")
    for sx in (-1, 1):
        m.add_bevel_box((sx * 0.118, 0.182, -0.006), (0.028, 0.068, 0.062), frame, [0.34, 0.40, 0.46, 1.0], bevel=0.006, zone="metal")
    # Monoculo visor optico emisivo ambar + soporte lateral
    m.add_bevel_box((0.050, 0.182, 0.116), (0.074, 0.042, 0.024), [0.95, 0.68, 0.16, 1.0], [1.0, 0.86, 0.35, 1.0], bevel=0.005, zone="emis_amber")
    m.add_bevel_box((0.092, 0.182, 0.055), (0.020, 0.022, 0.130), frame, bevel=0.004, zone="metal")

    m.export_glb(os.path.join(MODEL_DIR, filename), filename)


def build_civ_head(filename, skin, hair, cap_col=None, shades=False, hair_style="swept"):
    m = FacetedMesh()
    build_head_base(m, skin)

    if cap_col:
        # Gorra urbana poligonal de 8 caras + visera marcada hacia +Z
        m.add_prism([
            (0.0, 0.220, -0.006, 0.116, 0.122, shade(cap_col, 0.85)),
            (0.0, 0.290, -0.006, 0.110, 0.116, cap_col),
            (0.0, 0.348, -0.006, 0.072, 0.078, shade(cap_col, 1.12)),
        ], segs=8)
        m.add_bevel_box((0.0, 0.224, 0.115), (0.182, 0.020, 0.118), shade(cap_col, 0.78), cap_col, bevel=0.005, rot=(0.10, 0.0, 0.0))
    else:
        # Silueta de cabello estilizado facetado
        m.add_prism([
            (0.0, 0.220, -0.016, 0.114, 0.118, shade(hair, 0.88)),
            (0.0, 0.295, -0.010, 0.110, 0.116, hair),
            (0.0, 0.352, -0.006, 0.074, 0.080, shade(hair, 1.12)),
        ], segs=8)
        m.add_bevel_box((0.0, 0.165, -0.102), (0.162, 0.130, 0.042), shade(hair, 0.82), hair, bevel=0.008)
        if hair_style == "swept":
            m.add_bevel_box((0.0, 0.295, 0.052), (0.160, 0.072, 0.112), hair, shade(hair, 1.15), bevel=0.012, rot=(-0.22, 0.0, 0.0))
        else:
            m.add_bevel_box((-0.028, 0.282, 0.045), (0.138, 0.064, 0.118), hair, shade(hair, 1.14), bevel=0.010, rot=(-0.14, 0.0, 0.14))
            m.add_bevel_box((0.068, 0.268, 0.028), (0.068, 0.054, 0.106), shade(hair, 0.94), hair, bevel=0.008)

    if shades:
        # Gafas oscuras opacas estilo Deus Ex (cero ojos)
        m.add_bevel_box((0.0, 0.182, 0.108), (0.192, 0.036, 0.026), [0.06, 0.07, 0.09, 1.0], [0.16, 0.18, 0.22, 1.0], bevel=0.005, zone="metal")
        for sx in (-1, 1):
            m.add_bevel_box((sx * 0.104, 0.184, 0.045), (0.014, 0.014, 0.125), [0.10, 0.11, 0.14, 1.0], bevel=0.003, zone="metal")

    m.export_glb(os.path.join(MODEL_DIR, filename), filename)


# ---------------------------------------------------------------------------
# 2. Torsos en V Heroicos + Solape de Cuello/Hombreras/Cinturon
# ---------------------------------------------------------------------------
def build_torso(filename, coat_col, shirt_col, belt_col, style="coat"):
    m = FacetedMesh()
    # Pelvis baja (-0.36) -> Cintura entallada (-0.16) -> Pecho ancho en V (+0.16) -> Hombros (+0.23)
    m.add_prism([
        (0.0, -0.36, 0.00, 0.194, 0.138, shade(coat_col, 0.66)),
        (0.0, -0.22, 0.00, 0.168, 0.122, shade(coat_col, 0.78)),
        (0.0, -0.10, 0.00, 0.184, 0.132, shade(coat_col, 0.92)),
        (0.0,  0.06, 0.008, 0.222, 0.152, coat_col),
        (0.0,  0.19, 0.005, 0.244, 0.148, shade(coat_col, 1.08)),
        (0.0,  0.26, 0.000, 0.205, 0.124, shade(coat_col, 0.95)),
        (0.0,  0.30, 0.000, 0.104, 0.094, shade(shirt_col, 0.82)),
    ], segs=8)

    # Cinturon biselado + hebilla metalica (0.85 metallic)
    m.add_bevel_box((0.0, -0.22, 0.004), (0.376, 0.064, 0.268), shade(belt_col, 0.85), belt_col, bevel=0.010)
    m.add_bevel_box((0.0, -0.22, 0.140), (0.082, 0.070, 0.026), [0.68, 0.72, 0.78, 1.0], [0.88, 0.90, 0.94, 1.0], bevel=0.006, zone="metal")

    if style == "police":
        vest_d = [0.09, 0.12, 0.19, 1.0]
        vest_l = [0.16, 0.21, 0.32, 1.0]
        # Placas de chaleco Kevlar frontal/trasera biseladas
        m.add_bevel_box((0.0, 0.04, 0.008), (0.395, 0.37, 0.305), vest_d, vest_l, bevel=0.020)
        m.add_bevel_box((0.0, 0.11, 0.158), (0.275, 0.165, 0.038), vest_l, shade(vest_l, 1.15), bevel=0.010)
        # Cuello alto blindado envolvente
        m.add_prism([
            (0.0, 0.24, 0.0, 0.135, 0.122, vest_d),
            (0.0, 0.33, 0.0, 0.122, 0.112, vest_l),
        ], segs=8)
        # Hombreras angulares marcadas + balizas cian emisivas en hombros
        for sx in (-1, 1):
            m.add_bevel_box((sx * 0.236, 0.224, 0.004), (0.128, 0.092, 0.188), vest_d, vest_l, bevel=0.014, rot=(0.0, 0.0, sx * -0.14))
            m.add_bevel_box((sx * 0.242, 0.268, 0.004), (0.072, 0.022, 0.120), [0.18, 0.85, 1.0, 1.0], [0.45, 0.96, 1.0, 1.0], bevel=0.004, rot=(0.0, 0.0, sx * -0.14), zone="emis_cyan")
        # 3 Bolsillos tacticos + placa metalica + radio con antena
        for px in (-0.105, 0.0, 0.105):
            m.add_bevel_box((px, -0.065, 0.162), (0.078, 0.105, 0.036), [0.11, 0.14, 0.20, 1.0], [0.18, 0.22, 0.30, 1.0], bevel=0.006)
        m.add_bevel_box((0.105, 0.150, 0.176), (0.058, 0.068, 0.020), [0.78, 0.82, 0.88, 1.0], [0.95, 0.96, 1.0, 1.0], bevel=0.004, zone="metal")
        m.add_bevel_box((-0.148, 0.175, 0.150), (0.052, 0.092, 0.040), [0.10, 0.11, 0.14, 1.0], [0.18, 0.20, 0.24, 1.0], bevel=0.005)
        m.add_bevel_box((-0.162, 0.270, 0.150), (0.014, 0.115, 0.014), [0.55, 0.58, 0.64, 1.0], bevel=0.002, zone="metal")
        # Cartucheras laterales en el cinturon
        for sx in (-1, 1):
            m.add_bevel_box((sx * 0.195, -0.22, 0.015), (0.064, 0.110, 0.115), [0.10, 0.11, 0.14, 1.0], bevel=0.008)

    elif style == "tech":
        vest_o = [0.85, 0.56, 0.14, 1.0]
        harness = [0.14, 0.18, 0.24, 1.0]
        # Arnes y hombreras protectoras de ingeniero
        for sx in (-1, 1):
            m.add_bevel_box((sx * 0.110, 0.05, 0.008), (0.068, 0.44, 0.305), harness, shade(harness, 1.25), bevel=0.010)
            m.add_bevel_box((sx * 0.234, 0.220, 0.004), (0.120, 0.082, 0.174), shade(coat_col, 0.85), coat_col, bevel=0.012, rot=(0.0, 0.0, sx * -0.12))
        # Bandas reflectantes ambar emisivas en pecho y cintura (legible desde CCTV)
        m.add_bevel_box((0.0, -0.02, 0.146), (0.370, 0.052, 0.028), vest_o, [1.0, 0.85, 0.35, 1.0], bevel=0.005, zone="emis_amber")
        m.add_bevel_box((0.0,  0.14, 0.148), (0.360, 0.040, 0.024), vest_o, [1.0, 0.85, 0.35, 1.0], bevel=0.004, zone="emis_amber")
        m.add_bevel_box((-0.105, 0.125, 0.168), (0.066, 0.086, 0.018), [0.78, 0.84, 0.90, 1.0], bevel=0.004, zone="metal")
        # Mochila tecnica angular trasera (-Z) con nucleo emisivo cian y antena
        m.add_bevel_box((0.0, 0.03, -0.215), (0.295, 0.420, 0.175), [0.16, 0.20, 0.26, 1.0], [0.24, 0.29, 0.36, 1.0], bevel=0.018)
        m.add_bevel_box((0.0, 0.06, -0.305), (0.190, 0.220, 0.032), [0.16, 0.82, 0.95, 1.0], [0.42, 0.96, 1.0, 1.0], bevel=0.006, zone="emis_cyan")
        m.add_bevel_box((-0.108, 0.31, -0.225), (0.020, 0.200, 0.020), [0.64, 0.68, 0.74, 1.0], bevel=0.003, zone="metal")

    elif style == "coat":
        # Solapas de gabardina, cuello alto, camisa interior y corbata
        m.add_bevel_box((0.0, 0.06, 0.120), (0.125, 0.40, 0.050), shade(shirt_col, 0.92), shirt_col, bevel=0.008)
        m.add_bevel_box((0.0, 0.04, 0.148), (0.038, 0.30, 0.022), shade(coat_col, 0.45), shade(coat_col, 0.58), bevel=0.004)
        for sx in (-1, 1):
            m.add_bevel_box((sx * 0.090, 0.09, 0.135), (0.072, 0.35, 0.034), coat_col, shade(coat_col, 1.15), bevel=0.007, rot=(0.0, 0.0, sx * 0.14))
            m.add_bevel_box((sx * 0.232, 0.218, 0.004), (0.116, 0.078, 0.166), shade(coat_col, 0.9), shade(coat_col, 1.08), bevel=0.010, rot=(0.0, 0.0, sx * -0.10))
        m.add_prism([
            (0.0, 0.25, 0.0, 0.128, 0.114, shade(coat_col, 0.85)),
            (0.0, 0.32, 0.0, 0.118, 0.106, coat_col),
        ], segs=8)

    elif style == "hoodie":
        # Sudadera con capucha trasera (-Z), cremallera metalica y bolsillo frontal
        m.add_bevel_box((0.0, 0.04, 0.140), (0.026, 0.46, 0.022), [0.74, 0.78, 0.82, 1.0], bevel=0.004, zone="metal")
        m.add_bevel_box((0.0, -0.10, 0.132), (0.250, 0.135, 0.040), shade(coat_col, 0.78), shade(coat_col, 0.88), bevel=0.010)
        m.add_prism([
            (0.0, 0.18, -0.125, 0.148, 0.080, shade(coat_col, 0.82)),
            (0.0, 0.28, -0.115, 0.158, 0.090, coat_col),
            (0.0, 0.33, -0.075, 0.128, 0.078, shade(coat_col, 1.08)),
        ], segs=8)
        for sx in (-1, 1):
            m.add_bevel_box((sx * 0.046, 0.18, 0.148), (0.014, 0.165, 0.014), [0.88, 0.88, 0.86, 1.0], bevel=0.002)
            m.add_bevel_box((sx * 0.232, 0.218, 0.004), (0.116, 0.078, 0.168), shade(coat_col, 0.92), coat_col, bevel=0.012, rot=(0.0, 0.0, sx * -0.12))

    elif style == "jacket":
        # Chaqueta bomber con cuello acanalado, panel de pecho en bloque y hombreras
        m.add_bevel_box((0.0, 0.285, 0.0), (0.215, 0.072, 0.195), shade(coat_col, 0.62), shade(coat_col, 0.72), bevel=0.010)
        m.add_bevel_box((0.0, 0.125, 0.142), (0.315, 0.145, 0.032), shade(coat_col, 1.10), shade(coat_col, 1.18), bevel=0.008)
        m.add_bevel_box((0.0, 0.02, 0.148), (0.026, 0.45, 0.020), [0.72, 0.75, 0.80, 1.0], bevel=0.004, zone="metal")
        for sx in (-1, 1):
            m.add_bevel_box((sx * 0.232, 0.218, 0.004), (0.118, 0.078, 0.168), shade(coat_col, 0.88), coat_col, bevel=0.012, rot=(0.0, 0.0, sx * -0.12))

    m.export_glb(os.path.join(MODEL_DIR, filename), filename)


# ---------------------------------------------------------------------------
# 3. Brazos Facetados (6 lados, hombro solapado, guantelete y puño angular)
# ---------------------------------------------------------------------------
def build_arm(filename, sleeve_col, cuff_col, skin_col, side=1, glove=False):
    m = FacetedMesh()
    hcol = cuff_col if glove else skin_col
    # Pivote de hombro en (0, 0, 0); copa de hombro alojada limpiamente dentro de la hombrera
    m.add_prism([
        (0.0,  0.042, 0.000, 0.042, 0.042, shade(sleeve_col, 0.82)),
        (0.0,  0.018, 0.000, 0.068, 0.068, shade(sleeve_col, 0.94)),
        (0.0, -0.050, 0.002, 0.070, 0.068, sleeve_col),
        (0.0, -0.190, 0.008, 0.060, 0.058, shade(sleeve_col, 0.94)),
        (0.0, -0.275, 0.020, 0.054, 0.054, shade(sleeve_col, 0.84)),
        (0.0, -0.405, 0.038, 0.052, 0.050, sleeve_col),
        (0.0, -0.480, 0.052, 0.056, 0.054, cuff_col),
        (0.0, -0.505, 0.058, 0.040, 0.038, shade(hcol, 0.88)),
    ], segs=6)
    # Mano / guante biselado angular con pulgar separado
    m.add_bevel_box((0.0, -0.558, 0.066), (0.050, 0.088, 0.068), shade(hcol, 0.90), hcol, bevel=0.008, rot=(0.14, 0.0, 0.0))
    m.add_bevel_box((-side * 0.028, -0.555, 0.092), (0.022, 0.044, 0.026), hcol, bevel=0.004, rot=(0.30, 0.0, -side * 0.25))
    m.export_glb(os.path.join(MODEL_DIR, filename), filename)


# ---------------------------------------------------------------------------
# 4. Piernas y Botas Facetadas (8 lados + rodillera + bota biselada)
# ---------------------------------------------------------------------------
def build_leg(filename, pants_col, shoe_col, sole_col, knee_pad=False, metal_buckle=False):
    m = FacetedMesh()
    # Pivote de cadera en (0, 0, 0); extremo superior sube a +0.06 dentro de la pelvis
    m.add_prism([
        (0.0,  0.06, 0.000, 0.090, 0.090, shade(pants_col, 0.72)),
        (0.0, -0.18, 0.002, 0.084, 0.084, pants_col),
        (0.0, -0.38, 0.008, 0.072, 0.074, shade(pants_col, 0.88)),
        (0.0, -0.55, -0.004, 0.068, 0.070, pants_col),
        (0.0, -0.71, 0.000, 0.058, 0.060, shade(pants_col, 0.78)),
        (0.0, -0.76, 0.002, 0.062, 0.064, shoe_col),
    ], segs=8)
    if knee_pad:
        m.add_bevel_box((0.0, -0.38, 0.074), (0.104, 0.110, 0.038), [0.10, 0.12, 0.15, 1.0], [0.22, 0.26, 0.32, 1.0], bevel=0.008)
    # Bota / calzado estilizado biselado con puntera cincelada y suela gruesa
    m.add_bevel_box((0.0, -0.798, 0.044), (0.104, 0.076, 0.218), shade(shoe_col, 0.90), shoe_col, bevel=0.012)
    m.add_bevel_box((0.0, -0.848, 0.048), (0.112, 0.036, 0.232), shade(sole_col, 0.90), sole_col, bevel=0.006)
    if metal_buckle:
        m.add_bevel_box((0.0, -0.742, 0.066), (0.048, 0.026, 0.016), [0.72, 0.76, 0.82, 1.0], bevel=0.003, zone="metal")
    m.export_glb(os.path.join(MODEL_DIR, filename), filename)


def generate_all():
    # Cabezas
    build_police_head("police_head_m3.glb")
    build_tech_head("tech_head_m3.glb")
    build_civ_head("civ_head_1_m3.glb", [0.88, 0.73, 0.61, 1.0], [0.14, 0.12, 0.16, 1.0], hair_style="swept")
    build_civ_head("civ_head_2_m3.glb", [0.74, 0.55, 0.42, 1.0], [0.12, 0.10, 0.10, 1.0], cap_col=[0.18, 0.26, 0.38, 1.0], shades=True)
    build_civ_head("civ_head_3_m3.glb", [0.92, 0.79, 0.69, 1.0], [0.38, 0.23, 0.15, 1.0], shades=True, hair_style="parted")

    # Policia
    build_torso("police_torso_m3.glb", [0.14, 0.22, 0.38, 1.0], [0.14, 0.22, 0.38, 1.0], [0.09, 0.10, 0.13, 1.0], style="police")
    build_arm("police_arm_l_m3.glb",   [0.14, 0.22, 0.38, 1.0], [0.10, 0.12, 0.16, 1.0], [0.76, 0.62, 0.54, 1.0], side=1, glove=True)
    build_arm("police_arm_r_m3.glb",   [0.14, 0.22, 0.38, 1.0], [0.10, 0.12, 0.16, 1.0], [0.76, 0.62, 0.54, 1.0], side=-1, glove=True)
    build_leg("police_leg_m3.glb",     [0.12, 0.18, 0.32, 1.0], [0.09, 0.10, 0.14, 1.0], [0.05, 0.05, 0.07, 1.0], knee_pad=True, metal_buckle=True)

    # Tecnico
    build_torso("tech_torso_m3.glb",   [0.18, 0.44, 0.44, 1.0], [0.22, 0.26, 0.32, 1.0], [0.12, 0.14, 0.18, 1.0], style="tech")
    build_arm("tech_arm_l_m3.glb",     [0.18, 0.44, 0.44, 1.0], [0.14, 0.16, 0.20, 1.0], [0.82, 0.67, 0.56, 1.0], side=1, glove=True)
    build_arm("tech_arm_r_m3.glb",     [0.18, 0.44, 0.44, 1.0], [0.14, 0.16, 0.20, 1.0], [0.82, 0.67, 0.56, 1.0], side=-1, glove=True)
    build_leg("tech_leg_m3.glb",       [0.18, 0.22, 0.28, 1.0], [0.14, 0.13, 0.12, 1.0], [0.07, 0.07, 0.09, 1.0], knee_pad=True, metal_buckle=True)

    # 4 Atuendos Civiles en bloques de color cohesivos
    civ_outfits = [
        ("coat_navy",    [0.20, 0.30, 0.48, 1.0], [0.86, 0.88, 0.92, 1.0], [0.18, 0.12, 0.09, 1.0], "coat",   [0.16, 0.19, 0.25, 1.0], [0.88, 0.73, 0.61, 1.0], [0.18, 0.15, 0.14, 1.0], [0.10, 0.10, 0.12, 1.0]),
        ("hoodie_olive", [0.26, 0.42, 0.28, 1.0], [0.20, 0.22, 0.26, 1.0], [0.15, 0.13, 0.11, 1.0], "hoodie", [0.22, 0.25, 0.30, 1.0], [0.74, 0.55, 0.42, 1.0], [0.82, 0.82, 0.80, 1.0], [0.88, 0.88, 0.85, 1.0]),
        ("jacket_burg",  [0.52, 0.19, 0.22, 1.0], [0.80, 0.80, 0.78, 1.0], [0.14, 0.11, 0.10, 1.0], "jacket", [0.20, 0.22, 0.28, 1.0], [0.92, 0.79, 0.69, 1.0], [0.24, 0.19, 0.16, 1.0], [0.12, 0.12, 0.14, 1.0]),
        ("coat_ochre",   [0.60, 0.46, 0.24, 1.0], [0.88, 0.86, 0.82, 1.0], [0.20, 0.14, 0.09, 1.0], "coat",   [0.22, 0.26, 0.34, 1.0], [0.88, 0.73, 0.61, 1.0], [0.20, 0.16, 0.14, 1.0], [0.12, 0.11, 0.10, 1.0]),
    ]

    for key, coat, shirt, belt, st, pants, sk, shoe, sole in civ_outfits:
        build_torso(f"civ_torso_{key}_m3.glb", coat, shirt, belt, style=st)
        build_arm(f"civ_arm_{key}_l_m3.glb", coat, shade(coat, 0.76), sk, side=1, glove=False)
        build_arm(f"civ_arm_{key}_r_m3.glb", coat, shade(coat, 0.76), sk, side=-1, glove=False)
        build_leg(f"civ_leg_{key}_m3.glb", pants, shoe, sole, knee_pad=False, metal_buckle=False)

    # Sincronizar panopticon.json en assets/ y target/release/assets/
    d = json.load(open(SCENE_PATH, "r", encoding="utf-8"))
    outfit_keys = [o[0] for o in civ_outfits]
    for e in d["entities"]:
        eid = e["id"]
        if eid.startswith("police_"):
            if eid == "police_torso": e["mesh"] = "assets/models/police_torso_m3.glb"; e["color"] = [1, 1, 1, 1]
            elif eid == "police_head": e["mesh"] = "assets/models/police_head_m3.glb"; e["color"] = [1, 1, 1, 1]
            elif eid == "police_arm_l": e["mesh"] = "assets/models/police_arm_l_m3.glb"; e["color"] = [1, 1, 1, 1]
            elif eid == "police_arm_r": e["mesh"] = "assets/models/police_arm_r_m3.glb"; e["color"] = [1, 1, 1, 1]
            elif eid in ("police_leg_l", "police_leg_r"): e["mesh"] = "assets/models/police_leg_m3.glb"; e["color"] = [1, 1, 1, 1]
        elif eid.startswith("tech_"):
            if eid == "tech_torso": e["mesh"] = "assets/models/tech_torso_m3.glb"; e["color"] = [1, 1, 1, 1]
            elif eid == "tech_head": e["mesh"] = "assets/models/tech_head_m3.glb"; e["color"] = [1, 1, 1, 1]
            elif eid == "tech_arm_l": e["mesh"] = "assets/models/tech_arm_l_m3.glb"; e["color"] = [1, 1, 1, 1]
            elif eid == "tech_arm_r": e["mesh"] = "assets/models/tech_arm_r_m3.glb"; e["color"] = [1, 1, 1, 1]
            elif eid in ("tech_leg_l", "tech_leg_r"): e["mesh"] = "assets/models/tech_leg_m3.glb"; e["color"] = [1, 1, 1, 1]
        elif eid.startswith("npc_"):
            parts = eid.split("_")
            if len(parts) >= 3 and parts[1].isdigit():
                nidx = int(parts[1]) - 1
                okey = outfit_keys[nidx % len(outfit_keys)]
                hidx = (nidx % 3) + 1
                part = "_".join(parts[2:])
                if part == "torso": e["mesh"] = f"assets/models/civ_torso_{okey}_m3.glb"; e["color"] = [1, 1, 1, 1]
                elif part == "head": e["mesh"] = f"assets/models/civ_head_{hidx}_m3.glb"; e["color"] = [1, 1, 1, 1]
                elif part == "arm_l": e["mesh"] = f"assets/models/civ_arm_{okey}_l_m3.glb"; e["color"] = [1, 1, 1, 1]
                elif part == "arm_r": e["mesh"] = f"assets/models/civ_arm_{okey}_r_m3.glb"; e["color"] = [1, 1, 1, 1]
                elif part in ("leg_l", "leg_r"): e["mesh"] = f"assets/models/civ_leg_{okey}_m3.glb"; e["color"] = [1, 1, 1, 1]

    with open(SCENE_PATH, "w", encoding="utf-8") as f:
        json.dump(d, f, indent=2)
    shutil.copy2(SCENE_PATH, REL_SCENE_PATH)
    print("Exported all stylized flat-shaded GLB bots to assets/models/ and synced scene.")


if __name__ == "__main__":
    generate_all()
