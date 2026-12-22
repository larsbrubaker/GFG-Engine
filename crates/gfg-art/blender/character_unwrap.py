# Lays a generated character's reduced mesh out on its texture as a few whole charts. A direction
# projection on a sculpt cuts every fold into islands of its own, thousands of them, each with
# a margin the texture pays for; here the charts are grown on the surface instead:
#   - each face takes the axis its smoothed normal leans to most, then for some rounds the one its
#     neighbours (by shared edge length) and its own lean favour together, so a border runs round
#     a limb and not round each wrinkle;
#   - each connected patch of one axis is a chart, and a chart of few faces joins the
#     neighbour it shares the longest border with;
#   - a sculpt's cloth is full of small handles (tunnels under a fold), and a surface with one
#     cannot lie flat: each chart is cut open along its handles, within itself, until it is a disc;
#   - character_flat.py lays each disc flat at its true size, no triangle turned over. One that lies
#     over itself, or is shrunk far below its size, is at fault: the fewest patches that free it
#     (one of each two that overlap) are cut out with those round them as charts of their own,
#     a chart mostly at fault is halved across its longest extent, and a small one parted by
#     its faces' directions, until none is;
#   - each small chart is then joined back to a neighbour wherever the two still lie flat as one.
# Then each chart is scaled by the share asked for it (a face is seen closest) and
# all are packed by their outlines. Everything is in a fixed order, so the same mesh gives the
# same layout. `tangents` are those the normal map is baked in, summed in a fixed order too: Blender
# sums its own on many threads, and their last bits differ from run to run. Used by
# bake_character.py inside Blender.

import bpy
import numpy as np

import bake_detail as bd
import character_flat

SMOOTH_STEPS, VOTE_STEPS = 30, 30
# How much a face's neighbours weigh against its own lean when it takes an axis.
NEIGHBOURS = 1.5
FEWEST_FACES = 60
# A chart of more is halved before it is laid flat (its solve grows with the cube of them).
MOST_FACES = 1500
ROUNDS = 12
# A chart no larger is parted by direction, not cut out again.
CRUMPLE_FACES = 40
# How many rings of faces round a patch at fault are cut out with it.
RINGS = 2
# A chart of fewer is tried as one with its neighbours at the end.
SMALL_FACES = 150
# A face laid at less than this share of its area has too few texels.
SHRUNK = 0.04
MARGIN = 0.0012
# The side of the square an overlap is looked for on, and how much of it a layout fills.
CHECK_SIDE, FILLED = 1024, 0.65
AXES = np.array([[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]], float)


def _read(items, what, width, kind):
    flat = np.empty(len(items) * width, kind)
    items.foreach_get(what, flat)
    return flat.reshape(-1, width)


def _smoothed(points, faces, steps):
    a = np.concatenate([faces[:, 0], faces[:, 1], faces[:, 2]])
    b = np.concatenate([faces[:, 1], faces[:, 2], faces[:, 0]])
    n = len(points)
    degree = np.maximum(np.bincount(np.r_[a, b], minlength=n), 1)[:, None]
    for _ in range(steps):
        total = np.stack([np.bincount(np.r_[a, b], points[np.r_[b, a], i], n)
                          for i in range(3)], 1)
        points = 0.5 * points + 0.5 * total / degree
    return points


def _normals(points, faces):
    n = np.cross(points[faces[:, 1]] - points[faces[:, 0]],
                 points[faces[:, 2]] - points[faces[:, 0]])
    return n / np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-12)


def _pairs(points, faces):
    """The pairs of faces sharing an edge, that edge's vertices and its length."""
    corner = np.concatenate([faces[:, [0, 1]], faces[:, [1, 2]], faces[:, [2, 0]]])
    owner = np.tile(np.arange(len(faces)), 3)
    corner = np.sort(corner, axis=1)
    order = np.lexsort((owner, corner[:, 1], corner[:, 0]))
    corner, owner = corner[order], owner[order]
    same = np.flatnonzero((corner[1:] == corner[:-1]).all(1))
    edge = corner[same]
    return owner[same], owner[same + 1], edge, np.linalg.norm(
        points[edge[:, 0]] - points[edge[:, 1]], axis=1)


