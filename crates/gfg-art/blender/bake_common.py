# What the bake scripts share (the props: torch_post.py, tree_cypress.py, barrel.py, boat_ferry.py;
# the figures: arborkin_rootwarden.py, plague_doctor.py, lazaretto_guard.py,
# quarantined_traveler.py): reading `--out` after Blender's `--`, a factory-empty scene, textures
# painted pixel by pixel from a seeded generator, materials, lathed, lofted, tubed and boxed parts
# and surfaces through any rings of points (`ringed`) built with bmesh, the glb export, and the
# figures' body parts (legs, arms, head) on one skeleton of heights, so every character stands
# the same way between its feet. The export is static (no skin, no animation) unless the script
# asks for a rig (`run(name, build, rig=True)`), which writes the armature, weights and actions
# bake_rig.py builds (rig_test_figure.py).
#
# Every script builds its asset from code alone, so a rebake from the same file gives the same
# bytes: no texture is fetched, every random number comes from a `random.Random(seed)`, and the
# parts are built in a fixed order. The conventions are the game's (crates/xrpg-render/src/
# model.rs): Blender's Z up, metres, the origin on the ground at the footprint's centre, front
# toward +Y. Models draw their own texture untinted, so the colours painted here are final.
#
# A hinged part (a door's leaf) is the one thing a bake keeps as its own object: `hinged_part`
# turns the objects that move together into one object named `part:<name>`, its origin on the
# hinge and its local Z along the hinge line, so the glb holds it as a node the game finds by
# that name (the contract is in `hinged_part`'s docstring); everything else stays the static
# body.

import math
import os
import random
import re
import sys

import bmesh
import bpy
from mathutils import Matrix, Vector


def out_path(default_name):
    """The `--out <path>` given after Blender's `--`, else assets/meshes/<default_name>."""
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    if "--out" in argv:
        return os.path.abspath(argv[argv.index("--out") + 1])
    here = os.path.dirname(os.path.abspath(__file__))
    return os.path.normpath(os.path.join(here, "..", "..", "assets", "meshes", default_name))


def clear_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def painted_image(name, size, paint):
    """A `size` square image whose pixel (x, y) is `paint(x, y)` -> (r, g, b), rows from the bottom
    as Blender stores them, packed into the file so the glb carries it."""
    pixels = []
    for y in range(size):
        for x in range(size):
            r, g, b = paint(x, y)
            pixels.extend((min(1.0, max(0.0, c)) for c in (r, g, b)))
            pixels.append(1.0)
    image = bpy.data.images.new(name, size, size, alpha=False)
    image.pixels = pixels
    image.file_format = "PNG"
    image.pack()
    return image


def material(name, color=(1.0, 1.0, 1.0), image=None, roughness=0.9, emission=None,
             emission_strength=1.0):
    """A material with `image` as its base colour (else the flat `color`), and, given `emission`,
    an emissive colour the game adds after lighting so the part glows at night, times
    `emission_strength`: above 1 the exporter writes it as KHR_materials_emissive_strength and
    the part gives off light past white, which the game's finish spreads as a glow (a flame)."""
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    if image is not None:
        texture = mat.node_tree.nodes.new("ShaderNodeTexImage")
        texture.image = image
        mat.node_tree.links.new(texture.outputs["Color"], bsdf.inputs["Base Color"])
    else:
        bsdf.inputs["Base Color"].default_value = (*color, 1.0)
    bsdf.inputs["Roughness"].default_value = roughness
    if emission is not None:
        bsdf.inputs["Emission Color"].default_value = (*emission, 1.0)
        bsdf.inputs["Emission Strength"].default_value = emission_strength
    return mat


