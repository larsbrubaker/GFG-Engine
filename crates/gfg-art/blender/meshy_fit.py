# Places a generated item on a real body, as its recipe's `fit` says (crates/xrpg-art/src/
# meshy_fit.rs holds the format; Docs/Technical/GEAR_BAKING.md, "The body a piece fits"). Run by
# bake_meshy.py inside a body's own bake script (`bake_meshy.<body>.py`), which names the body's
# glb on a `# bake-input:` line so body_dims.py may measure it and the record goes stale with it.
# The fit's points are in the item's own frame (bake_meshy's `normalised`); everything about the
# body is measured from its mesh (body_dims.py), never typed.
#
# Two steps, either side of the texture bake:
#
# - `drawn_in` (before the bake, on the original and the reduced mesh alike, so the texture still
#   lies on its surface): a held item's handle, between its two ends, is drawn in about its axis,
#   a short length and a turn about the axis at a time (HANDLE_BIN, HANDLE_SECTORS), until its
#   widest there in every direction is the radius of the haft the body's fist closes round
#   (body_dims' `haft`), HANDLE_INSET inside it: an oval grip comes round, so the closed fingers
#   lie on it all round and not in it, and the wrap's ridges keep their share of it. A generated
#   handle is as thick, as tapered and as oval as the model made it; the fist's grip is the
#   body's. Then, when the fit gives a
#   `grip_length_m`, the handle is shortened along its axis to it (`shortened`), the pommel
#   moving in with its shape kept.
# - `placed` (after the bake, on the game mesh alone): a turn, a move and, for a head, the
#   recipe's scale, which leave a tangent-space normal map true.
#   - Held (`hand_r`, `hand_l`): the handle's axis on the haft, toward-the-blade end at the
#     index finger's side, the edge toward the knuckles (body_dims' `haft_frame`), slid along the
#     haft until everything past the handle on the blade's side stands `gap_m` past the fist's
#     skin under it; refused when the far end's parts (a pommel) then reach into the fist, saying
#     by how much. The handle's faces become a material of their own, `<item>_grip`, sharing the
#     item's textures, so the fit test knows the part the fingers close round.
#   - Head: up to +Z, front to +Y, centred across the skull, then the front-to-back place
#     (searched in SEARCH_STEP steps) that lets it sit lowest clear of the head and neck both
#     ways: every vertex of their skin `clear_m` or more outside its surface, and every vertex of
#     it `clear_m` or more outside their skin's surface (body_dims' `surface`), lowered in
#     DROP_STEP steps. A fit may scale it apart along the body's axes (across, forward, up), and
#     name the regions of the body it covers (`covers`), which the game hides under it and which
#     it is not held clear of.
#   - Forearm: its face toward the figure's left square to the left forearm, its top toward the
#     elbow, its centre (or `arm_at`) over the forearm at `along` from the elbow, then lifted
#     along `out` until it clears the body both ways: each of its vertices stands `clear_m`
#     beyond the body's skin under it (within BACK_FOOTPRINT across; the upper arm and the hip
#     too, which a wide disc reaches over), so a block standing off its back beside the arm does
#     not hold its face away from the arm; each also `clear_m` beyond the skin's own surface under
#     it (body_dims' `surface`, which slants between the skin's vertices); and each skin vertex
#     under it stands `clear_m` short of its surface (a ray along `out` against it), so the arm
#     never passes through the middle of a face with no vertex near it.

import math

import bmesh
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree
from mathutils.kdtree import KDTree


