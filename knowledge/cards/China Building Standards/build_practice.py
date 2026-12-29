"""Original reference layer assemblies using public atlas topic locators.
No specific detail code, thickness or product test is inferred from a chapter title.
"""
import pathlib,json,hashlib
ROOT=pathlib.Path(__file__).parent
source=json.loads((ROOT/"sources.json").read_text())
srcs={s["id"]:s for s in source["items"]}
out=[]; stacks=[]
def stack(key,title,topic,source,locator,axis,rows,scope,checks,rules,exclusions):
    # rows: stable role, material, intended physical function.
    c=srcs[source]; cid="cn-practice-"+key
    components=[dict(role=role,material=mat,profile=profile,parameters=[dict(key="layer-depth",quantity=dict(state="unspecified",reason="以工程材料、系统设计或产品构造输入为准；不从图集目录推断厚度。"))]) for role,mat,profile in rows]
    relations=[]
    # All layer sequences express adjacency, not assumption of load transfer.
    for a,b in zip(rows,rows[1:]):
        relations.append(dict(from_role=a[0],to_role=b[0],kind="abutment",contact_face="相邻实际构造面",datum="源基层向完成面方向",normal=axis,connection_type="按所选系统粘结、支承或机械固定；见应用条件",gap_or_offset=None,alternate_set=None))
    out.append(dict(card_id=cid,title=title,system="finish" if topic in ("楼地面","室内墙饰面","踢脚","顶棚","涂料") else "enclosure",assembly_type=key,tags=[topic,"标准做法","工程做法",source,key],source=dict(authors=["中国建筑标准设计研究院"],book_title=c["title"],edition=source,year=int("20"+source[:2]),publisher=None,isbn=None,printed_page=locator,pdf_page_index=None,pdf_sha256=None,figure_detail_id=key,citation=c["catalog_url"]),application=dict(typologies=[topic],materials=[r[1] for r in rows][:8],orientation="按基层至完成面源轴方向；模型使用右手坐标",conditions=[scope,"独立原创构造组织，参考公开图集目录的主题分类，不声称复刻图集详图。"],exclusions=[exclusions]),components=components,relations=relations,modeling_strategy=dict(operations=["compose_prototype","extrude","blueprint_parameter","bind_material_slot","section_inspection"],reuse="分层几何随厚度和材料槽调整；施工顺序按下列基层至完成面关系组织，细节从适用专业做法选取。",construction_order=[r[0] for r in rows],inspection_views=["构造剖面","完成面基准","节点局部"]),verification=dict(probes=["section","orientation","intersections"],geometric_limits=checks,qualified_review=["与相关强制性规范、施工要求、产品系统及项目条件联合核查；本卡不提供审批结论。"]),limitations=["图集来源定位到公开目录所示章节，未读取的详图号和固定厚度不填写。","同一材料在不同防水、节能、防火和荷载条件下不可直接互换。"]))
    stacks.append(dict(card_id=cid,source_id=source,public_catalog_locator=locator,evidence_scope="catalogue topic and independently authored assembly pattern",basis="design_assumption",source_axis=axis,base_to_finish=[dict(role=r[0],material=r[1],function=r[2],thickness_um=None) for r in rows],related_rule_card_ids=rules,conditions=scope,inspection=checks))
