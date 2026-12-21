/** Host-side lifecycle only. No CAD implementation and no network/model calls. */
import {newCount} from "../contracts/types.ts";
import {parseIntent,validateContext} from "../contracts/validate.ts";
import {checkIntentAgainstContext} from "../semantics/index.ts";
import type {ArrayIntent,Capability,Snapshot,Result,ErrorCode} from "../contracts/types.ts";

export type Draft = Readonly<{id:string;binding:Snapshot;intent:ArrayIntent}>;
export type HostConfirmationEvent = Readonly<{token:string}>;
export type Confirmation = Readonly<{requestId:string;draftId:string}>;
export type RequestRef = Readonly<{requestId:string;session:string;document:string}>;
export type CommitReceipt = Readonly<RequestRef & {
  baseRevision:number;revision:number;historyId:string;
  created:readonly string[];updated:readonly string[];removed:readonly string[];
}>;
export type CommitStatus =
  | {kind:"committed";receipt:CommitReceipt}
  | {kind:"rejected";code:ErrorCode;message:string}
  | {kind:"pending"|"unknown"};
export type InspectionTarget = {kind:"draft";draft:Draft}|{kind:"committed";receipt:CommitReceipt};
export type Inspection = Readonly<{session:string;document:string;revision:number;draftId?:string;facts:unknown}>;
/** Host must atomically recheck all bound versions, permission and trusted UI
 * event at commit, and deduplicate request/content before consuming draft.
 * Authorize does not write; the host owns both confirmation and request ID.
 * No host transport or fake CAD is shipped by this module. */
export interface HostPort {
  capabilities():Promise<Capability>;
  snapshot():Promise<Snapshot>;
  preview(intent:ArrayIntent,binding:Snapshot):Promise<Result<Draft>>;
  inspect(target:InspectionTarget):Promise<Result<Inspection>>;
  cancel(draft:Draft):Promise<Result<void>>;
  authorize(draft:Draft,event:HostConfirmationEvent):Promise<Result<Confirmation>>;
  commit(draft:Draft,confirmation:Confirmation):Promise<CommitStatus>;
  status(request:RequestRef):Promise<CommitStatus>;
}
export type VerifyInspection = (inspection:Inspection,context:Readonly<{
  intent:ArrayIntent;binding:Snapshot;target:InspectionTarget
}>)=>Result<void>|Promise<Result<void>>;
export type HostState =
 | {kind:"idle"|"previewing"|"cancelled"}
 | {kind:"awaiting_confirmation";draft:Draft}
 | {kind:"submitting"}
 | {kind:"unknown";request:RequestRef}
 | {kind:"rejected";code:ErrorCode;message:string}
 | {kind:"committed";receipt:CommitReceipt;verified:boolean;message?:string};
