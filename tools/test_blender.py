"""Background integration test. Uses generated geometry and an isolated fake add-ons folder."""
from pathlib import Path
from struct import pack, pack_into, unpack_from
import json
import sys
import tempfile
from types import SimpleNamespace
from unittest.mock import patch

import bpy
import numpy as np


if not bpy.app.background or "--factory-startup" not in sys.argv:
    raise RuntimeError("Run with blender --background --factory-startup --disable-autoexec --python-exit-code 1 --python tools/test_blender.py")

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "blender"))
import sonic_rush as rush


def make_template():
    # Two joints deliberately stored child first. Parent has a non-uniform scale.
    data = bytearray(148)

    def add(blob):
        off = len(data)
        data.extend(blob)
        return off

    def joint(parent, y, sx):
        return pack("<hBB15f", parent, 0, 7, 0, y, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, sx, 1, 1)

    jo = add(joint(1, 1, 1) + joint(-1, 0, 2))
    oo = add(pack("<2H", 1, 0))
    pa = add(pack("<BBHI", 0, 0, 0, 0) + pack("<BBHI", 0, 0, 1, 0))
    mat = add(pack("<HH4B4I4f", 65535, 32, 31, 0, 0, 0, 0xffffffff, 0, 0, 0, 1, 1, 0, 0))
    draw = add(pack("<HBBHHII", 65535, 1, 0, 0, 0, 0, 1))
    strip = add(pack("<IHH", 0, 3, 0))
    v = add(b"".join(pack("<3f2f3hBBI", x, y, 0, 0, 0, 0, 0, 0, palette, 1, 0xffffffff)
                     for x, y, palette in [(-1, 0, 1), (1, 0, 1), (0, 1, 0)]))
    pack_into("<4sHHI16sBBH6H2I11I4H3I6fII", data, 0, b"DCM1", 2, 148, len(data),
              b"example", 2, 1, 0, 2, 2, 0, 1, 0, 1, 1, 3, jo, oo, pa, 0, 0, mat,
              0, draw, strip, v, len(data), 3, 1, 1, 0, 3, 1, 1, -2, 0, 0, 2, 2, 0, 0, 0)
    return data


def reject(call):
    try:
        call()
    except ValueError:
        return
    raise AssertionError("Invalid input was accepted.")


def test_install(folder):
    dest = folder / "sonic_rush.py"
    with patch.object(bpy.utils, "user_resource", return_value=str(folder)):
        dest.write_bytes(b"# unrelated")
        reject(rush.install)
        assert dest.read_bytes() == b"# unrelated"
        dest.unlink()
        assert rush.install()["installed"] == str(dest)
        assert rush.install()["ok"] and dest.read_bytes() == Path(rush.__file__).read_bytes()


def test_reader(folder, template):
    edited = folder / "broken.dcm"
    rig = rush.Template(template)
    np.testing.assert_allclose(rig.xyz, [[-2, 0, 0], [2, 0, 0], [0, 2, 0]])
    assert rig.parents == [1, -1] and len(rig.faces) == 1
    assert rig.nearest([0, 2, 0])[0][0] == 0
    for offset, fmt, value in [(8, "I", 999), (52, "I", 2**32 - 8), (32, "H", 129),
                               (148, "h", 0), (276, "H", 0), (282, "H", 10)]:
        data = make_template()
        pack_into("<" + fmt, data, offset, value)
        edited.write_bytes(data)
        reject(lambda: rush.Template(edited))
    player = SimpleNamespace(name=b"son", bind=range(36))
    for name, joint in {"mixamorig:LeftForeArm": 25, "thigh.R": 16, "RightHand": 30,
                        "Elbow_L": 25, "Head": 27, "Rush_03": 3, "unk": None}.items():
        assert rush.resolve_group(name, player, {}) == joint, name
    assert rush.resolve_group("Head", player, {"Head": 11}) == 11
    reject(lambda: rush.resolve_group("Rush_45", player, {}))


