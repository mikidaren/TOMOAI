"""Cross-check the injected faults against the serialized IFC placements."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

import ifcopenshell
import numpy as np
from eval_ifc import evaluate
from ifcopenshell.util.placement import get_local_placement
from inject import make_faults


def bodies(path):
    model = ifcopenshell.open(str(path))
    return {
        p.Name: (p.is_a(), get_local_placement(p.ObjectPlacement))
        for p in model.by_type("IfcElement")
        if p.Representation
    }


class InjectionTests(unittest.TestCase):
    def test_actual_deltas(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            truth = make_faults(root)
            ref = root / "reference.ifc"
            current = root / "candidate.ifc"
            self.assertEqual(
                ref.read_bytes(), (root / "prev_candidate.ifc").read_bytes()
            )
            for path in (ref, current):
                self.assertEqual(evaluate(path)["status"], "valid")
            before, after = bodies(ref), bodies(current)
            self.assertEqual(before.keys() - after.keys(), {truth["missing"]["name"]})
            self.assertEqual(after.keys() - before.keys(), {truth["extra"]["name"]})
            self.assertEqual(before[truth["missing"]["name"]][0], "IfcWindow")
            self.assertEqual(after[truth["extra"]["name"]][0], "IfcRailing")
            changes = []
            for name in before.keys() & after.keys():
                old, a = before[name]
                new, b = after[name]
                if old != new:
                    changes.append((name, old, new))
                np.testing.assert_allclose(a[:3, :3], b[:3, :3], atol=1e-9)
                np.testing.assert_allclose(
                    b[:3, 3] - a[:3, 3],
                    [350, -225, 80 if name.startswith("L2-") else 0],
                    atol=1e-8,
                )
            self.assertEqual(
                changes, [(truth["confusion"]["name"], "IfcColumn", "IfcWall")]
            )

    def test_never_overwrite_existing_answer(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "candidate.ifc").write_bytes(b"existing")
            with self.assertRaises(FileExistsError):
                make_faults(root)
            self.assertEqual((root / "candidate.ifc").read_bytes(), b"existing")
            self.assertFalse((root / "reference.ifc").exists())
