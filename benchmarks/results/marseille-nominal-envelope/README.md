# Marseille Unité d'habitation – nominal envelope (not the building)

The [Fondation Le Corbusier official project description](https://www.fondationlecorbusier.fr/en/work-architecture/achievements-unite-dhabitation-marseille-france-1945-1952/)
reports 135 m length, 24 m width, 56 m height. These are **reported nominal
dimensions**, not an as-built survey. The source describes pilotis and
dwellings but lacks detailed supports/floors/facades/interiors and measured
orientation. A solid rectangular box does **not** represent actual building
material or floor area. Local axes X=length, Y=width, Z=height are only a
reproducible concept, not georeferenced.

The Rust evidence/nominal planner produced the **single Box command** from
the actual source record, then an isolated native TOMO3D CLI test invoked
`kernel apply` and wrote a new checkpoint. Pinned CLI executable SHA-256
`f33816f2a1625ac6d5782d86b67d051787c249df7ab4d072969a8ab3ee089d55`;
exact binary source head was not independently established. No source
repository or actual user file was edited.

- Actual native closed single body, 8 vertices / 12 linear edges / 6 planar
  faces and paired coedges, bounds 135 × 24 × 56 m.
- Both real exported AP214/AP242 independently read as valid closed solid by
  **FreeCAD 1.0.0**: concept volume 181440 m³, envelope surface 24288 m²,
  centroid (67.5, 12, 28) m, 7/7 inside/outside probes each.
- Cold undo/redo retains the source body archive exactly. STEP re-export
  byte-identical; stale/no-clobber negative native commands actually refused.
- `native-receipt.json` is the original pre-independent-readback receipt;
  `freecad-receipt.json` records successful actual independent readback
  correlated by source, checkpoint and receipt SHA. Retain both unchanged.
- A closed concept box is not a reconstruction of Marseille's interior,
  geometry, structural capacity, floor area, wall quantity or BIM details.

Reproduce opt-in via `tests/rust_reference_cli.rs` with the exact executable
pin and an exclusive nonexistent scratch output directory, then
`benchmarks/runner/reference-step-oracle.py` with FreeCAD's Python modules.
