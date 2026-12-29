"""Reopen existing .3dm files without the generator. Check boundaries, then render."""
import argparse
from collections import Counter
import hashlib
import json
from math import dist, isclose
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

PALETTE={"deck":"#4a6283","insulation":"#b99959","fall":"#9c743e","waterproofing":"#a74364","weather-finish":"#59617d",
 "edge-beam":"#38435d","parapet":"#65778f","coping":"#9c6e3f","gable-wall":"#70627b","ridge-beam":"#514c78",
 "seat":"#9f623e","ridge-cover":"#8c466f","access-wall":"#816b77","access-cap":"#4d6881","door-head":"#5d5985",
 "threshold":"#a16b43","landing-finish":"#b27e4f","trimmer":"#404d72","attic-ceiling":"#68758a",
 "opening":"#aa3257","datum":"#94662c"}
NAMES={"flat-parapet":"Flat roof / insulation, falls and parapet",
       "asymmetric-gable":"Asymmetric gable / verge and ridge",
       "access-attic":"Roof access / threshold, slab and attic apertures"}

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

def close_bounds(g,a,b):
    got=box(g)
    assert all(eq(x,y) for p,q in zip(got,(a,b)) for x,y in zip(p,q)),(got,a,b)

def inspect(path,c,L,S):
    raw=path.read_bytes(); doc=r.File3dm.Read(str(path))
    assert doc and doc.ArchiveVersion==80 and doc.Settings.ModelUnitSystem==r.UnitSystem.Millimeters
    assert sha(raw)==L["asset"]["source_sha256"] and len(raw)==L["asset"]["source_bytes"]
    assert sha(canon(c))==L["card_canonical_sha256"] and L["card_id"]==c["card_id"]
    assert L["frame"]==dict(signed_axes=[1,2,3],datum_um=[0,0,0])
    roles={p["role"] for p in c["components"]};tab={str(o.Attributes.Id):o for o in doc.Objects}
    count=Counter();by={};role_layers={};witness=[]
    assert len(tab)==len(doc.Objects)==len(L["members"])
    for p in L["members"]:
        k=p["key"];uid=p["selector"]["object_uuid"];o=tab[uid]
        layer=doc.Layers[o.Attributes.LayerIndex].Name;role=p["card_component_role"]
        assert layer==p["declared_layer"] and k==o.Attributes.Name and role in roles
        assert o.Attributes.GetUserString("card-component-role")==role
        assert (o.Attributes.GetUserString("material-role") or None)==p["declared_material_label"]
        g=o.Geometry;assert g.IsValid
        if role in {"opening","datum"}:
            assert isinstance(g,r.Curve) and g.IsClosed==(role=="opening")
        else:
            assert isinstance(g,r.Brep) and g.IsSolid and all(f.IsPlanar(.001) for f in g.Faces)
        count[type(g).__name__]+=1;role_layers[role]=layer;by[k]=(role,g)
        witness.append(dict(key=k,role=role,object_uuid=uid,type=type(g).__name__,
           vertex_bounds_mm=[[round(x,6) for x in p] for p in box(g)]))
    assert len(by)==len(tab)
    G={k:g for k,(_,g) in by.items()}; P={p["key"]:p for p in L["parameters"]}
    assert all(p["allowed_um"][0]<=p["value_um"]<=p["allowed_um"][1] for p in P.values())
    bearings=[]
    for c_ in L["contacts"]:
        if c_["intent"]=="bearing_transfer":
            a,b=c_["a"]["member"],c_["b"]["member"]
            assert c_["source_normal_a_to_b"]==[0,0,1]
            bearings.append(dict(a=a,b=b,area_mm2=exact_bearing(G[a],G[b])))
    mode=S["mode"];d={}
    if mode=="flat-parapet":
        x0=S["wall_mm"]; x1=S["width_mm"]; y=S["length_mm"]/2
        T=S["structural_depth_mm"]; I=S["insulation_mm"]; m=S["membrane_mm"]; W=S["finish_mm"]
        hi=S["screed_high_mm"]; lo=S["screed_low_mm"]
        z=lambda x: I+hi-(hi-lo)*(x-x0)/(x1-x0)
        for x in (x0+m+17,(x0+x1)/2,x1-17):
            occupancy(G["deck"],x,y,-T,0)
            occupancy(G["insulation"],x,y,0,I)
            occupancy(G["tapered-screed"],x,y,I,z(x))
            occupancy(G["folded-membrane"],x,y,z(x),z(x)+m)
            occupancy(G["surface-finish"],x,y,z(x)+m,z(x)+m+W)
        X=x0+m/2
        occupancy(G["parapet"],x0/2,y,0,S["parapet_top_mm"])
        occupancy(G["folded-membrane"],X,y,z(X),I+hi+S["return_height_mm"])
        assert not vertical_hits(G["surface-finish"],X,y)
        A=box(G["coping"]);assert eq(A[0][0],-S["coping_overhang_mm"]) and eq(A[1][0],x0+S["coping_overhang_mm"])
        f=vertical_hits(G["surface-finish"],x0+m+1,y)[-1]
        q=(hi-lo)/(x1-x0)
        h=f+q; l=vertical_hits(G["surface-finish"],x1-1,y)[-1]-q
        assert eq(h,S["finish_high_mm"]) and eq(l,S["finish_low_mm"]) and h>l
        assert P["finish-high-above-structure-top"]["value_um"]==round(h*1000)
        assert P["finish-low-above-structure-top"]["value_um"]==round(l*1000)
        d.update(structural_top_mm=0,structural_soffit_mm=-T,
          high_ffl_from_structural_top_mm=round(h,6),low_ffl_from_structural_top_mm=round(l,6),
          high_ffl_from_structural_soffit_mm=round(h+T,6),low_ffl_from_structural_soffit_mm=round(l+T,6),
          roofing_fall_percent=round(q*100,6),parapet_above_high_ffl_mm=round(S["parapet_top_mm"]-h,6),
          finish_layer_probe_stations=3,flash_upturn_from_substrate_mm=S["return_height_mm"],
          coping_overhang_mm=S["coping_overhang_mm"])
    elif mode=="asymmetric-gable":
        a=S["left_run_mm"];b=S["right_run_mm"];u=S["left_rise_mm"];v=S["right_rise_mm"];Z=S["ridge_top_mm"]
        W=S["finish_above_structural_top_mm"];T=S["soffit_vertical_offset_mm"];o=S["eave_overhang_mm"]
        left=lambda x:Z+(x-a)*u/a
        right=lambda x:Z-(x-a)*v/b
        for key,fn,points in (("west",left,(-o/2,a/2,a-70)),("east",right,(a+70,a+b/2,a+b+o/2))):
            for x in points:
                zz=fn(x);y=S["length_mm"]/2
                occupancy(G[key+"-slab"],x,y,zz-T,zz)
                ins=vertical_hits(G[key+"-insulation"],x,y)
                fin=vertical_hits(G[key+"-finish"],x,y)
                assert len(ins)==len(fin)==2 and eq(ins[0],zz) and eq(ins[1],fin[0]) and eq(fin[1],zz+W)
                if abs(x-a)==70:
                    occupancy(G["ridge-cover"],x,y,zz+W,zz+W+16)
        y=S["section_y_mm"]
        for x,fn in ((a/2,left),(a+b/2,right)):
            occupancy(G["front-gable"],x,y,0,fn(x)-T)
        occupancy(G["front-gable"],a+1,y,0,S["ridge_beam_bottom_mm"])
        assert eq(box(G["west-slab"])[0][0],-o) and eq(box(G["east-slab"])[1][0],a+b+o)
        assert eq(box(G["west-slab"])[0][1],-S["fin_overhang_mm"])
        assert eq(box(G["east-slab"])[1][1],S["length_mm"]+S["fin_overhang_mm"])
        close_bounds(G["ridge-line"],(a,-S["fin_overhang_mm"],Z),(a,S["length_mm"]+S["fin_overhang_mm"],Z))
        d.update(ridge_structural_top_mm=Z,ridge_structure_soffit_mm=Z-T,ridge_roof_finish_mm=Z+W,
                 left_rise_mm=u,left_run_mm=a,right_rise_mm=v,right_run_mm=b,left_slope_percent=round(100*u/a,6),
                 right_slope_percent=round(100*v/b,6),ridge_beam_soffit_mm=S["ridge_beam_bottom_mm"],
                 finish_to_structure_top_mm=W,finish_to_structure_soffit_mm=W+T,eave_overhang_each_mm=o,
                 gable_verge_overhang_each_mm=S["fin_overhang_mm"])
    else:
        T=S["structural_depth_mm"];roof=S["roof_finish_mm"]; drop=S["ceiling_drop_mm"]
        x0,x1,y0,y1=S["hole_mm"];X=(x0+x1)/2
        op=G["roof-opening"];att=G["attic-opening"]
        close_bounds(op,(x0,y0,0),(x1,y1,0));close_bounds(att,(x0,y0,-drop),(x1,y1,-drop))
        for dx in (.07,.5,.93):
            for dy in (.08,.5,.92):
                x=x0+(x1-x0)*dx;y=y0+(y1-y0)*dy
                assert not vertical_hits(G["deck"],x,y)
                assert not vertical_hits(G["attic-ceiling"],x,y)
                assert not vertical_hits(G["roof-insulation"],x,y)
                assert not vertical_hits(G["roof-finish"],x,y)
        for x,y in ((x0-25,(y0+y1)/2),(x1+25,(y0+y1)/2),(X,y0-25),(X,y1+25)):
            occupancy(G["deck"],x,y,-T,0)
            occupancy(G["attic-ceiling"],x,y,-drop-48,-drop)
        doorx0,doorx1,a,b=S["doorway_mm"];entry=S["threshold_mm"];dh=S["door_height_mm"]
        close_bounds(G["entry-opening"],(doorx0,a,entry),(doorx1,a,entry+dh))
        occupancy(G["threshold"],X,(a+b)/2,0,entry)
        occupancy(G["inner-landing"],X,(b+y0)/2,0,entry)
        occupancy(G["deck"],X,(b+y0)/2,-T,0)
        assert eq(box(G["door-left-wall"])[1][0],doorx0)
        assert eq(box(G["door-right-wall"])[0][0],doorx1)
        assert eq(box(G["door-lintel"])[0][2],entry+dh)
        assert eq(vertical_hits(G["roof-finish"],X,a-190)[-1],roof) and eq(entry-roof,S["threshold_above_roof_mm"])
        d.update(roof_opening_width_mm=x1-x0,roof_opening_length_mm=y1-y0,opening_clear_ray_count=9,
                 structural_top_mm=0,structural_soffit_mm=-T,roof_finish_mm=roof,
                 roof_finish_to_structure_soffit_mm=roof+T,attic_ceiling_mm=-drop,
                 solid_inside_landing_depth_mm=y0-b,entry_rough_width_mm=doorx1-doorx0,
                 threshold_above_roof_finish_mm=entry-roof,entry_clear_z_to_lintel_soffit_mm=dh)
    return by,role_layers,dict(sha256=sha(raw),bytes=len(raw),objects=len(by),readback=True,archive_version=80,
         reader="rhino3dm "+r.__version__,geometry_types=dict(count),mesh_objects=0,tomo3d_tested=False,
         dimensions=d,checked_bearing_interfaces=bearings,object_details=witness)

