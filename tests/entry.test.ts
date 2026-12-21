import test from "node:test";
import assert from "node:assert/strict";
import { INTENT_SCHEMA, newCount } from "../src/index.ts";
import type { ArrayIntent } from "../src/index.ts";
test("local shared entry computes number of fresh pillars including source", () => {
  const intent:ArrayIntent={schema:INTENT_SCHEMA,operation:"array_linear",source:"single_selected_body",frame:"world",step_mm:[8000,0,0],total_including_source:8};
  assert.equal(newCount(intent),7);
  assert.equal(newCount({...intent,total_including_source:5}),4);
});

import {planLocal,checkIntentAgainstContext,describeArray} from "../src/index.ts";
import type {Capability,Snapshot} from "../src/index.ts";
test("public entry takes real user intent to a local preview summary without CAD/model calls",()=>{
  const cap:Capability={protocolMajor:1,hostVersion:"simulated-pilot",operations:["array_linear"],maxNew:256,preview:true,undo:true,writeAuthorized:true};
  const snapshot:Snapshot={session:"fixture",document:"fixture",revision:0,selectionVersion:1,planeVersion:1,selectionCount:1,selectionEditable:true,selectionExact:true};
  const plan=planLocal("将选中的柱沿世界 +X 方向等距排列，中心距 8 米，含原柱共 8 根。",cap,snapshot);
  assert.equal(plan.kind,"proposal"); if(plan.kind!=="proposal")assert.fail("expected proposal");
  const summary=checkIntentAgainstContext(plan.intent,cap,snapshot); assert.equal(summary.ok,true);
  if(!summary.ok)assert.fail("expected summary");
  const preview=describeArray(plan.intent,summary.value);
  assert.equal(preview.newCount,7);
  assert.deepEqual(preview.lastOffsetM,[56,0,0]);
  assert.equal(plan.modelCalls,0);
});
