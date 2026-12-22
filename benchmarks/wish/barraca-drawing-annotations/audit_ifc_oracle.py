"""Independent offline validation of a drawing annotation report against the author IFC.
Never invoked by production planner. Source IFC is CC BY 4.0 Òscar Selfa,
DOI 10.5281/zenodo.14293897. Requires IfcOpenShell 0.8.3 and NumPy.
Usage: python audit_ifc_oracle.py AUTHOR.ifc OUTPUT_DRAWING_REPORT.json
"""
import hashlib,json,sys,pathlib
import numpy as np
import ifcopenshell,ifcopenshell.geom
src=pathlib.Path(sys.argv[1])
assert hashlib.sha256(src.read_bytes()).hexdigest()=="b6f8828e9bd2491dc452b2ab78f9f9e28f39bd81a5f2f4e2cdb2d81668287193"
r=json.load(open(sys.argv[2]));w=r["type_witness"]
f=ifcopenshell.open(str(src));assert f.schema=="IFC4"
ds=f.by_type("IfcDoor");assert len(ds)==2
settings=ifcopenshell.geom.settings();settings.set("use-world-coords",True)
def bbox(e):
    s=ifcopenshell.geom.create_shape(settings,e);v=np.array(s.geometry.verts).reshape(-1,3)
    return v.min(0),v.max(0)
overlap=[]
for d in ds:
    assert abs(d.OverallWidth-w["width_mm"]/1000)<1e-9 and abs(d.OverallHeight-w["height_mm"]/1000)<1e-9
    op,=d.FillsVoids;opening=op.RelatingOpeningElement
    host,=opening.VoidsElements
    a,b=bbox(opening);c,e=bbox(host.RelatingBuildingElement);dims=b-a
    assert abs(dims[0]-w["width_mm"]/1000)<1e-9 and abs(dims[2]-w["height_mm"]/1000)<1e-9
    overlap.append(float(max(0,min(b[1],e[1])-max(a[1],c[1]))))
levels={s.Name:s.Elevation for s in f.by_type("IfcBuildingStorey")}
count=0
for x in r["level_observations"]:
    if x["role"] not in ("ground_level","attic_level"):continue
    truth=levels["Planta Baixa" if x["role"]=="ground_level" else "Andana"]
    lo,hi=x["rounded_interval_twice_mm"];assert lo<=truth*2000<hi;count+=1
assert count==4 and any(v==0 for v in overlap)
print(json.dumps({"reader":ifcopenshell.version,"door_dimensions_matches":len(ds),"printed_level_interval_matches":count,"host_bbox_overlap_y_m":overlap,"actual_host_reconstructed":False},indent=2))
