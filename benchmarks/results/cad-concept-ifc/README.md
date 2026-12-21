# Actual isolated CAD concept IFC4 exchange

One original CC0 DXF A0 10×8 m rectangle, 3000 mm is explicitly a **test
assumption**, not actual source height or building information. The pure
Rust plan independently binds exact original bytes, the report, explicit
selection and proposal, with 67 omitted records and 438 unselected fragments.
Its provenance sidecar is a plan (no execution/verification claim).
Source title, author and date unknown in this fixture.

Actual pinned native CLI: box→IFC4→strict import bundle→geometry checkpoint
→complete takeoff→IFC4 re-export. IfcOpenShell 0.8.3 independently validates
both actual files with zero schema/EXPRESS errors and resolves references.
Each file has one generic IfcBuildingElementProxy, NOTDEFINED, explicit
synthetic containment, SI identity placement, exact signed closed-loop
volume 240 m³, surface 268 m², 8 vertices/12 edges/6 faces. No wall, slab,
opening, material, layer, quantity set or owner attribution. Both native
B-Reps have exact same corners/master edges/plane face loops and 24 twin
coedges, not the same BodyId or byte representation. No MVD/IDS or actual
building claim; the bundle, not extracted geometry, retains supported
exchange metadata. These previously generated fixture GUIDs are not
federatable production IDs.

Run `python3 -B verify_ifc.py` with IfcOpenShell 0.8.3 installed to verify
the actual stored artifacts. Regenerate with TOMOAI_NATIVE_CLI pin in
native.receipt.json and TOMOAI_CAD_IFC_ARTIFACT_DIR exclusive absolute
output: `cargo test --test rust_cad_concept_ifc -- --ignored --test-threads=1`.
Copy the two oracle Python scripts into that output and run again.
