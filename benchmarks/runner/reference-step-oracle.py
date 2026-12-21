#!/usr/bin/env python3
"""Independent FreeCAD geometry oracle, conceptual nominal envelope only."""
import sys, json, hashlib, math, pathlib
import FreeCAD as App
import Part
root=pathlib.Path(sys.argv[1]); receipt=json.loads((root/'native-receipt.json').read_text())
assert receipt['scope']=='nominal_rectangular_envelope_only'
assert receipt['actual_native_cli_sha256']=='f33816f2a1625ac6d5782d86b67d051787c249df7ab4d072969a8ab3ee089d55'
for name, expected in receipt['files'].items():
    assert pathlib.Path(name).name==name
    data=(root/name).read_bytes()
    assert len(data)==expected['bytes'] and hashlib.sha256(data).hexdigest()==expected['sha256'], name
source=json.loads((root/'source-evidence.json').read_text());assert 'marseille' in source['subject'].lower()
expected=[135000,24000,56000] # independently transcribed in metres→mm from FLC Project
for axis,n in zip(('length','width','height'),expected):
    assert any(c['axis']==axis and c['valueMm']==n and c['status']=='reported' and c['precision']=='reported_nominal' and c['source']['url']=='https://www.fondationlecorbusier.fr/en/work-architecture/achievements-unite-dhabitation-marseille-france-1945-1952/' for c in source['claims'])
results=[]
for schema,token in [('ap214','AUTOMOTIVE_DESIGN'),('ap242','AP242_MANAGED_MODEL_BASED')]:
    p=root/f'nominal-{schema}.step'; data=p.read_bytes(); header=data.split(b'DATA;',1)[0].decode('ascii'); assert token in header,header
    assert data==(root/f'redone-{schema}.step').read_bytes()
    shape=Part.read(str(p));assert shape.isValid() and len(shape.Solids)==1, p
    s=shape.Solids[0];assert s.isValid() and s.isClosed() and len(s.Shells)==1
    assert (len(s.Vertexes),len(s.Edges),len(s.Faces))==(8,12,6)
    assert all(type(f.Surface).__name__=='Plane' for f in s.Faces)
    bb=s.BoundBox; bounds=[bb.XMin,bb.YMin,bb.ZMin,bb.XMax,bb.YMax,bb.ZMax]; center=[s.CenterOfMass.x,s.CenterOfMass.y,s.CenterOfMass.z]
    assert all(abs(a-b)<=1e-5 for a,b in zip(bounds,[0,0,0]+expected)),bounds
    assert all(abs(a-b)<=1e-5 for a,b in zip(center,[67500,12000,28000])),center
    v=math.prod(expected);a=2*(expected[0]*expected[1]+expected[0]*expected[2]+expected[1]*expected[2]);assert math.isclose(s.Volume,v,rel_tol=1e-10,abs_tol=1),s.Volume;assert math.isclose(s.Area,a,rel_tol=1e-10,abs_tol=1),s.Area
    pts=[((67500,12000,28000),True),((-10,12000,28000),False),((135010,12000,28000),False),((67500,-10,28000),False),((67500,24010,28000),False),((67500,12000,-10),False),((67500,12000,56010),False)]
    assert all(s.isInside(App.Vector(*q),1e-5,False)==inside for q,inside in pts)
    results.append(dict(schema=schema,bytes=len(data),sha256=hashlib.sha256(data).hexdigest(),closed=True,solid_count=1,bounds_mm=bounds,centroid_mm=center,volume_m3=s.Volume/1e9,area_m2=s.Area/1e6,analytic_planes=6,material_probes=len(pts)))
print(json.dumps(dict(scope='conceptual nominal rectangular envelope; not building occupancy or as-built survey',reader='FreeCAD '+'.'.join(App.Version()[:3]),native_receipt_sha256=hashlib.sha256((root/'native-receipt.json').read_bytes()).hexdigest(),source_sha256=receipt['files']['source-evidence.json']['sha256'],checkpoint_sha256=receipt['files']['created.checkpoint.json']['sha256'],numeric_tolerance_mm=1e-5,volume_area_relative_tol=1e-10,results=results),ensure_ascii=False,indent=2))
