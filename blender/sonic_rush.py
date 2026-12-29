# Sonic Rush Modding Tool | Blender add-on v1
"""Blender sidebar and headless exporter for the PC and Android port's DCM v2."""
import argparse
from collections import defaultdict
from contextlib import contextmanager
from fnmatch import fnmatchcase
import json
import os
from pathlib import Path
import re
from struct import pack, pack_into, unpack_from
import sys
import tempfile

import bpy
from mathutils import Vector
from mathutils.kdtree import KDTree
import numpy as np

bl_info = {
    "name": "Sonic Rush • DCM tools",
    "author": "Sonic Rush Modding Tool contributors",
    "version": (1, 0, 0),
    "blender": (4, 2, 0),
    "location": "3D Viewport > Sidebar > Rush",
    "description": "Fit and export player meshes using a local Sonic Rush port skeleton",
    "category": "Import-Export",
}

SIZES = (0, 64, 128, 256, 512)
MAX_TRIANGLES = 65535 // 3
DEFAULT_TARGET = 12000
BASIS = np.array([[1, 0, 0], [0, 0, -1], [0, 1, 0]], dtype=float)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def blender_space(point):
    return Vector((point[0], -point[2], point[1]))


def atomic_write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as file:
        tmp = Path(file.name)
        try:
            file.write(data)
        except Exception:
            file.close()
            tmp.unlink(missing_ok=True)
            raise
    try:
        os.replace(tmp, path)
    finally:
        tmp.unlink(missing_ok=True)


class Template:
    """Decode the .dcm skeleton and reference surface in the runtime's rest space."""

    def __init__(self, path):
        require(path.suffix.lower() == ".dcm" and path.is_file(),
                "Select a converted .dcm template from your local game data.")
        require(140 <= path.stat().st_size <= 64 * 1024 ** 2, "Invalid template size.")
        data = path.read_bytes()
        magic, version, header, total, name, scale, mode = unpack_from("<4sHHI16sBB", data)
        require(magic == b"DCM1" and (version, header) in ((1, 140), (2, 148))
                and total == len(data) >= header, "Invalid or truncated DCM header.")
        self.name = name.split(b"\0")[0]
        self.scale_rule, self.tex_mode = scale, mode
        nj, npal, nmix, _, _, _, ns, nv = unpack_from("<6H2I", data, 32)
        jo, oo, po, mo, eo, _, _, _, so, vo, _ = unpack_from("<11I", data, 52)
        require(1 <= nj <= 128 and 1 <= npal <= 256 and 1 <= ns <= nv <= 300000,
                "Template exceeds supported joint, palette or geometry limits.")

        def block(offset, n):
            require(header <= offset <= len(data) - n and not offset % 4,
                    "Invalid offset or truncated DCM table.")
            return data[offset:offset + n]

        self.joints = block(jo, 64 * nj)
        self.order = block(oo, 2 * nj)
        self.parents = [None] * nj
        self.bind = np.zeros((nj, 4, 4))
        acc = np.ones((nj, 3))
        for j in unpack_from(f"<{nj}H", self.order):
            require(j < nj and self.parents[j] is None, "Invalid DCM joint order.")
            parent, _, _, *tr = unpack_from("<hBB15f", self.joints, 64 * j)
            require(parent == -1 or (0 <= parent < nj and self.parents[parent] is not None),
                    "Template joint must follow its parent.")
            self.parents[j] = parent
            # DS row vectors. Compensate for inherited Si3d scales as in dcm_world.
            inherited = acc[parent] if scale == 2 and parent >= 0 else np.ones(3)
            acc[j] = inherited * tr[12:]
            require(np.all(np.abs(acc[j]) > 1e-8), "Zero scale in DCM skeleton.")
            local = np.eye(4)
            local[3, :3] = tr[:3]
            local[:3, :3] = acc[j, :, None] * np.reshape(tr[3:12], (3, 3)) / inherited
            self.bind[j] = local @ self.bind[parent] if parent >= 0 else local
        require(np.isfinite(self.bind).all(), "Non-finite DCM skeleton.")
        self.inverse = np.linalg.inv(self.bind)[:, :, :3].astype("<f4")
        require(np.isfinite(self.inverse).all(), "Non-invertible DCM skeleton.")

        pal = block(po, 8 * npal)
        mixes = block(mo, nmix * 8) if nmix else b""
        inverse = np.frombuffer(block(eo, 48 * nj), "<f4").reshape(nj, 4, 3) if nmix else None
        xform, self.weights = [], []
        for k in range(npal):
            kind, count, joint, first = unpack_from("<BBHI", pal, k * 8)
            if kind == 0:
                require(joint < nj, "Invalid rigid joint.")
                xform.append(self.bind[joint])
                self.weights.append(((joint, 1.),))
            elif kind == 1:
                require(0 < count and first + count <= nmix, "Invalid DCM mix.")
                transform = np.zeros((4, 4))
                weights = defaultdict(float)
                for index in range(first, first + count):
                    bone, node, w = unpack_from("<HHf", mixes, index * 8)
                    require(bone < nj and node < nj and 0 < w <= 1, "Invalid DCM weight.")
                    mat = np.eye(4)
                    mat[:, :3] = inverse[node]
                    transform += w * (mat @ self.bind[bone])
                    weights[bone] += w
                xform.append(transform)
                self.weights.append(tuple(weights.items()))
            elif kind in (2, 3) and joint < k:
                xform.append(xform[joint])
                self.weights.append(self.weights[joint])
            elif kind == 4:
                xform.append(np.eye(4))
                self.weights.append(((0, 1.),))
            else:
                raise ValueError("Unsupported DCM palette entry.")
        verts = block(vo, 32 * nv)
        indices = np.ndarray((nv,), "u1", buffer=verts, offset=26, strides=(32,))
        require(indices.max() < npal, "Invalid vertex palette index.")
        xyz = np.ones((nv, 4))
        xyz[:, :3] = np.ndarray((nv, 3), "<f4", buffer=verts, strides=(32, 4))
        self.xyz = np.einsum("ij,ijk->ik", xyz, np.asarray(xform)[indices])[:, :3]
        require(np.isfinite(self.xyz).all(), "Invalid template coordinates.")
        self.indices = indices
        self.faces = []
        strips = block(so, 8 * ns)
        for i in range(ns):
            start, count, _ = unpack_from("<IHH", strips, i * 8)
            require(3 <= count and start + count <= nv and len(self.faces) + count <= 2 * nv + 2,
                    "Invalid template strip range.")
            self.faces.extend((v, v + 1, v + 2) if (v - start) % 2 == 0 else (v + 1, v, v + 2)
                              for v in range(start, start + count - 2))
        self.tree = None

    def nearest(self, point):
        if self.tree is None:
            self.tree = KDTree(len(self.xyz))
            for i, xyz in enumerate(self.xyz):
                self.tree.insert(xyz, i)
            self.tree.balance()
        _, vi, _ = self.tree.find(point)
        return self.weights[self.indices[vi]]


