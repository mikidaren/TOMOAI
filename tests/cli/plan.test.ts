import test from "node:test";
import assert from "node:assert/strict";
import {spawnSync} from "node:child_process";
import {fileURLToPath} from "node:url";
import {planLocal, checkIntentAgainstContext, describeArray} from "../../src/index.ts";

const entry=fileURLToPath(new URL("../../src/cli/plan.ts",import.meta.url));
const capability={protocolMajor:1,hostVersion:"pilot",operations:["array_linear"],maxNew:256,preview:true,undo:true,writeAuthorized:true};
const snapshot={session:"PRIVATE-SESSION-TEST",document:"PRIVATE-DOC-TEST",revision:1,selectionVersion:2,planeVersion:3,selectionCount:1,selectionEditable:true,selectionExact:true};
const input="将选中的柱沿世界 +X 方向等距排列，中心距 8 米，含原柱共 8 根。";
const req={input,capability,snapshot};
function run(raw:string|Buffer,args:string[]=[]){
  const p=spawnSync(process.execPath,[entry,...args],{input:raw,encoding:"utf8",timeout:5000});
  assert.equal(p.error,undefined);assert.equal(p.signal,null);
  assert.equal(p.stderr,"");
  assert.equal(p.stdout.trim().split("\n").length,1);
  return {status:p.status,output:JSON.parse(p.stdout),raw:p.stdout};
}
function valid(request:typeof req){
  const p=run(JSON.stringify(request));
  assert.equal(p.status,0);
  const expected=planLocal(request.input,request.capability,request.snapshot);
  assert.deepEqual(p.output.plan,expected);
  if(expected.kind==="proposal"){
    const s=checkIntentAgainstContext(expected.intent,request.capability,request.snapshot);
    assert.equal(s.ok,true);
    if(!s.ok)throw Error("unexpected context refusal");
    assert.deepEqual(p.output,{plan:expected,preview:describeArray(expected.intent,s.value)});
  }else{
    assert.deepEqual(p.output,{plan:expected});
  }
  assert.equal(p.output.plan.modelCalls,0);
  assert.ok(!p.raw.includes(snapshot.session)&&!p.raw.includes(snapshot.document));
  return p.output;
}
test("actual CLI process C1 outputs only local intent and descriptive preview",()=>{
  const r=valid(req);assert.equal(r.plan.kind,"proposal");
  assert.equal(r.preview.newCount,7);assert.deepEqual(r.preview.lastOffsetM,[56,0,0]);
  assert.equal(r.preview.keepSource,true);assert.match(r.preview.text,/尚未提交/u);
});
test("actual CLI C2/C3 and English signed additional-count variant",()=>{
  for(const [prompt,last] of [
    ["将选中的柱沿世界 +X 方向等距排列，中心距 6 米，含原柱共 8 根。",[42,0,0]],
    ["将选中的柱沿世界 −X 方向等距排列，中心距 7.5 米，含原柱共 5 根。",[-30,0,0]],
    ["Array the selected column along world -Y at 4500 mm spacing, add 3 additional copies.",[0,-13.5,0]],
  ] as const){const r=valid({...req,input:prompt});assert.deepEqual(r.preview.lastOffsetM,last);}
});
test("actual CLI preserves all non-proposal routing, no preview or model calls",()=>{
  assert.equal(valid({...req,input:"把选中的柱排一排。"}).plan.kind,"clarify");
  assert.equal(valid({...req,input:"你好，今天怎么样？"}).plan.kind,"unrecognized");
  assert.equal(valid({...req,input:"将选中的柱沿世界 +X 按 8 米中心距排成含原柱共 258 根。"}).plan.code,"limit_exceeded");
  assert.equal(valid({...req,capability:{...capability,writeAuthorized:false}}).plan.code,"write_not_authorized");
  assert.equal(valid({...req,snapshot:{...snapshot,selectionCount:0}}).plan.code,"selection_required");
});
test("actual CLI invalid/unknown/duplicate fields and invalid UTF8 fail closed",()=>{
  const malformed=[
    "not JSON",
    "null",
    JSON.stringify({...req,confirmation:true}),
    JSON.stringify({...req,capability:{...capability,write: true}}),
    JSON.stringify({...req,snapshot:{...snapshot,objectId:"ID"}}),
    JSON.stringify({...req,snapshot:{...snapshot,selectionCount:"1"}}),
    '{"input":"x","inpu\\u0074":"y","capability":'+JSON.stringify(capability)+',"snapshot":'+JSON.stringify(snapshot)+'}',
    JSON.stringify(req).replace('"maxNew":256','"maxNew":256,"maxNew":1'),
    Buffer.from([0xff,0xfe,0xfd]),
    JSON.stringify({...req,input:"x".repeat(70_000)}),
  ];
  for(const raw of malformed){
    const p=run(raw);assert.equal(p.status,2);
    assert.deepEqual(Object.keys(p.output),["plan"]);
    assert.equal(p.output.plan.kind,"refuse");assert.equal(p.output.plan.code,"invalid_intent");
    assert.equal(p.output.plan.modelCalls,0);
    assert.ok(!p.raw.includes(snapshot.session)&&!p.raw.includes(snapshot.document));
  }
  assert.equal(run(JSON.stringify(req),["--write"]).status,2);
});
