import unittest

import numpy as np
from geometry import score_geometry

FACES = np.array(
    [
        [0, 1, 2],
        [1, 3, 2],
        [4, 5, 6],
        [5, 7, 6],
        [0, 4, 1],
        [1, 4, 5],
        [2, 6, 3],
        [3, 6, 7],
        [0, 2, 4],
        [2, 6, 4],
        [1, 3, 5],
        [3, 7, 5],
    ]
)


def box(x=0, y=0, z=0, w=4000, d=200, h=300):
    corners = np.array(
        [[x + i % 2 * w, y + (i // 2) % 2 * d, z + (i // 4) * h] for i in range(8)],
        dtype=float,
    )
    return corners, FACES


class SolidTests(unittest.TestCase):
    def test_overlap_split_and_missing(self):
        ref = {"Beam": [box()]}
        result = score_geometry(ref, {"Beam": [box(w=2300), box(x=2200, w=1800)]})
        self.assertEqual(len(result), 8)
        self.assertEqual(result["Beam"]["iou"], 1.0)
        self.assertAlmostEqual(result["Beam"]["candidate_m3"], 0.24)
        self.assertEqual(result["Wall"]["f1"], 1.0)
        self.assertEqual(score_geometry(ref, {})["Beam"]["f1"], 0.0)
        self.assertEqual(score_geometry({}, ref)["Beam"]["f1"], 0.0)

    def test_euclidean_tolerance_and_tiles(self):
        ref = {"Beam": [box(y=-100, z=2300)]}
        inside = {"Beam": [box(y=-75, z=2325)]}
        self.assertEqual(score_geometry(ref, inside)["Beam"]["f1"], 1.0)
        outside = {"Beam": [box(y=-50, z=2350)]}
        self.assertLess(score_geometry(ref, outside)["Beam"]["f1"], 1.0)
        moved = {"Beam": [box(y=-100, z=2375)]}
        row = score_geometry(ref, moved)["Beam"]
        self.assertAlmostEqual(row["f1"], 275 / 300)
        self.assertAlmostEqual(row["iou"], 225 / 375)
        self.assertEqual(score_geometry(ref, moved, tolerance=0)["Beam"]["f1"], 0.75)

    def test_joint_requires_common_support(self):
        ref = {"Beam": [box()], "Column": [box(x=4000, w=250, h=3500)]}
        joined = {"Beam": [box(w=4200)], "Column": ref["Column"]}
        row = score_geometry(ref, joined)["Beam"]
        self.assertEqual(row["f1"], 1.0)
        self.assertLess(row["iou"], 1.0)
        self.assertLess(
            score_geometry(ref, {"Beam": joined["Beam"]})["Beam"]["f1"], 1.0
        )
        joined["Beam"] = [box(), box(x=4100, w=120)]
        self.assertLess(score_geometry(ref, joined)["Beam"]["f1"], 1.0)

    def test_opening(self):
        solid = {"Wall": [box(h=3000)]}
        opened = {
            "Wall": [
                box(w=1500, h=3000),
                box(x=2500, w=1500, h=3000),
                box(x=1500, z=2000, w=1000, h=1000),
            ]
        }
        row = score_geometry(opened, solid)["Wall"]
        self.assertAlmostEqual(row["reference_m3"], 2.0)
        self.assertAlmostEqual(row["iou"], 5 / 6)
        self.assertLess(row["precision"], 0.9)
        self.assertEqual(row["recall"], 1.0)

    def test_triangle_geometry_not_bounds(self):
        vertices = np.array([[0, 0, 0], [1000, 0, 0], [0, 1000, 0], [0, 0, 1000]])
        faces = np.array([[0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]])
        row = score_geometry(
            {"Slab": [(vertices, faces)]}, {"Slab": [box(w=1000, d=1000, h=1000)]}
        )["Slab"]
        self.assertAlmostEqual(row["iou"], 1 / 6, delta=0.001)
        self.assertLess(row["precision"], 0.3)

    def test_invalid_mesh_and_unresolved(self):
        v, f = box()
        with self.assertRaisesRegex(ValueError, "Unpaired"):
            score_geometry({"Slab": [(v, f[:-2])]}, {})
        with self.assertRaisesRegex(ValueError, "reduce pitch"):
            score_geometry({"Slab": [box(w=2, h=2, d=2)]}, {})
