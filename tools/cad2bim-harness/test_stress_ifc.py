"""Geometry round trips on a compact, self-contained two-storey specimen."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

import ifcopenshell
import numpy as np
from reader import read_model
from stress_ifc import write_ifc

LEVELS = {"B1": -3000, "L1": 0}


def specimen():
    kinds = [
        "Slab",
        "Beam",
        "Column",
        "Wall",
        "Door",
        "Window",
        "CurtainWall",
        "Railing",
        "Roof",
        "Footing",
        "StairFlight",
    ]
    parts = [
        {
            "kind": "Ifc" + k,
            "name": k,
            "level": "B1",
            "origin": (n * 4000, 0, -2900),
            "size": (2000, 1500, 350),
        }
        for n, k in enumerate(kinds)
    ]
    parts[0].update(
        profile=[(0, 0), (2000, 0), (2000, 700), (1500, 700), (1500, 1500), (0, 1500)],
        holes=[[(200, 200), (800, 200), (800, 700), (200, 700)]],
    )
    parts[1].update(xdir=(0.8, 0.6, 0))
    parts[2].update(xdir=(0.8, 0, 0.6), zdir=(-0.6, 0, 0.8))
    parts[-1].update(parent="Stairs", zdir=(0, -1, 0))
    parts.extend(
        [
            {"kind": "IfcStair", "name": "Stairs", "level": "B1"},
            {
                "kind": "IfcSlab",
                "name": "Landing",
                "level": "B1",
                "parent": "Stairs",
                "predefined": "LANDING",
                "origin": (42000, 0, -1700),
                "size": (1000, 800, 150),
            },
            {
                "kind": "IfcSlab",
                "name": "Upper",
                "level": "L1",
                "origin": (0, 0, 0),
                "size": (2000, 2000, 150),
            },
        ]
    )
    return parts


class StressIfcTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.path = Path(temp.name) / "a.ifc"

    def test_reproducible_world_geometry(self):
        write_ifc(self.path, LEVELS, specimen())
        other = self.path.with_name("b.ifc")
        write_ifc(other, LEVELS, specimen())
        self.assertEqual(self.path.read_bytes(), other.read_bytes())
        meshes, issues = read_model(self.path)
        self.assertEqual(issues, [])
        self.assertTrue(all(meshes.values()))
        self.assertEqual(len(meshes["Window"]), 2)
        self.assertEqual(len(meshes["Stair"]), 2)
        self.assertEqual(len(meshes["Slab"]), 4)
        beam = meshes["Beam"][0][0]
        np.testing.assert_allclose(beam.min(axis=0), [3100, 0, -2900], atol=1e-6)
        np.testing.assert_allclose(beam.max(axis=0), [5600, 2400, -2550], atol=1e-6)
        column = meshes["Column"][0][0]
        np.testing.assert_allclose(column.min(axis=0), [7790, 0, -2900], atol=1e-6)
        np.testing.assert_allclose(column.max(axis=0), [9600, 1500, -1420], atol=1e-6)
        vertices, faces = next(m for m in meshes["Slab"] if len(m[0]) > 8)
        a, b, c = vertices[faces].transpose(1, 0, 2)
        volume = abs(np.einsum("ij,ij->", a, np.cross(b, c))) / 6
        self.assertAlmostEqual(
            volume, (2000 * 1500 - 500 * 800 - 600 * 500) * 350, delta=1e-4
        )

        model = ifcopenshell.open(self.path)
        stair = model.by_type("IfcStair")[0]
        children = stair.IsDecomposedBy[0].RelatedObjects
        self.assertEqual({p.Name for p in children}, {"Landing", "StairFlight"})
        self.assertFalse(model.by_type("IfcOpeningElement"))

    def test_invalid_frames_and_cycles(self):
        parts = specimen()
        parts[0]["xdir"] = (0, 0, 1)
        with self.assertRaisesRegex(ValueError, "orthonormal"):
            write_ifc(self.path, LEVELS, parts)
        parts = specimen()
        parts[0]["parent"] = parts[0]["name"]
        with self.assertRaisesRegex(ValueError, "Cyclic"):
            write_ifc(self.path, LEVELS, parts)

    @unittest.skipUnless(os.environ.get("TOMO3D_CLI"), "Set TOMO3D_CLI for native lint")
    def test_native_lint(self):
        write_ifc(self.path, LEVELS, specimen())
        result = subprocess.run(
            [os.environ["TOMO3D_CLI"], "lint-ifc", str(self.path), "--json"],
            capture_output=True,
            timeout=60,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr or result.stdout[:1500])
        report = json.loads(result.stdout)
        self.assertFalse(report["issues"])
        self.assertEqual(
            sorted(x["world_origin_z_m"] for x in report["levels"]), [-3, 0]
        )
