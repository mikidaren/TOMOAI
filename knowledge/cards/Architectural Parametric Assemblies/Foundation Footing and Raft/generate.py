"""Original independently editable TOMOAI foundation samples in millimetres."""
import argparse
import hashlib
import json
from pathlib import Path
from uuid import uuid5,NAMESPACE_URL
import rhino3dm as r

ROOT=Path(__file__).resolve().parent
CARDS="cards-01.jsonl"
TITLE={"stepped-pad":("柱下两阶独立基础与地梁端承","Stepped column footing with grade-beam seat"),
       "wall-strip":("墙下条形基础、圈梁与预留套口","Wall strip footing, ring beam and service sleeve"),
       "piled-raft":("桩承台、筏板及地下室底板层间界面","Piled raft, basement floor and local pit interface")}
ROLES={
 "pad":("foundation","concrete-envelope","下阶/条形基础底板，承托上部结构",(99,122,151)),
 "pedestal":("foundation","concrete-envelope","独立上阶受力形态参考，水平承托柱脚",(140,139,152)),
 "column":("column","concrete-envelope","柱脚顶起标高及柱身可独立编辑",(74,97,130)),
 "grade-seat":("foundation","concrete-envelope","地梁承座与地梁底实际承托面",(158,123,89)),
 "grade-beam":("beam","concrete-envelope","地梁远端仅局部截断，无远端承载声明",(64,81,111)),
 "stem-wall":("wall","wall-substrate","条基上承托圈梁的墙身；真实预留口",(127,128,149)),
 "ring-beam":("beam","concrete-envelope","墙下基础圈梁，不跨空口作假支承",(71,90,122)),
 "wall-above":("wall","wall-substrate","圈梁上墙体的局部实体",(152,141,148)),
 "dpc":("seal","damp-proof-course-envelope","圈梁面与墙间防潮层几何包络",(151,54,89)),
 "foundation-blinding":("foundation","blinding-envelope","基础下局部找平垫层，非地基承载范围",(177,151,112)),
 "subfloor-blinding":("foundation","blinding-envelope","地坪或筏板下的找平垫层包络",(190,161,119)),
 "membrane":("seal","damp-proof-membrane-envelope","防潮层几何包络，接缝或节点未设计",(154,58,95)),
 "floor":("slab","slab-envelope","地坪结构板，明确柱墙分缝和楼板真实孔边",(100,128,152)),
 "finish":("finish","finish-build-up-envelope","建筑楼地面完成层，不作为承重结构",(172,128,81)),
 "pile":("foundation","concrete-pile-envelope","精确圆柱桩头局部，保留桩顶真实圆接面",(79,101,140)),
 "pile-cap":("foundation","concrete-envelope","局部独立被保留的群桩承台与筏板接面",(84,113,141)),
 "raft":("slab","concrete-envelope","带实际孔洞的筏板，柱脚着落实体板顶",(99,123,148)),
 "opening":("reference",None,"孔洞或分离范围的闭合边界控制线",(172,48,81)),
 "datum":("reference",None,"±0.000、地下室完成面或净距的量测基准",(157,112,54)),
}
def canon(x):return json.dumps(x,ensure_ascii=False,sort_keys=True,separators=(",",":")).encode()
def sha(x):return hashlib.sha256(x).hexdigest()
def dump(p,x):p.write_text(json.dumps(x,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
def pt(p):return r.Point3d(*p)
def line(seq,closed=False):return r.PolylineCurve([pt(p) for p in ([*seq,seq[0]] if closed else seq)])
def rect(a,b,c,d):return [(a,c),(b,c),(b,d),(a,d)]
def plate(profile,holes,h,origin=(0,0,0),xaxis=(1,0,0),yaxis=(0,1,0)):
    xy=r.Plane.WorldXY()
    g=r.Extrusion.CreateWithPlane(line([(x,y,0) for x,y in profile],True),xy,h,True)
    for H in holes:
        assert g.AddInnerProfile(line([(x,y,0) for x,y in reversed(H)],True))
    b=g.ToBrep(True)
    assert b.Transform(r.Transform.PlaneToPlane(xy,r.Plane(pt(origin),r.Vector3d(*xaxis),r.Vector3d(*yaxis))))
    assert b.IsValid and b.IsSolid
    return b
def q(a,b):
    return dict(state="value",basis="design_assumption",original=[str(a),str(b)],original_unit="mm",
                canonical=[a*1000,b*1000],canonical_unit="um")

class Family:
    def __init__(self,slug):
        self.slug=slug;self.id="tomoai-foundation-"+slug
        self.model=r.File3dm()
        self.model.Settings.ModelUnitSystem=r.UnitSystem.Millimeters
        self.model.Settings.ModelAbsoluteTolerance=.001
        self.layers={};self.members={};self.contacts=[];self.params=[];self.spec={"mode":slug}
    def add(self,k,role,g):
        semantic,material,_,color=ROLES[role]; layer=role.upper().replace("-","_")
        if role not in self.layers:
            l=r.Layer();l.Name=layer;l.Color=(*color,255);self.layers[role]=self.model.Layers.Add(l)
        a=r.ObjectAttributes();a.Name=k;a.LayerIndex=self.layers[role]
        a.Id=uuid5(NAMESPACE_URL,"tomoai:original-foundation:"+self.id+":"+k)
        a.SetUserString("card-component-role",role)
        if material:a.SetUserString("material-role",material)
        uuid=self.model.Objects.Add(g,a);assert uuid.int
        self.members[k]=dict(key=k,selector=dict(kind="archive_object",object_uuid=str(uuid)),role=semantic,
                    declared_layer=layer,card_component_role=role,declared_material_label=material)
    def box(self,k,role,a,b,c,d,e,f):
        g=r.BoundingBox(pt((a,c,e)),pt((b,d,f))).ToBrep()
        assert g.IsValid and g.IsSolid
        self.add(k,role,g)
    def ring(self,k,role,extent,holes,a,b):
        self.add(k,role,plate(rect(*extent),[rect(*hole) for hole in holes],b-a,(0,0,a)))
    def con(self,a,b,af,bf,intent,evidence,n=None):
        c=dict(a=dict(member=a,boundary_label=af),b=dict(member=b,boundary_label=bf),intent=intent,evidence_key=evidence)
        if n is not None:c["source_normal_a_to_b"]=n
        self.contacts.append(c)
    def support(self,a,b,af="top",bf="bottom"):
        self.con(a,b,af,bf,"bearing_transfer","bearing",[0,0,1])
    def touch(self,a,b,ev="levels"):
        self.con(a,b,"top","bottom","intended_touch",ev,[0,0,1])
    def p(self,k,v,a,b,e):
        self.params.append((k,v,a,b,e))
    def floor(self,pfx,area,holes,ffl,finish,slab,membrane,blind):
        a=ffl-finish;b=a-slab;c=b-membrane
        for key,role,l,h in (("floor","floor",b,a),("finish","finish",a,ffl),
            ("membrane","membrane",c,b),("blinding","subfloor-blinding",c-blind,c)):
            self.ring(pfx+key,role,area,holes,l,h)
        for k,j,e in (("blinding","membrane","moisture-layers"),("membrane","floor","moisture-layers"),("floor","finish","levels")):
            self.touch(pfx+k,pfx+j,e)
    def depth(self,k,z,a,b,e="levels"):
        self.p(k+"-depth-below-zero",-z,a,b,e)
    def isolated(self,pad_x=1860,pad_y=1700,ped_x=1000,ped_y=890,depth=1950,bottom_step=345,top_step=340,
                 col_x=450,col_y=430,beam_top_depth=650,beam_h=410,beam_w=370,support_len=220,
                 finish=46,slab=164,membrane=6,blind=90,clear=32):
        Z=-depth; middle=Z+bottom_step; top=middle+top_step; beam_z=-beam_top_depth
        b0=beam_z-beam_h
        self.box("footing-blinding","foundation-blinding",-pad_x/2-90,pad_x/2+90,-pad_y/2-90,pad_y/2+90,Z-blind,Z)
        self.box("lower-step","pad",-pad_x/2,pad_x/2,-pad_y/2,pad_y/2,Z,middle)
        self.box("upper-step","pedestal",-ped_x/2,ped_x/2,-ped_y/2,ped_y/2,middle,top)
        self.touch("footing-blinding","lower-step","moisture-layers")
        self.support("lower-step","upper-step","cast-seat","bottom")
        self.box("column","column",-col_x/2,col_x/2,-col_y/2,col_y/2,top,620)
        self.support("upper-step","column","pedestal-top","column-base")
        self.box("grade-seat","grade-seat",col_x/2,col_x/2+support_len,-beam_w/2,beam_w/2,top,b0)
        self.support("upper-step","grade-seat")
        self.box("grade-beam","grade-beam",col_x/2,3020,-beam_w/2,beam_w/2,b0,beam_z)
        self.support("grade-seat","grade-beam")
        self.con("column","grade-beam","positive-x-column-face","adjacent-beam-end","intended_touch","beam-end",[1,0,0])
        a=(-col_x/2-clear,col_x/2+clear,-col_y/2-clear,col_y/2+clear)
        self.floor("ground-",(-1420,2910,-1130,1130),[a],0,finish,slab,membrane,blind)
        self.add("column-isolation-boundary","opening",line([(x,y,-finish) for x,y in rect(*a)],True))
        self.add("zero","datum",r.LineCurve(pt((-1420,970,0)),pt((2910,970,0))))
        self.con("column","ground-floor","column-edge","through-isolation-edge","clearance_required","opening-and-isolation")
        self.con("column-isolation-boundary","ground-floor","true-boundary-on-structure-top","top-inner-trim",
                 "intended_touch","opening-and-isolation")
        self.con("grade-beam","ground-floor","grade-beam-top","ground-slab-soffit","clearance_required","beam-end",[0,0,1])
        self.spec.update(section_y_mm=0,pad_x_mm=pad_x,pad_y_mm=pad_y,pad_bottom_mm=Z,pad_step_mm=middle,
           pedestal_top_mm=top,col_foot_mm=top,beam_top_mm=beam_z,beam_soffit_mm=b0,beam_seat_mm=support_len,
           floor_finish_mm=0,floor_top_mm=-finish,floor_soffit_mm=-finish-slab,isolation=clear,
           column_opening_mm=a,membrane_mm=membrane,blind_mm=blind)
        for k,v,a,b,e in [("pad-width-x",pad_x,1450,2250,"bearing"),("pad-width-y",pad_y,1300,2150,"bearing"),
            ("pedestal-width-x",ped_x,790,1240,"bearing"),("pedestal-width-y",ped_y,690,1150,"bearing"),
            ("pad-lower-step-height",bottom_step,260,470,"bearing"),("pad-upper-step-height",top_step,260,470,"bearing"),
            ("column-width-x",col_x,350,600,"bearing"),("column-width-y",col_y,340,590,"bearing"),
            ("grade-beam-seat-length",support_len,155,285,"beam-end"),("grade-beam-width",beam_w,290,450,"beam-end"),
            ("grade-beam-depth",beam_h,300,510,"beam-end"),("column-isolation-clear",clear,18,55,"opening-and-isolation")]:
            self.p(k,v,a,b,e)
        self.depth("pad-bottom",Z,1550,2450)
        self.depth("column-foot",top,700,1900)
        self.depth("grade-beam-top",beam_z,420,900,"beam-end")
        self.depth("grade-beam-soffit",b0,720,1410,"beam-end")
        self.floor_params(finish,slab,membrane,blind)
    def strip(self,L=4780,width=1110,depth=1700,foot=355,stem=295,ringw=365,ringh=335,ring_top_depth=325,
              dpc=7,finish=44,slab=174,membrane=6,blind=85,gap=29,portW=290,portH=179,portZ=-1100):
        z=-depth;s0=z+foot;b1=-ring_top_depth;b0=b1-ringh
        self.box("footing-blinding","foundation-blinding",0,L,-width/2-90,width/2+90,z-blind,z)
        self.box("strip-footing","pad",0,L,-width/2,width/2,z,s0)
        self.touch("footing-blinding","strip-footing","moisture-layers")
        x0=L//2-portW/2;x1=x0+portW;z0=portZ;z1=portZ+portH
        hole=rect(x0,x1,z0,z1)
        self.add("foundation-wall","stem-wall",plate(rect(0,L,s0,b0),[hole],stem,(0,stem/2,0),(1,0,0),(0,0,1)))
        self.support("strip-footing","foundation-wall")
        self.box("ring-beam","ring-beam",0,L,-ringw/2,ringw/2,b0,b1)
        self.support("foundation-wall","ring-beam")
        self.box("dpc","dpc",0,L,-stem/2,stem/2,b1,b1+dpc)
        self.box("upper-wall","wall-above",0,L,-stem/2,stem/2,b1+dpc,710)
        self.touch("ring-beam","dpc","moisture-layers")
        self.touch("dpc","upper-wall","moisture-layers")
        self.add("sleeve-edge","opening",line([(x,-stem/2,z_) for x,z_ in hole],True))
        self.con("sleeve-edge","foundation-wall","visible-sleeve-perimeter","through-trim","intended_touch","opening-and-isolation")
        lo=stem/2+gap
        self.floor("left-", (0,L,-1440,-lo),[],0,finish,slab,membrane,blind)
        self.floor("right-",(0,L,lo,1440),[],0,finish,slab,membrane,blind)
        self.add("left-joint-datum","datum",r.LineCurve(pt((0,-lo,-finish)),pt((L,-lo,-finish))))
        self.add("right-joint-datum","datum",r.LineCurve(pt((0,lo,-finish)),pt((L,lo,-finish))))
        for p,n in (("left-",[0,-1,0]),("right-",[0,1,0])):
            self.con("upper-wall",p+"floor","wall-face","independent-floor-edge","clearance_required","opening-and-isolation",n)
        self.add("zero","datum",r.LineCurve(pt((0,1160,0)),pt((L,1160,0))))
        self.spec.update(section_y_mm=0,section_x_mm=L//2,width_mm=width,foot_bottom_mm=z,foot_top_mm=s0,
           stem_mm=stem,ring_top_mm=b1,ring_soffit_mm=b0,ring_width_mm=ringw,dpc_mm=dpc,port_rect=[x0,x1,z0,z1],
           wall_floor_clear_mm=gap,floor_top_mm=-finish,floor_soffit_mm=-finish-slab,floor_finish_mm=0,
           membrane_mm=membrane,blind_mm=blind)
        for k,v,a,b,e in [("strip-width",width,850,1500,"bearing"),("strip-thickness",foot,265,485,"bearing"),
            ("stem-wall-width",stem,230,390,"bearing"),("ring-beam-width",ringw,310,460,"bearing"),
            ("ring-beam-depth",ringh,250,420,"beam-end"),("sleeve-width",portW,170,450,"opening-and-isolation"),
            ("sleeve-height",portH,125,255,"opening-and-isolation"),("floor-wall-separation",gap,18,48,"opening-and-isolation"),
            ("dpc-envelope-thickness",dpc,4,12,"moisture-layers")]:
            self.p(k,v,a,b,e)
        self.depth("strip-base",z,1300,2180);self.depth("ring-beam-top",b1,230,420,"beam-end")
        self.depth("ring-beam-soffit",b0,480,840,"beam-end");self.depth("port-bottom",z0,920,1350,"opening-and-isolation")
        self.floor_params(finish,slab,membrane,blind)
    def raft(self,W=6040,D=4350,basement=3210,finish=60,thick=425,cap_x=2220,cap_y=1870,cap_depth=680,
             pile_d=435,pitch_x=1240,pitch_y=1130,pile_len=760,membrane=7,blind=95,
             col=490,side_clear=22,pit_w=960,pit_l=1150):
        ffl=-basement;top=ffl-finish;bot=top-thick;cap0=bot-cap_depth
        X=1800;Y=2120
        E=(0,W,0,D)
        cap=(X-cap_x/2,X+cap_x/2,Y-cap_y/2,Y+cap_y/2)
        pit=(W-pit_w-655,W-655,970,970+pit_l)
        col_h=(X-col/2-side_clear,X+col/2+side_clear,Y-col/2-side_clear,Y+col/2+side_clear)
        self.ring("raft","raft",E,[pit],bot,top)
        self.ring("floor-finish","finish",E,[pit,col_h],top,ffl)
        self.touch("raft","floor-finish")
        self.ring("underside-membrane","membrane",E,[pit,cap],bot-membrane,bot)
        self.ring("raft-blinding","subfloor-blinding",E,[pit,cap],bot-membrane-blind,bot-membrane)
        self.touch("raft-blinding","underside-membrane","moisture-layers")
        self.touch("underside-membrane","raft","moisture-layers")
        self.box("pile-cap","pile-cap",*cap,cap0,bot)
        self.support("pile-cap","raft","cap-top","local-raft-soffit")
        piles=[]
        for i,sx in enumerate((-1,1)):
            for j,sy in enumerate((-1,1)):
                x=X+sx*pitch_x/2;y=Y+sy*pitch_y/2
                k=f"pile-{i}-{j}"
                B=r.Cylinder(r.Circle(pt((x,y,cap0-pile_len)),pile_d/2),pile_len).ToBrep(True,True)
                assert B.IsValid and B.IsSolid
                self.add(k,"pile",B);piles.append([k,x,y])
                self.support(k,"pile-cap","circular-pile-head","cap-soffit")
        self.box("basement-column","column",X-col/2,X+col/2,Y-col/2,Y+col/2,top,ffl+645)
        self.support("raft","basement-column","local-raft-top","column-foot")
        self.add("pit-opening","opening",line([(x,y,top) for x,y in rect(*pit)],True))
        self.add("finish-isolation","opening",line([(x,y,ffl) for x,y in rect(*col_h)],True))
        self.add("cap-footprint","opening",line([(x,y,bot) for x,y in rect(*cap)],True))
        self.add("project-zero","datum",r.LineCurve(pt((0,D-220,0)),pt((W,D-220,0))))
        self.add("basement-ffl","datum",r.LineCurve(pt((0,D-340,ffl)),pt((W,D-340,ffl))))
        self.con("pit-opening","raft","hole-boundary","top-true-trim","intended_touch","opening-and-isolation")
        self.con("finish-isolation","floor-finish","column-clearance-line","finish-cutout","intended_touch","opening-and-isolation")
        self.con("basement-column","floor-finish","column-side","isolated-finish-cut","clearance_required","opening-and-isolation")
        self.con("cap-footprint","underside-membrane","cap-boundary","unresolved-cap-penetration","intended_touch","moisture-layers")
        self.spec.update(floor_finish_mm=ffl,floor_top_mm=top,floor_soffit_mm=bot,cap_top_mm=bot,cap_bottom_mm=cap0,
           cap_rect=cap,pit_rect=pit,column_clearance_rect=col_h,membrane_mm=membrane,blind_mm=blind,piles=piles,pile_d_mm=pile_d,
           pile_len_mm=pile_len,pile_pitch_x_mm=pitch_x,pile_pitch_y_mm=pitch_y,section_y_mm=Y-pitch_y/2,section_alt_y_mm=Y,
           column_core=[X,Y],side_clear_mm=side_clear)
        for k,v,a,b,e in [("cap-plan-x",cap_x,1810,2670,"bearing"),("cap-plan-y",cap_y,1510,2300,"bearing"),
            ("pile-cap-depth",cap_depth,510,890,"bearing"),("pile-diameter",pile_d,335,565,"bearing"),
            ("pile-x-spacing",pitch_x,960,1560,"bearing"),("pile-y-spacing",pitch_y,850,1460,"bearing"),
            ("illustrated-pile-length",pile_len,550,1080,"bearing"),("pit-opening-width",pit_w,720,1250,"opening-and-isolation"),
            ("pit-opening-length",pit_l,850,1450,"opening-and-isolation"),("finish-column-clear",side_clear,12,35,"opening-and-isolation")]:
            self.p(k,v,a,b,e)
        self.depth("basement-ffl",ffl,2600,3970);self.depth("raft-structure-top",top,2640,4045)
        self.depth("cap-top",bot,2960,4565);self.depth("cap-bottom",cap0,3470,5455)
        self.floor_params(finish,thick,membrane,blind)
    def floor_params(self,finish,slab,membrane,blind):
        for k,v,a,b,e in [("finish-build-up",finish,25,85,"levels"),("structural-floor-depth",slab,120,530,"levels"),
            ("ffl-to-structure-soffit",finish+slab,145,605,"levels"),
            ("membrane-envelope-thickness",membrane,3,11,"moisture-layers"),("blinding-thickness",blind,60,130,"moisture-layers")]:
            self.p(k,v,a,b,e)
    def card(self):
        title=TITLE[self.slug][0]
        conditions={
          "stepped-pad":["柱脚位于承台上阶；地梁靠柱端坐在从上阶抬起的实心端座，梁侧与柱侧贴合，远端未设计。",
                         "±0.000 首层完成地坪、结构地坪及基底是不同平面；柱外围是真实隔离孔。"],
          "wall-strip":["条基连续承托墙身，基础墙与圈梁有真实水平面承托；墙上的防潮层区分为非承载能力声明。",
                        "预留套口穿过基础墙，不穿圈梁；两侧地坪与墙之间的边界为分离净隙。"],
          "piled-raft":["四个精确圆桩顶通过局部承台与筏板底贴合；地下室层地面相对项目 ±0.000 具有负标高。",
                        "筏板真实邻近底板坑口与承台分开；防潮、垫层在承台周围与坑口处切止。"],
        }[self.slug]
        keys={"pad":["pad-width-x","pad-width-y","pad-lower-step-height","pad-bottom-depth-below-zero","strip-width","strip-thickness","strip-base-depth-below-zero"],
          "pedestal":["pedestal-width-x","pedestal-width-y","pad-upper-step-height"],"column":["column-width-x","column-width-y","column-foot-depth-below-zero"],
          "grade-seat":["grade-beam-seat-length"],"grade-beam":["grade-beam-top-depth-below-zero","grade-beam-soffit-depth-below-zero","grade-beam-width","grade-beam-depth"],
          "stem-wall":["stem-wall-width","sleeve-width","sleeve-height","port-bottom-depth-below-zero"],
          "ring-beam":["ring-beam-width","ring-beam-depth","ring-beam-top-depth-below-zero","ring-beam-soffit-depth-below-zero"],
          "dpc":["dpc-envelope-thickness"],"floor":["structural-floor-depth","ffl-to-structure-soffit"],
          "raft":["structural-floor-depth","ffl-to-structure-soffit","raft-structure-top-depth-below-zero"],
          "finish":["finish-build-up","basement-ffl-depth-below-zero"],"membrane":["membrane-envelope-thickness"],
          "subfloor-blinding":["blinding-thickness"],"pile-cap":["cap-plan-x","cap-plan-y","pile-cap-depth","cap-top-depth-below-zero","cap-bottom-depth-below-zero"],
          "pile":["pile-diameter","pile-x-spacing","pile-y-spacing","illustrated-pile-length"],
          "opening":["column-isolation-clear","finish-column-clear","pit-opening-width","pit-opening-length","floor-wall-separation"]}
        roles=list(dict.fromkeys(m["card_component_role"] for m in self.members.values()))
        comps=[]
        for k in roles:
            p=[]
            for key,_,a,b,_ in self.params:
                if key not in keys.get(k,[]):continue
                # Local card elevations are signed; strict sidecar ranges express positive depths.
                if key.endswith("-depth-below-zero"):
                    p.append(dict(key=key.removesuffix("-depth-below-zero")+"-signed-z",quantity=q(-b,-a)))
                else:p.append(dict(key=key,quantity=q(a,b)))
            comps.append(dict(role=k,material=ROLES[k][1] or "非实体控制线",profile=ROLES[k][2],parameters=p))
        kinds=dict(bearing_transfer="support",intended_touch="abutment",clearance_required="clearance")
        names={"bearing":"实际水平承托面正面积，不代表受力验算","levels":"建筑完成、结构顶、结构底分置",
            "moisture-layers":"防潮或找平界面；不表示项目防水体系","beam-end":"地梁、圈梁与墙柱端头几何界面",
            "opening-and-isolation":"真实孔洞/隔离净距与切边"}
        relations=[];seen=set()
        for c in self.contacts:
            a,b=[self.members[c[j]["member"]]["card_component_role"] for j in ("a","b")]
            e=c["evidence_key"];k=kinds[c["intent"]]
            if a==b or (a,b,k,e) in seen: continue
            seen.add((a,b,k,e))
            relations.append(dict(from_role=a,to_role=b,kind=k,contact_face=names[e],
               datum="项目 ±0.000 与楼地面、结构面正负标高均分开",normal=c.get("source_normal_a_to_b"),
               connection_type=None,gap_or_offset=None,alternate_set=e))
        return dict(card_id=self.id,title=title,system="structure",assembly_type="foundation-"+self.slug,
            tags=["基础","foundation","负标高","防潮","承托"]+(["筏板","承台","桩"] if self.slug=="piled-raft" else
                  ["圈梁","条形基础"] if self.slug=="wall-strip" else ["独立基础","地梁","柱脚"]),
            source=dict(authors=["TOMOAI"],book_title="TOMOAI Architectural Parametric Assemblies",edition="原创参考例 v1",
                year=None,publisher=None,isbn=None,printed_page="原创稿未分页："+self.slug,pdf_page_index=None,pdf_sha256=None,
                figure_detail_id=self.slug,citation="本库原创通用构造与几何，无外部资料。"),
            application=dict(typologies=[title],materials=["基础与混凝土结构包络","找平、防潮和完成层包络"],
              orientation="毫米右手坐标，Z 向上；项目 ±0.000 不等于地下室完成面。",
              conditions=conditions+["表中区间均为该例的再生参考，不作荷载、土体、抗浮和地基规定。"],
              exclusions=["不作为工程开挖、地基承载、桩长、锚固、配筋、防水或耐久性设计。"]),
            components=comps,relations=relations,modeling_strategy=dict(
                operations=["profile","extrude","compose_prototype","blueprint_parameter","section_inspection"],
                reuse="调节平面尺寸、负标高、承座和地坪时联动真实孔边、结构面/完成面、梁端与防潮节点。",
                construction_order=roles,inspection_views=["轴测看结构与楼地面分层","关键剖面看真实接触、预留口及基层标高"]),
            verification=dict(probes=["bearing_area","interface_area","material_or_void","section","support_path"],
                geometric_limits=["正负标高、基底与垫层底、结构板顶/底和地坪完成面不能互用。",
                    "桩承台或条基的示意支承面积仅为实测几何联系，不验证土承载或结构强度。"],
                qualified_review=["专业复核地勘、地下水、基础承载、受力、配筋、锚固及实际防水风控。"]),
            limitations=["全部例件原创且非工程测绘或验算。","工程未定锚筋、地基、工序接缝和产品层要求。"])
    def write(self,out):
        d=out/"models"/self.id;d.mkdir(parents=True,exist_ok=True);p=d/(self.id+".3dm")
        assert self.model.Write(str(p),8)
        raw=p.read_bytes();card=self.card()
        L=dict(schema="tomoai.construction-cad-sidecar/1",card_id=self.id,card_canonical_sha256=sha(canon(card)),
           asset=dict(asset_id=self.id+"-v1",source_sha256=sha(raw),source_bytes=len(raw),format="native3dm",declared_units="mm",
              origin="independently_authored"),frame=dict(signed_axes=[1,2,3],datum_um=[0,0,0]),
           members=list(self.members.values()),contacts=self.contacts,
           parameters=[dict(key=k,value_um=v*1000,allowed_um=[a*1000,b*1000],basis="caller_design_assumption",evidence_key=e)
                       for k,v,a,b,e in self.params],evidence_keys=sorted({x[-1] for x in self.params}|{c["evidence_key"] for c in self.contacts}))
        dump(p.with_suffix(".link.json"),L)
        return card,self.spec

def main():
    ap=argparse.ArgumentParser()
    ap.add_argument("--output",type=Path,default=ROOT);ap.add_argument("--overrides",type=Path)
    args=ap.parse_args();variant=json.loads(args.overrides.read_text(encoding="utf-8")) if args.overrides else {}
    cards=[];sp={}
    for k,fn in zip(TITLE,(Family.isolated,Family.strip,Family.raft)):
        f=Family(k);fn(f,**variant.get(k,{}));c,v=f.write(args.output);cards.append(c);sp[f.id]=v
    (args.output/CARDS).write_bytes(b"".join(canon(c)+b"\n" for c in cards))
    dump(args.output/"fixtures.json",sp)
if __name__=="__main__":main()
