# Isolated TOMO3D WASM M1 reference samples

Four genuine single-sample C1 measurements, Node 24.24.0, pinned product
debug WASM from TOMO3D tested head `31b6ad3` (merged main `91cacf1`).
Each row creates an independent scene. Warm means previously loaded module,
**not** editing the same scene; OS page cache not flushed. The legacy TS
reference planner/host adapter was used. Rust production runtime timing and
live desktop integration are **not** measured by these files.

| Scene | Mode | Task ms (planning + verified draft + commit) | Draft/commit RPC ms | Draft/commit inspection ms |
| --- | --- | ---: | ---: | ---: |
| 1 | cold process | 104.875 | 24.967 / 11.652 | 25.065 / 32.515 |
| 1 | warm module | 104.297 | see JSON | 23.549 / 30.296 |
| 1000 | cold process | 5940.241 | 27.162 / 5.982 | 2538.671 / 2139.299 |
| 1000 | warm module | 5611.220 | 24.343 / 7.377 | 2449.314 / 2207.526 |

Every row checks source count → +7 → undo → redo by independent readback,
one commit and zero model calls. The user confirmation/selection ledger
is a fixture. Large-scene full inspection dominates this measurement;
renderer and user-visible latency remain unmeasured. Do not report a
percentile or speedup from one sample per cell.

Four initial launch attempts rejected a malformed JS SHA pin before module
load; the digest was corrected to the independently rehashed 64-character
value, not relaxed. Four subsequent runs exited 0. Raw successful sample
JSONs are preserved unchanged; source and pinned module hashes are listed
separately. Module bytes are not vendored.
