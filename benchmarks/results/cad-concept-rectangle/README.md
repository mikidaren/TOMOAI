# Source-bound conceptual rectangle, actual isolated native geometry

The CC0 house-plan raw HATCH A0, source ordinal 1, fragments 0–3, is one
unbulged closed rectangle at source 0,0 / 10000,0 / 10000,8000 / 0,8000 mm.
The Rust independent raw group-code test confirms the original units and
all four represented metre endpoints. A 3000 mm height is an explicit **test
assumption**, not authored DXF height, actual slab thickness or user approval.
278 source records, 442 fragments, 67 omitted remain accounted; 438 unselected.

The actual Rust candidate and typed immutable re-binding produce batch.json;
actual native CLI builds one box, no curves, one revision. Actual takeoff
240 m³, 268 m², centroid (5,4,1.5), bounds 0→(10,8,3).
FreeCAD 1.0 separately reads AP214 & AP242 as one valid closed solid,
8 vertices/12 edges/6 faces, 250/250 non-boundary material probes matched.
No source semantics or full CAD reconstruction claimed.

Opt-in reproducibility: set TOMOAI_NATIVE_CLI to pinned debug binary (SHA in
expected.json), TOMOAI_CAD_RECTANGLE_ARTIFACT_DIR to an exclusive new absolute
path; run `cargo test --test rust_cad_rectangle -- --ignored --test-threads=1`.
Copy freecad_gate.py into the resulting directory and run with FreeCAD1.0
Python bindings. It checks the actual STEP output, not a hand-authored shape.
