"""Independent exact-entity bounded IFC oracle. No reader tessellation needed."""
from fractions import Fraction as F
from collections import Counter
import math

def need(ok,msg):
 if not ok:raise ValueError(msg)
def point(p):return tuple(F(x) for x in p)
def sub(a,b):return tuple(x-y for x,y in zip(a,b))
def cross(a,b):return (a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0])
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def add(a,b):return tuple(x+y for x,y in zip(a,b))
def facet_polyloops(polygons):
 """Exact rational oriented volume and exact area-vector norms from authored planar loops."""
 uses=Counter();points=set();vol6=F(0);area=0.;area_squared=[]
 for p in polygons:
  need(len(p)>=3 and len(p)==len(set(p)),"invalid polygon vertices")
  points.update(p)
  for i,a in enumerate(p):
   b=p[(i+1)%len(p)];need(a!=b,"zero edge");uses[a,b]+=1
  origin=p[0];n=(F(0),F(0),F(0))
  for i in range(1,len(p)-1):
   normal=cross(sub(p[i],origin),sub(p[i+1],origin))
   n=add(n,normal);vol6+=dot(origin,cross(p[i],p[i+1]))
  need(dot(n,n)>0 and all(dot(n,sub(q,origin))==0 for q in p),"nonplanar/degenerate loop")
  # Convex polygon admitted; check all nonzero turns point with total normal.
  need(all(dot(cross(sub(p[(i+1)%len(p)],p[i]),sub(p[(i+2)%len(p)],p[(i+1)%len(p)])),n)>0 for i in range(len(p))),"nonconvex/collinear loop outside bounded oracle")
  norm2=dot(n,n)/4;area_squared.append(str(norm2));area+=math.sqrt(float(norm2))
 need(all(c==1 and uses[b,a]==1 for (a,b),c in uses.items()),"non-two-owner or misoriented edge")
 need(vol6>0,"nonpositive authored signed volume")
 return {"vertices":len(points),"edges":len(uses)//2,"faces":len(polygons),"signed_volume_exact":str(vol6/6),"volume_m3":float(vol6/6),"area_m2":area,"face_area_squared_exact":area_squared,"local_bounds_m":[[float(min(p[i] for p in points)) for i in range(3)],[float(max(p[i] for p in points)) for i in range(3)]]}
def parse_faceted(item):
 need(item.is_a("IfcFacetedBrep") and item.Outer.is_a("IfcClosedShell"),"faceted closed shell required")
 polygons=[]
 for face in item.Outer.CfsFaces:
  need(face.is_a("IfcFace") and len(face.Bounds)==1,"single outer bound profile required")
  bound,=face.Bounds
  need(bound.is_a("IfcFaceOuterBound") and bound.Bound.is_a("IfcPolyLoop"),"non-polyloop bound")
  p=[point(x.Coordinates) for x in bound.Bound.Polygon]
  need(all(len(x)==3 for x in p),"non-3D polygon point")
  if not bound.Orientation:p.reverse()
  polygons.append(p)
 return facet_polyloops(polygons)
def parse_cylinder(item):
 """Circle profile and full normal extrusion in the exact admitted identity chart."""
 need(item.is_a("IfcExtrudedAreaSolid") and item.SweptArea.is_a("IfcCircleProfileDef"),"not circle extrusion")
 p=item.SweptArea
 need(p.ProfileType=="AREA","profile type")
 need(tuple(p.Position.Location.Coordinates)==(0,0) and tuple(p.Position.RefDirection.DirectionRatios)==(1,0),"noncanonical circle position")
 pos=item.Position
 need(tuple(pos.Location.Coordinates)==(0,0,0) and tuple(pos.Axis.DirectionRatios)==(0,0,1) and tuple(pos.RefDirection.DirectionRatios)==(1,0,0),"noncanonical extrusion placement")
 need(tuple(item.ExtrudedDirection.DirectionRatios)==(0,0,1),"non-normal extrusion")
 r,h=F(p.Radius),F(item.Depth);need(r>0 and h>0,"invalid exact dimension")
 v=r*r*h;a=2*r*r+2*r*h
 return {"radius_m":str(r),"height_m":str(h),"extrusion_direction":[0,0,1],"profile_origin":[0,0],"extrusion_origin":[0,0,0],"volume_pi_coefficient":str(v),"area_pi_coefficient":str(a),"volume_m3":float(v)*math.pi,"area_m2":float(a)*math.pi,"local_bounds_m":[[-float(r),-float(r),0],[float(r),float(r),float(h)]]}
