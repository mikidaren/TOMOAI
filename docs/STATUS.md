# TOMOAI 当前交接

只保留可执行入口、验证与恢复条件；运行日志在对应 PR。远端最多一个开放 PR（含 Draft）。

## 用户动作

TOMOAI 负责模型决策、来源、Skill、MCP与可调参数，TOMO3D 负责自研 Rust 精确几何与原生档。真实模型须显式选择端点/模型、凭据、公开文本授权与独立输出。研究概念另需当前请求明确允许可调假设与宿主 research/isolated-draft 授权；源、图、实测、施工与原貌约束不静默降级。无实际模型回执时不冒称 live。STEP 仅独立验收。

通用几何：`component_layout` 可组合不同宽度、材料、开洞和局部楼板，`instance_patterns` 压缩重复实例；可选 `module_repeat` 在同一编号组/轴/count/pitch 下组织共享嵌套 Block，不复制原始 B-Rep。当前嵌套只允许显式概念、平移及二进制精确组合，不支持混合显式实例、照片或 support_graph。物理层关联是名义分带，不是原生楼层组重绑。源体/保护空区及实际 occurrence 查询独立核验。

隔离本机参数：`inspect-parametric-wall-controls --native-cli ABS --native-sha256 SHA`（固定前档请求 stdin）冷读经验证的当前厚度、范围、revision、checkpoint/plan SHA 和侧墙图。状态的 advance_available 仅阶段容量，不是预览审批。用户可用 `prepare-parametric-wall-advance-review` 只读绑定当前原生预览、原始请求、目标、固定native与独立renderer SHA（可选默认同pin）、唯一新目录；再用 `confirm-parametric-wall-advance-review` + 确切review SHA和授权生成隔离后继。兼容旧same-pin语法。仍非当前工程CAS/一次Undo。直接选择新厚度并明确授权也可用 `advance-parametric-wall-thickness --native-cli ABS --native-sha256 SHA --out NEW --allow-isolated-draft`；完整前序 pin 再验证。每次生成新独立档，不覆盖旧档；当前不是实时桌面 Blueprint/一次 Undo。

本机视觉：`agent-compatible-build` 可显式加 `--allow-local-render --preview-out ABS_NEW`，用同一pin原生程序在同轮实际隔离档验证成功后自动四视图；未授权零本地渲染；预览路径冲突在CLI入口拒绝、零模型/原生调用，渲染失败不重放、不抹掉原生成功。工具拒绝日志区分调用前与MCP拒收。`capture-native-preview-local` 使用明确选择的原生档、固定 renderer SHA、当前修订/构件数和 NEW 目录，真实四视图及完整回执。`review-visual-revision-local --manifest ABS --manifest-sha256 SHA` 仅核验当前 checkpoint、真实图像及宿主来源声明，输出局部建议或拒绝；不冒称视觉语义已匹配或授权模型外发。嵌套原生渲染由 TOMO3D #955 提供。

本机知识：`tomoai construction-knowledge-catalog-help-local`；`construction-knowledge-catalog-create-manifest-local` 显式选择 JSONL 册、可见范围及另选卡/模型清单和实际3DM，自动pin，输出NEW不覆盖；标签、卡片、参数/应用/关系；模型 locate 与 bind 分开，关联不等于几何导入。未知权利不外发、不虚构。普通模型 MCP 不注册这些 owner-local 工具。

## 当前证据