def _connected(label, a, b):
    """Each face's chart, numbered from zero: the connected patches of one label."""
    joined = label[a] == label[b]
    a, b = a[joined], b[joined]
    chart = np.arange(len(label))
    while True:
        new = chart.copy()
        np.minimum.at(new, a, chart[b])
        np.minimum.at(new, b, chart[a])
        new = new[new]
        if (new == chart).all():
            return np.unique(chart, return_inverse=True)[1]
        chart = new


def _merged(chart, a, b, length):
    """`chart` with every chart of fewer than FEWEST_FACES joined to the neighbour it shares
    most border with, the smallest first."""
    count = np.bincount(chart).astype(float)
    border = [dict() for _ in count]
    across = chart[a] != chart[b]
    for p, q, size in zip(chart[a[across]].tolist(), chart[b[across]].tolist(),
                          length[across].tolist()):
        border[p][q] = border[p].get(q, 0.0) + size
        border[q][p] = border[q].get(p, 0.0) + size
    into = np.arange(len(count))
    while True:
        small = [(count[k], k) for k in np.flatnonzero((count > 0) & (count < FEWEST_FACES))
                 if border[k]]
        if not small:
            break
        _, k = min(small)
        to = max(border[k].items(), key=lambda item: (item[1], -item[0]))[0]
        for other, size in border[k].items():
            del border[other][k]
            if other != to:
                border[to][other] = border[to].get(other, 0.0) + size
                border[other][to] = border[other].get(to, 0.0) + size
        border[k] = {}
        count[to] += count[k]
        count[k] = 0
        into[into == k] = to
    return np.unique(into[chart], return_inverse=True)[1]


def _opened(chart, a, b, edge, held):
    """Which edges to cut within the charts so that each is a disc. A tree of faces is grown over
    each chart from its first; the edges it never crosses hold every handle's loop, and those of
    them that end nowhere are taken away one after another, which leaves only the loops and what
    joins them to the border. `held` says which vertices are on a border `a` and `b` do not show."""
    across = chart[a] != chart[b]
    beside = [[] for _ in chart]
    for k in np.flatnonzero(~across).tolist():
        beside[a[k]].append((int(b[k]), k))
        beside[b[k]].append((int(a[k]), k))
    crossed = np.zeros(len(a), bool)
    seen = np.zeros(len(chart), bool)
    for start in np.unique(chart, return_index=True)[1].tolist():
        seen[start] = True
        reached = [start]
        for face in reached:
            for other, k in beside[face]:
                if not seen[other]:
                    seen[other] = crossed[k] = True
                    reached.append(other)
    cut = ~crossed
    at = [[] for _ in held]
    for k in np.flatnonzero(cut).tolist():
        for v in edge[k].tolist():
            at[v].append(k)
    degree = np.array([len(edges) for edges in at]) + 2 * held
    ends = np.flatnonzero(degree == 1).tolist()
    while ends:
        v = ends.pop()
        for k in at[v]:
            if cut[k] and not across[k]:
                cut[k] = False
                for w in edge[k].tolist():
                    degree[w] -= 1
                    if degree[w] == 1:
                        ends.append(w)
    return cut


def _in_edit(obj, *steps):
    bd._only(obj)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.select_all(action="SELECT")
    for step in steps:
        step()
    bpy.ops.object.mode_set(mode="OBJECT")


def _uvs(obj):
    uv = _read(obj.data.uv_layers.active.data, "uv", 2, np.float32)
    return uv.astype(float).reshape(-1, 3, 2)


def covered(p):
    """How many faces cover each texel, for the triangles `p` laid in texels from zero up, and
    which pairs of faces share one."""
    wide, high = np.ceil(p.max((0, 1))).astype(int) + 1
    hits = np.zeros((high, wide), np.int32)
    seen = np.full((high, wide), -1, np.int64)
    pairs = set()
    lows = np.ceil(p.min(1) - 0.5).astype(int)
    highs = np.floor(p.max(1) - 0.5).astype(int)
    for k in range(len(p)):
        (x0, y0), (x1, y1) = lows[k], highs[k]
        if x1 < x0 or y1 < y0:
            continue
        a, b, c = p[k]
        area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
        if abs(area) < 1e-12:
            continue
        x = np.arange(x0, x1 + 1)[None, :] + 0.5
        y = np.arange(y0, y1 + 1)[:, None] + 0.5
        u = ((b[0] - x) * (c[1] - y) - (b[1] - y) * (c[0] - x)) / area
        v = ((c[0] - x) * (a[1] - y) - (c[1] - y) * (a[0] - x)) / area
        inside = (u > 1e-6) & (v > 1e-6) & (u + v < 1.0 - 1e-6)
        if inside.any():
            spot = seen[y0:y1 + 1, x0:x1 + 1]
            twice = spot[inside & (spot >= 0)]
            pairs.update((other, k) for other in twice.tolist())
            spot[inside] = k
            hits[y0:y1 + 1, x0:x1 + 1] += inside
    return hits, np.array(sorted(pairs), np.int64).reshape(-1, 2)


