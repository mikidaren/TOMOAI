"""Sequential, offline CAD2BIM jobs. Reference models never enter the staging area."""

import argparse
import json
import os
import shutil
from pathlib import Path
from tempfile import TemporaryDirectory, mkdtemp
from time import perf_counter

from eval_ifc import evaluate
from execution import run
from generate import digest
from package_ifc import _check_names, package


def save(path, data):
    tmp = path.with_suffix(".writing")
    tmp.write_text(
        json.dumps(data, indent=2, ensure_ascii=False, allow_nan=False) + "\n",
        encoding="utf8",
    )
    tmp.replace(path)


def read(path):
    return json.loads(path.read_text(encoding="utf8"))


def discover(value, env, *names):
    hint = value or os.getenv(env)
    for name in [hint] if hint else names:
        found = shutil.which(name)
        if found:
            return Path(found).resolve(strict=True)
    raise ValueError(f"Provide an executable via {env}")


def stage(source, target, expected):
    shutil.copy(source, target)
    if digest(target) != expected:
        raise ValueError(f"File changed during copy: {source.name}")
    return target


def invoke(row, key, command, root, logs, cfg):
    info = row[key] = run(
        list(map(str, command)), root, logs / key, cfg.timeout, cfg.memory_mb
    )
    if (
        info.get("error")
        or info["isolation"] == "unavailable"
        or info["timed_out"]
        or info["memory_exceeded"]
    ):
        raise RuntimeError(f"{key} interrupted: {info}")
    return info["exit_code"]


def probe(cfg, logs, row):
    with TemporaryDirectory() as temp:
        root = Path(temp).resolve()
        exe = stage(cfg.ai, root / cfg.ai.name, cfg.pins["ai"])
        if invoke(row, "probe", [exe, "cad2bim", "--help"], root, logs, cfg) != 0:
            raise ValueError("Offline command unavailable")
        doc = read(logs / "probe" / "stdout.bin")
        usage = doc["usage"].splitlines()[0]
        if doc.get("provider_calls") != 0 or not all(
            token in usage
            for token in (
                "cad2bim ARCHITECTURE_DXF STRUCTURE_DXF INSTRUCTION_MD",
                "--out",
                "--native",
                "autonomous_complete",
            )
        ):
            raise ValueError("Unsupported offline CLI contract")
        return usage


def inputs(case):
    base = case / "input" if (case / "input").is_dir() else case
    return [base / "architecture.dxf", base / "structure.dxf", case / "instruction.md"]


def reconstruct(cfg, case, pins, logs, row, usage, target):
    with TemporaryDirectory() as temp:
        root = Path(temp).resolve()
        ai = stage(cfg.ai, root / ("tomoai" + cfg.ai.suffix), cfg.pins["ai"])
        native = stage(
            cfg.native, root / ("tomo3d" + cfg.native.suffix), cfg.pins["native"]
        )
        files = [stage(p, root / p.name, pins[p.name]) for p in inputs(case)]
        output = root / "result"
        command = [
            ai,
            "cad2bim",
            *files,
            "--native",
            native,
            "--out",
            output,
            "--mode",
            "autonomous_complete",
        ]
        if "--source-time-budget-seconds" in usage:
            command += ["--source-time-budget-seconds", str(cfg.timeout)]
        if "--axis-match-tolerance-mm" in usage:
            command += ["--axis-match-tolerance-mm", "1"]
        code = invoke(row, "model", command, root, logs, cfg)
        result = read(output / "result.json")
        save(logs / "result.json", result)
        row.update(
            complete=result.get("complete_reconstruction_claim") is True,
            state=result.get("state"),
            source=result.get("source_completion_status"),
            provider_calls=result.get("provider_calls"),
            stages=[
                {"stage": s.get("stage"), "receipt": s.get("receipt_state")}
                for s in (result.get("reconstruction") or {}).get("stages", [])
            ],
        )
        if code != 0:
            raise RuntimeError(f"Model exit {code}: {row['state']}")
        check_result(result, output, pins, cfg, target)
    validate(cfg, target, logs, row)


