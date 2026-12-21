/**
 * Actual pinned WASM, headless benchmark route. No browser, screen, viewport
 * buffer-rebuild, real user wait, remote inference or live document claims.
 */
import {createHash} from "node:crypto";
import {readFileSync} from "node:fs";
import {createRequire} from "node:module";
import {resolve,dirname,join} from "node:path";
import {fileURLToPath} from "node:url";
import {spawnSync} from "node:child_process";
import {performance} from "node:perf_hooks";
import {HostLifecycle} from "../../src/host/index.ts";
import type {HostPort,VerifyInspection} from "../../src/host/index.ts";
import {planLocal} from "../../src/planner/index.ts";
import {checkIntentAgainstContext} from "../../src/semantics/index.ts";
import {describeArray,aggregateTaskMetrics} from "../../src/feedback/index.ts";
import type {PhaseSpan,TaskMetrics} from "../../src/feedback/index.ts";
import {pilotColumns} from "./pilot-verifier.ts";
import type {ColumnCase} from "./pilot-verifier.ts";
import {KernelPilotHost} from "./kernel-host.ts";
import {makeKernelVerifier,readKernelScene,verifyKernelCommit,verifyKernelInitial} from "./kernel-verifier.ts";

const PIN = Object.freeze({
  wasmSha256: "4d49eca9fb2b50860a3a24361b80cf1562bbb0c2f00bf1a7d53ec1c474fee67c",
  jsSha256: "a7de47fbef95e2389e981973b949b7b8e71e0ec679f2c53810119e2f476f1f00",
  kernelMain: "91cacf1",
  testedHead: "31b6ad3",
});
const LIMIT = 30;
const SCENES = [1,1000] as const;
const CASES = ["C1","C2","C3"] as const;
export type KernelCaseId = typeof CASES[number];
export type KernelSceneSize = typeof SCENES[number];
export type KernelMode = "cold_process"|"warm_module_new_scene";
type Rpc = (input:string)=>string;
export type LoadedKernel = Readonly<{rpc:Rpc;moduleInstantiationMs:number;hashVerificationMs:number}>;
const actualEngines = new WeakMap<LoadedKernel,number>();
type Method = "capabilities"|"snapshot"|"preview"|"inspectDraft"|"inspectCommitted"|"cancel"|"authorize"|"commit"|"status";
type Meter = {calls:number;elapsedMs:number};
const METHODS: readonly Method[] = ["capabilities","snapshot","preview","inspectDraft","inspectCommitted","cancel","authorize","commit","status"];
const digest = (bytes:Uint8Array)=>createHash("sha256").update(bytes).digest("hex");
const now = ()=>performance.now();

/** Hash check is not included in module-instantiation time. Reading bytes
 * for verification can warm the OS page cache; never call this cold disk IO. */
export function loadPinnedKernel(jsPath:string):LoadedKernel {
  const require=createRequire(import.meta.url);
  const verificationStart=now();
  // Resolve the actual CommonJS filename first (including symlinks), since
  // its __dirname selects the module's sibling WASM file.
  const resolved=require.resolve(resolve(jsPath));
  if (digest(readFileSync(resolved))!==PIN.jsSha256 ||
      digest(readFileSync(join(dirname(resolved),"tomo_kernel_wasm_bg.wasm")))!==PIN.wasmSha256) {
    throw new Error("pinned WASM module digest mismatch");
  }
  const hashVerificationMs=now()-verificationStart;
  if (require.cache[resolved]) throw new Error("module already loaded; use the existing warm engine");
  const start=now();
  const mod=require(resolved) as {session_command_v2?:unknown};
  const moduleInstantiationMs=now()-start;
  if(typeof mod.session_command_v2!=="function")throw new Error("pinned module lacks session command");
  const engine=Object.freeze({rpc:mod.session_command_v2 as Rpc,moduleInstantiationMs,hashVerificationMs});
  actualEngines.set(engine,0);
  return engine;
}

