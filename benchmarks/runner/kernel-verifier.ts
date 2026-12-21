/** Independent bounded box-oracle for the isolated real kernel pilot.
 * Actual checkpoint bytes are authoritative; preview positions are derived
 * display evidence only. No UI, authored-layer or general CAD claim.
 */
import assert from 'node:assert/strict';
import type {VerifyInspection} from '../../src/host/index.ts';
import type {ObservedScene,ObservedBox,ColumnCase,V3} from './pilot-verifier.ts';
import {verifyArrayGeometry,verifyArrayCommit,verifyNoAIWrite,pilotColumns,TOLERANCE_MM} from './pilot-verifier.ts';
import type {KernelObservation} from "./kernel-host.ts";
type Pt={x:number;y:number;z:number}; type Pose={origin:Pt;x_axis:Pt;y_axis:Pt;normal:Pt};
const vec=(p:Pt):number[]=>[p.x,p.y,p.z];
function placed(p:number[],f:Pose):number[]{
 const o=vec(f.origin),x=vec(f.x_axis),y=vec(f.y_axis),z=vec(f.normal);
 assert.ok([...o,...x,...y,...z,...p].every(Number.isFinite));
 assert.deepEqual(x,[1,0,0]);assert.deepEqual(y,[0,1,0]);assert.deepEqual(z,[0,0,1]);
 return p.map((_,i)=>1000*(o[i]+p[0]*x[i]+p[1]*y[i]+p[2]*z[i]));
}
function box(id:string,p:number[][],attributes:Record<string,unknown>):ObservedBox{
 assert.ok(p.length>0&&p.every(q=>q.length===3&&q.every(Number.isFinite)));
 const min=[0,1,2].map(i=>Math.min(...p.map(q=>q[i]))),max=[0,1,2].map(i=>Math.max(...p.map(q=>q[i])));
 const size=max.map((x,i)=>x-min[i]);assert.ok(size.every(x=>x>0));
 return {id,min:min as unknown as V3,size:size as unknown as V3,attributes};
}
export function readKernelScene(o:KernelObservation):ObservedScene{
 const a=JSON.parse(o.archive);assert.ok(['tomo.session-history/1','tomo.session-history/2','tomo.session-history/3','tomo.session-history/4'].includes(a.schema));assert.equal(a.revision,o.revision);assert.equal(a.cursor,o.undoDepth);assert.equal(a.edits.length-a.cursor,o.redoDepth);assert.equal(new Set(a.current).size,a.current.length);
 const objects:ObservedBox[]=a.current.map((i:number)=>{
  assert.ok(Number.isSafeInteger(i)&&i>=0&&i<a.snapshots.length);const s=a.snapshots[i];assert.equal(s.kind,'body');const b=JSON.parse(s.archive);
  assert.equal(b.schema,'tomo.brep/2');assert.equal(b.shells.length,1);assert.equal(b.shells[0].kind,'outer');assert.equal(b.faces.length,6);assert.equal(b.loops.length,6);assert.equal(b.coedges.length,24);assert.equal(b.edges.length,12);assert.equal(b.vertices.length,8);assert.ok(b.faces.every((f:any)=>f.surface.kind==='plane'&&f.inner_loops.length===0));assert.ok(b.edges.every((e:any)=>e.curve.kind==='line'));
  const points=b.vertices.map((v:any)=>placed(vec(v.position),b.placement));const row=box(b.id,points,{archive:s.archive});
  assert.equal(new Set(points.map((p:number[])=>JSON.stringify(p))).size,8);
  const max=[0,1,2].map(j=>Math.max(...points.map((p:number[])=>p[j])));
  assert.ok(points.every((p:number[])=>p.every((n,j)=>n===row.min[j]||n===max[j])));
  return row;
 });assert.equal(new Set(objects.map(x=>x.id)).size,objects.length);return {objects,undoDepth:o.undoDepth,redoDepth:o.redoDepth};
}
export function verifyKernelInitial(o:KernelObservation,withDistractors:boolean):void{
 const actual=readKernelScene(o);const expected=pilotColumns(withDistractors);assert.equal(actual.objects.length,expected.length);
 for(const x of expected){const y=actual.objects.find(v=>v.id===x.id);assert.ok(y);assert.ok(x.min.every((n,i)=>Math.abs(n-y.min[i])<=TOLERANCE_MM));assert.ok(x.size.every((n,i)=>Math.abs(n-y.size[i])<=TOLERANCE_MM));}
}
export function verifyKernelNoWrite(before:KernelObservation,after:KernelObservation):void{
 assert.equal(after.archive,before.archive);verifyNoAIWrite(readKernelScene(before),readKernelScene(after));
}
export function verifyKernelCommit(c:ColumnCase,before:KernelObservation,after:KernelObservation,undone:KernelObservation,redone:KernelObservation):void{
 verifyArrayCommit(c,readKernelScene(before),readKernelScene(after),readKernelScene(undone),readKernelScene(redone));assert.equal(after.revision,before.revision+1);assert.equal(undone.revision,after.revision+1);assert.equal(redone.revision,undone.revision+1);
}
export function makeKernelVerifier(c:ColumnCase,before:KernelObservation):VerifyInspection{
 return (inspection,ctx)=>{
  try{const facts=inspection.facts as {scope:string;committed:KernelObservation;previewViews:any[]};
   const initial=readKernelScene(before);const observed=readKernelScene(facts.committed);
   if(ctx.target.kind==='draft'){
    assert.equal(facts.scope,'kernel-preview-display');verifyKernelNoWrite(before,facts.committed);
    const oldIds=new Set(initial.objects.map(x=>x.id));
    const copies=facts.previewViews.filter(v=>!oldIds.has(v.entityId)).map(v=>{const d=v.display;assert.equal(d.kind,'body');assert.equal(d.status,'ready');return box(v.entityId,d.positions.map((p:number[])=>placed(p,d.placement)),{});});
    verifyArrayGeometry(c,initial,{...initial,objects:[...initial.objects,...copies]});
   }else{
    assert.equal(facts.scope,'kernel-committed');verifyArrayGeometry(c,initial,observed);
    assert.equal(observed.undoDepth,initial.undoDepth+1);assert.equal(observed.redoDepth,0);assert.equal(facts.committed.revision,before.revision+1);const oldIds=new Set(initial.objects.map(x=>x.id));assert.deepEqual(observed.objects.filter(x=>!oldIds.has(x.id)).map(x=>x.id).sort(),[...ctx.target.receipt.created].sort());
   }
   return {ok:true,value:undefined};
  }catch(e){return {ok:false,code:'invalid_intent',message:'Independent checkpoint/display check: '+String(e)};}
 };
}
