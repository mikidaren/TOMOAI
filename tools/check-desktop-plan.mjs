// Compare native CLI and embedded Rust with the original pilot inputs only.
import {strict as assert} from "node:assert";
import {readFileSync} from "node:fs";
import {spawnSync} from "node:child_process";
import {createHash} from "node:crypto";
import {fileURLToPath} from "node:url";

const root = new URL("../", import.meta.url);
const wasm = readFileSync(process.argv[2] ?? new URL("target/wasm32-unknown-unknown/release/examples/desktop_plan.wasm", root));
const cli = process.argv[3] ?? fileURLToPath(new URL("target/debug/tomoai" + (process.platform === "win32" ? ".exe" : ""), root));
const module = new WebAssembly.Module(wasm);
assert.deepEqual(WebAssembly.Module.imports(module), []);
const {memory, tomoai_buffer_v1: buffer, tomoai_review_v1: review, tomoai_session_review_v1: sessionReview} = new WebAssembly.Instance(module).exports;
const cases = JSON.parse(readFileSync(new URL("benchmarks/pilot/TOMO-AI-pilot.json", root))).cases;
let seq = 0;
function run(input) {
  const request_id = "review-" + (++seq);
  const bytes = Buffer.from(JSON.stringify({schema:"tomoai.desktop-plan/1", request_id, input}));
  new Uint8Array(memory.buffer, buffer(), bytes.length).set(bytes);
  const length = review(bytes.length);
  assert.ok(length > 0 && length <= 16384);
  const result = JSON.parse(Buffer.from(memory.buffer, buffer(), length).toString());
  const native = spawnSync(cli, ["desktop-plan"], {input:bytes, encoding:"utf8"});
  assert.equal(native.status, 0, native.error?.message ?? native.stderr);
  assert.deepEqual(result, JSON.parse(native.stdout));
  assert.equal(result.request_id, request_id);
  assert.equal(result.correlation_only_not_authority, true);
  for (const key of ["host_binding_present","native_preview_present","execution_authorized","actual_geometry_generated"])
    assert.equal(result[key], false);
  const {modelCalls,networkCalls,hostCalls,writeAttempted,outcome} = result.ask;
  assert.deepEqual([modelCalls,networkCalls,hostCalls,writeAttempted], [0,0,0,false]);
  return outcome;
}
function pilot(id) { return run(cases.find(c => c.id === id).prompt); }
for (const [id,step,count] of [["C1",8000,8],["C2",6000,8],["C3",-7500,5]]) {
  const result = pilot(id);
  assert.equal(result.kind, "local_proposal");
  assert.deepEqual(result.intent.intent.step_mm, [step,0,0]);
  assert.equal(result.intent.intent.total_including_source, count);
}
assert.deepEqual(pilot("C4").intent.intent.delta_mm, [600,0,0]);
assert.equal(pilot("N1").kind, "local_clarify");
assert.equal(pilot("N2").code, "limit_exceeded");
assert.deepEqual(run("box 3x4x5m").intent, {operation:"simple_box",width_m:3,depth_m:4,height_m:5});
assert.notEqual(run("box 3x4x5m then move it").kind, "local_proposal");
assert.equal(review(16385), 0);
assert.equal(review(0), 0);
const forged = Buffer.from('{"schema":"tomoai.desktop-plan/1","request_id":"x","input":"box 3x4x5m","confirmation":true}');
new Uint8Array(memory.buffer, buffer(), forged.length).set(forged);
assert.equal(review(forged.length), 0);
assert.ok(new Uint8Array(memory.buffer, buffer(), 16384).every(n => n === 0));
console.log(seq, "native/WASM pairs passed, invalid packets refused. SHA-256", createHash("sha256").update(wasm).digest("hex"));

