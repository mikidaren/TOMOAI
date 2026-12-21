# True convex OSM concept, native solid, STEP refusal

© OpenStreetMap contributors · [ODbL 1.0](https://www.openstreetmap.org/copyright).
Way 154572329 v1: all 10 original vertices, actual XML plus raw/subset
identity check. Independently projected EPSG4326→32631 and quantized to
1/1024m, max displacement 0.470mm (not survey accuracy). 80 strict
support half-plane checks pass both projected and grid rings. Height 3m
is a test assumption, not a tag or user approval; local zero is not terrain.
Native exact-profile creation: one closed solid, 20V/30E/12F, all grid
vertices/master edges preserved, native complete takeoff V≈161.675354m³
and A≈203.812232m². Analytic grid V=2648889/16384 m³.

AP214 and AP242 independently refused strict exact support-plane incidence;
two exit1, no STEP written, therefore no FreeCAD STEP verification or
substituted geometry. Exact rational inspection of stored binary64 normals
locates 20 nonzero owned-vertex incidences, maximum 4.6621e-17m;
0 non-owned half-plane failures. This is a kernel exchange certificate
boundary even for a mathematically convex input, not geometric nonconvexity.
Independent fixture scripts require an original snapshot with the stated
digest, its derived subset, the pinned native CLI and pyproj 3.7.1/PROJ9.6.0.
Copy scripts to a new directory, supply those three paths to candidate.py,
then run incidence.py. Do not regenerate or substitute a current OSM response
and claim original-byte verification.
