# Fits a generated character's footwear to the feet its skeleton's clips were made for, so a boot
# plants where the bare foot under it does. Used by bake_character.py on the mesh at rest (numpy
# only; the game's model space: metres, Z up, front +Y).
#
# A sculpt's boot runs past the body's foot at heel and toe, and its sole is flat to its very
# end. The clips roll the body's own foot, so such an end is driven into the ground and skids
# there while the foot is down. Two steps put that right, each foot by itself:
#   - the boot's length below the ankle is scaled about the ankle onto the foot's own, heel and
#     toe each by its own share, easing out up to `CUFF_M` where the leg begins;
#   - every vertex the gaits (`GAITS`) would still carry lower than the foot inside the boot
#     reaches at that moment, while that foot is within `NEAR_M` of the ground, is raised by what
#     it lacks: the boot lands when its foot does, and its sole curves up at its ends as a worn
#     boot's does.
# Nothing is lengthened and nothing is lowered.

import numpy as np

GAITS = ("walk", "jog", "run")
# The boot's length is the foot's from the ground to SOLE_M, and its own from CUFF_M up.
SOLE_M, CUFF_M = 0.07, 0.16
# How many moments of a gait are posed, and the most a vertex is raised: past it the sculpt's
# foot does not stand as the body's does, and the bake says so.
MOMENTS, MOST_LIFT_M = 96, 0.05
# How near the ground a foot is that lands, stands or leaves.
NEAR_M = 0.03
# A foot pitched further than this over a vertex cannot be raised off the ground by thinning it.
LEAST_COS = 0.5
UP = np.array([[1, 0, 0], [0, 0, -1], [0, 1, 0]], float)


def _turns(q):
    x, y, z, w = (q / np.linalg.norm(q, axis=1, keepdims=True)).T
    return np.stack([1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w),
                     2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w),
                     2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
                    1).reshape(-1, 3, 3)


def _sampled(times, keys, values, turning):
    at = np.clip(np.searchsorted(keys, times, "right") - 1, 0, max(len(keys) - 2, 0))
    after = np.minimum(at + 1, len(keys) - 1)
    span = np.maximum(keys[after] - keys[at], 1e-9)
    share = np.clip((times - keys[at]) / span, 0.0, 1.0)[:, None]
    a, b = values[at], values[after]
    if turning:
        b = np.where((a * b).sum(1, keepdims=True) < 0, -b, b)
    return a + (b - a) * share


def skins(glb, gait, bones):
    """The skin matrices of `bones` (by joint number) at `MOMENTS` even moments of the clip
    `gait`, in the game's space: {bone: (MOMENTS, 3, 4)}. None when the body has no such clip."""
    g = glb.json
    clip = next((c for c in g.get("animations", ()) if c.get("name") == gait), None)
    if clip is None:
        return None
    moved = {}
    for channel in clip["channels"]:
        sampler = clip["samplers"][channel["sampler"]]
        if sampler.get("interpolation", "LINEAR") != "LINEAR":
            raise ValueError(f"the clip {gait} is not keyed in straight lines")
        moved[channel["target"]["node"], channel["target"]["path"]] = (
            np.array(glb.accessor(sampler["input"]), float).reshape(-1),
            np.array(glb.accessor(sampler["output"]), float))
    times = np.linspace(0.0, max(k[-1] for k, _ in moved.values()), MOMENTS, endpoint=False)
    nodes, skin = g["nodes"], g["skins"][0]
    above = {c: i for i, n in enumerate(nodes) for c in n.get("children", ())}
    world = {}

    def local(i, path, rest):
        if (i, path) in moved:
            return _sampled(times, *moved[i, path], path == "rotation")
        return np.repeat(np.array(nodes[i].get(path, rest), float)[None], MOMENTS, 0)

    def placed(i):
        if i not in world:
            m = np.repeat(np.eye(4)[None], MOMENTS, 0)
            if "matrix" in nodes[i]:
                m[:] = np.array(nodes[i]["matrix"], float).reshape(4, 4).T
            else:
                m[:, :3, :3] = _turns(local(i, "rotation", (0, 0, 0, 1))) \
                    * local(i, "scale", (1, 1, 1))[:, None, :]
                m[:, :3, 3] = local(i, "translation", (0, 0, 0))
            world[i] = placed(above[i]) @ m if i in above else m
        return world[i]

    bind = glb.accessor(skin["inverseBindMatrices"])
    out = {}
    for k in bones:
        m = placed(skin["joints"][k]) @ np.array(bind[k], float).reshape(4, 4).T
        out[k] = np.concatenate([UP @ m[:, :3, :3] @ UP.T, m[:, :3, 3:] * 0], 2)
        out[k][:, :, 3] = m[:, :3, 3] @ UP.T
    return out


