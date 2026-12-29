"""Sparse solid scoring in world millimetres, independent of IFC identities.

Each class uses one shared lattice for both models. Along its sweep axis we
integrate actual triangle intersections, not surface counts or bounding boxes.
The other two axes sample cell centres. Accuracy there is pitch-dependent,
including at the tolerance boundary. Choose a finer pitch for thin details.

Inputs are closed, non-self-intersecting triangle meshes. A solid uses even-odd
ray parity (including internal voids); distinct solids are unioned per class.
Only a tile plus its spherical tolerance halo is rasterised at a time.
"""

from itertools import product
from math import floor, hypot, isfinite, sqrt

import numpy as np

CLASSES = ("Beam", "Slab", "Column", "Wall", "Door", "Window", "Stair", "Railing")
# Limit end allowances to a continuous joint present in both versions.
SUPPORTS = {
    "Beam": ("Column", "Wall"),
    "Wall": ("Column", "Slab"),
    "Column": ("Beam", "Slab"),
    "Slab": ("Beam", "Wall"),
}
JOINT_MM = 300
TILE = 96
EMPTY = np.empty((0, 3))  # flattened tile ray index, entry, exit


def _meshes(parts):
    for vertices, faces in parts:
        v = np.asarray(vertices, dtype=float).reshape(-1, 3)
        f = np.asarray(faces, dtype=np.int64).reshape(-1, 3)
        if (
            not v.size
            or not f.size
            or f.min() < 0
            or f.max() >= len(v)
            or not np.isfinite(v).all()
        ):
            raise ValueError("Invalid mesh")
        yield v, f, v.min(axis=0), v.max(axis=0)


def _projection(parts, pitch):
    # Prefer slicing across thin dimensions so that thin plates are not lost.
    def cost(axes):
        u, v, _ = axes
        spans = np.array([high - low for _, _, low, high in parts])
        return (
            np.sum(np.minimum(spans[:, u], spans[:, v]) < pitch),
            np.sum(spans[:, u] * spans[:, v]),
        )

    return min([(0, 1, 2), (1, 2, 0), (2, 0, 1)], key=cost)


def _bins(parts, axes, pitch, halo):
    bins = {}
    for vertices, faces, low, high in parts:
        ranges = [
            range(
                floor((low[d] / pitch - halo) / TILE),
                floor((high[d] / pitch + halo) / TILE) + 1,
            )
            for d in axes[:2]
        ]
        mesh = vertices[:, axes], faces
        for key in product(*ranges):
            bins.setdefault(key, []).append(mesh)
    return bins


def _rays(mesh, origin, pitch, width):
    vertices, faces = mesh
    triangles = vertices[faces]
    a, b, c = triangles.transpose(1, 0, 2)
    # Pixel-centre projection. Shared edges belong to one triangle only.
    det = (b[:, 0] - a[:, 0]) * (c[:, 1] - a[:, 1]) - (b[:, 1] - a[:, 1]) * (
        c[:, 0] - a[:, 0]
    )
    low = np.maximum(0, np.floor((triangles[:, :, :2].min(axis=1) - origin) / pitch))
    high = np.minimum(
        width - 1, np.floor((triangles[:, :, :2].max(axis=1) - origin) / pitch)
    )
    crossings = []
    for i in np.flatnonzero((det != 0) & (low <= high).all(axis=1)):
        x0, y0 = low[i].astype(int)
        x1, y1 = high[i].astype(int)
        xx, yy = np.mgrid[x0 : x1 + 1, y0 : y1 + 1]
        x = origin[0] + (xx + 0.5) * pitch
        y = origin[1] + (yy + 0.5) * pitch
        p, q, r = triangles[i]
        if det[i] < 0:
            q, r = r, q
        inside = np.ones(x.shape, dtype=bool)
        z = np.zeros_like(x)
        for s, t, opposite in ((p, q, r), (q, r, p), (r, p, q)):
            # Evaluate both orientations from the same endpoint to make shared
            # edges bitwise complementary even on oblique triangulated faces.
            forward = (t[1], t[0]) > (s[1], s[0])
            u, v = (s, t) if forward else (t, s)
            edge = (v[0] - u[0]) * (y - u[1]) - (v[1] - u[1]) * (x - u[0])
            inside &= (edge >= 0) if forward else (edge < 0)
            z += (edge if forward else -edge) * (opposite[2] - p[2])
        if inside.any():
            crossings.append(
                np.column_stack(
                    ((xx[inside] * width + yy[inside]), p[2] + z[inside] / abs(det[i]))
                )
            )
    if not crossings:
        return EMPTY
    hits = np.concatenate(crossings)
    hits = hits[np.lexsort((hits[:, 1], hits[:, 0]))]
    left, right = hits[::2], hits[1::2]
    if len(left) != len(right) or not np.array_equal(left[:, 0], right[:, 0]):
        raise ValueError("Unpaired ray crossing: check solid closure")
    return np.column_stack((left, right[:, 1]))


def _combine(groups, depth=1):
    """Sweep endpoints. Depth 1 unions; depth 2 intersects two disjoint runs lists."""
    groups = [g for g in groups if len(g)]
    if len(groups) < depth:
        return EMPTY
    intervals = np.concatenate(groups)
    rows = np.tile(intervals[:, 0], 2)
    points = np.concatenate((intervals[:, 1], intervals[:, 2]))
    # Stable ties: entries before exits for touching intervals.
    order = np.lexsort((points, rows))
    starts = order < len(intervals)
    level = np.cumsum(starts * 2 - 1)
    first = order[starts & (level == depth)]
    last = order[~starts & (level == depth - 1)]
    out = np.column_stack((rows[first], points[first], points[last]))
    return out[out[:, 1] < out[:, 2]]


