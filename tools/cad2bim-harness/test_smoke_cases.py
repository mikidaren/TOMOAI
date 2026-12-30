"""Verify the two smoke inputs and independent IFC dimensions."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np
from reader import read_model
from smoke_cases import WIDTHS, generate, main


class SmokeCases(unittest.TestCase):
    def test_pair(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            main(["--cases-dir", tmp])
            for key, width in WIDTHS.items():
                with self.subTest(family=key):
                    case = root / key
                    self.assertIn(
                        f"{width} mm columns",
                        (case / "instruction.md").read_text(encoding="utf8"),
                    )
                    arch = (case / "input/architecture.dxf").read_text(encoding="gbk")
                    struct = (case / "input/structure.dxf").read_text(encoding="gbk")
                    self.assertIn("一层平面图", arch)
                    self.assertIn("二层结构平面图", struct)
                    self.assertEqual(arch.count("6.400(roof)"), 2)
                    self.assertIn("结构标高(m)", struct)
                    self.assertNotIn("\nA-WALL\n", arch)
                    meshes, issues = read_model(case / "reference.ifc")
                    self.assertFalse(issues)
                    self.assertEqual(len(meshes["Column"]), 24)
                    self.assertEqual(len(meshes["Beam"]), 34)
                    for vertices, _ in meshes["Column"]:
                        np.testing.assert_allclose(
                            np.ptp(vertices, axis=0), [width, width, 3000]
                        )
                    for vertices, _ in meshes["Beam"]:
                        np.testing.assert_allclose(
                            sorted(np.ptp(vertices, axis=0)), [250, 450, 4000 - width]
                        )

    def test_fresh_and_reproducible(self):
        with TemporaryDirectory() as tmp:
            left = generate(Path(tmp), "gallery")
            with self.assertRaises(FileExistsError):
                generate(Path(tmp), "gallery")
            right = generate(Path(tmp) / "other", "gallery")
            for path in left.rglob("*"):
                if path.is_file():
                    self.assertEqual(
                        path.read_bytes(), (right / path.relative_to(left)).read_bytes()
                    )
