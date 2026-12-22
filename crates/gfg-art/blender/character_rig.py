# Fits a body's existing skeleton to a generated character standing in an A pose, and skins it:
# where each bone lies in the sculpt, each vertex's weights, and the vertices brought to the
# body's own rest, so the character walks by the clips the body already has. Used by
# bake_character.py inside Blender (numpy and mathutils' BVHTree); everything is in the game's
# model space (metres, Z up, front +Y, so the figure's left is -X).
#
# A sculpt drawn over a body's A pose has that body's trunk and legs but its own arms, so the
# trunk is taken as the body's, moved to the sculpt's depth at the waist, and the limbs are measured:
#   - the arm: the fingertip is the vertex farthest down and out; the wrist and knuckles are the
#     centres of slices across the arm at the body's own proportions from the tip to the
#     shoulder; the elbow lies on the forearm's line carried on past the slices a cape may cover;
#   - the hand is then turned and moved onto the body's hand by nearest points (`_hand_fit`),
#     which settles its roll, that no centre line shows;
#   - the ankle is the centre of a slice above the foot, and the knee follows half its offset.
# Each bone's place is a map T from the body's rest to the sculpt (its joint moved, its direction
# turned by the least turn from its parent's, stretched along itself to the sculpt's length);
# bones with no measure of their own take their parent's map.
#
# Weights are the posed body's at the nearest point of its skin, then spread over the mesh: a
# vertex on the skin keeps its own, one standing off it (a cape, a skirt) takes more of its
# neighbours', so cloth between two limbs bends between them. At most four bones a vertex.
# Rest positions are each vertex carried back through its bones' maps, blended by its weights.

import numpy as np
from mathutils import Vector
from mathutils.bvhtree import BVHTree

# The A pose the drawings are made over: the right side's directions (the left mirrors x).
UPPER_ARM, FOREARM, HAND = (0.72, 0.0, -0.70), (0.70, 0.06, -0.71), (0.66, 0.06, -0.75)
THIGH, CALF = (0.13, 0.02, -1.0), (0.10, -0.04, -1.0)
# How far off the skin a vertex must stand to be wholly cloth, and how long weights spread.
CLOTH_M = 0.06
SPREAD_STEPS = 240


def unit(v):
    return np.asarray(v, float) / np.linalg.norm(v)


def turn(a, b):
    """The least rotation (3x3) taking direction `a` to `b`."""
    a, b = unit(a), unit(b)
    v, c = np.cross(a, b), float(a @ b)
    k = np.array([[0, -v[2], v[1]], [v[2], 0, -v[0]], [-v[1], v[0], 0]])
    return np.eye(3) + k + k @ k / (1.0 + c)


class Map:
    """x -> linear @ x + move, with the rotation kept apart from the stretch."""

    def __init__(self, rotation, linear, move):
        self.rotation, self.linear, self.move = rotation, linear, move

    def at(self, p):
        return self.linear @ p + self.move


class Body:
    """A body's far mesh and rest joints, from its glb (`body_dims._Glb`)."""

    def __init__(self, glb):
        g, self.glb = glb.json, glb
        skin, nodes = g["skins"][0], g["nodes"]
        names = [nodes[j]["name"] for j in skin["joints"]]
        turn_up = np.array([[1, 0, 0], [0, 0, -1], [0, 1, 0]], float)
        joints = {}
        for name, m in zip(names, glb.accessor(skin["inverseBindMatrices"])):
            rest = np.linalg.inv(np.array(m).reshape(4, 4).T)
            joints[name] = turn_up @ rest[:3, 3]
        near = set(skin.get("extras", {}).get("near", ()))
        self.names, self.joints = names, joints
        self.far = [i for i, n in enumerate(names) if n not in near]
        node_of = {n["name"]: i for i, n in enumerate(nodes)}
        above = {c: i for i, n in enumerate(nodes) for c in n.get("children", ())}
        self.parent = {}
        for name in names:
            up = above.get(node_of[name])
            while up is not None and nodes[up].get("name") not in joints:
                up = above.get(up)
            self.parent[name] = nodes[up]["name"] if up is not None else None
        points, weights, faces, base = [], [], [], 0
        for prim in g["meshes"][0]["primitives"]:
            a = prim["attributes"]
            p = np.array(glb.accessor(a["POSITION"])) @ turn_up.T
            j = np.array(glb.accessor(a["JOINTS_0"]), int)
            w = np.array(glb.accessor(a["WEIGHTS_0"]), float)
            full = np.zeros((len(p), len(names)))
            np.add.at(full, (np.arange(len(p))[:, None], j), w)
            points.append(p)
            weights.append(full / full.sum(1, keepdims=True))
            faces.append(np.array(glb.accessor(prim["indices"]), int).reshape(-1, 3) + base)
            base += len(p)
        self.points, self.weights = np.concatenate(points), np.concatenate(weights)
        self.faces = np.concatenate(faces)

    def ordered(self):
        """Bone names, parents first."""
        done, out = {None}, []
        while len(out) < len(self.names):
            for n in self.names:
                if n not in done and self.parent[n] in done:
                    done.add(n)
                    out.append(n)
        return out

    def posed(self, maps):
        """The body's skin with each bone moved by its map."""
        return blended(self.points, self.weights, [maps[n] for n in self.names])


