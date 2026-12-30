"""Independent IFC geometry benchmark."""

import argparse
import json
import os
import sys
from collections import Counter
from pathlib import Path
from tempfile import NamedTemporaryFile
from time import perf_counter

import ifcopenshell
import numpy as np
from geometry import CLASSES, score_geometry
from reader import read_model

TOLERANCE = 50


def problem(code, message):
    return {"severity": "error", "code": code, "id": None, "message": message}


def load(path, observe=None, *, mode="prediction", stats=None):
    if not path.is_file():
        return {}, [problem("missing_file", "IFC input missing")]
    try:
        return read_model(path, observe, mode=mode, stats=stats)
    except (RuntimeError, ValueError, OSError, ifcopenshell.Error) as exc:
        return {}, [problem("read_failed", f"{type(exc).__name__}: {exc}")]


def signatures(meshes):
    return Counter(frozenset(map(tuple, np.round(v, 3))) for v, _ in meshes)


def check_landings(ref, cand):
    # A slab name or level alone cannot establish its role.
    moved = signatures(ref.get("Stair", [])) - signatures(cand.get("Stair", []))
    if not moved:
        return []
    gained = signatures(cand.get("Slab", [])) - signatures(ref.get("Slab", []))
    n = sum((moved & gained).values())
    if n:
        return [
            {
                "severity": "warning",
                "code": "check_landing",
                "id": None,
                "message": f"{n} reference stair meshes now occur as ordinary slabs. Check LANDING and IfcRelAggregates.",
            }
        ]
    return []


def has_errors(issues):
    return any(x["severity"] == "error" for x in issues)


def evaluate(
    candidate,
    reference=None,
    pitch=25,
    *,
    observe_candidate=None,
    observe_reference=None,
):
    start = perf_counter()
    report = {
        "pitch_mm": pitch,
        "tolerance_mm": TOLERANCE,
        "status": "invalid",
        "total": None,
        "classes": {},
        "candidate_issues": [],
        "reference_issues": [],
    }
    try:
        cand, issues = load(candidate, observe_candidate)
        report["candidate_issues"] = issues
        report["counts"] = {k: len(cand.get(k, [])) for k in CLASSES}
        if reference is None:
            report["status"] = "invalid_candidate" if has_errors(issues) else "valid"
            return report
        ref_stats = {}
        ref, errors = load(reference, observe_reference, mode="reference", stats=ref_stats)
        report["reference_issues"] = errors
        if ref_stats:
            report["reference_coverage"] = ref_stats
        if has_errors(errors):
            report["status"] = "invalid_reference"
            return report
        issues.extend(check_landings(ref, cand))
        valid = not has_errors(issues)
        if not valid:
            report["total"] = 0.0
        stats = score_geometry(ref, cand, pitch=pitch, tolerance=TOLERANCE)
        raw = sum(stats[k]["f1"] for k in CLASSES) * 100 / len(CLASSES)
        report.update(
            status="scored" if valid else "invalid_candidate",
            classes=stats,
            raw_f1_percent=raw,
            total=raw if valid else 0.0,
        )
    except (ArithmeticError, ValueError, RuntimeError, IndexError, MemoryError) as exc:
        report.update(
            status="evaluation_failed",
            failure=problem("evaluation_failed", f"{type(exc).__name__}: {exc}"),
        )
    finally:
        report["elapsed_ms"] = round((perf_counter() - start) * 1000, 2)
    return report


def cases(root, validate):
    if not root.is_dir():
        raise ValueError("--cases-dir must be a directory")
    folders = (
        [root]
        if any((root / n).is_file() for n in ("candidate.ifc", "reference.ifc"))
        else sorted(p for p in root.iterdir() if p.is_dir())
    )
    if not folders:
        raise ValueError("no cases found")
    for folder in folders:
        yield (
            folder.name,
            folder / "candidate.ifc",
            None if validate else folder / "reference.ifc",
        )


def matrix(rows, color):
    def cell(value):
        if value is None:
            return "      -"
        field = f"{value:7.2f}"
        if not color:
            return field
        fg = 32 if value >= 95 else 33 if value >= 70 else 31
        return f"\x1b[{fg}m{field}\x1b[0m"

    print(f"{'Case':20}", *(f"{k:>7}" for k in CLASSES), "  Total  Status")
    for key, row in rows.items():
        values = row["classes"]
        cells = [cell(100 * values[k]["f1"] if k in values else None) for k in CLASSES]
        name = "".join(c if c.isprintable() else "?" for c in key)
        print(f"{name:20}", *cells, cell(row["total"]), row["status"])


def main(argv=None):
    parser = argparse.ArgumentParser(prog="eval-ifc", description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--cases-dir", type=Path)
    source.add_argument("--candidate", type=Path)
    parser.add_argument("--reference", type=Path)
    parser.add_argument("--out-dir", type=Path, required=True)
    parser.add_argument("--validate-only", action="store_true")
    parser.add_argument(
        "--pitch",
        type=int,
        choices=(10, 25, 50),
        default=25,
        help="sampling pitch in mm",
    )
    args = parser.parse_args(argv)
    if bool(args.reference) != bool(args.candidate and not args.validate_only):
        parser.error("--reference is required only for a single comparison")
    if args.cases_dir and args.out_dir.resolve().is_relative_to(
        args.cases_dir.resolve()
    ):
        parser.error(
            "choose an --out-dir outside --cases-dir so no output can hide a case"
        )
    start = perf_counter()
    try:
        jobs = (
            cases(args.cases_dir, args.validate_only)
            if args.cases_dir
            else [(args.candidate.stem, args.candidate, args.reference)]
        )
        rows = {k: evaluate(c, r, args.pitch) for k, c, r in jobs}
        if not rows:
            raise ValueError("no input cases separate from output")
    except ValueError as exc:
        parser.error(str(exc))
    valid = [row["total"] for row in rows.values() if row["total"] is not None]
    report = {
        "format": "eval-ifc/1",
        "ifcopenshell": ifcopenshell.version,
        "numpy": np.__version__,
        "cases": rows,
        "mean": sum(valid) / len(valid) if valid and len(valid) == len(rows) else None,
        "elapsed_ms": round((perf_counter() - start) * 1000, 2),
    }
    args.out_dir.mkdir(parents=True, exist_ok=True)
    payload = json.dumps(
        report,
        ensure_ascii=False,
        indent=2,
        allow_nan=False,
        default=lambda v: v.item(),
    )
    with NamedTemporaryFile(
        mode="w", dir=args.out_dir, delete=False, encoding="utf8"
    ) as f:
        f.write(payload + "\n")
    os.replace(f.name, args.out_dir / "score.json")
    matrix(rows, sys.stdout.isatty() and "NO_COLOR" not in os.environ)
    return int(any(row["status"] not in ("scored", "valid") for row in rows.values()))


if __name__ == "__main__":
    sys.exit(main())
