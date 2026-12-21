# IFC 交付如何向用户说明

TOMOAI 只解释已有交付及其证据范围。IFC 文件由 TOMO3D 的原生交换入口生成或读取。用户不必理解映射 JSON，但界面在实际导出前应让用户看见**会导出哪个实体、文件中将用哪些标签、以及哪些标签只是测试占位**。用户没有提供楼层、材质或产品分类时，不将其推断为项目事实。

## 入口及成功条件

从固定检查点导出一个明确指定的精确实体：

```text
tomo3d kernel ifc-export <checkpoint> --body-id <ID> --mapping <META.json> --out <NEW.ifc>
```

拟议的单体概念交换使用默认严格几何模式。观察到的 pinned CLI 用法另列出互斥的 `--cardinal-facets` 和 `--advanced-brep`，不自动重试或扩大当前试验的支持范围。映射由调用方填写并绑定检查点版本；项目、场地、建筑、楼层和产品元数据不由软件根据几何推断。原生导出回执包含 `scope=single_selected_exact_body`、`complete_scene_export=false`、`metadata_source=caller_authored`、源实体及版本、IFC 类别和 GUID。成功回执也**不是**独立读取器的验收。

```text
tomo3d ifc import <source.ifc> --out <new-bundle.json>
tomo3d ifc checkpoint <bundle.json> --out <new-checkpoint.json>
tomo3d ifc re-export <bundle.json> --out <new.ifc>
```

导入以受支持的 IFC4 内容为限，保留源文、已支持语义映射及几何检查点的绑定。提取的检查点**仅为几何**；不能用它替代仍含 IFC 语义的原 bundle。重新导出是新的 IFC 文件，不承诺源文本逐字节相同，也不自动保留未支持 IFC 类型。

## 简明状态，不再引入一套交付模型

沿用既有 `delivery_status` 对“声明、实际完成、核验范围、未运行”的区分。现阶段用同一份结果说明和收据引用，不新增可由调用方设为 `verified` 的 IFC DTO。

| 证据 | 可向用户显示 | 不能代替 |
| --- | --- | --- |
| 只有映射、计划或调用方自报摘要 | “计划导出 1 个概念实体；尚无实际 IFC 文件核对。” | 文件生成或导出成功 |
| 同一次实际运行的成功回执、可读取的新文件及匹配的源检查点、映射和文件 SHA-256 | “已生成 IFC4：本次只包含所选概念实体。” 若外部未读回，另写明。 | 模型完整性、元数据真实来源、独立互操作验证 |
| 已实际执行的独立读取器，其回执与相同输出字节关联 | “独立读取器已核对该文件中的单个概念实体”，并列受检条件（例如：类别、GUID、闭合性、尺寸或体积）。 | 完整项目、全 IFC schema/EXPRESS（除非实际运行并通过）、MVD、OpenBIM 合规或真实建筑语义 |
| 原生命令拒绝、没有产物 | “未完成。原因：<实际首次阻塞>。” 不把还没执行的检查写成已失败。 | 无法从这条拒绝推断后续 schema、单位、几何或其他软件的表现 |

**当前概念载体的自然语言模板：**“这份 IFC 只包含已选的矩形概念体块；项目和楼层标签是交换测试占位，不是设计资料。没有导出整套图纸或推断墙、板、门窗、层高及材质。” 有实际外部验收时才增加相应一句；核验几何也不核实建筑实测高度。

归档应保留固定二进制 SHA-256、源检查点及映射 SHA-256、进程退出结果及实际文件 SHA-256；独立读取器回执须引用同一文件。不要将填报的散列当作真实出处、许可或授权。文件保存在隔离输出位置，不覆盖源工程或已有交付物。

## 已有的原档拒绝

[BIM4EEB 芬兰原 IFC 的真实记录](CAD-FOLLOWUP.md#2-bim4eeb-芬兰真实原始-ifc)中，原始 1,962,091 字节文件的导入命令以 “exact input exceeds 1048576 bytes” 拒绝，未创建 bundle。文件头是 IFC2X3，但**这次未到达 schema 检查**。因此报告“原档本次超过输入容量上限”，不报告“完整原档导入成功”或“实际执行后证实 IFC2X3 解析失败”。

## 隔离真实案例

[CAD概念体双向真实产物](../benchmarks/results/cad-concept-ifc/)：同一原 A0
平面，3m仅测试假设。真实Rust计划经 native 生成 IFC、原生冷读回并重导。
IfcOpenShell0.8.3 对两份实际 IFC4 均 schema/EXPRESS 0错误；单个未分类代理，
8V/12E/6F，V240m³/A268m²，材质、图层、IFC工程量均无。本案不证明真实楼层/
墙板，不承诺BodyId持久或真实项目联邦，未做IDS/MVD验收。
