"""Opt-in actual product gate: isolated D102 P22 -> 240 -> 200 -> 150 mm, no model.
python3 tests/p24_cad_wall_thickness_smoke.py TOMOAI TOMO3D D102_DXF REVIEW_BUNDLE
"""
import hashlib
import itertools
import json
import pathlib
import subprocess
import sys
import tempfile
from fractions import Fraction as F

host, native, source, bundle = map(lambda a:pathlib.Path(a).resolve(strict=True), sys.argv[1:])
def sha(raw):
    return hashlib.sha256(raw).hexdigest()
def invoke(args, payload, code=0):
    p=subprocess.run(list(map(str,args)), input=payload, capture_output=True, env={})
    assert p.returncode==code,(p.returncode,p.stdout,p.stderr)
    return json.loads(p.stdout)
def v(p): return tuple(F(p[k]) for k in "xyz")
np,sp=sha(native.read_bytes()),sha(source.read_bytes())
assert sp=="ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815"
spec={"schema":"tomoai.cad-wall-draft/1",
    "pick":{"bundle_sha256":sha(bundle.read_bytes()),"bands":[[[68,0],[68,2]],[[70,0],[70,2]]],
        "jambs":[[72,0],[73,0]],"door_arc":[284,0]},
    "dimensions":{k:{"mm":t,"basis":"explicit_concept_assumption"} for k,t in
        (("base",0),("wall_height",3000),("opening_head_above_base",2125))},
    "thickness_range_mm":[100,400]}
raw=json.dumps(spec,separators=(",",":")).encode()
common=["--native-cli",native,"--native-sha256",np,"--source",source,"--source-sha256",sp]

def actual(path, width):
    a=json.loads(path.read_bytes()); cp=json.loads(a["native_checkpoint_json"]); r=a["receipt"]
    assert sha(a["native_checkpoint_json"].encode())==r["native_checkpoint_sha256"]
    assert sha(a["editable_blueprint_json"].encode())==r["editable_blueprint_sha256"]
    assert cp["revision"]==cp["cursor"]==1 and len(cp["edits"])==1 and len(cp["current"])==3
    graph=json.loads(a["editable_blueprint_json"])
    slider,=[n for n in graph["nodes"] if n["id"]=="thickness-cad-thickness"]
    assert slider["params"]["value"]["value"]==width
    rows={}
    for idx in cp["current"]:
        b=json.loads(cp["snapshots"][idx]["archive"]); p=b["placement"]
        assert len(b["vertices"])==8 and len(b["faces"])==6 and len(b["edges"])==12
        axes=[v(p[k]) for k in ("x_axis","y_axis","normal")]
        assert axes==[(-1,0,0),(0,0,1),(0,1,0)]
        o=v(p["origin"]); local=[v(e["position"]) for e in b["vertices"]]
        points=[tuple(o[j]+sum(x[k]*axes[k][j] for k in range(3)) for j in range(3)) for x in local]
        rows[b["id"]]=tuple((min(q),max(q)) for q in zip(*points))
    l,rgt,h=(rows[k] for k in ("wall-side-first-level-00","wall-side-second-level-00","wall-above-opening-level-00"))
    assert l[0]==rgt[0]==h[0] and h[0][1]-h[0][0]==F(width/1000)
    assert l[1][1]==h[1][0]==F(1.7) and rgt[1][0]==h[1][1]==F(2.6)
    assert h[2]==(F(2.125),F(3)) and l[2]==rgt[2]==(F(0),F(3))
    for a,b in itertools.combinations(rows.values(),2):
        assert not all(min(x[1],y[1])>max(x[0],y[0]) for x,y in zip(a,b))
    # Interior probes. No face tessellation or tolerance is used for membership.
    def occupied(x,y,z):return [k for k,b in rows.items() if all(a<t<c for (a,c),t in zip(b,map(F,(x,y,z))))]
    assert not occupied(6.2,2.1,1.1)
    assert occupied(6.2,2.1,2.5)==["wall-above-opening-level-00"]
    assert (bool(occupied(6.09,2.1,2.5)))==(width>200)
    return r, (h[0][0]+h[0][1])/2, rows

with tempfile.TemporaryDirectory(prefix="tomoai-p24-") as tmp:
    p=pathlib.Path(tmp)
    seed=p/"150.json"
    invoke([host,"agent-execute-cad-wall-draft",*common,"--out",seed,"--confirm-isolated-cad-wall-draft"],raw)
    old_bytes=seed.read_bytes()
    def edit(old,pin,w,out):
        return [host,"agent-resize-isolated-cad-wall",*common,"--previous",old,"--previous-sha256",pin,
            "--to-mm",str(w),"--out",out,"--confirm-isolated-rebake"]
    p240=p/"240.json"
    first=edit(seed,sha(old_bytes),240,p240)
    invoke(first[:-1],raw,2)
    invoke(edit(seed,"0"*64,240,p240),raw,2)
    invoke(first,b" "+raw,2)
    invoke(edit(seed,sha(old_bytes),241,p240),raw,2)
    invoke(edit(seed,sha(old_bytes),150,p240),raw,2)
    assert not p240.exists()
    receipt=invoke(first,raw)
    initial,m0,rows0=actual(seed,150)
    observed,m1,rows1=actual(p240,240)
    assert observed==receipt and seed.read_bytes()==old_bytes
    assert receipt["nominal_thickness_deviation_from_source_mm"]==90
    assert receipt["previous_archive_sha256"]==sha(old_bytes)
    d=receipt["signed_raw_midpoint_delta"]
    assert F(int(d["numerator"]),int(d["denominator_per_metre"]))==m1-m0
    assert d=={"numerator":"-640","denominator_per_metre":"9223372036854775808"}
    bytes240=p240.read_bytes()
    invoke(first,raw,2)
    assert p240.read_bytes()==bytes240
    p200=p/"200.json"
    next_r=invoke(edit(p240,sha(bytes240),200,p200),raw)
    reread,m2,rows2=actual(p200,200)
    assert reread==next_r and p240.read_bytes()==bytes240
    assert next_r["previous_applied_thickness_mm"]==240 and next_r["previous_archive_sha256"]==sha(bytes240)
    for r in (receipt,reread):
        assert r["source_original_thickness_mm"]==150
        assert all(r[k] is False for k in ("associative_update_verified","same_document_uuid_claimed",
            "undo_history_shared","existing_project_written","project_write_authorized","fused_body"))
    bytes200=p200.read_bytes()
    returned=p/"150-returned.json"
    back=invoke(edit(p200,sha(bytes200),150,returned),raw)
    reread_back,m3,rows3=actual(returned,150)
    assert back==reread_back and p200.read_bytes()==bytes200
    original=json.loads(old_bytes); again=json.loads(returned.read_bytes())
    assert original["native_checkpoint_json"]==again["native_checkpoint_json"]
    assert original["editable_blueprint_json"]==again["editable_blueprint_json"]
    assert m3==m0 and rows3==rows0
    assert back["previous_applied_thickness_mm"]==200 and back["applied_thickness_mm"]==150
    assert rows0.keys()==rows1.keys()==rows2.keys()
    assert all(rows0[k][1:]==rows1[k][1:]==rows2[k][1:] for k in rows0)
    assert not any(f.name.startswith(".tomoai-cad-wall") for f in p.iterdir())
    assert sha(source.read_bytes())==sp
    print(json.dumps({"native_widths_mm":[150,240,200,150],"return_graph_and_checkpoint_byte_equal":True,"previous_raw_archives_immutable":True,
                      "nonzero_raw_midpoint_delta_disclosed":True,"native_chain_verified":True}))
