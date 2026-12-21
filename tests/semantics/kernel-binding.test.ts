import test from "node:test";
import assert from "node:assert/strict";
import {bindKernelArray} from "../../src/host/kernel-array-binding.ts";
import {INTENT_SCHEMA,type ArrayIntent,type Capability,type Snapshot} from "../../src/contracts/types.ts";

const intent:ArrayIntent={schema:INTENT_SCHEMA,operation:"array_linear",source:"single_selected_body",frame:"world",step_mm:[8000,0,0],total_including_source:8};
const cap:Capability={protocolMajor:1,hostVersion:"actual-kernel",operations:["array_linear"],maxNew:256,preview:true,undo:true,writeAuthorized:true};
const snapshot:Snapshot={session:"s",document:"d",revision:1,selectionVersion:2,planeVersion:3,selectionCount:1,selectionEditable:true,selectionExact:true};
const ids=Array.from({length:7},(_,i)=>`host/body-${i+1}`);
test("actual Rust ArrayLinear wire, caller ID order and single metre conversion",()=>{
  const source="host/source";
  const local=ids.slice();
  const result=bindKernelArray(intent,cap,snapshot,source,local);
  assert.ok(result.ok);
  assert.deepEqual(result.value,{type:"array_linear",body:source,new_bodies:ids,world_step:{x:8,y:0,z:0}});
  assert.deepEqual(JSON.parse(JSON.stringify(result.value)),result.value);
  local[0]="changed";
  assert.equal(result.value.new_bodies[0],ids[0]);
  assert.ok(Object.isFrozen(result.value)&&Object.isFrozen(result.value.world_step)&&Object.isFrozen(result.value.new_bodies));
  const reverse=bindKernelArray({...intent,step_mm:[-7500,0,0],total_including_source:5},cap,snapshot,"源柱",["a","b","c","d"]);
  assert.ok(reverse.ok);
  assert.deepEqual(reverse.value.world_step,{x:-7.5,y:0,z:0});
  const changed=bindKernelArray({...intent,step_mm:[6000,0,0]},cap,snapshot,source,ids);
  assert.ok(changed.ok);
  assert.deepEqual(changed.value.world_step,{x:6,y:0,z:0});
});
test("binder uses existing proposal and live capability checks before constructing command",()=>{
  const cases=[
    [{...intent,body:"model-supplied"},cap,snapshot,"invalid_intent"],
    [{...intent,confirmed:true},cap,snapshot,"invalid_intent"],
    [{...intent,total_including_source:258},cap,snapshot,"limit_exceeded"],
    [intent,{...cap,maxNew:6},snapshot,"limit_exceeded"],
    [intent,{...cap,writeAuthorized:false},snapshot,"write_not_authorized"],
    [intent,{...cap,protocolMajor:2},snapshot,"incompatible_host"],
    [intent,cap,{...snapshot,selectionCount:2},"selection_required"],
    [intent,cap,{...snapshot,selectionEditable:false},"selection_locked"],
    [intent,cap,{...snapshot,selectionExact:false},"unsupported"],
  ] as const;
  for(const [i,c,s,code] of cases){
    const r=bindKernelArray(i,c,s,"source",ids);
    assert.ok(!r.ok && r.code===code);
  }
});
test("no invented, duplicate, source-colliding or malformed IDs",()=>{
  const invalidSource=[""," ","\u0085","source\n","\uD800","㐀".repeat(1400)];
  for(const s of invalidSource) assert.equal(bindKernelArray(intent,cap,snapshot,s,ids).ok,false);
  for(const output of [
    ids.slice(0,6), [...ids,"too-many"], [],
    ["source",...ids.slice(1)], [ids[1],...ids.slice(1)],
    ["",...ids.slice(1)], ["bad\u0000",...ids.slice(1)],
    Array(7),
  ]) assert.equal(bindKernelArray(intent,cap,snapshot,"source",output).ok,false);
  let invoked=false;
  const getter=ids.slice();
  Object.defineProperty(getter,"0",{enumerable:true,get(){invoked=true;return "getter"}});
  assert.equal(bindKernelArray(intent,cap,snapshot,"source",getter).ok,false);
  assert.equal(invoked,false);
  const extra=Object.assign(ids.slice(),{confirmation:true});
  assert.equal(bindKernelArray(intent,cap,snapshot,"source",extra).ok,false);
});
test("exact host and pilot count bounds; no clipping",()=>{
  const more=Array.from({length:256},(_,i)=>`new-${i}`);
  const atMax=bindKernelArray({...intent,total_including_source:257},cap,snapshot,"source",more);
  assert.ok(atMax.ok);
  assert.deepEqual(atMax.value.new_bodies,more);
  assert.equal(bindKernelArray({...intent,total_including_source:257},cap,snapshot,"source",more.slice(1)).ok,false);
  assert.equal(bindKernelArray({...intent,total_including_source:258},{...cap,maxNew:300},snapshot,"source",[...more,"extra"]).ok,false);
});
