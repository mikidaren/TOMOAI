/** Local-only adapter to TOMO3D's exact ArrayLinear command wire.
 * Real IDs originate with the host selection and allocator, never model intent.
 * This function checks the supplied IDs, not actual allocator freshness,
 * topology budget, or current revision. The real host remains authoritative. */
import { parseIntent, validateContext } from "../contracts/validate.ts";
import { PILOT_MAX_NEW, type Result } from "../contracts/types.ts";
import { checkIntentAgainstContext } from "../semantics/index.ts";

export type KernelArrayLinear = Readonly<{
  type: "array_linear";
  body: string;
  new_bodies: readonly string[];
  world_step: Readonly<{ x: number; y: number; z: number }>;
}>;

const MAX_ID_BYTES = 4096;
// Rust session valid_id rejects trim-empty strings and Unicode control chars.
// A local transport bound also excludes oversized and malformed UTF-16 IDs.
function validId(value: unknown): value is string {
  return typeof value === "string" &&
    value.length <= MAX_ID_BYTES &&
    !/^\p{White_Space}*$/u.test(value) &&
    !/[\p{Cc}\uD800-\uDFFF]/u.test(value) &&
    new TextEncoder().encode(value).length <= MAX_ID_BYTES;
}

function refuse(message: string): Result<never> {
  return {ok:false,code:"invalid_intent",message};
}

export function bindKernelArray(
  intent: unknown,
  cap: unknown,
  snapshot: unknown,
  sourceBodyId: string,
  newBodyIds: readonly string[],
): Result<KernelArrayLinear> {
  const checked = parseIntent(intent);
  if (!checked.ok) return checked;
  const context = validateContext(cap,snapshot);
  if (!context.ok) return context;
  const summary = checkIntentAgainstContext(checked.value,context.value.capability,context.value.snapshot);
  if (!summary.ok) return summary;
  // Treat even local ID containers as untrusted data: no coercion, accessor
  // invocation, subclass, sparse item, or arbitrary extension fields.
  try {
    if (!validId(sourceBodyId)) return refuse("宿主选中实体 ID 无效。");
    if (!Array.isArray(newBodyIds) || Object.getPrototypeOf(newBodyIds)!==Array.prototype) {
      return refuse("宿主须提供明确的新增实体 ID 数组。");
    }
    const len = Object.getOwnPropertyDescriptor(newBodyIds,"length")?.value;
    if (!Number.isSafeInteger(len) || len < 1 || len > PILOT_MAX_NEW ||
        len !== summary.value.newCount || Reflect.ownKeys(newBodyIds).length !== len + 1) {
      return refuse("新增实体 ID 数量须与阵列参数一致。");
    }
    const ids: string[] = [];
    const seen = new Set([sourceBodyId]);
    for(let i=0;i<len;i++){
      const d = Object.getOwnPropertyDescriptor(newBodyIds,String(i));
      if (!d || !d.enumerable || !Object.hasOwn(d,"value") ||
          !validId(d.value) || seen.has(d.value)) {
        return refuse("新增实体 ID 无效、重复或与原件冲突。");
      }
      seen.add(d.value);
      ids.push(d.value);
    }
    const [x,y,z] = summary.value.stepM;
    return { ok:true, value:Object.freeze({
      type:"array_linear",
      body:sourceBodyId,
      new_bodies:Object.freeze(ids),
      world_step:Object.freeze({x,y,z}),
    }) };
  } catch {
    return refuse("无法读取宿主实体 ID。");
  }
}
