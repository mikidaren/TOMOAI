#!/usr/bin/env python3
"""Independent box/graph/STEP readback of legacy detached /1 and connected /2 drafts.
Nothing here generates native geometry; STEP is a verification probe only.
"""
from fractions import Fraction
import argparse, copy, hashlib, itertools, json, math, pathlib, subprocess
import FreeCAD as App
import Part
EPS=1e-5 # mm, numeric readback, not native exact Q
def require(ok,msg):
    if not ok: raise RuntimeError(msg)
def sha(b): return hashlib.sha256(b).hexdigest()
def read(p): return json.loads(p.read_bytes())
def volume(b): return math.prod(h-l for l,h in zip(*b))
def area(b):
    x,y,z=(h-l for l,h in zip(*b));return 2*(x*y+x*z+y*z)
def intersection(a,b): return [min(a[1][i],b[1][i])-max(a[0][i],b[0][i]) for i in range(3)]
def box(lo,hi):
    require(all(h>l for l,h in zip(lo,hi)),'oracle degenerate rectangle');return (tuple(lo),tuple(hi))
def unique(rows,key):
    out={}
    for v in rows:
        k=key(v);require(k not in out,'duplicate actual graph key');out[k]=v
    return out
def expected(r):
    connected=r['schema']=='tomoai.parametric-building/2'
    require(r['basis']=='explicit_concept_assumption' and (r['schema']=='tomoai.parametric-building/1' or connected and r.get('joint_policy')=='shared_party_wall' and r.get('slab_policy')=='single_per_floor'),'wrong recipe scope')
    w,d=r['unit_centerline_mm'];t=r['wall_thickness_mm'];mt=r['max_wall_thickness_mm'];require(t%2==mt%2==r['post_mm']%2==0,'odd symmetric dimensions')
    a,b=mt//2,t//2;h,s=r['wall_height_mm'],r['slab_mm'];pitch=h+s
    fh,bh,p,deck=r['frame_height_mm'],r['beam_height_mm'],r['post_mm'],r['deck_mm']
    xs=r['unit_stations_mm'];fs=r['frame_stations_mm'];floors=r['floors'];variants=r['variants']
    require(xs[0]==0 and all(y-x==(w if connected else w+mt) for x,y in zip(xs,xs[1:])),'slabs not continuous')
    lx,hx=-a,xs[-1]+w+a;ly,hy=-a,d+a
    rows={};voids=[];groups={};protos={};contacts=[]
    def add(i,part,lo,hi,mat='struct'):
        k=(i,part);require(k not in rows,'duplicate oracle role');rows[k]=(box(lo,hi),mat)
    def inst(i,proto,group):
        require(i not in protos,'duplicate oracle instance');protos[i]=proto;groups.setdefault(group,set()).add(i)
    def touch(a,b,axis,area):contacts.append((a,b,axis,area))
    for n,x in enumerate(fs):
        i=f'frame-{n}';inst(i,'portal','ground');xl,xh=x-p//2,x+p//2
        add(i,'post-a',(xl,ly,0),(xh,ly+p,fh-bh));add(i,'post-b',(xl,hy-p,0),(xh,hy,fh-bh));add(i,'beam',(xl,ly,fh-bh),(xh,hy,fh))
        for part in ('post-a','post-b'):touch((i,part),(i,'beam'),2,p*p)
        touch((i,'beam'),('deck-instance','deck'),2,p*(hy-ly))
    inst('deck-instance','deck','ground');add('deck-instance','deck',(lx,ly,fh),(hx,hy,fh+deck))
    ztop=fh+deck+len(floors)*pitch;inst('roof-instance','roof','roof-group');add('roof-instance','roof',(lx,ly,ztop),(hx,hy,ztop+r['roof_mm']))
    for j,floor in enumerate(floors):
        require(len(floor)==len(xs),'floor station mismatch');z0=fh+deck+j*pitch;z1=z0+s;z2=z1+h
        if connected:
            si=f'slab-{j}';inst(si,'floor-slab',f'floor-{j}');add(si,'slab',(lx,ly,z0),(hx,hy,z1))
            if j==0:touch(('deck-instance','deck'),(si,'slab'),2,(hx-lx)*(hy-ly))
            above=(f'slab-{j+1}','slab') if j+1<len(floors) else ('roof-instance','roof')
            for n,x in enumerate([*xs,xs[-1]+w]):
                pi=f'party-{j}-{n}';inst(pi,'party-wall',f'floor-{j}');add(pi,'wall',(x-b,ly,z1),(x+b,hy,z2));touch((si,'slab'),(pi,'wall'),2,t*(hy-ly));touch((pi,'wall'),above,2,t*(hy-ly))
        for n,(x,v) in enumerate(zip(xs,floor)):
            i=f'unit-{j}-{n}';inst(i,f'unit-{v}',f'floor-{j}');q=variants[v];mx=f'color-{v}'
            dx0=x+q['opening_x_mm'];dx1=dx0+q['opening_width_mm'];dz0=z1+q['opening_sill_mm'];dz1=dz0+q['opening_height_mm']
            if not connected: add(i,'slab',(x-a,ly,z0),(x+w+a,hy,z1));add(i,'left',(x-b,ly,z1),(x+b,hy,z2));add(i,'right',(x+w-b,ly,z1),(x+w+b,hy,z2))
            add(i,'rear',(x+b,d-b,z1),(x+w-b,d+b,z2));add(i,'front-l',(x+b,-b,z1),(dx0,b,z2),mx);add(i,'front-r',(dx1,-b,z1),(x+w-b,b,z2),mx);add(i,'header',(dx0,-b,dz1),(dx1,b,z2),mx)
            if dz0>z1:add(i,'sill',(dx0,-b,z1),(dx1,b,dz0),mx)
            voids.extend([box((dx0,ly,dz0),(dx1,a,dz1)),box((x+b,b,z1),(x+w-b,d-b,z2))])
            if connected:
                for k,rp in [(n,'rear'),(n+1,'rear'),(n,'front-l'),(n+1,'front-r')]:touch((f'party-{j}-{k}','wall'),(i,rp),0,t*h)
                slab=(f'slab-{j}','slab');above=(f'slab-{j+1}','slab') if j+1<len(floors) else ('roof-instance','roof');roles=('rear','front-l','front-r','header')
            else:
                for l,rp in [('left','rear'),('right','rear'),('left','front-l'),('right','front-r')]:touch((i,l),(i,rp),0,t*h)
                slab=(i,'slab');above=(f'unit-{j+1}-{n}','slab') if j+1<len(floors) else ('roof-instance','roof');roles=('left','right','rear','front-l','front-r','header')
                if j==0:touch(('deck-instance','deck'),slab,2,(w+mt)*(d+mt))
                if n:touch((f'unit-{j}-{n-1}','slab'),slab,0,(d+mt)*s)
            for role in roles:
                bb=rows[(i,role)][0];foot=(bb[1][0]-bb[0][0])*(bb[1][1]-bb[0][1]);touch((i,role),above,2,foot)
                if role!='header':touch(slab,(i,role),2,foot)
            if dz0>z1:touch(slab,(i,'sill'),2,(dx1-dx0)*t)
    materials={'struct':[190,190,190]};materials.update({f'color-{n}':q['rgb'] for n,q in enumerate(variants)})
    return rows,voids,groups,protos,materials,contacts
