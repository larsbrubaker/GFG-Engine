# Lays charts of a triangle mesh flat, each a disc, at true size and with no triangle turned over
# or collapsed. Blender's own unwrap was tried first: on a generated sculpt it left whole
# charts collapsed to a point without saying so, and not the same ones each run.
#
# Each chart starts with its border round a circle and every other point at the middle of its
# neighbours, which cannot turn a triangle over (Tutte's embedding). From there it is relaxed
# toward its true shape by scalable locally injective mappings (Rabinovich and others, 2017): each
# round fits every triangle to the nearest rotation of itself, weighed so that shrinking costs as
# much as stretching, and moves toward that fit by a step short of the first triangle's turning
# over. A chart's border may still come to lie over the chart: the caller looks for that.
#
# Each chart is solved whole and exactly, so one of more than a couple of thousand faces is slow.
# The order is fixed, so the same mesh gives the same layout. Used by character_unwrap.py inside
# Blender.

import numpy as np

ROUNDS = 60
# A round that gains less than this share ends the relaxing.
ENOUGH = 1e-3


def welded(faces, a, b, edge, joined):
    """Each corner's point: the corners of a vertex are one point where their faces are joined
    across an edge (`joined`, of the pairs `a`, `b`), and apart across a cut."""
    point = np.arange(faces.size)
    corner = np.arange(3)
    pairs = []
    for end in range(2):
        ends = edge[joined, end][:, None]
        one = (faces[a[joined]] == ends) @ corner + 3 * a[joined]
        two = (faces[b[joined]] == ends) @ corner + 3 * b[joined]
        pairs.append((one, two))
    one, two = (np.concatenate(side) for side in zip(*pairs))
    while True:
        new = point.copy()
        np.minimum.at(new, one, point[two])
        np.minimum.at(new, two, point[one])
        new = new[new]
        if (new == point).all():
            return np.unique(point, return_inverse=True)[1].reshape(-1, 3)
        point = new


def _circle(at, point, count, area):
    """The border round a circle of the chart's area, by length, and which points it is."""
    start, end = point.reshape(-1), np.roll(point, -1, 1).reshape(-1)
    length = np.linalg.norm(np.roll(at, -1, 1) - at, axis=2).reshape(-1)
    border = np.flatnonzero(~np.isin(start * count + end, end * count + start))
    after = dict(zip(start[border].tolist(), zip(end[border].tolist(), length[border].tolist())))
    loop, run, here = [], [0.0], int(start[border[0]]) if len(border) else -1
    while here in after and here not in loop[:1]:
        loop.append(here)
        here, long = after[here]
        run.append(run[-1] + max(long, 1e-9))
    if len(loop) != len(border) or len(loop) < 3:
        raise ValueError(f"a chart to lay flat is no disc: {len(loop)} of its {len(border)} "
                         "border edges are in one loop")
    turn = np.array(run[:-1]) / run[-1] * 2 * np.pi
    spot = np.zeros((count, 2))
    spot[loop] = np.sqrt(area / np.pi) * np.stack([np.cos(turn), np.sin(turn)], 1)
    fixed = np.zeros(count, bool)
    fixed[loop] = True
    return spot, fixed


def _middled(point, spot, fixed):
    """`spot` with every point not `fixed` at the middle of its neighbours."""
    count = len(spot)
    near = np.zeros((count, count))
    for c in range(3):
        p, q = point[:, c], point[:, (c + 1) % 3]
        near[p, q] = near[q, p] = 1.0
    laplace = np.diag(near.sum(1)) - near
    free = np.flatnonzero(~fixed)
    if len(free):
        spot = spot.copy()
        spot[free] = np.linalg.solve(laplace[np.ix_(free, free)],
                                     near[np.ix_(free, np.flatnonzero(fixed))] @ spot[fixed])
    return spot


def _singular(j):
    """The singular values of the 2 by 2 matrices `j`, the left vectors' cosine and sine and the
    rotation nearest to each."""
    e, f = (j[:, 0, 0] + j[:, 1, 1]) / 2, (j[:, 0, 0] - j[:, 1, 1]) / 2
    g, h = (j[:, 1, 0] + j[:, 0, 1]) / 2, (j[:, 1, 0] - j[:, 0, 1]) / 2
    q, r = np.hypot(e, h), np.hypot(f, g)
    left = (np.arctan2(h, e) + np.arctan2(g, f)) / 2
    turn = np.stack([e, -h, h, e], 1).reshape(-1, 2, 2) / np.maximum(q, 1e-300)[:, None, None]
    # The least one from the determinant, which keeps its digits when it is tiny.
    return q + r, _det(j) / np.maximum(q + r, 1e-300), np.cos(left), np.sin(left), turn


