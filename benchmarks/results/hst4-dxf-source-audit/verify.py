#!/usr/bin/env python3
"""Independent ezdxf audit and byte/handle binding for actual source audit."""
import sys,json,hashlib,pathlib,subprocess,collections
import ezdxf
p=pathlib.Path(sys.argv[1]); report_path=pathlib.Path(sys.argv[2]); exact_path=pathlib.Path(sys.argv[3])
raw=p.read_bytes(); sha=lambda x:hashlib.sha256(x).hexdigest()
assert sha(raw)=='ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815'
doc=ezdxf.readfile(str(p));audit=doc.audit();assert len(audit.errors)==len(audit.fixes)==0
r=json.loads(report_path.read_bytes()); e=json.loads(exact_path.read_bytes())['report']
assert r['source_bytes']==len(raw)==86949 and doc.units==r['source_insunits']==4
assert (len(e['source_records']),len(e['curves']),r['exact_omitted'])==(278,442,67) and not r['exact_profile_complete']
inserts={x.dxf.handle:x for x in doc.modelspace().query('INSERT') if x.attribs}
assert len(inserts)==len(r['attributed_root_inserts'])==15
lines=raw.decode('utf-8').splitlines()
def hkey(row):
 i=row['line']-1
 assert lines[i].strip()=='0'
 fields=[]
 j=i+2
 while j<len(lines) and lines[j].strip()!='0':
  fields.append((int(lines[j].strip()),lines[j+1]));j+=2
 assert any(k==5 and int(v.strip(),16)==int(row['handle'],16) for k,v in fields),row
 return lines[i+1].strip(),fields
for item in r['attributed_root_inserts']:
 ins=inserts[item['source']['handle']]
 assert ins.dxf.name==item['block_name'] and ins.dxf.layer==item['layer']
 assert hkey(item['source'])[0]=='INSERT' and hkey(item['seqend'])[0]=='SEQEND'
 actual={a.dxf.handle:a for a in ins.attribs}
 assert len(actual)==len(item['attributes'])==1
 for attr in item['attributes']:
  a=actual[attr['source']['handle']]
  assert (a.dxf.tag,a.dxf.text,a.dxf.layer)==(attr['tag'],attr['raw_value'],attr['layer'])
  assert hkey(attr['source'])[0]=='ATTRIB'
assert len(r['reachable_model_annotations'])==21
for item in r['reachable_model_annotations']:
 entity=doc.entitydb[item['source']['handle']]
 kind,fields=hkey(item['source'])
 assert entity.dxftype()==kind
 disposition=e['source_records'][item['exact_ordinal']-1]
 assert disposition['line']==item['source']['line'] and disposition['handle']==item['source']['handle'] and disposition['layer']==item['effective_layer']
 assert [(e['source_records'][i-1]['handle'],e['source_records'][i-1]['line'])for i in disposition['occurrence_path']]==[(q['handle'],q['line'])for q in item['occurrence_path']]
 if kind=='DIMENSION':
  assert item['annotation']['data']['actual_measurement'] is None and item['annotation']['data']['text_override']=='<>'
assert sha(p.read_bytes())==sha(raw)
print(json.dumps({'source_sha256':sha(raw),'source_audit_sha256':sha(report_path.read_bytes()),'old_exact_report_sha256':sha(exact_path.read_bytes()),'source_bytes':len(raw),'ezdxf_version':ezdxf.__version__,'audit_errors':len(audit.errors),'audit_fixes':len(audit.fixes),'root_attributed_insert_count':15,'reachable_annotations':21,'old_omitted':67,'old_curves':442,'exact_scope':'source evidence only; no strict full import or geometry promotion'},indent=2))