def load_mapping(path, rig):
    if not path:
        return {}, [], {}
    require(path.is_file() and path.stat().st_size < 1024 ** 2, "Invalid joint map file.")
    mapping = json.loads(path.read_text(encoding="utf-8-sig"))
    require(isinstance(mapping, dict), "Expected a JSON object as the joint map.")
    exclusions = mapping.pop("$exclude_islands", [])
    require(isinstance(exclusions, list) and len(exclusions) <= 64 and all(
        isinstance(pattern, str) and 0 < len(pattern) <= 128 for pattern in exclusions),
        "Use a list of vertex group name patterns in $exclude_islands.")
    uv = mapping.pop("$uv", {})
    require(isinstance(uv, dict) and all(
        isinstance(values, list) and len(values) == 4 and all(
            type(x) in (float, int) and -10000 <= x <= 10000 for x in values)
        for values in uv.values()), "Use material names and [scaleU, scaleV, offsetU, offsetV] in $uv.")
    require(all(name and type(j) is int and 0 <= j < len(rig.bind)
                                             for name, j in mapping.items()),
            f"Expected a JSON object mapping vertex group names to integers 0–{len(rig.bind)-1}.")
    return mapping, exclusions, uv


def resolve_group(name, rig, mapping):
    if name in mapping:
        return mapping[name]
    stem = name.split(":")[-1].lower()
    explicit = re.fullmatch(r"rush[_. -]?(\d+)", stem)
    if explicit:
        j = int(explicit[1])
        require(j < len(rig.bind), f"Group {name} is outside this template.")
        return j
    if len(rig.bind) != 36 or rig.name not in (b"son", b"blz"):
        return None
    match = re.fullmatch(r"(?:(left|right)|([lr])[_. -])?(.*?)(?:[_. -]([lr])|(left|right))?", stem)
    side = match[1] or match[2] or match[4] or match[5]
    base = re.sub("[^a-z0-9]", "", match[3])
    if base in ("hips", "pelvis", "hip", "tail"):
        return 11
    if base.startswith(("spine", "chest", "body", "shoulder", "wing", "clavicle")):
        return 23
    if base.startswith(("head", "eye", "mouth", "face", "ear", "jaw", "needle", "brow",
                        "neck", "hair", "nose", "quill", "tongue", "lip")):
        return 27
    if not side:
        return None
    delta = 4 if side.startswith("r") else 0
    for j, prefixes in (
        (12, ("thigh", "upleg", "upperleg")),
        (13, ("knee", "calf", "socks", "leg", "lowerleg", "shin")),
        (14, ("foot", "ankle")),
        (15, ("toe",)),
        (24, ("upperarm", "arm", "bicep")),
        (25, ("elbow", "forearm", "lowerarm", "wrist")),
        (26, ("hand", "index", "middle", "ring", "pinky", "thumb", "finger")),
    ):
        if base.startswith(prefixes):
            return j + delta
    return None


