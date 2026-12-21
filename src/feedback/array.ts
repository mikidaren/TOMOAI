import { newCount } from "../contracts/types.ts";
import { parseIntent } from "../contracts/validate.ts";
import type { ArrayIntent, ArraySummary, Vec3 } from "../contracts/types.ts";

/** A descriptive preview, never a geometry/commit receipt. */
export type ArrayPreview = Readonly<{
  newCount: number;
  totalIncludingSource: number;
  keepSource: true;
  stepM: Vec3;
  lastOffsetM: Vec3;
  stepDistanceM: number;
  lastDistanceM: number;
  text: string;
}>;

function vector(value: unknown): value is Vec3 {
  if (!Array.isArray(value) || Object.getPrototypeOf(value) !== Array.prototype ||
      value.length !== 3 || Reflect.ownKeys(value).length !== 4) return false;
  return [0, 1, 2].every(i => {
    const row = Object.getOwnPropertyDescriptor(value, String(i));
    return !!row && row.enumerable && Object.hasOwn(row, "value") &&
      typeof row.value === "number" && Number.isFinite(row.value);
  });
}

function copyVector(value: Vec3): Vec3 {
  // Avoid -0 in feedback; retain the signed direction of nonzero components.
  return Object.freeze(value.map(x => x === 0 ? 0 : x)) as unknown as Vec3;
}

function signed(value: number): string {
  return value > 0 ? "+" + String(value) : value < 0 ? "−" + String(-value) : "0";
}

function displacement(value: Vec3): string {
  const nonzero = value.flatMap((v, i) => v === 0 ? [] : [i]);
  if (nonzero.length === 1) {
    const i = nonzero[0];
    return ["X", "Y", "Z"][i] + " " + signed(value[i]) + " m";
  }
  return "XYZ [" + value.map(signed).join(", ") + "] m";
}

/**
 * Pure projection of a locally validated intent and independently supplied
 * summary. Refuse mismatched count, unit conversion, or signed offset instead
 * of displaying stale/wrong preview text. No host write and no model call.
 */
export function describeArray(intent: ArrayIntent, summary: ArraySummary): ArrayPreview {
  const parsed = parseIntent(intent);
  if (!parsed.ok) throw new RangeError("invalid array preview intent");
  intent = parsed.value;
  if (typeof summary !== "object" || summary === null ||
      !["newCount", "stepM", "lastOffsetM"].every(key => {
        const descriptor = Object.getOwnPropertyDescriptor(summary, key);
        return !!descriptor && descriptor.enumerable && Object.hasOwn(descriptor, "value");
      }) || Reflect.ownKeys(summary).length !== 3) {
    throw new RangeError("invalid array preview summary");
  }
  const count = newCount(intent);
  if (intent.step_mm.some(v => Math.abs(v) > Number.MAX_SAFE_INTEGER / count)) {
    throw new RangeError("array preview displacement out of range");
  }
  const step = copyVector(intent.step_mm.map(x => x / 1000) as unknown as Vec3);
  const last = copyVector(step.map(x => x * count) as unknown as Vec3);
  if (!step.every(Number.isFinite) || step.every(x => x === 0) ||
      // A nonzero authored millimetre component must not underflow away.
      intent.step_mm.some((x, i) => x !== 0 && step[i] === 0) ||
      !last.every(Number.isFinite) || !summary || summary.newCount !== count ||
      !vector(summary.stepM) || !vector(summary.lastOffsetM) ||
      step.some((v, i) => v !== summary.stepM[i]) ||
      last.some((v, i) => v !== summary.lastOffsetM[i])) {
    throw new RangeError("array preview summary disagrees with intent");
  }
  const stepDistanceM = Math.hypot(...step);
  const lastDistanceM = Math.hypot(...last);
  if (!Number.isFinite(stepDistanceM) || !Number.isFinite(lastDistanceM)) {
    throw new RangeError("array preview displacement out of range");
  }
  const text = `预览：保留原对象，新增 ${count} 个（含原对象共 ${intent.total_including_source} 个）；世界 ${displacement(step)}/步，末个偏移 ${displacement(last)}。尚未提交。`;
  return Object.freeze({
    newCount: count, totalIncludingSource: intent.total_including_source, keepSource: true,
    stepM: step, lastOffsetM: last, stepDistanceM, lastDistanceM, text,
  });
}
