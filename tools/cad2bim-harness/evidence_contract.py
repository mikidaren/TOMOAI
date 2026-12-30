"""Source-bound extraction metrics for paired DXF files."""

import argparse
import json
import os
import subprocess
from collections import Counter, defaultdict
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter

from evidence_metrics import metrics
from generate import DISCIPLINES, FAMILIES, digest
from stress_cases import cases
from stress_dxf import write_dxf


def index(value, limit):
    if type(value) is not int or not 0 <= value < limit:
        raise ValueError("Out-of-range native witness index")
    return value


def page(report, item, *kinds):
    for kind in kinds:
        i = index(item[kind + "_index"], report["source_" + kind + "_count"])
        if item[kind + "_page"] != i // 256:
            raise ValueError(f"Wrong {kind} page")


def verify(doc, sha):
    r = doc["report"]
    if (
        doc["inspection_only"] is not True
        or doc["source"]["source_sha256"] != sha
        or doc["source_occurrence_geometry"] is not False
        or r["schema"] != "tomo.dxf-building-evidence/1"
        or r["page_size"] != 256
        or r["construction_approved"] is not False
        or r["measurement_verified"] is not False
        or r["geometry_complete"] is not True
        or not 0 < r["metres_per_source_unit"] < float("inf")
    ):
        raise ValueError("Invalid source, permissions, coverage or units")
    for line, p in zip(r["lines"], r["line_pages"], strict=True):
        page(r, p, "record", "curve")
        if line["ordinal"] != p["record_index"] + 1:
            raise ValueError("Wrong line ordinal")
    for _, p in zip(r["labels"], r["label_pages"], strict=True):
        page(r, p, "locator")
    for item in r["circles"]:
        page(r, item["page"], "record", "curve")
    for item in r["dimensions"]:
        page(r, item["page"], "locator")

    def lines(items):
        for i in items:
            index(i, len(r["lines"]))

    for w in r["windows"]:
        lines(w["parallel_lines"])
        for side in w["wall_end_lines"]:
            lines(side)
    for s in r["stairs"]:
        lines(s["tread_lines"])
        lines(s["break_lines"])
        lines(s["start_end_lines"])
        if s.get("arrow"):
            lines([s["arrow"]["shaft_line"], *s["arrow"]["head_lines"]])
    for family in r["axis_grid"]["families"]:
        for axis in family["axes"]:
            for witness in axis["witnesses"]:
                lines([witness["line"]])
                for b in witness["bubbles"]:
                    index(b["circle"], len(r["circles"]))
                    index(b["label"], len(r["labels"]))
        for span in family["adjacent_spans"] + family["dimension_matches"]:
            for end in ("from_axis", "to_axis"):
                index(span[end], len(family["axes"]))
        for dim in family["dimension_matches"]:
            index(dim["dimension"], len(r["dimensions"]))
    return r


