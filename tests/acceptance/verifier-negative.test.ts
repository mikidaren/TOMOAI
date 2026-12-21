import test from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {pilotColumns,verifyArrayCommit,verifyNoAIWrite} from "../../benchmarks/runner/pilot-verifier.ts";
import type {ObservedScene,ObservedBox,ColumnCase} from "../../benchmarks/runner/pilot-verifier.ts";
const pilot=JSON.parse(readFileSync(new URL("../../benchmarks/pilot/TOMO-AI-pilot.json",import.meta.url),"utf8"));
const c1=pilot.cases.find((x:ColumnCase)=>x.id==="C1") as ColumnCase;
const scene=(objects:ObservedBox[],undoDepth:number,redoDepth:number):ObservedScene=>({objects,undoDepth,redoDepth});
function independentFixture(){
 const initial=pilotColumns(true);
 const copies=c1.copy_min_mm!.map((min,i)=>({id:`copy-${i}`,min,size:c1.new_size_mm!,attributes:{layer:"columns"}}));
 const before=scene(initial,0,0),after=scene(initial.concat(copies),1,0),undone=scene(initial,0,1),redone=scene(initial.concat(copies),1,0);
 return {initial,copies,before,after,undone,redone};
}
test("oracle accepts explicit independent verifier calibration fixture only",()=>{
 const {before,after,undone,redone}=independentFixture();
 verifyArrayCommit(c1,before,after,undone,redone);
 verifyNoAIWrite(before,before);
});
test("oracle rejects missing copy, reversed direction, duplicate copy ID and overlapping copy",()=>{
 const {initial,copies,before,undone,redone}=independentFixture();
 for(const mutated of [copies.slice(1),copies.map(o=>({...o,min:[-o.min[0],o.min[1],o.min[2]] as const})),copies.map((o,i)=>i===1?{...o,id:copies[0].id}:o),copies.map((o,i)=>i===1?{...o,min:copies[0].min}:o)]){
  assert.throws(()=>verifyArrayCommit(c1,before,scene(initial.concat(mutated),1,0),undone,redone));
 }
});
test("oracle rejects duplicate history and mutated protected object even sub-tolerance",()=>{
 const {initial,copies,before,after,undone,redone}=independentFixture();
 assert.throws(()=>verifyArrayCommit(c1,before,{...after,undoDepth:2},undone,redone),/exactly one undo/);
 const changed=initial.map((o,i)=>i===999?{...o,min:[o.min[0]+0.001,o.min[1],o.min[2]] as const}:o);
 assert.throws(()=>verifyArrayCommit(c1,before,scene(changed.concat(copies),1,0),undone,redone),/protected object changed/);
 assert.throws(()=>verifyArrayCommit(c1,before,after,scene(initial,1,1),redone),/undo did not restore/);
 assert.throws(()=>verifyNoAIWrite(before,{...before,undoDepth:1}),/history changed/);
});
test("stale oracle preserves independent human change, rejects rollback or any AI after it",()=>{
 const {initial,copies,before}=independentFixture();
 const moved=initial.map((o,i)=>i===0?{...o,min:[0,0,100] as const}:o);
 const human=scene(moved,1,0);
 verifyNoAIWrite(human,human);
 assert.throws(()=>verifyNoAIWrite(human,before));
 assert.throws(()=>verifyNoAIWrite(human,scene(moved.concat(copies),2,0)));
});
