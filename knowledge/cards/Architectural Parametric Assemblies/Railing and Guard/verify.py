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
PALETTE={"slab":"#526780","edge-upstand":"#707991","finish":"#aa7940","post":"#1e537c",
    "cap-rail":"#143c61","lower-rail":"#49647b","infill":"#368498","baluster":"#318697",
    "base-plate":"#924d30","end-plate":"#8d492d","bracket":"#ba654a","column":"#575567",
    "shear-wall":"#67607e","infill-wall":"#b07671","opening-edge":"#ac2c55",
    "finished-datum":"#b07739","end-clearance":"#943d86"}
LABELS={"stair-transition":"Stair and landing | continuous guard transition",
    "balcony-guard":"Balcony and atrium | edge-mounted guard",
    "end-restraint":"Guard end | column, shear wall and infill separation"}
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
def aligned_face_boxes(g,n):
    axis=next(i for i,v in enumerate(n) if v)
    for f in g.Faces:
        u,v=(f.Domain(i) for i in (0,1))
        m=xyz(f.NormalAt((u.T0+u.T1)/2,(v.T0+v.T1)/2))
        if f.OrientationIsReversed:
            m=tuple(-x for x in m)
        if all(eq(a,b) for a,b in zip(m,n)):
            b=box(f.DuplicateFace(False))
            if eq(b[0][axis],b[1][axis]): yield b
def axial_contact(A,B,n):
    axis=next(i for i,v in enumerate(n) if v)
    sizes=[]
    for a in aligned_face_boxes(A,n):
        for b in aligned_face_boxes(B,tuple(-i for i in n)):
            if eq(a[0][axis],b[0][axis]):
                overlap=[min(a[1][i],b[1][i])-max(a[0][i],b[0][i]) for i in range(3) if i!=axis]
                if all(v>1e-6 for v in overlap): sizes.append(overlap[0]*overlap[1])
    assert sizes
    return round(max(sizes),5)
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

