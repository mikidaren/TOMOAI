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

PALETTE={"wall":"#606a7f","sill":"#756659","lintel":"#3c5a75","frame":"#1c5f62","sash":"#43795c",
         "glazing":"#308aab","setting-block":"#aa6a35","perimeter-seal":"#9a3f68","floor-slab":"#5d6994",
         "floor-finish":"#a66d2f","column":"#554875","mullion":"#2a5974","transom":"#38708b",
         "spandrel-backer":"#735c77","firestop":"#c3513d","slab-bracket":"#935430",
         "opening":"#a12d55","datum":"#8b703b","clearance":"#9c3e80"}
NAMES={"casement":"Double casement reference", "high-awning":"High window and recessed frame",
       "corner-column":"Orthogonal windows at column","stick-curtain-wall":"Stick curtain wall / slab edge firestop"}

def inspect(model,c,link,sp):
    source=model.read_bytes(); doc=r.File3dm.Read(str(model))
    assert doc and doc.ArchiveVersion==80 and doc.Settings.ModelUnitSystem==r.UnitSystem.Millimeters
    assert sha(source)==link["asset"]["source_sha256"] and len(source)==link["asset"]["source_bytes"]
    assert sha(canon(c))==link["card_canonical_sha256"] and c["card_id"]==link["card_id"]
    assert link["frame"]==dict(signed_axes=[1,2,3],datum_um=[0,0,0])
    tab={str(o.Attributes.Id):o for o in doc.Objects}
    assert len(tab)==len(doc.Objects)==len(link["members"])
    objects={}; roles={}; type_count=Counter(); source_witnesses=[]
    known_roles={cc["role"] for cc in c["components"]}
    for member in link["members"]:
        k=member["key"]; uid=member["selector"]["object_uuid"]; role=member["card_component_role"]
        obj=tab[uid]; g=obj.Geometry; layer=doc.Layers[obj.Attributes.LayerIndex].Name
        assert obj.Attributes.Name==k and role in known_roles and g.IsValid and layer==member["declared_layer"]
        assert obj.Attributes.GetUserString("card-component-role")==role
        assert (obj.Attributes.GetUserString("material-role") or None)==member["declared_material_label"]
        if role in {"opening","datum","clearance"}:
            assert isinstance(g,r.Curve)
            assert g.IsClosed==(role=="opening")
        else:
            assert isinstance(g,r.Brep) and g.IsSolid and len(g.Faces)==6 and all(f.IsPlanar(.001) for f in g.Faces)
        objects[k]=(role,g); roles[role]=layer; type_count[type(g).__name__]+=1
        source_witnesses.append(dict(key=k,component_role=role,uuid=uid,type=type(g).__name__,
            vertex_bounds_mm=[[round(x,6) for x in p] for p in box(g)]))
    G={k:g for k,(_,g) in objects.items()}
    B={k:box(g) for k,g in G.items()}
    # Every solid here is a full rectilinear rectangular B-Rep, so a positive
    # exact vertex-bounds intersection on all 3 axes would prove a clash.
    solids=[k for k in G if isinstance(G[k],r.Brep)]
    pairs=0
    for j,k in enumerate(solids):
        for l in solids[j+1:]:
            A,C=B[k],B[l]
            assert not all(min(A[1][i],C[1][i])-max(A[0][i],C[0][i])>1e-6 for i in range(3)), (k,l)
            pairs+=1
    assert sp["finish_mm"]+sp["slab_mm"]>0
    fl="slab" if sp["mode"]=="stick-curtain-wall" else "floor"
    D,F=B[fl],B[fl+"-finish"]
    assert eq(D[1][2],F[0][2]) and eq(F[1][2]-D[1][2],sp["finish_mm"])
    assert eq(D[1][2]-D[0][2],sp["slab_mm"])
    dims=dict(finish_to_structure_top_mm=sp["finish_mm"],finish_to_structure_soffit_mm=sp["finish_mm"]+sp["slab_mm"])
    parameters={p["key"]:p for p in link["parameters"]}
    assert all(p["allowed_um"][0]<=p["value_um"]<=p["allowed_um"][1] for p in parameters.values())
    assert parameters["finish-above-structure-top"]["value_um"]==sp["finish_mm"]*1000
    contacts=[]; fire=[]; fixing=[]
    for k in link["contacts"]:
        a,b=k["a"]["member"],k["b"]["member"]
        n=k.get("source_normal_a_to_b")
        if k["intent"]=="bearing_transfer":
            assert n==[0,0,1]
            contacts.append(dict(a=a,b=b,area_mm2=axial_contact(G[a],G[b],n)))
        if k["evidence_key"] in {"firestop-fit","perimeter-fixing"}:
            area=axial_contact(G[a],G[b],n)
            (fire if k["evidence_key"]=="firestop-fit" else fixing).append(dict(a=a,b=b,area_mm2=area))
    if sp["openings"]:
        dims["openings"]=[]
        for q in sp["openings"]:
            k=q["key"]
            u,v=(1,0) if q["arm"]=="y" else (0,1)
            x=q["start_mm"]; y=x+q["width_mm"]; z=q["sill_mm"]; h=q["head_mm"]
            # Compare physical construction faces, not just the datum curve.
            L,R,S,A=[B[k+"-"+i] for i in ("left-wall","right-wall","sill","lintel")]
            assert eq(L[1][u],x) and eq(R[0][u],y) and eq(S[1][2],z) and eq(A[0][2],h)
            O=B[k+"-rough-opening"]; assert eq(O[1][u]-O[0][u],y-x) and eq(O[1][2]-O[0][2],h-z)
            assert eq(O[0][v],0) and eq(O[1][v],0)
            assert eq(x-A[0][u],q["lintel_seat_mm"]) and eq(A[1][u]-y,q["lintel_seat_mm"])
            near,far,bot,top=[B[k+"-outer-"+j] for j in ("left","right","bottom","top")]
            recess=q["frame_recess_mm"]; depth=q["frame_depth_mm"]; gap=q["rough_fit_gap_mm"]
            assert eq(near[0][v],recess) and eq(near[1][v]-near[0][v],depth) and near[1][v]<=q["wall_depth_mm"]
            assert eq(near[0][u]-x,gap) and eq(y-far[1][u],gap) and eq(bot[0][2]-z,gap) and eq(h-top[1][2],gap)
            assert eq(F[1][2],0) and (h-z)==q["height_mm"]
            dims["openings"].append(dict(wing=q["arm"],opening_width_mm=y-x,opening_height_mm=h-z,
                sill_above_ffl_mm=z,lintel_soffit_above_ffl_mm=h,frame_external_recess_mm=recess,
                frame_wall_depth_mm=depth,rough_fit_gap_all_sides_mm=gap,lintel_end_seat_mm=q["lintel_seat_mm"]))
        if sp["mode"]=="corner-column":
            gaps=[]; frame_dist=[]
            for u,arm in enumerate(("x","y")):
                C=B["corner-column"]; W=B[f"wing-{arm}-left-wall"]; frm=B[f"wing-{arm}-outer-left"]
                g=W[0][u]-C[1][u]
                assert eq(g,sp["column_joint_mm"]) and eq(g,dist(*edges(G["column-joint-"+arm])[0]))
                gaps.append(g); frame_dist.append(frm[0][u]-C[1][u])
            dims.update(column_return_wall_gaps_mm=gaps,nearest_frame_to_column_face_offsets_mm=frame_dist)
    else:
        N=sp["mullion_count"]; p=sp["mullion_pitch_mm"]
        mids=[(B[f"mullion-{j}"][0][0]+B[f"mullion-{j}"][1][0])/2 for j in range(N)]
        assert all(eq(q-a,p) for a,q in zip(mids,mids[1:]))
        assert all(eq(B[f"bay-{j}-transom-{k}"][0][2],z)
                   for j in range(N-1) for k,z in enumerate(sp["transom_datums_mm"]))
        cl=B["curtain-envelope"]; assert eq(cl[0][0],B["mullion-0"][0][0]) and eq(cl[1][0],B[f"mullion-{N-1}"][1][0])
        assert eq(cl[0][1],0) and eq(cl[1][2],sp["height_mm"])
        g=sp["rough_gap_mm"]; firebox=B["firestop"]; back=B["backer"]
        assert eq(D[0][1]-back[1][1],g) and eq(g,dist(*edges(G["slab-edge-gap"])[0]))
        assert eq(firebox[0][1],back[1][1]) and eq(firebox[1][1],D[0][1])
        assert firebox[0][2]>=D[0][2] and firebox[1][2]<=D[1][2] and len(fire)==2
        assert eq(firebox[1][2]-firebox[0][2],sp["seal_depth_mm"])
        assert all(B[k][1][2]<firebox[0][2] for k in B if k.startswith("under-slab-bracket-"))
        dims.update(mullion_centres_mm=mids,mullion_pitch_mm=p,transom_low_edges_mm=sp["transom_datums_mm"],
            facade_envelope_mm=[[round(x,5) for x in q] for q in cl],slab_edge_gap_mm=g,
            firestop_vertical_depth_mm=sp["seal_depth_mm"],slab_soffit_mm=D[0][2],
            slab_structural_top_mm=D[1][2],slab_finished_level_mm=F[1][2])
    return objects,roles,dict(sha256=sha(source),bytes=len(source),objects=len(G),readback=True,
        archive_version=80,reader="rhino3dm "+r.__version__,geometry_types=dict(type_count),mesh_objects=0,tomo3d_tested=False,
        dimensions=dims,positive_volume_clash_pairs_checked=pairs,checked_bearing_interfaces=contacts,
        checked_firestop_interfaces=fire,checked_bracket_interfaces=fixing,object_details=source_witnesses)

