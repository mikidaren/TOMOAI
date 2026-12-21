import test from "node:test";
import assert from "node:assert/strict";
import {spawnSync} from "node:child_process";
import {fileURLToPath} from "node:url";
import {planLocal} from "../../src/index.ts";

const entry=fileURLToPath(new URL("../../src/mcp/plan.ts",import.meta.url));
const capability={protocolMajor:1,hostVersion:"pilot",operations:["array_linear"],maxNew:256,preview:true,undo:true,writeAuthorized:true};
const snapshot={session:"private-session",document:"private-doc",revision:0,selectionVersion:1,planeVersion:1,selectionCount:1,selectionEditable:true,selectionExact:true};
const input="将选中的柱沿世界 +X 方向等距排列，中心距 8 米，含原柱共 8 根。";
const args={input,capability,snapshot};
const rpc=(id:number,method:string,params?:unknown)=>({jsonrpc:"2.0",id,method,...(params===undefined?{}:{params})});
const handshake=[rpc(1,"initialize",{protocolVersion:"2025-11-25",capabilities:{},clientInfo:{name:"test",version:"1"}}),{jsonrpc:"2.0",method:"notifications/initialized"}];
const call=(id:number,a:unknown=args,name="tomoai_plan")=>rpc(id,"tools/call",{name,arguments:a});
function run(rows:unknown[]){
  const p=spawnSync(process.execPath,[entry],{input:rows.map(r=>typeof r==="string"?r:JSON.stringify(r)).join("\n")+"\n",encoding:"utf8",timeout:5000});
  assert.equal(p.error,undefined);assert.equal(p.status,0);assert.equal(p.stderr,"");
  assert.ok(!p.stdout.includes(snapshot.session)&&!p.stdout.includes(snapshot.document));
  return p.stdout.trim().split("\n").map(s=>JSON.parse(s));
}
test("actual MCP stdio lifecycle and one read-only offline planner tool",()=>{
  const [init,list,r]=run([...handshake,rpc(2,"tools/list"),call(3)]);
  assert.equal(init.result.protocolVersion,"2025-11-25");
  assert.deepEqual(init.result.capabilities,{tools:{listChanged:false}});
  assert.equal(list.result.tools.length,1);const t=list.result.tools[0];
  assert.equal(t.name,"tomoai_plan");assert.equal(t.annotations.readOnlyHint,true);
  assert.equal(t.inputSchema.additionalProperties,false);
  const out=JSON.parse(r.result.content[0].text);assert.deepEqual(out.plan,planLocal(input,capability,snapshot));
  assert.equal(out.plan.modelCalls,0);assert.deepEqual(out.preview.lastOffsetM,[56,0,0]);
  assert.equal(out.preview.keepSource,true);
});
test("actual MCP preserves refusal/clarify/unrecognized; no write method or unknown tool",()=>{
  const rows=run([...handshake,call(2,{...args,input:"把选中的柱排一排。"}),
    call(3,{...args,capability:{...capability,writeAuthorized:false}}),
    call(4,{...args,input:"你好"}),call(5,args,"commit"),rpc(6,"execute",{}),rpc(7,"tools/list")]);
  assert.equal(rows[1].result.isError,false);
  assert.deepEqual(JSON.parse(rows[1].result.content[0].text).plan.fields,["direction","step","count","count_basis"]);
  assert.equal(JSON.parse(rows[2].result.content[0].text).plan.code,"write_not_authorized");
  assert.equal(JSON.parse(rows[3].result.content[0].text).plan.kind,"unrecognized");
  assert.equal(rows[4].error.code,-32602);assert.equal(rows[5].error.code,-32601);
  assert.equal(rows[6].result.tools.length,1);
});
test("actual MCP validates lifecycle, JSON-RPC, duplicate keys and strict args",()=>{
  const rows=run([rpc(99,"tools/list"),...handshake,call(2,{...args,objectId:"fake"}),call(3,{...args,snapshot:{...snapshot,objectId:"fake"}}),
    '{"jsonrpc":"2.0","id":4,"method":"ping","method":"tools/list"}',
    "not json",rpc(5,"ping"),rpc(6,"tools/list")]);
  assert.equal(rows[0].error.code,-32002);assert.equal(rows[2].error.code,-32602);assert.equal(rows[3].error.code,-32602);
  assert.equal(rows[4].error.code,-32700);assert.equal(rows[5].error.code,-32700);
  assert.deepEqual(rows[6].result,{});assert.equal(rows[7].result.tools.length,1);
});
test("actual MCP stops oversized or unterminated frames without running a tool",()=>{
  const over=spawnSync(process.execPath,[entry],{input:"x".repeat(65_537)+"\n",encoding:"utf8",timeout:5000});
  assert.equal(over.status,2);assert.equal(over.stderr,"");assert.equal(JSON.parse(over.stdout).error.code,-32600);
  const partial=spawnSync(process.execPath,[entry],{input:JSON.stringify(rpc(1,"ping")),encoding:"utf8",timeout:5000});
  assert.equal(partial.status,2);assert.equal(partial.stderr,"");assert.equal(JSON.parse(partial.stdout).error.code,-32700);
});
