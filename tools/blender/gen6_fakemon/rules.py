# Copyright (C) 2026  David Darras
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.
#
# This program is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
# GNU General Public License for more details.
#
# You should have received a copy of the GNU General Public License
# along with this program.  If not, see <https://www.gnu.org/licenses/>.

"""The rules of a model: what is checked, what is fixed, and the names that Studio expects."""

# The limits. The triangle and material counts come from the habits of the games; they are warnings.
MOST_TRIANGLES = 7000
MOST_MATERIALS = 8
MOST_BONES_FOR_A_POINT = 4
LARGEST_SIDE = 256
OUTLINE = "Gen6 outline"

# The same lists as module/modelport/src/animate.rs (a test compares them).
BATTLE_MOTIONS = ['Idle A', 'Idle B', 'Idle C', 'Entrance 1: jump out', 'Entrance 1: falling loop', 'Entrance 1: landing', 'Entrance 2', 'Mega Evolution pose', 'Physical attack 1', 'Physical attack 2', 'Physical attack 3', 'Physical attack 4', 'Special attack 1', 'Special attack 2', 'Special attack 3', 'Special attack 4', 'Damage', 'Faint']
AMIE_MOTIONS = ['Idle', 'React', 'Turn A', 'Turn B', 'Doze off: start', 'Doze off: loop', 'Doze off: wake up', 'Sleep: loop', 'Sleep: wake up', 'Dislike', 'Confused', 'Happy A', 'Happy B', 'Happy C', 'Habit A', 'Habit B', 'Habit C', 'Habit D', 'Lonely', 'Want to play A', 'Want to play B', 'Angry', 'Bite: start', 'Bite: loop', 'Bite: end', 'Touch']

IK_ENDS = ("LHand", "RHand", "LFoot", "RFoot")


def motion_names(file):
    if file == "BATTLE":
        return ["Battle · " + name for name in BATTLE_MOTIONS]
    return ["Pokémon-Amie · " + name for name in AMIE_MOTIONS]


def default_length(name):
    """The last frame of a new motion (30 frames each second)."""
    return 60 if "Idle" in name or "loop" in name else 45


# Metres, the Pokémon looks toward -Y (the front of Blender), Z is up.
_TRUNK = [("Origin", None, (0, 0, 0)), ("Waist", "Origin", (0, 0, 0.40)), ("Spine1", "Waist", (0, 0, 0.48)),
          ("Spine2", "Spine1", (0, 0, 0.56)), ("Neck", "Spine2", (0, 0, 0.66)), ("Head", "Neck", (0, 0, 0.72)), ("Hips", "Waist", (0, 0, 0.38))]
_ARMS = [("Shoulder", "Spine2", (0.05, 0, 0.62)), ("ArmA", "Shoulder", (0.12, 0, 0.62)), ("ForeArm", "ArmA", (0.22, 0.01, 0.54)), ("Hand", "ForeArm", (0.30, 0, 0.46))]
_LEGS = [("Thigh", "Hips", (0.09, 0, 0.36)), ("Leg", "Thigh", (0.10, -0.02, 0.20)), ("Foot", "Leg", (0.10, 0, 0.05)), ("Toe", "Foot", (0.10, -0.07, 0.01))]
_WINGS = [("Shoulder", "Spine2", (0.05, 0, 0.62)), ("ArmA", "Shoulder", (0.14, 0, 0.64)), ("ForeArm", "ArmA", (0.30, 0.02, 0.62)), ("Hand", "ForeArm", (0.46, 0.04, 0.58))]
_FRONT = [("Shoulder", "Spine2", (0.08, -0.14, 0.40)), ("ArmA", "Shoulder", (0.10, -0.16, 0.30)), ("ForeArm", "ArmA", (0.10, -0.14, 0.17)), ("Hand", "ForeArm", (0.10, -0.17, 0.02))]
_FOUR_TRUNK = [("Origin", None, (0, 0, 0)), ("Waist", "Origin", (0, 0.02, 0.40)), ("Spine1", "Waist", (0, -0.05, 0.42)),
               ("Spine2", "Spine1", (0, -0.14, 0.44)), ("Neck", "Spine2", (0, -0.20, 0.52)), ("Head", "Neck", (0, -0.26, 0.60)), ("Hips", "Waist", (0, 0.14, 0.38))]
