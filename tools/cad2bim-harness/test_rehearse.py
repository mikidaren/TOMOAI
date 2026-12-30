"""Drive the report boundary with synthetic IFCs and controlled health metadata."""

from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

from package_ifc import package
from rehearse import digest, inputs, main, read, report, save
from synthetic import write_model
from test_regression import example


class Rehearsal(TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.cases = self.root / "cases"
        self.batch = self.root / "run" / "batch"
        (self.batch / "products").mkdir(parents=True)
        _, self.health = example()
        files = {}
        for name, row in self.health["cases"].items():
            case = self.cases / name
            case.mkdir(parents=True)
            for path in inputs(case):
                path.write_text("synthetic")
            row["key"]["inputs"] = {p.name: digest(p) for p in inputs(case)}
            write_model(case / "reference.ifc", "self")
            product = self.batch / "products" / (name + ".ifc")
            write_model(product, "split")
            files[product.name] = product
            row["sha256"] = digest(product)
            for attempt in row["attempts"]:
                attempt["sha256"] = row["sha256"]
        self.health["archive"] = package(self.batch / "models.zip", files)
        save(self.batch / "health.json", self.health)
        self.dest = self.root / "review"

    def test_report_and_baseline(self):
        result = report(self.cases, self.batch, self.dest, self.batch.parent)
        self.assertTrue(result["ok"], result)
        self.assertEqual(result["mean"], 100)
        self.assertEqual(
            read(self.dest / "diagnostics.json")["left"]["previous_total"], 100
        )
        self.assertIn("<svg", (self.dest / "report.html").read_text(encoding="utf8"))

    def test_stale_prediction_and_changed_archive(self):
        (self.cases / "left" / "instruction.md").write_text("changed")
        (self.batch / "models.zip").write_bytes(b"corrupt")
        result = report(self.cases, self.batch, self.dest)
        self.assertFalse(result["ok"])
        self.assertIsNone(result["mean"])
        self.assertTrue(
            any("archive" in message.lower() for message in result["failures"])
        )
        scores = read(self.dest / "score.json")["cases"]
        self.assertEqual(scores["right"]["total"], 100)
        self.assertEqual(scores["left"]["candidate_issues"][0]["code"], "missing_file")

    def test_protect_existing_inputs_and_unrelated_outputs(self):
        for out in (self.cases / "reports", self.batch):
            with self.assertRaises(SystemExit):
                main(["--cases-dir", str(self.cases), "--out-dir", str(out)])
        self.assertFalse((self.cases / "reports").exists())