def inspect(model,card,link,sp):
    doc=r.File3dm.Read(str(model))
    digest=sha(model.read_bytes())
    assert doc and doc.ArchiveVersion==80 and doc.Settings.ModelUnitSystem==r.UnitSystem.Millimeters
    assert link["asset"]["source_sha256"]==digest and link["asset"]["source_bytes"]==model.stat().st_size
    assert link["card_id"]==card["card_id"] and link["card_canonical_sha256"]==sha(canon(card))
    assert link["frame"]==dict(signed_axes=[1,2,3],datum_um=[0,0,0])
    tab={str(o.Attributes.Id):o for o in doc.Objects}
    assert len(tab)==len(doc.Objects)==len(link["members"])
    members={}; role_layers={}; types=Counter(); profile=[]
    card_roles={c["role"] for c in card["components"]}
    for m in link["members"]:
        uid=m["selector"]["object_uuid"]
        o=tab[uid]; g=o.Geometry; role=m["card_component_role"]
        assert uid==str(o.Attributes.Id) and m["key"]==o.Attributes.Name and role in card_roles
        assert doc.Layers[o.Attributes.LayerIndex].Name==m["declared_layer"]
        assert o.Attributes.GetUserString("card-component-role")==role and g.IsValid
        assert (o.Attributes.GetUserString("material-role") or None)==m["declared_material_label"]
        if role in {"opening-edge","finished-datum","end-clearance"}:
            assert isinstance(g,r.Curve)
        else:
            assert isinstance(g,r.Brep) and g.IsSolid and all(f.IsPlanar(.001) for f in g.Faces)
        role_layers[role]=m["declared_layer"]
        members[m["key"]]=(role,g); types[type(g).__name__]+=1
        profile.append(dict(key=m["key"],role=role,object_uuid=uid,type=type(g).__name__,
                            vertex_bounds_mm=[[round(x,6) for x in p] for p in box(g)]))
    assert len(members)==len(tab)
    G={k:g for k,(_,g) in members.items()}
    params={r["key"]:r for r in link["parameters"]}
    assert all(x["allowed_um"][0]<=x["value_um"]<=x["allowed_um"][1] for x in params.values())
    bearings=[]; anchor_checks=[]
    for c in link["contacts"]:
        a,b=[c[k]["member"] for k in ("a","b")]
        if c["intent"]=="bearing_transfer":
            n=c["source_normal_a_to_b"]
            assert n==[0,0,1]
            bearings.append(dict(a=a,b=b,area_mm2=axial_contact(G[a],G[b],n)))
        if c["evidence_key"]=="structural-anchorage":
            n=c["source_normal_a_to_b"]
            A,B=box(G[a]),box(G[b]); axis=next(i for i,v in enumerate(n) if v)
            assert eq(A[int(n[axis]>0)][axis],B[int(n[axis]<0)][axis])
            anchor_checks.append(dict(a=a,b=b,area_mm2=axial_contact(G[a],G[b],n)))
    F=box(G["finish"])
    assert eq(F[1][2]-F[0][2],sp["finish_mm"]) if sp["mode"]!="stair-transition" else True
    assert params["finish-build-up"]["value_um"]==sp["finish_mm"]*1000
    mode=sp["mode"]; height=sp["top_height_mm"]
    assert params["rail-height-vertical"]["value_um"]==height*1000
    dims=dict(rail_height_from_finished_mm=height,finish_to_structure_top_mm=sp["finish_mm"])
    if mode=="stair-transition":
        N=sp["n"]; run=sp["run_mm"]; h=sp["rise_mm"]; b=sp["going_mm"]; top=G["continuous-top-rail"]
        assert run==(N-1)*b and sp["landing_finish_mm"]==N*h
        seq=[(xyz(G["walking-datum"].Point(j))) for j in range(G["walking-datum"].PointCount)]
        shape={(round(x,7),round(z,7)) for e in edges(G["finish"]) for x,y,z in e
               if eq(y,100)}
        rail=[[(x,z) for x,y,z in e] for e in edges(top) if all(eq(p[1],27) for p in e)]
        segment=[e for e in rail if {e[0][0],e[1][0]}=={0,run} and eq(max(z for _,z in e),N*h+height)]
        flat=[e for e in rail if all(eq(z,N*h+height) for _,z in e)]
        assert len(segment)==len(flat)==1
        sa=sorted(segment[0]); fa=sorted(flat[0]); assert sa[-1]==fa[0]
        for j,(x,y,z) in enumerate(seq[:-1]):
            assert eq(x,j*b) and eq(z,(j+1)*h) and (x,z) in shape
            assert eq(sa[0][1]+(sa[1][1]-sa[0][1])*x/run-z,height)
        assert eq(fa[1][1]-seq[-1][2],height)
        for i in range(1,N):
            x=i*b; z=(i+1)*h
            assert (x,z+sp["panel_gap_mm"]) in {(round(a,6),round(c,6)) for e in edges(G["stair-panel"]) for a,_,c in e}
        dims.update(riser_count=N,going_mm=b,riser_mm=h,transition_at_x_mm=run,nosing_stations_verified=N,
                    landing_finish_mm=N*h,panel_cut_at_nosing_gap_mm=sp["panel_gap_mm"])
    elif mode=="balcony-guard":
        A=G["top-rail"]; assert eq(box(A)[1][2]-F[1][2],height)
        U=box(G["edge-upstand"]); B=box(G["bottom-rail-0"])
        assert eq(U[1][2]-F[1][2],sp["upstand_mm"])
        assert eq(B[0][2]-U[1][2],sp["under_rail_gap_mm"])
        witnesses=[]
        for i in range(2):
            group=[(box(g),k) for k,g in G.items() if k.startswith(f"baluster-{i}-")]
            group.sort()
            interval=(box(G[f"post-{i}"])[1][0],box(G[f"post-{i+1}"])[0][0])
            lo=interval[0]
            for bb,k in group:
                witnesses.append(bb[0][0]-lo); lo=bb[1][0]
                assert eq(bb[1][0]-bb[0][0],sp["picket_width_mm"])
                assert eq(bb[0][2],B[1][2])
            witnesses.append(interval[1]-lo)
        assert 0<min(witnesses)<=max(witnesses)<=sp["picket_clear_max_mm"]+1e-7
        dims.update(max_picket_clear_mm=round(max(witnesses),6),picket_openings_checked=len(witnesses),
                    finish_to_upstand_mm=sp["upstand_mm"],gap_from_upstand_to_lower_rail_mm=sp["under_rail_gap_mm"])
    else:
        A=box(G["top-rail"]); C=box(G["column"]); W=box(G["infill-wall"])
        assert eq(A[1][2]-F[1][2],height) and eq(W[0][0]-A[1][0],sp["infill_gap_mm"])
        assert eq(A[0][0]-C[1][0],sp["end_plate_mm"])
        assert eq(A[0][1]-box(G["shear-wall"])[1][1],sp["side_wall_gap_mm"])
        assert eq(dist(*edges(G["end-gap-witness"])[0]),sp["infill_gap_mm"])
        assert len(anchor_checks)==5
        dims.update(infill_wall_end_gap_mm=sp["infill_gap_mm"],side_shear_wall_offset_mm=sp["side_wall_gap_mm"],
                    column_spacing_filled_by_plate_mm=sp["end_plate_mm"])
    return members,role_layers,dict(sha256=digest,bytes=model.stat().st_size,objects=len(tab),
        readback=True,archive_version=80,reader="rhino3dm "+r.__version__,geometry_types=dict(types),
        mesh_objects=0,tomo3d_tested=False,dimensions=dims,checked_bearing_interfaces=bearings,
        checked_structural_anchorage_interfaces=anchor_checks,object_details=profile)
