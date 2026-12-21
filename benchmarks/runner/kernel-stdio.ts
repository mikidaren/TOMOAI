/**
 * TEST ONLY: bounded serial NDJSON bridge to pinned product WASM fixture.
 * This is not a production host, transport, UI authorization or user document.
 * Never forward dynamic commands, model prompts, files, or arbitrary geometry.
 */
import {createHash} from "node:crypto";
import {readFileSync} from "node:fs";
import {createRequire} from "node:module";
import {dirname,join,resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {KernelPilotHost,parseFixtureIntent} from "./kernel-host.ts";
import {pilotColumns} from "./pilot-verifier.ts";
import type {FixtureIntent,FixtureDraft,FixtureInspectionTarget} from "./kernel-host.ts";
import type {Snapshot,Result,ErrorCode} from "../../src/contracts/types.ts";
import type {Confirmation,RequestRef,CommitReceipt,CommitStatus,HostConfirmationEvent} from "../../src/host/index.ts";

const PIN=Object.freeze({
  js:"a7de47fbef95e2389e981973b949b7b8e71e0ec679f2c53810119e2f476f1f00",
  wasm:"4d49eca9fb2b50860a3a24361b80cf1562bbb0c2f00bf1a7d53ec1c474fee67c",
});
export const MAX_REQUEST_BYTES=64*1024;
export const MAX_RESPONSE_BYTES=64*1024*1024;
const MAX_REQUESTS=1024;
const MAX_CREATED=256;
type Row=Record<string,unknown>;
type Request=Readonly<{version:1;id:number;op:string;args:Row}>;
type Reply={version:1;id:number;ok:true;value:unknown}|{version:1;id:number;ok:false;error:{code:ErrorCode;message:string}};
const ERROR_CODES:readonly ErrorCode[]=["invalid_intent","unsupported","limit_exceeded","selection_required","selection_locked","incompatible_host","write_not_authorized","stale","unknown"];
class Refusal extends Error{
  readonly code:ErrorCode;
  constructor(code:ErrorCode,message:string){super(message);this.code=code;}
}
const invalid=()=>new Refusal("invalid_intent","invalid fixture request");
const digest=(bytes:Uint8Array)=>createHash("sha256").update(bytes).digest("hex");
const asciiId=(x:unknown):x is string=>typeof x==="string"&&/^[A-Za-z0-9_-]{1,128}$/.test(x);
const counter=(x:unknown):x is number=>typeof x==="number"&&Number.isSafeInteger(x)&&x>=0;
const bool=(x:unknown):x is boolean=>typeof x==="boolean";
function record(x:unknown,fields:readonly string[]):Row{
  if(typeof x!=="object"||x===null||Array.isArray(x)||Object.getPrototypeOf(x)!==Object.prototype)throw invalid();
  const keys=Reflect.ownKeys(x);
  if(keys.length!==fields.length||keys.some(k=>typeof k!=="string"||!fields.includes(k)))throw invalid();
  for(const k of fields){
    const d=Object.getOwnPropertyDescriptor(x,k);
    if(!d||!d.enumerable||!Object.hasOwn(d,"value"))throw invalid();
  }
  return x as Row;
}
function ident(x:unknown):string{if(!asciiId(x))throw invalid();return x;}
function count(x:unknown):number{if(!counter(x))throw invalid();return x;}
function flag(x:unknown):boolean{if(!bool(x))throw invalid();return x;}
function ids(x:unknown):string[]{
  if(!Array.isArray(x)||x.length>MAX_CREATED||Reflect.ownKeys(x).length!==x.length+1)throw invalid();
  const result:string[]=x.map(ident);
  if(result.length!==x.length||new Set(result).size!==result.length)throw invalid();
  return result;
}
function snapshot(x:unknown):Snapshot{
  const r=record(x,["session","document","revision","selectionVersion","planeVersion","selectionCount","selectionEditable","selectionExact"]);
  return {session:ident(r.session),document:ident(r.document),revision:count(r.revision),selectionVersion:count(r.selectionVersion),
    planeVersion:count(r.planeVersion),selectionCount:count(r.selectionCount),selectionEditable:flag(r.selectionEditable),selectionExact:flag(r.selectionExact)};
}
function intent(x:unknown):FixtureIntent{
  const parsed=parseFixtureIntent(x);
  if(!parsed.ok)throw new Refusal(parsed.code,"fixture intent rejected");
  return parsed.value;
}
function draft(x:unknown):FixtureDraft<FixtureIntent>{
  if(typeof x!=="object"||x===null||Array.isArray(x))throw invalid();
  const i=intent(Object.getOwnPropertyDescriptor(x,"intent")?.value);
  const r=record(x,i.operation==="move"?["id","binding","intent","selectedBodyId"]:["id","binding","intent"]);
  return {id:ident(r.id),binding:snapshot(r.binding),intent:i,...(i.operation==="move"?{selectedBodyId:ident(r.selectedBodyId)}:{})};
}
function confirmation(x:unknown):Confirmation{
  const r=record(x,["requestId","draftId"]);
  return {requestId:ident(r.requestId),draftId:ident(r.draftId)};
}
function event(x:unknown):HostConfirmationEvent{
  const r=record(x,["token"]);
  return {token:ident(r.token)};
}
function requestRef(x:unknown):RequestRef{
  const r=record(x,["requestId","session","document"]);
  return {requestId:ident(r.requestId),session:ident(r.session),document:ident(r.document)};
}
function receipt(x:unknown):CommitReceipt{
  const r=record(x,["requestId","session","document","baseRevision","revision","historyId","created","updated","removed"]);
  return {requestId:ident(r.requestId),session:ident(r.session),document:ident(r.document),
    baseRevision:count(r.baseRevision),revision:count(r.revision),historyId:ident(r.historyId),
    created:ids(r.created),updated:ids(r.updated),removed:ids(r.removed)};
}
function inspectionTarget(x:unknown):FixtureInspectionTarget<FixtureIntent>{
  if(typeof x!=="object"||x===null||Array.isArray(x))throw invalid();
  const kind=Object.getOwnPropertyDescriptor(x,"kind")?.value;
  if(kind==="draft"){const r=record(x,["kind","draft"]);return {kind,draft:draft(r.draft)};}
  if(kind==="committed"){const r=record(x,["kind","receipt"]);return {kind,receipt:receipt(r.receipt)};}
  throw invalid();
}
function unwrap<T>(r:Result<T>):T {
  if(r.ok)return r.value;
  // Fixture-only result codes are meaningful; don't echo arbitrary native
  // error text or raw request data to the protocol/log.
  throw new Refusal(ERROR_CODES.includes(r.code)?r.code:"unknown","fixture host rejected request");
}

/** JSON.parse accepts duplicate keys; reject them (including escaped key
 * aliases) before parsing. Bounded structural scan only, never evaluation. */
function rejectDuplicateKeys(text:string):void{
  let i=0;
  const ws=()=>{while(i<text.length&&/[\t\n\r ]/.test(text[i]))i++;};
  const expect=(s:string)=>{ws();if(text[i++]!==s)throw invalid();};
  function string():string{
    ws();const start=i;if(text[i++]!=='"')throw invalid();
    while(i<text.length){
      const c=text[i++];
      if(c==='\\'){if(i>=text.length)throw invalid();i++;}
      else if(c==='"'){try{return JSON.parse(text.slice(start,i));}catch{throw invalid();}}
    }
    throw invalid();
  }
  function value(depth:number):void{
    if(depth>64)throw invalid();ws();const next=text[i];
    if(next==="{"){
      i++;ws();const seen=new Set<string>();if(text[i]==="}"){i++;return;}
      for(;;){
        const key=string();if(seen.has(key))throw invalid();seen.add(key);expect(":");value(depth+1);ws();
        if(text[i]==="}"){i++;return;}expect(",");
      }
    }
    if(next==="["){
      i++;ws();if(text[i]==="]"){i++;return;}
      for(;;){value(depth+1);ws();if(text[i]==="]"){i++;return;}expect(",");}
    }
    if(next==='"'){string();return;}
    const start=i;while(i<text.length&&!/[\t\n\r ,\]}]/.test(text[i]))i++;
    if(i===start)throw invalid();
  }
  value(0);ws();if(i!==text.length)throw invalid();
}

