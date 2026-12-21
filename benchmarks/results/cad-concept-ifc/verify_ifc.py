"""Independent actual IFC4 EXPRESS, closed-loop and native cold readback oracle."""
from pathlib import Path
from fractions import Fraction
from collections import Counter
import hashlib
import json
import ifcopenshell as I
import ifcopenshell.validate as V
import ifcopenshell.util.placement as P
import ifcopenshell.util.unit as U
from ifc_analytic import parse_faceted
d=Path(__file__).resolve().parent
def sha(name): return hashlib.sha256((d/name).read_bytes()).hexdigest()
def read(name): return json.loads((d/name).read_bytes())
receipt=read('native.receipt.json')
assert all(sha(name)==digest for name,digest in receipt['sha256'].items())
mapping=read('concept.mapping.json')['mapping']
provenance=read('plan.provenance.json')
assert provenance['heightIsHypothetical'] and provenance['syntheticIfcContainment']
assert not provenance['isExistingBuildingBim'] and not provenance['executionPerformed']
assert not provenance['exportIndependentlyVerified']
for key in ['sourceBuildingTitle','sourceAuthor','sourceDate']:assert provenance[key] is None
assert provenance['candidate']['dimensionsMm']==[10000,8000,3000]
assert provenance['candidate']['source']['unselected_fragment_count']==438

def entities(x):
    if isinstance(x,I.entity_instance) and x.id(): yield x
    if isinstance(x,(tuple,list)):
        for y in x: yield from entities(y)
def verify_ifc(name):
    path=d/name;m=I.open(str(path));assert m.schema=='IFC4'
    logger=V.json_logger();V.validate(str(path),logger,express_rules=True)
    assert not logger.statements,logger.statements
    refs=[r for e in m for x in e for r in entities(x)]
    assert all(m.by_id(r.id())==r for r in refs)
    assert all(U.calculate_unit_scale(m,k)==1 for k in ('LENGTHUNIT','AREAUNIT','VOLUMEUNIT','PLANEANGLEUNIT'))
    for cls in ['IfcMaterial','IfcRelAssociatesMaterial','IfcPresentationLayerAssignment','IfcElementQuantity','IfcWall','IfcSlab','IfcOpeningElement','IfcPerson','IfcOrganization','IfcOwnerHistory']:
        assert not m.by_type(cls),cls
    e,=m.by_type('IfcElement')
    assert e.is_a()=='IfcBuildingElementProxy' and e.PredefinedType=='NOTDEFINED'
    assert e.Name=='Concept volume - hypothetical height' and e.ObjectType is None and e.OwnerHistory is None
    roots={I.guid.expand(x.GlobalId):x for x in m.by_type('IfcRoot')}
    assert len(roots)==len(m.by_type('IfcRoot'))
    get=lambda obj,key='uuid':roots[obj[key].replace('-','')]
    authored={x['id']:x for x in [mapping['project'],*mapping['spatial']]}
    assert get(mapping['project']).Name==mapping['project']['name']
    for x in mapping['spatial']:
        space=get(x);relation=get(x,'aggregation_uuid')
        assert space.Name==x['name'] and space.Name.startswith('Synthetic')
        assert relation.RelatingObject==get(authored[x['parent_id']]) and relation.RelatedObjects==(space,)
    occ,=mapping['occurrences'];assert get(occ)==e
    contained=get(occ,'containment_uuid')
    assert contained.RelatingStructure==get(authored[occ['storey_id']]) and contained.RelatedElements==(e,)
    assert P.get_local_placement(e.ObjectPlacement).tolist()==[[1,0,0,0],[0,1,0,0],[0,0,1,0],[0,0,0,1]]
    rep,=e.Representation.Representations;item,=rep.Items;g=parse_faceted(item)
    assert (g['vertices'],g['edges'],g['faces'])==(8,12,6)
    assert g['signed_volume_exact']=='240' and g['area_m2']==268 and g['local_bounds_m']==[[0,0,0],[10,8,3]]
    return dict(file=name,sha256=sha(name),schema_express_errors=0,resolved_references=len(refs),product=e.is_a(),guid=e.GlobalId,geometry=g,material_count=0,layer_count=0,quantity_sets=0)

def geom(name):
    cp=read(name);assert cp['revision']==1 and len(cp['current'])==1
    a=json.loads(cp['snapshots'][cp['current'][0]]['archive'])
    point=lambda p:tuple(Fraction(p[k]) for k in 'xyz')
    p=a['placement'];assert [point(p[k]) for k in ('origin','x_axis','y_axis','normal')]==[(0,0,0),(1,0,0),(0,1,0),(0,0,1)]
    verts={v['id']:point(v['position']) for v in a['vertices']}
    edges={e['id']:e for e in a['edges']}
    co={e['id']:e for e in a['coedges']}
    loops={l['id']:l for l in a['loops']}
    assert len(verts)==8 and len(edges)==12 and len(a['faces'])==len(loops)==6 and len(co)==24
    assert len(a['shells'])==1
    for e in edges.values():
        assert e['curve']['kind']=='line'
        assert point(e['curve']['start'])==verts[e['start']] and point(e['curve']['end'])==verts[e['end']]
    counts=Counter(c['edge'] for c in co.values());assert len(counts)==12 and set(counts.values())=={2}
    assert all(co[c['twin']]['twin']==c['id'] and co[c['twin']]['edge']==c['edge'] and co[c['twin']]['orientation']!=c['orientation'] for c in co.values())
    faces=set()
    for f in a['faces']:
        assert f['surface']['kind']=='plane' and not f['inner_loops']
        ring=[]
        for id in loops[f['outer_loop']]['coedges']:
            ce=co[id];edge=edges[ce['edge']];u,v=verts[edge['start']],verts[edge['end']]
            ring.append((u,v) if ce['orientation']=='forward' else (v,u))
        assert len(ring)==4 and all(ring[i][1]==ring[(i+1)%4][0] for i in range(4))
        faces.add(frozenset(u for u,v in ring))
    return a['id'],set(verts.values()),{frozenset((verts[e['start']],verts[e['end']])) for e in edges.values()},faces

assert I.version=='0.8.3'
rows=[verify_ifc(x) for x in ['concept.ifc','readback.ifc']]
orig,back=geom('concept.checkpoint.json'),geom('readback.checkpoint.json')
assert orig[1:]==back[1:] and orig[0]!=back[0]
assert orig[1]=={(x,y,z) for x in [0,10] for y in [0,8] for z in [0,3]}
t=read('takeoff.stdout');row,=t['rows']
assert t['complete'] and row['volume_m3']==240 and row['surface_area_m2']['value']==268 and row['centroid_m']==[5,4,1.5]
assert orig[0]==receipt['source_body_id'] and back[0]==receipt['readback_body_id']
assert read('extract.stdout')['geometry_only_extraction']
out=dict(scope='actual Rust planned and native IFC4 isolated concept, not actual BIM',
 reader=I.version,rows=rows,source_and_returned_geometry_exact=True,
 source_id=orig[0],readback_id=back[0],source_id_preserved=False,
 vertices=8,master_edges=12,plane_face_loops=6,reciprocal_coedges=24,
 independently_verified_native_receipt_sha256=sha('native.receipt.json'),
 actual_building_reconstructed=False,mvd_or_ids_certified=False)
(d/'independent.receipt.json').write_text(json.dumps(out,indent=2))
