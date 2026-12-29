"""Independently reopen native exact geometry, verify physical witnesses and render."""
import argparse,json,hashlib
from collections import Counter
from math import isclose
from pathlib import Path
import rhino3dm as r
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.collections import LineCollection
from mpl_toolkits.mplot3d.art3d import Line3DCollection
from matplotlib.lines import Line2D
ROOT=Path(__file__).resolve().parent
def read(p):return json.loads(p.read_text(encoding="utf-8"))
def sha(b):return hashlib.sha256(b).hexdigest()
def canon(x):return json.dumps(x,ensure_ascii=False,sort_keys=True,separators=(",",":")).encode()
def dump(p,x):p.write_text(json.dumps(x,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
def xyz(p):return p.X,p.Y,p.Z
def eq(a,b):return isclose(a,b,abs_tol=1e-6,rel_tol=0)
def edges(g):
    if isinstance(g,r.Brep):return [(xyz(e.PointAtStart),xyz(e.PointAtEnd)) for e in g.Edges]
    if isinstance(g,r.PolylineCurve):return [(xyz(g.Point(i)),xyz(g.Point(i+1))) for i in range(g.PointCount-1)]
    return [(xyz(g.PointAtStart),xyz(g.PointAtEnd))]
def bounds(g):
    points=[xyz(v.Location) for v in g.Vertices] if isinstance(g,r.Brep) else [p for e in edges(g) for p in e]
    return [[fn(col) for col in zip(*points)] for fn in (min,max)]
def normal(f):
    u,v=(f.Domain(i) for i in (0,1));n=xyz(f.NormalAt((u.T0+u.T1)/2,(v.T0+v.T1)/2))
    return tuple(-i for i in n) if f.OrientationIsReversed else n
def inside(x,y,segments):
    count=0
    for (a,b,_),(c,d,_) in segments:
      if (b>y)!=(d>y) and x<a+(y-b)*(c-a)/(d-b):count+=1
    return count%2==1
def vertical_planes(g):
    return [(normal(f),edges(f.DuplicateFace(False))) for f in g.Faces if abs(normal(f)[2])>1e-8]
def hits(planes,x,y):
    ys=[]
    for n,es in planes:
      if inside(x,y,es):
        a,b,c=es[0][0];v=c-(n[0]*(x-a)+n[1]*(y-b))/n[2]
        if not any(eq(v,z) for z in ys):ys.append(v)
    return sorted(ys)
def horizontal_faces(g,sg):
    for f in g.Faces:
      n=normal(f)
      if eq(n[0],0) and eq(n[1],0) and eq(n[2],sg):
        es=edges(f.DuplicateFace(False));yield es[0][0][2],es
def bearing(g,h):
    area=0
    for za,ea in horizontal_faces(g,1):
      for zb,eb in horizontal_faces(h,-1):
        if not eq(za,zb):continue
        assert all(eq(a[0],b[0]) or eq(a[1],b[1]) for a,b in ea+eb)
        xs,ys=[sorted({round(p[i],8) for e in ea+eb for p in e}) for i in (0,1)]
        for a,b in zip(xs,xs[1:]):
          for c,d in zip(ys,ys[1:]):
            if inside((a+b)/2,(c+d)/2,ea) and inside((a+b)/2,(c+d)/2,eb):area+=(b-a)*(d-c)
    assert area>0
    return round(area,6)
def cut(g,i,at):
    result=set()
    for f in g.Faces:
      pts=set()
      for p,q in edges(f.DuplicateFace(False)):
        a,b=p[i]-at,q[i]-at
        if a*b<0:
          t=-a/(b-a);pts.add(tuple(round(u+t*(v-u),7) for j,(u,v) in enumerate(zip(p,q)) if j!=i))
      if pts:
        keys=sorted(pts);assert len(keys)%2==0
        result.update((keys[j],keys[j+1]) for j in range(0,len(keys),2))
    return list(result)

def inspect(path,c,link,spec):
    raw=path.read_bytes();m=r.File3dm.Read(str(path));assert m and m.Settings.ModelUnitSystem==r.UnitSystem.Millimeters
    assert link["asset"]["source_sha256"]==sha(raw) and link["asset"]["source_bytes"]==len(raw)
    assert link["card_canonical_sha256"]==sha(canon(c))
    members={x["key"]:x for x in link["members"]};assert len(members)==len(m.Objects)
    G={};layers={};types=Counter();detail=[]
    for obj in m.Objects:
      g=obj.Geometry;k=obj.Attributes.Name;entry=members[k];role=entry["card_component_role"];layer=m.Layers[obj.Attributes.LayerIndex].Name
      assert str(obj.Attributes.Id)==entry["selector"]["object_uuid"] and layer==entry["declared_layer"] and obj.Attributes.GetUserString("card-component-role")==role
      assert g.IsValid and not isinstance(g,r.Mesh)
      if isinstance(g,r.Brep):assert g.IsSolid
      G[k]=(role,g);layers[role]=layer;types[type(g).__name__]+=1
      detail.append(dict(key=k,uuid=str(obj.Attributes.Id),layer=layer,geometry=type(g).__name__,bounds_mm=bounds(g)))
    assert set(G)==set(members)
    bears=[]
    for t in link["contacts"]:
      if t["intent"]=="bearing_transfer":
        assert t["source_normal_a_to_b"]==[0,0,1]
        a,b=[t[x]["member"] for x in ("a","b")];area=bearing(G[a][1],G[b][1]);bears.append(dict(a=a,b=b,area_mm2=area))
    # Probe 5 interior points in each plan arrangement cell: all solid skin faces
    # are linear planar profiles extruded along an axis; record probe evidence separately.
    data={k:(bounds(g),vertical_planes(g)) for k,(role,g) in G.items() if isinstance(g,r.Brep)}
    probes=0
    for a,(ba,pa) in data.items():
      for b,(bb,pb) in data.items():
        if a>=b:continue
        x0,y0=[max(ba[0][i],bb[0][i]) for i in (0,1)];x1,y1=[min(ba[1][i],bb[1][i]) for i in (0,1)]
        if x1-x0<1e-7 or y1-y0<1e-7:continue
        for t,u in ((.5,.5),(.01,.01),(.01,.99),(.99,.01),(.99,.99)):
          x=x0+(x1-x0)*t;y=y0+(y1-y0)*u
          A=hits(pa,x,y);B=hits(pb,x,y);assert len(A)%2==0 and len(B)%2==0
          for l,h in zip(A[0::2],A[1::2]):
            for j,k in zip(B[0::2],B[1::2]):assert min(h,k)-max(l,j)<1e-6,(a,b,x,y,l,h,j,k)
          probes+=1
    def ztop(k,x,y):return hits(data[k][1],x,y)[-1]
    def zbottom(k,x,y):return hits(data[k][1],x,y)[0]
    p=spec["input"];mode=spec["mode"];dims={}
    if mode=="wet-room":
      L,W=p["run"],p["width"];a,b=ztop("floor-tile",1,W/2),ztop("floor-tile",L-1,W/2);rate=(a-b)/(L-2);high=a+rate;low=b-rate
      assert eq(rate*L,p["drop"]) and eq(high,p["floor_high"]) and eq(low,p["floor_high"]-p["drop"])
      assert eq(bounds(G["slab"][1])[1][2],p["slab_top"])
      assert eq(bounds(G["wall-membrane"][1])[1][2]-high,p["wall_waterproof_height"])
      assert eq(ztop("floor-membrane",L/2,W/2),zbottom("floor-bond",L/2,W/2))
      assert eq(ztop("floor-bond",L/2,W/2),zbottom("floor-tile",L/2,W/2))
      assert eq(ztop("dry-finish",-250,W/2),0)
      # Channel middle is an actual void above the base, with a real gap between bars.
      x=L+p["drain_width"]/2;y=30
      assert eq(ztop("channel-base",x,y),p["slab_top"]+18)
      assert all(not hits(plane,x,y) for k,(_,plane) in data.items() if k.startswith("grate"))
      dims=dict(slope_percent=round(rate*100,9),wet_ffl_high_mm=high,wet_ffl_low_mm=low,dry_ffl_mm=0,threshold_difference_mm=-high,structural_top_mm=p["slab_top"],wall_membrane_height_from_high_ffl_mm=p["wall_waterproof_height"],channel_open_width_mm=p["drain_width"]-12)
    elif mode=="window-sill":
      W,P,R=p["width"],p["projection"],p["slope_run"];Y=R-P;x=W/2
      a,b=ztop("drip-sill",x,-P+1),ztop("drip-sill",x,Y-1);rate=(b-a)/(R-2);high=b+rate
      assert eq(rate*R,p["fall"]) and eq(high,p["sill_top"])
      lo,hi=spec["drip_notch_y"];notch=(lo+hi)/2
      assert eq(zbottom("drip-sill",x,notch),spec["drip_top_mm"])
      assert eq(zbottom("drip-sill",x,lo-2),spec["drip_bottom_mm"])
      assert eq(zbottom("drip-sill",x,notch)-zbottom("drip-sill",x,lo-2),p["drip_depth"])
      assert eq(ztop("flat-sill-seat",x,Y+2),p["sill_top"])
      dims=dict(sill_slope_percent=round(rate*100,9),rough_sill_mm=p["rough_top"],sill_top_mm=high,outer_projection_mm=P,drip_open_width_mm=hi-lo,drip_depth_mm=p["drip_depth"])
    elif mode=="flat-roof":
      L,W=p["run"],p["width"];a=p["roll"]+1
      fa,fb=ztop("protection",a,W/2),ztop("protection",L-1,W/2);rate=(fa-fb)/(L-1-a)
      assert eq(rate*L,p["fall"])
      high,low=fa+rate*a,fb-rate
      assert eq(high,spec["high_ffl_mm"]) and eq(low,spec["low_ffl_mm"])
      for a,b in [("screed","insulation"),("insulation","substrate"),("substrate","roll"),("roll","coat"),("coat","protection")]:
        assert eq(ztop(a,L/2,W/2),zbottom(b,L/2,W/2)),(a,b)
      assert eq(zbottom("membrane-upturn",p["roll"]/2,W/2),ztop("coat",p["roll"]/2,W/2))
      assert eq(bounds(G["parapet"][1])[1][2]-high,p["parapet_height"])
      dims=dict(slope_percent=round(rate*100,9),structural_top_mm=0,high_ffl_mm=high,low_ffl_mm=low,waterproof_distinct_layers=2,roll_thickness_mm=p["roll"],coat_thickness_mm=p["coat"],waterproof_upturn_mm=p["upturn"],parapet_above_high_ffl_mm=p["parapet_height"])
    else:
      W=p["width"];mT=p["membrane"];T=p["wall_thick"];Gz=bounds(G["grade-line"][1])[0][2]
      assert eq(bounds(G["wall-membrane"][1])[1][2]-Gz,p["upturn"])
      assert eq(ztop("underslab-membrane",W/2,-mT/2),zbottom("wall-membrane",W/2,-mT/2))
      assert eq(ztop("interior-finish",W/2,T+2),p["finish"])
      assert eq(bounds(G["slab"][1])[0][2],-p["slab_depth"])
      dims=dict(structural_top_mm=0,structural_bottom_mm=-p["slab_depth"],interior_ffl_mm=p["finish"],outside_grade_mm=Gz,waterproof_top_mm=Gz+p["upturn"],waterproof_above_grade_mm=p["upturn"],membrane_thickness_mm=mT)
    return G,layers,dict(sha256=sha(raw),bytes=len(raw),objects=len(m.Objects),readback=True,reader="rhino3dm "+r.__version__,archive_version=m.ArchiveVersion,mesh_objects=0,geometry_types=dict(types),tomo3d_tested=False,dimensions=dims,checked_bearing_interfaces=bears,plan_overlap_probe_count=probes,object_details=detail)

COLOR={"slab":"#718399","screed":"#b19567","membrane":"#1c8498","second-membrane":"#62aaa0","adhesive":"#c19252","tile":"#d4b27b","wall":"#9797a4","drain":"#4b6879","grate":"#546575","dry-finish":"#c8af84","sill":"#b9a479","frame":"#466c73","setting":"#9d6443","glazing":"#48a4b5","seal":"#8b5584","insulation":"#d9a951","protection":"#9ab87c","backfill":"#a68469","datum":"#a23063"}
def legend(fig,roles):
    fig.legend([Line2D([0],[0],color=COLOR[role],lw=2) for role in roles],roles,loc="lower center",bbox_to_anchor=(.5,.01),ncol=5,fontsize=8,frameon=False)
def preview(out,k,G,spec,proof):
    mode=spec["mode"];roles=list(dict.fromkeys(role for role,_ in G.values()))
    fig=plt.figure(figsize=(10,7));ax=fig.add_subplot(projection="3d")
    pts=[]
    for role,g in G.values():
      es=edges(g);pts.extend(p for e in es for p in e)
      ax.add_collection3d(Line3DCollection(es,colors=COLOR[role],linewidths=1.1 if role!="datum" else 1.8))
    for i,setter in enumerate([ax.set_xlim,ax.set_ylim,ax.set_zlim]):
      lo=min(x[i] for x in pts);hi=max(x[i] for x in pts);pad=max((hi-lo)*.07,10);setter(lo-pad,hi+pad)
    span=[max(p[i] for p in pts)-min(p[i] for p in pts) for i in range(3)]
    ax.set_box_aspect(span);ax.view_init(elev=25,azim=-62);ax.set_xlabel("X / mm");ax.set_ylabel("Y / mm");ax.set_zlabel("Z / mm")
    fig.suptitle(mode.replace("-"," ").upper()+" | actual reopened B-Rep edges",weight="bold")
    fig.subplots_adjust(bottom=.13);legend(fig,roles);p=out/(k+"-axon.png");fig.savefig(p,dpi=145);plt.close(fig)
    i=0 if mode in ("window-sill","basement-wrap") else 1
    at=spec["section_x_mm"] if i==0 else spec["section_y_mm"]
    if mode=="window-sill":at=spec["input"]["width"]*.25
    if mode=="wet-room":at+=2.25
    fig,(a,b)=plt.subplots(1,2,figsize=(12,7))
    def draw(ax,axis,station):
      coords=[]
      for role,g in G.values():
        if not isinstance(g,r.Brep):continue
        seg=cut(g,axis,station)
        if seg:
          coords.extend(p for e in seg for p in e)
          ax.add_collection(LineCollection(seg,colors=COLOR[role],linewidths=1.65))
      X,Z=zip(*coords);pad=max((max(X)-min(X))*.06,18);zp=max((max(Z)-min(Z))*.06,18)
      ax.set(xlim=(min(X)-pad,max(X)+pad),ylim=(min(Z)-zp,max(Z)+zp))
      ax.set_aspect("equal");ax.grid(alpha=.18);ax.set_xlabel(("Y" if axis==0 else "X")+" / mm");ax.set_ylabel("Z / mm")
    dims=proof["dimensions"]
    if mode=="wet-room":
      draw(a,0,spec["slope_run_mm"]/2);draw(b,i,at)
      a.set_title("Cross section / wall waterproof height")
      a.annotate(f"{dims['wall_membrane_height_from_high_ffl_mm']:g} mm above high wet FFL",(0,spec["wall_membrane_top_mm"]),(spec["input"]["width"]*.27,spec["wall_membrane_top_mm"]-100),arrowprops=dict(arrowstyle="->",color=COLOR["membrane"]),fontsize=8,color=COLOR["membrane"])
      b.set(xlim=(-150,spec["slope_run_mm"]+150),ylim=(spec["structural_top_mm"]-25,80),title="Floor transition and actual drain")
      b.annotate(f"{dims['slope_percent']:.2f}% toward line drain",(spec["slope_run_mm"]*.6,-20),(spec["slope_run_mm"]*.2,35),fontsize=8,arrowprops=dict(arrowstyle="->",color=COLOR["membrane"]))
      subtitle=f"High wet FFL {dims['wet_ffl_high_mm']:g} mm | dry connection Δ {dims['threshold_difference_mm']:g} mm | open drain {dims['channel_open_width_mm']:g} mm"
    else:
      draw(a,i,at);draw(b,i,at);a.set_title("Full section")
      if mode=="window-sill":
        b.set(xlim=(-spec["input"]["projection"]-20,spec["input"]["slope_run"]+45),ylim=(spec["rough_sill_mm"]-10,spec["sill_top_mm"]+35),title="Sill slope / drip notch")
        yc=sum(spec["drip_notch_y"])/2
        b.annotate(f"{dims['drip_open_width_mm']:g} × {dims['drip_depth_mm']:g} mm notch",(yc,spec["drip_top_mm"]),(0,spec["rough_sill_mm"]-6),fontsize=8,arrowprops=dict(arrowstyle="->"))
        subtitle=f"Outward drainage {dims['sill_slope_percent']:g}% | projection {dims['outer_projection_mm']:g} mm | rough/top {dims['rough_sill_mm']:g}/{dims['sill_top_mm']:g} mm"
      elif mode=="flat-roof":
        b.set(xlim=(-spec["input"]["parapet_width"]-30,350),ylim=(-25,spec["membrane_high_mm"]+spec["waterproof_upturn_mm"]+70),title="Separated layers and upturn")
        b.annotate(f"{dims['waterproof_upturn_mm']:g} mm upturn",(3,spec["membrane_high_mm"]+spec["waterproof_upturn_mm"]),(65,spec["membrane_high_mm"]+spec["waterproof_upturn_mm"]+40),fontsize=8,arrowprops=dict(arrowstyle="->",color=COLOR["membrane"]),color=COLOR["membrane"])
        subtitle=f"Drainage {dims['slope_percent']:g}% | two waterproof layers | FFL high/low {dims['high_ffl_mm']:g}/{dims['low_ffl_mm']:g} mm"
      else:
        b.set(xlim=(-200,spec["input"]["wall_thick"]+250),ylim=(spec["structural_base_mm"]-100,spec["interior_ffl_mm"]+100),title="Wall and slab membrane continuity")
        a.annotate(f"{dims['waterproof_above_grade_mm']:g} mm above external grade",(0,dims["waterproof_top_mm"]),(-180,dims["waterproof_top_mm"]+80),fontsize=8,color=COLOR["membrane"],arrowprops=dict(arrowstyle="->",color=COLOR["membrane"]))
        subtitle=f"Structural base {dims['structural_bottom_mm']:g} mm | FFL {dims['interior_ffl_mm']:g} mm | external grade {dims['outside_grade_mm']:g} mm"
    fig.suptitle(mode.replace("-"," ").upper()+" | reopened native geometry\n"+subtitle,fontsize=12,weight="bold")
    fig.subplots_adjust(bottom=.16,top=.85,wspace=.32);legend(fig,roles)
    q=out/(k+"-section.png");fig.savefig(q,dpi=145);plt.close(fig)
    return {v:dict(file=f.name,sha256=sha(f.read_bytes())) for v,f in [("axon",p),("section",q)]}
def main():
    parser=argparse.ArgumentParser();parser.add_argument("--output",type=Path,default=ROOT);a=parser.parse_args();out=a.output
    raw=(out/"cards-01.jsonl").read_bytes();specs=read(out/"fixtures.json");items=[]
    for c in map(json.loads,raw.splitlines()):
      k=c["card_id"];dir=out/"models"/k;p=dir/(k+".3dm");lp=p.with_suffix(".link.json");link=read(lp);spec=specs[k]
      G,layers,proof=inspect(p,c,link,spec);images=preview(dir,k,G,spec,proof)
      m=dict(card_id=k,model_file=p.name,source=c["source"],status="partial",units="mm",role_layers=layers,origin="independently_authored",rights_status="unknown_local_review_only",card_canonical_sha256=link["card_canonical_sha256"],sidecar_file=lp.name,sidecar_sha256=sha(lp.read_bytes()),previews=images,assumptions=["All non-normative input dimensions are original editable design assumptions.","Code value comparison is conditional to project applicability; no material or structural certification."],unknown_geometry=["Actual product specification, fastening, drainage network beyond the depicted detail and structural capacity.","Full engineering project and applicable local code conditions."],verification=proof)
      dump(dir/"manifest.json",dict(schema="tomoai.original-model-sidecar/1",items=[m]))
      items.append(dict(card_id=k,source_sha256=proof["sha256"],source_bytes=proof["bytes"],model=p.relative_to(out).as_posix(),sidecar=lp.relative_to(out).as_posix(),sidecar_sha256=m["sidecar_sha256"],manifest=(dir/"manifest.json").relative_to(out).as_posix(),manifest_sha256=sha((dir/"manifest.json").read_bytes()),previews=images,verification=proof))
      print(k,proof["objects"],proof["geometry_types"],len(proof["checked_bearing_interfaces"]),proof["plan_overlap_probe_count"],proof["dimensions"])
    dump(out/"family-index.json",dict(schema="tomoai.original-cn-practice-family-index/1",card_jsonl="cards-01.jsonl",raw_card_sha256=sha(raw),items=items))
if __name__=="__main__":main()
