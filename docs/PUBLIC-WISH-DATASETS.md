# 公开愿望式建模的可复现输入候选（3个）

核查日期：2026-12-21 UTC。以下原始资料分别是发布者公开的**人造图纸测试样本**、真实项目的**隐私删减 BIM**、实际城市的**测绘数据子集**。三项小量下载均已真实取得字节，未批量抓取、未使用用户图纸、不把下载成功当作 TOMOAI/TOMO3D 建模成功。文件仅暂存独立验收区，不随本次文档发布；后续入库另核源与归属，记录文件版本/摘要、引用和所有转换。

| 优先级 | 输入 | 真实性质 | 许可/公开使用 | 实际取得 |
|---|---|---|---|---|
| 1 | FreeDXFViewer apartment floor plan | 发布者制作的测试图，不是真实住宅工程 | CC0 1.0 | DXF 8,621 B |
| 2 | BIM4EEB 芬兰示范建筑 | 项目实际 BIM，已删减住宅内部信息 | CC BY 4.0 | IFC 1,962,091 B |
| 3 | NYC OTI 建筑轮廓（三个公开要素） | 政府公开测绘/地理数据，非施工图 | NYC Open Data Law §23-502(d)，保留源/版本/改动 | GeoJSON 2,078 B |

## 1. DXF → 三维：Apartment floor plan（立即用作识图基线）

