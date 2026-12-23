// Resolve the host explicitly. Never fetch a branch, copy credentials, or commit a generated module.
import {mkdirSync, readFileSync, writeFileSync, existsSync} from "node:fs";
import {execFileSync} from "node:child_process";
import {resolve, join, dirname} from "node:path";
import {fileURLToPath} from "node:url";
import {createHash} from "node:crypto";

const root = fileURLToPath(new URL("../", import.meta.url));
const [hostPath] = process.argv.slice(2);
if (!hostPath) throw Error("Expected the path to the TOMO3D checkout.");
const host = resolve(hostPath);
const relative = "apps/desktop/src/ai/generated/desktop_plan.wasm";
const target = join(host,relative);
const git = (dir,...args) => execFileSync("git",["-C",dir,...args],{encoding:"utf8"}).trim();
if (JSON.parse(readFileSync(join(host,"apps/desktop/package.json"),"utf8")).name !== "tomo-desktop" ||
    !existsSync(join(host,"apps/desktop/src/ai/desktopPlan.ts")))
  throw Error("A compatible TOMO3D desktop checkout is required.");
git(host,"check-ignore","--quiet",relative);
const wasm = join(root,"target/wasm32-unknown-unknown/release/examples/desktop_plan.wasm");
const native = join(root,"target/debug/tomoai" + (process.platform === "win32" ? ".exe" : ""));
execFileSync(process.execPath,[join(root,"tools/check-desktop-plan.mjs"),wasm,native],{stdio:"inherit"});
const data = readFileSync(wasm);
mkdirSync(dirname(target), {recursive:true});
writeFileSync(target,data);
for (const [name,dir] of [["TOMOAI",root],["TOMO3D",host]]) {
  console.log(name, git(dir,"rev-parse","HEAD"), git(dir,"status","--porcelain") ? "(modified)" : "(clean)");
}
console.log(relative,createHash("sha256").update(data).digest("hex"));