def legend(fig,roles):
    fig.legend([plt.Line2D([0],[0],lw=2,color=PALETTE[k]) for k in roles],[k.replace("-"," ") for k in roles],
               loc="lower center",ncol=4,fontsize=8.5,frameon=False,bbox_to_anchor=(.5,.009))
def axon(path,G,S):
    fig=plt.figure(figsize=(9,8.3))
    a=fig.add_axes([.07,.17,.86,.73],projection="3d",proj_type="ortho")
    from matplotlib.ticker import MaxNLocator
    a.xaxis.set_major_locator(MaxNLocator(nbins=6)); a.yaxis.set_major_locator(MaxNLocator(nbins=5)); a.zaxis.set_major_locator(MaxNLocator(nbins=5))
    allp=[]
    for role,g in G.values():
        es=edges(g);allp.extend(p for e in es for p in e)
        a.add_collection3d(Line3DCollection(es,colors=PALETTE[role],linewidths=.94,alpha=.86,
                                            linestyles="dashed" if isinstance(g,r.Curve) else "solid"))
    axes=list(zip(*allp))
    for xyzs,lim in zip(axes,(a.set_xlim,a.set_ylim,a.set_zlim)):
        lim(min(xyzs)-90,max(xyzs)+90)
    a.set_box_aspect([max(v)-min(v)+180 for v in axes]);a.view_init(elev=28,azim=-61)
    a.set(xlabel="X (mm)",ylabel="Y (mm)",zlabel="Z (mm)")
    fig.suptitle(NAMES[S["mode"]].upper()+"\nAXONOMETRIC · REOPENED 3DM",fontsize=13.5,weight="bold")
    legend(fig,list(dict.fromkeys(k for k,_ in G.values())))
    fig.savefig(path,dpi=157);plt.close(fig)

