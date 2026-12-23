# TOMO AI（图谋智能）

<p align="center"><strong>简体中文</strong> · <a href="README.en.md">English</a></p>

**TOMOAI 理解设计意图，TOMO3D 持有工程，建筑师决定是否采纳。** 首个流程从一根选中的柱开始，完成阵列预览、本地改参、一次可撤销提交和独立读回。

[![Architecture v0.3](https://img.shields.io/badge/Architecture-v0.3-111111)](ARCHITECTURE.md)
[![Pilot Suite](https://img.shields.io/badge/Pilot_Cases-12_JSON-0ea5e9)](benchmarks/pilot/TOMO-AI-pilot.json)
[![Kernel Baseline](https://img.shields.io/badge/Upstream_Kernel-OpenRhino--RS%20%40%20661abd7-444444)](https://github.com/mikidaren/OpenRhino-RS/tree/661abd72a8a7d9f336d8f2422757348b33c1ed78)
[![Status](https://img.shields.io/badge/Status-Design_%26_Spec-555555)](docs/REVIEW-AND-PILOT.md)

**Rust-first 开发阶段。** [开发职责](AGENTS.md) · [双仓架构 v0.3](ARCHITECTURE.md) · [12 项试点用例](benchmarks/pilot/TOMO-AI-pilot.json)。下图保留 v0.1 产品流程，真实桌面宿主联调尚待执行；当前证据详见状态板。

---

## 一、顶层系统架构图

![TOMO AI（图谋智能）顶层系统架构图](docs/assets/architecture-zh.svg)

---

## 二、四大核心竞争壁垒

1. **建筑语言直接设计**：以楼层、轴网、墙体、柱网、洞口、幕墙分格等轻量化语义替代底层图元与坐标堆砌。
2. **成果持续可编辑**：一次 AI 推理生成参数与依赖关系，后续支持自然语言、滑块、视口控制点与 Blueprint 双向修改。
3. **局部修改低成本**：围绕增量变更回执（`revision / created / updated / removed / affected_drawings`），实现视口、索引、上下文、图纸与算量的局部刷新。
4. **可验证且可安全撤销**：四层独立几何验收（参数 / 几何 / 建筑关系 / 设计意图）+ 修订锁 + 幂等原子提交与一次撤销。

---

## 三、文档与资产导航

| 路径 | 内容说明 |
| --- | --- |
| [DOT 操作指令](docs/DOT-PLAYBOOK.md) · [当前状态](docs/STATUS.md) | 双仓分工、当前验收动作、阻塞处理和恢复条件 |
| [`AGENTS.md`](AGENTS.md) | 开发职责、双仓协作、验收证据与交付要求 |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | 双仓分工、意图契约、宿主接口、事务恢复、持续编辑与 M0–M4 验收 |
| [`docs/REVIEW-AND-PILOT.md`](docs/REVIEW-AND-PILOT.md) | **《建筑改模试点设计与工程评审方案》**——主线复用清单、5 阶段交付与停止条件、公平对比与独立验收协议 |
| [`docs/EVIDENCE-AND-BENCHMARKS.md`](docs/EVIDENCE-AND-BENCHMARKS.md) | **《Neon 报告评审、竞品核查与 TOMO-AgentBench 基准设计》**——七维评分、Rhino 9 与 ALPA 核查、文献纠错与 H1–H3 研究假设 |
| [`benchmarks/pilot/TOMO-AI-pilot.json`](benchmarks/pilot/TOMO-AI-pilot.json) | **首批 12 项机器可读验收用例**（`C1–C5` 柱阵列、`N1–N5` 交互护栏、`W1–W2` 窗洞平移与冲突） |
| [`docs/assets/architecture-zh.svg`](docs/assets/architecture-zh.svg) | OpenRhino 风格单色建筑工程图风架构图（[EN](docs/assets/architecture-en.svg) · [生成脚本](tools/generate_architecture_svg.mjs)） |

---

## 四、近期交付顺序

| 阶段 | 建筑师能验证的结果 |
| --- | --- |
| M0 契约与回放 | 明确指令、缺参、未识别、能力不足得到不同处理 |
| M1 选柱阵列 | 预览改间距，改选后旧确认失效，重复确认只写一次 |
| M2 局部性能 | 移动一根柱，核对其余 999 根及视口重建量 |
| M3 墙与洞口 | 移窗不改邻墙，越界时解释冲突并保留原模型 |
| M4 持久编辑 | 重开工程后继续改参，保留人工调整 |

后续方向包括 Blueprint 联动、图纸与算量更新、方案求解和研究评测。精确几何和工程状态由 [TOMO3D](https://github.com/mikidaren/OpenRhino-RS) 管理。

## 开发入口

[TOMO3D 配对构建与复现](docs/RUST-EMBEDDING.md)使用同一份 Rust 规划器。配对后进入面板，点击“TOMOAI 只读规划”检查尺寸、阵列方向、数量和拒绝原因。该入口不读取当前选集，不生成或提交几何。

TOMOAI 默认采用 Rust，与 TOMO3D 深度协作。运行 `cargo test --locked`；Rust CLI 先提供只读规划提案，不能直接改模。Node/TypeScript 源码及测试是历史 M0 对照和真实 WASM 回读夹具，不是另一个生产核心。见 [当前状态](docs/STATUS.md)。

本地只读愿望入口（不联网、不建模、不执行写入）：

```sh
printf '%s\n' '{"input":"请从OSM获取场地资料并生成白模"}' | cargo run --locked -- goal
cargo run --locked -- mcp
```

`tomoai_plan` 生成当前有明确参数的局部阵列提案；`tomoai_goal_intake` 识别更宽泛的建筑目标与待补证据。只有 TOMO3D 可执行真实工程写入。

局部移动只读提案：`cargo run --locked -- move` 接受与 `plan` 相同的 JSON 请求形状（input、capability、snapshot）；要求宿主显式声明 move，输出预计零新增/一个更新，并非真实 CAD 回执。MCP 对应 `tomoai_move`。

`tomoai opening` / MCP `tomoai_opening_check` 可表达现有窗洞的相对平移，并检查调用方提供的矩形声明证据；当前内核没有真实绑定，输出明确不可执行、未验证实际几何。见 [实际宿主缺口](docs/HOST-INTEGRATION-GAPS.md)。

`tomoai workflow` / MCP `tomoai_goal_workflow` 接受自然语言建筑目标和可选声明参考尺寸，生成有界步骤与缺证据清单；源材料读取、真实几何及确认必须另行验证。查看 [马赛公寓名义包络真实原生 CAD/FreeCAD 证据](benchmarks/results/marseille-nominal-envelope/README.md)、[真实 OSM 小场地](docs/REAL-SITE-PILOT.md)、[原始公开 DXF 真实诊断](benchmarks/wish/public-cad/SOURCE.md)。包络**不是完整建筑模型**。

来源核验有独立只读 stdin 入口：`tomoai osm-inventory` 可读实际 OSM XML，`tomoai cad-diagnostic` 可读真实 native inspect 报告；`tomoai source-receipt` 检查声明记录，字节核验由 Rust 专用接口处理。 `tomoai report` / MCP `tomoai_delivery_report` 生成真实范围受限的声明交付报告，不允许自报完整或已验证，不执行工程写入。

不懂 CAD 命令也可先试统一入口：
```sh
printf '%s\n' '上网搜寻资料，去给我做一个马赛公寓的精确建模' | cargo run --locked -- ask
```
只生成目标工作流、局部提案或澄清。显式柱数/柱宽/最小净距/最大跨度条件可用
`tomoai optimize` 或 MCP `tomoai_optimize_column_grid` 比较有限概念列阵，
[已实跑两个真实内核隔离场景](benchmarks/results/optimization-column-grid/README.md)，
不得作为现有建筑工程优化或结构规范结论。
