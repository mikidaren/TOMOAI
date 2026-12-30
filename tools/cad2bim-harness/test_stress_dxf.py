"""Generated CAD source checks using an independent two-storey layout."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from stress_dxf import SPACING, write_dxf

LEVELS = {"B1": -3200, "G": 0}
PARTS = [
    {
        "kind": "IfcDoor",
        "level": "B1",
        "origin": (1400, 0, -3200),
        "size": (900, 120, 2100),
    },
    {
        "kind": "IfcWindow",
        "level": "B1",
        "origin": (3400, 0, -2350),
        "size": (1600, 120, 1450),
    },
    {
        "kind": "IfcBeam",
        "level": "G",
        "origin": (100, 100, 2700),
        "size": (3800, 250, 500),
    },
    {
        "kind": "IfcWall",
        "level": "G",
        "origin": (100, 100, 0),
        "size": (2500, 200, 3000),
    },
    {
        "kind": "IfcStairFlight",
        "level": "G",
        "origin": (4500, 1600, 0),
        "size": (2600, 1600, 1100),
        "zdir": (0, -1, 0),
        "nrisers": 10,
    },
]


def records(path):
    tags = path.read_bytes().decode("gbk").splitlines()
    current = {}
    for code, value in zip(tags[::2], tags[1::2], strict=True):
        if code == "0" and current:
            yield current
            current = {}
        current[code] = value
    yield current


class DrawingTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def make(self, index, discipline="architecture"):
        path = self.root / (discipline + ".dxf")
        write_dxf(path, LEVELS, PARTS, index, discipline)
        return path

    def test_discipline_table_and_sheet_registration(self):
        arch = list(records(self.make(2)))
        struct = list(records(self.make(2, "structure")))
        self.assertFalse(any(r.get("8", "").startswith("S-") for r in arch))
        self.assertFalse(any(r.get("8", "").startswith("A-") for r in struct))
        self.assertTrue(
            any(
                r.get("8") == "S-BEAM" and float(r["10"]) == SPACING + 100
                for r in struct
            )
        )
        labels = [r["1"] for r in arch if r.get("0") == "TEXT"]
        self.assertIn("W2", labels)
        self.assertIn("850", labels)
        self.assertTrue(any("FFL -3200   SSL -3300" in s for s in labels))
        self.assertIn("UP 10R x 160", labels)
        self.assertEqual(sum(r.get("8") == "A-SCHED" for r in arch), 9)
        self.assertEqual(sum(r.get("0") == "ARC" for r in arch), 1)
        self.assertEqual(sum(r.get("8") == "A-STAIR" for r in arch), 19)

    def test_mirror_and_cumulative_grid(self):
        drawing = list(records(self.make(1)))
        labels = [r["1"] for r in drawing if r.get("0") == "TEXT"]
        self.assertEqual(labels.count("2000"), 12)
        self.assertEqual(labels.count("12000"), 2)
        self.assertEqual(labels.count("G"), 4)
        self.assertEqual(labels.count("C"), 2)
        first = next(r for r in drawing if r.get("8") == "GRID" and r["0"] == "LINE")
        self.assertGreater(float(first["11"]), float(first["10"]))
        self.assertLess(float(first["21"]), float(first["20"]))

    def test_gbk_nested_blocks_and_damaged_line(self):
        path = self.make(9)
        raw = path.read_bytes()
        self.assertEqual(raw, self.make(9).read_bytes())
        self.assertIn(rb"\M+5B1EA\M+5B8DF", raw)
        self.assertIn("\u5899".encode("gbk"), raw)
        obj = list(records(path))
        self.assertEqual(
            [r["2"] for r in obj if r.get("0") == "INSERT"],
            ["NOTE", "LEVEL_KEY", "LEVEL_KEY"],
        )
        wall = next(r for r in obj if r.get("8") == "A-WALL")
        self.assertEqual(float(wall["11"]) - float(wall["10"]), 2499)

    @unittest.skipUnless(
        os.environ.get("TOMO3D_CLI"), "Set TOMO3D_CLI for native inspection"
    )
    def test_native_readback(self):
        def native(*args):
            result = subprocess.run(
                [os.environ["TOMO3D_CLI"], *args],
                capture_output=True,
                timeout=60,
                check=False,
            )
            self.assertEqual(result.returncode, 0, result.stderr[:600])
            return json.loads(result.stdout)

        for discipline in ("architecture", "structure"):
            path = str(self.make(9, discipline))
            imported = native("inspect", path, "--json")
            self.assertTrue(imported["ok"])
            audit = native("kernel", "dxf-source-audit", path)
            labels = [
                row["annotation"]["data"].get("display_text")
                for row in audit["reachable_model_annotations"]
            ]
            self.assertIn("\u5899 \u6807\u9ad8 = FFL", labels)
            self.assertEqual(audit["metres_per_source_unit"], 0.001)
            page = native("kernel", "dxf-inspect-exact", path, "--limit", "2")
            self.assertGreater(page["curve_page"]["eligible"], 0)
            self.assertEqual(imported["curve_count"], page["curve_page"]["eligible"])