def legend(fig,roles):
    fig.legend([plt.Line2D([0],[0],lw=2,color=PALETTE[k]) for k in roles],
               [k.replace("-"," ") for k in roles],loc="lower center",ncol=5,
               fontsize=8,frameon=False,bbox_to_anchor=(.5,.008))
def axon(path,G,sp):
    fig=plt.figure(figsize=(9,7.2),layout="constrained")
    a=fig.add_subplot(projection="3d",proj_type="ortho")
    coords=[]
    for role,g in G.values():
        edge=edges(g); coords.extend(p for e in edge for p in e)
        a.add_collection3d(Line3DCollection(edge,colors=PALETTE[role],linewidths=1 if not isinstance(g,r.Brep) else .82,
                                           linestyles="dashed" if not isinstance(g,r.Brep) else "solid",alpha=.83))
    axes=list(zip(*coords))
    for v,limits in zip(axes,(a.set_xlim,a.set_ylim,a.set_zlim)):
        limits(min(v)-70,max(v)+70)
    a.set_box_aspect([max(v)-min(v)+140 for v in axes])
    a.view_init(elev=26,azim=-63)
    a.set(xlabel="X along guard (mm)",ylabel="Y inboard (mm)",zlabel="Z up (mm)")
    fig.suptitle(LABELS[sp["mode"]].upper()+"\nAXONOMETRIC · EDITABLE ARCHIVE",fontsize=13,weight="bold")
    legend(fig,list(dict.fromkeys(k for k,_ in G.values())))
    fig.savefig(path,dpi=155); plt.close(fig)
