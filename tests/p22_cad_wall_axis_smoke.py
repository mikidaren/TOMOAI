"""Independent ezdxf 1.4.5 geometry/actual host gate: python3 tests/p22_cad_wall_axis_smoke.py TOMOAI TOMO3D."""
import hashlib,json,pathlib,subprocess,tempfile,sys
import ezdxf
host,native=map(lambda x:pathlib.Path(x).resolve(strict=True),sys.argv[1:]);sha=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
def run(a,r=None):
 p=subprocess.run(list(map(str,a)),input=r,capture_output=True,env={});return p.returncode,json.loads(p.stdout)
with tempfile.TemporaryDirectory(prefix='tomoai-p22-x-') as d:
 root=pathlib.Path(d)
 for label,s,center,thickness,base,expected in [('x-negative',[-4000,-2000,-1000,0],-3000,200,0,True),('x-microgap',[10,210,1110,2110],0,200,0,False),('x-microintrusion',[10,110,1010,2010],0,200,0,False),('x-top-mismatch',[-4000,-2000,-1000,0],-3000,240,10,False)]:
  doc=ezdxf.new('R2013');doc.units=4;m=doc.modelspace();v=[center-thickness//2,center+thickness//2]
  for x0,x1 in [(s[0],s[1]),(s[2],s[3])]:
   for y in v:m.add_line((x0,y,0),(x1,y,0))
  for x in (s[1],s[2]):m.add_line((x,v[0],0),(x,v[1],0))
  block=doc.blocks.new(name='door-quarter');block.add_arc((0,0),s[2]-s[1],0,90);m.add_blockref('door-quarter',(s[1],v[1],0));assert not doc.audit().errors
  src=root/(label+'.dxf');doc.saveas(src);sp=sha(src);np=sha(native)
  common=['--native-cli',native,'--native-sha256',np,'--source',src,'--source-sha256',sp]
  rc,search=run([host,'agent-review-cad-wall-search',*common,'--scratch',root/(label+'-review'),'--confirm-local-cad-review']);assert rc==0,(label,search)
  a=[a for a in search['arcs'] if a['state']=='one_geometry_candidate'];assert len(a)==1,(label,search)
  c=a[0]['candidates'][0];k=[aliases[0] for aliases in c['equivalent_source_keys']];assert len(k)==6
  r={'schema':'tomoai.cad-wall-draft/1','pick':{'bundle_sha256':search['bundle_sha256'],'bands':[k[:2],k[2:4]],'jambs':k[4:6],'door_arc':a[0]['source']},'dimensions':{key:{'mm':n,'basis':'explicit_concept_assumption'} for key,n in [('base',base),('wall_height',3000),('opening_head_above_base',2125)]},'thickness_range_mm':[100,400]}
  dest=root/(label+'.json');rc,receipt=run([host,'agent-execute-cad-wall-draft',*common,'--out',dest,'--confirm-isolated-cad-wall-draft'],json.dumps(r).encode());
  print(label,rc,receipt.get('state'),receipt.get('message'),flush=True)
  if expected:assert rc==0 and dest.exists() and all(x['signed_gap_ticks']=='0' for x in receipt['native_proof']['end_contacts'])
  else:assert rc==2 and not dest.exists() and 'portal raw' in receipt['message'],(label,receipt)
  assert sha(src)==sp
