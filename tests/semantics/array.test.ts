import test from "node:test";
import assert from "node:assert/strict";
import { checkIntentAgainstContext, countFromBasis } from "../../src/semantics/index.ts";
import { INTENT_SCHEMA, type ArrayIntent, type Capability, type Snapshot } from "../../src/contracts/types.ts";

const intent: ArrayIntent = Object.freeze({
  schema: INTENT_SCHEMA, operation:"array_linear",source:"single_selected_body",
  frame:"world",step_mm:Object.freeze([8000,0,0] as const), total_including_source:8,
});
const cap: Capability = Object.freeze({
  protocolMajor:1, hostVersion:"pilot-0", operations:Object.freeze(["array_linear"]),
  maxNew:256, preview:true, undo:true, writeAuthorized:true,
});
const snapshot: Snapshot = Object.freeze({
  session:"S",document:"D",revision:3,selectionVersion:4,planeVersion:5,
  selectionCount:1,selectionEditable:true,selectionExact:true,
});
function check(i: ArrayIntent = intent, c = cap, s = snapshot) {
  return checkIntentAgainstContext(i,c,s);
}
test("pilot C1 C2 C3 geometry summaries preserve direction and normalize units once",()=>{
  assert.deepEqual(check(),{ok:true,value:{newCount:7,stepM:[8,0,0],lastOffsetM:[56,0,0]}});
  assert.deepEqual(check({...intent,step_mm:[6000,0,0]}),{ok:true,value:{newCount:7,stepM:[6,0,0],lastOffsetM:[42,0,0]}});
  assert.deepEqual(check({...intent,step_mm:[-7500,0,0],total_including_source:5}),{ok:true,value:{newCount:4,stepM:[-7.5,0,0],lastOffsetM:[-30,0,0]}});
  assert.deepEqual(check({...intent,step_mm:[-125.5,250,1000],total_including_source:3}),{ok:true,value:{newCount:2,stepM:[-.1255,.25,1],lastOffsetM:[-.251,.5,2]}});
});
test("count basis cannot infer or round quantity",()=>{
  assert.deepEqual(countFromBasis(8,"total"),{ok:true,value:8});
  assert.deepEqual(countFromBasis(8,"additional"),{ok:true,value:9});
  assert.deepEqual(countFromBasis(1,"additional"),{ok:true,value:2});
  for (const n of [0,-1,1.1,NaN,Infinity,Number.MAX_SAFE_INTEGER+1]) {
    assert.equal(countFromBasis(n,"additional").ok,false);
  }
  assert.equal(countFromBasis(1,"total").ok,false);
  assert.equal(countFromBasis(Number.MAX_SAFE_INTEGER,"additional").ok,false);
  assert.equal(countFromBasis(8,"unknown" as "total").ok,false);
});
test("pilot N2 and narrower host capacity refuse without clipping",()=>{
  assert.equal(check({...intent,total_including_source:257}).ok,true);
  assert.equal(check({...intent,total_including_source:258}).ok,false);
  assert.equal(check({...intent,total_including_source:258},{...cap,maxNew:999}).ok,false);
  assert.equal(check(intent,{...cap,maxNew:6}).ok,false);
  assert.equal(check(intent,{...cap,maxNew:7}).ok,true);
  assert.equal(check({...intent,total_including_source:2},{...cap,maxNew:0}).ok,false);
  const n=check({...intent,total_including_source:258});
  assert.ok(!n.ok && n.code==="limit_exceeded");
});
test("unknown or incomplete capability and unauthorized write are refused",()=>{
  const cases: Array<[Partial<Capability>,string]> = [
    [{protocolMajor:2},"incompatible_host"],[{hostVersion:""},"incompatible_host"],
    [{maxNew:NaN},"incompatible_host"],[{maxNew:1.5},"incompatible_host"],
    [{operations:[]},"unsupported"],[{preview:false},"incompatible_host"],[{undo:false},"incompatible_host"],
    [{writeAuthorized:false},"write_not_authorized"],
  ];
  for(const [c,code] of cases) {
    const r=check(intent,{...cap,...c});assert.ok(!r.ok && r.code===code);
  }
});
test("snapshot must bind single exact editable selection and safe versions",()=>{
  const cases: Array<[Partial<Snapshot>,string]> = [
    [{selectionCount:0},"selection_required"],[{selectionCount:2},"selection_required"],
    [{selectionEditable:false},"selection_locked"],[{selectionExact:false},"unsupported"],
    [{revision:-1},"incompatible_host"],[{selectionVersion:1.5},"incompatible_host"],[{planeVersion:Infinity},"incompatible_host"],
    [{document:" "},"incompatible_host"],[{session:""},"incompatible_host"],
  ];
  for(const [s,code] of cases){
    const r=check(intent,cap,{...snapshot,...s});assert.ok(!r.ok && r.code===code);
  }
});
test("malformed intent/vector and unsafe arithmetic fail closed",()=>{
  const invalids = [
    {...intent,schema:"other"},{...intent,operation:"move"},{...intent,source:"all"},
    {...intent,frame:"local"},{...intent,total_including_source:NaN},
    {...intent,step_mm:[0,0,0]},{...intent,step_mm:[NaN,0,0]},
    {...intent,step_mm:[Infinity,0,0]},{...intent,step_mm:[1,0]},
    {...intent,step_mm:[Number.MIN_VALUE,0,0]},
    {...intent,step_mm:[Number.MAX_SAFE_INTEGER,0,0]},
    {...intent,step_mm:[1e300,0,0]},
  ];
  for(const i of invalids) assert.equal(check(i as ArrayIntent).ok,false);
});

test("semantic admission rejects forged IDs and confirmation even after a TypeScript cast",()=>{
  for(const extra of [{object_id:"C0"}, {confirmed:true}, {lease:"forged"}, {objectIds:["C0"]}]) {
    const forged = {...intent,...extra} as ArrayIntent;
    const result = check(forged);
    assert.ok(!result.ok && result.code === "invalid_intent");
  }
  let getterCalled=false;
  const withGetter={...intent};
  Object.defineProperty(withGetter,"step_mm",{enumerable:true,get(){getterCalled=true;return [8000,0,0]}});
  assert.equal(check(withGetter).ok,false);
  assert.equal(getterCalled,false);
});
