"""Original stair reference geometry. Run with rhino3dm==8.17.0."""
import argparse
import hashlib
import uuid
import json
from pathlib import Path
import rhino3dm as r

ROOT = Path(__file__).resolve().parent
BOOK = "TOMOAI Architectural Parametric Assemblies"
FAMILIES = {
    "parallel-equal": ("等宽平行双跑与休息平台", "Equal-width parallel return", [10,10], [1200,1200]),
    "parallel-asymmetric": ("不等宽平行双跑与休息平台", "Unequal-width parallel return", [10,10], [1200,1050]),
    "straight": ("单跑直梯与首末端梯梁", "Straight stair on end beams", [16], [1200]),
    "three-flight": ("三跑折返楼梯与梯井", "Three-flight return around well", [7,7,7], [1200,1200,1200]),
}
ROLES = {
    "flight-waist": ("slab", "concrete", "连续折线顶面、斜底面及水平端座的梯段结构板", (117,145,174)),
    "flight-finish": ("finish", "finish-build-up", "连续台阶面层包络；面层厚度按竖向量", (221,159,84)),
    "end-beam": ("beam", "concrete", "仿真端座下托梁的矩形实体；不含钢筋或锚固", (68,82,108)),
    "landing": ("slab", "concrete", "LANDING 中间平台板，保留入跑和出跑独立端边", (102,151,145)),
    "landing-finish": ("finish", "finish-build-up", "平台找平与饰面合并包络", (235,183,106)),
    "floor-head": ("slab", "concrete", "上下楼板局部截取；到洞口边终止", (161,167,180)),
    "floor-finish": ("finish", "finish-build-up", "上下层完成标高示意；不横跨洞口", (208,181,148)),
    "opening": ("reference", None, "上层楼板开口闭合平面边界，非实体", (160,51,78)),
    "well-clearance": ("reference", None, "梯井净宽控制线，非实体", (132,64,130)),
}
def encoded(x):
    return json.dumps(x, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()
def digest(x):
    return hashlib.sha256(x).hexdigest()
def dump(path, x):
    path.write_text(json.dumps(x, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
def point(p):
    return r.Point3d(*p)
def outline(v):
    return r.PolylineCurve([point(p) for p in [*v,v[0]]])
def extrude(profile, depth, origin=(0,0,0), x=(1,0,0), y=(0,1,0)):
    section = outline([(a,b,0) for a,b in profile])
    g = r.Extrusion.CreateWithPlane(section, r.Plane.WorldXY(), depth, True).ToBrep(True)
    plane = r.Plane(point(origin), r.Vector3d(*x), r.Vector3d(*y))
    assert g.Transform(r.Transform.PlaneToPlane(r.Plane.WorldXY(), plane))
    assert g.IsValid and g.IsSolid
    return g
def box(x0,x1,y0,y1,z0,z1):
    return extrude([(0,0),(x1-x0,0),(x1-x0,y1-y0),(0,y1-y0)],z1-z0,(x0,y0,z0))
def quantity(v, end=None):
    end = v if end is None else end
    return {"state":"value","basis":"design_assumption","original":[str(v),str(end)],
            "original_unit":"mm","canonical":[v*1000,end*1000],"canonical_unit":"um"}

class Family:
    def __init__(self, slug, counts, widths, h=165, b=280, finish=30, slab=180, seat=180,
                 landing_depth=1350, upper_well=200, beam=320, riser_finish=12):
        self.slug = slug
        self.id = f"tomoai-stair-{slug}"
        self.fixture = dict(h=h,b=b,finish=finish,slab=slab,seat=seat,
                            landing_depth=landing_depth,upper_well=upper_well,beam=beam,riser_finish=riser_finish)
        self.counts,self.widths = counts,widths
        self.model = r.File3dm()
        self.model.Settings.ModelUnitSystem = r.UnitSystem.Millimeters
        self.model.Settings.ModelAbsoluteTolerance = .001
        self.members,self.contacts,self.layers,self.sections = {},[],{},[]
    def add(self,key,role,g):
        semantic,material,_,color=ROLES[role]
        layer=role.upper().replace("-","_")
        if layer not in self.layers:
            l=r.Layer(); l.Name=layer; l.Color=(*color,255)
            self.layers[layer]=self.model.Layers.Add(l)
        a=r.ObjectAttributes(); a.Name=key; a.LayerIndex=self.layers[layer]
        a.Id=uuid.uuid5(uuid.NAMESPACE_URL,"tomoai:authored-stair:"+self.id+":"+key)
        a.SetUserString("card-component-role",role)
        if material: a.SetUserString("material-role",material)
        object_id=self.model.Objects.Add(g,a)
        assert object_id.int
        self.members[key]=dict(key=key,selector=dict(kind="archive_object",object_uuid=str(object_id)),
                               declared_layer=layer,role=semantic,card_component_role=role,
                               declared_material_label=material)
    def con(self,a,af,b,bf,intent,evidence,normal=None):
        c=dict(a=dict(member=a,boundary_label=af),b=dict(member=b,boundary_label=bf),
               intent=intent,evidence_key=evidence)
        if normal: c["source_normal_a_to_b"]=normal
        self.contacts.append(c)
    def bearing(self,a,b):
        self.con(a,"top",b,"horizontal-seat-bottom","bearing_transfer","bearing-seat",[0,0,1])
    def floor(self,key,role,rect,e):
        x0,x1,y0,y1=rect
        f,t=self.fixture["finish"],self.fixture["slab"]
        fin_role={"landing":"landing-finish","floor-head":"floor-finish"}[role]
        self.add(key,role,box(x0,x1,y0,y1,e-f-t,e-f))
        self.add(key+"-finish",fin_role,box(x0,x1,y0,y1,e-f,e))
        self.con(key,"top",key+"-finish","bottom","intended_touch","finish-datum",[0,0,1])
    def flight(self,i,o,d,n,w,z):
        h,b,f,t,s,bm=[self.fixture[k] for k in ("h","b","finish","slab","seat","beam")]
        R=b*(n-1); H=h*n
        key=f"flight-{i}"
        start=(-s,0); end=(R+s,H)
        # A constant vertical-offset finish and true contact top follow all nosings.
        top=[start,(0,0)]
        for j in range(1,n):
            top.extend([((j-1)*b,j*h),(j*b,j*h)])
        top.extend([(R,H),end])
        soffit=[(R+s,H-f-t),(R,H-f-t),(0,-f-t),(-s,-f-t)]
        structural=[(u,q-f) for u,q in top]+soffit
        rf=self.fixture["riser_finish"]
        visible=[top[0]]+[(u-rf,q) for u,q in top[1:-1]]+[top[-1]]
        finish=visible+[(u,q-f) for u,q in reversed(top)]
        # Offset riser cladding toward the nosing, so the stepped finish has
        # nonzero thickness at vertical faces as well as horizontal treads.
        self.add(key,"flight-waist",extrude(structural,w,(*o,z),(*d,0),(0,0,1)))
        self.add(key+"-finish","flight-finish",extrude(finish,w,(*o,z),(*d,0),(0,0,1)))
        self.con(key,"stepped-top",key+"-finish","stepped-bottom","intended_touch","finish-datum")
        cross=(d[1],-d[0])
        for label,V,Z in (("lower",-s,z),("upper",R,z+H)):
            xy=[(o[0]+d[0]*u+cross[0]*v,o[1]+d[1]*u+cross[1]*v)
                for u in (V,V+s) for v in (0,w)]
            x,y=zip(*xy)
            beam=key+"-"+label+"-beam"
            self.add(beam,"end-beam",box(min(x),max(x),min(y),max(y),Z-f-t-bm,Z-f-t))
            self.con(beam,"top",key,label+"-horizontal-seat-bottom","bearing_transfer","bearing-seat",[0,0,1])
        self.sections.append(dict(flight=key,origin=o,direction=d,width_mm=w,run_mm=R,
                                  lower_finish_mm=z,upper_finish_mm=z+H,risers=n))
        return key
    def platform(self,i,rect,z,beamside,tongue=None):
        key=f"landing-{i}"
        x0,x1,y0,y1=rect
        f,t,s,bm=[self.fixture[k] for k in ("finish","slab","seat","beam")]
        if tongue is None:
            self.floor(key,"landing",rect,z)
        else:
            # One continuous slab with a tongue across the end of the well.
            a,b=tongue
            section=[(x0,y0),(x1,y0),(x1,y1),(x0,y1),(x0,b),(x0-s,b),(x0-s,a),(x0,a)]
            self.add(key,"landing",extrude(section,t,(0,0,z-f-t)))
            self.add(key+"-finish","landing-finish",extrude(section,f,(0,0,z-f)))
            self.con(key,"top",key+"-finish","bottom","intended_touch","finish-datum",[0,0,1])
        ranges={"east":(x1-s,x1,y0,y1),"west":(x0,x0+s,y0,y1),
                "south":(x0,x1,y0,y0+s),"north":(x0,x1,y1-s,y1)}
        self.add(key+"-beam","end-beam",box(*ranges[beamside],z-f-t-bm,z-f-t))
        self.bearing(key+"-beam",key)
        return key
    def meet(self,left,right,exit_side):
        self.con(left,exit_side+"-end-edge",right,"receiving-structure-edge",
                 "intended_touch","opening-edges")
        self.con(left+"-finish",exit_side+"-finish-edge",right+"-finish","receiving-finish-edge",
                 "intended_touch","finish-datum")
    def opening_for_return(self,far_x,far_y,head_y,head_x):
        lower_edge=-self.fixture["seat"]
        polygon=[(lower_edge,0),(far_x,0),(far_x,far_y),(head_x,far_y),(head_x,head_y)]
        if head_x!=lower_edge:
            polygon.append((lower_edge,head_y))
        return polygon
    def populate(self):
        b,s,h,ld,g=[self.fixture[k] for k in ("b","seat","h","landing_depth","upper_well")]
        n,w=self.counts,self.widths
        H=sum(n)*h
        R=(n[0]-1)*b
        low="lower-floor"; high="upper-floor"
        self.floor(low,"floor-head",(-s-850,-s,0,w[0]),0)
        a=self.flight(1,(0,w[0]),(1,0),n[0],w[0],0)
        self.meet(a,low,"lower")
        if self.slug=="straight":
            self.floor(high,"floor-head",(R+s,R+s+850,0,w[0]),H)
            self.meet(a,high,"upper")
            opening=[(0,0),(R+s,0),(R+s,w[0]),(0,w[0])]
        elif self.slug.startswith("parallel"):
            span=w[0]+g+w[1]
            k=self.platform(1,(R+s,R+s+ld,0,span),n[0]*h,"east",tongue=(w[0],w[0]+g))
            c=self.flight(2,(R,w[0]+g),(-1,0),n[1],w[1],n[0]*h)
            upper_edge=R-(n[1]-1)*b-s
            self.floor(high,"floor-head",(upper_edge-850,upper_edge,w[0]+g,span),H)
            self.meet(a,k,"upper"); self.meet(c,k,"lower"); self.meet(c,high,"upper")
            opening=self.opening_for_return(R+s+ld,span,w[0]+g,upper_edge)
            self.add("well-control","well-clearance",r.LineCurve(point((R/2,w[0],n[0]*h)),
                     point((R/2,w[0]+g,n[0]*h))))
            self.con(a,"inside-long-edge",c,"inside-long-edge","clearance_required","well-clearance")
        else:
            # 90° + 90°: the well opens west of the transverse middle run.
            M=w[0]+s+(n[1]-1)*b
            common=R+s+w[1]
            k=self.platform(1,(R+s,common,0,w[0]),n[0]*h,"south")
            c=self.flight(2,(R+s,w[0]+s),(0,1),n[1],w[1],n[0]*h)
            m=self.platform(2,(R+s,common,M+s,M+s+w[2]),(n[0]+n[1])*h,"north")
            e=self.flight(3,(R,M+s),(-1,0),n[2],w[2],(n[0]+n[1])*h)
            upper_edge=R-(n[2]-1)*b-s
            self.floor(high,"floor-head",(upper_edge-850,upper_edge,M+s,M+s+w[2]),H)
            self.meet(a,k,"upper"); self.meet(c,k,"lower"); self.meet(c,m,"upper")
            self.meet(e,m,"lower"); self.meet(e,high,"upper")
            opening=self.opening_for_return(common,M+s+w[2],M+s,upper_edge)
            self.add("well-control","well-clearance",r.LineCurve(point((R/2,w[0],n[0]*h)),
                     point((R/2,M+s,n[0]*h))))
            self.con(a,"inside-long-edge",e,"inside-long-edge","clearance_required","well-clearance")
        self.add("upper-slab-opening","opening",outline([(x,y,H-self.fixture["finish"]) for x,y in opening]))
        self.con("upper-slab-opening","head-boundary",high,"head-opening-edge",
                 "intended_touch","opening-edges")
        # A coplanar structural check line is a boundary datum, not a modeled slab face.
        assert len(self.model.Objects)==len(self.members)
    def params(self):
        p=self.fixture
        rows=[("riser-height",p["h"],150,185,"tread-rule"),("going",p["b"],250,320,"tread-rule"),
              ("comfort-index",2*p["h"]+p["b"],570,690,"tread-rule"),
              ("finish-build-up",p["finish"],20,50,"finish-datum"),
              ("riser-finish-offset",p["riser_finish"],8,20,"finish-datum"),
              ("finish-to-structural-soffit",p["finish"]+p["slab"],160,290,"finish-datum"),
              ("waist-vertical-depth",p["slab"],140,240,"bearing-seat"),
              ("bearing-seat-depth",p["seat"],120,220,"bearing-seat")]
        rows += [(f"flight-{i}-width",w,950,1550,"opening-edges") for i,w in enumerate(self.widths,1)]
        if self.slug.startswith("parallel"):
            rows.extend([("landing-depth",p["landing_depth"],1200,1650,"opening-edges"),
                         ("well-clear-width",p["upper_well"],150,350,"well-clearance")])
        if self.slug=="three-flight":
            rows.extend([("landing-one-depth",self.widths[0],950,1550,"opening-edges"),
                         ("landing-two-depth",self.widths[2],950,1550,"opening-edges"),
                         ("well-clear-width",self.sections[-1]["origin"][1]-self.widths[0],1550,2600,"well-clearance")])
        return rows
    def card(self,title):
        roles=[k for k in ROLES if any(m["card_component_role"]==k for m in self.members.values())]
        relations=[]
        rmap={"bearing_transfer":"support","intended_touch":"abutment","clearance_required":"clearance"}
        labels={"bearing-seat":"梁顶与相邻板件的水平端座底面","finish-datum":"结构面与完成层按竖向偏移相接，终端完成面同标高",
                "opening-edges":"楼板洞口头边与高位楼板；跑端水平接平台边","well-clearance":"梯井两侧控制边，不以轴线代净空"}
        seen=set()
        for c in self.contacts:
            a,b=(self.members[c[j]["member"]]["card_component_role"] for j in ("a","b"))
            kind=rmap[c["intent"]]; label=c["evidence_key"]
            if a==b or (a,b,kind,label) in seen: continue
            seen.add((a,b,kind,label))
            relations.append(dict(from_role=a,to_role=b,kind=kind,contact_face=labels[label],
                                  datum="±0.000 为下层建筑完成面；Z 向上",normal=c.get("source_normal_a_to_b"),
                                  connection_type=None,gap_or_offset=None,alternate_set=label))
        param_map={"flight-waist":["riser-height","going","comfort-index","waist-vertical-depth"],
                   "flight-finish":["finish-build-up","riser-finish-offset"],"end-beam":["bearing-seat-depth"],
                   "floor-head":["finish-to-structural-soffit"],"landing":["landing-depth","landing-one-depth","landing-two-depth"],
                   "well-clearance":["well-clear-width"],"opening":[f"flight-{i}-width" for i in range(1,len(self.widths)+1)]}
        return dict(card_id=self.id,title=title,system="structure",assembly_type="stair-"+self.slug,
            tags=["楼梯","梯段","stair","洞口","结构标高"]+(["LANDING"] if len(self.counts)>1 else []),
            source=dict(authors=["TOMOAI"],book_title=BOOK,edition="原创参考例 v1",year=None,publisher=None,isbn=None,
                        printed_page="原创稿未分页："+self.slug,pdf_page_index=None,pdf_sha256=None,
                        figure_detail_id=self.slug,citation="本库原创通用几何与说明；无外部图纸或参考页码。"),
            application=dict(typologies=[title],materials=["钢筋混凝土形态参考","典型楼面面层包络"],
                             orientation="右手坐标，Z 向上；下层完成面为 ±0.000；平台与楼层用完成面组织。",
                             conditions=[f"本例各跑踢面数 {' / '.join(map(str,self.counts))}；每跑末个踢面接平台/上层，跑内踏面数为踢面数减一。",
                                f"本例踢面 {self.fixture['h']} mm、踏面 {self.fixture['b']} mm；2h+b={2*self.fixture['h']+self.fixture['b']} mm 用于方案比较，不是验收限值。",
                                "标高随整数级数和每级踢面同步重算。楼板洞口边、净宽和端座分别追踪。"],
                             exclusions=["不适用于扇步、旋转、剪刀梯、预制连接设计或已定规范的项目审查。"]),
            components=[dict(role=k,material=ROLES[k][1] or "非实体控制参照",profile=ROLES[k][2],
                             parameters=[dict(key=p,quantity=quantity(lo,hi)) for p,_,lo,hi,_ in self.params()
                                         if p in param_map.get(k,[])]) for k in roles],
            relations=relations,modeling_strategy=dict(
                operations=["profile","extrude","compose_prototype","blueprint_parameter","section_inspection"],
                reuse="修改梯段级数、踢面、踏面、段宽或饰面后重新生成原生几何，同时复核洞口轮廓、连续标高、平台和梁座。",
                construction_order=[k for k in ("opening","well-clearance","floor-head","end-beam","landing","flight-waist",
                    "floor-finish","landing-finish","flight-finish") if k in roles],
                inspection_views=["轴测检查洞口与平台","各跑中心线拉直纵剖，段端支承与结构/完成面分层"]),
            verification=dict(probes=["bearing_area","headroom","material_or_void","section"],
                geometric_limits=["水平梁顶与梯段水平端座上下相贴；不能以斜板面或共线边假定承托。",
                    "上层完成面与结构顶面差 20–50 mm 为本示例族的可调占位，结构底面另扣除该处板厚。",
                    "洞口轮廓是上层结构顶面控制线；净高/钢筋/荷载尚未提供，不以轮廓替代完整楼板审查。"],
                qualified_review=["项目工程师须确认荷载路径、端座长度、锚固、预留洞口、净高、防滑、消防和通行条件。"]),
            limitations=["全部给定尺寸和上下限均是本原创几何的再生假设，非规范范围或工程规格。",
                         "结构连接、楼层外围支承及栏杆未设计；几何与侧车不得当作施工或验算依据。"])
    def write(self,title,out):
        base=out/"models"/self.id
        base.mkdir(parents=True,exist_ok=True)
        mo=base/f"{self.id}.3dm"
        assert self.model.Write(str(mo),8)
        c=self.card(title); raw=mo.read_bytes(); params=self.params()
        proof=dict(riser_counts=self.counts,flight_sections=self.sections,**self.fixture)
        link=dict(schema="tomoai.construction-cad-sidecar/1",card_id=self.id,
                  card_canonical_sha256=digest(encoded(c)),
                  asset=dict(asset_id=self.id+"-v1",source_sha256=digest(raw),source_bytes=len(raw),
                             format="native3dm",declared_units="mm",origin="independently_authored"),
                  frame=dict(signed_axes=[1,2,3],datum_um=[0,0,0]),
                  members=list(self.members.values()),contacts=self.contacts,
                  parameters=[dict(key=k,value_um=v*1000,allowed_um=[l*1000,u*1000],
                              basis="caller_design_assumption",evidence_key=e) for k,v,l,u,e in params],
                  evidence_keys=sorted({e for *_,e in params}|{x["evidence_key"] for x in self.contacts}))
        dump(mo.with_suffix(".link.json"),link)
        return c,proof

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--output",type=Path,default=ROOT)
    parser.add_argument("--overrides",type=Path,help="JSON map of family slugs to dimensional inputs")
    args=parser.parse_args()
    args.output.mkdir(parents=True,exist_ok=True)
    overrides=json.loads(args.overrides.read_text(encoding="utf-8")) if args.overrides else {}
    cards=[]; setups={}
    for slug,(title,_,counts,widths) in FAMILIES.items():
        options=overrides.get(slug,{}).copy()
        counts=options.pop("counts",counts); widths=options.pop("widths",widths)
        f=Family(slug,counts,widths,**options); f.populate()
        card,proof=f.write(title,args.output); cards.append(card); setups[f.id]=proof
    (args.output/"cards-01.jsonl.review").write_bytes(b"".join(encoded(c)+b"\n" for c in cards))
    dump(args.output/"fixtures.json",setups)

if __name__=="__main__":
    main()
