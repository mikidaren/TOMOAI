/**
 * Local task metrics only. All timestamps are finite nonnegative readings in
 * milliseconds from the SAME monotonic clock (e.g. performance.now()).
 * No prompts, geometry, session/object IDs, provider raw payloads or telemetry.
 */
export type TaskPhase = "local" | "remote" | "host" | "user_wait";
export type PhaseSpan = Readonly<{ phase: TaskPhase; startMs: number; endMs: number }>;
export type ModelOutcome = "success" | "failed" | "cancelled" | "timeout" | "unknown";
export type ModelCallUsage = Readonly<{
  /** Ephemeral per-request identifier, never included in aggregate output. */
  requestId: string;
  outcome: ModelOutcome;
  /**
   * Provider adapter's normalized inclusive input count. Cache read/write and
   * image input are overlapping/included subsets, never added to input again.
   * null means unavailable, never inferred from the other fields.
   */
  inputTokens: number | null;
  outputTokens: number | null;
  cacheReadInputTokens: number | null;
  cacheWriteInputTokens: number | null;
  imageInputTokens: number | null;
  /** Actual USD cost if available; not estimated from unknown token usage. */
  costUsd: number | null;
}>;
export type TaskMetricInput = Readonly<{
  startMs: number;
  endMs: number;
  spans: readonly PhaseSpan[];
  modelCalls: readonly ModelCallUsage[];
}>;
export type TaskMetrics = Readonly<{
  durationMs: number;
  phaseMs: Readonly<Record<TaskPhase, number>>;
  /** Union of all recorded intervals; phases can overlap each other. */
  coveredMs: number;
  unattributedMs: number;
  modelCalls: number;
  successfulModelCalls: number;
  unsuccessfulModelCalls: number;
  usage: Readonly<{
    inputTokens: number | null;
    outputTokens: number | null;
    totalTokens: number | null;
    cacheReadInputTokens: number | null;
    cacheWriteInputTokens: number | null;
    imageInputTokens: number | null;
    costUsd: number | null;
  }>;
}>;

const PHASES: readonly TaskPhase[] = ["local", "remote", "host", "user_wait"];
const OUTCOMES: readonly ModelOutcome[] = ["success", "failed", "cancelled", "timeout", "unknown"];
const TOKEN_KEYS = ["inputTokens", "outputTokens", "cacheReadInputTokens", "cacheWriteInputTokens", "imageInputTokens"] as const;
const MAX_SPANS = 4096;
const MAX_CALLS = 512;
type Interval = [number, number];

function exactFields(x: unknown, fields: readonly string[]): x is Record<string, unknown> {
  if (typeof x !== "object" || x === null || Array.isArray(x)) return false;
  const prototype = Object.getPrototypeOf(x);
  if (prototype !== Object.prototype && prototype !== null) return false;
  const keys = Reflect.ownKeys(x);
  return keys.length === fields.length && keys.every(k => typeof k === "string" && fields.includes(k)) &&
    fields.every(k => {
      const descriptor = Object.getOwnPropertyDescriptor(x, k);
      return !!descriptor && descriptor.enumerable && Object.hasOwn(descriptor, "value");
    });
}
function denseArray(x: unknown, max: number): unknown[] | null {
  if (!Array.isArray(x) || Object.getPrototypeOf(x) !== Array.prototype ||
      x.length > max || Reflect.ownKeys(x).length !== x.length + 1) return null;
  const rows: unknown[] = [];
  for (let i = 0; i < x.length; i++) {
    const d = Object.getOwnPropertyDescriptor(x, String(i));
    if (!d || !d.enumerable || !Object.hasOwn(d, "value")) return null;
    rows.push(d.value);
  }
  return rows;
}
function clock(x: unknown): x is number {
  return typeof x === "number" && Number.isFinite(x) && x >= 0;
}
function token(x: unknown): x is number | null {
  return x === null || (typeof x === "number" && Number.isSafeInteger(x) && x >= 0);
}
function unionMs(input: readonly Interval[]): number {
  const rows = input.map(([a, b]): Interval => [a, b]).sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  if (!rows.length) return 0;
  let [a, b] = rows[0];
  let total = 0;
  for (const [start, end] of rows.slice(1)) {
    if (start > b) {
      total += b - a;
      a = start;
      b = end;
    } else {
      b = Math.max(end, b);
    }
  }
  return total + (b - a);
}
function sumTokens(values: readonly (number | null)[]): number | null {
  let total = 0;
  let missing = false;
  for (const value of values) {
    if (value === null) missing = true;
    else {
      total += value;
      if (!Number.isSafeInteger(total)) throw new RangeError("task token count overflow");
    }
  }
  return missing ? null : total;
}
function sumCost(values: readonly (number | null)[]): number | null {
  let total = 0;
  let missing = false;
  for (const value of values) {
    if (value === null) missing = true;
    else {
      total += value;
      if (!Number.isFinite(total)) throw new RangeError("task cost overflow");
    }
  }
  return missing ? null : total;
}