def new_object(name, mesh):
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def lathe(name, profile, segments, mat, smooth=True, cap_bottom=False, cap_top=False,
          jitter=0.0, seed=0, v_repeat=1.0, u_repeat=1.0, centre=(0.0, 0.0)):
    """A surface of revolution about Z through `centre`: `profile` is [(radius, z)] from bottom to
    top. Texture u runs once round (times `u_repeat`), v up the profile (times `v_repeat`).
    `jitter` moves each ring's points in and out by up to that fraction, seeded, for a ragged
    crown; the seam column copies its partner so the surface stays closed."""
    rng = random.Random(seed)
    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.new("UVMap")
    rings = []
    total = 0.0
    lengths = [0.0]
    for (r0, z0), (r1, z1) in zip(profile, profile[1:]):
        total += math.hypot(r1 - r0, z1 - z0)
        lengths.append(total)
    for (radius, z) in profile:
        offsets = [1.0 + rng.uniform(-jitter, jitter) for _ in range(segments)]
        ring = []
        for i in range(segments + 1):
            a = 2.0 * math.pi * i / segments
            k = offsets[i % segments]
            ring.append(bm.verts.new((centre[0] + radius * k * math.cos(a),
                                      centre[1] + radius * k * math.sin(a), z)))
        rings.append(ring)
    for j in range(len(rings) - 1):
        for i in range(segments):
            quad = (rings[j][i], rings[j][i + 1], rings[j + 1][i + 1], rings[j + 1][i])
            face = bm.faces.new(quad)
            face.material_index = 0
            for loop, (di, dj) in zip(face.loops, ((0, 0), (1, 0), (1, 1), (0, 1))):
                u = (i + di) / segments * u_repeat
                v = lengths[j + dj] / max(total, 1e-6) * v_repeat
                loop[uv_layer].uv = (u, v)
    for cap, ring in ((cap_bottom, rings[0]), (cap_top, rings[-1])):
        if cap:
            loop_verts = ring[:segments]
            if ring is not rings[-1]:
                loop_verts = list(reversed(loop_verts))
            face = bm.faces.new(loop_verts)
            for loop in face.loops:
                x, y = loop.vert.co.x - centre[0], loop.vert.co.y - centre[1]
                loop[uv_layer].uv = (0.5 + x, 0.5 + y)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-6)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    for poly in mesh.polygons:
        poly.use_smooth = smooth
    mesh.materials.append(mat)
    return new_object(name, mesh)


def box(name, size, at, mat, turn_z=0.0):
    """A box `size` (x, y, z) whose base centre is `at`, turned `turn_z` radians about Z, with each
    face carrying the whole texture."""
    bm = bmesh.new()
    # The cube writes its coordinates into the mesh's first layer, which must exist first.
    bm.loops.layers.uv.new("UVMap")
    bmesh.ops.create_cube(bm, size=1.0, calc_uvs=True)
    bmesh.ops.scale(bm, vec=size, verts=bm.verts)
    bmesh.ops.rotate(bm, verts=bm.verts, cent=(0, 0, 0),
                     matrix=Matrix.Rotation(turn_z, 3, "Z"))
    bmesh.ops.translate(bm, vec=(at[0], at[1], at[2] + size[2] / 2.0), verts=bm.verts)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    mesh.materials.append(mat)
    return new_object(name, mesh)


def ringed(name, rings, segments, mat, smooth=True, caps=(True, True)):
    """The mesh through `rings` (each a list of `segments` points, bottom to top), quads between
    them, u once round and v up, the seam column doubled for its texture coordinates and then
    merged, and a fan cap on the first and last ring when `caps` says so. A ring whose points
    all stand on one spot closes the surface to a point there (a blade's tip, a guard's end).
    `loft` and `tube` lay their rings with it; a script with its own sections (a blade's)
    calls it directly."""
    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.new("UVMap")
    verts = []
    for ring in rings:
        row = [bm.verts.new(p) for p in ring]
        row.append(bm.verts.new(ring[0]))
        verts.append(row)
    count = len(verts) - 1
    for j in range(count):
        for i in range(segments):
            quad = (verts[j][i], verts[j][i + 1], verts[j + 1][i + 1], verts[j + 1][i])
            face = bm.faces.new(quad)
            for loop, (di, dj) in zip(face.loops, ((0, 0), (1, 0), (1, 1), (0, 1))):
                loop[uv_layer].uv = ((i + di) / segments, (j + dj) / max(count, 1))
    for cap, row, flip in ((caps[0], verts[0], True), (caps[1], verts[-1], False)):
        if cap:
            loop_verts = row[:segments]
            if flip:
                loop_verts = list(reversed(loop_verts))
            face = bm.faces.new(loop_verts)
            for loop in face.loops:
                loop[uv_layer].uv = (0.5 + loop.vert.co.x, 0.5 + loop.vert.co.y)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-6)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    for poly in mesh.polygons:
        poly.use_smooth = smooth
    mesh.materials.append(mat)
    return new_object(name, mesh)


