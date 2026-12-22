#!/usr/bin/env python3
"""Actual original pilot W1/W2 in two isolated branches of one native checkpoint."""
import argparse,json,hashlib,math,pathlib,subprocess
from fractions import Fraction
p=argparse.ArgumentParser();p.add_argument('--cli',type=pathlib.Path,required=True);p.add_argument('--out',type=pathlib.Path,required=True);a=p.parse_args()
assert a.cli.is_file() and not a.out.exists()
from FreeCAD import Vector, Version
import Part
a.out.mkdir()
def sha(b):return hashlib.sha256(b).hexdigest()
def run(stem,args,ok=True):
 r=subprocess.run([str(a.cli.resolve()),*map(str,args)],capture_output=True)
 (a.out/(stem+'.stdout')).write_bytes(r.stdout);(a.out/(stem+'.stderr')).write_bytes(r.stderr)
 assert (r.returncode==0)==ok,(stem,r.returncode,r.stderr)
 return r
def batch(name,rev,commands):
 f=a.out/(name+'.json');f.write_text(json.dumps({'schema':'tomo.cli.kernel-batch/1','expected_revision':rev,'commands':commands}));return f
def placement(y):return {'origin':{'x':0.,'y':y,'z':0.},'x_axis':{'x':1.,'y':0.,'z':0.},'y_axis':{'x':0.,'y':1.,'z':0.},'normal':{'x':0.,'y':0.,'z':1.}}
seed=[]
for id,y in [('W0',0.),('W1',6.)]:
 seed.extend([{'type':'box','id':id,'placement':placement(y),'width':8.,'depth':.2,'height':3.6},
  {'type':'cut_planar_wall_opening_mm','body':id,'entry_face':'f3','exit_face':'f2','profile_mm':[[900,1200],[2400,1200],[2400,2700],[900,2700]],'new_outer_rim':id+'-window'}])
initial=a.out/'initial.checkpoint.json'
run('seed',['kernel','apply','--commands',batch('seed',0,seed),'--checkpoint-out',initial])
before=initial.read_bytes()
def entities(data):
 c=json.loads(data);return {json.loads(c['snapshots'][i]['archive'])['id']:c['snapshots'][i]['archive'] for i in c['current']}
pre=entities(before);assert set(pre)=={'W0','W1'}
def move(n):
 return {'type':'move_planar_wall_opening_mm','body':'W0','entry_face':'f3','exit_face':'f2','outer_rim':'W0-window','displacement_mm':[0,n]}
moved=a.out/'moved.checkpoint.json';rejected=a.out/'rejected.checkpoint.json'
run('w1',['kernel','apply','--commands',batch('w1',4,[move(600)]),'--checkpoint-in',initial,'--checkpoint-out',moved])
err=run('w2',['kernel','apply','--commands',batch('w2',4,[move(6000)]),'--checkpoint-in',initial,'--checkpoint-out',rejected],False)
assert not rejected.exists() and initial.read_bytes()==before
post=entities(moved.read_bytes());assert set(post)==set(pre) and post['W1']==pre['W1'] and post['W0']!=pre['W0']
orig=json.loads(pre['W0']);after=json.loads(post['W0'])
for kind in ['vertices','edges','coedges','faces','loops','shells']:
 assert [x['id'] for x in orig[kind]]==[x['id'] for x in after[kind]],kind
assert orig['placement']==after['placement']
def check_rim(body,want):
 loops={x['id']:x for x in body['loops']};cs={x['id']:x for x in body['coedges']};es={x['id']:x for x in body['edges']};vs={x['id']:x['position'] for x in body['vertices']}
 ring=loops['W0-window']; ps=[vs[es[cs[c]['edge']]['start']] if cs[c]['orientation']=='forward' else vs[es[cs[c]['edge']]['end']] for c in ring['coedges']]
 assert sorted((v['x'],v['y'],v['z']) for v in ps)==sorted((x,.2,z) for x in want for z in [.9,2.4]),ps
check_rim(orig,[1.2,2.7]);check_rim(after,[1.8,3.3])
undo=a.out/'undo.json';redo=a.out/'redo.json'
run('undo',['kernel','apply','--commands',batch('undo-batch',5,[{'type':'undo'}]),'--checkpoint-in',moved,'--checkpoint-out',undo])
assert entities(undo.read_bytes())==pre
run('redo',['kernel','apply','--commands',batch('redo-batch',6,[{'type':'redo'}]),'--checkpoint-in',undo,'--checkpoint-out',redo])
assert entities(redo.read_bytes())==post
results=[]
for case,cp,lower,upper in [('before',initial,1.2,2.7),('after',moved,1.8,3.3)]:
 for schema in ('ap214','ap242'):
  stem=f'{case}-{schema}';step=a.out/(stem+'.step')
  r=subprocess.run([str(a.cli.resolve()),'kernel','step',str(cp),'--body-id','W0','--schema',schema,'--out',str(step)],capture_output=True)
  (a.out/(stem+'.stdout')).write_bytes(r.stdout);(a.out/(stem+'.stderr')).write_bytes(r.stderr)
  if r.returncode!=0:
    assert not step.exists()
    results.append({'case':case,'schema':schema,'status':'actual_step_refusal','exit':r.returncode});continue
  shape=Part.read(str(step));assert shape.isValid() and len(shape.Solids)==1
  s=shape.Solids[0];assert s.isClosed() and s.isValid()
  assert math.isclose(s.Volume/1e9,5.31,abs_tol=1e-9) and math.isclose(s.Area/1e6,58.94,abs_tol=1e-8)
  probes=0
  for y in [0.001,0.1,0.199]:
   for x in [.5,1.5,2.25,3.0,5.0]:
    for z in [.8,1.5,2.5]:
     active=not(lower<x<upper and .9<z<2.4)
     assert s.isInside(Vector(x*1000,y*1000,z*1000),1e-5,False)==active
     probes+=1
  results.append({'case':case,'schema':schema,'status':'verified_closed_solid','volume_m3':s.Volume/1e9,'area_m2':s.Area/1e6,'probes':probes,'step_sha256':sha(step.read_bytes())})
print(json.dumps({'cli_sha256':sha(a.cli.read_bytes()),'scope':'original dimensional W1/W2 isolated native checkpoint, not live desktop','initial_sha256':sha(before),'w1_rim':{'x_mm':[1800,3300],'z_mm':[900,2400]},'w2_right_boundary_mm':8700,'w2_overrun_mm':700,'w2_native_refused':True,'protected_peer_raw_sha256':sha(pre['W1'].encode()),'cold_undo_redo_raw_identical':True,'reader':'FreeCAD '+'.'.join(Version()[:3]),'step':results},indent=2))
