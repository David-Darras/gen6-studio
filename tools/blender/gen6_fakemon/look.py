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

"""The look of a model that Studio exported: its shiny pictures and a preview of the shading of the game."""

import json
import os
import tempfile

import bpy

# The start of the name of the nodes of the preview: they are removed by it.
NODES = "gen6 toon"
# The pictures that Studio keeps in a file for the preview, by their name in the materials.
KEPT = ("gen6_lit", "gen6_shade", "gen6_shiny", "gen6_shiny_lit", "gen6_shiny_shade")
# The direction that the game reads the shadow from, in the view of Blender (x right, y up, z away): from high above.
GAME_VIEW = (0.11, 0.92, -0.37)


def _picture_of(path, index):
    """The picture number `index` of a .glb file, loaded and packed in the Blender file."""
    with open(path, "rb") as file:
        data = file.read()
    length = int.from_bytes(data[12:16], "little")
    document = json.loads(data[20:20 + length])
    image = document["images"][index]
    view = document["bufferViews"][image["bufferView"]]
    start = 20 + length + 8 + view.get("byteOffset", 0)
    handle, name = tempfile.mkstemp(suffix=".png")
    try:
        with os.fdopen(handle, "wb") as file:
            file.write(data[start:start + view["byteLength"]])
        loaded = bpy.data.images.load(name)
        loaded.pack()
    finally:
        os.remove(name)
    loaded.name = image["name"]
    return loaded


def _color_node(material):
    """The node of the picture that gives the color of a material."""
    if not material.use_nodes:
        return None
    nodes = [n for n in material.node_tree.nodes if n.type == "TEX_IMAGE" and n.image and not n.name.startswith(NODES)]
    return next((n for n in nodes if any(link.to_node.type != "NORMAL_MAP" for link in n.outputs["Color"].links)), None)


def import_studio(path):
    """Imports a file of Studio and keeps the pictures of the preview. Gives the number of materials with a shiny one."""
    before = set(bpy.data.materials)
    bpy.ops.import_scene.gltf(filepath=path)
    pictures, count = {}, 0
    for material in set(bpy.data.materials) - before:
        node = _color_node(material)
        if node is None:
            continue
        material["gen6_normal_picture"] = node.image.name
        for key in KEPT:
            index = material.get(key)
            if index is None:
                continue
            if index not in pictures:
                pictures[index] = _picture_of(path, int(index))
            material[key + "_picture"] = pictures[index].name
        count += "gen6_shiny_picture" in material
    return count


def show_shiny(materials, shiny):
    for material in materials:
        node = _color_node(material)
        if node is None:
            continue
        for target, normal, other in ((node, "gen6_normal_picture", "gen6_shiny_picture"),
                                      (material.node_tree.nodes.get(f"{NODES} lit"), "gen6_lit_picture", "gen6_shiny_lit_picture"),
                                      (material.node_tree.nodes.get(f"{NODES} shade"), "gen6_shade_picture", "gen6_shiny_shade_picture")):
            name = material.get(other if shiny else normal)
            if target is not None and name in bpy.data.images:
                target.image = bpy.data.images[name]


def remove_toon(material):
    if "gen6_surface" not in material:
        return
    tree = material.node_tree
    out = next(n for n in tree.nodes if n.type == "OUTPUT_MATERIAL" and n.is_active_output)
    node, socket = material["gen6_surface"]
    tree.links.new(tree.nodes[node].outputs[socket], out.inputs["Surface"])
    for added in [n for n in tree.nodes if n.name.startswith(NODES)]:
        tree.nodes.remove(added)
    del material["gen6_surface"]


def add_toon(material, shiny):
    """Shows a material as the game shades a body: the picture in the light, and the picture in the shadow where the surface
    turns away from the direction that the game reads. Only for a material that Studio gave these pictures."""
    picture = _color_node(material)
    if picture is None or "gen6_lit_picture" not in material or "gen6_surface" in material:
        return
    tree = material.node_tree
    out = next(n for n in tree.nodes if n.type == "OUTPUT_MATERIAL" and n.is_active_output)
    if not out.inputs["Surface"].links:
        return
    link = out.inputs["Surface"].links[0]
    material["gen6_surface"] = [link.from_node.name, link.from_socket.name]
    alpha = next((n.inputs["Alpha"].links[0].from_socket for n in tree.nodes if n.type == "BSDF_PRINCIPLED" and n.inputs["Alpha"].links), None)

    def node(kind, name):
        count = sum(n.name.startswith(NODES) for n in tree.nodes)
        made = tree.nodes.new(kind)
        made.name = made.label = f"{NODES} {name}"
        made.location = (out.location.x + 300, out.location.y - 150 * count)
        return made

    # The two pictures, read at the same places as the picture of the color.
    pair = {}
    for name in ("lit", "shade"):
        made = node("ShaderNodeTexImage", name)
        made.image = bpy.data.images[material[f"gen6_{name}_picture"]]
        made.extension, made.interpolation = picture.extension, picture.interpolation
        if picture.inputs["Vector"].links:
            tree.links.new(picture.inputs["Vector"].links[0].from_socket, made.inputs["Vector"])
        pair[name] = made
    start, softness = material["gen6_shadow"]
    geometry = node("ShaderNodeNewGeometry", "geometry")
    # The normal map draws a part of the shadows: the preview reads it when the material has one.
    relief = next((n for n in tree.nodes if n.type == "NORMAL_MAP"), None)
    seen = node("ShaderNodeVectorTransform", "seen")
    seen.vector_type, seen.convert_from, seen.convert_to = "NORMAL", "WORLD", "CAMERA"
    tree.links.new((relief or geometry).outputs["Normal"], seen.inputs["Vector"])
    facing = node("ShaderNodeVectorMath", "facing")
    facing.operation = "DOT_PRODUCT"
    tree.links.new(seen.outputs["Vector"], facing.inputs[0])
    facing.inputs[1].default_value = GAME_VIEW
    light = node("ShaderNodeMapRange", "light")
    light.inputs["From Min"].default_value = start
    light.inputs["From Max"].default_value = start + max(softness, 1 / 128)
    tree.links.new(facing.outputs["Value"], light.inputs["Value"])
    mix_color = node("ShaderNodeMix", "color")
    mix_color.data_type = "RGBA"
    colors = [s for s in mix_color.inputs if s.type == "RGBA"]
    tree.links.new(pair["shade"].outputs["Color"], colors[0])
    tree.links.new(pair["lit"].outputs["Color"], colors[1])
    tree.links.new(light.outputs["Result"], mix_color.inputs["Factor"])
    shown = node("ShaderNodeEmission", "emission")
    tree.links.new(next(s for s in mix_color.outputs if s.type == "RGBA"), shown.inputs["Color"])
    result = shown.outputs[0]
    if alpha is not None:
        clear = node("ShaderNodeBsdfTransparent", "clear")
        mix = node("ShaderNodeMixShader", "mix")
        tree.links.new(alpha, mix.inputs[0])
        tree.links.new(clear.outputs[0], mix.inputs[1])
        tree.links.new(result, mix.inputs[2])
        result = mix.outputs[0]
    tree.links.new(result, out.inputs["Surface"])
    show_shiny([material], shiny)
