"""Shared geometry for paired plan sheets and IFC4 net solids, in millimetres."""

from math import hypot, sqrt

import numpy as np

BRIEFS = (
    "Respect the reflected grid: reflect Y, rotate 30 degrees counterclockwise and translate (10000,10000). Recover missing bubbles and interrupted lines by chained spans.",
    "Use a basement, ground and split mezzanine. Finish build-ups are 100, 80 and 50 mm respectively. Read windows from FFL and concrete tops from SSL.",
    "Use the separate opening schedule. Omit the southeast corner column. The return at the east corner and the north curtain wall have no door arcs.",
    "Provide unequal 1000/1250 mm return flights plus a separate three-flight stair. Follow tread count, sloping guards and landing edges.",
    "Use two independent interleaved stairs with opposing landings at +2400. Balcony edge piers are 400 square and guards 90 thick by 1100 high. Stop each horizontal guard 50 mm before the column face.",
    "Gable roof: eaves +3200, ridge +4800, rise/run 2:5. Slope rafters to the ridge. The northeast pier leans 400 mm east over 3000 mm.",
    "Repeat the typical floor at the printed levels. Keep the re-entrant corner and the stairwell void. Four roof slopes rise 1600 over 4000 from the eaves to a 4000 mm ridge.",
    "Coordinate stepped pads, continuous footing, pile cap, raft and grade beams below ground. Treat foundations as slab-class solids.",
    "Resolve legacy GBK and MIF annotations, nested legend blocks and 1-3 mm drafting gaps. Do not turn small breaks into openings.",
    "Identify repeated floors by their datum. Ignore floor tile joints and individual reinforcing lines when extracting building members.",
)


def _reflect(parts):
    # Mirror local Y along with the world to preserve right-handed IFC frames.
    transform = np.array([[sqrt(3) / 2, 0.5, 0], [0.5, -sqrt(3) / 2, 0], [0, 0, 1]])
    for p in parts:
        if "size" not in p:
            continue
        x, z = np.array(p.get("xdir", (1, 0, 0))), np.array(p.get("zdir", (0, 0, 1)))
        dy = p["size"][1]
        p["origin"] = tuple(
            transform @ (np.array(p["origin"]) + dy * np.cross(z, x))
            + (10000, 10000, 0)
        )
        p["xdir"], p["zdir"] = tuple(transform @ x), tuple(transform @ z)
        if "profile" in p:
            p["profile"] = [(a, dy - b) for a, b in p["profile"]]
        if "holes" in p:
            p["holes"] = [[(a, dy - b) for a, b in ring] for ring in p["holes"]]


def _flight(add, parent, x, y, base, width, rise, n, sign):
    run = 260 * n
    face = {"xdir": (sign, 0, 0), "zdir": (0, -sign, 0)}
    side = y + width if sign > 0 else y
    profile = [(0, 0)]
    for i in range(n):
        h = rise * (i + 1) / n
        profile.extend([(260 * i, h), (260 * (i + 1), h)])
    profile.append((run, rise - 200))
    add(
        "StairFlight",
        (x, side, base),
        (run, rise, width),
        **face,
        profile=profile,
        parent=parent,
        nrisers=n,
    )
    # The rail section is vertical at each end of the pitch line.
    add(
        "Railing",
        (x, side, base + 900),
        (run, rise + 80, 60),
        **face,
        profile=[(0, 0), (run, rise), (run, rise + 80), (0, 80)],
    )


def _stairs(add, x, y, z, height, widths, counts, direction=1):
    parent = add("Stair", None, None)
    step = height / sum(counts)
    landing = 1100
    for i, (width, n) in enumerate(zip(widths, counts, strict=True)):
        rise = step * n
        _flight(add, parent, x, y, z, width, rise, n, direction)
        x += direction * 260 * n
        z += rise
        if i + 1 < len(counts):
            depth = width + 100 + widths[i + 1]
            edge = x if direction == 1 else x - landing
            add(
                "Slab",
                (edge, y, z - 150),
                (landing, depth, 150),
                predefined="LANDING",
                parent=parent,
            )
            outside = edge + landing - 60 if direction > 0 else edge
            add("Railing", (outside, y, z), (60, depth, 1000))
            add(
                "Railing",
                (edge + (0 if direction > 0 else 60), y, z),
                (landing - 60, 60, 1000),
            )
        y += width + 100
        direction = -direction


