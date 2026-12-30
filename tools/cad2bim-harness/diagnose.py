"""Explain raw E1 results with approximate component pairing."""

import argparse
import json
import math
from collections import defaultdict
from pathlib import Path
from statistics import median

import numpy as np
from alignment import estimate
from diagnostic_view import render
from eval_ifc import CLASSES, cases, evaluate
from scipy.spatial import ConvexHull, QhullError, cKDTree


def level(product):
    seen = set()
    while product and product.id() not in seen:
        seen.add(product.id())
        if product.is_a("IfcBuildingStorey"):
            return product.Name or f"Storey #{product.id()}"
        spatial = getattr(product, "ContainedInStructure", ())
        parents = getattr(product, "Decomposes", ())
        if spatial:
            product = spatial[0].RelatingStructure
        elif parents:
            product = parents[0].RelatingObject
        else:
            break
    return "Unassigned"


def observer(rows):
    def collect(product, key, parts):
        points = np.vstack([v for v, _ in parts])
        xy = np.unique(points[:, :2], axis=0)
        try:
            hull = xy[ConvexHull(xy).vertices]
        except QhullError:
            hull = xy
        volume = 0.0
        for vertices, faces in parts:
            a, b, c = (vertices[faces] - vertices[0]).transpose(1, 0, 2)
            volume += abs(np.einsum("ij,ij->", a, np.cross(b, c))) / 6
        rows.append(
            {
                "id": product.id(),
                "name": product.Name or "",
                "kind": key,
                "storey": level(product),
                "lo": points.min(axis=0).tolist(),
                "hi": points.max(axis=0).tolist(),
                "volume": float(volume),
                "outline": hull.tolist(),
            }
        )

    return collect


def registered(item, alignment):
    xy = (np.asarray(item["outline"]) - alignment["shift"]) @ np.asarray(
        alignment["matrix"]
    )
    return {
        **item,
        "lo": [*xy.min(axis=0).tolist(), item["lo"][2]],
        "hi": [*xy.max(axis=0).tolist(), item["hi"][2]],
        "outline": xy.tolist(),
    }


def centres(items):
    return (
        np.asarray([a["lo"] for a in items]) + np.asarray([a["hi"] for a in items])
    ) / 2


def pairs(ref, cand):
    if not ref or not cand:
        return
    source = centres(ref)
    target = centres(cand)
    # Bound proposal count even with thousands of identical plan locations.
    index = cKDTree(target * [1, 1, 0.2])
    _, neighbors = index.query(
        source * [1, 1, 0.2],
        k=list(range(1, min(len(cand), 16) + 1)),
        distance_upper_bound=120,
    )
    edges = []
    for i, near in enumerate(neighbors):
        a = ref[i]
        for j in near:
            if j == len(cand):
                continue
            b = cand[j]
            delta = target[j] - source[i]
            xy = math.hypot(*delta[:2])
            size = max(
                abs(np.subtract(a["hi"], a["lo"]) - np.subtract(b["hi"], b["lo"]))
            )
            volume = abs(a["volume"] - b["volume"]) / max(a["volume"], b["volume"], 1)
            if xy > 100 or size > 100 or volume > 0.2:
                continue
            cost = (
                xy
                + size
                + abs(delta[2]) * 0.2
                + volume * 100
                + 5 * (a["kind"] != b["kind"])
            )
            edges.append((cost, i, int(j), float(delta[2]), xy, float(size), volume))
    used_ref = set()
    used_cand = set()
    for _, i, j, *data in sorted(edges):
        if i not in used_ref and j not in used_cand:
            used_ref.add(i)
            used_cand.add(j)
            yield i, j, *data


def identify(item):
    return {k: item[k] for k in ("id", "name", "kind", "storey")}


