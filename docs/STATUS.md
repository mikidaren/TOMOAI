# TOMOAI 当前状态

本页只记录当前接力入口、真实验收和下一验证目标；完整历史在对应 PR。全仓同时最多 5 个开放 PR（含 Draft）。

## 用户动作

TOMOAI 负责真实模型、Agent、Skill、来源与 MCP 建模决策；TOMO3D 自研 Rust 精确内核负责原生几何、文档、预览/确认和历史。用户给自然语言及明确选定资料，尽量不需要手工列对象 ID 或编写配方。支持任意建筑中可表达的构件、楼层、墙、窗洞、材料、Block/Group；不得用 Mesh/STEP 替代可编辑原生交付。图纸不完整或单位未知时可生成明确可调整的概念假设，不得伪称测绘、结构或施工认证。原文件和当前工程未经独立确认不得改写。

## 当前证据

- **Source-plane sections**: `profile_to_plane_prism` takes cardinal profile chart, signed axis, outer/holes and three explicit target-plane points. Actual native MCP verified concave L beam and through-hole sloping member (1.583 / 4.9596 m3; residual <=4.45e-16 m). `sloped_column_prism` defaults to strict stock split; explicit `native_profile_to_plane` requires the new public command (older carriers refuse, no fallback) and actually admits non-dyadic 800/3150 mm. Nominal model tolerance, no survey or structural claim. Same-axis region/height proof; cross-axis separation only when certified.
- **Parameterized native building families**: one typed layout can combine fixed windows, single-leaf doors, curtain walls and horizontal railings; actual generic mixed local execution verified 58 closed native occurrences and four logical family relations. Analytic layout also admits multi-ring slab/foundation/roof plates, continuous straight walls with real rough apertures, one explicit orthogonal side opening bound to actual native faces, source-defined pitched roof plates, and opposing stair flights with a shared platform and explicit upper slab hole binding. Recipes retain dimensions/datum and logical native member identities; regeneration is not a live associative slider, inferred source geometry, survey, structural or code-compliance claim. Native renderer changes remain separate. No model or network calls for these generic native checks. The complete typed catalog uses a 256 KiB generic default text frame (64 KiB explicit minimum; provider token/window limits are separate); the actual reference/MCP regression suite is 35/35.
- [#138](https://github.com/mikidaren/TOMOAI/pull/138) 已合入嵌入式 Quick/Professional、PDF/DWG 原生参考、选中对象提案；[#139](https://github.com/mikidaren/TOMOAI/pull/139) 增加 DXF 原生参考。真实原生/本地兼容协议验证，不等于已完成桌面 UI 实机或外部模型验证。
- **DWG 建筑概念新入口**：[DWG-ARCHITECTURAL-CONCEPT.md](DWG-ARCHITECTURAL-CONCEPT.md)。用户选择一份图纸并授权派生数据/图片识别。原始 DWG 留本机，实际 TOMO3D 源图呈现及真实区域缩放图、单位/像素映射、分页原生曲线与解码标注提供给模型。Agent 自主通过 `cad_region` 请求区域图像/几何/标注；由原有 `component_layout` / `analytic_component_layout` 和 native verifier 生成可编辑孤立草案，而非只导入参考线或拉伸单一轮廓。显示用展开块/曲线不能冒称精确源句柄；无单位保持未知或明确名义单位，成果是概念不是测绘。指导模型先关联平/立/剖会影响建模的尺度与构造证据，再选完整草案；实际三轮本地协议至原生测试 116.28 s 通过、结果字节一致，不等于建筑保真。
- 新入口实际本地 synthetic DWG 验收 1/1，161.02 s，四次真实 localhost 协议响应/520 fixture tokens；原生投影→模型选择真实区域图像→真实解码标注页→真实曲线页→MCP→四个原生闭体，rev10。五张 PNG 原图 18,006,690 B，无损传输重编码 36,469 B，逐像素验证；源 DWG 不变，原字节及本机路径不出站，远端模型调用 0。此 fixture 仅证明本地协议与原生路径，不等于图纸识别质量。
- 真实运行进度在本机独立顺序日志中持续保存：模型请求及实际回执、MCP 观察及原生执行开始/结束分别落盘。中断时保留已知事实，未配对开始为未知，不自动续跑或重复付费。实际合成四轮原生测试 164.85 s 通过，真实本地子进程中断验收 1/1；不宣称被中断模型已完成或可直接续跑。
- 原生分析构件种子及实际放置见证容量分别为 2048（匹配当前原生显示容量）；每个原生批次最多 1024 条命令，由 host 按完整构件自动分批。通用 1104 构件真实 MCP→两批 1024+80→冷读验收通过，112.83 s，前 1024 个种子存档不变。真实授权私有图纸初轮已保存方案经同一 MCP 重新采纳，未改模型参数、未新增远端调用，原生 rev1110、1101 构件、24 声明空腔、零正体积重叠/空腔侵入，124 s；源保持不变。实际预览说明形体重建质量仍不足，技术成功不等于设计保真。私有图纸及决策不入仓。
- 真实兼容调用可选择单轮逻辑输出上限 500,000 tokens，实际请求仍受 provider/model 已知上限、上下文及任务余额约束（当前 Go DeepSeek 配置 384,000），不保证服务端接受 500,000 或每轮实际输出达到该值。扩展规划轮数与时间仍有实际预算；可在纠错中继续读取确需的 CAD 区域，不自动重复付费。
- Professional 双 Agent 已真实本地走 builder→native preview→独立 supervisor→同历史局部修改；四次协议调用/520 fixture tokens，rev8→9，最终预览与冷档验证；监督仅建议、不替代原生确认。实际双远端模型尚待用户授权。
- Professional DWG 概念：真实本机两角色协议验收 1/1（240.29 s，5 次 localhost 响应、650 fixture tokens）。同一 DWG 源图五张实际总览/区域图、原生标注查询及真实原生预览，监督提出局部修改后 rev8→9，一次原生编辑，再次监督接受。原图及未选构件保持；原始 DWG 不出站、远端模型调用 0。图纸比例仍是名义假设，未证明建筑保真或结构安全。任务配置支持 10800 秒、64 次监督回合（仍受共享预算及截止时间控制）；不等于已实测 64 次编辑。
- 早期真实模型样本曾生成中国馆六图概念及连续局部编辑，V5 rev366/437 occurrences/398 closed B-RePs；真实初设建筑保真不足，不把质量问题视为完成。完整各轮证据及主线边界见[上一接力点](https://github.com/mikidaren/TOMOAI/blob/e437e6d9a4f3968b4071c5aadf6470fe2ec33e4c/docs/STATUS.md)。
- 本机知识卡 20 册568卡可结构化检索，24个3DM绑定；严格正式入库仍受权利等未知限制，不冒称可编辑导入或授权外发。保留明确用户选卡门禁。

## 下一步

1. 提升实际未完工 CAD 的空间识别与建筑保真：同一请求的多视图辨识、楼层/平立剖一致性、可编辑构件及真实预览。目前已成功恢复真实模型初轮方案，但外观不达用户要求；只修通用产品能力，不代填建筑答案、不自动再次付费。
2. 桌面 Quick/Professional 接收同一已选资料和自然语言，真实原生 owner 持有选集、预览、确认、一次提交/撤销；孤立草案和当前项目修改保持明确区别。完善实际 DWG 视觉识别入口，不静默退回参考线导入。
3. 质量提升以用户真实使用和独立 native 几何证据为准，公开/私有资料权利和数据出站必须明确授权。保持单 PR、纯 Rust 自研内核边界和真实 Windows/Linux CI。

[交接手册](DOT-PLAYBOOK.md) · [项目职责](../AGENTS.md) · [桌面 Agent](DESKTOP-AGENT-RUN.md)
