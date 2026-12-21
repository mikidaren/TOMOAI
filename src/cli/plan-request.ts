/** Offline stdin/stdout adapter for the same public TOMOAI planning library.
 * No host connection, object binding, tool calls, draft lease, or write path.
 * The supplied context is a caller declaration, not a live host attestation.
 */
import { planLocal, checkIntentAgainstContext, describeArray } from "../index.ts";
import type { Capability, Snapshot, LocalPlan, ArrayPreview } from "../index.ts";
import type { ErrorCode } from "../contracts/types.ts";

export const MAX_INPUT_BYTES = 65_536;
const MAX_DEPTH = 16;
export type Envelope = {plan: LocalPlan; preview?: ArrayPreview};
type Data = Record<string, unknown>;

const CAP_KEYS = [
  "protocolMajor","hostVersion","operations","maxNew","preview","undo","writeAuthorized",
] as const satisfies readonly (keyof Capability)[];
const SNAP_KEYS = [
  "session","document","revision","selectionVersion","planeVersion","selectionCount","selectionEditable","selectionExact",
] as const satisfies readonly (keyof Snapshot)[];

export const refuse = (code:ErrorCode,message:string):Envelope => (
  {plan:{kind:"refuse",code,message,modelCalls:0}}
);
export function exactRecord(value: unknown,keys:readonly string[]): value is Data {
  if (typeof value!=="object" || value===null || Array.isArray(value)) return false;
  const actual=Object.keys(value);
  return actual.length===keys.length && keys.every(k=>Object.hasOwn(value,k));
}
const counter=(x:unknown):x is number=>typeof x==="number"&&Number.isSafeInteger(x)&&x>=0;
const text=(x:unknown):x is string=>typeof x==="string"&&x.trim().length>0&&!x.includes("\0");
const bool=(x:unknown):x is boolean=>typeof x==="boolean";

// This wrapper closes nested field names deliberately. The host contract
// itself is forward-compatible; CLI input is a small strict public envelope.
// Type checks here are transport shape only, not operation capability/limits.
function isCapability(x:unknown):x is Capability {
  return exactRecord(x,CAP_KEYS) && counter(x.protocolMajor) && text(x.hostVersion) &&
    counter(x.maxNew) && bool(x.preview) && bool(x.undo) && bool(x.writeAuthorized) &&
    Array.isArray(x.operations) && x.operations.length<=4096 &&
    x.operations.every(text) && new Set(x.operations).size===x.operations.length;
}
function isSnapshot(x:unknown):x is Snapshot {
  return exactRecord(x,SNAP_KEYS) && text(x.session) && text(x.document) &&
    counter(x.revision) && counter(x.selectionVersion) && counter(x.planeVersion) &&
    counter(x.selectionCount) && bool(x.selectionEditable) && bool(x.selectionExact);
}

/** JSON.parse is the grammar authority, but silently accepts repeated keys.
 * After validating JSON syntax, scan quoted tokens with object scopes to
 * reject duplicates (including escaped aliases). No alternate value parser.
 */
function assertUniqueKeys(source:string):void {
  const stack: Array<Set<string>|null>=[];
  for(let i=0;i<source.length;i++){
    const ch=source[i];
    if(ch==='"'){
      const start=i++;
      for(;i<source.length;i++){
        if(source[i]==="\\"){i++;continue;}
        if(source[i]==='"')break;
      }
      let j=i+1;
      while(j<source.length&&/\s/u.test(source[j]))j++;
      if(source[j]===":"){
        const current=stack.at(-1);
        if(!current)throw new Error("object key scope");
        const key:unknown=JSON.parse(source.slice(start,i+1));
        if(typeof key!=="string"||current.has(key))throw new Error("duplicate key");
        current.add(key);
      }
    }else if(ch==="{"||ch==="["){
      stack.push(ch==="{"?new Set<string>():null);
      if(stack.length>MAX_DEPTH)throw new Error("depth budget");
    }else if(ch==="}"||ch==="]")stack.pop();
  }
  if(stack.length)throw new Error("unclosed JSON");
}

export function parseJsonStrict(source:string):unknown {
  const value:unknown=JSON.parse(source);
  assertUniqueKeys(source);
  return value;
}

export function runPlanRequest(value:unknown):{output:Envelope;exitCode:number} {
  if(!exactRecord(value,["input","capability","snapshot"])||
    typeof value.input!=="string"||!isCapability(value.capability)||!isSnapshot(value.snapshot)){
    return {output:refuse("invalid_intent","请输入一条不超过 64 KiB 的严格 UTF-8 JSON 请求，包含 input、capability 和 snapshot，且无重复或未知字段。"),exitCode:2};
  }
  try {
    const plan=planLocal(value.input,value.capability,value.snapshot);
    if(plan.kind!=="proposal")return {output:{plan},exitCode:0};
    const summary=checkIntentAgainstContext(plan.intent,value.capability,value.snapshot);
    if(!summary.ok)return {output:refuse(summary.code,summary.message),exitCode:0};
    return {output:{plan,preview:describeArray(plan.intent,summary.value)},exitCode:0};
  }catch{
    return {output:refuse("unknown","本地规划或摘要生成失败，未向宿主提交任何操作。"),exitCode:1};
  }
}

const stringSchema={type:"string",minLength:1};
const counterSchema={type:"integer",minimum:0,maximum:Number.MAX_SAFE_INTEGER};
const boolSchema={type:"boolean"};
const closedObject=(properties:Record<string,unknown>)=>({type:"object",properties,required:Object.keys(properties),additionalProperties:false});
/** Strict transport schema, not a host command inventory. */
export const PLAN_REQUEST_SCHEMA=closedObject({
  input:{type:"string"},
  capability:closedObject({
    protocolMajor:counterSchema,hostVersion:stringSchema,operations:{type:"array",items:stringSchema,maxItems:4096,uniqueItems:true},
    maxNew:counterSchema,preview:boolSchema,undo:boolSchema,writeAuthorized:boolSchema
  }),
  snapshot:closedObject({
    session:stringSchema,document:stringSchema,revision:counterSchema,selectionVersion:counterSchema,
    planeVersion:counterSchema,selectionCount:counterSchema,selectionEditable:boolSchema,selectionExact:boolSchema
  })
});