def _roof(add, z, hip):
    length = hypot(4000, 1600)
    c, s = 4000 / length, 1600 / length
    edges = [(0, 0, 1, 0), (12000, 8000, -1, 0)]
    if hip:
        edges.extend([(12000, 0, 0, 1), (0, 8000, 0, -1)])
    for x, y, u, v in edges:
        face = {"xdir": (u, v, 0), "zdir": (s * v, -s * u, c)}
        span = 12000 if u else 8000
        poly = [(0, 0), (span, 0)]
        if hip:
            if u:
                poly.append((8000, length))
            poly.append((4000, length))
        else:
            poly.extend([(12000, length), (0, length)])
        add("Roof", (x, y, z), (span, length, 160), profile=poly, **face)
        if not hip:
            for a in (1000, 4000, 8000, 11000):
                add(
                    "Beam",
                    (a + 100 * u, y, z - 300 / c),
                    (length, 200, 300),
                    xdir=(0, u * c, s),
                    zdir=face["zdir"],
                )


def _foundations(add):
    for x in (0, 4000):
        add(
            "Footing",
            (x - 900, -900, -1300),
            (1800, 1800, 500),
            predefined="PAD_FOOTING",
        )
        add(
            "Footing",
            (x - 500, -500, -800),
            (1000, 1000, 600),
            predefined="PAD_FOOTING",
        )
    add("Footing", (-450, 3550, -950), (12900, 900, 750), predefined="STRIP_FOOTING")
    add("Footing", (6800, -1000, -1100), (2400, 2000, 900), predefined="PILE_CAP")
    add("Slab", (-600, 4900, -800), (13200, 3700, 600), predefined="BASESLAB")
    for x in (0, 4000, 8000):
        add("Beam", (x, -150, -750), (4000, 300, 550))


def _facade(add, z, h, corner):
    # The wall is a set of solid jambs, sill panels and lintels, not overlapping
    # boxes behind glazing. Shared construction lines separate the clear panels.
    def wall(x, y, w, d, base=0, height=h):
        add("Wall", (x, y, z + base), (w, d, height))

    openings = [(900, 1100, 0, 2100), (4700, 1900, 900, 1400), (8900, 1500, 800, 1450)]
    if corner:
        openings[-1] = (8900, 3100, 800, 1450)
    end = 200
    for x, width, sill, height in openings:
        wall(end, 0, x - end, 200)
        if sill:
            wall(x, 0, width, 200, 0, sill)
        wall(x, 0, width, 200, sill + height, h - sill - height)
        add("Window" if sill else "Door", (x, 60, z + sill), (width, 80, height))
        end = x + width
    if end < 11800:
        wall(end, 0, 11800 - end, 200)
    wall(0, 200, 200, 7600)
    if corner:
        wall(11800, 200, 200, 2200, 0, 800)
        wall(11800, 200, 200, 2200, 2250, h - 2250)
        add("Window", (11940, 200, z + 800), (2200, 80, 1450), xdir=(0, 1, 0))
        wall(11800, 2400, 200, 5400)
        add("CurtainWall", (0, 7840, z), (12000, 120, h))
    else:
        wall(11800, 200, 200, 7600)
        wall(200, 7800, 11600, 200)


