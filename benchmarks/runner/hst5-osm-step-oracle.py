#!/usr/bin/env python3
"""Source-bound OSM straight-prism STEP regression, no modelling fallback."""
import argparse, hashlib, json, math, os, pathlib, subprocess
from fractions import Fraction
p=argparse.ArgumentParser()
p.add_argument('--cli', type=pathlib.Path, required=True)
p.add_argument('--cli-sha256', required=True)
p.add_argument('--out', type=pathlib.Path, required=True)
a=p.parse_args()
def sha(b): return hashlib.sha256(b).hexdigest()
assert a.cli.is_file() and os.access(a.cli,os.X_OK) and sha(a.cli.read_bytes()) == a.cli_sha256, 'Missing or changed native binary'
assert not a.out.exists(), 'Need fresh output directory'
root=pathlib.Path(__file__).resolve().parents[1]/'results'
cases=[
 ('concave',root/'marseille-osm-prism'/'created.checkpoint.json',root/'marseille-osm-prism'/'create.json',
 '59ebed75f79ae003affc1237c046f7680dc0cab5d9b9f248b88a4197307fbcad','de06f221354c56082cc9b5d8cba20752a987b72e361c9d5ac6aea60660227bc9',
 'marseille-osm-concept-prism',35,56,[((0,0,28),True),((-11,0,28),False),((-11.5,0,28),False),((0,0,-1),False),((0,0,57),False)]),
 ('convex',root/'osm-convex-step-refusal'/'concept.checkpoint.json',root/'osm-convex-step-refusal'/'batch.json',
 'f5b5386d9f929e9064a2820d3daaea338d3c370bf8bcccfa386d55cd3b48ac5b','9ec7fc40dc99627e316d6693b708b8186ce3a448b089ffdbb335900a49e20550',
 'osm-convex-concept',10,3,[((-.5,129,1.5),True),((0,129,1.5),False),((-.5,129,-1),False),((-.5,129,4),False)]),
]
for _, checkpoint, batch, ch, bh, *_ in cases:
    assert sha(checkpoint.read_bytes())==ch and sha(batch.read_bytes())==bh, 'Source identity changed'
import FreeCAD as App
import Part
a.out.mkdir()
def run(args, stem):
    r=subprocess.run([str(a.cli.resolve()),*map(str,args)],capture_output=True,check=False)
    (a.out/(stem+'.stdout')).write_bytes(r.stdout)
    (a.out/(stem+'.stderr')).write_bytes(r.stderr)
    if r.returncode: raise RuntimeError((stem,r.returncode,r.stderr.decode(errors='replace')))
    return json.loads(r.stdout) if r.stdout else None
def inside_ring(x,y,ring):
    x,y=Fraction(x),Fraction(y)
    v=False
    for (x0,y0),(x1,y1) in zip(ring, ring[1:]+ring[:1]):
        if (y0>y)!=(y1>y) and x<x0+(y-y0)*(x1-x0)/(y1-y0): v=not v
    return v
def raw_body(path):
    checkpoint=json.loads(path.read_bytes())
    assert len(checkpoint['current'])==1
    snapshot=checkpoint['snapshots'][checkpoint['current'][0]]
    assert snapshot['kind']=='body'
    return snapshot['archive'].encode('utf-8')
