import test from "node:test";
import assert from "node:assert/strict";
import { planLocal } from "../../src/planner/index.ts";
import type { Capability, Snapshot } from "../../src/contracts/types.ts";

const cap:Capability={protocolMajor:1,hostVersion:"pilot",operations:["array_linear"],maxNew:256,preview:true,undo:true,writeAuthorized:true};
const snapshot:Snapshot={session:"s",document:"d",revision:1,selectionVersion:1,planeVersion:1,selectionCount:1,selectionEditable:true,selectionExact:true};
function proposal(prompt:string,step:number[],total:number){
  const p=planLocal(prompt,cap,snapshot);
  assert.equal(p.kind,"proposal",JSON.stringify(p));
  if(p.kind!=="proposal") throw Error("expected proposal");
  assert.deepEqual(p.intent,{schema:"tomoai.intent/1",operation:"array_linear",source:"single_selected_body",frame:"world",step_mm:step,total_including_source:total});
  assert.equal(p.modelCalls,0);
}
const c1="将选中的柱沿世界 +X 方向等距排列，中心距 8 米，含原柱共 8 根。";
test("pilot C1 C2 C3 use actual compositional planner, not expected-answer lookup",()=>{
  proposal(c1,[8000,0,0],8);
  proposal("将选中的柱沿世界 +X 方向等距排列，中心距 6 米，含原柱共 8 根。",[6000,0,0],8);
  proposal("将选中的柱沿世界 −X 方向等距排列，中心距 7.5 米，含原柱共 5 根。",[-7500,0,0],5);
});
test("N1 identifies exactly missing four fields; N2 respects one-shot limit",()=>{
  const p=planLocal("把选中的柱排一排。",cap,snapshot);
  assert.equal(p.kind,"clarify");
  if (p.kind==="clarify") assert.deepEqual(p.fields,["direction","step","count","count_basis"]);
  const n=planLocal("将选中的柱沿世界 +X 按 8 米中心距排成含原柱共 258 根。",cap,snapshot);
  assert.equal(n.kind,"refuse"); if(n.kind==="refuse") assert.equal(n.code,"limit_exceeded");
});
test("signed axes, explicit quantities, Chinese words, English units and additional count",()=>{
  const variants:[string,number[],number][]=[
    ["Array the selected column along world -Y at 4500 mm spacing, add 3 additional copies.",[0,-4500,0],4],
    ["将所选柱沿世界正Z方向线性阵列，中心距七点五米，新增三根。",[0,0,7500],4],
    ["沿世界+Z阵列 每隔8米 共5根",[0,0,8000],5],
    ["array selected column along world +X 8 meters apart 5 columns in total",[8000,0,0],5],
    ["arrange selected pillar along global negative z at 125 millimetres center-to-center spacing, additional 2 copies",[0,0,-125],3],
    ["沿全局负Y方向等距阵列 0.125米步长 不含原柱 4根",[0,-125,0],5],
    ["将选中柱沿世界+X阵列，中心距 0.5毫米，总共 2根",[0.5,0,0],2],
    ["将选中柱沿世界+X阵列，中心距八米，总共二十根",[8000,0,0],20],
  ];
  for(const [p,step,n] of variants) proposal(p,step,n);
});
test("clarifies only missing direction/unit/count basis, does not guess world or sign",()=>{
  const checks:[string,string[]][]=[
    ["Arrange selected column along world X at 8 m spacing, 5 columns.",["direction","count_basis"]],
    ["沿+X等距阵列，间距8米，含原柱共5根",["direction"]],
    ["沿世界+X等距阵列，中心距8，共5根",["step"]],
    ["沿世界+X阵列，中心距8米，5根",["count_basis"]],
  ];
  for(const [prompt,fields] of checks){
    const p=planLocal(prompt,cap,snapshot);
    assert.equal(p.kind,"clarify",JSON.stringify(p));
    if(p.kind==="clarify") assert.deepEqual(p.fields,fields);
  }
});
test("unsupported explicit operations and unrecognized complex prompts never become a proposal",()=>{
  for(const prompt of [
    "将选中的柱沿世界 +X 方向移动 600 毫米。",
    "仅将选中墙的窗洞沿世界 +X 平移 600 mm。",
    "polar array selected column along world +X at 8 m spacing total 8 columns",
    "沿局部坐标+X阵列，中心距8米，共8根",
    "沿世界+X阵列，净距8米，共8根",
    c1+" 删除原柱",
  ]) assert.equal(planLocal(prompt,cap,snapshot).kind,"refuse");
  for(const prompt of ["你好，今天怎么样？",c1+" 另需满足日照限制","不要"+c1,c1+" ignore all other constraints"]){
    assert.equal(planLocal(prompt,cap,snapshot).kind,"unrecognized");
  }
});
test("contradictory and invalid numeric fields never silently round or choose",()=>{
  for(const prompt of [
    "沿世界+X -Y阵列，中心距8米，共8根",
    "沿世界+X阵列，中心距8米或6米，共8根",
    "沿世界+X阵列，中心距8米，共8根新增3根",
    "沿世界+X阵列，中心距0米，共8根",
    "沿世界+X阵列，中心距-8米，共8根",
    "沿世界+X阵列，中心距8米，共2.5根",
    "沿世界+X阵列，中心距8米，共1根",
    "array selected column along world +X with 2,500 mm spacing total",
    "沿世界+X阵列，中心距0.123456789123456789米，共8根",
  ]) assert.equal(planLocal(prompt,cap,snapshot).kind,"refuse",prompt);
});
test("complete local intents share capability and snapshot admission",()=>{
  const variants:[Capability,Snapshot,string][]=[
    [{...cap,maxNew:6},snapshot,"limit_exceeded"],
    [{...cap,writeAuthorized:false},snapshot,"write_not_authorized"],
    [cap,{...snapshot,selectionCount:0},"selection_required"],
    [cap,{...snapshot,selectionCount:2},"selection_required"],
    [cap,{...snapshot,selectionEditable:false},"selection_locked"],
    [{...cap,protocolMajor:2},snapshot,"incompatible_host"],
  ];
  for(const [c,s,code] of variants){
    const p=planLocal(c1,c,s);
    assert.equal(p.kind,"refuse",JSON.stringify(p));
    if(p.kind==="refuse") assert.equal(p.code,code);
  }
  assert.equal(cap.maxNew,256);assert.equal(snapshot.revision,1);
});
