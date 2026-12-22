# A real body's measures for the gear it wears, measured from its baked mesh and skeleton
# (`assets/meshes/body_<id>.glb`, made by bake_body.py), never typed: the counterpart of
# figure_dims.py, which holds the wooden mannequin's typed numbers. The gear scripts (gear_*.py on
# bake_gear.py) ask `fit_body(name)` for their body's outline and get the same shapes from
# either: the mannequin's module itself for "human", or a `Measures` read from the body's glb.
#
# The glb is parsed here in plain Python (struct and json, no Blender and no numpy), so what is
# measured is exactly the bytes the game loads, not Blender's import of them (which turns bones
# and may merge vertices), and the measuring is the same in and out of Blender. glTF is Y up;
# every number given here is in the body's model space as the game and the gear scripts use it:
# metres, Z up, front toward +Y, the body's left at -X. A body with regions (body_regions.py)
# has a vertex copied wherever two regions meet, the copies alike but for `_REGION`; each is
# read once (`_rows`), so the measures are those of the surface, not of where its regions lie.
#
# A cut-out card (a primitive whose material's alphaMode is MASK: a brow, the hair) is never
# measured, by its mode and not its name: gear fits the skin and what is made from it, so a
# body's brows or hair never move a piece.
#
# The measures are computed from the glb on every bake. A piece's body is named by its output's
# file name alone (`gear_<item>.<body>.glb`; no body part is the mannequin, `fitted_body`), and a
# body's piece is baked through its own small script, `gear_<item>.<body>.py`, which names the
# body's glb on a `# bake-input:` line and calls the piece's shared code in `gear_<item>.py`: so
# only that bake's origin record lists the body and shows the piece stale when the body changes,
# the mannequin's never does, and `measures` refuses to read a glb the running script has not
# declared.
#
# A section is (x, y, z, rx, ry), a level ellipse as bake_common.loft takes it, measured from the
# skin's own cross-section at that height, counting only the vertices the trunk's bones carry
# most, so an arm hanging at that height is not counted: centred on the cross-section's extent,
# its radii in the extent's proportion and grown until every counted vertex is inside. The head
# is an ellipsoid fitted the same way to the skull above the brow. A joint's rest place is its
# bind matrix's origin.
#
# A hand's haft (`haft(side)`) is measured from the body's `grip` clip, the still pose that
# closes both hands (bake_grip.py): the hand's skin is posed here by that clip's rotations as the
# game skins it (each vertex the weighted mean of its joints' skin matrices), and the haft is the
# widest line along the knuckles' line (index to little finger) that the closed fist holds round:
# across the span between those two knuckles, the point of the fist's cross-section farthest from
# its skin that lies outside the hand (its nearest skin faces it) and that skin still surrounds
# on every side (within ENCLOSE of it in each sixth of the turn), found on a coarse grid and
# refined.
#
# A piece that hides regions of the body (a helm over a hood) is measured against what is left:
# `owned` and `surface` leave out the regions named in `covers`, by the names the body's mesh
# carries (`extras.regions`, character_glb.py), in id order.
#
# `surface(bones)` gives the skin's own triangles at rest (those whose three corners the bones
# carry most), so a placed piece's vertices are measured against the skin between its vertices
# too (meshy_fit.py).

import json
import math
import os
import struct
import sys

# The comment that declares a file a bake script reads (crates/xrpg-art/src/bake_record.rs).
BAKE_INPUT = "# bake-input:"
ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))

# The bones whose skin is the trunk, for the sections; and the slab, in metres, the vertices of a
# section are gathered from about its height.
TRUNK_BONES = ("pelvis", "spine_01", "spine_02", "spine_03", "neck_01")
SLAB = 0.012
# The left side's bones above the forearm and the leg's, which a piece on the forearm is not
# measured against (the forearm, the hand and the fingers are).
UPPER_LEFT = ("clavicle_l", "upperarm_l", "thigh_l", "calf_l", "foot_l", "ball_l")
# How far above the eyes' hollow the brow's ridge is looked for, in metres: a brow, not a crown.
RIDGE_REACH = 0.04
# How far from the head's middle its skin is the ears', in metres: wider than the skull's sides.
EAR_OUT = 0.085

