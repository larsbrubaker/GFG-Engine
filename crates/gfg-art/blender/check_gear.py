# Blender's check picture of a gear piece, the picture the game's draw of the same model is
# judged against: `main(piece, build_detail)` renders `assets/meshes/<piece>.glb`, or, when the
# `--out` name holds `.detail.`, the full detail `build_detail()` makes, so the bake's loss shows
# beside it. Each piece has its own small script that calls `main` and names its glb and bake
# script on `# bake-input:` lines, so each picture's record names what it shows
# (gear_breastplate_check.py: `cargo run -p xrpg-art -- blender --script
# art/blender/gear_breastplate_check.py --out art/generated/checks/gear_breastplate.blender.png`).
# A body standing alone is checked the same way, with no detail and a portrait picture
# (body_human_heavy_check.py), and a body wearing a set of gear at its rest, from any turn
# (set_human_heavy_check.py), with each (clip, bones) of `poses` setting those bones to that
# clip's first frame (the fingers below the holding bone closed by its `grip`), every other bone
# (the other hand's fingers too) at its rest. Path-traced, 1024 square unless given a size, from the front
# three-quarter, on a dark stage lit as the inventory window lights its figure (assets/ui/hud.json's
# `inventory.figure`, FigureLook in crates/xrpg-render/src/figure_pass.rs): the camera 10 degrees
# above and 20 off the front, a warm key from the direction (0.55, 0.8, 0.65), a cool fill lamp
# at (-2.5, 2.0, 0.6) from the figure's middle, a soft warm ambient, and a ground that takes the
# piece's soft shadow. The floor and what stands behind are near-black like the window's panel
# behind its figure (STAGE), so the rim light reads: the ambient lights the piece and is never
# seen. The game mesh is read back from its glb, so the picture shows what ships. The picture is
# written as 8-bit RGBA, whatever the scene last wrote, with no text chunk (Cycles' render
# times), so the same render is the same bytes. For the same reason a picture showing a mesh
# whose material reads its tangents (a tangent-space normal map) renders on one thread when the
# mesh has more than TANGENT_TRIANGLES triangles, or may have at render (`render_threads`): past
# that size Blender sums each mesh's tangents on several threads, in an order that changes run
# to run, and the last bits of the tangents change the picture. The path tracer gives the same
# pixels on any number of threads, so this costs time and never the look; every other picture
# renders on all of them.
# A glb that carries a mesh twice, `<name>` for the far tier and `<name>.near` for the near one
# (a body, a fitted garment), holds the two in the same place, and rendering both makes them
# fight for the same pixels; the picture shows the near one alone (`near_only`), since it is the
# picture the inventory window's figure is judged against and that figure is drawn near. A glb
# with no `.near` mesh is shown exactly as before.

import array
import math
import os
import struct
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bpy  # noqa: E402
from mathutils import Vector  # noqa: E402

import bake_common as bc  # noqa: E402

REPO = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
SIDE = 1024
SAMPLES = 128
PITCH_DEG = 10.0
YAW_DEG = 20.0
KEY_TOWARD = Vector((0.55, 0.8, 0.65))
KEY_COLOUR = (1.0, 0.957, 0.863)  # #fff4dc
FILL_AT = Vector((-2.5, 2.0, 0.6))
FILL_COLOUR = (0.541, 0.612, 0.769)  # #8a9cc4
AMBIENT_COLOUR = (0.902, 0.878, 0.847)  # #e6e0d8
# The window's panel behind the figure, about #13110f, in linear terms.
STAGE = (0.0065, 0.0056, 0.0050)
# Past this many triangles Blender computes a mesh's tangents on several threads, summing them in
# an order that changes run to run (see the header).
TANGENT_TRIANGLES = 10_000


