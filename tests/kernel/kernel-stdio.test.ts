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
