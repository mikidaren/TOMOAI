import test from "node:test";
import assert from "node:assert/strict";
import {spawnSync} from "node:child_process";
import {fileURLToPath} from "node:url";
const script=fileURLToPath(new URL("../../benchmarks/runner/kernel-reopen.ts",import.meta.url));
const pin=process.env.TOMOAI_KERNEL_WASM_JS;
const maxBuffer=64*1024*1024;
function run(args:string[],input?:string){
  return spawnSync(process.execPath,[script,...args],{input,encoding:"utf8",env:process.env,timeout:180000,maxBuffer});
}
for(const sceneSize of [1,1000] as const)for(const c of ["C1","C4"] as const){
  test(`fresh independent process actual pinned checkpoint ${c}/${sceneSize}`,{skip:!pin?"requires pinned product WASM":false},()=>{
    const source=run(["generate",c,String(sceneSize)]);assert.equal(source.status,0,source.stderr);
    const fixture=JSON.parse(source.stdout);assert.equal(source.pid,fixture.sourcePid);
    const cold=run(["reopen"],source.stdout);assert.equal(cold.status,0,cold.stderr);
    const r=JSON.parse(cold.stdout);assert.equal(cold.pid,r.reopenPid);assert.notEqual(r.sourcePid,r.reopenPid);
    assert.equal(r.coldCheckpointByteExact,true);assert.equal(r.oldDocumentCode,"documentNotOpen");assert.equal(r.staleLeaseCode,"stalePreview");
    const n=sceneSize+(c==="C1"?7:0);
    assert.deepEqual(r.bodyCounts,[sceneSize,n,sceneSize,n]);assert.deepEqual(r.historyCursor,[sceneSize,sceneSize+1,sceneSize,sceneSize+1]);
    assert.deepEqual(r.revisions,[sceneSize,sceneSize+1,sceneSize+2,sceneSize+3]);assert.equal(r.protectedBodies,sceneSize-(c==="C4"?1:0));
    assert.equal(r.durableRequestLedger,null);assert.equal(r.liveUi,null);
    if(sceneSize===1&&c==="C4"){
      // Deliberately mislabeled/corrupted fixture and stale source identity
      // are not admitted even though input is still legal JSON.
      const mismatched=run(["reopen"],JSON.stringify({...fixture,case:"C1"}));assert.notEqual(mismatched.status,0);assert.equal(mismatched.stdout,"");
      const badLease=run(["reopen"],JSON.stringify({...fixture,lease:{...fixture.lease,session:"other-document"}}));assert.notEqual(badLease.status,0);assert.equal(badLease.stdout,"");
    }
  });
}
test("cold carrier rejects arbitrary arguments before output",()=>{
  const bad=run(["generate","anything","2"]);assert.notEqual(bad.status,0);assert.equal(bad.stdout,"");
});