def _areas(p):
    """The signed area of each triangle of `p`."""
    e, f = p[:, 1] - p[:, 0], p[:, 2] - p[:, 0]
    return 0.5 * (e[:, 0] * f[:, 1] - e[:, 1] * f[:, 0])


def _halved(mine, middle):
    """Which of the faces `mine` lie past the middle of their longest extent."""
    spread = middle[mine] - middle[mine].mean(0)
    t = spread @ np.linalg.eigh(spread.T @ spread)[1][:, 2]
    return t > np.median(t)


def _capped(chart, a, b, length, middle):
    """`chart` with every chart of more than MOST_FACES halved until none is."""
    while True:
        large = np.flatnonzero(np.bincount(chart) > MOST_FACES)
        if not len(large):
            return chart
        half = np.zeros(len(chart), np.int64)
        for k in large.tolist():
            mine = np.flatnonzero(chart == k)
            half[mine[_halved(mine, middle)]] = 1
        chart = _merged(_connected(chart * 2 + half, a, b), a, b, length)


def _parted(chart, bad, a, b, middle, facing):
    """`chart` with the charts holding a face of `bad` parted, as the header says."""
    label = chart * 8
    near = bad.copy()
    for _ in range(RINGS):
        wide = near.copy()
        wide[a[near[b]]] = True
        wide[b[near[a]]] = True
        near = wide & np.isin(chart, chart[bad])
    for k in np.unique(chart[bad]).tolist():
        mine = np.flatnonzero(chart == k)
        if len(mine) <= CRUMPLE_FACES:
            own = facing[mine].argmax(1)
            if (own == own[0]).all():
                own = np.arange(len(mine)) * 2 // len(mine)
            label[mine] += own + 1
        elif 3 * near[mine].sum() > len(mine):
            label[mine[_halved(mine, middle)]] += 7
        else:
            label[mine[near[mine]]] += 7
    return _connected(label, a, b)


def _freeing(chart, bad, pairs, a, b):
    """The faces to cut out: those of `bad`, and of the connected patches that lie over one another
    (`pairs` of faces) the fewest faces that leave no two of them so."""
    over = np.zeros(len(chart), bool)
    over[pairs.reshape(-1)] = True
    patch = _connected(np.where(over, -1 - chart, np.arange(len(chart))), a, b)
    count = np.bincount(patch)
    beside = {}
    for p, q in np.unique(patch[pairs], axis=0).tolist():
        beside.setdefault(p, set()).add(q)
        beside.setdefault(q, set()).add(p)
    out = set(np.unique(patch[bad & over]).tolist())
    while True:
        left = [(len(others - out) / count[p], -p) for p, others in beside.items()
                if p not in out and others - out]
        if not left:
            return bad | (over & np.isin(patch, sorted(out)))
        out.add(-max(left)[1])


def _laid(points, faces, chart, a, b, edge, density, known, held=None):
    """Every face's corners laid flat, chart by chart about zero, in texels at `density` a metre,
    the faces shrunk too far and the pairs that overlap. A chart in `known` is not solved again."""
    held = np.zeros(len(points), bool) if held is None else held
    point = character_flat.welded(faces, a, b, edge, ~_opened(chart, a, b, edge, held))
    flat, bad, pairs = np.zeros((len(faces), 3, 2)), np.zeros(len(faces), bool), []
    order = np.argsort(chart, kind="stable")
    for mine in np.split(order, np.cumsum(np.bincount(chart))[:-1]):
        key = mine.tobytes()
        if key not in known:
            own = np.unique(point[mine], return_inverse=True)[1].reshape(-1, 3)
            at = points[faces[mine]]
            p = character_flat.flattened(at, own)[own] * density
            real = np.linalg.norm(np.cross(at[:, 1] - at[:, 0], at[:, 2] - at[:, 0]), axis=1) / 2
            p -= p.min((0, 1))
            known[key] = p, ~(_areas(p) > SHRUNK * real * density ** 2), covered(p)[1]
        flat[mine], bad[mine], two = known[key]
        pairs.append(mine[two])
    return flat, bad, np.concatenate(pairs)


