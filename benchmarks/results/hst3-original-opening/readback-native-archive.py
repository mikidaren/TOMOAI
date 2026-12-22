#!/usr/bin/env python3
"""Independent OCCT construction from native analytic planes and coedge rings.
Not a STEP exchange test; actual STEP refusals are retained separately.
"""
import pathlib,json,math,hashlib,sys
from fractions import Fraction as F
import FreeCAD as App, Part
root=pathlib.Path(sys.argv[1])
results=[]
def body(path):
 c=json.loads(path.read_bytes())
 return next(json.loads(c['snapshots'][i]['archive']) for i in c['current'] if json.loads(c['snapshots'][i]['archive'])['id']=='W0')
for name,path,lo,hi in [('before',root/'initial.checkpoint.json',1200,2700),('after',root/'moved.checkpoint.json',1800,3300)]:
 b=body(path)
 def mm(x):
  n=round(x*1000); assert n/1000==x,(x,n); return n
 vertices={v['id']:tuple(mm(v['position'][k]) for k in 'xyz') for v in b['vertices']}
 es={e['id']:e for e in b['edges']}; cs={c['id']:c for c in b['coedges']}; ls={r['id']:r for r in b['loops']}
 assert len(vertices)==16 and len(es)==24 and len(cs)==48 and len(b['faces'])==10
 assert all(cs[c['twin']]['twin']==i and cs[c['twin']]['edge']==c['edge'] and cs[c['twin']]['orientation']!=c['orientation'] for i,c in cs.items())
 def ends(c):
  e=es[c['edge']]
  return (vertices[e['start']],vertices[e['end']]) if c['orientation']=='forward' else (vertices[e['end']],vertices[e['start']])
 faces=[]
 for f in b['faces']:
  assert f['surface']['kind']=='plane'
  loops=[f['outer_loop'],*f['inner_loops']]; wires=[]
  for id in loops:
   seq=[ends(cs[c]) for c in ls[id]['coedges']]
   assert all(seq[i][1]==seq[(i+1)%len(seq)][0] for i in range(len(seq)))
   points=[App.Vector(*edge[0]) for edge in seq]
   wires.append(Part.makePolygon(points+[points[0]]))
  face=Part.Face(wires);assert face.isValid()
  faces.append(face)
 shell=Part.makeShell(faces);assert shell.isClosed() and shell.isValid()
 solid=Part.makeSolid(shell);assert solid.isClosed() and solid.isValid()
 assert (len(solid.Vertexes),len(solid.Edges),len(solid.Faces))==(16,24,10)
 assert math.isclose(abs(solid.Volume)/1e9,5.31,abs_tol=1e-9) and math.isclose(solid.Area/1e6,58.94,abs_tol=1e-9)
 if solid.Volume<0:solid.reverse()
 probes=0
 for y in [1,100,199]:
  for x in [500,1500,2250,3000,5000]:
   for z in [800,1500,2500]:
    expected=not(lo<x<hi and 900<z<2400)
    assert solid.isInside(App.Vector(x,y,z),1e-6,False)==expected,(name,x,y,z)
    probes+=1
 results.append({'case':name,'status':'independent_native_archive_reconstruction_valid_closed','volume_m3':abs(solid.Volume)/1e9,'area_m2':solid.Area/1e6,'probes':probes,'native_archive_sha256':hashlib.sha256(path.read_bytes()).hexdigest()})
print(json.dumps({'reader':'FreeCAD '+'.'.join(App.Version()[:3]),'scope':'independent planar faces reconstructed from actual kernel archive; not STEP import or actual product viewport', 'results':results},indent=2))