- [#93](https://github.com/mikidaren/TOMOAI/pull/93)、[#100](https://github.com/mikidaren/TOMOAI/pull/100) 20册568卡可本机结构化读取，24份3DM实际字节绑定，5/24参考视图诊断，正式严格库0/20（权利未知等）；中文标签与选择门禁真测。没有可编辑导入/外发证明。
- [#94](https://github.com/mikidaren/TOMOAI/pull/94)–[#99](https://github.com/mikidaren/TOMOAI/pull/99)：通用公开来源/五项来源 pin/实际本机模拟 Agent→MCP→native，合成来源概念，不是测绘或真实外部模型。两类复式4实例12摆放体/6定义体，独立 FreeCAD AP214/AP242 10.5m³，浮点空区微残余约2.18e-17m³。
- [#101](https://github.com/mikidaren/TOMOAI/pull/101)、[#104](https://github.com/mikidaren/TOMOAI/pull/104) OpenCode 两个固定兼容端点及凭据门禁；HTTP回执、明确拒绝/未知/超时与使用量分离，缺 Key offline_fallback，不擅自换路/重放。真实本机 TCP/SSE 5/5；先回1次再改测试carrier，边界2但HTTP仅1、streams/usage不完整。全524/526过；远端模型实际未调用。
- [#102](https://github.com/mikidaren/TOMOAI/pull/102) 实际MCP 32实例16组96计划体；紧凑6996B/显式9154B，计划同字节（省23.57%字节，非token）。实际4实例两种表达原生档同字节。
- [#103](https://github.com/mikidaren/TOMOAI/pull/103) 连续隔离墙240→200→220→240 rev49→59→69→79；每次10/16定义再生、6保留、37构件/8空区，回240当前graph同原始（历史文件不同）。10步原生Undo/Redo 200↔220；实际62.64s含两次编辑、负控及历史。独立FreeCAD 220/返240各16闭体37体/666材料对/296空区/68接触/12探针，体积82.85345/85.97055m³。无live桌面。
- [#105](https://github.com/mikidaren/TOMOAI/pull/105) 双平台及Native/WASM已合入：通用共享嵌套从真实本机模拟Agent/MCP到12实际叶、2根2槽/3定义2组，6源BRep未改，2次原生cold query逐路径匹配；全525/527、0失败，21MCP通过；11.83s实际opt-in。独立host-only规模96叶/16根/2槽/6源体，16次真实cold query，84m³，4560材料对零，私空对零，普通浮点空区微残余2.18e-17m³；非模型自主96实例、非整栋建筑。TOMO3D [#955](https://github.com/mikidaren/OpenRhino-RS/pull/955) 通用原生renderer已获授权并合入，3421项全过、Native/WASM三档CP一致，Windows CI绿；小例嵌套PNG与平铺逐字节相同，96体真实PNG。
- [#106](https://github.com/mikidaren/TOMOAI/pull/106) 冷控件/预览：已有真 rev69/220 与 rev79/240状态冷读及陈旧修订拒绝；真实rev79新四视图，rev49虽active graph同却精确pin拒、陈旧rev、旧PNG重新pin及遮挡修改均拒，正向advice-only。真实本机图像验证，不是真模型视觉理解或目标几何已渲染。重基全528/530、0失败；冷控件actual1/1 20.89s；fresh视觉1正4负均真实。本机 full-offer OpenAI-compatible CLI 2次实际SSE模拟决策，8原生叶、2根、2真冷查询，fixture reported60 token（非真实模型计量），12.875s；另真实新原生预览。

## 当前主线（2026-12-25）

1. 真实模型可用：兼容规范化返回的模型名、空 SSE 事件、缺失用量（明确 unavailable）和单一 JSON 代码围栏；保留实际严格 JSON 和工具执行校验。研究概念的模型首轮只传简明工作指令，完整 Skill 仍留在本机。原生装配四视图已在配套原生候选实测：37构件/17实例，壁厚240→200→220→240→220 mm，rev49→89，10,230,013 B checkpoint 与旧证据同SHA，1200×600 PNG 2.28s，原档不变。FreeCAD 1.0 独立 AP214/AP242 各16闭体，37摆放、666材料对、296空区、68接触、12材料/空气探针，体积82.85345m³。配套原生修复尚待合入。模型端点 `opencode` + `deepseek-v4.1-flash`，凭据由操作者配置；本机 SSE 对照标记 loopback_response，不把它当真实付费推理；缺用量不阻止合法决定，已报告的部分总量与完整性分开。
2. 真实桌面：`desktop-plan/1` 继续演进到 `desktop-session/1`，由宿主提供选区/图层/修订，交付原生预览、一次确认、原子提交和一次撤销。当前 CLI 隔离草案不是桌面写入。
3. 通用可编辑多层建筑与连续改参：框架、楼板、墙、门窗洞、屋顶、Block、Group、蓝图及自动四视图；先由实际模型自主完成，再验证窗洞/墙厚/层高/开间更新。禁止案例预置答案，不另开围栏类 PR。

## 上一阶段证据

[#107](https://github.com/mikidaren/TOMOAI/pull/107) 真实本机选册、自动SHA及明确可见/卡/模型选择；20册568卡与四项中文标签实际查询，旧来源同字节，重复选册/坏资产/过期卡拒绝。仍非正式权利审查或几何导入。[#108](https://github.com/mikidaren/TOMOAI/pull/108) 公开来源：显式可调概念授权可从真实本机 PDF 提取或零数值来源继续形成隔离概念候选；每项来源绑定完整原件/提取物，篡改拒绝。硬性现场丈量、禁止假设与旧grant冲突仍拒，完整明确“不需要现场丈量”可继续。自然命名+公开检索须有独立授权，非测绘。下一步当前预览绑定一次隔离批准→参数后继→新预览。实际240→220mm rev79→89通过，10/16定义变更、6保留、37摆放/8空区、4拒绝、80源文件未改变，FreeCAD AP214/AP242各16闭体37摆放/666对/296空区/68接触/12探针，V82.85345m³。最新预览实测旧8MiB cap拒绝10.23MB档案；不能借旧图，原生几何已证。两真实历史同pin前档新旧CLI审查同字节，错renderer均拒；不同renderer真实阳性尚待修复后验证。只有在实际获准服务通道运行裸提示盲测，才声明真实模型自主规划；不得预填名作或称示意为测绘。与 DOT1 的桌面持久参数/事务接口仍待真实联调，不把CLI冒称完整桌面体验。

[上一交接](https://github.com/mikidaren/TOMOAI/blob/c3d8ae32b6bce26a1c49b770e407eb6685a69f76/docs/STATUS.md) · [操作手册](DOT-PLAYBOOK.md) · [职责](../AGENTS.md)
