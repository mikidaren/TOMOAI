// Actual opt-in CLI/native scope regression on a previously accepted shared-floor
// fixture. Supply real file paths; no fixture or model is synthesized here.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
const [ai,native,source,out] = process.argv.slice(2);
if (![ai,native,source,out].every(p=>p && path.isAbsolute(p))) throw Error('usage: node scoped-box-local.mjs TOMOAI NATIVE SHARED_FLOOR_CP NEW_OUT');
const sha=p=>crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');
const read=p=>JSON.parse(fs.readFileSync(p,'utf8'));
const graph=c=>c.edits.slice(0,c.cursor).findLast(e=>e.document)?.document;
const run=(bin,args,input)=>{const r=spawnSync(bin,args,{input,encoding:'utf8',maxBuffer:8*1024*1024}); if(r.status!==0)throw Error(r.stderr+' '+r.stdout);return JSON.parse(r.stdout);};
const cp=read(source),g=graph(cp),original=sha(source),nativePin=sha(native);assert.equal(g.groups.length,2);assert.equal(g.definitions.length,1);assert.equal(g.instances.length,4);assert.equal(g.objects.length,3);
const selected=g.groups[1].members[0],group=g.groups[1].id,member=g.definitions[0].members[0];const old=JSON.parse(g.objects.find(o=>o.id===member).geometry.entity.archive);assert.equal(old.vertices.at(-1).position.x,0.1); fs.mkdirSync(out);
const wrong=spawnSync(ai,['revise-scoped-box-local','--checkpoint',source,'--checkpoint-sha256',original,'--selected-root',selected,'--selected-group',g.groups[0].id,'--scope','this_floor_instances'],{input:'',encoding:'utf8'});assert.notEqual(wrong.status,0);assert.match(wrong.stdout,/host-selected registered floor Group/);
for(const [scope,count] of [['this_instance',1],['this_floor_instances',2],['all_shared_definition',4]]){
    const dir=path.join(out,scope),host=['revise-scoped-box-local','--checkpoint',source,'--checkpoint-sha256',original,'--selected-root',selected,'--selected-group',scope==='this_floor_instances'?group:'-','--scope',scope];
    const ctrl=run(ai,host,'');assert.equal(ctrl.affected_instance_count,count);assert.equal(ctrl.execution_authorized,false);assert.equal(ctrl.members[0].size_mm[0],100);
    const result=run(ai,[...host,'--native-cli',native,'--native-sha256',nativePin,'--out',dir,'--allow-isolated-draft'],JSON.stringify({member_index:0,axis:0,new_size_mm:75}));
    assert.equal(result.affected_instance_ids.length,count);assert.equal(result.revision,cp.revision+1);assert.equal(result.project_write_authorized,false);
    const next=path.join(dir,'successor.checkpoint.json'),after=read(next),h=graph(after);assert.equal(sha(next),result.checkpoint_sha256);assert.deepEqual(h.groups,g.groups);assert.equal(h.definitions.length,scope==='all_shared_definition'?1:1+count);
    assert.deepEqual(after.edits.slice(0,cp.edits.length),cp.edits);assert.equal(after.cursor,cp.cursor+1);
    for (const i of h.instances){const prior=g.instances.find(x=>x.id===i.id);assert.deepEqual({...i,definition:prior.definition},prior);const def=h.definitions.find(d=>d.id===i.definition);const b=JSON.parse(h.objects.find(o=>o.id===def.members[0]).geometry.entity.archive);assert.equal(b.vertices.at(-1).position.x,result.affected_instance_ids.includes(i.id)?0.075:0.1);}
    let prev=next;for(const [op,rev,want] of [['undo',after.revision,g],['redo',after.revision+1,h]]){const batch=path.join(dir,`${op}.batch.json`),file=path.join(dir,`${op}.json`);fs.writeFileSync(batch,JSON.stringify({schema:'tomo.cli.kernel-batch/1',expected_revision:rev,commands:[{type:op}]}),{flag:'wx'});run(native,['kernel','apply','--commands',batch,'--checkpoint-in',prev,'--checkpoint-out',file]);assert.deepEqual(graph(read(file)),want);prev=file;}
    console.log(JSON.stringify({scope,affected:count,revision:result.revision,checkpoint_sha256:result.checkpoint_sha256,cold_undo_redo:true}));
}
assert.equal(sha(source),original);
