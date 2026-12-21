# Actual editable OSM footprint, no fabricated height

© OpenStreetMap contributors · [ODbL 1.0](https://www.openstreetmap.org/copyright).
Source: [frozen derived subset](../../wish/real-site-marseille/), way 154572519
v2, four original ordered nodes all within the received AOI, no height or
levels. Checked raw XML and PROJ EPSG4326 lon/lat→EPSG32631 metres then stable
local origin and 1/1024 m grid. Maximum projected lattice displacement
0.460mm (not survey accuracy), all four vertices and turn orientations
preserved. Native pinned CLI produced one actual editable closed degree-1
NURBS curve, 0 bodies. Controls and closing repeat are exactly the declared
grid in the saved native checkpoint, 8.91007232666 m² footprint. z=0 is a
working plane, not ground elevation. Repeated output rejected, archive
unchanged. No site-wide coverage or live UI claim.

Reproduce by copying verify_outline.py into a new directory and running it
with two paths: the exact frozen subset and binary pin in receipt.json.
System PROJ shared library required. It is an independent geometry
witness, not a Rust online-fetch or CAD UI implementation.
