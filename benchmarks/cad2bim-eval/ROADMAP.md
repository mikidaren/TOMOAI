# CAD2BIM evaluation handoff

On resume fetch origin main, read this file on origin/main, inspect active worktrees and all open TOMOAI PRs. Resume the earliest unchecked item or its existing branch. Follow current AGENTS.md. At most five open PRs across the repository including drafts, with only one per task. Use only benchmarks/cad2bim-eval and tools/cad2bim-harness. Keep generated IFC, DXF, answers and private reports outside Git. Run node tools/check-handoff.mjs and the relevant tests before each commit. Record the base, measurements, PR and remaining limits here.

- [x] E1 · Independent IFC reader, eight-class spatial scores and validation. Base `fa03107aab576fad169c22557a126543920467e5`. [PR 214](https://github.com/mikidaren/TOMOAI/pull/214). Local handoff, Ruff and 17 tests passed. See [commands and scoring policy](README.md).
- [x] E2a · Generate ten deterministic pairs of architectural and structural DXF drawings, instructions and eight-class IFC4. Cover rotated/mirrored broken grids and cumulative spans, negative and split datums with finish offsets, parallel and corner windows, schedules, curtain walls, stair and rail configurations, sloped roofs, inclined members, perforated slabs, foundations and dirty nested blocks.
- [x] E2b · Exercise the ten sets against E1 and existing read-only native DXF and IFC CLI contracts. Include opt-in 40 MB / 5,000+ element generation. Record actual CLI versions and counts.
- [x] E3 · Offline runner, process isolation, limits, resumption, repeatability, lint, flat ZIP and independent verification. Require evidence of network isolation before claiming disconnected operation.
- [x] E4 · Rigid and mirror residuals, storey Z medians, semantic confusion, plan FP/FN maps, regression comparisons, offline HTML and Markdown. Inject five known faults.
- [x] E5a · DXF evidence contract, synthetic matching and six-family knowledge audit.
- [ ] E5b · Measure native extraction precision, recall and elapsed time on all 20 small E2 drawings.
- [x] E6a · One-command ten-by-eight gate, negative-control rehearsal and documented thresholds.
- [ ] E6b · Run all ten with actual current native executables and publish aggregate evidence only.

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

## E2 evidence

Base `e075fe2c62ba10093a8f1812f05e90b65bcb05cd`. [PR 215](https://github.com/mikidaren/TOMOAI/pull/215). [Generation and native checks](STRESS.md). CLI SHA-256 `cbea8fda2a455c8da26e501c3924ef34882b9ae620ecae34f57db617c7aaca6a`. The executable does not report --version. Windows local gates used the E1 environment and TOMO3D_CLI. All ten original IFC4 references passed separate EXPRESS checks, native lint verified with zero issues and E1 self-score 100.00 with eight nonempty classes. Twenty DXF inspections agreed with exact eligible counts, 5,700 curves in total. All 28 tests passed, including native readback.

The optional 120-storey family generated 6,240 net solids. A first 250 mm square grid exceeded the exact reader budget. The delivered 300 × 250 field with split edge bays uses no padding, 45,585,957 bytes and 353,160 curves in architecture, 43,112,482 bytes and 351,836 curves in structure. The large reference also passed native lint and E1 with 100.00. These are ingestion tests, not model reconstruction scores.

## E3 evidence

Base `5e81a52c07392181aea61b967d32296f72656cf0`. [PR 216](https://github.com/mikidaren/TOMOAI/pull/216). Local handoff and Ruff passed. 50 Windows tests passed, one Linux-only skip. [Rehearsal instructions](OFFLINE.md). Windows token-verified zero-capability AppContainer with the E2 native binary and offline tomoai SHA-256 `15d5b105022f2d2274c9ba72d6774ac417f53086596247471b5a2f40e7d877c8`. All model calls reported zero providers. Linux namespace behavior awaits a Linux host.

- Original E2 ten ran in 55.51 s summed case time, peak sampled tree RSS 45,174,784 bytes. All ten stopped at unresolved_reference_scope, exit 3, no IFC, no ZIP. The ten independently generated references passed isolated lint, E1 and identical repack checks separately. They were never used as predictions.
- Two additional open pavilion cases with explicit grid, plan titles and elevation schedules produced verified partial IFC4 files in 16.27 and 16.21 s, peak sampled RSS 69,414,912 bytes. Each had 24 columns only, 49.75 E1 against its answer. ZIP 25,162 bytes passed reread and both products resumed with the same archive SHA. Two real 2 s timeouts stopped at 2.015 and 2.032 s. A simulated first-case timeout allowed the next case and successful resume.
- Repeat generation changed IFC bytes in both cases (including GlobalIds). Cross-run E1 100.00 each. The strict repeat gate refused the ZIP. A wall-bearing probe passed E1 but failed native verification with body_geometry_unverified. No override.

## E4 evidence

Base `244ddf23c23c3befba7789f89aaa4a8432fd4179`. [PR 217](https://github.com/mikidaren/TOMOAI/pull/217). Local handoff and Ruff passed. 61 tests passed on Windows, one Linux-only skip. [Commands and limitations](DIAGNOSTICS.md). Combined fault injection at 25 mm pitch scored 19.98 vs 100.00 before. Recovered (+350, -225) mm, L1 zero and L2 +80 mm with 51 pairs each, one L1 column classified as wall, one missing L2 window and one extra L1 rail. All eight regressions flagged. Chrome rendered the 19,144-byte two-storey offline report. Separate 10,000 vs 9,500 noisy component alignment recovered the planted reflection, quarter turn, translation and all 9,000 matches in 1.61 s. Discrete orientation and component matching are approximate diagnostics.

## E5 evidence

Base `86e76e9166d856cfa8ee5a4bee0eeeba94c61d8a`. [PR 225](https://github.com/mikidaren/TOMOAI/pull/225). Handoff and Ruff passed. Linux unittest discovery passed 72 with 7 platform or native skips. [Read-only contracts](CONTRACTS.md). On Linux, exact-tag union retrieved 21/21 examples from six families. Verified the card, manifest, sidecar and 3DM pins, 275 parameter ranges, 452 members and 544 contacts. The casement window center mullion lacks contact evidence. Its card is excluded from the eight-class lookup. Linux E3 process isolation also launched an actual child with a verified changed network namespace.

The E2 geometric oracle has 32 window/curtain-wall targets, 35 flights, 156 adjacent spans and 60 full chains. Synthetic packet tests cover matching, duplicates, missing results and changed files. No compatible native binary or complete native capture set was available on this Linux host. No extractor score is claimed.

## E6 evidence

Base `a9815cda07074fae52973784e72ca9c056bbac1a`. [PR 228](https://github.com/mikidaren/TOMOAI/pull/228). Handoff and Ruff passed. Linux unittest discovery passed 81 with 7 platform or native skips. [Regression policy and runbook](BASELINE.md). Linux negative control used two executable test doubles outside Git for modeling and native lint. They returned a fixed unrelated synthetic model and a test-only digest check, with no reconstruction claim. Real network namespaces, generated E2 drawings, E1 checks, ZIP verification and E4 reports ran. Twenty attempts over ten cases yielded ten archive entries, 80 scored cells and a 152,106-byte HTML report. The gate rejected all ten totals and all 80 class cells, as intended. The run took 24.61 s. This is not a native performance baseline.

Next entry is E5b. Run the native checks in CONTRACTS.md and record the evidence summary. Then execute E6b per BASELINE.md. Both need a host with the compatible executables. Keep missing predictions explicit and retain the negative control as a separate test.
