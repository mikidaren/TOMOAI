/** M1 isolated product-WASM carrier. CAD geometry and history are actual
 * session_command_v2 calls. Selection, UI confirmation and status ledger are
 * fixture-local simulation only; no live app, model, UI or user data. */
import {bindKernelArray} from "../../src/host/kernel-array-binding.ts";
import {decodeKernelResponse} from "../../src/contracts/kernel-envelope.ts";
import {parseIntent} from "../../src/contracts/validate.ts";
import {sameSnapshot} from "../../src/host/index.ts";
import type {Confirmation,RequestRef,CommitReceipt,CommitStatus,HostConfirmationEvent,Inspection} from "../../src/host/index.ts";
import type {Capability,Snapshot,ArrayIntent,Result,Vec3,ErrorCode} from "../../src/contracts/types.ts";

export type KernelRpc=(request:string)=>string;
export type KernelFixtureBox=Readonly<{id:string;min:Vec3;size:Vec3}>;
export type KernelObservation=Readonly<{archive:string;revision:number;undoDepth:number;redoDepth:number;views:readonly unknown[]}>;
type Row=Record<string,unknown>;
type Lease=Readonly<{session:string;owner:string;generation:number;base_revision:number}>;
export type MoveFixtureIntent=Readonly<{schema:"tomoai.intent/1";operation:"move";source:"single_selected_body";frame:"world";delta_mm:Vec3}>;
export type FixtureIntent=ArrayIntent|MoveFixtureIntent;
export type FixtureDraft<I extends FixtureIntent=ArrayIntent>=Readonly<{id:string;binding:Snapshot;intent:I;selectedBodyId?:string}>;
export type FixtureInspectionTarget<I extends FixtureIntent=ArrayIntent>={kind:"draft";draft:FixtureDraft<I>}|{kind:"committed";receipt:CommitReceipt};
type Active<I extends FixtureIntent>={draft:FixtureDraft<I>;lease:Lease;source:string;created:string[];priorIds:Set<string>;token?:string;confirmation?:Confirmation};
type Ledger<I extends FixtureIntent>={draft:FixtureDraft<I>;status:CommitStatus};
const ok=<T>(value:T):Result<T>=>({ok:true,value});
const bad=(code:ErrorCode,message:string):Result<never>=>({ok:false,code,message});
function row(v:unknown):Row{if(!v||typeof v!=="object"||Array.isArray(v))throw Error("invalid kernel result record");return v as Row;}
function integer(v:unknown):number{if(typeof v!=="number"||!Number.isSafeInteger(v)||v<0)throw Error("invalid kernel counter");return v;}
function string(v:unknown):string{if(typeof v!=="string"||!v.length)throw Error("invalid kernel identifier");return v;}
function list(v:unknown):unknown[]{if(!Array.isArray(v))throw Error("invalid kernel list");return v;}
const sameIds=(a:string[],b:readonly string[])=>a.length===b.length&&a.every((id,i)=>id===b[i]);
/** Strict fixture decoder only; actual intent planning is Rust-side. */
export function parseFixtureIntent(v:unknown):Result<FixtureIntent>{
  if(typeof v==="object"&&v!==null&&!Array.isArray(v)&&Object.getOwnPropertyDescriptor(v,"operation")?.value==="move"){
    const r=v as Row,keys=["schema","operation","source","frame","delta_mm"];
    if(Object.getPrototypeOf(r)!==Object.prototype||Reflect.ownKeys(r).length!==keys.length||
       !keys.every(k=>{const d=Object.getOwnPropertyDescriptor(r,k);return d?.enumerable&&Object.hasOwn(d,"value");})||
       r.schema!=="tomoai.intent/1"||r.source!=="single_selected_body"||r.frame!=="world"||
       !Array.isArray(r.delta_mm)||r.delta_mm.length!==3||Reflect.ownKeys(r.delta_mm).length!==4||
       ![0,1,2].every(i=>{const d=Object.getOwnPropertyDescriptor(r.delta_mm,i);return d?.enumerable&&Object.hasOwn(d,"value")&&typeof d.value==="number"&&Number.isFinite(d.value)&&Math.abs(d.value)<=1e9;})||
       !r.delta_mm.some(x=>x!==0))return bad("invalid_intent","invalid move fixture intent");
    const delta=Object.freeze([...r.delta_mm]) as unknown as Vec3;
    if(delta.some(x=>x!==0&&x/1000===0))return bad("invalid_intent","move unit conversion underflow");
    return ok(Object.freeze({schema:"tomoai.intent/1",operation:"move",source:"single_selected_body",frame:"world",delta_mm:delta}));
  }
  return parseIntent(v);
}
function sameDraft(a:FixtureDraft<FixtureIntent>,b:FixtureDraft<FixtureIntent>):boolean{
  const x=parseFixtureIntent(a.intent),y=parseFixtureIntent(b.intent);
  if(a.id!==b.id||a.selectedBodyId!==b.selectedBodyId||!sameSnapshot(a.binding,b.binding)||!x.ok||!y.ok)return false;
  if(x.value.operation==="move"&&y.value.operation==="move"){
    const yy=y.value;return typeof a.selectedBodyId==="string"&&x.value.delta_mm.every((v,i)=>v===yy.delta_mm[i]);
  }
  if(x.value.operation==="array_linear"&&y.value.operation==="array_linear"){
    const yy=y.value;return a.selectedBodyId===undefined&&x.value.total_including_source===yy.total_including_source&&x.value.step_mm.every((v,i)=>v===yy.step_mm[i]);
  }return false;
}
function sameReceipt(a:CommitReceipt,b:CommitReceipt):boolean{
  return a.requestId===b.requestId&&a.session===b.session&&a.document===b.document&&
    a.baseRevision===b.baseRevision&&a.revision===b.revision&&a.historyId===b.historyId&&
    sameIds([...a.created],b.created)&&sameIds([...a.updated],b.updated)&&sameIds([...a.removed],b.removed);
}
function xyz(p:Vec3){return {x:p[0]/1000,y:p[1]/1000,z:p[2]/1000};}
const cap:Capability=Object.freeze({protocolMajor:1,hostVersion:"tomo3d-product-wasm-debug/91cacf1",operations:Object.freeze(["array_linear"]),maxNew:256,preview:true,undo:true,writeAuthorized:true});
class KernelRefusal extends Error {
    readonly code:string;
    constructor(code:string,message:string){super(message);this.code=code;}
}
function mapError(e:unknown):Result<never>{
  if(e instanceof KernelRefusal)return bad(/stale/i.test(e.code)?"stale":"unsupported",e.message);
  return bad("unknown",e instanceof Error?e.message:"kernel transport unavailable");
}
function leaseFrom(v:unknown):Lease{
  const r=row(v);
  return Object.freeze({session:string(r.session),owner:string(r.owner),generation:integer(r.generation),base_revision:integer(r.base_revision)});
}

