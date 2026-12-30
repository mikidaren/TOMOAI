"""Check generated drawings and references against real CLI contracts and E1."""

import argparse
import json
import subprocess
from pathlib import Path
from tempfile import TemporaryFile
from time import perf_counter

from eval_ifc import CLASSES, evaluate
from generate import DISCIPLINES, digest


def native(exe, *args, timeout=180):
    start = perf_counter()
    with TemporaryFile() as out:
        result = subprocess.run(
            [str(exe), *map(str, args)],
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=subprocess.PIPE,
            timeout=timeout,
            check=False,
        )
        out.seek(0)
        try:
            payload = json.load(out)
        except (ValueError, UnicodeError):
            payload = {"error": "not JSON"}
        if not isinstance(payload, dict):
            raise TypeError("native report is not an object")
    return result.returncode, payload, round((perf_counter() - start) * 1000, 2)


def inspect(exe, path):
    code, doc, ms = native(exe, "inspect", path, "--json")
    count = doc.get("object_count", 0)
    curves = doc.get("curve_count", 0)
    exact_code, page, exact_ms = native(
        exe, "kernel", "dxf-inspect-exact", path, "--limit", 2
    )
    eligible = page.get("curve_page", {}).get("eligible")
    metres = page.get("report", {}).get("metres_per_source_unit")
    ok = (
        code == 0
        and doc.get("ok") is True
        and doc.get("format") == "dxf"
        and type(count) is int
        and count > 0
        and exact_code == 0
        and type(curves) is int
        and curves > 0
        and eligible == curves
        and metres == 0.001
    )
    return {
        "ok": ok,
        "objects": count,
        "curves": curves,
        "eligible": eligible,
        "metres_per_unit": metres,
        "exact_code": exact_code,
        "exact_ms": exact_ms,
        "bytes": path.stat().st_size,
        "code": code,
        "elapsed_ms": ms,
        "sha256": digest(path),
    }


def lint(exe, path):
    code, doc, ms = native(exe, "lint-ifc", path, "--json")
    return {
        "ok": code == 0
        and doc.get("status") == "verified"
        and doc.get("issues") == []
        and doc.get("schema") == "IFC4",
        "status": doc.get("status"),
        "issues": doc.get("issues", []),
        "class_counts": doc.get("class_counts", {}),
        "code": code,
        "elapsed_ms": ms,
    }


def audit(case, exe):
    path = case / "reference.ifc"
    drawings = {
        name: inspect(exe, case / "input" / (name + ".dxf")) for name in DISCIPLINES
    }
    native_report = lint(exe, path)
    score = evaluate(path, path)
    passed = (
        bool((case / "instruction.md").read_text(encoding="utf8").strip())
        and not score["candidate_issues"]
        and score["total"] == 100
        and all(score["counts"][k] > 0 for k in CLASSES)
        and native_report["ok"]
        and all(d["ok"] for d in drawings.values())
    )
    return {
        "ok": passed,
        "drawings": drawings,
        "lint": native_report,
        "score": score,
        "instruction_sha256": digest(case / "instruction.md"),
        "reference_sha256": digest(path),
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cases-dir", required=True, type=Path)
    parser.add_argument("--out-dir", required=True, type=Path)
    parser.add_argument("--tomo3d", required=True, type=Path)
    args = parser.parse_args(argv)
    exe = args.tomo3d.resolve(strict=True)
    if args.out_dir.resolve().is_relative_to(args.cases_dir.resolve()):
        parser.error("keep results outside cases")
    args.out_dir.mkdir(parents=True, exist_ok=True)
    data = {"tomo3d_sha256": digest(exe), "cases": {}}
    folders = (
        [args.cases_dir]
        if (args.cases_dir / "input").is_dir()
        else sorted(p for p in args.cases_dir.iterdir() if p.is_dir())
    )
    if not folders:
        parser.error("no input directories")
    for case in folders:
        try:
            row = audit(case, exe)
        except (OSError, TypeError, ValueError, subprocess.SubprocessError) as exc:
            row = {"ok": False, "error": str(exc)}
        data["cases"][case.name] = row
        print(
            case.name,
            row["ok"],
            row.get("lint", {}).get("status"),
            row.get("score", {}).get("total"),
            flush=True,
        )
        (args.out_dir / "audit.json").write_text(
            json.dumps(data, indent=2, default=lambda v: v.item()), encoding="utf8"
        )
    return int(not all(r["ok"] for r in data["cases"].values()))


if __name__ == "__main__":
    raise SystemExit(main())
