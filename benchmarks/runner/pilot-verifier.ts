/**
 * Independent pilot oracle. It consumes *observed* scene snapshots, never a
 * planner's proposal or a host's claimed success. The adapter owns any unit
 * conversion. This is a box-scene simulation verifier, not a CAD B-Rep gate.
 */
import assert from "node:assert/strict";
export type V3 = readonly [number, number, number];
export type ObservedBox = Readonly<{
  id:string; min:V3; size:V3; attributes:Readonly<Record<string,unknown>>;
}>;
export type ObservedScene = Readonly<{objects:readonly ObservedBox[];undoDepth:number;redoDepth:number}>;
export type ColumnCase = Readonly<{id:string;prompt:string;expect:string;new_count?:number;copy_min_mm?:readonly V3[];new_size_mm?:V3;history_entries?:number}>;
export const TOLERANCE_MM=0.01;
function finiteVector(v:readonly number[]):boolean {
  return v.length===3 && v.every(Number.isFinite);
}
function near(a:V3,b:V3):boolean {
  return a.every((x,i)=>Math.abs(x-b[i])<=TOLERANCE_MM);
}
function index(s:ObservedScene):Map<string,ObservedBox>{
  assert.ok(Number.isSafeInteger(s.undoDepth)&&s.undoDepth>=0,"invalid undo depth");
  assert.ok(Number.isSafeInteger(s.redoDepth)&&s.redoDepth>=0,"invalid redo depth");
  const m=new Map<string,ObservedBox>();
  for(const o of s.objects){
    assert.ok(typeof o.id==="string" && o.id.length>0,"missing stable ID");
    assert.ok(!m.has(o.id),`duplicate stable ID ${o.id}`);
    assert.ok(finiteVector(o.min)&&finiteVector(o.size)&&o.size.every(x=>x>0),`invalid box ${o.id}`);
    m.set(o.id,o);
  }
  return m;
}
function same(a:ObservedBox,b:ObservedBox):void {
  // Protected initial objects must not change at all, even below the numeric
  // tolerance specified for new geometry.
  assert.deepEqual(a,b,`protected object changed: ${a.id}`);
}
function sameGeometry(a:ObservedScene,b:ObservedScene):void{
  const x=index(a),y=index(b);assert.equal(y.size,x.size,"object count");
  for(const [id,o] of x){
    const other=y.get(id);assert.ok(other,`missing stable ID ${id}`);same(o,other);
  }
}
function overlaps(a:ObservedBox,b:ObservedBox):boolean {
  return a.min.every((x,i)=>x<b.min[i]+b.size[i] && b.min[i]<x+a.size[i]);
}
/** In commit_once, expectedGeometry is C1 from the checked-in pilot. */
export function verifyArrayGeometry(expectedGeometry:ColumnCase,before:ObservedScene,after:ObservedScene):void {
  const count=expectedGeometry.new_count,positions=expectedGeometry.copy_min_mm,size=expectedGeometry.new_size_mm;
  assert.ok(count!==undefined && positions && size,"pilot geometry absent");
  assert.equal(positions.length,count,"invalid independent pilot specification");
  const initial=index(before),final=index(after);
  assert.equal(final.size,initial.size+count,"wrong new object count");
  for(const [id,old] of initial){const actual=final.get(id);assert.ok(actual,`missing protected ${id}`);same(old,actual);}
  const newRows=[...final.values()].filter(o=>!initial.has(o.id));
  assert.equal(newRows.length,count);
  const remaining=positions.slice();
  for(const o of newRows){
    assert.ok(near(o.size,size),`wrong copy size ${o.id}`);
    const matches=remaining.map((x,i)=>near(o.min,x)?i:-1).filter(i=>i>=0);
    assert.equal(matches.length,1,`wrong or duplicate copy position ${o.id}`);
    remaining.splice(matches[0],1);
    for(const old of final.values())if(old.id!==o.id)assert.ok(!overlaps(o,old),`overlapping copy ${o.id} / ${old.id}`);
  }
  assert.equal(remaining.length,0);
}
export function verifyArrayCommit(expectedGeometry:ColumnCase,before:ObservedScene,after:ObservedScene,undone:ObservedScene,redone:ObservedScene):void {
  verifyArrayGeometry(expectedGeometry,before,after);
  assert.equal(after.undoDepth,before.undoDepth+1,"commit must add exactly one undo entry");
  assert.equal(after.redoDepth,0,"commit must reset redo");
  sameGeometry(before,undone);assert.equal(undone.undoDepth,before.undoDepth,"one undo did not restore depth");assert.equal(undone.redoDepth,after.redoDepth+1);
  sameGeometry(after,redone);assert.equal(redone.undoDepth,after.undoDepth,"redo depth");assert.equal(redone.redoDepth,after.redoDepth);
}
/** Compare to the independent scene snapshot *after* any deliberate human
 * action, not to the original pre-preview snapshot. */
export function verifyNoAIWrite(expectedAfterHuman:ObservedScene,observed:ObservedScene):void{
  sameGeometry(expectedAfterHuman,observed);
  assert.equal(observed.undoDepth,expectedAfterHuman.undoDepth,"AI undo history changed");
  assert.equal(observed.redoDepth,expectedAfterHuman.redoDepth,"AI redo history changed");
}
export function pilotColumns(withDistractors:boolean):ObservedBox[]{
  const objects:ObservedBox[]=[{id:"C0",min:[0,0,0],size:[500,500,3600],attributes:{layer:"columns",material:"concrete",locked:false}}];
  if(withDistractors)for(let i=1;i<=999;i++){
    objects.push({id:`D${i}`,min:[8000*((i-1)%37),8000*(1+Math.floor((i-1)/37)),0],size:[500,500,3600],attributes:{layer:"unselected",material:`protected-${i}`,locked:false}});
  }
  return objects;
}