def legend(fig,roles):
    fig.legend([plt.Line2D([0],[0],lw=2,color=PALETTE[k]) for k in roles],[k.replace("-"," ") for k in roles],
               loc="lower center",ncol=5,fontsize=8,frameon=False,bbox_to_anchor=(.5,.008))
def axon(path,G,s):
    fig=plt.figure(figsize=(9,8.5))
    a=fig.add_axes([.07,.17,.86,.73],projection="3d",proj_type="ortho"); xyzs=[]
    from matplotlib.ticker import MaxNLocator
    a.xaxis.set_major_locator(MaxNLocator(nbins=5)); a.yaxis.set_major_locator(MaxNLocator(nbins=3)); a.zaxis.set_major_locator(MaxNLocator(nbins=5))
    for role,g in G.values():
        edge=edges(g); xyzs.extend(p for e in edge for p in e)
        a.add_collection3d(Line3DCollection(edge,colors=PALETTE[role],linewidths=1.12 if isinstance(g,r.Curve) else .85,
            linestyles="dashed" if isinstance(g,r.Curve) else "solid",alpha=.84))
    axes=list(zip(*xyzs))
    for v,l in zip(axes,(a.set_xlim,a.set_ylim,a.set_zlim)):
        l(min(v)-85,max(v)+85)
    a.set_box_aspect([max(v)-min(v)+170 for v in axes])
    a.view_init(elev=23,azim=-65 if s["mode"]!="corner-column" else -135)
    a.set(xlabel="X (mm)",ylabel="Y (mm)",zlabel="Z from FFL (mm)")
    fig.suptitle(NAMES[s["mode"]].upper()+"\nAXONOMETRIC FROM REOPENED 3DM",fontsize=13,weight="bold")
    legend(fig,list(dict.fromkeys(k for k,_ in G.values())))
    fig.savefig(path,dpi=150); plt.close(fig)
