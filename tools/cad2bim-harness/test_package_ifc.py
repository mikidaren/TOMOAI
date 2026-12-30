import hashlib
import json
import stat
import tempfile
import unittest
from pathlib import Path
from zipfile import ZipFile, ZipInfo

from package_ifc import main, package, verify
from synthetic import write_model


class SubmitTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.archive = self.root / "files.zip"
        self.files = {
            "grid.ifc": self.root / "grid.ifc",
            "001.ifc": self.root / "001.ifc",
        }
        for path, variant in zip(self.files.values(), ("split", "self"), strict=True):
            write_model(path, variant)
        self.pins = {
            k: hashlib.sha256(p.read_bytes()).hexdigest() for k, p in self.files.items()
        }

    def test_reproducible_and_cli(self):
        info = package(self.archive, self.files)
        self.assertEqual(verify(self.archive, self.pins), info)
        self.assertEqual(info["count"], 2)
        self.assertEqual(info["files"], self.pins)
        self.assertEqual(info["bytes"], self.archive.stat().st_size)
        self.assertEqual(
            info["sha256"], hashlib.sha256(self.archive.read_bytes()).hexdigest()
        )
        with ZipFile(self.archive) as bundle:
            self.assertEqual(bundle.namelist(), ["001.ifc", "grid.ifc"])
        self.assertEqual(
            package(self.archive, dict(reversed(self.files.items()))), info
        )
        case = self.root / "nested"
        case.mkdir()
        (case / "reference.ifc").write_bytes(b"not an expected file")
        reports = self.root / "reports"
        args = [
            "--archive",
            str(self.archive),
            "--cases-dir",
            str(self.root),
            "--out-dir",
            str(reports),
        ]
        self.assertEqual(main(args), 0)
        self.assertTrue(json.loads((reports / "verification.json").read_text())["ok"])
        self.files["grid.ifc"].write_bytes(b"wrong")
        self.assertEqual(main(args), 1)
        self.assertFalse(json.loads((reports / "verification.json").read_text())["ok"])

    def test_missing_extra_wrong_name_or_pin(self):
        package(self.archive, self.files)
        for pins in (
            {},
            {"001.ifc": self.pins["001.ifc"]},
            dict(self.pins, other="0" * 64),
            {**self.pins, "new.ifc": "0" * 64},
            {**self.pins, "grid.ifc": "0" * 64},
        ):
            with self.subTest(pins=pins), self.assertRaises(ValueError):
                verify(self.archive, pins)
        data = bytearray(self.archive.read_bytes())
        data[55] ^= 0xFF
        self.archive.write_bytes(data)
        with self.assertRaises(ValueError):
            verify(self.archive, self.pins)
        self.archive.write_bytes(b"truncated")
        with self.assertRaises(ValueError):
            verify(self.archive, self.pins)

    def test_duplicate_and_link(self):
        sample = self.files["grid.ifc"].read_bytes()
        with ZipFile(self.archive, "w") as bundle:
            bundle.writestr("grid.ifc", sample)
            with self.assertWarns(UserWarning):
                bundle.writestr("grid.ifc", sample)
        pins = {"grid.ifc": self.pins["grid.ifc"]}
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            verify(self.archive, pins)
        with ZipFile(self.archive, "w") as bundle:
            entry = ZipInfo("grid.ifc")
            entry.external_attr = (stat.S_IFLNK | 0o644) << 16
            bundle.writestr(entry, sample)
        with self.assertRaisesRegex(ValueError, "plain"):
            verify(self.archive, pins)

    def test_no_partial_replacement_or_illegal_names(self):
        self.archive.write_bytes(b"existing result")
        path = self.files["001.ifc"]
        for name in (
            "a/b.ifc",
            "..\\x.ifc",
            "CON.ifc",
            "LPT2.ifc",
            "a:stream.ifc",
            "g.ifc\0x",
            "g.pdf",
            "GRID.ifc",
        ):
            with self.subTest(name=name), self.assertRaises(ValueError):
                package(self.archive, {**self.files, name: path})
        for variant in ("axis", "orphan", "units", "open"):
            write_model(path, variant)
            with self.assertRaisesRegex(ValueError, "validation failed"):
                package(self.archive, self.files)
        self.assertEqual(self.archive.read_bytes(), b"existing result")
