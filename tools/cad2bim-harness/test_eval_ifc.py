import contextlib
import io
import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from eval_ifc import CLASSES, main
from synthetic import VARIANTS, write_model


class BenchmarkTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.inputs = self.root / "fixtures"
        self.output = self.root / "private output"

    def run_cli(self, *args):
        with contextlib.redirect_stdout(io.StringIO()) as buffer:
            code = main([*map(str, args), "--out-dir", str(self.output)])
        return (
            code,
            buffer.getvalue(),
            json.loads((self.output / "score.json").read_text(encoding="utf8")),
        )

    def test_perturbations(self):
        for v in VARIANTS:
            case = self.inputs / v
            case.mkdir(parents=True)
            write_model(case / "reference.ifc")
            write_model(case / "candidate.ifc", v)
        code, text, report = self.run_cli("--cases-dir", self.inputs)
        self.assertEqual(code, 1)
        self.assertIn("Railing", text)
        rows = report["cases"]
        self.assertEqual(set(rows), set(VARIANTS))
        for k in ("self", "split"):
            self.assertEqual(rows[k]["total"], 100)
            self.assertEqual(tuple(rows[k]["classes"]), CLASSES)
            for result in rows[k]["classes"].values():
                self.assertGreater(result["reference_m3"], 0)
                self.assertAlmostEqual(result["iou"], 1)
        for result in rows["z80"]["classes"].values():
            self.assertLess(result["f1"], 1)
        self.assertEqual(rows["missing"]["total"], 87.5)
        self.assertEqual(rows["missing"]["classes"]["Window"]["recall"], 0)
        self.assertEqual(rows["landing"]["total"], 0)
        self.assertIn(
            "missing_landing", [i["code"] for i in rows["landing"]["candidate_issues"]]
        )
        landing = rows["detached"]
        self.assertIn("check_landing", [x["code"] for x in landing["candidate_issues"]])
        self.assertLess(landing["classes"]["Stair"]["recall"], 1)
        self.assertLess(landing["classes"]["Slab"]["precision"], 1)
        wall = rows["opening"]["classes"]["Wall"]
        self.assertLess(wall["precision"], 1)
        self.assertAlmostEqual(wall["recall"], 1)
        self.assertAlmostEqual(wall["candidate_m3"] - wall["reference_m3"], 0.39)
        self.assertEqual(rows["axis"]["classes"]["Door"]["f1"], 0)
        for variant, issue in (
            ("axis", "only_2d"),
            ("open", "open_body"),
            ("orphan", "orphan_part"),
            ("units", "units"),
        ):
            self.assertIn(issue, [x["code"] for x in rows[variant]["candidate_issues"]])
            self.assertEqual(rows[variant]["total"], 0)

    def test_reference_tolerance_does_not_invalidate_score(self):
        reference = self.inputs / "reference.ifc"
        candidate = self.inputs / "candidate.ifc"
        write_model(reference, "open")
        write_model(candidate)
        code, _, report = self.run_cli("--candidate", candidate, "--reference", reference)
        row = report["cases"][candidate.stem]
        self.assertEqual(code, 0)
        self.assertEqual(row["status"], "scored")
        self.assertIsNotNone(row["total"])
        self.assertTrue(any(i["code"] == "skipped_reference_entities" for i in row["reference_issues"]))
        self.assertTrue(all(i["severity"] == "warning" for i in row["reference_issues"]))

    def test_validation_and_invalid_reference(self):
        a = self.root / "中文.ifc"
        write_model(a)
        code, _, r = self.run_cli("--candidate", a, "--validate-only")
        self.assertEqual(code, 0)
        self.assertIsNone(r["mean"])
        code, _, r = self.run_cli("--candidate", a, "--reference", a, "--pitch", 50)
        self.assertEqual((code, r["mean"]), (0, 100))
        code, _, r = self.run_cli(
            "--candidate", a, "--reference", self.root / "absent.ifc"
        )
        self.assertEqual(code, 1)
        self.assertIsNone(r["mean"])
        self.assertEqual(r["cases"][a.stem]["status"], "invalid_reference")
