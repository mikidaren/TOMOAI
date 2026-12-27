# Native conceptual OSM prism: partial success; STEP export blocked

Data attribution: © OpenStreetMap contributors, ODbL-1.0. See the
[public source and projection evidence](../../wish/real-site-marseille/manifest.json)
(historical pilot notes archived in git history before doc pruning).
This is a local-zero, reported-height solid prism concept, **not actual
building occupancy, ground elevation, structural or as-built geometry**.

- Actual Rust source candidate recomputation preserved all 35 source nodes
  and checked exact dyadic lattice 1/1024 m; 125mm rejected (two turn flips).
  Max local quantization error 0.618mm does not certify source survey accuracy.
- Actual native TOMO3D (binary SHA f33816f2a1625ac6d5782d86b67d051787c249df7ab4d072969a8ab3ee089d55)
  accepted one extrude_profile_options command into a new isolated native checkpoint.
  Independent Rust raw readback verified the 70 exact world vertices,
  105 source boundary/vertical master edges, 37 planar faces, closed outer shell,
  reciprocal coedges, all source edges and no simplification. Actual
  topology-only test 1/1; checkpoint and body archive matched second run.
  Native refusal of overwrite preserved original bytes.
- Independently reproduced PROJ coordinates, topology and conditional analytic
  prism area/volume in source-oracle.json (volume 186386.33708190918 m³
  is a formula for the concept, not actual measured building volume).
- **Full native STEP gate failed:** actual AP214 and AP242 returned
  "unsupported interchange data: not a strict exact convex supporting-plane incidence";
  no STEP artifact published. step-export-receipt.json and both stderr/stdout
  retained. No FreeCAD solid readback of this prism, no hand-authored STEP, no
  mesh/rectangle replacement. The current independent opt-in full gate still
  fails on this pinned binary; topology-only proof is separate, not a bypass.
- Upstream exact nonconvex planar STEP certification is a genuine missing
  host/export capability, not permission to alter TOMO3D in this work.