def diagnose(ref, candidate):
    alignment = estimate(ref, candidate)
    cand = [registered(a, alignment) for a in candidate]
    matches = list(pairs(ref, cand))
    by_level = defaultdict(list)
    for i, j, dz, *_ in matches:
        if ref[i]["kind"] == cand[j]["kind"]:
            by_level[ref[i]["storey"]].append(dz)
    shifts = {k: round(median(v), 3) for k, v in by_level.items()}
    levels = [
        {"storey": k, "dz_mm": shifts[k], "count": len(v)}
        for k, v in sorted(by_level.items())
    ]
    plan = []
    confusion = []

    def mark(a, state, storey):
        plan.append(
            {
                "id": a["id"],
                "kind": a["kind"],
                "storey": storey,
                "outline": np.round(a["outline"], 2).tolist(),
                "state": state,
            }
        )

    for i, j, dz, xy, size, volume in matches:
        a, b = ref[i], cand[j]
        storey = a["storey"]
        distance = math.hypot(xy, dz - shifts.get(storey, 0))
        same = a["kind"] == b["kind"]
        if not same and distance <= 50 and size <= 50 and volume <= 0.05:
            confusion.append(
                {
                    "reference": a["id"],
                    "candidate": b["id"],
                    "expected": a["kind"],
                    "actual": b["kind"],
                    "storey": storey,
                }
            )
        if same and distance <= 50 and size <= 50 and volume <= 0.05:
            mark(a, "match", storey)
        else:
            mark(a, "fn", storey)
            mark(b, "fp", storey)
    missing = []
    extra = []
    for items, used, state, out in (
        (ref, {m[0] for m in matches}, "fn", missing),
        (cand, {m[1] for m in matches}, "fp", extra),
    ):
        for i, a in enumerate(items):
            if i not in used:
                mark(a, state, a["storey"])
                out.append(identify(a))
    return {
        "alignment": alignment,
        "levels": levels,
        "plan": plan,
        "confusion": confusion,
        "missing": missing,
        "extra": extra,
    }


def compare(candidate, reference, previous=None, pitch=25):
    return compare_with_score(candidate, reference, previous, pitch)[0]


def compare_with_score(candidate, reference, previous=None, pitch=25):
    """Share E1 tessellation and scoring with the full batch rehearsal."""
    ref = []
    cand = []
    score = evaluate(
        candidate,
        reference,
        pitch,
        observe_reference=observer(ref),
        observe_candidate=observer(cand),
    )
    prev = evaluate(previous, reference, pitch) if previous else None
    changes = []
    for k in CLASSES:
        if k not in score["classes"]:
            continue
        value = 100 * score["classes"][k]["f1"]
        old = 100 * prev["classes"][k]["f1"] if prev and k in prev["classes"] else None
        changes.append(
            {
                "kind": k,
                "score": value,
                "previous": old,
                "delta": value - old if old is not None else None,
            }
        )
    issues = list(score["candidate_issues"])
    for source, data in (
        ("reference", score["reference_issues"]),
        ("previous", prev["candidate_issues"] if prev else []),
    ):
        issues.extend({**x, "code": source + "/" + x["code"]} for x in data)
    return (
        {
            **diagnose(ref, cand),
            "status": score["status"],
            "total": score["total"],
            "changes": changes,
            "issues": issues,
            "previous_total": prev["total"] if prev else None,
            "pitch_mm": pitch,
        },
        score,
        prev,
    )


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    source = p.add_mutually_exclusive_group(required=True)
    source.add_argument("--cases-dir", type=Path)
    source.add_argument("--candidate", type=Path)
    p.add_argument("--reference", type=Path)
    p.add_argument("--previous", type=Path)
    p.add_argument("--products-dir", type=Path)
    p.add_argument("--out-dir", required=True, type=Path)
    p.add_argument("--pitch", choices=(10, 25, 50), default=25, type=int)
    args = p.parse_args(argv)
    if args.cases_dir:
        if (
            args.reference
            or args.previous
            or args.out_dir.resolve().is_relative_to(args.cases_dir.resolve())
        ):
            p.error(
                "Use separate case and output directories, and prev_candidate.ifc inside each case"
            )
        jobs = []
        for name, c, r in cases(args.cases_dir, False):
            prev = c.with_name("prev_candidate.ifc")
            jobs.append(
                (
                    name,
                    args.products_dir / (name + ".ifc") if args.products_dir else c,
                    r,
                    prev if prev.exists() else None,
                )
            )
    else:
        if not args.reference or args.products_dir:
            p.error("Single comparison requires --reference and --candidate")
        jobs = [(args.candidate.stem, args.candidate, args.reference, args.previous)]
    rows = {name: compare(c, r, prev, args.pitch) for name, c, r, prev in jobs}
    html, md = render(rows)
    args.out_dir.mkdir(parents=True, exist_ok=True)
    for filename, body in (
        ("report.html", html),
        ("summary.md", md),
        ("diagnostics.json", json.dumps(rows, ensure_ascii=False, allow_nan=False)),
    ):
        (args.out_dir / filename).write_text(body, encoding="utf8")
    return int(any(row["status"] != "scored" for row in rows.values()))


if __name__ == "__main__":
    raise SystemExit(main())
