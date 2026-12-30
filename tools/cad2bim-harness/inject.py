"""Generate a synthetic two-storey regression with five simultaneous defects."""

import argparse
import json
from pathlib import Path
from shutil import copyfile
from tempfile import TemporaryDirectory

from stress_cases import cases
from stress_ifc import write_ifc


def make_faults(root: Path) -> dict:
    """All signed displacements are candidate minus reference, in millimetres."""
    root = root.resolve()
    if root.is_relative_to(Path(__file__).resolve().parents[2]):
        raise ValueError("generate outside the repository")
    names = ("reference.ifc", "candidate.ifc", "prev_candidate.ifc")
    if any((root / name).exists() for name in names):
        raise FileExistsError("choose a fresh case directory")

    levels, reference, _ = cases(10)
    dx, dy = 350, -225
    dz = {"L1": 0, "L2": 80}
    # The asymmetric bay with a stair and two different windows removes
    # rotational ambiguity that would remain in the column grid alone.
    confused = next(
        p
        for p in reference
        if p["kind"] == "IfcColumn"
        and p["origin"][:2] == (7800, 3800)
        and p["level"] == "L1"
    )
    missing = next(
        p for p in reference if p["kind"] == "IfcWindow" and p["level"] == "L2"
    )
    extra = {
        "kind": "IfcRailing",
        "name": "L1-ExtraGuard",
        "level": "L1",
        "origin": (6500, 5500, 0),
        "size": (1250, 60, 1000),
    }
    candidate = []
    for part in [*reference, extra]:
        if part is missing:
            continue
        item = part.copy()
        if part is confused:
            item["kind"] = "IfcWall"
        # E2 gives absolute origins even for members of stair assemblies.
        # Keep the published storey elevations fixed, shift each body once.
        if "origin" in item:
            x, y, z = item["origin"]
            item["origin"] = (x + dx, y + dy, z + dz[item["level"]])
        candidate.append(item)

    root.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=root) as tmp:
        stage = Path(tmp)
        write_ifc(stage / "reference.ifc", levels, reference)
        write_ifc(stage / "candidate.ifc", levels, candidate)
        copyfile(stage / "reference.ifc", stage / "prev_candidate.ifc")
        for name in names:
            (stage / name).rename(root / name)
    return {
        "xy_mm": [dx, dy],
        "z_mm": dz,
        "confusion": {
            "level": "L1",
            "from": "Column",
            "to": "Wall",
            "name": confused["name"],
        },
        "missing": {"level": "L2", "class": "Window", "name": missing["name"]},
        "extra": {"level": "L1", "class": "Railing", "name": extra["name"]},
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out-dir", "--cases-dir", type=Path, required=True)
    print(json.dumps(make_faults(parser.parse_args(argv).out_dir), indent=2))


if __name__ == "__main__":
    main()
