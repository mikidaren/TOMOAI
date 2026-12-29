"""Reopen existing .3dm files without the generator. Check boundaries, then render."""
import argparse
from collections import Counter
import hashlib
import json
from math import isclose, pi, sqrt
from pathlib import Path
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.collections import LineCollection
from mpl_toolkits.mplot3d.art3d import Line3DCollection
import rhino3dm as r

ROOT=Path(__file__).resolve().parent
def read(p): return json.loads(p.read_text(encoding="utf-8"))
def sha(x): return hashlib.sha256(x).hexdigest()
def canon(x): return json.dumps(x,ensure_ascii=False,sort_keys=True,separators=(",",":")).encode()
def dump(p,x): p.write_text(json.dumps(x,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
def eq(a,b): return isclose(a,b,abs_tol=1e-7,rel_tol=0)
def xyz(p): return p.X,p.Y,p.Z
def edges(g):
    if isinstance(g,r.Brep):
        return [(xyz(e.PointAtStart),xyz(e.PointAtEnd)) for e in g.Edges]
    if isinstance(g,r.PolylineCurve):
        return [(xyz(g.Point(i)),xyz(g.Point(i+1))) for i in range(g.PointCount-1)]
    return [(xyz(g.PointAtStart),xyz(g.PointAtEnd))]
def box(g):
    coords=[xyz(v.Location) for v in g.Vertices] if isinstance(g,r.Brep) else [p for e in edges(g) for p in e]
    axes=list(zip(*coords))
    return tuple(tuple(v(a) for a in axes) for v in (min,max))
def slice_face(g,i,at):
    cut=set()
    for f in g.Faces:
        pts=set()
        for p,q in edges(f.DuplicateFace(False)):
            a=p[i]-at; b=q[i]-at
            if a*b<0:
                t=-a/(b-a)
                pts.add(tuple(round(u+t*(v-u),7) for j,(u,v) in enumerate(zip(p,q)) if j!=i))
        if pts:
            keys=sorted(pts)
            assert len(keys)%2==0
            cut.update((keys[j],keys[j+1]) for j in range(0,len(keys),2))
    return sorted(cut)

def n3(f):
    u,v=(f.Domain(i) for i in (0,1))
    n=xyz(f.NormalAt((u.T0+u.T1)/2,(v.T0+v.T1)/2))
    return tuple(-i for i in n) if f.OrientationIsReversed else n

def inside(x,y,segments):
    """Open-cell point in an exact projected edge arrangement (holes via parity)."""
    count=0
    for (a,b,_),(c,d,_) in segments:
        if (b>y)!=(d>y) and x<a+(y-b)*(c-a)/(d-b): count+=1
    return count%2==1

def vertical_hits(g,x,y):
    found=[]
    for f in g.Faces:
        n=n3(f)
        if abs(n[2])<1e-8: continue
        es=edges(f.DuplicateFace(False))
        if inside(x,y,es):
            a,b,c=es[0][0]
            v=c-(n[0]*(x-a)+n[1]*(y-b))/n[2]
            if not any(eq(v,z) for z in found): found.append(v)
    return sorted(found)

def occupancy(g,x,y,a,b):
    hit=vertical_hits(g,x,y)
    assert len(hit)==2 and eq(hit[0],a) and eq(hit[1],b),(x,y,hit,[a,b])

def horizontal_faces(g,sign):
    for f in g.Faces:
        nx,ny,nz=n3(f)
        if eq(nx,0) and eq(ny,0) and eq(nz,sign):
            es=edges(f.DuplicateFace(False))
            yield es[0][0][2],es

def exact_bearing(g,h):
    area=0
    for za,ea in horizontal_faces(g,1):
        for zb,eb in horizontal_faces(h,-1):
            if not eq(za,zb): continue
            # Native face loops here are rectilinear at horizontal bearings,
            # including the large slab face with a genuine inner loop.
            assert all(eq(a[0],b[0]) or eq(a[1],b[1]) for a,b in ea+eb)
            xs,ys=([*sorted({round(p[i],8) for e in ea+eb for p in e})] for i in (0,1))
            for a,b in zip(xs,xs[1:]):
                for c,d in zip(ys,ys[1:]):
                    x=(a+b)/2;y=(c+d)/2
                    if inside(x,y,ea) and inside(x,y,eb):
                        area+=(b-a)*(d-c)
    assert area>0
    return round(area,6)

PALETTE={"pad":"#4b6385","pedestal":"#6d6b82","column":"#335879","grade-seat":"#977347","grade-beam":"#384d70",
 "stem-wall":"#70627d","ring-beam":"#42567a","wall-above":"#816d7c","dpc":"#ae426c",
 "foundation-blinding":"#a4865a","subfloor-blinding":"#a3824c","membrane":"#a53666","floor":"#557593",
 "finish":"#aa7539","pile":"#4c6487","pile-cap":"#365b79","raft":"#4d7090","opening":"#a92e56","datum":"#986730"}
LABELS={"stepped-pad":"Stepped column footing and grade beam",
        "wall-strip":"Strip footing, ring beam and wall sleeve",
        "piled-raft":"Piled raft and basement floor interface"}
def ring_circles(g):
    return sorted((t for e in g.Edges if (t:=e.TryGetCircle()) is not None),key=lambda k:k.Center.Z)
def circ_bounds(g):
    circles=ring_circles(g)
    if not circles:return box(g)
    assert len(circles)==2
    a,b=circles
    return ((a.Center.X-a.Radius,a.Center.Y-a.Radius,a.Center.Z),
            (b.Center.X+b.Radius,b.Center.Y+b.Radius,b.Center.Z))
def disk_to_cap(pile,cap):
    circles=ring_circles(pile); assert len(circles)==2
    top=circles[-1];x,y,z=xyz(top.Center);R=top.Radius
    F=[f for f in pile.Faces if f.IsPlanar(.001) and eq(n3(f)[2],1)]
    assert len(F)==1
    de=F[0].DuplicateFace(False).Edges
    assert len(de)==1 and de[0].TryGetCircle() is not None and eq(de[0].TryGetCircle().Radius,R)
    # The receiving underside is a full rectangular Brep face and
    # all horizontal extremal points of the exact disk are inside it.
    C=[edges(f.DuplicateFace(False)) for f in cap.Faces if eq(n3(f)[2],-1)]
    assert len(C)==1 and len(C[0])==4 and eq(C[0][0][0][2],z)
    assert all(inside(a,b,C[0]) for a,b in ((x-R,y),(x+R,y),(x,y-R),(x,y+R)))
    return pi*R*R
def ray_y(g,x,z):
    # In the strip foundation, the sleeve is a horizontal Y-axis through-hole.
    hits=[]
    for f in g.Faces:
        n=n3(f)
        if abs(n[1])<1e-10:continue
        es=edges(f.DuplicateFace(False))
        pr=[((a[0],a[2],a[1]),(b[0],b[2],b[1])) for a,b in es]
        if inside(x,z,pr):
            a,b,c=es[0][0]
            y=b-(n[0]*(x-a)+n[2]*(z-c))/n[1]
            if not any(eq(y,v) for v in hits):hits.append(y)
    return sorted(hits)
def close_bounds(g,a,b):
    got=circ_bounds(g) if isinstance(g,r.Brep) else box(g)
    assert all(eq(x,y) for p,q in zip(got,(a,b)) for x,y in zip(p,q)),(got,a,b)

def inspect(path,c,L,S):
    raw=path.read_bytes();doc=r.File3dm.Read(str(path))
    assert doc and doc.ArchiveVersion==80 and doc.Settings.ModelUnitSystem==r.UnitSystem.Millimeters
    assert L["asset"]["source_sha256"]==sha(raw) and L["asset"]["source_bytes"]==len(raw)
    assert L["card_id"]==c["card_id"] and L["card_canonical_sha256"]==sha(canon(c))
    assert L["frame"]==dict(signed_axes=[1,2,3],datum_um=[0,0,0])
    tab={str(o.Attributes.Id):o for o in doc.Objects}
    comp={p["role"] for p in c["components"]}
    assert len(tab)==len(doc.Objects)==len(L["members"])
    allg={};typ=Counter();rl={}; list_witness=[]
    for m in L["members"]:
        uid=m["selector"]["object_uuid"];k=m["key"];o=tab[uid];g=o.Geometry
        role=m["card_component_role"];layer=doc.Layers[o.Attributes.LayerIndex].Name
        assert role in comp and k==o.Attributes.Name and layer==m["declared_layer"]
        assert role==o.Attributes.GetUserString("card-component-role") and g.IsValid
        assert (o.Attributes.GetUserString("material-role") or None)==m["declared_material_label"]
        if role in {"opening","datum"}:
            assert isinstance(g,r.Curve) and g.IsClosed==(role=="opening")
            bb=box(g)
        else:
            assert isinstance(g,r.Brep) and g.IsSolid
            bb=circ_bounds(g) if role=="pile" else box(g)
            assert (sum(f.IsCylinder(.001) for f in g.Faces)==1 and len(g.Faces)==3) if role=="pile" else all(f.IsPlanar(.001) for f in g.Faces)
        allg[k]=(role,g);rl[role]=layer;typ[type(g).__name__]+=1
        list_witness.append(dict(key=k,role=role,object_uuid=uid,type=type(g).__name__,
             exact_bounds_mm=[[round(x,6) for x in p] for p in bb]))
    assert len(allg)==len(tab)
    G={k:g for k,(_,g) in allg.items()};B={k:box(g) for k,g in G.items() if allg[k][0]!="pile"}
    Params={p["key"]:p for p in L["parameters"]}
    assert all(p["allowed_um"][0]<=p["value_um"]<=p["allowed_um"][1] for p in Params.values())
    bearings=[]
    for p in L["contacts"]:
        if p["intent"]!="bearing_transfer":continue
        a,b=(p[j]["member"] for j in ("a","b")); assert p["source_normal_a_to_b"]==[0,0,1]
        if allg[a][0]=="pile":
            area=disk_to_cap(G[a],G[b]);method="exact circular cap inside rectangular underside"
        else:
            area=exact_bearing(G[a],G[b]);method="planar face loops, actual holes excluded"
        bearings.append(dict(a=a,b=b,area_mm2=round(area,6),method=method))
    mode=S["mode"]
    F=S["floor_finish_mm"];T=S["floor_top_mm"];U=S["floor_soffit_mm"];m=S["membrane_mm"];l=S["blind_mm"]
    assert F>T>U
    def layer(prefix,x,y):
        occupancy(G[prefix+"finish"],x,y,T,F)
        occupancy(G[prefix+"floor"],x,y,U,T)
        occupancy(G[prefix+"membrane"],x,y,U-m,U)
        occupancy(G[prefix+"blinding"],x,y,U-m-l,U-m)
    dims=dict(project_zero_mm=0,finished_floor_mm=F,structural_floor_top_mm=T,structural_floor_soffit_mm=U,
              finish_to_structural_top_mm=F-T,finish_to_soffit_mm=F-U,membrane_below_structure_mm=m,
              blinding_bottom_outside_penetrations_mm=U-m-l)
    if mode=="stepped-pad":
        Z=S["pad_bottom_mm"]; M=S["pad_step_mm"]; A=S["pedestal_top_mm"]
        beamtop=S["beam_top_mm"];beambot=S["beam_soffit_mm"]
        occupancy(G["lower-step"],0,0,Z,M);occupancy(G["upper-step"],0,0,M,A)
        assert eq(box(G["column"])[0][2],A)
        assert eq(B["grade-seat"][1][2],beambot) and eq(B["grade-beam"][0][2],beambot)
        assert eq(B["grade-beam"][1][2],beamtop)
        assert eq(B["grade-seat"][1][0]-B["grade-seat"][0][0],S["beam_seat_mm"])
        assert eq(B["grade-beam"][0][0],B["column"][1][0])
        a,b,c0,d=S["column_opening_mm"]
        close_bounds(G["column-isolation-boundary"],(a,c0,T),(b,d,T))
        C=B["column"]
        assert eq(C[0][0]-a,S["isolation"]) and eq(b-C[1][0],S["isolation"]) and eq(C[0][1]-c0,S["isolation"]) and eq(d-C[1][1],S["isolation"])
        for x,y in ((0,0),((a+C[0][0])/2,0),((b+C[1][0])/2,0),(0,(d+C[1][1])/2)):
            for k in ("ground-floor","ground-finish","ground-membrane","ground-blinding"):
                assert not vertical_hits(G[k],x,y)
        for x,y in ((a-80,0),(b+80,0),(0,d+80)):
            layer("ground-",x,y)
        assert Params["pad-bottom-depth-below-zero"]["value_um"]==-Z*1000
        dims.update(pad_base_mm=Z,pad_step_top_mm=M,column_foot_mm=A,grade_beam_top_mm=beamtop,
                    grade_beam_soffit_mm=beambot,grade_beam_seat_length_mm=S["beam_seat_mm"],
                    beam_to_floor_vertical_clearance_mm=U-beamtop,column_floor_isolation_each_mm=S["isolation"],
                    floor_isolation_opening_checks=4)
    elif mode=="wall-strip":
        h=S["stem_mm"]; p0,p1,z0,z1=S["port_rect"];X=(p0+p1)/2;Z=(z0+z1)/2
        close_bounds(G["sleeve-edge"],(p0,-h/2,z0),(p1,-h/2,z1))
        for x in (p0+10,X,p1-10):
            for z in (z0+10,Z,z1-10):
                assert ray_y(G["foundation-wall"],x,z)==[]
        for x,z in ((X,z0-10),(X,z1+10),(p0-20,Z),(p1+20,Z)):
            yy=ray_y(G["foundation-wall"],x,z)
            assert len(yy)==2 and eq(yy[0],-h/2) and eq(yy[1],h/2)
        occupancy(G["strip-footing"],X,0,S["foot_bottom_mm"],S["foot_top_mm"])
        occupancy(G["ring-beam"],X,0,S["ring_soffit_mm"],S["ring_top_mm"])
        occupancy(G["dpc"],X,0,S["ring_top_mm"],S["ring_top_mm"]+S["dpc_mm"])
        assert eq(B["upper-wall"][0][2],S["ring_top_mm"]+S["dpc_mm"])
        layer("left-",X,-h/2-160);layer("right-",X,h/2+160)
        assert eq(B["right-floor"][0][1]-B["upper-wall"][1][1],S["wall_floor_clear_mm"])
        assert eq(B["upper-wall"][0][1]-B["left-floor"][1][1],S["wall_floor_clear_mm"])
        dims.update(strip_base_mm=S["foot_bottom_mm"],wall_foot_mm=S["foot_top_mm"],ring_beam_soffit_mm=S["ring_soffit_mm"],
           ring_beam_top_mm=S["ring_top_mm"],dpc_top_mm=S["ring_top_mm"]+S["dpc_mm"],sleeve_clear_width_mm=p1-p0,
           sleeve_clear_height_mm=z1-z0,sleeve_sill_mm=z0,sleeve_clear_ray_count=9,floor_wall_clear_each_mm=S["wall_floor_clear_mm"])
    else:
        a,b,c0,d=S["pit_rect"];cap=S["cap_rect"]; CX,CY=S["column_core"]
        close_bounds(G["pit-opening"],(a,c0,T),(b,d,T))
        close_bounds(G["cap-footprint"],(cap[0],cap[2],U),(cap[1],cap[3],U))
        for x in (a+15,(a+b)/2,b-15):
            for y in (c0+15,(c0+d)/2,d-15):
                for key in ("raft","floor-finish","raft-blinding","underside-membrane"):
                    assert not vertical_hits(G[key],x,y)
        for x,y in ((a-40,(c0+d)/2),(b+40,(c0+d)/2),((a+b)/2,d+40)):
            occupancy(G["raft"],x,y,U,T);occupancy(G["floor-finish"],x,y,T,F)
            occupancy(G["underside-membrane"],x,y,U-m,U)
            occupancy(G["raft-blinding"],x,y,U-m-l,U-m)
        occupancy(G["pile-cap"],CX,CY,S["cap_bottom_mm"],U)
        occupancy(G["raft"],CX,CY,U,T)
        assert eq(B["basement-column"][0][2],T) and not vertical_hits(G["floor-finish"],CX,CY)
        assert not vertical_hits(G["underside-membrane"],CX,CY) and not vertical_hits(G["raft-blinding"],CX,CY)
        for key,x,y in S["piles"]:
            circles=ring_circles(G[key]); assert len(circles)==2
            assert all(eq(c.Center.X,x) and eq(c.Center.Y,y) and eq(c.Diameter,S["pile_d_mm"]) for c in circles)
            assert eq(circles[1].Center.Z,S["cap_bottom_mm"]) and eq(circles[0].Center.Z,circles[1].Center.Z-S["pile_len_mm"])
        assert Params["basement-ffl-depth-below-zero"]["value_um"]==-F*1000
        dims.update(cap_top_mm=U,cap_bottom_mm=S["cap_bottom_mm"],analytical_pile_count=len(S["piles"]),
             pile_diameter_mm=S["pile_d_mm"],pile_head_z_mm=S["cap_bottom_mm"],
             pile_bearing_area_each_mm2=round(pi*(S["pile_d_mm"]/2)**2,6),
             slab_opening_width_mm=b-a,slab_opening_length_mm=d-c0,slab_opening_clear_ray_count=9,
             basement_finish_isolation_mm=S["side_clear_mm"])
    zkeys = ("project_zero","finished_floor","structural_floor_top","structural_floor_soffit",
             "blinding_bottom_outside_penetrations","pad_base","pad_step_top","column_foot",
             "grade_beam_top","grade_beam_soffit","strip_base","wall_foot","ring_beam_soffit",
             "ring_beam_top","dpc_top","sleeve_sill","cap_top","cap_bottom","pile_head_z")
    dims["measured_signed_elevations_um"]={k+"_um":round(dims[k+"_mm"]*1000) for k in zkeys if k+"_mm" in dims}
    return allg,rl,dict(sha256=sha(raw),bytes=len(raw),objects=len(allg),readback=True,
       reader="rhino3dm "+r.__version__,archive_version=80,mesh_objects=0,geometry_types=dict(typ),tomo3d_tested=False,
       dimensions=dims,checked_bearing_interfaces=bearings,object_details=list_witness)

def legend(fig,roles):
    fig.legend([plt.Line2D([0],[0],lw=2,color=PALETTE[k]) for k in roles],[k.replace("-"," ") for k in roles],
       loc="lower center",ncol=4,fontsize=8.5,frameon=False,bbox_to_anchor=(.5,.025))
def stroke(g,role):
    if role!="pile":return [[a,b] for a,b in edges(g)]
    circles=ring_circles(g)
    traced=[[xyz(c.PointAt(i*2*pi/40)) for i in range(41)] for c in circles]
    for i in range(8):traced.append([xyz(c.PointAt(i*2*pi/8)) for c in circles])
    return traced
def axon(path,G,S):
    fig=plt.figure(figsize=(9.0,7.8))
    # Explicit figure region ensures the legend never overlaps the Z/X/Y axes.
    a=fig.add_axes((.04,.19,.92,.69),projection="3d",proj_type="ortho")
    allp=[];roles=[]
    for k,(role,g) in G.items():
        if k=="project-zero":continue  # The separate project datum is outside the basement viewport.
        es=stroke(g,role);allp.extend(p for e in es for p in e);roles.append(role)
        a.add_collection3d(Line3DCollection(es,colors=PALETTE[role],linewidths=.9,alpha=.85,
                                            linestyles="dashed" if isinstance(g,r.Curve) else "solid"))
    bounds=list(zip(*allp))
    for values,lim in zip(bounds,(a.set_xlim,a.set_ylim,a.set_zlim)):lim(min(values)-120,max(values)+120)
    a.set_box_aspect([max(v)-min(v)+240 for v in bounds]);a.view_init(elev=27,azim=-64)
    a.set(xlabel="X (mm)",ylabel="Y (mm)",zlabel="Project Z (mm)")
    foot=" · PROJECT ZERO ABOVE CROP" if S["mode"]=="piled-raft" else ""
    fig.suptitle(LABELS[S["mode"]].upper()+"\nREOPENED ARCHIVE AXONOMETRIC"+foot,fontsize=13,weight="bold",y=.96)
    legend(fig,list(dict.fromkeys(roles)))
    fig.savefig(path,dpi=155);plt.close(fig)

def cut(g,role,axis,needle):
    if role!="pile":return slice_face(g,axis,needle)
    lo,hi=ring_circles(g);center=xyz(lo.Center)
    rem=lo.Radius**2-(center[axis]-needle)**2
    if rem<=0:return []
    h=sqrt(rem);C=center[1-axis]
    v=[(C-h,lo.Center.Z),(C+h,lo.Center.Z),(C+h,hi.Center.Z),(C-h,hi.Center.Z)]
    return list(zip(v,[*v[1:],v[0]]))

def section(path,G,S,D):
    fig,(a,b)=plt.subplots(1,2,figsize=(12.3,6.0),gridspec_kw={"width_ratios":[1.48,1]})
    fig.subplots_adjust(bottom=.21,top=.80,wspace=.30)
    mode=S["mode"]; main=S["section_y_mm"]
    cut2=(0,S["section_x_mm"]) if mode=="wall-strip" else ((1,S["section_alt_y_mm"]) if mode=="piled-raft" else (1,main))
    for panel,axis,at in ((a,1,main),(b,*cut2)):
        P=[]
        for role,g in G.values():
            if not isinstance(g,r.Brep):continue
            es=cut(g,role,axis,at)
            panel.add_collection(LineCollection(es,colors=PALETTE[role],linewidths=1.25 if panel is a else 1.5))
            P.extend(p for e in es for p in e)
        X,Z=zip(*P)
        panel.set(xlim=(min(X)-175,max(X)+170),ylim=(min(Z)-160,max(Z)+185),
             xlabel=("X" if axis==1 else "Y")+" (mm)",ylabel="Project Z (mm)",title=f"SECTION  |  {'Y' if axis==1 else 'X'} = {at:g} mm")
        panel.grid(alpha=.17);panel.set_aspect("equal")
    if mode=="stepped-pad":
        b.set(title="COLUMN-FOOT / BEAM SEAT",xlim=(-730,1040),ylim=(S["pad_bottom_mm"]-65,S["beam_top_mm"]+550))
        b.annotate(f'Foot {D["column_foot_mm"]:g} mm',(0,D["column_foot_mm"]),(-675,D["column_foot_mm"]+260),
                  fontsize=9,arrowprops=dict(arrowstyle="->",color="#335879"))
        b.annotate(f'Beam soffit {D["grade_beam_soffit_mm"]:g}',(400,D["grade_beam_soffit_mm"]),(520,D["grade_beam_soffit_mm"]-240),
                  fontsize=8,arrowprops=dict(arrowstyle="->",color="#384d70"))
    if mode=="wall-strip":
        x0,x1,z0,z1=S["port_rect"]
        a.annotate("Through sleeve (not a drawn symbol)",((x0+x1)/2,(z0+z1)/2),(x0-1360,z1+415),
                  fontsize=8,arrowprops=dict(arrowstyle="->",color="#a92e56"))
        b.set_title("CROSS-SECTION THROUGH SLEEVE")
        b.annotate("Ring beam above sleeve",(0,S["ring_top_mm"]-170),(-1230,S["ring_top_mm"]+360),
                   fontsize=8,arrowprops=dict(arrowstyle="->",color="#42567a"))
    if mode=="piled-raft":
        a.set_title("PILE-ROW SECTION / OPEN PIT")
        b.set_title("COLUMN, CAP & FFL  |  CENTRE SECTION")
        X,Y=S["column_core"];base=S["cap_bottom_mm"];F=S["floor_finish_mm"]
        b.set(xlim=(X-1300,X+1530),ylim=(base-90,F+805))
        b.annotate(f'Basement FFL {F:g} mm',(X+750,F),(X+170,F+435),fontsize=8,color="#986730",
                   arrowprops=dict(arrowstyle="->",color="#986730"))
        a.annotate("True raft/pit opening",(sum(S["pit_rect"][:2])/2,S["floor_soffit_mm"]),(3820,S["floor_soffit_mm"]-780),
                   fontsize=8,color="#a92e56",arrowprops=dict(arrowstyle="->",color="#a92e56"))
    fig.suptitle(LABELS[mode].upper(),fontsize=13,weight="bold",y=.94)
    legend(fig,list(dict.fromkeys(k for k,_ in G.values())))
    fig.savefig(path,dpi=157);plt.close(fig)

def main():
    cli=argparse.ArgumentParser();cli.add_argument("--output",type=Path,default=ROOT)
    out=cli.parse_args().output
    path=out/"cards-01.jsonl";raw=path.read_bytes();spec=read(out/"fixtures.json");idx=[]
    for c in map(json.loads,raw.splitlines()):
        k=c["card_id"];p=out/"models"/k/(k+".3dm");lp=p.with_suffix(".link.json");L=read(lp);S=spec[k]
        G,rl,proof=inspect(p,c,L,S)
        imgs={}
        for key,f,args in (("axon",axon,(G,S,)),("section",section,(G,S,proof["dimensions"]))):
            q=p.with_name(k+"-"+key+".png");f(q,*args)
            imgs[key]=dict(file=q.name,sha256=sha(q.read_bytes()))
        ms=p.with_name("manifest.json")
        dump(ms,dict(schema="tomoai.original-model-sidecar/1",items=[dict(card_id=k,model_file=p.name,source=c["source"],
            status="schematic",units="mm",role_layers=rl,verification=proof,
            origin="independently_authored",rights_status="unknown_local_review_only",
            sidecar_file=lp.name,sidecar_sha256=sha(lp.read_bytes()),card_canonical_sha256=sha(canon(c)),
            preview_file=imgs["axon"]["file"],previews=imgs,
            model_use="Original foundation geometry/reference assembly. Does not authorize engineering or excavation.",
            assumptions=["Project zero is the ground-floor finished plane; basement FFL has its own negative Z.",
               "Depth keys in the sidecar are positive magnitudes below project zero; manifest readings and card Z ranges preserve signs.",
               "Representative exact bearing interfaces use source +Z; not assessed for strength or load.",
               "Concrete, bedding, floor finish and moisture arrangements are editable exact envelopes only."],
            unknown_geometry=["Soil and water levels, load/settlement design, piles below stated cut, structural steel/reinforcement, and anchors.",
               "Cap penetration waterproofing, sleeves and trims, laps and actual project materials.",
               "Ring beam corners, grade beam far termination, foundation geotechnical and project service design."])]))
        idx.append(dict(card_id=k,manifest=ms.relative_to(out).as_posix(),manifest_sha256=sha(ms.read_bytes())))
        print(k,proof["geometry_types"],len(proof["checked_bearing_interfaces"]),proof["dimensions"])
    dump(out/"family-index.json",dict(schema="tomoai.original-foundation-family-index/1",card_jsonl=path.name,raw_card_sha256=sha(raw),
       canonical_definition="Compact UTF-8 JSON recursively sorted keys, quarantine only.",items=idx))
if __name__=="__main__":main()