function getCase(id:KernelCaseId):ColumnCase {
  const raw=JSON.parse(readFileSync(new URL("../pilot/TOMO-AI-pilot.json",import.meta.url),"utf8")) as {cases:ColumnCase[]};
  const c=raw.cases.find(x=>x.id===id);
  if(!c||c.expect!=="commit")throw new Error("missing positive pilot case");
  return c;
}

class Timing {
  readonly startMs=now();
  private spans:PhaseSpan[]=[];
  private methods=Object.fromEntries(METHODS.map(m=>[m,{calls:0,elapsedMs:0}])) as Record<Method,Meter>;
  private localMs:Record<"planning"|"feedback"|"verify",Meter>={planning:{calls:0,elapsedMs:0},feedback:{calls:0,elapsedMs:0},verify:{calls:0,elapsedMs:0}};
  private record(phase:"local"|"host",meter:Meter,startMs:number):void{
    const endMs=now();meter.calls++;meter.elapsedMs+=endMs-startMs;
    this.spans.push({phase,startMs,endMs});
  }
  sync<T>(key:keyof Timing["localMs"],f:()=>T):T {
    const start=now();try{return f();}finally{this.record("local",this.localMs[key],start);}
  }
  async verify<T>(f:()=>T|Promise<T>):Promise<T>{
    const start=now();try{return await f();}finally{this.record("local",this.localMs.verify,start);}
  }
  async host<T>(key:Method,f:()=>T|Promise<T>):Promise<T>{
    const start=now();try{return await f();}finally{this.record("host",this.methods[key],start);}
  }
  wrap(host:HostPort):HostPort {
    // Forward exact inputs and exact outputs without retaining raw host data.
    return {
      capabilities:()=>this.host("capabilities",()=>host.capabilities()),
      snapshot:()=>this.host("snapshot",()=>host.snapshot()),
      preview:(intent,binding)=>this.host("preview",()=>host.preview(intent,binding)),
      inspect:(target)=>this.host(target.kind==="draft"?"inspectDraft":"inspectCommitted",()=>host.inspect(target)),
      cancel:(draft)=>this.host("cancel",()=>host.cancel(draft)),
      authorize:(draft,event)=>this.host("authorize",()=>host.authorize(draft,event)),
      commit:(draft,confirmation)=>this.host("commit",()=>host.commit(draft,confirmation)),
      status:(request)=>this.host("status",()=>host.status(request)),
    };
  }
  output():Readonly<{task:TaskMetrics;hostMethods:Readonly<Record<Method,Meter>>;localOperations:Readonly<typeof this.localMs>}>{
    const endMs=now();
    return {task:aggregateTaskMetrics({startMs:this.startMs,endMs,spans:this.spans,modelCalls:[]}),
      hostMethods:structuredClone(this.methods),localOperations:structuredClone(this.localMs)};
  }
}

function timingMs<T>(f:()=>T):{value:T;elapsedMs:number}{
  const start=now();const value=f();return {value,elapsedMs:now()-start};
}
function demand(x:unknown,message:string):asserts x {
  if(!x)throw new Error(message);
}

