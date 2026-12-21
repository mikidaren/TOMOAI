from pathlib import Path
from fractions import Fraction as F
import json, math, hashlib, xml.etree.ElementTree as ET, subprocess, sys
import pyproj
d=Path(__file__).resolve().parent
rawpath,subpath,cli=[Path(a).resolve() for a in sys.argv[1:4]]
def sha(x):return hashlib.sha256(x.read_bytes()).hexdigest()
paths=dict(zip(['original_public_api_snapshot','derived_subset','pinned_tomo3d_cli'],[rawpath,subpath,cli]))
inputs={label:sha(path) for label,path in paths.items()}
assert tuple(inputs.values())==('283afdb8d281c5010fb3573187349de9ce24d370f056ace9756a5e0ecf7fc847','de92a3d663553a61c3eca8e5a2473f4b1fffc76ad674e3fe8a1c3d912c4131ba','10e0436833a99fc149a04059e7701a2afc6d3e7b1a6d5fe9944a41994fa1ea2a')
raw=ET.parse(rawpath).getroot()
sub=ET.parse(subpath).getroot()
def identify(doc):
 w,=[x for x in doc.findall('way') if x.get('id')=='154572329']
 r=[x.get('ref') for x in w.findall('nd')]
 coords={x.get('id'):(x.get('lon'),x.get('lat')) for x in doc.findall('node') if x.get('id') in r}
 return w,r,coords
w,refs,n=identify(raw); s,srefs,sn=identify(sub)
assert refs==srefs and n==sn and w.get('version')==s.get('version')
tags={x.get('k'):x.get('v') for x in w.findall('tag')}
assert not {'height','building:levels','min_height'}.intersection(tags)
assert refs[0]==refs[-1] and len(refs)==11 and len(set(refs[:-1]))==10
t=pyproj.Transformer.from_crs(4326,32631,always_xy=True)
assert all(x.unit_name=='metre' and x.unit_conversion_factor==1 for x in t.target_crs.axis_info)
ln,lt=5.396261,43.261319
o=tuple(map(F,t.transform(ln,lt)))
P=[tuple(q-r for q,r in zip(map(F,t.transform(*map(float,n[j]))),o)) for j in refs[:-1]]
G=[tuple(F(round(x*1024),1024) for x in p) for p in P]
def pairs(a):return list(zip(a,a[1:]+a[:1]))
def cross(a,b,c):return (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])
def proof(A):
 assert len(A)==len(set(A))==10
 vv=[cross(a,b,c) for i,(a,b) in enumerate(pairs(A)) for j,c in enumerate(A) if j not in [i,(i+1)%len(A)]]
 assert len(vv)==80 and min(vv)>0
 return dict(strict_halfplane_tests=len(vv),minimum_cross_m2=str(min(vv)),area_fraction_m2=str(sum(a[0]*b[1]-b[0]*a[1] for a,b in pairs(A))/2))
p=proof(P);g=proof(G)
err=max(math.hypot(*(float(x-y) for x,y in zip(p,q))) for p,q in zip(P,G))
assert err < .001
height=3 # Explicit test assumption, not OSM measurement or user approval.
xy=lambda a:list(map(float,a))
xyz=lambda x,y,z:dict(x=x,y=y,z=z)
cmd=dict(type='extrude_profile_options',id='osm-convex-concept',profile=dict(frame=dict(origin=xyz(0,0,0),x_axis=xyz(1,0,0),y_axis=xyz(0,1,0),normal=xyz(0,0,1)),outer=[dict(kind='line',start=xy(a),end=xy(b)) for a,b in pairs(G)],holes=[]),direction=xyz(0,0,1),distance=height,both_sides=False)
(d/'batch.json').write_text(json.dumps(dict(schema='tomo.cli.kernel-batch/1',expected_revision=0,commands=[cmd])))
A=F(g['area_fraction_m2']); area=2*float(A)+height*sum(math.hypot(*(float(a-b) for a,b in zip(x,y))) for x,y in pairs(G))
rec=dict(source_way=w.get('id'),source_way_version=w.get('version'),source_attribution='© OpenStreetMap contributors; ODbL-1.0',source_sha256=inputs,crs='EPSG:4326 lon,lat to EPSG:32631 metre',origin_lonlat_deg=[ln,lt],origin_en_m=list(map(float,o)),pyproj=pyproj.__version__,proj=pyproj.proj_version_str,projected=p,lattice=g,lattice_spacing_m='1/1024',max_projection_to_lattice_error_m=err,height_m=height,height_status='explicit test assumption; no source height, ground, or approval',analytic_volume_m3=str(A*height),analytic_area_m2=area,source_rings=[dict(node_id=j,lonlat_deg=n[j],local_projected_m=xy(p),local_lattice_m=xy(q)) for j,p,q in zip(refs[:-1],P,G)],closure_node=refs[-1],source_node_sequence_preserved=True,commands={})
def run(k,arg):
 proc=subprocess.run([cli,*map(str,arg)],capture_output=True)
 (d/(k+'.stdout')).write_bytes(proc.stdout); (d/(k+'.stderr')).write_bytes(proc.stderr)
 rec['commands'][k]=proc.returncode
 return proc.returncode
cp=d/'concept.checkpoint.json'
if run('create',['kernel','apply','--commands',d/'batch.json','--checkpoint-out',cp])==0:
 j=json.loads(cp.read_bytes()); assert len(j['current'])==1 and j['revision']==1
 b=json.loads(j['snapshots'][j['current'][0]]['archive'])
 assert [len(b[x]) for x in ['vertices','edges','faces','shells']]==[20,30,12,1]
 verts={v['id']:tuple(F(v['position'][k]) for k in 'xyz') for v in b['vertices']}
 assert set(verts.values())=={(*x,z) for x in G for z in [0,height]}
 edges={tuple(sorted((verts[e['start']],verts[e['end']]))) for e in b['edges']}
 want_edges={tuple(sorted(((*a,z),(*b,z)))) for a,b in pairs(G) for z in [0,height]} | {tuple(sorted(((*p,0),(*p,height)))) for p in G}
 assert edges==want_edges
 rec['native_topology']=dict(shell=1,vertices=20,edges=30,faces=12,all_source_grid_edges_and_vertices_preserved=True,checkpoint_sha256=sha(cp))
 run('takeoff',['takeoff',cp,'--require-complete'])
 for s in ['ap214','ap242']: run(s,['kernel','step',cp,'--body-id','osm-convex-concept','--schema',s,'--out',d/(s+'.step')])
assert all(sha(paths[x])==v for x,v in inputs.items())
(d/'receipt.json').write_text(json.dumps(rec,indent=2))