def check_result(doc, output, pins, cfg, target):
    if (
        doc["schema"] != "tomoai.offline-cad2bim-result/1"
        or doc["provider_calls"] != 0
        or doc["original_inputs_unchanged"] is not True
        or doc["exit_code"] != 0
        or doc["ifc_export_status"] != "written"
        or doc["native_sha256"] != cfg.pins["native"]
        or doc["export_native_sha256"] != cfg.pins["native"]
    ):
        raise ValueError("Inconsistent offline provenance")
    if len(doc["input_pins"]) != 3 or {
        i["role"]: i["sha256"] for i in doc["input_pins"]
    } != {
        "architectural": pins["architecture.dxf"],
        "structural": pins["structure.dxf"],
        "instruction": pins["instruction.md"],
    }:
        raise ValueError("Input SHA mismatch")
    artifact = doc["ifc"]
    path = Path(artifact["path"])
    if not path.is_absolute():
        path = output / path
    if (
        path.is_symlink()
        or not any(
            parent.samefile(output) for parent in path.resolve(strict=True).parents
        )
        or path.suffix.lower() != ".ifc"
    ):
        raise ValueError("Unexpected IFC path")
    stage(path, target, artifact["sha256"])


def validate(cfg, target, logs, row):
    row.update(sha256=digest(target), bytes=target.stat().st_size)
    report = evaluate(target)
    row.update(
        counts=report.get("counts", {}),
        issues=report["candidate_issues"],
        validation=report["status"],
    )
    with TemporaryDirectory() as temp:
        root = Path(temp).resolve()
        native = stage(cfg.native, root / cfg.native.name, cfg.pins["native"])
        model = stage(target, root / "model.ifc", row["sha256"])
        code = invoke(
            row, "lint", [native, "lint-ifc", model, "--json"], root, logs, cfg
        )
        lint = read(logs / "lint" / "stdout.bin")
        row.update(native_status=lint["status"], native_issues=lint["issues"])
        if (
            report["status"] != "valid"
            or code
            or lint["status"] != "verified"
            or lint["issues"]
            or lint["schema"] != "IFC4"
        ):
            raise ValueError("IFC failed independent or native validation")


def process(cfg, case, usage, logs, product, previous):
    row = {"ok": False, "attempts": []}
    start = perf_counter()
    try:
        pins = {p.name: digest(p) for p in inputs(case)}
        key = row["key"] = {
            "inputs": pins,
            "tools": cfg.pins,
            "usage": usage,
            "repeat": cfg.repeat,
            "timeout": cfg.timeout,
            "memory_mb": cfg.memory_mb,
            "version": 1,
        }
        if (
            cfg.resume
            and previous.get("ok") is True
            and previous.get("key") == key
            and product.is_file()
            and digest(product) == previous.get("sha256")
            and evaluate(product)["status"] == "valid"
        ):
            return dict(previous, resumed=True)
        for i in range(cfg.repeat):
            run_dir = logs / str(i)
            attempt = {"log": str(run_dir.relative_to(cfg.out_dir))}
            row["attempts"].append(attempt)
            target = run_dir / "candidate.ifc"
            reconstruct(cfg, case, pins, run_dir, attempt, usage, target)
            if i == 0:
                first = target
                row.update(
                    sha256=attempt["sha256"],
                    bytes=attempt["bytes"],
                    counts=attempt["counts"],
                )
            elif row["sha256"] != attempt["sha256"]:
                row["deterministic"] = False
                comparison = evaluate(target, first)
                save(run_dir / "repeat-score.json", comparison)
                row["repeat_geometry_f1_percent"] = comparison["total"]
                raise ValueError("Repeat IFC SHA mismatch")
        row["deterministic"] = True if cfg.repeat > 1 else None
        shutil.copyfile(first, product.with_suffix(".new"))
        product.with_suffix(".new").replace(product)
        row["ok"] = True
    except Exception as exc:  # noqa: BLE001 - preserve per-case diagnostics at the batch boundary
        row["error"] = f"{type(exc).__name__}: {exc}"
    row["elapsed_ms"] = round(1000 * (perf_counter() - start), 2)
    row["peak_rss_bytes"] = max(
        (
            a.get(k, {}).get("peak_rss_bytes", 0)
            for a in row["attempts"]
            for k in ("model", "lint")
        ),
        default=0,
    )
    return row