_BACK = [("Thigh", "Hips", (0.09, 0.16, 0.34)), ("Leg", "Thigh", (0.10, 0.11, 0.20)), ("Foot", "Leg", (0.10, 0.19, 0.08)), ("Toe", "Foot", (0.10, 0.14, 0.01))]
_TAIL = [("Tail1", "Hips", (0, 0.10, 0.36)), ("Tail2", "Tail1", (0, 0.19, 0.36)), ("Tail3", "Tail2", (0, 0.28, 0.38))]


def _paired(parts):
    names = {n for n, _, _ in parts}
    out = []
    for side, sign in (("L", 1), ("R", -1)):
        out += [(side + n, side + p if p in names else p, (sign * x, y, z)) for n, p, (x, y, z) in parts]
    return out


TEMPLATES = {
    "biped": _TRUNK + _TAIL + _paired(_ARMS) + _paired(_LEGS),
    "quadruped": _FOUR_TRUNK + [(n, p, (x, y + 0.08, z)) for n, p, (x, y, z) in _TAIL] + _paired(_FRONT) + _paired(_BACK),
    "bird": _TRUNK + _TAIL + _paired(_WINGS) + _paired(_LEGS),
    "serpent": [("Origin", None, (0, 0, 0)), ("Waist", "Origin", (0, 0, 0.08)), ("Hips", "Waist", (0, 0.06, 0.07))]
    + [(f"Spine{i}", "Waist" if i == 1 else f"Spine{i - 1}", (0, -0.02 * i, 0.08 + 0.10 * i)) for i in range(1, 6)]
    + [("Neck", "Spine5", (0, -0.13, 0.68)), ("Head", "Neck", (0, -0.17, 0.74))]
    + [(f"Tail{i}", "Hips" if i == 1 else f"Tail{i - 1}", (0, 0.06 + 0.11 * i, 0.06)) for i in range(1, 6)],
}


def pictures(meshes):
    found = []
    for obj in meshes:
        for material in obj.data.materials:
            if material and material.use_nodes:
                for node in material.node_tree.nodes:
                    if node.type == "TEX_IMAGE" and node.image and node.image not in found:
                        found.append(node.image)
    return found


def fitting_side(size):
    """The power of 2 for a side of a picture: the nearest below, between 8 and the largest side."""
    side = 8
    while side * 2 <= min(size, LARGEST_SIDE):
        side *= 2
    return side


def _weights(obj, armature):
    """For each point, the weights of the groups that are bones."""
    bones = {g.index for g in obj.vertex_groups if g.name in armature.data.bones}
    return [[(g.group, g.weight) for g in v.groups if g.group in bones and g.weight > 0] for v in obj.data.vertices]


def bad_vertices(obj, armature, kind):
    if armature is None:
        return set()
    if kind == "many":
        return {i for i, w in enumerate(_weights(obj, armature)) if len(w) > MOST_BONES_FOR_A_POINT}
    if kind == "none":
        return {i for i, w in enumerate(_weights(obj, armature)) if not w}
    return set()


