# CAD2BIM evaluation handoff

On resume fetch origin main, read this file on origin/main, inspect active worktrees and all open TOMOAI PRs. Resume the earliest unchecked item or its existing branch. One open PR across the entire repository, including drafts. Use only benchmarks/cad2bim-eval and tools/cad2bim-harness. Keep generated IFC, DXF, answers and private reports outside Git. Run node tools/check-handoff.mjs and the relevant tests before each commit. Record the base, measurements, PR and remaining limits here.

- [x] E1 · Independent IFC reader, eight-class spatial scores and validation. Base `fa03107aab576fad169c22557a126543920467e5`. [PR 214](https://github.com/mikidaren/TOMOAI/pull/214). Local handoff, Ruff and 17 tests passed. See [commands and scoring policy](README.md).
- [ ] E2a · Generate ten deterministic pairs of architectural and structural DXF drawings, instructions and eight-class IFC4. Cover rotated/mirrored broken grids and cumulative spans, negative and split datums with finish offsets, parallel and corner windows, schedules, curtain walls, stair and rail configurations, sloped roofs, inclined members, perforated slabs, foundations and dirty nested blocks.
- [ ] E2b · Exercise the ten sets against E1 and existing read-only native DXF and IFC CLI contracts. Include opt-in 40 MB / 5,000+ element generation. Record actual CLI versions and counts.
- [ ] E3 · Offline runner, process isolation, limits, resumption, repeatability, lint, flat ZIP and independent verification. Require evidence of network isolation before claiming disconnected operation.
- [ ] E4 · Rigid and mirror residuals, storey Z medians, semantic confusion, plan FP/FN maps, regression comparisons, offline HTML and Markdown. Inject five known faults.
- [ ] E5 · Read-only evidence extractor and six construction knowledge contracts. Record precision, recall, elapsed time, sidecar hashes, micrometre ranges and contacts.
- [ ] E6 · BASELINE.md with ten-by-eight thresholds, memory and runtime budgets. Rehearse generation, disconnected execution, scoring and diagnostic report.

## E1 evidence

Windows x64, CPython 3.12.13, IfcOpenShell 0.9.0.post1, 25 mm pitch, 50 mm tolerance. Eleven synthetic comparisons in 2,152 ms on the local batch, including STEP reads. The clean IFC4 reference separately passed IfcOpenShell validation with EXPRESS rules enabled. Timing is observational.

| Perturbation | Total / 100 | Check |
| --- | ---: | --- |
| Self | 100.00 | All eight present |
| Split adjacent beam | 100.00 | Union unchanged |
| Global +80 mm Z | 95.31 | All eight F1 decrease |
| LANDING changed to FLOOR under stair | 0 | missing_landing, geometric F1 still 100% |
| FLOOR plus detached parent | 98.97 | Extra slab and missing stair volume |
| Window removed | 87.50 | Window F1 zero |
| Filled window void | 99.13 | Wall precision 86.98%, recall 100%, excess 0.39 m³ |
| Door axis only | 0 | only_2d |
| Open shell | 0 | open_body |
| Detached member | 0 | orphan_part |
| No unit | 0 | units |

The independent native lint command found no invalid entries after adding the Site and stair parent. It returned exit 2, unverified net_opening_volume for the two explicit openings. Keep this challenge in E1. E2 needs direct net solids and separate clean lint evidence.

Separate geometry-only stress run with 10,000 disjoint 4 × 0.2 × 0.3 m beams took 38.47 s and peaked at 67.4 MiB process working set. F1 and IoU both 1, 2,400 m³. Excludes STEP parsing. Reproduce from tools/cad2bim-harness with the environment described in README.

```sh
python -c "from test_geometry import box; from geometry import score_geometry; m={'Beam':[box(x=i%100*5000,y=i//100*1000) for i in range(10000)]}; print(score_geometry(m,m)['Beam'])"
```

Next entry after E1 merge is E2a. Reuse synthetic.py for valid STEP construction and keep the stress families independent of the planner. Do not report native lint, drawing ingestion or disconnected validation until exercised.