/** Strict framing and correlation. Malformed/oversize frames are fatal to the
 * channel, not recoverable request errors. No host op has run at this point. */
export function decodeFixtureRequest(line:Uint8Array,expectedId:number):Request{
  if(line.length+1>MAX_REQUEST_BYTES||line.length===0)throw invalid();
  let text:string;
  try{text=new TextDecoder("utf-8",{fatal:true}).decode(line);}catch{throw invalid();}
  rejectDuplicateKeys(text);
  let data:unknown;
  try{data=JSON.parse(text);}catch{throw invalid();}
  const r=record(data,["version","id","op","args"]);
  if(r.version!==1||r.id!==expectedId||!counter(r.id)||r.id===0||
    typeof r.op!=="string"||!/^[a-z_]{1,32}$/.test(r.op)||
    typeof r.args!=="object"||r.args===null||Array.isArray(r.args)||Object.getPrototypeOf(r.args)!==Object.prototype)throw invalid();
  return {version:1,id:r.id,op:r.op,args:r.args as Row};
}

function loadPinnedRpc(path:string):(text:string)=>string {
  const req=createRequire(import.meta.url);
  const js=req.resolve(resolve(path));
  if(digest(readFileSync(js))!==PIN.js||digest(readFileSync(join(dirname(js),"tomo_kernel_wasm_bg.wasm")))!==PIN.wasm)
    throw Error("pinned fixture module mismatch");
  if(req.cache[js])throw Error("fixture module already loaded");
  const mod=req(js) as {session_command_v2?:unknown};
  if(typeof mod.session_command_v2!=="function")throw Error("pinned fixture RPC unavailable");
  return mod.session_command_v2 as (text:string)=>string;
}

