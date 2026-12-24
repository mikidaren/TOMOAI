# TOMOAI 当前交接

本页保留当前动作、证据及恢复条件，完整历史留 Git/PR。本仓最多一个开放 PR（含 Draft）。

## 用户动作

在本地宿主明确选定资料册、卡片及参考模型原文件后，通过带独立 SHA 的清单读取专业构造参数、关系和用途，并查看原生程序可读范围。缺失或未明确的来源/材料/施工顺序/法向仍为未知，不能自动生成工程标准或权益。

## 当前证据

- [#91](https://github.com/mikidaren/TOMOAI/pull/91) 只读 Rust/WASM 及真实隔离面板已验收合并。[#92](https://github.com/mikidaren/TOMOAI/pull/92) 已合入 [10cf5c9](https://github.com/mikidaren/TOMOAI/commit/10cf5c97941d64e3baaf31783701c96243e58104)，[Linux/Windows/Native-WASM CI](https://github.com/mikidaren/TOMOAI/actions/runs/51546681629) 全绿；实际本机 HTTP/SSE 6/6，远端真实推理未验。
- 本批结构化本地目录 `LocalCatalog` 容量 4096，真实20批568卡与24原模型绑定可读；保留原始行、来源、量值、明确缺项，不改原文件。旧正式授权目录和普通 MCP 不吸收未知权利资料；不称公开许可或正式远端模型授权。
- 显式本地 `construction-knowledge-catalog-mcp`、摘要、参数、关系、用途、原生诊断 CLI 仅以固定宿主清单和明确选集读取，命中搜索不等于选取。实际默认定向与单独原生 opt-in 测试结果见本 PR。参考模型诊断不是原生完整导入；不能读取的表、属性、几何所有者及对象类别明确列为限制。
- 创作领域真实独立测试仅使用公开/选中的资料；模型、文档与用户权限各自绑定。不得使用预填案例答案或声称模拟推理是 live LLM。

## 下一步

逐条合入本仓队列：当前知识目录，继而自主证据工具与 Agent 真实同轮摘要、通用建筑参数化、宿主真实事务闭环、视觉复检与独立盲测。保持最新双平台/Native-WASM门禁全绿才合并；原生几何、专业证据、视觉一致性和真实模型调用分开证明。

[此前交接](https://github.com/mikidaren/TOMOAI/blob/10cf5c97941d64e3baaf31783701c96243e58104/docs/STATUS.md) · [操作手册](DOT-PLAYBOOK.md) · [职责](../AGENTS.md)
