"""Independent source/profile arithmetic and optional real STEP readback.
Source-only result must never be classified as CAD validation."""
import sys, pathlib, hashlib, json, math, xml.etree.ElementTree as ET
from fractions import Fraction as Q
import ctypes as C
from ctypes.util import find_library
root=pathlib.Path(sys.argv[1]); m=json.loads((root/'manifest.json').read_text()); raw=(root/'buildings-subset.osm').read_bytes(); d=json.loads((root/'projected-main-ring.json').read_text()); alt=d['alternative_1_1024m']
sha=lambda b:hashlib.sha256(b).hexdigest()
assert sha(raw)==m['subset']['sha256']==d['source']['building_subset_sha256'];assert len(raw)==m['subset']['bytes'];assert m['rawSha256']==d['source']['raw_sha256'];assert m['license']=='ODbL-1.0' and m['attribution']=='© OpenStreetMap contributors'
osm=ET.fromstring(raw); way=next(w for w in osm.findall('way') if w.attrib['id']=='5051212'); assert way.attrib['version']=='26'; tags={t.attrib['k']:t.attrib['v'] for t in way.findall('tag')}; assert tags['height']=='56' and tags['layer']=='1';nodes={n.attrib['id']:n.attrib for n in osm.findall('node')};ids=[n.attrib['ref'] for n in way.findall('nd')];assert len(ids)==36 and ids[0]==ids[-1] and len(set(ids[:-1]))==35;assert ids[:-1]==[v['node_id'] for v in d['vertices']]==[v['node_id'] for v in alt['vertices']]
for v in d['vertices']:
    n=nodes[v['node_id']];assert n['version']==v['node_version'] and n['timestamp']==v['node_timestamp'];assert [Q(n[k]) for k in ('lon','lat')]==[Q(x) for x in v['source_lon_lat_deg']]
# Independent actual CRS reprojection using installed PROJ C API; no network.
lib=C.CDLL(find_library('proj'))
class Coord(C.Union): _fields_=[('v',C.c_double*4)]
for name,restype,argtypes in [('proj_context_create',C.c_void_p,[]),('proj_context_set_enable_network',C.c_int,[C.c_void_p,C.c_int]),('proj_create_crs_to_crs',C.c_void_p,[C.c_void_p,C.c_char_p,C.c_char_p,C.c_void_p]),('proj_normalize_for_visualization',C.c_void_p,[C.c_void_p,C.c_void_p]),('proj_trans',Coord,[C.c_void_p,C.c_int,Coord]),('proj_destroy',None,[C.c_void_p]),('proj_context_destroy',None,[C.c_void_p])]:
    f=getattr(lib,name);f.restype=restype;f.argtypes=argtypes
ctx=lib.proj_context_create();lib.proj_context_set_enable_network(ctx,0);src=lib.proj_create_crs_to_crs(ctx,b'EPSG:4326',b'EPSG:32631',None);assert src;prj=lib.proj_normalize_for_visualization(ctx,src);assert prj
def xy(q):
    c=Coord();c.v[:]=[float(q[0]),float(q[1]),0,0];return list(lib.proj_trans(prj,1,c).v)[:2]
try:
    origin=xy(d['projection']['origin_lon_lat_deg']);errs=[abs(a-b) for a,b in zip(origin,d['projection']['origin_projected_m'])]
    for v in d['vertices']:
        q=xy(v['source_lon_lat_deg']);local=[a-b for a,b in zip(q,origin)];errs.extend(abs(a-b) for a,b in zip(q,v['projected_easting_northing_m']));errs.extend(abs(a-b) for a,b in zip(local,v['local_projected_m']))
    assert max(errs)<=1e-8
finally:lib.proj_destroy(prj);lib.proj_destroy(src);lib.proj_context_destroy(ctx)
source=[tuple(Q.from_float(x) for x in v['local_projected_m']) for v in d['vertices']];coarse=[tuple(v['grid_125mm_indices']) for v in d['vertices']];p=[tuple(round(x*1024) for x in q) for q in source];assert p==[tuple(v['grid_1_1024m_indices']) for v in alt['vertices']];assert coarse==[tuple(round(x*8) for x in q) for q in source]
def orient(a,b,c):return (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])
def contains(a,b,c):return orient(a,b,c)==0 and all(min(a[k],b[k])<=c[k]<=max(a[k],b[k]) for k in (0,1))
def intersects(a,b,c,d):
    x,y,z,w=orient(a,b,c),orient(a,b,d),orient(c,d,a),orient(c,d,b);return (x*y<0 and z*w<0) or contains(a,b,c) or contains(a,b,d) or contains(c,d,a) or contains(c,d,b)
def sign(v):return (v>0)-(v<0)
def audit(poly):
    n=len(poly);assert n==len(set(poly))==35; turns=[]
    for i in range(n):
        a,b=poly[i],poly[(i+1)%n];assert a!=b;v=sign(orient(poly[i-1],a,b));assert v;turns.append(v)
        for j in range(i+1,n):
            if j not in ((i+1)%n,(i-1)%n):assert not intersects(a,b,poly[j],poly[(j+1)%n])
    return turns
