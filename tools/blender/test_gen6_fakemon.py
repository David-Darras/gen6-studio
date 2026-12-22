"""Run with: blender --background --factory-startup --python tools/blender/test_gen6_fakemon.py -- <folder> [exported.glb]"""

import json
import os
import re
import sys

import bpy
from mathutils import Vector

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gen6_fakemon  # noqa: E402
from gen6_fakemon import rules  # noqa: E402

arguments = sys.argv[sys.argv.index("--") + 1:]
folder = arguments[0]
gen6_fakemon.register()

# The names of the motions are the ones of the importer.
source = open(os.path.join(HERE, "..", "..", "module", "modelport", "src", "animate.rs"), encoding="utf-8").read()
for name, ours in (("BATTLE_MOTIONS", rules.BATTLE_MOTIONS), ("AMIE_MOTIONS", rules.AMIE_MOTIONS)):
    body = re.search(name + r": \[&str; \d+\] = \[(.*?)\];", source, re.S).group(1)
    assert re.findall(r'"([^"]*)"', body) == ours, name


def clear():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    try:
        gen6_fakemon.register()
    except ValueError:
        pass


for body in rules.TEMPLATES:
    clear()
    bpy.ops.gen6.template(body=body)
    armature = bpy.context.active_object
    assert len(armature.data.bones) == len(rules.TEMPLATES[body]), body
    assert all(b.parent for b in armature.data.bones if b.name != "Origin"), body

# A mesh with problems, fixed, then exported.
clear()
bpy.ops.gen6.template(body="biped")
armature = bpy.context.active_object
bpy.ops.mesh.primitive_uv_sphere_add(radius=0.2, location=(0, 0, 0.45))
mesh = bpy.context.active_object
modifier = mesh.modifiers.new("Armature", "ARMATURE")
modifier.object = armature
mesh.parent = armature
for name in ("Waist", "Spine1", "Spine2", "Neck", "Head", "Hips"):
    mesh.vertex_groups.new(name=name).add(list(range(1, len(mesh.data.vertices))), 0.5, "REPLACE")
material = bpy.data.materials.new("body")
mesh.data.materials.append(material)
errors = [m for level, m, _, _ in rules.check(armature, [mesh], bpy.data.actions) if level == "ERROR"]
assert any("more than 4 bones" in m for m in errors) and any("without weight" in m for m in errors), errors
bpy.ops.gen6.fix_weights()
bpy.ops.gen6.fix_mesh()
errors = [m for level, m, _, _ in rules.check(armature, [mesh], bpy.data.actions) if level == "ERROR"]
assert not errors, errors
bpy.ops.gen6.ik()
bpy.ops.gen6.motion(name="Battle · Idle A")
assert bpy.context.scene.frame_end == 60
bpy.ops.gen6.preview()
target = os.path.join(folder, "addon_test.glb")
bpy.ops.gen6.export(filepath=target)
assert os.path.getsize(target) > 1000
data = open(target, "rb").read()
document = json.loads(data[20:20 + int.from_bytes(data[12:16], "little")])
assert [a["name"] for a in document["animations"]] == ["Battle · Idle A"], document.get("animations")
assert all(m["name"] != rules.OUTLINE for m in document["materials"])
assert not any(n["name"].startswith("IK ") for n in document["nodes"]), "the targets are not exported"

# A shiny picture that is read from a file of the disk, as the users open it, is written in the export.
clear()
bpy.ops.gen6.template(body="biped")
armature = bpy.context.active_object
bpy.ops.mesh.primitive_cube_add(size=0.2, location=(0, 0, 0.45))
mesh = bpy.context.active_object
mesh.modifiers.new("Armature", "ARMATURE").object = armature
mesh.parent = armature
mesh.vertex_groups.new(name="Waist").add(list(range(len(mesh.data.vertices))), 1.0, "REPLACE")
picture = bpy.data.images.new("made", 8, 8)
picture.filepath_raw, picture.file_format = os.path.join(folder, "from_disk.png"), "PNG"
picture.save()
material = bpy.data.materials.new("body")
material.use_nodes = True
mesh.data.materials.append(material)
material.gen6_shiny_image = bpy.data.images.load(os.path.join(folder, "from_disk.png"))
target = os.path.join(folder, "addon_shiny.glb")
bpy.ops.gen6.export(filepath=target)
data = open(target, "rb").read()
document = json.loads(data[20:20 + int.from_bytes(data[12:16], "little")])
assert "gen6_shiny" in document["materials"][0].get("extras", {}), document["materials"]

