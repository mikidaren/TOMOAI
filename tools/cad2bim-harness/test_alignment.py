import json
import unittest

import numpy as np
from alignment import estimate


def entities(xy, matrix=((1, 0), (0, 1)), shift=(0, 0), half=(100, 100)):
    centre = np.asarray(xy) @ np.asarray(matrix).T + shift
    size = np.asarray(half) @ np.abs(matrix).T
    return [
        {"id": i, "storey": "A", "kind": "Column", "lo": [*lo, 0], "hi": [*hi, 2900]}
        for i, (lo, hi) in enumerate(zip(centre - size, centre + size, strict=True))
    ]


class AlignmentTests(unittest.TestCase):
    pattern = ((0, 0), (1200, 1200), (2300, 1500), (3000, 0), (900, 0), (3300, 1200))

    def test_eight_orientations_with_missing_extra_and_reclassified(self):
        ref = entities(self.pattern, half=(200, 110))
        offset = [7413.75, -8132]
        for mirror in [False, True]:
            for angle, matrix in enumerate(
                [
                    [[1, 0], [0, 1]],
                    [[0, -1], [1, 0]],
                    [[-1, 0], [0, -1]],
                    [[0, 1], [-1, 0]],
                ]
            ):
                with self.subTest(mirror=mirror, angle=angle):
                    if mirror:
                        matrix = [[-x, y] for x, y in matrix]
                    cand = entities(
                        self.pattern[:-1] + ((50000, 3500),),
                        matrix,
                        offset,
                        half=(200, 110),
                    )
                    for e in cand:
                        e.update(kind="Wall", storey="B")
                        e["lo"][2] += 80
                        e["hi"][2] += 80
                    row = estimate(ref, cand[::-1])
                    json.dumps(row, allow_nan=False)
                    self.assertEqual(row["matrix"], matrix)
                    self.assertEqual(row["angle_deg"], 90 * angle)
                    self.assertEqual(row["mirrored"], mirror)
                    self.assertEqual(row["shift"], offset)
                    self.assertEqual(row["support"], 5)
                    self.assertAlmostEqual(row["confidence"], 5 / 6)
                    self.assertFalse(row["ambiguous"])

    def test_no_points_and_nonfinite_bounds(self):
        rows = entities(self.pattern)
        self.assertEqual(estimate([], rows)["confidence"], 0)
        self.assertTrue(estimate(rows, [])["ambiguous"])
        rows[0]["lo"][0] = float("nan")
        with self.assertRaises(ValueError):
            estimate(rows, rows)

    def test_symmetry_and_vertical_repetition_do_not_create_certainty(self):
        rows = entities([(0, 0), (500, 0), (500, 500), (0, 500)])
        row = estimate(rows * 3, rows)
        self.assertEqual(row["support"], 4)
        self.assertTrue(row["ambiguous"])
        self.assertEqual(row["angle_deg"], 0)
        self.assertFalse(row["mirrored"])
        self.assertTrue(estimate(rows[:1] * 50, rows[:1] * 50)["ambiguous"])

    def test_large_plan_with_noise_and_outliers(self):
        rng = np.random.default_rng(6)
        xy = rng.integers(0, 1000000, size=(10000, 2))
        perturbed = xy[1000:] + rng.integers(-7, 8, size=(9000, 2))
        perturbed = np.vstack(
            [perturbed, rng.integers(-5000000, -1000000, size=(500, 2))]
        )
        offset = [5100, -24800]
        matrix = [[0, -1], [-1, 0]]
        row = estimate(entities(xy), entities(perturbed, matrix, offset))
        self.assertEqual(row["matrix"], matrix)
        self.assertGreaterEqual(row["support"], 8990)
        np.testing.assert_allclose(row["shift"], offset, atol=1)
        self.assertFalse(row["ambiguous"])
