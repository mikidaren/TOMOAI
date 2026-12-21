/** Untrusted proposals and host messages are parsed as data, never commands.
 * Intent keys are closed; optional host response fields are forward-compatible
 * but never copied into the trusted result or consulted for authorization.
 */
import {
  INTENT_SCHEMA,
  PILOT_MAX_NEW,
  type ArrayIntent,
  type Capability,
  type ErrorCode,
  type Result,
  type Snapshot,
  type Vec3,
} from "./types.ts";

type Data = Record<string, unknown>;

function fail(code: ErrorCode, message: string): Result<never> {
  return { ok: false, code, message };
}

// Do not invoke getters, accept inherited keys or spread unknown input.
// Inputs are versioned plain serializable records, not class instances.
function record(input: unknown, keys: readonly string[], exact: boolean): Data | null {
  if (typeof input !== "object" || input === null || Array.isArray(input)) return null;
  const prototype = Object.getPrototypeOf(input);
  if (prototype !== Object.prototype && prototype !== null) return null;
  if (exact) {
    const actual = Reflect.ownKeys(input);
    if (actual.length !== keys.length ||
      actual.some((key) => typeof key !== "string" || !keys.includes(key))) return null;
  }
  const result: Data = Object.create(null);
  for (const key of keys) {
    const descriptor = Object.getOwnPropertyDescriptor(input, key);
    if (!descriptor || !descriptor.enumerable || !Object.hasOwn(descriptor, "value")) return null;
    result[key] = descriptor.value;
  }
  return result;
}

function denseArray(input: unknown, maxLength: number): unknown[] | null {
  if (!Array.isArray(input) || Object.getPrototypeOf(input) !== Array.prototype) return null;
  const length = Object.getOwnPropertyDescriptor(input, "length")?.value;
  if (!Number.isSafeInteger(length) || length < 0 || length > maxLength) return null;
  if (Reflect.ownKeys(input).length !== length + 1) return null;
  const out: unknown[] = [];
  for (let i = 0; i < length; i++) {
    const descriptor = Object.getOwnPropertyDescriptor(input, String(i));
    if (!descriptor || !descriptor.enumerable || !Object.hasOwn(descriptor, "value")) return null;
    out.push(descriptor.value);
  }
  return out;
}

const finiteNumber = (value: unknown): value is number =>
  typeof value === "number" && Number.isFinite(value);
const counter = (value: unknown): value is number =>
  typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
const nonempty = (value: unknown): value is string =>
  typeof value === "string" && value.trim().length > 0 && !value.includes("\0");
const bool = (value: unknown): value is boolean => typeof value === "boolean";

const INTENT_KEYS = ["schema", "operation", "source", "frame", "step_mm", "total_including_source"] as const;
const CAPABILITY_KEYS = ["protocolMajor", "hostVersion", "operations", "maxNew", "preview", "undo", "writeAuthorized"] as const;
const SNAPSHOT_KEYS = ["session", "document", "revision", "selectionVersion", "planeVersion", "selectionCount", "selectionEditable", "selectionExact"] as const;

/** Read a typed model/user intent before any object binding, preview, or write. */
export function parseIntent(input: unknown): Result<ArrayIntent> {
  try {
    const row = record(input, INTENT_KEYS, true);
    if (!row || row.schema !== INTENT_SCHEMA || row.operation !== "array_linear" ||
      row.source !== "single_selected_body" || row.frame !== "world") {
      return fail("invalid_intent", "不支持或不完整的意图字段。");
    }
    const step = denseArray(row.step_mm, 3);
    if (!step || step.length !== 3 || !step.every(finiteNumber) ||
      step.every((v) => v === 0)) {
      return fail("invalid_intent", "世界步长须为三个有限毫米分量，且不能为零向量。");
    }
    const count = row.total_including_source;
    if (!counter(count) || count < 2) {
      return fail("invalid_intent", "含原件总数须为至少 2 的安全整数。");
    }
    if (count - 1 > PILOT_MAX_NEW) {
      return fail("limit_exceeded", "新增数量超过试点单次上限，不截断或分批。");
    }
    const step_mm: Vec3 = Object.freeze([step[0], step[1], step[2]] as [number, number, number]);
    const value: ArrayIntent = Object.freeze({
      schema: INTENT_SCHEMA,
      operation: "array_linear",
      source: "single_selected_body",
      frame: "world",
      step_mm,
      total_including_source: count,
    });
    return { ok: true, value };
  } catch {
    return fail("invalid_intent", "无法读取规范的意图数据。");
  }
}

