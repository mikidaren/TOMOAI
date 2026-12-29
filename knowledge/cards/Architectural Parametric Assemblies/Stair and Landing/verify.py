"""Reopen Rhino archives independently of the generator; verify, render, and write manifest."""
import argparse
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.collections import LineCollection
from mpl_toolkits.mplot3d.art3d import Line3DCollection
import rhino3dm as r

ROOT=Path(__file__).resolve().parent
def sha(data):
    return hashlib.sha256(data).hexdigest()
def p3(p):
    return (p.X,p.Y,p.Z)
def read(p):
    return json.loads(p.read_text(encoding="utf-8"))
def pure(v):
    return json.dumps(v,sort_keys=True,separators=(",",":"),ensure_ascii=False).encode()
def same(a,b):
    return math.isclose(a,b,abs_tol=1e-6,rel_tol=0)
def bounds(g):
    vertices=([p3(v.Location) for v in g.Vertices] if isinstance(g,r.Brep)
              else [p for edge in edge_list(g) for p in edge])
    axes=list(zip(*vertices))
    measured=[[min(k) for k in axes],[max(k) for k in axes]]
    assert all(same(x,round(x)) for corner in measured for x in corner)
    return [list(map(round,xyz)) for xyz in measured]
def uv(p,s):
    x,y=p[0]-s["origin"][0],p[1]-s["origin"][1]
    dx,dy=s["direction"]
    return (x*dx+y*dy,x*dy-y*dx,p[2])
def edge_list(g):
    if isinstance(g,r.Brep):
        return [(p3(e.PointAtStart),p3(e.PointAtEnd)) for e in g.Edges]
    if isinstance(g,r.PolylineCurve):
        return [(p3(g.Point(i)),p3(g.Point(i+1))) for i in range(g.PointCount-1)]
    return [(p3(g.PointAtStart),p3(g.PointAtEnd))]
def central_section(g,s):
    """Intersect each planar face's straight read-back edges with the run centreplane."""
    mid=s["width_mm"]/2
    lines=set()
    for face in g.Faces:
        pts=set()
        for a,b in edge_list(face.DuplicateFace(False)):
            u,p,z=uv(a,s); w,q,k=uv(b,s)
            if (p-mid)*(q-mid)<0:
                t=(mid-p)/(q-p)
                pts.add((round(u+t*(w-u),7),round(z+t*(k-z),7)))
        # Large non-convex caps are parallel to the section; no cut.
        if pts:
            cut=sorted(pts)
            assert len(cut)%2==0, (s["flight"],cut)
            lines.update((cut[i],cut[i+1]) for i in range(0,len(cut),2))
    return sorted(lines)

