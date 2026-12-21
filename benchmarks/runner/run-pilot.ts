/** Run only the implemented offline pilot; never send prompts to a model or CAD host. */
import {runPilotCase} from "./pilot.ts";
const cases=["C1","C2","C3","N1","N2","N3","N4","N5","C5"];
const rows=[];
for(const id of cases){
  try {rows.push({...await runPilotCase(id,true),scope:"simulated_1000_boxes",passed:true});}
  catch(e){rows.push({id,scope:"simulated_1000_boxes",passed:false,error:e instanceof Error?e.message:String(e)});}
}
for(const id of ["C1","C2","C3"]){
  try {rows.push({...await runPilotCase(id,false),scope:"simulated_1_box_control",passed:true});}
  catch(e){rows.push({id,scope:"simulated_1_box_control",passed:false,error:e instanceof Error?e.message:String(e)});}
}
const report={
 schema:"tomoai.pilot.simulation/1",
 node:process.version,
 boundary:"Offline local planner + lifecycle + independent simulated box readback. No real CAD, external model, render timing, or B-Rep proof.",
 cases:rows,
 blocked:[{id:"C4",reason:"real host incremental move not admitted in M0 array scope"},{id:"W1",reason:"real wall opening geometry not admitted"},{id:"W2",reason:"real wall opening conflict not admitted"}],
};
console.log(JSON.stringify(report,null,2));
if(rows.some(r=>!r.passed))process.exitCode=1;
