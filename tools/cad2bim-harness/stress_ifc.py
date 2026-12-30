"""Deterministic IFC4 net solids for the original millimetre stress cases."""

from collections import defaultdict
from uuid import NAMESPACE_URL, uuid5

import ifcopenshell as ifc
import numpy as np


def write_ifc(path, levels, parts):
    """Origins are world XYZ. Profiles and voids are local XY coordinates."""
    model = ifc.file(schema="IFC4")
    model.header.file_name.time_stamp = "2000-01-01T00:00:00"
    make = model.create_entity

    def root(kind, name, **attrs):
        uid = uuid5(NAMESPACE_URL, f"tomoai:stress:{kind}:{name}")
        return make(kind, GlobalId=ifc.guid.compress(uid.hex), Name=name, **attrs)

    def pt(v):
        return make("IfcCartesianPoint", Coordinates=tuple(map(float, v)))

    def direction(v):
        return make("IfcDirection", DirectionRatios=tuple(map(float, v)))

    def axes(origin=(0, 0, 0), frame=None):
        ref = (
            {}
            if frame is None
            else {
                "Axis": direction(frame[:, 2]),
                "RefDirection": direction(frame[:, 0]),
            }
        )
        return make("IfcAxis2Placement3D", Location=pt(origin), **ref)

    def place(parent, origin=(0, 0, 0), frame=None):
        return make(
            "IfcLocalPlacement",
            PlacementRelTo=parent.ObjectPlacement if parent else None,
            RelativePlacement=axes(origin, frame),
        )

    def group(parent, children):
        root(
            "IfcRelAggregates",
            parent.is_a() + ":" + parent.Name,
            RelatingObject=parent,
            RelatedObjects=children,
        )

    def ring(points, *, inner=False):
        xy = [tuple(map(float, p)) for p in points]
        if xy and xy[-1] == xy[0]:
            xy.pop()
        area = sum(
            x * v - y * u for (x, y), (u, v) in zip(xy, xy[1:] + xy[:1], strict=True)
        )
        if len(xy) < 3 or not area:
            raise ValueError("Empty polygon")
        if (area < 0) != inner:
            xy.reverse()
        pts = [pt(p) for p in xy]
        return make("IfcPolyline", Points=pts + [pts[0]])

    def shape(part):
        dx, dy, dz = map(float, part["size"])
        if not all(np.isfinite(n) and n > 0 for n in (dx, dy, dz)):
            raise ValueError(f"{part['name']}: invalid size")
        holes = part.get("holes", [])
        if "profile" in part or holes:
            outer = ring(part.get("profile", [(0, 0), (dx, 0), (dx, dy), (0, dy)]))
            if holes:
                profile = make(
                    "IfcArbitraryProfileDefWithVoids",
                    ProfileType="AREA",
                    OuterCurve=outer,
                    InnerCurves=[ring(loop, inner=True) for loop in holes],
                )
            else:
                profile = make(
                    "IfcArbitraryClosedProfileDef", ProfileType="AREA", OuterCurve=outer
                )
        else:
            center = make("IfcAxis2Placement2D", Location=pt((dx / 2, dy / 2)))
            profile = make(
                "IfcRectangleProfileDef",
                ProfileType="AREA",
                Position=center,
                XDim=dx,
                YDim=dy,
            )
        body = make(
            "IfcExtrudedAreaSolid",
            SweptArea=profile,
            Position=identity,
            ExtrudedDirection=up,
            Depth=dz,
        )
        rep = make(
            "IfcShapeRepresentation",
            ContextOfItems=context,
            RepresentationIdentifier="Body",
            RepresentationType="SweptSolid",
            Items=[body],
        )
        return make("IfcProductDefinitionShape", Representations=[rep])

    identity = axes()
    up = direction((0, 0, 1))
    context = make(
        "IfcGeometricRepresentationContext",
        ContextType="Model",
        CoordinateSpaceDimension=3,
        Precision=1e-5,
        WorldCoordinateSystem=identity,
    )
    mm = make("IfcSIUnit", UnitType="LENGTHUNIT", Prefix="MILLI", Name="METRE")
    project = root(
        "IfcProject",
        "Study",
        RepresentationContexts=[context],
        UnitsInContext=make("IfcUnitAssignment", Units=[mm]),
    )
    site = root("IfcSite", "Site", ObjectPlacement=place(None))
    building = root("IfcBuilding", "Building", ObjectPlacement=place(site))
    group(project, [site])
    group(site, [building])
    storeys = {
        name: root(
            "IfcBuildingStorey",
            name,
            Elevation=float(z),
            ObjectPlacement=place(building, (0, 0, z)),
        )
        for name, z in levels.items()
    }
    group(building, list(storeys.values()))

    specs = {p["name"]: p for p in parts}
    if len(specs) != len(parts):
        raise ValueError("Duplicate part name")
    products = {}
    frames = {}
    members = defaultdict(list)
    contents = defaultdict(list)
    pending = set()

    def product(name):
        if name in products:
            return products[name]
        if name in pending:
            raise ValueError("Cyclic aggregation")
        pending.add(name)
        part = specs[name]
        level = part["level"]
        datum = np.array([0, 0, levels[level]], dtype=float)
        origin = np.asarray(part.get("origin", datum), dtype=float)
        x = np.asarray(part.get("xdir", (1, 0, 0)), dtype=float)
        z = np.asarray(part.get("zdir", (0, 0, 1)), dtype=float)
        frame = np.column_stack((x, np.cross(z, x), z))
        if not np.allclose(frame.T @ frame, np.eye(3), atol=1e-7):
            raise ValueError(f"{name}: orthonormal xdir and zdir required")
        if "parent" in part:
            key = part["parent"]
            parent = product(key)
            base, rotation = frames[key]
            collection = members[key]
        else:
            parent = storeys[level]
            base, rotation = datum, np.eye(3)
            collection = contents[level]
        attrs = {}
        if "predefined" in part:
            attrs["PredefinedType"] = part["predefined"]
        kind = part["kind"]
        if kind != "IfcStair" or "size" in part:
            attrs["Representation"] = shape(part)
            if kind in ("IfcDoor", "IfcWindow"):
                attrs.update(
                    OverallWidth=float(part["size"][0]),
                    OverallHeight=float(part["size"][2]),
                )
        placement = place(parent, rotation.T @ (origin - base), rotation.T @ frame)
        result = root(kind, name, ObjectPlacement=placement, **attrs)
        products[name] = result
        frames[name] = origin, frame
        collection.append(result)
        pending.remove(name)
        return result

    for key in specs:
        product(key)
    for name, children in members.items():
        group(products[name], children)
    for level, items in contents.items():
        root(
            "IfcRelContainedInSpatialStructure",
            "Contents:" + level,
            RelatingStructure=storeys[level],
            RelatedElements=items,
        )
    model.write(str(path))