def inspect_family(card,spec,source,link,reopened):
    assert reopened and reopened.Settings.ModelUnitSystem==r.UnitSystem.Millimeters
    assert reopened.ArchiveVersion==80
    assert link["frame"]=={"signed_axes":[1,2,3],"datum_um":[0,0,0]}
    assert link["asset"]["source_sha256"]==sha(source)
    assert link["asset"]["source_bytes"]==len(source)
    assert link["card_canonical_sha256"]==sha(pure(card))
    assert link["card_id"]==card["card_id"]
    objects={str(o.Attributes.Id):o for o in reopened.Objects}
    assert len(objects)==len(reopened.Objects)==len(link["members"])
    members={}
    roles={c["role"] for c in card["components"]}
    receipt=Counter()
    for m in link["members"]:
        o=objects[m["selector"]["object_uuid"]]
        assert m["declared_layer"]==reopened.Layers[o.Attributes.LayerIndex].Name
        assert m["key"]==o.Attributes.Name
        role=m["card_component_role"]
        assert role in roles and o.Attributes.GetUserString("card-component-role")==role
        assert (o.Attributes.GetUserString("material-role") or None)==m["declared_material_label"]
        g=o.Geometry
        assert g.IsValid
        if role in {"opening","well-clearance"}:
            assert isinstance(g,r.Curve) and g.IsClosed==(role=="opening")
        else:
            assert isinstance(g,r.Brep) and g.IsSolid
            assert all(f.IsPlanar(.001) for f in g.Faces)
        receipt[type(g).__name__]+=1
        members[m["key"]]=(role,g)
    assert len(members)==len(objects)
    h,b,f,t,s,rf=[spec[k] for k in ("h","b","finish","slab","seat","riser_finish")]
    runs=spec["flight_sections"]
    H=sum(spec["riser_counts"])*h
    measured=[]
    for sec in runs:
        key=sec["flight"]; n=sec["risers"]; lo=sec["lower_finish_mm"]; hi=sec["upper_finish_mm"]
        R=sec["run_mm"]; w=sec["width_mm"]
        assert hi-lo==n*h and R==(n-1)*b
        g=members[key][1]; fin=members[key+"-finish"][1]
        structure=central_section(g,sec); finish=central_section(fin,sec)
        expected_risers={(((j-1)*b-rf,lo+(j-1)*h),((j-1)*b-rf,lo+j*h)) for j in range(1,n+1)}
        expected_going={(((j-1)*b-rf,lo+j*h),(j*b-rf,lo+j*h)) for j in range(1,n)}
        assert expected_risers <= set(finish), (key,expected_risers-set(finish))
        assert expected_going <= set(finish), (key,expected_going-set(finish))
        assert all((tuple((u+rf,z-f) for u,z in line) in structure) for line in expected_going)
        assert ((0,lo-f-t),(R,hi-f-t)) in structure
        us,vs,zs=zip(*(uv(p3(v.Location),sec) for v in g.Vertices))
        assert [round(min(vs)),round(max(vs))]==[0,w]
        for side,U,Z in (("lower",-s,lo),("upper",R,hi)):
            beam=members[f"{key}-{side}-beam"][1]
            seat_band={(U,Z-f-t),(U+s,Z-f-t)}
            assert tuple(sorted(seat_band)) in structure
            bu,bv,bz=zip(*(uv(p3(v.Location),sec) for v in beam.Vertices))
            assert [round(min(bu)),round(max(bu)),round(min(bv)),round(max(bv)),round(max(bz))]==[U,U+s,0,w,Z-f-t]
        measured.append(dict(risers=len(expected_risers),goings=len(expected_going),riser_mm=h,going_mm=b,
                             width_mm=w,lower_finish_mm=lo,upper_finish_mm=hi,seat_face_area_each_mm2=s*w,
                             lower_soffit_mm=lo-f-t,upper_soffit_mm=hi-f-t))
    for key in ("lower-floor","upper-floor",*(f"landing-{i}" for i in range(1,len(runs)))):
        z=bounds(members[key][1]); top=bounds(members[key+"-finish"][1])
        assert z[1][2]-z[0][2]==t and top[0][2]==z[1][2] and top[1][2]-z[1][2]==f
    bearing_count=0
    for c in link["contacts"]:
        a,aa=c["a"]["member"],c["a"]["boundary_label"]
        z,zz=c["b"]["member"],c["b"]["boundary_label"]
        if c["intent"]!="bearing_transfer": continue
        assert aa=="top" and c["source_normal_a_to_b"]==[0,0,1]
        if z.startswith("landing"):
            A,B=map(lambda k:bounds(members[k][1]),(a,z))
            assert A[1][2]==B[0][2] and zz=="horizontal-seat-bottom"
            assert all(B[0][i]<=A[0][i]<A[1][i]<=B[1][i] for i in (0,1))
        bearing_count+=1
    lower,upper=(bounds(members[k][1]) for k in ("lower-floor-finish","upper-floor-finish"))
    assert lower[1][2]==0 and upper[1][2]==H
    op=members["upper-slab-opening"][1]
    floor=bounds(members["upper-floor"][1]); aperture=bounds(op)
    assert aperture[0][2]==aperture[1][2]==floor[1][2]==H-f
    x=floor[0][0] if len(runs)==1 else floor[1][0]
    expected_head={tuple((x,floor[i][1],H-f)) for i in (0,1)}
    assert any({a,b}==expected_head for a,b in edge_list(op)), (expected_head,edge_list(op))
    params={p["key"]:p for p in link["parameters"]}
    assert all(p["allowed_um"][0]<=p["value_um"]<=p["allowed_um"][1] for p in params.values())
    assert params["finish-build-up"]["value_um"]==f*1000
    assert params["finish-to-structural-soffit"]["value_um"]==(f+t)*1000
    assert params["comfort-index"]["value_um"]==(2*h+b)*1000
    well=None
    if len(runs)>1:
        g=members["well-control"][1]
        well=math.dist(p3(g.PointAtStart),p3(g.PointAtEnd))
        assert same(well,params["well-clear-width"]["value_um"]/1000)
        assert bounds(members["flight-1"][1])[1][1] < bounds(members[runs[-1]["flight"]][1])[0][1]
    return members,dict(type_counts=dict(receipt),objects=len(objects),flight_sections=measured,
        solid_breps=sum(1 for role,g in members.values() if isinstance(g,r.Brep)),
        lower_finish_to_upper_finish_mm=H,comfort_index_mm=2*h+b,
        finish_to_structural_top_mm=f,finish_to_structural_soffit_mm=f+t,
        upper_opening_bounds_mm=aperture,well_clear_width_mm=well,bearing_contacts_checked=bearing_count,
        per_object=[dict(member=m["key"],uuid=m["selector"]["object_uuid"],role=m["card_component_role"],
            geometry=type(members[m["key"]][1]).__name__,bounds_mm=bounds(members[m["key"]][1])) for m in link["members"]])

