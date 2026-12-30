# Building evidence and construction card checks

Use the pinned Python environment from README.md. Run the following from the checkout root with private output folders outside Git. Only use a trusted existing native binary. Generated captures, sidecar data and model assets do not belong in this checkout.

~~~sh
python tools/cad2bim-harness/generate.py --out-dir CASES
python tools/cad2bim-harness/evidence_contract.py --cases-dir CASES --tomo3d EXE --out-dir RESULTS --require-e2
python tools/cad2bim-harness/knowledge_contract.py --cases-dir knowledge --out-dir CARDS
~~~

## DXF

For each architecture and structure drawing the driver calls kernel dxf-building-evidence with declared units, 5 mm extraction tolerance, page size 256 and the source SHA. For replay, replace --tomo3d EXE with --packets-dir CAPTURES. Supply CAPTURES/FAMILY/architecture.json and structure.json containing the original inspection-only CLI envelopes. Replay timing is null. Keep reports local because they can include labels and source identifiers.

evidence.json includes elapsed milliseconds, counts and examples from the native arrays. Line indices reference the full original report. The first sample of each array is for shape inspection only. Source hash, geometry coverage, authority flags, record/curve/locator pages, line ordinals and witness indices are checked before scoring. Failed drawings are listed and produce nonzero exit. Without --require-e2, other case directories can be inspected. Unknown or changed drawings do not inherit synthetic answers.

Only byte-identical small E2 inputs in their original family directories qualify. --require-e2 requires 20 scored drawings. Metrics aggregate TP, FP and FN by summation. Precision is TP/(TP+FP), recall is TP/(TP+FN), and a zero denominator yields null. Missing labels or incorrect detections can lower recall without making the packet structurally invalid. Each window or curtain wall and each stair flight has one target on the architectural plan. A candidate must cover both endpoints or all four projected flight corners within 50 mm in both directions. Coincident flights count separately. Each candidate consumes at most one target. Structural false positives count. Axis checks use witnessed segments, labels, ordered station distances and frame positions. The full chain must recover all spans. E2 uses strokes and text, so chain recovery measures geometry only. The separate authored_matches count tracks native DIMENSION bindings.

The ten small cases have 32 window or curtain wall targets, 35 flight targets, 156 adjacent spans and 60 full chains. These are denominators. Do not report test doubles as extraction performance.

## Construction examples

knowledge.json checks exact-tag OR retrieval against the six family indices and verifies card batches, canonical card JSON, manifests, sidecars, 3DM assets, integer micrometre bounds and contact endpoints. This isolates catalog content quality from native ranking. priors.md lists the eight scoped parameter lookups. An unlinked physical member is flagged and excludes its card from suggestions. Reference members are allowed to remain isolated. Inspect warnings even on exit 0.

An example value cannot authorize a reconstruction or supply a missing regulatory limit. Keep source evidence and the applicability conditions of normative rules separate from local example retrieval.