type Active={draft:Draft;cap:Capability;binding:Snapshot;intent:ArrayIntent};
type Pending=Active & {confirmation:Confirmation;request:RequestRef};
const fail=(code:ErrorCode,message:string):Result<never>=>({ok:false,code,message});
const ok=<T>(value:T):Result<T>=>({ok:true,value});
const text=(x:unknown):x is string=>typeof x==="string"&&x.length>0&&x.length<=4096;
const counter=(x:unknown):x is number=>typeof x==="number"&&Number.isSafeInteger(x)&&x>=0;
export function sameSnapshot(a:Snapshot,b:Snapshot):boolean{
  return a.session===b.session&&a.document===b.document&&a.revision===b.revision&&
    a.selectionVersion===b.selectionVersion&&a.planeVersion===b.planeVersion&&
    a.selectionCount===b.selectionCount&&a.selectionEditable===b.selectionEditable&&a.selectionExact===b.selectionExact;
}
function sameIntent(a:ArrayIntent,b:ArrayIntent):boolean {
  return a.schema===b.schema&&a.operation===b.operation&&a.source===b.source&&a.frame===b.frame&&
    a.total_including_source===b.total_including_source&&Array.isArray(b.step_mm)&&
    b.step_mm.length===3&&a.step_mm.every((v,i)=>v===b.step_mm[i]);
}
function validReceipt(r:CommitReceipt,p:Pending):boolean{
  return !!r&&r.requestId===p.request.requestId&&r.session===p.request.session&&r.document===p.request.document&&
    r.baseRevision===p.binding.revision&&counter(r.revision)&&r.revision===r.baseRevision+1&&text(r.historyId)&&
    Array.isArray(r.created)&&r.created.length===newCount(p.intent)&&r.created.every(text)&&
    new Set(r.created).size===r.created.length&&Array.isArray(r.updated)&&r.updated.length===0&&Array.isArray(r.removed)&&r.removed.length===0;
}
export class HostLifecycle {
  private current:HostState={kind:"idle"};
  private active?:Active;
  private pending?:Pending;
  private generation=0;
  private confirmationPromise?:Promise<Result<HostState>>;
  private recoveryPromise?:Promise<Result<HostState>>;
  private readonly host:HostPort;
  private readonly verify:VerifyInspection;
  constructor(host:HostPort,verify:VerifyInspection){this.host=host;this.verify=verify;}
  get state():HostState {return Object.freeze({...this.current});}
  private set(s:HostState):Result<HostState>{this.current=Object.freeze(s);return ok(this.current);}
  private async release(draft:Draft):Promise<boolean>{try{return (await this.host.cancel(draft)).ok;}catch{return false;}}
  private async check(a:Active):Promise<Result<void>> {
    const read=validateContext(await this.host.capabilities(),await this.host.snapshot());
    if(!read.ok)return ["selection_required","selection_locked","unsupported"].includes(read.code)?fail("stale","Preview context changed"):read;
    const {capability,snapshot}=read.value;
    if(!sameSnapshot(a.binding,snapshot)||capability.hostVersion!==a.cap.hostVersion)return fail("stale","Preview context changed");
    const checked=checkIntentAgainstContext(a.intent,capability,snapshot);
    return checked.ok?ok(undefined):checked;
  }
  private async inspected(a:Active,target:InspectionTarget):Promise<Result<void>> {
    const read=await this.host.inspect(target);
    if(!read.ok)return read;
    const i=read.value, rev=target.kind==="draft"?a.binding.revision:target.receipt.revision;
    if(!i||i.session!==a.binding.session||i.document!==a.binding.document||i.revision!==rev||
      (target.kind==="draft"&&i.draftId!==a.draft.id))
      return fail("stale","Inspection does not identify the bound draft/revision");
    return await this.verify(i,{intent:a.intent,binding:a.binding,target});
  }
  async preview(intent:unknown):Promise<Result<HostState>> {
    if(this.current.kind==="unknown"||this.current.kind==="submitting")return fail("unknown","Resolve original commit before new preview");
    const parsed=parseIntent(intent);
    const generation=++this.generation, old=this.active;
    this.active=undefined;this.confirmationPromise=undefined;this.current={kind:"previewing"};
    if(old&&!await this.release(old.draft)){
      if(generation===this.generation)this.current={kind:"rejected",code:"unknown",message:"Old draft invalidated locally; host cancellation unconfirmed"};
      return fail("unknown","Old draft invalidated locally; host cancellation unconfirmed");
    }
    if(!parsed.ok){
      if(generation===this.generation)this.current={kind:"rejected",code:parsed.code,message:parsed.message};
      return parsed;
    }
    let created:Draft|undefined;
    const obsolete=()=>generation!==this.generation;
    try {
      const read=validateContext(await this.host.capabilities(),await this.host.snapshot());
      if(obsolete())return fail("stale","Superseded preview");
      if(!read.ok){this.current={kind:"rejected",code:read.code,message:read.message};return read;}
      const {capability:savedCap,snapshot:bound}=read.value, frozen=parsed.value;
      const g=checkIntentAgainstContext(frozen,savedCap,bound);
      if(!g.ok){this.current={kind:"rejected",code:g.code,message:g.message};return g;}
      const r=await this.host.preview(frozen,bound);
      if(!r.ok){if(!obsolete())this.current={kind:"rejected",code:r.code,message:r.message};return r;}
      created=r.value;
      if(obsolete()){await this.release(created);return fail("stale","Superseded preview");}
      if(!created||!text(created.id)||!created.binding||!created.intent||!sameSnapshot(bound,created.binding)||!sameIntent(frozen,created.intent)){
        if(created)await this.release(created);if(!obsolete())this.current={kind:"rejected",code:"stale",message:"Host draft mismatch"};
        return fail("stale","Host draft mismatch");
      }
      const draft=Object.freeze({id:created.id,binding:bound,intent:frozen});
      const a={draft,cap:savedCap,binding:bound,intent:frozen};
      const verified=await this.inspected(a,{kind:"draft",draft});
      const still=verified.ok?await this.check(a):verified;
      if(obsolete()||!still.ok){
        await this.release(draft);
        if(obsolete())return fail("stale","Superseded preview");
        if(!still.ok){this.current={kind:"rejected",code:still.code,message:still.message};return still;}
      }
      this.active=a;return this.set({kind:"awaiting_confirmation",draft});
    }catch{
      if(created)await this.release(created);
      if(!obsolete())this.current={kind:"rejected",code:"unknown",message:"Preview failed without confirmation"};
      return fail("unknown","Preview failed without confirmation");
    }
  }
  async cancel():Promise<Result<HostState>> {
    if(this.current.kind==="submitting"||this.current.kind==="unknown")return fail("unknown","Commit already sent or pending; cannot claim cancelled");
    if(this.current.kind==="committed")return ok(this.current);
    ++this.generation;const a=this.active;this.active=undefined;this.confirmationPromise=undefined;
    this.current={kind:"cancelled"};
    if(a&&!await this.release(a.draft))return fail("unknown","Draft invalidated locally; host cancellation unconfirmed");
    return ok(this.state);
  }
  confirm(event:HostConfirmationEvent):Promise<Result<HostState>> {
    if(this.current.kind==="committed")return Promise.resolve(ok(this.current));
    if(this.current.kind==="unknown")return Promise.resolve(fail("unknown","Original commit state unknown; query status"));
    if(this.confirmationPromise)return this.confirmationPromise;
    const a=this.active;
    if(this.current.kind!=="awaiting_confirmation"||!a)return Promise.resolve(fail("stale","No reviewed draft"));
    let supplied:PropertyDescriptor|undefined;
    try {supplied=event&&Object.getOwnPropertyDescriptor(event,"token");}catch{}
    if(!supplied||!("value" in supplied)||!text(supplied.value))return Promise.resolve(fail("write_not_authorized","Host confirmation required"));
    this.current={kind:"submitting"};
    this.confirmationPromise=this.confirmOnce(a,Object.freeze({token:supplied.value}));
    return this.confirmationPromise;
  }
  private async confirmOnce(a:Active,event:HostConfirmationEvent):Promise<Result<HostState>>{
    try {
      const g=await this.check(a);
      if(!g.ok){this.active=undefined;await this.release(a.draft);this.current={kind:"rejected",code:g.code,message:g.message};return g;}
      const auth=await this.host.authorize(a.draft,event);
      if(!auth.ok){this.active=undefined;await this.release(a.draft);this.current={kind:"rejected",code:auth.code,message:auth.message};return auth;}
      const c=auth.value;
      if(!c||!text(c.requestId)||c.draftId!==a.draft.id)throw Error("confirmation mismatch");
      const confirmation=Object.freeze({...c});
      const request=Object.freeze({requestId:c.requestId,session:a.binding.session,document:a.binding.document});
      const p={...a,confirmation,request};this.pending=p;this.active=undefined;
      let status:CommitStatus;
      try{status=await this.host.commit(a.draft,confirmation);}catch{
        try{status=await this.host.status(request);}catch{status={kind:"unknown"};}
      }
      return await this.finish(p,status);
    }catch{
      if(this.pending){this.current={kind:"unknown",request:this.pending.request};return fail("unknown","Commit status unknown; query original request");}
      this.active=undefined;await this.release(a.draft);
      this.current={kind:"rejected",code:"unknown",message:"Confirmation failed before commit"};
      return fail("unknown","Confirmation failed before commit");
    }
  }
  private async finish(p:Pending,status:CommitStatus):Promise<Result<HostState>>{
    if(status?.kind==="committed"&&validReceipt(status.receipt,p)){
      const r=Object.freeze({...status.receipt,created:Object.freeze([...status.receipt.created]),
        updated:Object.freeze([...status.receipt.updated]),removed:Object.freeze([...status.receipt.removed])});
      let verified=false,message:string|undefined;
      try{const v=await this.inspected(p,{kind:"committed",receipt:r});verified=v.ok;if(!v.ok)message=v.message;}
      catch{message="Independent committed inspection unavailable";}
      this.pending=undefined;
      return this.set({kind:"committed",receipt:r,verified,...(message?{message}:{})});
    }
    if(status?.kind==="rejected"){
      this.pending=undefined;await this.release(p.draft);
      this.current={kind:"rejected",code:status.code,message:status.message};
      return fail(status.code,status.message);
    }
    this.current={kind:"unknown",request:p.request};
    return fail("unknown","Commit status unknown; query original request, never replay");
  }
  /** Recovery is strictly read-only status followed by inspection. */
  recover():Promise<Result<HostState>> {
    if(this.recoveryPromise)return this.recoveryPromise;
    const p=this.pending;
    if(this.current.kind!=="unknown"||!p)return Promise.resolve(fail("stale","No unresolved commit"));
    this.recoveryPromise=(async()=> {
      try{return await this.finish(p,await this.host.status(p.request));}
      catch{return fail("unknown","Original request status unavailable");}
      finally{this.recoveryPromise=undefined;}
    })();
    return this.recoveryPromise;
  }
}