def _det(j):
    return j[:, 0, 0] * j[:, 1, 1] - j[:, 0, 1] * j[:, 1, 0]


def _energy(j, size):
    det = _det(j)
    if not (det > 0).all():
        return np.inf
    return float((size * (j * j).sum((1, 2)) * (1 + 1 / det ** 2)).sum())


def _first_turning(j, move):
    """The first step along `move` at which a triangle has no area left: the least root above
    zero of its determinant."""
    a, d = _det(move), _det(j)
    b = (j[:, 0, 0] * move[:, 1, 1] + move[:, 0, 0] * j[:, 1, 1]
         - j[:, 0, 1] * move[:, 1, 0] - move[:, 0, 1] * j[:, 1, 0])
    root = b * b - 4 * a * d
    # The least root above zero is 2d / (root - b) whenever that is above zero.
    under = np.sqrt(np.maximum(root, 0.0)) - b
    turns = (root >= 0) & (under > 0)
    return float((2 * d[turns] / under[turns]).min()) if turns.any() else np.inf


def flattened(at, point):
    """Where each point of one chart goes: `at` holds its faces' corners (faces, 3, 3) and `point`
    each corner's point (`welded`), numbered from zero."""
    count = int(point.max()) + 1
    d1, d2 = at[:, 1] - at[:, 0], at[:, 2] - at[:, 0]
    x1 = np.maximum(np.linalg.norm(d1, axis=1), 1e-9)
    x2 = (d1 * d2).sum(1) / x1
    y2 = np.maximum(np.linalg.norm(np.cross(d1, d2), axis=1) / x1, 1e-9)
    size = x1 * y2 / 2
    # What takes the corners' places to the map's slope along the triangle's own axes.
    slope = np.zeros((len(at), 3, 2))
    slope[:, 1, 0], slope[:, 1, 1] = 1 / x1, -x2 / (x1 * y2)
    slope[:, 2, 1] = 1 / y2
    slope[:, 0] = -slope[:, 1] - slope[:, 2]
    beside = slope @ slope.transpose(0, 2, 1)
    row = (2 * point[:, :, None] + np.arange(2)).reshape(-1, 6)
    cell = (row[:, :, None] * (2 * count) + row[:, None, :]).reshape(-1)

    def slopes(p):
        return p[point].transpose(0, 2, 1) @ slope

    spot, fixed = _circle(at, point, count, size.sum())
    p = _middled(point, spot, fixed)
    j = slopes(p)
    cost = _energy(j, size)
    for _ in range(ROUNDS):
        if not np.isfinite(cost):
            break
        big, least, c, s, turn = _singular(j)
        # How much a triangle's fit weighs: what makes its pull that of the stretch and the
        # shrinking together.
        wb, wl = ((v + 1) * (v * v + 1) / v ** 3 * size for v in (big, np.maximum(least, 1e-6)))
        pull = np.stack([wb * c * c + wl * s * s, (wb - wl) * c * s, (wb - wl) * c * s,
                         wb * s * s + wl * c * c], 1).reshape(-1, 2, 2)
        full = np.einsum("fcd,fij->fcidj", beside, pull).reshape(-1)
        full = np.bincount(cell, full, 4 * count * count).reshape(2 * count, 2 * count)
        # A chart may slide freely: a trace of holding still makes the answer one.
        full[np.diag_indices(2 * count)] *= 1 + 1e-9
        toward = np.einsum("fij,fcj->fci", pull @ (turn - j), slope)
        move = np.linalg.solve(full, np.bincount(row.reshape(-1), toward.reshape(-1),
                                                 2 * count)).reshape(-1, 2)
        dj = slopes(move)
        step, after = min(1.0, 0.9 * _first_turning(j, dj)), np.inf
        for _ in range(30):
            after = _energy(j + step * dj, size)
            if after < cost:
                break
            step /= 2
        if not after < cost:
            break
        gain, cost = cost - after, after
        p = p + step * move
        j = slopes(p)
        if gain < ENOUGH * cost:
            break
    return p
