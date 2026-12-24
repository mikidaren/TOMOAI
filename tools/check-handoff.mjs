import {readFileSync} from "node:fs";
import {fileURLToPath} from "node:url";
import {resolve} from "node:path";

export function issues(status, body) {
  const errors = [];
  if (Buffer.byteLength(status) > 8192 || status.trimEnd().split(/\r?\n/).length > 80)
    errors.push("Replace the current checkpoint. Keep the running log in the PR.");
  for (const section of ["用户动作", "当前证据", "下一步"]) {
    if (!new RegExp("^## " + section + "[ \\t]*\\r?$", "m").test(status))
      errors.push("Missing status section " + section);
  }
  if (body !== undefined) {
    const content = body.replace(/<!--[\s\S]*?-->/g, "")
      .split(/\r?\n/).filter(line => !/^\s*#{1,6}\s/.test(line))
      .join("\n").replace(/^\s*(?:refs?|fixes|closes|resolves)\s+#\d+\s*$/gim, "")
      .replace(/^\s*#\d+\s*$/gm, "").trim();
    if (!content) errors.push("Describe the behavior and verification in this PR. An issue reference alone is insufficient.");
  }
  return errors;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const status = readFileSync(new URL("../docs/STATUS.md", import.meta.url), "utf8");
  const body = process.env.GITHUB_EVENT_NAME === "pull_request"
    ? JSON.parse(readFileSync(process.env.GITHUB_EVENT_PATH, "utf8")).pull_request.body ?? ""
    : undefined;
  const errors = issues(status, body);
  for (const error of errors) console.error(error);
  if (errors.length) process.exitCode = 1;
}
