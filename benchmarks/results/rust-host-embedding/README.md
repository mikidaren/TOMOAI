# External Rust consumer: typed, read-only host review

An independent Cargo package, real path dependency with default features
off, calls TOMOAI Rust directly; this is not Tauri or TOMO3D live UI.
Actual public CC0 exav CAD and OSM derived subset (© OpenStreetMap
contributors / ODbL) are generated from frozen repository fixture bytes by
fixtures.py. There is no CLI, npm, subprocess, provider, scene write, or
network in the consumer. The Python timing harness separately invokes
actual CLI as baseline; unknown/missing/stale/source mismatch are checked.
No stable binary ABI claim or auth/permission granted by a test snapshot.

Run from this directory (separate scratch target recommended):
```sh
python3 fixtures.py
export CARGO_TARGET_DIR=/path/to/exclusive-target CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --offline --locked
cargo build --offline --locked --manifest-path ../../../Cargo.toml --bin tomoai
cc -O2 cold_wait.c -o cold-wait
python3 cold_native.py "$CARGO_TARGET_DIR/debug/tomoai-embed-smoke" "$CARGO_TARGET_DIR/debug/tomoai" --repeats 12 --out cold.local.json
```

The receipt retains all 72 timed processes (12×3 routes×2 interfaces),
semantics hashes, contract, compiler, fixture and binary hashes.
Unoptimized debug0, fresh process with OS cache **not** flushed, wall
includes serialization. UIs and equal-work speedup not evaluated: typed
consumer embeds byte fixtures, CLI reads stdin, OSM CLI timed just the
OSM evidence review; its natural-language ask parity separately tested.
A minimal native launcher measures per-child Linux wait4 peak RSS; calibrated
with /bin/true at 384 KiB in three runs. C is only this independent Linux
measurement harness, not a product implementation dependency. Full local raw receipt canonical semantics are
represented as per-route digests here. No human efficacy claim.
