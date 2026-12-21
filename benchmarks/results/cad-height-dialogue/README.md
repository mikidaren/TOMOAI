# CAD height dialogue: actual Rust consumer, independent native execution

Actual public CC0 CAD A0 source has no bound height. An external Rust
consumer used the real process-local begin/answer API and did not re-parse
the accepted typed concept value. For test replies “3米” and “2.5m”,
the test harness **separately** elects isolated geometry after the display
response, not because a user approved a write. Actual CLI 8/8 (create,
takeoff, AP214, AP242 twice), FreeCAD1.0 4/4 closed, 500/500 probes.
V240/200 m³ and A268/250 m². The STEP digests match the previous
[3m outputs](../cad-concept-rectangle/) and [2.5m outputs](../cad-height-ambiguity/h2500/).
First exact binary centroid comparison in FreeCAD differed by roundoff
≤8.88e-16 m; raw diagnostic retained; the established independent 1e-9m
gate passed, no geometry changed.

The three other replies (outline-only, composite request, stale selection)
yielded no native plan and zero actual native invocations. Terminal answer
replay not pending. Pure API only updates a display card; the separate
fixture does not model a real project or imply desktop integration.

Reproduce from here (isolated scratch target if desired):
```sh
cargo build --offline --locked
python3 native_gate.py target/debug/tomoai-cad-dialogue-smoke /path/to/pinned/tomo3d
python3 freecad_gate.py
```
The native CLI pin is in native.json, FreeCAD Python bindings are required.
A fresh evidence/ directory is mandatory; stored receipts are not overwritten.
