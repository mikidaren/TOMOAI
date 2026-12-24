# TOMOAI 当前交接

只保留可执行入口、验证与恢复条件；运行日志在对应 PR。远端最多一个开放 PR（含 Draft）。

## 用户动作

TOMOAI 负责模型决策、来源、Skill、MCP与可调参数，TOMO3D 负责自研 Rust 精确几何与原生档。真实模型须显式选择端点/模型、凭据、公开文本授权与独立输出。研究概念另需当前请求明确允许可调假设与宿主 research/isolated-draft 授权；源、图、实测、施工与原貌约束不静默降级。无实际模型回执时不冒称 live。STEP 仅独立验收。

通用几何：`component_layout` 可组合不同宽度、材料、开洞和局部楼板，`instance_patterns` 压缩重复实例；可选 `module_repeat` 在同一编号组/轴/count/pitch 下组织共享嵌套 Block，不复制原始 B-Rep。当前嵌套只允许显式概念、平移及二进制精确组合，不支持混合显式实例、照片或 support_graph。物理层关联是名义分带，不是原生楼层组重绑。源体/保护空区及实际 occurrence 查询独立核验。

隔离本机参数：`inspect-parametric-wall-controls --native-cli ABS --native-sha256 SHA`（`tomoai.parametric-building-controls/1` 固定前档请求 stdin）冷读当前墙厚、立面变体窗洞宽度、层高和住宅开间，保留同一原生文档的历史、Block和Group。墙厚使用 `prepare/confirm-parametric-wall-advance-review`（需当前真实 capture）；窗宽、层高、开间分别使用 `prepare/confirm-parametric-opening-width-review`、`prepare/confirm-parametric-floor-height-review`、`prepare/confirm-parametric-bay-width-review`，先审阅数值和受影响定义/实例，再确认精确 review SHA 与 `--allow-isolated-draft`；这三类数值审阅不是目标渲染。层高、开间以当前值为基准125mm整数步长、以真实坐标可代表性及几何检查为门禁。住宅开间需显式 `frame_station_policy: fixed_world_positions`，底部门架不移动，楼板与屋面随开间调整，未认证悬挑/荷载。不同输出使用新目录，不覆盖旧档。普通桌面会话给出 `review_only` 并要求选定已验证隔离草案；不重启模型或修改正式工程，不声称实时 Blueprint 或一次 Undo。

本机视觉：`agent-compatible-build` 可显式加 `--allow-local-render --preview-out ABS_NEW`，用同一pin原生程序在同轮实际隔离档验证成功后自动四视图；未授权零本地渲染；预览路径冲突在CLI入口拒绝、零模型/原生调用，渲染失败不重放、不抹掉原生成功。工具拒绝日志区分调用前与MCP拒收。`capture-native-preview-local` 使用明确选择的原生档、固定 renderer SHA、当前修订/构件数和 NEW 目录，真实四视图及完整回执。`review-visual-revision-local --manifest ABS --manifest-sha256 SHA` 仅核验当前 checkpoint、真实图像及宿主来源声明，输出局部建议或拒绝；不冒称视觉语义已匹配或授权模型外发。嵌套原生渲染由 TOMO3D #955 提供。

本机知识：`tomoai construction-knowledge-catalog-help-local`；`construction-knowledge-catalog-create-manifest-local` 显式选择 JSONL 册、可见范围及另选卡/模型清单和实际3DM，自动pin，输出NEW不覆盖；标签、卡片、参数/应用/关系；模型 locate 与 bind 分开，关联不等于几何导入。未知权利不外发、不虚构。普通模型 MCP 不注册这些 owner-local 工具。

## 当前证据

- 当前主线3整合：默认 Rust 545 通过 / 0 失败 / 98 忽略，all-features 547 / 0 / 114；已实跑桌面 CLI/WASM 参数只读审阅四组，旧提案与窗洞、独立体块对照仍通过。初次构建磁盘空间不足，清理本地产物后实际重跑；真实外部模型调用 0。