def _joined(points, faces, chart, a, b, edge, length, density, known):
    """`chart` with every small chart joined, the smallest first, to the neighbour of the longest
    shared border with which it still lies flat."""
    chart = chart.copy()
    tried = set()
    while True:
        count = np.bincount(chart)
        across = chart[a] != chart[b]
        two = np.sort(np.stack([chart[a[across]], chart[b[across]]], 1), axis=1)
        two, which = np.unique(two, axis=0, return_inverse=True)
        border = np.bincount(which.reshape(-1), length[across])
        size = count[two]
        fits = (size.min(1) < SMALL_FACES) & (size.sum(1) <= MOST_FACES)
        order = np.lexsort((-border, size.min(1)))
        used, changed = set(), False
        for k in order[fits[order]].tolist():
            p, q = two[k].tolist()
            if p in used or q in used:
                continue
            mine = np.flatnonzero((chart == p) | (chart == q))
            key = mine.tobytes()
            if key in tried:
                continue
            tried.add(key)
            # The two alone, as a mesh of their own.
            place = np.full(len(faces), -1)
            place[mine] = np.arange(len(mine))
            within = (place[a] >= 0) & (place[b] >= 0)
            held = np.zeros(len(points), bool)
            held[edge[(place[a] >= 0) != (place[b] >= 0)]] = True
            own = {}
            _, bad, over = _laid(points, faces[mine], np.zeros(len(mine), np.int64),
                                 place[a[within]], place[b[within]], edge[within], density, own,
                                 held)
            if not bad.any() and not len(over):
                known[key] = own[np.arange(len(mine)).tobytes()]
                chart[mine] = p
                used.update((p, q))
                changed = True
        chart = np.unique(chart, return_inverse=True)[1]
        if not changed:
            return chart


def tangents(at, vert, normal, uv):
    """Each corner's tangent and bitangent sign by MikkTSpace's rule, which Blender bakes with: the
    directions of rising u of the faces round a point that share its normal, texture coordinate
    and winding, each laid in the normal's plane and weighed by the face's angle there."""
    def unit(v):
        return v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-20)

    def laid(v):
        return unit(v - normal * (v * normal).sum(1, keepdims=True))

    p, t = at.reshape(-1, 3, 3), uv.astype(float).reshape(-1, 3, 2)
    d1, d2, t1, t2 = p[:, 1] - p[:, 0], p[:, 2] - p[:, 0], t[:, 1] - t[:, 0], t[:, 2] - t[:, 0]
    area = t1[:, 0] * t2[:, 1] - t1[:, 1] * t2[:, 0]
    sign = np.repeat(np.where(area > 0, 1.0, -1.0), 3)
    along = unit(t2[:, 1:] * d1 - t1[:, 1:] * d2) * np.sign(area)[:, None]
    ahead = laid((np.roll(p, -1, 1) - p).reshape(-1, 3))
    behind = laid((np.roll(p, 1, 1) - p).reshape(-1, 3))
    angle = np.arccos(np.clip((ahead * behind).sum(1), -1.0, 1.0))
    key = np.c_[vert, np.round(normal * 65536), uv.astype(np.float32).view(np.int32),
                sign].astype(np.int64)
    group = np.unique(key, axis=0, return_inverse=True)[1].reshape(-1)
    share = laid(np.repeat(along, 3, 0)) * angle[:, None]
    total = np.stack([np.bincount(group, share[:, i]) for i in range(3)], 1)[group]
    # A face with no area on the texture has no direction: any in the normal's plane will do.
    lost = np.linalg.norm(total, axis=1) < 1e-9
    total[lost] = ahead[lost]
    return unit(total), sign


