# Paired DXF regression baseline

The release decision is still open. A negative-control exercise checks the software path but cannot establish current reconstruction quality. Never fill a missing prediction with a reference or transfer a score from another binary.

## Replay

Use a disconnected machine with the local dependencies and trusted executable paths described in [OFFLINE.md](OFFLINE.md). Run from the checkout root. Keep every output directory outside Git. Set TOMOAI_CLI and TOMO3D_CLI or supply --tomoai and --tomo3d explicitly.

~~~sh
python tools/cad2bim-harness/rehearse.py --out-dir RUN
python tools/cad2bim-harness/evidence_contract.py --cases-dir RUN/cases --out-dir EXTRACTION --require-e2
python tools/cad2bim-harness/rehearse.py --out-dir NEXT --previous-run RUN
python tools/cad2bim-harness/rehearse.py --out-dir STRICT --repeat 2
~~~

The first command generates all ten small original E2 families. The second separately benchmarks the read-only extractor, as defined in [CONTRACTS.md](CONTRACTS.md). The third rescores prior products against the same current answers, then compares the eight classes and total for each case. The fourth requires identical IFC bytes on both isolated attempts. Keep changes in IFC byte order distinct from spatial regressions. For a private corpus use --cases-dir EXTERNAL with one folder per case, paired inputs, instruction.md and reference.ifc. Its result is labelled external and cannot replace the ten-case baseline.

Use --resume with the original command and output directory after interruption. On synthetic resume all ten regenerated inputs and references must match. The batch only reuses matching verified products. A changed input prevents comparison against a previous run. Use a fresh output tree after a generator change.

## Acceptance policy

These are initial engineering targets, not measured production scores. Each row is gated independently. The ten rows are grid, datums, windows, flights, scissors, pitch, hip, foundations, dirty and scale. The 25 mm pitch and 50 mm tolerance follow [E1](README.md). E4 registration is for diagnosis only.

| Check | Required result |
| --- | --- |
| Per-case total | At least 85.00 / 100 |
| Beam, Slab, Column, Wall, Door, Window, Stair, Railing | Each F1 at least 65% on every case |
| Change from previous run | No total or class decrease greater than 1 percentage point |
| Red lines | Zero E1 errors, verified native lint with no issues |
| Execution | Verified isolated model and lint, zero provider calls, completed attempts |
| Per model attempt | At most 180 seconds |
| Sampled aggregate process-tree RSS | At most 4,096 MiB per model or lint command |
| Packaging | All expected names, sizes, IFC hashes and verified archive reread |

The time target applies to the isolated modeling command. E3 also applies the watchdog to lint. Geometry comparison, staging, ZIP checks and HTML generation contribute to total rehearsal time separately. Sampled RSS is not a kernel quota. Partial reconstruction claims remain visible as warnings. A passing regression gate does not certify source completeness.

## Decision and troubleshooting

Read gate.json first. Only status finished with ok true and process exit 0 passes. Failed and running markers invalidate any earlier outputs in a resumed directory. Missing or invalid predictions remain in the matrix and invalidate the aggregate. score.json retains class precision, recall, F1, volume IoU and red lines. report.html, diagnostics.json and summary.md contain [E4 attribution](DIAGNOSTICS.md). batch/health.json identifies the tools, input hashes, status, attempts and resource samples. batch/models.zip may pass structural checks even if the score gate fails. Never treat existence of that archive as acceptance.

For the first native baseline record the main SHA, both binary hashes, gate verdict, mean, per-class minima, red-line count, maximum elapsed model time, maximum sampled RSS and the extraction summary in ROADMAP.md. Keep project-specific details, reports and model files off Git.
