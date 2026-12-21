import test from "node:test";
import assert from "node:assert/strict";
import {mkdtempSync,writeFileSync,rmSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {loadPinnedKernel,runKernelMetricCase} from "../../benchmarks/runner/kernel-metrics.ts";
import type {LoadedKernel} from "../../benchmarks/runner/kernel-metrics.ts";

test("M1 cannot label a stub RPC as an actual kernel timing",async()=>{
  let calls=0;
  const fake:LoadedKernel={rpc:()=>{calls++;return "{}"},moduleInstantiationMs:0,hashVerificationMs:0};
  await assert.rejects(runKernelMetricCase(fake,"C1",1,"warm_module_new_scene"),/actual pinned engine/);
  assert.equal(calls,0);
});

test("M1 refuses an unpinned module before executing it",()=>{
  const dir=mkdtempSync(join(tmpdir(),"tomoai-m1-unpinned-"));
  try{
    const js=join(dir,"tomo_kernel_wasm.js");
    writeFileSync(js,"throw Error('must never run this module');");
    writeFileSync(join(dir,"tomo_kernel_wasm_bg.wasm"),"not actual wasm");
    assert.throws(()=>loadPinnedKernel(js),/digest mismatch/);
  }finally{rmSync(dir,{recursive:true,force:true});}
});

const pinnedPath=process.env.TOMOAI_KERNEL_WASM_JS;
test("M1 actual pinned headless C2 reparameterization, zero model and one native commit",{
  skip:pinnedPath?false:"requires explicitly supplied pinned WASM module; no synthetic timing",
},async()=>{
  const engine=loadPinnedKernel(pinnedPath!);
  const row=await runKernelMetricCase(engine,"C2",1,"warm_module_new_scene");
  assert.equal(row.passed,true);
  assert.equal(row.scope,"actual_pinned_wasm_headless_kernel");
  assert.equal(row.counts.sourceObjects,1);
  assert.equal(row.counts.afterObjects,8);
  assert.equal(row.counts.undoneObjects,1);
  assert.equal(row.counts.redoneObjects,8);
  assert.equal(row.counts.previewCalls,2);
  assert.equal(row.counts.commitCalls,1);
  assert.equal(row.counts.newCount,7);
  assert.equal(row.task.modelCalls,0);
  assert.equal(row.task.usage.totalTokens,0);
  assert.equal(row.task.phaseMs.remote,0);
  assert.equal(row.task.phaseMs.user_wait,0);
  assert.equal(row.localOperations.planning.calls,2);
  assert.equal(row.hostMethods.preview.calls,2);
  assert.equal(row.hostMethods.inspectDraft.calls,2);
  assert.equal(row.hostMethods.inspectCommitted.calls,1);
  assert.equal(row.hostMethods.commit.calls,1);
  assert.equal(row.hostMethods.cancel.calls,1);
  assert.ok(Number.isFinite(row.task.durationMs)&&row.task.durationMs>=0);
  assert.ok(row.task.coveredMs<=row.task.durationMs);
  assert.ok(row.firstVerifiedDraftLifecycleMs!==null);
  assert.match(row.qualification,/no actual visible frame/);
  assert.doesNotMatch(JSON.stringify(row),/"C0"|"D1"|"archive":|"previewViews":/); // no raw IDs or geometry
});
