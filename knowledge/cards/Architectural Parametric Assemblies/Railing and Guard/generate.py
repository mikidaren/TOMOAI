"""Original parametric railing reference B-Reps. Python 3.12/rhino3dm 8.17.0."""
import argparse
import hashlib
import json
from pathlib import Path
from uuid import NAMESPACE_URL, uuid5
import rhino3dm as r

ROOT=Path(__file__).resolve().parent
CARDS="cards-01.jsonl"
ROLE={
    "slab":("slab","concrete","原生结构板或斜梯板",(123,137,156)),
    "edge-upstand":("slab","concrete","结构边缘上翻，脚踢台顶高以行走完成面为基准",(145,153,167)),
    "finish":("finish","generic-finish-build-up","建筑完成层原生包络；非具体材料构造",(207,178,130)),
    "post":("column","steel-envelope","栏杆立柱外包络；不声明壁厚或荷载",(52,83,118)),
    "cap-rail":("beam","steel-envelope","连续方形顶扶手外包络，坡折与平台同一原生实体",(41,73,101)),
    "lower-rail":("beam","steel-envelope","栏杆底部横杆外包络",(73,105,126)),
    "infill":("reference","infill-envelope","实心围护/连续板示意，非玻璃设计",(112,166,183)),
    "baluster":("stud","steel-envelope","竖向格栅，净空按相邻构件表面量",(79,130,156)),
    "base-plate":("anchor","steel-envelope","立柱与结构承托界面的平板包络",(148,104,70)),
    "end-plate":("anchor","steel-envelope","端头锚座本体包络，无锚栓或洞孔",(148,104,70)),
    "bracket":("brace","steel-envelope","栏杆端头与侧向主体结构连接的短支托包络",(173,103,77)),
    "column":("column","existing-concrete","既有混凝土结构柱的局部外形",(90,95,112)),
    "shear-wall":("wall","existing-concrete","既有剪力墙侧向外形",(126,122,146)),
    "infill-wall":("wall","existing-infill","非承重填充墙墙端，仅避让边界",(162,121,106)),
    "opening-edge":("reference",None,"临空边和洞口头边的局部控制线，不是实体",(158,48,77)),
    "finished-datum":("reference",None,"与步行路径一致的完成面/梯鼻基准线",(174,115,46)),
    "end-clearance":("reference",None,"以栏杆可达端面到墙面量测的真实净距见证线",(154,65,135)),
}
TITLES={
  "stair-transition":("斜梯扶手与平台水平栏杆连续转折","Stair-to-landing guard transition"),
  "balcony-guard":("挑板及内庭临空栏杆、净空与边缘上翻","Balcony and atrium guard"),
  "end-restraint":("栏杆端头与结构柱、剪力墙及填充墙避让","Guard end restraint at existing walls"),
}
def canonical(x):
    return json.dumps(x,sort_keys=True,separators=(",",":"),ensure_ascii=False).encode()
def sha(data):
    return hashlib.sha256(data).hexdigest()
def dump(p,x):
    p.write_text(json.dumps(x,indent=2,ensure_ascii=False)+"\n",encoding="utf-8")
def pt(p):
    return r.Point3d(*p)
def line(v):
    return r.PolylineCurve([pt(x) for x in v])
def solid(profile,width,origin,x,y):
    c=line([(u,v,0) for u,v in [*profile,profile[0]]])
    g=r.Extrusion.CreateWithPlane(c,r.Plane.WorldXY(),width,True).ToBrep(True)
    assert g.Transform(r.Transform.PlaneToPlane(r.Plane.WorldXY(),r.Plane(pt(origin),r.Vector3d(*x),r.Vector3d(*y))))
    assert g.IsValid and g.IsSolid
    return g
def xz(profile,y0,y1):
    return solid(profile,y1-y0,(0,y1,0),(1,0,0),(0,0,1))
def box(x0,x1,y0,y1,z0,z1):
    return solid([(0,0),(x1-x0,0),(x1-x0,y1-y0),(0,y1-y0)],z1-z0,
                 (x0,y0,z0),(1,0,0),(0,1,0))
def shifted(xs,z):
    return [(x,v+z) for x,v in xs]
def section_strip(bottom,top,y0,y1):
    return xz([*bottom,*reversed(top)],y0,y1)