def test_model(folder, template):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    context = bpy.context
    bpy.ops.mesh.primitive_cube_add(size=1, location=(0, 0, .5))
    cube = context.object
    cube.vertex_groups.new(name="Rush_00").add([0, 1, 2, 3], .4, "REPLACE")
    cube.vertex_groups.new(name="custom").add(list(range(8)), .6, "REPLACE")
    mesh = cube.data
    mesh.uv_layers.new(name="Unused", do_init=False)
    mesh.uv_layers[0].active_render = True
    mesh.uv_layers.active_index = 1
    mat = bpy.data.materials.new(name="Red")
    mat.use_nodes = True
    image = bpy.data.images.new("Test image", width=8, height=8)
    image.generated_color = (1, 0, 0, 1)
    image.filepath_raw = str(folder / "texture.png")
    image.file_format = "PNG"
    image.save()
    image.pack()
    node = mat.node_tree.nodes.new("ShaderNodeTexImage")
    node.image = image
    mat.node_tree.links.new(node.outputs["Color"], mat.node_tree.nodes.get("Principled BSDF").inputs["Base Color"])
    mesh.materials.append(mat)
    mapping = folder / "map.json"
    output = folder / "model.dcm"
    mapping.write_text(json.dumps({"custom": 1}))
    result = rush.export(context, [cube], template, output, mapping=mapping, texture_size=64)
    assert result["triangles"] == 12 and result["textures"] == 1
    assert result["palette"] == 2 and result["fallback_vertices"] == 0
    original = rush.Template(template)
    generated = rush.Template(output)
    assert original.joints == generated.joints and original.order == generated.order
    np.testing.assert_allclose(np.ptp(generated.xyz, axis=0), [2, 2, 2])
    data = output.read_bytes()
    texture_offset = unpack_from("<I", data, 76)[0]
    w, h, fmt, _, off, n = unpack_from("<4H2I", data, texture_offset)
    assert (w, h, fmt, n) == (64, 64, 1, 8192) and off % 32 == 0
    assert unpack_from("<H", data, off)[0] == 0xf800
    offset = unpack_from("<I", data, 88)[0]
    uv = np.ndarray((36, 2), "<f4", data, offset + 12, (32, 4))
    assert np.ptp(uv[:, 0]) > 0 and np.ptp(uv[:, 1]) > 0
    reject(lambda: rush.export(context, [cube], template, template))
    mapping.write_text('{"$uv":{"Red":[0.5,0.5,0.1,0.2]}}')
    rush.export(context, [cube], template, folder / "uv.dcm", mapping=mapping, texture_size=64)
    modified = (folder / "uv.dcm").read_bytes()
    changed = np.ndarray((36, 2), "<f4", modified, unpack_from("<I", modified, 88)[0] + 12, (32, 4))
    np.testing.assert_allclose(changed, uv * .5 + [.1, .3], atol=.0001)
    mapping.write_text('{"custom":2}')
    reject(lambda: rush.export(context, [cube], template, output, mapping=mapping))
    assert output.read_bytes() == data
    mapping.write_text('{"$exclude_islands":["cust*"]}')
    reject(lambda: rush.export(context, [cube], template, output, mapping=mapping))
    result = rush.export(context, [cube], template, output, fit="exact", texture_size=0)
    assert result["fallback_vertices"] == 4 and result["textures"] == 0
    np.testing.assert_allclose(np.ptp(rush.Template(output).xyz, axis=0), [1, 1, 1])
    # Reduction and rest-mode handling must leave the original scene unchanged,
    # including when a malformed group aborts the export halfway through.
    arm_data = bpy.data.armatures.new("Source armature")
    arm = bpy.data.objects.new("Source armature", arm_data)
    context.scene.collection.objects.link(arm)
    modifier = cube.modifiers.new("Source skin", "ARMATURE")
    modifier.object = arm
    previous = set(context.scene.objects)
    arm_data.pose_position = "POSE"
    bad = cube.vertex_groups.new(name="Rush_99")
    reject(lambda: rush.export(context, [cube], template, output, target=8))
    assert set(context.scene.objects) == previous and arm_data.pose_position == "POSE"
    cube.vertex_groups.remove(bad)
    result = rush.export(context, [cube], template, output, target=8)
    assert 0 < result["triangles"] < 12 and len(cube.data.polygons) == 6
    assert set(context.scene.objects) == previous and arm_data.pose_position == "POSE"
    cube.modifiers.remove(modifier)
    bpy.data.objects.remove(arm, do_unlink=True)
    bpy.data.armatures.remove(arm_data)
    # Save intentionally tiny input fixtures before adding references.
    for ext, fmt in (("glb", "GLB"), ("gltf", "GLTF_SEPARATE")):
        bpy.ops.export_scene.gltf(filepath=str(folder / f"source.{ext}"), export_format=fmt)
    bpy.ops.export_scene.fbx(filepath=str(folder / "source.fbx"), bake_anim=False)
    bpy.ops.wm.save_as_mainfile(filepath=str(folder / "source.blend"))
    rush.register()
    try:
        settings = context.scene.rush_settings
        settings.template = str(template)
        settings.output = str(folder / "sidebar.dcm")
        settings.texture = "64"
        for action in ("REFERENCE", "PREVIEW", "EXPORT"):
            assert bpy.ops.rush.model(action=action) == {"FINISHED"}
            assert context.selected_objects == [cube] and context.view_layer.objects.active == cube
        assert len([o for o in context.scene.objects if o.get("rush_reference")]) == 4
        assert len(rush.Template(Path(settings.output)).faces) == 12
    finally:
        rush.unregister()
    for ext in ("blend", "fbx", "glb", "gltf"):
        args = SimpleNamespace(input=folder / f"source.{ext}", template=template,
                               output=folder / f"from-{ext}.dcm", fit="auto", map=None,
                               texture_size=64, target=12000)
        result = rush.convert(args)
        assert result["triangles"] == 12 and len(rush.Template(args.output).faces) == 12
        print(f"PASS {ext} conversion")


with tempfile.TemporaryDirectory(prefix="rush-export-test-") as temp:
    root = Path(temp)
    template = root / "template.dcm"
    template.write_bytes(make_template())
    test_install(root)
    test_reader(root, template)
    test_model(root, template)
    assert template.read_bytes() == make_template()
    print("PASS Blender install conflict, template checks, bind, texture, UV, preview and CLI conversions")