def loft(name, sections, segments, mat, smooth=True, caps=(True, True)):
    """A body through level elliptical `sections` [(x, y, z, rx, ry)], bottom to top: a coat, a
    torso, a hat's crown. A section of no size closes the body to a point."""
    rings = []
    for (x, y, z, rx, ry) in sections:
        ring = []
        for i in range(segments):
            a = 2.0 * math.pi * i / segments
            ring.append((x + rx * math.cos(a), y + ry * math.sin(a), z))
        rings.append(ring)
    return ringed(name, rings, segments, mat, smooth, caps)


def tube(name, path, segments, mat, smooth=True, caps=(True, True)):
    """A round limb along `path` [(x, y, z, radius)], each section square to the path: an arm, a
    spear's shaft, a bow, a beak (a radius of 0 is a point)."""
    points = [Vector(p[:3]) for p in path]
    rings = []
    for k, (point, step) in enumerate(zip(points, path)):
        ahead = points[min(k + 1, len(points) - 1)] - points[max(k - 1, 0)]
        axis = ahead.normalized()
        side = Vector((0.0, 0.0, 1.0)) if abs(axis.z) < 0.9 else Vector((1.0, 0.0, 0.0))
        u = axis.cross(side).normalized()
        v = axis.cross(u).normalized()
        ring = []
        for i in range(segments):
            a = 2.0 * math.pi * i / segments
            p = point + (u * math.cos(a) + v * math.sin(a)) * step[3]
            ring.append((p.x, p.y, p.z))
        rings.append(ring)
    return ringed(name, rings, segments, mat, smooth, caps)


def ellipsoid(name, centre, radii, mat, segments=10, bands=7):
    """A ball stretched to `radii` about `centre`: a head, a bundle, a lens."""
    sections = []
    for k in range(bands + 1):
        phi = math.pi * k / bands
        sections.append((centre[0], centre[1], centre[2] - radii[2] * math.cos(phi),
                         radii[0] * math.sin(phi), radii[1] * math.sin(phi)))
    return loft(name, sections, segments, mat, caps=(False, False))


def cloth(name, color, seed, size=128, folds=5.0, fold_depth=0.10, quilt=0, cross=None):
    """A cloth's texture: `color` with fine seeded weave noise, soft vertical folds, given `quilt`
    that many dark seams across it (a gambeson's stitching), and given `cross` (a colour) a cross
    on the front and the back of a loft (u 0.25 faces +Y, u 0.75 faces -Y) at chest height."""
    rng = random.Random(seed)

    def paint(x, y):
        k = 1.0 + rng.uniform(-0.05, 0.05)
        k += fold_depth * math.sin(2.0 * math.pi * folds * x / size + 0.6 * math.sin(y * 0.07))
        if quilt and (y * quilt) % size < 3:
            k *= 0.55
        u, v = x / size, y / size
        if cross is not None:
            upright = min(abs(u - 0.25), abs(u - 0.75)) < 0.035 and 0.30 < v < 0.95
            arm = min(abs(u - 0.25), abs(u - 0.75)) < 0.11 and 0.66 < v < 0.76
            if upright or arm:
                return tuple(c * (k * 0.25 + 0.75) for c in cross)
        return tuple(c * k for c in color)

    return painted_image(name, size, paint)


# The figures' skeleton, in metres: stylised for a camera 25 to 45 m off, with broad shoulders,
# a head about 1.2 times life size, and legs set apart so each one shows.
HIP = 0.80
SHOULDER = 1.36
SHOULDER_X = 0.26
HEAD = 1.57
HEAD_RADIUS = 0.125