def srgb(linear):
    x = np.clip(linear, 0., 1.)
    return np.where(x <= .0031308, 12.92 * x, 1.055 * x ** (1 / 2.4) - .055)


def encode_texture(image, size):
    w, h = image.size
    require(w and h and w * h <= 4096 ** 2 and image.channels == 4,
            f"Check that '{image.name}' is loaded as RGBA and no larger than 16 megapixels.")
    pixels = np.empty(w * h * 4, dtype=np.float32)
    image.pixels.foreach_get(pixels)
    # Blender stores image rows from bottom to top, DCM from top to bottom.
    rgba = pixels.reshape(h, w, 4)[::-1]
    src = rgba[:, :, :3]
    # Blender exposes the encoded byte values of sRGB file-backed images.
    # Only linear images need a transfer function before packing RGB565.
    if image.is_float or image.colorspace_settings.name in {"Linear", "Linear Rec.709"}:
        src = srgb(src)
    if image.alpha_mode == "STRAIGHT" and rgba[:, :, 3].min() < .01 and rgba[:, :, 3].max() > .99:
        src = src * rgba[:, :, 3:]
    # Two-pass area reduction for large source maps, then bilinear resampling.
    for axis in (0, 1):
        while src.shape[axis] >= 2 * size and src.shape[axis] % 2 == 0:
            a = src.swapaxes(0, axis)
            src = ((a[::2] + a[1::2]) * .5).swapaxes(0, axis)
    for axis in (0, 1):
        a = src.swapaxes(0, axis)
        x = np.clip((np.arange(size) + .5) * len(a) / size - .5, 0, len(a) - 1)
        lo = np.floor(x).astype(int)
        t = (x - lo)[:, None, None]
        src = (a[lo] * (1-t) + a[np.minimum(lo+1, len(a)-1)] * t).swapaxes(0, axis)
    require(np.isfinite(src).all(), f"Non-finite pixels in '{image.name}'.")
    r, g, b = np.rint(255 * np.clip(src, 0, 1)).astype("<u2").transpose(2, 0, 1)
    return ((r >> 3) << 11 | (g >> 2) << 5 | b >> 3).astype("<u2").tobytes()


def base_color(material, warnings):
    if not material:
        return (1., 1., 1.), None
    color = material.diffuse_color[:3]
    if not material.use_nodes or not material.node_tree:
        return color, None
    nodes = material.node_tree.nodes
    bsdf = next((n for n in nodes if n.type == "BSDF_PRINCIPLED"), None)
    if bsdf:
        socket = bsdf.inputs["Base Color"]
        if not socket.is_linked:
            return socket.default_value[:3], None
        source = socket.links[0].from_node
        if source.type == "TEX_IMAGE" and source.image:
            return (1., 1., 1.), source.image
    images = [n.image for n in nodes if n.type == "TEX_IMAGE" and n.image]
    albedo = next((im for im in images if re.search(
        r"albedo|base[ _-]?color|_abd|diffuse|_diff\b", im.name.lower())), None)
    if albedo:
        warnings.add(f"{material.name}: using {albedo.name} without shader effects.")
        return (1., 1., 1.), albedo
    warnings.add(f"{material.name}: unsupported shader, using viewport color.")
    return color, None


class Materials:
    def __init__(self, size, warnings, transforms):
        self.size, self.warnings = size, warnings
        self.transforms = transforms
        self.table, self.textures = {}, {}

    def lookup(self, material, has_uv):
        key = (material, has_uv)
        if key not in self.table:
            require(len(self.table) < 256, "Reduce the number of materials to 256 or fewer.")
            color, image = base_color(material, self.warnings)
            index = 0xffff
            if self.size and image and not has_uv:
                self.warnings.add(f"{material.name}: mesh has no active UV map.")
            if self.size and image and has_uv:
                if image not in self.textures:
                    require(len(self.textures) < 64, "DCM supports up to 64 textures.")
                    if image.size[0] and image.size[1]:
                        self.textures[image] = (len(self.textures), encode_texture(image, self.size))
                    else:
                        self.warnings.add(f"{image.name}: missing texture. Relink or pack it in Blender.")
                if image in self.textures:
                    index = self.textures[image][0]
            self.table[key] = (len(self.table), np.array(color), index)
        return self.table[key]


