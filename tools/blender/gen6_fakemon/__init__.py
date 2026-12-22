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

"""A Blender add-on that helps to make a Pokémon model for Gen6 Studio: checks, fixes, skeletons, motions and export."""

bl_info = {
    "name": "Gen6 Fakemon",
    "author": "Gen6 Studio",
    "version": (1, 0, 0),
    "blender": (4, 4, 0),
    "location": "3D View > Sidebar > Gen6",
    "description": "Checks, fixes, builds and exports a model for Gen6 Studio.",
    "category": "Import-Export",
}

import math

import bmesh
import bpy
from mathutils import Vector

from . import rules


def armature_of(context):
    """The skeleton to work on: the active one, else the only one of the scene."""
    obj = context.active_object
    if obj and obj.type == "ARMATURE":
        return obj
    if obj and obj.type == "MESH" and obj.find_armature():
        return obj.find_armature()
    return next((o for o in context.scene.objects if o.type == "ARMATURE"), None)


def meshes_of(context):
    armature = armature_of(context)
    return [o for o in context.scene.objects if o.type == "MESH" and (armature is None or o.find_armature() == armature)]


class Gen6Issue(bpy.types.PropertyGroup):
    level: bpy.props.StringProperty()
    message: bpy.props.StringProperty()
    object_name: bpy.props.StringProperty()
    kind: bpy.props.StringProperty()


class GEN6_OT_check(bpy.types.Operator):
    bl_idname = "gen6.check"
    bl_label = "Check the model"
    bl_description = "Looks for what Studio or the game would refuse or cut"

    def execute(self, context):
        found = context.scene.gen6_issues
        found.clear()
        for level, message, name, kind in rules.check(armature_of(context), meshes_of(context), bpy.data.actions):
            issue = found.add()
            issue.level, issue.message, issue.object_name, issue.kind = level, message, name, kind
        context.scene.gen6_checked = True
        errors = sum(1 for i in found if i.level == "ERROR")
        self.report({"INFO"}, f"{errors} error(s), {len(found) - errors} warning(s)")
        return {"FINISHED"}


class GEN6_OT_show(bpy.types.Operator):
    bl_idname = "gen6.show"
    bl_label = "Show"
    bl_description = "Selects the object and the points of this problem"

    object_name: bpy.props.StringProperty()
    kind: bpy.props.StringProperty()

    def execute(self, context):
        obj = context.scene.objects.get(self.object_name)
        if obj is None:
            return {"CANCELLED"}
        if context.object and context.object.mode != "OBJECT":
            bpy.ops.object.mode_set(mode="OBJECT")
        bpy.ops.object.select_all(action="DESELECT")
        obj.select_set(True)
        context.view_layer.objects.active = obj
        if obj.type == "MESH":
            armature = obj.find_armature()
            chosen = rules.bad_vertices(obj, armature, self.kind)
            if chosen:
                mesh = obj.data
                mesh.polygons.foreach_set("select", [False] * len(mesh.polygons))
                mesh.edges.foreach_set("select", [False] * len(mesh.edges))
                for v in mesh.vertices:
                    v.select = v.index in chosen
                bpy.ops.object.mode_set(mode="EDIT")
                bpy.ops.mesh.select_mode(type="VERT")
        return {"FINISHED"}


class GEN6_OT_fix_weights(bpy.types.Operator):
    bl_idname = "gen6.fix_weights"
    bl_label = "Fix the weights"
    bl_description = "4 bones at most for each point, a total of 1, points without weight take the nearest bone"
    bl_options = {"REGISTER", "UNDO"}

    def execute(self, context):
        armature = armature_of(context)
        if armature is None:
            self.report({"ERROR"}, "There is no skeleton.")
            return {"CANCELLED"}
        count = sum(rules.fix_weights(mesh, armature) for mesh in meshes_of(context))
        self.report({"INFO"}, f"{count} point(s) changed")
        return {"FINISHED"}


