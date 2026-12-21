/** M0 public, host-agnostic protocol. No real object IDs in model intent. */
export const INTENT_SCHEMA = "tomoai.intent/1" as const;
export const PILOT_MAX_NEW = 256;
export type Vec3 = readonly [number, number, number];
export type ArrayIntent = Readonly<{
  schema: typeof INTENT_SCHEMA;
  operation: "array_linear";
  source: "single_selected_body";
  frame: "world";
  step_mm: Vec3;
  total_including_source: number;
}>;
export type ErrorCode = "invalid_intent" | "unsupported" | "limit_exceeded" | "selection_required" | "selection_locked" | "incompatible_host" | "write_not_authorized" | "stale" | "unknown";
export type Result<T> = {ok:true;value:T}|{ok:false;code:ErrorCode;message:string};
export type Capability = Readonly<{protocolMajor:number;hostVersion:string;operations:readonly string[];maxNew:number;preview:boolean;undo:boolean;writeAuthorized:boolean}>;
export type Snapshot = Readonly<{session:string;document:string;revision:number;selectionVersion:number;planeVersion:number;selectionCount:number;selectionEditable:boolean;selectionExact:boolean}>;
export type LocalPlan =
  | {kind:"proposal";intent:ArrayIntent;modelCalls:0}
  | {kind:"clarify";fields:readonly ("direction"|"step"|"count"|"count_basis")[];message:string;modelCalls:0}
  | {kind:"unrecognized";message:string;modelCalls:0}
  | {kind:"refuse";code:ErrorCode;message:string;modelCalls:0};
export type ArraySummary = Readonly<{newCount:number;stepM:Vec3;lastOffsetM:Vec3}>;
/** Count is total including source. This is a local deterministic projection, not CAD. */
export function newCount(intent:ArrayIntent):number {
  return intent.total_including_source - 1;
}
