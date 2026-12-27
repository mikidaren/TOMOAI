# TOMOAI × TOMO3D 顶层架构

**设计基线 v0.4 · Pure Rust Core (`tomoai-core`)** · [仓库准则](AGENTS.md) · [中文主页](README.md) · [当前状态](docs/STATUS.md) · [试点规格](benchmarks/pilot/TOMO-AI-pilot.json)

**TOMOAI 理解建筑设计意图、组织多源证据与规划提案；TOMO3D 持有精确几何真源与修订历史；建筑师决定是否采纳。**

---

## 1. 双仓边界与唯一所有权

依赖方向固定为 **TOMO3D 宿主单向引入 TOMOAI**（桌面 Tauri 端引入 `tomoai-core` Rust crate，Web 端通过 `desktop-session/1` + WASM 接口接入）。TOMOAI 不导入 TOMO3D 的 React、Three.js、Rust 私有几何类型或仓内路径。

| 决策或数据 | 唯一维护方 | 边界约束 |
| --- | --- | --- |
| 意图路由、缺参澄清、建筑语义、Skills 与知识检索 | TOMOAI | 产出结构化类型化提案，不分配真实对象 ID |
| 文档、精确 B-Rep (`tomo.brep/2`)、选集、工作平面、图层锁 | TOMO3D | 宿主只传递当前任务所需的最小快照 |
| 能力声明、预算上限、预览租约（lease）、确认事件与 Undo/Redo | TOMO3D | 任何提案均须经宿主复检、原生预览、人工确认后写入 |
| 多源证据（DWG / DXF / PDF / 照片 / OSM）与原始字节 | 本机宿主 | 原文件默认留本机；派生图/文本须显式授权方可出站 |
| 顺序断点日志、预算账本、模型目录筛选与候选审查 | TOMOAI | 中断后保留已知事实，未知状态冻结，禁止自动重放付费调用 |
| 独立几何校验与基准答案（`benchmarks/`） | TOMOAI | 答案与规划输入隔离；禁止以模型自评或提交回执作为唯一判据 |

---

## 2. 系统架构图（v0.4 · 15 节点闭环）

![TOMOAI 顶层系统架构图](docs/assets/architecture-zh.svg)

> 英文版：[`docs/assets/architecture-en.svg`](docs/assets/architecture-en.svg) · 生成脚本：[`tools/generate_architecture_svg.mjs`](tools/generate_architecture_svg.mjs)

三条关键路径：
- **主干控制流（黑色实线）**：用户输入与本地资料 → 四分法路由（本地规划 / 知识库与 Skills / 双代理推理）→ 统一结构化提案（Typed MCP / `desktop-session/1`）→ 建筑语义与构件依赖双向绑定。
- **门禁执行与提交主脊（红色实线）**：参数/授权/预算校验 → TOMO3D `KernelSession` 草稿 → 精确几何与原生 PNG 预览 → 独立几何与双代理视觉验收 → 用户确认与幂等原子提交。
- **回退与证据闭环（虚线）**：可确定性修复/局部修改回送校验层重算；缺证或需设计决策回送路由层追问用户；通过后经操作历史回写构件依赖并局部刷新视口。

---

## 3. 四大运行时核心管线

### 3.1 确定性本地规划与桌面会话（零模型调用）
- **统一入口**：`tomoai ask` / `tomoai_ask` 将自然语言严格分流为可执行提案、缺参澄清、建筑目标工作流、未识别或能力拒绝。
- **高频编辑算子**：线性阵列（`plan` / `tomoai_plan`）、单体精确毫米移动（`move` / `tomoai_move` → `move_mm`）、窗洞相对平移证据校验（`opening` / `tomoai_opening_check`）、受限单轴柱网对比（`optimize` / `tomoai_optimize_column_grid`）。
- **桌面会话协议 `desktop-session/1`**：绑定 `session / document / revision / selectionVersion / planeVersion` 与可编辑 loose exact 选集，输出 `ArrayLinear`、`MoveMm`、`simple_box` 或 `create_planar_wall_opening_mm` 提案；改参、改选、切文档或冷重开即令旧草稿失效。

### 3.2 多源图纸与场地证据管线
- **DWG 预构建参考集（`dwg_reference_set`）**：建模前先生成可检视 `reference-set.json`、总览图、候选裁切 PNG 与分页原生观察，避免把整份大图纸塞进单轮上下文。
- **`cad_region` 区域按需读取**：动态会话工具支持 `reference_set_catalog`（分页目录）、`reference_set_sheet`（按 ID 附裁切图）、`find_sheet_candidates`（按标题关键词定位）、`elevation_candidates`（聚合原始标高标注）、`geometry`（原生曲线页）、`annotations`（解码标注页）、`visual`（区域放大图）、`compare_axis_candidates`（跨视图轴网候选比对）与 `recall_observation`（按回执零成本回溯历史页）。
- **PDF / 照片 / OSM 辅助证据**：Poppler 本地工具支撑矢量提取与扫描件渲染（`local-pdf-*`）；`osm-site-review` 与 `osm-inventory` 核验有界 XML 清单及缺失关系成员；`source-receipt` 执行原字节 SHA-256 绑定。

