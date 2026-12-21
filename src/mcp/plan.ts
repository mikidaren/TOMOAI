// A bounded read-only MCP stdio carrier for the TOMOAI planner.
// Pinned handshake protocol (2025-11-25 and compatible older handshake
// clients). No live host, confirmation, execution, or remote model.
import { MAX_INPUT_BYTES, PLAN_REQUEST_SCHEMA, parseJsonStrict, runPlanRequest } from "../cli/plan-request.ts";

declare const process:{
  argv:string[];
  stdin:AsyncIterable<Uint8Array>;
  stdout:{write(value:string):unknown};
  exitCode?:number;
};

type Data=Record<string,unknown>;
type Id=string|number|null;
const MAX_FRAMES=256;
const TOOL="tomoai_plan";
const SUPPORTED=["2024-11-05","2025-03-26","2025-06-18","2025-11-25"];
const DEFAULT_PROTOCOL="2025-11-25";
const tool={
  name:TOOL,
  description:"Offline TOMOAI intent proposal and descriptive preview using caller-declared capability and snapshot. Does not connect to CAD, bind objects, execute, commit, or contact a model.",
  inputSchema:PLAN_REQUEST_SCHEMA,
  annotations:{readOnlyHint:true,destructiveHint:false,idempotentHint:true,openWorldHint:false},
};
function row(x:unknown):x is Data{return typeof x==="object"&&x!==null&&!Array.isArray(x);}
function allowed(x:unknown,required:readonly string[],optional:readonly string[]=[]):x is Data{
  return row(x)&&required.every(k=>Object.hasOwn(x,k))&&Object.keys(x).every(k=>required.includes(k)||optional.includes(k));
}
function validId(x:unknown):x is Exclude<Id,null>{
  return (typeof x==="string"&&x.length<=128)||(typeof x==="number"&&Number.isSafeInteger(x));
}
function send(id:Id,result:unknown){process.stdout.write(JSON.stringify({jsonrpc:"2.0",id,result})+"\n");}
function error(id:Id,code:number,message:string){process.stdout.write(JSON.stringify({jsonrpc:"2.0",id,error:{code,message}})+"\n");}
let state:"new"|"negotiated"|"ready"="new";

function dispatch(raw:unknown):void{
  const id=row(raw)&&validId(raw.id)?raw.id:null;
  if(!allowed(raw,["jsonrpc","method"],["id","params"])||
      raw.jsonrpc!=="2.0"||typeof raw.method!=="string"||
      (Object.hasOwn(raw,"id")&&!validId(raw.id))){
    error(id,-32600,"Invalid Request");return;
  }
  const method=raw.method,params=raw.params;
  if(id===null){
    // No side effects and no responses to notifications.
    if(method==="notifications/initialized"&&state==="negotiated"&&
       (params===undefined||allowed(params,[],["_meta"])))state="ready";
    return;
  }
  if(method==="ping"){
    if(params!==undefined&&!allowed(params,[],["_meta"])){error(id,-32602,"Invalid params");return;}
    send(id,{});return;
  }
  if(method==="initialize"){
    if(state!=="new"){error(id,-32600,"Already initialized");return;}
    if(!allowed(params,["protocolVersion","capabilities","clientInfo"],["_meta"])||
       typeof params.protocolVersion!=="string"||!row(params.capabilities)||
       !row(params.clientInfo)||typeof params.clientInfo.name!=="string"||
       typeof params.clientInfo.version!=="string"){
      error(id,-32602,"Invalid initialize params");return;
    }
    const version=SUPPORTED.includes(params.protocolVersion)?params.protocolVersion:DEFAULT_PROTOCOL;
    state="negotiated";
    send(id,{protocolVersion:version,capabilities:{tools:{listChanged:false}},serverInfo:{name:"tomoai-offline-plan",version:"0.1.0"}});
    return;
  }
  if(state!=="ready"){error(id,-32002,"Initialize first");return;}
  if(method==="tools/list"){
    if(params!==undefined&&!allowed(params,[],["_meta"])){
      error(id,-32602,"Invalid tool list params");return;
    }
    send(id,{tools:[tool]});return;
  }
  if(method==="tools/call"){
    if(!allowed(params,["name","arguments"],["_meta"])||params.name!==TOOL||!row(params.arguments)){
      error(id,-32602,"Unknown tool or invalid arguments");return;
    }
    const result=runPlanRequest(params.arguments);
    if(result.exitCode===2){error(id,-32602,"Invalid strict planning request");return;}
    if(result.exitCode===1){error(id,-32603,"Local planner failed");return;}
    // A valid plan.refuse or clarify is a successful planner result, not an
    // RPC error or a CAD execution receipt. Text is compatible with the
    // entire pinned handshake version family.
    send(id,{content:[{type:"text",text:JSON.stringify(result.output)}],isError:false});
    return;
  }
  error(id,-32601,"Method not found");
}

async function main(){
  if(process.argv.length!==2){error(null,-32600,"stdin only");process.exitCode=2;return;}
  // Byte-bounded per-line framing, including fragmented multi-byte UTF-8.
  // Never accumulate an unbounded readline string or raw request history.
  const buffer=new Uint8Array(MAX_INPUT_BYTES);let n=0,frames=0;
  const decoder=new TextDecoder("utf-8",{fatal:true,ignoreBOM:true});
  const frame=()=>{
    if(++frames>MAX_FRAMES){error(null,-32600,"Frame budget exceeded");return false;}
    if(n===0){error(null,-32700,"Parse error");return true;}
    let value:unknown;
    try {value=parseJsonStrict(decoder.decode(buffer.subarray(0,n)));}
    catch{error(null,-32700,"Parse error");return true;}
    try{dispatch(value);}catch{error(null,-32603,"Internal error");}
    return true;
  };
  try{
    for await(const chunk of process.stdin){
      if(!(chunk instanceof Uint8Array))throw new Error("stdin encoding");
      for(const byte of chunk){
        if(byte===10){
          if(!frame()){process.exitCode=2;return;}
          n=0;
        }else if(n<buffer.length){buffer[n++]=byte;}
        else{error(null,-32600,"Frame too large");process.exitCode=2;return;}
      }
    }
    // MCP stdio messages are newline-delimited. No partial request is run.
    if(n){error(null,-32700,"Unterminated frame");process.exitCode=2;}
  }catch{error(null,-32603,"Input failure");process.exitCode=1;}
}
await main();
