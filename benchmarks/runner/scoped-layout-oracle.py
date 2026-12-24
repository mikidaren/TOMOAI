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
require(len(sys.argv) in (5,6) and (len(sys.argv)==5 or sys.argv[5] in ('research-fixture','split-level-fixture')),'explicit fixture selection')
profile=sys.argv[5] if len(sys.argv)==6 else 'base-fixture'
prefixes=['f0','f1'] if profile=='research-fixture' else ['low','up']
split=profile=='split-level-fixture'
seed=seed_archives(seedcp);g=current_graph(cp);objs={o['id']:o for o in g['objects']};defs={d['id']:d for d in g['definitions']};ins={i['name']:i for i in g['instances']};mats={m['id']:m for m in g['materials']};groups={v['name']:v for v in g['groups']}
require(len(seed)==len(objs)==(6 if split else 4) and len(defs)==len(groups)==len(mats)==2 and len(ins)==4,'graph count')
require({m['name']:m['diffuse'][:3] for m in mats.values()}=={'stone':[190,180,160],'blue':[70,90,180]},'materials')
want={};voids={};contact=[];probes=[]
if split:
 rows=[('unit-a0','a','zone-0',0,2000),('unit-b0','b','zone-0',2000,3000),('unit-a1','a','zone-1',5000,2000),('unit-b1','b','zone-1',7000,3000)]
 for group in ('zone-0','zone-1'):
  require(set(groups[group]['members'])=={ins[n]['id'] for n,_,g,_,_ in rows if g==group} and len(groups[group]['members'])==2,'group membership')
 for n,label,g,x,w in rows:
  y=x+w//2;require(defs[ins[n]['definition']]['name']==label and ins[n]['definition']==ins['unit-'+label+'0']['definition'],'block reuse')
  want[n,'base']=(box((x,0,0),(x+w,1600,200)),'stone');want[n,'mezz']=(box((x,0,3000),(y,1500,3200)),'stone');want[n,'back']=(box((x,1500,200),(x+w,1600,6000)),'stone' if label=='a' else 'blue')
  voids[n,0]=box((y,100,200),(x+w-100,1500,6000));voids[n,1]=box((x+100,100,200),(y,1500,3000));voids[n,2]=box((x+100,100,3200),(y,1500,6000))
  contact.extend([((n,'base'),(n,'back'),2,w*100),((n,'mezz'),(n,'back'),1,(w//2)*200)])
  for X,left in [(x+w//4,True),(x+3*w//4,False)]:
   probes.extend([(X,800,100,1),(X,800,1500,0),(X,800,3100,int(left)),(X,800,4500,0)])
  probes.extend((x+w//4,1550,Z,1) for Z in (1500,3100,4500));probes.extend([(y-50,800,3100,1),(y+50,800,3100,0)])
 for a,b in zip(rows,rows[1:]):
  contact.extend([((a[0],'base'),(b[0],'base'),0,1600*200),((a[0],'back'),(b[0],'back'),0,100*5800)])
 require(sum(1 for ((n,_),a),((m,_),b) in itertools.combinations(voids.items(),2) if n!=m and min(intersection(a,b))<=0)==54,'private cross-ownership clearance')
 lev=[(0,3000),(3000,6000)]
 cover=lambda box,eps=0:[i for i,(l,h) in enumerate(lev) if min(box[1][2],h)-max(box[0][2],l)>eps]
 scope=r['nominal_spatial_scope']['physical_levels']
 require(scope['material_counts']==[sum(i in cover(b) for b,_ in want.values()) for i in range(2)]==[8,8] and scope['protected_void_counts']==[sum(i in cover(b) for b in voids.values()) for i in range(2)]==[8,8] and scope['cross_level_material_count']==sum(len(cover(b))==2 for b,_ in want.values())==4 and scope['cross_level_void_count']==sum(len(cover(b))==2 for b in voids.values())==4 and scope['native_group_rebinding_performed'] is False,'cross-level scope')
 private_pairs=54
else:
 for lev,prefix in enumerate(prefixes):
  z=lev*3000;names=[prefix+'-a',prefix+'-b'];require(set(groups['floor-'+str(lev)]['members'])=={ins[n]['id'] for n in names},'group membership')
  for n,label,x,w in zip(names,['a','b'],[0,2000],[2000,3000]):
   require(defs[ins[n]['definition']]['name']==label,'block identity');require(ins[n]['definition']==ins[prefixes[0]+'-'+label]['definition'],'block reuse')
   want[n,'slab']=(box((x,0,z),(x+w,1600,z+200)),'stone');want[n,'back']=(box((x,1500,z+200),(x+w,1600,z+3000)),'stone' if label=='a' else 'blue');voids[n]=box((x+100,100,z+200),(x+w-100,1500,z+3000));contact.append(((n,'slab'),(n,'back'),2,w*100))
  contact.extend([((names[0],'slab'),(names[1],'slab'),0,1600*200),((names[0],'back'),(names[1],'back'),0,100*2800)])
 contact.extend([((prefixes[0]+'-a','back'),(prefixes[1]+'-a','slab'),2,2000*100),((prefixes[0]+'-b','back'),(prefixes[1]+'-b','slab'),2,3000*100)])
 probes=[]
 for z in (0,3000):
  for x in (1000,3500):probes.extend([(x,800,z+100,1),(x,800,z+1500,0),(x,1550,z+1500,1)])
  probes.extend((x,800,z+1500,0) for x in (1950,2000,2050))
 for x in (1000,3500):probes.extend([(x,800,2875,0),(x,800,3100,1),(x,800,3325,0)])
 private_pairs=6
require(all(min(intersection(a,b))<=0 for a,b in itertools.combinations(voids.values(),2)),'private nominal overlaps');out.mkdir();res={}
for schema in ['ap214','ap242']:
 solids={};art={}
 for k,bid in enumerate(sorted(seed)):
  f=out/f'{schema}-{k}.step';p0=subprocess.run([str(cli),'kernel','step',str(paths[3]),'--body-id',bid,'--schema',schema,'--out',str(f)],capture_output=True,timeout=120);require(p0.returncode==0,str(p0.stderr[:1000]));data=f.read_bytes();require((b'AUTOMOTIVE_DESIGN' if schema=='ap214' else b'AP242_MANAGED_MODEL_BASED') in data.split(b'DATA;',1)[0],'schema');solids[bid]=actual_solid(f);art[f.name]={'body':bid,'sha256':sha(data)}
 placed={};used=set()
 for n,i in ins.items():
  for k in defs[i['definition']]['members']:
   o=objs[k];a=o['geometry']['entity']['archive'];bid=json.loads(a)['id'];require(seed[bid]==a and o['material_source']=='object','actual seed/material source');used.add(bid);role=next(x for x in (['base','mezz','back'] if split else ['slab','back']) if bid.endswith('-'+x+'-000-000-000'));ex,mat=want[n,role];require(mats[o['material']]['name']==mat,'body material');s=solids[bid].copy();s.translate(App.Vector(*translation(i)));bb=bbox(s);require(equal_box(bb,ex) and math.isclose(s.Volume,volume(ex),rel_tol=1e-10,abs_tol=1.) and math.isclose(s.Area,area(ex),rel_tol=1e-10,abs_tol=1e-4),'actual box geometry');require(all(sum(all(abs(x-y)<=EPS for x,y in zip(a,(v.Point.x,v.Point.y,v.Point.z))) for v in s.Vertexes)==1 for a in itertools.product(*zip(*ex))),'actual corner mismatch');require((n,role) not in placed,'duplicate occurrence');placed[n,role]=(s,bb)
 if split:require(all(cover(placed[k][1],EPS)==cover(want[k][0]) for k in want),'actual cross-level geometry')
 require(set(placed)==set(want) and used==set(seed),'coverage');require(all(min(intersection(a,b))<=EPS for (_,a),(_,b) in itertools.combinations(placed.values(),2)) and all(min(intersection(a,b))<=EPS for _,a in placed.values() for b in voids.values()),'actual overlap or blocked void')
 for ka,kb,ax,ar in contact:
  a,b=placed[ka][1],placed[kb][1];d=intersection(a,b);require(min(abs(a[1][ax]-b[0][ax]),abs(b[1][ax]-a[0][ax]))<=EPS and math.isclose(math.prod(max(0,d[j]) for j in range(3) if j!=ax),ar,rel_tol=1e-9,abs_tol=1e-3),'face seam')
 for x,y,z,exp in probes:require(sum(s.isInside(App.Vector(x,y,z),EPS,False) for s,_ in placed.values())==exp,'actual material/air')
 res[schema]={'definitions':len(solids),'world':len(placed),'material_pairs':len(placed)*(len(placed)-1)//2,'private_pairs':private_pairs,'material_void_checks':len(placed)*len(voids),'face_contacts':len(contact),'material_air_probes':len(probes),'volume_m3':sum(s.Volume for s,_ in placed.values())/1e9,'area_m2':sum(s.Area for s,_ in placed.values())/1e6,'STEP':art}
require(all(v.read_bytes()==a for v,a in zip(paths,raw)) and sha(cli.read_bytes())==pin,'input changed');(out/'receipt.json').write_text(json.dumps({'native_checkpoint_sha256':sha(raw[4]),'candidate_sha256':sha(raw[1]),'native_cli_sha256':pin,'tolerance_mm':EPS,'schemas':res,'scope':('open split-level concept with partial mezzanine, no private enclosure or structural certification' if split else 'nominal private air and open back/slab concept; no private wall separation or structure certification')},indent=2));print(json.dumps(res))
