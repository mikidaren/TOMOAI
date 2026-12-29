"""Materialize explicit one-hop search hints for the actual host-selected catalogue."""
import argparse,hashlib,json,subprocess
from pathlib import Path
ap=argparse.ArgumentParser()
ap.add_argument("--tomoai",required=True,type=Path)
ap.add_argument("--manifest",required=True,type=Path)
ap.add_argument("--out",required=True,type=Path)
a=ap.parse_args()
sha=lambda b:hashlib.sha256(b).hexdigest()
raw=a.manifest.read_bytes()
summary=json.loads(subprocess.check_output([str(a.tomoai.resolve()),"construction-knowledge-catalog-summary-local","--host-manifest",str(a.manifest.resolve()),"--host-manifest-sha256",sha(raw)]))
normalize=lambda s:" ".join(s.split()).lower()
tags=set()
for item in json.loads(raw)["batches"]:
 b=Path(item["path"]).read_bytes()
 assert sha(b)==item["sha256"],"selected batch bytes changed"
 for line in b.splitlines():
  if line: tags.update(normalize(t) for t in json.loads(line)["tags"])
v=json.loads(Path(__file__).with_name("search-alias-vocabulary.json").read_text())
aliases=[]
for h in v["aliases"]:
 targets=[t for t in h["target_exact_tags"] if normalize(t) in tags and normalize(t)!=normalize(h["query"])]
 if targets:aliases.append(dict(query=h["query"],target_exact_tags=targets))
result=dict(schema="tomoai.construction-local-tag-alias-hints/1",origin="operator_declared_search_hints",catalog_receipt_sha256=summary["catalog_receipt_sha256"],aliases=aliases)
with a.out.open("x",encoding="utf-8") as f:json.dump(result,f,ensure_ascii=False,separators=(",",":"));f.write("\n")
print("alias_sha256",sha(a.out.read_bytes()),"aliases",len(aliases))
