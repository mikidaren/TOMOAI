"""Score read-only DXF candidates against the small E2 sheet layouts.

Results describe plan evidence, not reconstruction. Positions are world metres.
A full geometric chain does not imply recognition of authored dimension text.
"""

import numpy as np
from stress_cases import cases
from stress_dxf import GRID, SPACING, axes

TOLERANCE = 0.05


def _truth(index, discipline):
    if discipline not in ("architecture", "structure"):
        raise ValueError("expected architecture or structure")
    levels, parts, _ = cases(index)
    shifts = {name: i * SPACING for i, name in enumerate(levels)}
    expected = {"windows": [], "stairs": []}
    if discipline == "architecture":
        for part in parts:
            kind = part["kind"]
            if kind not in {"IfcWindow", "IfcCurtainWall", "IfcStairFlight"}:
                continue
            origin = np.array(part["origin"]) + (shifts[part["level"]], 0, 0)
            u = np.array(part.get("xdir", (1, 0, 0)))
            w = np.array(part.get("zdir", (0, 0, 1)))
            length, thickness, width = part["size"]
            if kind == "IfcStairFlight":
                # Flights extrude along local Z across the stair run.
                points = [
                    origin + a * u + b * w for a in (0, length) for b in (0, width)
                ]
                key = "stairs"
            else:
                start = origin + thickness / 2 * np.cross(w, u)
                points = [start, start + length * u]
                key = "windows"
            expected[key].append(np.asarray(points)[:, :2] / 1000)
    return shifts.values(), expected


def _counts(tp, predicted, expected):
    return {"tp": tp, "fp": predicted - tp, "fn": expected - tp}


def _match(truth, rows, key, vertices):
    # E2 plan features have disjoint tolerance neighbourhoods, except for
    # exactly coincident scissor flights. Consume each occurrence only once.
    left = list(truth)
    for row in rows:
        points = np.asarray(row[key], dtype=float)
        if points.shape != (vertices, 3) or not np.isfinite(points).all():
            raise ValueError(f"invalid {key}")
        for i, outline in enumerate(left):
            distances = np.linalg.norm(
                outline[:, None, :] - points[None, :, :2], axis=2
            )
            if (
                distances.min(axis=1).max() <= TOLERANCE + 1e-9
                and distances.min(axis=0).max() <= TOLERANCE + 1e-9
            ):
                left.pop(i)
                break
    return _counts(len(truth) - len(left), len(rows), len(truth))


def _grid(index, shifts):
    """Return the authored axis segments plus labelled span and chain keys."""
    lines = {}
    spans = set()
    totals = set()
    for dx in shifts:
        for letters, vertical, extent in (
            ("ABCDEFG" if index == 1 else "ABCD", True, 8000),
            ("432", False, 12000),
        ):
            step = GRID // 2 if index == 1 and vertical else GRID
            for i, label in enumerate(letters):
                endpoints = []
                for t in (-650, extent + 650):
                    x, y = (
                        axes(i * step, t, index)
                        if vertical
                        else axes(t, i * step, index)
                    )
                    endpoints.append(((x + dx) / 1000, y / 1000))
                lines[dx, label] = np.array(endpoints)
                if i:
                    spans.add((dx, letters[i - 1 : i + 1], step / 1000))
            totals.add((dx, letters, (len(letters) - 1) * step / 1000))
    return lines, spans, totals


def _sheets(axis, lines, expected):
    """Identify floor frames by finite witnesses, including broken grid lines."""
    sheets = set()
    for witness in axis["witnesses"]:
        line = witness["line"]
        if type(line) is not int or not 0 <= line < len(lines):
            raise ValueError("invalid axis witness")
        points = np.asarray(lines[line]["endpoints_m"], dtype=float)
        if points.shape != (2, 3) or not np.isfinite(points).all():
            raise ValueError("invalid axis endpoints")
        for (dx, label), (start, end) in expected.items():
            if axis["label"] != label:
                continue
            delta = end - start
            t = np.clip((points[:, :2] - start) @ delta / (delta @ delta), 0, 1)
            projected = start + t[:, None] * delta
            if (
                np.linalg.norm(points[:, :2] - projected, axis=1).max()
                <= TOLERANCE + 1e-9
            ):
                sheets.add(dx)
    return sheets


def _score_spans(predictions, expected):
    # An axis may have witnesses on several frames. Maximise one-to-one
    # matches without crediting a merged family once per repeated floor.
    owner = {}

    def augment(i, seen):
        for span in sorted(predictions[i] - seen):
            seen.add(span)
            if span not in owner or augment(owner[span], seen):
                owner[span] = i
                return True
        return False

    for i in range(len(predictions)):
        augment(i, set())
    return _counts(len(owner), len(predictions), len(expected))


def _axis_scores(index, shifts, report):
    grid, spans, totals = _grid(index, shifts)
    adjacent = []
    cumulative = []
    for family in report["axis_grid"]["families"]:
        rows = family["axes"]
        sheets = [_sheets(a, report["lines"], grid) for a in rows]
        edges = {}
        for edge in family["adjacent_spans"]:
            i, j = edge["from_axis"], edge["to_axis"]
            if any(type(k) is not int or not 0 <= k < len(rows) for k in (i, j)):
                raise ValueError("invalid span endpoint")
            gap = edge["distance_m"]
            ids = rows[i]["label"] + rows[j]["label"]
            options = {
                s
                for s in spans
                if s[0] in sheets[i] & sheets[j]
                and s[1] in (ids, ids[::-1])
                and abs(s[2] - gap) <= TOLERANCE + 1e-9
            }
            adjacent.append(options)
            edges[min(i, j), max(i, j)] = (gap, {s[0] for s in options})
        # Axis arrays are ordered by station. E2 authors one full chain per
        # direction per frame. A partial family cannot recover its total.
        if len(rows) >= 3:
            labels = "".join(row["label"] for row in rows)
            complete = set(shifts)
            length = 0
            for i in range(1, len(rows)):
                gap, valid = edges.get((i - 1, i), (0, set()))
                length += gap
                complete &= valid
            cumulative.append(
                {
                    s
                    for s in totals
                    if s[0] in complete
                    and s[1] in (labels, labels[::-1])
                    and abs(s[2] - length) <= TOLERANCE + 1e-9
                }
            )
    return {
        "axis_adjacent": _score_spans(adjacent, spans),
        "axis_cumulative": {
            **_score_spans(cumulative, totals),
            "authored_matches": report["axis_grid"]["matched_dimension_count"],
        },
    }


def metrics(index: int, discipline: str, report: dict) -> dict:
    shifts, truth = _truth(index, discipline)
    return {
        "windows": _match(truth["windows"], report["windows"], "endpoints_m", 2),
        "stairs": _match(truth["stairs"], report["stairs"], "footprint_m", 4),
        **_axis_scores(index, shifts, report),
    }
