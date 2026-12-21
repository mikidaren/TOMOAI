"""Linux process wall/RSS baseline; no OS cache flush; no UI measurement."""
import argparse,hashlib,json,os,pathlib,statistics,subprocess,tempfile,time
from math import ceil
p=argparse.ArgumentParser()
p.add_argument('consumer',type=pathlib.Path);p.add_argument('cli',type=pathlib.Path)
p.add_argument('--repeats',type=int,default=12);p.add_argument('--out',type=pathlib.Path,required=True)
a=p.parse_args()
assert 1<=a.repeats<=30 and not a.out.exists()
d=pathlib.Path(__file__).resolve().parent
fix=d/'fixtures'
def hashp(b):return hashlib.sha256(b.read_bytes()).hexdigest()
def run(binary,args,input_path=None):
 with (input_path or pathlib.Path('/dev/null')).open('rb') as source:
  proc=subprocess.run([str(d/'cold-wait'),str(binary.resolve()),*args],stdin=source,capture_output=True,cwd=d)
 assert proc.returncode==0,(binary,args,proc.returncode,proc.stderr.decode(errors='replace'),proc.stdout[:700])
 tokens=proc.stderr.split()
 assert len(tokens)==4 and tokens[0]==b'tomoai_cold_wait',proc.stderr
 pid,elapsed,rss=map(int,tokens[1:])
 raw=proc.stdout
 return json.loads(raw),dict(pid=pid,wall_ns=elapsed,peak_rss_kib=rss,stdout_bytes=len(raw),stdin_bytes=input_path.stat().st_size if input_path else 0)
calls={
 'generic':(a.cli,['ask'],fix/'generic.txt'),
 'cad':(a.cli,['cad-review'],fix/'cli-cad.json'),
 'osm':(a.cli,['osm-site-review'],fix/'cli-osm.json'),
}
def compare(case,x,y):
 # Native host envelope may add context/read-only capabilities. Compare
 # exact actual semantic objects, never weaker selective field matching.
 if case=='generic':
  assert x['ask']==y and x.get('review') is None,(case,x,y)
 elif case=='cad':
  assert x['ask']==y['ask'] and x['review']==y['review'],(case,x,y)
 elif case=='osm':
  assert x['review']==y,(case,list(x),list(y))
  ask,_=run(a.cli,['ask'],fix/'osm.txt')
  assert x['ask']==ask
for b in (a.consumer,a.cli): assert b.is_file()
rows={}
semantic={}
for case,call in calls.items():
 con,cold=run(a.consumer,[case]);cli,base=run(*call)
 compare(case,con,cli)
 semantic[case]=dict(consumer=con,cli=cli)
 r=[dict(consumer=cold,cli=base)]
 for i in range(1,a.repeats):
  if i%2: cy,cm=run(*call); cx,xm=run(a.consumer,[case])
  else: cx,xm=run(a.consumer,[case]); cy,cm=run(*call)
  assert cx==con and cy==cli,(case,i)
  r.append(dict(consumer=xm,cli=cm))
 rows[case]={'samples':r}
 for label in ('consumer','cli'):
  samples=[e[label] for e in r];dur=sorted(e['wall_ns'] for e in samples)
  rows[case][label]=dict(p50_ms=statistics.median(dur)/1e6,p95_nearest_rank_ms=dur[ceil(.95*len(dur))-1]/1e6,max_rss_kib=max(e['peak_rss_kib'] for e in samples))
abi,abi_sample=run(a.consumer,['contract'])
result=dict(scope='fresh Linux processes, cache not flushed; wall includes process start/read/serialize/exit, not kernel or UI. Consumer fixture bytes are embedded; CLI reads stdin transport; scope is not equal-input-format speedup.',measured_clock='native minimal-launcher CLOCK_MONOTONIC; per-child Linux wait4 ru_maxrss',repeats=a.repeats,path_dependency_bin_sha256=hashp(a.consumer),comparison_cli_bin_sha256=hashp(a.cli),fixture_hashes=json.loads((fix/'fixture-hashes.json').read_bytes()),launcher_bin_sha256=hashp(d/'cold-wait'),cases=rows,semantics=semantic,capability_snapshot=abi,capability_process=abi_sample)
a.out.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n')
