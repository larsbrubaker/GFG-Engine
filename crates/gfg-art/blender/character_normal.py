# Bakes a character's normal map so that it comes out the same each time. Blender sums a large
# mesh's tangents on many threads, and their last bits, so some texels of a map baked against
# them, differ from run to run. Here the sculpt's normals are baked in the object's own
# space, which no tangent has a part in, and each texel is then turned into the tangents the
# character is written with (character_unwrap.py's), as Blender turns them: the tangent,
# bitangent and normal of the face's corners mixed at the texel, and the normal told in the three.
#
# `baking()` stands in for bake_detail's own pass while its `bake_onto` runs, so every other step
# of the bake is the one the items take. Used by bake_character.py inside Blender.

import contextlib

import bpy
import numpy as np

import bake_detail as bd
import character_unwrap

# How far past a face, in texels, one of its texels' middles may lie.
LOOSE = 0.75


@contextlib.contextmanager
def baking():
    """Within it, `bake_onto`'s normal pass is this file's."""
    plain = bd._bake

    def bake(material, image, kind, samples, **settings):
        if kind != "NORMAL":
            return plain(material, image, kind, samples, **settings)
        plain(material, image, kind, samples, normal_space="OBJECT")
        turned(bpy.context.view_layer.objects.active, image)

    bd._bake = bake
    try:
        yield
    finally:
        bd._bake = plain


def _under(uv, side):
    """For each texel of a `side` square the face over its middle, or one within LOOSE of it, or
    -1, and that place as shares of the face's second and third corners."""
    face = np.full((side, side), -1, np.int64)
    off = np.full((side, side), np.inf)
    share = np.zeros((side, side, 2))
    p = uv * side
    lows = np.maximum(np.ceil(p.min(1) - 0.5 - LOOSE).astype(int), 0)
    highs = np.minimum(np.floor(p.max(1) - 0.5 + LOOSE).astype(int), side - 1)
    for k in range(len(p)):
        (x0, y0), (x1, y1) = lows[k], highs[k]
        a, b, c = p[k]
        area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
        if x1 < x0 or y1 < y0 or abs(area) < 1e-12:
            continue
        x = np.arange(x0, x1 + 1)[None, :] + 0.5
        y = np.arange(y0, y1 + 1)[:, None] + 0.5
        edges = [((q[0] - x) * (r[1] - y) - (q[1] - y) * (r[0] - x)) / area
                 for q, r in ((b, c), (c, a), (a, b))]
        # How far outside the farthest edge the middle lies, in texels.
        far = np.max([-e * abs(area) / max(np.hypot(*(r - q)), 1e-12)
                      for e, (q, r) in zip(edges, ((b, c), (c, a), (a, b)))], axis=0)
        far = np.maximum(far, 0.0)
        spot = np.s_[y0:y1 + 1, x0:x1 + 1]
        nearer = (far <= LOOSE) & (far < off[spot])
        off[spot][nearer] = far[nearer]
        face[spot][nearer] = k
        share[spot][nearer] = np.stack([edges[1], edges[2]], -1)[nearer]
    return face, share


def turned(obj, image):
    """Turns `image`, normals baked in `obj`'s own space, into its tangents'."""
    side = image.size[0]
    points, vert, normal, tangent, sign, uv = character_unwrap.corners(obj)
    bitangent = np.cross(normal, tangent) * sign[:, None]
    pixels = np.empty(side * side * 4, np.float32)
    image.pixels.foreach_get(pixels)
    pixels = pixels.reshape(-1, 4)
    face, share = _under(uv.astype(float).reshape(-1, 3, 2), side)
    face, share = face.reshape(-1), share.reshape(-1, 2)
    lit = pixels[:, 3] > 0.5
    at = np.flatnonzero(lit & (face >= 0))
    mix = np.c_[1.0 - share[at].sum(1), share[at]]
    axes = np.stack([np.einsum("tc,tci->ti", mix, v.reshape(-1, 3, 3)[face[at]])
                     for v in (tangent, bitangent, normal)], 2)
    seen = pixels[at, :3].astype(float) * 2.0 - 1.0
    own = np.linalg.solve(axes + np.eye(3) * 1e-9, seen[:, :, None])[:, :, 0]
    own /= np.maximum(np.linalg.norm(own, axis=1, keepdims=True), 1e-12)
    # A texel no face is near keeps the plain surface.
    pixels[lit, :3] = (0.5, 0.5, 1.0)
    pixels[at, :3] = own * 0.5 + 0.5
    image.pixels.foreach_set(pixels.reshape(-1))
    image.update()
    if (lit & (face < 0)).sum() > 0.001 * max(lit.sum(), 1):
        raise ValueError(f"{(lit & (face < 0)).sum()} baked texels lie on no face")
