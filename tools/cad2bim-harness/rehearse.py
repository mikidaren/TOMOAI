"""Run paired inputs offline, score expected outputs and publish diagnostics."""

import argparse
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter

from diagnose import compare_with_score
from diagnostic_view import render
from eval_ifc import matrix
from generate import FAMILIES, digest, generate
from package_ifc import verify
from regression import assess
from run_batch import inputs, read, save
from run_batch import main as batch_main


def corpus(root, resume):
    if not resume:
        for index in range(1, len(FAMILIES) + 1):
            generate(root, index)
    if {p.name for p in root.iterdir() if p.is_dir()} != set(FAMILIES):
        raise ValueError("Synthetic rehearsal requires all ten families")
    if resume:
        with TemporaryDirectory() as scratch:
            for i, name in enumerate(FAMILIES, 1):
                pins = generate(Path(scratch), i)["files"]
                for key, item in pins.items():
                    if digest(root / name / key) != item["sha256"]:
                        raise ValueError(f"Changed generated file {name}/{key}")


def verified_product(case, batch, row):
    path = batch / "products" / (case.name + ".ifc")
    if (
        row.get("ok")
        and path.is_file()
        and not path.is_symlink()
        and (
            row["key"]["inputs"] == {p.name: digest(p) for p in inputs(case)}
            and digest(path) == row["sha256"]
        )
    ):
        return path
    return None


def report(root, batch, dest, previous=None):
    health = read(batch / "health.json")
    old = read(previous / "batch" / "health.json")["cases"] if previous else {}
    scores = {}
    diagnostics = {}
    pins = {}
    failures = []
    prior = {}
    with TemporaryDirectory() as scratch:
        absent = Path(scratch) / "missing.ifc"
        for case in sorted(p for p in root.iterdir() if p.is_dir()):
            name = case.name
            row = health["cases"].get(name, {})
            product = verified_product(case, batch, row)
            answer = case / "reference.ifc"
            before = None
            if previous:
                before = verified_product(case, previous / "batch", old.get(name, {}))
                if not before:
                    failures.append(
                        f"{name}: previous prediction missing or inputs changed"
                    )
            if not product:
                failures.append(f"{name}: missing or unverified prediction")
            else:
                pins[product.name] = row["sha256"]
            view, score, prev = compare_with_score(product or absent, answer, before)
            if prev:
                prior[name] = prev
            scores[name] = score
            diagnostics[name] = view
    if health["status"] == "verified":
        try:
            if verify(batch / "models.zip", pins) != health["archive"]:
                failures.append("Submission archive changed")
        except (ValueError, OSError, KeyError) as exc:
            failures.append(f"Submission archive: {exc}")
    gate = assess(scores, health, prior if previous else None)
    if failures:
        gate["failures"].extend(failures)
        gate["ok"] = False
    dest.mkdir(parents=True, exist_ok=True)
    save(
        dest / "score.json",
        {"format": "eval-ifc/1", "cases": scores, "mean": gate["mean"]},
    )
    save(dest / "diagnostics.json", diagnostics)
    html, md = render(diagnostics)
    (dest / "report.html").write_text(html, encoding="utf8")
    (dest / "summary.md").write_text(md, encoding="utf8")
    matrix(scores, sys.stdout.isatty())
    return gate


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    for key in ("cases-dir", "out-dir", "previous-run"):
        p.add_argument(
            "--" + key, type=lambda x: Path(x).resolve(), required=key == "out-dir"
        )
    p.add_argument("--tomoai")
    p.add_argument("--tomo3d")
    p.add_argument("--resume", action="store_true")
    p.add_argument("--repeat", type=int, default=1)
    cfg = p.parse_args(argv)
    out = cfg.out_dir
    if out.is_relative_to(Path(__file__).resolve().parents[2]):
        p.error("Choose a private output directory outside the repository")
    for folder in (cfg.cases_dir, cfg.previous_run):
        if folder and (out.is_relative_to(folder) or folder.is_relative_to(out)):
            p.error("Keep input, previous run and output separate")
    if cfg.repeat < 1:
        p.error("--repeat must be positive")
    marker = out / "gate.json"
    mode = "external" if cfg.cases_dir else "e2"
    if cfg.resume:
        if not marker.is_file() or read(marker).get("corpus") != mode:
            p.error("Resume requires a matching rehearsal directory")
    elif out.exists() and any(out.iterdir()):
        p.error("Choose a fresh output directory or --resume")
    out.mkdir(parents=True, exist_ok=True)
    started = perf_counter()
    save(marker, {"corpus": mode, "ok": False, "status": "running"})
    root = cfg.cases_dir or out / "cases"
    batch = out / "batch"
    try:
        if not cfg.cases_dir:
            corpus(root, cfg.resume)
        args = [
            "--cases-dir",
            str(root),
            "--out-dir",
            str(batch),
            "--timeout",
            "180",
            "--memory-mb",
            "4096",
            "--repeat",
            str(cfg.repeat),
        ]
        for tool in ("tomoai", "tomo3d"):
            if getattr(cfg, tool):
                args.extend(["--" + tool, getattr(cfg, tool)])
        if cfg.resume:
            args.append("--resume")
        code = batch_main(args)
        gate = report(root, batch, out, cfg.previous_run)
        if code:
            gate["ok"] = False
            gate["failures"].append("Batch incomplete")
        gate.update(
            corpus=mode,
            status="finished",
            elapsed_ms=round((perf_counter() - started) * 1000, 2),
        )
    except (ValueError, KeyError, RuntimeError, OSError, SystemExit) as exc:
        gate = {"corpus": mode, "ok": False, "status": "failed", "failures": [str(exc)]}
    save(marker, gate)
    print(marker, gate["status"], "PASS" if gate["ok"] else "FAIL")
    return int(not gate["ok"])


if __name__ == "__main__":
    raise SystemExit(main())
