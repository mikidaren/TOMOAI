# Real CAD reference-only subset · source and native readback

Source: the [CC0 original house-plan and native strict diagnostic](../../wish/public-cad-followup/),
unchanged. The report lists 278 source records, 442 fragments and 67 omitted
records. This is **not full import**, semantic walls, or a building model.

- `create.json`, `bindings.json`, `references.checkpoint.json`, `receipt.json`
  are from the real Rust typed selection/binder and isolated native TOMO3D
  CLI (debug binary SHA-256 in receipt). Three explicitly selected original
  LINE handles AB, AC, 1DF resolve raw group-code endpoints, source line
  numbers 9275, 9299, 15511, and represented SI coordinates exactly.
  Native output: 3 LINE snapshots, 0 solids, 3 separate history entries;
  439 fragments remain unselected, 67 original records omitted. Re-running
  the same output path is refused, checkpoint bytes are unchanged.
  No source layer is created in the native model; bindings are a sidecar.
- Separate witness `wall-selection.*`: 149 explicitly frozen line fragment
  selections from 65 source records labeled A-WALL in the native diagnostic,
  149 actual native reference curves, zero solid bodies, revision 149;
  binary64 XYZ comparison found zero mismatches. The label does **not** prove
  building wall semantics. This separate witness uses the same pinned binary,
  not a complete project import, and is not a second independently reviewed
  original raw-entity semantic reconstruction.

Re-run the three-line actual acceptance with
`TOMOAI_NATIVE_CLI=<pinned binary> TOMOAI_CAD_REFERENCE_ARTIFACT_DIR=<new absolute directory> cargo test --test rust_cad_reference -- --ignored --test-threads=1`.
Ordinary cargo test separately verifies original raw group codes without the binary.