def corners(obj):
    """The mesh's points and, corner by corner, their indices, normals, tangents, bitangent signs
    and texture coordinates."""
    mesh = obj.data
    if len(mesh.loops) != 3 * len(mesh.polygons):
        raise ValueError("the reduced mesh is not all triangles")
    points = _read(mesh.vertices, "co", 3, np.float32).astype(float)
    vert = _read(mesh.loops, "vertex_index", 1, np.int32)[:, 0]
    normal = _read(mesh.loops, "normal", 3, np.float32).astype(float)
    uv = _read(mesh.uv_layers.active.data, "uv", 2, np.float32)
    return (points, vert, normal, *tangents(points[vert], vert, normal, uv), uv)


def unwrapped(obj, share):
    """Gives `obj` (triangles only) one set of texture coordinates in charts, each scaled by the
    mean of `share` (one number a vertex); returns the charts, the share of the texture they
    cover, how many faces are still folded or turned over, and the share covered twice."""
    mesh = obj.data
    points = _read(mesh.vertices, "co", 3, np.float32).astype(float)
    faces = _read(mesh.loops, "vertex_index", 1, np.int32).reshape(-1, 3)
    if len(faces) != len(mesh.polygons):
        raise ValueError("the mesh to unwrap is not all triangles")
    a, b, edge, length = _pairs(points, faces)
    lean = _normals(_smoothed(points, faces, SMOOTH_STEPS), faces) @ AXES.T
    label = lean.argmax(1)
    total = np.maximum(np.bincount(a, length, len(faces)) + np.bincount(b, length, len(faces)),
                       1e-12)[:, None]
    for _ in range(VOTE_STEPS):
        vote = np.zeros_like(lean)
        np.add.at(vote, (a, label[b]), length)
        np.add.at(vote, (b, label[a]), length)
        label = (lean + NEIGHBOURS * vote / total).argmax(1)
    chart = _merged(_connected(label, a, b), a, b, length)

    middle, facing = points[faces].mean(1), _normals(points, faces) @ AXES.T
    chart = _capped(chart, a, b, length, middle)
    real = np.linalg.norm(np.cross(points[faces[:, 1]] - points[faces[:, 0]],
                                   points[faces[:, 2]] - points[faces[:, 0]]), axis=1) / 2
    density = CHECK_SIDE * np.sqrt(FILLED / real.sum())
    known = {}
    for turn in range(ROUNDS):
        _, bad, pairs = _laid(points, faces, chart, a, b, edge, density, known)
        print(f"character_unwrap: {chart.max() + 1} charts, {bad.sum()} faces shrunk, "
              f"{len(pairs)} pairs overlap", flush=True)
        if not (bad.any() or len(pairs)) or turn == ROUNDS - 1:
            break
        chart = _parted(chart, _freeing(chart, bad, pairs, a, b), a, b, middle, facing)
    chart = _joined(points, faces, chart, a, b, edge, length, density, known)
    flat, _, _ = _laid(points, faces, chart, a, b, edge, density, known)

    size = np.bincount(chart, share[faces].mean(1) * real) / np.bincount(chart, real)
    flat *= size[chart][:, None, None] / CHECK_SIDE
    # Set apart by whole squares, so no two charts meet before they are packed.
    apart = np.stack([np.arange(len(size)) % 32, np.arange(len(size)) // 32], 1) * 4.0
    while mesh.uv_layers:
        mesh.uv_layers.remove(mesh.uv_layers[0])
    mesh.uv_layers.new(name="UVMap")
    uv = flat + apart[chart][:, None]
    mesh.uv_layers.active.data.foreach_set("uv", uv.astype(np.float32).reshape(-1))
    _in_edit(obj, lambda: bpy.ops.uv.pack_islands(
        rotate=True, rotate_method="ANY", scale=True, margin_method="SCALED", margin=MARGIN,
        shape_method="CONCAVE"))
    uv = _uvs(obj)
    hits, pairs = covered(uv * CHECK_SIDE)
    bad = ~(_areas(uv) > 0)
    bad[pairs.reshape(-1)] = True
    square = CHECK_SIDE ** 2
    return (len(size), float((hits > 0).sum() / square), int(bad.sum()),
            float((hits > 1).sum() / square))