/**
 * Non-mutating aggregation. A task duration is the end-start observation, not
 * a sum of possibly overlapping phase intervals. Duplicate request IDs are
 * malformed, never silently counted twice (or suppressed). Errors/retries
 * remain in actual model-call totals. No model calls means observed usage 0.
 * An unknown constituent of any total propagates as null. A remote call must
 * have a recorded remote interval; zero calls must not claim remote time.
 */
export function aggregateTaskMetrics(input: TaskMetricInput): TaskMetrics {
  if (!exactFields(input, ["startMs", "endMs", "spans", "modelCalls"]) ||
      !clock(input.startMs) || !clock(input.endMs) || input.startMs > input.endMs) {
    throw new RangeError("invalid task metrics");
  }
  const spans = denseArray(input.spans, MAX_SPANS);
  const modelCalls = denseArray(input.modelCalls, MAX_CALLS);
  if (spans === null || modelCalls === null) throw new RangeError("invalid task metrics");
  const phases: Record<TaskPhase, Interval[]> = { local: [], remote: [], host: [], user_wait: [] };
  for (const span of spans) {
    if (!exactFields(span, ["phase", "startMs", "endMs"]) ||
        !PHASES.includes(span.phase as TaskPhase) || !clock(span.startMs) || !clock(span.endMs) ||
        span.startMs < input.startMs || span.endMs > input.endMs || span.startMs > span.endMs) {
      throw new RangeError("invalid phase interval");
    }
    phases[span.phase as TaskPhase].push([span.startMs, span.endMs]);
  }
  if ((modelCalls.length > 0) !== (phases.remote.length > 0)) {
    throw new RangeError("remote observation and call count disagree");
  }
  const ids = new Set<string>();
  const calls: ModelCallUsage[] = [];
  for (const call of modelCalls) {
    if (!exactFields(call, ["requestId", "outcome", ...TOKEN_KEYS, "costUsd"]) ||
        typeof call.requestId !== "string" || !/^[A-Za-z0-9_-]{1,64}$/.test(call.requestId) ||
        ids.has(call.requestId) || !OUTCOMES.includes(call.outcome as ModelOutcome) ||
        TOKEN_KEYS.some(key => !token(call[key])) ||
        !(call.costUsd === null || clock(call.costUsd))) {
      throw new RangeError("invalid model-call observation");
    }
    const typed = call as ModelCallUsage;
    // Cache/read/write/image subcounts each may overlap one another.
    if (typed.inputTokens !== null &&
        [typed.cacheReadInputTokens, typed.cacheWriteInputTokens, typed.imageInputTokens]
          .some(x => x !== null && x > typed.inputTokens!)) {
      throw new RangeError("input token subcount exceeds inclusive input");
    }
    ids.add(typed.requestId);
    calls.push(typed);
  }
  const durationMs = input.endMs - input.startMs;
  const phaseMs = Object.freeze({
    local: unionMs(phases.local), remote: unionMs(phases.remote),
    host: unionMs(phases.host), user_wait: unionMs(phases.user_wait),
  });
  const coveredMs = unionMs(PHASES.flatMap(phase => phases[phase]));
  if (!Number.isFinite(coveredMs) || coveredMs > durationMs) {
    throw new RangeError("task duration inconsistent with intervals");
  }
  const inputTokens = sumTokens(calls.map(c => c.inputTokens));
  const outputTokens = sumTokens(calls.map(c => c.outputTokens));
  const compatibleTotal = sumTokens([inputTokens, outputTokens]);
  const successfulModelCalls = calls.filter(c => c.outcome === "success").length;
  return Object.freeze({
    durationMs, phaseMs, coveredMs, unattributedMs: durationMs - coveredMs,
    modelCalls: calls.length, successfulModelCalls,
    unsuccessfulModelCalls: calls.length - successfulModelCalls,
    usage: Object.freeze({
      inputTokens, outputTokens, totalTokens: compatibleTotal,
      cacheReadInputTokens: sumTokens(calls.map(c => c.cacheReadInputTokens)),
      cacheWriteInputTokens: sumTokens(calls.map(c => c.cacheWriteInputTokens)),
      imageInputTokens: sumTokens(calls.map(c => c.imageInputTokens)),
      costUsd: sumCost(calls.map(c => c.costUsd)),
    }),
  });
}