def seed_archives(cp):
    require(cp['schema']=='tomo.session-history/1','seed checkpoint schema')
    rows=[cp['snapshots'][i] for i in cp['current']]
    require(all(r['kind']=='body' for r in rows),'seed non-body')
    return unique([r['archive'] for r in rows],lambda raw:json.loads(raw)['id'])
def current_graph(cp):
    require(cp['schema']=='tomo.session-history/4' and not cp['current'],'final checkpoint not definition-only')
    return next(e['document'] for e in reversed(cp['edits'][:cp['cursor']]) if e.get('document',{}).get('schema')=='tomo.document-graph/1')
def bbox(s):
    b=s.BoundBox;return ((b.XMin,b.YMin,b.ZMin),(b.XMax,b.YMax,b.ZMax))
def equal_box(a,b):return all(abs(x-y)<=EPS for xa,xb in zip(a,b) for x,y in zip(xa,xb))
def actual_solid(step):
    raw=Part.read(str(step));require(raw.isValid() and len(raw.Solids)==1,'not one valid solid')
    s=raw.Solids[0]
    require(s.isValid() and s.isClosed() and len(s.Shells)==1 and (len(s.Vertexes),len(s.Edges),len(s.Faces))==(8,12,6),'not a closed box BRep')
    require(all(type(f.Surface).__name__=='Plane' for f in s.Faces),'nonplanar face');return s
def translation(row):
    m=row['metre_transform'];require(len(m)==4 and all(len(r)==4 for r in m),'matrix shape')
    require(all(m[i][j]==int(i==j) for i in range(4) for j in range(4) if j!=3 or i==3),'not pure native translation')
    q=tuple(1000*m[i][3] for i in range(3));require(all(math.isfinite(x) for x in q),'bad native translation');return q