def subject(piece, build_detail, detail, worn=(), poses=()):
    if detail:
        return build_detail()
    for name in (piece, *worn):
        bpy.ops.import_scene.gltf(filepath=os.path.join(REPO, "assets", "meshes", name + ".glb"))
    # A skinned glb's import adds a mesh to draw its bones by; it is no part of the piece, and
    # would stretch the stage around it.
    shapes = {b.custom_shape for o in bpy.context.scene.objects if o.pose for b in o.pose.bones}
    for shape in shapes - {None}:
        bpy.data.objects.remove(shape)
    near_only()
    # A body is shown at its rest, where the gear worn with it is modelled, but for the bones each
    # of `poses` sets to its clip's first frame.
    for rig in (o for o in bpy.context.scene.objects if o.type == "ARMATURE"):
        if not poses:
            rig.data.pose_position = "REST"
            continue
        rig.animation_data_create()
        rig.data.pose_position = "POSE"
        turned = {}
        for clip, bones in poses:
            action = next((a for a in bpy.data.actions if a.name.split("|")[-1] == clip), None)
            if action is None:
                raise ValueError(f"the body has no clip {clip!r}")
            rig.animation_data.action = action
            if action.slots:
                rig.animation_data.action_slot = action.slots[0]
            bpy.context.scene.frame_set(int(action.frame_range[0]))
            for name in bones:
                turned[name] = rig.pose.bones[name].rotation_quaternion.copy()
        rig.animation_data.action = None
        for bone in rig.pose.bones:
            bone.rotation_mode = "QUATERNION"
            bone.location = (0.0, 0.0, 0.0)
            bone.rotation_quaternion = turned.get(bone.name, (1.0, 0.0, 0.0, 0.0))
            bone.scale = (1.0, 1.0, 1.0)
        bpy.context.view_layer.update()
    return [o for o in bpy.context.scene.objects if o.type == "MESH"]


def near_only():
    """Removes each mesh object `<name>` whose near tier `<name>.near` was imported beside it,
    so a glb carrying both tiers in one place shows its near one alone; a mesh with no `.near`
    is left as it is. Returns the names removed, sorted."""
    meshes = {o.name: o for o in bpy.context.scene.objects if o.type == "MESH"}
    removed = sorted(name for name in meshes if name + ".near" in meshes)
    for name in removed:
        bpy.data.objects.remove(meshes[name])
    return removed


def framed(objects, band):
    """The low and high corners of what the camera frames: everything, or only the vertices
    whose height is within `band` (low, high) (a body's head and shoulders)."""
    if band is None:
        corners = [v for o in objects for v in o.bound_box]
    else:
        corners = [o.matrix_world @ v.co for o in objects for v in o.data.vertices
                   if band[0] <= (o.matrix_world @ v.co).z <= band[1]]
    return (Vector((min(v[i] for v in corners) for i in range(3))),
            Vector((max(v[i] for v in corners) for i in range(3))))


