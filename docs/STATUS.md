# TOMOAI 当前交接

本页只记录当前动作、证据与恢复条件。远端最多一个开放 PR（含 Draft）。

## 用户动作

新建连片建筑：通过 Agent 参数化建筑 `/2` 明确采用共享分户墙与每层单独整板，使用固定中心线、可调墙厚、可复用 Block 和楼层 Group；不把两道墙之间的预留空隙默认当成正常构造。不静默移动历史草案或迁移拓扑。旧 `/1` 只供本地历史方案重新读取与验证，属于分离轴线控制组。

## 当前证据

- [#91](https://github.com/mikidaren/TOMOAI/pull/91) 只读桌面桥；[#92](https://github.com/mikidaren/TOMOAI/pull/92) OpenAI-compatible Provider；[#93](https://github.com/mikidaren/TOMOAI/pull/93) 568 知识卡、24 本地模型结构化目录。
- [#94](https://github.com/mikidaren/TOMOAI/pull/94) [791661b](https://github.com/mikidaren/TOMOAI/commit/791661b2932e68cd63b6499288a75692e4ab5fb8) Agent 自主来源工具、真实同轮附件绑定、严格词法事实与通用来源策略，499/501 本地测试、3+3 本机 carrier/MCP opt-in，双平台与 Native/WASM 全绿；远端真实模型未验。

### 本批开发证据

- 通用参数建筑以 TOMO3D 原生建模，实际本机 SSE 两轮选择真实 MCP 收据并生成新隔离档。合成服务 usage 不代表真实模型调用。
- 历史分离轴线 `/1` 控制：240→200 mm 实际原生同文档历史后继，只再生13/20，7保留、41世界构件、8保护空区。实际独立13步撤销/重做、原源未改。一笔撤销、真实桌面事务、连续后继编辑尚未证。分离控制的160 mm竖缝在调整后为200 mm，不能作为连续建筑。
- 本批 `/2` 共享墙/楼板模式：同一分户墙中心线、一实体、两侧正面积接合，每层单板；禁止重复墙及无意留缝。新配方真实本机 SSE→MCP→原生 1/1，37 放置构件/16定义闭体/7 Block定义/17实例/4 Group/8空洞。FreeCAD 1.0 AP214/AP242 各16闭体、666对材料、296次空洞、68次指定接触及12点材料/空气探针，数值门禁通过；中间真实共用墙、整层单板，非渲染遮缝。计划仅概念、非实测/结构认证，不宣称二进制浮点精确零穿插。 `/2` 实际再改240→200 mm，选择10/16定义种子，6保留，rev49→59、10步Undo/Redo至69/79精确恢复；非一笔撤销，原档不覆盖。

## 下一步

继续真实 Agent → 自主来源 → 显式可调概念 → native，保留严格精确复原/照片/测量的独立门禁。接宿主拥有者事务、真实视觉复检及盲测。每批 exact-head 双平台、Native/WASM 齐绿后再合并，不写入当前用户工程或宣称真实 LLM 通过。

[此前交接](https://github.com/mikidaren/TOMOAI/blob/791661b2932e68cd63b6499288a75692e4ab5fb8/docs/STATUS.md) · [操作手册](DOT-PLAYBOOK.md) · [职责](../AGENTS.md)
