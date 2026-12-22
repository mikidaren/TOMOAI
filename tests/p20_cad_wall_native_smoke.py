"""Opt-in isolated P20 product-CLI test. No provider or project write.
Usage: python3 tests/p20_cad_wall_native_smoke.py TOMOAI TOMO3D D102_DXF PRIOR_REVIEW_BUNDLE
"""
import hashlib
import itertools
import json
import pathlib
import subprocess
import tempfile
import sys
from fractions import Fraction as F

host, native, dxf, bundle = [pathlib.Path(a).resolve(strict=True) for a in sys.argv[1:]]
def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()
def run(args, data=None):
    cp = subprocess.run(list(map(str, args)), input=data, capture_output=True, env={})
    assert cp.returncode == 0, (cp.returncode, cp.stdout, cp.stderr)
    return json.loads(cp.stdout)
def v(x):
    return tuple(F(x[k]) for k in "xyz")

source_pin = sha(dxf)
assert source_pin == "ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815"
pin = sha(native)
r = {
    "schema":"tomoai.cad-wall-draft/1",
    "pick":{"bundle_sha256":sha(bundle),"bands":[[[68,0],[68,2]],[[70,0],[70,2]]],
            "jambs":[[72,0],[73,0]],"door_arc":[284,0]},
    "dimensions":{k:{"mm":mm,"basis":"explicit_concept_assumption"}
                  for k,mm in (("base",0),("wall_height",3000),("opening_head_above_base",2125))},
    "thickness_range_mm":[100,400],
}
with tempfile.TemporaryDirectory(prefix="tomoai-p20-") as tmp:
    out = pathlib.Path(tmp)
    candidate = run([host,"agent-prepare-cad-wall-draft","--native-cli",native,
        "--native-sha256",pin,"--source",dxf,"--source-sha256",source_pin,
        "--scratch",out/"review","--confirm-local-cad-review"], json.dumps(r).encode())
    assert not list(out.iterdir()), "prepare must not leave executable draft or review scratch"
    assert candidate["binding"]["source_sha256"] == source_pin
    assert candidate["binding"]["bundle_sha256"] == sha(bundle)
    assert candidate["binding"]["vertical_inputs"] == r["dimensions"]
    assert candidate["source_original_thickness_mm"] == 150
    assert candidate["opening_design"]["width_from_drawing_mm"] == 900
    w = candidate["wall_band_witness"]
    assert (w["omitted_source_records"],w["omitted_session_segments"]) == (67,1)
    assert w["wall_height_mm"] is None and w["opening_head_mm"] is None
    assert candidate["fixed_centerline_segments_mm"] == [[[6200,0],[6200,1700]],[[6200,2600],[6200,4200]]]
    assert all(candidate[k] is False for k in ("native_geometry_generated","project_write_authorized",
        "associative_update_verified","survey_verified","fused_body"))
    batch = out/"plan.json"
    batch.write_text(json.dumps(candidate["blueprint_plan"]["native_bake_plan"]))
    archive = out/"native.json"
    baked = run([native,"kernel","bake-levels",batch,"--checkpoint-out",archive])
    assert baked["created_body_count"] == 3 and baked["revision"] == 1
    cp = json.loads(archive.read_bytes())
    expected = {
        "wall-side-first-level-00":([6125,0,0],[6275,1700,3000]),
        "wall-side-second-level-00":([6125,2600,0],[6275,4200,3000]),
        "wall-above-opening-level-00":([6125,1700,2125],[6275,2600,3000]),
    }
    bounds = {}
    for idx in cp["current"]:
        snap = cp["snapshots"][idx]
        assert snap["kind"] == "body"
        b = json.loads(snap["archive"])
        assert len(b["shells"]) == 1 and b["shells"][0]["kind"] == "outer"
        assert len(b["vertices"]) == 8 and len(b["edges"]) == 12 and len(b["faces"]) == 6
        assert all(f["surface"]["kind"] == "plane" and not f["inner_loops"] for f in b["faces"])
        place = b["placement"]
        axes = [v(place[q]) for q in ("x_axis","y_axis","normal")]
        assert axes == [(-1,0,0),(0,0,1),(0,1,0)]
        o = v(place["origin"])
        points = []
        for vertex in b["vertices"]:
            x = v(vertex["position"])
            points.append(tuple(o[j]+sum(x[k]*axes[k][j] for k in range(3)) for j in range(3)))
        lo,hi = [tuple(f(s) for s in zip(*points)) for f in (min,max)]
        assert set(points) == set(itertools.product(*zip(lo,hi)))
        limit = F(1,10**9)
        for actual, oracle in zip((lo,hi),expected[b["id"]]):
            assert all(abs(x-F(y,1000)) <= limit for x,y in zip(actual,oracle))
        bounds[b["id"]] = (lo,hi)
    assert set(bounds) == set(expected)
    for a,b in itertools.combinations(bounds.values(),2):
        raw_intersection = [min(a[1][j],b[1][j])-max(a[0][j],b[0][j]) for j in range(3)]
        assert not all(x > 0 for x in raw_intersection), raw_intersection
    volume = sum((b[0]-a[0])*(b[1]-a[1])*(b[2]-a[2]) for a,b in bounds.values())
    assert abs(volume-F(1603125,1000000)) < F(1,10**9)
    def owners(x,y,z):
        q=tuple(F(t,1000) for t in (x,y,z))
        return {k for k,(a,b) in bounds.items() if all(a[i]<q[i]<b[i] for i in range(3))}
    for x in (6126,6200,6274):
        for z in (125,1100,2050):
            assert not owners(x,2100,z), "material appeared in through aperture"
        assert owners(x,2100,2500)=={"wall-above-opening-level-00"}
        assert owners(x,850,1000)=={"wall-side-first-level-00"}
        assert owners(x,3400,1000)=={"wall-side-second-level-00"}
    for x in (6124,6276):
        assert not owners(x,2100,2500)
    assert not owners(6200,2100,3100)
    assert sha(dxf) == source_pin
    print(json.dumps({"isolated_native_checkpoint_sha256":sha(archive),"closed_boxes":3,
        "nominal_volume_m3":"1.603125","native_volume_m3_display":float(volume),
        "aperture_and_material_probes":True,"legacy_wall_association_verified":False,"project_written":False}))
