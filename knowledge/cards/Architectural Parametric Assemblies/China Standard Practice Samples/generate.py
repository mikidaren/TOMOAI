"""Original millimetre assembly studies; reference limits are not application gates."""
import argparse, json, hashlib
from pathlib import Path
from uuid import uuid5,NAMESPACE_URL
import rhino3dm as r

ROOT=Path(__file__).resolve().parent
def sha(b):return hashlib.sha256(b).hexdigest()
def canonical(x):return json.dumps(x,ensure_ascii=False,sort_keys=True,separators=(",",":")).encode()
def dump(p,x):p.write_text(json.dumps(x,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
def pt(p):return r.Point3d(*p)
def box(a,b,c,d,e,f):return r.BoundingBox(pt((a,c,e)),pt((b,d,f))).ToBrep()
def poly(x):return r.PolylineCurve([pt(p) for p in x])
def solid(v,h,origin,x,y):
    xy=r.Plane.WorldXY(); c=poly([(a,b,0) for a,b in v+[v[0]]])
    g=r.Extrusion.CreateWithPlane(c,xy,h,True).ToBrep(True)
    assert g.Transform(r.Transform.PlaneToPlane(xy,r.Plane(pt(origin),r.Vector3d(*x),r.Vector3d(*y))))
    assert g.IsValid and g.IsSolid
    return g
def xz(v,y0,y1):return solid(v,y1-y0,(0,y1,0),(1,0,0),(0,0,1))
def yz(v,x0,x1):return solid(v,x1-x0,(x0,0,0),(0,1,0),(0,0,1))
def wedge(a,b,y0,y1,loA,loB,hiA,hiB):return xz([(a,loA),(b,loB),(b,hiB),(a,hiA)],y0,y1)
ROLE={
 "slab":("slab","concrete-reference","有明确上下基准的结构实体",[117,131,151]),
 "screed":("finish","cement-based-slope-reference","分离的找平或找坡层",[177,153,115]),
 "membrane":("seal","waterproof-envelope","连续防水几何层，非性能认证",[38,131,151]),
 "second-membrane":("seal","secondary-waterproof-envelope","第二道独立防水层",[73,168,156]),
 "adhesive":("finish","bonding-envelope","薄粘结或配套保护层包络",[191,146,82]),
 "tile":("finish","tile-finish-envelope","饰面及真实完成面",[216,191,139]),
 "wall":("wall","structural-substrate-reference","既有或拟建墙体包络",[151,151,163]),
 "drain":("frame","drain-channel-envelope","排水槽，保留开敞槽空腔",[74,104,121]),
 "grate":("frame","grate-envelope","分离格条及真实透水间隙",[62,84,104]),
 "dry-finish":("finish","adjacent-floor-finish","邻接干区完成面包络",[203,176,138]),
 "sill":("sill","sill-finish-reference","外倾窗台及滴水槽实体",[184,164,121]),
 "frame":("frame","window-frame-envelope","局部窗框体及承托底部",[78,109,116]),
 "setting":("fixing","setting-block-envelope","玻璃承托垫块包络",[157,100,67]),
 "glazing":("glazing","glass-envelope","玻璃外形，性能另选",[72,164,181]),
 "seal":("seal","perimeter-seal-envelope","框墙接缝封护包络",[139,86,132]),
 "insulation":("insulation","thermal-insulation-envelope","保温层几何",[217,169,81]),
 "protection":("finish","protective-layer-envelope","保护层，不能计作防水道数",[154,184,124]),
 "backfill":("reference","ground-envelope","局部回填地层范围",[166,132,106]),
 "datum":("reference",None,"基准标高、坡向或净边曲线",[162,48,96])
}
DEFAULT={
 "wet-room":{"run":1120,"width":900,"drain_width":80,"drop":17,"floor_high":-10,"slab_top":-100,"slab_thick":180,"membrane":2,"adhesive":5,"tile":10,"wall_thick":120,"wall_waterproof_height":2050,"dry_finish":40},
 "window-sill":{"width":1200,"wall_depth":250,"projection":45,"slope_run":150,"fall":9,"rough_top":850,"sill_top":900,"frame_depth":70,"frame_height":60,"glazing_height":340,"drip_width":10,"drip_depth":8},
 "flat-roof":{"run":3000,"width":1800,"fall":75,"deck_thick":180,"min_screed":30,"thermal":80,"substrate":15,"roll":4,"coat":2,"protection":30,"parapet_width":200,"parapet_height":1250,"upturn":250,"gutter_width":200},
 "basement-wrap":{"width":1200,"slab_length":900,"slab_depth":300,"wall_thick":200,"ground_z":2400,"upturn":350,"membrane":5,"protection":30,"blinding":60,"finish":30,"backfill_width":500}
}
# Non-normative study input ranges; reference minima are represented separately in the CN rule cards.
RANGES={
 "wet-room":{"run":[800,2200],"width":[700,1600],"drain_width":[60,150],"drop":[10,50],"floor_high":[-15,0],"slab_top":[-150,-85],"slab_thick":[120,260],"membrane":[1,6],"adhesive":[3,10],"tile":[6,20],"wall_thick":[80,200],"wall_waterproof_height":[1800,2400],"dry_finish":[25,80]},
 "window-sill":{"width":[650,2400],"wall_depth":[220,350],"projection":[30,70],"slope_run":[110,190],"fall":[5,20],"rough_top":[650,1200],"sill_top":[700,1300],"frame_depth":[50,100],"frame_height":[45,100],"glazing_height":[240,800],"drip_width":[8,18],"drip_depth":[4,14]},
 "flat-roof":{"run":[2200,5000],"width":[1200,2500],"fall":[45,180],"deck_thick":[130,260],"min_screed":[20,70],"thermal":[50,180],"substrate":[10,35],"roll":[3,6],"coat":[1,5],"protection":[20,60],"parapet_width":[150,350],"parapet_height":[700,1500],"upturn":[180,400],"gutter_width":[150,350]},
 "basement-wrap":{"width":[800,2000],"slab_length":[700,1600],"slab_depth":[220,500],"wall_thick":[160,350],"ground_z":[1800,3200],"upturn":[240,550],"membrane":[3,8],"protection":[20,80],"blinding":[40,100],"finish":[20,60],"backfill_width":[350,800]}
}
def parameter(slug,k,v):
    a,b=RANGES[slug][k]
    # Sidecar quantities are nonnegative lengths. Keep signed Z in the fixture
    # and manifest; explicitly encode downward depths as positive magnitudes.
    if a<0 and b<=0:return k.replace("_","-")+"-below-datum",-v,-b,-a
    return k.replace("_","-"),v,a,b

INFO={
 "wet-room":("湿区地面与墙面防水收口","Wet room floor and wall turn-up","finish","GB 55038-2025 4.1.9/4.1.12; GB 55030-2022 4.6.3–6","https://www.mohurd.gov.cn/gongkai/zc/wjk/art/2025/art_66adac27fa2144bb86f98fe4c297efd6.html",["cn-residential-wet-room","cn-wet-room-waterproof"]),
 "window-sill":("外窗台外倾排水、滴水槽与边缝","Window sill drainage and drip notch","enclosure","GB 55030-2022 4.5.3","https://www.mohurd.gov.cn/gongkai/zc/wjk/art/2022/art_17339_768499.html",["cn-window-water-management"]),
 "flat-roof":("平屋面分层找坡与女儿墙收口","Layered flat roof and parapet turn-up","enclosure","GB 55030-2022 4.4.1,4.4.3,4.4.5","https://www.mohurd.gov.cn/gongkai/zc/wjk/art/2022/art_17339_768499.html",["cn-roof-drainage","cn-roof-waterproof"]),
 "basement-wrap":("地下墙底板外防水连续转角","Basement wall–slab waterproof wrap","enclosure","GB 55030-2022 4.2.7","https://www.mohurd.gov.cn/gongkai/zc/wjk/art/2022/art_17339_768499.html",["cn-basement-waterproof"])
}
class F:
 def __init__(self,slug,p):
    self.slug=slug; self.id="tomoai-cn-practice-"+slug; self.p=p
    self.m=r.File3dm();self.m.Settings.ModelUnitSystem=r.UnitSystem.Millimeters;self.m.Settings.ModelAbsoluteTolerance=.001
    self.layers={};self.members={};self.contacts=[];self.spec={"mode":slug,"input":p}
 def add(self,k,role,g):
    sem,mat,_,col=ROLE[role];lay=role.upper().replace("-","_")
    if role not in self.layers:
      l=r.Layer();l.Name=lay;l.Color=(*col,255);self.layers[role]=self.m.Layers.Add(l)
    a=r.ObjectAttributes();a.Name=k;a.LayerIndex=self.layers[role];a.Id=uuid5(NAMESPACE_URL,"tomoai:"+self.id+":"+k);a.SetUserString("card-component-role",role)
    if mat:a.SetUserString("material-role",mat)
    assert g.IsValid and (not isinstance(g,r.Brep) or g.IsSolid)
    uid=self.m.Objects.Add(g,a);assert uid.int
    self.members[k]=dict(key=k,selector=dict(kind="archive_object",object_uuid=str(uid)),declared_layer=lay,card_component_role=role,role=sem,declared_material_label=mat)
 def b(self,k,role,*a):self.add(k,role,box(*a))
 def w(self,k,role,*a):self.add(k,role,wedge(*a))
 def l(self,k,*pts):self.add(k,"datum",poly(pts))
 def con(self,a,b,af,bf,intent="intended_touch",n=None):
    t=dict(a=dict(member=a,boundary_label=af),b=dict(member=b,boundary_label=bf),intent=intent,evidence_key="support-face" if intent=="bearing_transfer" else "layer-interface")
    if n:t["source_normal_a_to_b"]=n
    self.contacts.append(t)
 def bearing(self,a,b):self.con(a,b,"top","bottom","bearing_transfer",[0,0,1])
 def wet(self):
    p=self.p;L,W,D=p["run"],p["width"],p["drain_width"];H=p["floor_high"];J=H-p["drop"];S=p["slab_top"];m,a,t=p["membrane"],p["adhesive"],p["tile"];M=H-a-t;N=J-a-t
    self.b("slab","slab",0,L+D,0,W,S-p["slab_thick"],S)
    self.w("screed","screed",0,L,0,W,S,S,M-m,N-m)
    self.w("floor-membrane","membrane",0,L,0,W,M-m,N-m,M,N)
    self.w("floor-bond","adhesive",0,L,m,W,M,N,H-t,J-t)
    self.w("floor-tile","tile",0,L,m,W,H-t,J-t,H,J)
    self.bearing("slab","screed")
    for u,v in [("screed","floor-membrane"),("floor-membrane","floor-bond"),("floor-bond","floor-tile")]:self.con(u,v,"slope-top","slope-bottom")
    wallT=p["wall_thick"];top=H+p["wall_waterproof_height"]
    self.b("wall","wall",0,L,-wallT,0,S,top+50)
    self.add("wall-membrane","membrane",xz([(0,M),(L,N),(L,top),(0,top)],0,m))
    self.con("floor-membrane","wall-membrane","top-strip","sloping-bottom")
    self.con("wall","wall-membrane","finished-side","back","intended_touch",[0,1,0])
    self.add("wall-tile","tile",xz([(0,H),(L,J),(L,top),(0,top)],m,m+t))
    self.con("wall-membrane","wall-tile","front","back","intended_touch",[0,1,0])
    self.con("floor-tile","wall-tile","top-strip","sloping-bottom")
    # Open line drain with separate base, side walls and grate bars, not a filled bounding box.
    baseTop=S+18;rim=J-4
    self.b("channel-base","drain",L,L+D,0,W,S,baseTop)
    self.bearing("slab","channel-base")
    for k,x0,x1 in [("channel-near",L,L+6),("channel-far",L+D-6,L+D)]:
      self.b(k,"drain",x0,x1,0,W,baseTop,rim)
      self.bearing("channel-base",k)
    for i,Y in enumerate(range(10,W-6,45)):
      self.b(f"grate-{i:02}","grate",L,L+D,Y,min(Y+8,W),rim,J)
      self.bearing("channel-near",f"grate-{i:02}");self.bearing("channel-far",f"grate-{i:02}")
    # Dry side top lower layer and transition wedge are distinct. The wedge is 100 mm long.
    self.b("dry-slab","slab",-500,0,0,W,-p["dry_finish"]-p["slab_thick"],-p["dry_finish"])
    self.b("dry-finish","dry-finish",-500,-100,0,W,-p["dry_finish"],0)
    self.w("threshold-transition","dry-finish",-100,0,0,W,-p["dry_finish"],-p["dry_finish"],0,H)
    self.bearing("dry-slab","dry-finish");self.bearing("dry-slab","threshold-transition")
    self.con("threshold-transition","floor-tile","low-end","high-end")
    self.l("ffl-dry",(-500,0,0),(-100,0,0));self.l("ffl-wet",(0,W,H),(L,W,J))
    self.spec.update(slope_run_mm=L,fall_mm=p["drop"],finished_high_mm=H,finished_low_mm=J,structural_top_mm=S,wall_membrane_top_mm=top,slot_width_mm=D-12,section_y_mm=W/2)
 def window(self):
    p=self.p;W=p["width"];P=p["projection"];R=p["slope_run"];f=p["fall"];T=p["sill_top"];B=p["rough_top"];D=p["wall_depth"];Y=R-P;F=p["frame_depth"];H=p["frame_height"];d=p["drip_depth"];w=p["drip_width"];low=T-f
    self.b("wall-substrate","wall",0,W,0,D,B-200,B)
    # Overhanging sill profile with a real open rectangular underside drip notch.
    notchA=-P+8; notchB=notchA+w; under=B+12; notchZ=under+d
    self.add("drip-sill","sill",yz([(-P,under),(notchA,under),(notchA,notchZ),(notchB,notchZ),(notchB,under),(0,under),(0,B),(Y,B),(Y,T),(-P,low)],0,W))
    self.b("flat-sill-seat","sill",0,W,Y,D,B,T)
    self.bearing("wall-substrate","flat-sill-seat")
    self.con("wall-substrate","drip-sill","top","seated-bottom","bearing_transfer",[0,0,1])
    self.con("drip-sill","flat-sill-seat","interior-end","exterior-end","intended_touch",[0,1,0])
    self.b("window-frame-bottom","frame",0,W,Y,Y+F,T,T+H);self.bearing("flat-sill-seat","window-frame-bottom")
    for i,X in enumerate([W*.25,W*.75]):
      k=f"glass-setting-{i}"
      self.b(k,"setting",X-20,X+20,Y+F/2-8,Y+F/2+8,T+H,T+H+8);self.bearing("window-frame-bottom",k)
    self.b("window-glass","glazing",40,W-40,Y+F/2-4,Y+F/2+4,T+H+8,T+H+8+p["glazing_height"])
    for i in range(2):self.bearing(f"glass-setting-{i}","window-glass")
    # Sloping bead lower edge is congruent with the sill top; no stranded seal or overlapping solid.
    q=6;self.add("perimeter-seal","seal",yz([(Y-q,T-f*q/R),(Y,T),(Y,T+10),(Y-q,T+10)],0,W))
    self.con("drip-sill","perimeter-seal","slope-top","bottom")
    self.con("perimeter-seal","window-frame-bottom","interior-face","exterior-face","intended_touch",[0,1,0])
    self.l("sill-fall",(W/2,-P,low),(W/2,Y,T))
    self.l("rough-sill",(-60,0,B),(W+60,0,B));self.spec.update(slope_run_mm=R,fall_mm=f,rough_sill_mm=B,sill_top_mm=T,drip_notch_y=[notchA,notchB],drip_bottom_mm=under,drip_top_mm=notchZ,section_x_mm=W/2)
 def roof(self):
    p=self.p;L,W=p["run"],p["width"];f=p["fall"];S=p["min_screed"];I=p["thermal"];B=p["substrate"];r1=p["roll"];r2=p["coat"];P=p["protection"];pw=p["parapet_width"];ph=p["parapet_height"];U=p["upturn"];D=p["gutter_width"]
    self.b("deck","slab",-pw,L+D,0,W,-p["deck_thick"],0)
    self.w("screed","screed",0,L,0,W,0,0,S+f,S);self.bearing("deck","screed")
    high,low=S+f,S
    previous="screed"
    for k,role,d in [("insulation","insulation",I),("substrate","screed",B),("roll","membrane",r1),("coat","second-membrane",r2)]:
      self.w(k,role,0,L,0,W,high,low,high+d,low+d)
      self.con(previous,k,"slope-top","slope-bottom");previous=k;high+=d;low+=d
    mTopHigh=high
    # The turn-up's bottom follows the actual sloping waterproof layer.
    # The protection starts at its inner face, leaving zero volume overlap.
    self.w("membrane-upturn","membrane",0,r1,0,W,high,high-f*r1/L,high+U,high+U)
    self.w("protection","protection",r1,L,0,W,high-f*r1/L,low,high+P-f*r1/L,low+P)
    self.con("coat","protection","slope-top","slope-bottom")
    high+=P;low+=P
    self.b("parapet","wall",-pw,0,0,W,0,high+ph);self.bearing("deck","parapet")
    self.con("coat","membrane-upturn","high-edge-top","bottom-strip")
    self.con("parapet","membrane-upturn","inner-face","back","intended_touch",[1,0,0])
    # Open gutter at low edge, distinct from the finished fall surface.
    self.b("gutter-base","drain",L,L+D,0,W,0,25);self.bearing("deck","gutter-base")
    self.b("gutter-far-wall","drain",L+D-20,L+D,0,W,25,low+20);self.bearing("gutter-base","gutter-far-wall")
    self.b("gutter-side-left","drain",L,L+D-20,0,20,25,low);self.bearing("gutter-base","gutter-side-left")
    self.b("gutter-side-right","drain",L,L+D-20,W-20,W,25,low);self.bearing("gutter-base","gutter-side-right")
    self.l("roof-fall",(r1,W,high-f*r1/L),(L,W,low))
    self.spec.update(slope_run_mm=L,fall_mm=f,structural_top_mm=0,high_ffl_mm=high,low_ffl_mm=low,membrane_high_mm=mTopHigh,parapet_top_mm=high+ph,waterproof_upturn_mm=U,section_y_mm=W/2)
 def basement(self):
    p=self.p;W,Y,T,d,G,U,m,P,b,fin,fill=(p[k] for k in ["width","slab_length","wall_thick","slab_depth","ground_z","upturn","membrane","protection","blinding","finish","backfill_width"])
    self.b("blinding","screed",0,W,-m,Y,-d-m-b,-d-m)
    self.b("underslab-membrane","membrane",0,W,-m,Y,-d-m,-d)
    self.con("blinding","underslab-membrane","top","bottom","intended_touch",[0,0,1])
    self.b("slab","slab",0,W,0,Y,-d,0);self.con("underslab-membrane","slab","top","bottom","intended_touch",[0,0,1])
    self.b("wall","wall",0,W,0,T,0,G+U+100);self.bearing("slab","wall")
    self.b("wall-membrane","membrane",0,W,-m,0,-d,G+U)
    self.con("underslab-membrane","wall-membrane","outside-top-strip","bottom","intended_touch",[0,0,1])
    self.con("slab","wall-membrane","outside","inside","intended_touch",[0,-1,0])
    self.con("wall","wall-membrane","outside","inside","intended_touch",[0,-1,0])
    self.b("wall-protection","protection",0,W,-m-P,-m,-d,G);self.con("wall-membrane","wall-protection","outside","inside","intended_touch",[0,-1,0])
    self.b("soil","backfill",0,W,-m-P-fill,-m-P,-d,G);self.con("wall-protection","soil","outside","inside","intended_touch",[0,-1,0])
    self.b("interior-finish","tile",0,W,T,Y,0,fin);self.bearing("slab","interior-finish")
    self.l("grade-line",(W/2,-m-P-fill,G),(W/2,-m-P,G))
    self.l("interior-ffl",(0,T,fin),(0,Y,fin))
    self.spec.update(structural_top_mm=0,structural_base_mm=-d,interior_ffl_mm=fin,grade_z_mm=G,waterproof_top_mm=G+U,upturn_mm=U,section_x_mm=W/2)
 def card(self):
    zh,en,system,ref,url,links=INFO[self.slug]
    roles=list(dict.fromkeys(m["card_component_role"] for m in self.members.values()))
    vals=[]
    for k,v in self.p.items():
      pk,_,a,b=parameter(self.slug,k,v);vals.append(dict(key=pk,quantity=dict(state="value",basis="design_assumption",original=[str(a),str(b)],original_unit="mm",canonical=[a*1000,b*1000],canonical_unit="um")))
    c=dict(card_id=self.id,title=zh,system=system,assembly_type="cn-practice-"+self.slug,tags=["中国标准做法","标准做法",self.slug,"editable-parametric"],source=dict(authors=["TOMOAI"],book_title="TOMOAI 中国建筑标准做法原创参考",edition="原创可调样件 v1",year=2026,publisher=None,isbn=None,printed_page="原创稿："+self.slug,pdf_page_index=None,pdf_sha256=None,figure_detail_id=self.slug,citation=url),application=dict(typologies=[zh],materials=["各构件材料为选型包络"],orientation="毫米，右手基准Z向上",conditions=["原创建模样件；规范定位："+ref,"参数为独立设计假设，边界限值及适用条件见中国规范规则卡。"],exclusions=["不以几何代替工程结构、防水或消防性能验收；未建的完整设备系统另作工程设计。"]),components=[dict(role=k,material=ROLE[k][1] or "reference",profile=ROLE[k][2],parameters=vals if i==0 else []) for i,k in enumerate(roles)],relations=[],modeling_strategy=dict(operations=["profile","extrude","compose_prototype","blueprint_parameter","section_inspection"],reuse="真实精确B-Rep和参考曲线，厚度、标高与界面按输入再生；规范条件单独读取。",construction_order=roles,inspection_views=["axon","section"]),verification=dict(probes=["section","orientation","bearing_area"],geometric_limits=["来源阈值与独立实测样件尺寸对照，不能将设计假设冒充国标选型。"],qualified_review=["相关规范卡："+", ".join(links)]),limitations=["独立原创几何，所有非规范固定数字为设计假设。","无项目荷载、性能试验或现场边界，不能作为施工审批。"])
    # collapse identical component role pairs. Contact-level relations remain explicit in the sidecar.
    seen=set()
    for t in self.contacts:
      a,b=[self.members[t[k]["member"]]["card_component_role"] for k in ("a","b")]
      if a==b or (a,b) in seen:continue
      seen.add((a,b));c["relations"].append(dict(from_role=a,to_role=b,kind="support" if t["intent"]=="bearing_transfer" else "abutment",contact_face=t["a"]["boundary_label"],datum="样件真实源坐标的接口",normal=t.get("source_normal_a_to_b"),gap_or_offset=None,connection_type=None,alternate_set=None))
    return c
 def write(self,out):
    c=self.card();dir=out/"models"/self.id;dir.mkdir(parents=True,exist_ok=True);path=dir/(self.id+".3dm")
    assert self.m.Write(str(path),8);raw=path.read_bytes()
    link=dict(schema="tomoai.construction-cad-sidecar/1",card_id=self.id,card_canonical_sha256=sha(canonical(c)),asset=dict(asset_id=self.id+"-v1",source_sha256=sha(raw),source_bytes=len(raw),format="native3dm",declared_units="mm",origin="independently_authored"),frame=dict(signed_axes=[1,2,3],datum_um=[0,0,0]),members=list(self.members.values()),contacts=self.contacts,parameters=[dict(key=pk,value_um=vv*1000,allowed_um=[a*1000,b*1000],basis="caller_design_assumption",evidence_key="design-input") for k,v in self.p.items() for pk,vv,a,b in [parameter(self.slug,k,v)]],evidence_keys=["support-face","layer-interface","design-input"])
    dump(path.with_suffix(".link.json"),link)
    return c,self.spec

def main():
 ap=argparse.ArgumentParser();ap.add_argument("--output",type=Path,default=ROOT);ap.add_argument("--overrides",type=Path);a=ap.parse_args();a.output.mkdir(parents=True,exist_ok=True)
 changes=json.loads(a.overrides.read_text()) if a.overrides else {}; cards=[];specs={}
 for slug,p in DEFAULT.items():
    family=F(slug,{**p,**changes.get(slug,{})});{"wet-room":family.wet,"window-sill":family.window,"flat-roof":family.roof,"basement-wrap":family.basement}[slug]()
    card,spec=family.write(a.output);cards.append(card);specs[family.id]=spec
 (a.output/"cards-01.jsonl").write_bytes(b"".join(canonical(c)+b"\n" for c in cards));dump(a.output/"fixtures.json",specs)
if __name__=="__main__":main()