- [#93](https://github.com/mikidaren/TOMOAI/pull/93)、[#100](https://github.com/mikidaren/TOMOAI/pull/100)、[#107](https://github.com/mikidaren/TOMOAI/pull/107)：20册568卡可本机结构化读取，24份3DM实际绑定；正式严格库0/20（权利未知等），未证明可编辑导入。
- [#94](https://github.com/mikidaren/TOMOAI/pull/94)–[#99](https://github.com/mikidaren/TOMOAI/pull/99)、[#108](https://github.com/mikidaren/TOMOAI/pull/108)：真实本机来源→概念候选→隔离原生；模拟推理，不是测绘。严格来源、照片与禁止假设仍保留。
- [#101](https://github.com/mikidaren/TOMOAI/pull/101)、[#104](https://github.com/mikidaren/TOMOAI/pull/104)：OpenCode 固定端点及真实HTTP诊断；缺Key明确离线，结果未知不重放。
- [#102](https://github.com/mikidaren/TOMOAI/pull/102)、[#105](https://github.com/mikidaren/TOMOAI/pull/105)：共享Block与96叶原生规模已实测；不等同真实模型自主建完整建筑。
- [#103](https://github.com/mikidaren/TOMOAI/pull/103)、[#106](https://github.com/mikidaren/TOMOAI/pull/106)、[#109](https://github.com/mikidaren/TOMOAI/pull/109)、[#110](https://github.com/mikidaren/TOMOAI/pull/110)：连续墙厚编辑、本机冷读及自动预览。隔离历史10步Undo/Redo，不是实时桌面的一次撤销。

## 下一步

1. [#111](https://github.com/mikidaren/TOMOAI/pull/111) 主线1已合入；真实模型可用性改进：兼容规范化返回的模型名、空 SSE 事件、缺失用量（明确 unavailable）和单一 JSON 代码围栏；保留实际严格 JSON 和工具执行校验。研究概念的模型首轮只传简明工作指令，完整 Skill 仍留在本机。原生装配四视图配套主线修复已合入，实测：37构件/17实例，壁厚240→200→220→240→220 mm，rev49→89，10,230,013 B checkpoint 与旧证据同SHA，1200×600 PNG 2.28s，原档不变。FreeCAD 1.0 独立 AP214/AP242 各16闭体，37摆放、666材料对、296空区、68接触、12材料/空气探针，体积82.85345m³。模型端点 `opencode` + `deepseek-v4.1-flash`，凭据由操作者配置；本机 SSE 对照标记 loopback_response，不把它当真实付费推理；缺用量不阻止合法决定，已报告的部分总量与完整性分开。
2. [#112](https://github.com/mikidaren/TOMOAI/pull/112) 主线2已合入（Windows/Linux/Handoff全绿）。真实桌面：现本仓新增 `desktop-session/1` 结合宿主的选区/图层/修订给出阵列、整数毫米移动、独立体块、严格内置窗洞提案。真实原生预览、确认、持久提交/一次撤销由宿主 owner 接入，详见 [桌面提案](DESKTOP-SESSION-HANDOFF.md) 与 [原生交接](NATIVE-OWNER-DESKTOP.md)。[后台Agent](DESKTOP-AGENT-RUN.md) 调用真实CLI并异步轮询/取消，只可输出新隔离草案，不修改当前工程；配置真实模型仍必要。自然研究返回实际候选/缺参，提供用户重新授权的下一步，不重放旧请求。
3. 通用可编辑多层建筑连续改参实测：37个放置构件、16个定义成员、7个Block定义、17个实例、4个Group、8处保护空域，rev49→59→62→72→83→92→102。依次墙厚240→200、立面变体2窗洞1750→1500、墙厚200→220、层高3000→3125、住宅开间4000→4250（固定底部门架）、墙厚220→200mm。各操作保留原生历史/身份；独立FreeCAD1.0 AP214/AP242各16闭体、37放置、666材料对、296空域、68设计接触、12材料探针；终态85.31375m³，848.425m²。层高11步、开间9步及最后墙厚10步Undo/Redo独立实际恢复。最后仍为隔离概念而非施工/测绘认证；真实外部模型、活跃桌面实时滑杆与一次Undo下一阶段验证，禁止案例预置答案或围栏类PR。

[上一交接](https://github.com/mikidaren/TOMOAI/blob/c3d8ae32b6bce26a1c49b770e407eb6685a69f76/docs/STATUS.md) · [操作手册](DOT-PLAYBOOK.md) · [职责](../AGENTS.md)