def section(path,G,sp,dims):
    fig,(a,b)=plt.subplots(1,2,figsize=(12,5.2),gridspec_kw={"width_ratios":[2.1,1]})
    fig.subplots_adjust(bottom=.19,top=.8,wspace=.27)
    x=sp["cut_x_mm"]
    all1=[]; all2=[]
    for role,g in G.values():
        ls=[[(x,z) for x,y,z in e] for e in edges(g)]
        a.add_collection(LineCollection(ls,colors=PALETTE[role],alpha=.8,lw=1.05,ls="-" if isinstance(g,r.Brep) else "--"))
        all1.extend(p for seg in ls for p in seg)
        if isinstance(g,r.Brep):
            seg=slice_face(g,0,x)
            b.add_collection(LineCollection(seg,colors=PALETTE[role],lw=1.5))
            all2.extend(p for line in seg for p in line)
    base=sp.get("landing_finish_mm",0); z=base+dims["rail_height_from_finished_mm"]
    a.axvline(x,color="#374f60",lw=.8,ls="--")
    a.annotate("A",xy=(x,z+130),ha="center",va="center",fontsize=9)
    b.annotate("",xy=(185,z),xytext=(185,base),arrowprops={"arrowstyle":"<->","lw":1.0,"color":"#ad622e"})
    b.annotate(f'{dims["rail_height_from_finished_mm"]} mm\nvert. from FFL',xy=(220,(base+z)/2),
               fontsize=9,color="#874a28")
    if "infill_wall_end_gap_mm" in dims:
        L=sp["end_mm"]; distn=sp["infill_gap_mm"]
        a.annotate(f"{distn} mm clear to infill",xy=(L+distn/2,z-22),xytext=(L-690,z+265),
                   arrowprops={"arrowstyle":"->","color":"#943d86"},fontsize=9,color="#943d86")
    if "max_picket_clear_mm" in dims:
        a.text(0,-400,f'Maximum sampled clear opening: {dims["max_picket_clear_mm"]:.2f} mm',
               fontsize=9,color="#318697")
    for panel,coords in ((a,all1),(b,all2)):
        xs,zs=zip(*coords)
        panel.set(xlim=(min(xs)-130,max(xs)+140),ylim=(min(min(zs)-75,-490 if panel==a and sp["mode"]=="balcony-guard" else min(zs)-75),
                     max(max(zs)+130,z+320 if panel==a else z+110)),ylabel="Z (mm)")
        panel.set_aspect("equal"); panel.grid(alpha=.15)
    a.set(xlabel="X along guard (mm)",title="GUARD ELEVATION / ALIGNMENT")
    b.set(xlabel="Y toward walk line (mm)",title=f"SECTION A–A  |  X = {x} mm")
    fig.suptitle(LABELS[sp["mode"]].upper(),fontsize=13,weight="bold")
    legend(fig,list(dict.fromkeys(k for k,_ in G.values())))
    fig.savefig(path,dpi=155); plt.close(fig)
def main():
    cli=argparse.ArgumentParser(); cli.add_argument("--output",type=Path,default=ROOT)
    out=cli.parse_args().output
    cards=out/"cards-01.jsonl"; raw=cards.read_bytes(); specs=read(out/"fixtures.json")
    index=[]
    for card in map(json.loads,raw.splitlines()):
        k=card["card_id"]; model=out/"models"/k/(k+".3dm")
        link_path=model.with_suffix(".link.json"); link=read(link_path); sp=specs[k]
        G,layers,proof=inspect(model,card,link,sp)
        previews={}
        for kind,method,args in (("axon",axon,(G,sp)),("section",section,(G,sp,proof["dimensions"]))):
            filename=f"{k}-{kind}.png"; p=model.with_name(filename)
            method(p,*args); previews[kind]=dict(file=filename,sha256=sha(p.read_bytes()))
        manifest=model.with_name("manifest.json")
        dump(manifest,dict(schema="tomoai.original-model-sidecar/1",items=[dict(
            card_id=k,model_file=model.name,source=card["source"],status="schematic",units="mm",role_layers=layers,
            verification=proof,origin="independently_authored",rights_status="unknown_local_review_only",
            card_canonical_sha256=sha(canon(card)),sidecar_file=link_path.name,sidecar_sha256=sha(link_path.read_bytes()),
            preview_file=previews["axon"]["file"],previews=previews,
            model_use="Editable generic architectural guard reference; not a structural or code-compliance model.",
            unknown_geometry=["Anchors/bolts, concrete reinforcement, verified in-place dimensions and concealed buildup.",
              "Guard profile wall thickness, glass/metal infill material design, tested load transfer and fire compliance.",
              "Adjacent opening perimeter beyond the modeled local boundary."],
            assumptions=["Z is vertical. FFL or finished nosing is the height datum, not structural top or upstand.",
              "Dimensions and ranges are fixture regeneration inputs, not prescriptive project rules.",
              "Bearing and contact checks are geometric only. End plates are geometric envelopes; structural fixings are not engineered.",
              "Both previews are directly derived from the reopened native geometry."])]))
        index.append(dict(card_id=k,manifest=manifest.relative_to(out).as_posix(),manifest_sha256=sha(manifest.read_bytes())))
        print(k,proof["geometry_types"],len(proof["checked_bearing_interfaces"]),proof["dimensions"])
    dump(out/"family-index.json",dict(schema="tomoai.original-guard-family-index/1",card_jsonl=cards.name,
           raw_card_sha256=sha(raw),canonical_definition="Compact UTF-8 JSON, recursively sorted keys; local review, not formal catalog.",
           items=index))
if __name__=="__main__":
    main()