class GEN6_OT_fix_mesh(bpy.types.Operator):
    bl_idname = "gen6.fix_mesh"
    bl_label = "Fix the faces"
    bl_description = "Triangles only, no point or edge without a face"
    bl_options = {"REGISTER", "UNDO"}

    def execute(self, context):
        if context.object and context.object.mode != "OBJECT":
            bpy.ops.object.mode_set(mode="OBJECT")
        for obj in meshes_of(context):
            mesh = bmesh.new()
            mesh.from_mesh(obj.data)
            bmesh.ops.triangulate(mesh, faces=mesh.faces[:])
            bmesh.ops.delete(mesh, geom=[v for v in mesh.verts if not v.link_faces], context="VERTS")
            mesh.to_mesh(obj.data)
            mesh.free()
        return {"FINISHED"}


class GEN6_OT_fix_pictures(bpy.types.Operator):
    bl_idname = "gen6.fix_pictures"
    bl_label = "Resize the pictures"
    bl_description = "Sides in powers of 2, at most 256 pixels. The files on the disk do not change"
    bl_options = {"REGISTER", "UNDO"}

    def execute(self, context):
        count = 0
        for image in rules.pictures(meshes_of(context)):
            width, height = (rules.fitting_side(s) for s in image.size)
            if (width, height) != tuple(image.size):
                image.scale(width, height)
                image.pack()
                count += 1
        self.report({"INFO"}, f"{count} picture(s) resized")
        return {"FINISHED"}


class GEN6_OT_template(bpy.types.Operator):
    bl_idname = "gen6.template"
    bl_label = "New skeleton"
    bl_description = "A simple skeleton with the names that the game looks for, in metres"
    bl_options = {"REGISTER", "UNDO"}

    body: bpy.props.EnumProperty(name="Body", items=[(k, k.title(), "") for k in rules.TEMPLATES])

    def execute(self, context):
        if context.object and context.object.mode != "OBJECT":
            bpy.ops.object.mode_set(mode="OBJECT")
        data = bpy.data.armatures.new("Armature")
        armature = bpy.data.objects.new("Armature", data)
        context.collection.objects.link(armature)
        bpy.ops.object.select_all(action="DESELECT")
        armature.select_set(True)
        context.view_layer.objects.active = armature
        bpy.ops.object.mode_set(mode="EDIT")
        for name, parent, head in rules.TEMPLATES[self.body]:
            bone = data.edit_bones.new(name)
            bone.head = head
            bone.tail = Vector(head) + Vector((0, 0, 0.04))
            if parent:
                bone.parent = data.edit_bones[parent]
        bpy.ops.object.mode_set(mode="OBJECT")
        return {"FINISHED"}


class GEN6_OT_keep_skeleton(bpy.types.Operator):
    bl_idname = "gen6.keep_skeleton"
    bl_label = "Keep only the skeleton"
    bl_description = "Removes the meshes of an imported Pokémon: its skeleton and its motions start your model"
    bl_options = {"REGISTER", "UNDO"}

    def invoke(self, context, event):
        return context.window_manager.invoke_confirm(self, event)

    def execute(self, context):
        for obj in meshes_of(context):
            bpy.data.objects.remove(obj)
        return {"FINISHED"}


class GEN6_OT_ik(bpy.types.Operator):
    bl_idname = "gen6.ik"
    bl_label = "Add leg and arm controls"
    bl_description = "A target for each hand and foot: move it and the limb follows. The targets are not exported"
    bl_options = {"REGISTER", "UNDO"}

    def execute(self, context):
        armature = armature_of(context)
        if armature is None:
            self.report({"ERROR"}, "There is no skeleton.")
            return {"CANCELLED"}
        count = 0
        for name in rules.IK_ENDS:
            bone = armature.pose.bones.get(name)
            if bone is None or bone.parent is None or any(c.type == "IK" for c in bone.parent.constraints):
                continue
            target = bpy.data.objects.new(f"IK {name}", None)
            target.empty_display_type = "CUBE"
            target.empty_display_size = max(armature.dimensions) * 0.02 or 0.02
            context.collection.objects.link(target)
            target.location = armature.matrix_world @ bone.head
            constraint = bone.parent.constraints.new("IK")
            constraint.target = target
            constraint.chain_count = 2
            count += 1
        self.report({"INFO"}, f"{count} control(s) added")
        return {"FINISHED"}


