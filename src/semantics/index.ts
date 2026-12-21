/** Local deterministic intent admission. No host calls, geometry reads, IDs,
 * or mutations. A successful summary is not a write permit or CAD proof. */
import {
  PILOT_MAX_NEW, newCount as freshCount,
  type ArrayIntent, type ArraySummary, type Capability, type ErrorCode,
  type Result, type Snapshot, type Vec3,
} from "../contracts/types.ts";
import { parseIntent, validateContext } from "../contracts/validate.ts";

const failure = (code: ErrorCode, message: string): Result<never> =>
  ({ok: false, code, message});


/** Normalize natural-language count basis once, without clipping or splitting.
 * Contextual admission owns the operation-specific maximum. */
export function countFromBasis(count: number, basis: "total" | "additional"): Result<number> {
  if (basis !== "total" && basis !== "additional") {
    return failure("invalid_intent", "数量口径必须是含原件总数或新增数。");
  }
  if (!Number.isSafeInteger(count) || count < (basis === "total" ? 2 : 1)) {
    return failure("invalid_intent", "阵列数量须为安全整数，且至少新增一个实体。");
  }
  const total = basis === "additional" ? count + 1 : count;
  if (!Number.isSafeInteger(total)) {
    return failure("invalid_intent", "含原件总数超出安全整数范围。");
  }
  return {ok: true, value: total};
}

function summarizeStep(step: Vec3, newCount: number): Result<Pick<ArraySummary,"stepM"|"lastOffsetM">> {
  const source = step;
  // Bound each original and cumulative millimetre component before multiplying.
  // A concrete host can impose tighter precision/geometry limits.
  if (source.some(x => Math.abs(x) > Number.MAX_SAFE_INTEGER / newCount)) {
    return failure("limit_exceeded", "阵列步长或累计偏移超出安全数值范围。");
  }
  // The sole unit conversion. Last offset uses the already normalized step.
  const stepM: Vec3 = [source[0] / 1000, source[1] / 1000, source[2] / 1000];
  if (stepM.some((x,i) => !Number.isFinite(x) || (x === 0 && source[i] !== 0))) {
    return failure("invalid_intent", "毫米步长无法安全换算为米。");
  }
  const lastOffsetM: Vec3 = [stepM[0] * newCount, stepM[1] * newCount, stepM[2] * newCount];
  if (!lastOffsetM.every(Number.isFinite)) {
    return failure("limit_exceeded", "末端偏移超出有限数值范围。");
  }
  return {ok: true, value: {stepM, lastOffsetM}};
}

/** Check currently declared capability and local snapshot. Preview/commit
 * still need host-side binding, exact validation, and user confirmation. */
export function checkIntentAgainstContext(
  intent: ArrayIntent, cap: Capability, snapshot: Snapshot,
): Result<ArraySummary> {
  // Reparse at this admission boundary. Even a typed caller may forward
  // untrusted data by a cast; consume only the validated, copied records.
  const parsed = parseIntent(intent);
  if (!parsed.ok) return parsed;
  const checked = validateContext(cap, snapshot);
  if (!checked.ok) return checked;
  const newCount = freshCount(parsed.value);
  if (newCount > Math.min(PILOT_MAX_NEW, checked.value.capability.maxNew)) {
    return failure("limit_exceeded", "超过当前宿主单次新增上限，不截断或拆批。");
  }
  const step = summarizeStep(parsed.value.step_mm, newCount);
  if (!step.ok) return step;
  return {ok: true, value: {newCount, ...step.value}};
}