### 3.3 参数化构件编译与 Quick / Professional 双代理管线
- **结构化构件编译器**：
  - `component_layout`：可复用正交构件原型、Block 实例、楼层 Group、材质槽、保护空区、`support_graph`（竖向承托与横向侧接声明）、`fixed_rectangular_window/1` 与 `straight_solid_stair/1`。
  - `analytic_component_layout`：解析体（矩形棱柱、圆柱、环形闭墙、带凹口简洁轮廓拉伸、连续楼梯板 `stair_plate_families`、双截面放样、圆角转角带、凸直边棱柱），原生分析构件容量 **2,048 实体 / 2,048 放置实例**，宿主按完整构件以 **1,024 命令/批**自动分批提交。
- **Quick 单代理（`agent-compatible-build`）**：单路建模 Agent 通过 MCP 生成隔离原生草案并产出多视角原生 PNG。
- **Professional 双代理（`agent-compatible-dual-build`）**：Builder 负责调用 MCP 建模与修订；独立 Supervisor 会话仅读取原始目标、参考图与当前真实原生 PNG 预览，输出“接受 / 局部纠正 / 需要用户决定”。局部纠正沿同一文档历史执行，支持：
  - **分楼层渐进建模与局部配准**：跨层坐标配准、复用已通过楼层的可编辑 Block 派生上层、连续参数化楼梯族与选定楼梯族重生成；
  - **语义组规范化与失败恢复**：`recover-grouped-member-revision-local` 在分组局改被拒绝时仅恢复当前目标而不丢弃已验收楼层。

### 3.4 本地构造知识库与建模 Skills
- **构造知识库**：本地挂载 **20 册 / 568 张结构化卡片**（其中 24 份含 3DM 资产侧车绑定，契约见 [`docs/KNOWLEDGE-CAD-ASSET-CONTRACT.md`](docs/KNOWLEDGE-CAD-ASSET-CONTRACT.md)）。通过独立只读 `construction-knowledge-catalog-mcp` / `construction-knowledge-mcp` 按检索句柄（handle）访问，默认不外发给远端模型。
- **内嵌建模 Skills（`skills/`）**：`reference-architecture-modeling`（参考建筑建模）、`wishful-masterwork-reconstruction`（愿望式重建）与 `architectural-detail-modeling`（细部构造与承托关系核验），以 SHA-256 锁定并按需加载。

---

## 4. 安全、隐私、预算与故障恢复

1. **分项显式授权**：文本外发（`--allow-public-text`）、公网研究（`--allow-public-research`）、本地图片视觉（`--allow-local-reference-image-vision`）、孤立草案（`--allow-isolated-draft`）、分组局改（`--allow-grouped-member-revision`）、双代理监督（`--allow-supervisor-review`）独立开关。缺少凭据或授权时自动退守本地只读 `ask`。
2. **模型目录与预算裁剪**：支持 OpenAI 兼容端点及 `OpenCode Go` 账号可见模型目录（读取真实广告的上下文/输出上限与模态支持）。单轮逻辑输出与任务总 Token / 墙钟预算分离计算；触达上限、用量缺失或服务端拒绝即刻停止。
3. **顺序断点日志（`turn-progress/`）**：在发起推理前先行落盘并刷新 `provider_started`（状态 `in_flight_unknown`，用量 `null`），返回后配对记录 `provider_finished`；原生执行同样成对记录。崩溃或丢回执时保留全部已知事实，绝不自动续跑或重放付费请求。
4. **交付真实性声明**：所有未测绘/无单位图纸均显式标为名义假设，严禁伪称测绘、结构安全或施工认证；严禁以 Mesh 或 STEP 冒充可编辑原生 B-Rep 交付。

---

## 5. 独立验收体系（S / P / K / D 与试点基准）

| 验收层级 | 含义 | 对应文档 / 载体 |
| --- | --- | --- |
| **S（模拟协议）** | 本地模拟响应驱动真实 MCP，验合同、拒绝与预算护栏 | `cargo test --locked` |
| **P（真实模型）** | 授权真实 Provider 返回严格参数，记录实际请求与用量 | [`docs/AGENT-AUTONOMY-ACCEPTANCE.md`](docs/AGENT-AUTONOMY-ACCEPTANCE.md) |
| **K（原生几何）** | 同一运行的 MCP 计划生成并通过 TOMO3D 原生冷读/B-Rep 校验 | `benchmarks/results/*` |
| **D（桌面宿主）** | 真实 Tauri UI 预览、确认、一次撤销与冷重开闭环 | [`docs/NATIVE-OWNER-DESKTOP.md`](docs/NATIVE-OWNER-DESKTOP.md) · [`docs/HOST-INTEGRATION-GAPS.md`](docs/HOST-INTEGRATION-GAPS.md) |

- **12 项机器可读改模试点**：[`benchmarks/pilot/TOMO-AI-pilot.json`](benchmarks/pilot/TOMO-AI-pilot.json)（`C1–C5` 柱阵列与幂等移动、`N1–N5` 澄清/超限/取消/过期护栏、`W1–W2` 窗洞平移与越界冲突）。
- **基准与研究评估**：[`docs/EVIDENCE-AND-BENCHMARKS.md`](docs/EVIDENCE-AND-BENCHMARKS.md) 定义 `TOMO-AgentBench` 六组对照（A–F + 无模型回放）及 `Cost per Successful Task` 核心指标。
