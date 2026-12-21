/** Bounded stdin JSON -> offline descriptive planning response. */
import {MAX_INPUT_BYTES,parseJsonStrict,runPlanRequest,refuse} from "./plan-request.ts";
import type {Envelope} from "./plan-request.ts";
// Only this Node-specific adapter needs process I/O. Keep the embedded library
// dependency-free and avoid installing Node types for these three operations.
declare const process: {
  argv: string[];
  stdin: AsyncIterable<Uint8Array>;
  stdout: { write(value: string): unknown };
  exitCode?: number;
};

async function readInput():Promise<unknown> {
  if(process.argv.length!==2)throw new Error("stdin only");
  const decoder=new TextDecoder("utf-8",{fatal:true,ignoreBOM:true});
  let bytes=0,source="";
  for await(const chunk of process.stdin){
    if(!(chunk instanceof Uint8Array))throw new Error("unexpected stdin encoding");
    bytes+=chunk.byteLength;
    if(bytes>MAX_INPUT_BYTES)throw new Error("input budget");
    source+=decoder.decode(chunk,{stream:true});
  }
  source+=decoder.decode();
  return parseJsonStrict(source);
}

async function main():Promise<{output:Envelope;exitCode:number}> {
  try {return runPlanRequest(await readInput());}
  catch {
    return {output:refuse("invalid_intent","请输入一条不超过 64 KiB 的严格 UTF-8 JSON 请求，包含 input、capability 和 snapshot，且无重复或未知字段。"),exitCode:2};
  }
}
const result=await main();
process.stdout.write(JSON.stringify(result.output)+"\n");
process.exitCode=result.exitCode;
