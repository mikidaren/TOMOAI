# Paired drawing stress library

From the repository root, use the Python environment described in [README.md](README.md). Use an **existing** local native executable with inspect, kernel dxf-inspect-exact and lint-ifc support. No model service is used. CORPUS, LARGE, REPORT and LARGE_REPORT below are different absolute paths outside the checkout.

```sh
python tools/cad2bim-harness/generate.py --out-dir CORPUS
python tools/cad2bim-harness/audit.py --tomo3d EXE --cases-dir CORPUS --out-dir REPORT
python tools/cad2bim-harness/generate.py --family scale --large --out-dir LARGE
python tools/cad2bim-harness/audit.py --tomo3d EXE --cases-dir LARGE --out-dir LARGE_REPORT
```

Use --family with a name below for a single specimen. Each family has input/architecture.dxf, input/structure.dxf, instruction.md and reference.ifc. The generator builds a temporary sibling, then renames it only when both drawings, instruction and answer are ready. Existing cases are never replaced. Keep the answer outside the modeling inputs. The pair and IFC share one procedural scene in millimetres. No competitor files, private plans or external model results are required.

The drawings separate architectural and structural layers. Each level is registered by its grid, with a 26 m sheet offset per level in drawing X. The answer uses model coordinates without sheet offsets. Wall segments and lintels leave explicit free space for the scheduled openings. These are net solids, so lint can witness their volume directly. Use the E1 fixture for tests with separate opening relationships.

| Family | Primary check | Architectural curves | Structural curves | Solids |
| --- | --- | ---: | ---: | ---: |
| grid | Reflected 30° grid, six chained bays, missing bubbles and gaps | 207 | 192 | 52 |
| datums | Basement and mezzanine, three FFL/SSL offsets | 543 | 506 | 156 |
| windows | Parallel lines, return corner, curtain wall and separate schedule | 193 | 162 | 53 |
| flights | Unequal return flights, three runs, sloping rails | 274 | 166 | 64 |
| scissors | Opposing half-level returns, balcony edge clear of piers | 263 | 186 | 65 |
| pitch | Gable, inclined beams and leaning column | 181 | 294 | 62 |
| hip | Four roof faces, concave slab and void, three levels | 543 | 558 | 160 |
| foundations | Stepped pads, strip, pile cap, raft and ground beams | 181 | 206 | 62 |
| dirty | GBK plus MIF, nested block and millimetre drafting gaps | 181 | 166 | 52 |
| scale | Repeated two-level control, optional 120-level grid stress | 362 | 336 | 104 |

The counts are observed on the compact fixtures. audit.json records input hashes, native executable SHA-256, elapsed milliseconds, parsed and exact eligible curve counts, units, lint diagnostics and E1 self-scores. Success requires agreement between the two independent curve totals, declared millimetres, IFC4 verified with no native issues and E1 with all eight categories, no issues and total 100. Missing, unverified and empty inputs fail. This verifies ingestion and the answer, not the quality of a reconstruction. The two counts do not measure text or block recognition. The small tests also check decoded text, registration, parentage, net volumes, malformed frames, on-disk reproducibility and failed writes. Set TOMO3D_CLI to enable the optional native unittest checks.

Scale mode adds real 300 × 250 mm field divisions with split edge bays. Timing and memory depend on the CLI build. The native inspector emits an object list and the audit retains one drawing report at a time. Use the small mode for routine tests. For E1 standalone comparison copy an answer and a separately reconstructed candidate into a private pair as described in README.
