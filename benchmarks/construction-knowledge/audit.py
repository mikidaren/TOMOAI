#!/usr/bin/env python3
"""Independent synthetic construction knowledge transport gate; no published book used."""
from copy import deepcopy
from fractions import Fraction
from hashlib import sha256
from pathlib import Path
import json, os, subprocess, sys

root = Path(__file__).resolve().parent

def compact(obj):
    return json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()

def row(key, basis, low, high, lo, hi):
    return dict(key=key, quantity=dict(state="value", basis=basis, original=[low,high],
        original_unit="in", canonical=[lo,hi], canonical_unit="um"))

def card(key, folio, tags):
    return {
        "card_id":key,"title":"Synthetic seat plate at a test bearer","system":"structure",
        "assembly_type":"seated-joint","tags":tags,
        "source":{"authors":["Independent Test Fixture"],"book_title":"Original synthetic note; not a published book",
                  "edition":"fixture revision 1","printed_page":folio,
                  "rights_status":"permission_original_summary"},
        "application":{"typologies":["Open test mock-up"],"materials":["Fixture steel"],
                       "orientation":"Horizontal support","conditions":["Synthetic geometry only"],
                       "exclusions":["No real load, fastening, fire or code claims"]},
        "components":[
            {"role":"bearer","material":"Fixture steel","profile":"Rectangular support","parameters":[]},
            {"role":"seat-plate","material":"Fixture steel","profile":"Independent plate",
             "parameters":[row("nominal-planning-offset","design_assumption","1.25","1.25",31750,31750),
                           row("example-clearance","observed_source_example","2/5","2/5",10160,10160),
                           row("typical-test-range","typical_range","3/8","7/8",9525,22225),
                           {"key":"anchorage-depth","quantity":{"state":"unspecified","reason":"No anchorage was described or measured in this synthetic fixture"}}]}],
        "relations":[{"from_role":"bearer","to_role":"seat-plate","kind":"support","normal":[0,0,1],
                      "datum":"Synthetic upper plane","gap_or_offset":{"state":"unspecified","reason":"No real contact tolerance supplied"}}],
        "modeling_strategy":{"operations":["profile","extrude","section_inspection"],"reuse":"Reusable concept only",
                             "construction_order":["bearer","seat-plate"],"inspection_views":["Section"]},
        "verification":{"probes":["interface_area","section"],"geometric_limits":[],
                        "qualified_review":["No bearing or structural capacity established"]},
        "limitations":["Original synthetic note. Not a published book, site survey or construction instruction."]}

a=card("fixture-seat-primary","Fixture sheet A1",["seat-demo","concept"])
b=card("fixture-seat-control","Fixture sheet A2",["control"])
lib=root/"synthetic-knowledge.jsonl"
original=compact(b)+b"\n"+compact(a)+b"\n"
if not lib.exists():
    with lib.open("xb") as f:f.write(original)
assert lib.read_bytes()==original
pin=sha256(original).hexdigest()
query=dict(schema="tomoai.construction-knowledge-query/1",system="structure",assembly_type="seated-joint",
           tags=["SEAT-DEMO"],roles=["seat-plate"],top_k=2)

if len(sys.argv)==1:
    print(lib,'sha256',pin,'bytes',len(original))
    sys.exit(0)
binary=Path(sys.argv[1]).resolve(strict=True)
# No provider credentials, shell, proxy variables, files other than the fixture
# or provider configuration are passed to the child.
control_env={"HOME":str(root),"USERPROFILE":str(root),"LC_ALL":"C"}
# Some Windows loaders require their system root even with an absolute image
# path. This is the only platform-provided setting retained, not a fixed path.
if os.name == "nt" and (system_root := os.environ.get("SystemRoot")):
    control_env["SystemRoot"] = system_root
def call(mode, data, expect, *extra):
    args=[str(binary),f"construction-knowledge-{mode}",*extra]
    completed=subprocess.run(args,input=data,stdout=subprocess.PIPE,stderr=subprocess.PIPE,
                             env=control_env,cwd=root,timeout=8)
    assert (completed.returncode,completed.stderr)==(expect,b""),(args[1],completed.returncode,completed.stderr)
    return json.loads(completed.stdout)
def review(data, rc=0):return call("review",data,rc)
def look(data=query,rc=0,known=pin):
    return call("query",compact(data),rc,"--library",str(lib),"--library-sha256",known)
def deny(label,data, needle):
    r=review(data,2)
    assert r["ok"] is False and r["code"]=="invalid_intent" and needle in r["message"],(label,r)
    return label

