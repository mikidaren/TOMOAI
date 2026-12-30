"""Exercise the report contract independently of native binary availability."""

import json
import tempfile
import unittest
from pathlib import Path

from evidence_contract import main, verify
from generate import DISCIPLINES, FAMILIES, digest, generate


def empty(sha):
    return {
        "inspection_only": True,
        "source_occurrence_geometry": False,
        "source": {"source_sha256": sha},
        "report": {
            "schema": "tomo.dxf-building-evidence/1",
            "construction_approved": False,
            "measurement_verified": False,
            "page_size": 256,
            "geometry_complete": True,
            "metres_per_source_unit": 0.001,
            "windows": [],
            "stairs": [],
            "circles": [],
            "dimensions": [],
            "axis_grid": {"families": [], "matched_dimension_count": 0},
            "labels": [],
            "label_pages": [],
            "lines": [],
            "line_pages": [],
        },
    }


class EvidenceContract(unittest.TestCase):
    def test_page_pin_and_permission(self):
        doc = empty("sample")
        r = doc["report"]
        r.update(
            lines=[{"ordinal": 257}],
            source_record_count=257,
            source_curve_count=1,
            line_pages=[
                {
                    "record_index": 256,
                    "record_page": 1,
                    "curve_index": 0,
                    "curve_page": 0,
                }
            ],
        )
        self.assertIs(verify(doc, "sample"), r)
        with self.assertRaises(ValueError):
            verify(doc, "bad")
        r["construction_approved"] = True
        with self.assertRaises(ValueError):
            verify(doc, "sample")
        r["construction_approved"] = False
        r["line_pages"][0]["record_page"] = 0
        with self.assertRaises(ValueError):
            verify(doc, "sample")
        r["line_pages"][0]["record_page"] = 1
        r["windows"] = [{"parallel_lines": [1], "wall_end_lines": []}]
        with self.assertRaises(ValueError):
            verify(doc, "sample")

    def test_empty_predictions_have_zero_recall_and_undefined_precision(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root / "drawings"
            packets = root / "captures"
            dest = root / "results"
            for family, key in enumerate(FAMILIES, 1):
                generate(src, family)
                (packets / key).mkdir(parents=True)
                for role in DISCIPLINES:
                    sha = digest(src / key / "input" / (role + ".dxf"))
                    (packets / key / (role + ".json")).write_text(
                        json.dumps(empty(sha))
                    )
            args = [
                "--cases-dir",
                str(src),
                "--packets-dir",
                str(packets),
                "--out-dir",
                str(dest),
                "--require-e2",
            ]
            self.assertEqual(main(args), 0)

            def result():
                return json.loads((dest / "evidence.json").read_text())

            report = result()
            self.assertEqual(report["scored"], 20)
            self.assertIsNone(report["elapsed_ms"])
            self.assertEqual(
                {k: v["fn"] for k, v in report["totals"].items()},
                {
                    "windows": 32,
                    "stairs": 35,
                    "axis_adjacent": 156,
                    "axis_cumulative": 60,
                },
            )
            for row in report["totals"].values():
                self.assertEqual(row["recall"], 0)
                self.assertIsNone(row["precision"])
            drawing = src / "grid" / "input" / "architecture.dxf"
            drawing.write_bytes(drawing.read_bytes() + b"\n")
            self.assertEqual(main(args), 1)
            self.assertEqual(result()["failures"], 1)
            (packets / "grid" / "architecture.json").write_text(
                json.dumps(empty(digest(drawing)))
            )
            self.assertEqual(main(args), 1)
            self.assertIsNone(result()["drawings"]["grid/architecture"]["metrics"])
