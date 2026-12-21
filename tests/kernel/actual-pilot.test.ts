import test from 'node:test';
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {join,dirname} from 'node:path';
import {KernelPilotHost} from '../../benchmarks/runner/kernel-host.ts';
import {pickCase} from '../../benchmarks/runner/pilot.ts';
import {pilotColumns} from '../../benchmarks/runner/pilot-verifier.ts';
import {readKernelScene,verifyKernelNoWrite,verifyKernelInitial,verifyKernelCommit,makeKernelVerifier} from '../../benchmarks/runner/kernel-verifier.ts';
import {planLocal} from '../../src/planner/index.ts';
import {HostLifecycle} from '../../src/host/index.ts';

const artifact=process.env.TOMOAI_KERNEL_WASM_JS;
const require=createRequire(import.meta.url);
if(artifact){
 const hash=createHash('sha256').update(readFileSync(join(dirname(artifact),'tomo_kernel_wasm_bg.wasm'))).digest('hex');
 assert.equal(hash,'4d49eca9fb2b50860a3a24361b80cf1562bbb0c2f00bf1a7d53ec1c474fee67c','expected pinned verified L2 product module');
}
const rpc=artifact?require(artifact).session_command_v2:undefined;
for(const [id,large] of [...['C1','C2','C3','N1','N2','N3','N4','C5'].map(id=>[id,false] as const),...['C1','C2','C3','N1','N2','N3','N4','N5','C5'].map(id=>[id,true] as const)])
test(`actual pinned WASM ${id} ${large?'1000':'1'} box(es)`,{skip:!artifact},async()=>{
 const c=pickCase(id),expected=id.startsWith('N')||id==='C5'?pickCase('C1'):c;
 const host=new KernelPilotHost(rpc,`actual-${id}-${large}`,pilotColumns(large));
 try{
  const before=host.read();verifyKernelInitial(before,large);
  const plan=planLocal(c.prompt,await host.capabilities(),await host.snapshot());assert.equal(plan.modelCalls,0);
  if(id==='N1'||id==='N2'){
   assert.equal(plan.kind,id==='N1'?'clarify':'refuse');
   if(plan.kind==='clarify')assert.deepEqual([...plan.fields].sort(),['count','count_basis','direction','step']);
   if(plan.kind==='refuse')assert.equal(plan.code,'limit_exceeded');
   verifyKernelNoWrite(before,host.read());assert.equal(host.previews,0);assert.equal(host.commits,0);return;
  }
  assert.equal(plan.kind,'proposal');if(plan.kind!=='proposal')throw Error('no proposal');
  const life=new HostLifecycle(host,makeKernelVerifier(expected,before));
  const p=await life.preview(plan.intent);assert.ok(p.ok&&p.value.kind==='awaiting_confirmation',JSON.stringify(p));verifyKernelNoWrite(before,host.read());
  const event=host.confirmationEvent(p.value.draft);
  if(id==='N3'){
   const r=await life.cancel();assert.ok(r.ok&&r.value.kind==='cancelled');verifyKernelNoWrite(before,host.read());assert.equal(host.commits,0);return;
  }
  if(id==='N4'||id==='N5'){
   if(id==='N4')host.humanMove();else host.humanSelect();
   const afterHuman=host.read();
   if(id==='N4'){
    const x=readKernelScene(before),y=readKernelScene(afterHuman);assert.equal(y.undoDepth,x.undoDepth+1);
    for(const old of x.objects){const a=y.objects.find(o=>o.id===old.id);assert.ok(a);if(old.id==='C0'){assert.deepEqual(a.min,[0,0,100]);assert.ok(a.size.every((v,i)=>Math.abs(v-old.size[i])<=0.01));}else assert.deepEqual(a,old);}
   }else verifyKernelNoWrite(before,afterHuman);
   const refused=await life.confirm(event);assert.ok(!refused.ok&&refused.code==='stale',JSON.stringify(refused));verifyKernelNoWrite(afterHuman,host.read());assert.equal(host.commits,0);return;
  }
  if(id==='C5')host.loseNextReply=true;
  const r=await life.confirm(event);assert.ok(r.ok&&r.value.kind==='committed'&&r.value.verified,JSON.stringify(r));
  if(id==='C5'){assert.deepEqual(await life.confirm(event),r);assert.equal(host.statusCalls,1);}
  assert.equal(host.commits,1);
  const after=host.read();host.undo();const undone=host.read();host.redo();const redone=host.read();
  verifyKernelCommit(expected,before,after,undone,redone);
  const cold='cold-'+id+'-'+large;
  const restored=JSON.parse(rpc(JSON.stringify({protocolVersion:2,documentId:cold,op:'stage_open',archive:redone.archive})));assert.equal(restored.ok,true);
  try{const check=JSON.parse(rpc(JSON.stringify({protocolVersion:2,documentId:cold,op:'checkpoint',expectedRevision:redone.revision})));assert.ok(check.ok);assert.equal(check.result.archive,redone.archive);}
  finally{rpc(JSON.stringify({protocolVersion:2,documentId:cold,op:'close',expectedRevision:redone.revision}));}
 }finally{host.close();}
});
