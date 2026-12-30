"""Read IFC STEP bodies with OpenCascade. Positions returned in world millimetres."""

from collections import defaultdict
from math import isfinite

import ifcopenshell
import numpy as np
from ifcopenshell import geom
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import connected_components

CLASSES = {
    "Beam": ("IfcBeam",),
    "Slab": ("IfcSlab", "IfcFooting", "IfcRoof"),
    "Column": ("IfcColumn",),
    "Wall": ("IfcWall",),
    "Door": ("IfcDoor",),
    "Window": ("IfcWindow", "IfcCurtainWall"),
    "Stair": ("IfcStair", "IfcStairFlight"),
    "Railing": ("IfcRailing",),
}


def _category(product):
    # is_a includes StandardCase and ElementedCase subtypes.
    if (
        product.is_a("IfcSlab")
        and getattr(product, "PredefinedType", None) == "LANDING"
    ):
        return "Stair"
    return next(
        (key for key, types in CLASSES.items() if any(product.is_a(t) for t in types)),
        None,
    )


def _units(model):
    projects = model.by_type("IfcProject")
    if len(projects) != 1 or not projects[0].UnitsInContext:
        return False
    units = [
        u
        for u in projects[0].UnitsInContext.Units or ()
        if getattr(u, "UnitType", None) == "LENGTHUNIT"
    ]
    if len(units) != 1:
        return False
    unit = units[0]
    seen = set()
    while unit and unit.is_a("IfcConversionBasedUnit"):
        if unit.id() in seen or getattr(unit, "ConversionOffset", 0) != 0:
            return False
        seen.add(unit.id())
        ratio = unit.ConversionFactor
        value = float(ratio.ValueComponent.wrappedValue)
        if not isfinite(value) or value <= 0:
            return False
        unit = ratio.UnitComponent
        if getattr(unit, "UnitType", None) != "LENGTHUNIT":
            return False
    return unit and unit.is_a("IfcSIUnit") and unit.Name == "METRE"


