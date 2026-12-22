# Actual candidate DXF source evidence
Reused the exact same unmodified, licensed source
`benchmarks/wish/public-cad-followup/house-plan.dxf`. New native candidate
CLI at SHA `21efa1d30babfbbaec18e0cd1f8cf10027434daa072a9e986c918a47cd4197f4`
from af8101e plus HST4 source audit generated this separate report. The
previous native exact inspect output was reproduced byte-for-byte with
the same new CLI. Independent ezdxf 1.4.5 script verified all 15 attributed
model root INSERT sequences, 21 annotations by physical source record,
handles and occurrence paths, 0 audit errors and fixes. Neither the new
source evidence nor the zero-error external drawing audit implies a full
native geometry import: 67 exact omissions and the original 442 curves
remain explicitly unchanged.
