import json
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

from diagnose import main
from inject import make_faults
from synthetic import write_model


class Diagnosis(TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.cases = self.root / "cases"
        self.out = self.root / "reports"
        self.args = [
            "--cases-dir",
            str(self.cases),
            "--out-dir",
            str(self.out),
            "--pitch",
            "50",
        ]

    def row(self):
        return json.loads((self.out / "diagnostics.json").read_text(encoding="utf8"))[
            "cases"
        ]

    def test_joint_faults_regression(self):
        truth = make_faults(self.cases)
        self.assertEqual(main(self.args), 0)
        row = self.row()
        self.assertEqual(row["alignment"]["shift"], truth["xy_mm"])
        self.assertFalse(row["alignment"]["ambiguous"])
        self.assertEqual(
            {r["storey"]: r["dz_mm"] for r in row["levels"]}, truth["z_mm"]
        )
        (error,) = row["confusion"]
        self.assertEqual(
            (error["expected"], error["actual"], error["storey"]),
            ("Column", "Wall", "L1"),
        )
        for key in ("missing", "extra"):
            (item,) = row[key]
            self.assertEqual(item["name"], truth[key]["name"])
        self.assertEqual(row["previous_total"], 100)
        self.assertLess(row["total"], 30)
        self.assertEqual(len(row["changes"]), 8)
        self.assertTrue(all(c["delta"] < 0 for c in row["changes"]))
        self.assertEqual({p["state"] for p in row["plan"]}, {"match", "fn", "fp"})
        self.assertEqual(
            (self.out / "report.html").read_text(encoding="utf8").count("<svg"), 2
        )

    def test_absent_prediction_is_not_silently_excluded(self):
        self.cases.mkdir()
        write_model(self.cases / "reference.ifc", "self")
        self.assertEqual(
            main([*self.args, "--products-dir", str(self.root / "none")]), 1
        )
        row = self.row()
        self.assertEqual(row["total"], 0)
        self.assertTrue(row["missing"])
        self.assertEqual(row["issues"][0]["code"], "missing_file")
        self.assertTrue(row["alignment"]["ambiguous"])