def stage(objects, lift, reach, band=None, yaw_deg=YAW_DEG):
    scene = bpy.context.scene
    low = Vector((min(v[i] for o in objects for v in o.bound_box) for i in range(3)))
    seen_low, seen_high = framed(objects, band)
    middle = (seen_low + seen_high) * 0.5
    ground = bpy.data.materials.new("stage")
    ground.use_nodes = True
    floor = next(n for n in ground.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    floor.inputs["Base Color"].default_value = (0.006, 0.0052, 0.0046, 1.0)
    floor.inputs["Roughness"].default_value = 0.9
    plane = bpy.data.meshes.new("stage")
    s = 4.0
    plane.from_pydata([(-s, -s, 0.0), (s, -s, 0.0), (s, s, 0.0), (-s, s, 0.0)], [], [(0, 1, 2, 3)])
    plane.materials.append(ground)
    # Gear floats `lift` above the ground, so its shadow falls soft and near; a body stands on it.
    bc.new_object("stage", plane).location.z = low.z - lift
    key = bpy.data.lights.new("key", "SUN")
    key.color, key.energy, key.angle = KEY_COLOUR, 3.2, math.radians(8.0)
    key_obj = bc.new_object("key", key)
    key_obj.rotation_euler = (-KEY_TOWARD).to_track_quat("-Z", "Y").to_euler()
    fill = bpy.data.lights.new("fill", "POINT")
    fill.color, fill.energy, fill.shadow_soft_size = FILL_COLOUR, 900.0, 0.6
    bc.new_object("fill", fill).location = middle + FILL_AT
    world = bpy.data.worlds.new("ambient")
    world.use_nodes = True
    nodes, links = world.node_tree.nodes, world.node_tree.links
    back = next(n for n in nodes if n.type == "BACKGROUND")
    back.inputs["Color"].default_value = (*AMBIENT_COLOUR, 1.0)
    back.inputs["Strength"].default_value = 0.12
    seen = nodes.new("ShaderNodeBackground")
    seen.inputs["Color"].default_value = (*STAGE, 1.0)
    path = nodes.new("ShaderNodeLightPath")
    choose = nodes.new("ShaderNodeMixShader")
    links.new(path.outputs["Is Camera Ray"], choose.inputs["Fac"])
    links.new(back.outputs["Background"], choose.inputs[1])
    links.new(seen.outputs["Background"], choose.inputs[2])
    output = next(n for n in nodes if n.type == "OUTPUT_WORLD")
    links.new(choose.outputs["Shader"], output.inputs["Surface"])
    scene.world = world
    camera = bpy.data.cameras.new("camera")
    camera.lens = 85.0
    cam = bc.new_object("camera", camera)
    yaw, pitch = math.radians(yaw_deg), math.radians(PITCH_DEG)
    distance = (seen_high - seen_low).length * reach
    toward = Vector((math.sin(yaw) * math.cos(pitch), math.cos(yaw) * math.cos(pitch),
                     math.sin(pitch)))
    cam.location = middle + toward * distance
    cam.rotation_euler = (-toward).to_track_quat("-Z", "Y").to_euler()
    scene.camera = cam


def uses_tangents(tree):
    """Whether the node tree `tree`, or a node group it holds, reads a mesh's tangents: a
    tangent-space Normal Map or Vector Displacement, or a Tangent node along a UV map."""
    for node in tree.nodes:
        if node.bl_idname in ("ShaderNodeNormalMap", "ShaderNodeVectorDisplacement"):
            if node.space == "TANGENT":
                return True
        if node.bl_idname == "ShaderNodeTangent" and node.direction_type == "UV_MAP":
            return True
        if node.bl_idname == "ShaderNodeGroup" and node.node_tree and uses_tangents(node.node_tree):
            return True
    return False


def triangle_count(mesh):
    """The triangles of `mesh` as the renderer cuts it: two fewer than each polygon's corners."""
    corners = array.array("i", bytes(4 * len(mesh.polygons)))
    mesh.polygons.foreach_get("loop_total", corners)
    return sum(corners) - 2 * len(corners)


def reads_tangents(obj):
    """Whether a material in one of `obj`'s slots reads the mesh's tangents."""
    return any(s.material and s.material.node_tree and uses_tangents(s.material.node_tree)
               for s in obj.material_slots)


def adds_at_render(obj):
    """Whether `obj` carries a modifier that may draw more at render than the viewport shows:
    one shown only at render, a Subdivision or Multires with more levels at render, or Geometry
    Nodes, whose tree can branch on viewport against render."""
    return any(m.show_render and (not m.show_viewport or m.type == "NODES"
                                  or (m.type in ("SUBSURF", "MULTIRES")
                                      and m.render_levels > m.levels))
               for m in obj.modifiers)


def render_threads():
    """The threads the render runs on: 1 when a mesh it renders reads its tangents (a material
    with a tangent-space normal map) and has more than TANGENT_TRIANGLES triangles, else 0, all
    the machine's threads, as Blender counts them. It walks every instance the evaluated scene
    draws (collection, geometry-node and particle instances too), judging each evaluated mesh
    once with the materials it is drawn with, since tangents are computed per mesh. The
    viewport's evaluation is the only one a script can read, so wherever the render can draw
    more than it shows, the choice errs to one thread, which costs only time: a tangent-reading
    mesh with a modifier that adds at render (`adds_at_render`), and an object the viewport
    hides but the render draws that instances others or is a tangent-reading mesh."""
    depsgraph = bpy.context.evaluated_depsgraph_get()
    judged = set()
    for instance in depsgraph.object_instances:
        obj = instance.object
        if obj.type != "MESH" or obj.hide_render:
            continue
        key = (obj.data.as_pointer(),
               tuple(s.material.as_pointer() for s in obj.material_slots if s.material))
        if key in judged:
            continue
        judged.add(key)
        if reads_tangents(obj) and (adds_at_render(obj.original)
                                    or triangle_count(obj.data) > TANGENT_TRIANGLES):
            return 1
    for obj in bpy.context.scene.objects:
        if not obj.hide_render and not obj.visible_get():
            if obj.instance_type != "NONE" or (obj.type == "MESH" and reads_tangents(obj)):
                return 1
    return 0


def render(path, size):
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = SAMPLES
    scene.cycles.seed = 0
    scene.cycles.use_denoising = True
    threads = render_threads()
    scene.render.threads_mode = "FIXED" if threads else "AUTO"
    if threads:
        scene.render.threads = threads
    scene.render.resolution_x, scene.render.resolution_y = size
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_depth = "8"
    scene.render.image_settings.color_mode = "RGBA"
    scene.view_settings.view_transform = "AgX"
    scene.render.use_stamp = False
    for name in dir(scene.render):
        if name.startswith("use_stamp_"):
            setattr(scene.render, name, False)
    scene.render.filepath = path
    bpy.ops.render.render(write_still=True)
    without_text(path)


# The PNG chunks that carry text: Cycles writes its render times into them, which differ from
# run to run, so a picture whose pixels are the same would change its bytes every render.
TEXT_CHUNKS = (b"tEXt", b"iTXt", b"zTXt")


def without_text(path):
    """Rewrites the PNG at `path` with its text chunks left out and everything else as it was,
    so the same pixels are the same bytes."""
    with open(path, "rb") as f:
        data = f.read()
    kept, at = [data[:8]], 8
    while at < len(data):
        length = struct.unpack(">I", data[at:at + 4])[0]
        end = at + 12 + length
        if data[at + 4:at + 8] not in TEXT_CHUNKS:
            kept.append(data[at:end])
        at = end
    with open(path, "wb") as f:
        f.write(b"".join(kept))


def main(piece, build_detail=None, size=(SIDE, SIDE), lift=0.12, reach=2.6, band=None, worn=(),
         yaw_deg=YAW_DEG, poses=()):
    """Renders the check picture of `piece` (its glb's name) to `--out`, `size` pixels wide and
    high, `lift` metres above the ground, the camera `reach` times the framed bounds' diagonal
    away and `yaw_deg` round from the front, framing all of it or only its vertices between the
    heights `band` gives; `build_detail` makes its full detail (a body has none). `worn` names
    the glbs of gear shown with a body, each modelled at the body's rest, where it is shown;
    `poses`, each (clip, bones), sets those bones to that clip's first frame."""
    try:
        out = bc.out_path(piece + ".blender.png")
        bc.clear_scene()
        objects = subject(piece, build_detail, ".detail." in os.path.basename(out), worn, poses)
        stage(objects, lift, reach, band, yaw_deg)
        os.makedirs(os.path.dirname(out), exist_ok=True)
        render(out, size)
    except Exception as error:  # the picture fails with why, never half a picture
        print("check_gear.py failed:", error, file=sys.stderr)
        sys.exit(1)

