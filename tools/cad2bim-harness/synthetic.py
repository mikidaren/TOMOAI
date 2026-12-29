"""Small original IFC4 fixture and isolated scoring perturbations, in millimetres."""

from uuid import NAMESPACE_URL, uuid5

import ifcopenshell as ifc

VARIANTS = (
    "self",
    "z80",
    "landing",
    "detached",
    "axis",
    "split",
    "opening",
    "missing",
    "orphan",
    "units",
    "open",
)


def build_model(variant="self"):
    """Construct the fixture in memory. No project files or external inputs are read."""
    if variant not in VARIANTS:
        raise ValueError(f"unknown synthetic variant: {variant}")
    model = ifc.file(schema="IFC4")
    model.header.file_name.time_stamp = "2000-01-01T00:00:00"
    make = model.create_entity

    def root(kind, name, **kwargs):
        uid = uuid5(NAMESPACE_URL, "tomoai:synthetic:hall:" + name)
        return make(kind, GlobalId=ifc.guid.compress(uid.hex), Name=name, **kwargs)

    def point(*coords):
        return make("IfcCartesianPoint", Coordinates=tuple(map(float, coords)))

    def axes(x=0, y=0, z=0):
        return make("IfcAxis2Placement3D", Location=point(x, y, z))

    def placement(parent, xyz=(0, 0, 0)):
        return make(
            "IfcLocalPlacement", PlacementRelTo=parent, RelativePlacement=axes(*xyz)
        )

    context = make(
        "IfcGeometricRepresentationContext",
        ContextType="Model",
        CoordinateSpaceDimension=3,
        Precision=1e-5,
        WorldCoordinateSystem=axes(),
    )
    units = None
    if variant != "units":
        mm = make("IfcSIUnit", UnitType="LENGTHUNIT", Prefix="MILLI", Name="METRE")
        units = make("IfcUnitAssignment", Units=[mm])
    project = root(
        "IfcProject", "Hall", RepresentationContexts=[context], UnitsInContext=units
    )
    site = root("IfcSite", "Site", ObjectPlacement=placement(None))
    building = root(
        "IfcBuilding", "Block", ObjectPlacement=placement(site.ObjectPlacement)
    )
    z = 80 if variant == "z80" else 0
    storey = root(
        "IfcBuildingStorey",
        "Ground",
        Elevation=float(z),
        ObjectPlacement=placement(building.ObjectPlacement, (0, 0, z)),
    )
    for parent, child in ((project, site), (site, building), (building, storey)):
        root(
            "IfcRelAggregates",
            "contains " + child.Name,
            RelatingObject=parent,
            RelatedObjects=[child],
        )

    elements = []
    up = make("IfcDirection", DirectionRatios=(0.0, 0.0, 1.0))

    def block(kind, name, xyz, size, parent=storey, **kwargs):
        dx, dy, dz = size
        identifier, representation = "Body", "SweptSolid"
        if kind == "IfcDoor" and variant == "axis":
            identifier, representation = "Axis", "Curve2D"
            item = make("IfcPolyline", Points=[point(0, 0), point(dx, 0)])
        elif kind == "IfcDoor" and variant == "open":
            representation = "Tessellation"
            points = make(
                "IfcCartesianPointList3D",
                CoordList=[
                    (0.0, 0.0, 0.0),
                    (float(dx), 0.0, 0.0),
                    (float(dx), 0.0, float(dz)),
                    (0.0, 0.0, float(dz)),
                ],
            )
            item = make(
                "IfcTriangulatedFaceSet",
                Coordinates=points,
                Closed=False,
                CoordIndex=[(1, 2, 3), (1, 3, 4)],
            )
        else:
            center = make("IfcAxis2Placement2D", Location=point(dx / 2, dy / 2))
            profile = make(
                "IfcRectangleProfileDef",
                ProfileType="AREA",
                Position=center,
                XDim=float(dx),
                YDim=float(dy),
            )
            item = make(
                "IfcExtrudedAreaSolid",
                SweptArea=profile,
                Position=axes(),
                ExtrudedDirection=up,
                Depth=float(dz),
            )
        shape = make(
            "IfcShapeRepresentation",
            ContextOfItems=context,
            RepresentationIdentifier=identifier,
            RepresentationType=representation,
            Items=[item],
        )
        product = root(
            kind,
            name,
            ObjectPlacement=placement(parent.ObjectPlacement, xyz),
            Representation=make("IfcProductDefinitionShape", Representations=[shape]),
            **kwargs,
        )
        if kind != "IfcOpeningElement":
            elements.append(product)
        return product

    block("IfcSlab", "Floor", (0, 0, -150), (5000, 3600, 150), PredefinedType="FLOOR")
    block("IfcColumn", "Pier", (0, 3200, 0), (400, 400, 2700))
    if variant == "split":
        for i in range(2):
            block("IfcBeam", f"Girder {i}", (2500 * i, 3200, 2700), (2500, 400, 300))
    else:
        block("IfcBeam", "Girder", (0, 3200, 2700), (5000, 400, 300))
    wall = block("IfcWall", "Facade", (0, 0, 0), (5000, 200, 3000))
    for kind, x, base, width, height in (
        ("Door", 500, 0, 1000, 2100),
        ("Window", 2600, 900, 1500, 1300),
    ):
        # Removing a window keeps the opening; filling its void keeps the window.
        opening = None
        if kind != "Window" or variant != "opening":
            opening = block(
                "IfcOpeningElement",
                kind + " void",
                (x, -50, base),
                (width, 300, height),
                parent=wall,
                PredefinedType="OPENING",
            )
            root(
                "IfcRelVoidsElement",
                kind + " cut",
                RelatingBuildingElement=wall,
                RelatedOpeningElement=opening,
            )
        if kind != "Window" or variant != "missing":
            filling = block(
                "Ifc" + kind,
                kind,
                (x, 50, base),
                (width, 100, height),
                OverallWidth=float(width),
                OverallHeight=float(height),
            )
            if opening is not None:
                root(
                    "IfcRelFillsElement",
                    kind + " fill",
                    RelatingOpeningElement=opening,
                    RelatedBuildingElement=filling,
                )
    flight = block("IfcStairFlight", "Flight", (800, 1500, 0), (1800, 1000, 900))
    landing = block(
        "IfcSlab",
        "Platform",
        (2600, 1500, 750),
        (1200, 1000, 150),
        PredefinedType="FLOOR" if variant in ("landing", "detached") else "LANDING",
    )
    stair = root("IfcStair", "Stair", ObjectPlacement=placement(storey.ObjectPlacement))
    children = [flight] if variant == "detached" else [flight, landing]
    for child in children:
        elements.remove(child)
    elements.append(stair)
    root(
        "IfcRelAggregates",
        "Stair components",
        RelatingObject=stair,
        RelatedObjects=children,
    )
    block("IfcRailing", "Guard", (2600, 2400, 900), (1200, 100, 1000))
    if variant == "orphan":
        block("IfcMember", "Loose", (2600, 2600, 0), (100, 100, 900))
    root(
        "IfcRelContainedInSpatialStructure",
        "Ground elements",
        RelatingStructure=storey,
        RelatedElements=elements,
    )
    return model


def write_model(path, variant="self"):
    build_model(variant).write(str(path))
