import test from "node:test";
import assert from "node:assert/strict";
import { parseIntent, validateContext } from "../../src/contracts/validate.ts";
import type { ArrayIntent, Capability, Snapshot, Result } from "../../src/contracts/types.ts";

const intent = () => ({
  schema: "tomoai.intent/1",
  operation: "array_linear",
  source: "single_selected_body",
  frame: "world",
  step_mm: [8000, 0, 0],
  total_including_source: 8,
});
const cap = () => ({
  protocolMajor: 1, hostVersion: "pilot", operations: ["array_linear"],
  maxNew: 256, preview: true, undo: true, writeAuthorized: true,
});
const snapshot = () => ({
  session: "s", document: "d", revision: 3, selectionVersion: 2, planeVersion: 1,
  selectionCount: 1, selectionEditable: true, selectionExact: true,
});
function code<T>(r: Result<T>) {
  assert.equal(r.ok, false);
  if (!r.ok) return r.code;
  throw Error("unexpected success");
}

test("accept canonical intent and freeze independent admitted data", () => {
  const source = intent();
  const result = parseIntent(source);
  assert.equal(result.ok, true);
  if (!result.ok) return;
  assert.deepEqual(result.value, source);
  source.step_mm[0] = 0;
  source.total_including_source = 999;
  assert.deepEqual(result.value.step_mm, [8000, 0, 0]);
  assert.equal(result.value.total_including_source, 8);
  assert(Object.isFrozen(result.value));
  assert(Object.isFrozen(result.value.step_mm));
  assert.equal(parseIntent({ ...intent(), step_mm: [-1000, 0, 0], total_including_source: 2 }).ok, true);
  assert.equal(parseIntent({ ...intent(), total_including_source: 257 }).ok, true);
});

test("reject unknown keys, forged confirmation, object IDs and wrong vocabularies", () => {
  for (const patch of [
    { confirmed: true }, { commit: true }, { objectId: "C0" }, { selectedIds: ["C0"] },
    { token: "fake" }, { code: "script" }, { unit: "m" }, { schema: "tomoai.intent/2" },
    { operation: "delete" }, { source: "C0" }, { frame: "cplane" }, { frame: 1 },
  ]) assert.equal(code(parseIntent({ ...intent(), ...patch })), "invalid_intent");
  const missing = intent() as Record<string, unknown>;
  delete missing.frame;
  assert.equal(code(parseIntent(missing)), "invalid_intent");
  const inherited = Object.create(intent());
  assert.equal(code(parseIntent(inherited)), "invalid_intent");
  assert.equal(code(parseIntent([intent()])), "invalid_intent");
  const symbol = { ...intent(), [Symbol("confirm")]: true };
  assert.equal(code(parseIntent(symbol)), "invalid_intent");
});

test("reject coercion, malformed vectors, nonfinite values, and unsafe counts", () => {
  for (const step_mm of [
    [0, -0, 0], [1, 0], [1, 0, 0, 0], [NaN, 0, 0], [Infinity, 0, 0],
    [1, , 0], ["8000", 0, 0], [true, 0, 0], { 0: 1, 1: 0, 2: 0, length: 3 },
  ]) assert.equal(code(parseIntent({ ...intent(), step_mm })), "invalid_intent");
  for (const total_including_source of [1, 0, -1, 8.5, NaN, Infinity, "8", true, Number.MAX_SAFE_INTEGER + 1]) {
    assert.equal(code(parseIntent({ ...intent(), total_including_source })), "invalid_intent");
  }
  for (const total_including_source of [258, Number.MAX_SAFE_INTEGER]) {
    assert.equal(code(parseIntent({ ...intent(), total_including_source })), "limit_exceeded");
  }
});

test("do not read getters, including vector element accessors", () => {
  let hits = 0;
  const row = intent();
  Object.defineProperty(row, "schema", { enumerable: true, get() { hits++; throw Error("getter"); } });
  assert.equal(code(parseIntent(row)), "invalid_intent");
  const vec = [8000, 0, 0];
  Object.defineProperty(vec, "0", { enumerable: true, get() { hits++; return 8000; } });
  assert.equal(code(parseIntent({ ...intent(), step_mm: vec })), "invalid_intent");
  assert.equal(hits, 0);
  const revoked = Proxy.revocable({}, {});
  revoked.revoke();
  assert.equal(code(parseIntent(revoked.proxy)), "invalid_intent");
});

test("host response extensions are ignored, known values independently frozen", () => {
  const c = cap();
  const s = snapshot();
  let hits = 0;
  const future = { ...c, extraAuthorization: true, anotherOperation: "erase" };
  Object.defineProperty(future, "optional", { enumerable: true, get() { hits++; throw Error("optional"); } });
  const r = validateContext(future, { ...s, futureField: 3 });
  assert.equal(r.ok, true);
  if (!r.ok) return;
  assert.deepEqual(r.value.capability, c);
  assert.deepEqual(r.value.snapshot, s);
  c.operations.push("erase");
  assert.deepEqual(r.value.capability.operations, ["array_linear"]);
  assert.equal(hits, 0);
  assert(Object.isFrozen(r.value.capability.operations));
  assert.equal(validateContext({ ...cap(), operations: ["array_linear", "future_operation"], maxNew: 0 }, snapshot()).ok, true);
});

test("host compatibility and write/selection fences fail closed", () => {
  for (const patch of [{ protocolMajor: 2 }, { protocolMajor: 0 }, { preview: false }, { undo: false },
    { preview: 1 }, { writeAuthorized: "true" }, { operations: ["array_linear", "array_linear"] },
    { operations: ["array_linear", null] }, { maxNew: -1 }, { maxNew: Infinity }, { hostVersion: "" }]) {
    assert.equal(code(validateContext({ ...cap(), ...patch }, snapshot())), "incompatible_host");
  }
  assert.equal(code(validateContext({ ...cap(), operations: ["other"] }, snapshot())), "unsupported");
  assert.equal(code(validateContext({ ...cap(), writeAuthorized: false, confirmed: true }, snapshot())), "write_not_authorized");
  for (const selectionCount of [0, 2]) assert.equal(code(validateContext(cap(), { ...snapshot(), selectionCount })), "selection_required");
  assert.equal(code(validateContext(cap(), { ...snapshot(), selectionEditable: false })), "selection_locked");
  assert.equal(code(validateContext(cap(), { ...snapshot(), selectionExact: false })), "unsupported");
});

test("snapshot counters, identity and boolean fields are strictly checked", () => {
  for (const patch of [
    { revision: -1 }, { revision: "3" }, { selectionVersion: 1.5 }, { planeVersion: Infinity },
    { selectionCount: Number.MAX_SAFE_INTEGER + 1 }, { session: "" }, { document: " " },
    { selectionEditable: 1 }, { selectionExact: "true" },
  ]) assert.equal(code(validateContext(cap(), { ...snapshot(), ...patch })), "incompatible_host");
  const malformed = snapshot();
  Object.defineProperty(malformed, "revision", { enumerable: true, get() { throw Error("must not read"); } });
  assert.equal(code(validateContext(cap(), malformed)), "incompatible_host");
});