export async function runKernelMetricCase(
  engine:LoadedKernel,id:KernelCaseId,sceneSize:KernelSceneSize,mode:KernelMode,round=1,
) {
  if(!CASES.includes(id)||!SCENES.includes(sceneSize)||!["cold_process","warm_module_new_scene"].includes(mode)||
    !Number.isSafeInteger(round)||round<1||round>LIMIT)throw new Error("invalid kernel benchmark request");
  const runs=actualEngines.get(engine);
  if(runs===undefined||(mode==="cold_process"&&(runs!==0||process.argv[2]!=="--worker")))throw Error("actual pinned engine or cold worker required");
  actualEngines.set(engine,runs+1);
  const expected=getCase(id);
  const boxes=pilotColumns(sceneSize===1000).map(({id,min,size})=>({id,min,size}));
  const setup=timingMs(()=>new KernelPilotHost(engine.rpc,`m1-kernel-${sceneSize}-${round}-${id}`,boxes));
  const host=setup.value;
  // Initial construction and whole archive/display read happen outside the
  // measured user-task route. These are still real measurements reported.
  try{
    const baseline=timingMs(()=>host.read());
    const baselineVerification=timingMs(()=>verifyKernelInitial(baseline.value,sceneSize===1000));
    const observedBefore=readKernelScene(baseline.value);
    demand(observedBefore.objects.length===sceneSize,"actual source scene count mismatch");
    const verify=makeKernelVerifier(expected,baseline.value);
    // C2 is a true reparameterization of a reviewed C1 draft on the same
    // kernel session. Initial 8 m preview is superseded before 6 m commit.
    const initialCase=id==="C2"?getCase("C1"):undefined;
    const firstVerify=initialCase?makeKernelVerifier(initialCase,baseline.value):undefined;
    const trace=new Timing();
    const timed=trace.wrap(host);
    const planAndDescribe=async(c:ColumnCase)=>{
      const cap=await timed.capabilities(),snap=await timed.snapshot();
      const plan=trace.sync("planning",()=>planLocal(c.prompt,cap,snap));
      demand(plan.kind==="proposal"&&plan.modelCalls===0,"local kernel case proposal failed");
      const summary=trace.sync("feedback",()=>{
        const admitted=checkIntentAgainstContext(plan.intent,cap,snap);
        demand(admitted.ok,"local proposal admission failed");
        return describeArray(plan.intent,admitted.value);
      });
      return {plan,summary};
    };
    const wrappedVerify:VerifyInspection=(inspection,ctx)=>trace.verify(()=>
      firstVerify&&ctx.intent.step_mm[0]===8000?firstVerify(inspection,ctx):verify(inspection,ctx));
    const life=new HostLifecycle(timed,wrappedVerify);
    let firstVerifiedDraftLifecycleMs:number|null=null;
    if(initialCase){
      const first=await planAndDescribe(initialCase);
      demand(first.summary.lastOffsetM[0]===56,"wrong initial local C1 summary");
      const start=now();
      const preview=await life.preview(first.plan.intent);
      firstVerifiedDraftLifecycleMs=now()-start;
      demand(preview.ok&&preview.value.kind==="awaiting_confirmation","initial C1 draft failed");
    }
    const {plan,summary}=await planAndDescribe(expected);
    const previewStart=now();
    const preview=await life.preview(plan.intent);
    const verifiedDraftLifecycleMs=now()-previewStart;
    demand(preview.ok&&preview.value.kind==="awaiting_confirmation","actual draft verification failed");
    // Benchmark-only event: immediate, not a real human/screen observation.
    const confirmStart=now();
    const confirmed=await life.confirm(host.confirmationEvent(preview.value.draft));
    const verifiedCommitLifecycleMs=now()-confirmStart;
    demand(confirmed.ok&&confirmed.value.kind==="committed"&&confirmed.value.verified,"actual commit verification failed");
    const measured=trace.output();
    // Additional independent actual archive reads and undo/redo outside task.
    const after=timingMs(()=>host.read());
    const undo=timingMs(()=>host.undo());
    const undone=timingMs(()=>host.read());
    const redo=timingMs(()=>host.redo());
    const redone=timingMs(()=>host.read());
    const verification=timingMs(()=>verifyKernelCommit(expected,baseline.value,after.value,undone.value,redone.value));
    const observedAfter=readKernelScene(after.value);
    const observedUndone=readKernelScene(undone.value);
    const observedRedone=readKernelScene(redone.value);
    demand(host.commits===1&&host.previews===(id==="C2"?2:1),"unexpected kernel preview/commit count");
    return {
      id,sceneSize,mode,round,passed:true,
      scope:"actual_pinned_wasm_headless_kernel",
      sceneSetupMs:setup.elapsedMs,baselineReadMs:baseline.elapsedMs,baselineVerificationMs:baselineVerification.elapsedMs,
      firstVerifiedDraftLifecycleMs,verifiedDraftLifecycleMs,verifiedCommitLifecycleMs,
      ...measured,
      counts:{sourceObjects:observedBefore.objects.length,afterObjects:observedAfter.objects.length,
        undoneObjects:observedUndone.objects.length,redoneObjects:observedRedone.objects.length,
        newCount:summary.newCount,previewCalls:host.previews,commitCalls:host.commits,
        inspectionCalls:host.inspections,statusCalls:host.statusCalls},
      postTask:{readAfterMs:after.elapsedMs,undoMs:undo.elapsedMs,readUndoneMs:undone.elapsedMs,
        redoMs:redo.elapsedMs,readRedoneMs:redone.elapsedMs,independentVerificationMs:verification.elapsedMs},
      qualification:"headless actual kernel archive/display inspection, no actual visible frame, renderer buffers, desktop, human wait or model calls",
    };
  }finally{host.close();}
}

