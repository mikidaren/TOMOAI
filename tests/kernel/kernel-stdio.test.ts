import test from "node:test";
import assert from "node:assert/strict";
import {spawnSync} from "node:child_process";
import {mkdtempSync,rmSync,writeFileSync} from "node:fs";
import {join} from "node:path";
import {tmpdir} from "node:os";
import {fileURLToPath} from "node:url";
import {decodeFixtureRequest,MAX_REQUEST_BYTES,MAX_RESPONSE_BYTES} from "../../benchmarks/runner/kernel-stdio.ts";

const script=fileURLToPath(new URL("../../benchmarks/runner/kernel-stdio.ts",import.meta.url));
const frame=(id:number,op:string,args:unknown={})=>JSON.stringify({version:1,id,op,args});
test("test-only NDJSON envelope is correlated, bounded and duplicate-key safe",()=>{
  assert.deepEqual(decodeFixtureRequest(Buffer.from(frame(1,"read")),1),{version:1,id:1,op:"read",args:{}});
  for(const malformed of [
    '{"version":1,"id":1,"op":"read","op":"commit","args":{}}',
    '{"version":1,"id":1,"op":"read","\u006fp":"read","args":{}}',
    '{"version":1,"id":1,"op":"preview","args":{"binding":{"revision":1,"revision":2}}}',
    '{"version":2,"id":1,"op":"read","args":{}}',
    '{"version":1,"id":2,"op":"read","args":{}}',
    '{"version":1,"id":1,"op":"read","args":[]}',
    '{"version":1,"id":1,"op":"read","args":{},"prompt":"never pass this"}',
    '{"version":1,"id":1,"op":"read","args":{}',
    '{"version":1,"id":1,"op":"read","args":{}}{}',
    '{"version":1,"id":1,"op":"Read","args":{}}',
    '{"version":1,"id":1,"op":"read","args":{"nested":'+ "[".repeat(70)+"0"+"]".repeat(70)+"}}",
  ])assert.throws(()=>decodeFixtureRequest(Buffer.from(malformed),1));
  assert.throws(()=>decodeFixtureRequest(Buffer.alloc(MAX_REQUEST_BYTES,32),1));
  assert.throws(()=>decodeFixtureRequest(Buffer.from([0xff,0xfe]),1));
  assert.equal(MAX_REQUEST_BYTES,65536);
  assert.equal(MAX_RESPONSE_BYTES,67108864);
});

test("wrong pinned module and arbitrary fixture argv die before stdout/host execution",()=>{
  const dir=mkdtempSync(join(tmpdir(),"tomoai-kernel-stdio-unpinned-"));
  try{
    const js=join(dir,"tomo_kernel_wasm.js");
    writeFileSync(js,"console.log('must never run');");
    writeFileSync(join(dir,"tomo_kernel_wasm_bg.wasm"),"not WASM");
    const env={...process.env,TOMOAI_KERNEL_WASM_JS:js};
    const badPin=spawnSync(process.execPath,[script,"--scene-size","1"],{env,input:frame(1,"read")+"\n",encoding:"utf8",timeout:5000});
    assert.notEqual(badPin.status,0);
    assert.equal(badPin.stdout,"");
    const badArg=spawnSync(process.execPath,[script,"--scene-size","2"],{env,input:"",encoding:"utf8",timeout:5000});
    assert.notEqual(badArg.status,0);
    assert.equal(badArg.stdout,"");
  }finally{rmSync(dir,{recursive:true,force:true});}
});

const pinned=process.env.TOMOAI_KERNEL_WASM_JS;
test("actual pinned fixture: unsupported/malformed operations cannot change real checkpoint",{
  skip:pinned?false:"requires explicitly supplied pinned product WASM; Rust bridge integration follows",
},()=>{
  const requests=[
    frame(1,"read"),
    frame(2,"execute",{command:{type:"remove",entity:"C0"}}),
    frame(3,"human_move",{id:"C0",mm:[900,0,0]}),
    frame(4,"preview",{intent:{},binding:{},rawGeometry:[0,0,0]}),
    frame(5,"set_faults",{loseNextReply:false,statusUnavailable:false,extra:true}),
    frame(6,"read"),
  ];
  const r=spawnSync(process.execPath,[script,"--scene-size","1"],{
    env:{...process.env,TOMOAI_KERNEL_WASM_JS:pinned!},input:requests.join("\n")+"\n",
    encoding:"utf8",timeout:30000,maxBuffer:MAX_RESPONSE_BYTES});
  assert.equal(r.status,0);
  assert.equal(r.stderr,"");
  const replies=r.stdout.trim().split("\n").map(s=>JSON.parse(s));
  assert.equal(replies.length,requests.length);
  assert.deepEqual(replies.map(r=>r.id),[1,2,3,4,5,6]);
  assert.ok(replies.every(r=>r.version===1));
  assert.ok(replies[0].ok&&replies[5].ok);
  assert.equal(replies[1].error.code,"unsupported");
  for(const i of [2,3,4])assert.equal(replies[i].error.code,"invalid_intent");
  assert.equal(replies[0].value.archive,replies[5].value.archive);
  assert.equal(replies[0].value.revision,replies[5].value.revision);
  assert.equal(replies[0].value.undoDepth,replies[5].value.undoDepth);
});