class FixtureSession{
  readonly host:KernelPilotHost<FixtureIntent>;
  private committedRequestIds=new Set<string>();
  private committedAdds=0;
  private unresolved?:RequestRef;
  constructor(host:KernelPilotHost<FixtureIntent>){this.host=host;}
  private allowMutation():void{
    if(this.unresolved)throw new Refusal("unknown","original fixture commit unresolved");
  }
  private account(status:CommitStatus,request:RequestRef):void{
    if(status.kind==="committed"){
      if(!this.committedRequestIds.has(request.requestId)){
        this.committedRequestIds.add(request.requestId);
        this.committedAdds+=status.receipt.created.length;
      }
      if(this.unresolved?.requestId===request.requestId)this.unresolved=undefined;
    }else if(status.kind==="rejected"){
      if(this.unresolved?.requestId===request.requestId)this.unresolved=undefined;
    }else{
      this.unresolved=request;
    }
  }
  async dispatch(op:string,args:Row):Promise<unknown>{
    const h=this.host;
    const empty=()=>{record(args,[]);};
    // Explicit static dispatch only; no dynamic methods/tools/RPC payloads.
    switch(op){
      case "capabilities":empty();return h.capabilities();
      case "snapshot":empty();return h.snapshot();
      case "read":empty();return h.read();
      case "preview":{
        const a=record(args,["intent","binding"]);this.allowMutation();
        const i=intent(a.intent),b=snapshot(a.binding);
        if(i.operation==="array_linear"&&this.committedAdds+i.total_including_source-1>MAX_CREATED)
          throw new Refusal("limit_exceeded","fixture cumulative creation budget");
        return unwrap(await h.preview(i,b));
      }
      case "inspect":{
        const a=record(args,["target"]);return unwrap(await h.inspect(inspectionTarget(a.target)));
      }
      case "cancel":{
        const a=record(args,["draft"]);this.allowMutation();
        unwrap(await h.cancel(draft(a.draft)));return true;
      }
      case "confirmation_event":{
        const a=record(args,["draft"]);this.allowMutation();return h.confirmationEvent(draft(a.draft));
      }
      case "authorize":{
        const a=record(args,["draft","event"]);this.allowMutation();
        return unwrap(await h.authorize(draft(a.draft),event(a.event)));
      }
      case "commit":{
        const a=record(args,["draft","confirmation"]);
        this.allowMutation();const d=draft(a.draft),c=confirmation(a.confirmation);
        const r={requestId:c.requestId,session:d.binding.session,document:d.binding.document};
        try{const status=await h.commit(d,c);this.account(status,r);return status;}
        catch{this.unresolved=r;throw new Refusal("unknown","fixture commit reply unavailable; check original status");}
      }
      case "status":{
        const a=record(args,["request"]);const r=requestRef(a.request);
        if(this.unresolved&&(r.requestId!==this.unresolved.requestId||r.session!==this.unresolved.session||r.document!==this.unresolved.document))
          throw new Refusal("unknown","check original unresolved fixture request only");
        const status=await h.status(r);
        if(this.unresolved||status.kind==="committed")this.account(status,r);
        return status;
      }
      case "human_move":{
        const a=record(args,["id","mm"]);this.allowMutation();
        if(a.id!=="C0"||!Array.isArray(a.mm)||a.mm.length!==3||a.mm[0]!==0||a.mm[1]!==0||a.mm[2]!==100)throw invalid();
        h.humanMove("C0",[0,0,100]);return true;
      }
      case "human_select":{
        const a=record(args,["id"]);this.allowMutation();if(a.id!=="D1")throw invalid();
        h.humanSelect("D1");return true;
      }
      case "change_plane":empty();this.allowMutation();h.changePlane();return true;
      case "undo":empty();this.allowMutation();h.undo();return true;
      case "redo":empty();this.allowMutation();h.redo();return true;
      case "set_faults":{
        const a=record(args,["loseNextReply","statusUnavailable"]);
        const lose=flag(a.loseNextReply),unavailable=flag(a.statusUnavailable);
        h.loseNextReply=lose;h.statusUnavailable=unavailable;return true;
      }
      default:throw new Refusal("unsupported","fixture operation not allowed");
    }
  }
  async reply(r:Request):Promise<Reply>{
    try{return {version:1,id:r.id,ok:true,value:await this.dispatch(r.op,r.args)};}
    catch(e){
      return {version:1,id:r.id,ok:false,error:e instanceof Refusal?{code:e.code,message:e.message}:{code:"unknown",message:"fixture host unavailable"}};
    }
  }
}

