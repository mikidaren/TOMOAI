# 真实公开场地数据预研：马赛公寓周边

**已取得实际 OSM 数据和独立投影分析；没有生成或验证真实 CAD 白模。** 本次不使用用户私人地址，不调用模型、不访问账户、不修改 TOMO3D。原有合成试点和验收条件不变。

## 1. 场地、范围和来源

选择法国马赛 Unité d'Habitation（Cité Radieuse，地址 280 boulevard Michelet）周边的小范围公开建筑。该建筑及公园有 [法国文化部历史遗产记录](https://www.culture.gouv.fr/es/content/download/340701/pdf_file/BO%20n%C2%B0%20343%20%28d%C3%A9cembre%202023%29.pdf?inLanguage=esl-ES&version=6#page=99) 和 [公开建筑坐标](https://commons.wikimedia.org/wiki/Category:Cité_radieuse,_Marseille)。研究范围为经纬度bbox，而非产权红线；不对实际居民或私人空间作推断。

| 项目 | 实测 |
|---|---|
| WGS84 bbox | minLon 5.3945、minLat 43.2600、maxLon 5.3980、maxLat 43.2626 |
| 投影范围尺度 | 约 284×289m（UTM 东北坐标轴，受旋转/投影影响） |
| 官方响应 | [OSM API 0.6 原始 map](https://api.openstreetmap.org/api/0.6/map?bbox=5.3945,43.2600,5.3980,43.2626) |
| 请求情况 | 一次有界 HTTPS GET、HTTP 200；无账户、无登录、未请求整个城市 |
| 获取时间 | 2026-12-21T20:19:02Z（实际响应 Date，UTC） |
| 原始响应 | 553,246 B，SHA-256 `283afdb8d281c5010fb3573187349de9ce24d370f056ace9756a5e0ecf7fc847` |
| XML 元素数 | node 1,185；way 173；relation 57 |

按 [OSM API 文档](https://wiki.openstreetmap.org/wiki/API_v0.6) 与 [OSMF API 使用政策](https://operations.osmfoundation.org/policies/api/) 只做一个小型、非流水线查询。不是长期使用编辑 API 的产品取数方案；大范围或高频任务使用符合政策的区域数据源。复现时注意 OSM 是可编辑数据库，重复同一请求不保证相同字节；本次分析固定为上表实际响应。可用如下单次命令重新取当前快照：

```sh
curl --max-time 25 --max-filesize 2097152 -fsS \
  -A 'TOMOAI public architecture pilot (one small research extract)' \
  'https://api.openstreetmap.org/api/0.6/map?bbox=5.3945,43.2600,5.3980,43.2626' \
  -o marseille-current.osm
sha256sum marseille-current.osm
```

本次将原始响应留在本机研究档案，**不把无关原始个人贡献者字段（user、uid、changeset）发布入库**。另提供实际原始响应派生的 [建筑子集 XML](../benchmarks/wish/real-site-marseille/buildings-subset.osm) 与 [来源及哈希回执](../benchmarks/wish/real-site-marseille/manifest.json)。该子集未经几何修复，保留全部返回的建筑 way/part 和建筑 relation、已有关系成员 way、所需节点的真实身份/版本/时间戳/经纬度，以及白模相关 tags；未返回的成员引用仍原样缺失。不保留无关交通线、联系方式及贡献者身份。此为可复现数据子集，**不是完整原始 API 字节，也不代表建筑资料齐全**。

- 子集 50,722 B，SHA-256 `de92a3d663553a61c3eca8e5a2473f4b1fffc76ad674e3fe8a1c3d912c4131ba`；273 node、32 way（其中一个为无建筑标签的 relation outer）、1 relation。
- 来源及派生数据：**© OpenStreetMap contributors**，许可 ODbL-1.0；详见 [版权页](https://www.openstreetmap.org/copyright) 和 [许可证](https://opendatacommons.org/licenses/odbl/1-0/)。该子集独立按 ODbL 保留，不能改用 TOMOAI 源码许可；后续公开可编辑模型是否构成衍生数据库，须按 [OSMF 署名指南](https://osmfoundation.org/wiki/Licence/Attribution_Guidelines) 和 [Produced Work 指南](https://osmfoundation.org/wiki/Licence/Community_Guidelines/Produced_Work_-_Guideline) 判断。

## 2. 实际覆盖与缺失统计

从确切 XML 逐 element 读取，统计分母为**此次返回带 building 或 building:part 标签的记录**，不是物理建筑或去重后的建筑数量。关系可能引用未返回的成员，跨界 way 仍可能返回完整 node 序列；因此返回记录数不等于完整 AOI 建筑数。

| 指标 | 返回记录 |
|---|---:|
| 带建筑标签 way | 31 |
| 带建筑标签 relation | 1 |
| 带建筑标签 node | 0 |
| 带 building:part | 0 |
| 有 height | 1 / 32（3.125%） |
| 有 building:levels | 2 / 32（6.25%） |
| 同时有 height 和 levels | 0 |
| 二者皆缺失 | 29 / 32（90.625%） |
| 有 min_height / building:min_level | 0 / 0 |
| 有 roof:height / roof:levels | 0 / 1 |
| 建筑标签 way 的节点引用完整且首尾 node ID 一致 | 31 / 31 |
| 完整轮廓节点在定义 AOI 内的建筑 way | 19 / 31 |
| 至少一个节点超出 AOI 的建筑 way（保留完整几何） | 12 / 31 |
| 已返回建筑 relation | 1；未返回一条 inner 成员，**不完整** |

31 个 way 的建筑类型：yes 22、detached 3、service 2、bridge 1、retail 1、apartments 1、roof 1。并非全部适合落地实体白模，尤其 bridge/roof 的使用语义不同。一个 relation（retail）与 31 个 way 合计为 32 条带建筑标签记录。19 条 AOI 内完整 way 中，只有马赛公寓有高度，其他 18 条既无高度也无楼层数；两条有楼层数的 way 都跨越 AOI。无 part 标注是本次返回事实，不表示真实建筑没有部件。

缺值与具体定位：
- relation [18259739](https://www.openstreetmap.org/relation/18259739) v4，Intermarché Hyper，type=multipolygon，outer way154572335 有返回，inner way1331659732 缺失，无法证明庭院/洞口轮廓；不能静默填实。
- way [154572507](https://www.openstreetmap.org/way/154572507) v6：building=retail，building:levels=1、roof:levels=0，无 height，至少一个节点超出 AOI。
- way [154573477](https://www.openstreetmap.org/way/154573477) v5：building=apartments，building:levels=5，无 height，跨 AOI。
- 所有未返回高度的记录保持 unknown；两条有层数记录只有在用户批准实际估算规则后才能生成 estimated_from_levels 候选。本次没有批准估算层高，不推算邻楼。
- 源记录没有 providing absolute ground height；也不能将 min_height 缺失理解为所有建筑均落地。没有下载 DEM 或测绘数据。

## 3. 马赛公寓主轮廓的实际证据

[way 5051212](https://www.openstreetmap.org/way/5051212) v26，记录最后编辑时间 2025-12-04T15:25:30Z，实际回传 `building=yes`、`height=56`、`layer=1`。无 `building:levels`、`min_height`、`roof:height` 或部件记录。来源 height 的 56 是 OSM mapped tag，不是自行测量或引用建筑文献的尺寸；layer 表示相对叠置关系，并不提供米制底高。建筑首尾 node ID 相同，共 36 引用、35 个不同节点。因此它不是四边矩形，尤其不能替换成矩形包围盒。

本机已使用系统 **PROJ 9.6.0** 库真实转换所有该 way 节点（EPSG:4326 → EPSG:32631，UTM31N；通过 `proj_normalize_for_visualization` 明确采用 lon,lat 顺序）。使用公开参考中心 5.396261°E、43.261319°N 作局部原点，投影坐标原点 E=694489.0661994286m，N=4792622.575011469m。源地理坐标原样保留；转换只是研究分析，未承诺生产端 CRS 函数。

| 量 | 实际投影分析 |
|---|---:|
| 局部轮廓 bbox | x[-12.583706456,14.726825895]m；y[-70.742703435,71.439073197]m |
| 35 段投影直线环面积 | 3,328.309395609897 m² |
| 投影环非相邻线段接触 | 0（对实际 binary64 坐标以 Fraction 精确方向/线段相交判别；非 CAD 校验） |
| 源节点逆变换最大经纬误差 | 1.4210854715202004e-14 度（仅数值往返，不是地理误差、投影尺度误差或测绘准确度） |
| 假定整环完整平顶、底相对高0、顶相对高56的数学体积 | 186,385.32615415426 m³；**此项是假设性包络，不是该建筑真实体积，也不是获准生成模型** |

可复现投影算法：使用 [PROJ API](https://proj.org/en/stable/development/reference/functions.html) 的 `proj_create_crs_to_crs(NULL,"EPSG:4326","EPSG:32631",NULL)`，`proj_normalize_for_visualization` 后每个 node 以 (lon,lat,0,0) 调用 `proj_trans(PJ_FWD)`；沿真实引用顺序计算多边形鞋带面积并做简单环独立验证，逆变换测试用 `PJ_INV`。本次实测通过系统共享库接口；没有增加 TOMOAI 依赖。真实物理误差仍需另验 OSM 源、CRS 面积变形、局部坐标精度和宿主允许容差。原图没有地面或柱下架空高度证据，不能用 layer=1 猜测高度或声称已建成马赛公寓造型。参考数值仅用于检验将来已获准体量，不可直接作为执行许可。

## 4. 与现有纯 Rust 路线的差距

`rust/src/site_evidence.rs` 当前只支持调用方已经提供的局部**整数毫米**轴向矩形（四边闭合）和严格内部矩形洞口，以及矩形部件覆盖去重；可返回证据不足、不支持与冲突，未形成通用 OSM 解析或真实 CAD 写入能力。主轮廓的 35 段就足以构成真实反例；不得以包围盒替代，也不应人为修剪到四边或把投影坐标直接量化成毫米再宣称无误差。

后续应复用实际 TOMO3D 既有几何接口，而非在 TOMOAI 实现另一套 B-Rep：

1. TOMOAI 只持有节点/关系角色、数据来源、已批准的误差政策和原始局部坐标，闭环保持 OSM node ID 连接；缺成员拒绝，禁止近邻闭环。验证流程可交给已有宿主通用几何检查；不拟合源多边形。
2. 经宿主支持能力和坐标证书确认后，由宿主构造 `PlanarProfile{frame,outer,holes}`，原始边转为连续 `ProfileSegment::Line{start,end}`。本次只读核验 TOMO3D checkout `f65c634d` 的 `crates/tomo-nurbs/src/brep/v2/sweep_extrude.rs`（`create_extrude_profile`，已有闭合线环/内洞检查；允许特定绝对模型公差）与 `extrude_options.rs`（`extrude_direction` / `ExtrudeProfileOptions`，严格源点、坐标和平移证明）。并非所有地理多边形或双精度端点都会通过现有证书；需真实宿主能力测试，不放宽证明来通过。原始地理数据不进入网格拟合。
3. 对主轮廓若用户明确批准完整平顶包络、底高假定和适用坐标误差，以已记录相对顶高与批准底高差作为沿 +Z 的挤出长度。保留“mapped height、assumed base、flat envelope”三项来源状态；地面海拔仍未知。没有批准则不生成实体。部件关系未证明或缺少内洞时，拒绝多边形填实。
4. 真实宿主还需提供多体预算、来源与持久实体绑定、可编辑 B-Rep、预览加确认、一次原子提交历史以及独立只读实体验证。验收必须直接读取主轮廓 35 个直线母边、顶底/侧壁、闭合性、相对局部定位、面积及体积，并检查未改对象。将来可用现有 STEP/section 或其他独立读取器作补充；不能只看预览或提交回执。若宿主支持范围不足，显式 unsupported。

## 5. 当前可交付与不可宣称

- **已完成：** 一次真实公开 AOI 原始下载及内容 SHA、可重放子集、来源归属与实际统计、主建筑环的投影坐标/面积分析、缺值和缺成员清单。相对完整率和高度缺值均来自实测记录。
- **未完成：** 生产级下载/CRS 组件、真实部件关联、可信绝对地面高度、实际马赛公寓白模、CAD 可编辑/保存/重开/Undo/Redo。原始源数据许可与空间误差、用户对真实边界和估算策略的授权均是将来建模的必要条件。此文件及数据子集不替代这些验收。

## 6. 实测格点量化证据（2026-12-21）

[projected-main-ring.json](../benchmarks/wish/real-site-marseille/projected-main-ring.json)（47,541 B；SHA-256 `f7c0e5092b82d43b951e067185e39d2c4c0edc303a6ca74258c8f020b2045d07`）是对第 3 节同一真实 OSM way 的分析派生数据。**© OpenStreetMap contributors，ODbL-1.0**。未下载第二套地理数据、未改原 OSM 文件、未执行 CAD。保留 35 个原始顶点顺序和闭环源 node ID，逐点包含原始经纬度文本、节点 ID/版本/时间、真实投影 E/N、相对于原点的局部米坐标、候选整数格 index、量化坐标与误差。闭环末端仅重复原始起始 node ID，不是第 36 个不同顶点。

### 两个固定格尺度的独立诊断

将 PROJ 返回的 binary64 坐标和局部原点分别作精确二进制有理数，用两者之差、格距的有理数倒数求 index。每分量取最近整数，正负数同规则，刚好中点取偶数（ties-to-even）。格距固定，不根据碰撞或转向动态修点；不合并、删除、拟合、重排、补齐或简化任何点。由独立 Fraction 算术计算源及量化闭环有向面积、相邻边退化/重叠、所有非相邻边的交点、每顶点的局部叉积符号；误差用精确格值和真实投影 binary64 值比较，并分别报告分量和欧氏距离上限。这里的格点误差只针对已取得的投影坐标，不包括 OSM 数据精度和投影变形。

| 项目 | 125 mm 格点 | 1/1024 m 格点（≈0.9765625 mm） |
|---|---:|---:|
| 米坐标形式 | index/8，二进制精确 | index/1024，二进制精确 |
| 理论最大分量误差 | 62.5 mm | 0.48828125 mm |
| 理论最大欧氏误差 | 88.3883476483 mm | 0.6905339660 mm |
| 实际最大分量误差 | 60.926803388 mm | 0.479552429 mm |
| 实际最大欧氏误差 | 82.148719159 mm | 0.617828743 mm |
| 不同顶点数、环方向 | 35，保持 | 35，保持 |
| 塌边 / 非相邻边接触 / 相邻边重叠 | 0 / 0 / 0 | 0 / 0 / 0 |
| 局部转向符号改变 | **2** | **0** |
| 量化面积（m²） | 3325.7734375 | 3328.3274478912354 |
| 与原投影面积差（m²） | −2.535958109897 | +0.018052281338 |
| 面积相对差 | −0.07619358% | +0.000542386% |
| 可接受状态 | **拒绝：转向改变** | 只通过形状诊断，候选未验 CAD |

125 mm 格点虽然无自交、无顶点塌缩，却改变第 9、26 个顶点（从 0 开始）的局部转向：node12033663091 的局部叉积由 +0.04053399 m² 变成 −0.171875 m²；node12033663061 由 −0.28833154 m² 变成 +0.0625 m²。因此严格形状保持策略 fail-closed，不允许进入拉伸流程，不能通过「交点没有增多」掩盖转角变化。JSON 主对象保留这一真实负例，以及各点完整误差。不能把这套格点作为实际候选。

1/1024 m 是单独的候选格尺度诊断，基于**同一原始局部投影点**重新舍入；无任何修补，不是在粗格点上再取细格。所有转向符号保持，35 点保持，最大位置偏差低于 0.001 m；网格面积精确为 1745002141/524288 m²。JSON 的 `alternative_1_1024m` 另列全部整数格 index，`shape_policy_passed=true` 只报告上述几何证据判据满足，不表示格点与原投影恒等、测绘级准确或内核支持。`extrusion_admitted=false`、`actual_cad_verified=false`；候选只有在用户认可这一明确量化政策以及地坪/平顶的概念假设后，才能提交给宿主进行实际精确验证。仍不能从源 height=56 或 layer=1 推断架空底高和真实材料占据。不同地理对象需各自独立校验，不可套用本环通过结果。

### 现有 upstream ExtrudeProfile 的真实限制（只读核验）

固定 TOMO3D 源码 `f65c634d21011be3f78f1757c93fd5942c707b63`：`crates/tomo-nurbs/src/brep/v2/sweep_extrude.rs` 的 `prepare` 检查真实线段闭环、自交、重叠、面积阈值、正/负绕向与洞口；无矩形或全凸限制，`build` 为每段创建 base/top 及真实 rail、side face，连接反向共边以形成闭壳，所以是通用简单平面多段环的候选路线，而非凹多边形强制拆成盒子。检查是基于实际模型容差的，不是所有输入都应成功；`ProfileSegment::check` 和 `build` 均有非退化边与量级×128×f64::EPSILON 小于 tolerance 的边界；侧面构造需要通过归一化平面和有效 UV chart。保留局部原点、小坐标和可追溯投影放置，不将 4.79e6 m 原始北坐标直接烘焙进局部体。

`extrude_options.rs` 中的 `extrude_direction` 对已有 line ring 要求至少三条线、端点精确闭合、有限坐标、严格 signed-cardinal profile frame、所有环合计预算 ≤256，并证明方向长度、端点位置、帽面位置的乘/加及最终实体全量验证。35 条原始边在数量范围之内；细格坐标 dyadic 有助于避免跨表征平移丢位，但侧壁长度与归一化不一定在二进制表示上精确，不能因此宣称真实 kernel 已通过。实际层将把细格的一一对应线段放入通用 `PlanarProfile`，经宿主正式能力/几何校验以及明确概念地坪授权，独立读回拓扑和材料；若失败明确保留 typed refusal，不修点、不改比例、不改公差、不回退网格或矩形。125 mm 负例必须继续拒绝，即使某个几何库能构造一个不同的粗格轮廓。

本节只写入坐标及数值证据，不包括 CAD 测量、建模成功率、真实高度或真实建筑实体占据的任何结论。