def section(path,G,S,dims):
    fig,(a,b)=plt.subplots(1,2,figsize=(12,5.9),gridspec_kw={"width_ratios":[1.65,1]})
    fig.subplots_adjust(bottom=.19,top=.81,wspace=.28)
    full=[]
    x_axis=0 if S["mode"]=="access-attic" else 1
    at=S["section_x_mm"] if x_axis==0 else S["section_y_mm"]
    for role,g in G.values():
        if not isinstance(g,r.Brep):continue
        es=slice_face(g,x_axis,at)
        a.add_collection(LineCollection(es,colors=PALETTE[role],linewidths=1.2))
        b.add_collection(LineCollection(es,colors=PALETTE[role],linewidths=1.45))
        full.extend(p for e in es for p in e)
    xx,zz=zip(*full)
    a.set(xlim=(min(xx)-150,max(xx)+150),ylim=(min(zz)-175,max(zz)+190),
          xlabel=("Y" if x_axis==0 else "X")+" cross-roof (mm)",ylabel="Z (mm)")
    a.set_title(f"SECTION  |  {'X' if x_axis==0 else 'Y'} = {at:.0f} mm")
    if S["mode"]=="flat-parapet":
        H=dims["high_ffl_from_structural_top_mm"];h=dims["low_ffl_from_structural_top_mm"];w=S["wall_mm"]
        b.set(xlim=(-140,w+1030),ylim=(-310,S["parapet_top_mm"]+200),title="PARAPET EDGE / LAYER DATUMS")
        b.annotate("Folded upturn",(w,S["insulation_mm"]+S["screed_high_mm"]+S["return_height_mm"]-7),(w+130,590),
                   arrowprops=dict(arrowstyle="->",color="#a74364"),fontsize=9,color="#a74364")
        a.text(S["width_mm"]*.44,315,f"Vertical finish offsets: {H:.1f} → {h:.0f} mm",fontsize=9,color="#534a65")
        b.axhline(0,color="#718094",lw=.55,ls=":")
        b.annotate("Structural top = 0",(w+350,0),(w+245,-90),fontsize=8,color="#4a6283")
    elif S["mode"]=="asymmetric-gable":
        R=S["left_run_mm"];H=S["ridge_top_mm"];s=S["ridge_beam_bottom_mm"]
        b.set(xlim=(R-500,R+500),ylim=(s-160,H+S["finish_above_structural_top_mm"]+200),title="RIDGE BEAM / BEARING SEATS")
        b.annotate("Level beam + sloped seats",(R,S["ridge_top_mm"]-S["soffit_vertical_offset_mm"]-85),(R-425,s-90),
                   arrowprops=dict(arrowstyle="->",color="#514c78"),fontsize=8,color="#514c78")
        a.text(R*.42,H+75,f'{dims["left_slope_percent"]:.1f}%  /  {dims["right_slope_percent"]:.1f}%',fontsize=9,color="#4a6283")
    else:
        _,_,y0,y1=S["hole_mm"];_,_,aY,bY=S["doorway_mm"]
        e=S["threshold_mm"]
        b.set(xlim=(aY-500,y0+290),ylim=(-S["ceiling_drop_mm"]-120,e+470),title="THRESHOLD / TRUE OPENING")
        b.annotate("Solid landing before aperture",(y0-145,e),(bY+160,e+255),
                   arrowprops=dict(arrowstyle="->",color="#a16b43"),fontsize=8,color="#a16b43")
        a.annotate("Roof & attic through opening",((y0+y1)/2,-S["ceiling_drop_mm"]/2),(y0+220,470),
                   arrowprops=dict(arrowstyle="->",color="#aa3257"),fontsize=8,color="#aa3257")
    for k in (a,b): k.set_aspect("equal");k.grid(alpha=.16)
    b.set(xlabel=("Y" if x_axis==0 else "X")+" (mm)",ylabel="Z (mm)")
    fig.suptitle(NAMES[S["mode"]].upper(),fontsize=13.5,weight="bold")
    legend(fig,list(dict.fromkeys(k for k,_ in G.values())))
    fig.savefig(path,dpi=157);plt.close(fig)