def _floor(add, index, z, h, offset, next_offset, upper):
    ssl = z - offset
    soffit = z + h - next_offset - 200
    options = {}
    if upper or index == 7:
        options["holes"] = [[(600, 600), (3800, 600), (3800, 3100), (600, 3100)]]
    if index == 7:
        options["profile"] = [
            (0, 0),
            (12000, 0),
            (12000, 6100),
            (10500, 6100),
            (10500, 8000),
            (0, 8000),
        ]
    add("Slab", (0, 0, ssl - 200), (12000, 8000, 200), predefined="FLOOR", **options)
    for x in (0, 4000, 8000, 12000):
        for y in (0, 4000, 8000):
            if index == 3 and (x, y) == (12000, 0):
                continue  # Cantilever past the glazing return.
            if index == 6 and (x, y) == (12000, 8000):
                depth = hypot(400, 3000)
                add(
                    "Column",
                    (x - 200, y - 200, ssl),
                    (400, 400, depth),
                    xdir=(3000 / depth, 0, -400 / depth),
                    zdir=(400 / depth, 0, 3000 / depth),
                )
            else:
                add("Column", (x - 200, y - 200, ssl), (400, 400, soffit - ssl))
        for y in (0, 4000):
            add("Beam", (x - 125, y + 200, soffit - 450), (250, 3600, 450))
    for y in (0, 4000, 8000):
        for x in (0, 4000, 8000):
            add("Beam", (x + 200, y - 125, soffit - 450), (3600, 250, 450))
    _facade(add, z, soffit - z, index == 3)
    if index == 5:
        # In each lane the two assemblies share a plan projection but are
        # separated vertically by half a storey. They turn at opposite ends.
        for direction in (1, -1):
            parent = add("Stair", None, None)
            first, second = (4400, 7520) if direction == 1 else (7520, 4400)
            near, far = (900, 2000) if direction == 1 else (2000, 900)
            _flight(add, parent, first, near, z, 1000, h / 2, 12, direction)
            _flight(add, parent, second, far, z + h / 2, 1000, h / 2, 12, -direction)
            x = second if direction == 1 else second - 1100
            add(
                "Slab",
                (x, 900, z + h / 2 - 150),
                (1100, 2100, 150),
                predefined="LANDING",
                parent=parent,
            )
            add(
                "Railing",
                (x + 1040 if direction == 1 else x, 900, z + h / 2),
                (60, 2100, 1000),
            )
        for x in (0, 4000, 8000, 12000):
            add("Column", (x - 200, 9000, z), (400, 400, soffit - z))
        add("Slab", (0, 8000, z - 200), (12000, 1250, 200), predefined="FLOOR")
        for x in (0, 4000, 8000):
            add("Railing", (x + 250, 9160, z), (3500, 90, 1100))
    else:
        _stairs(add, 600, 700, z, h, (1000, 1250 if index == 4 else 1000), (8, 8))
        if index == 4:
            _stairs(add, 6500, 4500, z, h, (980, 1000, 1080), (6, 6, 6))


def cases(index, large=False):
    """Build an independent fixture without consulting any source drawings."""
    if not 1 <= index <= len(BRIEFS) or (large and index != 10):
        raise ValueError("unknown family or unsupported scale")
    if index == 2:
        levels = {"B1": -3400, "G": 0, "Mezz": 2700}
        offsets = [100, 80, 50, 0]
    else:
        count = 120 if large else 3 if index == 7 else 2 if index == 10 else 1
        levels = {f"L{i + 1}": i * 3200 for i in range(count)}
        offsets = [0] * (count + 1)
    parts = []

    def add(kind, origin, size, **attrs):
        name = f"{level}-{kind}-{len(parts) + 1}"
        row = {"kind": "Ifc" + kind, "level": level, "name": name}
        if size is not None:
            row.update(origin=origin, size=size, **attrs)
        parts.append(row)
        return name

    heights = list(levels.values())
    top_height = 4800 if index == 5 else 3200
    for i, (level, z) in enumerate(levels.items()):
        height = heights[i + 1] - z if i + 1 < len(heights) else top_height
        _floor(add, index, z, height, offsets[i], offsets[i + 1], i > 0)
        if index == 8:
            _foundations(add)
        if index in (6, 7) and i == len(levels) - 1:
            _roof(add, z + height, index == 7)
    if index == 1:
        _reflect(parts)
    notes = "\n\n".join(
        [
            "# Model the paired architectural and structural plans",
            "All lengths in mm. The first frame is at world coordinates. Remove +26000 in X for each subsequent frame and register the two disciplines by grid. Use the following finished floor levels: "
            + ", ".join(f"{k} {v:+}" for k, v in levels.items())
            + f". The top storey is {top_height} high.",
            BRIEFS[index - 1],
            "Concrete slab thickness 200, top at SSL. Unless marked otherwise SSL = FFL. Columns 400 square centred on grid intersections and beams 250 wide by 450 deep clear between column faces. Both terminate against the soffit of the slab above. Model walls 200 thick to that soffit with clear apertures per schedule. Doors and windows are 80 thick, centred on the wall.",
            "Build aggregate stairs from the FFL to the next level. Read risers from plans with 260 going and a straight soffit to 200 below the upper tread. Use intermediate LANDING slabs 150 thick, edge guards 1000 high and 60 thick and 80 high handrails starting 900 above the pitch line. Keep each assembly in its departure storey.",
            "Output IFC4 in world coordinates including all eight architectural classes. Annotations and grids are references, not solids.",
        ]
    )
    return levels, parts, notes