def extract(exe, path, sha, timeout):
    with TemporaryDirectory() as t:
        packet = Path(t) / "packet.json"
        args = [
            exe,
            "kernel",
            "dxf-building-evidence",
            path,
            "--out",
            packet,
            "--units",
            "declared",
            "--tolerance-mm",
            "5",
            "--page-size",
            "256",
            "--expect-source-sha256",
            sha,
        ]
        start = perf_counter()
        subprocess.run(
            args,
            timeout=timeout,
            check=True,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        ms = round((perf_counter() - start) * 1000, 3)
        if packet.stat().st_size > 512 * 1024**2:
            raise ValueError("Packet exceeds 512 MiB")
        return json.loads(packet.read_bytes()), ms


def expected_digest(family, role):
    levels, parts, _ = cases(family)
    with TemporaryDirectory() as t:
        source = Path(t) / "input.dxf"
        write_dxf(source, levels, parts, family, role, False)
        return digest(source)


def inspect(path, role, name, args):
    sha = digest(path)
    if args.packets_dir:
        packet = args.packets_dir / name / (role + ".json")
        doc, ms = json.loads(packet.read_bytes()), None
    else:
        doc, ms = extract(args.tomo3d, path, sha, args.timeout)
    r = verify(doc, sha)
    if digest(path) != sha:
        raise ValueError("Source changed during extraction")
    row = {
        "sha256": sha,
        "elapsed_ms": ms,
        "metrics": None,
        "windows": len(r["windows"]),
        "stairs": len(r["stairs"]),
        "axis_families": len(r["axis_grid"]["families"]),
        "dimension_matches": r["axis_grid"]["matched_dimension_count"],
        "measurement_verified": False,
        "construction_approved": False,
        "example": {
            k: r[k][:1] for k in ("windows", "stairs", "line_pages", "label_pages")
        },
    }
    row["example"]["axis_family"] = r["axis_grid"]["families"][:1]
    if name in FAMILIES:
        family = FAMILIES.index(name) + 1
        if sha == expected_digest(family, role):
            if r["metres_per_source_unit"] != 0.001:
                raise ValueError("E2 requires millimetres")
            row["metrics"] = metrics(family, role, r)
    return row


def rates(counter):
    tp, fp, fn = (counter[k] for k in ("tp", "fp", "fn"))
    return {
        "tp": tp,
        "fp": fp,
        "fn": fn,
        "precision": tp / (tp + fp) if tp + fp else None,
        "recall": tp / (tp + fn) if tp + fn else None,
    }


def audit(args):
    rows = {}
    totals = defaultdict(Counter)
    scored = 0
    failures = 0
    elapsed = []
    for case in sorted(args.cases_dir.iterdir()):
        if not case.is_dir():
            continue
        base = case / "input" if (case / "input").is_dir() else case
        for role in DISCIPLINES:
            key = f"{case.name}/{role}"
            try:
                row = inspect(base / (role + ".dxf"), role, case.name, args)
                if row["elapsed_ms"] is not None:
                    elapsed.append(row["elapsed_ms"])
                if row["metrics"] is not None:
                    scored += 1
                    for group, stats in row["metrics"].items():
                        totals[group].update({k: stats[k] for k in ("tp", "fp", "fn")})
            except (
                OSError,
                ValueError,
                KeyError,
                IndexError,
                TypeError,
                subprocess.SubprocessError,
            ) as exc:
                row = {"error": str(exc)}
                failures += 1
            rows[key] = row
    return {
        "mode": "replay" if args.packets_dir else "native",
        "executable_sha256": None if args.packets_dir else digest(args.tomo3d),
        "failures": failures,
        "scored": scored,
        "elapsed_ms": round(sum(elapsed), 3) if elapsed else None,
        "totals": {k: rates(v) for k, v in totals.items()},
        "drawings": rows,
    }


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--cases-dir", required=True, type=Path)
    p.add_argument("--out-dir", required=True, type=Path)
    source = p.add_mutually_exclusive_group()
    source.add_argument("--tomo3d", type=Path, default=os.getenv("TOMO3D_CLI"))
    source.add_argument("--packets-dir", type=Path)
    p.add_argument("--timeout", type=int, default=180)
    p.add_argument("--require-e2", action="store_true")
    args = p.parse_args(argv)
    if not args.packets_dir and not (args.tomo3d and args.tomo3d.is_file()):
        p.error("Provide --tomo3d EXE or --packets-dir CAPTURES")
    if args.out_dir.resolve().is_relative_to(
        args.cases_dir.resolve()
    ) or args.out_dir.resolve().is_relative_to(Path(__file__).resolve().parents[2]):
        p.error("Use a private output directory outside inputs and checkout")
    result = audit(args)
    args.out_dir.mkdir(parents=True, exist_ok=True)
    (args.out_dir / "evidence.json").write_text(
        json.dumps(result, allow_nan=False, indent=2) + "\n", encoding="utf8"
    )
    print(json.dumps({k: v for k, v in result.items() if k != "drawings"}))
    return int(
        not result["drawings"]
        or result["failures"] > 0
        or (args.require_e2 and result["scored"] != len(FAMILIES) * 2)
    )


if __name__ == "__main__":
    raise SystemExit(main())