def section(path,G,s,dims):
    fig,(a,b)=plt.subplots(1,2,figsize=(12.5,5.9),gridspec_kw={"width_ratios":[1.5,1]})
    fig.subplots_adjust(bottom=.18,top=.82,wspace=.27)
    x=s["view_x_mm"]; P=[]; Q=[]
    for role,g in G.values():
        seg=[[(x0,z) for x0,_,z in e] for e in edges(g)]; P.extend(p for e in seg for p in e)
        a.add_collection(LineCollection(seg,colors=PALETTE[role],alpha=.8,lw=1.04,ls="-" if isinstance(g,r.Brep) else "--"))
        if isinstance(g,r.Brep):
            seg=slice_face(g,0,x); Q.extend(p for e in seg for p in e)
            b.add_collection(LineCollection(seg,colors=PALETTE[role],lw=1.45))
    a.axvline(x,color="#515863",lw=.8,ls="--")
    for p,pts in [(a,P),(b,Q)]:
        xx,zz=zip(*pts)
        p.set(xlim=(min(xx)-140,max(xx)+150),ylim=(min(zz)-130,max(zz)+130),ylabel="Z (mm)")
        p.set_aspect("equal"); p.grid(alpha=.17)
    b.set(xlabel="Y toward room (mm)",title=f"SECTION A–A  |  X = {x:.0f} mm")
    a.set(xlabel="X along principal elevation (mm)",title="ELEVATION & OPENING / MODULES")
    if s["mode"]=="stick-curtain-wall":
        # Keep the seal/soffit interface readable instead of reducing it to the whole facade's height.
        w=dims["slab_edge_gap_mm"]; zz=s["seal_start_mm"]
        A=s["frame_depth_mm"]; E=s["structure_edge_mm"]
        b.set(xlim=(-100,E+640),ylim=(zz-250,s["seal_end_mm"]+340))
        for label,X,Z,text_offset,color in [("Firestop envelope",(A+E)/2,s["seal_end_mm"]-22,(-70,127),"#a43d30"),
             (f"{w} mm slab-edge gap",(A+E)/2,zz-24,(-75,-120),"#8c2f6d")]:
            b.annotate(label,(X,Z),(X+text_offset[0],Z+text_offset[1]),fontsize=8,color=color,
                 arrowprops=dict(arrowstyle="->",color=color))
    else:
        d=dims["openings"][0]
        s0=d["sill_above_ffl_mm"]; h=d["lintel_soffit_above_ffl_mm"]; offs=d["frame_external_recess_mm"]
        for label,Z,color in [(f"Lintel soffit +{h:g}",h,"#3c5a75"),(f"Rough sill +{s0:g}",s0,"#756659"),("FFL",0,"#8b703b")]:
            b.axhline(Z,lw=.7,ls="--",color=color)
            b.annotate(label,(0,Z),(355,Z+45),fontsize=8,color=color)
        b.annotate(f"Recess {offs:g} mm",xy=(offs,(h+s0)/2),xytext=(310,(h+s0)/2+75),fontsize=8,
                   color="#1c5f62",arrowprops=dict(arrowstyle="->",color="#1c5f62"))
    fig.suptitle(NAMES[s["mode"]].upper(),fontsize=14,weight="bold")
    legend(fig,list(dict.fromkeys(k for k,_ in G.values())))
    fig.savefig(path,dpi=150); plt.close(fig)

