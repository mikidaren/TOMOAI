"""Check source, metric and exact cross-reference identity with no automatic design rejection."""
from pathlib import Path
import json,math,hashlib
R=Path(__file__).parent
def read(name):return json.loads((R/name).read_text())
sources=read("sources.json")["items"]; src={s["id"]:s for s in sources}
assert len(src)==len(sources)
cards={}
for file in R.glob("cards-*.jsonl"):
 raw=file.read_bytes()
 for line in raw.splitlines():
  c=json.loads(line); assert c["card_id"] not in cards
  cards[c["card_id"]]=c
 print(file.name,hashlib.sha256(raw).hexdigest())
groups=read("normative-rules.json")["items"]
rules={}
for g in groups:
 c=cards[g["card_id"]]; s=src[g["source_id"]]
 assert c["source"]["edition"]==s["id"] and c["source"]["citation"]==s["announcement_url"]
 for r in g["rules"]:
  key=(g["card_id"],r["metric"]); assert key not in rules;rules[key]=r
  assert r["clause"] and r["printed_page"] and r["applies_when"] and r["datum"]
  if r["comparison"]=="qualitative":assert r["value"] is None and r["unit"] is None
  else:assert r["comparison"] in {"gte","lte","eq","lt","gt"} and isinstance(r["value"],(int,float)) and math.isfinite(r["value"]) and r["unit"] in {"mm","m","percent","ratio","count"}
for item in read("practice-index.json")["items"]:
 assert item["source_id"] in src and all(c in cards for c in item["related_rule_card_ids"])
for s in read("practice-stacks.json")["items"]:
 c=cards[s["card_id"]]; assert c["source"]["edition"]==s["source_id"]
 assert c["modeling_strategy"]["construction_order"]==[r["role"] for r in s["base_to_finish"]]
 assert all(x["thickness_um"] is None for x in s["base_to_finish"])
 assert all(r in cards for r in s["related_rule_card_ids"])
# In the published repository confirm the actual generic family manifest value.
family_root=R.parent/"Architectural Parametric Assemblies"
manifest_paths={p.parent.name:p for p in family_root.glob("*/models/*/manifest.json")}
if manifest_paths:
 linked={f for g in groups for f in g["related_family_ids"]}
 linked|={f for p in read("practice-index.json")["items"] for f in p["related_family_ids"]}
 assert linked<=manifest_paths.keys(),sorted(linked-manifest_paths.keys())
 for x in read("example-crosswalk.json")["items"]:
  r=rules[(x["rule_card_id"],x["metric"])]
  assert r["value"]==x["reference"]
  v=json.loads(manifest_paths[x["card_id"]].read_text())["items"][0]
  for key in x["observed_dimension_path"].split("."):
   v=v[int(key)] if isinstance(v,list) else v[key]
  assert math.isclose(v,x["observed"],rel_tol=0,abs_tol=1e-8),(x["card_id"],v,x["observed"])
else:
 print("Detached data checkpoint: family crosswalk will be verified at integration")
print(len(sources),"sources;",len(cards),"cards;",len(rules),"rules;",len(read("practice-stacks.json")["items"]),"practice stacks")