def audit(draft,out,cli,pin,edit=None):
    edits=[] if edit is None else ([edit] if isinstance(edit,pathlib.Path) else edit);require(len(edits)<=8,"edit chain cap")
    report=read(draft/'result.json');recipe_raw=(draft/'recipe.json').read_bytes();recipe=json.loads(recipe_raw);plan_raw=(draft/'building-plan.json').read_bytes()
    require(report['state']=='isolated_native_document_verified' and report['native_cli_sha256']==pin and report['recipe_sha256']==sha(recipe_raw) and report['building_plan_sha256']==sha(plan_raw),'result bytes not bound')
    require((report['model_calls']==0 or report['model_calls'] is None and report.get('planning_origin')=='selected_agent_receipt' and report.get('native_executor_provider_calls')==0) and not report['project_write_authorized'],'wrong execution scope')
    seed_path=draft/'native/geometry/master.checkpoint.json';doc_path=draft/'native/document/master.checkpoint.json';seed_bytes=seed_path.read_bytes();doc_bytes=doc_path.read_bytes();seed=seed_archives(json.loads(seed_bytes));graph=current_graph(json.loads(doc_bytes))
    native=report['native_result'];require(native['native_document']['native_checkpoint_sha256']==sha(doc_bytes) and native['native_document']['native_graph_verified'] is True,'cold native receipt mismatch')
    inputs={draft/'result.json':(draft/'result.json').read_bytes(),draft/'recipe.json':recipe_raw,draft/'building-plan.json':plan_raw,seed_path:seed_bytes,doc_path:doc_bytes};require(native['geometry']['checkpoint_sha256']==sha(seed_bytes),'source seed pin');seed_paths={bid:seed_path for bid in seed};edit_sha=None
    for edit in edits:
        def take(p):
            b=p.read_bytes();inputs[p]=b;return b
        eraw=take(edit/'result.json');e=json.loads(eraw);edit_sha=sha(eraw)
        require(e['schema'] in ('tomoai.parametric-wall-edit/1','tomoai.parametric-opening-width-edit/1','tomoai.parametric-floor-height-edit/1','tomoai.parametric-bay-width-edit/1') and e['state']=='isolated_same_history_parameter_successor_verified' and not e['project_write_authorized'] and not e['new_full_document_generated'] and e['original_source_unchanged'],'edit scope')
        require(e['source_checkpoint_sha256']==sha(doc_bytes) and e['source_plan_sha256']==sha(plan_raw) and take(edit/'source.checkpoint.json')==doc_bytes,'edit source binding')
        nxt=take(edit/'next-building-plan.json');require(sha(nxt)==e['next_plan_sha256'],'next plan pin');nr=json.loads(nxt)['recipe']
        pitch_delta=0;bay_delta=0
        if e['schema']=='tomoai.parametric-opening-width-edit/1':
            action=e['parameter_edit'];k=action['variant_1based']-1;expected_recipe=copy.deepcopy(recipe)
            require(action['parameter']=='opening_width' and action['scope']=='all_occurrences_of_selected_variant' and 0<=k<len(expected_recipe['variants']),'opening edit scope')
            require(action['from_mm']==expected_recipe['variants'][k]['opening_width_mm'] and action['to_mm']!=action['from_mm'],'opening width prior value')
            expected_recipe['variants'][k]['opening_width_mm']=action['to_mm'];require(nr==expected_recipe,'not single selected opening width')
        elif e['schema']=='tomoai.parametric-floor-height-edit/1':
            action=e['parameter_edit']; expected_recipe=copy.deepcopy(recipe)
            old_level=recipe['wall_height_mm']+recipe['slab_mm']
            require(action['parameter']=='floor_to_floor_height' and action['scope']=='all_building_floors_and_roof' and action['from_mm']==old_level and action['to_mm']!=old_level,'floor edit scope')
            pitch_delta=action['to_mm']-old_level
            expected_recipe['wall_height_mm']=action['to_mm']-recipe['slab_mm']
            require(nr==expected_recipe,'not only floor height edit')
        elif e['schema']=='tomoai.parametric-bay-width-edit/1':
            action=e['parameter_edit'];expected_recipe=copy.deepcopy(recipe);w=recipe['unit_centerline_mm'][0]
            require(recipe['schema']=='tomoai.parametric-building/2' and action['parameter']=='bay_width' and action['scope']=='all_building_bays_fixed_frame_stations' and action['frame_station_policy']=='fixed_world_positions' and action['from_mm']==w and type(action['to_mm']) is int and action['to_mm']!=w,'bay edit scope')
            bay_delta=action['to_mm']-w;require(bay_delta%125==0,'nonexact bay increment')
            expected_recipe['unit_centerline_mm'][0]=action['to_mm'];expected_recipe['unit_stations_mm']=[j*action['to_mm'] for j in range(len(recipe['unit_stations_mm']))]
            require(nr==expected_recipe,'bay changed independent frames/openings or other recipe')
        else:
            require({k:v for k,v in recipe.items() if k!='wall_thickness_mm'}=={k:v for k,v in nr.items() if k!='wall_thickness_mm'} and nr['wall_thickness_mm']!=recipe['wall_thickness_mm'],'not thickness-only')
        recipe=nr
        sp=edit/'selected-seeds/master.checkpoint.json';sb=take(sp);sr=json.loads(take(edit/'selected-seeds/run-report.json'));selected=seed_archives(json.loads(sb));require(sha(sb)==e['selected_seed_checkpoint_sha256']==sr['checkpoint_sha256'] and sr['native_cli_sha256']==pin,'selected seed pin');require(set(selected)==set(e['selected_body_ids']) and len(selected)==len(e['selected_body_ids'])==e['selected_native_seed_count'] and set(selected)<=set(seed) and len(seed)-len(selected)==e['retained_seed_count'] and all(seed[k]!=v for k,v in selected.items()),'selected partition')
        for k in selected:seed[k]=selected[k];seed_paths[k]=sp
        successor=take(edit/'successor.checkpoint.json');require(sha(successor)==e['successor_checkpoint_sha256'],'successor pin');oldcp=json.loads(doc_bytes);newcp=json.loads(successor);require(oldcp['revision']==e['source_revision'] and newcp['revision']==e['successor_revision'] and newcp['edits'][:oldcp['cursor']]==oldcp['edits'][:oldcp['cursor']],'history binding');ng=current_graph(newcp)
        expected_graph=copy.deepcopy(graph)
        if pitch_delta or bay_delta:
            for row in expected_graph['instances']:
                name=row['name']
                if pitch_delta:
                    axis=2
                    f=len(recipe['floors']) if name=='roof-instance' else int(name.split('-')[1]) if name.startswith(('slab-','unit-','party-')) else 0
                    delta=Fraction(f*pitch_delta,1000)
                else:
                    axis=0
                    f=int(name.split('-')[2]) if name.startswith(('unit-','party-')) else 0
                    delta=Fraction(f*bay_delta,1000)
                for field in ('native_transform','metre_transform'):
                    exact=Fraction.from_float(float(row[field][axis][3]))+delta
                    value=float(exact)
                    require(Fraction.from_float(value)==exact,'nonrepresentable parameter instance shift')
                    row[field][axis][3]=value
        require({k:v for k,v in expected_graph.items() if k!='objects'}=={k:v for k,v in ng.items() if k!='objects'},'other graph tables drift');oo={o['id']:o for o in graph['objects']};no={o['id']:o for o in ng['objects']};require(set(oo)==set(no) and all({k:v for k,v in oo[i].items() if k!='geometry'}=={k:v for k,v in no[i].items() if k!='geometry'} for i in oo),'object metadata drift');graph=ng;doc_bytes=successor;plan_raw=nxt
    wants,voids,groups,protos,materials,contacts=expected(recipe)
    require(native['actual_occurrence_bounds_checked']==len(wants) and native['protected_voids_checked']==len(voids),'actual occurrence receipt count')
    if edits:require(e['world_occurrences_checked']==len(wants) and e['protected_voids_checked']==len(voids),'edit world coverage')
    objs=unique(graph['objects'],lambda o:o['id']);defs=unique(graph['definitions'],lambda d:d['id']);ins=unique(graph['instances'],lambda i:i['id']);mats=unique(graph['materials'],lambda m:m['id']);ags=unique(graph['groups'],lambda g:g['name'])
    mat_names=unique(mats.values(),lambda m:m['name']);require(set(mat_names)==set(materials),'unexpected materials')
    for k,rgb in materials.items():require(mat_names[k]['diffuse'][:3]==rgb,'RGB differs')
    im=unique(ins.values(),lambda i:i['name']);dm=unique(defs.values(),lambda d:d['name']);require(set(im)==set(protos) and set(dm)==set(protos.values()) and set(ags)==set(groups),'unplanned instances/defs/groups')
    for name,members in groups.items():require(set(ags[name]['members'])=={im[k]['id'] for k in members} and len(ags[name]['members'])==len(members),'group membership differs')
    for name,p in protos.items():require(im[name]['definition']==dm[p]['id'],'prototype reuse differs')
    body_for={};used=set()
    for d in defs.values():
        for k in d['members']:
            require(k not in used,'definition leaf reused twice');used.add(k);o=objs[k];geo=o['geometry'];require(geo['kind']=='definition_entity','not saved definition geometry');raw=geo['entity']['archive'];bid=json.loads(raw)['id'];require(seed[bid]==raw,'source native body bytes changed');require(bid not in body_for.values(),'body used twice');body_for[k]=bid
    require(used==set(objs) and set(body_for.values())==set(seed),'missing/unknown body')
    out.mkdir(parents=False,exist_ok=False);receipts={};per_schema={};max_pen=0.;max_gap=0.
    for schema in ('ap214','ap242'):
        solids={}
        for n,bid in enumerate(sorted(seed)):
            f=out/f'{schema}-{n:03}.step';cmd=[str(cli),'kernel','step',str(seed_paths[bid]),'--body-id',bid,'--schema',schema,'--out',str(f)]
            run=subprocess.run(cmd,capture_output=True,timeout=120,check=False);require(run.returncode==0,f'actual STEP export failed for {bid}: {run.stderr[:1000]!r}');data=f.read_bytes();header=data.split(b'DATA;',1)[0];token=b'AUTOMOTIVE_DESIGN' if schema=='ap214' else b'AP242_MANAGED_MODEL_BASED';require(token in header,'wrong STEP schema');solids[bid]=actual_solid(f);receipts[f.name]={'sha256':sha(data),'body':bid,'seed_checkpoint_sha256':sha(inputs[seed_paths[bid]])}
        placed={};ids={}
        for name,i in im.items():
            tr=translation(i)
            for k in defs[i['definition']]['members']:
                bid=body_for[k];roles=[part for inst,part in wants if inst==name and bid.endswith(f'-{part}-000-000-000')];require(len(roles)==1,'ambiguous actual role');role=roles[0];key=(name,role);require(key not in placed,'duplicate occurrence');ex,mat=wants[key];o=objs[k];require(mats[o['material']]['name']==mat and o['material_source']=='object','material differs')
                s=solids[bid].copy();s.translate(App.Vector(*tr));ab=bbox(s);require(equal_box(ab,ex),f'bounds {key}: {ab} != {ex}');corners=list(itertools.product(*zip(*ex)));actual=[(v.Point.x,v.Point.y,v.Point.z) for v in s.Vertexes];require(all(sum(all(abs(x-y)<=EPS for x,y in zip(a,b)) for a in actual)==1 for b in corners),'vertex differs from independent box');require(math.isclose(s.Volume,volume(ex),rel_tol=1e-10,abs_tol=1.0),'volume mismatch');require(math.isclose(s.Area,area(ex),rel_tol=1e-10,abs_tol=1e-4),'area mismatch');placed[key]=(s,ab);ids[key]=(i['id'],k,bid)
        require(set(placed)==set(wants),'actual placement coverage')
        pair_count=0;void_count=0
        for (ka,(sa,a)),(kb,(sb,b)) in itertools.combinations(placed.items(),2):
            pair_count+=1;d=intersection(a,b);pen=math.prod(max(0,x) for x in d);max_pen=max(max_pen,pen)
            if min(d)>EPS:raise RuntimeError(f'positive actual analytic box overlap {ka},{kb}; common volume {sa.common(sb).Volume}')
        for _,a in placed.values():
            for b in voids:
                void_count+=1;d=intersection(a,b);max_pen=max(max_pen,math.prod(max(0,x) for x in d));require(min(d)<=EPS,'actual box intrudes independent protected air')
        for ka,kb,axis,want_area in contacts:
            a,b=placed[ka][1],placed[kb][1];gap=min(abs(a[1][axis]-b[0][axis]),abs(b[1][axis]-a[0][axis]));max_gap=max(max_gap,gap);clip=math.prod(max(0,intersection(a,b)[i]) for i in range(3) if i!=axis);require(gap<=EPS and math.isclose(clip,want_area,rel_tol=1e-9,abs_tol=1e-3) and want_area>0,'nominal face contact not preserved by STEP readback')
        probe_count=0
        if recipe['schema']=='tomoai.parametric-building/2':
            w,d=recipe['unit_centerline_mm'];b=recipe['wall_thickness_mm']/2;h=recipe['wall_height_mm'];sl=recipe['slab_mm'];base=recipe['frame_height_mm']+recipe['deck_mm']
            for j,f in enumerate(recipe['floors']):
                z=base+j*(h+sl)+sl+h/2
                for k,x in enumerate(recipe['unit_stations_mm'][1:],1):
                    left=recipe['variants'][f[k-1]];right=recipe['variants'][f[k]]
                    dl=min(50.,(w-b-left['opening_x_mm']-left['opening_width_mm'])/2);dr=min(50.,(right['opening_x_mm']-b)/2);require(dl>EPS and dr>EPS,'side panel probe too small')
                    for X,Y,want in [(x,d/2,1),(x-b-dl,d/2,0),(x+b+dr,d/2,0),(x,0,1),(x-b-dl,0,1),(x+b+dr,0,1)]:
                        n=sum(solid.isInside(App.Vector(X,Y,z),EPS,False) for solid,_ in placed.values());require(n==want,'party wall actual material/air probe failed');probe_count+=1
        vv=sum(s.Volume for s,_ in placed.values());require(math.isclose(vv,sum(volume(b) for b,_ in wants.values()),rel_tol=1e-10,abs_tol=1.0),'aggregate volume mismatch')
        per_schema[schema]={'definition_solids':len(solids),'placed_solids':len(placed),'pair_count':pair_count,'protected_voids':len(voids),'void_checks':void_count,'contact_checks':len(contacts),'party_wall_material_air_probes':probe_count,'volume_m3':vv/1e9,'area_m2':sum(s.Area for s,_ in placed.values())/1e6}
    require(all(p.read_bytes()==b for p,b in inputs.items()),'inputs changed')
    result={'scope':'actual FreeCAD STEP readback of isolated concept; numeric contact tolerance, not structural or exact-Q proof','freecad':App.Version()[:3],'native_cli_sha256':pin,'source_recipe_sha256':sha(recipe_raw),'next_plan_sha256':sha(plan_raw),'edit_result_sha256':edit_sha,'checkpoint_sha256':sha(doc_bytes),'schemas':per_schema,'definitions':len(defs),'instances':len(ins),'groups':len(ags),'materials':len(mats),'max_boundary_separation_mm':max_gap,'max_nonnegative_bbox_intersection_mm3':max_pen,'tolerance_mm':EPS,'step_artifacts':receipts}
    (out/'receipt.json').write_text(json.dumps(result,indent=2),encoding='utf8');return result,recipe,wants,ids
