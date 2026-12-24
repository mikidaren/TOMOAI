# TOMOAI 当前交接

本页仅记录当前用户动作、证据与恢复条件；完整历史留 Git/PR。本仓最多一个开放 PR（含 Draft）。

## 用户动作

通过 `agent-compatible-plan` 明确允许公共文本及公开研究，并指定固定的本地资料保留目录；Agent 可自行选择同轮 MCP 搜索、出版物链接、原始附件、PDF 文本和图片检查。来源身份、视角、权利及未证尺寸仍为未知，研究成功不代表整栋模型已生成。

## 当前证据

- [#91](https://github.com/mikidaren/TOMOAI/pull/91) 只读 Rust/WASM 已合并，宿主桌面交接已完成；[#92](https://github.com/mikidaren/TOMOAI/pull/92) 兼容 Provider 已合并。
- [#93](https://github.com/mikidaren/TOMOAI/pull/93) 合并于 [c36b25f](https://github.com/mikidaren/TOMOAI/commit/c36b25fd5401ac7c72d17caec4e0ae41da491931)：568 卡/24 原模型只读目录，修复 Windows 并发临时目录冲突后 [双平台及 Native/WASM 全绿](https://github.com/mikidaren/TOMOAI/actions/runs/51550358829)。未知权利不自动授予外发或结构标准资格。
- 本批：按同轮真实来源 ID/报告编排 MCP，附件与原始字节绑定；PDF 提取有固定工具与输入上限，图片为本地解码检查。公开研究子进程不继承模型凭据。真实本机 HTTP/SSE 加实际 MCP 测试与合成来源验证通过；远端真实 LLM 0，本机 fixture usage 不是实际模型计费。
- 公开来源默认目录已去除个案站点与特定建筑师专题站点，保留通用机构/档案/建筑图库白名单；产品技能不含案例项目页链接。历史引用资料仍只作独立核验，不作为默认建模答案。
- 不自动预填建筑答案、不自动上传资料图、不用资料获取冒称身份/测绘认证。实际精确几何、来源、视觉和宿主事务均需要独立证明。

## 下一步

按序集成通用建筑参数化 Agent→MCP→原生隔离档、宿主事务、视觉复检及独立盲测；明确区分有来源的可调概念与未证精确复原。每批完全通过双平台 Rust/Native-WASM 后合并，不修改其他仓库。真实远端模型及实际宿主事务仍未验。

[此前交接](https://github.com/mikidaren/TOMOAI/blob/c36b25fd5401ac7c72d17caec4e0ae41da491931/docs/STATUS.md) · [操作手册](DOT-PLAYBOOK.md) · [职责](../AGENTS.md)