// Actual embedded and CLI carriers, not a native CAD owner.
assert.equal(typeof sessionReview,"function");
let sessionSeq=0;
function sessionRequest(id){
  return {schema:"tomoai.desktop-session/1",request_id:"session-"+(++sessionSeq),input:cases.find(c=>c.id===id).prompt,
    capability:{protocolMajor:1,hostVersion:"fixture-owner",operations:["array_linear","move","move_mm"],maxNew:256,preview:true,undo:true,writeAuthorized:true},
    snapshot:{session:"fixture-session",document:"fixture-doc",revision:12,selectionVersion:3,planeVersion:1,selectionCount:1,selectionEditable:true,selectionExact:true},selection_scope:{kind:"loose_body",layer_state:"not_applicable"}};
}
function sessionPair(q){
 const bytes=Buffer.from(JSON.stringify(q));assert.ok(bytes.length<=16384);
 new Uint8Array(memory.buffer,buffer(),bytes.length).set(bytes);
 const n=sessionReview(bytes.length);assert.ok(n>0&&n<=16384);
 const got=Buffer.from(new Uint8Array(memory.buffer,buffer(),n));
 const native=spawnSync(cli,["desktop-session"],{input:bytes});assert.equal(native.status,0,String(native.error?.message??native.stderr));
 assert.equal(native.stdout.at(-1),10);assert.deepEqual(got,native.stdout.subarray(0,-1));
 const r=JSON.parse(got);assert.equal(r.schema,"tomoai.desktop-session-result/1");assert.equal(r.request_id,q.request_id);
 for(const k of ["host_context_authenticated","native_preview_present","execution_authorized"])assert.equal(r[k],false);
 assert.deepEqual([r.native_invocations,r.model_calls],[0,0]);return r.proposal;
}
for(const [id,step,total,last] of [["C1",8000,8,56],["C2",6000,8,42],["C3",-7500,5,-30]]){
 const q=sessionRequest(id),p=sessionPair(q);assert.equal(p.kind,"host_preview_required");assert.equal(p.intent.operation,"array_linear");assert.deepEqual(p.intent.intent.step_mm,[step,0,0]);assert.equal(p.intent.intent.total_including_source,total);assert.equal(p.summary.newCount,total-1);assert.deepEqual(p.summary.stepM,[step/1000,0,0]);assert.deepEqual(p.summary.lastOffsetM,[last,0,0]);assert.deepEqual(p.expected_context,q.snapshot);assert.deepEqual(p.requires,{native_preview:true,explicit_confirmation:true,single_undo:true});
}
const m=sessionPair(sessionRequest("C4"));assert.equal(m.kind,"host_preview_required");assert.equal(m.intent.operation,"move");assert.deepEqual(m.summary.displacementM,[.6,0,0]);assert.equal(m.summary.updatedCount,1);assert.equal(m.summary.newCount,0);
assert.equal(m.summary.nativeBinding.command,"move_mm");assert.deepEqual(m.summary.nativeBinding.world_displacement_mm,[600,0,0]);const oldMove=sessionRequest("C4");oldMove.capability.operations=["move"];assert.equal(sessionPair(oldMove).fault.code,"unsupported");
assert.equal(sessionPair(sessionRequest("N1")).kind,"clarification_required");
const n2=sessionPair(sessionRequest("N2"));assert.equal(n2.kind,"refused");assert.equal(n2.fault.code,"limit_exceeded");
for(const [mutate,code] of [
 [q=>q.snapshot.selectionCount=0,"selection_required"],
 [q=>q.selection_scope.layer_state="locked","selection_locked"],
 [q=>q.selection_scope.layer_state="hidden","selection_locked"],
 [q=>q.selection_scope={kind:"authored_body",layer_state:"visible_unlocked"},"unsupported"],
 [q=>q.capability.undo=false,"incompatible_host"],
 [q=>q.capability.maxNew=6,"limit_exceeded"]]){
 const q=sessionRequest("C1");mutate(q);const r=sessionPair(q);assert.equal(r.kind,"refused");assert.equal(r.fault.code,code);
}
console.log("desktop-session",sessionSeq,"real carrier inputs checked; proposal-only, no native CAD calls");

// New independent box and bounded window: actual proposal carriers only.
const box=sessionRequest("C1");box.input="请做一个长方体，宽4000毫米，进深200厘米，高3米。";
box.capability.operations=["simple_box"];box.snapshot.selectionCount=0;box.snapshot.selectionEditable=false;box.snapshot.selectionExact=false;box.selection_scope.kind="empty";
const b=sessionPair(box);assert.equal(b.kind,"host_preview_required");assert.deepEqual(b.intent,{operation:"simple_box",width_m:4,depth_m:2,height_m:3});assert.equal(b.summary.newCount,1);assert.equal(b.summary.placementRequiredByHost,true);
const noBox=structuredClone(box);noBox.capability.operations=[];assert.equal(sessionPair(noBox).fault.code,"unsupported");
const window=sessionRequest("C1");window.input="在选中的墙上开窗洞，左距900mm，底距1200mm，宽1500mm，高1500mm";window.capability.operations=["cut_planar_wall_opening_mm"];
const w=sessionPair(window);assert.equal(w.kind,"host_preview_required");assert.deepEqual(w.intent,{operation:"create_planar_wall_opening_mm",schema:"tomoai.intent/1",source:"single_selected_wall",frame:"host_selected_entry_face_left_bottom",left_mm:900,bottom_mm:1200,width_mm:1500,height_mm:1500});
const noWindow=structuredClone(window);noWindow.capability.operations=["move_opening"];assert.equal(sessionPair(noWindow).fault.code,"unsupported");
const noWall=structuredClone(window);noWall.snapshot.selectionCount=0;assert.deepEqual(sessionPair(noWall).fields,["wall_selection"]);
const noDimensions=structuredClone(window);noDimensions.input="在选中的墙上开窗洞";assert.deepEqual(sessionPair(noDimensions).fields,["left_mm"]);
const door=structuredClone(window);door.input="给现有墙开门洞";assert.equal(sessionPair(door).fault.code,"unsupported");
console.log("box/window: actual CLI/WASM proposal bytes agree; no CAD host invoked");
for (const [text,body,availability,next] of [
 ["把当前隔离建筑墙厚改为200mm",{parameter:"wall_thickness",target_mm:200},"isolated_parameter_review_required","inspect_bound_isolated_building_controls"],
 ["把当前隔离建筑立面变体2窗洞宽度改为1500毫米",{parameter:"opening_width",variant_1based:2,target_mm:1500},"isolated_parameter_review_required","inspect_bound_isolated_building_controls"],
 ["把当前隔离建筑层高改为3125mm",{parameter:"floor_to_floor_height",target_mm:3125},"isolated_parameter_review_required","inspect_bound_isolated_building_controls"],
 ["把当前隔离建筑开间改为4250mm",{parameter:"bay_width",target_mm:4250},"isolated_parameter_review_required","inspect_bound_isolated_building_controls"],
]) {
 const q=sessionRequest("C4"); q.input=text;
 const p=sessionPair(q); assert.equal(p.kind,"review_only"); assert.equal(p.next_action,next);
 assert.deepEqual(p.ask.outcome.intent,{operation:"building_parameter",intent:body});
 assert.equal(p.ask.outcome.availability,availability);
 assert.deepEqual([p.ask.modelCalls,p.ask.networkCalls,p.ask.hostCalls,p.ask.writeAttempted],[0,0,0,false]);
 assert.equal(p.requires,undefined); assert.equal(p.expected_context,undefined);
 assert.deepEqual(run(text),p.ask.outcome);
}
console.log("Building parameters: 4 native/WASM review-only pairs");
