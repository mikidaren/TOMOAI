"""Independent checks on generated STEP geometry and semantic attribution."""

import tempfile
import unittest
from pathlib import Path

import ifcopenshell
import numpy as np
from reader import _category, _closed, read_model
from synthetic import build_model


class ReaderTest(unittest.TestCase):
    def read(self, model):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "model.ifc"
            model.write(str(path))
            return read_model(path)

    def test_world_mm_and_subtracted_openings(self):
        meshes, errors = self.read(build_model("z80"))
        self.assertFalse(errors)
        vertices, faces = meshes["Wall"][0]
        np.testing.assert_allclose(vertices.min(axis=0), [0, 0, 80], atol=1e-6)
        np.testing.assert_allclose(vertices.max(axis=0), [5000, 200, 3080])
        a, b, c = vertices[faces].transpose(1, 0, 2)
        volume = abs(np.einsum("ij,ij->", a, np.cross(b, c))) / 6
        self.assertAlmostEqual(
            volume, (5000 * 3000 - 1000 * 2100 - 1500 * 1300) * 200, delta=1e-4
        )
        self.assertEqual(len(meshes["Stair"]), 2)

    def test_schema_and_units(self):
        for model, code in [
            (ifcopenshell.file(schema="IFC4X3"), "schema"),
            (ifcopenshell.file(schema="IFC2X3"), "units"),
            (build_model("units"), "units"),
        ]:
            meshes, issues = self.read(model)
            self.assertFalse(any(meshes.values()))
            self.assertEqual(issues[0]["code"], code)
        model = build_model()
        project = model.by_type("IfcProject")[0]
        assignment = project.UnitsInContext
        duplicate = model.create_entity(
            "IfcSIUnit", UnitType="LENGTHUNIT", Name="METRE"
        )
        assignment.Units = (*assignment.Units, duplicate)
        self.assertEqual(self.read(model)[1][0]["code"], "units")

    def test_closed_components(self):
        tetra = np.array([[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1]], dtype=float)
        f = np.array([[0, 1, 2], [2, 1, 3], [1, 0, 3], [0, 2, 3]])
        two = np.vstack([tetra, tetra + 3])
        both = np.vstack([f, f + 4])
        self.assertTrue(_closed(two, both))
        self.assertFalse(_closed(two, both[:-1]))
        self.assertFalse(_closed(two, np.vstack([both, f])))
        two[-1] = [3.25, 3.25, 3]
        self.assertFalse(_closed(two, both))

    def test_subtypes_without_name_guessing(self):
        for schema in ("IFC2X3", "IFC4"):
            model = ifcopenshell.file(schema=schema)
            for name, key in [
                ("IfcWallStandardCase", "Wall"),
                ("IfcCurtainWall", "Window"),
                ("IfcRoof", "Slab"),
                ("IfcFooting", "Slab"),
                ("IfcStair", "Stair"),
                ("IfcSlab", "Slab"),
            ]:
                self.assertEqual(
                    _category(model.create_entity(name, Name="Landing")), key
                )

    def test_decomposed_stair(self):
        model = build_model("landing")
        slab = model.by_type("IfcSlab")[-1]
        meshes, issues = self.read(model)
        self.assertEqual([i["code"] for i in issues], ["missing_landing"])
        self.assertEqual(len(meshes["Stair"]), 2)
        slab.PredefinedType = "LANDING"
        self.assertFalse(self.read(model)[1])

    def test_detached_landing(self):
        model = build_model("detached")
        model.by_type("IfcSlab")[-1].PredefinedType = "LANDING"
        self.assertEqual([i["code"] for i in self.read(model)[1]], ["landing_owner"])

    def test_member_plate_require_aggregate(self):
        model = build_model("orphan")
        member = model.by_type("IfcMember")[0]
        plate = model.create_entity(
            "IfcPlate",
            GlobalId=ifcopenshell.guid.new(),
            Representation=member.Representation,
        )
        self.assertEqual([i["code"] for i in self.read(model)[1]], ["orphan_part"] * 2)
        wall = model.create_entity("IfcCurtainWall", GlobalId=ifcopenshell.guid.new())
        model.create_entity(
            "IfcRelAggregates",
            GlobalId=ifcopenshell.guid.new(),
            RelatingObject=wall,
            RelatedObjects=[member, plate],
        )
        meshes, issues = self.read(model)
        self.assertFalse(issues)
        self.assertEqual(len(meshes["Window"]), 3)

    def test_no_body(self):
        model = build_model("axis")
        door = model.by_type("IfcDoor")[0]
        for identifier, code in [
            ("Axis", "only_2d"),
            ("FootPrint", "only_2d"),
            ("Box", "missing_body"),
        ]:
            door.Representation.Representations[0].RepresentationIdentifier = identifier
            meshes, errors = self.read(model)
            self.assertFalse(meshes["Door"])
            self.assertEqual(errors[0]["code"], code)
        meshes, errors = self.read(build_model("open"))
        self.assertFalse(meshes["Door"])
        self.assertEqual(errors[0]["code"], "open_body")

    def test_reference_mode_downgrades_semantic_faults(self):
        model = build_model("orphan")
        member = model.by_type("IfcMember")[0]
        model.create_entity("IfcPlate", GlobalId=ifcopenshell.guid.new(), Representation=member.Representation)
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "reference.ifc"
            model.write(str(path))
            _, strict_issues = read_model(path)
            meshes, tolerant_issues = read_model(path, mode="reference")
        self.assertEqual([i["severity"] for i in strict_issues], ["error", "error"])
        self.assertTrue(meshes["Beam"])
        self.assertEqual([i["severity"] for i in tolerant_issues], ["warning", "warning"])
        self.assertEqual([i["code"] for i in tolerant_issues], ["orphan_part", "orphan_part"])

        landing = build_model("landing")
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "reference.ifc"
            landing.write(str(path))
            meshes, issues = read_model(path, mode="reference")
        self.assertEqual(len(meshes["Stair"]), 2)
        self.assertEqual(issues[0]["code"], "missing_landing")
        self.assertEqual(issues[0]["severity"], "warning")

    def test_reference_mode_skips_bad_mesh_and_reports_type_count(self):
        model = build_model("open")
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "reference.ifc"
            model.write(str(path))
            strict_meshes, strict_issues = read_model(path)
            tolerant_meshes, tolerant_issues = read_model(path, mode="reference")
        self.assertFalse(strict_meshes["Door"])
        self.assertEqual(strict_issues[0]["severity"], "error")
        self.assertFalse(tolerant_meshes["Door"])
        self.assertTrue(all(i["severity"] == "warning" for i in tolerant_issues))
        skipped = [i for i in tolerant_issues if i["code"] == "skipped_reference_entities"]
        self.assertEqual(len(skipped), 1)
        self.assertIn("IfcDoor", skipped[0]["message"])
        self.assertIn("1", skipped[0]["message"])

    def test_parse_failure(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "bad.ifc"
            path.write_bytes(b"not a STEP header")
            meshes, issues = read_model(path)
            self.assertEqual(issues[0]["code"], "parse")
            self.assertFalse(any(meshes.values()))