# A file of Studio (or of another tool) goes through the check.
if len(arguments) > 1:
    clear()
    bpy.ops.import_scene.gltf(filepath=arguments[1])
    meshes = [o for o in bpy.context.scene.objects if o.type == "MESH" and o.find_armature()]
    for issue in rules.check(meshes[0].find_armature(), meshes, bpy.data.actions):
        print("ISSUE", issue[0], issue[1])

    # With the shiny colors and the preview of the shading: one picture of each is written in the folder.
    clear()
    scene = bpy.context.scene
    assert bpy.ops.gen6.import_studio(filepath=arguments[1]) == {"FINISHED"}
    meshes = [o for o in scene.objects if o.type == "MESH" and o.find_armature()]
    materials = [m for o in meshes for m in o.data.materials if "gen6_shiny_picture" in m]
    assert materials, "no material has a shiny picture"
    armature = meshes[0].find_armature()
    armature.animation_data_clear()
    for bone in armature.pose.bones:
        bone.matrix_basis.identity()
    bpy.ops.gen6.preview()
    assert any(o.get("gen6_outline") for o in scene.objects)
    for obj in scene.objects:
        obj.hide_render = obj not in meshes and obj != armature and not obj.get("gen6_outline")
    bpy.context.view_layer.update()
    corners = [o.matrix_world @ Vector(c) for o in meshes for c in o.bound_box]
    low, high = (Vector([f(c[k] for c in corners) for k in range(3)]) for f in (min, max))
    center, size = (low + high) / 2, max(high - low)
    camera = bpy.data.objects.new("camera", bpy.data.cameras.new("camera"))
    scene.collection.objects.link(camera)
    camera.data.type, camera.data.ortho_scale = "ORTHO", size * 1.1
    way = Vector((0.45, -1.0, 0.2)).normalized()
    camera.location = center + way * size * 4
    camera.rotation_euler = way.to_track_quat("Z", "Y").to_euler()
    camera.data.clip_end = size * 20
    scene.camera = camera
    scene.render.engine = "BLENDER_EEVEE" if bpy.app.version >= (5, 0, 0) else "BLENDER_EEVEE_NEXT"
    scene.render.resolution_x = scene.render.resolution_y = 500
    scene.render.film_transparent = True
    scene.gen6_toon = True
    assert scene.view_settings.view_transform == "Standard" and any("gen6_surface" in m for m in materials)
    for name, shiny in (("normal", False), ("shiny", True)):
        scene.gen6_shiny = shiny
        scene.render.filepath = os.path.join(folder, name + ".png")
        bpy.ops.render.render(write_still=True)
    # The export is written with the materials of the file, and the preview comes back.
    written = os.path.join(folder, "addon_studio.glb")
    bpy.ops.gen6.export(filepath=written, animations_only=True)
    assert scene.gen6_toon and scene.gen6_shiny
    data = open(written, "rb").read()
    document = json.loads(data[20:20 + int.from_bytes(data[12:16], "little")])
    assert all("baseColorTexture" in m["pbrMetallicRoughness"] for m in document["materials"])
    # The shiny pictures stay in the file, beside the normal ones.
    assert any("gen6_shiny" in m.get("extras", {}) for m in document["materials"])
    scene.gen6_toon = False
    assert not any("gen6_surface" in m for m in materials)

print("ADDON TESTS OK")