orig=audit(source);co=audit(coarse);fi=audit(p);assert [i for i in range(35) if orig[i]!=co[i]]==[9,26];assert fi==orig
E=list(zip(p,p[1:]+p[:1]));cr=[a[0]*b[1]-a[1]*b[0] for a,b in E];S=sum(cr);area=Q(abs(S),2*1024**2);assert S==-6980008564 and area==Q(1745002141,524288);vol=56*area;center=[Q(sum((a[i]+b[i])*c for (a,b),c in zip(E,cr)),3*S*1024) for i in (0,1)]+[Q(28)];per=sum(math.hypot(b[0]-a[0],b[1]-a[1])/1024 for a,b in E);surface=2*float(area)+56*per
error=[math.hypot(float(x[0]-Q(q[0],1024)),float(x[1]-Q(q[1],1024))) for x,q in zip(source,p)];assert max(error)<=math.sqrt(2)/2048
summary={'scope':'conceptual reported-height flat prism only; no ground, pilotis, material occupancy or survey accuracy claim','source_subset_sha256':sha(raw),'source_profile_sha256':sha((root/'projected-main-ring.json').read_bytes()),'way_id':way.attrib['id'],'way_version':way.attrib['version'],'node_ids':ids[:-1],'projection_max_error_m':max(errs),'grid_max_error_m':max(error),'grid_spacing_m':'1/1024','coarse_125mm_rejected_turns':[9,26],'area_fraction_m2':str(area),'volume_fraction_m3':str(vol),'centroid_m':[float(x) for x in center],'perimeter_m':per,'surface_m2':surface,'actual_geometry_verified':False,'steps':[]}
if len(sys.argv)>2:
    import FreeCAD as App, Part
    assert len(sys.argv)==4
    def inside(x,y):return bool(sum((a[1]>y)!=(b[1]>y) and Q(b[0]-a[0],b[1]-a[1])*(y-a[1])+a[0]>x for a,b in E)%2)
    def distance(x,y):
        val=1e100
        for a,b in E:
            dx,dy=b[0]-a[0],b[1]-a[1];t=max(0,min(1,((x-a[0])*dx+(y-a[1])*dy)/(dx*dx+dy*dy)));val=min(val,math.hypot(x-a[0]-t*dx,y-a[1]-t*dy))
        return val/1024
    def pts3(q,z):return (q[0]/1024*1000,q[1]/1024*1000,z*1000)
    want=[pts3(q,z) for q in p for z in (0,56)];want_edges=[(pts3(a,z),pts3(b,z)) for a,b in E for z in (0,56)]+[(pts3(a,0),pts3(a,56)) for a in p]
    samples=[(x,y,inside(x*1024,y*1024)) for x in range(-14,17,2) for y in range(-72,74,2) if distance(x*1024,y*1024)>.05];samples.extend([(2,-35,True),(14,71,False)]);assert any(v for _,_,v in samples) and any(not v for _,_,v in samples)
    for path,token in zip(sys.argv[2:],['AUTOMOTIVE_DESIGN','AP242_MANAGED_MODEL_BASED']):
        fp=pathlib.Path(path);b=fp.read_bytes();assert token in b.split(b'DATA;',1)[0].decode('ascii');shape=Part.read(str(fp));assert shape.isValid() and len(shape.Solids)==1;s=shape.Solids[0];assert s.isValid() and s.isClosed() and len(s.Shells)==1;assert (len(s.Vertexes),len(s.Edges),len(s.Faces))==(70,105,37);assert all(type(f.Surface).__name__=='Plane' for f in s.Faces)
        tol=1e-4
        def v3(x):return (x.x,x.y,x.z)
        def eq(a,b):return max(abs(x-y) for x,y in zip(a,b))<=tol
        remaining=want.copy()
        for v in s.Vertexes:
            hits=[i for i,x in enumerate(remaining) if eq(v3(v.Point),x)];assert len(hits)==1;remaining.pop(hits[0])
        assert not remaining;remaining=want_edges.copy()
        for edge in s.Edges:
            assert len(edge.Vertexes)==2 and type(edge.Curve).__name__=='Line';u,v=[v3(x.Point) for x in edge.Vertexes];hits=[i for i,(a,b) in enumerate(remaining) if (eq(u,a) and eq(v,b)) or (eq(u,b) and eq(v,a))];assert len(hits)==1;remaining.pop(hits[0])
        assert not remaining;assert math.isclose(s.Volume/1e9,float(vol),rel_tol=1e-8,abs_tol=1e-6);assert math.isclose(s.Area/1e6,surface,rel_tol=1e-8,abs_tol=1e-6);assert eq(v3(s.CenterOfMass),[1000*float(x) for x in center]);count=0
        for x,y,expect in samples:
            for z in (1,28,55,-1,57):
                pred=expect and 0<z<56;assert s.isInside(App.Vector(x*1000,y*1000,z*1000),tol,False)==pred,(path,x,y,z);count+=1
        summary['steps'].append({'path':fp.name,'sha256':sha(b),'bytes':len(b),'valid_closed':True,'vertices':70,'edges':105,'planar_faces':37,'volume_m3':s.Volume/1e9,'surface_m2':s.Area/1e6,'centroid_m':[x/1000 for x in v3(s.CenterOfMass)],'material_probes':count})
    summary['actual_geometry_verified']=True
    summary['reader']='FreeCAD '+'.'.join(App.Version()[:3]);summary['external_numeric_tolerance_mm']=tol
print(json.dumps(summary,ensure_ascii=False,indent=2))
