# Same original plan, two valid but different concept buildings

Actual M11 Rust height decision and source-bound typed native batches for
explicit test assumptions 2500 and 3500 mm. The same original A0 ground plan
has no bound height. Both independent native exact projected-edge sets and
all 4 AP214/AP242 STEP projected-edge sets match the four original raw HATCH
edges (Fraction exact comparison). Native takeoff volumes 200/280 m³ and
surface areas 250/286 m². FreeCAD valid closed solid in each of the four
files; 500 grid probes plus four discriminating probes at (5,4,3)m all pass
(low outside, tall inside). Numerical independent volume error ≤5.7e-14 m³.
Height is a test hypothesis, never a measured source value or user approval.
Whole drawing remains partial, actual UI not wired.

Reproduce real Rust gate: TOMOAI_NATIVE_CLI pinned binary per receipt,
TOMOAI_CAD_HEIGHT_ARTIFACT_DIR new exclusive absolute directory;
`cargo test --test rust_cad_rectangle actual_two_explicit_heights_native_step -- --ignored --test-threads=1`.
Copy freecad_gate.py into each h2500/h3500 output directory and run with
FreeCAD 1.0 Python bindings, then copy compare.py into parent and run with
original house-plan.dxf as argument. No substitute geometry.
