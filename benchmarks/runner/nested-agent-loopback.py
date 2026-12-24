#!/usr/bin/env python3
"""Two actual HTTP/SSE rounds through the product's full offer catalog.
The responder is a synthetic local test fixture, NOT an external model or an
answer for any named building. Source boundaries and outputs are pinned.
"""
import argparse,hashlib,json,os,pathlib,subprocess,threading,time
from http.server import BaseHTTPRequestHandler,HTTPServer
P=pathlib.Path
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def part(k,role,mat,o,s):
 return {"key":k,"role":role,"material":mat,"rect":{"origin_mm":o,"size_mm":s},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Unmeasured generic test unit"}
def prototype(k,w,mat):
 return {"key":k,"extent_mm":[w,1600,3000],"parts":[part("slab","floor","stone",[0,0,0],[w,1600,200]),part("back","wall",mat,[0,1500,200],[w,100,2800])],"protected_voids":[{"origin_mm":[100,100,200],"size_mm":[w-200,1400,2800]}]}
def recipe():
 return {"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"nested-control","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[190,180,160]},{"key":"blue","rgb":[70,90,180]}],"prototypes":[prototype("a",2000,"stone"),prototype("b",3000,"blue")],"instances":[],"instance_patterns":[{"key_prefix":"a","prototype":"a","group_key":"zone-","group_mode":"indexed","origin_mm":[0,0,0],"axis":0,"count":2,"pitch_mm":5000},{"key_prefix":"b","prototype":"b","group_key":"zone-","group_mode":"indexed","origin_mm":[2000,0,0],"axis":0,"count":2,"pitch_mm":5000}],"module_repeat":{"key":"pair","root_key_prefix":"pair-","slot_patterns":["a","b"]}}
def main():
 p=argparse.ArgumentParser()
 for key in ("tomoai","curl","native","out"):p.add_argument("--"+key,type=P,required=True)
 for key in ("tomoai-sha256","curl-sha256","native-sha256"):p.add_argument("--"+key,required=True)
 a=p.parse_args()
 for path,pin in [(a.tomoai,a.tomoai_sha256),(a.curl,a.curl_sha256),(a.native,a.native_sha256)]:
  assert path.is_absolute() and path.is_file() and sha(path)==pin
 assert a.out.is_absolute() and not a.out.exists()
 a.out.mkdir(mode=0o700)
 prompt="请做一个可编辑的概念模型。设计可重复使用的开放式建筑单元组合，分组且保留空间。"
 frames=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*_):pass
  def do_POST(self):
   assert self.path=="/v1/chat/completions" and self.headers.get("Authorization") is None
   n=int(self.headers["Content-Length"]);assert 0<n<=131072
   q=json.loads(self.rfile.read(n));assert q["model"]=="fixture" and q["stream"] is True
   frame=json.loads(q["messages"][1]["content"]);assert frame["original"]==prompt
   turn=len(frames);frames.append(frame)
   if turn==0:
    offer=next(o for o in frame["offers"] if o["tool"]=="component_layout")
    sub=offer["inputSchema"]["properties"]["module_repeat"]
    assert sub["type"]=="object" and set(sub["required"])=={"key","root_key_prefix","slot_patterns"}
    d={"type":"call","tool":"component_layout","arguments":recipe()}
   else:
    assert turn==1
    obs=frame["observations"][-1]
    assert obs["observation"]["nested_module"]["state"]=="nested_module_prepared"
    assert obs["observation"]["nested_module"]["root_count"]==2
    assert obs["observation"]["nested_module"]["actual_geometry_generated"] is False
    d={"type":"finish","receipt_id":obs["receipt_id"]}
   chunk={"object":"chat.completion.chunk","id":"local-fixture","model":"fixture","choices":[{"index":0,"delta":{"role":"assistant","content":json.dumps(d,separators=(",",":"))},"finish_reason":"stop"}]}
   usage={"object":"chat.completion.chunk","id":"local-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":20,"completion_tokens":10,"total_tokens":30}}
   data=("data: "+json.dumps(chunk)+"\n\ndata: "+json.dumps(usage)+"\n\ndata: [DONE]\n\n").encode()
   self.send_response(200);self.send_header("Content-Type","text/event-stream");self.send_header("Content-Length",str(len(data)));self.send_header("Connection","close");self.end_headers();self.wfile.write(data)
 server=HTTPServer(("127.0.0.1",0),Handler)
 t=threading.Thread(target=server.serve_forever,daemon=True);t.start()
 env=dict(os.environ)
 for key in ("OPENCODE_API_KEY","TOMOAI_OPENCODE_API_KEY","OPENAI_API_KEY","TOMOAI_OPENAI_API_KEY","GEMINI_API_KEY","DEEPSEEK_API_KEY","OPENROUTER_API_KEY"):env.pop(key,None)
 begin=time.monotonic()
 try:
  r=subprocess.run([str(a.tomoai),"agent-compatible-build","--provider","local","--model","fixture","--curl",str(a.curl),"--curl-sha256",a.curl_sha256,"--local-port",str(server.server_port),"--allow-public-text","--native-cli",str(a.native),"--native-sha256",a.native_sha256,"--out",str(a.out/"draft"),"--allow-isolated-draft"],input=prompt.encode(),capture_output=True,env=env,timeout=240)
 finally:server.shutdown();server.server_close();t.join()
 (a.out/"result.json").write_bytes(r.stdout);(a.out/"stderr.txt").write_bytes(r.stderr)
 for i,f in enumerate(frames): (a.out/f"frame-{i}.json").write_text(json.dumps(f,separators=(",",":"),ensure_ascii=False),encoding="utf8")
 assert r.returncode==0 and not r.stderr,r.stdout
 v=json.loads(r.stdout);assert len(frames)==2 and v["actual_remote_model_calls"]==0 and v["transport_scope"]=="configured_loopback_service"
 assert v["provider_boundary_attempts"]==2 and len(v["provider_http_receipts"])==2 and v["provider_streams_complete"] is True and v["total_reported_tokens"]==60
 assert v["outcome"]["state"]=="prepared_draft" and v["actual_geometry_generated"] is True
 d=v["native_draft"]["native_document"];assert d["native_occurrence_query_verified"] is True and d["expanded_leaf_count"]==8 and d["native_root_instance_count"]==2 and d["native_nested_slot_count"]==2
 cp=a.out/"draft/document/master.checkpoint.json";assert sha(cp)==d["native_checkpoint_sha256"]
 summary={"synthetic_local_inference":True,"actual_remote_model_calls":0,"http_receipts":2,"fixture_reported_tokens":60,"actual_native_leaf_count":8,"native_root_instances":2,"native_query_receipt_count":2,"checkpoint_sha256":sha(cp),"elapsed_ms":round((time.monotonic()-begin)*1000)}
 (a.out/"summary.json").write_text(json.dumps(summary,indent=2),encoding="utf8");print(json.dumps(summary))
if __name__=="__main__":main()
