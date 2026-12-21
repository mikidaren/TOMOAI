# TOMO AI（图谋智能）

<p align="center"><strong>简体中文</strong> · <a href="README.en.md">English</a></p>

**AI 原生的建筑设计与精确建模系统**——让建筑师用尽可能少的自然语言交互，完成准确、可修改、可追溯、可撤销的复杂建筑建模，并让计算成本主要取决于本次修改的内容。

[![Architecture v0.1](https://img.shields.io/badge/Architecture-v0.1-111111)](ARCHITECTURE.md)
[![Pilot Suite](https://img.shields.io/badge/Pilot_Cases-12_JSON-0ea5e9)](benchmarks/pilot/TOMO-AI-pilot.json)
[![Kernel Baseline](https://img.shields.io/badge/Upstream_Kernel-OpenRhino--RS%20%40%2055c9a18-444444)](https://github.com/mikidaren/OpenRhino-RS/tree/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047)
[![Status](https://img.shields.io/badge/Status-Design_%26_Spec-555555)](docs/REVIEW-AND-PILOT.md)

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
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | **《TOMO AI 顶层架构设计》**——总体目标、五层边界、主线 5 项源码问题（`55c9a18`）、六大架构柱石、Token 优化与七阶段路线图 |
| [`docs/REVIEW-AND-PILOT.md`](docs/REVIEW-AND-PILOT.md) | **《建筑改模试点设计与工程评审方案》**——主线复用清单、5 阶段交付与停止条件、公平对比与独立验收协议 |
| [`docs/EVIDENCE-AND-BENCHMARKS.md`](docs/EVIDENCE-AND-BENCHMARKS.md) | **《Neon 报告评审、竞品核查与 TOMO-AgentBench 基准设计》**——七维评分、Rhino 9 与 ALPA 核查、文献纠错与 H1–H3 研究假设 |
| [`benchmarks/pilot/TOMO-AI-pilot.json`](benchmarks/pilot/TOMO-AI-pilot.json) | **首批 12 项机器可读验收用例**（`C1–C5` 柱阵列、`N1–N5` 交互护栏、`W1–W2` 窗洞平移与冲突） |
| [`docs/assets/architecture-zh.svg`](docs/assets/architecture-zh.svg) | OpenRhino 风格单色建筑工程图风架构图（[EN](docs/assets/architecture-en.svg) · [生成脚本](tools/generate_architecture_svg.mjs)） |

---

## 四、七阶段研发路线图摘要

1. **第一阶段**：修正规划路由（消除本地空命令早退）、建立任务级遥测。
2. **第二阶段**：打通结构化设计指令与 Rust `KernelSessionV2` 精确预览。
3. **第三阶段**：增量视口、分级场景查询与局部验证。
4. **第四阶段**：轻量化建筑语义、参数保存与构件依赖关系。
5. **第五阶段**：Blueprint 双向编辑、算量与图纸联动。
6. **第六阶段**：本地参数求解器、多目标方案搜索与性能优化。
7. **第七阶段**：积累经严格验收的操作轨迹数据集、专项微调与学术论文。

> 注：本仓当前为 TOMO AI 独立顶层架构、评审规格与验收基准仓；核心几何内核位于上游 [`OpenRhino-RS`](https://github.com/mikidaren/OpenRhino-RS)。
