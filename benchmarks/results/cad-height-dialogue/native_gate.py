"""Isolated fixture harness. Native receives only an actual typed Rust plan."""
from pathlib import Path
import hashlib,json,subprocess,sys
d=Path(__file__).resolve().parent
consumer,cli=[Path(arg).resolve() for arg in sys.argv[1:3]]
repo=d.parent.parent/'wish/public-cad-followup'
hashes=[(cli,'10e0436833a99fc149a04059e7701a2afc6d3e7b1a6d5fe9944a41994fa1ea2a'),(repo/'house-plan.dxf','ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815'),(repo/'strict-inspect.json','94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239')]
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def lock():
 for f,h in hashes: assert sha(f)==h
lock()
rundir=d/'evidence'
rundir.mkdir(exist_ok=False)
def run(dir,label,executable,args):
 p=subprocess.run([executable,*args],cwd=dir,capture_output=True)
 (dir/(label+'.stdout')).write_bytes(p.stdout); (dir/(label+'.stderr')).write_bytes(p.stderr)
 assert p.returncode==0,(p.returncode,p.stderr,p.stdout)
 return json.loads(p.stdout)
cases=[]
for mode in ('outline','refuse','stale','3m','2.5m'):
 p=rundir/mode;p.mkdir()
 bound=run(p,'typed',consumer,[mode])
 if mode in ('outline','refuse','stale'):
  assert bound['native_plan'] is None
  assert not bound['execution_performed']
  assert sorted(x.name for x in p.iterdir())==['typed.stderr','typed.stdout']
  cases.append(dict(case=mode,actual_native_calls=0,outcome=bound))
  continue
 h=3 if mode=='3m' else 2.5
 plan=bound['native_plan']
 assert plan is not None and not bound['execution_performed']
 assert bound['height_mm']==h*1000
 assert plan['batch']['expected_revision']==0
 cmd,=plan['batch']['commands']
 assert cmd['type']=='box' and cmd['width']==10 and cmd['depth']==8 and cmd['height']==h
 (p/'batch.json').write_text(json.dumps(plan['batch'],ensure_ascii=False))
 body=plan['body_id']
 create=run(p,'create',cli,['kernel','apply','--commands','batch.json','--checkpoint-out','concept.checkpoint.json'])
 assert create['body_count']==1 and create['curve_count']==0 and create['revision']==1
 takeoff=run(p,'takeoff',cli,['takeoff','concept.checkpoint.json','--entity-id',body,'--require-complete'])
 row,=takeoff['rows']
 assert takeoff['complete'] and row['volume_m3']==80*h and row['surface_area_m2']['value']==160+36*h and row['centroid_m']==[5,4,h/2]
 steps=[]
 for schema in ('ap214','ap242'):
  args=plan[schema]
  fname=f'concept-{schema}.step'
  assert args==['kernel','step','concept.checkpoint.json','--body-id',body,'--schema',schema,'--out',fname]
  run(p,schema,cli,args)
  assert (p/fname).exists()
  steps.append(dict(schema=schema,filename=fname,sha256=sha(p/fname)))
 cases.append(dict(case=mode,height_mm=int(1000*h),actual_native_calls=4,volume=80*h,area=160+36*h,checkpoint_sha256=sha(p/'concept.checkpoint.json'),steps=steps))
lock()
(rundir/'native.json').write_text(json.dumps(dict(scope='actual isolated native fixture from typed output, not UI or consent',cases=cases,tool_sha256=sha(cli),consumer_sha256=sha(consumer)),ensure_ascii=False,indent=2))
