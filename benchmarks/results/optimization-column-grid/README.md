# Actual isolated concept comparison, fixed-count one-dimensional grid

Explicit caller-declared mathematical scope: eight equal columns, width
500mm, initial pitch8000mm, required minimum clear gap5500mm, +X axis,
no additional span cap. Other real engineering objectives, real model
binding, occupied footprint and compliance are unestablished.

The Rust solver exactly minimizes outer span under these constraints:
fixed n widths and n−1 adjacent minimum gaps. The mathematical candidate
has pitch6000mm. The actual native WASM fixture test used the solver's
baseline and candidate ArrayIntent, ran independent true preview,
confirmation, commit/readback, and undo/redo in two fresh 1000-body scenes.
The runtime read 1007 bodies after each candidate and independently
measured only C0 + seven newly copied columns; 999 protected objects and
original C0 raw geometry bytes remained identical in both scenes.

| Actual isolated scene | outer span mm | minimum clear gap mm | center span mm |
| --- | ---: | ---: | ---: |
| Baseline | 56500 | 7500 | 56000 |
| Alternative | 42500 | 5500 | 42000 |

Actual test output: two separate fixture PIDs 101/110, one test passed,
0 failed, 80.58s for both entire isolated workflows. Outer span reduction
14000mm (not global design optimality). Existing user grid, live viewport,
daylight/structural safety/cost and actual material are not optimized or
verified. No actual user project was written.
