# TOMOAI 当前交接

本页只保留当前动作、证据与恢复条件；历史留在 Git 与 PR。主负责人每轮查询本仓全部开放 PR（含 Draft），最多一个。

## 用户动作

使用显式配置的兼容模型服务在 TOMOAI 中进行自然语言只读规划；完整流式响应到达后才接受结构化决策。没有密钥或文本授权时明确显示离线确定性回退；拒绝、取消、超时、未知终态不悄悄切其他模型或自动写入。隔离建模另需本地原生 pin 与新输出路径的明确授权。

## 当前证据

- [#89](https://github.com/mikidaren/TOMOAI/pull/89) 已合入：20批568张旧卡本地元数据可读、24项参考模型来源关联；旧正式授权门禁仍严格，非模型导入、公开许可或执行证明。
- [#91](https://github.com/mikidaren/TOMOAI/pull/91) 已合入 [c0d3684](https://github.com/mikidaren/TOMOAI/commit/c0d3684cca29609a944d72bb4c4a74599c923ab4)，[实际 CI](https://github.com/mikidaren/TOMOAI/actions/runs/51544598638) Linux/Windows/交接检查全绿；native/WASM8/8、零imports，真实浏览器只读面板3/3、定向37/37，尚不证明活体工程事务。
- 阶段2本批新增 `agent-compatible-plan` / `agent-compatible-build`；真实本机 TCP/curl SSE 和 CLI 实跑，取消/429/超时/缺 usage/非法 flags 均明确拒绝或冻结，实际 MCP 同轮选择。解析单元3/3、两独立 CLI 默认测试2/2、明确启用本地真实传输6/6（合成服务，不是实际远程模型）。真实远端 LLM 调用 0。
- 显式模型配置、文本授权、原生隔离输出分别受限；真实 usage 字段未知保留 null。不能由本地 HTTP 载体成功推断真实模型推理或计费成功。

## 下一步

按单 PR 队列收口当前 Provider，再接本地结构化知识目录、自主证据 MCP 与模型摘要、通用参数化建筑规划、真实宿主事务、独立视觉和盲测。每份工作独立通过实际测试，最新 Linux/Windows/Native-WASM 门禁通过才合并。建筑案例只作为盲测之一，规划器、内核无特定建筑答案；图纸/照片/知识卡不得未经明确许可外发。模型未实际调用就标离线或合成；原生精确内核是唯一建模交付。

[此前完整交接](https://github.com/mikidaren/TOMOAI/blob/c0d3684cca29609a944d72bb4c4a74599c923ab4/docs/STATUS.md) · [操作手册](DOT-PLAYBOOK.md) · [职责](../AGENTS.md)
