import test from "node:test";
import assert from "node:assert/strict";
import {HostLifecycle,sameSnapshot} from "../../src/host/index.ts";
import type {HostPort,Draft,InspectionTarget,Inspection,Confirmation,RequestRef,CommitStatus,CommitReceipt,HostConfirmationEvent,VerifyInspection} from "../../src/host/index.ts";
import type {ArrayIntent,Snapshot,Capability,Result,ErrorCode} from "../../src/contracts/types.ts";

const good=<T>(value:T):Result<T>=>({ok:true,value});
const bad=(code:ErrorCode,message:string):Result<never>=>({ok:false,code,message});
const intent=(step=8000):ArrayIntent=>({schema:"tomoai.intent/1",operation:"array_linear",source:"single_selected_body",frame:"world",step_mm:[step,0,0],total_including_source:8});

/** Test-only simulated scene and status store, never a CAD backend. */
class SimulatedHost implements HostPort {
  cap:Capability={protocolMajor:1,hostVersion:"simulated/1",operations:["array_linear"],maxNew:256,preview:true,undo:true,writeAuthorized:true};
  snap:Snapshot={session:"s",document:"d",revision:0,selectionVersion:0,planeVersion:0,selectionCount:1,selectionEditable:true,selectionExact:true};
  scene=new Map([["source",0],["protected",9000]]);
  history=0; commitCalls=0; statusCalls=0; previews=0; cancelCalls=0;
  selected="source";
  loseReply=false; unavailable=false; corruptDraft=false; corruptCommitted=false;
  drafts=new Map<string,{draft:Draft;source:string;before:Map<string,number>;after:Map<string,number>}>();
  requests=new Map<string,CommitStatus>();
  async capabilities(){return {...this.cap};}
  async snapshot(){return {...this.snap};}
  async preview(i:ArrayIntent,binding:Snapshot):Promise<Result<Draft>> {
    const draft={id:"draft"+(++this.previews),binding,intent:i};
    const before=new Map(this.scene),after=new Map(before);
    for(let j=1;j<i.total_including_source;j++)after.set(draft.id+"-"+j,before.get(this.selected)!+i.step_mm[0]*j);
    if(this.corruptDraft)after.delete(draft.id+"-7");
    this.drafts.set(draft.id,{draft,source:this.selected,before,after});return good(draft);
  }
  async inspect(t:InspectionTarget):Promise<Result<Inspection>> {
    if(t.kind==="draft"){
      const d=this.drafts.get(t.draft.id);if(!d)return bad("stale","draft missing");
      return good({session:this.snap.session,document:this.snap.document,revision:d.draft.binding.revision,draftId:d.draft.id,
        facts:{before:[...d.before],after:[...d.after],source:d.source}});
    }
    const d=[...this.drafts.values()].find(d=>t.receipt.requestId==="request-"+d.draft.id)!;
    const after=new Map(this.scene);if(this.corruptCommitted)after.delete(t.receipt.created[0]);
    return good({session:t.receipt.session,document:t.receipt.document,revision:t.receipt.revision,
      facts:{before:[...d.before],after:[...after],source:d.source}});
  }
  async cancel(d:Draft){this.cancelCalls++;this.drafts.delete(d.id);return good(undefined);}
  async authorize(d:Draft,event:HostConfirmationEvent):Promise<Result<Confirmation>> {
    if(event.token!=="ui:"+d.id)return bad("write_not_authorized","not a trusted UI confirmation");
    if(!sameSnapshot(this.snap,d.binding))return bad("stale","changed before authorization");
    return good({requestId:"request-"+d.id,draftId:d.id});
  }
  async commit(d:Draft,a:Confirmation):Promise<CommitStatus>{
    this.commitCalls++;const prior=this.requests.get(a.requestId);if(prior)return prior;
    const draft=this.drafts.get(d.id);
    if(!draft||a.draftId!==d.id||!sameSnapshot(this.snap,d.binding))return {kind:"rejected",code:"stale",message:"atomic binding mismatch"};
    const created=[...draft.after.keys()].filter(k=>!draft.before.has(k));
    this.scene=new Map(draft.after);this.history++;this.snap={...this.snap,revision:this.snap.revision+1};
    const receipt:CommitReceipt={requestId:a.requestId,session:d.binding.session,document:d.binding.document,
      baseRevision:d.binding.revision,revision:this.snap.revision,historyId:"h"+this.history,created,updated:[],removed:[]};
    const s:CommitStatus={kind:"committed",receipt};this.requests.set(a.requestId,s);
    if(this.loseReply)throw Error("lost response");
    return s;
  }
  async status(r:RequestRef):Promise<CommitStatus>{
    this.statusCalls++;return this.unavailable?{kind:"unknown"}:this.requests.get(r.requestId)??{kind:"unknown"};
  }
  userMove(){this.scene.set("source",100);this.history++;this.snap={...this.snap,revision:this.snap.revision+1};}
  selectOther(){this.selected="protected";this.snap={...this.snap,selectionVersion:this.snap.selectionVersion+1};}
}
const verify:VerifyInspection=(read,ctx)=>{
  const facts=read.facts as {before:[string,number][];after:[string,number][];source:string};
  const before=new Map(facts.before),after=new Map(facts.after);
  if([...before].some(([k,v])=>after.get(k)!==v))return bad("unknown","protected source changed");
  const fresh=[...after].filter(([k])=>!before.has(k)).map(([,v])=>v).sort((a,b)=>a-b);
  const expected=Array.from({length:ctx.intent.total_including_source-1},(_,j)=>before.get(facts.source)!+(j+1)*ctx.intent.step_mm[0]).sort((a,b)=>a-b);
  if(fresh.length!==expected.length||fresh.some((x,j)=>x!==expected[j]))return bad("unknown","independent simulated readback mismatch");
  return good(undefined);
};
async function ready(h:SimulatedHost,c:HostLifecycle,i=intent()){
  const r=await c.preview(i);assert.equal(r.ok,true);assert.equal(c.state.kind,"awaiting_confirmation");
  if(c.state.kind!=="awaiting_confirmation")throw Error("preview unavailable");
  return {token:"ui:"+c.state.draft.id};
}

