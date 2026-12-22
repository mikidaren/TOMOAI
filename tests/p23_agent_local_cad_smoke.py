"""Actual local Agent intake + isolated native/host execution; no model or network.
Usage: python3 tests/p23_agent_local_cad_smoke.py TOMOAI TOMO3D D102_DXF PRIOR_REVIEW_BUNDLE
"""
import hashlib
import itertools
import json
import pathlib
import subprocess
import sys
import tempfile
from fractions import Fraction as F

host, native, dxf, bundle = [pathlib.Path(p).resolve(strict=True) for p in sys.argv[1:5]]
assert len(sys.argv) == 5
def digest(b):
    return hashlib.sha256(b).hexdigest()
def hash_file(p):
    return digest(p.read_bytes())
def outcome(a, r):
    p = subprocess.run(list(map(str, a)), input=r, capture_output=True, env={})
    return p.returncode, json.loads(p.stdout)
def v(o):
    return tuple(F(o[k]) for k in "xyz")

sp, np = hash_file(dxf), hash_file(native)
assert sp == "ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815"
spec = {"schema":"tomoai.cad-wall-draft/1",
    "pick":{"bundle_sha256":hash_file(bundle),"bands":[[[68,0],[68,2]],[[70,0],[70,2]]],
            "jambs":[[72,0],[73,0]],"door_arc":[284,0]},
    "dimensions":{k:{"mm":z,"basis":"explicit_concept_assumption"}
        for k,z in (("base",0),("wall_height",3000),("opening_head_above_base",2125))},
    "thickness_range_mm":[100,400]}
prompt = "我给你一份CAD，帮我把这套CAD建模建出来。"
def payload(wall, goal=prompt):
    return json.dumps({"schema":"tomoai.local-cad-operator/1","prompt":goal,
                       "wall_request":wall},separators=(",",":"),ensure_ascii=False).encode()
request = payload(spec)
request_digest = digest(json.dumps(spec,separators=(",",":"),sort_keys=True).encode())

with tempfile.TemporaryDirectory(prefix="tomoai-p22-") as tmp:
    root = pathlib.Path(tmp)
    dest = root/"portal.json"
    args = [host,"agent-plan-local-cad","--native-cli",native,"--native-sha256",np,
            "--source",dxf,"--source-sha256",sp,"--out",dest]
    approved = args + ["--confirm-isolated-cad-wall-draft"]
    assert outcome(args,request)[0] == 2 and not list(root.iterdir())
    forged = dict(spec, candidate_plan_sha256="0"*64)
    assert outcome(approved,payload(forged))[0] == 2 and not list(root.iterdir())
    assert outcome(approved,payload(spec,"请设计一个小阅览室。"))[0] == 2 and not list(root.iterdir())
    assert outcome(approved,payload(spec,"我给你一份CAD，帮我把这套CAD建模建出来。只做诊断。"))[0] == 2 and not list(root.iterdir())
    dest.write_bytes(b"sentinel")
    assert outcome(approved,request)[0] == 2 and dest.read_bytes() == b"sentinel"
    dest.unlink()
    code, receipt = outcome(approved,request)
    assert code == 0, (code,receipt)
    assert receipt["schema"] == "tomoai.agent-local-cad-run/1"
    assert all(receipt[k] == 0 for k in ("provider_attempts","provider_payload_count","model_calls","network_calls"))
    assert receipt["mcp_journal"]["mcp_tool_attempts"] == 1
    assert receipt["mcp_journal"]["provider_attempts"] == 0
    out = receipt["outcome"]
    assert out["state"] == "local_cad_draft"
    assert out["original_prompt_sha256"] == digest(prompt.encode())
    assert out["operator_wall_request_canonical_sha256"] == request_digest
    assert not out["original_goal_completed"] and not out["whole_cad_reconstructed"]
    assert not out["actual_interactive_confirmation_verified"]
    assert str(dxf) not in json.dumps(receipt) and str(dest) not in json.dumps(receipt)
    receipt = out["receipt"]
    expected = "cold_exact_three_piece_verified"
    assert receipt["state"] == expected and list(root.iterdir()) == [dest]
    output = dest.read_bytes()
    a = json.loads(output)
    assert a["receipt"] == receipt
    assert receipt["source_binding"]["source_sha256"] == sp
    assert receipt["source_binding"]["native_cli_sha256"] == np
    assert receipt["source_binding"]["bundle_sha256"] == hash_file(bundle)
    assert receipt["source_binding"]["vertical_inputs"] == spec["dimensions"]
    assert receipt["host_request_bytes_sha256"] == request_digest
    assert digest(a["native_checkpoint_json"].encode()) == receipt["native_checkpoint_sha256"]
    assert digest(a["editable_blueprint_json"].encode()) == receipt["editable_blueprint_sha256"]
    assert all(receipt[k] is False for k in ("existing_project_written","project_write_authorized",
        "structural_safety_assessed","survey_verified","fused_body","associative_update_verified"))
    cp = json.loads(a["native_checkpoint_json"])
    assert cp["revision"] == cp["cursor"] == 1 and len(cp["current"]) == 3
    r = {}
    for idx in cp["current"]:
        b = json.loads(cp["snapshots"][idx]["archive"])
        assert len(b["shells"]) == 1 and b["shells"][0]["kind"] == "outer"
        assert len(b["edges"]) == 12 and len(b["faces"]) == 6
        p = b["placement"]
        axes = [v(p[k]) for k in ("x_axis", "y_axis", "normal")]
        assert axes == [(-1,0,0),(0,0,1),(0,1,0)]
        o = v(p["origin"])
        vertices = [v(e["position"]) for e in b["vertices"]]
        w = [tuple(o[j]+sum(x[i]*axes[i][j] for i in range(3)) for j in range(3)) for x in vertices]
        z = tuple((min(t),max(t)) for t in zip(*w))
        assert len(w)==8 and set(w)==set(itertools.product(*z))
        r[b["id"]] = z
    left = r["wall-side-first-level-00"]
    right = r["wall-side-second-level-00"]
    head = r["wall-above-opening-level-00"]
    assert left[0] == right[0] == head[0]  # shared exact raw thickness planes, not a raw DXF survey claim
    assert left[1][1] == head[1][0] == F(1.7) and right[1][0] == head[1][1] == F(2.6)
    assert left[2] == right[2] == (F(0),F(3)) and head[2] == (F(2.125),F(3))
    for u,w in itertools.combinations(r.values(),2):
        assert not all(min(a[1],b[1]) > max(a[0],b[0]) for a,b in zip(u,w))
    def occupied(x,y,z):
        return [k for k,b in r.items() if all(a<t<c for (a,c),t in zip(b,map(F,(x,y,z))))]
    for x in (6.126,6.2,6.274):
        assert not occupied(x,2.1,1.125)
        assert occupied(x,2.1,2.5) == ["wall-above-opening-level-00"]
        assert occupied(x,.8,1.) == ["wall-side-first-level-00"]
        assert occupied(x,3.4,1.) == ["wall-side-second-level-00"]
    assert outcome(approved,request)[0] == 2 and output == dest.read_bytes()
    print(json.dumps({"archive_sha256":digest(output),"three_cold_bodies":True,"aperture_probes":True}))
    assert hash_file(dxf) == sp
