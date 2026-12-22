# Bakes a generated item's full-detail original onto its reduced mesh (Docs/Technical/
# GENERATED_ITEMS.md, step 4). Run only by `xrpg-art meshy bake` (crates/xrpg-art/src/
# meshy_bake.rs), which checks the original against its recipe, reduces it, and passes after
# Blender's `--`: `--out <glb>` (the staged output), `--item <id>`, `--original <glb>`, `--reduced
# <glb>`, `--longest-side <metres>`, `--texture-px <side>`, `--cage
# <metres>` and `--reach <metres>` (both from the reduction's measured deviation).
#
# Both meshes are imported with every node's transform applied and joined into one object each,
# then scaled together so the original's longest extent along its own principal axes is the item's
# real size (Meshy may deliver a long item lying diagonally in its box; the principal axes are
# found in plain Python in a fixed order, `principal_extent`, so the scale does not hang on how a
# machine's BLAS sums) and moved so the centre of
# its bounds is the origin, in the axes Meshy delivers: the item's own frame. The reduced mesh must then lie over the original (their bounds agree), or the
# bake stops: it would bake nothing. The reduced mesh is shaded smooth up to 40 degrees, unwrapped
# (`bake_detail.unwrap`) and baked from the original (`bake_detail.bake_onto`, the original's own
# PBR materials: base colour, tangent-space normal, and occlusion / roughness / metal packed as
# glTF packs them, the metal read from the original's metal texture, `textured_metal`), its UV
# islands packed again by their outlines first (`packed`), and exported with tangents and PNG
# textures, which `xrpg-art meshy bake` re-encodes as JPEG map by map (crates/xrpg-art/src/
# glb_jpeg.rs).
#
# With `--fit <json>` (the recipe's `fit`, which `meshy bake --body <body>` passes when it runs
# the body's own script, `bake_meshy.<body>.py`, in place of this one), the item is placed on that
# body: a held item's handle drawn in to the fist's haft before the bake, and the baked mesh
# turned and moved onto the body after it (`meshy_fit.py`), so it is written in the body's model
# space at rest as a hand-made piece is (GEAR_BAKING.md).
#
# With `--stand <json>` (the recipe's `stand`), the item is a prop: the baked mesh is stood on the
# ground over the origin (`meshy_stand.py`).
#
# `check_meshy.py` renders the result beside its original with `imported` and `normalised` here.

import json
import math
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bpy  # noqa: E402
from mathutils import Matrix, Vector  # noqa: E402

import bake_common as bc  # noqa: E402
import bake_detail as bd  # noqa: E402
import body_dims  # noqa: E402
import meshy_fit  # noqa: E402
import meshy_stand  # noqa: E402

# How far apart, as a share of the item's size, the reduced and original bounds may lie before
# the two are judged not to be the same item in the same place.
BOUNDS_AGREE = 0.05


def args():
    """The `--name value` pairs after Blender's `--`."""
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    return {argv[i][2:]: argv[i + 1] for i in range(0, len(argv) - 1, 2)
            if argv[i].startswith("--")}


def imported(path, name):
    """The meshes of the glb at `path` as one object `name`, every transform applied and nothing
    else of the file left in the scene."""
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=path)
    new = [o for o in bpy.data.objects if o not in before]
    meshes = [o for o in new if o.type == "MESH"]
    if not meshes:
        raise ValueError(f"{path} holds no mesh")
    for obj in meshes:
        world = obj.matrix_world.copy()
        obj.parent = None
        obj.data.transform(world)
        obj.matrix_world = Matrix.Identity(4)
    for obj in new:
        if obj.type != "MESH":
            bpy.data.objects.remove(obj)
    for obj in bpy.context.scene.objects:
        obj.select_set(obj in meshes)
    bpy.context.view_layer.objects.active = meshes[0]
    if len(meshes) > 1:
        bpy.ops.object.join()
    joined = bpy.context.view_layer.objects.active
    joined.name = joined.data.name = name
    return joined


def select_only(obj):
    """Makes `obj` the one selected and active object, as an operator on it needs."""
    for other in bpy.context.scene.objects:
        other.select_set(other is obj)
    bpy.context.view_layer.objects.active = obj


def bounds(obj):
    """The low and high corners of `obj`'s vertices."""
    count = len(obj.data.vertices)
    flat = [0.0] * (3 * count)
    obj.data.vertices.foreach_get("co", flat)
    lows = [min(flat[i::3]) for i in range(3)]
    highs = [max(flat[i::3]) for i in range(3)]
    return Vector(lows), Vector(highs)


def symmetric_axes(m):
    """The eigenvectors of the symmetric 3x3 `m` (a list of rows), as the columns of the returned
    rows, by cyclic Jacobi rotations in a fixed order: plain Python floats, so the answer is the
    same on every CPU, where a BLAS or LAPACK call may sum in another order."""
    a = [row[:] for row in m]
    v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
    for _ in range(64):
        off = a[0][1] * a[0][1] + a[0][2] * a[0][2] + a[1][2] * a[1][2]
        if off <= 1e-30 * (a[0][0] * a[0][0] + a[1][1] * a[1][1] + a[2][2] * a[2][2]):
            break
        for p, q in ((0, 1), (0, 2), (1, 2)):
            if a[p][q] == 0.0:
                continue
            theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q])
            t = (1.0 if theta >= 0.0 else -1.0) / (abs(theta) + math.sqrt(theta * theta + 1.0))
            c = 1.0 / math.sqrt(t * t + 1.0)
            s = t * c
            for k in range(3):
                akp, akq = a[k][p], a[k][q]
                a[k][p] = c * akp - s * akq
                a[k][q] = s * akp + c * akq
            for k in range(3):
                apk, aqk = a[p][k], a[q][k]
                a[p][k] = c * apk - s * aqk
                a[q][k] = s * apk + c * aqk
            for k in range(3):
                vkp, vkq = v[k][p], v[k][q]
                v[k][p] = c * vkp - s * vkq
                v[k][q] = s * vkp + c * vkq
    return v


