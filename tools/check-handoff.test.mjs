import {strict as assert} from "node:assert";
import {readFileSync} from "node:fs";
import {test} from "node:test";
import {issues} from "./check-handoff.mjs";

const board = readFileSync(new URL("../docs/STATUS.md", import.meta.url), "utf8");
const template = readFileSync(new URL("../.github/pull_request_template.md", import.meta.url), "utf8");
// Synthetic issue reference in this repository; not a real issue or external task.
const ref = "#999999";
test("reject an empty template or an issue-only handoff", () => {
  for (const body of ["", template, ref, `Refs ${ref}`, template + `\r\nRefs ${ref}\r\n`, "<!-- pending -->"])
    assert.ok(issues(board, body).length);
  assert.deepEqual(issues(board, `Refs ${ref}\nC1 仅返回只读提案。缺参和超限均无写入。`), []);
});
test("allow the current board and keep running logs out", () => {
  assert.deepEqual(issues(board), []);
  for (const status of ["", board + "x".repeat(8192), board + "\nx".repeat(81)])
    assert.ok(issues(status).length);
});
