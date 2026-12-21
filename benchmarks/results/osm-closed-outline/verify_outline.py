"""Independent raw OSM XML + PROJ oracle and actual isolated native outline."""
import ctypes as C
import ctypes.util
from fractions import Fraction
from pathlib import Path
import hashlib, json, math, subprocess, sys
import xml.etree.ElementTree as ET
d=Path(__file__).resolve().parent
source,cli=map(lambda x:Path(x).resolve(),sys.argv[1:3])
sha=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
assert sha(source)=='de92a3d663553a61c3eca8e5a2473f4b1fffc76ad674e3fe8a1c3d912c4131ba'
assert sha(cli)=='10e0436833a99fc149a04059e7701a2afc6d3e7b1a6d5fe9944a41994fa1ea2a'
root=ET.parse(source).getroot()
node_ids=['1671098288','1671098309','1671098312','1671098293']
w,=[x for x in root.findall('way') if x.get('id')=='154572519']
assert w.get('version')=='2'
assert [r.get('ref') for r in w.findall('nd')]==node_ids+[node_ids[0]]
tags={t.get('k'):t.get('v') for t in w.findall('tag')}
assert tags.get('building')=='service' and not any(k in tags for k in ('height','min_height','building:levels','ele'))
coords={x.get('id'):(x.get('lon'),x.get('lat')) for x in root.findall('node') if x.get('id') in node_ids}
b=root.find('bounds');assert b is not None
assert all(Fraction(b.get('minlon'))<=Fraction(x)<=Fraction(b.get('maxlon')) and Fraction(b.get('minlat'))<=Fraction(y)<=Fraction(b.get('maxlat')) for x,y in coords.values())
lib=C.CDLL(ctypes.util.find_library('proj'))
def bind(name,args,restype):
    f=getattr(lib,name);f.argtypes=args;f.restype=restype;return f
vp=C.c_void_p
create=bind('proj_create_crs_to_crs',[vp,C.c_char_p,C.c_char_p,vp],vp)
norm=bind('proj_normalize_for_visualization',[vp,vp],vp)
destroy=bind('proj_destroy',[vp],vp)
class Coord(C.Structure):
    _fields_=[('x',C.c_double),('y',C.c_double),('z',C.c_double),('t',C.c_double)]
trans=bind('proj_trans',[vp,C.c_int,Coord],Coord)
ctx=bind('proj_context_create',[],vp)()
p=create(ctx,b'EPSG:4326',b'EPSG:32631',None);assert p
n=norm(ctx,p);assert n
def proj(x,y):
    c=trans(n,1,Coord(float(x),float(y),0,0));assert math.isfinite(c.x) and math.isfinite(c.y)
    return [Fraction(c.x),Fraction(c.y)]
origin=proj('5.3962610','43.2613190')
raw=[[x-y for x,y in zip(proj(*coords[id]),origin)] for id in node_ids]
grid=[[round(x*1024) for x in a] for a in raw]
assert grid==[[-77666,-73477],[-72578,-71055],[-73372,-69484],[-78290,-72015]]
destroy(n);destroy(p);bind('proj_context_destroy',[vp],vp)(ctx)
def turns(pts):
    return [(b[0]-a[0])*(c[1]-b[1])-(b[1]-a[1])*(c[0]-b[0]) for a,b,c in zip(pts,pts[1:]+pts[:1],pts[2:]+pts[:2])]
assert all(x>0 for x in turns(raw)) and all(x>0 for x in turns(grid))
residual=max(math.hypot(*(float(x-Fraction(y,1024)) for x,y in zip(a,b))) for a,b in zip(raw,grid));assert residual<.0005
pts=[[Fraction(x,1024),Fraction(y,1024),Fraction(0)] for x,y in grid]
area=sum(a[0]*b[1]-b[0]*a[1] for a,b in zip(pts,pts[1:]+pts[:1]))/2
write=lambda name,obj:(d/name).write_text(json.dumps(obj,indent=2))
write('batch.json',dict(schema='tomo.cli.kernel-batch/1',expected_revision=0,commands=[dict(type='polyline',id='osm-154572519-outline',points=[dict(zip('xyz',map(float,p))) for p in pts],closed=True)]))
o=subprocess.run([str(cli),'kernel','apply','--commands','batch.json','--checkpoint-out','outline.checkpoint.json'],cwd=d,capture_output=True)
(d/'create.stdout').write_bytes(o.stdout);(d/'create.stderr').write_bytes(o.stderr)
assert o.returncode==0,o.stderr
r=json.loads(o.stdout);assert r['body_count']==0 and r['curve_count']==1 and r['revision']==1
cp=json.loads((d/'outline.checkpoint.json').read_bytes());s=cp['snapshots'][cp['current'][0]]
assert cp['revision']==1 and len(cp['current'])==1
assert s['kind']=='nurbs_curve' and s['degree']==1 and s['closed']
assert s['id']=='osm-154572519-outline'
assert s['knots']==[0,0,1,2,3,4,4]
expected=[tuple([*p,Fraction(1)]) for p in pts+[pts[0]]]
assert [tuple(map(Fraction,p)) for p in s['controls']]==expected
raw_checkpoint=(d/'outline.checkpoint.json').read_bytes()
again=subprocess.run([str(cli),'kernel','apply','--commands','batch.json','--checkpoint-out','outline.checkpoint.json'],cwd=d,capture_output=True)
assert again.returncode!=0 and (d/'outline.checkpoint.json').read_bytes()==raw_checkpoint
(d/'no-clobber.stderr').write_bytes(again.stderr)
write('receipt.json',dict(scope='source-tied isolated editable 2D outline only',source=sha(source),native_cli=sha(cli),way='154572519',version=2,node_ids=node_ids,source_coordinates_deg=[coords[id] for id in node_ids],attribution='© OpenStreetMap contributors; ODbL-1.0',projection='EPSG:4326 lon/lat to EPSG:32631 metres',origin_lonlat_deg=[5.396261,43.261319],origin_en_m=list(map(float,origin)),grid_m='1/1024',grid_xy=grid,residual_m=residual,area_m2_fraction=str(area),z0_is_work_plane_not_ground=True,source_height_known=False,actual_native_curves=1,actual_native_bodies=0,exact_controls_and_closure=True,checkpoint_sha256=sha(d/'outline.checkpoint.json')))
