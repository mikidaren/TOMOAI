# TOMOAI 当前状态

本页只记录当前接力入口、真实验收和下一验证目标；完整历史在对应 PR。全仓同时最多一个开放 PR（含 Draft）。

## 用户动作

TOMOAI 负责真实模型、Agent、Skill、来源与 MCP 建模决策；TOMO3D 自研 Rust 精确内核负责原生几何、文档、预览/确认和历史。用户给自然语言及明确选定资料，尽量不需要手工列对象 ID 或编写配方。支持任意建筑中可表达的构件、楼层、墙、窗洞、材料、Block/Group；不得用 Mesh/STEP 替代可编辑原生交付。图纸不完整或单位未知时可生成明确可调整的概念假设，不得伪称测绘、结构或施工认证。原文件和当前工程未经独立确认不得改写。

## 当前证据

- [#138](https://github.com/mikidaren/TOMOAI/pull/138) 已合入嵌入式 Quick/Professional、PDF/DWG 原生参考、选中对象提案；[#139](https://github.com/mikidaren/TOMOAI/pull/139) 增加 DXF 原生参考。真实原生/本地兼容协议验证，不等于已完成桌面 UI 实机或外部模型验证。
- **DWG 建筑概念新入口**：[DWG-ARCHITECTURAL-CONCEPT.md](DWG-ARCHITECTURAL-CONCEPT.md)。用户选择一份图纸并授权派生数据/图片识别。原始 DWG 留本机，实际 TOMO3D 源图呈现及真实区域缩放图、单位/像素映射、分页原生曲线与解码标注提供给模型。Agent 自主通过 `cad_region` 请求区域图像/几何/标注；由原有 `component_layout` / `analytic_component_layout` 和 native verifier 生成可编辑孤立草案，而非只导入参考线或拉伸单一轮廓。显示用展开块/曲线不能冒称精确源句柄；无单位保持未知或明确名义单位，成果是概念不是测绘。
- 新入口实际本地 synthetic DWG 验收 1/1，161.02 s，四次真实 localhost 协议响应/520 fixture tokens；原生投影→模型选择真实区域图像→真实解码标注页→真实曲线页→MCP→四个原生闭体，rev10。五张 PNG 原图 18,006,690 B，无损传输重编码 36,469 B，逐像素验证；源 DWG 不变，原字节及本机路径不出站，远端模型调用 0。真实用户图纸重建质量尚待盲测，不将此 fixture 视为建筑识别效果。
- 真实运行进度在本机独立顺序日志中持续保存：模型请求及实际回执、MCP 观察及原生执行开始/结束分别落盘。中断时保留已知事实，未配对开始为未知，不自动续跑或重复付费。实际合成四轮原生测试 164.85 s 通过，真实本地子进程中断验收 1/1；不宣称被中断模型已完成或可直接续跑。
- Professional 双 Agent 已真实本地走 builder→native preview→独立 supervisor→同历史局部修改；四次协议调用/520 fixture tokens，rev8→9，最终预览与冷档验证；监督仅建议、不替代原生确认。实际双远端模型尚待用户授权。
- 早期真实模型样本曾生成中国馆六图概念及连续局部编辑，V5 rev366/437 occurrences/398 closed B-RePs；真实初设建筑保真不足，不把质量问题视为完成。完整各轮证据及主线边界见[上一接力点](https://github.com/mikidaren/TOMOAI/blob/e437e6d9a4f3968b4071c5aadf6470fe2ec33e4c/docs/STATUS.md)。
- 本机知识卡 20 册568卡可结构化检索，24个3DM绑定；严格正式入库仍受权利等未知限制，不冒称可编辑导入或授权外发。保留明确用户选卡门禁。

## 下一步

1. 用用户实际未完工 CAD 的一条自然语言建模请求完成原生产品盲测，核真实模型是否看见图纸区域、识别平/立/剖和适当假设、生成可编辑多构件、冷开与实际预览。若有明确失败，仅修通用产品阻塞，不代填建筑答案。
2. 桌面 Quick/Professional 接收同一已选资料和自然语言，真实原生 owner 持有选集、预览、确认、一次提交/撤销；孤立草案和当前项目修改保持明确区别。完善实际 DWG 视觉识别入口，不静默退回参考线导入。
3. 质量提升以用户真实使用和独立 native 几何证据为准，公开/私有资料权利和数据出站必须明确授权。保持单 PR、纯 Rust 自研内核边界和真实 Windows/Linux CI。

[交接手册](DOT-PLAYBOOK.md) · [项目职责](../AGENTS.md) · [桌面 Agent](DESKTOP-AGENT-RUN.md)