def principal_extent(obj):
    """The longest extent of `obj`'s vertices along their own principal axes: the item's real
    length however Meshy turned it (a sword delivered lying diagonally in its box is as long as
    its blade and hilt, not as its box). An item delivered square to the axes measures as its
    box's longest side. The mean, the covariance and the projections are summed in vertex order
    in plain Python, so the scale a bake takes is the same on every machine."""
    count = len(obj.data.vertices)
    flat = [0.0] * (3 * count)
    obj.data.vertices.foreach_get("co", flat)
    mean = [0.0, 0.0, 0.0]
    for i in range(count):
        for k in range(3):
            mean[k] += flat[3 * i + k]
    mean = [m / count for m in mean]
    cov = [[0.0] * 3 for _ in range(3)]
    for i in range(count):
        d = [flat[3 * i + k] - mean[k] for k in range(3)]
        for r in range(3):
            for c in range(r, 3):
                cov[r][c] += d[r] * d[c]
    for r in range(3):
        for c in range(r):
            cov[r][c] = cov[c][r]
    axes = symmetric_axes(cov)
    longest = 0.0
    for k in range(3):
        ax = (axes[0][k], axes[1][k], axes[2][k])
        low = high = None
        for i in range(count):
            along = ((flat[3 * i] - mean[0]) * ax[0] + (flat[3 * i + 1] - mean[1]) * ax[1]
                     + (flat[3 * i + 2] - mean[2]) * ax[2])
            low = along if low is None or along < low else low
            high = along if high is None or along > high else high
        longest = max(longest, high - low)
    return float(longest)


def normalised(original, longest_side, also=()):
    """Scales `original` and `also` together so the original's longest extent along its own
    principal axes (`principal_extent`) is `longest_side` metres and moves them so the centre of
    its bounds is the origin; returns the scale."""
    low, high = bounds(original)
    scale = longest_side / principal_extent(original)
    place = Matrix.Scale(scale, 4) @ Matrix.Translation(-(low + high) * 0.5)
    for obj in (original, *also):
        obj.data.transform(place)
        obj.data.update()
    return scale


def packed(obj):
    """Packs `obj`'s UV islands again by their outlines, turned to fit, so the texture's texels
    go to the surface: the unwrap's own packing leaves a generated item using a third to a half
    of its texture."""
    select_only(obj)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.select_all(action="SELECT")
    bpy.ops.uv.pack_islands(rotate=True, rotate_method="ANY", scale=True, margin_method="SCALED",
                            margin=0.004, shape_method="CONCAVE")
    bpy.ops.object.mode_set(mode="OBJECT")


def main():
    try:
        given = args()
        out = bc.out_path("meshy_item.glb")
        side = int(given["texture-px"])
        size = float(given["longest-side"])
        bc.clear_scene()
        high = imported(given["original"], "original")
        low = imported(given["reduced"], given["item"])
        normalised(high, size, also=(low,))
        (hl, hh), (ll, lh) = bounds(high), bounds(low)
        apart = max(max((hl - ll)[:], key=abs), max((hh - lh)[:], key=abs), key=abs)
        if abs(apart) > BOUNDS_AGREE * size:
            raise ValueError(f"the reduced mesh's bounds lie {abs(apart):.4f} m from the "
                             "original's: it is not the same item in the same place")
        fit = json.loads(given["fit"]) if "fit" in given else None
        measured = None
        if fit is not None:
            # A body's own script runs this bake (`bake_meshy.<body>.py`), naming its glb.
            measured = body_dims.measures(body_dims.fitted_body(out))
            if fit["on"] in ("hand_r", "hand_l"):
                before, after = meshy_fit.drawn_in((high, low), fit, measured)
                print(f"bake_meshy: the handle drawn in from {before * 1000.0:.1f} mm to "
                      f"{after * 1000.0:.1f} mm about its axis")
        # One slot for the bake to fill; `bake_onto` makes the material named for the item, so
        # this one takes another name, or the item's material would come out `<item>.001`.
        low.data.materials.clear()
        low.data.materials.append(bpy.data.materials.new(given["item"] + "_slot"))
        select_only(low)
        bpy.ops.object.shade_smooth_by_angle(angle=math.radians(40.0))
        bd.unwrap(low)
        packed(low)
        low, used = bd.bake_onto(low, [[high]], side, cage=float(given["cage"]),
                                 reach=float(given["reach"]), textured_metal=True)
        bpy.data.objects.remove(high)
        print(f"bake_meshy: {given['item']} uses {used:.3f} of its texture")
        if fit is not None:
            placed = meshy_fit.place(low, fit, measured, given["item"])
            for key, value in placed.items():
                print(f"bake_meshy: placed: {key} {value:.4f}")
        if "stand" in given:
            stood = meshy_stand.stood(low, json.loads(given["stand"]), given["item"])
            for key, value in stood.items():
                print(f"bake_meshy: stood: {key} {value:.4f}")
        # The textures go out as PNG: `xrpg-art meshy bake` encodes each as JPEG with its map's
        # own quality and chroma subsampling, which Blender's writer cannot choose.
        select_only(low)
        bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", use_selection=True,
                                  export_yup=True, export_apply=True, export_tangents=True,
                                  export_vertex_color="NONE", export_image_format="AUTO",
                                  export_animations=False, export_skins=False,
                                  export_morph=False)
    except Exception as error:  # the bake fails with why, never half a file
        print("bake_meshy.py failed:", repr(error), file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