# How far inside the measured haft's radius a drawn-in handle's widest point stands, metres. The
# haft's radius is the nearest the gripped fist's skin comes to its axis, so a handle at that
# radius would touch the fingers' folds; half a millimetre in keeps every fold just off it while
# the closed fingers still lie on it, within the grip test's HELD.
HANDLE_INSET = 0.0005
# A vertex between the handle's ends this far out from its axis, as a share of the handle's own
# radius there, is the handle's and is drawn in; one farther out (a guard's arm) is not.
HANDLE_REACH = 1.15
# The share of the handle's length at each end left out when its radius is measured, where it
# meets its guard and pommel.
HANDLE_ENDS = 0.1
# The length of handle drawn in by one share, metres: short enough to follow a handle's taper.
HANDLE_BIN = 0.004
# The turns about the axis a share is drawn in by, so an oval handle comes round: each sector's
# widest is brought to the haft's radius.
HANDLE_SECTORS = 24
# The head's search: the front-to-back places tried either side of the skull's middle and the
# step between them, and the step the item is lowered by, metres.
SEARCH_REACH = 0.03
# The same for a piece that covers a region: the cloth it hides (a hood hanging behind) moves the
# head's measured middle back from the face the piece sits by.
COVERED_REACH = 0.06
SEARCH_STEP = 0.005
DROP_STEP = 0.001
# How far from a piece's surface a point is judged inside it by the nearest face's normal: past
# the thickest shell a generated piece has.
INSIDE_REACH = 0.01
# How far across the arm a forearm piece's vertex looks for the skin it must clear, metres.
BACK_FOOTPRINT = 0.01
# How far either side of a skin vertex, along the forearm piece's `out`, a ray looks for the
# piece's surface over it, metres: past any piece and body.
SKIN_REACH = 2.0


def _v(values):
    return Vector(tuple(float(c) for c in values))


def _held_axis(fit):
    toward, pommel = (_v(p) for p in fit["handle"])
    axis = pommel - toward
    return toward, axis.normalized(), axis.length


def _radial(co, toward, axis):
    """`co`'s place along the handle from its blade end, and its offset square to the axis."""
    d = co - toward
    t = d.dot(axis)
    return t, d - axis * t


def handle_radius(objs, fit):
    """The handle's own radius: the farthest a vertex lies from its axis between its ends, the
    HANDLE_ENDS share at each end left out."""
    toward, axis, length = _held_axis(fit)
    widest = 0.0
    for obj in objs:
        for vert in obj.data.vertices:
            t, off = _radial(vert.co, toward, axis)
            if HANDLE_ENDS * length <= t <= (1.0 - HANDLE_ENDS) * length:
                widest = max(widest, off.length)
    if widest <= 0.0:
        raise ValueError("no vertex lies along the fit's handle: its ends are not on the item")
    return widest


def _sector(off, e1, e2):
    """Which of HANDLE_SECTORS turns about the axis the square offset `off` points into."""
    turn = math.atan2(off.dot(e2), off.dot(e1)) % (2.0 * math.pi)
    return min(HANDLE_SECTORS - 1, int(turn / (2.0 * math.pi) * HANDLE_SECTORS))


def _across(axis):
    """Two unit directions square to `axis` and to each other."""
    other = Vector((1.0, 0.0, 0.0)) if abs(axis.x) < 0.9 else Vector((0.0, 1.0, 0.0))
    e1 = axis.cross(other).normalized()
    return e1, axis.cross(e1)


def _handle_profile(objs, fit, reach):
    """The handle's radius in each HANDLE_BIN of its length and each of HANDLE_SECTORS turns
    about its axis: the farthest a vertex within `reach` of the axis lies from it there (a cell
    with none takes its neighbour's round the axis, then along it)."""
    toward, axis, length = _held_axis(fit)
    e1, e2 = _across(axis)
    count = max(1, int(math.ceil(length / HANDLE_BIN)))
    profile = [[0.0] * HANDLE_SECTORS for _ in range(count)]
    for obj in objs:
        for vert in obj.data.vertices:
            t, off = _radial(vert.co, toward, axis)
            if 0.0 <= t <= length and off.length <= reach:
                k = min(count - 1, int(t / HANDLE_BIN))
                a = _sector(off, e1, e2)
                profile[k][a] = max(profile[k][a], off.length)
    for row in profile:
        if any(row):
            for _ in range(HANDLE_SECTORS):
                for a in range(HANDLE_SECTORS):
                    if row[a] == 0.0:
                        row[a] = max(row[a - 1], row[(a + 1) % HANDLE_SECTORS])
    for order in (range(1, count), range(count - 2, -1, -1)):
        for k in order:
            if not any(profile[k]):
                profile[k] = list(profile[k - 1] if order.step == 1 else profile[k + 1])
    return profile


