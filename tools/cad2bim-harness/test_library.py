"""Both disciplines and the answer are generated from one scene."""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from audit import inspect, lint
from generate import FAMILIES, generate
from reader import read_model
from stress_cases import cases


class LibraryTests(unittest.TestCase):
    def test_all_families_reproducible(self):
        with tempfile.TemporaryDirectory() as tmp:
            a, b = Path(tmp) / "left", Path(tmp) / "right"
            unique = set()
            for index, key in enumerate(FAMILIES, 1):
                with self.subTest(key=key):
                    left = generate(a, index)
                    right = generate(b, index)
                    self.assertEqual(left["files"], right["files"])
                    self.assertEqual(
                        set(left["files"]),
                        {
                            "reference.ifc",
                            "instruction.md",
                            "input/architecture.dxf",
                            "input/structure.dxf",
                        },
                    )
                    unique.add(left["files"]["reference.ifc"]["sha256"])
                    self.assertNotEqual(
                        left["files"]["input/architecture.dxf"],
                        left["files"]["input/structure.dxf"],
                    )
                    self.assertGreater(
                        len(
                            (a / key / "instruction.md")
                            .read_text(encoding="utf-8")
                            .strip()
                        ),
                        40,
                    )
                    meshes, issues = read_model(a / key / "reference.ifc")
                    self.assertFalse(issues)
                    self.assertTrue(all(meshes.values()))
                    self.assertEqual(sum(map(len, meshes.values())), left["solids"])
                    with self.assertRaises(FileExistsError):
                        generate(a, index)
            self.assertEqual(len(unique), 10)

    def test_stress_features(self):
        levels, _, _ = cases(2)
        self.assertLess(min(levels.values()), 0)
        self.assertGreaterEqual(len(levels), 3)
        for index in (4, 5):
            _, parts, _ = cases(index)
            self.assertGreaterEqual(
                sum(p["kind"] == "IfcStairFlight" for p in parts), 2
            )
            self.assertTrue(
                any(p.get("predefined") == "LANDING" and p.get("parent") for p in parts)
            )
        _, parts, _ = cases(7)
        self.assertTrue(
            any(p.get("holes") and len(p.get("profile", [])) > 4 for p in parts)
        )
        _, parts, _ = cases(10, True)
        self.assertGreaterEqual(sum("size" in p for p in parts), 5000)

    def test_no_false_native_pass(self):
        with patch(
            "audit.native",
            return_value=(
                0,
                {"schema": "IFC4", "issues": [], "status": "unverified"},
                1,
            ),
        ):
            self.assertFalse(lint(None, Path(__file__))["ok"])
        with patch(
            "audit.native",
            return_value=(0, {"format": "dxf", "ok": True, "object_count": 0}, 1),
        ):
            self.assertFalse(inspect(None, Path(__file__))["ok"])

    def test_generation_failure_never_publishes_half_a_pair(self):
        with (
            tempfile.TemporaryDirectory() as tmp,
            patch("generate.write_ifc", side_effect=ValueError("failed")),
        ):
            with self.assertRaisesRegex(ValueError, "failed"):
                generate(Path(tmp), 1)
            self.assertEqual(list(Path(tmp).iterdir()), [])
