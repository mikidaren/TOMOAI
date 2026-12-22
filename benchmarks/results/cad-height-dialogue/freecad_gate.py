from pathlib import Path
import json,sys,itertools,hashlib
sys.path.insert(0,'/usr/lib/freecad-python3/lib')
import FreeCAD,Part
d=Path(__file__).resolve().parent/'evidence'
r=json.loads((d/'native.json').read_bytes())
results=[]
for case in r['cases']:
 if case['actual_native_calls']==0: continue
 h=case['height_mm']/1000
 p=d/case['case']
 for step in case['steps']:
  f=p/step['filename']
  assert hashlib.sha256(f.read_bytes()).hexdigest()==step['sha256']
  b=Part.read(str(f))
  assert len(b.Solids)==1
  s=b.Solids[0]
  assert s.isValid() and s.isClosed() and len(s.Shells)==1 and (len(s.Vertexes),len(s.Edges),len(s.Faces))==(8,12,6)
  assert abs(s.Volume/1e9-case['volume'])<1e-9 and abs(s.Area/1e6-case['area'])<1e-9
  assert all(abs(a-b)<1e-9 for a,b in zip([s.CenterOfMass.x/1000,s.CenterOfMass.y/1000,s.CenterOfMass.z/1000],[5,4,h/2]))
  for pos in itertools.product(*[[-1,.125,m/2,m-.125,m+1] for m in (10,8,h)]):
   expected=all(0<v<m for v,m in zip(pos,(10,8,h)))
   assert s.isInside(FreeCAD.Vector(*(1000*x for x in pos)),1e-6,False)==expected
  results.append(dict(case=case['case'],schema=step['schema'],sha256=step['sha256'],closed=True,volume=s.Volume/1e9,area=s.Area/1e6,probes=125))
(d/'freecad.json').write_text(json.dumps(dict(tool=FreeCAD.Version(),total_probes=sum(r['probes'] for r in results),results=results),indent=2))