PALETTE={"flight-waist":"#5c7695","flight-finish":"#ba7028","end-beam":"#343e56","landing":"#3e8b83",
         "landing-finish":"#af904d","floor-head":"#656c80","floor-finish":"#826047",
         "opening":"#a7264f","well-clearance":"#79378c"}
TITLE={"straight":"Straight stair with end beams","parallel-equal":"Equal-width parallel return",
       "parallel-asymmetric":"Unequal-width parallel return","three-flight":"Three-flight return around open well"}
def legend(fig,roles):
    fig.legend([plt.Line2D([0],[0],color=PALETTE[k],lw=2) for k in roles],
               [k.replace("-"," ") for k in roles],loc="lower center",ncol=3,
               fontsize=9,frameon=False,bbox_to_anchor=(.5,.016))
def axon(dst,key,members):
    fig=plt.figure(figsize=(9,8))
    a=fig.add_axes([.07,.16,.86,.76],projection="3d",proj_type="ortho")
    agg=[]
    for role,g in members.values():
        is_ref=role in {"opening","well-clearance"}
        seg=edge_list(g)
        agg.extend(p for e in seg for p in e)
        a.add_collection3d(Line3DCollection(seg,colors=PALETTE[role],linewidths=1.3 if is_ref else .7,
                                          linestyles="dashed" if is_ref else "solid",alpha=.95 if is_ref else .7))
    lo,hi=zip(*[(min(x),max(x)) for x in zip(*agg)])
    for setlim,m,M in zip((a.set_xlim,a.set_ylim,a.set_zlim),lo,hi):
        setlim(m-100,M+100)
    a.set_box_aspect([M-m for m,M in zip(lo,hi)])
    a.view_init(elev=29,azim=-56)
    a.set(xlabel="X (mm)",ylabel="Y (mm)",zlabel="Z (mm)")
    a.text2D(.01,.94,"Z = 0: lower finished floor",transform=a.transAxes,fontsize=10,color="#273247")
    fig.suptitle(TITLE[key.removeprefix("tomoai-stair-")]+"  |  AXONOMETRIC",fontsize=15,weight="bold")
    legend(fig,list(dict.fromkeys(role for role,_ in members.values())))
    fig.savefig(dst,dpi=155); plt.close(fig)
def section(dst,key,members,spec):
    runs=spec["flight_sections"]
    fig,axes=plt.subplots(1,len(runs),figsize=(5.7*len(runs),5.9),squeeze=False)
    fig.subplots_adjust(bottom=.19,top=.80,wspace=.28)
    for a,s in zip(axes[0],runs):
        k=s["flight"]; lo=s["lower_finish_mm"]; hi=s["upper_finish_mm"]; w=s["width_mm"]
        f,seat=spec["finish"],spec["seat"]
        for mk,(role,g) in members.items():
            if not isinstance(g,r.Brep): continue
            if mk.startswith("flight-") and not mk.startswith(k): continue
            cut=central_section(g,s)
            if cut:
                a.add_collection(LineCollection(cut,colors=PALETTE[role],linewidths=1.85 if role=="flight-finish" else 1.1))
        R=s["run_mm"]; z0=lo-f-spec["slab"]-spec["beam"]
        for z,color,offset,label in [(lo,"#9b5e27",10,"lower FFL"),(hi,"#9b5e27",10,"upper FFL"),
             (lo-f,"#4b657f",-55,"structural top"),(hi-f,"#4b657f",-55,"structural top")]:
            x=-seat if z<hi-f-1 else R+seat
            a.hlines(z,x-420,x+340,lw=.65,ls="--",color=color,zorder=0)
            a.annotate(f"{label}  {z:+d}",(x,z),(x-370,z+offset),fontsize=8,color=color)
        a.set(xlim=(-seat-560,R+seat+540),ylim=(z0-95,hi+170),xlabel="Distance along individual run (mm)",ylabel="Z (mm)")
        a.set_aspect("equal"); a.grid(alpha=.16)
        a.set_title(f"Run {k[-1]}  |  {s['risers']} risers × {spec['h']}\n"
                    f"{s['risers']-1} goings × {spec['b']} · clear run width {w} mm",fontsize=10)
    fig.suptitle(TITLE[key.removeprefix("tomoai-stair-")]+"  |  RUN CENTRELINE SECTIONS",fontsize=14,weight="bold")
    legend(fig,["flight-waist","flight-finish","end-beam","landing","landing-finish","floor-head"])
    fig.savefig(dst,dpi=155); plt.close(fig)

