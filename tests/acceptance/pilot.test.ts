import test from "node:test";
import assert from "node:assert/strict";
import {runPilotCase} from "../../benchmarks/runner/pilot.ts";
for(const id of ["C1","C2","C3","N1","N2","N3","N4","N5","C5"]){
 test(`offline simulated pilot ${id}, original 1000-object scene`,async()=>{
  const got=await runPilotCase(id);
  const expected:Record<string,string>={C1:"commit",C2:"commit",C3:"commit",N1:"clarify",N2:"refuse",N3:"cancel",N4:"stale",N5:"stale",C5:"commit_once"};
  assert.equal(got.outcome,expected[id]);assert.equal(got.modelCalls,0);
 });
}
for(const id of ["C1","C2","C3"]){
 test(`offline simulated pilot ${id}, one-object control`,async()=>{assert.equal((await runPilotCase(id,false)).outcome,"commit");});
}
for(const fault of ["wrong_count","wrong_direction"] as const){
 test(`injected ${fault} preview rejected independently before writes`,async()=>{assert.equal((await runPilotCase("C1",true,fault)).outcome,"independent_preview_rejected");});
}
test("injected duplicate history not reported verified after bad simulated write",async()=>{assert.equal((await runPilotCase("C1",true,"duplicate_history")).outcome,"independent_commit_rejected_after_write");});
