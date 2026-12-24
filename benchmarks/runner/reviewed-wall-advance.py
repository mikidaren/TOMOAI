#!/usr/bin/env python3
"""Opt-in actual native review/successor witness. No model or source editing."""
import argparse, hashlib, json, pathlib, subprocess
P=pathlib.Path
def sha(b):return hashlib.sha256(b).hexdigest()
def read(p):return json.loads(p.read_bytes())
def enc(v):return json.dumps(v,sort_keys=True,separators=(",",":"),ensure_ascii=False).encode()
def graph(cp):
 return next(e["document"] for e in reversed(cp["edits"][:cp["cursor"]]) if e.get("document",{}).get("schema")=="tomo.document-graph/1")
def main():
 p=argparse.ArgumentParser()
 for n in ("tomoai","native","head","capture","out"):p.add_argument("--"+n,type=P,required=True)
 p.add_argument("--tomoai-sha256",required=True);p.add_argument("--native-sha256",required=True);p.add_argument("--prepare-only",action="store_true")
 a=p.parse_args()
 for f,pin in [(a.tomoai,a.tomoai_sha256),(a.native,a.native_sha256)]:assert f.resolve()==f and sha(f.read_bytes())==pin
 assert a.head.resolve()==a.head and a.capture.resolve()==a.capture and a.out.is_absolute() and a.out.parent.resolve()==a.out.parent and not a.out.exists()
 other=a.out.with_name(a.out.name+"-different");assert not other.exists()
 cp_file=a.head/"successor.checkpoint.json";old_bytes=cp_file.read_bytes();old=json.loads(old_bytes);assert old["revision"]==79 and old["cursor"]==len(old["edits"])==79
 request=read(a.head/"advance-request.json");assert request["thickness_mm"]==240
 request["stages"].append(dict(dir=str(a.head),plan_sha256=sha((a.head/"next-building-plan.json").read_bytes()),checkpoint_sha256=sha(old_bytes),receipt_sha256=sha((a.head/"result.json").read_bytes()),seed_report_sha256=sha((a.head/"selected-seeds/run-report.json").read_bytes()),revision=79))
 request["thickness_mm"]=220;raw=enc(request)
 comp=a.capture/"complete.json";pin=sha(comp.read_bytes());assert (a.capture/"checkpoint.json").read_bytes()==old_bytes and read(comp)["renderer_sha256"]==a.native_sha256
 dirs=[P(request["original"]["dir"])]+[P(s["dir"]) for s in request["stages"]]+[a.capture]
 def snapshot():return {str(f):sha(f.read_bytes()) for d in dirs for f in d.rglob("*") if f.is_file()}
 source=snapshot()
 def call(data,out,approval=None,allow=False,renderer_pin=None):
  args=[str(a.tomoai),"prepare-parametric-wall-advance-review" if approval is None else "confirm-parametric-wall-advance-review","--native-cli",str(a.native),"--native-sha256",a.native_sha256,"--capture",str(a.capture),"--capture-complete-sha256",pin,"--out",str(out)]
  if renderer_pin is not None:args+=["--renderer-sha256",renderer_pin]
  if approval is not None:args+=["--confirm-review-sha256",approval]
  if allow:args+=["--allow-isolated-draft"]
  r=subprocess.run(args,input=data,capture_output=True,timeout=180)
  assert not r.stderr,r.stderr
  return r.returncode,json.loads(r.stdout)
 rc,prep=call(raw,a.out);assert rc==0,prep
 assert prep["state"]=="isolated_parameter_review_only" and prep["native_invocations"]==0 and prep["execution_authorized"] is False
 review=prep["review"];approval=prep["review_sha256"]
 assert approval==sha(enc(review)) and review["advance_request_sha256"]==sha(raw) and review["head_checkpoint_sha256"]==sha(old_bytes)
 assert review["head_plan_sha256"]==sha((a.head/"next-building-plan.json").read_bytes()) and review["project_write_authorized"] is False and review["execution_authorized"] is False
 assert review["head_revision"]==79 and review["current_mm"]==240 and review["target_mm"]==220 and review["changes_count"]==10
 assert review["capture"]["capture_complete_sha256"]==pin and review["capture"]["capture_png_sha256"]==sha((a.capture/"preview.png").read_bytes())
 assert review["destination_abs"]==str(a.out) and review["preview_scope"]=="current_head_only_target_plan_not_rendered" and not a.out.exists()
 rc,explicit=call(raw,a.out,renderer_pin=a.native_sha256);assert rc==0 and explicit==prep,explicit
 rc,wrong=call(raw,a.out,renderer_pin="0"*64);assert rc==2 and wrong["message"]=="capture does not bind current isolated head",wrong
 assert not a.out.exists() and snapshot()==source
 rc,wrong_confirm=call(raw,a.out,approval,True,renderer_pin="0"*64);assert rc==2 and wrong_confirm["message"]=="capture does not bind current isolated head",wrong_confirm
 assert not a.out.exists() and snapshot()==source
 if a.prepare_only:
  print(json.dumps({"same_pin_legacy_explicit_match":True,"wrong_renderer_refusals":2,"native_invocations":0,"source_files_unchanged":len(source),"review_sha256":approval}));return
 changed=dict(request,thickness_mm=200)
 for data,out in [(enc(changed),a.out),(raw,other)]:
  rc,r=call(data,out,approval,True);assert rc==2 and r["message"]=="review digest differs",r;assert not out.exists()
 rc,r=call(raw,a.out,approval,False);assert rc==2 and not a.out.exists(),r
 assert snapshot()==source
 rc,r=call(raw,a.out,approval,True);assert rc==0,r
 for k,v in dict(source_revision=79,successor_revision=89,selected_native_seed_count=10,retained_seed_count=6,world_occurrences_checked=37,protected_voids_checked=8,native_edit_count=10,native_undo_steps=10).items():assert r[k]==v,(k,r[k])
 assert r["confirmed_review_sha256"]==approval and r["confirmed_review"]==review and r["single_undo"] is False and r["new_full_document_generated"] is False and r["project_write_authorized"] is False
 assert (a.out/"advance-request.json").read_bytes()==raw and (a.out/"source.checkpoint.json").read_bytes()==old_bytes
 final=a.out/"successor.checkpoint.json";new=read(final);assert new["revision"]==89 and new["cursor"]==89 and new["edits"][:79]==old["edits"] and r["successor_checkpoint_sha256"]==sha(final.read_bytes())
 for k in ("snapshots","allocated","allocated_topology","allocated_document"):assert new[k]==old[k],k
 g1=graph(old).copy();g2=graph(new).copy();o1={v["id"]:v for v in g1.pop("objects")};o2={v["id"]:v for v in g2.pop("objects")};assert g1==g2 and len(o1)==16 and o1.keys()==o2.keys()
 selected=set(review["selected_native_body_ids"]);seen=set();retained=0
 for i,o in o1.items():
  n=o2[i];bid=json.loads(o["geometry"]["entity"]["archive"])["id"]
  if bid in selected:
   assert o["geometry"]["entity"]["archive"]!=n["geometry"]["entity"]["archive"];o["geometry"]["entity"]["archive"]=n["geometry"]["entity"]["archive"];assert o==n;seen.add(bid)
  else:assert o==n;retained+=1
 assert seen==selected and retained==6
 output_snapshot={str(f):sha(f.read_bytes()) for f in a.out.rglob("*") if f.is_file()}
 rc,r=call(raw,a.out,approval,True);assert rc==2,r
 assert output_snapshot=={str(f):sha(f.read_bytes()) for f in a.out.rglob("*") if f.is_file()} and snapshot()==source
 print(json.dumps({"actual_native_revision":89,"changed_definitions":10,"retained_definitions":6,"occurrences":37,"protected_voids":8,"negative_refusals":6,"source_files_unchanged":len(source),"external_model_calls":0,"checkpoint_sha256":sha(final.read_bytes())}))
if __name__=="__main__":main()