def drawn_in(objs, fit, measured):
    """Draws the handle of each of `objs` in to the haft's round section (the header): in each
    HANDLE_BIN of its length and each of HANDLE_SECTORS turns about its axis, every vertex near
    the axis is moved toward it in the share that brings that cell's widest to the haft's
    radius, so the handle's envelope becomes the round haft the fist closes round, an oval grip
    brought round, and the wrap's ridges keep their share of it. Returns the handle's widest
    radius before and the radius after."""
    side = fit["on"][-1]
    _, _, haft_radius, _ = measured.haft(side)
    toward, axis, length = _held_axis(fit)
    e1, e2 = _across(axis)
    before = handle_radius(objs, fit)
    after = haft_radius - HANDLE_INSET
    reach = before * HANDLE_REACH
    profile = _handle_profile(objs, fit, reach)
    for obj in objs:
        for vert in obj.data.vertices:
            t, off = _radial(vert.co, toward, axis)
            if 0.0 <= t <= length and off.length <= reach:
                k = min(len(profile) - 1, int(t / HANDLE_BIN))
                widest = profile[k][_sector(off, e1, e2)]
                if widest > 0.0:
                    vert.co = toward + axis * t + off * (after / widest)
        obj.data.update()
    shortened(objs, fit)
    return before, after


def grip_length(fit):
    """The handle's length once placed: the fit's `grip_length_m`, else its ends' distance."""
    _, _, length = _held_axis(fit)
    return float(fit.get("grip_length_m") or length)


def shortened(objs, fit):
    """Shortens the handle of each of `objs` along its axis to `grip_length` (the header): what
    lies between its ends is pressed toward its blade end in proportion, and what lies past its
    pommel end moves back by the length taken out, keeping its shape."""
    toward, axis, length = _held_axis(fit)
    grip = grip_length(fit)
    if grip >= length:
        return
    for obj in objs:
        for vert in obj.data.vertices:
            t = (vert.co - toward).dot(axis)
            if t > length:
                vert.co = vert.co - axis * (length - grip)
            elif t > 0.0:
                vert.co = vert.co - axis * (t * (1.0 - grip / length))
        obj.data.update()


def _matrix(columns, origin):
    """The 4x4 whose first three columns are `columns` and whose fourth is `origin`."""
    m = Matrix.Identity(4)
    for c, col in enumerate(columns):
        for r in range(3):
            m[r][c] = col[r]
    for r in range(3):
        m[r][3] = origin[r]
    return m


def _transform(obj, m):
    obj.data.transform(m)
    obj.data.update()


def _coords(obj):
    return [obj.matrix_world @ v.co for v in obj.data.vertices]


def place_held(obj, fit, measured, item):
    """The held item placed in the fist (the header); returns what it measured."""
    side = fit["on"][-1]
    origin, x, y, z, _, skin = measured.haft_frame(side)
    toward, axis, _ = _held_axis(fit)
    length = grip_length(fit)
    edge = _v(fit["edge"])
    edge = (edge - axis * edge.dot(axis)).normalized()
    third = edge.cross(axis)
    # Item frame to haft frame: handle axis to z, edge to y, their cross to x; blade end at 0.
    to_haft = _matrix((third, edge, axis), Vector((0.0, 0.0, 0.0))).transposed()
    to_haft = to_haft @ Matrix.Translation(-toward)
    _transform(obj, to_haft)
    gap = float(fit["gap_m"])
    skin = [Vector(p) for p in skin]
    near = KDTree(len(skin))
    for i, p in enumerate(skin):
        near.insert((p.x, p.y, 0.0), i)
    near.balance()
    verts = _coords(obj)
    # The highest the blade's side may stand: each vertex beyond the handle's blade end stays
    # `gap` below every skin point within `gap` of it across the haft.
    room = math.inf
    for v in verts:
        if v.z < 0.0:
            for _, i, _ in near.find_range((v.x, v.y, 0.0), gap):
                room = min(room, skin[i].z - gap - v.z)
    if room == math.inf:
        room = min(p.z for p in skin) - gap
    # The pommel's side must then stand `gap` past the skin on the little finger's side.
    short = -math.inf
    for v in verts:
        if v.z > length:
            for _, i, _ in near.find_range((v.x, v.y, 0.0), gap):
                short = max(short, skin[i].z + gap - (v.z + room))
    if short > 0.0:
        raise ValueError(f"{item}'s handle is {short * 1000.0:.1f} mm too short for the fist: "
                         "the parts past its pommel end reach into the little finger's side")
    _transform(obj, _matrix((x, y, z), Vector(origin)) @ Matrix.Translation((0.0, 0.0, room)))
    grip_material(obj, origin, z, room, length, item)
    return {"slid_m": room}


