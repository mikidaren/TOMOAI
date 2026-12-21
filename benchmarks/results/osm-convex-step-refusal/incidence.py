from fractions import Fraction as F
from pathlib import Path
import json
d=Path(__file__).resolve().parent
c=json.loads((d/'concept.checkpoint.json').read_bytes())
b=json.loads(c['snapshots'][c['current'][0]]['archive'])
vertices={v['id']:v['position'] for v in b['vertices']}
edges={e['id']:e for e in b['edges']}
loops={l['id']:l['coedges'] for l in b['loops']}
coedges={e['id']:e['edge'] for e in b['coedges']}
errs=[];other=[]
for face in b['faces']:
 f=face['surface']['frame']
 owned={edges[coedges[j]][k] for j in loops[face['outer_loop']] for k in ('start','end')}
 sense=1 if face['orientation']=='forward' else -1
 for vid,p in vertices.items():
  exact=sense*sum(F(f['normal'][k])*(F(p[k])-F(f['origin'][k])) for k in 'xyz')
  if vid in owned and exact:
   errs.append(dict(face=face['id'],vertex=vid,signed_exact_dyadic_residual_m=str(exact),signed_residual_m=float(exact)))
  if vid not in owned and exact>=0:
   other.append([face['id'],vid,str(exact)])
assert errs and not other
result=dict(scope='fraction readback of stored binary64 frames; explains bounded STEP refusal, not false mathematical nonconvexity',owned_vertex_nonzero_count=len(errs),nonowned_halfplane_failure_count=len(other),max_abs_stored_residual_m=max(abs(x['signed_residual_m']) for x in errs),failures=errs)
(d/'incidence.json').write_text(json.dumps(result,indent=2))
print(result['owned_vertex_nonzero_count'],result['max_abs_stored_residual_m'],errs[0])