function parseCapability(input: unknown): Capability | null {
  const row = record(input, CAPABILITY_KEYS, false);
  if (!row || !counter(row.protocolMajor) || !nonempty(row.hostVersion) ||
    !counter(row.maxNew) || !bool(row.preview) || !bool(row.undo) || !bool(row.writeAuthorized)) return null;
  // Bounded inventory, not a duplicated support table. Unknown operation
  // names are legal on newer compatible hosts.
  const operations = denseArray(row.operations, 4096);
  if (!operations || !operations.every(nonempty) ||
    new Set(operations).size !== operations.length) return null;
  return Object.freeze({
    protocolMajor: row.protocolMajor,
    hostVersion: row.hostVersion,
    operations: Object.freeze(operations as string[]),
    maxNew: row.maxNew,
    preview: row.preview,
    undo: row.undo,
    writeAuthorized: row.writeAuthorized,
  });
}

function parseSnapshot(input: unknown): Snapshot | null {
  const row = record(input, SNAPSHOT_KEYS, false);
  if (!row || !nonempty(row.session) || !nonempty(row.document) ||
    !counter(row.revision) || !counter(row.selectionVersion) ||
    !counter(row.planeVersion) || !counter(row.selectionCount) ||
    !bool(row.selectionEditable) || !bool(row.selectionExact)) return null;
  return Object.freeze({
    session: row.session,
    document: row.document,
    revision: row.revision,
    selectionVersion: row.selectionVersion,
    planeVersion: row.planeVersion,
    selectionCount: row.selectionCount,
    selectionEditable: row.selectionEditable,
    selectionExact: row.selectionExact,
  });
}

/** Compatibility and local admission gates for a proposed exact array.
 * Success is not a confirmation, lease, or permission to commit. Actual
 * count/geometry budgets and fresh snapshot binding remain the host's job.
 */
export function validateContext(cap: unknown, snapshot: unknown):
  Result<{ capability: Capability; snapshot: Snapshot }> {
  try {
    const capability = parseCapability(cap);
    const checkedSnapshot = parseSnapshot(snapshot);
    if (!capability || !checkedSnapshot) {
      return fail("incompatible_host", "宿主能力或文档快照不符合协议。");
    }
    if (capability.protocolMajor !== 1 || !capability.preview || !capability.undo) {
      return fail("incompatible_host", "宿主缺少兼容协议或可预览、可撤销保障。");
    }
    if (!capability.operations.includes("array_linear")) {
      return fail("unsupported", "当前宿主未声明精确线性阵列能力。");
    }
    if (!capability.writeAuthorized) {
      return fail("write_not_authorized", "当前未获得写入授权。");
    }
    if (checkedSnapshot.selectionCount !== 1) {
      return fail("selection_required", "需要恰好一个选中的源实体。");
    }
    if (!checkedSnapshot.selectionEditable) {
      return fail("selection_locked", "选中的实体不可编辑。");
    }
    if (!checkedSnapshot.selectionExact) {
      return fail("unsupported", "选中的实体未声明精确几何能力。");
    }
    return { ok: true, value: Object.freeze({ capability, snapshot: checkedSnapshot }) };
  } catch {
    return fail("incompatible_host", "无法读取规范的宿主能力或快照。");
  }
}