def legs(mat, boot_mat, spread=0.11, radius=0.08, boot_top=0.34):
    """Two legs from the hips to the ground, each in a broad boot that turns a little toward +Y."""
    for side, name in ((-1.0, "leg_left"), (1.0, "leg_right")):
        x = side * spread
        loft(name, [(x, 0.0, boot_top - 0.02, radius * 0.85, radius * 0.85),
                    (x, 0.0, 0.5, radius * 0.9, radius * 0.9),
                    (x, 0.0, HIP, radius * 1.2, radius * 1.15)], 8, mat)
        loft(name + "_boot", [(x, 0.03, 0.0, radius * 1.1, radius * 1.6),
                              (x, 0.03, 0.08, radius * 1.1, radius * 1.55),
                              (x, 0.0, boot_top, radius * 1.05, radius * 1.05)], 8, boot_mat)


def arm(name, side, sleeve_mat, hand_mat, hand, elbow=None, radius=0.07):
    """An arm from the `side` (-1 left, +1 right) shoulder to `hand` (x, y, z), through `elbow`
    when given, ending in a hand."""
    shoulder = (side * SHOULDER_X, 0.0, SHOULDER - 0.05)
    if elbow is None:
        elbow = tuple((a + b) / 2.0 for a, b in zip(shoulder, hand))
    tube(name, [(*shoulder, radius * 1.15), (*elbow, radius), (*hand, radius * 0.85)], 8,
         sleeve_mat)
    ellipsoid(name + "_hand", hand, (0.055, 0.055, 0.065), hand_mat, segments=6, bands=4)


def head(mat, radius=HEAD_RADIUS, z=HEAD):
    """The head, a little longer than it is wide, over a neck."""
    tube("neck", [(0.0, 0.0, SHOULDER - 0.03, 0.06), (0.0, 0.0, z - 0.07, 0.055)], 8, mat)
    return ellipsoid("head", (0.0, 0.015, z), (radius * 0.9, radius, radius * 1.12), mat)


# What a hinged part's object (and so its glb node) is named: this, then the part's name.
PART_PREFIX = "part:"
# A part's name, the game's loader's rule: lowercase ASCII letters, digits, `_` and `-`, in
# one or more segments joined by single dots ("front", "front.left", "gate_2-a").
PART_NAME = re.compile(r"[a-z0-9_-]+(\.[a-z0-9_-]+)*")
PART_NAME_RULE = ("lowercase letters, digits, '_' and '-', in segments joined by single dots, "
                  "as in 'front' or 'front.left'")


def check_part_name(name, taken=()):
    """Refuses, saying why, a part name the game's loader would refuse (`PART_NAME`), or one
    already a part of this bake (an object named `part:<name>`, or one of `taken`, the names a
    builder has promised but not built yet). This is the early, friendlier refusal, made where
    the part is laid; the authority is the rule in crates/xrpg-core/src/mesh_parts.rs, which
    the game's model loader and `xrpg-art blender`'s check of the glb it wrote both apply."""
    if not isinstance(name, str) or name == "":
        raise ValueError(f"a hinged part needs a name: {PART_NAME_RULE}")
    if not PART_NAME.fullmatch(name):
        bad = "".join(sorted({c for c in name if not re.fullmatch(r"[a-z0-9_.-]", c)}))
        why = f"holds {bad!r}" if bad else "has an empty segment between its dots"
        raise ValueError(f"the part name {name!r} {why}: a part's name is {PART_NAME_RULE}")
    if name in taken or bpy.data.objects.get(PART_PREFIX + name) is not None:
        raise ValueError(f"the bake has two parts named {name!r}: each part's name is used once")


def _three_numbers(name, what, values):
    """`values` as three finite floats, else refused naming the part and what they were for."""
    try:
        numbers = tuple(float(v) for v in values)
    except (TypeError, ValueError):
        numbers = ()
    if len(numbers) != 3 or not all(math.isfinite(v) for v in numbers):
        raise ValueError(f"the part {name!r} has a {what} {tuple(values)}: it is three finite "
                         "numbers, in metres in the game's axes")
    return numbers