def _closed(vertices, faces):
    """Check opposite edges AND nonzero enclosed volume on every shell."""
    if (
        len(faces) < 4
        or not np.isfinite(vertices).all()
        or faces.min() < 0
        or faces.max() >= len(vertices)
    ):
        return False
    a, b, c = vertices[faces].transpose(1, 0, 2)
    normals = np.cross(b - a, c - a)
    if np.any(~normals.any(axis=1)):
        return False
    src = faces.ravel()
    dst = faces[:, [1, 2, 0]].ravel()
    keys = np.minimum(src, dst) * len(vertices) + np.maximum(src, dst)
    if len(keys) % 2:
        return False
    order = np.argsort(keys)
    left, right = order[::2], order[1::2]
    if (
        np.any(src[left] != dst[right])
        or np.any(dst[left] != src[right])
        or np.any(keys[right[:-1]] == keys[left[1:]])
    ):
        return False
    adjacency = csr_matrix(
        (np.ones(len(left), dtype=bool), (left // 3, right // 3)),
        shape=(len(faces), len(faces)),
    )
    n, labels = connected_components(adjacency, directed=False)
    origins = np.empty((n, 3))
    origins[labels] = a
    volumes = np.bincount(labels, np.einsum("ij,ij->i", a - origins[labels], normals))
    return bool(np.all(np.isfinite(volumes) & (np.abs(volumes) > 1e-6)))


def _classify(model, products, issue, mode="prediction"):
    reference = mode == "reference"
    parents = defaultdict(set)
    for rel in model.by_type("IfcRelAggregates"):
        if rel.RelatingObject:
            for child in rel.RelatedObjects or ():
                parents[child.id()].add(rel.RelatingObject.id())
    direct = {i: _category(p) for i, p in products.items()}
    classes = {}
    containers = set()
    for i, p in products.items():
        chain = []
        seen = {i}
        node = i
        while parents.get(node):
            if len(parents[node]) != 1:
                issue("ambiguous_parent", i, "Multiple aggregation parents")
                break
            node = next(iter(parents[node]))
            if node not in products:
                break
            if node in seen:
                issue("aggregate_cycle", i, "Cycle in IfcRelAggregates")
                break
            seen.add(node)
            chain.append(node)
        inherited = next((direct[j] for j in chain if direct[j]), None)
        key = direct[i]
        if (
            p.is_a("IfcSlab")
            and key == "Stair"
            and not any(products[j].is_a("IfcStair") for j in chain)
        ):
            issue("landing_owner", i, "LANDING needs an IfcStair aggregate parent", "warning" if reference else "error")
        if p.is_a("IfcMember") or p.is_a("IfcPlate"):
            if not inherited:
                issue(
                    "orphan_part",
                    i,
                    f"{p.is_a()} needs a classified IfcRelAggregates parent",
                    "warning" if reference else "error",
                )
                continue
            key = inherited
        elif inherited == "Stair" and p.is_a("IfcSlab"):
            if key != "Stair":
                issue("missing_landing", i, "Stair slab needs PredefinedType=LANDING", "warning" if reference else "error")
            key = "Stair"
        elif not key and inherited == "Stair" and not p.is_a("IfcFeatureElement"):
            key = "Stair"
        if key:
            classes[i] = key
            containers.update(j for j in chain if direct[j] == key)
        elif not p.is_a("IfcFeatureElement") and p.Representation:
            issue(
                "unsupported_class", i, f"{p.is_a()} outside eight classes", "warning"
            )
    return classes, containers


def _read(model, meshes, issue, observe=None, mode="prediction"):
    schema = model.header.file_schema.schema_identifiers
    if len(schema) != 1 or schema[0].upper() not in ("IFC2X3", "IFC4"):
        issue("schema", 0, f"Unsupported FILE_SCHEMA: {schema}")
        return
    try:
        valid = _units(model)
    except (AttributeError, TypeError, ValueError, RuntimeError):
        valid = False
    if not valid:
        issue("units", 0, "Expected one project with one valid length unit")
        return

    products = {p.id(): p for p in model.by_type("IfcElement")}
    classes, containers = _classify(model, products, issue, mode)
    settings = geom.settings()
    settings.set("use-world-coords", True)
    settings.set("weld-vertices", True)
    settings.set("convert-back-units", False)
    settings.set("disable-opening-subtractions", False)
    skipped_types = defaultdict(int)
    for i, key in classes.items():
        p = products[i]
        reps = p.Representation.Representations or () if p.Representation else ()
        bodies = [
            r for r in reps if (r.RepresentationIdentifier or "").lower() == "body"
        ]
        if not bodies:
            if i in containers and not reps:
                continue
            issue(
                "only_2d"
                if reps
                and all(
                    (r.RepresentationIdentifier or "").lower() in ("axis", "footprint")
                    for r in reps
                )
                else "missing_body",
                i,
                f"{p.is_a()} has no 3D Body",
            )
            continue
        # Select Body explicitly. A product may also carry a plan or bounding box.
        parts = []
        failed_entity = False
        for body in bodies:
            try:
                shape = geom.create_shape(settings, p, body)
                vertices = (
                    np.asarray(shape.geometry.verts, dtype=np.float64).reshape(-1, 3)
                    * 1000
                )
                faces = np.asarray(shape.geometry.faces, dtype=np.int64).reshape(-1, 3)
                if not _closed(vertices, faces):
                    issue("open_body", i, f"{p.is_a()} must have closed nonzero 3D shells", "warning" if mode == "reference" else "error")
                    if mode == "reference":
                        skipped_types[p.is_a()] += 1
                        failed_entity = True
                    break
                parts.append((vertices, faces))
            except (RuntimeError, ValueError, AttributeError, TypeError) as exc:
                issue("geometry", i, f"Cannot tessellate Body #{body.id()}: {exc}", "warning" if mode == "reference" else "error")
                if mode == "reference":
                    skipped_types[p.is_a()] += 1
                    failed_entity = True
                break
        if failed_entity:
            continue
        if parts:
            meshes[key].extend(parts)
            if observe is not None:
                observe(p, key, parts)
    for entity_type, count in sorted(skipped_types.items()):
        issue("skipped_reference_entities", 0, f"Skipped {count} reference {entity_type} entity/entities during geometry import", "warning")
    if not any(meshes.values()):
        issue("empty_model", 0, "No usable classified bodies")


def read_model(path, observe=None, *, mode="prediction"):
    """Return class meshes and diagnostics; references tolerate isolated bad entities."""
    if mode not in ("prediction", "reference"):
        raise ValueError("mode must be 'prediction' or 'reference'")
    meshes = {key: [] for key in CLASSES}
    issues = []

    def issue(code, element_id, message, severity="error"):
        issues.append(
            {"code": code, "id": element_id, "message": message, "severity": severity}
        )

    try:
        model = ifcopenshell.open(path, format=".ifc")
        _read(model, meshes, issue, observe, mode)
    except ifcopenshell.SchemaError as exc:
        issue("schema", 0, str(exc))
    except (
        RuntimeError,
        ValueError,
        TypeError,
        AttributeError,
        OSError,
        ifcopenshell.Error,
    ) as exc:
        issue("parse", 0, str(exc))
    return meshes, issues
