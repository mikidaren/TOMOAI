# TOMOAI 当前交接

只保留可执行入口、验证与恢复条件；运行日志在对应 PR。远端最多一个开放 PR（含 Draft）。

## 当前 P0 实测（2026-12-25）

- 已用用户配置的 OpenCode Go `deepseek-v4.1-flash` 真实 HTTPS API（非 CLI、非 loopback）驱动通用 `component_layout`。输出上限 32,768 tokens，整轮预算 80,000；端点及 Key 由宿主配置，不放入仓库。
- 一次独立自然语言单层建筑愿望：1 个 HTTP 200 有效决策、3,954 input / 10,661 completion / 14,615 total tokens，40.429s 模型、101.563s 端到端，服务报告 Go allowance 0.00419382。真实 MCP 选中本次准备回执，TOMO3D 原生生成 20 体、1 Block 定义/实例、1 Group、4 材质，rev29、20 个 occurrence bounds、1 个保护空区；原生档冷读回、1200×600 四视图 PNG 完成。独立归档读回重算全部20体世界范围与候选一致，190对材料无正体积相交；入口实际净1.2×2.4 m、两窗各3×2 m，棚柱与棚顶有正面积接触。独立 pinned CLI `kernel context` 冷读 revision29、`lint` 20个源体全部闭合；但 `kernel 3dm-occurrences` 对实际 Block 的矩阵组合拒绝（3个叶体局部 Y=0.2m 与实例 Y=-3m 合成值需56位有效数，binary64 无法精确表示；须由宿主以因子分离/精确变换查询，禁止静默舍入），不能宣称原生世界 occurrence oracle 已过。入口仍有50 mm台阶、无坡道，未证明无障碍/承载、审美、现状还原或桌面集成。
- 已修复实际 Windows 原生路径入口、早到 SSE usage、输出 token 截断、普通概念误分流和通用工具字段诊断；不再默认套固定建筑配方。标准 JSON 决策保持严格，Go 原生 function-call 多调用实验未纳入发布；无自动重放。下一步：真实连续改模和多层/复杂建筑盲测，改参原生事务与桌面接入。不将该次测试加入案例库。
## 用户动作

TOMOAI 负责模型决策、来源、Skill、MCP与可调参数，TOMO3D 负责自研 Rust 精确几何与原生档。真实模型须显式选择端点/模型、凭据、公开文本授权与独立输出。研究概念另需当前请求明确允许可调假设与宿主 research/isolated-draft 授权；源、图、实测、施工与原貌约束不静默降级。无实际模型回执时不冒称 live。STEP 仅独立验收。

通用几何：`component_layout` 可组合不同宽度、材料、开洞和局部楼板，`instance_patterns` 压缩重复实例；可选 `module_repeat` 在同一编号组/轴/count/pitch 下组织共享嵌套 Block，不复制原始 B-Rep。当前嵌套只允许显式概念、平移及二进制精确组合，不支持混合显式实例、照片或 support_graph。物理层关联是名义分带，不是原生楼层组重绑。源体/保护空区及实际 occurrence 查询独立核验。

隔离本机参数：`inspect-parametric-wall-controls --native-cli ABS --native-sha256 SHA`（固定前档请求 stdin）冷读经验证的当前厚度、范围、revision、checkpoint/plan SHA 和侧墙图。状态的 advance_available 仅阶段容量，不是预览审批。用户可用 `prepare-parametric-wall-advance-review` 只读绑定当前原生预览、原始请求、目标、固定native与独立renderer SHA（可选默认同pin）、唯一新目录；再用 `confirm-parametric-wall-advance-review` + 确切review SHA和授权生成隔离后继。兼容旧same-pin语法。仍非当前工程CAS/一次Undo。直接选择新厚度并明确授权也可用 `advance-parametric-wall-thickness --native-cli ABS --native-sha256 SHA --out NEW --allow-isolated-draft`；完整前序 pin 再验证。每次生成新独立档，不覆盖旧档；当前不是实时桌面 Blueprint/一次 Undo。

本机视觉：`agent-compatible-build` 可显式加 `--allow-local-render --preview-out ABS_NEW`，用同一pin原生程序在同轮实际隔离档验证成功后自动四视图；未授权零本地渲染；预览路径冲突在CLI入口拒绝、零模型/原生调用，渲染失败不重放、不抹掉原生成功。工具拒绝日志区分调用前与MCP拒收。`capture-native-preview-local` 使用明确选择的原生档、固定 renderer SHA、当前修订/构件数和 NEW 目录，真实四视图及完整回执。`review-visual-revision-local --manifest ABS --manifest-sha256 SHA` 仅核验当前 checkpoint、真实图像及宿主来源声明，输出局部建议或拒绝；不冒称视觉语义已匹配或授权模型外发。嵌套原生渲染由 TOMO3D #955 提供。

