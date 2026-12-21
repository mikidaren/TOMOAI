import sys,json,pathlib,itertools,hashlib,math
sys.path.insert(0,'/usr/lib/freecad-python3/lib')
import FreeCAD, Part
d=pathlib.Path(__file__).resolve().parent
expect=json.loads((d/'expected.json').read_text())
lo,hi=expect['expected_bounds_m']
# FreeCAD reads STEP coordinates in mm. Check shape topology, then convert.
xyz=lambda p:[p.x/1000,p.y/1000,p.z/1000]
tol=1e-9
def close(a,b): return abs(a-b)<=tol
rows=[]
for s in ('ap214','ap242'):
 path=d/(s+'.step')
 sh=Part.read(str(path)); assert len(sh.Solids)==1
 q=sh.Solids[0]; b=q.BoundBox
 vals=dict(schema=s,sha256=hashlib.sha256(path.read_bytes()).hexdigest(),valid=q.isValid(),closed=q.isClosed(),shells=len(q.Shells),v=q.Volume/1e9,a=q.Area/1e6,centroid=xyz(q.CenterOfMass),lo=[b.XMin/1000,b.YMin/1000,b.ZMin/1000],hi=[b.XMax/1000,b.YMax/1000,b.ZMax/1000],vertices=len(q.Vertexes),edges=len(q.Edges),faces=len(q.Faces))
 assert vals['valid'] and vals['closed'] and vals['shells']==1
 assert (vals['vertices'],vals['edges'],vals['faces'])==(8,12,6)
 assert close(vals['v'],expect['expected_volume_m3']) and close(vals['a'],expect['expected_area_m2'])
 for name,expected in [('centroid',expect['expected_centroid_m']),('lo',lo),('hi',hi)]:
  assert all(close(a,b) for a,b in zip(vals[name],expected)),(name,vals[name],expected)
 # Strict interior and exterior only, not an ambiguous point on a boundary.
 coords=[(a-1,a+.125,(a+b)/2,b-.125,b+1) for a,b in zip(lo,hi)]
 mismatches=[];inside=outside=0
 for p in itertools.product(*coords):
  expected=all(a<x<b for a,x,b in zip(lo,p,hi))
  inside+=int(expected); outside+=int(not expected)
  actual=q.isInside(FreeCAD.Vector(*(x*1000 for x in p)),1e-6,False)
  if actual!=expected:mismatches.append([p,expected,actual])
 vals.update(material_probes=inside+outside,inside_probes=inside,outside_probes=outside,mismatch_count=len(mismatches),mismatches=mismatches)
 assert not mismatches,vals
 rows.append(vals)
result=dict(tool=FreeCAD.Version(),unit='STEP geometry imported mm; converted to SI',scope='real isolated native STEP outputs; not whole CAD/architectural BIM',passed=True,rows=rows)
(d/'freecad.json').write_text(json.dumps(result,indent=2))
print(json.dumps(result))
