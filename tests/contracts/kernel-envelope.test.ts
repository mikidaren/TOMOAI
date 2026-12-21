import test from "node:test";
import assert from "node:assert/strict";
import { decodeKernelResponse, KERNEL_RESPONSE_MAX_CODE_UNITS } from "../../src/contracts/kernel-envelope.ts";
const doc = "pilot-doc";
const success = () => ({
  protocolVersion: 2, documentId: doc, ok: true, revision: 3,
  result: { op: "execute", reply: { base_revision: 2, revision: 3, output: { kind: "edited" } } },
});
const failure = () => ({
  protocolVersion: 2, documentId: doc, revision: 4, ok: false,
  error: { code: "staleRevision", message: "Expected revision 3, got 4" },
});
const decode = (value: unknown) => decodeKernelResponse(JSON.stringify(value), doc);
test("decode actual-shaped execute/read success, preserve opaque result only", () => {
  const source = success();
  const r = decode({ ...source, optionalFuture: 42, writeAuthorized: true });
  assert.equal(r.ok, true);
  if (!r.ok) return;
  assert.deepEqual(r.value, source);
  assert.equal(r.value.ok, true);
  assert.equal(Object.hasOwn(r.value, "writeAuthorized"), false);
  assert(Object.isFrozen(r.value));
  const read = { ...source, revision: 0, result: { op: "read", undoDepth: 0, redoDepth: 0, views: [] } };
  assert.deepEqual(decode(read), { ok: true, value: read });
});
test("admit legitimate errors and preserve optional correlation fields", () => {
  const stale = failure();
  assert.deepEqual(decode(stale), { ok: true, value: stale });
  const early = { protocolVersion: 2, ok: false, error: { code: "invalidRequest", message: "Invalid request" } };
  assert.deepEqual(decode(early), { ok: true, value: early });
  const missing = { ...early, documentId: doc, error: { code: "documentNotOpen", message: "Not open" } };
  assert.deepEqual(decode(missing), { ok: true, value: missing });
});
test("reject wrong document, version, revision, ambiguous or malformed status", () => {
  for (const patch of [
    { protocolVersion: 1 }, { protocolVersion: "2" }, { documentId: "another" },
    { documentId: null }, { revision: -1 }, { revision: 1.5 },
    { revision: Number.MAX_SAFE_INTEGER + 1 }, { revision: "3" }, { ok: "true" },
    { result: null }, { result: [] }, { result: "script" }, { error: { code: "oops", message: "bad" } },
  ]) assert.equal(decode({ ...success(), ...patch }).ok, false);
  for (const missing of ["protocolVersion", "documentId", "revision", "result", "ok"]) {
    const source = success() as Record<string, unknown>;
    delete source[missing];
    assert.equal(decode(source).ok, false);
  }
  for (const patch of [{ documentId: "another" }, { revision: null }, { result: {} },
    { error: { code: 4, message: "bad" } }, { error: { code: "", message: "bad" } },
    { error: { code: "bad" } }, { error: [] }]) assert.equal(decode({ ...failure(), ...patch }).ok, false);
  const unbound = failure() as Record<string, unknown>;
  delete unbound.documentId;
  assert.equal(decode(unbound).ok, false);
  assert.equal(decodeKernelResponse(JSON.stringify(success()), "").ok, false);
});
test("reject duplicate keys including escaped duplicate, invalid JSON and infinities", () => {
  for (const raw of [
    'null', '[]', '{', 'true', '{} extra',
    '{"protocolVersion":2,"ok":false,"ok":true,"documentId":"pilot-doc","revision":0,"result":{}}',
    '{"protocolVersion":2,"ok":true,"documentId":"pilot-doc","revision":0,"result":{"x":1,"\\u0078":2}}',
    '{"protocolVersion":2,"ok":true,"documentId":"pilot-doc","revision":0,"result":{"x":1e999}}',
    '{"protocolVersion":2,"ok":true,"documentId":"pilot-doc","revision":0,"result":{"x":NaN}}',
    '{"protocolVersion":2,"ok":true,"documentId":"pilot-doc","revision":0,"result":{"x":1,}}',
  ]) assert.equal(decodeKernelResponse(raw, doc).ok, false, raw);
  assert.equal(decode({ ...success(), result: { text: 'quotes " \\\n [] {} : ,' } }).ok, true);
});
test("enforce code-unit/depth limits without attempting use of payload strings", () => {
  const deep = '{"protocolVersion":2,"ok":true,"documentId":"pilot-doc","revision":0,"result":{"x":' +
    '['.repeat(65) + '0' + ']'.repeat(65) + '}}';
  assert.equal(decodeKernelResponse(deep, doc).ok, false);
  assert.equal(decodeKernelResponse(" ".repeat(KERNEL_RESPONSE_MAX_CODE_UNITS + 1), doc).ok, false);
  const r = decode({ ...success(), result: { arbitrary: "javascript:throw new Error('never execute')" } });
  assert(r.ok && r.value.ok);
  assert.equal(r.value.result.arbitrary, "javascript:throw new Error('never execute')");
});