test("actual pinned move fixture uses actual preview, binding, confirmation and atomic history",{
  skip:pinned?false:"requires pinned product WASM",
},()=>{
  const doc="tomoai-kernel-stdio-1",binding={session:doc,document:doc,revision:1,selectionVersion:0,planeVersion:0,selectionCount:1,selectionEditable:true,selectionExact:true};
  const intent={schema:"tomoai.intent/1",operation:"move",source:"single_selected_body",frame:"world",delta_mm:[600,0,0]};
  const array={schema:"tomoai.intent/1",operation:"array_linear",source:"single_selected_body",frame:"world",step_mm:[8000,0,0],total_including_source:2};
  const d={id:"draft-1",binding,intent,selectedBodyId:"C0"},wrong={...d,selectedBodyId:"D1"};
  const confirm={requestId:"fixture-request-3",draftId:d.id};
  const committed={requestId:confirm.requestId,session:doc,document:doc,baseRevision:1,revision:2,historyId:"fixture-revision-2",created:[],updated:["C0"],removed:[]};
  const requests=[
    ["capabilities",{}],["read",{}],["preview",{intent:array,binding}],
    ["preview",{intent:{...intent,body:"C0"},binding}],
    ["preview",{intent,binding}],
    ["inspect",{target:{kind:"draft",draft:wrong}}],
    ["cancel",{draft:wrong}],
    ["authorize",{draft:wrong,event:{token:"fixture-local-event-2"}}],
    ["commit",{draft:wrong,confirmation:confirm}],
    ["inspect",{target:{kind:"draft",draft:d}}],
    ["confirmation_event",{draft:d}],
    ["authorize",{draft:d,event:{token:"fixture-local-event-2"}}],
    ["commit",{draft:d,confirmation:confirm}],
    ["read",{}],["inspect",{target:{kind:"committed",receipt:{...committed,updated:["D1"]}}}],
    ["inspect",{target:{kind:"committed",receipt:committed}}],["undo",{}],["read",{}],["redo",{}],["read",{}],
  ] as const;
  const r=spawnSync(process.execPath,[script,"--scene-size","1","--operation","move"],{
    env:{...process.env,TOMOAI_KERNEL_WASM_JS:pinned!},input:requests.map(([op,args],i)=>frame(i+1,op,args)).join("\n")+"\n",
    encoding:"utf8",timeout:30000,maxBuffer:MAX_RESPONSE_BYTES});
  assert.equal(r.status,0,r.stderr);assert.equal(r.stderr,"");
  const replies=r.stdout.trim().split("\n").map(s=>JSON.parse(s));assert.equal(replies.length,requests.length);
  assert.deepEqual(replies[0].value.operations,["move"]);
  const before=replies[1].value;
  assert.equal(replies[2].error.code,"unsupported");assert.equal(replies[3].error.code,"invalid_intent");
  assert.deepEqual(replies[4].value,d);
  for(const i of [5,6,7])assert.equal(replies[i].error.code,"stale");
  assert.equal(replies[8].value.kind,"rejected");
  const preview=replies[9].value.facts;assert.equal(preview.committed.archive,before.archive);
  assert.equal(preview.previewViews.length,1);assert.equal(preview.previewViews[0].entityId,"C0");
  assert.equal(preview.previewViews[0].display.placement.origin.x,.6);
  assert.equal(replies[10].value.token,"fixture-local-event-2");assert.deepEqual(replies[11].value,confirm);
  const receipt=replies[12].value.receipt;assert.equal(replies[12].value.kind,"committed");
  assert.deepEqual(receipt.updated,["C0"]);assert.deepEqual(receipt.created,[]);assert.deepEqual(receipt.removed,[]);
  const after=replies[13].value,undone=replies[17].value,redone=replies[19].value;
  assert.equal(replies[14].error.code,"stale");assert.equal(replies[15].value.facts.committed.archive,after.archive);
  const body=(o:any)=>{const a=JSON.parse(o.archive);assert.equal(a.current.length,1);return JSON.parse(a.snapshots[a.current[0]].archive);};
  const expected=body(before);expected.placement.origin.x=.6;
  assert.deepEqual(body(after),expected);assert.deepEqual(body(undone),body(before));assert.deepEqual(body(redone),body(after));
  assert.deepEqual([before.undoDepth,after.undoDepth,undone.undoDepth,redone.undoDepth],[1,2,1,2]);
  assert.deepEqual([before.revision,after.revision,undone.revision,redone.revision],[1,2,3,4]);
});
