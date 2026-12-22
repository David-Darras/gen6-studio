"""Run with: blender --background --factory-startup --python tools/blender/test_gen6_fakemon.py -- <folder> [exported.glb]"""

import json
import os
import re
import sys

import bpy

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

# A file of Studio (or of another tool) goes through the check.
if len(arguments) > 1:
    clear()
    bpy.ops.import_scene.gltf(filepath=arguments[1])
    meshes = [o for o in bpy.context.scene.objects if o.type == "MESH" and o.find_armature()]
    for issue in rules.check(meshes[0].find_armature(), meshes, bpy.data.actions):
        print("ISSUE", issue[0], issue[1])

print("ADDON TESTS OK")