export class KernelPilotHost<I extends FixtureIntent=ArrayIntent> {
  private profile:"move"|"array_linear";
  private rpc:KernelRpc;
  private doc:string;
  private revision=0;
  private selectionVersion=0;
  private planeVersion=0;
  private selected:string;
  private serial=0;
  private active?:Active<I>;
  private ledger=new Map<string,Ledger<I>>();
  private ids=new Set<string>();
  private mutationFrozen=false;
  private closed=false;
  public previews=0;
  public commits=0;
  public inspections=0;
  public statusCalls=0;
  public loseNextReply=false;
  public statusUnavailable=false;
  constructor(rpc:KernelRpc,documentId:string,boxes:readonly KernelFixtureBox[],profile:"move"|"array_linear"="array_linear"){
    this.rpc=rpc;this.doc=documentId;this.profile=profile;
    if(!boxes.length||boxes.length>1000)throw Error("pilot fixture count outside bounded profile");
    this.selected=boxes[0].id;
    this.call("open",{},0);
    try {
      for(const b of boxes){
        if(typeof b.id!=="string"||!b.id||this.ids.has(b.id)||b.min.length!==3||b.size.length!==3||
          !b.min.every(Number.isFinite)||!b.size.every(x=>Number.isFinite(x)&&x>0))throw Error("invalid fixture box");
        const placement={origin:xyz(b.min),x_axis:{x:1,y:0,z:0},y_axis:{x:0,y:1,z:0},normal:{x:0,y:0,z:1}};
        const size=xyz(b.size);
        this.edit({type:"box",id:b.id,placement,width:size.x,depth:size.y,height:size.z});
        this.ids.add(b.id);
      }
    }catch(e){try{this.close();}catch{}throw e;}
  }
  private call(op:string,params:Row,expectedRevision?:number):{revision:number;result:Row}{
    if(this.closed)throw Error("pilot document is closed");
    const decoded=decodeKernelResponse(this.rpc(JSON.stringify({protocolVersion:2,documentId:this.doc,op,...params})),this.doc);
    if(!decoded.ok)throw Error(decoded.message);
    const env=decoded.value;
    if(!env.ok){
      if(env.documentId===this.doc&&env.revision===this.revision)throw new KernelRefusal(env.error.code,env.error.message);
      throw Error("kernel failure cannot be correlated to current fixture revision");
    }
    if(expectedRevision!==undefined&&env.revision!==expectedRevision)throw Error("kernel response revision mismatch");
    if(env.result.op!==op)throw Error("kernel response operation mismatch");
    return {revision:env.revision,result:env.result};
  }
  private execute(command:Row,expectedRevision:number):{revision:number;output:Row}{
    const base=this.revision;
    const r=this.call("execute",{expectedRevision:base,command},expectedRevision);
    const reply=row(r.result.reply);
    if(reply.base_revision!==base||reply.revision!==r.revision)throw Error("kernel execute receipt mismatch");
    return {revision:r.revision,output:row(reply.output)};
  }
  private edit(command:Row):Row {
    if(this.mutationFrozen)throw Error("fixture commit result unknown; do not replay or mutate");
    const r=this.execute(command,this.revision+1);
    if(r.output.kind!=="edited")throw Error("kernel did not publish one expected edit");
    this.revision=r.revision;
    return row(r.output.change);
  }
  async capabilities():Promise<Capability>{return this.profile==="move"?Object.freeze({...cap,operations:Object.freeze(["move"])}):cap;}
  private currentSnapshot():Snapshot{
    return Object.freeze({session:this.doc,document:this.doc,revision:this.revision,selectionVersion:this.selectionVersion,planeVersion:this.planeVersion,
      selectionCount:this.ids.has(this.selected)?1:0,selectionEditable:this.ids.has(this.selected),selectionExact:this.ids.has(this.selected)});
  }
  async snapshot():Promise<Snapshot>{return this.currentSnapshot();}
  read():KernelObservation {
    const saved=this.call("checkpoint",{expectedRevision:this.revision},this.revision).result;
    const actual=this.call("read",{expectedRevision:this.revision,chordTolerance:0.001},this.revision).result;
    return Object.freeze({archive:string(saved.archive),revision:this.revision,undoDepth:integer(actual.undoDepth),redoDepth:integer(actual.redoDepth),views:list(actual.views)});
  }
  private previewView(id:string,lease:Lease):unknown {
    const r=this.call("read",{expectedRevision:this.revision,chordTolerance:0.001,entityId:id,previewLease:lease},this.revision).result;
    const views=list(r.views);if(views.length!==1||row(views[0]).entityId!==id)throw Error("kernel preview entity missing");
    return views[0];
  }
  async preview(intent:I,binding:Snapshot):Promise<Result<FixtureDraft<I>>>{
    this.previews++;
    if(this.mutationFrozen)return bad("unknown","previous fixture write result unavailable");
    if(!sameSnapshot(binding,this.currentSnapshot()))return bad("stale","fixture context changed");
    const parsed=parseFixtureIntent(intent);
    if(!parsed.ok)return parsed;
    if(parsed.value.operation!==this.profile)return bad("unsupported","fixture operation profile mismatch");
    intent=parsed.value as I;
    if(this.active)return bad("stale","prior draft must be cancelled");
    const serial=++this.serial;
    let newIds:string[],edit:Row;
    if(intent.operation==="array_linear"){
      newIds=Array.from({length:intent.total_including_source-1},(_,i)=>"pilot-"+serial+"-"+(i+1));
      const bound=bindKernelArray(intent,cap,binding,this.selected,newIds);
      if(!bound.ok)return bound;
      edit=bound.value;
    }else{
      if(binding.selectionCount!==1||!binding.selectionEditable||!binding.selectionExact||!this.ids.has(this.selected))
        return bad("selection_required","fixture needs single exact editable source");
      newIds=[];edit={type:"move",body:this.selected,world_displacement:xyz(intent.delta_mm)};
    }
    let lease:Lease|undefined;
    try {
      const r=this.execute({type:"preview",owner:"tomoai-pilot",base_revision:this.revision,edit},this.revision);
      if(r.output.kind!=="preview")throw Error("kernel did not return preview");
      lease=leaseFrom(r.output.lease);
      if(lease.session!==this.doc||lease.owner!=="tomoai-pilot"||lease.base_revision!==this.revision)throw Error("kernel preview lease mismatch");
      const change=row(r.output.change),actual=list(change.upserted).map(string);
      if(!sameIds(actual,intent.operation==="move"?[this.selected]:newIds)||list(change.removed).length!==0)throw Error("kernel preview changes did not match explicit new IDs");
      const draft=Object.freeze({id:"draft-"+serial,binding:Object.freeze({...binding}),intent,...(intent.operation==="move"?{selectedBodyId:this.selected}:{})});
      this.active={draft,lease,source:this.selected,created:newIds,priorIds:new Set(this.ids)};
      return ok(draft);
    }catch(e){
      if(lease)try{this.execute({type:"cancel_preview",lease},this.revision);}catch{}
      return mapError(e);
    }
  }
  async inspect(target:FixtureInspectionTarget<I>):Promise<Result<Inspection>>{
    this.inspections++;
    try{
      if(target.kind==="draft"){
        const a=this.active;
        if(!a||!sameDraft(a.draft,target.draft)||!sameSnapshot(a.draft.binding,this.currentSnapshot()))return bad("stale","fixture draft invalidated");
        const committed=this.read(),previewViews=[this.previewView(a.source,a.lease),...a.created.map(id=>this.previewView(id,a.lease))];
        return ok({session:this.doc,document:this.doc,revision:this.revision,draftId:a.draft.id,
          facts:{scope:"kernel-preview-display",committed,previewViews}});
      }
      const recorded=this.ledger.get(target.receipt.requestId)?.status;
      if(target.receipt.document!==this.doc||target.receipt.revision!==this.revision||recorded?.kind!=="committed"||!sameReceipt(recorded.receipt,target.receipt))return bad("stale","committed receipt unavailable");
      return ok({session:this.doc,document:this.doc,revision:this.revision,facts:{scope:"kernel-committed",committed:this.read()}});
    }catch(e){return mapError(e);}
  }
  async cancel(draft:FixtureDraft<I>):Promise<Result<void>>{
    const a=this.active;if(!a||a.draft.id!==draft.id)return ok(undefined);
    if(!sameDraft(a.draft,draft))return bad("stale","fixture draft mismatch");
    try {
      const r=this.execute({type:"cancel_preview",lease:a.lease},this.revision);
      if(r.output.kind!=="preview_cancelled")throw Error("kernel cancel receipt mismatch");
      this.active=undefined;return ok(undefined);
    }catch(e){
      if(e instanceof KernelRefusal&&/stale/i.test(e.code)){this.active=undefined;return ok(undefined);}
      return mapError(e);
    }
  }
  /** Simulated trusted UI event restricted to the fixture draft. */
  confirmationEvent(draft:FixtureDraft<I>):HostConfirmationEvent{
    const a=this.active;if(!a||!sameDraft(a.draft,draft)||!sameSnapshot(a.draft.binding,this.currentSnapshot()))throw Error("no active reviewed fixture draft");
    a.token="fixture-local-event-"+(++this.serial);
    return Object.freeze({token:a.token});
  }
  async authorize(draft:FixtureDraft<I>,event:HostConfirmationEvent):Promise<Result<Confirmation>>{
    const a=this.active;
    if(!a||!sameDraft(a.draft,draft)||!sameSnapshot(a.draft.binding,this.currentSnapshot()))return bad("stale","fixture draft invalidated");
    if(!a.token||event.token!==a.token)return bad("write_not_authorized","fixture confirmation event missing");
    if(!a.confirmation)a.confirmation=Object.freeze({requestId:"fixture-request-"+(++this.serial),draftId:draft.id});
    return ok(a.confirmation);
  }
  async commit(draft:FixtureDraft<I>,confirmation:Confirmation):Promise<CommitStatus>{
    this.commits++;
    const prior=this.ledger.get(confirmation.requestId);
    if(prior)return sameDraft(prior.draft,draft)&&confirmation.draftId===draft.id?prior.status:{kind:"rejected",code:"stale",message:"request content mismatch"};
    const a=this.active;
    if(this.mutationFrozen)return {kind:"unknown"};
    if(!a||!sameDraft(a.draft,draft)||a.confirmation?.requestId!==confirmation.requestId||
        confirmation.draftId!==draft.id||!sameSnapshot(a.draft.binding,this.currentSnapshot()))
      return {kind:"rejected",code:"stale",message:"fixture confirmation invalidated"};
    const base=this.revision;
    this.ledger.set(confirmation.requestId,{draft:a.draft,status:{kind:"pending"}});
    let receipt:CommitReceipt;
    try{
      const change=this.edit({type:"commit_preview",lease:a.lease});
      const ups=list(change.upserted).map(string),removed=list(change.removed).map(string);
      const created=ups.filter(id=>!a.priorIds.has(id)),updated=ups.filter(id=>a.priorIds.has(id));
      if(removed.length||!sameIds(created,a.created)||!sameIds(updated,a.draft.intent.operation==="move"?[a.source]:[]))throw Error("unexpected actual fixture commit receipt");
      for(const id of removed)this.ids.delete(id);
      for(const id of ups)this.ids.add(id);
      receipt={requestId:confirmation.requestId,session:this.doc,document:this.doc,baseRevision:base,revision:this.revision,
        // The public kernel transport has no persistent transaction UUID.
        // This pilot label refers to the actual revision; independent history
        // depth and checkpoint readback are required, never this string alone.
        historyId:"fixture-revision-"+this.revision,created,updated,removed};
    }catch(e){
      const status:CommitStatus=e instanceof KernelRefusal?{kind:"rejected",code:/stale/i.test(e.code)?"stale":"unsupported",message:e.message}:{kind:"unknown"};
      this.ledger.set(confirmation.requestId,{draft:a.draft,status});if(status.kind==="unknown")this.mutationFrozen=true;
      return status;
    }
    this.active=undefined;
    const status:CommitStatus={kind:"committed",receipt};this.ledger.set(confirmation.requestId,{draft:a.draft,status});
    if(this.loseNextReply){this.loseNextReply=false;throw Error("fixture-local response loss after actual kernel commit");}
    return status;
  }
  async status(request:RequestRef):Promise<CommitStatus>{
    this.statusCalls++;
    if(this.statusUnavailable||request.session!==this.doc||request.document!==this.doc)return {kind:"unknown"};
    return this.ledger.get(request.requestId)?.status??{kind:"unknown"};
  }
  humanMove(id="C0",mm:Vec3=[0,0,100]):void{
    this.edit({type:"move",body:id,world_displacement:xyz(mm)});
  }
  humanSelect(id="D1"):void{if(!this.ids.has(id))throw Error("selected fixture entity absent");this.selected=id;this.selectionVersion++;}
  changePlane():void{this.planeVersion++;}
  private history(op:"undo"|"redo"):void {
    this.edit({type:op});
    // Refresh membership from actual kernel read (never recreate boxes).
    this.ids=new Set(this.read().views.map(view=>string(row(view).entityId)));
    this.active=undefined;
  }
  undo():void{this.history("undo");}
  redo():void{this.history("redo");}
  close():void{
    if(!this.closed){this.call("close",{expectedRevision:this.revision},this.revision);this.closed=true;}
  }
}