def blended(points, weights, maps):
    out = np.zeros_like(points)
    for k, m in enumerate(maps):
        w = weights[:, k]
        on = w > 0
        if on.any():
            out[on] += w[on, None] * (points[on] @ m.linear.T + m.move)
    return out


def _slice(points, tip, along, distance, half=0.02, reach=0.11):
    """The middle of the slice across a limb `distance` back from `tip`."""
    middle = tip - along * distance
    for _ in range(4):
        d = points - middle
        t = d @ along
        near = (np.abs(t) < half) & (np.linalg.norm(d - np.outer(t, along), axis=1) < reach)
        if near.sum() < 8:
            raise ValueError(f"no limb {distance:.3f} m back from the fingertip")
        cut = points[near]
        middle = (cut.min(0) + cut.max(0)) * 0.5 if near.sum() < 40 else np.array(
            [np.percentile(cut[:, i], (3, 97)).mean() for i in range(3)])
        middle = middle - along * ((middle - (tip - along * distance)) @ along)
    return middle


def _aimed(parent, joint, child, at, to, along_only=True):
    """The map putting rest `joint` at `at` and rest `child` at `to`, turned least from its
    parent's turn, stretched along the bone."""
    rest = child - joint
    rotation = turn(parent.rotation @ rest, to - at) @ parent.rotation
    ratio = np.linalg.norm(to - at) / np.linalg.norm(rest)
    axis = unit(rest)
    stretch = np.eye(3) + (ratio - 1.0) * np.outer(axis, axis) if along_only else \
        np.eye(3) * ratio
    linear = rotation @ stretch
    return Map(rotation, linear, at - linear @ joint)