/** Await every stdout write; read a bounded byte stream rather than readline
 * (which can allocate an unlimited line before a length check). */
async function writeReply(reply:Reply):Promise<void>{
  const text=JSON.stringify(reply)+"\n";
  if(Buffer.byteLength(text,"utf8")>MAX_RESPONSE_BYTES)throw Error("fixture response exceeds budget");
  await new Promise<void>((resolve,reject)=>process.stdout.write(text,e=>e?reject(e):resolve()));
}
async function serve(session:FixtureSession):Promise<void>{
  let buf=Buffer.alloc(0),nextId=1;
  for await(const chunk of process.stdin){
    const bytes=Buffer.isBuffer(chunk)?chunk:Buffer.from(chunk);
    let start=0;
    for(let i=0;i<bytes.length;i++)if(bytes[i]===10){
      const tail=bytes.subarray(start,i);
      if(buf.length+tail.length+1>MAX_REQUEST_BYTES||nextId>MAX_REQUESTS)throw Error("fixture request exceeds budget");
      const request=decodeFixtureRequest(Buffer.concat([buf,tail]),nextId++);
      buf=Buffer.alloc(0);start=i+1;
      await writeReply(await session.reply(request));
    }
    const rest=bytes.subarray(start);
    if(buf.length+rest.length+1>MAX_REQUEST_BYTES)throw Error("fixture request exceeds budget");
    if(rest.length)buf=Buffer.concat([buf,rest]);
  }
  if(buf.length)throw Error("unterminated fixture request");
}
async function main():Promise<void>{
  const args=process.argv.slice(2);
  if(![2,4].includes(args.length)||args[0]!=="--scene-size"||!["1","1000"].includes(args[1])||(args.length===4&&(args[2]!=="--operation"||args[3]!=="move")))throw Error("invalid fixture argv");
  const path=process.env.TOMOAI_KERNEL_WASM_JS;
  if(!path)throw Error("pinned fixture module required");
  const boxes=pilotColumns(args[1]==="1000").map(({id,min,size})=>({id,min,size}));
  const host=new KernelPilotHost<FixtureIntent>(loadPinnedRpc(path),`tomoai-kernel-stdio-${args[1]}`,boxes,args.length===4?"move":"array_linear");
  try{await serve(new FixtureSession(host));}finally{host.close();}
}
if(process.argv[1]&&resolve(process.argv[1])===fileURLToPath(import.meta.url)){
  main().catch(()=>{console.error("fixture NDJSON channel closed");process.exitCode=1;});
}