test("N3 simulated cancel: no scene or history write",async()=>{
  const h=new SimulatedHost(),c=new HostLifecycle(h,verify);
  const e=await ready(h,c);await c.cancel();assert.equal(c.state.kind,"cancelled");
  assert.equal((await c.confirm(e)).ok,false);assert.equal(h.history,0);assert.equal(h.scene.size,2);
  await c.cancel();assert.equal(h.commitCalls,0);
});
test("N4 and N5 preserve external revision or selection change",async()=>{
  for(const change of [(h:SimulatedHost)=>h.userMove(),(h:SimulatedHost)=>h.selectOther()]){
    const h=new SimulatedHost(),c=new HostLifecycle(h,verify);const a=await ready(h,c);
    change(h);const before=[...h.scene],history=h.history;
    const r=await c.confirm(a);assert.equal(r.ok,false);if(!r.ok)assert.equal(r.code,"stale");
    assert.deepEqual([...h.scene],before);assert.equal(h.history,history);assert.equal(h.commitCalls,0);
  }
});
test("C5 duplicate confirmation and lost response resolve one original request",async()=>{
  const h=new SimulatedHost(),c=new HostLifecycle(h,verify);const e=await ready(h,c);h.loseReply=true;
  const a=c.confirm(e),b=c.confirm(e);assert.equal(a,b);
  const r=await a;assert.equal(r.ok,true);assert.equal(c.state.kind,"committed");
  if(c.state.kind==="committed")assert.equal(c.state.verified,true);
  await c.confirm(e);assert.equal(h.commitCalls,1);assert.equal(h.statusCalls,1);assert.equal(h.history,1);assert.equal(h.scene.size,9);
});
test("unknown status freezes replay and recovery queries original request only",async()=>{
  const h=new SimulatedHost(),c=new HostLifecycle(h,verify);const e=await ready(h,c);
  h.loseReply=true;h.unavailable=true;assert.equal((await c.confirm(e)).ok,false);assert.equal(c.state.kind,"unknown");
  assert.equal((await c.preview(intent(6000))).ok,false);assert.equal((await c.confirm(e)).ok,false);
  assert.equal((await c.cancel()).ok,false);assert.equal((await c.recover()).ok,false);
  assert.equal(h.commitCalls,1);h.unavailable=false;assert.equal((await c.recover()).ok,true);
  assert.equal(c.state.kind,"committed");assert.equal(h.commitCalls,1);assert.equal(h.history,1);assert.equal(h.statusCalls,3);
});
test("parameter change releases old draft; permission and host version guards",async()=>{
  const h=new SimulatedHost(),c=new HostLifecycle(h,verify);const old=await ready(h,c),next=await ready(h,c,intent(6000));
  assert.notEqual(old.token,next.token);assert.equal(h.cancelCalls,1);
  const a=await c.confirm(old);assert.equal(a.ok,false);assert.equal(h.commitCalls,0);
  for(const cap of [{...h.cap,writeAuthorized:false},{...h.cap,protocolMajor:2},{...h.cap,maxNew:1}]){
    h.cap=cap;assert.equal((await c.preview(intent())).ok,false);
  }
  assert.equal(h.history,0);
});
test("independent draft rejection prevents write; postcommit failure is written/unverified",async()=>{
  const h=new SimulatedHost(),c=new HostLifecycle(h,verify);h.corruptDraft=true;
  assert.equal((await c.preview(intent())).ok,false);assert.equal(h.commitCalls,0);assert.equal(h.history,0);
  h.corruptDraft=false;h.corruptCommitted=true;
  const e=await ready(h,c);assert.equal((await c.confirm(e)).ok,true);assert.equal(c.state.kind,"committed");
  if(c.state.kind==="committed")assert.equal(c.state.verified,false);
  assert.equal(h.history,1);await c.confirm(e);assert.equal(h.commitCalls,1);
});
test("host document, workplane and host version switches stale the preview",async()=>{
  for(const mutate of [(h:SimulatedHost)=>h.snap={...h.snap,document:"new"},
    (h:SimulatedHost)=>h.snap={...h.snap,planeVersion:1},(h:SimulatedHost)=>h.cap={...h.cap,hostVersion:"new"}]){
    const h=new SimulatedHost(),c=new HostLifecycle(h,verify);const e=await ready(h,c);mutate(h);
    const r=await c.confirm(e);assert.equal(r.ok,false);if(!r.ok)assert.equal(r.code,"stale");assert.equal(h.commitCalls,0);
  }
});
test("untrusted accessor and extra intent fields never reach host preview",async()=>{
  const h=new SimulatedHost(),c=new HostLifecycle(h,verify);
  let reads=0;
  const accessor={...intent(),get step_mm(){reads++;return [8000,0,0];}};
  assert.equal((await c.preview(accessor)).ok,false);
  assert.equal((await c.preview({...intent(),object_id:"forged"})).ok,false);
  assert.equal(reads,0);assert.equal(h.previews,0);assert.equal(h.commitCalls,0);
});
test("host cancellation failure does not claim released draft or permit write",async()=>{
  const h=new SimulatedHost(),c=new HostLifecycle(h,verify);const e=await ready(h,c);
  h.cancel=async()=>bad("unknown","transport unavailable");
  assert.equal((await c.cancel()).ok,false);assert.equal((await c.confirm(e)).ok,false);
  assert.equal(h.history,0);assert.equal(h.commitCalls,0);
});
test("late preview cannot rearm cancelled or superseded confirmation",async()=>{
  const h=new SimulatedHost(),c=new HostLifecycle(h,verify);
  const original=h.preview.bind(h);let unblock!:()=>void;
  const gate=new Promise<void>(r=>{unblock=r;});
  let started!:()=>void;const began=new Promise<void>(r=>{started=r;});
  h.preview=async(i,b)=>{const draft=await original(i,b);started();await gate;return draft;};
  const late=c.preview(intent());await began;await c.cancel();unblock();
  assert.equal((await late).ok,false);assert.equal(c.state.kind,"cancelled");
  assert.equal(h.drafts.size,0);assert.equal(h.history,0);
});