class GEN6_OT_motion(bpy.types.Operator):
    bl_idname = "gen6.motion"
    bl_label = "Motion"
    bl_description = "Creates the motion with the name that Studio expects, or shows it"
    bl_options = {"REGISTER", "UNDO"}

    name: bpy.props.StringProperty()

    def execute(self, context):
        armature = armature_of(context)
        if armature is None:
            self.report({"ERROR"}, "There is no skeleton.")
            return {"CANCELLED"}
        data = armature.animation_data or armature.animation_data_create()
        action = bpy.data.actions.get(self.name)
        new = action is None
        if new:
            action = bpy.data.actions.new(self.name)
            action.use_fake_user = True
        data.action = action
        if new:
            # A first key at both ends holds the whole body still: the user adds poses between them.
            last = rules.default_length(self.name)
            for bone in armature.pose.bones:
                bone.rotation_mode = "QUATERNION"
                bone.location, bone.rotation_quaternion = (0, 0, 0), (1, 0, 0, 0)
                for frame in (0, last):
                    bone.keyframe_insert("location", frame=frame)
                    bone.keyframe_insert("rotation_quaternion", frame=frame)
        elif action.slots and hasattr(data, "action_slot"):
            data.action_slot = action.slots[0]
        context.scene.render.fps = 30
        context.scene.frame_start, context.scene.frame_end = int(action.frame_range[0]), int(action.frame_range[1])
        context.scene.frame_set(context.scene.frame_start)
        return {"FINISHED"}


class GEN6_OT_preview(bpy.types.Operator):
    bl_idname = "gen6.preview"
    bl_label = "Outline"
    bl_description = "Shows or hides a black outline, close to the look of the game. It is not exported"
    bl_options = {"REGISTER", "UNDO"}

    def execute(self, context):
        material = bpy.data.materials.get(rules.OUTLINE) or bpy.data.materials.new(rules.OUTLINE)
        material.use_nodes = True
        material.use_backface_culling = True
        nodes = material.node_tree.nodes
        nodes.clear()
        out, black = nodes.new("ShaderNodeOutputMaterial"), nodes.new("ShaderNodeEmission")
        black.inputs["Color"].default_value = (0, 0, 0, 1)
        material.node_tree.links.new(black.outputs[0], out.inputs[0])
        meshes = meshes_of(context)
        show = not any(rules.OUTLINE in o.modifiers for o in meshes)
        for obj in meshes:
            if not show:
                if modifier := obj.modifiers.get(rules.OUTLINE):
                    obj.modifiers.remove(modifier)
                continue
            if material.name not in obj.data.materials:
                obj.data.materials.append(material)
            modifier = obj.modifiers.new(rules.OUTLINE, "SOLIDIFY")
            modifier.thickness = max(obj.dimensions) * 0.006
            modifier.offset = 1
            modifier.use_flip_normals = True
            modifier.material_offset = len(obj.data.materials)
        return {"FINISHED"}