def grip_material(obj, origin, along, start, length, item):
    """Gives the handle's faces (their centres along the haft between its two ends) a material
    of their own, `<item>_grip`, sharing the item's textures."""
    base = obj.data.materials[0]
    grip = base.copy()
    grip.name = f"{item}_grip"
    obj.data.materials.append(grip)
    o, a = Vector(origin), Vector(along)
    for poly in obj.data.polygons:
        t = (poly.center - o).dot(a) - start
        if 0.0 <= t <= length:
            poly.material_index = 1


def _turn(item_axes, body_axes):
    """The turn taking each of the item's three orthonormal `item_axes` onto the body's
    `body_axes`, in order."""
    return _matrix(body_axes, Vector((0.0, 0.0, 0.0))) @ _matrix(
        item_axes, Vector((0.0, 0.0, 0.0))).transposed()


def _square(first, second):
    """`second` made square to `first`, both unit."""
    first = _v(first).normalized()
    second = _v(second)
    return first, (second - first * second.dot(first)).normalized()


def _clashes(tree, points, offset, clear):
    """Whether any of `points` lies inside the surface `tree` moved by `offset`, or nearer to it
    than `clear`: inside is judged by the nearest face's outward normal, and only within
    INSIDE_REACH of the surface, where that sign holds (farther off, the nearest point is often
    an edge whose chosen face looks away)."""
    for p in points:
        q = p - offset
        loc, normal, _, dist = tree.find_nearest(q)
        if loc is None:
            continue
        if dist < clear or (dist < INSIDE_REACH and (q - loc).dot(normal) < 0.0):
            return True
    return False


def _meets(tree, skin, surface, verts, offset, clear):
    """Whether the piece (`tree`, its `verts`) moved by `offset` and the skin (its vertices `skin`,
    its own `surface`) come nearer than `clear` either way: a skin vertex to the piece's surface,
    or a piece vertex to the skin's, so neither passes through the middle of a face of the
    other's with no vertex near it."""
    return _clashes(tree, skin, offset, clear) or _clashes(surface, verts, -offset, clear)


def _bvh(obj):
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    tree = BVHTree.FromBMesh(bm)
    bm.free()
    return tree


def place_head(obj, fit, measured, item):
    """The head piece placed on the skull (the header); returns what it measured."""
    up, front = _square(fit["up"], fit["front"])
    scale = fit.get("scale", 1.0)
    scale = tuple(scale) if isinstance(scale, (list, tuple)) else (float(scale),) * 3
    covers = fit.get("covers", ())
    turn = _turn((front.cross(up), front, up),
                 (Vector((1.0, 0.0, 0.0)), Vector((0.0, 1.0, 0.0)), Vector((0.0, 0.0, 1.0))))
    _transform(obj, Matrix.Diagonal((*scale, 1.0)) @ turn)
    clear = float(fit["clear_m"])
    centre, _ = measured.head(measured.brow())
    skin = [Vector(p) for p in measured.owned(["head", "neck_01"], covers)]
    points, triangles = measured.surface(["head", "neck_01"], covers)
    surface = BVHTree.FromPolygons([Vector(p) for p in points], triangles)
    tree = _bvh(obj)
    verts = _coords(obj)
    lowest = min(v.z for v in verts)
    top = max(p.z for p in skin)
    best = None
    reach = COVERED_REACH if covers else SEARCH_REACH
    steps = int(round(reach / SEARCH_STEP))
    for k in range(-steps, steps + 1):
        y = centre[1] + k * SEARCH_STEP
        # From where its lowest point clears the crown, down in coarse steps, then fine ones.
        z = top + clear - lowest + DROP_STEP
        for step in (DROP_STEP * 5.0, DROP_STEP):
            while not _meets(tree, skin, surface, verts, Vector((centre[0], y, z - step)), clear):
                z -= step
                if z < top - 1.0:
                    raise ValueError(f"{item} passes over the whole head without meeting it: "
                                     "it is too large for this body; give the fit a scale")
        if best is None or z < best[1] - 1e-9:
            best = (y, z)
    y, z = best
    _transform(obj, Matrix.Translation((centre[0], y, z)))
    return {"scale across": scale[0], "scale forward": scale[1], "scale up": scale[2],
            "forward_m": y - centre[1], "crown_clear_m": z + max(v.z for v in verts) - top}