# 23J909 publisher catalogue explicitly lists these nine groups and subtypes; sequences below are original scheme patterns.
stack("outdoor-tiled-apron","室外散水：基层、基层整平与排水面","室外工程","23J909","31：散水",[0,0,1],[("formation","夯实土基","整平基底"),("granular-base","粒料垫层","分配荷载及排水基层"),("concrete-bed","混凝土","承托找坡层"),("surfacing","耐候面层","外排完成面")],"室外墙根散水层序示例，坡向远离墙根；独立柔性接缝，不应把散水与墙体整体粘死。",["从完成面量坡度与高差；墙根接缝留实际边界。","垫层、基层、完成面材质独立；排水出口与场地标高联动。"],[],"冻胀、重载、不同土质及防水设计按项目确定，不套用统一厚度。")
stack("basement-membrane-wall","地下室外墙外防水：结构与保护层","地下防水","10J301","22、31–37、43–46",[1,0,0],[("wall","防水混凝土或设计墙体","结构外表面"),("substrate-treatment","基层处理材料","界面和基层修整"),("membrane","适配防水卷材或涂膜系统","迎水面防水体系"),("protection","保护板或保护层","覆盖防水体系"),("backfill","经设计回填土","外围回填空间")],"具备外侧施工条件的地下室墙体，迎水面取+x；材料系统由防水等级、水压与工程条件决定。",["墙底翻接与底板连续，接缝、后浇带与穿墙管建独立对象。","墙体、膜、保护与土体不得几何重叠；不因层数自动认定防水等级。"],["cn-basement-waterproof"],"无外侧施工空间时应切换适用的施工方法。")
stack("floor-cement","水泥类整体楼地面：结构与普通找平层","楼地面","23J909","74、79、81",[0,0,1],[("slab","钢筋混凝土","结构楼板"),("bonding","适配界面层","基层界面处理"),("levelling","水泥基砂浆","找平层"),("wearing","水泥基整体面层","完成面及耐磨层")],"一般室内水泥类整体楼面参考；按材料配套确定基层粘结与收缩缝。",["结构顶至完成面为层厚和；标高参考楼梯与相邻房间完成面。","不同材料面层、保护层与找平分开，收缩缝不以重叠伪造。"],[],"潮湿、防静电、不发火、重载或隔声要求需选相应独立构造。")
stack("floor-wet-tile","湿区板块楼面：坡层、防水及饰面","楼地面","23J909","78、115",[0,0,1],[("slab","钢筋混凝土","承重基层"),("slope-screed","水泥基找坡料","形成排水坡"),("membrane","选用防水系统","连续防水层及墙地翻起"),("bonding","适配保护或粘结层","保护防水并承接饰面"),("tile","防滑板块饰面","室内完成面")],"卫生间湿区楼地面，地漏连接与门口高差联动；实际系统决定是否另用保护层。",["检查坡向地漏、墙地翻起、门槛、管根封护；参照明确规则卡。","饰面与下部结构实际标高分别记录，地漏孔洞独立而非贴图。"],["cn-wet-room-waterproof","cn-residential-wet-room"],"不假定所有湿区的防水等级、砖厚或地漏规格相同。")
stack("floor-floating-acoustic","隔声浮筑楼面：弹性层与侧向隔离","楼地面","23J909","151、157",[0,0,1],[("slab","钢筋混凝土","承重基层"),("resilient-layer","选定隔声垫","弹性隔振与声学间隔"),("floating-screed","配套浮筑层","分布荷载且与结构隔离"),("finish","按工程选面层","建筑完成面")],"适用于经声学设计的浮筑楼面参考；周边设弹性隔离，避免浮筑层刚性短接墙体。",["周边隔离应连贯；不把隔音垫与结构同层合并。","完成面高度累加，保留门口衔接、设备荷载条件。"],[],"隔声性能必须由体系试验或计算支撑；不臆测单一垫材达到指标。")
stack("skirting-tile","面砖踢脚：墙地收边做法","踢脚","23J909","205：踢脚说明；面砖踢脚",[1,0,0],[("wall","砌体或混凝土","墙体基层"),("levelling","抹灰找平材料","墙基层找平"),("adhesive","配套粘结材料","踢脚板粘结层"),("skirting","板块踢脚","完成面收边")],"内墙与地面交界的板块踢脚，标高取地面完成面，不取结构板顶。",["踢脚下边与楼面缝独立记录；湿区防水不能被踢脚替代。","墙面饰层、踢脚突出和压缝各自参数化。"],["cn-wet-room-waterproof"],"木踢脚、金属或弹性踢脚需换相应构造。")
stack("roof-warm","正置保温平屋面：分层排水和防水","屋面","23J909","目录：屋面—平屋面",[0,0,1],[("deck","钢筋混凝土","承重结构顶面"),("slope","经设计找坡材料","形成排水基准"),("thermal","保温材料","保温连续层"),("substrate","配套基层","防水铺设支持"),("waterproof","经等级选定的防水体系","连续防水，按实际道数分解"),("protection","与防水系统兼容的保护层","机械及气候保护")],"正置式保温平屋面，示意层序；隔汽层、保温与找坡具体位置由湿热和体系设计确定。",["坡度依规范规则卡；不同防水道数真实记录，不用保护层凑数。","泛水、管井、雨水口、变形缝边界单独建模。"],["cn-roof-drainage","cn-roof-waterproof"],"不把正置屋面层序直接用于倒置、种植或金属屋面。")
stack("roof-inverted","倒置式平屋面：防水层与上部保温","屋面","23J909","目录：平屋面（倒置式）",[0,0,1],[("deck","钢筋混凝土","承重结构"),("slope-substrate","找坡及防水基层","坡向出口"),("waterproof","适用防水体系","防水层位于保温下"),("thermal","适用于倒置体系的保温层","上置保温"),("separation-drainage","分隔或排水构造","保护保温及组织排水"),("ballast-finish","配套压重保护或面层","上层完成面")],"倒置式屋面体系，明确防水层与保温前后关系及排水路径。",["界面和系统保护按设计；浸水、荷载、抗风和排水不可由几何推断。","区分结构坡、膜排水面与表面完成面；按项目需要核算。"],["cn-roof-drainage","cn-roof-waterproof"],"不把所有保温材料直接用于倒置式屋面。")
stack("external-render","外墙抹灰涂料饰面：基层与防水系统","外墙饰面","23J909","目录：外墙抹灰/涂料",[1,0,0],[("wall","混凝土或砌体","结构或围护基层"),("base-treatment","配套界面材料","基层界面修整"),("levelling","适用外墙抹灰层","找平基层"),("waterproof","按防水等级选材","外墙防水措施"),("finish","配套外墙涂料系统","外部完成面")],"无独立幕墙的抹灰涂料方案参考；保温体系、防火隔离、基层含水率按工程确定。",["窗台、压顶、穿墙件、变形缝需要连续排水和密封节点。","把外饰面和防水层的功能区分；具体系统材料顺序可调整。"],["cn-window-water-management"],"外保温系统、重质石材挂装和幕墙需各自的体系。")
stack("interior-tile-wall","内墙面砖：基层找平、粘结与完成面","室内墙饰面","23J909","目录：内墙面砖",[1,0,0],[("wall","砌体或混凝土","主体基层"),("levelling","适配砂浆","找平"),("membrane","按湿区条件选用","湿区防水层（干区可不设）"),("bonding","适配粘结材料","面砖结合层"),("tile","陶瓷面砖","墙完成面")],"非承重内墙饰面，湿区按相应防水条件设膜；将干区、湿区分别作为参数变体。",["实际门洞、阴阳角和墙地缝需收口，防水翻起按规则卡定位。","墙体厚度与饰层总厚度分别标注；不把饰面计入承重墙断面。"],["cn-wet-room-waterproof"],"重型石材或玻璃饰板的机械连接另选。")
stack("suspended-ceiling-board","轻钢龙骨板材吊顶：悬挂及完成面","顶棚","23J909","目录：整体板材吊顶",[0,0,-1],[("overhead","承重结构","原始结构底"),("hanger","经设计吊杆系统","独立悬挂件"),("carrier","配套龙骨","吊顶骨架"),("board","按要求选板材","面层板"),("finish","配套饰面","吊顶完成面")],"从结构底向下组织，吊杆与主次龙骨是框架成员而非连续实心层；预留设备检修与净高。",["不将吊顶吊挂到设备管线上，支承和膨胀/锚固节点另表达。","实际骨架空腔保留，不用整块假实体堵住管线。"],[],"耐火、潮湿、抗震、重型设施和特殊吊顶需要专门系统。")
stack("steel-coating","钢材防腐涂层：基材与保护体系","涂料","23J909","目录：钢材防腐涂料",[1,0,0],[("steel","钢材","基体及真实外表面"),("primer","体系配套底漆","基材附着与防护"),("intermediate","体系配套中间层","按腐蚀环境确定"),("topcoat","体系配套面漆","暴露面保护及外观")],"钢材防腐涂装参考，基材处理等级、各涂层材料、干膜厚度、配套相容性由设计和产品控制。",["涂料层通常是表面属性/薄层，不扩大结构承载截面。","防腐、防火涂料的性能、厚度及相容性分别核。"],[],"未读取具体涂装等级、不赋予耐火极限或设计耐久年限。")
# Hanger connections are separated rather than adjacent massive layers. Optional layers have no assumed thickness.
for card in out:
 if card["card_id"]=="cn-practice-suspended-ceiling-board":
  for rel in card["relations"]:
   if rel["from_role"] in ("overhead","hanger","carrier"):
    rel["kind"]="attachment";rel["normal"]=None;rel["connection_type"]="经设计锚固或装配连接；按真实悬挂位置"
raw=b"".join((json.dumps(c,ensure_ascii=False,sort_keys=True,separators=(",",":"))+"\n").encode() for c in out)
(ROOT/"cards-02.jsonl").write_bytes(raw)
(ROOT/"practice-stacks.json").write_text(json.dumps(dict(schema="tomoai.cn-original-practice-stacks/1",items=stacks),ensure_ascii=False,indent=2)+"\n")
print(len(out),sum(len(c["components"]) for c in out),sum(len(c["relations"]) for c in out),hashlib.sha256(raw).hexdigest())
