# TOMOAI 开发状态与续做入口

仅由主 DOT 更新。每个可验证里程碑更新一次。半小时进度在当前会话报告。版本变化时先核对实际分支、PR 和测试。

## 当前交接

| 项目 | 已核实状态 |
| --- | --- |
| 产品基线 | 架构 v0.2、试点规格 v0.1 未放宽；远端 main `d0c63586b26911572c67c8b1397ad1c7f0e7cdf9`。私仓 HTTPS clone 缺少认证，使用已授权 GitHub 读取 15 个文件并逐一核对 Git blob SHA，建立本地快照；不冒称本地历史为远端原历史。 |
| 进度 | M0.0–M0.3 本地/模拟门禁通过，M1 真实产品宿主未验收。 |
| 实际验证 | Node.js 24.24.0 `npm test`：63 通过、0 失败、0 忽略。独立 `npm run pilot`：9 项原始柱阵列/非写入题及 3 项单体控制试验模拟通过，C4/W1/W2 未联调。TypeScript 5.9.3 `tsc --noEmit -p tsconfig.json` 生产源码检查通过；运行测试无第三方依赖，类型检查需已安装 TypeScript。 |
| 下一步 | M1 先用固定版本真实 TOMO3D KernelSession（独立测试工程）验证宿主接口/事务/实际几何；当前 UI、选择版本、确认、持久去重仍需真实宿主联调。 |
| 归属边界 | TOMOAI 是规划、语义、宿主契约、反馈与验收层；TOMO3D 只读，持有精确内核、真实工程和写入权。现有 CLI/MCP 的结构和授权可复用，但临时 MCP 会话和冷 CLI checkpoint 不冒称实时宿主。 |

## 六路工作与证据

- A1 契约：`src/contracts/`，严格拒绝非法单位/字段/伪造对象 ID 和确认，兼容宿主可选响应字段。
- A2 本地识别：`src/planner/`，明确阵列、澄清、未识别、拒绝四路；中文/英文、含源与新增、米/毫米和正负轴。全部模型调用 0。
- A3 语义：`src/semantics/`，使用共享校验器；动态预算和物理单位转换，N2 拒绝超限且不分批或截断。
- A4 宿主：`src/host/`，抽象接口与受控生命周期，取消/过期、重复确认、原请求状态未知冻结；模拟宿主只在验收载体中。
- A5 反馈：`src/feedback/`，预览摘要和任务计量，未知用量保持 null，默认不记录原始提示或几何。
- A6 独立验收：`tests/acceptance/`、`benchmarks/runner/`，原试点答案与规划输入隔离，校准错方向、错数量、重复历史等反例。

已复用六个此前的 Astra 老代理；当前单个会话模型型号未显示，故不冒称本轮型号已逐一核实。主 DOT 负责公共契约、入口、测试配置、状态和整合。

## 复现

```sh
node --version  # >=24
npm test
npm run pilot
# 若已安装 TypeScript 5.9.3：
tsc --noEmit -p tsconfig.json
```

状态区分本地验证、模拟宿主与真实 CAD。模拟生成的盒仅用于协议验收，不能计为真实 CAD 建模成功。所有测试保留原试点判据。

接手与恢复使用 [DOT 操作指令](DOT-PLAYBOOK.md)，开发边界见 [AGENTS.md](../AGENTS.md)。

## 2026-12-22 · M0 发布与 Rust 优先转向

