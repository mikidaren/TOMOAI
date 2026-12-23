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
const {memory, tomoai_buffer_v1: buffer, tomoai_review_v1: review} = new WebAssembly.Instance(module).exports;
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