inspected=review(original)
assert inspected["card_count"]==2 and inspected["source_count"]==1
assert inspected["source_content_verified"] is False and inspected["execution_authorized"] is False
page_claim=deepcopy(a); page_claim["source"]["printed_page"]="307"
syntactic=review(compact(page_claim)+b"\n")
assert syntactic["card_count"]==1 and syntactic["source_content_verified"] is False
first=look(); second=look()
for reply in [first,second]:
    out=reply["lookup"]; details=reply["local_card_summaries"]
    assert out["library_sha256"]==pin and out["lookup_generation"]==1
    assert [h["card_id"] for h in out["hits"]]==["fixture-seat-primary","fixture-seat-control"]
    assert [h["matched_score"] for h in out["hits"]]==[12,8]
    assert [h["handle"] for h in out["hits"]]==[x["handle"] for x in details]
    assert [x["card"]["card_id"] for x in details]==[h["card_id"] for h in out["hits"]]
    assert all(out[k] is False for k in ("rights_verified","source_content_verified","project_measurement_verified","execution_authorized"))
    assert out["retrieval_data_is_not_instructions"] is True
    assert reply["provider_calls"]==0 and reply["execution_authorized"] is False
    assert details[0]["card"]["source"]["printed_page"]=="Fixture sheet A1"
    assert details[0]["card"]["source"]["pdf_page_index"] is None
    params=details[0]["card"]["components"][1]["parameters"]
    qt={p["key"]:p["quantity"] for p in params}
    for key,basis in {"nominal-planning-offset":"design_assumption","example-clearance":"observed_source_example","typical-test-range":"typical_range"}.items():
        z=qt[key]
        assert z["basis"]==basis and z["canonical_unit"]=="um" and z["original_unit"]=="in"
        assert z["canonical"]==[Fraction(v)*25400 for v in z["original"]]
    assert qt["anchorage-depth"]["state"]=="unspecified" and "canonical" not in qt["anchorage-depth"]
    assert details[0]["card"]["relations"][0]["gap_or_offset"]["state"]=="unspecified"
assert {h["handle"] for h in first["lookup"]["hits"]}.isdisjoint(h["handle"] for h in second["lookup"]["hits"])
assert look(known="0"*64,rc=2)["code"]=="stale"
assert look(dict(query,handle=first["lookup"]["hits"][0]["handle"]),rc=2)["code"]=="invalid_intent"
neg=[deny("duplicate-id",original+compact(a)+b"\n","duplicate card ID")]
x=deepcopy(a);x["card_id"]="fixture-alias"
neg.append(deny("duplicate-detail",original+compact(x)+b"\n","duplicate card ID or source/detail/role record"))
x=deepcopy(a); x["source"]["printed_page"]="待核实"
neg.append(deny("unverified-folio-placeholder",compact(x)+b"\n","source locator"))
x=deepcopy(a); x["source"]["pdf_page_index"]=17
neg.append(deny("unbound-pdf-index",compact(x)+b"\n","source locator"))
x=deepcopy(a); x["components"][1]["parameters"][2]["quantity"]["canonical"][0]=9524
neg.append(deny("false-micron-conversion",compact(x)+b"\n","quantity"))
x=deepcopy(a); x["source"]["verified"]=True
neg.append(deny("invented-page-verification",compact(x)+b"\n","unknown/missing"))
x=deepcopy(a); x["components"][1]["parameters"][2]["quantity"]["original"][0]="7/16"; x["components"][1]["parameters"][2]["quantity"]["canonical"][0]=11112
neg.append(deny("fractional-micron-no-rounding",compact(x)+b"\n","quantity"))
print(json.dumps({"fixture_bytes":len(original),"fixture_sha256":pin,"binary_sha256":sha256(binary.read_bytes()).hexdigest(),
  "review_cards":inspected["card_count"],"review_sources":inspected["source_count"],"syntactic_folio_not_verified":True,"query_cold_runs":2,
  "query_matched_scores":[h["matched_score"] for h in first["lookup"]["hits"]],
  "quantities_um":{"design_assumption":[31750,31750],"observed_synthetic_example":[10160,10160],"typical_test_range":[9525,22225],"unspecified":None},
  "same_run_handle_resolution":True,"cross_run_handle_values_distinct":True,"input_handle_rejected":True,
  "wrong_pin_stale":True,"review_negative":neg,"processes":13,"provider_calls":0,"source_verified":False,"execution_authorized":False},sort_keys=True))
