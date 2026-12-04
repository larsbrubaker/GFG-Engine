# Bakes a scripted piece's full detail onto its game mesh, for the bake scripts that build both
# from code (gear_breastplate.py first): the game mesh is unwrapped and given three textures baked
# from the detail, a base colour (sRGB), a tangent-space normal map, and one occlusion /
# roughness / metal texture in glTF's packing (red the joints' shadow, green roughness, blue
# metal), wired into its material so the glb carries `occlusionTexture` and
# `metallicRoughnessTexture`; `export` writes the glb with tangents, so the normal map is read on
# the frame it was baked in. The occlusion stays out of the colour (the renderer's job to apply);
# until the renderer reads the occlusion texture such a piece draws a little flat.
#
# The detail's materials say their metal by `metal(material, value)` (a custom property the metal
# pass reads), so the detail's own shading can be any node graph. A detail that reads its metal
# from a texture (a generated model's, bake_meshy.py) is baked with `textured_metal=True`: the
# metal pass then emits whatever drives each material's Metallic input, and the metal texture
# keeps its in-between values rather than being rounded to bare and metal; left False (the
# default), every bake is what it was. Opt-in: the walls' recipe bake
# (pipeline/bake_recipe.py) and the other scripts' export (bake_common.export) are untouched, so no
# other asset's bytes change. Cycles on the CPU with a fixed seed: the same scene bakes the same
# pixels on one machine (path tracing is not promised bit-equal across machines).
#
# A game mesh is baked part by part: each material slot of the game mesh is one part, baked only
# from its own group of detail (`bake_onto`), so no texel's rays reach the back of a neighbouring
# part's detail and point its normal into the surface.
#
# `loop_tube` is the round tube along a closed path that a rolled rim is (one continuous run with
# no ends, so no two caps ever stack inside each other where a rim turns a corner), and
# `rounded_loop` evens a closed path out and rounds its corners wider than such a tube, so the
# tube's inner wall never folds through itself; `resampled_loop` takes a game mesh's coarser path
# from that rounded one, so the two tubes turn their corners together. `ringed` lays a surface
# through rings that are not level ellipses (a fitted helm's shell, a strip along a face): it is
# bake_common's own ring builder, given a public name here rather than in bake_common.py because
# every baked mesh's origin record hashes bake_common.py, and a new name there would mark them all
# stale for no change in their bytes.

import math

import bmesh
import bpy
import numpy
from mathutils import Matrix

import bake_common as bc

METAL_KEY = "xrpg_metal"


def metal(material, value):
    """Marks `material` as `value` metal (0 or 1) for the metal pass."""
    material[METAL_KEY] = float(value)
    return material


def resampled_loop(points, spacing):
    """The closed path through `points` (Vectors, the last joining the first) resampled evenly
    along its length, every `spacing` or a little less."""
    count = len(points)
    lengths = [(points[(k + 1) % count] - points[k]).length for k in range(count)]
    total = sum(lengths)
    rings = max(3, math.ceil(total / spacing))
    step = total / rings
    even, k, walked = [], 0, 0.0
    for i in range(rings):
        at = i * step
        while walked + lengths[k] < at:
            walked += lengths[k]
            k += 1
        even.append(points[k].lerp(points[(k + 1) % count], (at - walked) / lengths[k]))
    return even


def rounded_loop(points, spacing, window, passes=2):
    """The closed path through `points` resampled every `spacing` or a little less, then each
    point moved to the mean of the points within `window` of it along the path, `passes` times:
    straight runs keep their place, and each corner turns through an arc about as wide as
    `window`. Sample it finely and take a coarser path from it with `resampled_loop`, so the
    coarse path's corners lie on the fine one's."""
    even = resampled_loop(points, spacing)
    rings = len(even)
    reach = max(1, round(window * rings / sum((even[(k + 1) % rings] - even[k]).length
                                              for k in range(rings))))
    for _ in range(passes):
        even = [sum((even[(i + j) % rings] for j in range(-reach, reach + 1)), even[i] * 0.0)
                / (2 * reach + 1) for i in range(rings)]
    return even


def ringed(name, rings, segments, mat, smooth=True, caps=(False, False)):
    """The surface through `rings` (each a list of `segments` points, first to last), quads
    between them, u once round and v along, and a cap on the first and last ring as `caps` says:
    bake_common's `ringed`, with no caps unless asked."""
    return bc.ringed(name, rings, segments, mat, smooth, caps)


