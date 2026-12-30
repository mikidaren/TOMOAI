"""Diagnose XY grid errors in world mm without modifying a score or model.

Search the eight signed permutations of XY. Reflect X before rotating CCW.
Names, IDs, classification and Z may be wrong, so only plan geometry votes.
"""

import numpy as np
from scipy.spatial import cKDTree

RADIUS = 50.0
SAMPLE = 384


def _footprints(rows):
    # Give points on a vertical stack just one vote, but keep multiplicity
    # when counting how many components actually support the fit.
    lo = np.asarray([r["lo"][:2] for r in rows], dtype=float)
    hi = np.asarray([r["hi"][:2] for r in rows], dtype=float)
    points = np.column_stack(((lo + hi) / 2, (hi - lo) / 2))
    if not np.isfinite(points).all() or (hi < lo).any():
        raise ValueError("invalid plan bounds")
    return np.unique(points, axis=0, return_counts=True)


def _sample(points, seed):
    if len(points) <= SAMPLE:
        return points
    # Include rare footprints as anchors on highly repetitive plans.
    _, groups, counts = np.unique(
        np.rint(points[:, 2:] / RADIUS), axis=0, return_inverse=True, return_counts=True
    )
    rare = np.argsort(counts[groups.ravel()], kind="stable")[: SAMPLE // 4]
    random = np.random.default_rng(seed).choice(
        len(points), SAMPLE - len(rare), replace=False
    )
    return points[np.union1d(rare, random)]


def _starts(a, b):
    # Fixed-size Hough vote; never build the full N-by-M displacement field.
    i, j = np.nonzero(np.max(np.abs(a[:, None, 2:] - b[None, :, 2:]), axis=2) <= RADIUS)
    if not len(i):
        return
    offsets = b[j, :2] - a[i, :2]
    x, y = np.rint(offsets / RADIUS).T
    bins, counts = np.unique(x + 1j * y, return_counts=True)
    for index in np.argsort(-counts, kind="stable")[:6]:
        yield RADIUS * np.array([bins[index].real, bins[index].imag])


def _pairs(tree, source, shift, radius):
    # Include half-extents in the distance to separate concentric footprints.
    distance, target = tree.query(
        source + [*shift, 0, 0], distance_upper_bound=radius + 1e-7
    )
    valid = np.flatnonzero(np.isfinite(distance))
    ranked = valid[np.argsort(distance[valid], kind="stable")]
    _, first = np.unique(target[ranked], return_index=True)
    indices = ranked[first]
    return indices, target[indices], distance[indices]


def _fits(a, b):
    source, n = a
    dest, m = b
    tree = cKDTree(dest)
    small = _sample(dest, 29)
    subset = _sample(source, 41)
    centre = np.median(dest[:, :2], axis=0)
    mean = dest[:, :2].mean(axis=0)
    for mirror in (False, True):
        matrix = np.diag([-1 if mirror else 1, 1])
        for angle in range(0, 360, 90):
            transform = np.zeros((4, 4), dtype=int)
            transform[:2, :2], transform[2:, 2:] = matrix, abs(matrix)
            points = source @ transform.T
            starts = (
                np.zeros(2),
                centre - np.median(points[:, :2], axis=0),
                mean - points[:, :2].mean(axis=0),
                *_starts(subset @ transform.T, small),
            )
            seen = set()
            for offset in starts:
                key = tuple(np.rint(offset))
                if key in seen:
                    continue
                seen.add(key)
                i, j, _ = _pairs(tree, points, offset, 2 * RADIUS)
                if not len(i):
                    continue
                shift = np.median(dest[j, :2] - points[i, :2], axis=0)
                i, j, errors = _pairs(tree, points, shift, RADIUS)
                if len(i):
                    support = int(np.minimum(n[i], m[j]).sum())
                    yield (
                        support,
                        float(errors.mean()),
                        len(i),
                        matrix,
                        shift,
                        angle,
                        mirror,
                    )
            matrix = np.array([[0, -1], [1, 0]]) @ matrix


def estimate(ref, cand):
    """Estimate candidate_xy = matrix @ reference_xy + shift.

    Confidence is matched-component Dice, not a posterior probability. Inspect
    ambiguity separately: repeated grids can support multiple transforms.
    """
    default = {
        "matrix": [[1, 0], [0, 1]],
        "shift": [0, 0],
        "angle_deg": 0,
        "mirrored": False,
        "support": 0,
        "confidence": 0.0,
        "ambiguous": True,
    }
    if not ref or not cand:
        return default
    fits = sorted(
        _fits(_footprints(ref), _footprints(cand)), key=lambda r: (-r[0], r[1])
    )
    if not fits:
        return default
    count, error, distinct, matrix, shift, angle, mirror = fits[0]
    confidence = 2 * count / (len(ref) + len(cand))
    ambiguous = (
        distinct < 3
        or confidence < 0.5
        or any(
            n >= 0.98 * count
            and residual <= error + 2
            and (
                rot != angle or flip != mirror or np.linalg.norm(delta - shift) > RADIUS
            )
            for n, residual, _, _, delta, rot, flip in fits[1:]
        )
    )
    return {
        "matrix": matrix.tolist(),
        "shift": shift.tolist(),
        "angle_deg": angle,
        "mirrored": mirror,
        "support": count,
        "confidence": confidence,
        "ambiguous": ambiguous,
    }
