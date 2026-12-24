// Local-only pairing of a read-only desktop planner. Never fetch/build, change
// tracked host files, copy credentials, or use an existing differing module.
import {
  closeSync, fsyncSync, linkSync, lstatSync, mkdirSync, openSync,
  readFileSync, realpathSync, unlinkSync, writeFileSync,
} from "node:fs";
import {execFileSync} from "node:child_process";
import {resolve, join, dirname} from "node:path";
import {fileURLToPath} from "node:url";
import {createHash, randomBytes} from "node:crypto";

const root = realpathSync(fileURLToPath(new URL("../", import.meta.url)));
const [hostPath, ...opts] = process.argv.slice(2);
if (!hostPath || (opts.length !== 0 && (opts.length !== 4 ||
    opts[0] !== "--wasm-sha256" || opts[2] !== "--native-sha256")))
  throw Error("Usage: pair-desktop.mjs HOST [--wasm-sha256 SHA --native-sha256 SHA]");
const digest = data => createHash("sha256").update(data).digest("hex");
const validPin = pin => /^[0-9a-f]{64}$/.test(pin);
if (opts.length && (!validPin(opts[1]) || !validPin(opts[3])))
  throw Error("Both supplied artifact SHA-256 pins must be lower-case hex.");

const host = resolve(hostPath);
if (realpathSync(host) !== host || !lstatSync(host).isDirectory() || host === root)
  throw Error("An explicit canonical independent TOMO3D checkout is required.");
// No model credentials or arbitrary Git/Node overrides passed to children.
const localEnv = Object.fromEntries(
  ["PATH","Path","SYSTEMROOT","SystemRoot","WINDIR","TEMP","TMP","TMPDIR","PATHEXT"]
    .filter(k => process.env[k] !== undefined).map(k => [k, process.env[k]]),
);
const git = (dir,...args) => execFileSync("git",["-C",dir,...args],{
  encoding:"utf8",env:{...localEnv,GIT_OPTIONAL_LOCKS:"0"},timeout:30000,
}).trim();
if (realpathSync(git(host,"rev-parse","--show-toplevel")) !== host)
  throw Error("The selected directory is not the TOMO3D Git checkout root.");
const relative = "apps/desktop/src/ai/generated/desktop_plan.wasm";
const target = join(host,relative);
const absent = p => {
  try { lstatSync(p); return false; }
  catch (e) { if (e.code === "ENOENT") return true; throw e; }
};
const localRegular = (path,cap) => {
  const st = lstatSync(path);
  if (!st.isFile() || st.isSymbolicLink() || realpathSync(path) !== path ||
      st.size === 0 || st.size > cap) throw Error("Expected a bounded local regular file: " + path);
  const data = readFileSync(path);
  if (data.length !== st.size) throw Error("Local artifact changed while reading.");
  return data;
};
const app = join(host,"apps/desktop");
if (JSON.parse(localRegular(join(app,"package.json"),1024*1024).toString("utf8")).name !== "tomo-desktop")
  throw Error("A compatible TOMO3D desktop checkout is required.");
localRegular(join(app,"src/ai/desktopPlan.ts"),1024*1024);
const ignoredUntracked = rel => {
  if (git(host,"ls-files","--",rel) !== "") throw Error("Refusing a tracked host file: "+rel);
  git(host,"check-ignore","--quiet","--",rel); // Fail closed if not ignored.
};
ignoredUntracked(relative);

const wasm = join(root,"target/wasm32-unknown-unknown/release/examples/desktop_plan.wasm");
const native = join(root,"target/debug/tomoai" + (process.platform === "win32" ? ".exe" : ""));
const data = localRegular(wasm,64*1024*1024);
const wasmPin = digest(data);
const nativePin = digest(localRegular(native,256*1024*1024));
if (opts.length && (opts[1] !== wasmPin || opts[3] !== nativePin))
  throw Error("Supplied artifact pins do not match local bytes.");
// The complete module is import-free, so it has no CAD/host/network imports.
if (WebAssembly.Module.imports(new WebAssembly.Module(data)).length !== 0)
  throw Error("A desktop planner may not import any host function.");
// This runs the existing offline real native/WASM checker; no host project is passed.
execFileSync(process.execPath,[join(root,"tools/check-desktop-plan.mjs"),wasm,native],{
  cwd:root,env:localEnv,stdio:"inherit",timeout:120000,
});
if (digest(localRegular(wasm,64*1024*1024)) !== wasmPin ||
    digest(localRegular(native,256*1024*1024)) !== nativePin)
  throw Error("An artifact changed during the offline parity check.");

const folder = dirname(target);
if (absent(folder)) mkdirSync(folder,{recursive:false,mode:0o700});
if (realpathSync(folder) !== folder || !lstatSync(folder).isDirectory())
  throw Error("The generated directory must not redirect outside the checkout.");
ignoredUntracked(relative);
if (!absent(target)) {
  if (digest(localRegular(target,64*1024*1024)) !== wasmPin)
    throw Error("A differing planner module already exists; select a fresh checkout/leaf.");
} else {
  // Stage in this repository's ignored build directory, rather than adding
  // extra files to the host checkout (which may ignore only the exact leaf).
  // Exclusive creation and hard-link publication provide no-clobber semantics.
  // If the checkouts are on different filesystems, fail closed.
  const stageName = ".desktop_plan-" + randomBytes(16).toString("hex") + ".wasm";
  const stageDir = dirname(wasm);
  const stage = join(stageDir,stageName);
  if (realpathSync(stageDir) !== stageDir || !lstatSync(stageDir).isDirectory())
    throw Error("Build artifact staging directory must be local and canonical.");
  const fd = openSync(stage,"wx",0o600);
  try {
    try { writeFileSync(fd,data); fsyncSync(fd); } finally { closeSync(fd); }
    if (digest(localRegular(stage,64*1024*1024)) !== wasmPin)
      throw Error("Staged module bytes changed.");
    ignoredUntracked(relative);
    if (realpathSync(folder) !== folder) throw Error("Generated directory changed.");
    linkSync(stage,target);
  } finally { unlinkSync(stage); }
}
if (digest(localRegular(target,64*1024*1024)) !== wasmPin)
  throw Error("Published planner module does not match the checked bytes.");
for (const [name,dir] of [["TOMOAI",root],["TOMO3D",host]])
  console.log(name,git(dir,"rev-parse","HEAD"),git(dir,"status","--porcelain") ? "(modified)" : "(clean)");
console.log(relative,wasmPin,"native_cli_sha256",nativePin);
console.log("Read-only planner paired; this is not a live host preview or execution proof.");