def loop_tube(name, path, radius, segments, mat):
    """A round tube along the closed `path` (Vectors, the last joining the first), smooth shaded,
    with no ends. Each ring is square to the path and turned from the ring before by the least
    turn that keeps it square (a frame carried along the path, so it never flips where the path
    turns a corner), and the twist that carrying leaves between the last ring and the first is
    shared out evenly round the loop, so the tube closes on itself without a kink."""
    count = len(path)
    axes = [(path[(k + 1) % count] - path[k - 1]).normalized() for k in range(count)]
    across = axes[0].orthogonal().normalized()
    frames = []
    for axis in axes:
        across = (across - axis * across.dot(axis)).normalized()
        frames.append(across)
    carried = (frames[-1] - axes[0] * frames[-1].dot(axes[0])).normalized()
    twist = math.atan2(axes[0].dot(frames[0].cross(carried)), frames[0].dot(carried))
    bm = bmesh.new()
    rings = []
    for k, (point, axis, side) in enumerate(zip(path, axes, frames)):
        side = Matrix.Rotation(-twist * k / count, 3, axis) @ side
        up = axis.cross(side).normalized()
        rings.append([bm.verts.new(point + (side * math.cos(a) + up * math.sin(a)) * radius)
                      for a in (2.0 * math.pi * i / segments for i in range(segments))])
    for k in range(count):
        r0, r1 = rings[k], rings[(k + 1) % count]
        for i in range(segments):
            j = (i + 1) % segments
            bm.faces.new((r0[i], r0[j], r1[j], r1[i]))
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    for poly in mesh.polygons:
        poly.use_smooth = True
    mesh.materials.append(mat)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def _only(active, also=()):
    for obj in bpy.context.scene.objects:
        obj.select_set(obj is active or obj in also)
    bpy.context.view_layer.objects.active = active


def unwrap(obj, margin=0.004):
    """Triangles (so the tangents the bake uses are the ones exported) and one set of texture
    coordinates giving every face its own place; returns the surface area."""
    work = bmesh.new()
    work.from_mesh(obj.data)
    bmesh.ops.triangulate(work, faces=work.faces[:], quad_method="BEAUTY", ngon_method="BEAUTY")
    work.to_mesh(obj.data)
    work.free()
    while obj.data.uv_layers:
        obj.data.uv_layers.remove(obj.data.uv_layers[0])
    obj.data.uv_layers.new(name="UVMap")
    _only(obj)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=math.radians(60.0), island_margin=margin,
                             area_weight=0.0, correct_aspect=True, scale_to_bounds=False)
    bpy.ops.object.mode_set(mode="OBJECT")
    return sum(p.area for p in obj.data.polygons)


def _image(name, side, space):
    image = bpy.data.images.new(name, side, side, alpha=True)
    image.colorspace_settings.name = space
    return image


def _pixels(image):
    values = numpy.empty(len(image.pixels), dtype=numpy.float32)
    image.pixels.foreach_get(values)
    return values.reshape(-1, 4)


def _opaque(name, side, space, pixels):
    image = bpy.data.images.new(name, side, side, alpha=False)
    image.colorspace_settings.name = space
    image.pixels.foreach_set(pixels.ravel())
    image.file_format = "PNG"
    image.pack()
    return image


def _bake(material, image, kind, samples, **settings):
    nodes = material.node_tree.nodes
    node = nodes.new("ShaderNodeTexImage")
    node.image = image
    for other in nodes:
        other.select = False
    node.select = True
    nodes.active = node
    bpy.context.scene.cycles.samples = samples
    bpy.ops.object.bake(type=kind, **settings)
    nodes.remove(node)