def hinge_frame(hinge, axis, name="?"):
    """The matrix whose origin is `hinge` and whose Z runs along `axis` (any length but none):
    a vertical axis keeps the frame unturned, any other turns Z onto it the shortest way. A
    point or line that is not three finite numbers, or a line of no length, is refused naming
    the part `name`."""
    point = Vector(_three_numbers(name, "hinge point", hinge))
    line = Vector(_three_numbers(name, "hinge line", axis))
    if line.length < 1e-9:
        raise ValueError(f"the part {name!r} has a hinge line {tuple(axis)} with no direction")
    line.normalize()
    up = Vector((0.0, 0.0, 1.0))
    turn = Matrix.Identity(4) if line == up else up.rotation_difference(line).to_matrix().to_4x4()
    return Matrix.Translation(point) @ turn


def _subtree(name, objects):
    """`objects` and every object under them, each once, parents before children in the order
    given (children by name): what the part takes. Refuses an object given twice, an object
    already a part (given or under one given), and anything but meshes and the empties that
    group them."""
    seen = set()
    for obj in objects:
        if obj.name in seen:
            raise ValueError(f"the part {name!r} is given {obj.name!r} twice")
        seen.add(obj.name)
    taken = []
    names = set()
    pending = list(objects)
    while pending:
        obj = pending.pop(0)
        if obj.name in names:
            continue
        names.add(obj.name)
        if obj.name.startswith(PART_PREFIX):
            holder = f" under {obj.parent.name!r}" if obj.parent is not None else ""
            raise ValueError(f"the part {name!r} would take {obj.name!r}, but "
                             f"{obj.name!r}{holder} is already a part: parts do not nest, so "
                             "unparent it and give it its own hinge")
        if obj.type not in ("MESH", "EMPTY"):
            raise ValueError(f"the part {name!r} would take {obj.name!r}, a "
                             f"{obj.type.lower()}: a part is made of meshes (and empties that "
                             "group them)")
        taken.append(obj)
        pending.extend(sorted(obj.children, key=lambda child: child.name))
    return taken


def hinged_part(name, objects, hinge, axis=(0.0, 0.0, 1.0)):
    """Makes `objects` (meshes, or empties grouping them, built where the part stands closed: a
    leaf, its ironwork) and everything parented under them one hinged part, returning its
    object. Children go with what they hang from, as the artist parented them: a knob
    parented to the leaf is part of the leaf, where it stood. The contract the game's loader
    reads:

    - one object, so one glb node, named `part:<name>` (`check_part_name` refuses a bad or a
      repeated name), with one mesh holding one primitive per material: a leaf of wood and iron
      is one node with two primitives (the mesh's own name is not read by anything);
    - the node's origin is `hinge` and its local Z (glTF's local +Y once the exporter turns
      Blender's Z-up axes to glTF's Y-up, as read back from an exported file) points along
      `axis`, up for a door's vertical hinge, which leaves the node unturned (no glb rotation);
      a positive swing is right-handed about that axis, and which way a leaf opens is the
      catalog's, not the bake's;
    - the node carries translation and rotation only, never a scale (so its hinge line has
      length one, as the loader requires) nor a mirror;
    - the mesh is expressed in that frame, each object's modifiers and transform applied, so
      the node's transform puts every vertex back exactly where it was built: the closed pose
      is where the artist made it;
    - the node sits at the scene's top level, beside the body's objects, with no children.

    The objects taken are removed. Refused, saying why, as the part is made: a bad or repeated
    name, an object given twice, an object (given or under one) already a part or not a mesh or
    an empty, a hinge point or line that is not three finite numbers or a line of no length,
    and a part with no faces."""
    check_part_name(name)
    if not objects:
        raise ValueError(f"the part {name!r} has no faces: it is given no objects")
    frame = hinge_frame(hinge, axis, name)
    taken = _subtree(name, objects)
    inverse = frame.inverted()
    depsgraph = bpy.context.evaluated_depsgraph_get()
    pieces = []
    for obj in taken:
        if obj.type != "MESH":
            continue
        # The mesh as drawn: modifiers applied, the object's own materials in its slots.
        mesh = bpy.data.meshes.new_from_object(obj.evaluated_get(depsgraph),
                                               preserve_all_data_layers=True,
                                               depsgraph=depsgraph)
        slots = [slot.material for slot in obj.material_slots]
        mesh.materials.clear()
        for mat in slots:
            mesh.materials.append(mat)
        into_frame = inverse @ obj.matrix_world
        mesh.transform(into_frame)
        if into_frame.determinant() < 0.0:
            # A mirroring transform turns the faces inside out; wind them back.
            mesh.flip_normals()
        pieces.append(new_object(f"{PART_PREFIX}{name}.piece{len(pieces)}", mesh))
    # Every mesh is read in the world before anything is removed, so no removal can move a
    # piece not yet read; children go first, so none is left unparented in the body.
    for obj in reversed(taken):
        old = obj.data
        bpy.data.objects.remove(obj)
        if old is not None and old.users == 0:
            bpy.data.meshes.remove(old)
    if not pieces:
        raise ValueError(f"the part {name!r} has no faces: it is given no meshes")
    if len(pieces) > 1:
        with bpy.context.temp_override(active_object=pieces[0], object=pieces[0],
                                       selected_objects=pieces,
                                       selected_editable_objects=pieces):
            bpy.ops.object.join()
    part = pieces[0]
    wanted = PART_PREFIX + name
    part.name = wanted
    part.data.name = wanted
    if part.name != wanted:
        raise ValueError(f"Blender named the part {part.name!r}, not {wanted!r}: shorten its name")
    if len(part.data.polygons) == 0:
        raise ValueError(f"the part {name!r} has no faces: a part is something drawn")
    part.matrix_world = frame
    return part


