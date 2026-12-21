import pathlib,json,hashlib
d=pathlib.Path(__file__).resolve().parent
p=d.parent.parent/'wish'
f=d/'fixtures'; f.mkdir(exist_ok=True)
def sha(b):return hashlib.sha256(b).hexdigest()
paths={'cad.dxf':p/'public-cad-followup/house-plan.dxf','cad.report.json':p/'public-cad-followup/strict-inspect.json','osm.xml':p/'real-site-marseille/buildings-subset.osm'}
data={name:path.read_bytes() for name,path in paths.items()}
hashes={name:sha(b) for name,b in data.items()}
assert tuple(hashes.values())==('ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815','94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239','de92a3d663553a61c3eca8e5a2473f4b1fffc76ad674e3fe8a1c3d912c4131ba')
for name,b in data.items(): (f/name).write_bytes(b)
def write(name,x): (f/name).write_text(json.dumps(x,ensure_ascii=False,separators=(',',':')))
cad_prompt='我给你一份CAD，帮我按这张图做一个概念模型。'
osm_prompt='用开放街图做这片地块的概念体量。'
generic='我想给这栋楼做个概念方案，尽量保留现有结构。'
for n,x in [('cad',cad_prompt),('osm',osm_prompt),('generic',generic)]: (f/(n+'.txt')).write_text(x)
cad_src=dict(sourceHex=data['cad.dxf'].hex(),reportHex=data['cad.report.json'].hex(),sourceSha256=hashes['cad.dxf'],reportSha256=hashes['cad.report.json'],selections=[dict(source_ordinal=1,fragment_index=i) for i in range(4)])
write('cli-cad.json',dict(input=cad_prompt,source=cad_src,height=dict(state='unknown',heightMm=None)))
r=dict(schema='tomoai.source-receipt/1',sourceId='marseille-building-subset',publisher='OpenStreetMap contributors',title='Frozen derived building subset, not original response',source=dict(kind='host_local_ref',reference='marseille-building-subset'),acquisition=dict(kind='bytes',acquiredUtc='2026-12-21T20:19:02Z',mediaType='application/xml',bytes=len(data['osm.xml']),sha256=hashes['osm.xml'],retention='available_for_local_recheck'),rights=dict(kind='declared_license',identifier='ODbL-1.0',basisUrl='https://www.openstreetmap.org/copyright',attribution='© OpenStreetMap contributors',scopeNote='Frozen public derived subset; not whole AOI or proof of publisher authenticity.'),claims=[])
write('osm.receipt.json',r)
write('cli-osm.json',dict(sourceXml=data['osm.xml'].decode(),sourceReceipt=r,selectedWays=[dict(id='5051212',version=26),dict(id='154572329',version=1)]))
write('fixture-hashes.json',hashes)