- M0 TypeScript 行为基线 [#1](https://github.com/mikidaren/TOMOAI/pull/1) 已 squash-merge 至 `78a6188612a0c0bd24a36bb946152b6ff59698b5`。本仓当时未配置 CI，门禁为实际本地 63 项和模拟回放，不宣称 Windows CI。
- M1 已有实际固定 TOMO3D 产品 WASM 隔离工程证据：单盒控制 8/8、1000 盒原试点 9/9（合计 17/17）。验证真实内核 preview/commit/cancel、冷重开、原有对象保护及 Undo/Redo。选集、确认事件、请求状态台账仍是测试夹具；没有真实桌面宿主联调，不计为完整 M1。TOMO3D 源只读。
- 用户确认默认语言为 Rust。共享 DTO 冻结在 `rust/src/types.rs`，六路按新 Rust 文件归属迁移核心，主 DOT 集成只读 CLI/MCP；Rust 门禁尚在执行。原 TS 与实际 WASM 载体暂为对照，不作为第二套生产实现。
- 研究与长期验收新增四类愿望式建模：公开资料地标、真实图纸、设计优化、OSM 白模，8 个拟定正负用例；[产品对标](WISH-PRODUCT-REVIEW.md)、[目标协议](GOAL-PROTOCOL.md)、[图纸设计流程](CAD-TO-DESIGN-WORKFLOW.md)、[场地数据流程](SITE-EVIDENCE-PIPELINE.md)、[研究假设](../论文/README.md)。这些是规划和来源证据，不是已运行 CAD 成果。

### Rust 首次集成实跑

- 已接通 `rust/src/{contracts,planner,semantics,host,feedback,request,mcp}.rs`、`tomoai plan`（stdin JSON）及 `tomoai mcp`（stdio；协议握手 2025-11-25 及兼容旧握手）。只有描述性提案，不连接实际宿主、模型或外部服务。
- 首轮实际 `cargo test --locked --offline` 先发现摘要未知字段被接受（31 通过、1 失败），根因修复为共享 `ArraySummary` 严格字段；第二轮实际 43/43 无失败/忽略（32 单元、7 独立原题、4 子进程 CLI/MCP）。
- Rust 本地识别正式支持明确的全角 ASCII、空白、Unicode 负号，未声称与 JS 全量 NFKC 等价；JSON 数量采用严格整数 token，未测的阶段耗时 null（不是零）。旧 TS 的行为、实际 WASM 回读载体保留用于历史对照。
- 下一步：独立 Rust 模拟宿主几何/历史复核、最终 Rust 测试与旧基线回归；实际隔离内核冷/热单样本单独测量。真实桌面宿主联调和四类许愿实际建模仍待开发。

### Rust M0 迁移最终本地门禁

- 实际 `cargo test --locked --offline`：**48/48** 通过、0 失败、0 忽略（32 单元 + 12 独立原题/模拟宿主 + 4 实进程 CLI/MCP）；独立模拟验证 1/1000 盒、真实生命周期调用与另外计算的几何/历史判据，错误方向/数量/重复历史校准均奏效。无真实 CAD 结论来自这些 Rust 模拟用例。
- 旧 TS 对照载体实际重新运行：82 通过、0 失败、18 跳过（17 个需要传产品 WASM + 1 个额外 opt-in 项）；此前独立 pin 下的实际 17 例均通过；TS 5.9.3 生产源码检查通过，原试点回放仍保留三个未联调任务。独立链接检查 13 份文档，0 缺失。
- [M1 实际 WASM 冷/热单样本](../benchmarks/results/m1-headless-reference/README.md) 4/4 成功。1 盒任务约 104.9/104.3ms，1000 盒 5940.2/5611.2ms，瓶颈为完整场景回读。非 Rust 生产性能、屏幕延迟或统计分布；没有宣称 999 个对象不重建。
- Rust 迁移可作为 M0 本地交付；后续 Rust 主生命周期连实际 WASM 的桥接、真实桌面宿主 M1、愿望目标 intake/证据契约继续开发。

**发布结果**：[PR #2](https://github.com/mikidaren/TOMOAI/pull/2) 已 squash-merge，main `2a8a773398232921e2c09ce78c7898bf367e06ab`（精确 Git tree `40902d6e26cf1474ecdcf43c600a5611ade4f444`，作者 mikidaren）。该 PR 无 GitHub workflow run、无 commit status；本地门禁已通过，未宣称 CI 通过。下一批从该远端 main 开始。

## 下一批 · Rust 愿望式输入与实际内核桥接（开发中）

- 基于 #2 的下一批代码：Rust `goal`、`goal_planner` 与 `site_evidence`，支持四类目标**识别/澄清**，仅生成隔离目标和未知事实需求。Rust CLI `tomoai goal` 及 MCP `tomoai_goal_intake` 均只读。原 8 个愿望用例作为独立盲测；从不调用网络、模型、CAD 或产生写权限。场地证据仅限调用方提供的矩形/矩形洞口毫米整数数据，完整性、单位、缺高度和去重有明确状态，非通用地理多边形或白模生成器。
- 第一次新增门禁 47 成功、1 失败（显式 OSM 被“真实建筑”名词误分流），已修根因并新增中英文反例。实际默认 Rust 68/68 通过；feature 版本地 70/70 通过，6 个实际 WASM opt-in 测试列为忽略，另行执行。TS 5.9.3 检查通过。
- 可选 `kernel-fixture` 功能是测试桥接，不进默认生产构建；Node 仅承载固定 pin 的产品 WASM 与测试宿主，Rust 执行真实规划、生命周期与独立 B-Rep 验证。实际隔离内核 Rust 主生命周期 6/6 组通过（78.96s：C1 一盒/千盒、C2/C3、C5 正常及未知恢复、N3/N4 与千盒 N5），0 失败/忽略。没有真实桌面/确认事件/持久台账的产品验收。

- Node 仅测试的 stdio 桥在固定真实 WASM 下 3/3 通过（含非法操作不改变实际 checkpoint）。运行：

```sh
TOMOAI_KERNEL_WASM_JS=/path/to/pinned/tomo_kernel_wasm.js cargo test --locked --features kernel-fixture --test rust_kernel_bridge -- --ignored --test-threads=1
TOMOAI_KERNEL_WASM_JS=/path/to/pinned/tomo_kernel_wasm.js node --test tests/kernel/kernel-stdio.test.ts
```

**发布结果**：[PR #3](https://github.com/mikidaren/TOMOAI/pull/3) 已 squash-merge `047153f14dec8eca61a73c422a2484dcf0363838`，Rust 愿望入口与真实隔离 WASM 门禁落库。[PR #4](https://github.com/mikidaren/TOMOAI/pull/4) 已 squash-merge `88bd40dd574df8b1b4adc3f40d212147b3348a53`，exact-head [Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/50888166879) Linux/Windows 两路全部步骤通过，opt-in 产品 WASM 仍走单独本地门禁。

## M2 · C4 局部移动（隔离真实验证）

- Rust `move_contract` + `move_planner` + `move_semantics`，独立 typed Move，不误执行窗洞。CLI `tomoai move` 和 MCP `tomoai_move` 只生成只读提案和预期影响；原阵列入口 wire 保持。统一泛型 `HostLifecycle`，Move 必须绑定宿主真实 selectedBodyId，收据只接受该实体 unique updated、零 created/removed；未知状态冻结，错误收据绝不重放。
- 实跑默认 Rust **88/88**，启用 feature **90/90**（11 实际 WASM opt-in 单列，默认忽略）；真实 pinned WASM **11/11组**全部通过，151.61s，包括原 M1 六组回归及 C4 单盒/千盒和取消、过期、丢回执恢复。真实 thousand C4：同一 C0 ID +600 mm X，999 个既有保护对象原始 B-Rep 档案逐字节不变，zero new / one updated，单次历史，Undo/Redo 独立读回一致。Node shim 实际 4/4；TS 5.9.3 检查通过。六组独立 simulated fault tests 包含错误/重复/新增/删除回执冻结，不计为 CAD。
- 未测实际桌面 GPU/视口缓存重建及帧延迟；完整独立检查仍需读取原始全场。M2 原始产品验收还要求真实 UI 的增量行为，不能称全部达标。本仓只改 TOMOAI。
- M3 审计实际最新 TOMO3D main `a62f062b86c08f6d07aa6ab57811076c1a6cf79c`：支持新开洞及底层支撑面编辑，不暴露持久已存在洞口的原子移动能力；不会重建墙/猜选集冒充 W1。后续先做可审查意图与独立范围证据，明确阻塞真实执行。

**发布结果**：[PR #5](https://github.com/mikidaren/TOMOAI/pull/5) 已 squash-merge main `392aa9804dbee7533e98c58d0e3e27430a6cdad8`，exact-head [Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/50889082405) Linux/Windows 全部步骤通过。

## M3 / M4 · 安全增量与已知产品边界

- Rust W1/W2 独立窗洞意图、声明证据范围检查、只读 `tomoai opening` 和 `tomoai_opening_check` MCP：原 W1 条件尺寸和净体积 5.31m³、W2 条件越界 700mm，明确不是实际 B-Rep 测量或写入。现真实 host 无原子既有洞口移动，任何实际绑定状态均拒绝；不重造墙、不放宽原题。
- Rust metadata recovery journal 实际本地文件测试：冷启未知冻结、原请求匹配、损坏/空缺/冲突、同一请求拒绝重复；只有可信宿主查询接口可供未来接入。目前无真实 durable resolver，未接 CLI/MCP 或实际写入路径，不宣称跨平台掉电恢复/exactly-once。
- M4 真实隔离 Rust 主生命周期产生的原始 checkpoint → source child 已退出 → fresh 独立 Node/WASM `stage_open`，**4/4** 实际测试（C1/C4 各 1 和 1000，119.17s）全部字节一致、历史/Undo/Redo 通过；旧文档拒绝，原 lease 已由 Rust bridge encapsulate，未测试旧 lease。本轮不以 Node 直建源冒称 Rust 来源；另有 direct Node 4 个真实 1/1000 C1/C4 独立冷开用例 + 1 拒收用例，真实旧 lease 失效，2 个千体原始读回收据见[证据](../benchmarks/results/m4-cold-reopen/README.md)。
- 实际默认 Rust **112/112**、feature 版 **114/114**，另行实际 4/4 冷开；上一批真实隔离 11/11。TS 5.9.3 检查通过。四项独立 M3 安全诊断用例及五项文件恢复测试为本地条件/测试宿主，不算 CAD 成功。
- [真实宿主缺口](HOST-INTEGRATION-GAPS.md)：M1桌面、M2真实屏幕性能、M3真正移洞、M4持久请求台账和参数/人工覆盖关系目前均未全验收。TOMO3D 只读，下一批推进实际公开资料 nominal envelope/OSM 样本而不假称全模。

**发布结果**：[PR #6](https://github.com/mikidaren/TOMOAI/pull/6) 已 squash-merge main `8d189e97e7102f8b05925b82cf03002bd0ba49bc`；exact-head [Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/50890785465) Linux/Windows 全绿。M3/M4 真实宿主缺口仍保留，不冒称全量产品验收。

## M5 · 许愿式公开资料真实端到端证据

- `tomoai workflow` / `tomoai_goal_workflow`：GoalRequest 到五段有界来源/证据/草稿/独立核验/确认工作流；真实处理供给的来源尺寸并生成名义概念包络候选，明确未验证身份、使用范围、实际形态和宿主。不会自动联网、建模、写入。
- **马赛公寓名义包络实跑**：独立核查 [Fondation Le Corbusier 官方描述](https://www.fondationlecorbusier.fr/en/work-architecture/achievements-unite-dhabitation-marseille-france-1945-1952/) 长135m、宽24m、高56m。真实 Rust typed source→原生 TOMO3D CLI 单一 Box→checkpoint→AP214/AP242；实际 opt-in native 1/1，FreeCAD 1.0.0 **2/2 有效闭体**，7个独立内外材料探针/文件全部通过，概念包络 V181440m³、A24288m²、重心(67.5,12,28)m。冷 Undo/Redo 原档一致、两个 STEP re-export 字节相同，过期与 no-clobber 拒绝实跑。**概念包络不是完整建筑、实际材料体积或实测**；架空、楼层、柱网、立面、户型、细部仍未知。真实 [数据/STEP/独立收据](../benchmarks/results/marseille-nominal-envelope/README.md)。
- 真实 [OSM 场地数据](REAL-SITE-PILOT.md)：马赛周边小范围官方 API 原始响应 553246B、独立 ODbL 子集 32 建筑记录，仅1带高度、2带层数、29缺两者；关系有缺失洞口成员。35点源建筑轮廓独立 PROJ 复现和量化反例：125mm 格改变两转向拒绝；1/1024m 格原顺序和转向保持、最大0.618mm投影后量化偏差，面积3328.3274478912354m²。尚无实际概念挤出 CAD 证明，未知底部/地面/架空，不能报完整白模。
- 实际 [公开原始 CAD 验收](../benchmarks/wish/public-cad/SOURCE.md)：原 CC0 DXF 8621B，不修源；35原始记录、传统 CLI 仅21条曲线，strict DXF 编码未认证而拒绝、无原生档，独立 ezdxf 1.4.5 拒绝块内缺失子类的 LWPOLYLINE。未声明三维建模完成。另[公开真实数据集](PUBLIC-WISH-DATASETS.md)记录实下载芬兰 IFC2X3 和 NYC 三个真实轮廓，许可与缺失边界。
- 实际本地门禁 Rust 默认 **128/128**、全部 feature **130/130**，另实际 native nominal 1/1、FreeCAD AP214/AP242 2/2。默认测试明确忽略需要外部 pin/实际宿主的 opt-in；不计为默认通过。下一批保留保护数据、推进候选真实 OSM 轮廓概念挤出，不以125mm已拒收候选或外接矩形代替。

**发布结果**：[PR #7](https://github.com/mikidaren/TOMOAI/pull/7) 已 squash-merge main `45e42e2fed943830788af909a55442ad7c73c858`；exact-head [Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/50892044154) Linux/Windows 全绿。

## M6 · 真实 OSM 原生概念体与公开 CAD 诊断（在途）

- 源数据精确重算：Rust 补充 serde_json 已有 float_roundtrip feature（无新 crate），修复实际两个精度门禁失败，严格原始投影检查不降级；当前 site_profile 6/6。真正原生 CLI 35 点凹轮廓 extrude_profile_options 生成闭体成功，独立 native raw topology 70V/105E/37F 和全部 source boundary/rail 检查通过，topology-only 1/1，重复实际生成原档一致；独立 PROJ 源证据与[原生结果](../benchmarks/results/marseille-osm-prism/README.md)留存。
- **实际 full STEP gate 失败**：AP214/AP242 均拒绝 `not a strict exact convex supporting-plane incidence`。无 STEP 文件、无 FreeCAD 回读，未删除或放宽 opt-in full test；概念原生 checkpoint 是部分成果。实际凹轮廓27侧面408个凸性反例，不可调容差/外接矩形代替。未改 TOMO3D。
- [CAD 后续实际样本](CAD-FOLLOWUP.md)：源 CC0 exav 原档86,949B，ezdxf1.4.5 0错误0修复，native严格 inspect 通过（278记录，442曲线片段），严格 import 因67 omitted reachable source records明确拒收，无3D；真实芬兰 IFC 1,962,091B strict 导入因1MiB容量门禁拒绝，未抵达schema校验。
- 实际默认 Rust 139 本地通过；feature 完整复核正在收口，另有真实失败的 STEP 门禁不计全绿。M6 不冒充 full native STEP 或源建筑完整重建。下一步基于源收据/真实能力确定可接受部分，并交接内核非凸STEP证书缺口。
- 实际 M6 feature 初步 **141/141**、默认139/139 本地通过；实际独立 nominal STEP oracle 再运行 1/1，原收据字节一致；当前最终 delivery report 为 scope-only declared，不提供 caller 自报 verified/full。
- 当前实际用户可验证原生 OSM 概念棱柱 checkpoint（同源节点、独立拓扑量化和真实负向导出收据），**STEP full opt-in 仍失败**，禁止把默认忽略测试冒充全门禁。最新 drop 不含跨仓内核修改。
- [来源准入设计](SOURCE-ADMISSION.md) 区分纯引用事实、可复检原字节、派生物、真实模型及宿主授权；下一批落地源收据和真实公开 OSM/CAD 只读诊断。

**发布结果**：[PR #8](https://github.com/mikidaren/TOMOAI/pull/8) 已 squash-merge main `f180b18eeaf2c2d6aa97e9d5569cb85fa965e012`，exact-head [Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/50894085792) Linux/Windows 通过。原生概念棱柱而非完整STEP/真实建筑通过。

## M7 · 真实来源准入与统一只读诊断

- 实现 Rust `source_receipt`，区分真实提供字节的 SHA-256/长度匹配、仅来源声明、纯引用（时间精度保留原报告，不能编造原网页 hash）。不认证来源真实性、许可或写权限，不自行 fetch/path resolution。真实两 CAD/OSM 原件独立摘要与突变拒收。派生父源声明严格绑定。
- Rust `osm_inventory` 读取 caller 提供的 bounded XML（无DTD/外部实体访问），实际 OSM 子集 273nodes/32ways/1relation，32建筑记录分别1高度/2层数/29两者缺失，正确识别关系缺 inner way 1331659732。无实际地理语义、闭体或整个 AOI 声明。
- Rust `cad_diagnostic` 真实 278源记录/442碎片/67 omitted 及合法 source occurrence path/单位/来源SHA；不能把 byte identity 当认证，不将诊断当真正严格导入或三维模型。全部已支持时也只是实际导入候选。
- `tomoai report`、MCP `tomoai_delivery_report` 统一输出 Partial/Blocked/NeedsEvidence 等，输入严禁设置 Full/Verified/权限。raw stdin CLI `osm-inventory`、`cad-diagnostic`、`source-receipt` 仅处理调用方提供的文件内容，不访问指定路径网络或真实工程。Rust依赖新增纯Rust XML解析及SHA256（非CAD几何库）。
- 闭合 Array/Move 共用 `EditIntent`、同一个 HostLifecycle 冻结跨操作 Unknown；旧 wire保持，任何另一操作不能预览/重放，原确认不可跨操作使用。单实例模拟3组独立反例验证，无真实多控制器/桌面 claim。
- 实际 Rust 默认 **169/169**、全部 feature **171/171**（另列 opt-in 暂不重跑）；真实源证据独立测试5/5、CLI/MCP子进程11/11、跨操作模拟3/3，全通过。下一批 M8 有界单轴柱网概念优化与统一自然语言入口，不代替真实项目/全局设计。

**发布结果**：[PR #9](https://github.com/mikidaren/TOMOAI/pull/9) 已 squash-merge main `4f302e32fb4eb5040b912b945553c0aef14dd2ab`。初始 Windows CI 真实失败：hash-bound strict-inspect JSON 被 Windows Git 换行转换，摘要不匹配（Linux通过）。保持原始 byte SHA 而非放宽校验，增加 Git attributes 冻结 benchmarks/wish/results 文件原字节，实际仿 core.autocrlf=true 摘要恢复；同一 PR follow-up exact-head [CI 50895826274](https://github.com/mikidaren/TOMOAI/actions/runs/50895826274) Linux/Windows 两作业每步均成功。

## M8 · 一个自然语言入口和可证的限定优化

- `tomoai ask` 接受单条 UTF-8 自然语言；MCP `tomoai_ask` 同一 Rust 本地路由，复用严格 array/move/opening/goal planners，原四愿望、C1/C4/W1/W2/N1/N2 覆盖。明确单任务返回只读提案；歧义/复合/否定/不受支持均澄清或拒绝，不拆句执行。不声称联网、AI模型调用或工程提交。原API保留。
- `tomoai optimize` / `tomoai_optimize_column_grid` 仅支持明确目标、固定柱数/宽度、最小净距和明确 nullable 最大跨度的单轴概念优化，独立整数区间穷举与失败边界；超限/违反保护拒绝，若需扩跨度纠正不冒称压缩。不是通用设计、工程合规、现有真实阵列修改。
- 真正求解器两候选→独立真实 pinned WASM **两个1000实体隔离场景**，原 C1/C2 独立oracle + 实际 B-Rep readback：outer span 56.5→42.5m、净距7.5→5.5m、减少14m；每场景原柱和999保护对象原档逐字节一致，真实 Undo/Redo，一项实际 1/1 成功 80.58s。[真实验收](../benchmarks/results/optimization-column-grid/README.md)。
- 实测默认 Rust **185/185**、feature **187/187**；CLI/MCP子进程 **12/12**，新增实际优选对照另行运行。新增[论文研究假设](../论文/004-带硬约束的愿望优化.md)核对已有硬约束/依赖/保护研究，不声称创新或全局CAD成果。

**发布结果**：[PR #10](https://github.com/mikidaren/TOMOAI/pull/10) 已 squash-merge main `7bb714a35ad35f3864c7679c46604f0c2035e2f1`；exact-head [CI 50896676585](https://github.com/mikidaren/TOMOAI/actions/runs/50896676585) Linux/Windows 每步均成功。

## M9 · 真实来源参考线与外部模型候选安全审查

- Rust Provider 合约仅准备本地未识别请求：只交付原文本与允许枚举，不发送对象、源档、工具或权限。真实供应商未配置、未调用，不能宣称 AI 联网能力。
- `tomoai review` / MCP `tomoai_review_external_proposal` 审查独立提供的模型候选；原始 pilot 8题+wish 8题决策优先，已识别/澄清/拒绝连模型字节也不读。未识别候选严格 schema、未知证据及用户原文一致性；仍须人审，不等于正确语义或获准执行。参数声明不是 host 授权。
- 真实 CAD 双 SHA 回执重新核验所有 278 来源、442片段、67遗漏；1–256条明示 LINE 片段候选保留原 handle、边界、层引用、occurrence path 和所有未选/遗漏；只生成隔离新ID typed batch、不自动执行、不创建来源图层、非完整导入。
- 实际 pinned native CLI 独立原始 DXF group code 检查：AB/AC/1DF 三条真 LINE、零 solids、三条独立历史、端点 binary64 逐位一致；439未选/67遗漏，重复输出拒绝且档案不变。另一个实际149明示片段隔离见证零端点偏差、零 solids（不是建筑墙识别）。[可复验成果](../benchmarks/results/cad-reference-lines/README.md)。
- [与 TOMO3D 集成交接](TOMO3D-INTEGRATION-HANDOFF.md)只读审计主线 e0eba89e；产品 P0/P1/P2 分阶段接现有 owner、lease、renderer、store，仍缺实际产品包联调、多输出原生preview与持久request ledger，不修改 TOMO3D。
- 本地实跑默认 **201/201**（5另列 opt-in）、全部 feature **203/203**（21另列 opt-in），真实 CLI/MCP 子进程13/13，独立原16题回归1/1，真实 native 三参考线 opt-in 1/1（2.59s）；本轮没有新的实际 WASM 端到端/产品 UI 运行，不把已知 M6 STEP 失败算绿。下一步 M10 明示用户概念高度与真实封闭矩形 CAD 来源绑定，实际建概念体量而非猜测真实建筑。

**发布结果**：[PR #11](https://github.com/mikidaren/TOMOAI/pull/11) 已 squash-merge main `6551e33dbdd982976e428f3bd3c7426101026f86`；exact-head [CI 50897933828](https://github.com/mikidaren/TOMOAI/actions/runs/50897933828) Linux/Windows 全部步骤成功。

## M10 · 明示假设下真实 CAD 来源矩形 → 原生概念闭体

- 实际 CC0 原图 A0 HATCH、源序号1片段0–3（同一个外部单环、原始无bulge、原mm单位），独立解析 raw group code，精确10×8m、80m²。全档278来源/442片段/仍67遗漏、438未选。A-WALL A1与填充A2同样边界但表示米0.15不符合本轮精确整数mm证书，拒绝而非四舍五入；禁止混合来源或推测墙/高度。
- 纯Rust `architectural_reference_box` 仅同源完整四边水平轴对齐矩形，明示概念正高度，整数面积/体积/表面积、中心；`architectural_reference_batch` 重新绑定原始两SHA和选择，候选不一致或实际原生米制不能精确表示拒绝。隔离 batch 不等于真实项目写授权。
- 真实 Rust typed candidate→实际 pinned native CLI，显式**测试假设3m**，原生1闭体/0曲线/revision1；takeoff V240m³/A268m²、C(5,4,1.5)，真实 AP214/AP242 经 FreeCAD 1.0独立 2/2 有效闭合单solid，8V/12E/6F；250/250 材料探针无错。真实 opt-in Rust测试1/1（1.84s）。[成果与可复验脚本](../benchmarks/results/cad-concept-rectangle/README.md)。不宣称实际楼板厚度/整个CAD、实际建筑或 UI 联调。
- `tomoai cad-reference` 专用2MiB raw stdin 支持原 source/report 完整字节和双SHA/明示选择，真实原文件86,949B/报告266,405B、完整请求约707KB，实际子进程成功返回完整清单；普通MCP64KiB帧装不下，未暴露大请求MCP、不绕过预算。小型入口待实际产品host场景验收。
- [论文005](../论文/005-图纸证据与最小可逆建模.md) 核实主文献、产品工作流、真实公开数据许可与科学可证伪基线；没有完成学术对照实验。下一批应优先真实多视图证据、缺失高度澄清/确认而不是猜测墙语义。
- 最终本地实跑 Rust **208/208** 默认（6另列opt-in）、全部feature **210/210**（22另列opt-in），实际大请求 CLI 1/1、真实 source→native STEP 1/1、FreeCAD独立2/2 + 250探针。未重跑产品包 WASM/桌面。

**发布结果**：[PR #12](https://github.com/mikidaren/TOMOAI/pull/12) 已 squash-merge main `4c7652b5cd33a2dcea8dd89919e39827345b1ca5`；exact-head [CI 50898675428](https://github.com/mikidaren/TOMOAI/actions/runs/50898675428) Linux/Windows 均全绿。

## M11 · 高度不可识别反例、最少澄清与愿望交互

- 独立原始组码及 ezdxf 核查真实 A0 DXF：地面层平面、mm、1:50、平面尺寸10000/8000，唯一高程 ±0.00 为 datum；缺绑定的三维高度证据，不把层名/默认零/房间面积/楼梯UP推成真实高度。[具体源定位](CAD-HEIGHT-SOURCE.md)。
- Rust `cad_height_decision` Unknown 只有一个“希望概念体量多高”问题，无默认数字/候选/批次；明确的概念高度重新核验来源，仅概念。来源高度未证或冲突拒绝，不平均；`cad_user_review` 保留完整原 AskResponse，呈现实际10×8、80㎡、67遗漏，不要求用户手写JSON。专用有界 `tomoai cad-review` 真实约707KB source+report 子进程门禁，通过 Unknown、明确测试高度、冲突、伪造字段拒收。无宿主权限/真实编辑。
- 同一原始 A0、显式测试高度2.5/3.5m，实际 Rust决策→原生Batch→实际闭体/STEP，原始XY边集合与native 2/2、STEP 4/4精确一致；V200/280m³、A250/286m²，FreeCAD 4/4 valid closed（体积误差≤5.7e-14），500网格 + 4判别点正确，(5,4,3)矮体外/高体内。独立证明平面不足以确定Z，不是实际楼层高度。[实际成果](../benchmarks/results/cad-height-ambiguity/README.md)。
- [愿望式UX官方资料调研](WISH-UX-RESEARCH.md) Reer已有3D→drawing，RhinoAI使用对象引用/图像及多步交互，Forma DXF底图描绘；未实测竞品。建议真实原图/选择可点引用、最少澄清、草案变化并列及宿主单次确认，不宣传任意CAD还原。
- 本地实跑默认Rust **218/218**、全部feature **220/220**，7/23另列opt-in；实际双高度 native gate1/1（1.70s），FreeCAD4/4及504 probes，新增实际大请求审查子进程1/1。无新真实桌面/WASM/lost-reply 产品回归；下一阶段仅实际原生OpenBIM能力和证据侧车，禁止虚构分类及项目楼层。

**发布结果**：[PR #13](https://github.com/mikidaren/TOMOAI/pull/13) 已 squash-merge main `19fffd80cfae4796410ac63eb00b6f2afa77b19c`；exact-head [CI 50899515667](https://github.com/mikidaren/TOMOAI/actions/runs/50899515667) Linux/Windows 均全绿。

## M12 · 同一 CAD 概念体的真实 IFC4 交换

- Rust `concept_export_plan` 复用原始来源→矩形→原生 typed batch，不新造 IFC 内核。只允许隔离概念 scope，原生 STEP AP214/AP242 或 IFC4 参数；现有建筑 BIM、篡改候选/来源/假设拒绝。计划与实际执行/独立验收状态分开，来源身份只是字节绑定；源建筑标题、作者和日期未知。
- 真实A0 10×8m、明确测试假设3m的实际 Rust plan → pinned native CLI export→strict import→geometry checkpoint→complete takeoff→re-export；原文件 no-clobber 拒绝。仅一个 IfcBuildingElementProxy/NOTDEFINED，IFC schema 要求的合成项目/场地/建筑/楼层容器明示非现实，稳定ID只在隔离夹具，不可联邦；无墙、板、开洞、材料、图层、工程量、作者归属。
- IfcOpenShell0.8.3 对实际导出及重导两份 IFC4 **schema/EXPRESS 0错误**，各88引用 resolve、SI identity placement、真实闭合8V/12E/6F有向精确几何；V240m³/A268m²，冷回读 native 8顶点/12 line master/6平面回路/24 reciprocal coedges同形，**BodyId 重建、文件不逐字节同**。底层bundle保留可支持语义，提取checkpoint仅几何。并非实际建筑/全IFC/MVD/IDS。[实际产物](../benchmarks/results/cad-concept-ifc/)。
- [交付状态与技术路径](IFC-EXCHANGE-REVIEW.md) 和 [OpenBIM概念范围](OPENBIM-CONCEPT-SCOPE.md) 核对 buildingSMART 与产品官方来源；记录下一步目标profile协商、证据侧车、IDS与几何各验收。未安装/实测竞品或真实产品 UI。
- 本地实跑默认Rust **221/221**，全部feature **223/223**，8/24另列opt-in；真实Rust→native IFC循环1/1（1.57s）、IfcOpenShell独立2/2。其余项目未重跑真实WASM/桌面。下一轮 M13 回到用户 OSM 场地愿望：只按真实已选来源清点标签、缺高度、缺关系成员及实际可构造轮廓，不猜测地形或层高。

**发布结果**：[PR #14](https://github.com/mikidaren/TOMOAI/pull/14) 已 squash-merge main `78d939ea30e5856f6443a318e00ee7c6f4d7aefa`；exact-head [CI 50900329557](https://github.com/mikidaren/TOMOAI/actions/runs/50900329557) Linux/Windows 每步通过。

## M13 · 真实 OSM 地块审阅与轮廓、闭体/交换分列

- 独立原始553,246B和冻结子集50,722B实际核验；306保留节点/way/关系的坐标、版本和顺序匹配原始，关系18259739的 inner way1331659732 原始响应也缺，不是裁剪引入。32建筑记录 1条原始height、2条仅levels、29均缺；5051212 v26 原始56标签不是地面或实测；其它已知 associatedStreet 关系不能被误当孔或部件。
- 纯Rust版本化 `osm-site-review` / `tomoai_osm_site_review`：原始UTF-8、双证据中的实际来源字节SHA和明示ID/版本，保留完整快照及关系遗漏，仅一条下一步问题。观察tag与实高分开，拒绝旧版本、混入关系/仅外环替代、重复、伪造来源；实跑真实CLI和MCP结果相等，原64KiB不变，无在线查询、地面推定或执行。
- [真实2D原生轮廓](../benchmarks/results/osm-closed-outline/) way154572519 v2 全4原序且位于AOI，独立PROJ+1/1024m格 max 0.460mm；实际闭合 degree-1 参考曲线1、0 solids，全部控制点与闭合原生档逐位保持，面积8.9100723m²、工作面0非地面、不猜高度。独立隔离夹具，不宣称Rust联网或当前产品按键已接。
- [真实凸轮廓交换拒绝](../benchmarks/results/osm-convex-step-refusal/) way154572329 v1 全10原序，原投影/量化各80严格半空间通过、max0.470mm；显式3m测试假设实际原生20V/30E/12F闭体，V161.675354m³/A203.812232m²。AP214/AP242真拒绝、无STEP/FreeCAD。20项所拥有顶点的 binary64 法向精确点积非零（max4.6621e−17m），0非拥有点违反半空间；明确是STEP证书边界不是非凸。不改内核、不替换形状。
- [OSM实际产品UX](OSM-SITE-UX.md) 与[接入卡](OSM-WISH-REVIEW.md)区分HTML瓦片、数据、地形/单位、用户高度假设、授权和署名。默认保留概念轮廓；不宣传完整城市或实时OSM下载。
- 本地实跑默认 **225/225**、全部feature **227/227**（8/24另列opt-in），真实OSM selection4/4、实际小型 CLI/MCP件包含其内；独立native 2D与10节点3D真实另行验证，STEP未绿故不当全链通过。下一轮M14打包层Rust嵌入、真实消费者和选择版本失效测试，不换当前TOMO3D工作。

**发布结果**：[PR #15](https://github.com/mikidaren/TOMOAI/pull/15) 已 squash-merge main `85c8a11a655ed88a4f16b2b8cb94af0b23486833`；exact-head [CI 50901329610](https://github.com/mikidaren/TOMOAI/actions/runs/50901329610) Linux/Windows 均全绿。

## M14 · 可直接嵌入的只读 Rust 入口

- `host_readonly_review` 复用统一 Ask、现有 CAD/OSM 审阅，仅匹配的 goal 读取对应已选原始资料。opaque 进程内显示戳绑定实际宿主提供的 session/document/revision/selection/plane 与原始字节、两类来源和有序选择，改变则拒绝刷新；同字节更换 OSM 收据声明也拒绝。声明不等于认证；调用方必须真实取得一份一致 host snapshot，不能从 UI JSON 伪造。无模型/网络/执行/写入。
- 实际公共 CAD/OSM 独立门禁 3/3：提问或明确高度只改变卡片；缺/旧/交叉戳、过期文档版本或选择、源字节篡改拒；已有本地提案、澄清、拒绝和未知路径完全不读坏来源。不是实际 Tauri 选集联调。
- [实际独立 Cargo 消费](../benchmarks/results/rust-host-embedding/) default features off、真实 path dependency 3/3 与真实 CLI 语义一致。每路每入口真实12次冷进程共72次计时，debug0/未刷新OS缓存、不是产品时间；原生最小 Linux launcher 校准 /bin/true 384KiB。p50 嵌入/CLI：普通52.67/49.64ms，CAD90.54/104.62ms，OSM57.26/15.24ms（CLI仅证据审阅，Ask另验不计时）。maxRSS对应7404/8620、9840/13044、8056/7304 KiB，不能宣称普遍或等工作量加速。
- [TOMO3D只读接入指南](RUST-EMBEDDING.md) 核对主线 a401dfc4 真实 Tauri registry、共享 owner 和 panel 入口；选集变化不必升级内核revision，App 捕获和返回都要核对对象引用/opaque 世代，旧写入mesh、模型/云、随意选择 ID 不回退；未改 TOMO3D/未实际桌面联调。[论文006](../论文/006-首次可用草案与澄清成本.md) 拟比较同内核首次可用计划与真实草案，明确未实测招募。
- 本地实跑默认Rust **228/228**、全部feature **230/230**（8/24另列opt-in）；独立消费者真实路径 3/3；下一批只处理当前 CAD 概念高度的一句自然答复，保留来源和确认边界。

**发布结果**：[PR #16](https://github.com/mikidaren/TOMOAI/pull/16) 已 squash-merge main `97ea0bf13b312d50615348d8425737dcd72e3dff`；exact-head [CI 50902272702](https://github.com/mikidaren/TOMOAI/actions/runs/50902272702) Linux/Windows 全绿。

## M15 · 概念高度自然答复，只读问答

- Rust 只接受当前一题的完整米/毫米数值、窄自然句或“只保留轮廓”；无单位、含糊/复合/提交、超限与需舍入拒绝。3.001m可稳定解析3001mm概念值，不等于当前原生米制 binary64 支持建模。
- `CadHeightConversation` 复用真实来源/选区 stamp，以宿主进程单槽/单调问题ID实现显示→回答。先检查当前文档/选区/来源和同戳再解析；真实 report仅换一字节空白、重算合法sha仍使旧问题失效；旧ID不能清新问题，缺/过期/取消/已消耗不执行，非法答复可更正当前题。无实际预览、模型、权限或持久会话承诺。
- [真外部 Rust 消费者](../benchmarks/results/cad-height-dialogue/) 用公共原图 A0 实际 begin/answer，3米/2.5m得到3000/2500mm typed card；仅轮廓、复合“替我提交”、过期三类均 **0 native调用**。独立实验才将正例映射到隔离原生体，native apply/takeoff/AP214/AP242 8/8，FreeCAD1.0 4/4闭体，500/500探针；V240/200m³、A268/250m²，STEP同先前两测试体字节SHA。独立浮点质心≤8.88e−16m差异留原始，沿用 1e−9m 外验阈值，无几何修改。
- [顾客文案与真实App验收待办](CAD-HEIGHT-REPLY.md)；所有高度为测试假设，不是建筑实高/真实用户同意，未改任何现有项目或 TOMO3D，实际桌面未接。默认纯Rust核心。
- 最终本地实跑默认 **235/235**、全部feature **237/237**（8/24另列opt-in）；后续只推进受限二轴柱网独立约束/真实体量对照，不以概念几何声称结构安全。

## HST5 · Frozen source STEP boundary recheck (2026-12-22)

- TOMO3D #866 merged `bdb7014`, exact-head Windows CI green. Separate real locally compiled native candidate (upstream #866 plus unmerged HST1 read-only host-context slice; no further STEP edits) re-exported both frozen source cases with identical original checkpoint bytes.
- AP214/AP242 **4/4** real single valid closed solids in FreeCAD 1.0; complete original 35/10 edge-and-rail sets, 18 actual material probes, native cold re-export byte-identical for all four, raw original/cold canonical body archives also identical. Nonconvex sample volume 186386.3370819092m³; convex sample 161.67535400390628m³. Original refusal receipts remain historical, not erased.
- [Independent recheck and reproducible runner](../benchmarks/results/hst5-osm-step/README.md). This resolves the previously observed STEP choke point for the two exact source-bound concept shapes only. No live desktop or actual building/terrain claim. HST1–HST4 remain pending; M16 separate unmerged work is preserved.

## HST1 · Explicit Rust host context consumer (2026-12-22)

- Verified an actual isolated TOMO3D candidate CLI and stdio MCP against the same frozen Marseille native input. Both reports decode to the same versioned typed data; source bytes unchanged. [Actual receipt](../benchmarks/results/hst1-host-context/README.md). The upstream host-context candidate is not yet part of released TOMO3D.
- Rust consumer requires exact scope/version, valid ordered entity IDs, safe counters, metres, coherent kernel-only visibility/locks and source unit mapping, mandatory unknowns, strict JSON named maps/duplicates, matching MCP RPC ID and identical text/structured result. It cannot instantiate a live HostPort selection or authorize writes, and equal revision alone is not checkpoint identity.
- Default suite **239/239** passed (8 opt-ins not run); all features **241/241** passed (24 opt-ins not run), including actual frozen native CLI/MCP response decoding. The source all-feature test did not invoke a live desktop or provider.
- Upstream local candidate tested 3318 workspace tests, independent standalone Rust Native/Node WASM four identical 926-byte reports; exact-head Windows PR and actual UI adapter still pending. HST2–4 separate in progress.

## HST4 · Source evidence crosslink (local candidate, 2026-12-22)

- [Actual source audit](../benchmarks/results/hst4-dxf-source-audit/README.md) from unmerged TOMO3D candidate: independent ezdxf 1.4.5 found 0 errors/0 fixes, validated 15 model-space attributed INSERT sequences, 21 exact-traversal annotations and original source identities. New native v1 report exactly matches original SHA and keeps 67 omissions, 442 curves. No native full CAD import.
- Rust crosslink requires declared digests of all three exact input byte streams (DXF, old exact diagnostic and new source audit). It checks source length/units/omission accounting, physical handle+line references, sequence adjacency, exact attribute group1 text and annotation raw groups, original ordered occurrence ordinals/handles/effective layer. Rehashed forged source position or mutated original rejected. Byte matching is not a signature or permission; no semantic elevation reconstruction, no model write or real UI.
- Actual default suite **241/241** passed (8 opt-ins not run); all features **243/243** passed (24 opt-ins not run). Source-audit native and product persistence integration remains separate.

### HST4 coverage guard follow-up

- Root model-space attributed INSERT coverage is independently enumerated from raw DXF ENTITIES, and annotation coverage is checked against the exact traversal report's model-space annotation ordinals. Plain block/tag/layer names, raw owner and group1 values must agree; escaped name handling outside this profile is refused. Typed annotation semantics are not independently certified and the exact traversal is not the entire drawing.
- Deleted rows and forged raw metadata with recomputed caller-declared audit hashes now refuse. Actual source still 15 roots / 21 exact-traversal annotations, 67 omissions, 442 curves. Default Rust **242/242**, all features **244/244**; opt-ins unchanged, no write or full import.
## HST3 · Original dimensional W1/W2 native witness (local candidate)

- Reused merged TOMO3D #868 whole-mm native cut/move. Actual original dimensional W0 plus W1 peer, W1 +600mm and W2 +6000mm branched from the same immutable checkpoint. W1 preserved raw peer and topology IDs, x1800–3300/z900–2400mm; cold Undo/Redo raw body bytes exact. W2 exact expected overrun 700mm; actual refuses/no output, original unchanged, native reason generic.
- Actual independent FreeCAD native-archive reconstruction 2/2 valid closed solids with 90/90 material probes, V5.31m³/A58.94m². **Actual four STEP before/after exports refused**, no STEP readback. [Proof](../benchmarks/results/hst3-original-opening/README.md); no silent precision fallback, not dyadic substitute. Durable business relationship, selected live document, and confirmation remain separate gates.
- TOMOAI typed W1/W2 natural-language intents now independently match the actual isolated native mm command or explicit 700mm conflict from the same raw body coordinates and source digest. Proposal remains non-executable, requires native prepare; no live incarnation/permission. Actual body-local scope restricted to identity origin and axes; no claim that full B-Rep/semantic authenticity is established by this decoder.
- Actual full local default **244/244**, all-feature **246/246**, opt-ins 8/24 separate; source hash/missing shell/translated origin/wrong rim and W2 tangent fail/refuse without claiming live authorization.

## HST4 · Reviewed native source-bound v2 consumer (2026-12-22)

- Reused the real candidate native v2 reviewed-partial bundle on the unchanged
  CC0 86,949-byte house drawing; actual independent ezdxf 1.4.5 audit 0/0. The
  full bundle SHA-256 `3a308f3a5a9065e0ad3a3261d5f87bae4785591e746b1f988f33438ab559c285`
  was reproduced byte-for-byte by the composed native candidate.
- Native actual 441 distinct curves (438 line, 3 circle); 67 exact source
  omissions, 1 additional ellipse session omission, distinct ledgers.
  441 bidirectional occurrence IDs, raw physical source lines, handles,
  effective layers, authored INSERT path and exact line/circle geometry
  certified against supplied reports. No producer authentication, full
  drawing, annotation semantics or excluded-block contents claim.
- [Frozen evidence delta](../benchmarks/results/hst4-reviewed-v2/README.md)
  reconstructs the entire original native producer bytes using already
  versioned source and reports. Tests refuse invalid original bytes,
  missing fragments, changed source/parent handles, changed native geometry
  and prior-schema packets even after rehashing. Actual external artifact
  tests 2/2; default Rust 246/246 and all-feature 248/248, opt-ins 10/26
  separate. No automatic import or live CAD write permission.
- HST1 TOMO3D explicit Rust/CLI/MCP context [#872](https://github.com/mikidaren/OpenRhino-RS/pull/872)
  merged; HST2 native isolated durable dependent draft [#873](https://github.com/mikidaren/OpenRhino-RS/pull/873)
  Ready at exact head aafd45d, local Rust 3337 pass, Windows gate pending at
  this checkpoint. HST4 native v2 is still local; do not advertise release
  until its exact-head CI passes. Persistent semantic components and live
  host confirmation remain distinct work.

## HST2 · Actual isolated durable status review (2026-12-22)

- TOMO3D [#873](https://github.com/mikidaren/OpenRhino-RS/pull/873) merged
  `266635c` after 3337 local Rust passes, exact-head Windows CI success,
  shared native/WASM byte parity and independent FreeCAD STEP readback.
  Isolated local immutable slot only; no active project or power-loss claim.
- [Native status evidence](../benchmarks/results/hst2-native-status/README.md)
  records the actual one-edit wall/window/slab terminal and a real
  marker-only status query. The separate actual process interruption also
  returned the identical unknown status. Frozen default tests validate raw
  byte linkage, history prefixes, changed IDs, protected native peer and
  no retry on unknown. Display guidance is query-only, inspect isolated
  artifact, or inspect refusal; no automatic replay or live authority.
- Default Rust 249/249, all-features 251/251; opt-ins 10/26 separately.
  Prior HST4 TOMOAI consumer #23 merged `f074f577` with exact-head Linux
  and Windows green. Native reviewed source-bundle #874 awaits its exact
  Windows gate. Native relationship and actual desktop adapter remain
  distinct work.

## HST3 · Authored isolated component archive identity review (2026-12-22)

- TOMO3D [#875](https://github.com/mikidaren/OpenRhino-RS/pull/875) Ready
  at exact head e677599; local Rust 3346 tests passed. Native isolated
  archive keeps explicit authored wall opening and 5×3 native copied
  column-grid relations, stable 16 bodies, one native edit per movement,
  cold undo/redo; independently verified 60/60 column STEP cases, 180/180
  probes, plus two original wall native archive reconstructions (90 probes).
  Wall STEP remains a separate exact-exchange follow-up. Windows CI pending.
- [Actual status witness](../benchmarks/results/hst3-component-review/README.md)
  distinguishes the pinned raw report from a bound actual archive. Default
  tests validate the actual 16-body report; opt-in actual archive binds
  owner UUIDs, active kernel IDs, the two wall faces/rims and 15 grid cells.
  Both targeted tests 1/1 passed, default full 250/250, all-feature 252/252;
  opt-ins 11/27 respectively.
- The review is source/archive identity consistency only. No live
  selection, shared authoritative head, request deduplication, independent
  geometry replay or automatic editor permission is implied. Future action
  requires actual native prepare and trusted owner confirmation.

## HST4 · Raw occurrence ancestry and physical block evidence (2026-12-22)

- Native v2 source evidence [TOMO3D #874](https://github.com/mikidaren/OpenRhino-RS/pull/874)
  merged `57e33d2`, exact-head Windows CI green, 3342 local Rust pass,
  four native/WASM source packets byte-identical. TOMOAI source review #23
  merged `f074f577`.
- Independent Rust source scan now verifies the actual physical line,
  handle, source kind, model-space root, every ordered INSERT target and
  containing raw BLOCK, and effective layer including inherited layer 0.
  All 441 native admitted fragment bindings match the real frozen source.
  Each explicitly reported excluded block also matches its physical
  declaration set (111 rows across 17 blocks); no independent geometric
  certification or arbitrary whole-drawing completeness claim.
- Frozen default test rejects source identity forgery even when both
  supplied reports are consistently repinned and rejects a removed excluded
  block declaration set. Actual supplied native fixture opt-ins 2/2;
  full default 250/250, all-feature 252/252; opt-ins 11/27 separate.
- HST3 native relation review TOMOAI #25 merged `07ff3c47`, Linux and
  Windows exact-head CI green; native #875 remains pending at checkpoint.
  [Research note 007](../论文/007-建筑意图事务的分层证据与跨格式一致性.md)
  records measured engineering failure modes and initial primary-source
  literature, explicitly not a proven academic gap.

## HST1–HST4 · TOMOAI native-review product transport (2026-12-22)

- 本仓 native-review CLI stdin 与小包 MCP tomoai_review_native_evidence
  复用已绑定的 native 证据消费者呈现中文状态与唯一下一步审阅动作：
  显式报告（不是实时内核选区）、隔离终局、Unknown 仅查原请求、拒绝、
  构件报告/原档绑定、局部 CAD 来源证据。无联网、任意路径读取、模型调用、
  CAD 执行、自动重发或授权。大包 CLI 总编码上限 32MiB 且各材料另有限额，
  MCP 完整编码帧上限 64KiB；真实大 DXF 包 CLI 正例、MCP 超限拒绝已实跑。
- 真实子进程新增默认 4/4 + 原 CLI 13/13；实际原生组件全档可选 CLI
  测试 1/1。真实零位移请求由 native 请求槽明确拒绝，无编辑和重试，
  区别于之前真实中断无终局。全量 Rust **254/254**、all-features **256/256**，
  opt-in 12/28 单独，不冒称为已跑。
- Native #875 构件档案已合入 241c025，3346 本地门禁及 exact Windows 绿。
  #876 原始单矩形窗洞标准毫米 STEP exchange Ready，3347/3347 本地测试、
  真实 FreeCAD AP214/AP242 6/6（W0 前/后、真实 W1 置位件）、270 材料探针，
  冷 STEP 逐字节再导出 + 再 mm 编辑结构通过；原始 native 原档仍有 14 处
  signed-zero 表示差，明确不是原生 archive byte identity。Native/WASM
  四路 443302 B 相同。#876 exact Windows CI 等待。
- HST4 raw physical source binding #26 已合入 a44a972，双平台 CI 绿；
  来源身份/祖先链不等于导入资格或几何生成证明。当前受限 plain-name /
  canonical-handle carrier 对其他编码、BOM、补零句柄可能显式拒绝，不宣称
  全 DXF、外链、数组与 layout-block 的任意组合已验证。详见宿主接线缺口。

## HST1–HST5 · 本轮收官与下一阶段验收入口（2026-12-22）

- 最后两项已按 exact-head CI 逐一 squash：TOMO3D [#876](https://github.com/mikidaren/OpenRhino-RS/pull/876) → 9bc597b6a7b98226555469aa8611b0db8fc4a3b9，TOMOAI [#27](https://github.com/mikidaren/TOMOAI/pull/27) → e26cdf14acfd7da2d6eda46a4c8bef611df233bf。两仓 main 已核对；此前章节中的「待 CI」为当时历史记录。
- HST 专项已合入本仓 #18–27、TOMO3D #872–876，并复用已合入 #866/#868。TOMO3D 实际纯 Rust 全量 3347/3347；本仓默认 254/254、all-features 256/256。CI 的适用步骤全绿；TOMO3D path-aware frontend 步骤跳过，不冒称已跑。
- 本仓另外复核 27/28 all-feature opt-in 真用例，全部通过：此前固定 L2 实际产品 WASM 16/16（Node 24.24.0，342.55s）；原生实际库/FreeCAD/源文件/关系档 4/4；固定 debug CLI 4/4；固定 release CLI 名义体 1/1、OSM 拓扑 1/1；绑定真实构件档案 CLI 1/1。旧固定版 OSM 全 STEP 1 项未重新执行，已由 HST5 新版真实 4/4 STEP 验证覆盖其旧阻塞，不能称旧用例通过。非当前实时桌面 WASM 证据。
- HST1 上下文、HST2 隔离单槽原子草稿与终局、HST3 固定构件关系/原毫米洞口与柱网、HST4 真实来源局部 CAD、HST5 凸/非凸来源概念棱柱证书均已交付受限原生切片。HST3 柱网 60/60 STEP + 180 探针，窗洞及置位原档 6/6 STEP + 270 探针；窗洞冷 STEP 字节一致，原始原生档案的 14 处 signed-zero 表示不同仍明确保留。
- **产品门禁仍未完成**：实际桌面 owner/文档 incarnation/用户选择与 CPlane、渲染可见预览和可信确认、当前项目唯一共享 head 与持久事务、完整图纸/场地及真实建筑自动复原。下一阶段优先通过真实界面柱阵列→预览→确认→一次 Undo/Redo→保存重开；不要把 CLI/MCP 只读审阅或隔离测试当成用户工程写入。见 [真实宿主接线责任](HOST-INTEGRATION-GAPS.md)。

## 四类许愿式建模真实回放 · 2026-12-22

- 使用冻结的公开来源与当前隔离 CLI 实跑：名义包络 135×24×56 m；实际 CC0 DXF 441 条可导入曲线（438 Line、3 Circle），67 条来源记录及 1 个会话片段被排除，严格导入拒绝；选择 A0 矩形与显式 3 m 假设产生 10×8×3 m 概念体；柱网 8 根、8→6 m 间距条件对照；OSM 35 节点已知标签高度 56 m 的单栋平底概念体。16 根柱、3 个概念体双协议合计 22 份 STEP 由 FreeCAD 1.0 实际回读为闭体。原始来源不足之处未补造。未实现完整自动检索、房间重建、任意设计优化、整区白模或真实桌面事务。
- 新 CLI `tomoai prepare-isolated` 从 stdin 接受严格 JSON（2 MiB）；MCP `tomoai_prepare_isolated_draft` 仍遵守 64 KiB 帧预算。入口统一复用四类既有候选绑定/优化器，输出 `batch`（仅前三类、新隔离档、revision 0）或意图（优化、不造源 ID），无 CAD 调用或执行授权。OSM 实际来源字节、way 版本、节点序列、标签高度与报告必须相符；投影值本身不是独立测绘认证。
- 入口全量默认 Rust 259 项、all-features 261 项均通过；分别 12 / 28 opt-in 忽略，未将这些用例计入本次通过数。真实样例 CLI + MCP 5 组新门禁。合入前仍需 exact-head Linux/Windows。后续：真实用户文件与桌面预览/确认接线仍是产品主要能力边界。

## 参考图驱动建筑精细组装 · 2026-12-22

用户明确将马赛公寓外观参考图（架空层、凹格立面、彩板、屋顶设备）作为真实产品验收方向，而非之前方盒名义包络。已完成来源事实与图像估算分离的通用构件组装入口：

- `tomoai prepare-assembly` (stdin, 2 MiB) 与只读 MCP `tomoai_prepare_architectural_assembly` (64 KiB 请求帧)。输入为闭合命名 JSON 的 claims/families，125 mm 精确坐标网格，独立 Box 与正交拉伸梯形棱柱；1–2 轴确定性重复、持久隔离构件键、最多 1024 体，每包 128 命令，阶段 revision 链。只产批次候选，无主工程绑定、写入授权、自动检索或执行。多包不是单事务；外观仅为展示提示，非原生材质。
- 实际私有参考回放生成 V4 隔离原生档：410 个可编辑实体，其中 34 梯形架空柱、196 立面框架、60 彩色面板、40 玻璃带、38 板件、23 阳台栏板、9 墙段、9 屋顶构件、1 核区示意。4 个原生批次逐个实际冷读，最终 revision 410。根据同一主档几何生成透视、正面和端面视图（显示光栅，不冒充原生材质或实景）。
- 独立 FreeCAD 1.0.0 实际读回 410 个原生抽取 B-Rep 分别导出的 AP214/AP242，820/820 为有效闭体，逐件体积与世界坐标包围盒吻合；完整主档留存，逐体交换有 SHA256 链。原生 CLI STEP 与预览 64 体边界仍未提升，故交换按实际主档逐体抽取，不误称原生整模 STEP。
- 权威资料：FLC 135×24×56 为名义包络；当地居民协会 137.18×24.41×56、34 柱；DOCOMOMO 17 门架、8.38 m 间距；项目建筑师 Wogenscky 1950 原文 DOI 10.4995/lc.2021.16219 给 3.66 m 标准房间宽、4.80 m 双高、2.26 m 普通净高及 18 板层。当前 137×24.375、8.375 m 柱距、2.75 m 示意层距、局部错层挑空和女儿墙 56 m 均为明确的模型假设，不是实测。屋顶构筑本身高度另估计。时代版本、户型细节、精确轴网、材料、完整三维调查仍未知；不得宣称完成真实建筑复原。
- 下一门禁：真实平剖/标准 E2 户型证据、分体几何与外部轮廓更精细对位、通用多层建筑语义和用户原始需求自主规划、真实桌面宿主体验。单图外观相似度及闭体验证不等于建筑调查准确度。参考图不入仓、不再分发。
- V4 全量独立探针：8/8（地面通行空隙、柱内、立面凹位、框材、退后玻璃、少一层板的挑空、保留板、女儿墙）；对实际主档单根窗框 Move 125mm，409 同伴原生 archive 原字节不变；冷 Undo/Redo 分别恢复全部实体原字节。FreeCAD 独立组合导出 STEP 后再次读得 410 闭体，并独立保存重开 FCStd 的 410 原生来源标识。组合是外部写出，不是 TOMO3D 原生多体 STEP。用户私聊交付完整原生档、双格式逐体 STEP、外部组合和测量凭据。默认 Rust 262/262、all-features 264/264；分别 12/28 opt-in 忽略，不虚报；exact-head CI 等待。

### 标准复式剖切样段 · 来源标称整数毫米
- 新 `tomoai.arch-assembly/2` 需显式 `coordinate_policy: integer_mm_to_binary64_m`，整数毫米坐标边界保持 ±1e9 mm，单次 f64 米制转换绝对误差上界 1e-10 m；不是测绘误差或浮点精确十进制表示。旧 /1 仍只允许 125 mm 网格，410 体 V4 原请求经两版本得到整个计划逐字节相同。
- 基于 Wogenscky 原文（DOI 10.4995/lc.2021.16219，印刷 195–198 页）及居民协会的标准基本单元尺寸，实际单独生成 48 个可编辑原生构件（剖切样段，不是 E2 实测档）。真实楼梯开口、楼梯分件、上下两层、长向通高、栏杆与 loggia，内部分割/踏步/厚度仍为明确概念假设。FreeCAD 1.0 96/96 AP214/AP242 回读有效闭体，独立测量玻璃宽 3.66 m、高 4.80 m、客厅净高 4.80 m、上层净高 2.26 m、基础长度 20.95 m。外部模型仍未据此批量填充未经核实的住宅单元。来源真实数值不等于整套住房已测。未验证楼梯法规、承载、材料及整楼真实户型。
- 本地默认 263/263、all-features 265/265，12/28 opt-in 忽略；待 exact-head CI。下一步对照档案精细定位，优先修复大场景原生全体预览和明确选体 STEP。

### 真实公开高程 → TOMOAI 内部自动屋面候选

用户明确指出 V4 仍未体现自主建模：其构件参数最初由人/代理组织，TOMOAI 只校验编译，不能宣称自主理解参考图。本增量是可验证的内部证据算法，而不是手填屋顶体块或写死马赛特例。

- 实际下载 IGN 官方 WMS MNS/MNT/MNH numeric GeoTIFF 3 × 1,399,921 bytes，HTTP 200，0.5m 587×596，Lambert93/IGN69，实际瓦片 0894-6244（采集窗口 2021-06-26 至 2021-10-17）；来源 Licence Ouverte 2.0。另使用已有 OSM way 5051212 v26（ODbL，© OSM contributors）。独立 GDAL 3.10.3 + PROJ 坐标预处理（不是产品自主网络/影像读入）。原始源 SHA、派生规则及可复现 grid 见 benchmarks/wish/ign-roof-grid。
- `tomoai review-roof-grid` 与低于 MCP 帧限制的 `tomoai_review_roof_grid`：真实有界 4 邻域连通分组、可配置高程分带和最小斑块，合并相同连续行区段为无重叠矩形，逐格保留已选采样域；模型仅为以斑块中位高程从观察区全局中位面拉伸的条件候选。超矩形上限返回完整证据而不静默裁减；没有来源内容认证、用途识别、模型调用或写入权限。
- 真实 285×55 0.5m 派生格：内区 10,715 采样格，底面中位 64.630m IGN69，17 斑块、3,089 候选格、371 小斑块格显式排除，214 个不相交平面覆盖矩形候选。TOMOAI 内部算法直接发出装配计划，两次原生冷 CLI 执行 214 个可编辑独立实体。最高斑块中位 81.929m，最高采样 82.375m，表面高差分别 17.299/17.745m；不把突出物称为已识别设备，不作精准结构复原。独立 FreeCAD 1.0.0 对全部 214×AP214/AP242 的 **428/428** 精确体读回有效闭体、体积及世界包围盒通过。采样高程本身为数据精度，不是 B-Rep 实测结构。
- 公开源数据年代与用户参考图未核实一致，屋顶候选独立保持本地坐标方向/基准关系，未静默叠到 V4 假设标高。主体外观、真实平立剖、户型、视觉识别、自动来源搜集与可授权模型阶段的缺口持续保留。
- 本增量默认 266/266、all-features 268/268，12/28 opt-in 未跑。新增真实源网格的全斑块覆盖/连通分带、矩形不重叠、CLI/MCP 等价、缺值/非法源及超预算拒绝的实际行为测试。待 exact-head Linux/Windows CI。

### 用户参考图立面观察 → 原生凹窗候选

- `review-facade` CLI 与小包 MCP `tomoai_review_facade`：受限 RGB 像素（原始脱敏/私有上传图片不入仓）及 SHA256、明确人工四角平面估计、已声明建筑尺度/退深。Rust 直接计算透视校正、暗区/彩区连通域、局部亮度对比；可显式选择基于可见活跃区、边缘自相关基本周期及横向带的规则化候选。局部图像支持不足的重复格默认不生成，只有另行显式允许时进入概念假设，不能称观测窗或真实实测。结构框在图像候选洞口的 complement 分件原生 Box，候选窗后另有填充体；相邻楼板/墙体对洞口的侵入尚须全场景校验。原 PNG 未由 Rust 解码/验证，RGB SHA 内部校验，角点由人指定，未实现视觉模型调用。
- 用户图2实际 RGB（未入仓）：直接分割 V6、局部对比 V7 真实原生草稿分别 890、1198 体，但仍存在合并/漏窗、端窗周边冲突，**不计作图2已还原**。周期性规则实跑长面活跃 673px、基本节距23px（46px 强谐波）、14水平带；短面活跃200px、节距40px、18水平带。低支持重复格分别18/1，默认拒绝。两视窗格候选不是施工图，也不是自动识别楼层。对比 V4 手填参数、V5 当代 IGN 屋面叠合与用户图2不同年代/基准，不合并宣称已验收。
- 本次默认 Rust 269/269、all-features 271/271，12/28 opt-in 未跑；真实 CLI 行为测、形态规则校验、空洞 complement 几何参数、源哈希/退化校准/可见格过拟合拒绝。等待 exact-head 双平台 CI。下一阶段将用户自然提示直接连接证据观察、结构语义/全场净空约束、隔离宿主真实生成与量测，不再让人写 family 表；实际 provider/桌面仍待真实联调。

### 实际参考重建会话：自然语句 → 证据组件规划 → 隔离原生执行 → 空域验证

- 用户要求最终面向真实 TOMOAI app：一句提示，不由 Astra 手工填构件。新增 `plan-reference` 与 `tomoai_plan_reference_session`（小包）复用 ask 已识别 reference route，修正“建成/做成”常见表达；无证据时明确 `needs_evidence_adapter`，有供给的结构、两张可见立面及屋顶来源观察时由 Rust 自行编排结构族、图像候选、屋面算法并产生明确隔离批次。模型/来源不提供 native commands 或任意执行文本。正交立面保留窗前退缩，楼板主动避让，同时拒收相邻立面冲突；未知背部、真实室内与结构仍未解决。
- `run-reference-isolated --native-cli ABS --native-sha256 SHA --out NEW_ABS_DIR` 为明确本地 operator 调用（非 MCP 写工具），stdin 为提示+来源观察。每次只运行固定 pin 的 TOMO3D 原生 CLI kernel apply（无 shell/模型路径），新隔离目录不覆盖，阶段超时不盲重试，冷归档检查 live IDs、体拓扑、revision、之前构件原始 SHA 不变；最终以真实世界 bounds 检查保护退缩空域，冲突不发布 master。多批次未宣称一次事务/真实桌面确认。
- 实际以用户丰富中文原句+冻结私有参考 RGB/人工四角/来源声明结构参数/公开 2021 IGN 高程，从 TOMOAI 入口一条命令跑完 11 个批次 **1,331 个 B-Rep**。两次 pinned CLI 实际运行产生完全相同的原生 20,069,196 字节 master SHA256 9c0aeec86adbf3d05fc34e1a4ec87373e8f1a9178f451f800ff53f223aeb1924；第二次内置实际回读保护检查 477/477 候选凹窗无相交/0 可能阻挡。所有 native archive 逐体抽取的 AP214/AP242 经 FreeCAD1.0 独立 2662/2662 读回为闭体、体积/包围盒通过；FreeCAD 外部组装 STEP 冷回读 1331 闭体，FCStd 重开 1331 ID。实际 native BOQ 经大主档明确选体路线 1331/1331 complete（TOMO3D 对应增量另走 CI）。主档、可编辑外部工程、STEP、原生回执与来源限定用户已获得/继续交付。
- 分隔真实性：此次不再手工提供 family table 或几何命令，但仍手工供给高级结构观察、人工透视四角及公开源查取/格式转换。模型调用、产品网络调用均0；真实桌面未运行。2021 IGN 屋顶与未知年代用户参考图仅概念平移对齐，不能称为图2完全复原、全建筑测量或一提示独立生成。照片未写入远端。下一步是可信 host 的实际多模态/公开来源端口调用、观察-证据绑定和独立反馈迭代（非任意脚本），及独立公开多建筑盲测；待真实 app 一提示跑通，当前不宣布完成产品。
- 默认 Rust 272/272、all-features 274/274，12/28 opt-in 未运行；CLI 中 rich prompt、frame/void 参数、无 raw command/wrong binary pin 拒绝实际测试。等待 exact-head Linux/Windows CI。

### 来源绑定感知协议与一次性可信宿主接线（下一阶段）
- #34 已 exact-head Linux/Windows 通过、squash 合入 main 52f43a4778eb4089ec33d910dec986039801017d。原生大档选体 BOQ/STEP 增量另走 OpenRhino-RS #880 Windows CI。
- `prepare-reference-perception` / `review-reference-perception`：已识别目标进入原生 Rust 证据观察通道。冻结 source receipt、声明式数值和量纲角色、图/面关联、直接/周期观察模式、原始图声明及本地 RGB SHA；严格拒绝未知、冲突、错图、假命令、数值注入、陈旧 SHA、反置角点。模型只能提议校准四角和缺证；候选非实测。当前未证明来源数值真实转录，不能将 host 声明晋升为事实；本地 CLI 只验证 RGB，不验证原图解码关系，原图和 RGB 的比对与 derivation 由可信 host 实现。
- Rust host-only `reference_perception_host`：以真实 source receipt 的编码图字节长度/SHA 验证、manifest 绑定 payload/assets/backend/epoch/预算；非 JSON 可信宿主一次性批准（120s）后方可触发注入 transport trait；拒绝私图走 remote、不准暗中重试、明确模拟回执、无 provider 认证宣称。没有实际远程模型或网络实现，真实 host 的 egress/超时/视觉解码/用户 consent 仍须独立 bridge，现有回执只诚实记 host trait 调用。回包完整 RGB 只在本机使用，不能当可公开回执。
- 用实际图2原件及当地 RGB 独立核 SHA、原高层结构假设、**手工控制回复**（不是模型输出）经新 CLI 实跑两个面观察，得到 388 + 54 = 442 候选，TOMOAI 真实 plan-reference 编排 1261 个组件/10 批次/442 保护空域，仍是局部概念模型，不能等同之前 1331 体结果或真实建筑。没有外传照片、模型调用 0。候选差异来自新的程序选择 rectification 比例，不是准确率提升证明。独立验证与真实 provider/桌面仍分开。
- 本地默认 Rust 280/280、all-features 282/282（12/28 opt-in ignored）；新增 8 真行为测试含实际像素处理、scope/篡改/缺证、模拟 transport 确认/过期策略/拒绝/未知/错回包（非实机）。格式检查通过。详见 docs/REFERENCE_PROVIDER_HANDOFF.md 与 论文/004-证据驱动建筑生成与可验证迭代.md。下一门禁：真正可配置的视觉与公共来源宿主适配器、可核对来源数值 ledger、真实 model invocation/预算与独立盲测、图纸跨视图空间语义；仅内部候选或智能体代做均不宣布用户一提示完成。

### 本地视觉：真实图2自动两立面估角（不依赖外部模型）
- #35 exact-head Linux/Windows 通过、合入 TOMOAI main e221afeb3b5094560728c54968300bc608355f6e；OpenRhino-RS #880 exact-head Windows CI 通过 squash 合入 f6c5cd27b12f9e16b08b33ace879354bef2ebce1（路径限定，前端/WASM 按 CI 范围跳过；Tauri/Rust 实际绿）。#35 的本地受控手工回复验证实际 1261 个原生体、442/442 凹位保护通过，但没有独立 STEP 全量新验收，不计作自动视觉。
- `estimate-local-facade-planes` 直接读取有界 RGB 并核 SHA，用明背景暗主体跨度、两段 robust roofline、共享边缘/近水平底边梯度支持及竞争峰拒收得到两个共享边的凸四边形估计。无座标硬编码。适用范围仅为近直立、明背景、有双面屋脊及强共边的建筑图；裁切、单面、暗背景、遮挡、非直线屋顶等无法可靠拟合时拒绝。像素误差、相机姿态、实际比例与源身份未认证，无 survey 宣称。
- `review-local-reference-perception` 只接受冻结的来源声明+图/世界面对应与原 RGB，由 Rust 本地算法自动估角、完整调用同一候选审查。禁止调用方提供回复 JSON 或手写角点。该入口没有模型、网络或工程写入权限。通过两独立合成双面像素图局部坐标/共享边误差测试、全白/全暗/单面/错哈希拒收，以及真实像素窗口候选端到端合成回归。
- 图2实际私图（不入仓不外发）不再人工给四点；算法真实输出 425+72=497 候选，实际自动编排 1361 个 B-Rep、11 原生阶段。内置原生冷读 497/497 候选凹位无相交，实际 master SHA256 61f7e442a51bfb264e2ec1d52dfaf90db7c0389774ec3de73d570fb6c4c34199；最终增强竞争峰、凸性保护后实际 facade evidence 与已运行输入相同。FreeCAD1.0.0 独立实际读回每体 AP214/AP242 共 2722/2722 有效闭体，体积及世界 bounds 通过。模型源数据及原生三维展示仍不是整栋真实复原；屋面取当代 IGN 概念对齐，窗格是像素候选，内部未知。原模型、参考源未写。实际配置的多模态模型调用、产品自动获取资料与真实桌面仍未跑。
- 默认 Rust 283/283、all-features 285/285（12/28 opt-in 忽略），全量格式、实际独立 CAD 门禁通过。下一项严格逐字段尺寸证据与来源检索，有真实世界约束再绑定平面身份与尺度；本地视觉只减少人工校准，不用几何准确性替代建筑还原。

### 真实公开来源逐字段数值账本与现有建筑候选审计
- #36 exact-head Linux/Windows green、squash merge 3a173391860e42c6173333106c0d64fa6b65b557。用户已交付 1361 原生实体、497 凹位、2722 独立 STEP 回读；不把模型数量当历史还原。
- `review-reference-numeric-ledger` 以有界实际 UTF-8 文本收据 SHA/长度、可选来源推导声明、数字 byte span、单位角色及来源范围为输入。Rust 自动提取精确整数毫米与计数，双单位按打印精度交叠检查并保留近似副单位；拒收面积、体积、非整数 mm、负值、范围、角色冲突与错哈希。玻璃宽高、架空支撑高、屋顶露台标高、门架数量/间距、板层数与楼层数不混用。最近实体名只作 lexical scope 提示；住户单元 4×21m、跑道300m 不再当整体长宽，语义身份仍待宿主确认。不同版本/标高/作用域分组，冲突不平均。
- 实际公开原件：FLC 115523B、DOCOMOMO PDF29139B、协会HTML168350B、Wogenscky 历史文字 PDF（SHA79f152...），外部独立 HTMLParser/pdftotext 预处理并逐字节验证文本收据，Rust 输出33词法候选含 FLC 135×24×56m、历史137×24.50m、协会137.18×24.41m、17门架/34柱/8.38m 间距、8m架空、18板层、3.66×4.80m玻璃与2.26m净高。源版本、尺度和结构语义不强行统一。公开事实哈希、原件链接及复现方式入 benchmarks/wish/reference-numeric-ledger；未入仓受限正文或图片。
- 非马赛正控：LOC 法国国民议会阅览室实际66066B HTML，42×10×15m，138/33/49 ft 为近似换算，判明 space context 不作整楼；Barraca CC BY4.0 实际157747B面积PDF 派生文本无可支持线性整体尺寸，正确保留未知。原件公开实际 HTTP 获取由本地操作者进行，产品尚未自动联网，模型调用0。
- `audit-reference-frame-numeric-ledger` 实际重新规划上一版1361体，FLC scope 比较揭示137000 vs135000、24375 vs24000；整体56m不可直接替代54750mm屋面板起始 Z；其余结构仍未按源语义与基准绑定。不会偷偷重设几何。下一项用可追溯的 source-selected 变体和真实公共检索宿主减少人工尺寸/布局，同时保留来源冲突与原版不动。
- 默认 Rust 292/292、all-features 294/294（12/28 opt-in ignored），9 新实际行为测试通过，格式全绿。选 FLC 的实际 frame audit 共13项待核或不一致，未将其他来源跨版本静默绑定。

### 真实公共检索宿主载体（无模型/凭据，不发送完整提示）
- Rust `prepare-public-reference-discovery` 从已识别请求公开研究的中文/英文愿望选择唯一有限名字候选（模糊/私有项目、多个主体、本地模式/非参考任务拒收）；用户原文留本地。冻结短公开词、目标、语言、查询条数/响应/超时预算，明确 operator 审阅批准 exact manifest SHA 后才可执行。CLI `run-public-reference-discovery` 固定 Wikimedia zh/en/fr REST、可信操作者 pin curl 可执行文件 SHA，无 shell、无任意 URL、正常 TLS、无自动重定向/重试。不是自动 MCP 写权限，不读取密钥，不上传任何图片或工程。
- 实际马赛原愿望由 TOMOAI 内部提取“马赛公寓”，真实 HTTP200、4421B response SHA58b296…，5 个待核页面，首项馬賽公寓 ID4385426；另一次开发相同检索及最终实测均成功，不计模型调用。通过 `prepare-public-source-links` + 明确选定 ID → Rust operator `run-public-source-links`，实际第二阶段 HTTP200 523B，6 HTTPS 线索、1 HTTP 排除，含法国文化部登记域名；未自动访问任意链接，不称已核实项目或尺寸。真正独立公开中文愿望朗香教堂→ HTTP200 5候选、首项廊香教堂，证明非马赛专用。三个最终真实成功调用，额外一次开发搜索，产品真实模型调用0。基准实际证据见 benchmarks/wish/public-reference-discovery。
- 真实 app 还需由 TOMO3D host 承担选择/确认、可信来源实际下载与逐字段数值 ledger 的接线；CLI 仅可信当地 operator 模式，不能将一个 SHA 的回显等同认证用户或外部服务。百科候选不能直接晋升为建筑测量。
- #37 exact-head Linux/Windows green，squash merge ccfdf5f463832136fc43fa1885eddcdf711435fb。新公开检索默认 Rust 296/296、all-features 298/298，12/28 opt-in ignored；4 实际本地行为测试含输出字段、近邻非执行数据、重复/错页/未批准/离线拒收。真实独立 HTTP witness 不作为 CI live 网络门禁。下一项 source-selected 隔离建筑变体：实证 native world 坐标挤出125.7m处拒绝 inexact coordinate sum，同局部挤出+原生 Move 125.7m成功且 FreeCAD1.0 49.875m³有效闭体、X bounds125.7–128.7m；采用显式新体局部构造再刚体放置，不改容差、不回退旧全量。待整楼源选参及独立门禁。

### 来源选参变体：用源观察自动绑定尺寸、原生局部刚体放置
- `prepare-reference-source-variant` 输入冻结 base session SHA、实际 ledger SHA 与明确 source_id+UTF8 source SHA+number byte span+role，不接受手写 replacement 数值。长度/宽度须同源相邻具名值、非房间/功能线索，明确宿主跨源语义映射；门架数量/间距同源，上柱数对应原假设不擅改网格，左端锚点保留。实际居民协会文本 137180×24410mm + DOCOMOMO 17门架、34柱、8380mm 间距，由 Rust 从源观察重算；对比原137000×24375/8375，前后楼板与女儿墙、front宽、end面X/宽与保护区自动重新规划，左端原点固定，右端剩100mm。原 roof grid/对齐、内部层数/标高/墙厚/玻璃深、其他柱尺寸保持原概念假设。跨来源版本/测量基准未核实，不能称实测。
- 精度实证：直接125.7m世界坐标的原生 trapezoid extrude typed refusal「inexact coordinate sum」，相同局部挤出+实际原生 Move 125.7m 成功且 FreeCAD1.0 读回49.875m³、闭体、X125.7–128.7m。新增专用 `run-reference-source-variant` 将每个新建卡迪尔解析支柱局部精确构造后同阶段移动到源声明原位置；不量化/改容差/修改旧体，不把实际2条命令修饰成一条。单阶段 native revision 与 body count 分计，检查新实体实际世界 bounds、前阶段档案不变及全量候选凹位；原 legacy runner 仍按原命令，真实主档内容保持。
- 真实整楼 source-selected 隔离跑11阶段：1361实体、1395 native revision、34局部刚体移动；实际逐体 bounds 与原声明计划吻合(1e-9m数值核对)，497/497 凹位无可能相交，master SHA256 8ac41d2bde8f2ea094c4db04b0b3d9db96210c28a81fa4f5792b7f5db3d24903；原主档 SHA256 61f7e442a51bfb264e2ec1d52dfaf90db7c0389774ec3de73d570fb6c4c34199 仍原字节。逐体 AP214/AP242 2722/2722 FreeCAD1.0 读回有效闭体、体积和 bounds。全量默认299/299、all-features301/301（12/28 opt-in ignored）；新增源参照/错误角色/错误摘要/明确锚点和新体局部 Move 行为测试。无真实模型调用，无写入用户原工程，原始来源及私图不入仓。
- 下轮：真实 source search → 来源取得 → 语义对齐 → 选参候选的一条宿主会话，验证未见真实建筑/图纸，并继续优化外观还原和屋面年代对齐；当前用户只输入愿望后自主认知全部布局仍未完成。
- #38 exact-head Linux/Windows green，squash merge 334d21dfbaf49f50bcd03693e5a0ca6a43da4789；真实公共检索载体已合入。
- 同一 source-selected 原始请求第二次实际完整原生运行，11/11阶段、34 Move、1395 revision，全体 master 21,265,771 B 与第一次逐字节相同（SHA8ac41d2bde8f2ea094c4db04b0b3d9db96210c28a81fa4f5792b7f5db3d24903）。来源复核链与原主档均保留。

### 图2参考照片屋顶与2021高程版本分离
- #39 exact-head Linux/Windows CI 全绿，squash merge 42dcbbf40e30a603b44ad63dac7fcd69e8d8f63d。源选参1361体原档保持。
- 独立只读 GDAL3.10.3/PROJ 核查三实际 IGN TIFF 同 587×596、Lambert93 相同网格/仿射参数、全349852像元 MNS−MNT 与 MNH 差≤3.815e−6m；10715有效局部采样重算0差异。TIFF垂直基准未内嵌，法国大陆 IGN69 据[产品说明](https://geoservices.ign.fr/sites/default/files/2023-10/DC_LiDAR_HD_1-0_PTS.pdf#page=16)。最高82.375对屋样本中位64.630即17.745m；≥17m连续226局部格/224源像元，不是孤点，未知用途，不能因照片不同删原数据。历史56m资料含露台标高含义；图2日期未知，不能断言后加建。
- `review-local-roof-silhouette` 真实用同一自动双面屋脊、左右背景中位色、横向窄线过滤、阈值+基线扰动稳定性、与基线连通、逆平面投影，提取 above-ridge 可见凸体。真实图2恰2组、60细像素未成体；实际镜像回变换 bbox 一致。可见像素高区间约14.48–18.48 / 20.63–24.63 px；投影区间只是一种局部图面估计，不能认证物理深度/位置/高度或完整屋面，原图私有不入仓。
- `prepare-reference-roof-variant` / `run-reference-visual-roof-variant` 从已冻结采样屋顶候选分离图2概念版，明确4m进深、3.5m退线及面内投影高度代理（再加假设女儿墙）的矩形体；无混用、无覆写旧2021原档，未知背部不捏造。真实重新生成1149原生体/1183revision/34 Move；对实际旧原生档逐体 SHA 比对，**1147非屋顶原生 archive 逐字节全同**，仅在新分支+2概念屋顶体，旧214源采样体仍在原模型。497凹位实际 world bounds 全清，2298/2298 AP214/AP242 FreeCAD1.0 独立有效闭体体积/bounds，master SHA0482a331b3b38fb2915bf3c8ba07e304c8d5cb86372731f46a3e622ac04319b2。用户图2时代、屋顶用途、隐藏构造均未认证；源选择和所有未知仍标明。
- 独立显示试验从实际 native 档六自动像素角和声明外壳世界坐标拟合射影投影视图，最大拟合残差0.166px；只作可视对齐（不是独立建筑准确度或物理相机认证），默认 native geometry 不变。下一步由 Rust 实现相机投影/真实原生回投影检查，及未见公开图纸的独立验收。
- 默认 Rust 302/302、all-features 304/304（12/28 opt-in ignored），3新行为测试通过；第一次完整测试因本地构建缓存满失败，清理仅本任务派生构建产物后再次实跑全绿。真实模型调用0；视觉为 Rust 本地像素分析。

### 真实原生回投影的参考外观反馈（屋顶）
- #40 exact-head Linux/Windows green，squash merge 31f78babf590cce6ce201ab6625d0588cd8c6faa；2021 IGN与图2概念版分开保留。
- `review-reference-camera` Rust normalized least-squares 六点射影图面，使用两自动面共享外壳角和明确世界尺寸（不把端墙退让当同一外壳竖线）。拒退化/错共边/过大像素残差/近深度翻号；实际图2 max0.16541px、RMSE0.11521px；这是训练角点视觉拟合，不是校准相机、真实尺寸或独立测绘精度。独立合成已知投影 hold-out 通过，另由真实私图扰动的只读独立研究显示近似像素位置不唯一决定尺寸。
- `prepare-reference-roof-variant` 可选显式 projective_fit=true；冻结4m进深/3.5m退线假设，仅对两 roof 概念体的沿面位置、宽度、高度做有界毫米坐标优化，使用投影凸包与可见屋脊裁剪后的 bbox，保留原视觉版和当代采样版；不能适配目标则拒绝，不静默换深度。实际两处目标像素 bbox 最大边误差由23.01→3.618px、27.25→0.430px。
- 实际原生两次完整生成1149体/1183 revision/34 Move，主档同字节 SHA69a92b231fe3d5b9fa4c35617eb59e58bd33f20672e6cbc0ef5d9aba88a3b090；1147非屋顶原生档案逐体字节同此前视觉版，497 凹位实际全清。第二次 runner 从真实原生 roof 体世界 bounds 回投影，实际误差3.618/0.430px并吻合计划。实际2298/2298 AP214/AP242 FreeCAD1.0 独立有效闭体与体积/bounds通过。显示预览直接用 Rust 实际射影矩阵和原生 BRep，无贴参考图；几何目标是概念外观，不认证屋顶真实位置、深度、高度、年代或用途。
- 默认304/304、all-features306/306（12/28 opt-in ignored），2个新增真实行为测试包含独立已知投影及留出点、退化拒收、独立解析 bbox 优化且不修改深度。真实外部模型/实时桌面仍0；下一阶段优先未见公开图纸的实际来源推导/独立 IFC 读回，及立面退深可视证据改良。

### 真实非马赛公开图纸 → 原生门洞类型局部证据试验
- #41 exact-head Linux/Windows green 合入 b7050c1a10a44f795db4412ca48ea2e9edc9c4af；参考图三维回投影验证已合入。
- 真实 CC BY4.0 Òscar Selfa Barraca Valencian建筑类型教育图纸（不是单栋实测），0400剖面、0500门窗/平面实际完整PDF原始哈希分别 a11a446a…、366af23a…；0500首次下载超时，明确再次领取后哈希吻合；pdftotext 25.03.0 外部布局派生，不把PDF直接内核读入。许可来源及派生text fixture/原件哈希入 benchmarks/wish/barraca-drawing-annotations。独立作者 IFC4 1,584,183B SHA b6f8828e… 仅供验收端，规划输入绝无 IFC、ID、尺寸答案或关系断言。
- `review-drawing-annotations` 从实际布局文本的字节span/列关联，Rust 自动识别两个重复视图的3个层位（首层0、阁楼2740、基础−240mm），保留打印精度区间；识别两处实际连续尺寸堆叠1000×2150mm，词法对应首层平面，非唯一门ID/实际宿主。来源不一致、面积、错字节拒收。不要求用户手写开口尺寸。
- 明示125mm概念厚度、250mm jamb/lintel边界后，`run-drawing-type-witness` 从真实源尺寸调用 TOMO3D 原生新隔离 U 型凹多边形拉伸，实际1个闭BRep 16V/24E/10F，rev1，master SHAfc6a6f22de0547ba77a2c55c45f6e049db1ce4029c1412184d3bdaead130c47e。实际 AP214/AP242 2/2 FreeCAD1.0 单一有效闭体，精确体积0.18125m³、12/12独立空域/材料探针通过；真实 native renderer 四视图，非AI效果图。
- 独立 IfcOpenShell0.8.3 实际读取作者原 IFC4：两原门及洞口 bbox 1.00×2.15m，匹配两图注；首层0、阁楼2.736m，与图纸0.00/2.74m的原打印区间4/4一致；一处 IFC 关联门框/洞口在厚度方向 bbox 交叠为0，证明仅关系不足以证真实宿主切割，保留反例。实际门框厚度/唯一宿主/实际实例未证明，输出为一个可编辑单体类型样段不是整栋。
- 默认 Rust306/306、all-features308/308（12/28 opt-in ignored），真实公开派生文字正控与冲突/面积/错字节负控。开发过程中监督者知道本案，非正式预注册盲测；记录真实独立验收，下一步扩大跨视图矢量定位与实际用户端流程。

### 取消手填 Frame：实跑来源账本+原图→完整架空建筑概念程序
- `prepare-evidence-reference-concept` 输入原始自然愿望、冻结真实 numeric ledger 与操作者选择的4个来源ID、原RGB与显式跨源概念策略。不接受 frame、组件表、手写角点、数值替换或任意原生命令。Rust 自动选同源相邻 envelope pair、同源17门架/34柱/8380mm、8000mm架空、18板层/56000mm露台顶；实际137180×24410，源值不量化。count/portal整除、唯一来源值、站点/层级边界、图面适用域等严拒。不证明同一测量基准及真实柱截面/横向位置。
- 由明确版本化概念策略计算两排支撑、未知截面/横位125mm概念网格、实际18“板层”中含首平台+露台的语义假设、16个中间板均分（明确非马赛真实复式/内街、固定首尾源高）、500mm墙/650mm退玻璃/125mm玻璃、端面护角及源图两面自动像素观察。周期支持不足时仅对明确周期无证据拒绝路径转成显式 direct observation 模式，报告原因，不补低支持重复、不吞其它错误。图2两面本轮均保持真实 periodic support；最终增强门禁重算 effective session 完全一致。
- 屋顶用实际本地 silhouette+射影 bbox 反馈概念（另留2021实采原版），不手填 family。真实输入原愿望+选源ID/实际账本+RGB，无手写 Frame/尺寸表/几何命令，实际原生跑9阶段1149 BRep、1183 revision、34新体局部刚体Move；实际497/497凹位无相交，2处 roof 投影边误差3.416/0.430px（外观拟合非实测）。master SHA60b0e733953ca500b4554b62e55987582cde7a840b4c33ac8f85daddb0eac688，2298/2298 FreeCAD1.0逐体独立有效闭体与体积/包围盒通过。实际射影显示读取Rust矩阵和原生拓扑，无原图纹理。原源选参/采样/照片版本仍各自保存，外部模型调用0，项目未写入。
- 默认 Rust308/308、all-features310/310（12/28 opt-in ignored）；2新功能行为测试含非马赛合成正控/无源、角色摘要、禁止手写 frame 注入与显式 direct 模式。产品仍未证明自然提示可以自动获取所有资料、自动选择正确来源/历史版本或完整还原室内；操作方只选来源ID及概念模式，核心实际自动计划、验证，不把人工源检索/许可审阅假装为产品自主完成。真实桌面/真实多模态模型与正式多建筑盲测依然是门禁。
- #42 exact-head Linux/Windows CI 全绿，squash merge 08ec066f76908c631b2424046cd768573f7acf0a。
- 最终增强 direct/periodic 路由版本实际重复原生9阶段，1183 revision、34 Move、1149 BRep；实际 master 18,006,637 B 与先前字节完全相同（SHA60b0e733953ca500b4554b62e55987582cde7a840b4c33ac8f85daddb0eac688），两处ROI回投影和497净空结果一致。

### 公开原件→本地附件→精确概念：从原件链消除人工抄文本/转 RGB
- #43 exact-head [Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/51071487580) Linux/Windows 两项全绿、squash merge 5c611bb5bf606cf88075c6536096352624f4bffc，tree 与本地一致。
- 新增 operator-only `prepare-public-source-acquisition` / `run-public-source-acquisition` / `admit-local-reference-source` / `derive-acquired-pdf-text` / `prepare-acquired-reference-ledger`：固定公共来源 HTTPS 域与路径约束、确切 disclosure SHA 批准、pin 实际 curl / pdftotext SHA、不跟随重定向、限时/限字节、原件与派生各自的可重查收据；不会从网页文本执行指令、抓任意地址或把私图发出。原件版权与所述数值的真实性仍待审阅。纯 Rust HTML 文本提取不是完整浏览器布局引擎；PDF 的布局提取使用明确的外部工具，不是 Rust PDF 几何解析。
- 实际 TOMOAI 外部领取：Fondation Le Corbusier HTML 115523B、居民协会 HTML 168350B、DOCOMOMO PDF 29139B、Wogenscky 1950 论文 PDF 7547118B，四个成功 HTTP 200；原 Wogenscky 前一 URL 返回非 PDF/失败如实保留，显式选择新公开入口才成功。四份实际派生文本皆与早期独立提取 SHA 一致。Wogenscky 原件 SHA79f1522526707d719e85c5d869427d85011c93e02f1081d285cc53b310db86c9，layout text SHAde387e186be4f3bf3e500a700a4e094e238ea07f6acbe1fc508197d4f87c6fe4。Rust 逐一重验原件、派生字节、父子收据和独立 ID；生成实际33个词法观察，不人工填文本。
- `prepare-acquired-reference-concept` / `run-acquired-reference-concept` 从原始本地 PNG 附件和收据自动读取 RGB8（Rust png 0.18.1；首波仅静态不透明 RGB8，其他格式/透明/超界明确拒绝），原始图 521×383 230394B、实际 RGB SHA 与独立早期解码 d78d0cf310b30fed1d183f41c2846294dd667257872b0b03406a666fc0572505 逐字节一致。不提交私图、原始受限资料或原始提示，CLI 输入仅 1977B 目标+来源范围/选择+本地图收据+明确概念模式；实际模型调用0，未用人工帧、尺寸表、手写图像角点或私图外发。
- 实际新链运行 TOMO3D pin：1149 闭 BRep、9阶段、1183 revision、34 Move、497凹位，master SHA60b0e733953ca500b4554b62e55987582cde7a840b4c33ac8f85daddb0eac688 与 #43 既有 2298/2298 FreeCAD AP214/AP242 独立认证的原生档**逐字节一致**（本轮不冒称再次执行独立 STEP 读回）。仍是受控概念，非真实建筑/完整室内，不是实时桌面或真实多模态模型。操作者仍选择来源角色和接受策略，尚无全自动可信来源冲突消解。
- 默认 Rust317/317、all-features319/319（12/28 opt-in ignored），新增9行为测试：公共来源路径/批准、HTML 提取、原件派生篡改、PNG 原像素/编码与边界、私图原始字节绑定。exact-head CI 作为单独门禁。下一波处理来源冲突候选+澄清与原像素可辨立面细节，不能因图像插值捏造窗型/栏杆。

### 来源角色澄清 + 原像素立面细节证据
- `review-acquired-reference-roles` 直接复验真实原件和派生账本，按 envelope/站点(柱数+门架数+间距)/支撑/板层+露台四组形成候选，保留每条原文数值、单位、字节位置、来源、epoch、datum；无完整组、跨域、相互矛盾或不局部的来源组不拼接。唯一词法候选仅建议，不是事实、选择或执行授权；不完整但相反的来源也会触发澄清。绝不把历史 building_depth 自动等于 width。真实四源冲突：官方135×24m vs 居民协会137.18×24.41m，生成唯一首要问题“整体长宽采用哪份公开资料？”；站点 DOCOMOMO 34/17/8.38m、支撑居民协会8m、露台 Wogenscky 18/56m 为三个唯一词法候选。
- `review-acquired-reference-details` 从原始附件复算既有两面候选区域，直接在原始像素的投影内做横向双侧对比的两尺度采样。门槛≥8×8原始像素，距边至少2源像素、≥5沿线采样位、两尺度≥62%支持；多峰、边界截断、重复推断、采样不足各自单列。报告 pane ID、原图像素尺度、稳定采样区间/坐标、支持数，不声称栏杆或窗中梃，不通过放大插值创造细节。
- 实跑图2：长面425处，394原像素不足、25无稳定线索、6个未分类横向线索；短面72处，68不足、4无稳定线索。总 462/497 无足够原图分辨率，不为它们自动填窗型。证据层不修改候选 assembly（真实合成回归比较完整结构相等），没有新增几何/外部模型调用。下一波采用独立可复核高分来源、无损ROI裁剪、近面投影，严守建筑照片著作权、来源-only与原始哈希。
- #44 exact-head [Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/51074404157) Linux/Windows 2/2 green，squash-merge d295e1a705f3550e54da67d388f9cdcab407f12e；源树逐字节验同。本阶段默认 Rust321/321、all-features323/323（12/28 opt-in ignored），4新增行为测试，包含一组部分来源矛盾、原图细线 vs 台阶/多峰/重复和完整 assembly 不变回归。

### 官方高分摄影 → 原始解码像素 ROI → 不依赖米制尺寸的立面线证据
- #45 exact-head [Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/51075920593) Linux/Windows 2项绿，squash-merge 6d874c4204997a9dd3a242fa64d9ff9ceeae4228，树一致。
- 扩展固定公开源准入 World Heritage Le Corbusier 官方域与 JPEG 类型（显式审批、无重定向、4MiB、仅原件）。本波实际四张公开官网发布像素、HTTP200，全部与独立代理分别读取所得 SHA 一致：总景1486×1000 444156B 0bef2a99…；东立面750×1000 214767B 415f7291…；基金会架空柱/立面1333×2000 536189B 8f0aa0cc…；窄端楼梯645×1000 215094B 476a36ee…。官网图片均无已核实拍摄日期，不把上传时间当拍摄时间；仅东立面由官网明确方位。图源 [世界遗产官网](https://lecorbusier-worldheritage.org/unite-habitation/) 与 [基金会版权](https://www.fondationlecorbusier.fr/droits-auteur/)；摄影及建筑权利均未获开放再发布许可，只本地研究及来源引用，不提交原照片或受保护衍生图。
- 新 `derive-acquired-image-roi`：Rust jpeg-decoder 0.3.2 platform_independent（构建关闭默认并行/SIMD差异），读取已验证原JPEG原件（≤8MP、≤4096边长、RGB24），仅复制解码像素矩形，PNG0.18.1无额外采样压缩输出，登记父子 SHA、原始像素坐标与明确“不应用 EXIF 旋转”；并非传感器原始像素。5块真实 ROI（长面、东面、全景、架空柱、窄端楼梯）独立 Pillow PNG读回血 SHA 5/5 一致。ROI 选择是操作者提供像素范围，不冒称自动识别/几何定位。
- `review-acquired-image-roi` 复验原件、重解码并裁剪，宿主仅提供估计的图面四角与像素阈值，绝不提供米制尺寸、虚构墙深或调用CAD。两处真实高分立面，局部对比模式东面44候选/11个颜色区域、40无稳定窗内横线/4像素不足；架空柱照长面12候选、10不足/2无稳定横线；显式另测绝对阈值东面48/12色区域，长面9，均无稳定窗内横线，不把高分本身等于识别正确。原先小图同规则仍仅6个未分类线索。
- 新独立 **plane edge evidence** 不依赖暗孔分割；沿估计图面两轴逐原像素检验正负梯度共识，明确原始投影线与支持数。真实东面25竖/23横候选、最强竖77.1%/横84.4%；基金会长面11竖/9横、最强竖100%/横84.4%。两图共68个未分类边线候选（不是68条真实构件，不自动外推）；保留方向/跨遮挡歧义。实际没有新的 BRep；既有模型不变。需区分重复网格、窗/阳台框、遮阳、栏杆，绑定跨视点同一构件和合法来源度量后，才生成新精确可编辑构件。
- 默认 Rust324/324、all-features326/326（12/28 opt-in ignored）；3新增行为测试包含独立程序编码的 JPEG 色块实解、源篡改/ROI越界和不覆盖、PNG准确像素回读、无米制像素审核、两向梯度阶跃与平坦负控。旧默认 facade API 仍全量回归。exact-head CI 待发布。

### 内置参考建筑重建 Skill（不再以闭体数量代替参考图吻合度）
- #46 exact-head [Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/51077851334) Linux/Windows 2/2 全绿，squash merge 4d89ebfe467daae3c5bd9510932755914c00a1d6，树与本地一致。旧代理独立直接重采原像素68/68梯度计数精确一致；高响应两条实际可能是同一连续阴影边，不可当两个窗梃。证实组级中央竖肋/栏板及底部架空区相似，非独立唯一实例绑定。
- 用户明确要求内置AI自动采用更合理的参考图建模流程。新增 [reference-architecture-modeling Skill](../skills/reference-architecture-modeling/SKILL.md)（结构及真实层组→代表构件族→批量精确原生→同视图/留出视图比对→有限纠错），含 [真实宿主能力和验收](../skills/reference-architecture-modeling/references/host-workflow.md)。Skill 明确 silhouette、视觉结构、真实闭体和测绘精度四条不同证据轴；预设视觉门是未来可实测判据，不是假装现已实现自动评分。用户给图不是任意网路披露授权，不把不同建筑/年代照片硬拼。
- Rust 内置定长技能 registry：`tomoai ask` / MCP `tomoai_ask` 在纵向参考建筑重建目标（包括对应澄清）自动返回 Skill ID/version/load tool；`tomoai skill reference-architecture-modeling` / `tomoai_get_skill` 返回版本化实际嵌入说明+引用 SHA 和6阶段已知能力边界。独立实子进程测到目标路由、CLI/MCP 描述一致、普通位移/OSM/仅辨图不启用、未知技能/伪造权限拒绝。真实模型、网络、宿主/工程写入仍0，未冒称实际外部多模态已读 Skill。
- 新 `prepare-reference-input --attachment-root ABS` 从主观自然愿望和1–8个宿主绑定本地PNG附件原件实际校验和全原像素解码，返回封装 Skill、原请求/prompt摘要、3图各byte/RGB摘要与不同视图ID，保留用户主视觉目标与候选补证，检测重复字节/像素证据不作为独立票。实际新三张521×383、640×480、989×414（第1图与此前目标原字节同，另外2图独立），3/3独立 Pillow RGB SHA 相同，原件不发布；相机、场景ID/年代未自动认定。真实 CLI 篡改第1图声明 SHA exit2；非法文件路径/重复图/非参考建筑请求独立测试。主视图优先不等于测绘身份。旧代理独立 forward-test 原中文、三附件、拒收同样通过；完整自动重建、留出视图与数据对应仍待开发。
- 下阶段：真实 Wogenscky 1950 原文起居室通高玻璃3.66×4.80m（报告值非全楼窗格），原刊1953 ATBAT 横剖确认18板层与7内街索引，但无逐层Z与板厚，保留各历史编号口径；先据源成对尺寸生成可编辑代表 loggia / frame / glazing 类型样件，明确厚度/退深等概念假设，独立几何读回与材料/空域门禁，再据实际多视点与宿主ID决定是否进入整栋。
- 最终增补请求/prompt SHA 不回显私有原文，实际三图入口复跑核验一致；默认 Rust326/326、all-features328/328（12/28 opt-in ignored）。2新增真实行为测试覆盖子进程路由及技能加载/越权拒绝、原附件核验及重复证据/路径/非参考目标拒绝；Skill frontmatter 校验通过但不替代行为。exact-head CI 后发布。

### 源有证通高玻璃 → 可编辑代表 loggia 构件族
- #47 exact-head [Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/51079760765) Linux/Windows 两项全绿，squash merge 9565d6fc7ca0776ef71e7592c52cb7d967e221b4，树与本地一致。用户三图的 Skill 自动路由与本地证据入口已落主线。
- `prepare-source-glazing-loggia-family` 复验原件和派生账本，绑定同一 glazing 词法锚、同 source/epoch/datum/单位、纯整数毫米的成对尺寸；中文英文法文/西文词法，不能用另一个房间净高替代；多个冲突候选、缺配对/缺概念参数不执行。真实 Wogenscky 法文+西文原稿两处同数，均3.66×4.80m，来源仍只有一个。实际 p195 通高起居室，不是全楼窗洞。尺寸不是手填，输入无W/H字段。
- 明示代表样段厚度/深度与构造类型。首次10体（20/20 STEP、42材料/空域、90 pair），进一步可修改细部策略2×2玻璃格、65mm中梃、8×3栏板孔、65mm条带、绿色侧墙（均概念非测绘/实际色样、安全证明）；算法整数mm精确划分，所有横竖条分别不重叠，每格真实空域。不以照片颜色2D贴图冒充真构件。
- 实际 detailed 46原生BRep，revision46，单隔离批次，master SHA4029292cb596546f30c1315b028317487d1b281bd02b466e69aeea0d4012bec3；92/92 AP214/AP242 FreeCAD1.0闭体、体积/bounds通过，并从原报尺寸+明确概念格复算玻璃包络、162材料/空域（含48栏板洞口）及2070不重叠检查，其中214对实际OCCT Common，全部2232通过。真实原生拓扑 CPU显示，无原图纹理/AI效果图。46个分别可编辑实体；已给用户 native checkpoint/STEP/原生图+报告ZIP（不附私图/原件）。
- 事实边界：真实先前1149档长面425个 pane 估宽多为2.915m、最高约4.052m，容不下真实来源的3.66×4.80m典型玻璃。拒绝偷偷缩放/塞进每个既有假窗；旧代理在官方 overview 的可见带测得相邻轴约34px、估投整长相容约4.18m（与8.38m门架的一半近似，仍待公制及跨视点核）。下一阶段独立纠偏结构网格、板层和内街索引，合成整栋改良概念前需明确可见窗带/盲端及真实类型绑定。尚未证明整栋真实复原或 live UI。
- 默认 Rust328/328、all-features330/330（12/28 opt-in ignored）；新增2行为测试实际三语言同锚源对、无关净高、不同值冲突拒收，以及整数分格、精确空域和明确假设。Skill registry 与宿主指引已列代表样段新入口，仍声明真实 bay 绑定不支持。exact-head CI 待发布。

### 结构节奏纠偏准备：同源楼板序号、真实高分图周期及站距/玻璃约束
- 纠正上一轮表述：原1149档425前窗统计为**29个不同X起点**，12行各29，另外3行28/27/22；27是局部横带，不是整栋列数。2.915m是暗窗宽，稳定轴距3.944m；原末pane x114.374m、右留22.806m。不能用增加列数解决物理模数。
- `review-reference-structural-grid` 原件验证与宿主指定完整可见面四角/5个无遮挡住宅带、两外锚（近似透视并非测绘）。直接母像素双侧局部对比、逐带均值/中值、平滑、Pearson基频/谐波与非谐竞争检查；低支持/母像素不足明确无可信周期。实际官方 WH overview 1486×1000 五带皆lag34，相关.772–.850，合成.882159967；5/5支持，1000px可见带约29.41周期当量，不当实体窗数。以报告137.18m与估外长换算候选4.18303844m；唯一相容站距划分8.38/2=4.19m，差0.1661%，留报告玻璃3.66余530mm（仅相容，不证明同相位/统一坡度/构件身份）。整长32.79当量不能填33窗。代理独立四角/外锚扰动250次给4.133–4.304m的敏感范围，非测绘区间；另两裁角仅能验证局部13/8轴而非全长。
- `review-acquired-floor-ordinals` 重验原件/派生，限定中英法显式词法编号名单，保留每项 UTF8 byte span、来源和 Epoch/Datum，拒混合序号、面积、小数、重复、无序。实际 Wogenscky 第5页历史：屋顶楼板18[9289,9325)，内街2/5/7/8/10/13/16[9385,9450)；第6页部分商业7/8[11508,11595)、露台设施编号20[12755,12791)。保留 Plancher/Etage/Programme 分口径与同源冲突，不自动跨源合并或给这些层填Z。ATBAT 1953原刊印刷p12 独立视觉核对18主板/7内街，实际整PDF代理公共只读流 73MB（非本产品已导入/未提交原件）；尚缺逐层尺寸与结构关联。
- 用户目标仍不是闭体越多越好：由现场源图grid/真正类型分别确定外开间、玻璃、复式层组；此波仅提出结构约束候选，不生成新几何。下一波用主视觉图已有观测带和源约束版映射进行独立隔离修正；不得给端部补虚假窗列或把相容性当真实测绘。
- 默认 Rust330/330、all-features332/332（12/28 opt-in ignored）；2新行为测试包含独立条纹周期与平坦拒收、三语言序号/分 scheme 和十个负向词法案例。实际结构来源与母图结果通过，未新增真实BRep。exact-head CI 另行发布。

### 实际整栋概念网格修正：29列保持、3.944m→4.190m、右侧素墙收回
- #48 exact-head [Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/51081801464) Linux/Windows 2/2 全绿，squash merge 2133831a61ba9bd2ebd6bc59096f42c46061d089，源树一致。#49结构证据 Ready PR（独立CI门禁）。
- `prepare-reference-grid-concept-repair` 与 `run-reference-grid-concept-repair` 从主视觉目标的原始来源账本+本地图PNG重算原 session，同时从独立官方照片原JPEG重算可见带节奏。只在同源 envelope/station 与显式 `source_compatible_visible_grid_concept_only` 下采用唯一相容名义pitch；要求目标是真正已观察稳定周期、左锚、有尾盲带，禁止把缺证行补全。实际用户图与官方图非已证明同面/同年代/同相位，故明确是源相容概念、不冒称真实楼层/物理轴线。
- 原 target 800rect px 的 active[0,675]、23px间距；源支持名义4190mm后对 active 分段映射，右边剩余压缩但保持全长137180mm和严格单调、共边整数mm。原 active115745.625mm→122967mm；外active差到尾14213mm（真正最后pane右边缘到尾22.806m→15.670m）。原观测425个前窗区域、29个X起点一律保持，实际轴距28间全部4.190m；暗窗宽当前3.097m，仍非3.66m源真实内侧玻璃，不将新类型硬塞。前面之外端面/架空/楼板/屋顶的原档案不改。
- 实际完整原生隔离新档 1149 BRep、1183 revision、34 Move、497/497凹位原生验证全清；master SHA2cd1a045fe86e3d223cc2b2aa3778d9986282916b42a9e9ab7715e4953212271。独立对照逐体archive字节：ID集合完全一致，894个 front-* 修改、255个其他体逐字节一致。对每个修改体实际 AP214/AP242 两版 FreeCAD 1.0独立闭体/体积/bbox 1788/1788通过；其余255体沿用已认证旧档案（无本轮重复外引擎声明）。实际前后均从原生有视口相机拟合几何渲染，无贴图。轴距和开窗带变化可见，但尚未达到用户真实参考的深阳台/复式/商业带/栏板细节。
- 默认 Rust331/331，新增1真实 CLI 逐格几何映射测试：保留原像素区域和总长，实际 pane 的x/宽度变化，非法映射拒收。下一阶段优先参考建筑外观差异：选择可证明视觉族与显式概念假设，单独实际更深的 loggia/栏板/连续横带代表族提升，验证相对原生模型保护物体、实际空域、视觉误差；不把3.66米标称体硬套3.097米暗孔，不推测内街Z。
- #49 exact-head [Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/51083008181) Linux/Windows 2/2 green，squash merge cddb82b82bc64d608920e7f7e149041838ef8abe，tree一致。最终 Rust331/331、all-features333/333（12/28 opt-in ignored）；Skill 已列新独立网格修复入口，保留一般性自动视觉评分/多族修复未实现。当前 native ZIP 与两版原生前后图已准备给用户。

### 独立真实整栋深凹位与单横带栏板试验：几何通过，视觉仍待择优
- #50 Grid concept repair Ready PR（本地331/333试验，exact CI待/随后核验）。用户22:37已收到1149体修正版前后原生图、可编辑ZIP。新的候选不覆盖前次档案。
- `prepare-reference-depth-concept` / `run-reference-depth-concept` 重新验证来源网格修正与同源明确概念loggia族，自动从代表样段的显式1.8m进深/200mm栏深/50mm玻璃等推**概念**外层1600mm reveal，与旧500mm区分；端面返回1850mm与固定全长/宽相容，内部16个概念板后退。这不是墙实际测绘厚度或真实建筑材料算量；未将3.66×4.80m窗型绑定到3.097m暗窗。
- 原像素窗区完全不变（425前面、72端面），程序选唯一最高可观察带29格，每格明确假设构造3块原生实体（上下条/中心柱）和两个真透槽。将有意材料与其后深凹位、两个槽、上部开口分别列保护空域；不是靠忽略碰撞实现。其余横带不臆造。实际1236闭BRep、native revision1270、584/584保护空域全清、master SHA4bc4d1574184e4976b1b0834489957221ab9d71638ef70cb8dbad4d96187bb50。原ID无删除，87新增、1107改变、42相同，变化限前/端面及16块板。1194改变/新增体实际 AP214/AP242 2388/2388 FreeCAD1.0闭体、体积/bounds通过；42其他体沿用先前同档验证。实际406/406 独立点探针（232透槽/深凹位，174栏板材质点）通过，不以闭体数代表逼真度。
- 原生同相机显示：新增真实栏板条及明显深凹内部，然而1600mm概念厚 reveal 在斜视下遮挡大量目标图中暗窗，视觉可能退化，不能把这个版本当最终优于前版。保留两份模型，下一步程序化原像素视觉误差对照→选择或拒收；真实复式层标高、更多栏板类型、颜色与商业带另证。初次合成测试误将6个设计格当检测真值，实跑探测只支持5个；修正测试为对照实际已准入行数（5～6可见证），精确3个新增parts/每格、实际两槽均校验，不填未被观察的第6格。
- 独立 Python/SciPy 初测同相机原521×383声称目标图+已自动估计的两外立面区域（内缩2px，72135可比像素），固定亮度梯度阈30：原网格修正版37713 target edges / 29646 model edges、P90 target→model2.236px / model→target1.000px、2px召回.89367/精度.93365；深度候选27126 model edges、P90 2.236/1.414px、召回.89852/精度.92693。召回小幅增但精度/P90反向，未达技能约定10%改进门，不升格为视觉验收。图像为渲染目标、照明/重复纹理影响统计，非结构识辨或测绘。保留原通过网格案，下一波把这个视觉对照作为正式可复现Rust门禁，再探索较薄 reveal 和真实局部构造。
- 默认 Rust332/332、all-features334/334（12/28 opt-in ignored），最终新增1个实际 CLI 有像素支持最高带/detail条/开槽参数边界测试；没有将深度候选自动写入用户工程或通过视觉门。Skill 新列独立概念试验与保留旧案要求。

### 原生两案视觉择优门禁：真实像素比较并拒绝退步试验
- #51 exact-head [Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/51086439359) Linux/Windows 2/2 全绿，squash merge 3925163002af9ff02754d9fd1ec194154052fe48，源树一致；几何候选功能合入不等于采用该外观。
- 新 `compare-reference-views` Rust 确定性图像门禁：四份有摘要本地PNG（目标、固定有效区、原生baseline/候选），同声明相机摘要且不同原生档案摘要，拒篡改、错相机或目标原图伪装模型。Rec709 整数梯度（阈30）与精确整数栅格欧氏距离变换算双向P90、2px precision/recall；固定9×9原像素局部暗对比IoU/recall辅助。实际 render→archive/camera关系由独立本地渲染链证明，比较器仅核图片字节及声明摘要、不自签真实宿主/测绘。轮廓IoU未算、holdout未运行、语义吻合不认证。
- 真实同底图521×383、自动估计两面内缩2px、72135有效像素，目标37719显著边，baseline 29646 / 深候选A 27126 / 薄候选B 30741；target→model P90均2.236px，model→target baseline1px / A1.414px / B1.414px；precision 0.93365/0.92697/0.93253，recall .89366/.89851/.89910。局部对比IoU .302397/.227961/.263451，recall .427212/.287484/.360060。全部整数指标用独立 SciPy 距离变换/卷积复算一致。单靠边距看似低不意味着深浅/结构正确，辅助对比暴露灰色遮挡退步。
- 新增明确 concept reveal 参数；第二候选B采用650mm reveal/1200mm glazing inset，实际1236体、1270 revision、584/584原生空域清晰、master d4cd331ee8ebc23c93b79a30a5d043e667507f1487894016e9588b76e7a99502。相对深候选A同ID，129档byte-identical，1107变更体 AP214/AP242 2214/2214 FreeCAD1.0独立闭体通过；406/406槽/深凹位/栏材点独立探针通过。未提交私图。
- 真实本地QA两次拒绝采纳：A/B相对baseline symmetric P90改进0，精度/反向误差/局部对比退步，固定≥10%且无回退门未过。保留网格修正版1149，不用外观更复杂的新模型冒充已完成。此轮停止盲调深度，转向真实典型复式断面/图纸尺寸链与构件语义、独立视角绑定。Skill 已注册原像素择优工具，不把闭体计数当准确率。
- 追加源研究：实际TOMOAI HTTP200取得FLC 25367 (761×1000,113642B)、25217 (1544×1000,165195B)、26827 (1325×1000,134009B) 官版历史图；3/3与旧代理独立完整SHA一致。25217可辨419标注重复，单位未实读；与工程文献4.19m独立数值相容。26827图可证典型三层中心廊道、上下反向挑空、板边关系但无可用计量比例。25367标尺1/100但扫描比例未知，竖尺寸模糊。产品不把公开图再发布。
- 默认 Rust335/335、all-features337/337（12/28 opt-in ignored），新增3个行为测试：EDT数学独立真值、视觉择优/回退、真实本地PNG源篡改/不同视图/直接复制目标图拒收。实际错相机与篡改source exit2。exact-head CI 待发布。

### 真实典型三层构造周期与交错复式剖面代表证据
- 官方3张历史图已由产品实际HTTP200取得并复核独立SHA。FLC 25217 图上原像素人工核到多处419、中心跨近(585,780)→(875,780)，端点约±3px；旁无可核单位说明，外部4.19m文献数值相容而不是图签厘米已读。局部OCR开发实测三处：空结果、412置信78.9、419置信0，全部不认证，不能把OCR回显当读图成功。FLC25367 A.42 图签1:100但公开扫描竖向尺寸不可辨、原纸/扫描比例未知。不跨图传尺。FLC26827原图只支持中央内街与左右相反挑空的拓扑。
- 扩展固定UPV Editorial公版PDF下载域、仅显式 `guest=true` 公共查询，PDF预算16MiB，严禁跟随任意重定向。实际 TOMOAI HTTP200 取得 Marta Pérez Rodríguez 2018 Editorial UPV 公开讲义原PDF10,339,527B，独立原件SHA542473943ebf96671e38c7478a17d051d46678a51e5718f723d7b1c4b3a1e6b6；实际pin pdftotext 90,298B，派生SHAc3889bc278a054ac2aaab6acd30f1d685bd6b3fbe5bec885c85e9cd94d87eb40。原书非商业学术部分引述许可，保留本地源，不随产品发布原件/图像；仅列事实、来源和研究证据。
- `prepare-typical-section-concept` 实际同一来源的独立明确西语声明词法与 byte span：原设计模块4.19m[40298,40302) =3.66m净宽[40336,40340)+0.53m分隔构造[40488,40490)；32纵×5横[41038,41040),[41069,41070) →理论轴网134.08×20.95m；典型三层周期7.97m[41726,41730) =3×2.26净高[41809,41813)+2×.33内部楼层构造[41889,41891)+.53防火楼层构造[41966,41968)，全整数mm精确算术且通用语法不得手填源尺寸。3.66是净宽描述，不能把这个横模数视为所有窗宽；32结构周期不是32真实可见窗列。7.97m典型E型周期非特殊层/整栋标高或材料层分解。
- `run-typical-section-concept` 实际复验 FLC26827 1325×1000 原JPEG，以宿主显式原像素估计结构线351..1096、两局部楼板止口455/989、中央街边667..777，使用来源理论20.95m横深比例（不是实际尺寸标尺），125mm廊道隔墙是概念；精确编译底防火层、两侧分隔构造包络、上下互错局部楼板、两内街侧包络，7个真实可编辑 closed BRep, rev7，master SHA67e1375d1b8dfc90a6885db32ee5dfd1dce1088aec3b03426efd31d64da068f5。相反两端4.85m概念双高区与中间2.26m净空街均实际AABB验证清晰。14/14 AP214/AP242 FreeCAD1.0独立闭体/volume/bbox，32材料/空气探针+42材料pair无正体积交叠，74/74实测。剖视/轴测显示隐藏两侧包络，原生档7体不删。4.85m为计算的局部净区，不强等于独立 Wogenscky 的4.80m典型玻璃/客厅源值（50mm差需不同构造/基准澄清）。未生成整栋实际复式或楼层标高。
- #52 exact-head [Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/51088602286) Linux/Windows 2/2绿，squash merge 4bf607db7b3d7b26c3dd241562402d79b960dce3，源树一致；程序自动保留baseline，拒绝两深度外观退步候选。默认Rust337/337、all-features339/339（12/28 opt-in ignored）；新增两项行为测试包含固定 16MiB 官方PDF来源路径拒任意query/host、通用三层构造的整数算术与错误和、局部实际几何计划。exact-head CI另行发布。

## Visual-first v2 / 组件组织与参数墙（2026-12-22 23:24 UTC+08）

- 基线：[#53](https://github.com/mikidaren/TOMOAI/pull/53) 已合入 `483825a86e93e627c78ff77ed59462e6583ff49a`（exact head 88da2d5c，Linux/Windows 2/2，337/339 本地）。本轮 Skill v2 明确照片先行，平立剖只用于提高证据等级；通常概念墙厚可调 240/200mm，主轴、楼层/跨层区、单元原型/实例、材质、细部与例外带分别建模。独立图像质量门单独判断颜色与高低开口，不以灰度分数覆盖语义错误。
- 可选典型剖面堆叠：实际原生 1,158 闭体，1192 revision，原 1,149 中 16 假设均分板替换为25典型构件，1,133 非板原档逐字节保持；15实际纵向通廊/双高保护区及497原立面净空。50/50 新构件 AP214/AP242 FreeCAD 1.0 通过；真实 master SHA256 `713fa000521e6cde318027b2ad2147c84f7f8050efec6a17264b7dd80e36b3fe`。上下两端锚定5周期，未知服务区[24.690,31.590]m不造板，不是全楼实际层高认证。
- 原像素端面：原151×300平面估计，5列独立阈值63/57/66敏感性与原像素唯一支持，85个视觉暗开口（24长/61短），不再强制4×18均化。隔离整栋1,242闭体，1276 revision，265端面新增/改动闭体，977旁件原档一致；530/530 独立 STEP FreeCAD1.0 回读，实际 master SHA256 `859ba2d55fd8a5cbc9b9c84c1401a9ca39a0e01b40286cdb3612dba8b201018d`。无真实窗尺寸认证、未证明主面相似度通过。
- 原生文档载体 `run-reference-document-assembly`：真实固定 CLI（165c83a7...）对上面1242闭体保存7种 RGB 材质、1242对象材质绑定、7组（5概念层组+端窗+彩板），原档1242逐字节保持，revision1292，SHA256 `f0eb010392d11bea53b2f8dad2965ba7ae52846db8cb2cb2ccacf54c40f19d87`。单独46构件样段实证1个原生Block、2个实例、1组、原始定义叶46档逐字节匹配，revision59，SHA256 `38edabfc5ff5a20844d5f0a7f892f0f71b941fca2986b31f5dc0fd877b4b8006`。材质读取原生文档而非 plan hint；可离线渲染，未验桌面或3DM输出（宿主大小/ID约束）。组不是全楼户型或实测楼层，主立面仅29彩板，色域与公共带仍需改进。
- 参数墙：`prepare-parametric-wall-blueprint` / MCP `tomoai_prepare_parametric_wall_blueprint` 编译真实 TOMO3D Blueprint 节点与显式滑杆：固定XY中高中心线 `curve.line` → `solid.sweep_rect`，mm滑杆 → `math.div`1000 → 对称厚度，`arch.level_stack`；原生纯图精确 bake 计划与预览输出图分离。固定 CLI 真 `kernel bake-levels` 240、200各4体/两楼层，变化的2个北墙中心线、长度与高度不变、双侧各收20mm、稳定拓扑ID；另2个东墙档逐字节一致，16/16 AP214/AP242 FreeCAD1.0，北墙4.32→3.60m3（单层）。独立产品 WASM exact 240/200冷载见本轮实测；不同隔离草稿，不是假称同工程关联写入。门洞、转角、多材质每实例覆盖及真实桌面滑杆→已有墙体原子更新仍未完成；普通 CLI eval 仅 faceted preview。
- 公开资料入口：增加 ArchDaily项目HTML、images.adsttc.com 图片JPG/PNG的限定来源类型，固定域名/大小/媒体/显式审批；实际马赛gallery HTTP200 771,515B，CDN图像读取一次未获成功，保留诚实边界，不重试刷门或冒称图已下载。之前官方FLC图和UPV资料仍可用。无外部模型调用、无用户工程写、无私图上传。
- 后续：根据用户23:23架构授权，TOMOAI是唯一AI编排/资料/技能/蓝图生成仓；TOMO3D仅提供通用Rust几何、可编辑Blueprint求值与原子文档操作；分批盘点并迁移旧AI层，客户端薄适配不得贸然删除。先补真正已有墙的双支持面同一历史事务、关闭源图关联gap；修正主面特殊带以真实颜色与区域独立门验收。不得宣称世界首创，见论文008。

本轮最终本地默认 **345/345**（12 ignored）、全部 features **347/347**（28 ignored），fmt 通过；含真实 CLI/MCP 图合同一致测试。独立复核墙体48个材质探针、四份原生档冷读均绿。先等实际 CI，未在此文档提前宣称合入。

## 23:33 主面独立条带、局部色板修复候选

- #54 已经 exact-head [Linux/Windows CI](https://github.com/mikidaren/TOMOAI/actions/runs/51095654874) 全绿，squash main `772523eb690d2e1630202db87f3e1931608e6093`。
- 只用原始参考图已校准的800×300，不等待新图纸：上条1270/1324、下条1128/1150独立原像素暗于65，中间separator 139/436。以两个连续凹口取代34普通重复候选，2不可表示边缘残片明确记账。普通强色原29板保留，17个色区由独立原像素+原严格核心支持扩大，矫正色板像素面积2936→3675（+25.2%），没有让弱色新增洞口。
- 实际1,179精确体/1213rev（源1,242），63旧front ID去除、451 front ID档改动、728旁件原档完全相同；902/902 AP214/AP242 FreeCAD1.0独立通过，15剖面+478立面净空由原生检查重审。实际 geometry master `badccc35fe44e2fefa6d0b5196ba6484450a051e358dff7437065b5a2a6cf81c`；文档图1179材质绑定、8组/1230rev，全部1179源体原档一致，SHA `00b0739b15dda0a561e2a6152e47b2028a4e12c7be41f6f744a10c1da865f027`。隔离整栋草案中front列表重排ID受影响，绝不是同工程保所有front ID的编辑。
- 同相机原生RGB局部诊断：上/下条暗像素目标95.92%/98.09%，前46.15%/44.17%→87.01%/85.04%；三彩组原像素色度覆盖8.42/6.87/15.72→10.95/8.06/17.32%，仍远低于目标33.16/23.22/38.43%；separator暗度代理轻度退步。全局既定硬门仍拒：局部暗对比IoU .338596→.340521，symmetric P90 2→2px（要求10%改善），2px召回轻微下降 .937962→.937724；holdout not run。**保留#54基线**，仅交付可逆候选与失败记录，不宣称真实视觉等同。
- 本地默认347/347、all features 349/349（ignored12/28），fmt通过；未等待图纸，未调用外部模型。AI迁移另分支：现仅只读核对/纯Rust统计逻辑移植，尚未删除桌面旧AI入口。

## AI独立仓迁移 Wave A：纯意图/使用量/桌面合同（23:43 UTC+08）

- #55 已按 exact-head [CI](https://github.com/mikidaren/TOMOAI/actions/runs/51097313388) Linux/Windows 全绿合入 main `691195b4c7b0b199cd68aae24ad8f9dc2c3df35c`；视觉候选全局门仍不接受，保持上个基线。
- 用户23:23明确 AI 完全从 TOMO3D 剥离。以 OpenRhino-RS main e76cf7a… 的真实源码/导入关系审计归属，记录 [AI剥离边界](AI-EXTRACTION-BOUNDARY.md)。本波只动 TOMOAI Rust/测试/边界文档；TOMO3D generic CAD/MCP/Blueprint/精确几何历史不迁、不删。旧前端 provider/语言实现保持，待真实桌面接线验收后另行移除；未复制密钥。
- 实际移植 `provider_usage.rs`（OpenAI-compatible/Gemini/Anthropic各原始计数规则，缓存计数/安全整型/缺失null），CLI/MCP `review-provider-usage` / `tomoai_review_provider_usage`；只收白名单计数，不收原始响应、密钥或项目。真正的CLI/MCP行为等价、伪造/重复/越权拒收均测。
- 实际移植整句双语单Box语义 `simple_box_intent.rs`，接入 `ask`：仅明确单位三联/标注宽深高，缺量纲澄清，否定/复合拒绝局部执行；不迁 raw commands/default box fallback。新增 `desktop-plan` / `tomoai_desktop_plan` 版本化只读合同，request_id相关性不是确认/权限，严格只接受 input 和ID。真桌面绑定、工作平面、原生预览画出后确认、一次性提交、冷重开仍由宿主独立保证，状态明确未接通。
- 本地首次新增 MCP 工具后旧固定工具顺序断言失败：核对实际顺序后更新对照，未删除验收。最终重跑 Rust 默认356/356，all-features358/358（12/28 ignored），fmt通过。模型调用0、网络0、真实桌面0；前述只是AI端合同可用，不冒称实际UI已完成迁移。


## 23:54 断线恢复与身份修正（2026-12-22 UTC+08）

- 可核实远端主线：#53–56 已全部 exact-head Linux/Windows 全绿合入；#56 main f36059ff113167ebebbf33bb7d28e59c8b541d89，356/358本地测试。#55局部条带改善但全局视觉硬门拒，保留#54基线。
- 用户明确：正确的马赛建筑实际照片优先；柏林误图彻底排除。独立找到了摄影师柏林原图及柏林官方建筑匹配，绝不将柏林尺寸与马赛拼接。真实 Marseille 官方照片、平面、立面剖面、细部和文字尺寸按分类索引于 [工作资料索引](research/working-reference-packs/marseille/README.md)。用户要求 example 最终收录须另行点头；当前不属正式案例。
- 23:47 已审阅4个公开照片建模skill及SketchUp/fSpy；新独立许愿式名作还原包置于 `skills/wishful-masterwork-reconstruction/`，并将核心身份/资料规则写进已有自动加载 reference-architecture skill。第三方脚本没有执行，未宣称竞品实跑排名。该包独立自动选择接线仍待复验。
- 断线前实际在隔离本地完成新物理照片输入/分区门、三个通用原型（高凹格、叠低槽、浅色细鳍），纠正先前栏杆24对相交后80原生闭体，3160对零正体积交叠，160/160 FreeCAD AP214/AP242；80原体持久5 Block定义、6实例、1 Group、7材质，SHA 5b62473e339ad82c36236f466ccba4d307c91a245e6e40b751ef627936c9eb9e，359/361本地测试。**工作机重连后还原为旧快照，未推的本地树/文件暂不可见**，不把上述试验冒称当前仓库已交付；重做源码需重新实跑精确门禁。照片原型本身非完整马赛（以错图通用验证），不会收录正式案例。
- 通用CAD侧（非AI）同样有待恢复的本地工作：OpenRhino-RS e76cf7a 基线新增局部矩形墙两认证支持面同步改厚（受限无洞/偶数mm）、1..64 distinct bodies同一history、preview+revision/lock、cold check及CLI kernel wall-thickness，计划DTO含 body/axis/negative_face/positive_face/center_local_mm/from_mm/to_mm；实际同一四墙 checkpoint 两北墙240→200、rev1→2，undo→3 redo→4，拓扑ID/placement/另2墙原始档不变，pure Rust workspace exclude desktop 3365/3365绿（desktop glib缺失；CLI负控修正本体面ID相同的错误构造后绿）。最新 main c20c4ad 的变更在desktop/WASM，无本补丁文件冲突，本地成功rebase；之后执行器断开，还未推任何TOMO3D PR、未验最新全量/Windows CI或WASM接线。下轮从最近实际主线重做通用原子编辑而不是往TOMO3D塞AI逻辑。
- 旧桌面AI可安全移除入口，用户明确授权；先核与其他DOT的UI所有权和正常CAD行为，保留通用preview/commit/session/Blueprint。未在本轮修改desktop或WASM。下一轮优先恢复上述通用内核和物理照片输入/prototype，正确马赛数据物化及主照片模型；不要把示意全楼、色块或STEP成功当最终相似。来源图权利未明不公开原始字节；外部模型0；案例库等用户确认。


## 2026-12-23 00:11 恢复进展（UTC+08）

- #57 exact head aefe7383，Rust CI 51102629545 Linux/Windows均success，已squash合入 cb62e69。云机恢复，15份资料复核15/15；私库普通git clone拒绝凭据交互，因此通过 GitHub 授权文件读取复原 Rust 测试快照。全仓集成测试不等同该快照。
- 复建 reference_input v2：显式照片/示意/图纸和保真目标；仅允许已绑定像素哈希的人工负向错楼判断，同栅格副本一并排除；未分类身份仍未知，未测绘不认证尺寸。v1合同保留。旧 Skill 主ID保持兼容，v3实际加载新独立许愿式研究包和两个方法参考（规划/审查，无执行权）。本地已跑定向2/2、Rust lib all-features 228/228（4 ignored），未宣称整个私库所有 integration tests。
- 六个历史代理全复用，型号未能重新核实：通用墙厚、照片身份、资料研究、独立照片验收、旧AI迁移、通用构件原型分别交代码或可复核审查；不冒认原生建模已完成。新增真实马赛分面/结构/颜色证据与历史照片索引；不归入正式example。
- TOMO3D 最新基线 f2cf6cf：恢复通用墙厚两支持面原子批的代码，cargo check --locked -p tomo-cli已通过；实际进程测试和全量CI仍待。旧桌面入口尚未撤除，独立PR先与前端边界对齐。下一步真实参数图→同文档事务→照片可复查模型，案例入库仍需用户确认。

- 恢复后实际 TOMOAI CLI 对三张官方JPEG的本地RGB PNG衍生件完成3份字节/像素审查；状态仍 awaiting_identity_epoch_and_view_binding，target_identity_verified=false，execution_authorized=false。实际 skill CLI 返回 version3、3个参考，指令SHA 14230bdd47ac4c77d5f7df0f8c97b879fa2cd6979cb19b48656ede040e4bba7c。TOMO3D 实际 wall_thickness CLI 1/1（两墙200↔240、相邻档字节不变、冷Undo/Redo、迟到无效/重复/过期/输出已有拒收），当前全仓门禁在跑。


## 2026-12-23 00:25 自主 Agent 门禁（通用增量，UTC+08）

- 用户明确禁止马赛一次性脚本；必须让 TOMOAI 自己通过内置 Skill / MCP 自主生成/修正构件参数。马赛只做开发回归，冻结产品后抽未见建筑做 prompt-only 盲测。[自主验收标准](AGENT-AUTONOMY-ACCEPTANCE.md) 区分模拟 S、真实 provider P、同次原生 K、实际桌面 D，不拼接独立证据冒充闭环。
- TOMOAI #58 exact-head 51106359394 Linux/Windows success，已合入 ccd0c503689f170c1abb5cd61f8178a4bd724a9b。TOMO3D #895 exact head d5d1a0b5：3361项全量纯Rust实跑绿，墙厚实际进程1/1；同一批2墙修改、邻体不变、冷Undo/Redo、错误原子拒绝；Windows CI 51106633671 正在跑，尚未合并；无新WASM命令，不能冒称桌面已连接。
- 新通用 MCP tool tomoai_prepare_component_layout，完整 named schema、原型/实例/Group/材质与保护空区，正体积交叠 fail-closed，来源摘要仅 declared_only；实际 MCP 冷进程1/1，另一非马赛阅读廊通用 fixture 的MCP方案经真实原生内核生成三实体，实际document assembly 1 Block定义、2实例、1组、2材质、3原始body档逐字节不改，checkpoint SHA 3864b0519285e41df9bc123289d3b4c702de0cc3db823e8d95622e73831b2d43，rev11；fixture不是模型自主建模也不是马赛。
- Agent loop 真实 MCP 握手/list/skill/动态参数调用；provider 决策为严格 JSON，不能授予写权限或自签证据。模拟 provider（非实推理）动态产生有冲突的输入→真实MCP拒收→改参数→生成草案，不是人工预填 host slots。实际新进程3/3（还覆盖无配置/拒权、伪造finish、未知不重放），MCP layout1/1，已有CLI38/38，lib all-features229/229（4 ignored），无假称私库全部测试；CI将跑完整树。本地 agent-plan 在明确无TOMOAI_OPENAI_API_KEY时返回 provider_not_authorized、0 HTTP，当前环境没有接可用模型。已实现固定模型、固定OpenAI Chat JSON adapter、显式公开文本许可、curl pin、usage和请求摘要，真实HTTP仍未调用。外部 provider/公开资料搜索与隔离原生授权分别控制。
- 下一阶段重点：受限公开检索/可信来源获取 + 同次 Agent 的隔离原生执行器（自动使用真实计划，不需人工写构件参数），配置真实provider后开展实际prompt-only P/K测试，桌面D独立验收。禁止把编排fixture当模型能力，未经用户确认不收录example。

## 2026-12-23 00:32 同次 Agent 隔离原生与公开检索恢复分支（未验收合并）

- #59 exact-head 51108771928 Ubuntu/Windows success，已经 squash main f1fbfc7a4e7764a97a4d114d2ef53325600b0032。TOMO3D #895 exact-head Windows CI 51106633671 success，squash main 6f1701f1f905dd51e0a04d6518196c3edd925446；目前只证明纯Rust native generic transaction，不冒称新WASM/桌面联动。
- 在下一增量中，同次 Journal selected receipt 绑定 prompt/args/plan SHA，重放的是本地纯编译校验而非重新调用模型，执行权一次消费，原生固定pin、新目录no clobber。实际同次 MCP模拟provider→隔离native测试2/2：构件组实际原生实例/材质/保护空区，以及2层实际墙体+独立editable Blueprint文件；不是模型实推理、不是已写现有项目、不是live association。新增 product agent-build 明确请求公开文本权限和新隔离草稿权限，缺真实provider仍无模型调用。
- 新可选public research MCP网关绑定原提示，只有宿主配置scope后暴露。仅search/选择本轮真实page ID/选择本轮真实lead ID，严格新目录、既有固定来源catalog、版权未知保留本地。实际悉尼歌剧院HTTP200，3424B，响应SHA e69f671720970b51553a3f45ae075577efe1852fac4c0e99c7813190d3b25bd9，5个来源线索（不等于来源验证或测绘）；重复搜索拒绝。检查到 unit variant 额外字段曾在授权门处拒绝而非严格参数处拒绝，已明确字段集合，最新 scope负控1/1通过；真实链接选择再验中。当前P1全套门禁尚未确认，不合并无完整CI的恢复分支。
- 仍缺：配置真实provider、让本地实取资料成为经证据绑定可传递的建模参数（不能只传hash冒充理解）、实际照片/图纸多模态、真正完整建筑盲测与桌面。禁止为指定案例写答案。


## 2026-12-23 00:56 真实 OpenCode Provider 与 Commons 图片路径（待整体验收）

- #60 exact-head 51110932829 Linux/Windows success，已squash main2599f290ad2940be1366a1f9ae5d99dbf6f56。用户授权 OpenCode API 测试、免费模型明确拒绝自动切换、付费 DeepSeek 并发最多3；无需将密钥写入任何仓库。当前 key 只在受保护本地配置/运行环境，禁止日志回显；不修改账户隐私策略。
- 官方 OpenCode 2.6.7 CLI 真实模型目录返回可选免费与Go名单。首次免费 DeepSeek provider.free-limit HTTP429（retry-after 4344000ms）；Go Iceman免费 provider.invalid-request HTTP400 账户隐私策略（不变更）。明确授权的Go DeepSeek V4.1 Flash真实简单文字JSON smoke：输入229、输出19、推理33；CLI cost 0（不等于账单核实或免费）。受控#low variant另真实小探针成功 input220/output12/reasoning28。供应商HTTP request ID不由CLI事件提供，保留真实CLI session/message和原始事件哈希，不伪造。
- 真实 Commons 元数据五项候选，实际 acquisition page5420726（Sydney Opera House，Diliff CC BY-SA 3.0，2544×1406，1,271,018B）成功HTTP/本地解码，原SHA 9b04c1c3da5f0a4948d59c583d0535a339799d234aa3f5e7125b4d0cc9dbf8cf、RGB SHA 6e173bf02f80641e3ee67054658deb052b668b505e792c0259816154513af249；文件身份/建筑年代仍未认证。两次相同采集被拒绝，不把元数据当测绘。真DeepSeek实际输入该CC图片，输出可见壳顶/重叠/玻璃/遮挡观察，input1258/output244/reasoning519，CLI cost0；这仅视觉理解，不是原生建筑。实际公开图片经同次host绑定后方可允许声明照片估计；不把照片权利或模型识别当测绘。
- 真实产品模型测试：第一次概念Agent未知超时（未重放、0 native）；第二次实际 DeepSeek 在原用户式简短prompt后自己生成遮荫廊架部件参数，CLI input9831/output1064/reasoning15366，但返回单键call包装，被旧决策合同拒绝；第三次模型自己生成候车廊部件参数，input9893/output886/reasoning9463，返回扁平tool/arguments无type，再被旧合同拒绝（没有MCP执行/没有原生模型，绝不从日志人工补案）。Villa Savoye真实provider input10124/output12/reasoning356合法返回need_evidence，但未主动使用已提供公开研究工具，故不算自主建模；已强化通用工具描述和先检索后停规则。当前修复只允许等价严格决策对象（明确type/单键包装/完整键集），原始参数仍由模型产生，故不会为马赛写答案。新两条prompt-only试验进行中。每次运行有界付费/模型日志，官方CLI只做响应传输且全工具权限deny，TOMOAI自身MCP/Skill负责CAD执行。
- 尚未完成：真实模型同次工具选择→真MCP→原生通过完整流水线，公开图片身份复核、多来源尺寸的事实绑定、实时编辑的桌面预览和确认，以及用户批准的最终例库。不要把旧人工模型或上述独立视觉/文字测试拼成当前全楼成果。


## 2026-12-23 01:20 三路独立盲测与通用修复（当前候选增量）

- #61 exact-head 51116412811 的 Linux/Windows 均 success，已 squash main `5684185f911984831951983844ea4ed457128b7c`。仍不声称完整建筑自主闭环已通过。真实 DeepSeek 05 两次实际组件 MCP 请求均因原型边界/局部原点定义歧义被拒；06 真实公开检索请求后模型选择取图，旧累计 48,433 token 超门限，未发生图片获取与原生构建。严禁使用旧日志中的模型参数人工建造项目冒充复跑。
- 六路复用既有会话，型号未逐一核实。A1 修复公开研究宿主明确启用下，原句仅缺 goal_kind 的严格命名建筑回退；只披露候选建筑名，私有/CAD/多目标/任意URL仍拒。A2 修复通用组件原型 local_min_mm（缺省零，显式 null 拒）、stage/Block 平移逆变换，保持旧实际回包 4398B 的 SHA；拒绝真正越界，返回具体构件/轴/实际与预期范围。A3 绑定宿主明确 CAD 原件和固定原生检验二进制 SHA，摘要不给模型路径或原件字节；检查完整也不等于严格导入或有竖向尺寸。真实 exav 5/5 定向原生/CLI gate，442 条曲线片段、67 条遗漏、strict import 拒绝无输出。
- B1 对已实际保存且两次身份核对的原件/派生文本取同一局部表达中 length/width/height，点/逗号解释一致才建立名义 fact handle；严格 role/ledger SHA/实际世界实例 AABB 匹配，既非测绘也非来源身份验证。新采集使旧建模回执失效，世界实例的实际原生外包复核，不能用只填大 prototype 的空包络作弊。
- B2 新 Unix loopback 本产品测试页面三席隔离、固定已授权 DeepSeek，真实 same CLI/Agent/MCP/native、明确二项同意、不提供任意路径或浏览器密钥、不作实时 viewport 声明。真实 HTTP+模拟 worker 3/3 测试仅是生命周期门；云浏览器因网络命名空间拒绝（未提交）。之后在同一执行环境实际 Chromium 158.0.8127.0 启动并以 DOM 提交三个冻结自然语言 prompt，真实三页、非 HTTP 测试替代、非人工命令。A3 实际网页结果 1 次 MCP/0 provider/needs_evidence，无 CAD 绑定或原生档；独立真实 exav 诊断结果不得合并冒充网页已导入。A1 实际网页两次 DeepSeek 回复、6,960 报告 token，名义用量不等于账单；一项实际 search 后停止 need_evidence，无原生。A2 实际网页3次 DeepSeek 回复、21,352 报告 token、两项真正 MCP search/source_links，第三回覆同时包含 call/finish/stop 的互斥分支，被严格 JSON run contract 拒绝，无源原件或 native；不得在多个分支自动替模型选择。修复仅允许一致的冗余动作标签，其他形状拒绝且有界重新选择当前真实工具；动态 offer 不再放误导性的硬编码 component_layout 例子。后续补研究操作、状态与候选数量的有界诊断，若公共证据仍缺且存在未使用来源路线，最多三次不同提示提醒，绝不盲重放未知结果。
- B3 使用 #895 实际 native CLI 封存关联型隔离 wall archive：宿主从同次真实 bake 读取局部 X 两面 ID 和固定中心面；200→240 mm 两层墙同批变更、邻墙原档不变、冷 Undo/Redo 与分支历史、无模型；3/3 actual pinned native 通过（含独立真实 CLI 入口从同次 MCP→native 回执封存，确认 slider successor；篡改 checkpoint/plan SHA、无确认、目标已存在均拒绝），遗留真正 desktop slider 事件/CAS 与持久活跃项目事务仍未完成。新本地操作员命令才允许明确的 successor，不允许模型提交路径，禁止覆盖上版档案。最终交付 TOMO3D Rust 原生精确 checkpoint；STEP 仅独立交换验收，不是失败 fallback。正式名作 example 尚未获用户审批。
- 已实跑本轮候选 all-features 241 lib pass、4 ignored；普通集成：CAD 1+ Agent MCP 3 + component 2 + public scope 1 + CLI 38，均0失败；另实际 pinned CAD 5/5、真实关联墙 2/2、公开准入6/6、loopback3/3（含在 lib 计数内）。本轮最终源码还在编译/核对，须以最后 exact-head CI 和实际追加门禁为准，不把累计/重叠测试数简单相加。

## 2026-12-23 01:35 已验证首个真实 Agent 原生草案；P4 继续（未提交）

- #62 exact-head 51121800120 Linux/Windows Format + default/full optional fixture gate 全绿，已 squash `c20a5c9b7eb323bd8d27872607ccf15e98092c30`。19个变更文件远端与本地逐一一致，测试见上。原生最终定向 13/13（CAD 5、MCP 5、关联墙3）。
- 冻结 #62 本地实际 CLI 复跑、原始自然提示不改：A1 5条有效 DeepSeek 回覆、11375报告tokens，真search5/links8/选的来源仅 citation-only/Commons zero 后重复被拒（无原生）；A2 3条、7403tokens，真search5/links18之后相同 source_links 被拒（无原生）；不自动重放，后续只给短提示已观察/下一不同工具。C1 完全不同通用正控提示：“帮我做一个两开间、四周开放、后续可以编辑的入口遮荫廊架。柱、梁和遮阳构件分开，不要把它们融合或者把通道堵住。这是概念设计，不需要网上查资料。” 实际3条模型回覆34485报告tokens、第一次布局被通用验证拒，模型自行纠正后成功选择已实际 prepared receipt，真实 native isolated document verified。三路并发≤3，均结束；报告成本不等于实际账单。
- C1 真实 native `tomo.brep/2` document checkpoint SHA f313252e2f5ab487ce21138ebcde5392dfcf568a0519ed6dc33abf0c064e5976（1,401,056B）；4个真实定义档原文等于种子 archive，26实例、3组、3材质、0游离root不是空模型；实际独立扫码六柱/两纵五横梁/十三格栅，325对实体无正体积交叠，两个4.20×3.40×3.20m净空和12射线通行实证。各支承 z=3.20/3.55/3.85/3.95m，格栅与每五横梁接触；未声明持久保护空域、未结构/节点/施工证书、未桌面。首张真实档派生轴测使用粗 face painter，遮挡不正确（横梁错误遮格栅），用户指出后已用原始 planar face loops+实际 instance matrix 逐像素z深度遮挡重绘，原始checkpoint SHA不变。已私发模型/正确PNG；非正式例库、非马赛。真实 TOMO3D `render-exact --assembly-view` 对原生Block档拒，定位 flat admission + exact composed matrix dyadic representation问题，需独立显示路径，不放宽核心精确查询、不STEP/mesh回退。
- P4在本地：A1 actual Wikimedia pageprops/P31跨语候选，真实中文原长语正确建筑第3，城市/省是前两；单批全claims超256KiB，按P31筛选，再只对建筑取详情；三项离线测试绿，最后真正外网HTTP503暂停、未重试、全链未验收。B1新增官方记录候选主体绑定，核对具体版本/组件，不把父遗产号/登记面积当楼体测绘，真实官方组件历史反例，MCP有限官方登记核对刚接线。A2解析v2 layout 5/5，旧MCP2/2字节不变；B2真实解析native 3/3，actual graph 2实例/6世界实体+2保护环、真档与负控已测，v2当前仅 native 125mm整数精确米网格（不取整），最终MCP+Agent通路待新bin实际测试。B3 wall UI host-only session预览CAS已落盘，尚待测试及真实网页接线，不宣称进程重启恢复。A3 TOMO3D DXF审计67遗漏是45属性序列+22注解/符号；实际7 door含2镜像、预计42真实曲线，另轴泡/标高11片段，严格全档仍未完；新reviewed显式增量patch已设计但未落盘/实跑；椭圆仍另有已知边界。最重要优先修通用 native Block显示，不写一次性建筑脚本。
- 用户01:31质疑轴测相对位置，独立从真实档读取各实际闭体接触：两纵梁分别落在三柱各0.09 m²接触；五横梁各落在两纵梁各0.09 m²；十三格栅各与五横梁各0.045 m²接触，层高按名义整数mm相接、工程容差下无可见缝/侵入；后续独立 raw binary64 dyadic核对发现6个柱→纵梁为严格零，10个纵梁→横梁有约−3.33e−16m残差、65个横梁→格栅有约+2.78e−16m残差，不能宣称75处原生数值零误差贴合。这是几何名义支承，不是结构安全。TOMO3D 通用 native `render-exact --assembly-view` 新 translation-only document display loader 修复空 flat 分支；实际 C1 PNG output 1200×600, 2,160,828 bytes, native receipt 26真实实例/26RGB材质/312 display triangles/312 crease segments、SHA原档不变。原内核精确复合矩阵仍不应放宽，显示不作为工程几何。最新main f2ecf61 上独立原生 renderer PR前全量Rust gate在途；非平移/嵌套真实图块仍 typed reject。已发用户实际 native 正确遮挡PNG。
- 用户01:41要求写入细部Skill及建议建筑构造书结构化资料库。独立 `skills/architectural-detail-modeling/SKILL.md` 与 `references/construction-knowledge-schema.md` 已落盘并纳入内置 reference skill v5 hash/加载链。功能强调原生支承/图层标高/连接/空域/节点可编辑、实际 depth visibility、设计证据与结构核算分离。知识卡 JSONL 字段为类型/适用条件/构件/材料/带单位参数与依据/支承关系/精确建模策略/可验证探针/原书名版次页码和未证边界，不整本书或复制图册。优先《Structure Systems》《Building Structures》，仅使用有合法访问权的材料。实际结构卡库尚未导入。新技能加载与P4全量CI门仍待实跑，不冒称发布。
- P4 analytic 真 MCP+模拟 fixture决策→实际 pinned native→cold graph 定向10/10，2 个Block/3个构件/2组/1声明透空，native 125mm Grid 精确 preflight +1mm 拒且无输出；本轮不是实际DeepSeek。实际跨语元数据独立503未过需后续真实gate，首先修轻量分类并限制来源，不重复未知请求。下一步正式实际自然语曲面盲测。所有本段仍候选，未推 #63。
- 01:49 P4 release candidate all-features 246 lib PASS/6 ignored、55普通集成PASS；真实 native opt-ins: 4/4关联墙（含 preview/CAS/双确认竞态/取消/冷UndoRedo）、8/8 v2解析布局（包含真实MCP/模拟决策→原生、非网格无输出）。一次中间运行缺专用测试环境变量被如实标为失败，设置正确的固定native路径/指纹后8/8；不是算法失效。首次自然语圆环试验在本地生成的schema帧因原外部depth16拒绝（0远端回复、0 tokens、0几何）；已修为仅内部生成工具schema深度32，外部模型请求/决策仍严格原门禁，定向真实测试通过，正在用同原prompt新运行，不重放未知。用户01:48要求三路图片，已提供真实A1/A2网页停止截图+C1真实native renderer，不伪造无产物的名作图。

## 2026-12-23 02:09 内置构造 Skill 与真实解析原生草案

- #63 已合入 `c5c6357b715e6481e3d5d4747474c560e184a686`，exact-head `a4db9d73b1e145092d0aea439f4913096138fb35`，CI 51128651336 Linux/Windows success；246 library + 55 ordinary integration tests passed, 6 opt-in ignored；独立实跑关联墙 4/4、解析布局 8/8。构造细部 Skill v5 是运行时加载、SHA 核验的内置 Agent 提示词，不是独立说明文档。
- C2 未预填尺寸，原用户式概念 prompt 经实际 DeepSeek 2条有效回复（24240 报告 tokens）→ MCP analytic layout receipt5 → TOMO3D 原生 checkpoint；2 Block、5 instances、2 groups、2 materials、1 声明保护空区，0 正体积交叠/空区侵入。主档 SHA `93658d6461bc8f01817fe0bbaa92a2da2ef5195fc24e5c1ea57fcc74ae9cd78b`。独立27空气+8材料探针通过。原生实例总算量完整门禁仍拒收；不能用局部/种子算量假称整图。
- TOMO3D #904 Ready（`705288025c7d872a8b38523f4c441f82c8aa6df1`），本地最新基线全量纯Rust 3364/3364；Windows CI 51129813056 尚在运行。真 C1 native Block display 修复实际遮挡；后续局部 annular display 真 C2 PNG 在明确0.01m display chord 下可重复一致、严格预算拒收，原档未变。渲染网格只用于显示，不替换精确几何；尚未合并 annular 改动。
- C1 独立 raw dyadic 复检：26实例，81个名义毫米搭接，原始数值 6 真零接触、10 微侵入、65 微缝，后两者绝对量级约3e-16m。严格区分名义接触与原始坐标，不作结构承载认证。
- 下一候选：真实 Commons 按同实体 category 返回8个候选文件ID，但 imageinfo timeout，0可用；公开二手导言真实HTTP200旧版本许可未放行，新版许可解析离线3/3，完整公网复验前置 P31 超时，未通过。不将二手描述冒充实测图纸。知识卡本地严格校验3/3，真实书籍尚未收到。独立 CAD attributed INSERT 候选与原生毫米证据设计继续，保持旧 strict 拒收。
- 02:11 独立真实 CLI 知识卡 13/13（binary SHA `26e0fe2e14381ce4f52d855ec23fd481904f8150a783a12c2b7477d138864518`）；4正向/9负向，精确 1.25in=31750μm、2/5in=10160μm、3/8..7/8=9525..22225μm，错SHA/重复卡/无页/错误换算/伪造verified均 typed 拒收。仅合成测试卡，不代表核实书稿或承载安全。0 provider calls、0 data egress、execution_authorized=false。
- 02:13 下一候选全量 `cargo test --locked --all-features --lib --tests` 311 PASS（256 lib + 55 integration），22 opt-in ignored，0失败。知识卡独立13进程复跑通过，脚本及原创合成样本纳入 benchmarks，不引入真实书稿。#904 exact-head Windows CI 51129813056 success（Rust及Tauri成功，与路径无关的前端/WASM门禁由既有CI scope跳过，不声称本次实际WASM重跑），已 squash `0a0481a5ad185330c2167aab2936fba174f918a6`；继续独立 annular render。

## 2026-12-23 02:20 新盲测纠错，待下一轮验证

- TOMOAI #64 Ready 初始 head `c85cac24dd67278c43fba550612d9e2fb373f606`，CI 51133099311 尚未完整结束。发现 secondary description concept 授权词误判（例如「不要概念模型」）和 tool advertised 与 allowed 区分缺口，先修严格明确概念、分离 primary/secondary 来源位与实际提供的工具名单再重新验证，同一PR不可用旧head绿灯。此修正定向 2/2；全量在途。
- TOMO3D #906 Ready `71b603ea372feddcf3e3ec597f004528d99315f1`，仅2个纯Rust CLI display文件、真实 mikidaren author，rebase后本地3365/3365；实际原C2 5实例原档SHA不变，iso SHA `6e0ae55ec7ba82f5b12e10fd2eb07263a9c32a92448508705cdebd85888b6629`，repeat一致；4view SHA `31e1c21d8c9d8101978a2a8af0e905620c2fc1f5dd4953846e70e5d419c925d0`；1μm显示预算拒收且无文件。等待exact Windows CI。
- C3 新自然提示（两层社区阅览室，门洞/窗/楼板/组，自选概念尺寸，不联网）实际4 DeepSeek replies，32836报告tokens，终态need_evidence，0 geometry。独立审查原句/4个carrier/4个reply SHA一致；实际 local ask 错路由 DesignOptimization（'便于继续调整'误当当前优化），reference_plan首个真实MCP拒（不是ReferenceReconstruction），随后模型自填 evidence 两次被前置拒、同工具纠错锁未允许改建模工具。最终停止，没有任何draft/native；五项空间验收未运行。先修纯概念语义与工具scope，不放松 source/geometry 守门，不推给用户补资料。
- 真实 exav DXF 原件2/2（新reviewed-only路径）已验证：旧442精确曲线prefix不变；新323源记录/495曲线（7门42、7轴圈、标高4），67遗漏仍显式，原strict仍Incomplete(67)，真实镜像/归属/负控通过。CLI审阅包接入待完成，尚未交付给TOMOAI；原始 ELLIPSE 冷导入限制仍在。
- 知识卡后续 runtime 查阅要单独用户授权 exact摘要和接收方，不用公开 prompt 开关替代；先查本地来源并保留未经内容/版权验证，不把典型尺寸当实测。支承关系将从模型真参数声明、真实冷档/FaceId核验，原C1独立81关系不是Agent声明，nominal-only不能冒充 exact raw contact。
- 修正后 `cargo test --locked --all-features --lib --tests` 312 PASS、0失败、22 opt-in ignored；包含中英文明确概念/否定/条件/歧义回归。此项仅修 secondary 授权与 offered scope，C3 的首次设计语义独立修复/重新付费盲测尚未完成。
- 02:27 新概念路由独立候选：原C3原句+中英同义实际CLI/MCP核心7/7，9条均字节相同，严格8/9（额外否定句 focus_question 而非预登记 goal_clarify，安全未放行）；追加显式联网矛盾拒绝。真实MCP模拟fixture首次漏计Skill调用，修正对真实调用数的预期后定向1/1。全量314 PASS，22 ignored，0失败。原C3单次真DeepSeek复跑进行中，固定旧联网矛盾追加前binary fcfdb747...（无预填），未声称几何成功。
- DXF 本地 CLI审阅包端到端通过：494 native curves，增加53，67 source/1 ellipse session omission 都保留；旧 inspect/legacy reviewed bundle 与旧pin实际字节一致，strict不出文件，no-clobber、--commit拒，实际cold context成功。新增默认真实ASCII DXF2/2，与真实 exav opt-in 2/2 并列，不是完整建筑重建。仅纯Rust工作树独立分支，等上游 #906 合并后重新基线。
- 02:28 TOMOAI #64 新 exact-head 90e162f534623f2576bbcd81be6074ab8fe8a85a，CI51134760592 Linux/Windows success，已 squash 6120c61ea522f026866ee72454f40195ae7de339。02:29 TOMO3D #906 exact Windows CI51134272236 success，已 squash c420c000394aaf5a32ef1c0e343702da6914495f（非前端/WASM完整实跑，仅适用路径门禁）。
- C3真复跑原prompt SHA b50fc5649425e09348981ead9319a41789cec464c0a5d1c5702857ad7dc73b05，local_route=concept_draft_intake、内置skill真加载；唯一provider attempt ~150084ms timeout，原始250B仅step_start、无正文/finish/usage，0报告token不表示无费用，unknown_no_replay；0 native，五项几何仍未验。已向用户如实报告。后继加强概念/实物冲突、保护原方案和明确禁联网不调用远程模型；尚待最终测试，不利用新的提示词预填方案。
- 02:38 最终概念/离线候选全量实际 315 PASS（22 opt-in ignored、0失败），定向真MCP strict offline only ask、0远程模型调用；概念入口明确区分资料检索禁用和严格禁止联网，冲突现状/概念先澄清。C3真复跑未收到正文，用量未确认，未重试。#65待最新 main 6120c61... 独立提交及exact CI。DXF此前旧base全量未完成已中止，不算通过；重新基线最新 c420c00，bf72145，实际全量正在执行。

## 2026-12-23 02:46 新概念与原生审阅增量

- TOMOAI #65 Ready `f7ad5908b7d076df9677317e69f9176d755f389a`；5个远端文件逐一核对，315 本地 PASS、22 opt-in ignored、0失败。exact CI51138740971 Ubuntu成功、Windows尚未完；不得用旧CI。C3真模型路线已纠正，但唯一复跑超时，无正文、无实际几何，不重放。
- 后继独立 OpenCode carrier 诊断候选：默认实际调用仅本地受控子进程/纯parser fixture，区分本地deadline、stdout cap、前置launch/trace失败、零退出无终局、非零退出、已明确拒绝、终局未被认可。9/9定向（6新增），全量321 PASS、22 opt-in ignored、0失败。未知费用/用量明确null；真实上游等待与取消状态未知，轮询文件预算不是OS硬配额。无真实外部provider后续重跑；保留已知拒绝策略、unknown no replay。待#65合并后独立PR。
- TOMO3D DXF更新：已从 #906 main c420c00 重基线，先全量3367 PASS /2真实原件opt-in ignored。补读-only `dxf-inspect-attributed-review`，独立于创建审阅包，真实原件 495诊断片→494 原生逐片对账、7门弧、1 ellipse session omission（67 source omissions），固定原件、无工程提交。CLI 三项（合成初稿缺必要 DXF subclass 被正确拒后补真实字段复验）3/3，真实 exav核心2/2；最终新增命令后全量在途。TOMOAI 旧 `/2` 实际可读441，当前产品对新`/1`明确拒；仍待固定native+source pin的本地审阅接线，不称整图成功。
- 任意整数毫米 dyadic 数值核心离线独立 Rust 4/4（包含名义接触变raw侵/缝的真实反例），暂未连接原生冷档，不称建模新增能力；待 actual box/ring/occurrence facts接线。独立UNESCO/Crossref目录与知识卡可信本地review接口正在设计/验证，仅候选，不授予建模/下载或隐私外发。
- 02:47 #65 exact Linux/Windows CI51138740971 success，已 squash eb5f58b75a9e4e7f0cd87ce5508366b204f2d267。此次 OpenCode 诊断独立候选基于 #65，未含新目录/构造功能。所有unknown不重放。
- 02:54 TOMOAI #66 exact CI51140584847 Linux/Windows success，已 squash ed3d5e3bd8087c21ffe2b5b737a10a306377dadc；321本地通过。专业库实际用户已提供目录链接，另一协作者逐步整理；当前连接无法枚举目录，先用原创合成测试做可信本地 review，真实书卡还未摄入，未外发。
- 02:57 独立目录 P7 实际全量325 PASS /23 opt-in ignored，0失败；目录解析3/3、真实MCP精确原始公开标签权限拒绝1/1。真实 SDK-free HTTPS: UNESCO exact等值查询200但0结果；依官方 Explore API v2.1文档改固定字段 fuzzy/no model expression（https://help.opendatasoft.com/apis/ods-explore-v2/explore_v2.1.html），一次新查200/899B SHA80bc673e…、唯一候选 property965 `Rietveld Schröderhuis (Rietveld Schröder House)` NL（身份/图纸/尺寸/许可仍未认证）。Crossref 对原Stockholm概念中文提示200/1577B SHA46a4f864…，total5907/5候选、相关度未核，不是实物证据。目录结果全保持 candidate_only/identity_verified=false/source_bytes_acquired=false、独立每provider一次，无重试。无真实模型或建筑资料原件下载；继续实际第三方权威原件与身份/许可绑定，不用候选代替实测。
- DXF 已跟随其他DOT #905 最新 dc2bb34，真实基线与本轮 `inspect`/model `audit`/paper `audit`/legacy `/2` 四种输出逐字节一致；原件10个纸空间记录未进候选，495诊断片与494冷读、7门弧、67+1遗漏；最新基线全量3374 PASS后追加新路径保留布局名拒绝，默认小样3/3，最终全量在途。无正式工程提交。
- 03:00 TOMO3D #909 Ready `cfe1128af0010772505c7f0a60ece8686a1d316c` 最新基线dc2bb34，最终3375本地PASS/3 opt-in ignored，真实exav核心2/2及实际CLI3/3复测。远端tree逐字节一致、真实mikidaren署名，10允许Rust文件；等待exact Windows CI。TOMOAI #67 Ready `599964cb80ab81f66ac9783ef5d49ae3b14a349d`，7文件远端一致，等待exact双平台CI。
- 03:02 知识卡后继独立候选已接真实本地 MCP facade + 独立stdio `construction-knowledge-mcp`；真实合成卡内存 MCP测试1/1，实际两本地进程stdio测试2/2（同会话读取、跨会话句柄拒、普通Agent MCP工具列表不暴露、错pin退出2无stdout）。真实库目录仍无法枚举，尚未读取/摄入实际书籍卡，没向远程模型外发。用户休息期间不请求登录或补数据；继续本机质量/效率链路。全量候选在途，待#67合并后再独立发布。
- 03:04 本地知识 review MCP 后继独立候选全量328 PASS、23 opt-in ignored、0失败；合成卡固定库SHA、两项工具、可信本地2进程验证、跨会话/错pin拒、普通 Agent 无工具。用户链接资料库内容仍未实际取得；不声称已读真实书籍，不自行外发。待 #67 exact 双平台绿后独立发布 P8。
- 03:05 用户改用另一协作者的共享 Drive 目录。实际只读浏览确认目录可访问，当前可见6份来源PDF，尚未出现知识卡文件；不下载原书、不擅改共享内容，不将其外发。待原创建筑知识卡逐步上传，按需导入本地 review。
- 03:06 #67 exact CI51142684468 Linux/Windows success，已 squash f584621d3cc0955a5ab6089925e32f33a16fa449；P8以此最新主线为父，代码使用已实跑328 PASS的独立local MCP候选。
- 03:11 #68 首次 exact CI 51144565030：Linux成功，Windows默认门因合成知识卡 fixture 被 Git 自动CRLF转换而与既有严格raw SHA不符，禁止误合。修复仅对 `benchmarks/construction-knowledge/*.jsonl` 增加 `-text` 字节保留规则（与既有研究fixture策略一致），不放松任何生产 pin 或测试固定摘要；独立Git core.autocrlf=true checkout 实际 `text: unset` 且SHA仍034da6e5…，待新head Windows CI。真实CRLF原卡可由实际字节计算并固定自己的SHA，独立本地解析/协议成功；不做生产自动改写。
- 03:11 TOMO3D #909 exact Windows CI51143165506 success，已 squash b7123382b79bdf2333afe2804ed30062d6330d36。适用 Rust workspace + Tauri check，WASM/前端按路径scope跳过，不冒称全部WASM。新版 native_review 的 TOMOAI 宿主候选实际 `agent-review-cad` 两次真producer + 冷context：494曲线、7圆弧，67源+1原生ellipse遗漏，单位mm=>m，源SHA不变、隔离临时文件清理、拒绝无确认/两个错误pin/no-clobber；3D/高度/严格全档/工程写权/提交全部 false。新旧 verifier 实际5/5（首次 include-ignored 缺旧fixture env导致2测试失败，使用独立最新 native baseline真实原件产物后完整复验）。新真实小型DXF的独立原始report/bundle三文件共17489B，默认测试验证3曲线/1圆弧/4源+1原生遗漏、坏半径/坏pin拒。全量329 PASS、24 opt-in ignored、0失败；fixture `-text` 策略独立Git CRLF checkout三SHA均不变。待修复后的 #68 合并后独立PR，本轮不把本地审阅说成完整建模。
- 03:17 目录→官方记录 P10 独立后继候选：同一宿主轮内实际UNESCO catalog短lead 1→property965，再固定官方原始登记查询HTTP200/17375B，SHA670b8d348c394c8464b5a061c81bde46195c263394bc1e466353df2b8f1725d9，官方单件candidate、inscription2000、国别NL；源原件/receipt仅本地可重验，identity/rights/measurement/source_material/execute仍全部false，selected_component null。真实两 distinct canonical transport each1、重复同动作拒；现有wiki与catalog共享canonical memo，实际fixture缓存成功复用/失败消耗、外来lead/父组/证据范围拒。官方记录有图像索引/英文caption，但作者及版权为空，未下载、未送模型；下一步独立主源身份/确切图像许可/视角/年代绑定，不把登记当建筑测绘。实际官方单测4/4、本地MCP负向1/1、真公网opt-in1/1；全量333 PASS/25 opt-in ignored，0失败。待P9合并后独立PR。
- 03:20 TOMOAI #68 fixed head 02c829d0 exact Rust CI51145930365 Windows/Ubuntu default+optional success, squash 450d7744ede8b5c7126ceed1dd676cdc0bccf325。#69 P9 native CAD host Ready head 9d30fa2383138bcc6ce898f6ac258030427b33ba，从 #68 squash 为父，8个远端blob与本地freeze全部一致，exact CI51147400234 在途；当前不声称合并。P10 independent local candidate still frozen, additional deadline preflight issue found before release: insufficient window consumed grant/action/cache without any transport, real old local red; awaiting independent fix and focused tests before new full test.
- 03:25 六老代理复用状态（无法重新核实型号）：A1 independent identity/photo gate patch ongoing, one official catalog row or decoded local image is not building identity nor specific provider attachment authorization；A2 registry short-deadline/cache two local tests fix pending compilation；A3 support nominal graph independent witness six true native fixtures, raw strict good/gap/intrusion and pairwise unintended side/overlap/edge distinctions；A4 real cold support verifier candidate compiling；A5 trusted local summary preview candidate compiling (selection<=2, <=1500 UTF8 bytes, no provider egress)；A6 actual real-MCP skill/schema input measurement reconstructed old first C3 frame 39,716B vs shorter complete-schema policy 20,776B(-47.69%), no new model call or real latency claim. Root staged compact policy with preserved schemas/description and simulated model/actual MCP integration tests; not applied or run yet. Wall regression rerun on newest pinned #909 binary in progress; no new real provider call (previous unknown not replayed).
- 03:28 #69 exact CI51147400234 Windows/Ubuntu both default+optional success 已 squash eec4082693e1d68977173f56d9f41cad0a8c1bc5。P10 deadline preflight fix 已应用，旧行为真实无传输却(1 grant,route spent,1 cache slot)复现；修复后单路 Cargo 正在跑，未称通过。六代理的隔离编译资源竞争（其中实际SIGKILL）已全部停止；逐项单路整合，避免争抢并降低成本。下一步 P10 全量，再原生 support/identity/photo/knowledge/compact。
- 03:28 资料 Drive 刷新：此前只读看到6份来源PDF；本轮旧 tab不在、重新打开导航超时，尚不能确认新增卡，未尝试下载原书/外发。最新 #909 原生 wall关联4项回归因同机资源拥塞取消（exit130），待单路复验。实际原生支持独立6档已完成，冷审适配器未过 gate；精确材料接触绝不自动吸附，不等结构承载认证。用户已获五行实报。
- 03:30 P10 deadline preflight 修复后真实 Session 两项默认单测 2/2 通过（无传输预算不消费；cached non-HTTP memo 短窗口仍须独立授权，0传输），旧红例已验证。不伪造 HTTP，保持 attempted failure tombstone；待全量 gate。为避 tmpfs/内存拥塞，将可恢复的生成构建目录/缓存迁至 workspace 并保留链接，不删除源码、日志或真实样本；后续单路构建。
- 03:34 P10 修复后 full `cargo fmt --check` + `CARGO_BUILD_JOBS=1 cargo test --locked --offline --all-features` 实跑 **335 PASS / 0 FAIL / 25 opt-in ignored**，exit0。实际 short-window Session 2/2 已包含，真实公开官方登记原件验证此前独立跑1/1（不重复请求）；不把登记或解码当身份确认、图片许可或尺寸。P10 独立更新树准备以 #69 squash eec40826 为父提 Ready PR，待 exact CI。清理仅两项已停止的本次生成 Cargo cache（1.1GiB、237MiB），保留所有源、补丁、日志、真实档样及其他DOT目录。
- 03:35 #70 Ready `9dc04c2ffda622b20872f93b87acb856d9565978` (new tree653ca7d4f76091365c5af992c804653e116b84a1), base #69 squash eec40826，远端5 blob逐字节一致；exact CI51150667213在途。
- 03:36–03:38 P11 新 native support gate 在真实 #895 pinned CLI 与最新 #909 pinned CLI 各实际opt-in 2/2 通过：新生成根档（200+240=440）真实 cold f1→f0、signed_gap_ticks=0；10+200→210 严格拒收 -88 ticks，未写 agent-draft-result；再次冷审得到相同报告。独立6组原生档 verified exact + global edge、拒 raw gap40、raw intrusion−88、global undeclared positive volume、global side face。实际两次 native test outputs /tmp/tomoai-p11-real-314-1797968197774477020 与 /tmp/tomoai-p11-real-333-1797968284336644783；只支持 bounded 平移矩形实体、显式 vertical bearing，相邻边/点不作承接，anchors仅名义；不宣称承载安全、测量、持久语义关系、任意曲面/旋转。只接当前使用的有界 exact dyadic 算术，未将尚未生产接线的圆环/宽乘算术当作产品测试。更新 architectural-detail skill v6和当前MCP schema描述，显式 support_graph 声明，新 Agent observation 仅 nominal、actual raw false；新真MCP模拟provider扩展正在完整 gate，未称绿。待 #70 合并再独立PR。
- 03:42 #70 exact CI51150667213 双平台 default+optional success 已 squash `24e57fdc5620c0494684c2394be11095d389e078`。P11 初次完整 all-features gate 340 PASS/0 FAIL/27 ignored，真 Agent MCP nominal support observation通过。追加实际 occurrence/object/definition UUID及 clip 顺序，显式拒原生 graph source omissions；新独立身份测试初轮1/2失败（global-raw-edge实际一个root实例，原测试错误要求两个不同instance；仔细复读原档，修成 exact 2实例同定义对象、global-edge 1实例不同对象，不改 gate）。最新明确再跑真实opt-in和全量，尚不提交。六路复用代理后续仅只读，无资源竞争；真实 CAD D-102 来源证据：两段 A-WALL x[6125,6275]中心6200, 厚150mm；y[0,1700]/[2600,4200]与封端/900mm门弧同缺口，门 hinge(6275,1700)。D-105同900弧但gap平移100mm不能吸附；D-101弧900/gap1500不作门洞宽。W112窗口候选仍未知窗台/净高。尚只读证据，不把未证CAD墙高度当建模完成。
- 03:43 P11 final after source omission & actual UUID correction: latest #909 pinned CLI actual ignored gate **2/2** (opposed positive/micro-intrusion fresh actual cases and 6 independent cold artifacts; exact two instances share native definition object, global edge one instance distinct objects; source omissions mutated rejection). New proof includes instance/object/definition UUID and clip XY order, legacy undeclared layout unchanged. Full cargo fmt + locked offline all-features gate **340 PASS / 0 FAIL / 27 opt-in ignored**, genuine MCP nominal observation included; final actual artifact /tmp/tomoai-p11-real-333-1797968529493891902. Ready P11 release from #70 squash main 24e57fdc, wait exact CI. 后续 compact policy+terminal reason已隔离重基预备，保留P11真实支持schema；还未应用/实测。
- 03:44 #71 Ready `98bea2de0546e876c22fe6983ceaf4c02c7e657f` tree9d1bc8b337710664bee292d623873664bb4b7eee，15远端blob与本地freeze全部一致，base #70 squash，等待双平台CI。03:45 latest #909 native real `associated_wall` opt-in four实跑 **4/4 PASS** (60.28s)：原墙同关联滑杆、邻体/冷Undo+Redo、foreign/stale/unsealed/odd拒、host preview→一次confirm/不重放与实际CLI；不称桌面已联通。P12已在本地应用 compact/terminal reason（保留完整真实 schema 与说明，纯概念短policy、长纠错仅hash/keys、未知终态不选候选、真实网页终态细分、冷checkpoint gate不变）。真实MCP/模拟provider测量与全量在途，未声称实际付费成本/延迟改善。
- 03:52 #71 exact CI51152602785 Linux/Windows default+optional all success，squash `c36371097428dd14a4cbf78417f1f88c0e13ea96`。P12 current full locked offline all-features **342 PASS/0 FAIL/27 ignored**（真实MCP协议7/7，loopback4/4，首frame实际41,680B→22,466B，减19,214B/46.10%，无新增模型轮、全部schema+description逐值一致；长纠错payload hash绑定、unknown已取本地候选仍不可选/execute，typed terminal不猜远端效果/费用）。初次测试编译 SHA256 Array不实现LowerHex，修正为逐字节hex，后续完整通过。2026-12-23 03:52 Drive目录实际再打开成功，仍仅6份来源PDF，无知识卡/manifest可见，没有下载整书。专业卡的真实导入/本地摘要补丁已交待验。新独立盲测 actual provider 运行中（本轮prompt非既有unknown重放，明确纯概念双联展示架），真实两段模型返回调用 `component_layout` 且自发声明 `support_graph`，第三决策在途，不称草稿已生成或实际token节省。
- 03:53 P12 **真实新盲测未达到可建模**。official OpenCode CLI live: DeepSeek free明确拒(7.901s)→Iceman free明确拒(4.793s)→SubQ Savant free两次有效返回(83.947s/55.818s)共已报告24,835 tokens(已报告cost 0；full_billed_cost_known=false)，第三有效模型回合仅step_start后本地deadline150.007s、unknown_no_replay，0新native档。两段真实模型均主动用 component_layout + support_graph；同原参数用真实本地MCP独立复核（不再请求模型）分别拒 `support_anchor: every graph root must be explicitly founded` 与 `support_undeclared_contact: unit-a.base with unit-b.base`。具体现实卡点是支承图名义根角色与重复单元意外/非竖直面接触，之后服务本地超时；不得靠放宽精确门禁、自动移动或补图冒称生成。新模型本轮不重放；下一增量给模型/用户明确缺/多根 selector 与实际面接触轴、支持/非承接边界，后续只在明确意图和实际原生冷证明下扩展。无付费模型实际运行。本轮新盲测 local prompt SHA302edf3d…，完整receipt/body保留隔离 `/tmp/tomoai-p12-live-blind.YJZF52`；纯概念、无网络资料源/私有附件披露。
- 03:54 #72 Ready `7eab2da2fb87b9e7e56d3cf315d4527b97c57637` treea24e77d8a34e5771b3dbdb54c26863a1e04a66b0，5个远端blob逐字节一致，base #71 squash c3637109，exact CI51154751154 在途。P13 support diagnostics 独立候选已应用，原 cold gate no snap/no publish；nominal 真实MCP **3/3 PASS**。直接将两份真实模型已生成候选不经模型再送本地 MCP：第一保留拒收但具体量化 `missing roots 0; extra anchors 12; first unit-a.post-back[0]`，第二 `axis x lateral contact unsupported; clearance only if design allows; unit-a.base[0] with unit-b.base[0]`；不是 provider 重放，不改原候选，不将 lateral 接触误作承重。新增 actual cold diagnostics sidecar与全量在途；计划另开发 v2 explicit non-bearing lateral_contacts，DAG仅vertical，真raw exact FaceId，无默认吸附或自动纠正用户设计。用户03:52资料Drive仍六原书、未见原创卡；P14+知识本地导入/摘要、CAD typed wall candidate与A1 host gated named concept待串验。六旧代理已复用且大部分隔离交付，模型型号不可核；一旧代理另隔离设计/代码 lateral v2，不编译。
- 03:58 P13 typed local support diagnostics final locked offline all-features **342 PASS/0 FAIL/27 ignored**, fmt green, real nominal MCP3/3、latest #909 actual cold ignored2/2（含独立六档真实分类/原值/IDs及新造正反原生）。实际新异常档 `/tmp/tomoai-p11-real-882-1797969404263482160/micro-overlap/support-diagnostic.json` 为1320B，bounded first_issue declared_z_overlap，raw XYZ交区且Z 88 ticks、signed_gap−88、真实上下 f1/f0和同一实例不同object ID、source/final SHA，保持 structural_safety_assessed=false/ project_write_authorized=false、没有 `agent-draft-result.json`。成功档不生成失败诊断。无自动吸附/更改/外发，网页仍只代表拒收，后续新通用 lateral /2明示侧面非承载关系单独接线。P13可独立冻结，#72 exact CI绿合后发布。
- 04:01 P13 frozen tree943733023b56eb6257a69f20caaa6568a0497133 awaiting #72 CI/merge. P14 explicit `component-support-graph/2` lateral X/Y non-bearing contact candidate已用现行#909 pinned native actual ignored **3/3**（独立6旧档、fresh旧v1两档、新v2 X/Y真实正档及两微差拒档）。新输出 `/tmp/tomoai-lateral-real-999-1797969634822680431`。旧v1 receipt/strict graph 保持；v2仅明确侧接、不进vertical DAG、各自anchors、不自动吸附；新版Skill v7/MCP schema+short policy。focused actual agent+component MCP通过7+3，实际新版完整首帧44,472→24,883B (−44.05%，仍非真实token/时延)。当前all-features full在途；额外真实MCP fake-provider mode15 lateral v2 observation patch已隔离待应用（保存旧v1、证明lateral count分开），完整验收后再冻结。未重放03:53未知provider、不将v2测试当实际模型生成。
- 04:02 P14 lateral /2 final actual real MCP Agent observation 8/8 (new explicit two X侧接分开于4条vertical bearing/4 anchors，raw false/执行false、2逻辑provider fakes)；完整 locked offline all-features **344 PASS/0 FAIL/28 opt-in ignored**；真实latest #909 native opt-in3/3此前已过且本次仅新集成测试未改生产。X正档实际f5→f4，Y正档f3→f2，raw normal gap0/正面积clip/不同实际instance UUID且共享definition object，载荷不认证；raw x gap+40和overlap−88分别typed sidecar、无最终draft。Generic schema2 显式侧接，不进入bearing DAG；旧v1回执保持。待 P12/P13逐波CI后独立提交，勿混下一身份/知识/CAD。新版actual首帧44,472→24,883B(-44.05%)，真实付费/免费模型质量尚未测，03:53 unknown不重放。
- 04:03 #72 exact CI51154751154 Linux+Windows全绿 squash `385a8c3315d32f281dfd92c275ac02cb3daf1ecc`；#73 Ready `bbd665350fe06702490a9c6297c6c828db54f5b5`, tree943733023b56eb6257a69f20caaa6568a0497133, base #72, 7 blob逐字节一致，等exact双CI。P14 lateral冻结 tree06bae0cab6cfaaddc258af9ca36f1548943d5b46（10文件，待#73合并后发布）。04:04 P15 独立A1命名概念/资料真绑定后继已由旧代理重基、root应用：照片/单登记不自证 identity/许可；独立宿主明确 `--allow-assumption-preview` +原prompt SHA可在合格软愿望下先出带假设标签的隔离概念，硬证据/真图/测绘/现工程不可降级，无照片原件外发。真实MCP+unit+全量在途；未称实际模型成功。03:57五行汇报已送，下一约04:27。
- 04:05 P15 首轮真MCP2失败定位：真实 `tomoai_ask` goal字段为 `goalKind`（camelCase），旧读取 `goal_kind` 导致已授权软命名概念错误掉到非预览路径。根因改两处读取（包括离线reference gate），真实重新验证 NAMED_SOFT `goal_intake/reference_reconstruction/public_research`；重跑真实MCP Agent 11/11（授权named assumption、错SHA/硬目标/伪照片/伪尺寸拒、三种普通下载/解码/registry候选不自证），公共scope3/3。继续 unit/full + latest真实native概念绑定验证，不发送实际照片、不称真实还原。#73 exact CI51156608387 在途。
- 04:12 #73 exact CI51156608387 Windows/Ubuntu all success，squash `e08bb88a157d52a3a97e585b813a564005854665`；#74 Ready `13b6612e26d7c6630ea132f3f121796469b6a2b5` base以上，tree06bae0cab6cfaaddc258af9ca36f1548943d5b46，10远端blob逐字节核（STATUS短时连接结果异常后独立重查 exact afc05633…），等exact CI。P15 final full **350 PASS /0 FAIL /29 ignored**；实际 latest #909 agent native opt-in **3/3**，新named assumption fake-provider/真MCP/真native独立档的 binding原promptSHA、named completion/identity/measured/source/asset egress/project write全false，source_bytes未使用；实际冷 checkpoint SHA及持久receipt一致。关联墙实际最初因虚构概念colon语法 classifier goal_clarify 拒，根修显式虚构概念/冒号边界并增强硬1:1/现状冲突拒，unit decision3/3，实际原同一墙fixture重跑4/4，full绿；不改native几何标准。P15 code-only frozen tree a08c297e5ea7074629571ef9f4006c638f8ce429 base P14，尚未提PR。新真正独立 named wish ``查公开资料，把巴塞罗那德国馆做成可编辑的建筑模型，先看大致外观。尺寸可合理假设、方便调整。不要求1:1。`` local goal_intake/reference_reconstruction/public_research SHA99907c10…；显式 trusted host assumption-preview flag，初始概念不查资料、不原件外发，用户愿望未认证，官方 carrier single fresh process在途；不重放此前unknown。最终验收须实际 native产物；没有不伪造效果图。
- 04:15 P15 真独立命名愿望 blind **通过实际隔离原生概念出档，未通过真实名作复原**：官方 OpenCode 两free明确拒(DeepSeek5.427s/Iceman6.118s)→SubQ free两有效57.497s+98.668s，共22,465已报告tokens cost0，full billed cost未证；第一真实model call `component_layout` explicit_concept，经真实MCP准备 receipt5，第二14 output tokens但7519 reasoning、98.668s仅选定finish，证实下一任务可优化一次可选同call选择。真实TOMO3D #909 native `isolated_native_document_verified`：16体（8柱、台基/顶板、4墙及玻璃、水池），1个Block定义、1实例、1组、7材质、16实际边界/16定义archive保持，未声明支承图/保护空间（0），非结构安全/测量/照片比对。原始checkpoint SHA635d4f82c317d06d7610c285896fdf00bd4430c5774bcc650226ea6391aaa06b bytes795040与receipt一致；实际 native `render-exact --assembly-view` iso/4view 1200×600 body16、源档未改。实际画面仅粗略单层亭体/屋盖/池，缺真实建筑多样细部/布局证据；host binding `named_reconstruction_completed=false, identity_verified=false, measurement_verified=false, source_material_used=false, asset_egress_authorized=false, project_write_authorized=false`。新 prompt SHA99907c10…；原完整实际本地 `/tmp/tomoai-p15-named-blind.CEx5d1/`。本轮不发实际照片/原件，不把概念或图像当测绘，不入正式examples，私有保存本次真实图/原生档待用户查阅。P15实际最终350 PASS/0 FAIL/29 ignored；latest #909真MCP+native sim provider实际3/3、真实关联墙4/4（已修根因，日志 /tmp/tomoai-p15-assumption-wall-retest.log），actual provider 另计；两者严格区分。P15待#74合并顺序发布。
- 04:18–04:19 P16 professional card import + trusted local preview final locked offline all-features **354 PASS/0 FAIL/29 opt-in ignored**。真实合成 JSONL host+CLI导入2/2（原字节pin、初建/追加、重复/坏source/错pin原子拒、命令式文本仅数据），真实 local stdio MCP2/2（普通Agent无工具、错pin无协议、跨会话句柄隔离），知识内核3/3及真实宿主 preview 2项（最多2卡1500B，保留来源/单位/适用限制、超长拒而非截断、不新增MCP/远端权限）。Skill v8 exact importer入档方式；新论文008-contract-preserving-agent-context-and-unknown-outcomes.md 记真实bytes/失败轨迹/相关公开预印本/可复现实验设计，不冒称创新或真实延迟节省。真实Drive知识卡仍未取得（03:52六原书，不下载/外发），本轮只合成合法测试；待真实原创卡/manifest后再实际摄入验证。P16独立冻结在P15之后，待顺序发布。
- 04:22 P17 optional finish_if_prepared final `cargo fmt --check` + all-features **357 PASS /0 FAIL/30 ignored**；实际MCP Agent13/13，真候选1逻辑轮与默认/false 2轮同 Value，伪造ID/坏类型/invalid/unknown/离网格/篡改MCP/严格研究均不选、不写；latest #909实际 native 1/1：模拟provider同一合法plan的一轮与旧两轮各走真实原生，冷master checkpoint **逐字节相同**，一次性拒重放。首次观测的真实named P15 finish-only 14 output+7519 reasoning/98.668s 是优化动机，尚非实际改进证明。
- 04:26 新实际 **free-only** 双联长凳盲测成功出 native（distinct prompt SHA42d7a542…），两free明确拒 DeepSeek11.414s/Iceman7.151s→SubQ四有效回复45.397/22.730/48.282/26.419s，已报告33,461 tokens/cost0（总账未知），前两实际编译拒（同真实参数纯本地复查：2额外anchor首先 bench-a.seat[0]；未声明X侧接 bench-a.seat[0]↔bench-b.seat[0]），第三实际model修正、自主声明v2 lateral，第四实际finish。未选择optional inline flag，不能说真实单轮或速度节省；拒收未弱化、真实修正路径已验证。latest #909实际native checkpoint SHA d59f56e64c63a5b5c354cd0595b235b592fbfdc029cee0f0e91f7dfea744b90a bytes130882与receipt一致，1 Block definition/2 instances/1 Group/2 materials/4实际闭体，2 vertical+2 lateral正面积实际paired face contacts zero raw ticks（X f5→f4），冷scope explicit_vertical_and_lateral_rectangular_face_contacts，结构安全/正式工程false；无protected void声明，形态是简单实心底座与坐板，仍非精细构造。真实 native renderer四视图4体 SHA4845e5d76dc956bd6e7e0da11f92294ea614bd137e19980c9344453d8999c42f，原档不改；实际完整单轮盲测目录 /tmp/tomoai-p17-inline-blind.lKT0Ob，非case专属脚本，不入examples。私有保存图与原生档待用户查看。04:27 汇报已含德国馆实际粗概念附件、#72–74合并、#75 CI、当前知识卡未到。04:22 Drive真实再次查看仍6原PDF无卡。P17此版本可冻结，待顺序发布，并继续CAD typed wall候选。
- 04:29 #75 exact CI51160226360 both success squash `bd7534d9b493b11d2a84350a642886b49f7f3fa0`；#76 Ready `eabcf0dbc9800e3397ee2b54f62943ffc01f1370` base以上，treee3bbd93ac580ababec7fa98c28d4fa3337c672b0，12远端blob一致，exact CI51162165196在途。P17独立冻结 tree396c5a37237789de022e0c24a1471e93a982b664，3文件，待#76合并。
- 04:30 P18 typed local wall-band candidate 真 #909＋实际公开exav D102实跑成功150mm墙厚/900mm缺口、7明确源片、67源+1原生椭圆遗漏保持、高度未知；D105有真实hinge错位拒、D101半径/洞宽不一致拒。`smoke.py`实际3/3且原件/隔离scratch保护。初始全量357 PASS/0 FAIL/30 ignored但尚无默认新功能fixture、unused alias警告，根进一步用独立ezdxf1.4.5生成小型7曲线真实CAD（audit 0，6条墙/洞封端线+实际block插入旋转门弧，未伪造receipt），native真inspect及prepare两独立出档，固定源及receipt三SHA，添加新默认真冷验、错pin/selector/几何拒及CRLF字节固定；去unused alias，正在复跑最终。P19旧代理另交隔离索引候选层，新真实oracle结果7门弧中3候选D102/103/107，不能按层名或最近邻猜，待P18顺序完成。
- 04:32 P18 first typed source-selected wall-band gate final all-features **358 PASS/0 FAIL/30 ignored**；new default independently generated ezdxf1.4.5 audit0 real mm CAD source and two native cold receipts **1/1**，实际7实体/150mm wall/900mm gap/中心线两段、旋转Block门弧和封端、原始source rail/高为空、无3D/写权；触发stale/duplicate/wrong-line拒。三raw pin经真实 temp Git core.autocrlf=true 复验 unchanged (fixture text unset)。真正公开exav actual smoke **3/3**（D102同两真墙带+封端门弧，D105 100mm错位、D101 r≠gap拒，67+1遗漏保留）；没有脚本替生成用户房屋，不称整图语义/高度已核。P18冻待顺序发布。P19通用索引候选patch已复用老代理重基（新default真实fixture保留），继续根单路实现自动列候选，仍不猜高度。
- 04:39 P19 bounded generic cardinal wall-band search final locked offline all-features **360 PASS /0 FAIL/30 opt-in ignored**; genuine latest #909 cold verified source exav actual search and CLI smoke: 494 admitted fragments, 382 indexed whole-mm cardinal lines, 95 search-excluded lines (separate from import omissions), 7 door arcs, 10 other fragments, 3 strict candidates (D102/D103/D107), 4 unmatched; original 67 source +1 native omission, duplicate aliases retained, 69 actual work units, profile complete, no wall height, 3D model or project-write authority. Source SHA ad78cc54…; fresh actual-search.json local oracle, no case-specific geometry generation. Initial typed slice compile error repaired, 3 targeted tests then full green. P19 frozen after P18; knowledge #76 actual CI51162165196 Windows/Linux success squash a76e5546786ab8f3d716c900ec659bc3d171b702; #77 P17 Ready head 0d84483dddf53978614e68e84c8ae9a21a542c95, 3 blobs exactly match, awaiting exact CI; no claim of real model adopting inline selection.
- 04:45 P20 source-selected CAD wall portal local preparation final **361 PASS /0 FAIL/30 ignored** + cargo fmt; actual raw public exav D102 original 150mm wall, exact chosen XY[6200,0→1700;2600→4200] and 900mm opening. Host local source re-pin and selection review then explicit *concept assumptions* base 0/wall height 3000/head 2125, single shared BluePrint thickness control, independent isolated native #909 bake produced 3 closed rectangular B-Reps, original source unchanged, actual checkpoint SHA032d09bd34f64eb4843469bb3b1d5b2b7fdca9529baddbd0e965dc3bd87a4fc8 in two real runs, nominal 1.603125m³ and independent Fraction display/probe oracle within 1e-9; exact raw seam certificate and UI/associative updates NOT yet verified. Three separate solids, no fuse, no door leaf, not as-built/structural/project write; local CLI explicit caller basis distinct from verified host user authorization, design base not source chart Z. Smoke uses manually invoked generic native bake only as independent validation, not proof of source-bound host execution or built-in agent end-to-end. P21 window review isolated candidate received; P22 source-bound host execution and true raw geometry gate candidates underway (no EPS, no snap, no external self-asserted receipt); release order #77→P18→P19→P20→P21. P20 final tests and actual log /tmp/tomoai-p20-final-{full,actual}.log.
- 04:49 P21 strict six-stroke same-occurrence window-plan search final **363 PASS /0 FAIL/30 ignored**, cargo fmt. Actual rebuilt CLI + pinned #909 + original public exav: 3 independently supported frame candidates W112/W114/W120, 2 unmatched 11A/11C, 3 whole-mm-grid exclusions; W112 axis x gap [3600,4500]mm, width900, wall thickness300, independent jamb aliases3+3 preserved, source 67 + native 1 omissions remain; indexed382 line, exact whole occurrence, no furniture guessing/no nearest/layer/name inference, budget/ambiguity explicit, height/sill/head/3D/project activation unknown/false. Default 2 genuine coordinate tests and real CLI smoke passed; tests/p21_cad_window_smoke.py available for independent repeat. P20 frozen tree5786fac31e8f01ed7b091a37a76a85b1844e0efd; P21 freeze dynamic current base P20. P22 exact raw cold proof/host execution candidate next: genuine D102 native cold Fraction arithmetic shows all raw side slab boundaries and two contacts exactly coincide, native 0.9000000000000001 raw rail differs nominal 900mm; no epsilon or adjustment allowed. Actual new product gate not yet tested; no live link/associativity claim.
- 04:55 P22 actual source-bound local host execution + independent exact cold geometry final **367 PASS /0 FAIL/30 ignored** (new 3 geometry +1 host default). Actual same-run product CLI D102 revalidates original source/pick/bundle/native/explicit vertical concept and internally compiles + bakes, native cold checkpoint and editable graph SHA in one no-clobber archive; real two complete invocations identical archive SHA7a6af06e1a4206f487d16ddbf09f50a64b74a947db2442f2c1dfc6d187df3981, exactly 3 closed native independent boxes/plane charts/full trim-master/two opposing FaceId contacts with **zero raw gap**; Fraction external probes and no positive overlap, original raw source unchanged. 2^-62 tick factor certificate deliberately distinguishes actual dyadic bounds from nominal 900/150mm, rejects rather than eps/snaps, true 2D source height unknown, explicit concept base0/H3000/head2125 only, nonfused/non-door-leaf/not structural/not surveyed/not persistent association/no existing project change. Atomic local boundary rejects forged plan digest, no confirmation, existing target, replay/no-clobber. Independent ezdxf1.4.5 actual source generation + native/host four controls: negative-x cardinal X positive (raw zero contacts), microscopic raw gap and raw intrusion both refused at station, mismatched raw top similarly rejected, no output; 4/4 actual, one true success and 3 expected refusals. Two genuine raw portal fixtures verified same SHA under Git core.autocrlf=true. Real CLI smoke scripts retained (no provisional flag accepted). P23 independent actual agent-local-cad adapter patch candidate received, needs rebase different smoke script and root tests. #77 P17 exact both success squash 962762b293042932e74da4bc02efa497aaf7ab06; #78 P18 Ready head478f36c5cbf284f15e115e81c0bc23592da6e203, 9 blobs equal, run51166555417 in progress, subsequent P19/20/21/22 ordered; Drive confirmed 04:50 still 6 raw PDFs, no professional cards, no download/egress. P22 true local host, not yet actual built-in agent intake or desktop, no claim of user click; P23 addresses actual local routing.
- 04:57 P22 publication hygiene adjustment: raw CAD-derived native session/body and candidate files are intentionally kept local and are **not included in repository tree**. Two byte-pinned true cold-archive assertions now explicit opt-in via `TOMOAI_PORTAL_LOCAL_FIXTURE` pointing at the actual locally created candidate.json/native.json; real `--include-ignored` targeted 3/3 (includes shared dyadic arithmetic) passed, final default all-features **365 PASS /0 FAIL/32 opted-out** (30 previous +2 private archive tests), actual total 367 distinct executed validation tests; the two product CLI smoke scripts independently regenerate from selected source locally, no different test standards. Both real D102 host runs, X-negative positive and all three micro-geometry refusals retained. Actual repo publication contains only production code and reproducible test scripts, no raw archive fixture. 04:57 user five-line report delivered with real blind bench preview/archive attachments; no repeats. P23 smoke must be adapted without restoring removed provisional pass flag.
- 05:00 P23 actual local Agent intake final **366 PASS /0 FAIL/32 opt-in ignored** (includes real MCP routing targeted1/1; previous P22 actual private 2 still independently passed but not counted default). Actual `agent-plan-local-cad` product route receives ordinary Chinese wish “我给你一份CAD，帮我把这套CAD建模建出来。” and explicit local operator source/pin/7-fragment/vertical design choice, real MCP `tomoai_ask` confirmed CAD reconstruction, then local one-shot P22 actual native artifact; **0 provider attempts, 0 provider payloads, 0 model calls, 0 network**, MCP tool1; original raw DXF unchanged; source/recipe/exact raw proof archive SHA929fefdeab2977a6ddf4b9bf8c90d1eb68b2b94fc113852f4c62a7a54c97e6a3, three real closed independent bodies/no positive overlap/two exact seams/aperture probes. Negative local no confirmation, non-CAD prompt, explicit diagnostic-only conflicting prompt, forged plan digest and existing/replay output all refuse. This resolves one **selected wall portal** via actual built-in intake, not whole drawing/floor/actual desktop click/associativity. P23 new dedicated reproducible smoke no provisional pass flag; no actual provider invoked. Research hypothesis note 009 (primary related design-alignment ICCV2025, exact-predicate literature, reverse-parametrization preprint) compares source- and constraint-aware parametric reconstruction, no novelty claim. #78 exact both success squash a36b100aed26df7a031963838ec7a5bb8cf6eabe; #79 P19 Ready head eab6f29ec516ec68069daaa7515838132c493f2a exact CI51168272002 in progress, 5 blobs equal. P22 code+repro scripts only frozen tree e634967dae811d4f1f37a5196b96c8213a8c177c, raw archive remains local. P24 old lanes plan zero-model source/previous archive pinned thickness re-bake; nominal centerline unchanged but raw midpoint drift must explicitly disclose, compare raw jamb/Z unchanged; no claim of live edit/UUID/Undo. User 04:57 report sent, next ~05:27.
- 05:09 P24 parameter-only source-bound isolated successor final **368 PASS /0 FAIL/32 opt-in ignored** (real default two new recipe/preflight tests 2/2, initial module filter mistakenly 0 not counted). Actual D102 product twice independently generated **150→240→200→150 mm**, 0 model/remote, same nominal XY skeleton and 900mm opening, same raw jamb/vertical stations and 2 exact paired-face seam gaps zero at every step. Prior raw archives immutable, fresh isolated native true 3 closed independent B-RePs, final graph and raw native master checkpoint **byte equal** to original (SHA032d09bd34f64eb4843469bb3b1d5b2b7fdca9529baddbd0e965dc3bd87a4fc8), NOT live edit or persistent UUID/shared Undo. 240 new cp SHAac16e80c..., 200 cp SHA94a3e47f...; raw cross midpoint change numerators -640,-4352,+4992 over 2^63 ticks/m disclosed, nominal center fixed but raw midpoint not claimed bit invariant. Source original 150 always separate applied thickness; no-clobber/wrong predecessor pin/changed raw request/odd/no-op/no confirmation strict refusal. Exact old P22/P23 actual archive SHAs unchanged 7a6af06e.../929fefde... after wrapper. New private native renderer 4view 3 widths all 3 bodies; comparison sheet derived from actual renders (colors are display differentiation, no surveyed material); user Library image libfile_fde3_f-f59579a6fa348191bc1d0ea08f8726e5_b673bcb526a88191a4f422dfa4a6a39f saved privately not sent; deliver next05:27. #79 exact both success squash 9619b429b8eab84b14083a8574291bdf0b1aeeaf; #80 P20 Ready head a46a8224936d2c64584c1062e54b161dadd9b526, 6 blobs verified, CI51170067354 in progress. P25 A independent host-reviewed source/view observation admission (named workflow root fix) and B typed reference building plan (actual component/void/group/material review) patches delivered, not compiled; P26 host operator design in work. No raw private CAD/model archive uploaded to repo, only local proof/repro scripts. User next05:27 report (04:57 sent).

- 05:17 #80 P20 first exact CI51170067354 Ubuntu success, Windows default success but optional fixture transport failed `public_source_acquisition::artifact_tests::original_and_derived_artifacts_both_checked_before_numeric_review` at `create_dir`: Windows error183 AlreadyExists, parallel same-process nanosecond timestamp collision. Fix test-only temp-root allocation atomic monotonic suffix + create_dir retry, added real 32-thread reserve-and-clean test; actual local target 3/3 with both previous source artifact tests, no production permission or geometry threshold changes. New exact Windows run required before merge. This fix is carried through all later frozen trees.
- 05:19 P25B strict reference-building semantic preparation + Windows test-only temp-directory fix final **371 PASS /0 FAIL/33 opt-in ignored** (2 new actual compiler tests; prior 1 added test-only concurrent root test; actual native building fixture separately 1/1). Real pinned TOMO3D #909 execution from same reviewed typed layout: 2 distinct Block definitions, 4 actual instances, 2 groups at independent vertical zones, 2 distinct persisted material slots, 8 source exact definition B-Reps byte-identical → 16 actual world components and 4 protected clear openings, 0 positive overlap / 0 protected void intrusion, cold document SHA72b7bc7903605ca9687497c51e89145eb13506393a9fb981c1acc7b3670d4775. Fixture is independently constructed concept frame assembly, not complete building/roof, not real visual reference match; front min-Y vs end max-X actual exterior distinct geometry, not mirror or recolor; exact native preflight rejects off-grid, no fake roof or triangulated substitute. User supplied NEW DOT3 card folder 05:10 and direct reply delivered; actual new Drive sample opened and privately downloaded only 28 original summary JSONL cards (69,610B, 74 component rows, 42 relation rows, 19 parameter rows), no PDF or CAD model download; selected models folder empty. Existing formal strict import incompatible: 28 missing rights declaration, 28 textual book-page citations, 28 descriptive geometric limits, 14 missing applicable material list, 2 equal-endpoint typical_range, other inspected units consistent. User informed, and actual masonry-lintel card reveals P22 geometry aperture is not load-bearing construction proof. Next compatibility quarantine+CAD sidecar, no active retrieval/external model egress or source rights assumption. #80 exact initial Windows optional test collision fixed, new head98525e3b690cbd36f15f286a448dd160796f944c exact run51172359422 in progress; all queued frozen trees rebased to include test-only fix. Root P25B based new P24 tree607dcd7f6a7be105e5087da21c55ec7e99be1cf6. Next user scheduled report05:27.
- 05:24 E-K DOT3 actual local compatibility+CAD asset link final **375 PASS /0 FAIL/34 opt-in ignored**, new real private sample opt-in 1/1 rechecked after final source, actual CLI `construction-knowledge-review-local --sha256` on same 69,610B original card bytes SHA112b159fd42f13d7c5ac8de0ad5b63edafd00de963330c7ff9cd4886058aeb8a: 28 cards/1 book/74 components/42 relations/21 exact unit values/40 unspecified quantities/28 textual page citations/28 textual verification notes/14 absent applicability materials/2 equal endpoint typical range rows [1,18]. Formal CLI same original explicitly rejects; wrong pin stale; no active index/rights/source publication claims/egress/execution, no original card copied to repository or model. New local `construction_cad_sidecar` 3/3 tests include real current synthetic KnowledgeIndex+session lookup→formal card-role binding, wrong/stale/cross owner rejects, actual independently generated DXF fixture bytes pins, 3DM selector format/axes/contact-intent/no-write restrictions, explicit signed axis normal for bearing intent; no DOT3 real CAD model available, no native geometry/structure measurements claimed. User-ready field guide `docs/KNOWLEDGE-CAD-ASSET-CONTRACT.md` private Library `libfile_fde3_f-c56899b83c648191b5c420dfe04e5516_b673bcb526a88191a4f422dfa4a6a39f` not yet sent, attach next report for DOT3. No raw PDFs/DOT3 card content externally published. E-K root based P25B tree77a07df06ba8cdbfe1768ae62be8d737de17da29. Real named-source research (not yet model): actual official Schroeder UNESCO965 raw registry pinned previous SHA670b8d34.., now actual wiki page/class/entity bytes acquired and official museum press HTML 73984B SHA3a44b75b… contains exact official exterior asset URL/subject/credit, original 227772B WebP1440x960 SHA174eaa7b… visually reviewed locally as two-storey asymmetric window/shutters/projection/contrasting color planes; copyright credit Stijn Poelstra © Pictoright © Schröder estate, no image/model external send. Current P26 candidate PNG/JPEG only so WebP is explicit unsupported boundary, not relabeled; public-source bytes local /tmp/tomoai-p26-rietveld-review. P25A/P26 operator isolated patches next. #80 new exact CI51172359422 Ubuntu green Windows in progress at last check; no premature merge. User scheduled report05:27 with true slider montage and knowledge contract.
- 05:28 P25A named reference review admission final **377 PASS /0 FAIL/34 ignored** (targeted correct `reference_observation::tests` actual LocalAgentMcp branch 2/2; first mistaken filter ran 0 not counted). Rust opaque source review admission matches exact prompt, run SHA & host epoch, independently bound SubjectScope, actual original PNG/JPEG source receipt+bytes/host local or prior approved perception review, enum cue projection only after exact payload approval; model can't mint identity/rights or use an old/moved scope. Registry alone, no evidence, hard 1:1, changed asset/scope, stale epoch or denied projection fails closed; source-informed **editable concept** not as-built, measured or full reconstruction. Native execution requires a current owner context, not old route. True LocalAgentMcp paths with simulated decisions only; concrete OpenCode operator next, no actual named model claimed. User 05:27 report sent with actual slider montage and CAD knowledge interop guide. #80 repaired exact CI51172359422 both success squash b0df73b232bc41224d3f2ef942a484776038e5ab; #81 P21 Ready head b3cdda3e207a6b3ef0d87eb021cf894e7869e88a, exact run51174092906 active. P25A freeze after E-K, no actual raw DOT3/official image files published. P26 actual operator and bounded pure Rust WebP requirement next; no original photo external transfer.
- 05:40 P26 reviewed reference operator + bounded static opaque WebP + exact standalone concept waiver fix final **381 PASS /0 FAIL/35 opt-in ignored**, true official source local WebP decode targeted 2/2 (one private original separately selected), actual operator binary integration 1/1, source admission prompt regression3/3 and actual goal planner standalone waiver1/1. New pure Rust image-webp exact0.2.5 (MIT/Apache, forbid unsafe, no build script) + byteorder-lite0.1.0/quick-error2.0.1 pinned official cargo registry/lock; no existing versions changed, not TOMO3D. Strict RIFF byte length, chunk bounds, opaque/static/alpha animation refusal, dimension cap and full decode; original WebP retained own MIME/hash, unsupported data refused. Actual official Centraal Museum exterior press original1440×960 WebP SHA174eaa7b… and original HTML receipts + actual Wiki/UNESCO identity sources jointly reviewed locally. Exact real `agent-opencode-reference-review` result SHA dc37a407ec3185b17d4447a171541e4d2667e9ebcaebcda00deedbe2790aabfd rechecked before/after goal fix same, approved preview public prompt +8 bounded host visual cues (no file, URL, image, raw source text, private card); provider0/network0/asset-egress=false/execution=false; source rights/measurement false. Same actual Chinese prompt now local `ask` **goal_intake / reference_reconstruction / public_research**, not false conflict on explicit standalone “不要求1:1”; mixed hard request still clarification. Root earlier full build linker bus error disk100%; only own reproducible root package generated target cleaned 7.4GiB; rebuild CARGO_INCREMENTAL=0 full green, no source or user data deleted. No actual remote model yet, next P27 true building cell tool + actual approved low-data blind run. #81 exact both success squash1b8599f29120b0064249b9d713f34128add42f68; #82 Ready head43c42d13603039faf907fc19b3d55cbdb3bbafad exact CI51176066454 active. User last05:27 report with slider and card contract; next05:57. P26 root data originals local only, code/test-only tree after P25A; no actual named reconstruction/no case script claimed.
