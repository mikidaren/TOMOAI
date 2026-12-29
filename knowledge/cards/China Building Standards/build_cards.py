"""Generate local-review cards and machine-readable rule reference from curated evidence.
Source text is summarized; no atlas detail is reproduced. Values are boundary facts,
not invented nominal dimensions or authorization for a compliance decision.
"""
import json, pathlib, hashlib
from decimal import Decimal
ROOT=pathlib.Path(__file__).parent
SOURCE_DATE="2026-12-30"
sources=[]
def gb(code,title,issued,effective,url,topic,**kw):
    sources.append(dict(id=code,title=title,kind="mandatory_engineering_code",issued=issued,effective=effective,authority="住房和城乡建设部",announcement_url=url,topics=topic,checked_on=SOURCE_DATE,rights_status="unknown",status_evidence="official publication and effective date verified; check subsequent amendments for the project",**kw))
def atlas(code,title,date,url,topic,replaces=None,**kw):
    sources.append(dict(id=code,title=title,kind="national_standard_design_atlas",issued=date,effective=date,authority="中国建筑标准设计研究院",catalog_url=url,topics=topic,replaces=replaces,checked_on=SOURCE_DATE,rights_status="unknown",status_evidence="publisher catalogue marked current; methods are selections, check applicable mandatory codes",**kw))
m="https://www.mohurd.gov.cn/gongkai/zc/wjk/art/"
e="https://ebook.chinabuilding.com.cn/zbooklib/book/detail/show?SiteID=1&bookID="
gb("GB 55031-2022","民用建筑通用规范","2022-07-15","2023-03-01",m+"2024/art_17339_767703.html",["楼梯","栏杆","门窗","屋面"],pdf_url="https://www.mohurd.gov.cn/cms_files/filemanager/1150240553/attach/202411/2578447c-bdb8-4da1-9381-6c26b417abaa.pdf",supersession_note="公告列明GB 50352-2019、JGJ 102-2003等的部分强制条文废止，不等于整本废止。")
gb("GB 55038-2025","住宅项目规范","2025-03-13","2025-05-01",m+"2025/art_66adac27fa2144bb86f98fe4c297efd6.html",["住宅","楼梯","栏杆","低窗","卫生间"],pdf_url="https://www.mohurd.gov.cn/cms_files/filemanager/1150240553/attach/20253/30A9C6B776EDF009AEC63BDF948FABD7.pdf",supersession_note="整体废止GB 50368-2005；GB 50096-2011等仅公告列明的强制条款废止。")
gb("GB 55030-2022","建筑与市政工程防水通用规范","2022-09-27","2023-04-01",m+"2022/art_17339_768499.html",["屋面","外墙","窗洞口","地下室","湿区"],pdf_url="https://www.mohurd.gov.cn/cms_files/filemanager/1150240553/attach/202411/3230e391-e5b9-493b-b79d-85f49fc6cb92.pdf",supersession_note="GB 50345-2012、GB 50108-2008等公告列出的旧强制条款废止；不能继续以旧图集中的防水等级替代新规范。")
gb("GB 55037-2022","建筑防火通用规范","2022-12-27","2023-06-01",m+"2024/art_17339_770016.html",["幕墙","洞口","竖井","防火分隔"],reading_url="https://js.119.gov.cn/202509/fe45189e7ac74137983ba8a111eea40c_c_0738bb1eadf249658e47.html",pdf_url="https://js.119.gov.cn/group1/M00/01/D6/rBPe7Wi5YSWATAAkABU9IFBisPA109.pdf",reading_note="江苏消防公开附档为第三方排版文本；核对正文条号，不将条文说明当强制条文。",supersession_note="GB 50016-2014(2018年版)公告所列强制条款废止，并非全文一概废止。")
gb("GB 55003-2021","建筑与市政地基基础通用规范","2021-04-09","2022-01-01",m+"2024/art_17339_761185.html",["基础","地勘","基坑"],pdf_url="https://www.mohurd.gov.cn/cms_files/filemanager/1150240553/attach/202411/61f4b4abd733164ed5ddef0885fb775f.pdf")
gb("GB 55001-2021","工程结构通用规范","2021-04-09","2022-01-01",m+"2021/art_17339_761192.html",["结构","荷载","承托"])
gb("GB 55002-2021","建筑与市政工程抗震通用规范","2021-04-09","2022-01-01",m+"2021/art_17339_761174.html",["结构","抗震","楼梯","基础"])
gb("GB 55007-2021","砌体结构通用规范","2021-04-09","2022-01-01",m+"2021/art_17339_761188.html",["砌体","洞口","过梁"])
gb("GB 55008-2021","混凝土结构通用规范","2021-09-08","2022-04-01",m+"2021/art_17339_762454.html",["板","梁","楼梯","基础"])
gb("GB 55015-2021","建筑节能与可再生能源利用通用规范","2021-09-08","2022-04-01",m+"2021/art_17339_762460.html",["外墙","幕墙","门窗","保温"])
gb("GB 55019-2021","建筑与市政工程无障碍通用规范","2021-09-08","2022-04-01",m+"2021/art_17339_762461.html",["无障碍","扶手","台阶","坡道"],reading_url="https://snamr.shaanxi.gov.cn/sy/ztzl/sbgxhxfpyjhx/bzcx/gjbz/202410/t20241024_3439037.html")
gb("GB 55032-2022","建筑与市政工程施工质量控制通用规范","2022-07-15","2023-03-01",m+"2024/art_17339_767714.html",["施工质量","验收"])
atlas("23J909","工程做法","2023-09-01",e+"155371",["室外","地下防水","楼地面","踢脚","屋面","墙饰面","顶棚","涂料"],"05J909",scope_note="现行总图集，按部位和材料体系选做法，细部索引及分层构造，不把不同系统叠成同一个实体。")
atlas("22J403-1","楼梯 栏杆 栏板（一）","2022-12-01",e+"154649",["楼梯","栏板","扶手","转折","端头"],"15J403-1")
atlas("22G101-3","混凝土结构施工图平面整体表示方法制图规则和构造详图（独立基础、条形基础、筏形基础、桩基础）","2022-05-01",e+"153226&isEnterprise=Y",["基础","平法","配筋","基础梁"],"16G101-3")
atlas("22G101-2","混凝土结构施工图平面整体表示方法制图规则和构造详图（现浇混凝土板式楼梯）","2022-05-01",e+"153225&isEnterprise=Y",["楼梯","平法","滑动支座","抗震"],"16G101-2")
# Atlas metadata dates verified by its own current listing; unknown dates stay null.
atlas("22J603-1","铝合金门窗","2022-10-01",e+"154660",["门窗","附框","安装","型材","耐火窗"],"02J603-1")
atlas("12J201","平屋面建筑构造",None,e+"55880",["平屋面","卷材","泛水","排水"],["99J201-1","03J201-2"],scope_note="老图集，与GB 55030-2022等新强制规范对照，不将其旧防水等级当现行规则。")
atlas("10J301","地下建筑防水构造","2010-03-01",e+"55823",["地下室","底板","侧墙","变形缝","穿墙管"],"02J301",scope_note="图集登记现行但年代较早，新强制规范优先。")
atlas("25J827","《建筑与市政工程无障碍通用规范》图示","2026-10-01",e+"155982",["无障碍","坡道","扶手","出入口"],scope_note="GB 55019-2021图示参考。")
S={s["id"]:s for s in sources}
S["12J201"]["effective"]="2012-06-01"
cards=[]; groups=[]
def metric(clause,page,key,label,condition,op,value,unit,datum):
 return dict(clause=clause,printed_page=page,metric=key,label=label,applies_when=condition,comparison=op,value=value,unit=unit,datum=datum)
