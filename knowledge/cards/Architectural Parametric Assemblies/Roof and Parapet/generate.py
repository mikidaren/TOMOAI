"""Original TOMOAI roof, gable and roof-access editable geometric recipes."""
import argparse
import hashlib
import json
from pathlib import Path
from uuid import uuid5,NAMESPACE_URL
import rhino3dm as r

ROOT=Path(__file__).resolve().parent
CARDS="cards-01.jsonl"
TITLE={"flat-parapet":("平屋面分层找坡、女儿墙压顶与泛水","Flat roof fall, parapet and upturned flashing"),
       "asymmetric-gable":("异坡双坡屋面、屋脊梁与山墙闭合","Asymmetric gable: ridge beam and gable closure"),
       "access-attic":("屋面楼梯间入口、门槛与闷顶层洞口","Roof access enclosure and attic opening")}
ROLE={
 "deck":("slab","concrete-envelope","独立精确结构板，可能含真实截面洞口",(77,104,134)),
 "insulation":("insulation","insulation-envelope","保温层构造包络，非选型或热工计算",(204,174,115)),
 "fall":("finish","screed-envelope","从高到低的找坡楔层，厚度可变",(184,146,89)),
 "waterproofing":("seal","waterproofing-envelope","防水几何包络和竖向泛水回折",(166,57,84)),
 "weather-finish":("finish","roof-finish-envelope","建筑屋面完成层外包络",(123,123,144)),
 "edge-beam":("beam","concrete-envelope","边梁与屋面板承托界面",(62,77,102)),
 "parapet":("wall","concrete-envelope","女儿墙竖向实体，靠屋面侧承泛水",(116,129,147)),
 "coping":("head","cap-envelope","压顶带出挑及坡向，不代替滴水槽施工",(155,113,64)),
 "gable-wall":("wall","wall-substrate","异坡山墙沿斜板底收口；梁窝保持洞边净空",(141,125,149)),
 "ridge-beam":("beam","concrete-envelope","屋脊梁水平顶席；另用楔座接斜板",(78,70,110)),
 "seat":("slab","bearing-adapter-envelope","独立楔座，仿真水平梁顶与斜结构底板贴面",(164,118,84)),
 "ridge-cover":("head","ridge-flashing-envelope","两坡精确折线闭合的屋脊罩",(142,78,110)),
 "access-wall":("wall","wall-substrate","屋面楼梯间/机房局部墙体",(147,129,135)),
 "access-cap":("slab","concrete-envelope","机房/楼梯间顶部结构参考板",(83,108,130)),
 "door-head":("head","lintel-envelope","出入口过梁；在左右墙留真实端座",(104,97,132)),
 "threshold":("sill","threshold-envelope","屋面出入口门槛结构与完成高差包络",(174,119,68)),
 "landing-finish":("finish","raised-landing-envelope","与门槛齐平的内侧休息平台完成层",(183,140,95)),
 "trimmer":("beam","concrete-envelope","真实板洞两侧下托边梁",(74,91,121)),
 "attic-ceiling":("finish","ceiling-envelope","下方闷顶/吊顶几何圈梁，洞口不填面",(130,139,151)),
 "opening":("reference",None,"屋面板洞、闷顶洞或出入口净边，不是实体",(172,44,76)),
 "datum":("reference",None,"结构或完成面标高控制线和屋脊控制线",(153,109,53)),
}
def canonical(x): return json.dumps(x,ensure_ascii=False,separators=(",",":"),sort_keys=True).encode()
def sha(x): return hashlib.sha256(x).hexdigest()
def dump(p,x): p.write_text(json.dumps(x,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
def pt(x): return r.Point3d(*x)
def pl(v,closed=False): return r.PolylineCurve([pt(x) for x in ([*v,v[0]] if closed else v)])
def rect(x0,x1,y0,y1,z0,z1):
    return r.BoundingBox(pt((x0,y0,z0)),pt((x1,y1,z1))).ToBrep()
def solid(v,height,origin=(0,0,0),x=(1,0,0),y=(0,1,0),hole=None):
    xy=r.Plane.WorldXY(); profile=pl([(a,b,0) for a,b in v],True)
    ext=r.Extrusion.CreateWithPlane(profile,xy,height,True)
    if hole is not None:
        assert ext.AddInnerProfile(pl([(a,b,0) for a,b in reversed(hole)],True))
    g=ext.ToBrep(True)
    target=r.Plane(pt(origin),r.Vector3d(*x),r.Vector3d(*y))
    assert g.Transform(r.Transform.PlaneToPlane(xy,target)) and g.IsValid and g.IsSolid
    return g
def xyrect(a,b,c,d): return [(a,c),(b,c),(b,d),(a,d)]
def shift(v,z): return [(x,y+z) for x,y in v]
def polyxz(v,y0,y1): return solid(v,y1-y0,(0,y1,0),(1,0,0),(0,0,1))
def ring(outer,hole,z0,z1): return solid(xyrect(*outer),z1-z0,(0,0,z0),hole=xyrect(*hole))
def qty(l,h):
    return dict(state="value",basis="design_assumption",original=[str(l),str(h)],original_unit="mm",
                canonical=[l*1000,h*1000],canonical_unit="um")

class Family:
    def __init__(self,slug):
        self.slug=slug; self.id="tomoai-roof-"+slug
        self.model=r.File3dm()
        self.model.Settings.ModelUnitSystem=r.UnitSystem.Millimeters
        self.model.Settings.ModelAbsoluteTolerance=.001
        self.layers={};self.members={};self.contacts=[];self.params=[];self.spec={"mode":slug}
    def add(self,k,role,g):
        semantic,material,_,color=ROLE[role]
        layer=role.upper().replace("-","_")
        if role not in self.layers:
            L=r.Layer();L.Name=layer;L.Color=(*color,255);self.layers[role]=self.model.Layers.Add(L)
        a=r.ObjectAttributes();a.Name=k;a.LayerIndex=self.layers[role]
        a.Id=uuid5(NAMESPACE_URL,"tomoai:original-roof:"+self.id+":"+k)
        a.SetUserString("card-component-role",role)
        if material:a.SetUserString("material-role",material)
        uid=self.model.Objects.Add(g,a)
        assert uid.int
        self.members[k]=dict(key=k,selector=dict(kind="archive_object",object_uuid=str(uid)),declared_layer=layer,
                             card_component_role=role,role=semantic,declared_material_label=material)
    def box(self,k,role,*bounds):
        g=rect(*bounds);assert g.IsValid and g.IsSolid;self.add(k,role,g)
    def wedge(self,k,role,x0,x1,z0,z1,t,y0,y1):
        lo=[(x0,z0),(x1,z1)];self.add(k,role,polyxz(lo+list(reversed(shift(lo,t))),y0,y1))
    def con(self,a,b,af,bf,intent,evidence,n=None):
        row=dict(a=dict(member=a,boundary_label=af),b=dict(member=b,boundary_label=bf),intent=intent,evidence_key=evidence)
        if n is not None: row["source_normal_a_to_b"]=n
        self.contacts.append(row)
    def support(self,a,b,af="top",bf="underside"):
        self.con(a,b,af,bf,"bearing_transfer","bearing",[0,0,1])
    def p(self,k,v,l,h,e):self.params.append((k,v,l,h,e))
    def flat(self,L=4200,Y=2950,slab=220,wall=200,parapet=980,beam=285,overhang=45,
             insulation=115,hi=96,lo=35,m=5,wear=40,upturn=205,coping=55):
        self.box("deck","deck",0,L,0,Y,-slab,0)
        self.box("edge-beam","edge-beam",0,wall+135,0,Y,-slab-beam,-slab)
        self.support("edge-beam","deck")
        self.box("parapet","parapet",0,wall,0,Y,0,parapet)
        self.support("deck","parapet")
        self.add("coping","coping",polyxz([(-overhang,parapet),(wall+overhang,parapet),
                    (wall+overhang,parapet+coping-9),(-overhang,parapet+coping)],0,Y))
        self.support("parapet","coping")
        self.box("insulation","insulation",wall,L,0,Y,0,insulation)
        self.con("deck","insulation","top","bottom","intended_touch","roof-layers",[0,0,1])
        hz=insulation+hi;lz=insulation+lo
        z=lambda x: hz-(hz-lz)*(x-wall)/(L-wall)
        self.add("tapered-screed","fall",polyxz([(wall,insulation),(L,insulation),(L,lz),(wall,hz)],0,Y))
        self.con("insulation","tapered-screed","top","bottom","intended_touch","roof-layers",[0,0,1])
        ret=wall+m;retf=z(ret)+m
        self.add("folded-membrane","waterproofing",polyxz([(wall,hz),(L,lz),(L,lz+m),(ret,retf),
                    (ret,hz+upturn),(wall,hz+upturn)],0,Y))
        self.con("tapered-screed","folded-membrane","slope-top","slope-underside","intended_touch","roof-layers")
        self.con("parapet","folded-membrane","inside-vertical-face","upturn-back","intended_touch","flash-return",[1,0,0])
        self.wedge("surface-finish","weather-finish",ret,L,retf,lz+m,wear,0,Y)
        self.con("folded-membrane","surface-finish","sloping-face","underside","intended_touch","roof-layers")
        self.con("folded-membrane","surface-finish","upturn-front","edge-threshold","intended_touch","flash-return",[1,0,0])
        self.con("coping","folded-membrane","underside","upturn-top","clearance_required","flash-return")
        self.add("runoff-reference","datum",r.LineCurve(pt((ret,Y/2,retf+wear)),pt((L,Y/2,lz+m+wear))))
        high=retf+wear; low=lz+m+wear
        self.spec.update(width_mm=L,length_mm=Y,wall_mm=wall,structural_depth_mm=slab,insulation_mm=insulation,
          membrane_mm=m,finish_mm=wear,screed_high_mm=hi,screed_low_mm=lo,parapet_top_mm=parapet,return_height_mm=upturn,
          coping_overhang_mm=overhang,finish_high_mm=high,finish_low_mm=low,section_y_mm=Y/2)
        for k,v,l,h,e in [("roof-run",L-wall,3200,5200,"roof-layers"),("roof-slab-depth",slab,165,270,"roof-layers"),
            ("insulation-layer",insulation,75,160,"roof-layers"),("screed-high",hi,60,125,"roof-layers"),("screed-low",lo,22,55,"roof-layers"),
            ("finish-layer",wear,25,60,"roof-layers"),("membrane-envelope-thickness",m,3,8,"roof-layers"),
            ("finish-high-above-structure-top",high,150,355,"roof-layers"),("finish-low-above-structure-top",low,100,285,"roof-layers"),
            ("finish-high-above-soffit",high+slab,315,625,"roof-layers"),("finish-low-above-soffit",low+slab,265,555,"roof-layers"),
            ("parapet-above-high-finish",parapet-high,520,1000,"flash-return"),("flash-upturn",upturn,150,275,"flash-return"),
            ("coping-overhang",overhang,30,70,"flash-return"),("edge-bearing-width",wall+135,270,430,"bearing")]:
            self.p(k,v,l,h,e)
    def gable(self,left=2700,right=3500,lrise=1060,rrise=880,left_level=2900,Y=5200,
              overhang=440,slab=180,insulation=105,cover=38,seatw=240,seat_t=45,beam_depth=295,wall_t=185,fin=125):
        R=left+right; ridge=left_level+lrise
        Lf=lambda x: ridge+lrise*(x-left)/left
        Rf=lambda x: ridge-rrise*(x-left)/right
        t=slab; layers=insulation+cover
        for token,x0,x1,e in (("west",-overhang,left,Lf),("east",left,R+overhang,Rf)):
            self.wedge(token+"-slab","deck",x0,x1,e(x0)-t,e(x1)-t,t,-fin,Y+fin)
            self.wedge(token+"-insulation","insulation",x0,x1,e(x0),e(x1),insulation,-fin,Y+fin)
            self.wedge(token+"-finish","weather-finish",x0,x1,e(x0)+insulation,e(x1)+insulation,cover,-fin,Y+fin)
            self.con(token+"-slab",token+"-insulation","slope-top","underside","intended_touch","roof-layers")
            self.con(token+"-insulation",token+"-finish","slope-top","underside","intended_touch","roof-layers")
        self.con("west-slab","east-slab","ridge-vertical-face","ridge-vertical-face","intended_touch","ridge-interface",[1,0,0])
        w=160;x0=left-w;x1=left+w
        crown=[(x0,Lf(x0)+layers),(left,ridge+layers),(x1,Rf(x1)+layers)]
        self.add("ridge-cover","ridge-cover",polyxz(crown+list(reversed(shift(crown,16))),-fin,Y+fin))
        self.con("west-finish","ridge-cover","ridge-side-finish","west-flange-underside","intended_touch","ridge-interface")
        self.con("east-finish","ridge-cover","ridge-side-finish","east-flange-underside","intended_touch","ridge-interface")
        self.add("ridge-line","datum",r.LineCurve(pt((left,-fin,ridge)),pt((left,Y+fin,ridge))))
        half=seatw/2; side=[]
        ridge_base=min(Lf(left-half),Rf(left+half))-t-seat_t
        ridge_bottom=ridge_base-beam_depth
        self.box("ridge-beam","ridge-beam",left-half,left+half,0,Y,ridge_bottom,ridge_base)
        for token,a,b,e in (("ridge-west",left-half,left,Lf),("ridge-east",left,left+half,Rf)):
            self.add(token+"-seat","seat",polyxz([(a,ridge_base),(b,ridge_base),(b,e(b)-t),(a,e(a)-t)],0,Y))
            self.support("ridge-beam",token+"-seat")
            self.con(token+"-seat",token.split("-")[-1]+"-slab","wedge-top","sloped-underside","intended_touch","ridge-interface")
        for token,a,b,e in (("west",0,seatw,Lf),("east",R-seatw,R,Rf)):
            z=min(e(a),e(b))-t-seat_t;low=z-beam_depth
            self.box(token+"-wall","gable-wall",a,b,0,Y,0,low)
            self.box(token+"-eave-beam","edge-beam",a,b,0,Y,low,z)
            self.add(token+"-eave-seat","seat",polyxz([(a,z),(b,z),(b,e(b)-t),(a,e(a)-t)],0,Y))
            self.support(token+"-wall",token+"-eave-beam")
            self.support(token+"-eave-beam",token+"-eave-seat")
            self.con(token+"-eave-seat",token+"-slab","wedge-top","sloped-underside","intended_touch","ridge-interface")
            side.append((a,b,z))
        x0=seatw;x1=R-seatw
        floor=[(x0,0),(x1,0),(x1,Rf(x1)-t),(left+half,Rf(left+half)-t),
             (left+half,ridge_bottom),(left-half,ridge_bottom),(left-half,Lf(left-half)-t),(x0,Lf(x0)-t)]
        for key,y0,y1 in (("front-gable",0,wall_t),("rear-gable",Y-wall_t,Y)):
            self.add(key,"gable-wall",polyxz(floor,y0,y1))
            self.support(key,"ridge-beam","ridge-pocket-seat","bottom")
            self.con(key,"west-slab","west-slope-closure","soffit","intended_touch","gable-closure")
            self.con(key,"east-slab","east-slope-closure","soffit","intended_touch","gable-closure")
        self.spec.update(left_run_mm=left,right_run_mm=right,left_rise_mm=lrise,right_rise_mm=rrise,left_eave_wall_top_mm=left_level,
          right_eave_wall_top_mm=Rf(R),ridge_top_mm=ridge,ridge_beam_bottom_mm=ridge_bottom,seat_mm=seatw,
          eave_overhang_mm=overhang,fin_overhang_mm=fin,width_mm=R,length_mm=Y,soffit_vertical_offset_mm=slab,
          finish_above_structural_top_mm=layers,section_y_mm=wall_t/2)
        for k,v,l,h,e in [("left-run",left,2200,3600,"ridge-interface"),("right-run",right,2400,4100,"ridge-interface"),
            ("left-rise",lrise,660,1450,"ridge-interface"),("right-rise",rrise,560,1300,"ridge-interface"),
            ("eave-overhang",overhang,270,650,"gable-closure"),("gable-verge-overhang",fin,80,230,"gable-closure"),
            ("ridge-seat-width",seatw,175,330,"bearing"),("roof-slab-vertical-depth",slab,140,250,"roof-layers"),
            ("finish-above-structure-top",layers,90,220,"roof-layers"),("finish-above-structure-soffit",layers+slab,230,470,"roof-layers")]:
            self.p(k,v,l,h,e)
    def access(self,W=5900,D=4800,x0=1710,U=1840,y0=1260,inside=2280,landing=910,
               slab=220,finish=148,door_width=970,up=36,wall=180,headroom=2060,ceiling_drop=510):
        x1=x0+U;y1=y0+inside;h0=y0+landing;h1=y1
        E=(0,W,0,D);hole=(x0,x1,h0,h1);shell=(x0-wall,x1+wall,y0-wall,y1+wall)
        za=finish+up; head=za+headroom; top=head+260
        inner_frame=(x0,x1,y0,h0)
        self.add("deck","deck",ring(E,hole,-slab,0))
        # Insulation and roof finish stop at enclosure outside face. The
        # structural opening is smaller: the lower landing is kept solid.
        self.add("roof-insulation","insulation",ring(E,shell,0,finish-38))
        self.add("roof-finish","weather-finish",ring(E,shell,finish-38,finish))
        self.con("deck","roof-insulation","structural-top-outside-enclosure","insulation-bottom","intended_touch","roof-layers",[0,0,1])
        self.con("roof-insulation","roof-finish","top","bottom","intended_touch","roof-layers",[0,0,1])
        self.add("attic-ceiling","attic-ceiling",ring(E,hole,-ceiling_drop-48,-ceiling_drop))
        self.con("attic-ceiling","deck","ceiling-surface","roof-soffit","clearance_required","opening-edge",[0,0,1])
        for t,xlo,xhi in (("west",x0-wall,x0),("east",x1,x1+wall)):
            k=t+"-opening-trimmer"
            self.box(k,"trimmer",xlo,xhi,h0,h1,-slab-240,-slab)
            self.support(k,"deck","top","opening-edge-soffit-"+t)
            self.box(t+"-enclosure-wall","access-wall",xlo,xhi,y0,y1,0,top)
            self.support("deck",t+"-enclosure-wall","ring-top","bottom")
        self.box("back-enclosure-wall","access-wall",x0-wall,x1+wall,y1,y1+wall,0,top)
        self.support("deck","back-enclosure-wall","ring-top","bottom")
        d0=x0+(U-door_width)//2;d1=d0+door_width; seat=145
        for token,a,b in (("left",x0-wall,d0),("right",d1,x1+wall)):
            k="door-"+token+"-wall"
            self.box(k,"access-wall",a,b,y0-wall,y0,0,head)
            self.support("deck",k,"entry-ring-top","bottom")
            self.support(k,"door-lintel")
        self.box("door-lintel","door-head",d0-seat,d1+seat,y0-wall,y0,head,head+180)
        self.box("above-door-wall","access-wall",x0-wall,x1+wall,y0-wall,y0,head+180,top)
        self.support("door-lintel","above-door-wall")
        self.box("threshold","threshold",d0,d1,y0-wall,y0,0,za)
        self.support("deck","threshold","solid-entry-strip","bottom")
        self.box("inner-landing","landing-finish",*inner_frame,0,za)
        self.support("deck","inner-landing","solid-entry-strip","bottom")
        self.con("threshold","inner-landing","inner-end-face","approach-face","intended_touch","entry-level",[0,1,0])
        self.con("roof-finish","threshold","outer-finish-cut","threshold-front","intended_touch","entry-level",[0,1,0])
        self.box("machine-room-cap","access-cap",x0-wall,x1+wall,y0-wall,y1+wall,top,top+170)
        for k in ("west-enclosure-wall","east-enclosure-wall","back-enclosure-wall","above-door-wall"):
            self.support(k,"machine-room-cap")
        for k,z in (("roof-opening",0),("attic-opening",-ceiling_drop)):
            self.add(k,"opening",pl([(x,y,z) for x,y in xyrect(*hole)],True))
        self.add("entry-opening","opening",pl([(d0,y0-wall,za),(d1,y0-wall,za),(d1,y0-wall,head),(d0,y0-wall,head)],True))
        for A,B,L,R0 in (("roof-opening","deck","roof-shaft-perimeter","inner-trim-top"),
                        ("attic-opening","attic-ceiling","attic-shaft-perimeter","inner-trim-top"),
                        ("entry-opening","door-lintel","entry-head-line","lintel-soffit"),
                        ("entry-opening","threshold","entry-bottom-line","threshold-top")):
            self.con(A,B,L,R0,"intended_touch","opening-edge")
        self.spec.update(width_mm=W,length_mm=D,hole_mm=hole,structural_depth_mm=slab,roof_finish_mm=finish,
           threshold_mm=za,threshold_above_roof_mm=up,door_height_mm=headroom,door_width_mm=door_width,
           ceiling_drop_mm=ceiling_drop,landing_depth_mm=landing,room_top_mm=top,section_x_mm=(d0+d1)/2,
           doorway_mm=[d0,d1,y0-wall,y0],landing_mm=inner_frame)
        for k,v,l,h,e in [("roof-slab-depth",slab,170,275,"roof-layers"),("roof-finish-offset",finish,110,220,"roof-layers"),
            ("roof-finish-to-structural-soffit",finish+slab,280,495,"roof-layers"),
            ("threshold-rise-above-roof",up,20,65,"entry-level"),("raised-landing-level",za,130,285,"entry-level"),
            ("entry-rough-width",door_width,790,1220,"entry-level"),("entry-clear-headroom",headroom,1920,2280,"entry-level"),
            ("roof-opening-width",U,1450,2250,"opening-edge"),("roof-opening-length",h1-h0,1000,1800,"opening-edge"),
            ("solid-landing-depth",landing,800,1220,"entry-level"),("attic-ceiling-drop",ceiling_drop,410,650,"opening-edge")]:
            self.p(k,v,l,h,e)
    def card(self):
        title=TITLE[self.slug][0]
        specific={
          "flat-parapet":["平屋面结构顶水平；保温层、由高向低的找坡、防水回折和完成层分别可编辑。",
                         "泛水包络连续翻至女儿墙内侧；压顶独立出挑，高低完成区分别记录层差。"],
          "asymmetric-gable":["双坡分别给定水平投影与竖向起坡量；共用屋脊线，两侧檐部标高由不同坡度自然联动。",
                         "山墙顶边跟随屋面底，屋脊梁梁窝保留；水平梁顶楔座承托，斜板和楔面实际贴合。"],
          "access-attic":["真正结构板、闷顶层开孔与机房外部装修开孔分开；屋面门内保留实体平台，避免越过门槛即落入洞口。",
                         "门槛从屋面完成面测量；过梁底仍是净高控制。洞边梁托于板底而不穿越洞口。"],
        }[self.slug]
        keyed={
          "deck":["roof-run","roof-slab-depth","roof-slab-vertical-depth"],
          "insulation":["insulation-layer"],"fall":["screed-high","screed-low"],"weather-finish":["finish-layer",
             "finish-high-above-structure-top","finish-low-above-structure-top","finish-high-above-soffit","finish-low-above-soffit",
             "finish-above-structure-top","finish-above-structure-soffit","roof-finish-offset","roof-finish-to-structural-soffit"],
          "waterproofing":["membrane-envelope-thickness","flash-upturn"],"coping":["coping-overhang"],
          "parapet":["parapet-above-high-finish"],"edge-beam":["edge-bearing-width"],"ridge-cover":["left-run","right-run","left-rise","right-rise"],
          "seat":["ridge-seat-width"],"gable-wall":["eave-overhang","gable-verge-overhang"],"threshold":["threshold-rise-above-roof","entry-rough-width"],
          "door-head":["entry-clear-headroom"],"landing-finish":["raised-landing-level","solid-landing-depth"],
          "opening":["roof-opening-width","roof-opening-length"],"attic-ceiling":["attic-ceiling-drop"]}
        roles=list(dict.fromkeys(m["card_component_role"] for m in self.members.values()))
        comp=[dict(role=k,material=ROLE[k][1] or "非实体控制",profile=ROLE[k][2],
          parameters=[dict(key=p,quantity=qty(l,h)) for p,_,l,h,_ in self.params if p in keyed.get(k,[])]) for k in roles]
        like={"bearing":"真实的水平承托面，承压和锚固另验","roof-layers":"结构、保温、找坡、防水和覆面分层",
              "flash-return":"泛水回折贴女儿墙，压顶与泛水高度分别控制","ridge-interface":"斜楔座及屋脊精确坡接",
              "gable-closure":"斜屋面底面与山墙封口保留梁窝","entry-level":"外部完成面、室内平台、门槛和过梁各自定位",
              "opening-edge":"孔洞真实边和机房入口控制边"}
        kinds=dict(bearing_transfer="support",intended_touch="abutment",clearance_required="clearance")
        rel=[];seen=set()
        for c in self.contacts:
            a,b=[self.members[c[k]["member"]]["card_component_role"] for k in ("a","b")]
            ev=c["evidence_key"];kind=kinds[c["intent"]]
            if a==b or (a,b,kind,ev) in seen: continue
            seen.add((a,b,kind,ev))
            rel.append(dict(from_role=a,to_role=b,kind=kind,contact_face=like[ev],
                 datum="结构顶、结构底、建筑完成面及洞口净边分开",normal=c.get("source_normal_a_to_b"),
                 connection_type=None,gap_or_offset=None,alternate_set=ev))
        return dict(card_id=self.id,title=title,system="enclosure",assembly_type="roof-"+self.slug,
            tags=["屋面","roof","结构标高","完成层"]+(["女儿墙","泛水"] if self.slug=="flat-parapet" else
              ["屋脊","挑檐","山墙"] if self.slug=="asymmetric-gable" else ["机房","楼梯间","洞口","闷顶"]),
            source=dict(authors=["TOMOAI"],book_title="TOMOAI Architectural Parametric Assemblies",edition="原创参考例 v1",
                year=None,publisher=None,isbn=None,printed_page="原创稿未分页："+self.slug,pdf_page_index=None,pdf_sha256=None,
                figure_detail_id=self.slug,citation="本库原创通用构造与几何，无外部资料。"),
            application=dict(typologies=[title],materials=["混凝土、墙体和屋面材料几何包络"],
                orientation="毫米制右手坐标 Z 向上；结构/完成基准分别记录。",
                conditions=specific+["尺寸是样例再生域，不作为限定工程参数或施工标准。"],
                exclusions=["不代替防水、排水、热工、钢筋、抗风、承载、防护或消防疏散设计。"]),
            components=comp,relations=rel,modeling_strategy=dict(
                operations=["profile","extrude","compose_prototype","blueprint_parameter","section_inspection"],
                reuse="修改层厚、坡度或洞口尺寸后重建，联动结构界面、完成层、屋脊标高或出入口净空。",
                construction_order=roles,inspection_views=["轴测查结构与完成层位置","沿坡/穿洞竖剖检查真实支承、层差与孔洞"]),
            verification=dict(probes=["bearing_area","interface_area","material_or_void","section","headroom"],
              geometric_limits=["完成面相对结构顶和底的偏移按竖向保存；斜屋面并非坡法线厚度。",
                "实体洞口、梁窝与墙头收口必须保持真实边界；不得以虚线代替孔洞。"],
              qualified_review=["需项目专业人员复核受力、接缝、耐久、保温防水、排水、高处防护和检修/疏散。"]),
            limitations=["未提供气候荷载、局部锚固或施工图；仅可作为通用可编辑参考。"])
    def write(self,out):
        d=out/"models"/self.id;d.mkdir(parents=True,exist_ok=True)
        path=d/(self.id+".3dm")
        assert self.model.Write(str(path),8)
        buf=path.read_bytes();c=self.card()
        link=dict(schema="tomoai.construction-cad-sidecar/1",card_id=self.id,card_canonical_sha256=sha(canonical(c)),
          asset=dict(asset_id=self.id+"-v1",source_sha256=sha(buf),source_bytes=len(buf),format="native3dm",
                     declared_units="mm",origin="independently_authored"),
          frame=dict(signed_axes=[1,2,3],datum_um=[0,0,0]),members=list(self.members.values()),contacts=self.contacts,
          parameters=[dict(key=k,value_um=round(v*1000),allowed_um=[l*1000,h*1000],basis="caller_design_assumption",evidence_key=e)
                      for k,v,l,h,e in self.params],evidence_keys=sorted({e for *_,e in self.params}|{c["evidence_key"] for c in self.contacts}))
        dump(path.with_suffix(".link.json"),link)
        return c,self.spec

def main():
    cli=argparse.ArgumentParser()
    cli.add_argument("--output",type=Path,default=ROOT);cli.add_argument("--overrides",type=Path)
    args=cli.parse_args()
    var=json.loads(args.overrides.read_text(encoding="utf-8")) if args.overrides else {}
    cards=[];spec={}
    for slug,fn in zip(TITLE,(Family.flat,Family.gable,Family.access)):
        f=Family(slug);fn(f,**var.get(slug,{}));c,sp=f.write(args.output);cards.append(c);spec[f.id]=sp
    (args.output/CARDS).write_bytes(b"".join(canonical(c)+b"\n" for c in cards))
    dump(args.output/"fixtures.json",spec)
if __name__=="__main__":main()
