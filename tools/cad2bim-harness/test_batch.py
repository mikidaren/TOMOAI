"""Model contract doubles exercise failure paths without a provider or live drawings."""

import os
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch
from zipfile import ZipFile

import run_batch as batch
from synthetic import write_model


class BatchTest(TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.cases = self.root / "in"
        self.out = self.root / "out"
        for name in ("east", "west"):
            case = self.cases / name
            (case / "input").mkdir(parents=True)
            for p in batch.inputs(case):
                p.write_text(name)
            (case / "reference.ifc").write_text("never pass this to CAD")
        self.calls = []
        self.fault = None
        self.args = [
            "--cases-dir",
            str(self.cases),
            "--out-dir",
            str(self.out),
            "--tomoai",
            sys.executable,
            "--tomo3d",
            sys.executable,
            "--repeat",
            "2",
        ]
        mock = patch.object(batch, "run", self.simulate)
        mock.start()
        self.addCleanup(mock.stop)

    def simulate(self, args, cwd, logs, timeout, memory):
        logs.mkdir(parents=True)
        result = {
            "exit_code": 0,
            "timed_out": False,
            "memory_exceeded": False,
            "peak_rss_bytes": 42,
            "isolation": "test",
        }
        if logs.name == "probe":
            batch.save(
                logs / "stdout.bin",
                {
                    "provider_calls": 0,
                    "usage": "cad2bim ARCHITECTURE_DXF STRUCTURE_DXF INSTRUCTION_MD --out --native autonomous_complete",
                },
            )
        elif logs.name == "lint":
            batch.save(
                logs / "stdout.bin",
                {"status": "verified", "schema": "IFC4", "issues": []},
            )
        else:
            self.assertFalse((cwd / "reference.ifc").exists())
            case = Path(args[2]).read_text()
            self.calls.append(case)
            fault = self.fault if case == "east" else None
            if fault == "timeout":
                return dict(result, timed_out=True)
            out = Path(args[args.index("--out") + 1])
            out.mkdir()
            target = out / "model.ifc"
            write_model(
                target,
                "split" if fault == "vary" and logs.parent.name == "1" else "self",
            )
            sha = batch.digest(Path(sys.executable))
            batch.save(
                out / "result.json",
                {
                    "schema": "tomoai.offline-cad2bim-result/1",
                    "provider_calls": int(fault == "online"),
                    "original_inputs_unchanged": True,
                    "exit_code": 0,
                    "ifc_export_status": "written",
                    "native_sha256": sha,
                    "export_native_sha256": sha,
                    "complete_reconstruction_claim": False,
                    "input_pins": [
                        {"role": r, "sha256": batch.digest(Path(p))}
                        for r, p in zip(
                            ("architectural", "structural", "instruction"),
                            args[2:5],
                            strict=True,
                        )
                    ],
                    "ifc": {
                        "path": str(target),
                        "sha256": "bad" if fault == "pin" else batch.digest(target),
                    },
                },
            )
        return result

    def test_timeout_continue_resume_and_reverify(self):
        self.fault = "timeout"
        self.assertEqual(batch.main(self.args), 2)
        self.assertEqual(self.calls, ["east", "west", "west"])
        zipfile = self.out / "models.zip"
        self.assertFalse(zipfile.exists())
        self.fault = None
        self.args.append("--resume")
        self.assertEqual(batch.main(self.args), 0)
        self.assertEqual(self.calls.count("west"), 2)
        with ZipFile(zipfile) as z:
            self.assertEqual(z.namelist(), ["east.ifc", "west.ifc"])
        self.assertFalse(batch.read(self.out / "health.json")["complete_claims"])
        (self.out / "products" / "east.ifc").write_bytes(b"broken")
        (self.cases / "west" / "instruction.md").write_text("new input")
        self.fault = "pin"
        self.assertEqual(batch.main(self.args), 2)
        self.assertFalse(zipfile.exists())
        self.assertEqual(self.calls.count("west"), 4)
        self.assertEqual(self.calls.count("east"), 4)

    def test_repeat_and_provider_fail_closed(self):
        for fault in ("vary", "online"):
            self.fault = fault
            self.assertEqual(batch.main(self.args), 2)
            row = batch.read(self.out / "health.json")["cases"]["east"]
            if fault == "vary":
                self.assertEqual(row["repeat_geometry_f1_percent"], 100)
            self.assertIn("mismatch" if fault == "vary" else "provenance", row["error"])
            self.args.append("--resume")
            self.assertFalse((self.out / "models.zip").exists())

    def test_discovery(self):
        with patch.dict(os.environ, {"CAD_TEST": sys.executable}):
            self.assertEqual(
                batch.discover(None, "CAD_TEST"), Path(sys.executable).resolve()
            )