@contextmanager
def evaluated_sources(context, objects, target, warnings):
    # Rest pose is shared by every instance of an armature. Always restore it.
    armatures = {o.find_armature().data for o in objects if o.find_armature()}
    previous = {data: data.pose_position for data in armatures}
    copies = []
    try:
        for data in previous:
            if data.pose_position != "REST":
                data.pose_position = "REST"
        context.view_layer.update()
        graph = context.evaluated_depsgraph_get()
        counts = [len(o.evaluated_get(graph).data.loop_triangles) for o in objects]
        count = sum(counts)
        if target and count > target:
            warnings.add(f"Reduced {count} triangles toward {target}. Check fingers and seams.")
            # Protect small parts from collapse by distributing a small fixed allowance per mesh.
            fixed = min(150, target // (len(objects) * 4))
            available = target - sum(min(n, fixed) for n in counts)
            ratio = available / (count - target + available)
            for source, n in zip(objects, counts):
                duplicate = source.copy()
                copies.append(duplicate)
                context.scene.collection.objects.link(duplicate)
                if n > fixed:
                    mod = duplicate.modifiers.new("Rush export reduction", "DECIMATE")
                    mod.ratio = (fixed + (n - fixed) * ratio) / n
                    mod.use_collapse_triangulate = True
            context.view_layer.update()
            graph = context.evaluated_depsgraph_get()
        result = [obj.evaluated_get(graph) for obj in (copies or objects)]
        triangles = sum(len(o.data.loop_triangles) for o in result)
        require(0 < triangles <= MAX_TRIANGLES,
                f"{triangles} triangles after modifiers. Use 1–{MAX_TRIANGLES} triangles.")
        yield result
    finally:
        for obj in copies:
            bpy.data.objects.remove(obj, do_unlink=True)
        for data, pose in previous.items():
            if data.pose_position != pose:
                data.pose_position = pose
        context.view_layer.update()


def excluded_vertices(obj, patterns, warnings):
    if not patterns:
        return set()
    groups = {g.index for g in obj.vertex_groups if any(fnmatchcase(g.name, p) for p in patterns)}
    mesh = obj.data
    hidden = {v.index for v in mesh.vertices if any(g.group in groups and g.weight > 1e-5
                                                   for g in v.groups)}
    if not hidden:
        return hidden
    # Remove whole connected components so a hidden accessory never leaves torn edges.
    neighbors = defaultdict(list)
    for edge in mesh.edges:
        a, b = edge.vertices
        neighbors[a].append(b)
        neighbors[b].append(a)
    queue = list(hidden)
    while queue:
        for v in neighbors[queue.pop()]:
            if v not in hidden:
                hidden.add(v)
                queue.append(v)
    warnings.add(f"{obj.name}: excluded islands containing {len(hidden)} vertices.")
    return hidden


def read_part(obj, rig, mapping, exclusions, materials):
    mesh = obj.data
    mesh.calc_loop_triangles()
    world = np.array(obj.matrix_world)
    xyz = np.empty(len(mesh.vertices) * 3, dtype=np.float32)
    mesh.vertices.foreach_get("co", xyz)
    xyz = (xyz.reshape(-1, 3) @ world[:3, :3].T + world[:3, 3]) @ BASIS
    require(np.isfinite(xyz).all(), f"Invalid vertices on {obj.name}.")
    groups = {g.index: resolve_group(g.name, rig, mapping) for g in obj.vertex_groups}
    weights = []
    for vertex in mesh.vertices:
        accum = defaultdict(float)
        for g in vertex.groups:
            j = groups.get(g.group)
            if j is not None and g.weight > 1e-5:
                accum[j] += g.weight
        weights.append(tuple(sorted(accum.items(), key=lambda pair: -pair[1])[:2]))

    # Build corner data once, then reuse it for triangulated faces.
    layers = next((layer for layer in mesh.uv_layers if layer.active_render), mesh.uv_layers.active)
    uv = np.zeros((len(mesh.loops), 2), dtype=np.float32)
    if layers:
        layers.data.foreach_get("uv", uv.ravel())
        uv[:, 1] = 1 - uv[:, 1]
    require(np.isfinite(uv).all(), f"Invalid UV coordinates on {obj.name}.")
    colors = mesh.color_attributes.active_color
    ids = np.empty(len(mesh.loops), dtype=np.int32)
    mesh.loops.foreach_get("vertex_index", ids)
    rgb = np.ones((len(ids), 3))
    if colors and colors.domain in {"CORNER", "POINT"}:
        rgba = np.empty((len(colors.data), 4), dtype=np.float32)
        colors.data.foreach_get("color", rgba.ravel())
        rgb = (rgba[ids] if colors.domain == "POINT" else rgba)[:, :3]
    normal = np.empty((len(ids), 3), dtype=np.float32)
    mesh.corner_normals.foreach_get("vector", normal.ravel())
    normal = normal @ np.linalg.inv(world[:3, :3])
    normal /= np.maximum(1e-7, np.linalg.norm(normal, axis=1))[:, None]
    light = np.clip(.77 + .31 * (normal @ [-.32, -.48, .8]), .52, 1.)
    faces = defaultdict(list)
    hidden = excluded_vertices(obj, exclusions, materials.warnings)
    mirrored = np.linalg.det(world[:3, :3]) < 0
    for tri in mesh.loop_triangles:
        if tri.vertices[0] in hidden:
            continue
        loops = tuple(tri.loops)
        faces[tri.material_index].append(loops[::-1] if mirrored else loops)
    batches = []
    for slot, faces_in_slot in faces.items():
        mat = obj.material_slots[slot].material if slot < len(obj.material_slots) else None
        index, factor, _ = materials.lookup(mat, layers is not None)
        loops = np.asarray(faces_in_slot).ravel()
        color = srgb(rgb[loops] * factor) * light[loops, None]
        require(np.isfinite(color).all(), "Invalid vertex colors.")
        r, g, b = np.rint(255 * color).astype("<u4").T
        coords = uv[loops]
        if mat and mat.name in materials.transforms:
            su, sv, du, dv = materials.transforms[mat.name]
            # The user specifies UV transforms before the Blender → DCM V flip.
            coords *= [su, sv]
            coords += [du, 1 - sv - dv]
        batches.append((index, ids[loops], coords, 0xff000000 | r << 16 | g << 8 | b))
    return xyz, weights, batches


def fit_geometry(parts, rig, fit):
    used = np.concatenate([xyz[vertices] for xyz, _, batches in parts
                           for _, vertices, _, _ in batches])
    if fit == "exact":
        return
    low, high = used.min(0), used.max(0)
    a, b = rig.xyz.min(0), rig.xyz.max(0)
    require(high[1] - low[1] > 1e-6 and b[1] > a[1],
            "Cannot auto-fit flat geometry. Align it manually and choose Exact.")
    ratio = (b[1] - a[1]) / (high[1] - low[1])
    offset = ((a + b) - ratio * (low + high)) / 2
    # Player meshes typically have a long tail behind the origin. Keep their
    # sagittal plane at the source rig origin if it is inside the bounds.
    if rig.name in (b"son", b"blz") and low[2] <= 0 <= high[2]:
        offset[2] = 0
    for xyz, _, _ in parts:
        xyz *= ratio
        xyz += offset


def skin(parts, rig, warnings):
    fallback = 0
    for xyz, weights, batches in parts:
        used = set(int(i) for _, vertices, _, _ in batches for i in vertices)
        for i in sorted(used):
            if not weights[i]:
                fallback += 1
                weights[i] = sorted(rig.nearest(xyz[i]), key=lambda pair: -pair[1])[:2]
    if fallback:
        warnings.add(f"Transferred weights from the nearest template surface to {fallback} vertices.")
    for resolution in (16, 8, 4, 2, 1):
        palette, indices = {}, []
        for _, weights, batches in parts:
            idx = np.zeros(len(weights), dtype=np.int32)
            for i in sorted(set(int(i) for _, vertices, _, _ in batches for i in vertices)):
                (a, wa), *rest = weights[i]
                b, wb = rest[0] if rest else (a, 0)
                t = round(resolution * wb / (wa + wb))
                mix = tuple(sorted(((a, resolution - t), (b, t)))) if t else ((a, resolution),)
                idx[i] = palette.setdefault(mix, len(palette))
            indices.append(idx)
        if len(palette) <= 256:
            if resolution < 16:
                warnings.add(f"Reduced weight precision to 1/{resolution} to fit 256 palette entries.")
            return palette, resolution, indices, fallback
    raise ValueError("Exceeded the 256-entry skin palette.")


VERTEX = np.dtype([("point", "<f4", 3), ("uv", "<f4", 2), ("normal", "<i2", 3),
                   ("palette", "u1"), ("flags", "u1"), ("color", "<u4")])


def encode(rig, parts, materials, warnings):
    palette, resolution, indices, fallback = skin(parts, rig, warnings)
    palettes, mixes = bytearray(), bytearray()
    for entry in palette:
        palettes.extend(pack("<BBHI", 1, len(entry), 0, len(mixes) // 8))
        for j, w in entry:
            mixes.extend(pack("<HHf", j, j, w / resolution))

    draws, vertices, ntri = bytearray(), [], 0
    for (xyz, _, batches), palette_ids in zip(parts, indices):
        for material, ids, uv, colors in batches:
            n = len(ids) // 3
            draws.extend(pack("<HBBHHII", 65535, 1, material, len(vertices), 0, ntri, n))
            rows = np.zeros(len(ids), dtype=VERTEX)
            rows["point"], rows["uv"] = xyz[ids], uv
            rows["palette"], rows["flags"], rows["color"] = palette_ids[ids], 1, colors
            vertices.append(rows)
            ntri += n
    require(0 < ntri <= MAX_TRIANGLES, "Triangle count outside DCM limits.")
    nv = ntri * 3
    joined = np.concatenate(vertices)
    points = joined["point"]
    require(np.isfinite(points).all() and np.max(np.abs(points)) < 1e6,
            "Invalid export coordinates. Check units and transforms.")
    data = bytearray(148)

    def put(blob):
        offset = len(data)
        data.extend(blob)
        data.extend(bytes(-len(data) % 4))
        return offset

    jo = put(rig.joints)
    oo = put(rig.order)
    po, mo, eo = put(palettes), put(mixes), put(rig.inverse.tobytes())
    mat_data = bytearray()
    for (mat, _), (_, _, texture) in materials.table.items():
        # Shader-atlas offsets often place unused UVs outside the image.
        flags = 0x20 if mat and mat.name in materials.transforms else 0x23
        mat_data.extend(pack("<HH4B4I4f", texture, flags, 31, 0, 0, 0,
                             0xffffffff, 0, 0, 0, 1, 1, 0, 0))
    ma = put(mat_data)
    to = put(bytes(len(materials.textures) * 16))
    dr = put(draws)
    st = put(b"".join(pack("<IHH", i * 3, 3, 0) for i in range(ntri)))
    vo = put(joined.tobytes())
    data.extend(bytes(-len(data) % 32))
    td = len(data)
    for k, pixels in materials.textures.values():
        pack_into("<4H2I", data, to + k * 16, materials.size, materials.size, 1, 0, put(pixels), len(pixels))
    pack_into("<4sHHI16sBBH6H2I11I4H3I6fII", data, 0, b"DCM1", 2, 148, len(data),
              rig.name, rig.scale_rule, rig.tex_mode, 0, len(rig.bind), len(palette), len(mixes) // 8,
              len(materials.table), len(materials.textures), len(vertices), ntri, nv,
              jo, oo, po, mo, eo, ma, to, dr, st, vo, td, nv, ntri, ntri, 0, nv, ntri, ntri,
              *points.min(0), *points.max(0), 0, 0)
    return data, dict(triangles=ntri, joints=len(rig.bind), palette=len(palette),
                      textures=len(materials.textures), materials=len(materials.table),
                      fallback_vertices=fallback, warnings=sorted(warnings))


def effect_material(material):
    if not material or not material.use_nodes or not material.node_tree:
        return False
    kinds = {node.type for node in material.node_tree.nodes}
    return {"BSDF_TRANSPARENT", "EMISSION"} <= kinds and not kinds.intersection(
        {"BSDF_PRINCIPLED", "BSDF_DIFFUSE", "TEX_IMAGE"})


def export(context, objects, template, output, fit="auto", mapping=None, texture_size=256,
           target=DEFAULT_TARGET, source=None):
    require(output.suffix.lower() == ".dcm" and not output.is_symlink(), "Choose a .dcm output file.")
    for path in (template, mapping, source):
        if path:
            require(output.resolve() != path.resolve(), "Export to a new path outside the template.")
    require(fit in ("auto", "exact") and texture_size in SIZES and 0 <= target <= MAX_TRIANGLES,
            "Invalid fit mode, texture size or triangle target.")
    rig = Template(template)
    names, exclusions, transforms = load_mapping(mapping, rig)
    warnings = set()
    meshes = []
    for obj in sorted(objects, key=lambda o: o.name):
        if obj.type != "MESH" or obj.get("rush_reference"):
            continue
        if source and obj.material_slots and all(effect_material(s.material) for s in obj.material_slots):
            warnings.add(f"Skipped transparent effect mesh {obj.name}.")
            continue
        meshes.append(obj)
    require(meshes, "Select one or more mesh objects to export.")
    missing = names.keys() - {g.name for mesh in meshes for g in mesh.vertex_groups}
    if missing:
        warnings.add("Unused joint map entries: " + ", ".join(sorted(missing))[:300])
    materials = Materials(texture_size, warnings, transforms)
    with evaluated_sources(context, meshes, target, warnings) as evaluated:
        parts = [read_part(obj, rig, names, exclusions, materials)
                 for obj in evaluated if len(obj.data.polygons)]
    parts = [part for part in parts if part[2]]
    require(parts, "No faces found on the selected meshes.")
    unused = transforms.keys() - {mat.name for mat, _ in materials.table if mat}
    if unused:
        warnings.add("Unused UV overrides: " + ", ".join(sorted(unused))[:300])
    if texture_size and not materials.textures:
        warnings.add("No usable base-color textures. Exported solid colors and vertex colors only.")
    fit_geometry(parts, rig, fit)
    data, result = encode(rig, parts, materials, warnings)
    atomic_write(output, data)
    return dict(ok=True, output=str(output), **result)


def convert(args):
    source = args.input.resolve()
    require(source.is_file(), "Select an input model file.")
    ext = source.suffix.lower()
    if ext == ".blend":
        status = bpy.ops.wm.open_mainfile(filepath=str(source), load_ui=False, use_scripts=False)
    else:
        bpy.ops.wm.read_factory_settings(use_empty=True)
        if ext == ".fbx":
            status = bpy.ops.import_scene.fbx(filepath=str(source), use_anim=False)
        elif ext in (".glb", ".gltf"):
            status = bpy.ops.import_scene.gltf(filepath=str(source))
        else:
            raise ValueError("Expected a .blend, .fbx, .glb or .gltf input.")
    require("FINISHED" in status, "Blender could not load the input model.")
    context = bpy.context
    objects = [o for o in context.visible_objects if not o.hide_render]
    return export(context, objects, args.template, args.output, args.fit, args.map,
                  args.texture_size, args.target, source)


def install():
    require(bpy.app.version >= bl_info["blender"], "Blender 4.2 or newer is required.")
    directory = bpy.utils.user_resource("SCRIPTS", path="addons", create=True)
    require(directory, "Unable to locate Blender user add-ons.")
    target = Path(directory) / "sonic_rush.py"
    source = Path(__file__).read_bytes()
    require(not target.is_symlink() and not target.with_suffix("").exists(),
            "A conflicting add-on is installed. Please resolve sonic_rush manually.")
    if target.exists():
        with target.open("rb") as file:
            require(file.readline(128).rstrip() == b"# Sonic Rush Modding Tool | Blender add-on v1",
                    "Another sonic_rush.py already exists. Please back it up first.")
    atomic_write(target, source)
    return dict(ok=True, installed=str(target),
                message="Restart Blender and enable Sonic Rush in Edit > Preferences > Add-ons.")


def main():
    argv = sys.argv[sys.argv.index("--") + 1:]
    if argv == ["--install"]:
        return install()
    parser = argparse.ArgumentParser(description="Export a rig-compatible DCM via Blender.")
    parser.add_argument("--input", type=Path, required=True)
    parser.add_argument("--template", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--fit", choices=("auto", "exact"), default="auto")
    parser.add_argument("--map", type=Path)
    parser.add_argument("--texture-size", choices=SIZES, type=int, default=256)
    parser.add_argument("--target", type=int, default=DEFAULT_TARGET)
    return convert(parser.parse_args(argv))


if __name__ == "__main__" and "--" in sys.argv:
    try:
        print("RUSH_RESULT " + json.dumps(main()), flush=True)
    except Exception as exc:
        print("RUSH_RESULT " + json.dumps(dict(ok=False, error=str(exc))), flush=True)
        raise



def bone_name(index):
    return f"Rush_{index:02}"


def make_preview(context, rig, wire):
    """Create a poseable, non-exporting reference without touching the source objects."""
    require(context.mode == "OBJECT", "Switch to Object Mode before loading a preview.")
    label = "Rush reference" if wire else "Rush export preview"
    group = bpy.data.collections.new(label)
    context.scene.collection.children.link(group)
    active, selection = context.view_layer.objects.active, list(context.selected_objects)
    data = bpy.data.armatures.new(label)
    arm = bpy.data.objects.new(label + " rig", data)
    group.objects.link(arm)
    arm.show_in_front = True
    data.display_type = "STICK"
    arm.hide_render = True
    arm["rush_reference"] = True
    try:
        for obj in selection:
            obj.select_set(False)
        arm.select_set(True)
        context.view_layer.objects.active = arm
        bpy.ops.object.mode_set(mode="EDIT")
        joints = [blender_space(v[3, :3]) for v in rig.bind]
        height = float(np.ptp(rig.xyz[:, 1]))
        bones = {}
        for j in unpack_from(f"<{len(joints)}H", rig.order):
            bone = data.edit_bones.new(bone_name(j))
            bones[j] = bone
            parent = rig.parents[j]
            if parent >= 0:
                bone.parent = bones[parent]
            bone.head = joints[j]
            # Use a real child direction when available. The DCM has dummy
            # roots and zero-length endpoints that need a visible handle.
            children = [k for k, p in enumerate(rig.parents)
                        if p == j and (joints[k] - joints[j]).length > 1e-5]
            bone.tail = joints[children[0]] if children else joints[j] + Vector((0, 0, max(.02, height * .03)))
        bpy.ops.object.mode_set(mode="OBJECT")
        mesh = bpy.data.meshes.new(label)
        mesh.from_pydata([blender_space(p) for p in rig.xyz], [], rig.faces)
        mesh.update()
        obj = bpy.data.objects.new(label, mesh)
        group.objects.link(obj)
        obj.display_type = "WIRE" if wire else "SOLID"
        obj.show_in_front = wire
        obj.hide_render = True
        obj["rush_reference"] = True
        bins = defaultdict(list)
        for vi, palette_id in enumerate(rig.indices):
            bins[int(palette_id)].append(vi)
        for j in range(len(joints)):
            obj.vertex_groups.new(name=bone_name(j))
        for key, vertex_ids in bins.items():
            for j, weight in rig.weights[key]:
                obj.vertex_groups[j].add(vertex_ids, float(weight), "REPLACE")
        obj.modifiers.new("Rush skin", "ARMATURE").object = arm
        obj.parent = arm
        return group
    finally:
        if context.mode == "EDIT_ARMATURE":
            bpy.ops.object.mode_set(mode="OBJECT")
        arm.select_set(False)
        for obj in selection:
            obj.select_set(True)
        context.view_layer.objects.active = active


class RushSettings(bpy.types.PropertyGroup):
    template: bpy.props.StringProperty(name="Template", subtype="FILE_PATH",
                                       description="Existing player DCM from the converted game data")
    output: bpy.props.StringProperty(name="Output", subtype="FILE_PATH",
                                     description="New DCM under your mod project")
    mapping: bpy.props.StringProperty(name="Joint map", subtype="FILE_PATH",
                                      description="Optional JSON mapping group names to Rush joint IDs")
    fit: bpy.props.EnumProperty(name="Fit", items=[
        ("auto", "Auto", "Fit height to the template and center the model"),
        ("exact", "Exact", "Use world coordinates. +Z is up, -Y is forward")])
    texture: bpy.props.EnumProperty(name="Textures", items=[
        (str(n), f"{n} × {n}" if n else "Off", "Opaque RGB565 textures" if n else "Solid colors only")
        for n in SIZES], default="256")
    target: bpy.props.IntProperty(name="Triangle target", min=0, max=MAX_TRIANGLES,
                                  default=DEFAULT_TARGET, description="0 disables automatic reduction")
    overwrite: bpy.props.BoolProperty(name="Replace existing output", default=False,
                                       description="Allow overwriting an existing .dcm other than the template",
                                       options={"SKIP_SAVE"})


class RUSH_OT_model(bpy.types.Operator):
    bl_idname = "rush.model"
    bl_label = "Sonic Rush model"
    bl_options = {"REGISTER", "UNDO"}
    action: bpy.props.EnumProperty(items=[
        ("REFERENCE", "Load Reference", "Add a poseable wireframe in Rush coordinates"),
        ("PREVIEW", "Preview Selection", "Create a poseable solid preview of the exported geometry"),
        ("EXPORT", "Export Selection", "Write the selected meshes to DCM")])

    @classmethod
    def poll(cls, context):
        return context.mode == "OBJECT"

    def execute(self, context):
        settings = context.scene.rush_settings

        def absolute(path):
            return Path(bpy.path.abspath(path)).absolute()

        try:
            template = absolute(settings.template)
            if self.action == "REFERENCE":
                make_preview(context, Template(template), True)
                return {"FINISHED"}
            with tempfile.TemporaryDirectory(prefix="rush-preview-") as tmp:
                if self.action == "PREVIEW":
                    output = Path(tmp) / "preview.dcm"
                else:
                    output = absolute(settings.output)
                    require(not output.exists() or settings.overwrite,
                            "Output already exists. Select Replace existing output to overwrite.")
                result = export(context, context.selected_objects, template, output, settings.fit,
                                absolute(settings.mapping) if settings.mapping else None,
                                int(settings.texture), settings.target)
                if self.action == "PREVIEW":
                    make_preview(context, Template(output), False)
                else:
                    settings.overwrite = False
                for warning in result["warnings"]:
                    self.report({"WARNING"}, warning)
                self.report({"INFO"}, "{triangles} triangles, {textures} textures, "
                            "{palette} skin entries".format(**result))
                return {"FINISHED"}
        except Exception as exc:
            self.report({"ERROR"}, str(exc))
            return {"CANCELLED"}


class RUSH_PT_tools(bpy.types.Panel):
    bl_label = "Sonic Rush"
    bl_idname = "RUSH_PT_tools"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "Rush"

    def draw(self, context):
        layout = self.layout
        settings = context.scene.rush_settings
        layout.label(text="Object Mode  •  -Y forward, +Z up")
        layout.prop(settings, "template")
        layout.operator("rush.model", text="Load Reference", icon="ARMATURE_DATA").action = "REFERENCE"
        layout.separator()
        for prop in ("fit", "mapping", "texture", "target"):
            layout.prop(settings, prop)
        layout.operator("rush.model", text="Preview Selection", icon="HIDE_OFF").action = "PREVIEW"
        layout.separator()
        layout.prop(settings, "output")
        layout.prop(settings, "overwrite")
        layout.operator("rush.model", text="Export Selection", icon="EXPORT").action = "EXPORT"


CLASSES = (RushSettings, RUSH_OT_model, RUSH_PT_tools)


def register():
    for cls in CLASSES:
        bpy.utils.register_class(cls)
    bpy.types.Scene.rush_settings = bpy.props.PointerProperty(type=RushSettings)


def unregister():
    del bpy.types.Scene.rush_settings
    for cls in reversed(CLASSES):
        bpy.utils.unregister_class(cls)


if __name__ == "__main__" and "--" not in sys.argv:
    register()
