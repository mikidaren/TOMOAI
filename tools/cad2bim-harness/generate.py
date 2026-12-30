"""Build original stress cases outside the source tree. Never reads model answers."""

import argparse
import hashlib
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter

from stress_cases import cases
from stress_dxf import write_dxf
from stress_ifc import write_ifc

DISCIPLINES = ("architecture", "structure")
FAMILIES = (
    "grid",
    "datums",
    "windows",
    "flights",
    "scissors",
    "pitch",
    "hip",
    "foundations",
    "dirty",
    "scale",
)


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def generate(root, index, large=False):
    start = perf_counter()
    if not 1 <= index <= len(FAMILIES):
        raise ValueError("unknown family index")
    key = FAMILIES[index - 1]
    destination = root / key
    if destination.exists():
        raise FileExistsError(f"choose a fresh directory: {destination}")
    levels, parts, notes = cases(index, large)
    root.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=root) as tmp:
        case = Path(tmp)
        inputs = case / "input"
        inputs.mkdir()
        for name in DISCIPLINES:
            write_dxf(inputs / (name + ".dxf"), levels, parts, index, name, large)
        write_ifc(case / "reference.ifc", levels, parts)
        (case / "instruction.md").write_text(
            notes.rstrip() + "\n", encoding="utf-8", newline="\n"
        )
        files = {
            path.relative_to(case).as_posix(): {
                "bytes": path.stat().st_size,
                "sha256": digest(path),
            }
            for path in sorted(case.rglob("*"))
            if path.is_file()
        }
        count = sum("size" in p for p in parts)
        if large and (
            count < 5000
            or min(v["bytes"] for k, v in files.items() if k.endswith(".dxf"))
            < 40 * 1024**2
        ):
            raise ValueError("scale target was not reached")
        case.rename(destination)
    return {
        "family": key,
        "levels": len(levels),
        "solids": count,
        "files": files,
        "elapsed_ms": round((perf_counter() - start) * 1000, 2),
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--out-dir", "--cases-dir", type=Path, required=True, dest="out_dir"
    )
    parser.add_argument("--family", choices=FAMILIES)
    parser.add_argument(
        "--large",
        action="store_true",
        help="use large scale family instead of the small version",
    )
    args = parser.parse_args(argv)
    if args.large and args.family not in (None, "scale"):
        parser.error("--large only applies to scale")
    if args.out_dir.resolve().is_relative_to(Path(__file__).resolve().parents[2]):
        parser.error("generate outside the repository")
    requested = [key for key in FAMILIES if not args.family or key == args.family]
    if any((args.out_dir / key).exists() for key in requested):
        parser.error("destination already exists, choose a fresh output")
    rows = []
    for index, key in enumerate(FAMILIES, 1):
        if not args.family or args.family == key:
            row = generate(args.out_dir, index, args.large and key == "scale")
            rows.append(row)
            print(key, row["solids"], "solids", row["elapsed_ms"], "ms", flush=True)
    return rows


if __name__ == "__main__":
    main()
