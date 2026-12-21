/** Narrow, read-only decoder for TOMO3D session_command_v2 transport.
 * An admitted response is not a confirmed edit, authorization, or proof of
 * geometry. Operation-specific result and revision checks belong to callers.
 */
import type { Result } from "./types.ts";

export const KERNEL_PROTOCOL_VERSION = 2 as const;
export const KERNEL_RESPONSE_MAX_CODE_UNITS = 64 * 1024 * 1024;
const MAX_DEPTH = 64;
const MAX_VALUES = 2_000_000;

export type KernelEnvelope =
  | Readonly<{
      protocolVersion: typeof KERNEL_PROTOCOL_VERSION;
      ok: true;
      documentId: string;
      revision: number;
      result: Readonly<Record<string, unknown>>;
    }>
  | Readonly<{
      protocolVersion: typeof KERNEL_PROTOCOL_VERSION;
      ok: false;
      documentId?: string;
      revision?: number;
      error: Readonly<{ code: string; message: string }>;
    }>;

function invalid(message: string): Result<never> {
  return { ok: false, code: "incompatible_host", message };
}

function plain(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value) &&
    Object.getPrototypeOf(value) === Object.prototype;
}

function id(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0 &&
    !/[\u0000-\u001f\u007f-\u009f\uD800-\uDFFF]/u.test(value) &&
    new TextEncoder().encode(value).length <= 128;
}

function revision(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function nonempty(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

/**
 * Scan before JSON.parse: bound nesting and total values, reject duplicate
 * object keys (including escape-equivalent spellings), and reject numbers
 * JSON.parse would convert to Infinity. JSON.parse still checks all syntax.
 * We never evaluate strings, interpret a URL, revive objects or invoke code
 * from the wire. A bounded recursive walk is safe at this fixed depth.
 */
function inspectJson(raw: string): void {
  let pos = 0;
  let values = 0;
  const bad = () => { throw new Error("malformed or oversized JSON"); };
  const skip = () => {
    while (pos < raw.length && /[ \t\n\r]/.test(raw[pos])) pos++;
  };
  const take = (char: string) => {
    skip();
    if (raw[pos] !== char) bad();
    pos++;
  };
  const stringToken = (): string => {
    skip();
    const start = pos;
    if (raw[pos++] !== '"') bad();
    while (pos < raw.length) {
      const c = raw[pos++];
      if (c === '"') return raw.slice(start, pos);
      if (c === "\\") {
        // The final JSON.parse also validates escape sequences and raw
        // control characters. Skipping exactly one character finds the
        // terminating quote without misreading an escaped quote.
        if (pos >= raw.length) bad();
        pos++;
      }
    }
    return bad();
  };
  const value = (depth: number): void => {
    if (depth > MAX_DEPTH || ++values > MAX_VALUES) bad();
    skip();
    if (raw[pos] === "{") {
      pos++;
      skip();
      const keys = new Set<string>();
      if (raw[pos] === "}") { pos++; return; }
      for (;;) {
        const key = JSON.parse(stringToken()) as string;
        if (keys.has(key)) bad();
        keys.add(key);
        take(":");
        value(depth + 1);
        skip();
        if (raw[pos] === "}") { pos++; return; }
        take(",");
      }
    }
    if (raw[pos] === "[") {
      pos++;
      skip();
      if (raw[pos] === "]") { pos++; return; }
      for (;;) {
        value(depth + 1);
        skip();
        if (raw[pos] === "]") { pos++; return; }
        take(",");
      }
    }
    if (raw[pos] === '"') { stringToken(); return; }
    const start = pos;
    while (pos < raw.length && !/[ \t\n\r,\]}]/.test(raw[pos])) pos++;
    const token = raw.slice(start, pos);
    if (token === "true" || token === "false" || token === "null") return;
    if (!/^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?$/.test(token) ||
      !Number.isFinite(Number(token))) bad();
  };
  value(1);
  skip();
  if (pos !== raw.length) bad();
}

export function decodeKernelResponse(raw: string, expectedDocument: string): Result<KernelEnvelope> {
  if (!id(expectedDocument) || typeof raw !== "string" ||
      raw.length === 0 || raw.length > KERNEL_RESPONSE_MAX_CODE_UNITS) {
    return invalid("内核回执或请求文档标识不符合传输限制。");
  }
  try {
    inspectJson(raw);
    const data: unknown = JSON.parse(raw);
    if (!plain(data) || data.protocolVersion !== KERNEL_PROTOCOL_VERSION ||
      typeof data.ok !== "boolean") {
      return invalid("内核回执协议版本或状态字段无效。");
    }
    const hasDoc = Object.hasOwn(data, "documentId");
    const hasRev = Object.hasOwn(data, "revision");
    if ((hasDoc && (!id(data.documentId) || data.documentId !== expectedDocument)) ||
      (hasRev && (!hasDoc || !revision(data.revision)))) {
      return invalid("内核回执的文档或修订标识无效。");
    }
    if (data.ok) {
      if (!id(data.documentId) || !revision(data.revision) ||
        !plain(data.result) || Object.hasOwn(data, "error")) {
        return invalid("内核成功回执缺少必要字段或状态互斥。");
      }
      return { ok: true, value: Object.freeze({
        protocolVersion: KERNEL_PROTOCOL_VERSION,
        ok: true,
        documentId: data.documentId,
        revision: data.revision,
        result: Object.freeze(data.result),
      }) };
    }
    if (Object.hasOwn(data, "result") || !plain(data.error) ||
      !nonempty(data.error.code) || !nonempty(data.error.message)) {
      return invalid("内核失败回执缺少错误信息或状态互斥。");
    }
    // Rust pre-dispatch failures omit both correlation fields; errors such
    // as documentNotOpen may identify only the document. Never fabricate the
    // absent fields. An unbound failure cannot confirm a particular write.
    const error = Object.freeze({ code: data.error.code, message: data.error.message });
    const value: KernelEnvelope = Object.freeze({
      protocolVersion: KERNEL_PROTOCOL_VERSION,
      ok: false,
      ...(hasDoc ? { documentId: data.documentId as string } : {}),
      ...(hasRev ? { revision: data.revision as number } : {}),
      error,
    });
    return { ok: true, value };
  } catch {
    return invalid("内核回执不是受支持的有限、无歧义 JSON。");
  }
}
