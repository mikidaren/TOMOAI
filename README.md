# TOMOAI（图谋智能）

<p align="center"><strong>简体中文</strong> · <a href="README.en.md">English</a></p>

**TOMOAI 理解建筑设计意图，TOMO3D 持有精确几何与工程历史，建筑师决定是否采纳。**

面向建筑师与开发者的 **纯 Rust AI 原生建筑规划引擎**：融合自然语言愿望、DWG/DXF/PDF/实景照片多源证据、568 张本地构造知识卡与双代理独立监督，以受控 MCP 协议向 [TOMO3D](https://github.com/mikidaren/OpenRhino-RS) 输出可编辑、可撤销的原生参数化提案。

[![Host: TOMO3D](https://img.shields.io/badge/Host-TOMO3D%20v0.3.4-0D0D0D)](https://github.com/mikidaren/OpenRhino-RS)
[![Core: Pure Rust](https://img.shields.io/badge/Core-Pure%20Rust%20(295%2B%20.rs)-D92626)](rust/src/lib.rs)
[![Architecture v0.3](https://img.shields.io/badge/Architecture-v0.3-444444)](ARCHITECTURE.md)
[![Knowledge Base](https://img.shields.io/badge/Knowledge-568%20Cards-444444)](docs/STATUS.md)
[![Pilot Suite](https://img.shields.io/badge/Pilot_Cases-12%20JSON-444444)](benchmarks/pilot/TOMO-AI-pilot.json)

---

## 系统架构（15 节点闭环 · 基于 Astra 顶层架构演进）

![TOMOAI（图谋智能）系统架构图](docs/assets/architecture-zh.svg)

> 架构铁律：**TOMOAI 只生成结构化意图与受控提案，永不直接修改 CAD 工程文件。** 所有几何真源、修订锁、幽灵预览、用户确认与一次撤销均由 [TOMO3D](https://github.com/mikidaren/OpenRhino-RS) 纯 Rust 内核负责。

---

## 核心能力与真实边界

| 模块 | 已实现能力 | 当前验证边界 |
| --- | --- | --- |
| **Quick / Professional 双模式** | 单代理快速构建 (`agent-compatible-build`) 与双代理独立监督 (`agent-compatible-dual-build`)：建模 Agent 调 MCP 写草案，监督 Agent 仅读目标、参考图与原生 PNG 提出同历史局改 | 本机 localhost 协议 + 真实 TOMO3D 原生路径已闭环；真实远端多模态双模型建筑保真仍在持续迭代 |
| **多源证据抽取与配准** | 支持 DWG、DXF、PDF、实景照片只读导入、区域缩放裁切 (`cad_region`)、标高与标注解码、楼层坐标系配准，原文件始终留在本机 | 合成与私有图纸技术链路已通；无单位图纸保持未知或显式名义假设，**不冒充测绘或施工认证** |
| **建筑知识库与建模 Skills** | 20 册 568 张本地结构化知识卡可检索（含 24 个 3DM 绑定）+ 3 套建筑建模 Skills，默认不自动外发 | 保留用户显式选卡门禁；外部版权/正式入库状态需人工核实 |
| **OpenAI 兼容通道与预算护栏** | 接入 OpenCode Go / DeepSeek / 自定义兼容 API；强制显式出站授权、Token/时长预算上限、顺序断点日志，缺证即问不编造 | 支持单轮高上限配置（受服务端上限约束）；中断后保留已知事实，不自动重放重复付费 |
| **双仓单向内嵌接口** | 原生 CLI、标准 MCP (`tomoai mcp`) 与 `desktop-session/1` WASM 嵌入接口；只输出可编辑原生构件（B-Rep / Block / Group），绝不用 Mesh 冒充 | 桌面 UI 实机端到端联调与真实工程保真持续推进中，详见 [当前状态](docs/STATUS.md) |

---

## 快速开始与 CLI / MCP 入口

需要 Rust 工具链（CI 在 Ubuntu 与 Windows 双平台运行 `cargo test --locked` 与 WASM 对拍）：

```sh
# 1. 运行默认 Rust 门禁测试
cargo test --locked

# 2. 自然语言统一只读入口（不联网、不改模、仅生成工作流或澄清）
printf '%s\n' '帮我整理一座现代公寓的场地与体块建模步骤' | cargo run --locked -- ask

# 3. 启动标准 MCP 服务
cargo run --locked -- mcp
```

常用子命令一览：

| 入口 / MCP 工具 | 用途 |
| --- | --- |
| `tomoai ask` / `tomoai_ask` | 自然语言统一入口：分流至局部提案、目标工作流或缺参澄清 |
| `tomoai goal` / `tomoai_goal_intake` | 识别建筑目标与待补证据清单（只读，不联网） |
| `tomoai workflow` / `tomoai_goal_workflow` | 根据愿望与可选参考尺寸输出有界建模阶段 |
| `tomoai plan` / `tomoai_plan` | 基于选中对象生成局部参数化阵列提案 |
| `tomoai move` / `tomoai_move` | 生成局部移动只读提案（需宿主显式声明能力） |
| `tomoai opening` / `tomoai_opening_check` | 表达窗洞相对平移并校验矩形声明证据（宿主绑定待补齐） |
| `tomoai optimize` / `tomoai_optimize_column_grid` | 显式柱数/柱宽/净距/跨度下的概念列阵对比 |
| `tomoai osm-inventory` / `cad-diagnostic` / `report` | OSM XML 清单、原生 CAD 诊断与范围受限交付报告 |
| `agent-compatible-build` / `agent-compatible-dual-build` | 显式授权下的 Quick 单代理 / Professional 双代理建模拟合 |

---

## 文档与基准导航

| 路径 | 说明 |
| --- | --- |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | 双仓分工、意图契约、宿主接口、事务恢复与 M0–M4 验收标准 |
| [`docs/DUAL-AGENT.md`](docs/DUAL-AGENT.md) | 快速建模与专业双代理监督协议与本地端到端验收记录 |
| [`docs/DWG-ARCHITECTURAL-CONCEPT.md`](docs/DWG-ARCHITECTURAL-CONCEPT.md) | DWG 建筑概念提取与 `cad_region` 交互规范 |
| [`docs/REVIEW-AND-PILOT.md`](docs/REVIEW-AND-PILOT.md) | 建筑改模试点设计与 5 阶段工程评审方案 |
| [`docs/EVIDENCE-AND-BENCHMARKS.md`](docs/EVIDENCE-AND-BENCHMARKS.md) | 竞品核查、文献纠错与 `TOMO-AgentBench` 基准设计 |
| [`docs/HOST-INTEGRATION-GAPS.md`](docs/HOST-INTEGRATION-GAPS.md) | 当前与 TOMO3D 宿主之间的真实缺口清单 |
| [`benchmarks/pilot/TOMO-AI-pilot.json`](benchmarks/pilot/TOMO-AI-pilot.json) | 首批 12 项机器可读验收用例（`C1–C5`、`N1–N5`、`W1–W2`） |
| [`benchmarks/results/marseille-nominal-envelope/README.md`](benchmarks/results/marseille-nominal-envelope/README.md) | 马赛公寓名义包络真实原生 CAD/FreeCAD 证据 |
| [`benchmarks/results/optimization-column-grid/README.md`](benchmarks/results/optimization-column-grid/README.md) | 双场景真实内核隔离列阵优化证据 |
| [`docs/REAL-SITE-PILOT.md`](docs/REAL-SITE-PILOT.md) · [`benchmarks/wish/public-cad/SOURCE.md`](benchmarks/wish/public-cad/SOURCE.md) | 真实 OSM 小场地与公开 DXF 原始诊断 |
| [`AGENTS.md`](AGENTS.md) · [`docs/STATUS.md`](docs/STATUS.md) · [`docs/DOT-PLAYBOOK.md`](docs/DOT-PLAYBOOK.md) | 仓库协作准则、当前接力状态板与持续开发手册 |
| [`docs/assets/architecture-zh.svg`](docs/assets/architecture-zh.svg) · [`EN`](docs/assets/architecture-en.svg) | 上到下黑白灰红系统架构图（双语 SVG / PNG） |

---

## 关联仓库

- **宿主与精确几何内核**：[mikidaren/OpenRhino-RS (TOMO3D)](https://github.com/mikidaren/OpenRhino-RS) — 纯 Rust 精确 B-Rep 内核、`TOMO.BREP/2` 快照、桌面端 Tauri 与在线 Web Studio。
- **Node/TypeScript 目录说明**：仓库内 `src/` 与 `tests/*.test.ts` 仅作为历史 M0 对照与真实 WASM 宿主回读夹具，不是生产规划核心；所有生产 AI 能力均在 `rust/` 下演进。
