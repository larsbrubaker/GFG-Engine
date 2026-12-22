# Stands a generated prop in the world, as its recipe's `stand` says (src/meshy_stand.rs holds the
# format). Run by bake_meshy.py on the baked mesh: turned about the upright, its foot put on the
# ground and the middle of its bounds over the origin, all of which leave a tangent-space normal
# map true; then its coals, the faces inside an upright cylinder, are given a glowing material of
# their own that shares its textures.

import math

from mathutils import Matrix


def _bounds(obj):
    cos = [v.co for v in obj.data.vertices]
    return ([min(c[k] for c in cos) for k in range(3)], [max(c[k] for c in cos) for k in range(3)])


def stood(obj, stand, item):
    """Stands `obj` (the header); returns what it measured. Refuses coals that name no face."""
    turn = math.radians(float(stand.get("turn_deg") or 0.0))
    obj.data.transform(Matrix.Rotation(turn, 4, "Z"))
    low, high = _bounds(obj)
    obj.data.transform(Matrix.Translation((-(low[0] + high[0]) / 2.0, -(low[1] + high[1]) / 2.0,
                                           -low[2])))
    obj.data.update()
    measured = {f"{axis}_m": high[k] - low[k] for k, axis in enumerate("xyz")}
    coals = stand.get("coals")
    if coals is None:
        return measured
    glowing = obj.data.materials[0].copy()
    glowing.name = f"{item}_coals"
    bsdf = glowing.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Emission Color"].default_value = (*coals["color"], 1.0)
    bsdf.inputs["Emission Strength"].default_value = float(coals["strength"])
    obj.data.materials.append(glowing)
    count = 0
    for poly in obj.data.polygons:
        x, y, z = poly.center
        if math.hypot(x, y) <= coals["radius_m"] and coals["low_m"] <= z <= coals["high_m"]:
            poly.material_index = len(obj.data.materials) - 1
            count += 1
    if count == 0:
        raise ValueError(f"no face of {item} lies in its coals' cylinder: measure it on the "
                         "standing prop")
    measured["coal_faces"] = count
    return measured
