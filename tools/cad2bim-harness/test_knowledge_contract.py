import json
import tempfile
import unittest
from pathlib import Path

import knowledge_contract as contract

ROOT = Path(__file__).resolve().parents[2] / "knowledge"


class KnowledgeContract(unittest.TestCase):
    def test_example_lookup_and_quarantine(self):
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            self.assertEqual(
                contract.main(["--cases-dir", str(ROOT), "--out-dir", directory]), 0
            )
            report = json.loads((out / "knowledge.json").read_text(encoding="utf8"))
            self.assertFalse(report["execution_authorized"])
            self.assertEqual(len(report["exact_tag_union"]), 6)
            self.assertTrue(
                all(r["recall"] == 1 for r in report["exact_tag_union"].values())
            )
            self.assertEqual(len(report["routes"]), 8)
            self.assertIn("µm", (out / "priors.md").read_text(encoding="utf8"))
            for route in report["routes"].values():
                self.assertTrue(route["eligible_examples"])
                self.assertTrue(
                    report["warnings"].keys().isdisjoint(route["eligible_examples"])
                )
            self.assertFalse(contract.retrieve(report["cards"], ["stai"]))

    def test_tampered_bytes_and_parent_path(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            item = root / "data"
            item.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "SHA mismatch"):
                contract.checked(item, "0" * 64)
            child = root / "child"
            child.mkdir()
            with self.assertRaises(ValueError):
                contract.local(child, "../data")

    def test_parameter_contact_and_normal_faults(self):
        model = next(
            (
                ROOT
                / "cards"
                / "Architectural Parametric Assemblies"
                / "Stair and Landing"
            ).glob("models/*/*.link.json")
        )
        for fault in ("value", "type", "evidence", "endpoint", "normal"):
            with self.subTest(fault=fault):
                link = json.loads(model.read_bytes())
                p = link["parameters"][0]
                c = next(
                    c for c in link["contacts"] if c["intent"] == "bearing_transfer"
                )
                if fault == "value":
                    p["value_um"] = p["allowed_um"][1] + 1
                elif fault == "type":
                    p["value_um"] = float(p["value_um"])
                elif fault == "evidence":
                    c["evidence_key"] = "not-linked"
                elif fault == "endpoint":
                    c["a"]["member"] = "not-linked"
                else:
                    c["source_normal_a_to_b"] = [1, 0, 1]
                with self.assertRaises(ValueError):
                    contract.inspect_link(link)

    def test_unlinked_nonreference_component(self):
        model = next(
            (
                ROOT
                / "cards"
                / "Architectural Parametric Assemblies"
                / "Stair and Landing"
            ).glob("models/*/*.link.json")
        )
        link = json.loads(model.read_bytes())
        link["members"].extend(
            [
                {"key": "orphan", "role": "frame"},
                {"key": "datum-only", "role": "reference"},
            ]
        )
        gaps = contract.inspect_link(link)
        self.assertIn("orphan", gaps)
        self.assertNotIn("datum-only", gaps)

    def test_missing_family_prevents_stale_lookup(self):
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory) / "report"
            out.mkdir()
            path = out / "priors.md"
            path.write_text("stale")
            self.assertEqual(
                contract.main(
                    ["--cases-dir", str(out.parent / "missing"), "--out-dir", str(out)]
                ),
                1,
            )
            self.assertNotIn("stale", path.read_text())