def export(out, rig=False, attributes=False):
    """Writes the scene to `out` as a glb. A static bake (the props and figures that stand) writes
    meshes, materials, textures and hinged parts, and no skin or animation. A `rig` bake (a figure
    built with bake_rig.py) also writes its armature as a skin, each vertex's four strongest bone
    weights, and every action bound to the armature as its own animation, named as the action:
    the joints' rest pose is the bind pose, and each action is sampled every frame as LINEAR keys
    starting at 0 s, since the game plays only step and linear keys and a sample every frame
    keeps the motion the curves made; every key is kept, so an action's length is exactly its
    frames over the scene's fps. `attributes` also writes each mesh attribute whose name starts
    with `_` (a body's `_REGION`, body_regions.py), off for every other bake."""
    os.makedirs(os.path.dirname(out), exist_ok=True)
    if not rig:
        bpy.ops.export_scene.gltf(
            filepath=out,
            export_format="GLB",
            export_yup=True,
            export_apply=True,
            export_image_format="AUTO",
            export_animations=False,
            export_skins=False,
            export_morph=False,
        )
    else:
        bpy.ops.export_scene.gltf(
            filepath=out,
            export_format="GLB",
            export_yup=True,
            export_apply=True,
            export_image_format="AUTO",
            export_skins=True,
            export_def_bones=False,
            export_influence_nb=4,
            export_all_influences=False,
            export_rest_position_armature=True,
            export_animations=True,
            export_animation_mode="ACTIONS",
            export_anim_single_armature=True,
            export_reset_pose_bones=True,
            export_force_sampling=True,
            export_sampling_interpolation_fallback="LINEAR",
            export_frame_step=1,
            export_optimize_animation_size=False,
            export_anim_slide_to_zero=True,
            export_morph=False,
            export_attributes=attributes,
        )
    print("wrote", out, os.path.getsize(out), "bytes")


def run(name, build, rig=False):
    """Builds the scene with `build()` and writes the glb (with its skin and actions given `rig`,
    as `export` says), failing the bake with why."""
    try:
        clear_scene()
        build()
        export(out_path(name + ".glb"), rig=rig)
    except Exception as error:
        print(name + ".py failed:", error, file=sys.stderr)
        sys.exit(1)