# How far past a haft's surface the fist's skin may lie and still count as closing round it, and
# the sectors of the turn it must close in, for `haft`.
ENCLOSE = 0.006
SECTORS = 6

_COMPONENTS = {5120: ("b", 1), 5121: ("B", 1), 5122: ("h", 2), 5123: ("H", 2), 5125: ("I", 4),
               5126: ("f", 4)}
_WIDTH = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}


def _game(p):
    """A glTF (Y up) point in the game's model space (Z up, front +Y)."""
    return (p[0], -p[2], p[1])


class _Glb:
    def __init__(self, path):
        with open(path, "rb") as f:
            data = f.read()
        length = struct.unpack_from("<I", data, 12)[0]
        self.json = json.loads(data[20:20 + length])
        at = 20 + length
        size = struct.unpack_from("<I", data, at)[0]
        self.bin = data[at + 8:at + 8 + size]

    def accessor(self, index):
        acc = self.json["accessors"][index]
        view = self.json["bufferViews"][acc["bufferView"]]
        code, size = _COMPONENTS[acc["componentType"]]
        width = _WIDTH[acc["type"]]
        start = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
        stride = view.get("byteStride", size * width)
        return [struct.unpack_from(f"<{width}{code}", self.bin, start + i * stride)
                for i in range(acc["count"])]


