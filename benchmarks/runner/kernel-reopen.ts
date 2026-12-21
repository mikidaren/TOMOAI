/** TEST ONLY. Separate process cold-open carrier for the fixed public column
 * fixtures. No product persistence, live UI or durable request ledger. */
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {readFileSync} from "node:fs";
import {createRequire} from "node:module";
import {dirname,join,resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {pilotColumns} from "./pilot-verifier.ts";

const sha=(s:string|Uint8Array)=>createHash("sha256").update(s).digest("hex");
const PIN={js:"a7de47fbef95e2389e981973b949b7b8e71e0ec679f2c53810119e2f476f1f00",wasm:"4d49eca9fb2b50860a3a24361b80cf1562bbb0c2f00bf1a7d53ec1c474fee67c"};
const MAX=64*1024*1024;
type Trial="C1"|"C4";
type Size=1|1000;
type Pt={x:number,y:number,z:number};
type Lease={session:string;owner:string;generation:number;base_revision:number};
type Fixture={schema:"tomoai.cold-fixture/1";case:Trial;sceneSize:Size;sourcePid:number;oldDocument:string;before:string;after:string;lease?:Lease};
type Rpc=(x:string)=>string;
function load():Rpc{
  const req=createRequire(import.meta.url),p=process.env.TOMOAI_KERNEL_WASM_JS;
  assert.ok(p,"pinned public product fixture required");
  const js=req.resolve(resolve(p));assert.equal(sha(readFileSync(js)),PIN.js);assert.equal(sha(readFileSync(join(dirname(js),"tomo_kernel_wasm_bg.wasm"))),PIN.wasm);
  assert.equal(req.cache[js],undefined);const rpc=req(js).session_command_v2;assert.equal(typeof rpc,"function");return rpc;
}
function session(rpc:Rpc,documentId:string){
  let revision=0;
  const wire=(op:string,args:Record<string,unknown>={})=>JSON.parse(rpc(JSON.stringify({protocolVersion:2,documentId,op,...args})));
  const call=(op:string,args:Record<string,unknown>={})=>{const v=wire(op,args);assert.equal(v.ok,true,"expected kernel success");assert.equal(v.documentId,documentId);assert.ok(Number.isSafeInteger(v.revision));revision=v.revision;assert.equal(v.result.op,op);return v.result;};
  const execute=(command:Record<string,unknown>)=>{const base=revision,r=call("execute",{expectedRevision:base,command}).reply;assert.equal(r.base_revision,base);assert.equal(r.revision,revision);return r.output;};
  const saved=()=>call("checkpoint",{expectedRevision:revision}).archive as string;
  return {wire,call,execute,saved,rev:()=>revision,close:()=>call("close",{expectedRevision:revision})};
}
const vec=(p:readonly number[]):Pt=>({x:p[0]/1000,y:p[1]/1000,z:p[2]/1000});
const pose=(p:readonly number[])=>({origin:vec(p),x_axis:{x:1,y:0,z:0},y_axis:{x:0,y:1,z:0},normal:{x:0,y:0,z:1}});
function index(archive:string){
  const a=JSON.parse(archive);assert.equal(a.schema,"tomo.session-history/1");
  assert.ok(Number.isSafeInteger(a.revision)&&Number.isSafeInteger(a.cursor)&&a.cursor>=0&&a.cursor<=a.edits.length);
  const entities=new Map<string,string>();for(const i of a.current){
    assert.ok(Number.isSafeInteger(i)&&i>=0&&i<a.snapshots.length);const r=a.snapshots[i];assert.equal(r.kind,"body");
    const b=JSON.parse(r.archive);assert.equal(b.schema,"tomo.brep/2");assert.ok(!entities.has(b.id));
    assert.equal(b.vertices.length,8);assert.equal(b.edges.length,12);assert.equal(b.faces.length,6);assert.equal(b.shells.length,1);assert.equal(b.shells[0].kind,"outer");
    entities.set(b.id,r.archive);
  }
  return {entities,revision:a.revision,cursor:a.cursor,redo:a.edits.length-a.cursor};
}
/** Independent pre-admission: only fixed authored column fixtures. Raw input
 * is checked before use, not a general file opener or arbitrary CAD service. */
function verifyFixture(f:Fixture){
  assert.equal(f.schema,"tomoai.cold-fixture/1");assert.ok(f.case==="C1"||f.case==="C4");assert.ok(f.sceneSize===1||f.sceneSize===1000);
  assert.ok(Number.isSafeInteger(f.sourcePid)&&f.sourcePid>0);assert.match(f.oldDocument,/^(?:cold-source-C[14]-(?:1|1000)|tomoai-kernel-stdio-(?:1|1000))$/);
  const before=index(f.before),after=index(f.after);
  assert.equal(before.entities.size,f.sceneSize);assert.equal(before.revision,f.sceneSize);assert.equal(before.cursor,f.sceneSize);assert.equal(before.redo,0);
  assert.equal(after.cursor,before.cursor+1);assert.equal(after.revision,before.revision+1);assert.equal(after.redo,0);
  for(const b of pilotColumns(f.sceneSize===1000)){
    const raw=before.entities.get(b.id);assert.ok(raw);const actual=JSON.parse(raw);assert.deepEqual(actual.placement,pose(b.min));
    const p=actual.vertices.map((v:any)=>v.position);
    assert.equal(new Set(p.map((v:Pt)=>JSON.stringify(v))).size,8);
    for(const [k,max] of [["x",.5],["y",.5],["z",3.6]] as const){
      assert.ok(p.every((v:Pt)=>v[k]===0||v[k]===max));assert.equal(Math.min(...p.map((v:Pt)=>v[k])),0);assert.equal(Math.max(...p.map((v:Pt)=>v[k])),max);
    }
    if(f.case==="C4"&&b.id==="C0"){
      actual.placement.origin.x=.6;assert.deepEqual(JSON.parse(after.entities.get(b.id)!),actual);
    }else assert.equal(after.entities.get(b.id),raw);
  }
  if(f.case==="C1"){
    assert.equal(after.entities.size,before.entities.size+7);
    const src=JSON.parse(before.entities.get("C0")!),offsets:number[]=[];
    for(const [id,raw] of after.entities)if(!before.entities.has(id)){
      assert.match(id,/^(?:pilot-1-[1-7]|cold-copy-[1-7])$/);const body=JSON.parse(raw);
      const x=body.placement.origin.x;offsets.push(x);assert.deepEqual(body.placement,pose([1000*x,0,0]));
      // Copy topology identifiers may be freshly allocated; exact geometry
      // follows the independent bounds and local vertex/master-curve values.
      const sorted=(v:unknown[])=>v.map(x=>JSON.stringify(x)).sort();
      assert.deepEqual(sorted(body.vertices.map((v:any)=>v.position)),sorted(src.vertices.map((v:any)=>v.position)));
      assert.deepEqual(sorted(body.edges.map((e:any)=>e.curve)),sorted(src.edges.map((e:any)=>e.curve)));
    }
    assert.deepEqual(offsets.sort((a,b)=>a-b),[8,16,24,32,40,48,56]);
  }else assert.equal(after.entities.size,before.entities.size);
  if(f.lease){assert.equal(f.lease.session,f.oldDocument);assert.equal(f.lease.base_revision,before.revision);assert.ok(Number.isSafeInteger(f.lease.generation));assert.equal(f.lease.owner,"tomoai-pilot");}
  return {before,after};
}
function generate(rpc:Rpc,c:Trial,size:Size):Fixture{
  const oldDocument=`cold-source-${c}-${size}`,s=session(rpc,oldDocument);s.call("open");
  try{
    for(const b of pilotColumns(size===1000)){const v=vec(b.size);s.execute({type:"box",id:b.id,placement:pose(b.min),width:v.x,depth:v.y,height:v.z});}
    const before=s.saved(),ids=Array.from({length:7},(_,i)=>"cold-copy-"+(i+1));
    const edit=c==="C1"?{type:"array_linear",body:"C0",new_bodies:ids,world_step:{x:8,y:0,z:0}}:{type:"move",body:"C0",world_displacement:{x:.6,y:0,z:0}};
    const p=s.execute({type:"preview",owner:"tomoai-pilot",base_revision:s.rev(),edit});assert.equal(p.kind,"preview");
    assert.equal(s.saved(),before);const committed=s.execute({type:"commit_preview",lease:p.lease});assert.equal(committed.kind,"edited");
    assert.deepEqual(committed.change.upserted,c==="C1"?ids:["C0"]);assert.deepEqual(committed.change.removed,[]);
    const f:Fixture={schema:"tomoai.cold-fixture/1",case:c,sceneSize:size,sourcePid:process.pid,oldDocument,before,after:s.saved(),lease:p.lease};verifyFixture(f);return f;
  }finally{s.close();}
}
function reopen(rpc:Rpc,f:Fixture){
  assert.notEqual(f.sourcePid,process.pid,"cold reopen must be a separate process");
  const {before,after}=verifyFixture(f),doc=`cold-open-${f.case}-${f.sceneSize}-${process.pid}`,s=session(rpc,doc);
  assert.notEqual(doc,f.oldDocument);
  const old=session(rpc,f.oldDocument).wire("checkpoint",{expectedRevision:after.revision});
  assert.equal(old.ok,false);assert.equal(old.error.code,"documentNotOpen");
  s.call("stage_open",{archive:f.after});
  try{
    assert.equal(s.rev(),after.revision);assert.equal(s.saved(),f.after);
    let staleLeaseCode:string|null=null;
    if(f.lease){
      const stale=s.wire("execute",{expectedRevision:s.rev(),command:{type:"commit_preview",lease:f.lease}});
      assert.equal(stale.ok,false);assert.equal(stale.documentId,doc);assert.equal(stale.revision,s.rev());staleLeaseCode=stale.error.code;
      assert.equal(s.saved(),f.after);
    }
    assert.equal(s.execute({type:"undo"}).kind,"edited");const undone=index(s.saved());assert.deepEqual(undone.entities,before.entities);assert.equal(undone.cursor,before.cursor);assert.equal(undone.redo,1);assert.equal(undone.revision,after.revision+1);
    assert.equal(s.execute({type:"redo"}).kind,"edited");const redone=index(s.saved());assert.deepEqual(redone.entities,after.entities);assert.equal(redone.cursor,after.cursor);assert.equal(redone.redo,0);assert.equal(redone.revision,after.revision+2);
    return {scope:"actual fresh-process pinned product WASM checkpoint reopen; independent fixture only",case:f.case,sceneSize:f.sceneSize,sourcePid:f.sourcePid,reopenPid:process.pid,pin:PIN,
      beforeSha256:sha(f.before),committedSha256:sha(f.after),checkpointBytes:Buffer.byteLength(f.after),coldCheckpointByteExact:true,bodyCounts:[before.entities.size,after.entities.size,undone.entities.size,redone.entities.size],
      historyCursor:[before.cursor,after.cursor,undone.cursor,redone.cursor],revisions:[before.revision,after.revision,undone.revision,redone.revision],oldDocumentCode:old.error.code,staleLeaseCode,protectedBodies:f.sceneSize-(f.case==="C4"?1:0),durableRequestLedger:null,liveUi:null};
  }finally{s.close();}
}
async function stdin():Promise<string>{
  const chunks:Buffer[]=[];let n=0;for await(const c of process.stdin){const b=Buffer.from(c);n+=b.length;assert.ok(n<=MAX,"fixture too large");chunks.push(b);}
  return new TextDecoder("utf-8",{fatal:true}).decode(Buffer.concat(chunks));
}
async function main(){
  const a=process.argv.slice(2);
  let output:unknown;
  if(a.length===3&&a[0]==="generate"&&(a[1]==="C1"||a[1]==="C4")&&["1","1000"].includes(a[2]))output=generate(load(),a[1],Number(a[2]) as Size);
  else if(a.length===1&&a[0]==="reopen")output=reopen(load(),JSON.parse(await stdin()) as Fixture);
  else throw Error("fixed cold fixture operation required");
  const text=JSON.stringify(output)+"\n";assert.ok(Buffer.byteLength(text)<=MAX);process.stdout.write(text);
}
if(process.argv[1]&&resolve(process.argv[1])===fileURLToPath(import.meta.url))main().catch(()=>{console.error("cold fixture verification refused");process.exitCode=1;});
