"""Orthographic model-space sheets. All dimensions and offsets are in mm."""

from math import atan2, degrees, dist, sqrt
from pathlib import Path

import numpy as np

GRID = 4000
SPACING = 26000
LAYERS = {
    "IfcBeam": "S-BEAM",
    "IfcSlab": "S-SLAB",
    "IfcColumn": "S-COL",
    "IfcRoof": "S-ROOF",
    "IfcFooting": "S-FOUND",
    "IfcPile": "S-FOUND",
    "IfcWall": "A-WALL",
    "IfcWallStandardCase": "A-WALL",
    "IfcDoor": "A-DOOR",
    "IfcWindow": "A-WIND",
    "IfcCurtainWall": "A-GLAZ",
    "IfcStairFlight": "A-STAIR",
    "IfcRailing": "A-RAIL",
}


def axes(x, y, index):
    if index == 1:
        return 10000 + (x * sqrt(3) + y) / 2, 10000 + (x - y * sqrt(3)) / 2
    return x, y


def fmt(n):
    return f"{n:.4f}".rstrip("0").rstrip(".") or "0"


class Drawing:
    def __init__(self, stream, index, structure):
        self.stream = stream
        self.index = index
        self.serial = 256
        self.shift = 0
        self.structure = structure
        self.detail = "S-REBAR" if structure else "A-FLOOR-JOINT"

    def record(self, *tags):
        self.stream.write("\n".join(map(str, tags)) + "\n")

    def entity(self, kind, layer, *tags):
        self.serial += 1
        self.record(0, kind, 5, f"{self.serial:X}", 100, "AcDbEntity", 8, layer, *tags)

    def point(self, p, code=10):
        return code, fmt(p[0] + self.shift), code + 10, fmt(p[1]), code + 20, 0

    def line(self, layer, p, q):
        if dist(p, q) > 0.001:
            self.entity(
                "LINE", layer, 100, "AcDbLine", *self.point(p), *self.point(q, 11)
            )

    def text(self, p, value, height=150, angle=0):
        self.entity(
            "TEXT",
            "ANNO",
            100,
            "AcDbText",
            *self.point(p),
            40,
            height,
            1,
            value,
            50,
            fmt(angle),
            100,
            "AcDbText",
        )

    def rect(self, layer, x, y, w, h):
        corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
        for p, q in zip(corners, corners[1:] + corners[:1], strict=True):
            self.line(layer, p, q)

    def begin(self, layers):
        self.record(
            0,
            "SECTION",
            2,
            "HEADER",
            9,
            "$ACADVER",
            1,
            "AC1015",
            9,
            "$INSUNITS",
            70,
            4,
            9,
            "$DWGCODEPAGE",
            3,
            "ANSI_936" if self.index == 9 else "ANSI_1252",
            0,
            "ENDSEC",
        )
        self.record(
            0,
            "SECTION",
            2,
            "TABLES",
            0,
            "TABLE",
            2,
            "LTYPE",
            70,
            1,
            0,
            "LTYPE",
            2,
            "CONTINUOUS",
            70,
            0,
            3,
            "Solid",
            72,
            65,
            73,
            0,
            40,
            0,
            0,
            "ENDTAB",
        )
        self.record(0, "TABLE", 2, "LAYER", 70, len(layers))
        for layer in sorted(layers):
            self.record(0, "LAYER", 2, layer, 70, 0, 62, 7, 6, "CONTINUOUS")
        self.record(0, "ENDTAB", 0, "ENDSEC", 0, "SECTION", 2, "BLOCKS")
        if self.index == 9:
            for name in ("NOTE", "LEVEL_KEY"):
                self.entity(
                    "BLOCK",
                    "0",
                    100,
                    "AcDbBlockBegin",
                    2,
                    name,
                    70,
                    0,
                    *self.point((0, 0)),
                    3,
                    name,
                    1,
                    "",
                )
                if name == "NOTE":
                    # AC1015/CP936 literal plus MIF. Legacy UTF-8-only geometry
                    # import can also scan the raw C7 BD pair; the annotation
                    # audit must actually decode both parts as Chinese.
                    self.text((0, 0), "\u5899 " + r"\M+5B1EA\M+5B8DF = FFL")
                else:
                    self.insert("NOTE", (250, 0))
                self.entity("ENDBLK", "0", 100, "AcDbBlockEnd")
        self.record(0, "ENDSEC", 0, "SECTION", 2, "ENTITIES")

    def insert(self, name, p):
        self.entity(
            "INSERT", "ANNO", 100, "AcDbBlockReference", 2, name, *self.point(p)
        )

    def grid(self):
        def xy(x, y):
            return axes(x, y, self.index)

        letters = "ABCDEFG" if self.index == 1 else "ABCD"
        for vertical, labels, span in [(True, letters, 8000), (False, "432", 12000)]:
            step = GRID // 2 if vertical and self.index == 1 else GRID
            angle = (
                (30 if vertical else -60)
                if self.index == 1
                else (0 if vertical else 90)
            )

            def pt(a, b, vertical=vertical):
                return xy(a, b) if vertical else xy(b, a)

            for i, label in enumerate(labels):
                at = i * step
                ranges = (
                    [(-650, span + 650)]
                    if self.index != 1
                    else [(-650, 3400), (4600, span + 650)]
                )
                for left, right in ranges:
                    self.line("GRID", pt(at, left), pt(at, right))
                for end in (-880, span + 880):
                    if self.index == 1 and end < 0 and label in ("C", "3"):
                        continue
                    p = pt(at, end)
                    self.entity(
                        "CIRCLE", "GRID", 100, "AcDbCircle", *self.point(p), 40, 230
                    )
                    self.text((p[0] - 65, p[1] - 100), label, 200)
                self.line(
                    "DIM",
                    pt(at, -1160),
                    pt(at, -1820 if i in (0, len(labels) - 1) else -1500),
                )
                self.line("DIM", pt(at - 55, -1485), pt(at + 55, -1375))
                if i:
                    self.line("DIM", pt(at - step, -1430), pt(at, -1430))
                    self.text(pt(at - step / 2 - 170, -1370), str(step), 130, angle)
            last = (len(labels) - 1) * step
            # Independent end-to-end chain: span marks must not subdivide it.
            self.line("DIM", pt(0, -1750), pt(last, -1750))
            self.text(pt(last / 2 - 220, -1700), str(last), 140, angle)

    def sheet(self, level, elevation, parts, large):
        x, y = (6500, 0) if self.index == 1 else (-2500, -2700)
        self.rect("FRAME", x, y, 24600, 20000 if self.index == 1 else 14800)
        offset = (
            {"B1": 100, "G": 80, "Mezz": 50}.get(level, 0) if self.index == 2 else 0
        )
        self.text(
            (x + 300, y + 250),
            f"{'STRUCTURE' if self.structure else 'ARCHITECTURE'} / {level} PLAN   FFL {elevation:+}   SSL {elevation - offset:+}   mm",
            230,
        )
        if self.index == 9:
            self.insert("LEVEL_KEY", (14800, 8800))
        self.grid()
        schedule = []
        for part in parts:
            if "size" not in part:
                continue
            layer = LAYERS[part["kind"]]
            if part.get("predefined") == "LANDING":
                layer = "A-STAIR"
            if layer.startswith("S-") != self.structure:
                continue
            self.component(part, layer, schedule)
        if schedule:
            x += 18400
            y += 11900
            rows = [("ID", "W", "H", "SILL"), *schedule]
            for j in range(5):
                self.line(
                    "A-SCHED",
                    (x - 100 + 1300 * j, y + 250),
                    (x - 100 + 1300 * j, y + 250 - 370 * len(rows)),
                )
            for i in range(len(rows) + 1):
                self.line(
                    "A-SCHED",
                    (x - 100, y + 250 - 370 * i),
                    (x + 5100, y + 250 - 370 * i),
                )
            for i, row in enumerate(rows):
                for j, value in enumerate(row):
                    self.text((x + 1300 * j, y - 370 * i), value)
        if large and self.index == 10:
            # Separate bars/tile joints terminate at each mesh node, as in
            # exploded reinforcement and floor-detail plans. No padded bytes.
            # 300 x 250 field with a half-width split at both edge bays.
            xs = [0, 150, *range(300, 12000, 300), 11850, 12000]
            for i, x in enumerate(xs):
                for j in range(33):
                    p = x, j * 250
                    if i + 1 < len(xs):
                        self.line(self.detail, p, (xs[i + 1], p[1]))
                    if j < 32:
                        self.line(self.detail, p, (p[0], p[1] + 250))

    def component(self, part, layer, schedule):
        x, y, z = part["size"]
        o = np.asarray(part["origin"])
        u = np.asarray(part.get("xdir", (1, 0, 0)))
        w = np.asarray(part.get("zdir", (0, 0, 1)))
        v = np.cross(w, u)

        def pt(a, b, c=0):
            return (o + a * u + b * v + c * w)[:2]

        if "nrisers" in part:
            n = part["nrisers"]
            for i in range(n + 1):
                self.line(layer, pt(x * i / n, 0), pt(x * i / n, 0, z))
            for c in (0, z):
                self.line(layer, pt(0, 0, c), pt(x, 0, c))
            # Broken section mark across the treads, plus a directed UP line.
            for (a, b), (c, d) in zip(
                [(0.44, -0.06), (0.5, 0.45), (0.45, 0.55)],
                [(0.5, 0.45), (0.45, 0.55), (0.51, 1.06)],
                strict=True,
            ):
                self.line("A-STAIR", pt(a * x, 0, b * z), pt(c * x, 0, d * z))
            self.line("A-STAIR", pt(0.12 * x, 0, 0.5 * z), pt(0.88 * x, 0, 0.5 * z))
            for t in (0.43, 0.57):
                self.line("A-STAIR", pt(0.78 * x, 0, t * z), pt(0.88 * x, 0, 0.5 * z))
            self.text(
                pt(0.14 * x, 0, z * 0.65),
                f"UP {n}R x {fmt(y / n)}",
                130,
                degrees(atan2(u[1], u[0])) % 360,
            )
            return
        if layer in ("A-DOOR", "A-WIND", "A-GLAZ"):
            identifier = {"A-DOOR": "D", "A-WIND": "W", "A-GLAZ": "CW"}[layer] + str(
                len(schedule) + 1
            )
            schedule.append((identifier, fmt(x), fmt(z), fmt(o[2] - self.ffl)))
            self.text(pt(x / 2, 400), identifier)
            if layer == "A-DOOR":
                angle = degrees(atan2(u[1], u[0]))
                self.entity(
                    "ARC",
                    layer,
                    100,
                    "AcDbCircle",
                    *self.point(pt(0, 0)),
                    40,
                    fmt(x),
                    100,
                    "AcDbArc",
                    50,
                    fmt(angle % 360),
                    51,
                    fmt((angle + 90) % 360),
                )
            else:
                self.line(layer, pt(0, y / 2), pt(x, y / 2))
        if self.index in (6, 7, 8) and self.structure:
            self.text(pt(0, 0), f"{fmt(x)}x{fmt(y)}  Z={fmt(o[2])}")
        outer = part.get("profile") or [(0, 0), (x, 0), (x, y), (0, y)]
        for ring in [outer, *(part.get("holes") or [])]:
            name = "VOID" if ring is not outer else layer
            for i, (a, b) in enumerate(ring):
                c, d = ring[(i + 1) % len(ring)]
                p, q = pt(a, b), pt(c, d)
                if self.index == 9 and name == "A-WALL" and dist(p, q) > 5:
                    q = q + (p - q) * ((1 + i % 3) / dist(p, q))
                self.line(name, p, q)
                if np.linalg.norm(w[:2]) > 0.000001:
                    self.line(name, p, pt(a, b, z))
                    self.line(name, pt(a, b, z), pt(c, d, z))


def write_dxf(path, levels, parts, index, discipline, large=False):
    if discipline not in ("structure", "architecture"):
        raise ValueError(discipline)
    structure = discipline == "structure"
    by_level = {key: [] for key in levels}
    for part in parts:
        by_level[part["level"]].append(part)
    with Path(path).open(
        "w", encoding="gbk" if index == 9 else "ascii", newline="\r\n"
    ) as stream:
        drawing = Drawing(stream, index, structure)
        layers = {"0", "GRID", "FRAME", "DIM", "ANNO", "VOID", drawing.detail}
        if not structure:
            layers.add("A-SCHED")
        layers.update(v for v in LAYERS.values() if v.startswith("S-") == structure)
        drawing.begin(layers)
        for i, (level, ffl) in enumerate(levels.items()):
            drawing.shift = i * SPACING
            drawing.ffl = ffl
            drawing.sheet(level, ffl, by_level[level], large)
        drawing.record(0, "ENDSEC", 0, "EOF")
