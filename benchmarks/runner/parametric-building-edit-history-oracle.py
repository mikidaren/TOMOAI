#!/usr/bin/env python3
"""Independent native parameter successor + undo/redo oracle for two verified concept drafts.
The selected source is never overwritten; no model/provider or live project.
"""
import argparse, hashlib, json, pathlib, subprocess, os

def need(v,s):
    if not v: raise RuntimeError(s)
def sha(b): return hashlib.sha256(b).hexdigest()
def put(p,v):
    with p.open('x',encoding='utf-8') as f: json.dump(v,f,separators=(',',':'))
def unique(rows,key):
    d={}
    for row in rows:
        k=key(row);need(k not in d,'duplicate graph identity');d[k]=row
    return d

def checkpoint(raw):
    c=json.loads(raw);need(c['schema']=='tomo.session-history/4' and not c['current'],'expected closed definition document checkpoint')
    need(0<=c['cursor']<=len(c['edits']),'history cursor')
    g=next(e['document'] for e in reversed(c['edits'][:c['cursor']]) if e.get('document',{}).get('schema')=='tomo.document-graph/1')
    need(g['unit_system']==4 and g['metres_per_unit']==1 and not g['source_omissions'],'not complete metric concept graph')
    return c,g

def draft(path,pin):
    r=json.loads((path/'result.json').read_bytes())
    raw_recipe=(path/'recipe.json').read_bytes();raw_plan=(path/'building-plan.json').read_bytes();recipe=json.loads(raw_recipe);plan=json.loads(raw_plan)
    cpath=path/'native/document/master.checkpoint.json';raw_cp=cpath.read_bytes();c,g=checkpoint(raw_cp)
    need(r['state']=='isolated_native_document_verified' and r['native_cli_sha256']==pin and r['recipe_sha256']==sha(raw_recipe) and r['building_plan_sha256']==sha(raw_plan),'draft provenance mismatch')
    need(r['native_result']['native_document']['native_checkpoint_sha256']==sha(raw_cp) and r['native_result']['native_document']['native_graph_verified'] and not r['project_write_authorized'],'native readback unbound')
    need(plan['recipe']==recipe and plan['execution_authorized'] is False and recipe['basis']=='explicit_concept_assumption','not compiler-bound assumption recipe')
    return recipe,plan,cpath,raw_cp,c,g

def archive(o):
    e=o['geometry']['entity'];need(o['geometry']['kind']=='definition_entity' and e['kind']=='body','not embedded body')
    b=json.loads(e['archive']);need(b['schema']=='tomo.brep/2','not native BRep/2');return e,b

def incidence(b):
    fields={'shells':('id','kind','faces'),'faces':('id','orientation','outer_loop','inner_loops'),'loops':('id','coedges'),'coedges':('id','edge','twin','orientation'),'edges':('id','start','end'),'vertices':('id',)}
    return (b['id'], {k:[{n:r[n] for n in fs} for r in b[k]] for k,fs in fields.items()})

def draw_scope(plan):
    layout=plan['component_layout_plan'];world=unique(layout['world_components'],lambda w:(w['instance'],w['definition_body']));roles=unique(layout['assembly_plan']['components'],lambda w:w['id']);return world,roles

def build(a,b):
    ar,ap,_,_,ac,ag=a;br,bp,_,_,bc,bg=b
    need(ar['wall_thickness_mm']!=br['wall_thickness_mm'] and {k:v for k,v in ar.items() if k!='wall_thickness_mm'}=={k:v for k,v in br.items() if k!='wall_thickness_mm'},'not one explicit parameter change')
    need(ap['component_layout_plan']['document_manifest_template']==bp['component_layout_plan']['document_manifest_template'],'logical hierarchy changed')
    need({k:v for k,v in ag.items() if k!='objects'}=={k:v for k,v in bg.items() if k!='objects'},'unselected document metadata changed')
    aw,roles=draw_scope(ap);bw,roles_b=draw_scope(bp);need(set(aw)==set(bw) and set(roles)==set(roles_b),'logical body/occurrence identity changed')
    changes={k[1] for k in aw if aw[k]['bounds_mm']!=bw[k]['bounds_mm']};need(changes and all(roles[k]['role']=='wall' for k in changes),'nonwall parameter effect')
    old=unique(ag['objects'],lambda o:o['id']);new=unique(bg['objects'],lambda o:o['id']);need(set(old)==set(new),'native object identity changed')
    layers=unique(ag['layers'],lambda l:l['id']);defs=unique(ag['definitions'],lambda d:d['id'])
    def visible(layer):
        seen=set()
        while layer is not None:
            need(layer not in seen,'layer cycle');seen.add(layer);row=layers[layer];need(row['visible'] and not row['locked'],'hidden/locked affected layer');layer=row['parent']
    cmds=[];affected=set();actual_changes=set()
    for oid,o in sorted(old.items()):
        n=new[oid];need({k:v for k,v in o.items() if k!='geometry'}=={k:v for k,v in n.items() if k!='geometry'},'object authority/material changed')
        e,x=archive(o);f,y=archive(n);need(incidence(x)==incidence(y),'body topology/identity changed')
        if e==f:continue
        need(x['id'] in changes and o['owner']['kind']=='definition' and o['mode']=='definition_member','changed outside declared wall scope');actual_changes.add(x['id']);definition=o['owner']['id'];need(oid in defs[definition]['members'],'foreign leaf');visible(o['layer']);affected.add(definition)
        cmds.append({'type':'document_edit','edit':{'kind':'block','edit':{'operation':'edit_geometry','definition':definition,'object':oid,'replacement':f}}})
    need(actual_changes==changes and 1<=len(cmds)<=256,'incomplete or oversized change set')
    for definition in affected:
        instances=[i for i in ag['instances'] if i['definition']==definition];need(instances,'no affected occurrences')
        for i in instances:
            need(i['owner']['kind']=='model' and i['mode']=='normal' and i['material_source']!='parent' and i['native_transform']==i['metre_transform'],'unsupported affected instance');visible(i['layer'])
            m=i['metre_transform'];need(all(m[r][c]==int(r==c) for r in range(4) for c in range(4) if c!=3 or r==3),'not direct translation')
    return cmds,len(old)-len(actual_changes),len(affected)