def _quat_matrix(q):
    """The 3x3 rotation of the unit quaternion (x, y, z, w), rows."""
    x, y, z, w = q
    return [[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
            [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
            [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]]


def _trs(t, q, s):
    """A 4x4 matrix (rows) from a translation, a rotation (x, y, z, w) and a scale."""
    r = _quat_matrix(q)
    return [[r[i][0] * s[0], r[i][1] * s[1], r[i][2] * s[2], t[i]] for i in range(3)] + \
        [[0.0, 0.0, 0.0, 1.0]]


def _mul(a, b):
    return [[sum(a[i][k] * b[k][j] for k in range(4)) for j in range(4)] for i in range(4)]


def _apply(m, p):
    return tuple(m[i][0] * p[0] + m[i][1] * p[1] + m[i][2] * p[2] + m[i][3] for i in range(3))


class Measures:
    """A body's measures, read from its glb: the bones' rest places, the skin's vertices with the
    bone that carries each most, and from them the outline the gear is fitted to."""

    def __init__(self, path):
        glb = _Glb(path)
        skin = glb.json["skins"][0]
        nodes = glb.json["nodes"]
        self.bones = [nodes[j]["name"] for j in skin["joints"]]
        self.joint = {}
        self.axes = {}
        for name, m in zip(self.bones, glb.accessor(skin["inverseBindMatrices"])):
            # The inverse bind matrix is rigid; its inverse's origin is -R^T t (column major).
            r = [[m[c * 4 + r] for c in range(3)] for r in range(3)]
            t = (m[12], m[13], m[14])
            origin = tuple(-sum(r[k][i] * t[k] for k in range(3)) for i in range(3))
            self.joint[name] = _game(origin)
            # The bone's own axes in model space are the rows of R (its inverse's columns).
            self.axes[name] = tuple(_game(tuple(r[k])) for k in range(3))
        self._glb = glb
        self.vertices = []
        # The eyes' own part, by its material's name (bake_body.py's), and the skin's.
        self.eyes = []
        materials = glb.json.get("materials", [])
        for prim in glb.json["meshes"][0]["primitives"]:
            attrs = prim["attributes"]
            material = materials[prim.get("material", 0)]
            if material.get("name") == "eyes":
                self.eyes = [_game(p) for p in glb.accessor(attrs["POSITION"])]
            if material.get("alphaMode") == "MASK":
                continue
            for p, j, w in _rows(glb, attrs, ("POSITION", "JOINTS_0", "WEIGHTS_0")):
                best = max(range(4), key=lambda k: (w[k], -k))
                self.vertices.append((_game(p), self.bones[j[best]]))

    def posed_skin(self, clip, bones):
        """The skin `bones` carry most, posed by the first key of the clip `clip` (every joint
        the clip does not key at its rest), in the body's model space: [(point, unit normal)]."""
        glb = self._glb
        nodes = glb.json["nodes"]
        local = {i: [n.get("translation", [0.0, 0.0, 0.0]), n.get("rotation", [0.0, 0.0, 0.0, 1.0]),
                     n.get("scale", [1.0, 1.0, 1.0])] for i, n in enumerate(nodes)}
        animation = next((a for a in glb.json.get("animations", []) if a["name"] == clip), None)
        if animation is None:
            raise ValueError(f"the body has no clip {clip!r}")
        for channel in animation["channels"]:
            path = channel["target"]["path"]
            if path in ("translation", "rotation", "scale"):
                sampler = animation["samplers"][channel["sampler"]]
                first = list(glb.accessor(sampler["output"])[0])
                local[channel["target"]["node"]][("translation", "rotation", "scale").index(path)] = first
        parent = {c: i for i, n in enumerate(nodes) for c in n.get("children", [])}
        world = {}

        def placed(i):
            if i not in world:
                own = _trs(*local[i])
                world[i] = _mul(placed(parent[i]), own) if i in parent else own
            return world[i]

        skin = glb.json["skins"][0]
        matrices = []
        for node, m in zip(skin["joints"], glb.accessor(skin["inverseBindMatrices"])):
            inverse = [[m[c * 4 + r] for c in range(4)] for r in range(4)]
            matrices.append(_mul(placed(node), inverse))
        wanted = set(bones)
        out = []
        for prim in glb.json["meshes"][0]["primitives"]:
            attrs = prim["attributes"]
            for p, n, j, w in _rows(glb, attrs, ("POSITION", "NORMAL", "JOINTS_0", "WEIGHTS_0")):
                best = max(range(4), key=lambda k: (w[k], -k))
                if self.bones[j[best]] not in wanted:
                    continue
                total = sum(w)
                moved = [0.0, 0.0, 0.0]
                turned = [0.0, 0.0, 0.0]
                for k in range(4):
                    if w[k] > 0.0:
                        m = matrices[j[k]]
                        q = _apply(m, p)
                        r = [sum(m[i][c] * n[c] for c in range(3)) for i in range(3)]
                        moved = [moved[c] + q[c] * w[k] / total for c in range(3)]
                        turned = [turned[c] + r[c] * w[k] / total for c in range(3)]
                out.append((_game(moved), _unit(_game(turned))))
        return out

    def haft(self, side):
        """The haft the `side` ("r" or "l") hand closes round in the `grip` clip (the header):
        (a point on its axis at the middle of the knuckles' span, its unit direction from the
        index's knuckle toward the little finger's, its radius: the nearest the fist's skin comes
        to the axis, and the span's length between those two knuckles)."""
        fingers = ("index", "middle", "ring", "pinky", "thumb")
        hand = [f"hand_{side}"] + [f"{f}_0{n}_{side}" for f in fingers for n in (1, 2, 3)]
        knuckles = [self.joint[f"{f}_01_{side}"] for f in ("index", "middle", "ring", "pinky")]
        middle = tuple(sum(k[i] for k in knuckles) / 4.0 for i in range(3))
        along = _unit(_sub(knuckles[3], knuckles[0]))
        span = [_dot(_sub(k, middle), along) for k in knuckles]
        lo, hi = min(span), max(span)
        # Two directions across the haft.
        e1 = _unit(_cross(along, (0.0, 0.0, 1.0)))
        e2 = _cross(along, e1)
        ring = []
        for p, n in self.posed_skin("grip", hand):
            d = _sub(p, middle)
            if lo <= _dot(d, along) <= hi:
                ring.append((_dot(d, e1), _dot(d, e2), _dot(n, e1), _dot(n, e2)))
        if len(ring) < 16:
            raise ValueError(f"the {side} hand has no skin between its knuckles in the grip")

        def held(u, v):
            """The nearest skin to the line through (u, v), or None where the line is inside the
            hand (its nearest skin faces away from it) or skin does not close round it in every
            sector."""
            near = [math.inf] * SECTORS
            least = (math.inf, 0.0)
            for a, b, na, nb in ring:
                du, dv = a - u, b - v
                d = math.hypot(du, dv)
                least = min(least, (d, -(na * du + nb * dv)))
                k = int((math.atan2(dv, du) + math.pi) / (2.0 * math.pi) * SECTORS) % SECTORS
                near[k] = min(near[k], d)
            if least[1] <= 0.0 or max(near) > least[0] + ENCLOSE:
                return None
            return least[0]

        cu = sum(r[0] for r in ring) / len(ring)
        cv = sum(r[1] for r in ring) / len(ring)
        best = (-1.0, cu, cv)
        for step, reach in ((0.002, 0.05), (0.0002, 0.003)):
            centre = best[1:]
            count = int(round(reach / step))
            for i in range(-count, count + 1):
                for j in range(-count, count + 1):
                    u, v = centre[0] + i * step, centre[1] + j * step
                    r = held(u, v)
                    if r is not None and r > best[0]:
                        best = (r, u, v)
        if best[0] < 0.0:
            raise ValueError(f"the {side} hand's grip closes round no line along its knuckles")
        r, u, v = best
        mid = (lo + hi) / 2.0
        point = tuple(middle[i] + e1[i] * u + e2[i] * v + along[i] * mid for i in range(3))
        return point, along, r, hi - lo

    def haft_frame(self, side, turn=0.0):
        """The `side` hand's haft as a frame for a piece held in it: (origin, x, y, z, radius,
        skin). The origin is the haft's point (`haft`) and z its direction from the index toward
        the little finger; y points across it from the axis to the knuckles' middle, turned `turn`
        radians about z (toward x); x = y cross z. `skin` is the gripped hand's skin (the hand,
        its fingers and thumb, and the forearm) as [(x, y, z)] in that frame."""
        centre, along, radius, _ = self.haft(side)
        fingers = ("index", "middle", "ring", "pinky", "thumb")
        knuckles = [self.joint[f"{f}_01_{side}"] for f in ("index", "middle", "ring", "pinky")]
        middle = tuple(sum(k[i] for k in knuckles) / 4.0 for i in range(3))
        out = _sub(middle, centre)
        out = _unit(_sub(out, tuple(along[i] * _dot(out, along) for i in range(3))))
        side_way = _cross(out, along)
        c, t = math.cos(turn), math.sin(turn)
        y = tuple(out[i] * c + side_way[i] * t for i in range(3))
        x = _cross(y, along)
        bones = [f"hand_{side}", f"lowerarm_{side}"] + [f"{f}_0{n}_{side}" for f in fingers
                                                       for n in (1, 2, 3)]
        skin = []
        for p, _ in self.posed_skin("grip", bones):
            d = _sub(p, centre)
            skin.append((_dot(d, x), _dot(d, y), _dot(d, along)))
        return centre, x, y, along, radius, skin

    def region_ids(self, covers):
        """The ids of the regions named `covers`, from the names the body's mesh carries."""
        if not covers:
            return set()
        named = self._glb.json["meshes"][0].get("extras", {}).get("regions", [])
        for name in covers:
            if name not in named:
                raise ValueError(f"the body's mesh names no region {name!r} to cover (its "
                                 f"regions: {', '.join(named) or 'none'})")
        return {named.index(name) for name in covers}

    def owned(self, bones, covers=()):
        """The skin's vertices `bones` carry most; with `covers`, only those of its triangles
        outside those regions."""
        if covers:
            points, triangles = self.surface(bones, covers)
            return [points[i] for i in sorted({i for t in triangles for i in t})]
        wanted = set(bones)
        return [p for p, b in self.vertices if b in wanted]

    def surface(self, bones, covers=()):
        """The skin's triangles whose three corners `bones` carry most, at rest in model space, as
        (points, triangles of indices into them): the skin itself, so a piece's vertices can be
        measured against the surface and not only against its vertices. The triangles of the
        regions `covers` names, which the piece hides, are left out."""
        wanted, hidden = set(bones), self.region_ids(covers)
        materials = self._glb.json.get("materials", [])
        points, triangles = [], []
        for prim in self._glb.json["meshes"][0]["primitives"]:
            attrs = prim["attributes"]
            if materials[prim.get("material", 0)].get("alphaMode") == "MASK":
                continue
            if "indices" not in prim:
                continue
            base = len(points)
            owned = []
            names = ("POSITION", "JOINTS_0", "WEIGHTS_0")
            for p, j, w in zip(*(self._glb.accessor(attrs[n]) for n in names)):
                best = max(range(4), key=lambda k: (w[k], -k))
                points.append(_game(p))
                owned.append(self.bones[j[best]] in wanted)
            if hidden:
                for at, region in enumerate(self._glb.accessor(attrs["_REGION"])):
                    owned[at] = owned[at] and int(region[0]) not in hidden
            index = [i[0] for i in self._glb.accessor(prim["indices"])]
            for k in range(0, len(index) - 2, 3):
                a, b, c = index[k], index[k + 1], index[k + 2]
                if owned[a] and owned[b] and owned[c]:
                    triangles.append((base + a, base + b, base + c))
        return points, triangles

    def section(self, z, bones=TRUNK_BONES):
        """The trunk's level ellipse (x, y, z, rx, ry) at height `z`, holding every vertex of
        `bones` within SLAB of it."""
        pts = [p for p in self.owned(bones) if abs(p[2] - z) <= SLAB]
        if len(pts) < 8:
            raise ValueError(f"the body has no trunk at the height {z}")
        xs, ys = [p[0] for p in pts], [p[1] for p in pts]
        cx, cy = (min(xs) + max(xs)) / 2.0, (min(ys) + max(ys)) / 2.0
        rx, ry = (max(xs) - min(xs)) / 2.0, (max(ys) - min(ys)) / 2.0
        grow = max(math.hypot((p[0] - cx) / rx, (p[1] - cy) / ry) for p in pts)
        return (cx, cy, z, rx * grow, ry * grow)

    def band(self, bottom, top, bones=TRUNK_BONES):
        """One level ellipse (x, y, rx, ry) holding every vertex of `bones` between the heights
        `bottom` and `top`, by the same fit as `section`: what a straight band round them wraps."""
        pts = [p for p in self.owned(bones) if bottom <= p[2] <= top]
        if len(pts) < 8:
            raise ValueError(f"the body has too little skin of {bones} between the heights "
                             f"{bottom} and {top} to wrap a band round")
        xs, ys = [p[0] for p in pts], [p[1] for p in pts]
        cx, cy = (min(xs) + max(xs)) / 2.0, (min(ys) + max(ys)) / 2.0
        rx, ry = (max(xs) - min(xs)) / 2.0, (max(ys) - min(ys)) / 2.0
        grow = max(math.hypot((p[0] - cx) / rx, (p[1] - cy) / ry) for p in pts)
        return (cx, cy, rx * grow, ry * grow)

    def hull(self, z, bones=TRUNK_BONES, slab=SLAB):
        """The convex hull [(x, y)] of the skin `bones` carry most within `slab` of the height
        `z`, counter-clockwise seen from above: what a rigid plate laid round the trunk at that
        height must stand outside of, bridging its hollows (a sternum's) and following its
        flanks."""
        pts = sorted(set((p[0], p[1]) for p in self.owned(bones) if abs(p[2] - z) <= slab))
        if len(pts) < 8:
            raise ValueError(f"the body has no trunk at the height {z}")
        return convex_hull(pts)

    def top_of(self, bones):
        """The highest point of the skin `bones` carry most."""
        return max(p[2] for p in self.owned(bones))

    def sections(self, heights, bones=TRUNK_BONES):
        return [self.section(z, bones) for z in heights]

    def brow(self):
        """The brow's height: along the face's profile (the head's skin within 3 cm of the middle,
        its farthest forward in each 5 mm of height), the ridge above the eyes: down from the
        nose's tip into the eyes' hollow, then the farthest forward within RIDGE_REACH above it."""
        pts = [p for p in self.owned(["head"]) if abs(p[0]) < 0.03]
        low = min(p[2] for p in pts)
        steps = int((max(p[2] for p in pts) - low) / 0.005)
        profile = []
        for i in range(steps):
            z = low + i * 0.005
            near = [p[1] for p in pts if abs(p[2] - z) < 0.0025]
            if near:
                profile.append((z, max(near)))
        i = max(range(len(profile)), key=lambda k: (profile[k][1], -k))
        while i + 1 < len(profile) and profile[i + 1][1] <= profile[i][1]:
            i += 1
        hollow = profile[i][0]
        ridge = [(y, -z) for z, y in profile if hollow <= z <= hollow + RIDGE_REACH]
        return -max(ridge)[1]

    def face_profile(self, half, bottom, top, step=0.005):
        """The face's profile between the heights `bottom` and `top`: [(z, y)] every `step`, y the
        farthest forward the head's skin within `half` of the middle reaches within half a step
        of z, where it has skin there."""
        pts = [p for p in self.owned(["head"]) if abs(p[0]) < half and bottom - step <= p[2]]
        profile = []
        for i in range(int(round((top - bottom) / step)) + 1):
            z = bottom + i * step
            near = [p[1] for p in pts if abs(p[2] - z) <= step / 2.0]
            if near:
                profile.append((z, max(near)))
        return profile

    def nose_tip(self):
        """The nose's tip (z, y): the farthest forward the face's profile (within 3 cm of the
        middle) reaches below the brow."""
        brow = self.brow()
        low = min(p[2] for p in self.owned(["head"]))
        return max(self.face_profile(0.03, low, brow), key=lambda zy: (zy[1], zy[0]))

    def ears(self):
        """The ears' top and back (z, y): the head's skin farther than EAR_OUT from the middle and
        behind the eyes' backs, its highest point and its farthest back."""
        if not self.eyes:
            raise ValueError("the body has no eyes to find its ears behind: its glb has no "
                             "primitive whose material is named 'eyes' (bake_body.py names it)")
        eyes_back = min(p[1] for p in self.eyes)
        ear = [p for p in self.owned(["head"]) if abs(p[0]) > EAR_OUT and p[1] < eyes_back]
        if not ear:
            raise ValueError(f"the head has no skin farther than {EAR_OUT} from its middle")
        return max(p[2] for p in ear), min(p[1] for p in ear)

    def nape(self):
        """The lowest the head bone's skin reaches behind the ears within 3 cm of the middle:
        where the neck's skin begins at the back of the skull."""
        _, back = self.ears()
        return min(p[2] for p in self.owned(["head"]) if p[1] < back and abs(p[0]) < 0.03)

    def face_front(self, bottom, top):
        """How far forward (y) the head's skin reaches between the heights `bottom` and `top`,
        within 3 cm of the middle: what a nasal guard must stand in front of."""
        return max(p[1] for p in self.owned(["head"])
                   if abs(p[0]) < 0.03 and bottom <= p[2] <= top)

    def head(self, above):
        """The skull above the height `above` (the brow) as an ellipsoid, its centre at that
        height and its radii in the proportion of the skull's extent, grown until it holds every
        vertex of the head bone above the brow."""
        pts = [p for p in self.owned(["head"]) if p[2] >= above]
        low = [min(p[i] for p in pts) for i in range(3)]
        high = [max(p[i] for p in pts) for i in range(3)]
        centre = ((low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0, above)
        radii = ((high[0] - low[0]) / 2.0, (high[1] - low[1]) / 2.0, high[2] - above)
        grow = max(math.sqrt(sum(((p[i] - centre[i]) / radii[i]) ** 2 for i in range(3)))
                   for p in pts)
        return centre, tuple(r * grow for r in radii)

    def limb(self, bone, child):
        """A limb segment: the bone's two ends and its flesh's radius along it (the farthest of
        its vertices from the line between them)."""
        a, b = self.joint[bone], self.joint[child]
        d = [b[i] - a[i] for i in range(3)]
        length = math.sqrt(sum(c * c for c in d))
        u = [c / length for c in d]
        radius = 0.0
        for p in self.owned([bone]):
            v = [p[i] - a[i] for i in range(3)]
            along = sum(v[i] * u[i] for i in range(3))
            radius = max(radius, math.sqrt(max(0.0, sum(c * c for c in v) - along * along)))
        return a, b, radius


def _sub(a, b):
    return tuple(a[i] - b[i] for i in range(3))


def _dot(a, b):
    return sum(a[i] * b[i] for i in range(3))


def _cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _unit(a):
    length = math.sqrt(_dot(a, a))
    return tuple(c / length for c in a)


def convex_hull(points):
    """The convex hull of the sorted, distinct points [(x, y)], counter-clockwise, by the
    monotone chain: no point on a straight run of it is kept."""
    def cross(o, a, b):
        return (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])

    lower, upper = [], []
    for p in points:
        while len(lower) >= 2 and cross(lower[-2], lower[-1], p) <= 0.0:
            lower.pop()
        lower.append(p)
    for p in reversed(points):
        while len(upper) >= 2 and cross(upper[-2], upper[-1], p) <= 0.0:
            upper.pop()
        upper.append(p)
    return lower[:-1] + upper[:-1]


_MEASURED = {}


def _rows(glb, attrs, names):
    """The primitive's vertices as rows of the attributes `names`, in file order, a vertex alike
    in every attribute but `_REGION` to one before it skipped (the header)."""
    columns = [glb.accessor(attrs[name]) for name in names]
    if "_REGION" not in attrs:
        return list(zip(*columns))
    every = [glb.accessor(attrs[name]) for name in sorted(attrs) if name != "_REGION"]
    seen, rows = set(), []
    for at, row in enumerate(zip(*columns)):
        key = tuple(tuple(column[at]) if isinstance(column[at], (list, tuple)) else column[at]
                    for column in every)
        if key not in seen:
            seen.add(key)
            rows.append(row)
    return rows


def measures(name):
    """The real body `name`'s measures, from `assets/meshes/body_<name>.glb`; refused unless the
    running script declares that glb on a `# bake-input:` line, so the bake's record names it."""
    relative = f"assets/meshes/body_{name}.glb"
    if relative not in declared_inputs():
        raise ValueError(f"the script reads {relative} but does not declare it: bake a piece for "
                         f"this body through its own script, gear_<item>.{name}.py, which does")
    if name not in _MEASURED:
        _MEASURED[name] = Measures(os.path.join(ROOT, *relative.split("/")))
    return _MEASURED[name]


def declared_inputs():
    """The repository paths the running script (Blender's `--python <script>`, else Python's own
    script) declares on its `# bake-input:` lines."""
    script = sys.argv[sys.argv.index("--python") + 1] if "--python" in sys.argv else sys.argv[0]
    with open(script, encoding="utf-8") as source:
        lines = [line.strip() for line in source]
    return [line[len(BAKE_INPUT):].strip() for line in lines if line.startswith(BAKE_INPUT)]


def _body_part(file_name):
    """The body a file's name names: `gear_<item>.<body>.<ext>` names `<body>`, a name with no
    second dot-part the mannequin ("human")."""
    parts = os.path.basename(file_name).split(".")
    if len(parts) == 2:
        return "human"
    if len(parts) == 3 and parts[1]:
        return parts[1]
    raise ValueError(f"{os.path.basename(file_name)} is not <name>.<ext> or <name>.<body>.<ext>")


def fitted_body(out_path):
    """The body a gear bake fits, named by its output's file name (`gear_<item>.<body>.glb`; no
    body part is the mannequin), so the file's name is the only switch. Refused unless the
    running script's own name names the same body: a body's piece is baked by its own script."""
    body = _body_part(out_path)
    script = sys.argv[sys.argv.index("--python") + 1] if "--python" in sys.argv else sys.argv[0]
    by_script = _body_part(script)
    if body != by_script:
        through = "gear_<item>.py" if body == "human" else f"gear_<item>.{body}.py"
        raise ValueError(f"{os.path.basename(out_path)} is a piece for the body {body!r} but "
                         f"{os.path.basename(script)} bakes for {by_script!r}: name the output "
                         f"for the script's body, or bake through {through}")
    return body
