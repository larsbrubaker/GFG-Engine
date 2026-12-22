# Makes a generated character into a rigged game body: the sculpt's colour, normals and
# occlusion/roughness/metal baked onto its reduced mesh, that mesh skinned to an existing body's
# skeleton and brought to its rest, and written with the body's own nodes, skin and clips
# (character_glb.py). After Blender's `--`: `--out <glb>`, `--name <mesh name>`, `--original
# <glb>`, `--reduced <glb>`, `--body <glb>`, `--height <metres>` (sole to the top of whatever is
# on its head), `--texture-px <side>`, `--cage <metres>`, `--reach <metres>`, and optionally
# `--depth <metres>` (how far the trunk stands forward of the body's, for one whose cloak hides
# its waist), `--shin <metres>` (the height the shins are measured at, below the hem of a long
# dress), `--regions <json>` (the recipe's, character_regions.py: each face's is written as
# `_REGION`) and `--no-bake 1`, which skips the textures (flat ones instead) to check a fit quickly.
#
# The sculpt must stand in the A pose of character_rig.py facing glTF's +Z, as Meshy delivers a
# figure drawn from the front. The mesh is laid out on its texture by character_unwrap.py, the
# head's share enlarged (`HEAD_SHARE`), since a face is what is looked at closest; the maps are
# baked by character_passes.py. Its boots are fitted to the body's feet by character_sole.py.
# Metal is taken off where the sculpt is as rough as cloth (`CLOTH_ROUGH`).

import json
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bpy  # noqa: E402
import numpy as np  # noqa: E402
from mathutils import Matrix  # noqa: E402

import bake_common as bc  # noqa: E402
import bake_detail as bd  # noqa: E402
import body_dims  # noqa: E402
import character_glb  # noqa: E402
import character_passes  # noqa: E402
import character_regions  # noqa: E402
import character_rig as rig  # noqa: E402
import character_sole  # noqa: E402
import character_unwrap  # noqa: E402
from bake_meshy import args, bounds, imported  # noqa: E402

HEAD_SHARE, HAND_SHARE = 1.9, 1.25
# The roughness from which metal fades, and at which none is left.
CLOTH_ROUGH = (0.75, 0.9)


def cloth_not_metal(image):
    """Takes the metal off the rough texels of the packed `image`: the generator marks patches of
    cloth as metal, which shine like brass by torchlight, and no worn metal is as rough as cloth."""
    texels = np.empty(len(image.pixels), np.float32)
    image.pixels.foreach_get(texels)
    rough = np.clip((texels[1::4] - CLOTH_ROUGH[0]) / (CLOTH_ROUGH[1] - CLOTH_ROUGH[0]), 0.0, 1.0)
    texels[2::4] *= 1.0 - rough * rough * (3.0 - 2.0 * rough)
    image.pixels.foreach_set(texels)
    image.update()


def png(image, folder, key):
    path = os.path.join(folder, f"{image.name}_{os.getpid()}.png")
    image.filepath_raw = path
    image.file_format = "PNG"
    image.save()
    with open(path, "rb") as f:
        data = f.read()
    os.remove(path)
    return data


