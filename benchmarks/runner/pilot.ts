/** Offline deterministic pilot driver. The fake host is intentionally isolated
 * from the independent expectation closure. No CAD, model or external write. */
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {planLocal} from "../../src/planner/index.ts";
import {HostLifecycle} from "../../src/host/index.ts";
import type {HostPort,Draft,Confirmation,RequestRef,InspectionTarget,Inspection,CommitStatus,HostConfirmationEvent,CommitReceipt} from "../../src/host/index.ts";
import type {ArrayIntent,Capability,Snapshot,Result} from "../../src/contracts/types.ts";
import {pilotColumns,verifyArrayGeometry,verifyArrayCommit,verifyNoAIWrite} from "./pilot-verifier.ts";
import type {ObservedBox,ObservedScene,ColumnCase,V3} from "./pilot-verifier.ts";
const pilot=JSON.parse(readFileSync(new URL("../pilot/TOMO-AI-pilot.json",import.meta.url),"utf8"));
export function pickCase(id:string):ColumnCase {
 const c=pilot.cases.find((x:ColumnCase)=>x.id===id);assert.ok(c);return c;
}
const cap:Capability={protocolMajor:1,hostVersion:"simulated-box-host/1",operations:["array_linear"],maxNew:256,preview:true,undo:true,writeAuthorized:true};
const ok=<T>(value:T):Result<T>=>({ok:true,value});
const stale=():Result<never>=>({ok:false,code:"stale",message:"simulated revision/selection differs"});
const clone=<T>(x:T):T=>structuredClone(x);
type Fault="wrong_count"|"wrong_direction"|"duplicate_history"|"lost_receipt";
class SimulatedHost implements HostPort {
 private objects:ObservedBox[];
 private undoStack:ObservedBox[][]=[];
 private redoStack:ObservedBox[][]=[];
 private revision=0;
 private selected="C0";
 private selectionVersion=0;
 private active?:{draft:Draft;objects:ObservedBox[]};
 private next=0;
 private last?:CommitReceipt;
 public previews=0;
 public commits=0;
 public inspections=0;
 private fault?:Fault;
 constructor(withDistractors:boolean,fault?:Fault){this.objects=pilotColumns(withDistractors);this.fault=fault;}
 read():ObservedScene{return clone({objects:this.objects,undoDepth:this.undoStack.length,redoDepth:this.redoStack.length});}
 async capabilities(){return clone(cap);}
 async snapshot():Promise<Snapshot>{return {session:"pilot-sim-session",document:"pilot-sim-doc",revision:this.revision,selectionVersion:this.selectionVersion,planeVersion:0,selectionCount:1,selectionEditable:true,selectionExact:true};}
 private async bound(d:Draft):Promise<boolean>{return JSON.stringify(d.binding)===JSON.stringify(await this.snapshot());}
 async preview(intent:ArrayIntent,binding:Snapshot):Promise<Result<Draft>>{
  this.previews++;
  const draft:Draft={id:`draft-${++this.next}`,intent:clone(intent),binding:clone(binding)};
  if(!await this.bound(draft))return stale();
  const source=this.objects.find(x=>x.id===this.selected);assert.ok(source);
  const count=intent.total_including_source-1-(this.fault==="wrong_count"?1:0);
  const step=this.fault==="wrong_direction"?intent.step_mm.map(x=>-x):intent.step_mm;
  // The fake host implements only authored input intent; it never reads pilot answers.
  const copies:ObservedBox[]=Array.from({length:Math.max(0,count)},(_,i)=>({
    id:`derived-${this.next}-${i+1}`,
    min:source.min.map((x,j)=>x+(i+1)*step[j]) as unknown as V3,size:[...source.size],attributes:clone(source.attributes)
  }));
  this.active={draft,objects:clone(this.objects).concat(copies)};return ok(clone(draft));
 }
 async inspect(target:InspectionTarget):Promise<Result<Inspection>>{
  this.inspections++;const current=await this.snapshot();
  if(target.kind==="draft"){
    if(!this.active||this.active.draft.id!==target.draft.id||!await this.bound(target.draft))return stale();
    return ok({session:current.session,document:current.document,revision:current.revision,draftId:target.draft.id,facts:clone({objects:this.active.objects,undoDepth:this.undoStack.length,redoDepth:this.redoStack.length})});
  }
  return ok({session:current.session,document:current.document,revision:current.revision,facts:this.read()});
 }
 async cancel(d:Draft){if(this.active?.draft.id===d.id)this.active=undefined;return ok(undefined);}
 async authorize(d:Draft,event:HostConfirmationEvent):Promise<Result<Confirmation>>{
  if(event.token!=="simulated-human-confirm"||!this.active||this.active.draft.id!==d.id||!await this.bound(d))return stale();
  return ok({requestId:`confirmation-${d.id}`,draftId:d.id});
 }
 async commit(d:Draft,c:Confirmation):Promise<CommitStatus>{
  this.commits++;
  if(this.last?.requestId===c.requestId)return {kind:"committed",receipt:clone(this.last)};
  if(!this.active||this.active.draft.id!==d.id||c.draftId!==d.id||!await this.bound(d))return {kind:"rejected",code:"stale",message:"stale simulated draft"};
  const before=clone(this.objects);this.undoStack.push(before);if(this.fault==="duplicate_history")this.undoStack.push(clone(before));
  this.redoStack=[];this.objects=clone(this.active.objects);this.active=undefined;this.revision++;
  const snap=await this.snapshot();const old=new Set(before.map(x=>x.id));
  this.last={requestId:c.requestId,session:snap.session,document:snap.document,baseRevision:d.binding.revision,revision:snap.revision,historyId:`history-${snap.revision}`,created:this.objects.filter(x=>!old.has(x.id)).map(x=>x.id),updated:[],removed:[]};
  if(this.fault==="lost_receipt")throw Error("simulated first receipt lost");
  return {kind:"committed",receipt:clone(this.last)};
 }
 async status(r:RequestRef):Promise<CommitStatus>{if(this.last?.requestId===r.requestId)return {kind:"committed",receipt:clone(this.last)};return {kind:"unknown"};}
 humanMove(){this.undoStack.push(clone(this.objects));this.objects=this.objects.map(o=>o.id==="C0"?{...o,min:[o.min[0],o.min[1],o.min[2]+100]}:o);this.redoStack=[];this.revision++;}
 humanSelect(){assert.ok(this.objects.some(x=>x.id==="D1"));this.selected="D1";this.selectionVersion++;}
 undo(){const old=this.undoStack.pop();assert.ok(old);this.redoStack.push(clone(this.objects));this.objects=old;this.revision++;}
 redo(){const now=this.redoStack.pop();assert.ok(now);this.undoStack.push(clone(this.objects));this.objects=now;this.revision++;}
}
const confirm={token:"simulated-human-confirm"};
export async function runPilotCase(id:string,withDistractors=true,fault?:Fault){
 const c=pickCase(id), expected=id==="C5"||id.startsWith("N")?pickCase("C1"):c;
 const host=new SimulatedHost(withDistractors,fault??(id==="C5"?"lost_receipt":undefined)); const before=host.read();
 // Only prompt and public scope/capability are passed to production planner.
 const plan=planLocal(c.prompt,await host.capabilities(),await host.snapshot());
 assert.equal(plan.modelCalls,0,"local pilot must not invoke model");
 if(id==="N1"){assert.equal(plan.kind,"clarify");if(plan.kind==="clarify")assert.deepEqual([...plan.fields].sort(),["count","count_basis","direction","step"]);verifyNoAIWrite(before,host.read());assert.equal(host.previews,0);return {id,outcome:"clarify",modelCalls:0};}
 if(id==="N2"){assert.equal(plan.kind,"refuse");if(plan.kind==="refuse")assert.equal(plan.code,"limit_exceeded");verifyNoAIWrite(before,host.read());assert.equal(host.previews,0);return {id,outcome:"refuse",modelCalls:0};}
 assert.equal(plan.kind,"proposal"); if(plan.kind!=="proposal")throw Error("missing proposal");
 const lifecycle=new HostLifecycle(host,(inspection,ctx)=>{
  try{
   const observed=inspection.facts as ObservedScene;
   verifyArrayGeometry(expected,before,observed);
   assert.equal(observed.undoDepth,before.undoDepth+(ctx.target.kind==="committed"?1:0));
   return ok(undefined);
  }catch{return {ok:false,code:"invalid_intent",message:"independent simulated geometry/history check failed"};}
 });
 const preview=await lifecycle.preview(plan.intent);
 if(fault==="wrong_count"||fault==="wrong_direction"){
  assert.equal(preview.ok,false);verifyNoAIWrite(before,host.read());assert.equal(host.commits,0);return {id,outcome:"independent_preview_rejected",modelCalls:0};
 }
 assert.ok(preview.ok&&preview.value.kind==="awaiting_confirmation");
 verifyNoAIWrite(before,host.read());
 if(id==="N3"){
  const cancelled=await lifecycle.cancel();assert.ok(cancelled.ok&&cancelled.value.kind==="cancelled");verifyNoAIWrite(before,host.read());assert.equal(host.commits,0);return {id,outcome:"cancel",modelCalls:0};
 }
 if(id==="N4"||id==="N5"){
  if(id==="N4")host.humanMove();else host.humanSelect();
  const expectedHuman=id==="N4"?{...before,undoDepth:1,objects:before.objects.map(o=>o.id==="C0"?{...o,min:[0,0,100] as const}:o)}:before;
  verifyNoAIWrite(expectedHuman,host.read());
  const rejected=await lifecycle.confirm(confirm);assert.ok(!rejected.ok&&rejected.code==="stale");
  verifyNoAIWrite(expectedHuman,host.read());assert.equal(host.commits,0);return {id,outcome:"stale",modelCalls:0};
 }
 const committed=await lifecycle.confirm(confirm);assert.ok(committed.ok&&committed.value.kind==="committed");
 if(fault==="duplicate_history"){
  assert.equal(committed.value.verified,false,"must not call erroneous write a verified success");
  return {id,outcome:"independent_commit_rejected_after_write",modelCalls:0};
 }
 assert.ok(committed.value.verified);
 if(id==="C5"){const repeated=await lifecycle.confirm(confirm);assert.deepEqual(repeated,committed);}
 assert.equal(host.commits,1);const after=host.read();host.undo();const undone=host.read();host.redo();const redone=host.read();
 verifyArrayCommit(expected,before,after,undone,redone);
 return {id,outcome:id==="C5"?"commit_once":"commit",sceneObjects:before.objects.length,modelCalls:0,commits:host.commits,inspections:host.inspections};
}