def invoke(cli,pin,out,commands,revision,source,target,tag,fail=False):
    need(sha(cli.read_bytes())==pin,'native binary pin changed')
    batch=out/(tag+'.batch.json');put(batch,{'schema':'tomo.cli.kernel-batch/1','expected_revision':revision,'commands':commands})
    args=[str(cli),'kernel','apply','--commands',str(batch),'--checkpoint-in',str(source),'--checkpoint-out',str(target)]
    # Exact local executable; no model credentials inherited.
    env={k:os.environ[k] for k in ('SystemRoot','WINDIR','TEMP','TMP','TMPDIR','HOME','LANG') if k in os.environ}
    p=subprocess.run(args,capture_output=True,timeout=120,check=False,env=env,cwd=out)
    (out/(tag+'.stdout')).write_bytes(p.stdout);(out/(tag+'.stderr')).write_bytes(p.stderr)
    if fail:
        need(p.returncode!=0 and not target.exists(),'late failing command published new checkpoint')
        need(f'kernel command {len(commands)} failed'.encode() in p.stderr+p.stdout,'failure was not the intended late native command')
        return None
    need(p.returncode==0 and target.exists(),f'native operation refused: {tag}: {p.stderr[:1000]!r}')
    v=json.loads(p.stdout);need(v['ok'] is True and v['base_revision']==revision and v['revision']==revision+len(commands) and v['command_count']==len(commands),'native changed revision/operation count')
    return v

def main():
    p=argparse.ArgumentParser();p.add_argument('--native-cli',type=pathlib.Path,required=True);p.add_argument('--native-sha256',required=True);p.add_argument('--from-draft',type=pathlib.Path,required=True);p.add_argument('--to-draft',type=pathlib.Path,required=True);p.add_argument('--out',type=pathlib.Path,required=True);x=p.parse_args();cli=x.native_cli.resolve(strict=True);pin=x.native_sha256
    need(sha(cli.read_bytes())==pin,'native binary pin');a=draft(x.from_draft.resolve(strict=True),pin);b=draft(x.to_draft.resolve(strict=True),pin);cmds,unchanged,affected=build(a,b);out=x.out.absolute();out.mkdir(parents=False,exist_ok=False)
    old_path,old_raw,old_cp,old_graph=a[2:];new_graph=b[-1];rev=old_cp['revision'];n=len(cmds)
    successor=out/'successor.checkpoint.json';r=invoke(cli,pin,out,cmds,rev,old_path,successor,'edit');c,g=checkpoint(successor.read_bytes());need(c['revision']==rev+n and g==new_graph,'same-history successor graph mismatch');need(c['cursor']==old_cp['cursor']+n and c['edits'][:old_cp['cursor']]==old_cp['edits'][:old_cp['cursor']],'old committed edit history changed')
    undo=out/'undo.checkpoint.json';invoke(cli,pin,out,[{'type':'undo'}]*n,rev+n,successor,undo,'undo');u,ug=checkpoint(undo.read_bytes());need(ug==old_graph and u['cursor']==old_cp['cursor'],'undo did not restore original graph/history')
    redo=out/'redo.checkpoint.json';invoke(cli,pin,out,[{'type':'redo'}]*n,rev+2*n,undo,redo,'redo');d,dg=checkpoint(redo.read_bytes());need(dg==new_graph and d['cursor']==c['cursor'],'redo did not restore successor graph/history')
    # Validly encoded final native edit points at a real object belonging to another definition.
    bad=json.loads(json.dumps(cmds));last=bad[-1]['edit']['edit'];foreign=next(o for o in old_graph['objects'] if o['owner'].get('id')!=last['definition']);last['object']=foreign['id'];failure=out/'must-not-exist.checkpoint.json';invoke(cli,pin,out,bad,rev,old_path,failure,'late-fail',True)
    need(old_path.read_bytes()==old_raw and b[2].read_bytes()==b[3] and sha(cli.read_bytes())==pin,'immutable source changed')
    report={'scope':'isolated same-history multi-edit parameter successor; no live project, structural or exact-world non-overlap claim','native_cli_sha256':pin,'source_checkpoint_sha256':sha(old_raw),'target_graph_reference_checkpoint_sha256':sha(b[3]),'successor_sha256':sha(successor.read_bytes()),'base_revision':rev,'successor_revision':c['revision'],'undo_revision':u['revision'],'redo_revision':d['revision'],'native_edit_count':n,'undo_count':n,'redo_count':n,'unchanged_definition_leaf_bytes_count':unchanged,'affected_definitions':affected,'stable_document_graph_ids':True,'late_failure_no_new_checkpoint':True,'source_unchanged':True,'single_undo':False,'result':r}
    put(out/'receipt.json',report);print(json.dumps(report,indent=2))
if __name__=='__main__':main()
