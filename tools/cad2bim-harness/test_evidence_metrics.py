"""Independent hand-positioned candidate packets in native metre units."""

import unittest
from math import sqrt

from evidence_metrics import metrics


def packet():
    return {
        "windows": [],
        "stairs": [],
        "lines": [],
        "axis_grid": {"families": [], "matched_dimension_count": 0},
    }


def window(p, q):
    return {"endpoints_m": [[*p, 0], [*q, 0]]}


def add_family(doc, labels, segments, pitch):
    rows = []
    for label, segment in zip(labels, segments, strict=True):
        rows.append({"label": label, "witnesses": [{"line": len(doc["lines"])}]})
        doc["lines"].append({"endpoints_m": [[*point, 0] for point in segment]})
    spans = [
        {"from_axis": i + 1, "to_axis": i, "distance_m": pitch}
        for i in range(len(rows) - 1)
    ]
    doc["axis_grid"]["families"].append({"axes": rows, "adjacent_spans": spans})
    return spans


class MetricsTest(unittest.TestCase):
    def test_architecture_only_and_false_positive_door(self):
        doc = packet()
        pane = window((6.6, 0.1), (4.7, 0.1))
        doc["windows"] = [
            pane,
            pane,
            window((11.9, 0.2), (11.9, 2.4)),
            window((0, 7.9), (12, 7.9)),
            window((0.9, 0.1), (2, 0.1)),
        ]
        doc["stairs"] = [
            {
                "footprint_m": [
                    [0.6, 1.7, 0],
                    [2.68, 0.7, 0],
                    [2.68, 1.7, 0],
                    [0.6, 0.7, 0],
                ]
            }
        ]
        out = metrics(3, "architecture", doc)
        self.assertEqual(out["windows"], {"tp": 3, "fp": 2, "fn": 1})
        self.assertEqual(out["stairs"], {"tp": 1, "fp": 0, "fn": 1})
        self.assertEqual(
            metrics(3, "structure", doc)["windows"], {"tp": 0, "fp": 5, "fn": 0}
        )

    def test_sheet_shifts_and_overlapping_scissors(self):
        doc = packet()
        doc["windows"] = [
            window((x + 4.7, 0.1), (x + 6.6, 0.1)) for x in (0, 26, 52, 78)
        ]
        self.assertEqual(
            metrics(2, "architecture", doc)["windows"], {"tp": 3, "fp": 1, "fn": 3}
        )
        doc["stairs"] = [
            {"footprint_m": [[x, y, 0] for x in (4.4, 7.52) for y in (0.9, 1.9)]}
        ] * 3
        self.assertEqual(
            metrics(5, "architecture", doc)["stairs"], {"tp": 2, "fp": 1, "fn": 2}
        )

    def test_reflected_broken_grid_and_reversed_span_order(self):
        def pt(x, y):
            return (10 + x * sqrt(3) / 2 + y / 2, 10 + x / 2 - y * sqrt(3) / 2)

        doc = packet()
        doc["windows"] = [window(pt(4.7, 0.1), pt(6.6, 0.1))]
        spans = add_family(
            doc, "GFEDCBA", [(pt(x, 4.6), pt(x, 8.65)) for x in range(12, -1, -2)], 2
        )
        add_family(doc, "432", [(pt(-0.65, y), pt(3.4, y)) for y in (0, 4, 8)], 4)
        out = metrics(1, "architecture", doc)
        self.assertEqual(out["windows"]["tp"], 1)
        self.assertEqual(out["axis_adjacent"], {"tp": 8, "fp": 0, "fn": 0})
        self.assertEqual(
            out["axis_cumulative"], {"tp": 2, "fp": 0, "fn": 0, "authored_matches": 0}
        )
        spans[0]["distance_m"] = 2.065
        out = metrics(1, "structure", doc)
        self.assertEqual(out["axis_adjacent"], {"tp": 7, "fp": 1, "fn": 1})
        self.assertEqual(out["axis_cumulative"]["tp"], 1)
        self.assertEqual(out["axis_cumulative"]["fp"], 1)

    def test_repeated_labels_require_witness_in_same_frame(self):
        doc = packet()
        for offset in (0, 0, 26):
            add_family(
                doc,
                "ABCD",
                [((offset + x, 0), (offset + x, 8)) for x in range(0, 13, 4)],
                4,
            )
        self.assertEqual(
            metrics(10, "structure", doc)["axis_adjacent"], {"tp": 6, "fp": 3, "fn": 4}
        )
        doc["lines"][-1]["endpoints_m"] = [[12, 0, 0], [12, 8, 0]]
        self.assertEqual(metrics(10, "structure", doc)["axis_adjacent"]["tp"], 5)
        self.assertEqual(metrics(10, "structure", doc)["axis_cumulative"]["tp"], 1)
        doc["axis_grid"]["families"][0]["axes"][0]["witnesses"][0]["line"] = -1
        with self.assertRaises(ValueError):
            metrics(10, "structure", doc)

    def test_fifty_mm_boundary_and_distinct_second_frame_witness(self):
        doc = packet()
        doc["windows"] = [
            window((4.75, 0.1), (6.65, 0.1)),
            window((8.951, 0.1), (10.451, 0.1)),
        ]
        self.assertEqual(
            metrics(10, "architecture", doc)["windows"], {"tp": 1, "fp": 1, "fn": 3}
        )
        # A merged family may cover both floors. A second proposal only
        # covers the first floor. The two observations must match once each.
        for dx in (0, 0, 26):
            add_family(doc, "432", [((dx, y), (dx + 12, y)) for y in (0, 4, 8)], 4)
        merged, _, second = doc["axis_grid"]["families"]
        for row, other in zip(merged["axes"], second["axes"], strict=True):
            row["witnesses"].extend(other["witnesses"])
        doc["axis_grid"]["families"].pop()
        out = metrics(10, "architecture", doc)
        self.assertEqual(out["axis_adjacent"], {"tp": 4, "fp": 0, "fn": 6})
        self.assertEqual(out["axis_cumulative"]["tp"], 2)

    def test_all_family_denominators(self):
        rows = [metrics(i, "architecture", packet()) for i in range(1, 11)]
        self.assertEqual(
            [x["stairs"]["fn"] for x in rows], [2, 6, 2, 5, 4, 2, 6, 2, 2, 4]
        )
        self.assertEqual(sum(x["windows"]["fn"] for x in rows), 32)
        self.assertEqual(sum(x["axis_adjacent"]["fn"] for x in rows), 78)
        self.assertEqual(sum(x["axis_cumulative"]["fn"] for x in rows), 30)
