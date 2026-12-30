"""Two open pavilions with explicit grid registration and paired level evidence."""

import argparse
from pathlib import Path
from tempfile import TemporaryDirectory

from stress_cases import cases
from stress_dxf import LAYERS, SPACING, Drawing
from stress_ifc import write_ifc

WIDTHS = {"pavilion": 400, "gallery": 500}


class Plan(Drawing):
    def record(self, *tags):
        super().record(*("ANSI_936" if v == "ANSI_1252" else v for v in tags))

    def text(self, p, value, height=150, angle=0):
        if " PLAN " in value:
            value = self.title
        super().text(p, value, height, angle)

    def datums(self):
        self.shift = 0
        if self.structure:
            for i, row in enumerate(
                [
                    ("层号", "建筑标高(m)", "结构标高(m)", "结构层高(mm)"),
                    ("1", "0.000", "0.000", "3200"),
                    ("2", "3.200", "3.200", "3200"),
                    ("roof", "6.400", "6.400", "—"),
                ]
            ):
                for x, label in zip((0, 2200, 5500, 8000), row, strict=True):
                    self.text((x, 20000 - 1100 * i), label)
        else:
            for x in (0, 12000):
                for i, key in enumerate(("1F", "2F", "roof")):
                    self.entity(
                        "TEXT",
                        "ELEV",
                        100,
                        "AcDbText",
                        *self.point((x, 15000 + i * 3200)),
                        40,
                        150,
                        1,
                        f"{3.2 * i:.3f}({key})",
                        50,
                        0,
                        100,
                        "AcDbText",
                    )


def pavilion(width):
    levels, source, _ = cases(10)
    parts = [p for p in source if p["kind"] not in {"IfcWall", "IfcDoor", "IfcWindow"}]
    # Centre the larger columns on the same grid and trim both beam ends.
    for p in parts:
        if p["kind"] not in {"IfcColumn", "IfcBeam"}:
            continue
        origin = list(p["origin"])
        size = list(p["size"])
        for axis in (0, 1):
            if size[axis] in (400, 3600):
                new = width if size[axis] == 400 else 4000 - width
                origin[axis] += (size[axis] - new) // 2
                size[axis] = new
        p.update(origin=tuple(origin), size=tuple(size))
    return levels, parts


def generate(root, key):
    width = WIDTHS[key]
    levels, parts = pavilion(width)
    root.mkdir(parents=True, exist_ok=True)
    destination = root / key
    if destination.exists():
        raise FileExistsError(destination)
    with TemporaryDirectory(dir=root) as temp:
        case = Path(temp)
        inputs = case / "input"
        inputs.mkdir()
        for role in ("architecture", "structure"):
            with (inputs / (role + ".dxf")).open(
                "w", encoding="gbk", newline="\r\n"
            ) as stream:
                d = Plan(stream, 10, role == "structure")
                d.begin(
                    {
                        "0",
                        "ANNO",
                        "FRAME",
                        "DIM",
                        "GRID",
                        "ELEV",
                        "VOID",
                        *(LAYERS[p["kind"]] for p in parts if "size" in p),
                    }
                )
                for i, (level, ffl) in enumerate(levels.items()):
                    d.shift = i * SPACING
                    d.ffl = ffl
                    d.title = "一二"[i] + (
                        "层结构平面图" if d.structure else "层平面图"
                    )
                    d.sheet(
                        level, ffl, [p for p in parts if p["level"] == level], False
                    )
                d.datums()
                d.record(0, "ENDSEC", 0, "EOF")
        write_ifc(case / "reference.ifc", levels, parts)
        (case / "instruction.md").write_text(
            f"""Architectural DXF origin is (0,0) mm. Positive X from axis A to axis B, span 4000 mm. Positive Y from axis 4 to axis 3, span 4000 mm. 以一层平面图为准。

Model the open two-storey {key} in IFC4. Remove 26000 mm in X for the second plan.
Ground and upper slabs are 200 mm thick with tops at 0 and 3200 mm.
Square {width} mm columns centred on grid intersections and 250 x 450 mm beams
clear between column faces end 200 mm below the next datum (3200 or 6400 mm).
Include two-flight stairs to the next datum with 260 mm going, 150 mm landings
and guards. No walls or infill. Use the elevation marks and structural table.
""",
            encoding="utf8",
            newline="\n",
        )
        case.rename(destination)
    return destination


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cases-dir", "--out-dir", required=True, type=Path)
    parser.add_argument("--family", choices=WIDTHS)
    args = parser.parse_args(argv)
    root = args.cases_dir.resolve()
    if root.is_relative_to(Path(__file__).resolve().parents[2]):
        parser.error("generate outside the repository")
    keys = [args.family] if args.family else list(WIDTHS)
    if any((root / key).exists() for key in keys):
        parser.error("destination already exists")
    for key in keys:
        print(generate(root, key))


if __name__ == "__main__":
    main()