def main():
    global ROOT
    parser=argparse.ArgumentParser()
    parser.add_argument("--output",type=Path,default=ROOT)
    ROOT=parser.parse_args().output
    card_file=ROOT/"cards-01.jsonl.review"; raw=card_file.read_bytes()
    cards={c["card_id"]:c for c in map(json.loads,raw.splitlines())}
    data=read(ROOT/"fixtures.json"); items=[]
    for key,c in cards.items():
        model=ROOT/"models"/key/f"{key}.3dm"
        link_path=model.with_suffix(".link.json")
        source=model.read_bytes(); link=read(link_path); spec=data[key]
        m,proof=inspect_family(c,spec,source,link,r.File3dm.Read(str(model)))
        images={}
        for name,render,args in (("axon",axon,(m,)),("section",section,(m,spec))):
            p=model.with_name(f"{key}-{name}.png")
            render(p,key,*args)
            images[name]=dict(path=p.relative_to(ROOT).as_posix(),sha256=sha(p.read_bytes()))
        items.append(dict(card_id=key,card_canonical_sha256=sha(pure(c)),asset_id=link["asset"]["asset_id"],
            source_sha256=sha(source),source_bytes=len(source),rights_status="unknown_local_review_only",
            origin="independently_authored",units="mm",frame=link["frame"],model=model.relative_to(ROOT).as_posix(),
            sidecar=link_path.relative_to(ROOT).as_posix(),sidecar_sha256=sha(link_path.read_bytes()),previews=images,
            unknown_geometry=["Rebar, anchors, construction joints and structural bearings beyond the modeled members.",
               "Complete floor perimeter; local upper floor segment and proposed opening control curve only.",
               "Project headroom superstructure, edge guards and fire/egress review."],
            assumptions=["All dimensions are original, adjustable modeling assumptions, not prescriptive or verified construction dimensions.",
              "Horizontal end seats transfer bearing toward +Z in this source frame; structural capacity is unverified.",
              "Relative offsets are vertical; inclined plate true-normal thickness is not the stated vertical depth.",
              "Finishes are generic solid envelopes, not a material spec; FFL starts at Z=0."],
            verification=dict(reader="rhino3dm "+r.__version__,archive_version=80,independent_readback=True,
              tomo3d_tested=False,previews_from_reopened_geometry=True,**proof)))
        # Existing LocalCatalog accepts exactly this one-asset producer manifest.
        # Put each declaration next to its actual model_file basename.
        role_layers={row["card_component_role"]:row["declared_layer"] for row in link["members"]}
        record=items[-1]
        local_item=dict(card_id=key,model_file=model.name,source=c["source"],status="partial",units="mm",
            role_layers=role_layers,card_canonical_sha256=record["card_canonical_sha256"],
            source_sha256=record["source_sha256"],source_bytes=record["source_bytes"],
            origin="independently_authored",rights_status="unknown_local_review_only",
            sidecar=link_path.name,sidecar_sha256=record["sidecar_sha256"],
            previews={k:dict(file=Path(v["path"]).name,sha256=v["sha256"]) for k,v in images.items()},
            assumptions=record["assumptions"],unknown_geometry=record["unknown_geometry"],
            verification=dict(sha256=record["source_sha256"],bytes=record["source_bytes"],
                readback=True,**record["verification"]))
        local_manifest=model.with_name("manifest.json")
        local_manifest.write_text(json.dumps(dict(schema="tomoai.original-model-sidecar/1",items=[local_item]),
            ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
        record["manifest"]=dict(path=local_manifest.relative_to(ROOT).as_posix(),sha256=sha(local_manifest.read_bytes()))
    manifest=dict(schema="tomoai.parametric-family-readback-index/1",card_jsonl="cards-01.jsonl.review",card_jsonl_sha256=sha(raw),
        canonical_definition="SHA-256 of compact UTF-8 JSON with recursively sorted keys from exact local card; not a formal indexed card receipt",
        items=items)
    (ROOT/"family-index.json").write_text(json.dumps(manifest,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    for x in items:
        print(x["card_id"],x["verification"]["type_counts"],x["verification"]["bearing_contacts_checked"],x["source_sha256"])
if __name__=="__main__":
    main()
