#!/usr/bin/env python3
"""Independent FreeCAD probe for the heterogeneous open-unit Agent fixture, not a building generator."""
import runpy,sys,json,itertools,math,subprocess,pathlib
N=runpy.run_path(str(pathlib.Path(__file__).with_name('parametric-building-oracle.py')))
globals().update({k:N[k] for k in ['require','sha','volume','area','intersection','box','seed_archives','current_graph','actual_solid','translation','bbox','equal_box','EPS','App']})
p,cli,out=map(pathlib.Path,(sys.argv[1],sys.argv[2],sys.argv[4]));pin=sys.argv[3]
require(sha(cli.read_bytes())==pin,'native pin')
paths=[p/'agent-draft-result.json',p/'agent-candidate.json',p/'agent-binding.json',p/'geometry/master.checkpoint.json',p/'document/master.checkpoint.json']
raw=[v.read_bytes() for v in paths];r,c,b,seedcp,cp=map(json.loads,raw)
require(r['state']=='isolated_native_document_verified' and r['binding']==b and r['candidate_sha256']==b['plan_sha256']==sha(raw[1]) and r['geometry']['checkpoint_sha256']==sha(raw[3]) and r['native_document']['native_checkpoint_sha256']==sha(raw[4]) and r['native_document']['native_cli_sha256']==pin and not r['project_write_authorized'],'bound source')
require(len(sys.argv) in (5,6) and (len(sys.argv)==5 or sys.argv[5]=='research-fixture'),'explicit fixture selection')
prefixes=['f0','f1'] if len(sys.argv)==6 else ['low','up']
seed=seed_archives(seedcp);g=current_graph(cp);objs={o['id']:o for o in g['objects']};defs={d['id']:d for d in g['definitions']};ins={i['name']:i for i in g['instances']};mats={m['id']:m for m in g['materials']};groups={v['name']:v for v in g['groups']}
require(len(seed)==len(objs)==4 and len(defs)==len(groups)==len(mats)==2 and len(ins)==4,'graph count')
require({m['name']:m['diffuse'][:3] for m in mats.values()}=={'stone':[190,180,160],'blue':[70,90,180]},'materials')
want={};voids={};contact=[]
for lev,prefix in enumerate(prefixes):
 z=lev*3000;names=[prefix+'-a',prefix+'-b'];require(set(groups['floor-'+str(lev)]['members'])=={ins[n]['id'] for n in names},'group membership')
 for n,label,x,w in zip(names,['a','b'],[0,2000],[2000,3000]):
  require(defs[ins[n]['definition']]['name']==label,'block identity');require(ins[n]['definition']==ins[prefixes[0]+'-'+label]['definition'],'block reuse')
  want[n,'slab']=(box((x,0,z),(x+w,1600,z+200)),'stone');want[n,'back']=(box((x,1500,z+200),(x+w,1600,z+3000)),'stone' if label=='a' else 'blue');voids[n]=box((x+100,100,z+200),(x+w-100,1500,z+3000));contact.append(((n,'slab'),(n,'back'),2,w*100))
 contact.extend([((names[0],'slab'),(names[1],'slab'),0,1600*200),((names[0],'back'),(names[1],'back'),0,100*2800)])
contact.extend([((prefixes[0]+'-a','back'),(prefixes[1]+'-a','slab'),2,2000*100),((prefixes[0]+'-b','back'),(prefixes[1]+'-b','slab'),2,3000*100)])
require(all(min(intersection(a,b))<=0 for a,b in itertools.combinations(voids.values(),2)),'private nominal overlaps');out.mkdir();res={}
for schema in ['ap214','ap242']:
 solids={};art={}
 for k,bid in enumerate(sorted(seed)):
  f=out/f'{schema}-{k}.step';p0=subprocess.run([str(cli),'kernel','step',str(paths[3]),'--body-id',bid,'--schema',schema,'--out',str(f)],capture_output=True,timeout=120);require(p0.returncode==0,str(p0.stderr[:1000]));data=f.read_bytes();require((b'AUTOMOTIVE_DESIGN' if schema=='ap214' else b'AP242_MANAGED_MODEL_BASED') in data.split(b'DATA;',1)[0],'schema');solids[bid]=actual_solid(f);art[f.name]={'body':bid,'sha256':sha(data)}
 placed={};used=set()
 for n,i in ins.items():
  for k in defs[i['definition']]['members']:
   o=objs[k];a=o['geometry']['entity']['archive'];bid=json.loads(a)['id'];require(seed[bid]==a and o['material_source']=='object','actual seed/material source');used.add(bid);role=next(x for x in ['slab','back'] if bid.endswith('-'+x+'-000-000-000'));ex,mat=want[n,role];require(mats[o['material']]['name']==mat,'body material');s=solids[bid].copy();s.translate(App.Vector(*translation(i)));bb=bbox(s);require(equal_box(bb,ex) and math.isclose(s.Volume,volume(ex),rel_tol=1e-10,abs_tol=1.) and math.isclose(s.Area,area(ex),rel_tol=1e-10,abs_tol=1e-4),'actual box geometry');require(all(sum(all(abs(x-y)<=EPS for x,y in zip(a,(v.Point.x,v.Point.y,v.Point.z))) for v in s.Vertexes)==1 for a in itertools.product(*zip(*ex))),'actual corner mismatch');require((n,role) not in placed,'duplicate occurrence');placed[n,role]=(s,bb)
 require(set(placed)==set(want) and used==set(seed),'coverage');require(all(min(intersection(a,b))<=EPS for (_,a),(_,b) in itertools.combinations(placed.values(),2)) and all(min(intersection(a,b))<=EPS for _,a in placed.values() for b in voids.values()),'actual overlap or blocked void')
 for ka,kb,ax,ar in contact:
  a,b=placed[ka][1],placed[kb][1];d=intersection(a,b);require(min(abs(a[1][ax]-b[0][ax]),abs(b[1][ax]-a[0][ax]))<=EPS and math.isclose(math.prod(max(0,d[j]) for j in range(3) if j!=ax),ar,rel_tol=1e-9,abs_tol=1e-3),'face seam')
 probes=[]
 for z in (0,3000):
  for x in (1000,3500):probes.extend([(x,800,z+100,1),(x,800,z+1500,0),(x,1550,z+1500,1)])
  probes.extend((x,800,z+1500,0) for x in (1950,2000,2050))
 for x in (1000,3500):probes.extend([(x,800,2875,0),(x,800,3100,1),(x,800,3325,0)])
 for x,y,z,exp in probes:require(sum(s.isInside(App.Vector(x,y,z),EPS,False) for s,_ in placed.values())==exp,'actual material/air')
 res[schema]={'definitions':len(solids),'world':len(placed),'material_pairs':28,'private_pairs':6,'material_void_checks':32,'face_contacts':len(contact),'material_air_probes':len(probes),'volume_m3':sum(s.Volume for s,_ in placed.values())/1e9,'area_m2':sum(s.Area for s,_ in placed.values())/1e6,'STEP':art}
require(all(v.read_bytes()==a for v,a in zip(paths,raw)) and sha(cli.read_bytes())==pin,'input changed');(out/'receipt.json').write_text(json.dumps({'native_checkpoint_sha256':sha(raw[4]),'candidate_sha256':sha(raw[1]),'native_cli_sha256':pin,'tolerance_mm':EPS,'schemas':res,'scope':'nominal private air and open back/slab concept; no private wall separation or structure certification'},indent=2));print(json.dumps(res))
