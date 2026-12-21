import test from "node:test";
import assert from "node:assert/strict";
import { aggregateTaskMetrics } from "../../src/feedback/index.ts";
import type { ModelCallUsage, TaskMetricInput } from "../../src/feedback/index.ts";

const call: ModelCallUsage = {
  requestId: "ephemeral-1", outcome: "success", inputTokens: 100, outputTokens: 20,
  cacheReadInputTokens: 80, cacheWriteInputTokens: 10, imageInputTokens: 50, costUsd: 0.01,
};
const base: TaskMetricInput = {
  startMs: 100, endMs: 200,
  spans: [
    { phase: "local", startMs: 100, endMs: 110 },
    { phase: "remote", startMs: 110, endMs: 140 },
    { phase: "remote", startMs: 125, endMs: 150 },
    { phase: "host", startMs: 140, endMs: 160 },
    { phase: "user_wait", startMs: 160, endMs: 180 },
  ],
  modelCalls: [call],
};

test("task uses same monotonic clock wall difference and interval unions", () => {
  const metrics = aggregateTaskMetrics(base);
  assert.equal(metrics.durationMs, 100);
  assert.deepEqual(metrics.phaseMs, { local: 10, remote: 40, host: 20, user_wait: 20 });
  assert.equal(metrics.coveredMs, 80);
  assert.equal(metrics.unattributedMs, 20);
  assert.equal(metrics.modelCalls, 1);
  // Cache/image counts may overlap: input inclusive 100, not 240.
  assert.deepEqual(metrics.usage, {
    inputTokens: 100, outputTokens: 20, totalTokens: 120, cacheReadInputTokens: 80,
    cacheWriteInputTokens: 10, imageInputTokens: 50, costUsd: 0.01,
  });
  assert.doesNotMatch(JSON.stringify(metrics), /ephemeral-1|requestId/);
});

test("failed request and retry both counted; unknown totals stay unknown", () => {
  const failed: ModelCallUsage = {
    ...call, requestId: "failed-1", outcome: "timeout",
    inputTokens: null, outputTokens: null, costUsd: null, cacheReadInputTokens: null,
    cacheWriteInputTokens: null, imageInputTokens: null,
  };
  const metrics = aggregateTaskMetrics({ ...base, modelCalls: [failed, call] });
  assert.equal(metrics.modelCalls, 2);
  assert.equal(metrics.successfulModelCalls, 1);
  assert.equal(metrics.unsuccessfulModelCalls, 1);
  assert.deepEqual(metrics.usage, {
    inputTokens: null, outputTokens: null, totalTokens: null, cacheReadInputTokens: null,
    cacheWriteInputTokens: null, imageInputTokens: null, costUsd: null,
  });
  const partial = aggregateTaskMetrics({ ...base, modelCalls: [call, {
    ...call, requestId: "second", outcome: "failed", outputTokens: null, costUsd: 0.02,
  }] });
  assert.equal(partial.usage.inputTokens, 200);
  assert.equal(partial.usage.outputTokens, null);
  assert.equal(partial.usage.totalTokens, null);
  assert.equal(partial.usage.costUsd, 0.03);
});

test("no model requests has recorded zero usage, not unknown remote billing", () => {
  const m = aggregateTaskMetrics({ startMs: 10, endMs: 10, spans: [], modelCalls: [] });
  assert.deepEqual(m.phaseMs, { local: 0, remote: 0, host: 0, user_wait: 0 });
  assert.equal(m.coveredMs, 0);
  assert.equal(m.unattributedMs, 0);
  assert.equal(m.modelCalls, 0);
  assert.deepEqual(m.usage, { inputTokens: 0, outputTokens: 0, totalTokens: 0,
    cacheReadInputTokens: 0, cacheWriteInputTokens: 0, imageInputTokens: 0, costUsd: 0 });
});

test("malformed time spans/counters/duplicates/raw fields are rejected", () => {
  for (const input of [
    { ...base, startMs: -1 },
    { ...base, endMs: NaN },
    { ...base, endMs: 99 },
    { ...base, spans: [{ phase: "local", startMs: 99, endMs: 150 }] },
    { ...base, spans: [{ phase: "local", startMs: 150, endMs: 149 }] },
    { ...base, spans: [{ phase: "other", startMs: 100, endMs: 150 }] },
    { ...base, spans: [] }, // model call lacks observed duration
    { ...base, modelCalls: [] }, // remote interval with no recorded request
    { ...base, modelCalls: [call, { ...call, outcome: "failed" }] },
    { ...base, modelCalls: [{ ...call, inputTokens: -1 }] },
    { ...base, modelCalls: [{ ...call, outputTokens: 1.5 }] },
    { ...base, modelCalls: [{ ...call, imageInputTokens: 101 }] },
    { ...base, modelCalls: [{ ...call, costUsd: Infinity }] },
    { ...base, modelCalls: [{ ...call, outcome: "other" }] },
    { ...base, modelCalls: [{ ...call, requestId: "contains spaces" }] },
    { ...base, modelCalls: [{ ...call, rawPrompt: "sensitive" }] },
    { ...base, rawGeometry: [1, 2, 3] },
    { ...base, modelCalls: [{ ...call, inputTokens: Number.MAX_SAFE_INTEGER },
      { ...call, requestId: "overflow", inputTokens: 1, cacheReadInputTokens: 0, cacheWriteInputTokens: 0, imageInputTokens: 0 }] },
  ]) {
    assert.throws(() => aggregateTaskMetrics(input as TaskMetricInput), (error: unknown) => {
      assert.ok(error instanceof RangeError);
      assert.doesNotMatch(error.message, /sensitive|rawGeometry/);
      return true;
    });
  }
});

test("inputs are not mutated and overlapping spans are not double counted", () => {
  const reversed = { ...base, spans: [...base.spans].reverse().concat(base.spans[0]) };
  const before = JSON.stringify(reversed);
  const metrics = aggregateTaskMetrics(reversed);
  assert.deepEqual(metrics.phaseMs, aggregateTaskMetrics(base).phaseMs);
  assert.equal(metrics.coveredMs, 80);
  assert.equal(JSON.stringify(reversed), before);
  assert.equal(Object.isFrozen(metrics.usage), true);
});

test("non-data getters and sparse arrays refuse without invoking accessors", () => {
  let invoked = 0;
  const malicious = Object.defineProperty({ ...call }, "inputTokens", {
    get() { invoked++; throw new Error("private text"); }, enumerable: true,
  });
  const arrayWithGetter = Object.defineProperty([call], "0", {
    get() { invoked++; throw new Error("private text"); }, enumerable: true,
  });
  for (const modelCalls of [[malicious], arrayWithGetter, Array(1)]) {
    assert.throws(() => aggregateTaskMetrics({ ...base, modelCalls } as TaskMetricInput), RangeError);
  }
  assert.equal(invoked, 0);
});