def batch(cfg):
    cases = sorted(p for p in cfg.cases_dir.iterdir() if p.is_dir())
    _check_names([p.name + ".ifc" for p in cases])
    out = cfg.out_dir
    if out.is_relative_to(Path(__file__).resolve().parents[2]):
        raise ValueError("Keep batch artifacts outside the repository")
    if out.is_relative_to(cfg.cases_dir) or cfg.cases_dir.is_relative_to(out):
        raise ValueError("Keep cases and output separate")
    out.mkdir(parents=True, exist_ok=True)
    manifest = out / "health.json"
    previous = {}
    if cfg.resume and manifest.exists():
        saved = read(manifest)
        if saved.get("schema") != "cad2bim-health/1":
            raise ValueError("Unrecognized resume manifest")
        previous = saved["cases"]
    if any(out.iterdir()) and not (cfg.resume and manifest.is_file()):
        raise ValueError("Use a fresh output directory or --resume")
    archive = out / "models.zip"
    archive.unlink(missing_ok=True)
    products = out / "products"
    products.mkdir(exist_ok=True)
    logs = Path(mkdtemp(dir=out, prefix="logs-"))
    cfg.pins = {"ai": digest(cfg.ai), "native": digest(cfg.native)}
    health = {
        "tools": cfg.pins,
        "cases": {p.name: previous[p.name] for p in cases if p.name in previous},
        "status": "running",
        "schema": "cad2bim-health/1",
    }
    save(manifest, health)
    try:
        usage = probe(cfg, logs, health)
        files = {}
        for case in cases:
            name = case.name
            product = products / (name + ".ifc")
            row = process(
                cfg, case, usage, logs / name, product, previous.get(name, {})
            )
            health["cases"][name] = row
            if row["ok"]:
                files[product.name] = product
            else:
                product.unlink(missing_ok=True)
            print(name, "verified" if row["ok"] else row["error"], flush=True)
            save(manifest, health)
        if len(files) == len(cases):
            health["archive"] = package(archive, files)
            health["complete_claims"] = all(
                a["complete"] for r in health["cases"].values() for a in r["attempts"]
            )
            health["status"] = "verified"
            if not health["complete_claims"]:
                print(
                    "Warning: validated files include partial reconstruction. See health.json."
                )
        else:
            health["status"] = "incomplete"
    except Exception as exc:  # noqa: BLE001 - preserve per-case diagnostics at the batch boundary
        health.update(status="failed", error=f"{type(exc).__name__}: {exc}")
        print(health["error"])
    save(manifest, health)
    return 0 if health["status"] == "verified" else 2


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    for flag in ("cases-dir", "out-dir"):
        p.add_argument("--" + flag, type=lambda v: Path(v).resolve(), required=True)
    for flag in ("timeout", "memory-mb", "repeat"):
        p.add_argument(
            "--" + flag,
            type=int,
            default={"timeout": 600, "memory-mb": 8192, "repeat": 1}[flag],
        )
    p.add_argument("--tomoai")
    p.add_argument("--tomo3d")
    p.add_argument("--resume", action="store_true")
    cfg = p.parse_args(argv)
    if min(cfg.timeout, cfg.memory_mb, cfg.repeat) < 1:
        p.error("Limits and repeat count must be positive")
    try:
        cfg.ai = discover(cfg.tomoai, "TOMOAI_CLI", "tomoai")
        cfg.native = discover(cfg.tomo3d, "TOMO3D_CLI", "tomo3d", "tomo-cli")
        return batch(cfg)
    except (ValueError, OSError) as exc:
        p.error(str(exc))


if __name__ == "__main__":
    raise SystemExit(main())