def q(lo,hi):
    return dict(state="value",basis="design_assumption",original=[str(lo),str(hi)],
                original_unit="mm",canonical=[lo*1000,hi*1000],canonical_unit="um")

class Family:
    def __init__(self,slug):
        self.slug=slug; self.id="tomoai-guard-"+slug
        self.model=r.File3dm()
        self.model.Settings.ModelUnitSystem=r.UnitSystem.Millimeters
        self.model.Settings.ModelAbsoluteTolerance=.001
        self.layers={}; self.members={}; self.contacts=[]; self.parameters=[]; self.proof={}
    def add(self,k,role,g):
        native,material,_,color=ROLE[role]
        name=role.upper().replace("-","_")
        if role not in self.layers:
            layer=r.Layer(); layer.Name=name; layer.Color=(*color,255)
            self.layers[role]=self.model.Layers.Add(layer)
        a=r.ObjectAttributes(); a.Name=k; a.LayerIndex=self.layers[role]
        a.Id=uuid5(NAMESPACE_URL,"tomoai:authored-guard:"+self.id+":"+k)
        a.SetUserString("card-component-role",role)
        if material: a.SetUserString("material-role",material)
        key=self.model.Objects.Add(g,a)
        assert key.int!=0
        self.members[k]=dict(key=k,selector=dict(kind="archive_object",object_uuid=str(key)),declared_layer=name,
            card_component_role=role,role=native,declared_material_label=material)
    def contact(self,a,b,af,bf,intent,evidence,normal=None):
        row=dict(a=dict(member=a,boundary_label=af),b=dict(member=b,boundary_label=bf),
                 intent=intent,evidence_key=evidence)
        if normal: row["source_normal_a_to_b"]=normal
        self.contacts.append(row)
    def bearing(self,a,b,af="top",bf="bottom"):
        self.contact(a,b,af,bf,"bearing_transfer","support-interface",[0,0,1])
    def param(self,key,v,lo,hi,e):
        self.parameters.append((key,v,lo,hi,e))
    def xyz_box(self,k,role,*bounds):
        self.add(k,role,box(*bounds))
    def base(self,k,x,w,z,height,support,width=50,plate=10):
        px=x-width//2; qx=x+width//2
        self.xyz_box(k+"-plate","base-plate",px-15,qx+15,-w/2-15,w/2+15,z,z+plate)
        self.xyz_box(k,"post",px,qx,-w/2,w/2,z+plate,height)
        self.bearing(support,k+"-plate")
        self.bearing(k+"-plate",k)
    def edge(self,length,z,x=0):
        self.add("open-edge","opening-edge",r.LineCurve(pt((x,-90,z)),pt((length,-90,z))))
    def stair(self,n=8,going=280,rise=165,deck=1350,finish=30,height=1000,cap=45,curb_gap=40,slab=190):
        run=(n-1)*going; landing=n*rise; right=run+deck
        step=[(0,rise)]
        for j in range(1,n):
            step.extend([(j*going+12,j*rise),(j*going+12,(j+1)*rise)])
        step.append((right,landing))
        structure=shifted(step,-finish)
        self.add("stair-and-landing","slab",xz([*structure,(right,landing-finish-slab),
            (run+12,landing-finish-slab),(0,rise-finish-slab)],-90,1180))
        # Finish envelope has thickness on both tread and riser faces.
        outer=[step[0],*((x-12,z) for x,z in step[1:-1]),step[-1]]
        self.add("finish","finish",section_strip(structure,outer,100,1180))
        self.contact("stair-and-landing","finish","stepped-top","stepped-bottom","intended_touch","finish-datum")
        ref=[(0,rise),*[(j*going,(j+1)*rise) for j in range(1,n)],(right,landing)]
        self.add("walking-datum","finished-datum",line([(x,240,z) for x,z in ref]))
        # The uniform vertical height is along the nosing line, not slope-normal.
        kink=[(0,rise),(run,landing),(right,landing)]
        top=shifted(kink,height); under=shifted(top,-cap)
        self.add("continuous-top-rail","cap-rail",section_strip(under,top,-27,27))
        foot_points=[("first-post",going*0+90,rise-finish),
                     ("turn-post",run+70,landing-finish),("end-post",right-70,landing-finish)]
        for k,x,z in foot_points:
            u=rise+rise*x/going if x<run else landing
            # Slope-following top for the first post; no penetration of top rail.
            if k=="first-post":
                p=x-25; qx=x+25; p0=rise+height-cap+rise*p/going; p1=rise+height-cap+rise*qx/going
                self.xyz_box(k+"-plate","base-plate",p-15,qx+15,-40,40,z,z+10)
                self.add(k,"post",xz([(p,z+10),(qx,z+10),(qx,p1),(p,p0)],-25,25))
                self.bearing("stair-and-landing",k+"-plate")
                self.bearing(k+"-plate",k)
            else:
                self.base(k,x,50,z,u+height-cap,"stair-and-landing")
            self.contact(k,"continuous-top-rail","fitting-top","rail-underside","intended_touch","rail-transition")
        # Two solid infill panels between posts, adjacent to the exact under-rail
        # surface. Their lower cut follows the stair instead of leaving a large triangular gap.
        panel_a=115; panel_b=run+45; panel_c=run+95; panel_d=right-95
        lower=[(panel_a,rise+curb_gap),*shifted(outer[1:-1],curb_gap),(panel_b,landing+curb_gap)]
        upper=[(panel_a,rise+height-cap+rise*panel_a/going),(run,landing+height-cap),
               (panel_b,landing+height-cap)]
        self.add("stair-panel","infill",section_strip(lower,upper,-9,9))
        self.xyz_box("landing-panel","infill",panel_c,panel_d,-9,9,landing+curb_gap,landing+height-cap)
        for panel in ("stair-panel","landing-panel"):
            self.contact(panel,"continuous-top-rail","panel-top","rail-underside","intended_touch","rail-transition")
            self.contact(panel,"stair-and-landing","cut-bottom","finished-step-edge","clearance_required","panel-opening")
        self.edge(right,landing-finish,run+12)
        self.proof=dict(mode=self.slug,n=n,run_mm=run,going_mm=going,rise_mm=rise,landing_finish_mm=landing,
                        top_height_mm=height,finish_mm=finish,panel_gap_mm=curb_gap,cut_x_mm=run+230)
        for k,v,a,b,e in [("riser-height",rise,145,185,"finish-datum"),("going",going,260,320,"finish-datum"),
            ("landing-depth",deck,1100,1700,"opening-edge"),("rail-height-vertical",height,900,1200,"rail-transition"),
            ("finish-build-up",finish,20,50,"finish-datum"),("solid-panel-base-gap",curb_gap,25,70,"panel-opening"),
            ("stair-plate-vertical-depth",slab,160,240,"support-interface")]:
            self.param(k,v,a,b,e)
    def floor(self,L,finish,slab,finished_edge=110):
        self.xyz_box("slab","slab",0,L,-90,1200,-finish-slab,-finish)
        self.xyz_box("finish","finish",0,L,finished_edge,1200,-finish,0)
        self.contact("slab","finish","top","bottom","intended_touch","finish-datum",[0,0,1])
        self.edge(L,-finish)
        self.add("walking-datum","finished-datum",r.LineCurve(pt((0,250,0)),pt((L,250,0))))
    def balcony(self,bay=1180,height=1100,finish=35,slab=200,upstand=125,gap_max=110,
                picket_width=20,post_width=60,rail=45,bottom=205):
        L=2*bay+post_width+50
        p0=post_width//2+25; p1=p0+bay; p2=p1+bay
        self.floor(L,finish,slab)
        self.xyz_box("edge-upstand","edge-upstand",0,L,-80,87,-finish,upstand)
        self.bearing("slab","edge-upstand")
        posts=[p0,p1,p2]
        # One cap rail, with each bottom rail ending exactly at post faces.
        self.xyz_box("top-rail","cap-rail",p0-post_width/2,p2+post_width/2,-30,30,height-rail,height)
        for i,x in enumerate(posts):
            k=f"post-{i}"
            self.base(k,x,60,upstand,height-rail,"edge-upstand",width=post_width,plate=12)
            self.contact(k,"top-rail","top","underside","intended_touch","support-interface",[0,0,1])
        for i,(p,qx) in enumerate(zip(posts,posts[1:])):
            lo=p+post_width/2; hi=qx-post_width/2
            lower=f"bottom-rail-{i}"
            self.xyz_box(lower,"lower-rail",lo,hi,-23,23,bottom,bottom+rail)
            self.contact(lower,f"post-{i}","left-end","inward-right-face","intended_touch","support-interface",[-1,0,0])
            self.contact(lower,f"post-{i+1}","right-end","inward-left-face","intended_touch","support-interface",[1,0,0])
            # Equal clear spaces all the way to both bounding post faces.
            count=int(-(-(hi-lo-gap_max)//(picket_width+gap_max)))
            net=(hi-lo-count*picket_width)/(count+1)
            for j in range(count):
                x=lo+net+j*(net+picket_width)
                k=f"baluster-{i}-{j}"
                self.xyz_box(k,"baluster",x,x+picket_width,-picket_width/2,picket_width/2,bottom+rail,height-rail)
                self.contact(lower,k,"top","bottom","intended_touch","panel-opening",[0,0,1])
                self.contact(k,"top-rail","top","underside","intended_touch","panel-opening",[0,0,1])
        self.contact("edge-upstand","bottom-rail-0","upstand-top","rail-bottom","clearance_required","panel-opening")
        self.proof=dict(mode=self.slug,bays_mm=[bay,bay],min_x_mm=p0,max_x_mm=p2,post_width_mm=post_width,
            picket_width_mm=picket_width,picket_clear_max_mm=gap_max,post_spacing_count=3,
            top_height_mm=height,finish_mm=finish,upstand_mm=upstand,under_rail_gap_mm=bottom-upstand,cut_x_mm=p0)
        for k,v,a,b,e in [("rail-height-vertical",height,950,1250,"finish-datum"),("post-bay",bay,850,1500,"opening-edge"),
            ("baluster-clear-cap",gap_max,80,110,"panel-opening"),("baluster-width",picket_width,16,32,"panel-opening"),
            ("bottom-gap-at-upstand",bottom-upstand,45,110,"panel-opening"),("finished-upstand",upstand,90,175,"finish-datum"),
            ("finish-build-up",finish,20,55,"finish-datum"),("slab-depth",slab,160,260,"support-interface")]:
            self.param(k,v,a,b,e)
    def restraint(self,L=2440,height=1080,finish=30,slab=210,gap=55,column_depth=260,
                  plate=12,rail=44,wall_gap=72,panel_bottom=75):
        self.floor(L+gap+340,finish,slab,finished_edge=190)
        self.xyz_box("column","column",-column_depth,0,-130,190,-finish-slab,height+260)
        self.xyz_box("column-plate","end-plate",0,plate,-58,58,height-98,height+47)
        self.xyz_box("top-rail","cap-rail",plate,L,-27,27,height-rail,height)
        self.contact("column","column-plate","east-face","west-face","intended_touch","structural-anchorage",[1,0,0])
        self.contact("column-plate","top-rail","east-face","west-end","intended_touch","structural-anchorage",[1,0,0])
        # Fill wall end is kept beyond the guard end, not used as its anchor.
        wall_x=L+gap
        self.xyz_box("infill-wall","infill-wall",wall_x,wall_x+240,-80,180,-finish,height+220)
        self.contact("top-rail","infill-wall","east-end","west-face","clearance_required","existing-clearance",[1,0,0])
        self.add("end-gap-witness","end-clearance",r.LineCurve(pt((L,0,height-rail/2)),pt((wall_x,0,height-rail/2))))
        # Secondary restraint is side-fixed to structural concrete, away from the infill.
        face_y=-27-wall_gap
        self.xyz_box("shear-wall","shear-wall",L-650,L-65,face_y-200,face_y,-finish-slab,height+220)
        self.xyz_box("wall-plate","end-plate",L-215,L-105,face_y,face_y+plate,height-112,height+28)
        self.xyz_box("side-bracket","bracket",L-190,L-125,face_y+plate,-27,height-rail+5,height-5)
        self.contact("shear-wall","wall-plate","north-face","south-face","intended_touch","structural-anchorage",[0,1,0])
        self.contact("wall-plate","side-bracket","north-face","south-face","intended_touch","structural-anchorage",[0,1,0])
        self.contact("side-bracket","top-rail","north-face","south-face","intended_touch","structural-anchorage",[0,1,0])
        for k,x in (("start-post",170),("middle-post",L//2),("end-post",L-80)):
            self.base(k,x,50,-finish,height-rail,"slab")
            self.contact(k,"top-rail","top","underside","intended_touch","support-interface",[0,0,1])
        xs=[(195,L//2-25),(L//2+25,L-105)]
        for i,(a,b) in enumerate(xs):
            k=f"panel-{i}"
            self.xyz_box(k,"infill",a,b,-9,9,panel_bottom,height-rail)
            self.contact(k,"top-rail","top","underside","intended_touch","panel-opening",[0,0,1])
        self.proof=dict(mode=self.slug,end_mm=L,infill_gap_mm=gap,side_wall_gap_mm=wall_gap,
            end_plate_mm=plate,top_height_mm=height,finish_mm=finish,cut_x_mm=L-160)
        for k,v,a,b,e in [("rail-height-vertical",height,950,1250,"finish-datum"),
            ("railing-length",L,1850,3000,"opening-edge"),("wall-end-clear",gap,35,100,"existing-clearance"),
            ("sidewall-to-rail-face-gap",wall_gap,50,140,"existing-clearance"),("finish-build-up",finish,20,50,"finish-datum"),
            ("anchor-plate-envelope",plate,8,18,"structural-anchorage"),("panel-bottom-gap",panel_bottom,45,100,"panel-opening")]:
            self.param(k,v,a,b,e)
    def card(self):
        title=TITLES[self.slug][0]
        materials=["混凝土构造包络","金属栏杆包络"]
        conditions={
            "stair-transition":["斜段高度在相应梯鼻处向上竖量，不沿坡面垂量；平台在建筑完成面竖量。",
                 "转折处斜与平扶手共享一个精确实体；结构曲折面、面层、端座钢板和转折柱分别可编辑。",
                 "步行侧饰面、斜段与平台边缘不是同一标高；底部栏板切口沿踏步控制。"],
            "balcony-guard":["顶部在步行完成面垂直量测，而不以脚踢台顶或结构底量测。",
                 "该示例将格栅净空上限设至 110 mm，按真实端面与立柱净量；不作为项目法规限值。",
                 "脚踢上翻、底横杆间隙和楼板边缘分别组织；连续栏板替代时仍核验底部及端部净空。"],
            "end-restraint":["栏杆末端在既有柱面设转接板，在剪力墙侧设支托；保留填充墙端面净距。",
                 "侧墙墙面、支托、扶手边线及板面必须分别建模，端头不穿入柱体或墙体。",
                 "结构顶面与建筑完成面分别定位；后置锚固、边距和埋深不从几何包络推定。"],
        }[self.slug]
        qs={"cap-rail":["rail-height-vertical","railing-length"],"finish":["finish-build-up"],
          "slab":["stair-plate-vertical-depth","slab-depth","going","riser-height"],"post":["post-bay"],
          "edge-upstand":["finished-upstand"],"lower-rail":["bottom-gap-at-upstand"],"baluster":["baluster-clear-cap","baluster-width"],
          "infill":["solid-panel-base-gap","panel-bottom-gap"],"end-plate":["anchor-plate-envelope"],
          "end-clearance":["wall-end-clear","sidewall-to-rail-face-gap"],"opening-edge":["landing-depth"]}
        roles=list(dict.fromkeys(m["card_component_role"] for m in self.members.values()))
        comp=[dict(role=k,material=ROLE[k][1] or "非实体控制线",profile=ROLE[k][2],
             parameters=[dict(key=p,quantity=q(lo,hi)) for p,_,lo,hi,_ in self.parameters if p in qs.get(k,[])]) for k in roles]
        relation=[]; seen=set()
        keys={"support-interface":"主体、上翻或底座顶承托上方构件的同标高实体面",
             "finish-datum":"建筑完成面与结构顶面，正方向为竖直向上",
             "rail-transition":"栏板、转折柱与连续顶扶手的下表面",
             "panel-opening":"栏板下边、杆件面与邻侧围护净距",
             "structural-anchorage":"既有混凝土表面至转接钢板，不展现后置锚固能力",
             "existing-clearance":"朝非承重填充墙端面留净距而不用于锚固"}
        kinds={"bearing_transfer":"support","intended_touch":"abutment","clearance_required":"clearance"}
        for c in self.contacts:
            a,b=[self.members[c[j]["member"]]["card_component_role"] for j in ("a","b")]
            k=c["evidence_key"]; kind=kinds[c["intent"]]
            if a==b or (a,b,kind,k) in seen: continue
            seen.add((a,b,kind,k))
            relation.append(dict(from_role=a,to_role=b,kind=kind,contact_face=keys[k],
                datum="步行完成面或梯鼻折线为栏杆高度基准",normal=c.get("source_normal_a_to_b"),
                connection_type=None,gap_or_offset=None,alternate_set=k))
        return dict(card_id=self.id,title=title,system="structure",assembly_type="guard-"+self.slug,
            tags=["栏杆","临空防护","guardrail","扶手","完工面","净距"],
            source=dict(authors=["TOMOAI"],book_title="TOMOAI Architectural Parametric Assemblies",edition="原创参考例 v1",
                year=None,publisher=None,isbn=None,printed_page="原创稿未分页："+self.slug,
                pdf_page_index=None,pdf_sha256=None,figure_detail_id=self.slug,citation="本库原创通用构造和几何，无外部资料。"),
            application=dict(typologies=[title],materials=materials,orientation="右手系；X 沿栏杆，Y 朝步行区域，Z 向上。",
                conditions=conditions,exclusions=["不适用于已校核的防护、儿童安全、消防疏散、栏板材料选型或施工验收。"]),
            components=comp,relations=relation,
            modeling_strategy=dict(operations=["profile","extrude","compose_prototype","blueprint_parameter","section_inspection"],
              reuse="保留结构、面层、栏杆构件和洞口边独立；重建时联动实际端面、量测基准与净空。",
              construction_order=roles,inspection_views=["按行走路径轴测检查","栏杆纵立面与靠边横剖面核查"]),
            verification=dict(probes=["bearing_area","interface_area","material_or_void","intersections","section"],
              geometric_limits=["垂直高度取自走面或梯鼻基准；不得以结构顶或翻边顶替代完成面。",
                 "模型净空和面接触只用于几何检查；全部尺寸为原创例件假设，非规范数值。"],
              qualified_review=["角色表面关系不代替构件承载、抗冲击、爬越、锚固边距和防腐等实际设计审查。"]),
            limitations=["未经专业核验，不作项目施工依据。","未设计锚栓、钢筋、墙体内部和玻璃夹持构造。"])
    def write(self,out):
        out=out/"models"/self.id; out.mkdir(parents=True,exist_ok=True)
        path=out/(self.id+".3dm")
        assert self.model.Write(str(path),8)
        raw=path.read_bytes(); card=self.card()
        link=dict(schema="tomoai.construction-cad-sidecar/1",card_id=self.id,card_canonical_sha256=sha(canonical(card)),
          frame=dict(signed_axes=[1,2,3],datum_um=[0,0,0]),asset=dict(asset_id=self.id+"-v1",
            source_sha256=sha(raw),source_bytes=len(raw),format="native3dm",declared_units="mm",origin="independently_authored"),
          members=list(self.members.values()), contacts=self.contacts,
          parameters=[dict(key=k,value_um=v*1000,allowed_um=[a*1000,b*1000],basis="caller_design_assumption",evidence_key=e)
            for k,v,a,b,e in self.parameters],evidence_keys=sorted({x[-1] for x in self.parameters}|{c["evidence_key"] for c in self.contacts}))
        dump(path.with_suffix(".link.json"),link)
        return card,self.proof

def main():
    cli=argparse.ArgumentParser()
    cli.add_argument("--output",type=Path,default=ROOT)
    cli.add_argument("--overrides",type=Path)
    args=cli.parse_args(); output=args.output
    opts=json.loads(args.overrides.read_text(encoding="utf-8")) if args.overrides else {}
    cards=[]; specs={}
    for slug,fn in zip(TITLES,(Family.stair,Family.balcony,Family.restraint)):
        f=Family(slug); fn(f,**opts.get(slug,{}))
        card,sp=f.write(output); cards.append(card); specs[f.id]=sp
    (output/CARDS).write_bytes(b"".join(canonical(c)+b"\n" for c in cards))
    dump(output/"fixtures.json",specs)
if __name__=="__main__":
    main()