def note(clause,page,key,condition,text):
 return dict(clause=clause,printed_page=page,metric=key,applies_when=condition,comparison="qualitative",value=None,unit=None,datum=text)
def add(k,title,source,page,topic,system,components,conditions,exclusions,rules,views,related,probes=None):
 sid=S[source]
 cid="cn-"+k
 group=dict(card_id=cid,source_id=source,kind="mandatory_reference",rules=rules,related_family_ids=related,assumptions=["未提供建筑类别、使用对象等适用条件时保持待核，不把所有阈值并用。","仅作来源定位和可编辑参数参考，不形成自动合规判定。"])
 groups.append(group)
 # Keep threshold comparator in both text and companion rule record. Card Quantity describes
 # a literal number observed in source, not a permissible interval or recommended model value.
 ps=[]
 for r in rules:
  if r["unit"] in ("mm","m") and isinstance(r["value"],(int,float)):
   val=str(r["value"]); um=int(Decimal(val)*(1000 if r["unit"]=="mm" else 1000000))
   ps.append(dict(key=r["metric"],quantity=dict(state="value",basis="observed_source_example",original=[val,val],original_unit=r["unit"],canonical=[um,um],canonical_unit="um")))
  if len(ps)==16: break
 notes=[f'{r["clause"]} {r.get("label",r["metric"])}：{r["comparison"]} {r["value"] if r["value"] is not None else ""}{r["unit"] or ""}；{r["applies_when"]}；基准/说明：{r["datum"]}' for r in rules]
 assert len(notes)<=16 and len(set(r["metric"] for r in rules))==len(rules)
 comps=[dict(role=role,material=mat,profile=profile,parameters=ps if i==0 else []) for i,(role,mat,profile) in enumerate(components)]
 cs=dict(card_id=cid,title=title,system=system,assembly_type=k,tags=[topic,"中国规范",source.split()[1],k],source=dict(authors=["住房和城乡建设部"],book_title=sid["title"],edition=source,year=int(source.split("-")[-1]),publisher=None,isbn=None,printed_page=page,pdf_page_index=None,pdf_sha256=None,figure_detail_id=k,citation=sid["announcement_url"]),application=dict(typologies=[topic],materials=["按工程选用"],orientation="Z向上，测量基准按各条规则标示",conditions=conditions,exclusions=exclusions),components=comps,relations=[],modeling_strategy=dict(operations=["blueprint_parameter","section_inspection"],reuse="参数和边界语义供局部构造建模与审阅；阈值比较与适用条件单独在 normative-rules.json 中表达。",construction_order=[x[0] for x in components],inspection_views=views),verification=dict(probes=probes or ["section","orientation"],geometric_limits=notes,qualified_review=["对照原规范及项目适用条件；不能由几何推断消防、结构或材料性能。"]),limitations=["规范数字为条件化边界值，不是统一推荐尺寸，不能自动覆盖使用者设计。","本地审阅卡；原文与后续修订优先。无 PDF 字节时不伪造 SHA；原页定位由官方公开文本核实。"])
 cards.append(cs)