def fix_weights(obj, armature):
    """4 bones at most, a total of 1; a point without weight takes the nearest bone. Gives the number of points that changed."""
    mesh_to_armature = armature.matrix_world.inverted() @ obj.matrix_world
    changed = 0
    for index, weights in enumerate(_weights(obj, armature)):
        total = sum(w for _, w in weights)
        if weights and len(weights) <= MOST_BONES_FOR_A_POINT and abs(total - 1.0) < 1e-4:
            continue
        if not weights:
            point = mesh_to_armature @ obj.data.vertices[index].co

            def distance(bone):
                a, b = bone.head_local, bone.tail_local
                t = max(0.0, min(1.0, (point - a).dot(b - a) / max((b - a).length_squared, 1e-12)))
                return (point - a.lerp(b, t)).length

            nearest = min((b for b in armature.data.bones if b.name != "Origin"), key=distance)
            group = obj.vertex_groups.get(nearest.name) or obj.vertex_groups.new(name=nearest.name)
            group.add([index], 1.0, "REPLACE")
        else:
            kept = sorted(weights, key=lambda w: -w[1])[:MOST_BONES_FOR_A_POINT]
            total = sum(w for _, w in kept)
            keep = {g for g, _ in kept}
            for group, _ in weights:
                if group not in keep:
                    obj.vertex_groups[group].remove([index])
            for group, weight in kept:
                obj.vertex_groups[group].add([index], weight / total, "REPLACE")
        changed += 1
    return changed


def check(armature, meshes, actions):
    """The problems as (level, message, object, kind). An error stops the export."""
    out = []

    def error(message, obj="", kind=""):
        out.append(("ERROR", message, obj, kind))

    def warning(message, obj="", kind=""):
        out.append(("WARNING", message, obj, kind))

    if armature is None:
        error("There is no skeleton.")
    else:
        origin = armature.data.bones.get("Origin")
        if origin is None:
            error("A bone named Origin is needed.", armature.name)
        elif origin.head_local.length > 1e-4:
            error("The bone Origin must be at the center of the world.", armature.name)
        if any(abs(s - 1) > 1e-4 for s in armature.scale) or any(abs(a) > 1e-4 for a in armature.rotation_euler) or armature.location.length > 1e-4:
            error("Apply the position, rotation and size of the skeleton (Ctrl+A).", armature.name)
        lower = [b.name.lower() for b in armature.data.bones]
        if len(lower) != len(set(lower)):
            error("Two bones have the same name.", armature.name)
        if len(lower) > 255:
            error(f"{len(lower)} bones: the most is 255.", armature.name)
    if not meshes:
        error("There is no mesh on the skeleton.")
    triangles = 0
    materials = set()
    for obj in meshes:
        mesh = obj.data
        triangles += sum(len(p.vertices) - 2 for p in mesh.polygons)
        if any(len(p.vertices) > 4 for p in mesh.polygons):
            warning(f"{obj.name}: faces with 5 sides or more.", obj.name)
        if not mesh.uv_layers:
            error(f"{obj.name}: no texture coordinates (UV).", obj.name)
        used = {m.name for m in mesh.materials if m and m.name != OUTLINE}
        if not used:
            error(f"{obj.name}: no material.", obj.name)
        materials |= used
        if armature is not None:
            many, none = len(bad_vertices(obj, armature, "many")), len(bad_vertices(obj, armature, "none"))
            if many:
                error(f"{obj.name}: {many} point(s) on more than 4 bones (Studio would cut them).", obj.name, "many")
            if none:
                error(f"{obj.name}: {none} point(s) without weight.", obj.name, "none")
    if triangles > MOST_TRIANGLES:
        warning(f"{triangles} triangles: the models of the game have about {MOST_TRIANGLES} at most.")
    if len(materials) > MOST_MATERIALS:
        warning(f"{len(materials)} materials: keep {MOST_MATERIALS} at most.")
    for image in pictures(meshes):
        if any(fitting_side(s) != s for s in image.size):
            warning(f"Picture {image.name}: {image.size[0]}x{image.size[1]}, use powers of 2 up to {LARGEST_SIDE}.")
    names = set(motion_names("BATTLE") + motion_names("AMIE"))
    for action in actions:
        if action.name not in names and " · control motion " not in action.name:
            warning(f"Motion {action.name}: Studio does not know this name.")
    if "Battle · Idle A" not in actions:
        warning("No motion Battle · Idle A: the model would not move while it waits.")
    return out