def _posed(points, joints, weights, skin):
    """Each point's height and how far a rest rise raises it, at each moment: (MOMENTS, points)."""
    height = np.zeros((MOMENTS, len(points)))
    rise = np.zeros_like(height)
    for slot in range(joints.shape[1]):
        for k in np.unique(joints[weights[:, slot] > 0, slot]):
            on = np.flatnonzero((joints[:, slot] == k) & (weights[:, slot] > 0))
            m, w = skin[int(k)][:, 2], weights[on, slot]
            height[:, on] += w * (m[:, :3] @ points[on].T + m[:, 3:])
            rise[:, on] += w * m[:, 2:3]
    return height, rise


def fitted(points, joints, weights, body):
    """`points` with each boot on its foot, and what was done, for the log."""
    out, notes = points.copy(), {}
    names = body.names
    for side, sign in (("l", -1), ("r", 1)):
        ankle = body.joints["foot_" + side][1]
        foot = [names.index(n + "_" + side) for n in ("foot", "ball")]
        under = (points[:, 0] * sign > 0) & (points[:, 2] < CUFF_M) \
            & (np.where(np.isin(joints, foot), weights, 0.0).sum(1) > 0.25)
        skin = (body.points[:, 0] * sign > 0) & (body.points[:, 2] < SOLE_M)
        if not under.any() or not skin.any():
            continue
        low = under & (points[:, 2] < SOLE_M)
        ends = [(points[low, 1].min(), body.points[skin, 1].min()),
                (points[low, 1].max(), body.points[skin, 1].max())]
        ease = np.clip((CUFF_M - points[under, 2]) / (CUFF_M - SOLE_M), 0.0, 1.0)
        ease = ease * ease * (3.0 - 2.0 * ease)
        along = points[under, 1] - ankle
        share = [min((own - ankle) / (boot - ankle), 1.0) for boot, own in ends]
        short = along * np.where(along < 0, share[0], share[1])
        out[under, 1] = ankle + along + (short - along) * ease
        # What the gaits would still put lower than the foot.
        lift = np.zeros(under.sum())
        full = body.weights[skin]
        own_joints = np.repeat(np.arange(len(names))[None], skin.sum(), 0)
        used = set(np.unique(joints[under][weights[under] > 0]).tolist()) \
            | set(np.flatnonzero(full.max(0) > 0).tolist())
        for gait in GAITS:
            moved = skins(body.glb, gait, sorted(used))
            if moved is None:
                continue
            sole = _posed(body.points[skin], own_joints, full, moved)[0].min(1)
            near = (sole < sole.min() + NEAR_M)[:, None]
            height, rise = _posed(out[under], joints[under], weights[under], moved)
            lacks = np.where(near & (rise > LEAST_COS),
                             (sole[:, None] - height) / np.maximum(rise, LEAST_COS), 0.0)
            lift = np.maximum(lift, lacks.max(0))
        if lift.max() > MOST_LIFT_M:
            raise ValueError(f"the {side} boot would be raised {lift.max():.3f} m: its foot does "
                             "not stand as the body's")
        out[under, 2] += lift
        notes[side] = (share[0], share[1], float(lift.max()), int((lift > 0.001).sum()))
    return out, notes