results=[]
for name,checkpoint,batch,ch,bh,body,n,h,probes in cases:
    cmd=json.loads(batch.read_bytes())['commands'][0]
    ring=[tuple(map(Fraction,e['start'])) for e in cmd['profile']['outer']]
    assert len(ring)==n and all(tuple(map(Fraction,e['end']))==ring[(i+1)%n] for i,e in enumerate(cmd['profile']['outer']))
    assert cmd['distance']==h
    area=abs(sum(x0*y1-y0*x1 for (x0,y0),(x1,y1) in zip(ring,ring[1:]+ring[:1])))/2
    vol=area*h
    perimeter=sum(math.hypot(float(a-c),float(b-d)) for (a,b),(c,d) in zip(ring,ring[1:]+ring[:1]))
    surface=2*float(area)+h*perimeter
    assert all((0<q[2]<h and inside_ring(q[0],q[1],ring)) == expected for q,expected in probes)
    expected_pts=[(float(x),float(y),float(z)) for z in (0,h) for x,y in ring]
    expected_edges={tuple(sorted((i,(i+1)%n))) for i in range(n)} | {tuple(sorted((n+i,n+(i+1)%n))) for i in range(n)} | {(i,i+n) for i in range(n)}
    def map_vertex(v):
        xyz=(v.Point.x/1000,v.Point.y/1000,v.Point.z/1000)
        found=[i for i,q in enumerate(expected_pts) if all(abs(x-y)<1e-7 for x,y in zip(xyz,q))]
        assert len(found)==1,(name,xyz,found)
        return found[0]
    for schema,marker in [('ap214','AUTOMOTIVE_DESIGN'),('ap242','AP242_MANAGED_MODEL_BASED')]:
        stem=name+'-'+schema
        step=a.out/(stem+'.step')
        run(['kernel','step',checkpoint,'--body-id',body,'--schema',schema,'--out',step],stem)
        actual=step.read_bytes()
        assert marker.encode() in actual.split(b'DATA;',1)[0],stem
        shape=Part.read(str(step))
        assert shape.isValid() and len(shape.Solids)==1,stem
        solid=shape.Solids[0]
        assert solid.isClosed() and solid.isValid() and len(solid.Shells)==1,stem
        assert (len(solid.Vertexes),len(solid.Edges),len(solid.Faces))==(2*n,3*n,n+2),stem
        assert {map_vertex(v) for v in solid.Vertexes}==set(range(2*n)),stem
        assert all(len(e.Vertexes)==2 and isinstance(e.Curve,Part.Line) for e in solid.Edges)
        assert {tuple(sorted(map_vertex(v) for v in e.Vertexes)) for e in solid.Edges}==expected_edges,stem
        assert all(type(f.Surface).__name__=='Plane' for f in solid.Faces),stem
        assert math.isclose(solid.Volume/1e9,float(vol),rel_tol=1e-9,abs_tol=1e-7),stem
        assert math.isclose(solid.Area/1e6,surface,rel_tol=1e-9,abs_tol=1e-7),stem
        assert all(solid.isInside(App.Vector(*(x*1000 for x in q)),1e-5,False)==expected for q,expected in probes),stem
        cold_batch=a.out/(stem+'-cold.json')
        cold_batch.write_text(json.dumps({'schema':'tomo.cli.kernel-batch/1','expected_revision':0,'commands':[{'type':'import_step','text':actual.decode('utf-8')}]}))
        cold=a.out/(stem+'-cold.checkpoint.json')
        run(['kernel','apply','--commands',cold_batch,'--checkpoint-out',cold],stem+'-cold')
        assert raw_body(cold)==raw_body(checkpoint),stem+' cold raw canonical body'
        reexport=a.out/(stem+'-cold.step')
        run(['kernel','step',cold,'--schema',schema,'--out',reexport],stem+'-reexport')
        assert reexport.read_bytes()==actual,stem+' cold bytes'
        assert sha(checkpoint.read_bytes())==ch
        results.append({'case':name,'schema':schema,'checkpoint_sha256':ch,'step_sha256':sha(actual),'area_m2':solid.Area/1e6,'volume_m3':solid.Volume/1e9,'exact_analytical_volume_m3':str(vol),'vertices':2*n,'edges':3*n,'faces':n+2,'probes':len(probes),'cold_reexport_bytes_identical':True})
print(json.dumps({'cli_sha256':a.cli_sha256,'reader':'FreeCAD '+'.'.join(App.Version()[:3]),'scope':'conceptual source-bound local prisms, not surveyed building','results':results},indent=2))
