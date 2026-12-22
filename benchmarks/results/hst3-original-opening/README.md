# HST3 original W1/W2 dimensional pilot, isolated native geometry

TOMO3D #868 (merged `15e85b3`, exact PR Windows CI passed) added a
certified integer-millimetre opening edit. We reused it rather than
publishing the overlapping limited dyadic local implementation.
Native CLI compiled from #868 plus the unrelated HST1 context candidate,
SHA-256 `30329621863d9349020398754e485735e245d6e8f34815dcec57d1c156ebd84b`.
Both branches start from the same actual revision-4 checkpoint holding W0
and the same exact W1 peer at +6m Y. This is dimensional reproduction of the
original test, not a live protected engineering project.

- W1 moves original x1200–2700 to x1800–3300 mm; z900–2400mm retained.
  Original shell, vertex, edge, coedge, loop and face IDs retained. Original
  untouched W1 raw native body byte-for-byte equal. One edit; cold Undo/Redo
  restores both raw body archives exactly.
- W2 from the **same original checkpoint** moves +6000mm; exact integer
  arithmetic gives x8700mm, exceeds stock by 700mm. Actual native command
  refuses and creates no checkpoint, original SHA unchanged. Native error
  is generic, not numeric: see actual stderr.
- All four actual STEP before/after AP214/AP242 **refused** lossless
  representation. No generated STEP or actual FreeCAD STEP import; retain
  all refusal text. Do not substitute the different dyadic sample.
- Separate independent FreeCAD 1.0.0 reconstruction of analytic planar
  faces and coedge loop vertices **from the actual native archive** (not a
  STEP file!) produced two valid single solids, 16V/24E/10F; V5.31m³ and
  A58.94m² both, 90/90 material probes spanning the wall thickness,
  including original hole→material and new material→hole. This does not
  claim exchange success or a durable wall/opening business association.

```bash
PYTHONPATH=/usr/lib/freecad-python3/lib /usr/bin/python3 -B benchmarks/results/hst3-original-opening/run-native.py --cli /path/to/native/tomo3d --out /path/to/new-directory
PYTHONPATH=/usr/lib/freecad-python3/lib /usr/bin/python3 -B benchmarks/results/hst3-original-opening/readback-native-archive.py /path/to/new-directory
```
