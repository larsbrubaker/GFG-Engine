# Which faces of a generated character lie in each region its recipe names (`regions` in the
# `character` block), so the game can hide what a worn piece covers: the hood's cloth under a
# helm, never the face. A region is every face whose middle, in the character's rest (metres, Z
# up, front +Y), stands at or over the height `above_m` and outside the ellipsoid `keep`
# ({at, radii}), what the piece leaves in sight.
#
# The first region of the mesh is always `REST`, the faces no named region takes; the named ones
# follow in the recipe's order. The body's file under `assets/bodies/` lists the same names in the
# same order. Used by bake_character.py; plain numpy, so it runs without Blender too.

import numpy as np

REST = "rest"


def names(regions):
    return [REST] + [region["name"] for region in regions]


def assigned(points, faces, regions):
    """Each face's region, by its place in `names(regions)`; refused naming a region that takes no
    face, takes every face, or takes one another region has."""
    middle = points[faces].mean(1)
    taken = np.zeros(len(faces), np.int64)
    for index, region in enumerate(regions, 1):
        inside = middle[:, 2] >= region["above_m"]
        if "keep" in region:
            off = (middle - np.array(region["keep"]["at"])) / np.array(region["keep"]["radii"])
            inside &= (off ** 2).sum(1) >= 1.0
        if not inside.any() or inside.all():
            raise ValueError(f"the region {region['name']!r} holds {inside.sum()} of the mesh's "
                             f"{len(faces)} faces: move its above_m or its keep")
        twice = np.unique(taken[inside & (taken > 0)])
        if len(twice):
            raise ValueError(f"the region {region['name']!r} takes faces "
                             f"{names(regions)[twice[0]]!r} has: a face lies in one region")
        taken[inside] = index
    return taken