本机知识：`tomoai construction-knowledge-catalog-help-local`；`construction-knowledge-catalog-create-manifest-local` 显式选择 JSONL 册、可见范围及另选卡/模型清单和实际3DM，自动pin，输出NEW不覆盖；标签、卡片、参数/应用/关系；模型 locate 与 bind 分开，关联不等于几何导入。未知权利不外发、不虚构。普通模型 MCP 不注册这些 owner-local 工具。

## 当前证据

- [#93](https://github.com/mikidaren/TOMOAI/pull/93)、[#100](https://github.com/mikidaren/TOMOAI/pull/100)、[#107](https://github.com/mikidaren/TOMOAI/pull/107)：20册568卡可本机结构化读取，24份3DM实际绑定；正式严格库0/20（权利未知等），未证明可编辑导入。
- [#94](https://github.com/mikidaren/TOMOAI/pull/94)–[#99](https://github.com/mikidaren/TOMOAI/pull/99)、[#108](https://github.com/mikidaren/TOMOAI/pull/108)：真实本机来源→概念候选→隔离原生；模拟推理，不是测绘。严格来源、照片与禁止假设仍保留。
- [#101](https://github.com/mikidaren/TOMOAI/pull/101)、[#104](https://github.com/mikidaren/TOMOAI/pull/104)：OpenCode 固定端点及真实HTTP诊断；缺Key明确离线，结果未知不重放。
- [#102](https://github.com/mikidaren/TOMOAI/pull/102)、[#105](https://github.com/mikidaren/TOMOAI/pull/105)：共享Block与96叶原生规模已实测；不等同真实模型自主建完整建筑。
- [#103](https://github.com/mikidaren/TOMOAI/pull/103)、[#106](https://github.com/mikidaren/TOMOAI/pull/106)、[#109](https://github.com/mikidaren/TOMOAI/pull/109)、[#110](https://github.com/mikidaren/TOMOAI/pull/110)：连续墙厚编辑、本机冷读及自动预览。隔离历史10步Undo/Redo，不是实时桌面的一次撤销。

## 下一步

1. [#111](https://github.com/mikidaren/TOMOAI/pull/111) 主线1已合入；真实模型可用性改进：兼容规范化返回的模型名、空 SSE 事件、缺失用量（明确 unavailable）和单一 JSON 代码围栏；保留实际严格 JSON 和工具执行校验。研究概念的模型首轮只传简明工作指令，完整 Skill 仍留在本机。原生装配四视图配套主线修复已合入，实测：37构件/17实例，壁厚240→200→220→240→220 mm，rev49→89，10,230,013 B checkpoint 与旧证据同SHA，1200×600 PNG 2.28s，原档不变。FreeCAD 1.0 独立 AP214/AP242 各16闭体，37摆放、666材料对、296空区、68接触、12材料/空气探针，体积82.85345m³。模型端点 `opencode` + `deepseek-v4.1-flash`，凭据由操作者配置；本机 SSE 对照标记 loopback_response，不把它当真实付费推理；缺用量不阻止合法决定，已报告的部分总量与完整性分开。
2. 当前主线：真实桌面。现本仓新增 `desktop-session/1` 结合宿主的选区/图层/修订给出阵列、整数毫米移动、独立体块、严格内置窗洞提案。真实原生预览、确认、持久提交/一次撤销由宿主 owner 接入，详见 [桌面提案](DESKTOP-SESSION-HANDOFF.md) 与 [原生交接](NATIVE-OWNER-DESKTOP.md)。[后台Agent](DESKTOP-AGENT-RUN.md) 调用真实CLI并异步轮询/取消，只可输出新隔离草案，不修改当前工程；配置真实模型仍必要。自然研究返回实际候选/缺参，提供用户重新授权的下一步，不重放旧请求。
3. 通用可编辑多层建筑与连续改参：框架、楼板、墙、门窗洞、屋顶、Block、Group、蓝图及自动四视图；先由实际模型自主完成，再验证窗洞/墙厚/层高/开间更新。禁止案例预置答案，不另开围栏类 PR。

[上一交接](https://github.com/mikidaren/TOMOAI/blob/c3d8ae32b6bce26a1c49b770e407eb6685a69f76/docs/STATUS.md) · [操作手册](DOT-PLAYBOOK.md) · [职责](../AGENTS.md)
