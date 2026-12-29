"""Original editable window and stick curtain-wall family recipes."""
import argparse
import hashlib
import json
from pathlib import Path
from uuid import NAMESPACE_URL,uuid5
import rhino3dm as r

ROOT=Path(__file__).resolve().parent
CARDS="cards-01.jsonl"
TITLE={
 "casement":("外墙双扇平开参考窗与墙洞","Twin casement reference and wall opening"),
 "high-awning":("高窗与过梁、内偏窗框","High awning reference with window head"),
 "corner-column":("带结构角柱的正交连窗","Orthogonal connected windows beside corner column"),
 "stick-curtain-wall":("框架式玻璃幕墙与楼板边层间封堵","Stick curtain wall at compartment slab edge"),
}
ROLE={
 "wall":("wall","wall-substrate","墙洞两侧墙体及过梁上部墙体",(150,151,163)),
 "sill":("sill","wall-substrate","结构窗台及墙洞底部实材界面",(157,146,136)),
 "lintel":("head","concrete-reference","过梁上承墙、下跨洞口，保留分开的端支承",(74,104,135)),
 "frame":("frame","frame-envelope","固定窗框立边、底边、顶边及分格独立型材外形",(74,108,115)),
 "sash":("frame","sash-envelope","关闭位置独立窗扇框型材，未建五金",(103,137,121)),
 "glazing":("glazing","glass-envelope","单一玻璃外包络，不等同玻璃规格或密封系统",(44,142,171)),
 "setting-block":("fixing","setting-block-envelope","玻璃或窗框主要支承垫块，不以填缝代替",(176,103,53)),
 "perimeter-seal":("seal","compressible-joint-envelope","非承重封缝包络；空腔排水、两道密封及防水另设",(125,81,104)),
 "floor-slab":("slab","concrete-reference","局部结构楼板，止于边界或幕墙侧缝",(114,128,152)),
 "floor-finish":("finish","generic-finish-build-up","建筑完成层，不计入结构支承",(205,173,119)),
 "column":("column","concrete-reference","既有/拟建角柱原生独立实体",(91,82,116)),
 "mullion":("stud","frame-envelope","幕墙连续立梃；模数取中心线",(52,96,116)),
 "transom":("beam","frame-envelope","立梃之间幕墙横梁，分格独立",(64,113,129)),
 "spandrel-backer":("frame","interior-backer-envelope","层间封堵幕墙侧连续基材示意，非检验过的防火构造",(124,117,134)),
 "firestop":("seal","firestop-geometric-envelope","层间防火封堵连续几何包络；非耐火系统认证",(202,101,70)),
 "slab-bracket":("anchor","bracket-envelope","板下近边支托包络，不建实际锚栓/钢件截面",(151,102,64)),
 "opening":("reference",None,"粗洞口或幕墙外框闭合边界，不是实体",(169,47,73)),
 "datum":("reference",None,"建筑完成面或装配控制线",(161,114,45)),
 "clearance":("reference",None,"本地净距轴向见证线，不用于定位零件",(146,65,136)),
}
def canonical(x): return json.dumps(x,ensure_ascii=False,separators=(",",":"),sort_keys=True).encode()
def sha(x): return hashlib.sha256(x).hexdigest()
def dump(p,x): p.write_text(json.dumps(x,indent=2,ensure_ascii=False)+"\n",encoding="utf-8")
def pt(x): return r.Point3d(*x)
def poly(v): return r.PolylineCurve([pt(p) for p in v])
def rect(x0,x1,y0,y1,z0,z1):
    g=r.BoundingBox(pt((x0,y0,z0)),pt((x1,y1,z1))).ToBrep()
    assert g.IsValid and g.IsSolid
    return g
def qty(lo,hi):
    return dict(state="value",basis="design_assumption",original=[str(lo),str(hi)],
                original_unit="mm",canonical=[lo*1000,hi*1000],canonical_unit="um")
def rotate(arm,p):
    x,y,z=p
    return (y,x,z) if arm=="y" else p