def main():
    cl=argparse.ArgumentParser(); cl.add_argument("--output",type=Path,default=ROOT); out=cl.parse_args().output
    cards=out/"cards-01.jsonl"; source=cards.read_bytes(); specs=read(out/"fixtures.json"); index=[]
    for c in map(json.loads,source.splitlines()):
        k=c["card_id"]; path=out/"models"/k/(k+".3dm")
        lp=path.with_suffix(".link.json"); link=read(lp); s=specs[k]
        G,layers,proof=inspect(path,c,link,s); images={}
        for name,fn,args in (("axon",axon,(G,s,)),("section",section,(G,s,proof["dimensions"]))):
            p=path.with_name(k+"-"+name+".png"); fn(p,*args)
            images[name]=dict(file=p.name,sha256=sha(p.read_bytes()))
        ms=path.with_name("manifest.json")
        dump(ms,dict(schema="tomoai.original-model-sidecar/1",items=[dict(
            card_id=k,model_file=path.name,source=c["source"],status="schematic",units="mm",role_layers=layers,
            verification=proof,origin="independently_authored",rights_status="unknown_local_review_only",
            sidecar_file=lp.name,sidecar_sha256=sha(lp.read_bytes()),card_canonical_sha256=sha(canon(c)),
            preview_file=images["axon"]["file"],previews=images,
            model_use="Editable independently authored construction geometry example; no approved structural or fire system.",
            unknown_geometry=["Rebar, anchor/fastener engineering, wet perimeter seal/drainage and verified firestop material system.",
               "Glazing composition, edge cover, thermal anchors, installation clearances and operation based on manufacturer systems.",
               "Complete adjacent walls/floors and project structural or clearance requirements."],
            assumptions=["Frames and glass represent editable envelope geometry, not exact manufacturer's profiles.",
              "Allowed dimensions are model-regeneration ranges, not approved project tolerances.",
              "Width, height, sash and offset are measured in the authored frame from true bounding substrate and frame surfaces.",
              "The firestop is an interface envelope meeting two support boundaries, not a tested fire rating."])]))
        index.append(dict(card_id=k,manifest=ms.relative_to(out).as_posix(),manifest_sha256=sha(ms.read_bytes())))
        print(k,proof["geometry_types"],len(proof["checked_bearing_interfaces"]),
              len(proof["checked_firestop_interfaces"]),proof["dimensions"])
    dump(out/"family-index.json",dict(schema="tomoai.original-window-family-index/1",card_jsonl=cards.name,
      raw_card_sha256=sha(source),canonical_definition="Compact UTF-8 JSON recursively sorted keys, quarantine only.",items=index))
if __name__=="__main__": main()
