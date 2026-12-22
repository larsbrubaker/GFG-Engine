# How a character's textures are taken from its sculpt, in place of the one pass a map that
# bake_detail.py makes for an item.
#
# - Each texel looks at the sculpt from its own side. A bake's rays start a little off the low
#   mesh (the cage) and go in; a figure's cloth lies so close to its legs that rays from an
#   item's cage, a centimetre off, start inside the neighbour and meet it from behind, with its
#   colour and a normal pointing inward. So the maps are baked from several cages (CAGES, then
#   the one given) and each texel keeps the first that met the sculpt facing it (FACING). A texel
#   none did is left bare, and is filled from its neighbours like the margin.
# - The normals come out the same each time. Blender sums a large mesh's tangents on many
#   threads, and their last bits, so some texels of a map baked against them, differ from run
#   to run. Here the normals are baked in the object's own space, which no tangent has a part
#   in, and each texel is then turned into the tangents the character is written with
#   (character_unwrap.py's), as Blender turns them: the tangent, bitangent and normal of the
#   face's corners mixed at the texel, and the normal told in the three.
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
# The cages tried, metres, best first: most cloth lies nearer the low mesh than the first.
CAGES = (0.001, 0.002, 0.004, 0.0005)
# The least cosine between the sculpt's normal and the low mesh's for a texel to be its own.
FACING = 0.2


@contextlib.contextmanager
def baking():
    """Within it, `bake_onto`'s passes are this file's."""
    plain, looks = bd._bake, []

    def bake(material, image, kind, samples, **settings):
        if not looks:
            looks.append(_Look(plain, material, image.size[0]))
        if kind == "NORMAL":
            _write(image, looks[0].normals)
        else:
            looks[0].baked(material, image, kind, samples, **settings)

    bd._bake = bake
    try:
        yield
    finally:
        bd._bake = plain


def _write(image, pixels):
    image.pixels.foreach_set(pixels.astype(np.float32).reshape(-1))
    image.update()


class _Look:
    """Which cage each texel of the active object looks from, and its normals."""

    def __init__(self, plain, material, side):
        self.plain = plain
        settings = bpy.context.scene.render.bake
        far = settings.cage_extrusion
        self.cages = [c for c in CAGES if c < far] + [far]
        self.far = far
        axes, own, on = _axes(bpy.context.view_layer.objects.active, side)
        self.which = np.full(side * side, -1)
        self.normals = np.zeros((side * side, 4), np.float32)
        self.normals[:, :3] = (0.5, 0.5, 1.0)
        image = bd._image("look", side, "Non-Color")
        for k in range(len(self.cages)):
            pixels = self._from(k, material, image, "NORMAL", 4, normal_space="OBJECT")[on]
            seen = pixels[:, :3].astype(float) * 2.0 - 1.0
            facing = (pixels[:, 3] > 0.5) & ((seen * own).sum(1) > FACING) \
                & (self.which[on] < 0)
            told = np.linalg.solve(axes[facing] + np.eye(3) * 1e-9, seen[facing][:, :, None])
            told = told[:, :, 0]
            told /= np.maximum(np.linalg.norm(told, axis=1, keepdims=True), 1e-12)
            self.which[on[facing]] = k
            self.normals[on[facing], :3] = told * 0.5 + 0.5
            self.normals[on[facing], 3] = 1.0
        bpy.data.images.remove(image)
        print("character_passes: texels by cage",
              {c: int((self.which == k).sum()) for k, c in enumerate(self.cages)}, "and",
              int((self.which[on] < 0).sum()), "of", len(on), "left to their neighbours")

    def _from(self, k, material, image, kind, samples, **more):
        settings = bpy.context.scene.render.bake
        before = settings.cage_extrusion, settings.max_ray_distance
        settings.cage_extrusion = self.cages[k]
        settings.max_ray_distance = self.cages[k] + self.far
        self.plain(material, image, kind, samples, **more)
        settings.cage_extrusion, settings.max_ray_distance = before
        return bd._pixels(image)

    def baked(self, material, image, kind, samples, **settings):
        out = np.zeros((len(self.which), 4), np.float32)
        for k in range(len(self.cages)):
            mine = self.which == k
            if mine.any():
                out[mine] = self._from(k, material, image, kind, samples, **settings)[mine]
        out[self.which >= 0, 3] = 1.0
        _write(image, out)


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


def _axes(obj, side):
    """For each texel over the object, in the order of the third: its tangent, bitangent and
    normal as the columns of a matrix, its unit normal, and its index."""
    _, _, normal, tangent, sign, uv = character_unwrap.corners(obj)
    bitangent = np.cross(normal, tangent) * sign[:, None]
    face, share = _under(uv.astype(float).reshape(-1, 3, 2), side)
    face, share = face.reshape(-1), share.reshape(-1, 2)
    on = np.flatnonzero(face >= 0)
    mix = np.c_[1.0 - share[on].sum(1), share[on]]
    axes = np.stack([np.einsum("tc,tci->ti", mix, v.reshape(-1, 3, 3)[face[on]])
                     for v in (tangent, bitangent, normal)], 2)
    own = axes[:, :, 2]
    return axes, own / np.maximum(np.linalg.norm(own, axis=1, keepdims=True), 1e-12), on
