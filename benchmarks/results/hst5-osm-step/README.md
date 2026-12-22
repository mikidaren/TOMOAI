# HST5 — frozen OSM prism STEP exchange recheck

TOMO3D [#866](https://github.com/mikidaren/OpenRhino-RS/pull/866) merged as
`bdb701460ebb4c960ecf307b2044331792145215`; exact-head [Windows CI](https://github.com/mikidaren/OpenRhino-RS/actions/runs/50991390623) passed.
The new locally built native CLI (that baseline plus the independent unmerged HST1 read-only context candidate; no STEP modifications beyond upstream) SHA-256
`6f8d3431b7a60e986baf05c12ed23e4fb3eae99f613862b9efa2473b7f7a91d4`
actually exported AP214 and AP242 from both unchanged frozen OSM concept checkpoints. It is not the historical pinned CLI, an exact released app package or a main push CI binary.

| Frozen concept | Native topology | FreeCAD 1.0.0 volume (m³) | Area (m²) | Independent readback |
|---|---:|---:|---:|---|
| Marseille way 5051212v26, 35-node concave, reported-height 56m | 70V/105E/37F | 186386.3370819092 | 25684.98188583371 | both schemas valid closed single solid |
| way154572329v1, 10-node convex, 3m explicit test hypothesis | 20V/30E/12F | 161.67535400390628 | 203.81223151494822 | both schemas valid closed single solid |

4/4 actual closed solids; all original endpoints, cap edges and rails, 18 material probes including the concavity outside (-11,0,28)m despite inside convex hull. 4/4 cold native re-export exact raw STEP bytes; separate actual raw canonical body archive comparison 4/4 byte-identical. Independent traversal of 540 coedges, 270 master edges and 98 loops across both schemas passed. Original source bytes untouched; previous refusal receipts preserved and only superseded for these certified samples. No inference of real terrain, building as-built dimensions, interior, pilotis, full city model or desktop UI. OSM source attribution and rights remain in the original source receipts.

Reproduce from repository root with a fresh output directory:
```bash
PYTHONPATH=/usr/lib/freecad-python3/lib /usr/bin/python3 -B benchmarks/runner/hst5-osm-step-oracle.py \
  --cli /path/to/new/native/tomo3d --cli-sha256 <verified-binary-sha256> --out /path/to/new-run
```
No binary or mismatched original fixture digest: refusal before output creation. Output files include STEP, cold checkpoints, independent readback report. Old failure artifacts remain as negative historical evidence. [Raw numeric receipt](receipt.json).