def _without_metal(details):
    """Sets every detail material's metal to 0 for the colour pass (a metal's diffuse colour is
    black, so baking it as metal would bake no colour), returning how to undo it."""
    kept = []
    for obj in details:
        for mat in obj.data.materials:
            bsdf = next(n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
            shiny = bsdf.inputs["Metallic"]
            links = [(link.from_socket, link.to_socket) for link in mat.node_tree.links
                     if link.to_socket == shiny]
            kept.append((shiny, shiny.default_value, mat, links))
            for link in [l for l in mat.node_tree.links if l.to_socket == shiny]:
                mat.node_tree.links.remove(link)
            shiny.default_value = 0.0
    return kept


def _metal_as_emission(details, textured=False):
    """Points every detail material's emission at its metal value, returning how to undo it.
    With `textured`, a material whose Metallic input is linked emits what drives it."""
    kept = []
    for obj in details:
        for mat in obj.data.materials:
            bsdf = next(n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
            colour, strength = bsdf.inputs["Emission Color"], bsdf.inputs["Emission Strength"]
            links = [(link.from_socket, link.to_socket) for link in mat.node_tree.links
                     if link.to_socket in (colour, strength)]
            kept.append((mat, tuple(colour.default_value), strength.default_value, links))
            for link in [l for l in mat.node_tree.links if l.to_socket in (colour, strength)]:
                mat.node_tree.links.remove(link)
            value = float(mat.get(METAL_KEY, 0.0))
            colour.default_value = (value, value, value, 1.0)
            strength.default_value = 1.0
            driven = [l.from_socket for l in mat.node_tree.links
                      if l.to_socket == bsdf.inputs["Metallic"]]
            if textured and driven:
                mat.node_tree.links.new(driven[0], colour)
    return kept


def _restore(kept):
    for mat, colour, strength, links in kept:
        bsdf = next(n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
        # A textured metal pass linked the emission; that link goes before the old ones return.
        for link in [l for l in mat.node_tree.links
                     if l.to_socket in (bsdf.inputs["Emission Color"],
                                        bsdf.inputs["Emission Strength"])]:
            mat.node_tree.links.remove(link)
        bsdf.inputs["Emission Color"].default_value = colour
        bsdf.inputs["Emission Strength"].default_value = strength
        for a, b in links:
            mat.node_tree.links.new(a, b)


def _occlusion_output(nodes):
    """The node group the glTF exporter reads a material's occlusion from."""
    group = bpy.data.node_groups.get("glTF Material Output")
    if group is None:
        group = bpy.data.node_groups.new("glTF Material Output", "ShaderNodeTree")
        group.interface.new_socket("Occlusion", in_out="INPUT", socket_type="NodeSocketFloat")
    node = nodes.new("ShaderNodeGroup")
    node.node_tree = group
    return node


PASSES = (("colour", "sRGB"), ("normal", "Non-Color"), ("rough", "Non-Color"),
          ("metal", "Non-Color"), ("occlusion", "Non-Color"))
# Texels past each face's edge that take the nearest face's value, so the texture's smaller
# levels, which the game draws from far away, never blend a face with the empty space beside it.
MARGIN = 16


def _split(game, count):
    """`game` cut into one object per material slot, in slot order."""
    names = [mat.name for mat in game.data.materials]
    before = set(bpy.data.objects)
    _only(game)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.mesh.separate(type="MATERIAL")
    bpy.ops.object.mode_set(mode="OBJECT")
    pieces = [game] + [o for o in bpy.data.objects if o not in before]
    by_slot = {}
    for piece in pieces:
        # A piece may keep only its own material, so it is known by that material's name.
        slots = {names.index(piece.data.materials[p.material_index].name)
                 for p in piece.data.polygons}
        if len(slots) != 1:
            raise ValueError(f"the game mesh piece {piece.name!r} holds slots {sorted(slots)}")
        by_slot[slots.pop()] = piece
    if sorted(by_slot) != list(range(count)):
        raise ValueError(f"the game mesh has faces in slots {sorted(by_slot)}, not one piece for "
                         f"each of the {count} detail groups")
    return [by_slot[k] for k in range(count)]


def _grown(pixels, used, side, steps):
    """`pixels` with the texels next to the used ones given their used neighbours' mean, `steps`
    times over, and the grown mask."""
    image = pixels.reshape(side, side, 4).copy()
    mask = used.reshape(side, side).copy()
    for _ in range(steps):
        total = numpy.zeros_like(image)
        count = numpy.zeros((side, side), dtype=numpy.float32)
        for shift in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            near = numpy.roll(mask, shift, axis=(0, 1))
            total += numpy.roll(image, shift, axis=(0, 1)) * near[..., None]
            count += near
        new = (~mask) & (count > 0)
        image[new] = total[new] / count[new][:, None]
        mask |= new
    return image.reshape(-1, 4), mask.reshape(-1)


def bake_onto(game, groups, side, cage=0.012, reach=0.04, occlusion_samples=32,
              textured_metal=False):
    """Bakes the full-detail objects of `groups` (a list of lists, left in the scene) onto `game`
    (already unwrapped) at `side` square, giving `game` one material carrying the three textures.
    Group k is baked only onto the faces of `game`'s material slot k: a texel's rays then meet
    only its own part's detail, never the back of a neighbouring part (a strap's underside would
    otherwise take the plate it lies on, facing the wrong way). Returns the share of the texture
    the faces use; fails naming the slot whose faces baked nothing. `textured_metal` bakes the
    metal from whatever drives each detail material's Metallic input, unrounded."""
    name = game.name
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.seed = 0
    scene.cycles.use_denoising = False
    settings = scene.render.bake
    settings.use_selected_to_active = True
    settings.cage_extrusion = cage
    settings.max_ray_distance = reach
    settings.margin = 0
    settings.use_clear = True

    pieces = _split(game, len(groups))
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    for piece in pieces:
        piece.data.materials.clear()
        piece.data.materials.append(material)
        piece.data.polygons.foreach_set("material_index", [0] * len(piece.data.polygons))
    details = [obj for group in groups for obj in group]
    merged = {key: numpy.zeros((side * side, 4), dtype=numpy.float32) for key, _ in PASSES}
    used = numpy.zeros(side * side, dtype=bool)
    for k, (piece, group) in enumerate(zip(pieces, groups)):
        _only(piece, also=group)
        baked = {key: _image(f"{name}_{key}_bake", side, space) for key, space in PASSES}
        plain = _without_metal(details)
        _bake(material, baked["colour"], "DIFFUSE", 4, pass_filter={"COLOR"})
        for shiny, value, mat, links in plain:
            shiny.default_value = value
            for a, b in links:
                mat.node_tree.links.new(a, b)
        _bake(material, baked["normal"], "NORMAL", 4, normal_space="TANGENT")
        _bake(material, baked["rough"], "ROUGHNESS", 4)
        kept = _metal_as_emission(details, textured_metal)
        _bake(material, baked["metal"], "EMIT", 1)
        _restore(kept)
        _bake(material, baked["occlusion"], "AO", occlusion_samples)
        mine = _pixels(baked["colour"])[:, 3] > 0.5
        if not mine.any():
            raise ValueError(f"the game mesh's slot {k} ({piece.name!r}) baked no texel: its "
                             "faces have no room in the unwrap or its detail is out of reach")
        for key, image in baked.items():
            merged[key][mine] = _pixels(image)[mine]
            bpy.data.images.remove(image)
        used |= mine

    grown = {key: _grown(pixels, used, side, MARGIN)[0] for key, pixels in merged.items()}
    filled = _grown(merged["colour"], used, side, MARGIN)[1]
    tint, bend = grown["colour"], grown["normal"]
    rough, shiny, shade = grown["rough"], grown["metal"], grown["occlusion"]
    # The part no face uses gets a neutral value, so it never bleeds into an edge in the small
    # mip levels the game draws from far away.
    tint[~filled, :3] = tint[used, :3].mean(axis=0)
    bend[~filled, :3] = (0.5, 0.5, 1.0)
    lean = bend[:, :3] * 2.0 - 1.0
    lean /= numpy.maximum(numpy.linalg.norm(lean, axis=1, keepdims=True), 1e-6)
    bend[:, :3] = lean * 0.5 + 0.5
    orm = numpy.ones_like(tint)
    orm[:, 0] = numpy.where(filled, shade[:, 0], 1.0)
    orm[:, 1] = numpy.where(filled, rough[:, 0], rough[used, 0].mean())
    metal = shiny[:, 0] if textured_metal else numpy.round(shiny[:, 0])
    orm[:, 2] = numpy.where(filled, metal, 0.0)
    tint[:, 3] = 1.0
    bend[:, 3] = 1.0

    _only(pieces[0], also=pieces)
    bpy.ops.object.join()
    game = bpy.context.view_layer.objects.active
    # The pieces' meshes the join emptied are let go, so the joined mesh takes the game mesh's
    # own name back.
    for mesh in [m for m in bpy.data.meshes if m.users == 0]:
        bpy.data.meshes.remove(mesh)
    game.name = game.data.name = name
    nodes, links = material.node_tree.nodes, material.node_tree.links
    bsdf = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
    colour = nodes.new("ShaderNodeTexImage")
    colour.image = _opaque(f"{name}_colour", side, "sRGB", tint)
    links.new(colour.outputs["Color"], bsdf.inputs["Base Color"])
    normal = nodes.new("ShaderNodeTexImage")
    normal.image = _opaque(f"{name}_normal", side, "Non-Color", bend)
    bump = nodes.new("ShaderNodeNormalMap")
    links.new(normal.outputs["Color"], bump.inputs["Color"])
    links.new(bump.outputs["Normal"], bsdf.inputs["Normal"])
    packed = nodes.new("ShaderNodeTexImage")
    packed.image = _opaque(f"{name}_orm", side, "Non-Color", orm)
    split = nodes.new("ShaderNodeSeparateColor")
    links.new(packed.outputs["Color"], split.inputs["Color"])
    links.new(split.outputs["Green"], bsdf.inputs["Roughness"])
    links.new(split.outputs["Blue"], bsdf.inputs["Metallic"])
    links.new(split.outputs["Red"], _occlusion_output(nodes).inputs["Occlusion"])
    return game, float(used.mean())


def export(out, objects):
    """Writes `objects` as a static glb with their tangents (no skin, no animation)."""
    _only(objects[0], also=objects)
    bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", use_selection=True,
                              export_yup=True, export_apply=True, export_tangents=True,
                              export_vertex_color="NONE", export_image_format="AUTO",
                              export_animations=False, export_skins=False, export_morph=False)
