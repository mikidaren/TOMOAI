# Independent CAD2BIM evaluation

Run from the repository root with 64-bit CPython 3.12. Use a disposable virtual environment outside the checkout. Only the preparation step needs a package index. For an offline machine prepare the wheel directory on the **same OS, CPU architecture and Python version** with `python -m pip download --only-binary=:all: -r tools/cad2bim-harness/requirements.txt -d WHEELS`, then install using `--no-index --find-links WHEELS`.

```sh
python -m pip install -r tools/cad2bim-harness/requirements.txt
python -m unittest discover -s tools/cad2bim-harness -v
node tools/check-handoff.mjs
python tools/cad2bim-harness/eval_ifc.py --candidate C.ifc --reference R.ifc --out-dir REPORT
python tools/cad2bim-harness/eval_ifc.py --cases-dir CASES --out-dir REPORT --pitch 25
python tools/cad2bim-harness/eval_ifc.py --candidate C.ifc --validate-only --out-dir REPORT
```

Use private external paths. Each immediate case directory contains `reference.ifc` and `candidate.ifc`. A single directory with that pair also works. Keep REPORT outside CASES. Validation alone reads only candidates. Each invocation replaces REPORT/score.json atomically. Do not commit reports or inputs. The terminal renders class F1 percentages with color on a TTY unless NO_COLOR is set.

See [the stress library](STRESS.md) to generate paired drawings and verify references with the native CLI.

## What a score means

- IfcOpenShell reads STEP geometry into world millimetres and subtracts explicit openings. Accepted header identifiers are IFC2X3 and IFC4. A single declared project length unit is required. The reader checks opposite edges and nonzero volume on each connected Body shell. Axis and FootPrint alone cannot score. An aggregate may be represented by its children. Member and plate geometry needs a classified aggregate ancestor.
- The class order is beam, slab (including footing and roof), column, wall, door, window (including curtain wall), stair (including flights, LANDING and decomposed parts), railing. A slab under stairs without LANDING or a LANDING without an IfcStair parent is an error. A detached slab replacing identical stair vertices in the reference produces a check_landing warning and changes the two classes. Names alone do not establish intent.
- Each class uses a shared scan direction for both models. The transverse lattice samples cell centres at 25 mm by default (10 or 50 optional). Each ray integrates actual triangle intersections. Within a solid use even–odd parity, then union different products of the same class. A 96 × 96 tile plus a tolerance halo avoids a dense building-sized volume.
- Precision measures candidate volume covered by a 50 mm spherical dilation of the reference. Recall reverses the direction. An attached structural end extending into support shared by both versions may receive up to 300 mm credit along the sweep axis. See SUPPORTS in geometry.py. The strict sampled IoU has neither allowance. F1 is the harmonic mean. Both absent count as 1, one absent as 0. The eight F1 values have equal weight. JSON ratios are in [0,1], total and raw_f1_percent in [0,100].
- Hard candidate errors set total to zero while retaining diagnostic class scores. Invalid references and evaluation failures do not count as successful cases. A missing score prevents a batch mean. Validation-only has no score. Exit 0 means all cases processed without hard errors, 1 means inspect the report, 2 indicates invalid usage. elapsed_ms includes parsing and matching, excludes interpreter startup and report writing.
- This is an independent sampled benchmark, not an official scoring oracle or a full EXPRESS validator. Tessellation, thin members, diagonal boundaries and lattice phase can affect results. Reduce pitch for unresolved thin features. A whole unsampled class raises an error. Individual small features can still be missed. Shell checks do not prove freedom from self-intersection. Do not use batch scores to certify structural safety.

## Reproduce perturbations

The unittest suite generates the reference and ten controlled variants in temporary directories. To inspect a single pair, run from tools/cad2bim-harness with a private working output path.

```sh
python -c "from tempfile import mkdtemp; from pathlib import Path; from synthetic import write_model; p=Path(mkdtemp()); write_model(p/'reference.ifc'); write_model(p/'candidate.ifc','opening'); print(p)"
```

Variants and their measured results are tracked in [ROADMAP.md](ROADMAP.md).