- 原始发布页：[FreeDXFViewer 样本](https://freedxfviewer.com/sample-dxf-files/)。发布者说明这是 10 × 7 m 的示例，DXF 2000，具墙、门、窗、块、填充、尺寸及标注。该页明确对全部样本采用 [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/)；可用于软件测试、修改、分发及商业产品。仍保留作者来源以便复现。
- 原始直链：[sample-plan.dxf](https://freedxfviewer.com/samples/sample-plan.dxf)。真实 GET 成功：8,621 bytes，SHA-256 `f7fc066e7941d71fe3b1a6a74d5d113e3e7fc1efab911e29511de1777ceaac60`。头部实际 `$ACADVER=AC1015`，`$INSUNITS=4`（mm）。原始文本可按 UTF-8 读取，不能假定只含 ASCII。
- 对真实 ENTITIES group-code 的轻量只读盘点：35 个实体，9 LWPOLYLINE、7 LINE、4 DIMENSION、3 CIRCLE、3 MTEXT、2 ARC、2 HATCH、2 INSERT、2 TEXT、1 ELLIPSE。WALLS 7、DOORS 5、WINDOWS 4、FURNITURE 5、AXES 6、DIMENSIONS 4、TEXT 3、HATCH 1（原始层归属）。这只是实体盘点，不是几何语义识别通过。

**愿望测试**：“按这张图生成可编辑的墙、实际门窗开口和楼板，保留原线图。” 先核单位、墙中心/边界、尺寸和图层、门窗的原始开口/符号关联，保留 INSERT、注释、填充及未支持实体的原始记录与拒绝原因；不能把门扇摆动弧、轴线、家具当墙。缺高度、窗台/过梁标高、剖面及同层身份时要求明确数据或标记概念假设。没有原始 3D 真值，不得承诺精确重建。可由另一位独立审图员离线标注平面真值和不确定字段，真实试点与人工标注隔离，比较投影叠合、墙及开口识别 precision/recall、未用源实体归属和实际可撤销编辑；只有补足的高度/截面才允许闭合 B-Rep 正例。当前严格 DXF 入口不承诺 INSERT/HATCH/DIMENSION 全部读写，对这张原文件需实际运行后报告产品成功或 typed refusal，不可先删掉复杂组码再冒称原图导入。

## 2. BIM 真实设计优化：BIM4EEB 芬兰示范建筑（推荐真实研究对照）

- 发布者：BIM4EEB Project，“BIM4EEB Demonstration building BIM Model”，2022，v1，[数据 DOI](https://doi.org/10.5281/zenodo.6685810)、[Zenodo 数据页](https://zenodo.org/records/6685810)。项目描述明确只公开外部围护墙、结构和公共区域，住宅内部布局不公开；不得重建/推断其隐藏部分。
- 官方 [记录 JSON API](https://zenodo.org/api/records/6685810) 的真实响应 200，`metadata.license.id=cc-by-4.0`；[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) 允许复制/修改/再分发，包括商业使用，保留 BIM4EEB Project、题名、2022、v1、DOI、许可链接和改动说明。不要宣称获项目背书。
- 原始 [FIN IFC 文件](https://zenodo.org/records/6685810/files/BIM4EEB_DEMONSTRATION_BLDG_FIN.ifc?download=1) 实际 HEAD 200，GET 完成 1,962,091 bytes，官方 MD5 与实测一致 `10057fcf4fbbb92c34a46ceecbaa3574`；SHA-256 `dc58869b12b33b322dbd14a22559aa6b54614baa516288a4c10e60f50bfbc6ab`。原文件头实际 `FILE_SCHEMA(('IFC2X3'))`，不是 IFC4。
- 轻量文本行库存（**非 IFC 解析/EXPRESS/几何认证**）：1 project/site/building，6 IfcBuildingStorey，242 IfcWallStandardCase，6 IfcColumn，335 IfcWindow、335 IfcOpeningElement、335 IfcRelVoidsElement、335 IfcRelFillsElement，603 IfcExtrudedAreaSolid、37 IfcFacetedBrep，未见 IfcSpace/IfcSlab/IfcDoor 行。不能把行数当独立引用验证或推断完整构造。

**愿望测试**：“只调整一个有明确 GUID/宿主关系的外窗宽度，保留其真实所属墙、其他窗/构件及层级；报告变化前后可证面积。” 原文件用独立 IFC 解析器核实关系链、单位及 placements（先确定目标是否可编辑），目标 GUID/宿主 GUID/源墙及洞口独立量测；选择一个确有显式依赖且已证明形体的正例，变更一项目标参数，校验孔洞、源/结果定位、保护对象和单次历史，另做无唯一宿主、相邻冲突、手动覆盖/取消的拒绝测试。窗墙比只统计已明确定义且完整观测的多边界集合；不宣称真实节能、日照或结构合规，相关模拟/资料缺失则明确未知。

当前 TOMO3D H1 的严格 IFC4 入读域不等于任意 IFC2X3。该源是实际格式与能力覆盖测试，**直接产品导入尚未运行**，也不预先计作正例通过。可用独立解析器从授权源生成明示派生的矢量平/立/剖或单墙 IFC4 bounded fixture 作为 CAD→三维和局部改模的真值；记录源 GUID、单位、位置、转换工具/版本、覆盖的构件和排除清单，原始 IFC2X3 的兼容结果必须单列。派生文件不得冒称原项目整档、不得补造住宅内部几何。

## 3. 现实场地白模/优化：NYC OTI Building Footprints（有顶高）

- 发布机构：[NYC Open Data BUILDING](https://data.cityofnewyork.us/City-Government/Building-Footprints/5zhs-2jue/about_data)；官方 [CityOfNewYork 数据字典](https://github.com/CityOfNewYork/nyc-geo-metadata/blob/main/Metadata/Metadata_BuildingFootprints.md) 说明航空影像/记录，按周发布。GeoJSON 下载 CRS EPSG:4326，原测绘平面 CRS EPSG:2263（US survey foot）；屋顶高为相对地面高度的 feet，地面高为 feet（现代来源涉及 NAVD88）；零/空值可能是未知。占地和高度非设计/施工真值，光测要素位置精度估计约 ±2 ft，手工采集可能更差，placeholder/其他类型必须显式排除。
- 使用依据：[NYC 行政法 §23-502(d)](https://codelibrary.amlegal.com/codes/newyorkcity/latest/NYCadmin/0-0-0-204577)、[NYC Open Data Terms of Use](https://data.cityofnewyork.us/stories/s/Terms-of-Use/k9k7-3cje)。公开数据允许再利用，保留来源/版本/处理说明，不声称官方认可或规划合规，不取个人身份信息。
- 实际取得：只请求公园邻域中 3 个建筑类型要素，不请求整城，不取姓名/地址。请求列仅 `the_geom,doitt_id,height_roof,ground_elevation,feature_code,geom_source`，按 DOITT_ID 排序和 limit=3 固定；真实 GET 返回 FeatureCollection 3 个 MultiPolygon，实际 2,078 bytes，SHA-256 `3f59e999aaefb61b4eb27794a5fc796f0a476097380aedd52adfaeef562892c4`。动态数据：本日期快照摘要为验收基线，日后同请求可能更新，必须保留版本差异而非静默重采。

复现小查询（公开 API，无登录，不需批量下载）：

```sh
curl -fLsS --get 'https://data.cityofnewyork.us/resource/5zhs-2jue.geojson' \
  --max-time 25 --max-filesize 1000000 \
  --data-urlencode '$select=the_geom,doitt_id,height_roof,ground_elevation,feature_code,geom_source' \
  --data-urlencode '$where=within_box(the_geom,40.784,-73.974,40.778,-73.965) AND feature_code=2100' \
  --data-urlencode '$order=doitt_id' --data-urlencode '$limit=3' \
  -o nyc-site-small.geojson
```

该真实响应的要素摘要：

| DOITT_ID | 子面/外环顶点（含闭合重复点） | roof height（源 feet） | ground elevation（源 feet） | 质量标签 |
|---|---:|---:|---:|---|
| 12941 | 1 / 22 | 152.38 | 87 | Photogrammetric |
| 18075 | 1 / 8 | 47.6 | 94 | Photogrammetric |
| 66819 | 1 / 8 | 70.379695 | 90 | Photogrammetric |

**愿望测试**：“生成所选三栋的白模并核对占地/高度；调整拟建模型的体量但别改周边。” 以原始要素 ID 关联保护对象，明确经纬度到可审计的本地米制投影（不用 degrees 当 m、不用 Web Mercator 直接量面积），高度 feet 的具体单位约定和地面 datum 从来源确认并记录转换/容差，禁止替换为楼层数。保留真实非矩形边界和 MultiPolygon 结构；源精度只允许对应精度的概念体量。独立 GIS 投影和多边形面积/周长计算；在实测 native 支持闭合挤出后检查 (V=A h)、位置、映射、保护周边和 Undo/Redo。高度缺失时明确拒绝或用户确认的假设；不冒称楼层、隐蔽结构、精确建筑、高精度测量或日照/退线合规。当前 TOMOAI `site_evidence` 仅支持矩形整数毫米等限定输入，这三个**真实非矩形**要素不是该现有正例，不缩成外接矩形以逃避限制；先作为真实资料/拒收覆盖，待 CRS 与多边形族扩展后逐一提升。

## 实验分层与未选资料

- A（来源核查）：本次 3/3 原文件内容实际取得、校验摘要，尚无任何产品导入或建模通过。
- B（独立真值）：CAD 平面人工标注 + BIM 外部 IFC 解析、GIS 投影与测量，记录工具版本/精度和可审计归属。
- C（产品）：仅 TOMOAI Rust 规划→正式宿主 preview/确认/一次提交→独立几何/保护/Undo/Redo/冷重开；完整格式直接结果与派生支持族分别计数。独立检查器不得把预期答案传给规划器。
- D（研究）：同等语义/精度下比较人工路径、确定性本地路径、模型辅助路径。分列已完成、真实 typed refusal、未测试和失败，保留耗时、调用次数和未知项。真实 CAD 因资料缺少，不代表任何用户私人 DWG 验收。

其他候选暂不采用：Innerscene 原创 CC0 多页图纸有平/剖，但本轮官方直链 HEAD 返回 403，不能声称可下载；NParks indicative GeoJSON 官方预览可访问、公开许可明确，但 API 取件返回 403；Schependomlaan 实际 IFC/DWG 较丰富，项目 README 仅写明科学/学术使用许可，与通用仓库贡献说明范围有张力，未据此取得商用重分发许可，且大文件。本轮不绕过任何访问限制、不下载整库。
