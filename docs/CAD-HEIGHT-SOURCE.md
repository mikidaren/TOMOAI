# Actual CC0 source: planar evidence is not height evidence

Independent raw DXF group-code and ezdxf 1.4.5 audit of the same original
house-plan used in M9–M11. Source SHA unchanged. This is a source-specific
finding, not a universal inability to parse vertical dimensions.

- $INSUNITS group 70=4 mm at raw line 909. TEXT205 line15795 states dimensions
  in millimetres. TEXT203 line15737 labels GROUND FLOOR PLAN 1:50. A3 Plan
  sheet labels HOUSE, GROUND FLOOR, Scale 1:50, Sheet A-101; viewports look +Z.
- Modelspace contains 168 records: LINE57, LWPOLYLINE31, INSERT31, HATCH29,
  DIMENSION10, MTEXT6, TEXT3, LEADER1. No identified section/elevation layout
  or typed section entity with an A0 height binding.
- DIMENSION162 ordinal257 raw line15053, endpoints groups13/23/33
  (0,0,0),14/24/34 (10000,0,0), group50=0. DIMENSION1A2 ordinal261
  line15269 similarly (0,0,0)→(0,8000,0), group50=90. Rendered labels 10000
  and 8000 corroborate planar extents, not an explicit link to A0.
  Both omitted by existing exact curve importer; shared modelspace owner
  handle17 is not semantic association.
- A0 HATCH elevation0, nonassociative group71=0, source-reference group97=0.
  LEVEL INSERT200/ATTRIB202 ordinals273/274 line15661/15683,
  attribute H=±0.00 at x5000,y3400,z0 is one datum, not top/bottom difference.
  Header zeros are defaults not physical slab thickness; stair leader UP no
  rise. Room-area MTEXT numbers are areas, not heights.

Consequently only the selected footprint (80 m²) is known in the isolated
experiment. Two explicit concept heights 2.5 and 3.5m both fit the same
projection and datum. Do not infer actual A0 height or semantics. A bound
source/report digest is byte identity, not authentication of a report author.
If a real section/dimension arrives, same object/version and unit association
must be verified before admitting actual height; M11 intentionally refuses
unproven source claims and conflicting dimensions.