A="GB 55031-2022";B="GB 55038-2025";C="GB 55030-2022";D="GB 55037-2022"
STAIRS=["tomoai-stair-parallel-equal","tomoai-stair-parallel-asymmetric","tomoai-stair-straight","tomoai-stair-three-flight"]
GUARDS=["tomoai-guard-stair-transition","tomoai-guard-balcony-guard","tomoai-guard-end-restraint"]
WINS=["tomoai-window-casement","tomoai-window-high-awning","tomoai-window-corner-column","tomoai-window-stick-curtain-wall"]
ROOFS=["tomoai-roof-flat-parapet","tomoai-roof-asymmetric-gable","tomoai-roof-access-attic"]
FOUND=["tomoai-foundation-stepped-pad","tomoai-foundation-wall-strip","tomoai-foundation-piled-raft"]
add("civil-stair-clearance","公共楼梯：净宽、平台、净高与级数",A,"10–11","楼梯","structure",[("flight","按工程选用","踏步连续边界"),("rail","按设计","扶手中心及凸出物"),("landing","按设计","平台完成面"),("overhead","按设计","净高障碍")],["民用建筑日常公共楼梯；净宽按人流与扶手位置确定。"],["非公共楼梯及特殊人群专用楼梯需另核；结合防火疏散人数。"],[
metric("5.3.2",10,"flow-width","每股人流宽","日常公共楼梯","eq",550,"mm","有效横向宽度"),
metric("5.3.2",10,"minimum-flows","最少人流股数","日常公共楼梯","gte",2,"count","按使用特征核股数"),
note("5.3.3",10,"width-datum","公共楼梯","单侧从墙饰面至扶手中心；双侧取扶手中心间横距；存在凸出物则由凸出面起量。"),
metric("5.3.3",11,"wall-handrail-gap","靠墙扶手边距","靠墙扶手","gte",40,"mm","墙完成面至扶手边缘"),
metric("5.3.5",11,"turn-landing","转向平台净宽","变向平台（同时不小于梯段净宽）","gte",1200,"mm","完成面障碍间净宽"),
metric("5.3.5",11,"wall-turn-landing","实体中墙端部平台净宽","中部实体墙，扶手转向端","gte",1300,"mm","完成面障碍间净宽"),
metric("5.3.5",11,"straight-landing","直跑中间平台","直跑楼梯","gte",900,"mm","完成面净宽"),
metric("5.3.7",11,"landing-headroom","平台与下部过道净高","公共楼梯","gte",2000,"mm","至上方障碍垂直距离"),
metric("5.3.7",11,"flight-headroom","梯段净高","公共楼梯","gte",2200,"mm","至上方障碍垂直距离"),
metric("5.3.8",11,"min-risers","每跑最少踏步","公共楼梯","gte",2,"count","级数"),
metric("5.3.8",11,"max-risers","每跑最多踏步","公共楼梯","lte",18,"count","级数"),
metric("5.3.6",11,"door-tread-gap","正对梯段门距踏步","公共楼梯正对梯段的楼梯间门","gte",600,"mm","门至踏步边缘")],["剖面","完成面净宽平面","洞口俯视"],STAIRS,["headroom","section","orientation"])
add("civil-stair-tread","公共楼梯：踏步高宽的按类型选取",A,"11","楼梯","structure",[("tread","按设计","踏面与踢面"),("landing","按设计","平台完成面")],["表5.3.9按建筑类别和楼梯是否主要垂直交通选取。"],["托儿所、幼儿园、中小学、老年人照料设施不使用该表普通公共或非住宅居住建筑分组；住宅另核GB 55038-2025。"],[
metric("5.3.9表",11,"public-primary-going","主要楼梯踏面","公共建筑以楼梯为主要垂直交通、非住宅类居住建筑（见表注）","gte",260,"mm","踏面宽"),
metric("5.3.9表",11,"public-primary-riser","主要楼梯踢面","公共建筑以楼梯为主要垂直交通、非住宅类居住建筑（见表注）","lte",165,"mm","踏步高度"),
metric("5.3.9表",11,"residential-elevator-going","第二组踏面","住宅公共楼梯、以电梯为主要垂直交通的多层公共建筑和高层建筑裙房楼梯","gte",260,"mm","踏面宽"),
metric("5.3.9表",11,"residential-elevator-riser","第二组踢面","住宅公共楼梯、以电梯为主要垂直交通的多层公共建筑和高层建筑裙房楼梯","lte",175,"mm","踏步高度"),
metric("5.3.9表",11,"highrise-elevator-going","高层组踏面","以电梯为主要垂直交通的高层和超高层建筑楼梯","gte",250,"mm","踏面宽"),
metric("5.3.9表",11,"highrise-elevator-riser","高层组踢面","以电梯为主要垂直交通的高层和超高层建筑楼梯","lte",180,"mm","踏步高度"),
metric("5.3.9",11,"winder-going","扇形踏面","螺旋梯和扇形踏步","gte",220,"mm","距内侧扶手中心250mm处"),
metric("5.3.10",11,"adjacent-riser-delta","相邻梯段踏步高差","公共楼梯","lte",10,"mm","相邻梯段踢面高差；本跑各级宽、高一致")],["梯段中心剖面","踏步基准"],STAIRS)
add("civil-guard","民用临空防护：栏杆有效高度、可踏面与净空",A,"19","栏杆","enclosure",[("guard","按设计","栏杆或栏板"),("walking-surface","按设计","真实可踏面"),("vertical-member","按设计","竖杆边界")],["阳台、外廊、室内回廊、中庭、内天井、上人屋面、楼梯等民用建筑临空部位。"],["住宅项目专门规定与本规范有差异时复核适用规则；扶手握持高度与防护高度独立。"],[
metric("6.6.1-2",19,"guard-min-height","临空防护垂直高度","所列临空部位","gte",1100,"mm","楼地面或屋面至扶手顶部；符合可踏条件则起点改为可踏面"),
metric("6.6.1-2",19,"step-surface-min-width","可踏部位宽度判定","同时满足高度≤450mm","gte",220,"mm","实际台面宽度"),
metric("6.6.1-2",19,"step-surface-max-height","可踏部位高度判定","同时满足宽度≥220mm","lte",450,"mm","台面至底面"),
metric("6.6.3",19,"child-clear-gap","儿童场所竖杆净空","少年儿童专用活动场所且竖向杆件","lte",110,"mm","杆件有效边界间净距"),
metric("6.6.4",19,"bottom-closed-zone","下方活动区域栏杆底部不留空","临空且下方有人员活动的公共场所","gte",100,"mm","由地面起的封闭区域"),
note("6.6.2",19,"glass-lamination","楼梯、阳台、平台、走道及中庭临空玻璃栏板","玻璃种类要求为夹层玻璃；构造、承载仍验算。")],["竖向防护剖面","竖杆净距","边缘节点"],GUARDS)
add("civil-low-window","民用门窗：临空窗台防护及玻璃",A,"18–19","窗洞","enclosure",[("window","按设计","窗框和开启扇"),("sill","按设计","窗台或可踏面"),("guard","按设计","附加防护")],["除住宅外的民用临空窗台；落地玻璃和公共走道开启扇分别核条件。"],["住宅低窗按GB 55038-2025；产品抗风性能不得从外形推断。"],[
metric("6.5.6",19,"low-sill-trigger","窗台净高触发防护","非住宅民用临空窗","lt",800,"mm","楼地面至窗台"),
metric("6.5.6",19,"window-protection-height","低窗台防护高度","前述窗台低于800mm","gte",800,"mm","楼地面或可踏面"),
metric("6.5.4-2",18,"corridor-sash-height","走廊开启扇下缘","开启朝公共走道","gte",2000,"mm","走道地面至扇底"),
note("6.5.2",18,"frame-wall","门窗与墙体界面","记录连接件、密封、不同材料接口，结构和密封不能互相替代。"),
note("6.5.5",18,"safety-glass","全玻璃门及落地窗","选择安全玻璃，并考虑防撞标志。")],["窗台局部剖面","开启包络"],WINS)
add("residential-stair","住宅公共楼梯：净宽、踏步、扶手和梯井",B,"11–12","楼梯","structure",[("flight","按设计","梯段完成面"),("handrail","按设计","握持线"),("well","空间","真实梯井净边")],["城镇住宅项目公共楼梯。最高入户层楼面相对室外设计地面高度参与分组。"],["扶手握持高度不等同临空防护净高；净宽还需结合防火疏散。"],[
metric("4.2.2-1",11,"one-rail-width","单边栏杆梯段净宽","最高入户楼面高≤15m且一边栏杆","gte",1000,"mm","实际净宽"),
metric("4.2.2-1",11,"two-wall-width","双墙梯段净宽","最高入户楼面高≤15m，两侧墙","gte",1100,"mm","实际净宽"),
metric("4.2.2-1",11,"upper-storey-width","较高住宅梯段净宽","最高入户楼面高>15m","gte",1100,"mm","实际净宽"),
metric("4.2.2-2",11,"going","公共楼梯踏面","住宅公共楼梯","gte",260,"mm","完成面"),
metric("4.2.2-2",11,"riser","公共楼梯踢面","住宅公共楼梯","lte",175,"mm","相邻完成面垂直差"),
metric("4.2.2-3",11,"handrail","楼梯扶手高度","住宅公共楼梯","gte",900,"mm","按楼梯扶手测量规则；不作为临空栏板高度"),
metric("4.2.2-3",12,"long-horizontal-handrail","长水平段扶手高度","水平段栏杆长度>500mm","gte",1200,"mm","水平段完成面"),
metric("4.2.2-3",12,"vertical-gap","楼梯竖杆净距","住宅公共楼梯","lte",110,"mm","竖杆有效边界之间"),
metric("4.2.2-4",12,"well-trigger","梯井安全措施触发","梯井净宽超过此值","gt",110,"mm","相邻梯段临空边净宽")],["踏步中心剖面","梯井平面","水平段立面"],STAIRS+GUARDS,["headroom","section","orientation"])
add("residential-guard-window","住宅阳台、公共临空防护与低窗台",B,"11、13","栏杆","enclosure",[("guard","按设计","防护栏杆"),("walkable","按设计","完成面与可登踏面"),("window","按设计","外窗台")],["城镇住宅项目。阳台与公共外廊、回廊、内天井、室外楼梯、上人屋面按各条分别核。"],["不把一般民用1100mm防护限值直接用于住宅阳台；凸窗按窗台高度分支。"],[
metric("4.1.15-1",11,"balcony-guard-height","住宅阳台栏杆净高","住宅阳台","gte",1200,"mm","完成面可踏基准"),
metric("4.1.15-1",11,"balcony-gap","阳台竖杆净距","住宅阳台栏杆","lte",110,"mm","实际边界间"),
metric("4.2.8-1",13,"public-guard-height","公共临空栏杆净高","住宅外廊、室内回廊、内天井、室外楼梯及上人屋面等","gte",1200,"mm","完成面可踏基准"),
metric("4.2.8-2",13,"public-guard-gap","公共临空栏杆净距","住宅外廊、室内回廊、内天井、室外楼梯及上人屋面等竖向杆件","lte",110,"mm","实际边界间，并考虑防攀登与防落物"),
metric("4.1.16",11,"window-trigger","低窗防护触发","临空外窗窗台距室内地面净高","lt",900,"mm","室内完成面"),
metric("4.1.16",11,"low-window-guard","一般低窗防护","窗台净高<900mm","gte",900,"mm","室内地面或可登踏面"),
metric("4.1.16",11,"bay-low-guard","凸窗低窗台防护","凸窗台≤450mm","gte",900,"mm","窗台面至防护顶部"),
metric("4.1.16",11,"bay-high-guard","凸窗高窗台防护","凸窗台>450mm","gte",600,"mm","窗台面至防护顶部；靠外窗布置")],["阳台边剖","低窗剖面"],GUARDS+WINS)
add("residential-wet-room","住宅卫生间：防水收口、坡度与完成面高差",B,"10","湿区","finish",[("finish","按设计","防滑饰面及排水坡"),("membrane","按设计","连续防水层"),("drain","按设计","地漏及节点连接"),("adjacent-floor","按设计","邻接干区完成面")],["城镇住宅卫生间、厨房和封闭阳台的相关完成面衔接。"],["高度、长度阈值不代替材料性能和防水等级；卫生间具体布置须核其他条款。"],[
metric("4.1.9-1",10,"drain-slope","卫生间地面坡度","卫生间地漏排水","gte",1,"percent","完成面坡向地漏"),
metric("4.1.9-2",10,"shower-upturn","淋浴区墙面防水高度","淋浴区，且不低于喷淋口","gte",2000,"mm","墙面防水有效高度"),
metric("4.1.9-3",10,"basin-upturn","洗面器墙面防水","洗面器位置","gte",1200,"mm","墙面防水有效高度"),
metric("4.1.9-4",10,"other-wall-upturn","其余墙面泛水","卫生间非上述专门位置","gte",250,"mm","地面防水翻起"),
metric("4.1.10",10,"slip-cof","静摩擦系数","卫生间地面","gte",0.6,"ratio","材料试验量，不从几何推断"),
metric("4.1.12",10,"adjacent-ffl-delta","邻接完成面高差","厨房、卫生间、封闭阳台与邻接空间","lte",15,"mm","两侧地面完成面，斜坡过渡"),
metric("4.1.12",10,"entry-threshold","户门门槛及内外高差","住宅户门","lte",15,"mm","门槛/户门内外地面完成面差分别核")],["地漏剖面","门槛剖面","湿区墙地连接"],[])
add("roof-drainage","屋面排水：结构坡与材料坡的独立判定",C,"16–17","屋面","enclosure",[("deck","按设计","结构板"),("drainage-plane","按设计","有效排水坡面"),("outlet","按设计","雨水出口")],["建筑屋面工程，区分平屋面、瓦屋面、金属屋面和结构找坡。"],["不可将其他种类的坡度数字直接套用；排水计算、风荷载、材料与防水等级需另核。"],[
metric("4.4.3表",16,"flat-slope","平屋面排水坡","平屋面","gte",2,"percent","排水高差/水平投影×100"),
metric("4.4.3表",16,"tile-slope","块瓦屋面排水坡","块瓦","gte",30,"percent","坡度区别于角度"),
metric("4.4.3表",16,"corrugated-tile-slope","波形瓦坡","波形瓦","gte",20,"percent","排水面"),
metric("4.4.3表",16,"profile-metal-slope","金属压型板坡","压型金属板或金属夹芯板","gte",5,"percent","排水面"),
metric("4.4.3-2",16,"structure-slope","结构找坡坡度","屋面采用结构找坡","gte",3,"percent","结构面"),
metric("4.4.3-3",16,"gutter-slope","混凝土沟纵坡","混凝土屋面檐沟、天沟","gte",1,"percent","沿沟底排水方向"),
note("4.4.4",16,"independent-outlet","屋面","配置独立雨水收集或排水系统；雨水口、溢流和无反坡路径分别建模。"),
note("4.4.5-2",17,"joint-waterproof","天沟、檐沟、天窗、雨水管与出屋面管井等泛水","记录附加防水层或多重防水处理，追踪真实收口。")],["屋面坡向图","女儿墙收口","雨水口剖面"],ROOFS)
add("roof-waterproof","平屋面防水等级与防水层计数",C,"15–17","屋面","enclosure",[("deck","按设计","结构顶面"),("waterproof-layer","分材质","防水层"),("protection","按工程","保护层")],["按平屋面工程选用防水等级。每一道必须为所选系统有效防水做法，不把保护层当防水层。"],["不能由层数自动确定防水等级；材料厚度、耐久性与节点完整性应另核。"],[
metric("4.4.1表1",15,"grade1-layers","一级平屋面防水道数","一级防水","gte",3,"count","防水做法"),
metric("4.4.1表1",15,"grade1-roll","一级平屋面卷材","一级防水","gte",1,"count","卷材防水层"),
metric("4.4.1表1",15,"grade2-layers","二级平屋面防水道数","二级防水","gte",2,"count","防水做法"),
metric("4.4.1表1",15,"grade2-roll","二级平屋面卷材","二级防水","gte",1,"count","卷材防水层"),
metric("4.4.1表1",15,"grade3-layers","三级平屋面防水道数","三级防水","gte",1,"count","防水做法"),
note("4.4.6",17,"cover-non-exposed","非外露防水材料暴露使用","另设保护层；分离材料层与防水功能计数。")],["屋面材料层剖切","节点连续性"],ROOFS)
add("window-water-management","窗洞口及外墙防水：密封、滴水与坡度",C,"17–18","窗幕墙","enclosure",[("window-frame","按设计","框墙连接边"),("sill-drain","按设计","外倾排水板及滴水"),("seal","按设计","缝隙密封")],["建筑外墙门窗洞口，雨篷、开敞外廊与阳台需各自排水构造。"],["不可仅靠窗框居中或设置间隙声称水密；性能级别来自产品和试验。"],[
note("4.5.3-1",17,"frame-perimeter-seal","框与墙体连接缝","缝内设防水密封材料；记录连续性。"),
note("4.5.3-2",18,"head-drip","外墙门窗洞口","上楣设置滴水构造。"),
metric("4.5.3-4",18,"sill-slope","窗台排水坡","窗台设置排水板及滴水构造","gte",5,"percent","窗台向外有效排水面"),
metric("4.5.4-1",18,"canopy-slope","雨篷外排坡","雨篷","gte",1,"percent","雨篷排向外缘"),
metric("4.5.4-2",18,"balcony-slope","阳台排水坡","开敞阳台","gte",1,"percent","朝水落口；接入排水系统"),
note("4.5.2-3",17,"closed-curtain-waterproof","封闭式幕墙","达到一级防水要求；不是耐火等级。")],["窗头","窗台及滴水剖面","幕墙外侧"],WINS+GUARDS)
add("basement-waterproof","地下工程防水：外地坪设防与覆土顶板",C,"13","基础","enclosure",[("below-grade-wall","按工程","地下结构外侧"),("waterproof-layer","按工程","连续防水层"),("grade","场地","室外地坪与覆土界面")],["附建式全/半地下工程；民用建筑地下室顶板与地上建筑连接。"],["基础标高、承载、配筋和地下水位不能由防水高度条款反推。"],[
metric("4.2.7",13,"grade-upturn","附建地下工程防水设防高出地坪","附建式全地下或半地下","gte",300,"mm","室外地坪至设防顶端"),
metric("4.2.8-2",13,"cover-upturn","地下室顶板邻接地上建筑泛水","民用地下室顶板与地上建筑相邻","gte",500,"mm","覆土或场地表面至泛水上缘"),
metric("4.2.6",13,"backfill-compaction","约束范围回填压实系数","基底至结构底板以上500mm及结构顶板以上不小于500mm范围","gte",0.94,"ratio","试验材料压实指标"),
note("4.2.8-1",13,"overburden-drainage","民用地下室顶板","覆土积水需导至周围土体或建筑排水系统，连续路径另核。")],["底板外墙剖切","覆土顶板收口"],FOUND)
add("fire-perimeter","幕墙板边及防火分隔穿孔的封堵语义",D,"35–36","幕墙","enclosure",[("slab-edge","按结构设计","楼板外沿"),("curtain-cavity","空间","幕墙竖向空腔"),("firestop","按防火系统","层间及穿孔封堵")],["各层楼板边缘与建筑幕墙；防火分隔构件上的各类穿孔。"],["此条本身未给出统一封堵厚度；不能从建模几何或材料名推断耐火极限。"],[
note("6.2.4",35,"curtain-storey-firestop","建筑幕墙每层楼板外沿","各层设置对竖向火势蔓延的有效阻隔；识别连续空腔路径，封堵几何与构造系统关联。"),
note("6.2.3",35,"opening-fire-separation","建筑外墙相邻开口","实体分隔或其他防火措施阻断延烧，实体防火性能与外墙对应。"),
note("6.3.4",36,"penetration-firestop","管线穿防火墙、隔墙、井壁、变形缝处和楼板","封堵组件耐火性能需达到相应被穿越分隔要求。")],["楼板外沿","幕墙竖剖","穿孔剖面"],["tomoai-window-stick-curtain-wall"])
add("wet-room-waterproof","室内用水空间防水：坡向、墙面与穿管",C,"19","湿区","finish",[("floor-waterproof","按设计","地面防水层"),("wall-waterproof","按设计","翻起防水"),("sleeve","按设计","穿板防水套管"),("drain","按设计","地漏管根")],["建筑室内有防水要求楼地面和用水空间；按项目防水等级选材料组合。"],["住宅还需结合GB 55038-2025；不以套管高度代替密封做法。"],[
metric("4.6.1表",19,"grade1-floor-layers","一级楼地面防水道数","室内防水一级","gte",2,"count","有效防水做法"),
metric("4.6.1表",19,"grade2-floor-layers","二级楼地面防水道数","室内防水二级","gte",1,"count","有效防水做法"),
metric("4.6.2",19,"wall-waterproof-count","墙面防水层道数","室内工程","gte",1,"count","有效防水层"),
metric("4.6.3",19,"wet-drain-slope","排水坡","有防水要求的室内楼地面","gte",1,"percent","坡向地漏/排水设施"),
metric("4.6.4",19,"shower-wall-height","淋浴区防水层翻起","淋浴区，且不低于喷淋口","gte",2000,"mm","墙面有效防水高度"),
metric("4.6.4",19,"basin-wall-height","盥洗池等用水处墙面","用水处","gte",1200,"mm","墙面有效防水高度"),
metric("4.6.4",19,"other-wall-height","其他墙面泛水翻起","非上述用水部位","gte",250,"mm","地面防水向上"),
metric("4.6.6-3",19,"sleeve-above-finish","穿楼板防水套管高出完成面","穿楼板的防水套管","gte",20,"mm","装饰层完成面至套管顶"),
note("4.6.6-1、2",19,"penetration-seals","地漏管根及穿板/墙套管","密封与套管填嵌均独立建模检查。")],["墙地转角","套管与地漏剖面"],[])
# Standard-practice retrieval map: publicly listed chapter locators, not detailed atlas plates.
practice=[
("23J909","地下工程防水","50、57、60–66","由基层/结构侧、主防水层、保护构造、施工缝与穿管节点独立表示；不同底板、侧墙和顶板系统分开。",["cn-basement-waterproof"],FOUND),
("23J909","楼地面工程做法","74、78–79","楼面承重板、找平/隔声/保温与饰面不合并；湿区保留地漏、坡层与防水翻起，完成面与结构顶面为不同 datum。",["cn-residential-wet-room","cn-wet-room-waterproof"],STAIRS+FOUND),
("23J909","室外台阶、坡道","13、16、18、25","从室外完成面至入口平台按连续路径表达，扶手与挡边另列；坡面坡向及排水收口作为可编辑属性。",["cn-civil-stair-clearance"],STAIRS),
("22J403-1","楼梯扶手转折与连接","20–22、23","把斜向握持中心、水平段、端头、立柱和固定件分别建模，转角连续且有可量测净空。",["cn-civil-guard","cn-residential-stair"],GUARDS),
("22G101-2","现浇板式楼梯","目录：梯板类型与支座构造","区分梯段斜板、起止端平板、平台梁、滑动支座与抗震连接意图。无配筋与结构计算输入时不推断型号。",[],STAIRS),
("22G101-3","基础平法与构造","13、26、34、48、57、61","识别独基、条基、筏板、桩承台和基础梁平面注记；结构顶底、埋置基准、钢筋保护层参数各自记录。",[],FOUND),
("22J603-1","铝合金门窗安装","18–27及目录安装节点","墙洞、附框、主框、开启扇、玻璃、密封与排水路径各自负责作用；热工与水密值不从型材外形猜。",["cn-window-water-management","cn-civil-low-window"],WINS),
("12J201","平屋面材料及节点","12、15、21","结构基层、找坡、保温、防水和保护层分角色，女儿墙、天沟、变形缝与出屋面构造单独回读；防水等级按新规范复核。",["cn-roof-drainage","cn-roof-waterproof"],ROOFS),
("10J301","地下室防水细部","20、22、25、31–37、46、58、63–64","墙底板转角、施工缝与穿墙管要连续封护且构件几何独立；旧规范图集的做法须与现行防水规范核对。",["cn-basement-waterproof"],FOUND),
("25J827","无障碍设计图示","19、36、42、61、64","无障碍流线、扶手、门和坡道按项目类型选取；不能以单个CAD样件外形替代完整连续通行审查。",[],STAIRS+GUARDS)
]
def save(name,value):
 (ROOT/name).write_text(json.dumps(value,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
save("sources.json",dict(schema="tomoai.cn-standard-source-index/1",checked_on=SOURCE_DATE,items=sources))
save("normative-rules.json",dict(schema="tomoai.cn-construction-rule-reference/1",purpose="local reference, not engine executable rules",items=groups))
save("practice-index.json",dict(schema="tomoai.cn-standard-practice-reference/1",items=[dict(source_id=a,topic=b,public_catalog_locator=c,original_modeling_guidance=d,related_rule_card_ids=e,related_family_ids=f,evidence_scope="publisher catalogue; original modelling guidance, not reconstruction of plate") for a,b,c,d,e,f in practice]))
raw=b"".join(json.dumps(c,ensure_ascii=False,sort_keys=True,separators=(",",":")).encode()+b"\n" for c in cards)
(ROOT/"cards-01.jsonl").write_bytes(raw)
print(len(sources),len(cards),sum(len(g["rules"]) for g in groups),len(practice),hashlib.sha256(raw).hexdigest())