def loop(arm,x0,x1,depth,z0,z1):
    return poly([rotate(arm,p) for p in [(x0,depth,z0),(x1,depth,z0),(x1,depth,z1),(x0,depth,z1),(x0,depth,z0)]])

class Family:
    def __init__(self,slug):
        self.slug=slug; self.id="tomoai-window-"+slug
        self.model=r.File3dm()
        self.model.Settings.ModelUnitSystem=r.UnitSystem.Millimeters
        self.model.Settings.ModelAbsoluteTolerance=.001
        self.layers={}; self.members={}; self.contacts=[]; self.params=[]; self.spec={"mode":slug,"openings":[]}
    def add(self,k,role,g):
        semantic,material,_,color=ROLE[role]
        layer=role.upper().replace("-","_")
        if role not in self.layers:
            l=r.Layer(); l.Name=layer; l.Color=(*color,255); self.layers[role]=self.model.Layers.Add(l)
        a=r.ObjectAttributes(); a.Name=k; a.LayerIndex=self.layers[role]
        a.Id=uuid5(NAMESPACE_URL,"tomoai:original-window:"+self.id+":"+k)
        a.SetUserString("card-component-role",role)
        if material: a.SetUserString("material-role",material)
        uid=self.model.Objects.Add(g,a)
        assert uid.int
        self.members[k]=dict(key=k,selector=dict(kind="archive_object",object_uuid=str(uid)),declared_layer=layer,
                   card_component_role=role,role=semantic,declared_material_label=material)
    def box(self,k,role,a,b,c,d,e,f,arm="x"):
        g=rect(c,d,a,b,e,f) if arm=="y" else rect(a,b,c,d,e,f)
        self.add(k,role,g)
    def con(self,a,b,af,bf,intent,evidence,n=None):
        row=dict(a=dict(member=a,boundary_label=af),b=dict(member=b,boundary_label=bf),intent=intent,evidence_key=evidence)
        if n is not None: row["source_normal_a_to_b"]=n
        self.contacts.append(row)
    def support(self,a,b,af="top",bf="bottom"):
        self.con(a,b,af,bf,"bearing_transfer","bearing-surfaces",[0,0,1])
    def p(self,k,v,a,b,e): self.params.append((k,v,a,b,e))
    def finish_floor(self,x0,x1,y0,y1,z,finish,slab,name="floor"):
        self.box(name,"floor-slab",x0,x1,y0,y1,z-finish-slab,z-finish)
        self.box(name+"-finish","floor-finish",x0,x1,y0,y1,z-finish,z)
        self.con(name,name+"-finish","structural-top","finish-bottom","intended_touch","finished-datum",[0,0,1])
    def rectangle_frame(self,k,role,a,b,p,q,z0,z1,w,arm):
        for name,limits in [("left",(a,a+w,p,q,z0,z1)),("right",(b-w,b,p,q,z0,z1)),
            ("bottom",(a+w,b-w,p,q,z0,z0+w)),("top",(a+w,b-w,p,q,z1-w,z1))]:
            self.box(k+"-"+name,role,*limits,arm=arm)
        u1=rotate(arm,(1,0,0)); u0=rotate(arm,(-1,0,0))
        for key in ("bottom","top"):
            self.con(k+"-left",k+"-"+key,"inside-face","near-end","intended_touch","frame-assembly",u1)
            self.con(k+"-right",k+"-"+key,"inside-face","far-end","intended_touch","frame-assembly",u0)
    def pane(self,k,arm,x0,x1,g0,g1,frame_z,glass_head,bearing):
        # The glass envelope actually rests on two modeled setting blocks.
        glass_z=frame_z+7
        for i,s in enumerate((x0+(x1-x0)//5,x1-(x1-x0)//5-36)):
            key=k+f"-glass-block-{i+1}"
            self.box(key,"setting-block",s,s+36,g0,g1,frame_z,glass_z,arm)
            self.support(bearing,key)
            self.support(key,k+"-glass")
        self.box(k+"-glass","glazing",x0,x1,g0,g1,glass_z,glass_head,arm)
    def window(self,k,arm,start,x0,W,H,sill,t,p,depth,setting,trim,seat,finish,panels,finish_depth=20):
        x1=x0+W; last=x1+seat+240; head=sill+H
        frame_x0=x0+setting; frame_x1=x1-setting
        frame_z0=sill+setting; frame_z1=head-setting
        a=p; b=p+depth; top=head+trim
        self.spec["openings"].append(dict(key=k,arm=arm,wall_from_mm=start,width_mm=W,height_mm=H,
            start_mm=x0,head_mm=head,sill_mm=sill,wall_depth_mm=t,frame_recess_mm=p,
            frame_depth_mm=depth,rough_fit_gap_mm=setting,lintel_seat_mm=seat,panels=panels))
        self.box(k+"-left-wall","wall",start,x0,0,t,-finish,head,arm)
        self.box(k+"-right-wall","wall",x1,last,0,t,-finish,head,arm)
        self.box(k+"-sill","sill",x0,x1,0,t,-finish,sill,arm)
        self.box(k+"-lintel","lintel",x0-seat,x1+seat,0,t,head,top,arm)
        self.box(k+"-head-wall","wall",start,last,0,t,top,top+210,arm)
        self.support(k+"-left-wall",k+"-lintel")
        self.support(k+"-right-wall",k+"-lintel")
        self.support(k+"-lintel",k+"-head-wall")
        self.add(k+"-rough-opening","opening",loop(arm,x0,x1,0,sill,head))
        for label,target in (("left-jamb","left-wall"),("right-jamb","right-wall"),
                              ("head","lintel"),("sill","sill")):
            self.con(k+"-rough-opening",k+"-"+target,label,"rough-opening-"+label,"intended_touch","rough-opening")
        self.rectangle_frame(k+"-outer","frame",frame_x0,frame_x1,a,b,frame_z0,frame_z1,46,arm)
        for label,x,y,xn in (("left",x0,frame_x0,rotate(arm,(1,0,0))),
                             ("right",frame_x1,x1,rotate(arm,(-1,0,0)))):
            self.box(k+"-seal-"+label,"perimeter-seal",x,y,a,a+finish_depth,frame_z0,frame_z1,arm)
            self.con(k+"-seal-"+label,k+"-outer-"+label,"frame-contact","outer-jamb-face","intended_touch","perimeter-joint",xn)
        self.box(k+"-seal-head","perimeter-seal",frame_x0,frame_x1,a,a+finish_depth,frame_z1,head,arm)
        self.con(k+"-outer-top",k+"-seal-head","top","underside","intended_touch","perimeter-joint",[0,0,1])
        # Sill remains a fitting joint, not a rigid seal carrying the window weight.
        for i,s in enumerate((frame_x0+70,frame_x1-106)):
            sh=k+f"-fit-block-{i+1}"
            self.box(sh,"setting-block",s,s+36,a+15,b-15,sill,frame_z0,arm)
            self.support(k+"-sill",sh)
            self.support(sh,k+"-outer-bottom")
        self.con(k+"-sill",k+"-outer-bottom","rough-sill","frame-underside","clearance_required","perimeter-joint",[0,0,1])
        F0=frame_x0+46; F1=frame_x1-46
        inner0=frame_z0+46; inner1=frame_z1-46
        if panels==2:
            mid=(F0+F1)//2
            self.box(k+"-center-mull","frame",mid-26,mid+26,a,b,inner0,inner1,arm)
            spans=[(F0,mid-26),(mid+26,F1)]
        else: spans=[(F0,F1)]
        # Four separate sash stiles/rails are closed-position references. The
        # moving gap is explicitly shown; hinge/latch operation is not modeled.
        for i,(u,v) in enumerate(spans,1):
            ks=k+f"-sash-{i}"
            self.rectangle_frame(ks,"sash",u+5,v-5,a+12,b-12,inner0+5,inner1-5,32,arm)
            self.pane(ks,arm,u+40,v-40,a+depth/2-9,a+depth/2+9,
                inner0+37,inner1-40,ks+"-bottom")
        self.con(k+"-outer-left",k+"-left-wall","frame-outside","rough-jamb","no_volume_overlap","perimeter-joint")
        self.con(k+"-outer-right",k+"-right-wall","frame-outside","rough-jamb","no_volume_overlap","perimeter-joint")
        return last
    def exterior(self,W=1440,H=1280,sill=840,t=285,p=88,depth=82,setting=18,trim=210,seat=155,finish=36,slab=196):
        key="window"
        last=self.window(key,"x",0,400,W,H,sill,t,p,depth,setting,trim,seat,finish,
                         2 if self.slug=="casement" else 1)
        self.finish_floor(0,last,t,t+900,0,finish,slab)
        self.add("ffl","datum",r.LineCurve(pt((0,t+240,0)),pt((last,t+240,0))))
        self.spec.update(finish_mm=finish,slab_mm=slab,view_x_mm=400+W/3)
        self.window_params("window",W,H,sill,t,p,depth,setting,seat,trim)
        self.layers_params(finish,slab)
    def corner(self,W=1280,W2=1060,H=1260,sill=900,t=300,p=85,depth=86,setting=18,
               trim=220,seat=160,finish=38,slab=205,column=300,joint=24):
        start=max(column,t)+joint; x0=start+seat+32; head=sill+H
        for arm,w in (("x",W),("y",W2)):
            self.window("wing-"+arm,arm,start,x0,w,H,sill,t,p,depth,setting,trim,seat,finish,1)
        X=x0+W+seat+240; Y=x0+W2+seat+240
        self.box("corner-column","column",0,column,0,column,-finish-slab,head+trim+210)
        self.finish_floor(max(t,column),X,max(t,column),Y,0,finish,slab)
        self.add("ffl","datum",poly([(max(t,column)+20,Y-100,0),(max(t,column)+20,max(t,column)+20,0),
            (X-100,max(t,column)+20,0)]))
        for arm in ("x","y"):
            offset=rotate(arm,(1,0,0))
            self.add("column-joint-"+arm,"clearance",r.LineCurve(pt(rotate(arm,(column,t/2,sill))),
                    pt(rotate(arm,(start,t/2,sill)))))
            self.con("corner-column","wing-"+arm+"-left-wall","wing-"+arm+"-column-face","corner-end",
                 "clearance_required","corner-isolation",offset)
            self.con("corner-column","wing-"+arm+"-outer-left","wing-"+arm+"-column-face","installed-jamb",
                 "no_volume_overlap","corner-isolation",offset)
            self.window_params("wing-"+arm,W if arm=="x" else W2,H,sill,t,p,depth,setting,seat,trim)
        self.spec.update(finish_mm=finish,slab_mm=slab,column_mm=column,column_joint_mm=start-column,view_x_mm=x0+W/3)
        self.p("column-size",column,250,380,"corner-isolation")
        self.p("column-movement-joint-budget",joint,15,40,"corner-isolation")
        self.p("column-to-return-wall-clear",start-column,15,175,"corner-isolation")
        self.layers_params(finish,slab)
    def window_params(self,k,W,H,sill,t,p,depth,setting,seat,trim):
        for key,v,a,b,e in [("rough-opening-width",W,660,2050,"rough-opening"),
          ("rough-opening-height",H,480,1600,"rough-opening"),("sill-above-finished-floor",sill,650,1850,"finished-datum"),
          ("lintel-soffit-above-finished-floor",sill+H,1600,2750,"rough-opening"),
          ("wall-depth",t,230,380,"rough-opening"),("frame-recess-from-outside-face",p,40,160,"perimeter-joint"),
          ("frame-depth",depth,60,110,"frame-assembly"),("rough-fit-joint",setting,12,26,"perimeter-joint"),
          ("lintel-bearing-length",seat,120,220,"bearing-surfaces"),("lintel-depth",trim,150,270,"bearing-surfaces")]:
            self.p(k+"-"+key,v,a,b,e)
    def layers_params(self,finish,slab):
        self.p("finish-above-structure-top",finish,20,65,"finished-datum")
        self.p("structure-slab-depth",slab,150,270,"finished-datum")
        self.p("finish-above-structure-soffit",finish+slab,170,335,"finished-datum")
    def curtain(self,modules=3,bay=1450,storey=3300,fw=60,td=58,d=173,liner=15,gap=112,
                seal_depth=110,finish=42,slab=205,ceiling=1350):
        xs=[i*bay for i in range(modules+1)]; a=xs[0]-fw/2; b=xs[-1]+fw/2
        inner=d-liner; edge=d+gap
        ffl=storey; Z=ffl-finish; soffit=Z-slab
        F0=soffit+35; F1=F0+seal_depth; height=storey+ceiling
        self.finish_floor(a,b,edge,edge+1200,ffl,finish,slab,"slab")
        for i,x in enumerate(xs):
            self.box(f"mullion-{i}","mullion",x-fw/2,x+fw/2,0,inner,0,height)
        sill_runs=[(0,td),(900,900+td),(Z+47,Z+47+td),(height-td,height)]
        for i,(x,y) in enumerate(zip(xs,xs[1:])):
            u=x+fw/2; v=y-fw/2
            for j,(z0,z1) in enumerate(sill_runs):
                key=f"bay-{i}-transom-{j}"
                self.box(key,"transom",u,v,0,inner,z0,z1)
                self.con(f"mullion-{i}",key,"positive-x-face","left-end","intended_touch","frame-assembly",[1,0,0])
                self.con(f"mullion-{i+1}",key,"negative-x-face","right-end","intended_touch","frame-assembly",[-1,0,0])
            for j,((_,lo),(hi,_)) in enumerate(zip(sill_runs,sill_runs[1:])):
                self.pane(f"bay-{i}-panel-{j}","x",u+5,v-5,36,60,lo,hi-7,f"bay-{i}-transom-{j}")
            self.con(f"bay-{i}-panel-1-glass","slab","glass-inboard","slab-edge",
                     "clearance_required","slab-edge-clearance",[0,1,0])
        self.box("backer","spandrel-backer",a,b,inner,d,F0-18,F1+18)
        self.box("firestop","firestop",a,b,d,edge,F0,F1)
        self.con("backer","firestop","inboard-face","facade-side","intended_touch","firestop-fit",[0,1,0])
        self.con("firestop","slab","slab-side","perimeter-edge","intended_touch","firestop-fit",[0,1,0])
        self.con("backer","slab","facade-plane","slab-perimeter","clearance_required","slab-edge-clearance",[0,1,0])
        for i,x in enumerate(xs[1:-1],1):
            key=f"under-slab-bracket-{i}"
            self.box(key,"slab-bracket",x-22,x+22,inner,edge+70,soffit-46,soffit)
            self.con(f"mullion-{i}",key,"back-plane","facade-end","intended_touch","perimeter-fixing",[0,1,0])
            self.con(key,"slab","top-inboard","structural-soffit","intended_touch","perimeter-fixing",[0,0,1])
        self.add("curtain-envelope","opening",loop("x",a,b,0,0,height))
        self.add("slab-edge-gap","clearance",r.LineCurve(pt((bay/2,d,F0-23)),pt((bay/2,edge,F0-23))))
        self.add("upper-ffl","datum",r.LineCurve(pt((a,edge+275,ffl)),pt((b,edge+275,ffl))))
        self.spec.update(finish_mm=finish,slab_mm=slab,view_x_mm=bay/2,mullion_pitch_mm=bay,mullion_count=modules+1,
             modules=modules,storey_mm=storey,rough_gap_mm=gap,seal_depth_mm=seal_depth,frame_depth_mm=d,
             frame_back_mm=inner,structure_edge_mm=edge,seal_start_mm=F0,seal_end_mm=F1,
             transom_datums_mm=[z for z,_ in sill_runs],height_mm=height)
        for key,v,a0,b0,e in [("mullion-pitch",bay,950,1850,"frame-assembly"),
            ("mullion-face",fw,45,85,"frame-assembly"),("transom-face",td,45,85,"frame-assembly"),
            ("frame-envelope-depth",d,135,225,"frame-assembly"),("storey-ffl-height",storey,2850,3800,"finished-datum"),
            ("slab-edge-joint-width",gap,75,155,"slab-edge-clearance"),("firestop-geometric-depth",seal_depth,80,145,"firestop-fit")]:
            self.p(key,v,a0,b0,e)
        self.layers_params(finish,slab)
    def card(self):
        title=TITLE[self.slug][0]; curtain=self.slug=="stick-curtain-wall"
        condition={
          "casement":["典型墙洞双分格，外墙窗台按建筑完成面竖量；关闭扇及玻璃是独立实体。"],
          "high-awning":["高窗单分格固定参考；窗台和过梁底均从建筑完成楼面量取，不以结构顶代替。"],
          "corner-column":["正交两翼窗具有连续视觉关系但不穿入结构角柱；柱到回墙有明确运动缝。",
             "角柱位于两翼包络之间；本族不是转角玻璃拼缝或无柱方案。"],
          "stick-curtain-wall":["立梃中心距、横梁净宽及总体闭合前包络分别可复核。",
             "封堵包络从幕墙侧连续背板接到主体楼板边；其下支托不穿越封堵。"],
        }[self.slug]
        condition.extend(["洞口几何、安装进深和主体边界分别建模；测量域不代替选型、允许公差或安装设计。",
                         "本族尺寸和允许范围为这一原创模型的示例再生域，不引用外部图纸。"])
        used=list(dict.fromkeys(m["card_component_role"] for m in self.members.values()))
        keyed={"opening":["rough-opening-width","rough-opening-height"],"sill":["sill-above-finished-floor"],
            "lintel":["lintel-soffit-above-finished-floor","lintel-bearing-length","lintel-depth"],"wall":["wall-depth"],
            "frame":["frame-recess-from-outside-face","frame-depth"],"perimeter-seal":["rough-fit-joint"],
            "floor-finish":["finish-above-structure-top","storey-ffl-height"],"floor-slab":["structure-slab-depth","finish-above-structure-soffit"],
            "column":["column-size","column-to-return-wall-clear"],"mullion":["mullion-pitch","mullion-face","frame-envelope-depth"],
            "transom":["transom-face"],"firestop":["slab-edge-joint-width","firestop-geometric-depth"]}
        comps=[]
        for k in used:
            limits={}
            for p,_,l,h,_ in self.params:
                if any(p.endswith(s) for s in keyed.get(k,[])):
                    key=p
                    # The corner wings share these admissible ranges, but the
                    # sidecar retains separately named source-geometry witnesses.
                    if p.startswith(("wing-x-","wing-y-")) and not p.endswith("rough-opening-width"):
                        key=p[7:]
                    limits[key]=dict(key=key,quantity=qty(l,h))
            comps.append(dict(role=k,material=ROLE[k][1] or "非实体控制线",profile=ROLE[k][2],
                              parameters=list(limits.values())))
        rel=[]; seen=set()
        names={"bearing-surfaces":"实体正面积承托面；过梁端座/玻璃垫块等",
             "rough-opening":"窗台及过梁底界定粗洞口，控制曲线不是可承重面",
             "finished-datum":"楼板结构顶与建筑完成面分层",
             "frame-assembly":"边框、分格与邻侧构件界面",
             "perimeter-joint":"安装缝、框进深与四侧避让",
             "corner-isolation":"角柱避让和墙端缝，窗框不得侵入柱体",
             "slab-edge-clearance":"楼板边与幕墙背面的间距；不是封堵部位留空的要求",
             "firestop-fit":"连续封堵包络分别触及背板和楼板边",
             "perimeter-fixing":"板下支托与幕墙立梃背面及板底贴合"}
        kinds=dict(bearing_transfer="support",intended_touch="abutment",clearance_required="clearance",no_volume_overlap="clearance")
        for c in self.contacts:
            a,b=[self.members[c[q]["member"]]["card_component_role"] for q in ("a","b")]
            ev=c["evidence_key"]; kind=kinds[c["intent"]]
            if a==b or (a,b,kind,ev) in seen: continue
            seen.add((a,b,kind,ev))
            rel.append(dict(from_role=a,to_role=b,kind=kind,contact_face=names[ev],
                         datum="建筑完成面/幕墙外皮/结构楼板边分别定位",normal=c.get("source_normal_a_to_b"),
                         connection_type=None,gap_or_offset=None,alternate_set=ev))
        return dict(card_id=self.id,title=title,system="enclosure",assembly_type="window-"+self.slug,
            tags=(["窗","窗台","墙洞","过梁","window"] if not curtain else ["幕墙","玻璃","立梃","横梁","层间封堵","curtain-wall"]),
            source=dict(authors=["TOMOAI"],book_title="TOMOAI Architectural Parametric Assemblies",edition="原创参考例 v1",
                year=None,publisher=None,isbn=None,printed_page="原创稿未分页："+self.slug,pdf_page_index=None,pdf_sha256=None,
                figure_detail_id=self.slug,citation="本库原创通用构造与几何，无外部图纸。"),
            application=dict(typologies=[title],materials=["墙体/结构板形态","窗框和玻璃包络"],
                orientation="毫米制右手坐标，Z 向上；主立面 Y=0，角窗副立面 X=0。",
                conditions=condition,exclusions=["非耐火、结构、玻璃选型、防坠、坠落荷载、抗风水密或施工能力证明。"]),
            components=comps,relations=rel,modeling_strategy=dict(
                operations=["profile","extrude","compose_prototype","blueprint_parameter","section_inspection"],
                reuse="按实际净洞、头边和窗框外皮偏置再生成；幕墙按立梃轴线、板边和层间封堵独立定位。",
                construction_order=used,inspection_views=["轴测查开口和界面","立面 + 洞口/板边竖剖查标高与构件贴合"]),
            verification=dict(probes=["bearing_area","interface_area","material_or_void","section","intersections"],
                geometric_limits=["粗窗洞宽和高由两侧墙、窗台及过梁底形成，不以玻璃可见净尺寸替代。",
                    "消防封堵是几何接口，不声明未测试的耐火时间、产品或合规系统。"],
                qualified_review=["专业复核玻璃荷载、支承边距、连接、排水、密封、消防系统、防护及当地规范。"]),
            limitations=["未提供项目详图、施工和材料工程参数。","窗扇仅关闭位置展示；实际开启及安全验证未做。"])
    def write(self,out):
        out=out/"models"/self.id;out.mkdir(parents=True,exist_ok=True)
        model=out/(self.id+".3dm")
        assert self.model.Write(str(model),8)
        raw=model.read_bytes(); card=self.card()
        link=dict(schema="tomoai.construction-cad-sidecar/1",card_id=self.id,card_canonical_sha256=sha(canonical(card)),
          frame=dict(signed_axes=[1,2,3],datum_um=[0,0,0]),asset=dict(asset_id=self.id+"-v1",source_sha256=sha(raw),
          source_bytes=len(raw),format="native3dm",declared_units="mm",origin="independently_authored"),
          members=list(self.members.values()),contacts=self.contacts,
          parameters=[dict(key=k,value_um=v*1000,allowed_um=[l*1000,h*1000],basis="caller_design_assumption",evidence_key=e)
                      for k,v,l,h,e in self.params],evidence_keys=sorted({x[-1] for x in self.params}|{c["evidence_key"] for c in self.contacts}))
        dump(model.with_suffix(".link.json"),link)
        return card,self.spec

def main():
    cli=argparse.ArgumentParser()
    cli.add_argument("--output",type=Path,default=ROOT); cli.add_argument("--overrides",type=Path)
    args=cli.parse_args()
    variants=json.loads(args.overrides.read_text(encoding="utf-8")) if args.overrides else {}
    cards=[];spec={}
    for slug in TITLE:
        f=Family(slug); inputs=variants.get(slug,{})
        if slug=="casement": f.exterior(**inputs)
        elif slug=="high-awning": f.exterior(**(dict(W=1040,H=620,sill=1610,t=300,p=135,depth=82,finish=35)|inputs))
        elif slug=="corner-column": f.corner(**inputs)
        else: f.curtain(**inputs)
        c,s=f.write(args.output); cards.append(c);spec[f.id]=s
    (args.output/CARDS).write_bytes(b"".join(canonical(c)+b"\n" for c in cards))
    dump(args.output/"fixtures.json",spec)
if __name__=="__main__": main()
