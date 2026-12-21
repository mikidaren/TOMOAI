import test from "node:test";
import assert from "node:assert/strict";
import { INTENT_SCHEMA } from "../../src/contracts/types.ts";
import type { ArrayIntent, ArraySummary } from "../../src/contracts/types.ts";
import { describeArray, aggregateTaskMetrics } from "../../src/feedback/index.ts";

const base: ArrayIntent = {
  schema: INTENT_SCHEMA, operation: "array_linear", source: "single_selected_body",
  frame: "world", step_mm: [8000, 0, 0], total_including_source: 8,
};
const c1: ArraySummary = { newCount: 7, stepM: [8, 0, 0], lastOffsetM: [56, 0, 0] };

test("C1/C2 local preview reparameterization has no new model call", () => {
  // Real monotonic local clock for the feedback operation; no fabricated host
  // preview or end-user latency. The summary inputs are local deterministic data.
  const start = performance.now();
  const first = describeArray(base, c1);
  const next = describeArray({ ...base, step_mm: [6000, 0, 0] }, {
    newCount: 7, stepM: [6, 0, 0], lastOffsetM: [42, 0, 0],
  });
  const end = performance.now();
  assert.equal(first.newCount, 7);
  assert.equal(first.totalIncludingSource, 8);
  assert.equal(first.keepSource, true);
  assert.deepEqual(first.lastOffsetM, [56, 0, 0]);
  assert.match(first.text, /新增 7 个/);
  assert.match(first.text, /X \+8 m/);
  assert.match(first.text, /X \+56 m/);
  assert.match(first.text, /尚未提交/);
  assert.deepEqual(next.lastOffsetM, [42, 0, 0]);
  assert.match(next.text, /X \+6 m/);
  assert.match(next.text, /X \+42 m/);
  assert.deepEqual(first.stepM, [8, 0, 0]); // no mutation by reparameterization
  const metrics = aggregateTaskMetrics({ startMs: start, endMs: end,
    spans: [{ phase: "local", startMs: start, endMs: end }], modelCalls: [] });
  assert.equal(metrics.modelCalls, 0);
  assert.equal(metrics.usage.totalTokens, 0);
  assert.equal(metrics.phaseMs.local, end - start);
  assert.equal(metrics.durationMs, end - start);
  assert.equal(metrics.phaseMs.remote, 0);
});

test("C3 signed negative world displacement is not absolute-valued or reversed", () => {
  const preview = describeArray({ ...base, step_mm: [-7500, 0, 0], total_including_source: 5 }, {
    newCount: 4, stepM: [-7.5, 0, 0], lastOffsetM: [-30, 0, 0],
  });
  assert.deepEqual(preview.stepM, [-7.5, 0, 0]);
  assert.deepEqual(preview.lastOffsetM, [-30, 0, 0]);
  assert.equal(preview.stepDistanceM, 7.5);
  assert.equal(preview.lastDistanceM, 30);
  assert.match(preview.text, /X −7\.5 m/);
  assert.match(preview.text, /X −30 m/);
});

test("world vector and scalar distance are distinct; zero signs are canonical", () => {
  const preview = describeArray({ ...base, step_mm: [3000, -4000, -0], total_including_source: 3 }, {
    newCount: 2, stepM: [3, -4, -0], lastOffsetM: [6, -8, -0],
  });
  assert.deepEqual(preview.stepM, [3, -4, 0]);
  assert.deepEqual(preview.lastOffsetM, [6, -8, 0]);
  assert.equal(preview.stepDistanceM, 5);
  assert.equal(preview.lastDistanceM, 10);
  assert.match(preview.text, /XYZ \[\+6, −8, 0\] m/);
  assert.equal(Object.isFrozen(preview.stepM), true);
});

test("malformed/mismatched summary and invalid intent never produce feedback", () => {
  for (const summary of [
    { ...c1, newCount: 8 },
    { ...c1, stepM: [8000, 0, 0] },
    { ...c1, lastOffsetM: [-56, 0, 0] },
    { ...c1, lastOffsetM: [NaN, 0, 0] },
    { ...c1, stepM: [8, 0] },
    null,
  ]) {
    assert.throws(() => describeArray(base, summary as ArraySummary), RangeError);
  }
  for (const intent of [
    { ...base, total_including_source: 258 },
    { ...base, total_including_source: 1 },
    { ...base, total_including_source: 2.5 },
    { ...base, step_mm: [0, 0, 0] },
    { ...base, step_mm: [Infinity, 0, 0] },
    { ...base, step_mm: [Number.MIN_VALUE, 0, 0] },
    { ...base, frame: "local" },
    null,
  ]) {
    assert.throws(() => describeArray(intent as ArrayIntent, c1), RangeError);
  }
});

test("summary accessors and extra raw fields are rejected, not read or echoed", () => {
  let invoked = 0;
  const withGetter = Object.defineProperty({ ...c1 }, "stepM", {
    get() { invoked++; throw new Error("private data"); }, enumerable: true,
  });
  assert.throws(() => describeArray(base, withGetter), RangeError);
  assert.throws(() => describeArray(base, { ...c1, rawGeometry:[1,2,3] } as ArraySummary), RangeError);
  assert.throws(() => describeArray({ ...base, objectId: "not-a-slot" } as ArrayIntent, c1), RangeError);
  assert.equal(invoked, 0);
});