def main():
    cli=argparse.ArgumentParser();cli.add_argument("--output",type=Path,default=ROOT)
    out=cli.parse_args().output
    path=out/"cards-01.jsonl";raw=path.read_bytes();spec=read(out/"fixtures.json");index=[]
    for c in map(json.loads,raw.splitlines()):
        k=c["card_id"];p=out/"models"/k/(k+".3dm")
        lp=p.with_suffix(".link.json"); L=read(lp); S=spec[k]
        G,rl,proof=inspect(p,c,L,S); imgs={}
        for key,f,args in (("axon",axon,(G,S,)),("section",section,(G,S,proof["dimensions"]))):
            q=p.with_name(k+"-"+key+".png");f(q,*args)
            imgs[key]=dict(file=q.name,sha256=sha(q.read_bytes()))
        ms=p.with_name("manifest.json")
        dump(ms,dict(schema="tomoai.original-model-sidecar/1",items=[dict(card_id=k,model_file=p.name,
            source=c["source"],status="schematic",units="mm",role_layers=rl,verification=proof,
            origin="independently_authored",rights_status="unknown_local_review_only",
            sidecar_file=lp.name,sidecar_sha256=sha(lp.read_bytes()),card_canonical_sha256=sha(canon(c)),
            preview_file=imgs["axon"]["file"],previews=imgs,
            model_use="Original editable roof interface reference; not engineering or a waterproofing specification.",
            assumptions=["All elevations, slopes and widths are geometric example inputs or read-back results.",
              "Asymmetric gable layer thicknesses are vertical; horizontal beam caps and sloped seats are distinct faces.",
              "Plan openings represent 3D voids only where independently read back in the actual slab or attic geometry.",
              "Previews are extracted from independently reopened exact native archive geometry."],
            unknown_geometry=["Actual product build-ups, drainage sumps, coping drip cuts, movement joints, membrane laps and penetrations.",
                "Concrete rebar, load design, roof anchorage and facade/firestop assemblies.",
                "Equipment and full stair flight below roof access, project shaft liner or approvals."]) ]))
        index.append(dict(card_id=k,manifest=ms.relative_to(out).as_posix(),manifest_sha256=sha(ms.read_bytes())))
        print(k,proof["geometry_types"],len(proof["checked_bearing_interfaces"]),proof["dimensions"])
    dump(out/"family-index.json",dict(schema="tomoai.original-roof-family-index/1",card_jsonl=path.name,raw_card_sha256=sha(raw),
              canonical_definition="Compact UTF-8 JSON recursively sorted keys, quarantine only.",items=index))
if __name__=="__main__":main()