function positiveInt(s:string|undefined,max:number):number {
  const n=Number(s);
  if(!Number.isSafeInteger(n)||n<1||n>max)throw Error("invalid benchmark repeat/scene count");
  return n;
}
function parseArgs(args:string[]) {
  if(args.length!==3&&args.length!==4)throw Error("usage: kernel-metrics.ts C1|C2|C3 1|1000 cold|warm [repeats]");
  const [id,size,mode,repeat]=args;
  if(!CASES.includes(id as KernelCaseId)||!["1","1000"].includes(size)||!["cold","warm"].includes(mode))throw Error("invalid benchmark case");
  return {id:id as KernelCaseId,size:Number(size) as KernelSceneSize,mode:mode==="cold"?"cold_process" as const:"warm_module_new_scene" as const,repeats:repeat===undefined?1:positiveInt(repeat,LIMIT)};
}
async function main() {
  const path=process.env.TOMOAI_KERNEL_WASM_JS;
  if(!path)throw Error("TOMOAI_KERNEL_WASM_JS is required for actual pinned kernel measurement");
  if(process.argv[2]==="--worker"){
    const [id,size,round]=process.argv.slice(3);
    if(!CASES.includes(id as KernelCaseId)||!["1","1000"].includes(size)||process.argv.length!==6)throw Error("invalid internal benchmark worker");
    const module=loadPinnedKernel(path);
    const result=await runKernelMetricCase(module,id as KernelCaseId,Number(size) as KernelSceneSize,"cold_process",positiveInt(round,LIMIT));
    console.log(JSON.stringify({...result,moduleInstantiationMs:module.moduleInstantiationMs,hashVerificationMs:module.hashVerificationMs}));
    return;
  }
  const args=parseArgs(process.argv.slice(2)),rows:unknown[]=[];
  let failed=0;
  const warm=args.mode==="warm_module_new_scene"?loadPinnedKernel(path):undefined;
  for(let round=1;round<=args.repeats;round++){
    try{
      if(warm){
        rows.push(await runKernelMetricCase(warm,args.id,args.size,args.mode,round));
      }else{
        const start=now();
        const child=spawnSync(process.execPath,[fileURLToPath(import.meta.url),"--worker",args.id,String(args.size),String(round)],{
          env:process.env,encoding:"utf8",timeout:300_000,maxBuffer:2*1024*1024});
        const processWallMs=now()-start;
        if(child.status!==0||child.error||!child.stdout)throw Error("actual kernel worker failed");
        rows.push({...JSON.parse(child.stdout),processWallMs});
      }
    }catch{
      failed++;
      rows.push({id:args.id,sceneSize:args.size,mode:args.mode,round,passed:false,error:"kernel benchmark execution/verification failed"});
    }
  }
  console.log(JSON.stringify({schema:"tomoai.kernel.metrics/1",node:process.version,pin:PIN,
    scope:"headless actual pinned WASM; OS page cache not flushed; not UI-to-screen",
    mode:args.mode,
    ...(warm?{warmupModuleInstantiationMs:warm.moduleInstantiationMs,hashVerificationMs:warm.hashVerificationMs}:{}),
    passed:rows.length-failed,failed,rows},null,2));
  if(failed)process.exitCode=1;
}
if(process.argv[1]&&resolve(process.argv[1])===fileURLToPath(import.meta.url)) {
  main().catch(()=>{console.error("actual kernel metrics runner failed; check pinned input and adapter availability");process.exitCode=1;});
}