def place_forearm(obj, fit, measured, item):
    """The forearm piece placed on the left forearm (the header); returns what it measured."""
    out_i, up_i = _square(fit["out"], fit["up"])
    elbow, wrist, _ = measured.limb("lowerarm_l", "hand_l")
    elbow, wrist = Vector(elbow), Vector(wrist)
    along = (wrist - elbow).normalized()
    left = Vector((-1.0, 0.0, 0.0))
    out = (left - along * left.dot(along)).normalized()
    across = out.cross(along)
    # The item's top toward the elbow, as a shield hangs on the arm at rest.
    turn = _turn((out_i, up_i, up_i.cross(out_i)), (out, -along, (-along).cross(out)))
    at = turn @ _v(fit.get("arm_at", (0.0, 0.0, 0.0)))
    middle = elbow.lerp(wrist, float(fit["along"]))
    # The arm point under `arm_at`, its back to the arm's middle line.
    _transform(obj, Matrix.Translation(middle - out * at.dot(out)
                                       - (at - out * at.dot(out))) @ turn)
    verts = _coords(obj)
    # The whole body's skin, not the forearm's alone: a disc as wide as a generated shield
    # reaches over the elbow to the upper arm and down beside the hip.
    skin = [Vector(p) for p, _ in measured.vertices]
    flat = KDTree(len(skin))
    for i, p in enumerate(skin):
        flat.insert((p.dot(along), p.dot(across), 0.0), i)
    flat.balance()
    clear = float(fit["clear_m"])
    # The least lift that leaves every vertex `clear` beyond the skin under it, across the
    # vertex's own footprint (BACK_FOOTPRINT): what stands off the back beside the arm does not
    # lift it.
    lift = -math.inf
    for v in verts:
        for _, i, _ in flat.find_range((v.dot(along), v.dot(across), 0.0), BACK_FOOTPRINT):
            lift = max(lift, skin[i].dot(out) + clear - v.dot(out))
    if lift == -math.inf:
        raise ValueError(f"{item} lies over none of the forearm's skin: its arm_at is off it")
    # And the other way: every skin vertex under the piece stands `clear` short of the piece's
    # surface over it, along `out`. A reduced back has few vertices, so skin under the middle of
    # one of its faces is near none of them, and only the surface itself can say the arm is
    # through it.
    tree = _bvh(obj)
    for p in skin:
        hit, _, _, _ = tree.ray_cast(p - out * SKIN_REACH, out, 2.0 * SKIN_REACH)
        if hit is not None:
            lift = max(lift, p.dot(out) + clear - hit.dot(out))
    # And each of its vertices `clear` beyond the skin's own surface under it, which slants and
    # lies between the skin's vertices: the outermost of the body's surface along `out`.
    points, triangles = measured.surface(measured.bones)
    body = BVHTree.FromPolygons([Vector(p) for p in points], triangles)
    for v in verts:
        hit, _, _, _ = body.ray_cast(v + out * SKIN_REACH, -out, 2.0 * SKIN_REACH)
        if hit is not None:
            lift = max(lift, hit.dot(out) + clear - v.dot(out))
    _transform(obj, Matrix.Translation(out * lift))
    return {"lift_m": lift}


def place(obj, fit, measured, item):
    """`obj` (the baked game mesh) placed on the body as `fit` says; returns what it measured."""
    if fit["on"] in ("hand_r", "hand_l"):
        return place_held(obj, fit, measured, item)
    if fit["on"] == "head":
        return place_head(obj, fit, measured, item)
    return place_forearm(obj, fit, measured, item)
