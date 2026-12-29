# 中国建筑规范与标准做法：首批参考资料集

本目录面向 TOMOAI 的构造检索、参数族参考与 CAD→BIM 的语义归纳。2026-12-30 核对住建部公告、官方公开文本及国家建筑标准设计研究院电子书库。包含：

- **sources.json**：12 个全国强制性工程建设规范的版本和官方公告，8 个现行图集目录入口。公告实施、废止的条款与整本废止不能混用。较早图集有现行目录状态，也仍需对照新规范；地方标准另建适用范围。
- **cards-01.jsonl / normative-rules.json**：13 张已读正文定位的规则卡，91 项条件化数值或定性规则；覆盖楼梯、栏杆、门窗、住宅、屋面及湿区防水、地下室与防火封堵。规则字段明确 comparator、unit、适用条件及测量基准。例如住宅阳台与一般民用防护栏杆不采用同一高度，梯井触发防护的阈值不等于梯井必须小于该数值。
- **cards-02.jsonl / practice-stacks.json**：12 张原创标准做法参考卡，57 个分层/构件角色、45 条界面关系；覆盖工程做法图集的室外、地下防水、楼地面、踢脚、屋面、外墙饰面、内墙饰面、顶棚、涂料九类。工程做法图集可直接查阅公开目录和试读入口，未读取的具体详图号、固定厚度、材料性能不捏造。层序为可编辑建模组织，实际体系须根据来源细部、工程条件及相关规范选择。干湿区、正置/倒置屋面、浮筑楼面、面砖与涂料饰面互为独立变体。
- **practice-index.json**：标准图集的选用索引、构造语义与五专题原创参数族关联。
- **example-crosswalk.json**：关键已建样件与中国规则的条件化对照，不改变原通用参数族，不将界线当作软件硬限制。

## 来源和数值口径

[民用建筑通用规范](https://www.mohurd.gov.cn/gongkai/zc/wjk/art/2024/art_17339_767703.html)、[住宅项目规范](https://www.mohurd.gov.cn/gongkai/zc/wjk/art/2025/art_66adac27fa2144bb86f98fe4c297efd6.html)、[防水通用规范](https://www.mohurd.gov.cn/gongkai/zc/wjk/art/2022/art_17339_768499.html) 原文已按 PDF 印刷页逐条核对；[防火通用规范](https://www.mohurd.gov.cn/gongkai/zc/wjk/art/2024/art_17339_770016.html) 的幕墙与穿孔规则另对照[江苏消防公开附档](https://js.119.gov.cn/202509/fe45189e7ac74137983ba8a111eea40c_c_0738bb1eadf249658e47.html)正文。不读取未确认的附录或将条文说明当作条文。官方网页正文可读；本次直接获取部分 PDF 字节返回 503，卡的 PDF 字节摘要和 PDF 索引保持 null，印刷页和官方原始链接仍可定位。资料集是本地审阅候选，不制造正式入库或结构/消防验收声明。

[23J909 工程做法（现行）](https://ebook.chinabuilding.com.cn/zbooklib/book/detail/show?SiteID=1&bookID=155371)及[官方试读目录](https://ebook.chinabuilding.com.cn/zbooklib/bookpdf/probation?SiteID=1&bookID=155371)为标准做法分类入口。资料集使用公开读取的事实、独立原创总结和参数组织；没有把未读详图标注尺寸凭空填成标准尺寸。

卡 schema 的 Quantity 只有原始单位、点值/范围与来源类别，没有上下限比较符。为不误用「典型范围」，仅将原文实际出现的长度阈值以 observed_source_example 单点记录，真正比较符、单位（百分数、比值、数量与长度不可混用）与条件保存于 normative-rules.json；上下限同值不表示禁止用户改变参数。标准做法层深留为工程输入，不把未知项目厚度自动设成固定默认。资料集不新增运行时门槛，仅提供可查询、可追溯参考。

例如住宅阳台栏杆与公共临空栏杆应分项目条件取得规则，公共楼梯净宽依据扶手中心或墙面/凸出物，完成面与结构顶面不互相替代。原通用坡度、栏杆和窗台的例件可能不是对应中国项目的合规选型；example-crosswalk 明示需校核之处，不篡改示例。BIM 对接时应将每条规则的适用前提一起取出后再比较。

## 复核

```sh
python build_cards.py
python build_practice.py
python verify.py
tomoai construction-knowledge-review-local --sha256 "$(sha256sum cards-01.jsonl | cut -d' ' -f1)" < cards-01.jsonl
tomoai construction-knowledge-review-local --sha256 "$(sha256sum cards-02.jsonl | cut -d' ' -f1)" < cards-02.jsonl
```

可直接显式选入本地目录，不改变旧卷冻结样本统计。来源索引、规则和做法各自标记为资料，尚未接入自动合规计算或正式知识索引。

### 显式中文检索桥

为使通用参数族与中国规范/标准做法能一起查询，`search-alias-vocabulary.json` 声明了可见源标签间的一跳**检索提示**。不修改原卡标签或引擎，不把相似词视为工程语义等价。用宿主实际选中的本地目录生成对应 pin：

```sh
python prepare_alias_hints.py --tomoai /path/to/tomoai --manifest /path/to/selected.json --out /path/to/hints.json
tomoai construction-knowledge-catalog-alias-search-local --host-manifest /path/to/selected.json --host-manifest-sha256 "$(sha256sum /path/to/selected.json | cut -d ' ' -f1)" --alias-hints /path/to/hints.json --alias-hints-sha256 "$(sha256sum /path/to/hints.json | cut -d ' ' -f1)" --limit 32 --tag 窗幕墙
```

使用实际八卷（本轮已发布候选加规范资料集）46卡做查询，精确词「窗幕墙」1条，显式匹配「窗、幕墙、窗洞、窗台、window-sill」后命中8张相关卡，包括4张通用窗/幕墙、规范窗洞及防火卡、真实6%窗台做法。屋面7→8、基础4→6、湿区2→4。只列实际命中，不声称图纸识别或 CAD→BIM 精度变化。
