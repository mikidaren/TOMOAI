import sys, pathlib, json, hashlib
from fractions import Fraction
sys.path.insert(0,'/usr/lib/freecad-python3/lib')
import FreeCAD, Part
d=pathlib.Path(__file__).resolve().parent
edge=lambda a,b: tuple(sorted((tuple(a),tuple(b))))
def project(vs, pairs):
    return {edge(vs[i][:2],vs[j][:2]) for i,j in pairs if vs[i][:2]!=vs[j][:2]}
rows=[]; footprints=[]
for H,V,A in [(2500,200,250),(3500,280,286)]:
    p=d/f'h{H}'
    get=lambda name: json.loads((p/name).read_bytes())
    sha=lambda name:hashlib.sha256((p/name).read_bytes()).hexdigest()
    expected=get('expected.json')
    source=pathlib.Path(sys.argv[1]).read_bytes()
    assert hashlib.sha256(source).hexdigest()==expected['source_sha256']
    lines=source.decode().splitlines()
    pairs=[(int(lines[i].strip()),lines[i+1].strip()) for i in range(0,len(lines),2)]
    unit=pairs.index((9,'$INSUNITS'));assert pairs[unit+1]==(70,'4')
    start=next(i for i in range(len(pairs)-1) if pairs[i]==(0,'HATCH') and pairs[i+1]==(5,'A0'))
    assert start*2+1==8619
    end=next(i for i in range(start+1,len(pairs)) if pairs[i][0]==0)
    row=pairs[start:end];off=next(i for i,x in enumerate(row) if x[0]==91)
    assert row[off:off+5]==[(91,'1'),(92,'3'),(72,'0'),(73,'1'),(93,'4')]
    ring=[]
    for j in range(4):
        a,b=row[off+5+j*2:off+7+j*2];assert a[0]==10 and b[0]==20
        ring.append((Fraction(a[1])/1000,Fraction(b[1])/1000,Fraction(0)))
    footprint=project(ring,[(i,(i+1)%4) for i in range(4)])
    footprints.append(footprint)
    takeoff=get('takeoff.stdout')
    assert takeoff['complete'] and len(takeoff['rows'])==1
    x=takeoff['rows'][0]
    assert x['volume_m3']==V and x['surface_area_m2']['value']==A and x['centroid_m']==[5,4,H/2000]
    assert x['bounds_m']['min_lo']==[0,0,0] and x['bounds_m']['max_hi']==[10,8,H/1000]
    cp=get('concept.checkpoint.json')
    assert cp['revision']==1 and len(cp['current'])==1
    b=json.loads(cp['snapshots'][cp['current'][0]]['archive'])
    assert b['placement']==get('batch.json')['commands'][0]['placement']
    vertices={x['id']:tuple(Fraction(x['position'][k]) for k in 'xyz') for x in b['vertices']}
    edges=[(x['start'],x['end']) for x in b['edges']]
    assert len(vertices)==8 and len(edges)==12 and len(b['faces'])==6
    assert set(vertices.values())=={(x,y,h) for x,y,_ in ring for h in (Fraction(0),Fraction(H,1000))}
    assert project(vertices,edges)==footprint
    formats=[]
    for name,schema in [('ap214.step','AUTOMOTIVE_DESIGN'),('ap242.step','AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF')]:
        assert f"FILE_SCHEMA(('{schema}'))" in (p/name).read_text()
        obj=Part.read(str(p/name))
        s=obj.Solids[0]
        xy=set()
        for e in s.Edges:
            assert len(e.Vertexes)==2 and isinstance(e.Curve,Part.Line)
            a,b=[tuple(Fraction(v.Point[i])/1000 for i in range(2)) for v in e.Vertexes]
            if a!=b:xy.add(edge(a,b))
        assert xy==footprint
        top_probe=s.isInside(FreeCAD.Vector(5000,4000,3000),1e-6,False)
        assert top_probe==(H==3500)
        formats.append(dict(file=name,sha256=sha(name),exact_projected_edges_match_original=True,z3m_probe_inside=top_probe))
    freecad=get('freecad.json')
    assert freecad['passed'] and all(x['mismatch_count']==0 for x in freecad['rows'])
    rows.append(dict(height_mm=H,height_source='explicit fixture assumption, not observation or authorization',native_v_m3=V,native_a_m2=A,native_checkpoint_sha256=sha('concept.checkpoint.json'),source_receipt_sha256=sha('expected.json'),freecad_receipt_sha256=sha('freecad.json'),freecad_grid_probes=sum(x['material_probes'] for x in freecad['rows']),exact_native_projected_edges_match_original=True,formats=formats))
assert footprints[0]==footprints[1]
receipt=dict(scope='isolated native CLI concept boxes from the same real public DXF A0 outline; actual M11 Rust decision and typed native batch, not real building reconstruction',source_projection_m=[[[int(v) for v in a],[int(v) for v in b]] for a,b in sorted(footprints[0])],height_underdetermined_by_source_projection=True,volume_difference_m3=80,area_difference_m2=36,models=rows,total_grid_probes=500,total_extra_discriminating_probes=4)
(d/'comparison.json').write_text(json.dumps(receipt,indent=2))