def _hand_fit(body, side, start, sculpt, wrist, along):
    """`start` turned and moved so the body's hand lies in the sculpt's: nearest points, a few
    rounds, the wrist held near its slice."""
    keys = [i for i, n in enumerate(body.names)
            if n.endswith("_" + side) and n.split("_")[0] in
            ("hand", "index", "middle", "ring", "pinky", "thumb")]
    mine = body.points[body.weights[:, keys].sum(1) > 0.9]
    theirs = sculpt[(sculpt - wrist) @ along > 0.0]
    theirs = theirs[np.linalg.norm(theirs - wrist, axis=1) < 0.3]
    theirs = theirs[:: max(1, len(theirs) // 1500)]
    now = start
    for _ in range(40):
        moved = mine @ now.linear.T + now.move
        gaps = ((theirs[:, None, :] - moved[None, :, :]) ** 2).sum(2)
        a = np.concatenate([moved[gaps.argmin(1)], moved, np.repeat(
            [now.at(body.joints["hand_" + side])], len(moved) // 2, 0)])
        b = np.concatenate([theirs, theirs[gaps.argmin(0)], np.repeat(
            [wrist], len(moved) // 2, 0)])
        ca, cb = a.mean(0), b.mean(0)
        u, _, vt = np.linalg.svd((a - ca).T @ (b - cb))
        fix = np.diag([1, 1, np.sign(np.linalg.det(vt.T @ u.T))])
        r = vt.T @ fix @ u.T
        now = Map(r @ now.rotation, r @ now.linear, r @ now.move + cb - r @ ca)
    moved = mine @ now.linear.T + now.move
    gaps = np.sqrt(((theirs[:, None, :] - moved[None, :, :]) ** 2).sum(2).min(1))
    return now, float(gaps.mean())


def _trunk_depth(skin, sculpt, joints):
    """How far forward of the body's trunk the sculpt's stands: the middle of the waist's front
    and back, where clothes lie closest, on each. A cloak or a pack over the waist hides its
    back, so a character wearing one gives its own depth."""
    z = joints["spine_01"][2] + 0.4 * (joints["spine_03"][2] - joints["spine_01"][2])
    middles = []
    for points in (skin, sculpt):
        cut = points[(np.abs(points[:, 2] - z) < 0.03) & (np.abs(points[:, 0]) < 0.07)]
        middles.append((cut[:, 1].min() + cut[:, 1].max()) / 2)
    return middles[1] - middles[0]


def fitted(body, sculpt, depth=None, shin=0.17):
    """Each bone's map from the body's rest to the sculpt's pose, and what was measured."""
    j, notes = body.joints, {}
    own, here = {}, {}
    legs = {}
    for side, x in (("l", -1.0), ("r", 1.0)):
        flip = np.array([x, 1, 1])
        hip, knee, ankle = (j[f"{b}_{side}"] for b in ("thigh", "calf", "foot"))
        k = hip + unit(np.array(THIGH) * flip) * np.linalg.norm(knee - hip)
        a = k + unit(np.array(CALF) * flip) * np.linalg.norm(ankle - knee)
        # The slice sits above the ankle, clear of the foot's length, and below any hem.
        z = shin
        cut = sculpt[(np.abs(sculpt[:, 2] - z) < 0.015) & (sculpt[:, 0] * x > 0)]
        if len(cut) < 8:
            raise ValueError("no shin over the " + side + " foot")
        body_ankle = a + (k - a) * ((z - a[2]) / (k[2] - a[2]))
        skin = body.points[(np.abs(body.points[:, 2] - z) < 0.02) & (body.points[:, 0] * x > 0)]
        rest_on = ankle + (knee - ankle) * ((z - ankle[2]) / (knee[2] - ankle[2]))
        off = (cut.min(0) + cut.max(0)) / 2 - (body_ankle + (skin.min(0) + skin.max(0)) / 2 - rest_on)
        off[2] = 0.0
        legs[side] = (hip, k, a, off)
    depth = np.array([0.0, _trunk_depth(body.points, sculpt, j) if depth is None else depth, 0.0])
    notes["depth"] = depth[1]
    root = Map(np.eye(3), np.eye(3), depth)
    for side, x in (("l", -1.0), ("r", 1.0)):
        flip = np.array([x, 1, 1])
        hip, k, a, off = legs[side]
        here["thigh_" + side] = hip + depth
        here["calf_" + side] = k + (depth + off) / 2
        here["foot_" + side] = np.array([a[0] + off[0], a[1] + off[1], j["foot_" + side][2]])
        notes["ankle_" + side] = off[:2]
        shoulder = j["upperarm_" + side] + depth
        lengths = [np.linalg.norm(j[b + "_" + side] - j[c + "_" + side]) for b, c in
                   (("upperarm", "lowerarm"), ("lowerarm", "hand"), ("hand", "middle_01"))]
        fingers = np.linalg.norm(body.points - j["middle_01_" + side], axis=1)
        reach = fingers[body.weights[:, body.names.index("middle_03_" + side)] > 0.5].max()
        whole = sum(lengths) + reach
        out = unit(np.array([x * 0.6, 0.0, -0.8]))
        arm = sculpt[(sculpt[:, 0] * x > 0.28) & (sculpt[:, 2] > 0.6)]
        tip = arm[(arm @ out).argmax()]
        for _ in range(3):
            along = unit(tip - shoulder)
            tip = arm[(arm @ along).argmax()]
        size = np.linalg.norm(tip - shoulder) / whole
        wrist = _slice(arm, tip, along, size * (reach + lengths[2]))
        knuckle = _slice(arm, tip, along, size * reach)
        mid = _slice(arm, tip, along, size * (reach + lengths[2] + lengths[1] * 0.55))
        line = unit(mid - wrist)
        elbow = wrist + line * size * lengths[1]
        # No farther out than a straight arm would put it.
        back = np.linalg.norm(elbow - shoulder) / (size * lengths[0])
        notes["arm_" + side] = (size, back)
        here.update({f"upperarm_{side}": shoulder, f"lowerarm_{side}": elbow,
                     f"hand_{side}": wrist, f"middle_01_{side}": knuckle})
    aims = {b: c for b, c in (("upperarm", "lowerarm"), ("lowerarm", "hand"),
                              ("thigh", "calf"), ("calf", "foot"))}
    for name in body.ordered():
        parent = own.get(body.parent[name], root)
        part, side = name.rsplit("_", 1) if name[-2:] in ("_l", "_r") else (name, "")
        if side and part in aims:
            child = f"{aims[part]}_{side}"
            own[name] = _aimed(parent, j[name], j[child], here[name], here[child])
        elif side and part == "hand":
            child = "middle_01_" + side
            start = _aimed(parent, j[name], j[child], here[name], here[child], along_only=False)
            along = unit(here[child] - here[name])
            own[name], gap = _hand_fit(body, side, start, sculpt, here[name], along)
            notes["hand_gap_" + side] = gap
        elif side and part == "foot":
            own[name] = Map(np.eye(3), np.eye(3), here[name] - j[name])
        else:
            own[name] = parent
    return own, notes


def weights_for(points, faces, body, maps):
    """The weights of each vertex over the body's far bones (at most four each), and how far each
    stood from the posed body's skin."""
    posed = body.posed(maps)
    tree = BVHTree.FromPolygons([Vector(p) for p in posed], [tuple(f) for f in body.faces.tolist()])
    start = np.zeros((len(points), len(body.names)))
    away = np.zeros(len(points))
    for i, p in enumerate(points):
        spot, _, face, gap = tree.find_nearest(Vector(p))
        a, b, c = body.faces[face]
        pa, pb, pc = posed[a], posed[b], posed[c]
        area = np.cross(pb - pa, pc - pa)
        size = float(area @ area)
        q = np.array(spot)
        if size < 1e-18:
            share = np.array([1.0, 0.0, 0.0])
        else:
            u = float(np.cross(pc - pb, q - pb) @ area) / size
            v = float(np.cross(pa - pc, q - pc) @ area) / size
            share = np.clip([u, v, 1.0 - u - v], 0.0, 1.0)
            share /= share.sum()
        start[i] = share @ body.weights[[a, b, c]]
        away[i] = gap
    edges = np.unique(np.sort(np.concatenate([faces[:, [0, 1]], faces[:, [1, 2]],
                                              faces[:, [2, 0]]]), axis=1), axis=0)
    source = np.concatenate([edges[:, 0], edges[:, 1]])
    target = np.concatenate([edges[:, 1], edges[:, 0]])
    order = np.argsort(target, kind="stable")
    source, target = source[order], target[order]
    first = np.flatnonzero(np.r_[True, target[1:] != target[:-1]])
    count = np.diff(np.r_[first, len(target)])[:, None]
    loose = np.clip(away / CLOTH_M, 0.0, 1.0)[:, None]
    # Skin keeps nearly its own; cloth far off it takes its neighbours' almost wholly.
    keep = (1.0 - loose) ** 2 * 0.25 + 0.002
    used = np.flatnonzero(start.max(0) > 0)
    w = start[:, used]
    own = w.copy()
    for _ in range(SPREAD_STEPS):
        w = keep * own + (1.0 - keep) * (np.add.reduceat(w[source], first, axis=0) / count)
    top = np.argsort(-w, axis=1, kind="stable")[:, :4]
    value = np.take_along_axis(w, top, 1)
    value[value < 0.01] = 0.0
    value /= value.sum(1, keepdims=True)
    return used[top], value, away


def to_rest(points, normals, tangents, joints, weights, body, maps):
    """Points, normals and tangents carried from the sculpt's pose to the body's rest."""
    out, n_out, t_out = np.zeros_like(points), np.zeros_like(normals), np.zeros_like(tangents)
    for k, name in enumerate(body.names):
        w = np.where(joints == k, weights, 0.0).sum(1)
        on = w > 0
        if not on.any():
            continue
        m = maps[name]
        back = np.linalg.inv(m.linear)
        out[on] += w[on, None] * ((points[on] - m.move) @ back.T)
        n_out[on] += w[on, None] * (normals[on] @ m.linear)
        t_out[on] += w[on, None] * (tangents[on] @ back.T)
    n_out /= np.maximum(np.linalg.norm(n_out, axis=1, keepdims=True), 1e-9)
    t_out -= n_out * (t_out * n_out).sum(1, keepdims=True)
    t_out /= np.maximum(np.linalg.norm(t_out, axis=1, keepdims=True), 1e-9)
    return out, n_out, t_out