def main():
    given = args()
    out, side, height = given["out"], int(given["texture-px"]), float(given["height"])
    quick = given.get("no-bake") == "1"
    bc.clear_scene()
    low = imported(given["reduced"], given["name"])
    lo, hi = bounds(low)
    scale = height / (hi.z - lo.z)
    place = Matrix.Rotation(np.pi, 4, "Z") @ Matrix.Scale(scale, 4) @ Matrix.Translation(
        (-(lo.x + hi.x) / 2, -(lo.y + hi.y) / 2, -lo.z))
    low.data.transform(place)
    low.data.update()
    body = rig.Body(body_dims._Glb(given["body"]))
    count = len(low.data.vertices)
    flat = np.empty(count * 3, np.float32)
    low.data.vertices.foreach_get("co", flat)
    points = flat.reshape(-1, 3).astype(float)
    corners = np.empty(len(low.data.loops), np.int32)
    low.data.loops.foreach_get("vertex_index", corners)
    faces = corners.reshape(-1, 3)
    depth = float(given["depth"]) if "depth" in given else None
    maps, notes = rig.fitted(body, points, depth, float(given.get("shin", 0.17)))
    for key, value in notes.items():
        print("bake_character:", given["name"], key, np.round(value, 4))
    joints, weights, away = rig.weights_for(points, faces, body, maps)
    print("bake_character: off the skin: median %.4f, 95th %.4f m" %
          tuple(np.percentile(away, (50, 95))))

    names = np.array(body.names)
    head = np.isin(names, ("head",)) | np.char.startswith(names, "neck")
    hand = np.array([n.split("_")[0] in ("hand", "index", "middle", "ring", "pinky", "thumb")
                     for n in body.names])
    share = 1.0 + (HEAD_SHARE - 1.0) * (weights * head[joints]).sum(1) \
        + (HAND_SHARE - 1.0) * (weights * hand[joints]).sum(1)
    low.data.materials.clear()
    low.data.materials.append(bpy.data.materials.new(given["name"] + "_slot"))
    low.data.shade_smooth()
    charts, cover, folded, twice = character_unwrap.unwrapped(low, share)
    print(f"bake_character: {given['name']} lies in {charts} charts covering {cover:.3f} of the "
          f"texture, {folded} faces folded over {twice:.6f} of it")
    if quick:
        images = {}
        for key, colour in (("colour", (.6, .55, .5, 1)), ("normal", (.5, .5, 1, 1)),
                            ("orm", (1, .7, 0, 1))):
            image = bpy.data.images.new(key, 8, 8)
            image.pixels[:] = list(colour) * 64
            images[key] = png(image, os.path.dirname(out), key)
    else:
        high = imported(given["original"], "original")
        high.data.transform(place)
        high.data.update()
        with character_passes.baking():
            low, used = bd.bake_onto(low, [[high]], side, cage=float(given["cage"]),
                                     reach=float(given["reach"]), textured_metal=True)
        bpy.data.objects.remove(high)
        print(f"bake_character: {given['name']} uses {used:.3f} of its texture")
        cloth_not_metal(bpy.data.images[f"{given['name']}_orm"])
        images = {key: png(bpy.data.images[f"{given['name']}_{key}"], os.path.dirname(out), key)
                  for key in ("colour", "normal", "orm")}
    p, vert, normal, tangent, sign, uv = character_unwrap.corners(low)
    if len(p) != count or np.abs(p - points).max() > 1e-4:
        raise ValueError("the bake moved the mesh it was weighted on")
    rp, rn, rt = rig.to_rest(p[vert], normal, tangent, joints[vert], weights[vert], body, maps)
    rp, soles = character_sole.fitted(rp, joints[vert], weights[vert], body)
    for foot, (heel, toe, lift, raised) in soles.items():
        print(f"bake_character: {given['name']} boot {foot}: heel {heel:.3f} and toe {toe:.3f} of "
              f"its length, sole raised up to {lift * 1000:.1f} mm at {raised} corners")
    named = json.loads(given.get("regions", "[]"))
    region = np.zeros(len(vert), np.int64)
    if named:
        at = character_regions.assigned(rp, np.arange(len(vert)).reshape(-1, 3), named)
        region = np.repeat(at, 3)
        print("bake_character:", given["name"], "regions", dict(zip(
            character_regions.names(named), np.bincount(at).tolist())))
    row = np.c_[vert, np.round(normal * 4096), np.round(tangent * 512), sign,
                np.round(uv * 65536), region].astype(np.int64)
    _, first, index = np.unique(row, axis=0, return_index=True, return_inverse=True)
    up = np.array([[1, 0, 0], [0, 0, 1], [0, -1, 0]], float)
    mesh = {"position": (rp @ up.T)[first], "normal": (rn @ up.T)[first],
            "tangent": np.c_[rt @ up.T, sign][first],
            "uv": np.c_[uv[:, 0], 1.0 - uv[:, 1]][first],
            "joints": np.where(weights > 0, joints, 0)[vert][first],
            "weights": weights[vert][first], "indices": index.reshape(-1)}
    if named:
        mesh["region"] = region[first]
        mesh["region_names"] = character_regions.names(named)
    size = character_glb.write(body.glb, given["name"], mesh, images, out)
    print(f"bake_character: wrote {out}: {size} bytes, {len(first)} vertices, "
          f"{len(index.reshape(-1)) // 3} triangles, rest height "
          f"{rp[:, 2].max():.3f}, lowest {rp[:, 2].min():.3f}")


if __name__ == "__main__":
    try:
        main()
    except Exception:  # the bake fails with why, never half a file
        import traceback
        traceback.print_exc()
        sys.exit(1)