def _core(runs, width, halo):
    x, y = np.divmod(runs[:, 0], width)
    return runs[(x >= halo) & (x < width - halo) & (y >= halo) & (y < width - halo)]


def _dilate(runs, pitch, tolerance, width, halo):
    if not len(runs):
        return EMPTY
    x, y = np.divmod(runs[:, 0], width)
    result = EMPTY
    for dx, dy in product(range(-halo, halo + 1), repeat=2):
        distance = hypot(dx, dy) * pitch
        if distance > tolerance:
            continue
        radius = sqrt(max(0, tolerance**2 - distance**2))
        mask = (
            (x + dx >= halo)
            & (x + dx < width - halo)
            & (y + dy >= halo)
            & (y + dy < width - halo)
        )
        shifted = runs[mask] + [dx * width + dy, -radius, radius]
        result = _combine([result, shifted])
    return result


def _length(runs):
    return float(np.sum(runs[:, 2] - runs[:, 1]))


def _credit(source, target, supports, pitch, tolerance, width, halo):
    if not len(source) or not len(target):
        return 0.0
    covered = _dilate(target, pitch, tolerance, width, halo)
    if len(supports):
        # Only continuous extensions along the sweep axis, touching the
        # opposite model's host. Never credit a detached floating fragment.
        joints = _combine([source, supports], 2)
        core = _core(target, width, halo)
        ends = np.concatenate([core + [0, -JOINT_MM, 0], core + [0, 0, JOINT_MM]])
        allowed = _combine([joints, _combine([ends])], 2)
        if len(allowed):
            # Touching intervals merge; disconnected joint fragments do not.
            merged = _combine([allowed, core])
            connected = _touching(merged, core)
            covered = _combine([covered, connected])
    return _length(_combine([source, covered], 2))


def _touching(merged, core):
    if not len(core):
        return EMPTY
    a = np.ascontiguousarray(merged[:, :2]).view([("i", float), ("s", float)]).ravel()
    b = np.ascontiguousarray(core[:, :2]).view(a.dtype).ravel()
    return merged[np.unique(np.searchsorted(a, b, side="right") - 1)]


def _score(name, ref, cand, pitch, tolerance):
    parts = ref[name] + cand[name]
    if not parts:
        return {
            "precision": 1.0,
            "recall": 1.0,
            "f1": 1.0,
            "iou": 1.0,
            "reference_m3": 0.0,
            "candidate_m3": 0.0,
        }
    axes = _projection(parts, pitch)
    halo = floor(tolerance / pitch)
    width = TILE + 2 * halo

    def bins(model, key):
        return _bins(model[key], axes, pitch, halo)

    rb, cb = bins(ref, name), bins(cand, name)
    support_bins = {}
    a = b = overlap = correct = found = 0.0
    for tile in sorted(rb.keys() | cb.keys()):
        origin = (np.asarray(tile) * TILE - halo) * pitch

        def runs(index, tile=tile, origin=origin):
            return _combine(
                _rays(mesh, origin, pitch, width) for mesh in index.get(tile, ())
            )

        r, c = runs(rb), runs(cb)
        r0, c0 = _core(r, width, halo), _core(c, width, halo)
        ar, ac = _length(r0), _length(c0)
        a += ar
        b += ac
        if np.array_equal(r0, c0):
            overlap += ar
            correct += ac
            found += ar
            continue
        overlap += _length(_combine([r0, c0], 2))
        joints = []
        for key in SUPPORTS.get(name, ()):
            if not ref[key] or not cand[key]:
                continue
            if key not in support_bins:
                support_bins[key] = bins(ref, key), bins(cand, key)
            joints.append(_combine([runs(index) for index in support_bins[key]], 2))
        supports = _combine(joints)
        correct += _credit(c0, r, supports, pitch, tolerance, width, halo)
        found += _credit(r0, c, supports, pitch, tolerance, width, halo)
    if (ref[name] and not a) or (cand[name] and not b):
        raise ValueError(f"{name} not resolved by lattice; reduce pitch")
    precision = min(1.0, correct / b) if b else 0.0
    recall = min(1.0, found / a) if a else 0.0
    return {
        "precision": precision,
        "recall": recall,
        "f1": 2 * precision * recall / (precision + recall)
        if precision + recall
        else 0.0,
        "iou": min(1.0, overlap / (a + b - overlap)),
        "reference_m3": a * pitch**2 / 1e9,
        "candidate_m3": b * pitch**2 / 1e9,
    }


def score_geometry(reference, candidate, pitch=25, tolerance=50):
    """Return ratios in [0,1], strict sampled IoU, and volumes in m³."""
    if not isfinite(pitch) or pitch <= 0 or not isfinite(tolerance) or tolerance < 0:
        raise ValueError("Invalid pitch or tolerance")

    def prepare(model):
        return {key: list(_meshes(model.get(key, ()))) for key in CLASSES}

    r, c = prepare(reference), prepare(candidate)
    return {key: _score(key, r, c, pitch, tolerance) for key in CLASSES}