class GEN6_OT_export(bpy.types.Operator):
    bl_idname = "gen6.export"
    bl_label = "Export for Studio"
    bl_description = "Checks the model, then writes the file for the button Import of Studio"

    filepath: bpy.props.StringProperty(subtype="FILE_PATH")
    filter_glob: bpy.props.StringProperty(default="*.glb", options={"HIDDEN"})
    animations_only: bpy.props.BoolProperty(name="For Import animations", description="Only the skeleton and the motions matter", default=False)

    def invoke(self, context, event):
        self.filepath = self.filepath or "model.glb"
        context.window_manager.fileselect_add(self)
        return {"RUNNING_MODAL"}

    def execute(self, context):
        armature, meshes = armature_of(context), meshes_of(context)
        errors = [i for i in rules.check(armature, meshes, bpy.data.actions) if i[0] == "ERROR"]
        if errors and not self.animations_only:
            bpy.ops.gen6.check()
            self.report({"ERROR"}, f"{len(errors)} error(s): see the list of the panel Gen6.")
            return {"CANCELLED"}
        outlines = [(o, m.show_viewport) for o in meshes for m in o.modifiers if m.name == rules.OUTLINE]
        for obj, _ in outlines:
            obj.modifiers.remove(obj.modifiers[rules.OUTLINE])
            index = obj.data.materials.find(rules.OUTLINE)
            if index >= 0:
                obj.data.materials.pop(index=index)
        # Only the skeleton and its meshes: the targets of the controls stay in Blender.
        if context.object and context.object.mode != "OBJECT":
            bpy.ops.object.mode_set(mode="OBJECT")
        bpy.ops.object.select_all(action="DESELECT")
        for obj in [armature, *meshes]:
            if obj is not None:
                obj.select_set(True)
        bpy.ops.export_scene.gltf(use_selection=True, filepath=bpy.path.ensure_ext(self.filepath, ".glb"), export_format="GLB", export_animations=True, export_animation_mode="ACTIONS", export_skins=True, export_apply=False)
        self.report({"INFO"}, "Written. In Studio: Import (or Import animations).")
        return {"FINISHED"}


class GEN6_PT_panel(bpy.types.Panel):
    bl_label = "Gen6 Fakemon"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "Gen6"

    def draw(self, context):
        layout, scene = self.layout, context.scene
        box = layout.box()
        box.label(text="1. Skeleton")
        box.operator_menu_enum("gen6.template", "body")
        box.label(text="Better: import a Pokémon exported by Studio,")
        box.label(text="then:")
        box.operator("gen6.keep_skeleton")
        box.operator("gen6.ik")

        box = layout.box()
        box.label(text="2. Check")
        box.operator("gen6.check")
        if scene.gen6_checked and not scene.gen6_issues:
            box.label(text="No problem found.", icon="CHECKMARK")
        for issue in scene.gen6_issues:
            row = box.row()
            row.label(text=issue.message, icon="CANCEL" if issue.level == "ERROR" else "ERROR")
            if issue.object_name:
                button = row.operator("gen6.show", text="", icon="RESTRICT_SELECT_OFF")
                button.object_name, button.kind = issue.object_name, issue.kind
        column = box.column(align=True)
        column.operator("gen6.fix_weights")
        column.operator("gen6.fix_mesh")
        column.operator("gen6.fix_pictures")

        box = layout.box()
        box.label(text="3. Motions")
        box.prop(scene, "gen6_file", expand=True)
        column = box.column(align=True)
        for name in rules.motion_names(scene.gen6_file):
            column.operator("gen6.motion", text=name.split(" · ", 1)[1], icon="CHECKMARK" if name in bpy.data.actions else "ADD").name = name

        box = layout.box()
        box.label(text="4. Look and export")
        box.operator("gen6.preview")
        box.operator("gen6.export")


CLASSES = (Gen6Issue, GEN6_OT_check, GEN6_OT_show, GEN6_OT_fix_weights, GEN6_OT_fix_mesh, GEN6_OT_fix_pictures, GEN6_OT_template,
           GEN6_OT_keep_skeleton, GEN6_OT_ik, GEN6_OT_motion, GEN6_OT_preview, GEN6_OT_export, GEN6_PT_panel)


def register():
    for cls in CLASSES:
        bpy.utils.register_class(cls)
    bpy.types.Scene.gen6_issues = bpy.props.CollectionProperty(type=Gen6Issue)
    bpy.types.Scene.gen6_checked = bpy.props.BoolProperty()
    bpy.types.Scene.gen6_file = bpy.props.EnumProperty(name="File", items=[("BATTLE", "Battle", ""), ("AMIE", "Pokémon-Amie", "")])


def unregister():
    del bpy.types.Scene.gen6_issues, bpy.types.Scene.gen6_checked, bpy.types.Scene.gen6_file
    for cls in reversed(CLASSES):
        bpy.utils.unregister_class(cls)