def main():
    p=argparse.ArgumentParser();p.add_argument('--native-cli',type=pathlib.Path,required=True);p.add_argument('--native-sha256',required=True);p.add_argument('--draft',type=pathlib.Path,required=True);p.add_argument('--other-draft',type=pathlib.Path);p.add_argument('--edit-successor',type=pathlib.Path,action='append');p.add_argument('--out',type=pathlib.Path,required=True);a=p.parse_args();cli=a.native_cli.resolve(strict=True);pin=a.native_sha256
    require(sha(cli.read_bytes())==pin,'pinned native mismatch');a.out.mkdir(parents=False,exist_ok=False)
    result,r,w,ids=audit(a.draft.resolve(strict=True),a.out/'first',cli,pin,[v.resolve(strict=True) for v in a.edit_successor] if a.edit_successor else None);out={'first':result}
    if a.other_draft:
        second,r2,w2,ids2=audit(a.other_draft.resolve(strict=True),a.out/'second',cli,pin);require(r['wall_thickness_mm']!=r2['wall_thickness_mm'],'no parameter change');require({k:v for k,v in r.items() if k!='wall_thickness_mm'}=={k:v for k,v in r2.items() if k!='wall_thickness_mm'},'other recipe parameter changed');require(ids==ids2 and set(w)==set(w2),'stable logical native IDs differ');unchanged=[k for k in w if k[1] in ('slab','deck','roof','post-a','post-b','beam')];require(all(w[k]==w2[k] for k in unchanged),'nonwall shape changed');out.update(second=second,parameter_comparison={'same_ids':len(ids),'unchanged_nonwall_roles':len(unchanged),'not_live_document_edit':True})
    require(sha(cli.read_bytes())==pin,'native binary changed');(a.out/'comparison.json').write_text(json.dumps(out,indent=2),encoding='utf8');print(json.dumps(out))
if __name__=='__main__':main()
