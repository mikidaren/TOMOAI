# TOMOAI 当前交接

只保留可执行入口、验证与恢复条件；运行日志在对应 PR。远端最多一个开放 PR（含 Draft）。

## Real-model checkpoint (2026-12-25)

- Direct OpenCode Go DeepSeek V4.1 Flash HTTPS, not CLI or loopback: configurable request ceiling 200,000 tokens, task ceiling 1,000,000 tokens, 1,200 seconds per request and 3,600 seconds per task. Source max 15 minutes; modeling/correction 45 minutes, budget visible to the model.
- Real public concept: 5 text + 1 vision, 49,864 tokens /217.818s; 91 byte-identical native B-Reps, 4 defs/instances/Groups, 7 materials, 4 voids. Four-view render3.536s; not survey or desktop write.
- Adjustable isolated concepts accept retained public text or admitted visual cues; unknown dimensions remain assumptions and conflicting values separate. Do not demand official-only/survey evidence for concepts. Native geometry/user writes stay strict, no mesh fallback.
- Public-landmark concept: 35 occurrences,32 exact sources,9 defs/12 instances,4 Groups,6 materials,7 voids; 41,124 tokens/245.521s, one actual vision; coarse massing, incomplete bracket/interior.

## 当前 P0 实测（2026-12-25）

[FAM1/FAM2](FAM1-WINDOW-FAMILY-HANDOFF.md)：#116 已合入；真实紧凑族入口单次调用 2,765 tokens、75.8s、1500×1350 窗两实例。此原生草案未证明严格接触、3DM 回写或关联改参。

## 用户动作

TOMOAI 负责模型决策、来源、Skill、MCP与可调参数，TOMO3D 负责自研 Rust 精确几何与原生档。真实模型须显式选择端点/模型、凭据、公开文本授权与独立输出。研究概念另需当前请求明确允许可调假设与宿主 research/isolated-draft 授权；源、图、实测、施工与原貌约束不静默降级。无实际模型回执时不冒称 live。STEP 仅独立验收。

通用几何：`component_layout` 可组合不同宽度、材料、开洞和局部楼板，`instance_patterns` 压缩重复实例；可选 `module_repeat` 在共享嵌套 Block、不复制B-Rep；限显式概念与精确平移，不支持混合实例、照片或support_graph。名义层带非真实楼层组，源体/保护空区/occurrence独立核验。

Wall parametric controls: use native CLI / selected checkpoint, revise thickness about an invariant centreline, generate an isolated successor only. See the family handoff.

Local preview: `agent-compatible-build --allow-local-render --preview-out ABS_NEW` creates actual pinned native views. Public image observation and native user-document confirmation remain different scopes.

本机知识：`tomoai construction-knowledge-catalog-help-local`；`construction-knowledge-catalog-create-manifest-local` 显式选择 JSONL 册、可见范围及另选卡/模型清单和实际3DM，自动pin，输出NEW不覆盖；标签、卡片、参数/应用/关系；模型 locate 与 bind 分开，关联不等于几何导入。未知权利不外发、不虚构。普通模型 MCP 不注册这些 owner-local 工具。

## 当前证据

- [#93](https://github.com/mikidaren/TOMOAI/pull/93)、[#100](https://github.com/mikidaren/TOMOAI/pull/100)、[#107](https://github.com/mikidaren/TOMOAI/pull/107)：20册568卡可本机结构化读取，24份3DM实际绑定；正式严格库0/20（权利未知等），未证明可编辑导入。
- Rich visual public-landmark control: 154 occurrences / 153 closed sources, 47,290 tokens / 268.513s. Larger 625-occurrence control: 62,641 tokens / 261.145s; native renderer 5.309s, checkpoint unchanged. Visual correspondence insufficient.
- Actual direct-model natural-language isolated draft refinement: one valid HTTP 200, 792 tokens / 66.037 s, selected two repeated members changed, others preserved; revision12→13 and independent cold one Undo/Redo exact. Repeat pitch is certified as one native edit; no desktop write claim.
- Direct-model topology refinement of a previously generated public landmark: 1 valid HTTP 200, 5,175 tokens / 95.389 s, selected one old member and created 11 exact members, 35 to 45 world occurrences. Revision65 to66, actual cold Undo67/Redo68 full original/edited graphs equal; all other groups, definitions and source archives unchanged. Not surveyed visual or engineering proof. Optional up to three different public reference images, one usable view sufficient. Official thumbnail 263,528 B; original not downloaded. Still need better full facade likeness. P4 gate 592/594 Rust tests green, 0 fail.

- Second actual model edit: 4,732 tokens / 89.489s, 45→52 occurrences, prior split retained; cold Undo/Redo exact. Native palette/resize/reposition and exact occupancy-checked external enlargement restore whole graphs. Existing tiny overlaps retained, no new positive intersection; structural proof not claimed. Native public draft review compared an actual public image and native PNG in one real call (2,102 tokens / 38.983 s), identifying six visual discrepancies; advisory only. Latest successor review reuses retained evidence. None certifies preliminary-design quality.
- Earlier preliminary trial: 16 live replies / 69,904 tokens, no geometry; repaired ordinary image discovery and phase budgets.

- Exact convex profile extrusion: actual native triangular/tapered supports, 2 source bodies / 4 placed, 2 voids, 1 shared Block. Explicit visual concept path reached real MCP/native with simulated model and vision only. Two-station rectangular taper now has true continuous closed geometry, actual native 16m³ and separate 0.75m³ slab. No unrestricted freeform loft.

- Real tower blind trial: 7 text + 1 vision valid, 125,708 tokens / 564.212s; actual 821 source B-Reps, 7 native stages, rev821. Original 29-edit assembly hit 64MiB checkpoint cap. Atomic recovery: 11 physical edits, rev832, 21.36MB, 8 definitions/8 roots/3 Groups, exact821 archives and one assembly Undo/Redo preserved. Fresh true editable host result, 93 logical controls, no model/geometry replay. Original failed receipt unchanged. Actual cold visual comparison 2,942 tokens / 58.583s; stair-step silhouette and crude crown/facade not preliminary-design fidelity.

- Tower live edit: 13,749 tokens, 821→855; 4096px detail. Live profile 13,492 tokens; retained 834 seeds, 442 raw overlaps <2e-11 mm (concept 1nm), one actual native rev833→834, cold Undo/Redo exact, visibly continuous waist/crown; no extra model call. Interior/crown/facade fidelity pending.

- Live facade: 34,632 tokens, 855 to 1019 native, one undo; real visual review 3,217 tokens flags dark facade and weak crown/bands. Semantic shaft/portal removed redundant coordinate inputs; real model 12,378 tokens, rev835 to 836, 1031 native, 4124 strict air checks and cold Undo/Redo. One representative floor only. 128MiB/2048 actual capacity proven; exterior still below initial-design.

## 下一步

1. [#111](https://github.com/mikidaren/TOMOAI/pull/111) 已合入兼容 SSE 与原生预览；旧37构件固定配方只作为历史测试，不再扩展。当前优先真实模型通用工具、独立验收及用户可编辑成果。
2. 当前主线：真实桌面。现本仓新增 `desktop-session/1` 结合宿主的选区/图层/修订给出阵列、整数毫米移动、独立体块、严格内置窗洞提案。真实原生预览、确认、持久提交/一次撤销由宿主 owner 接入，详见 [桌面提案](DESKTOP-SESSION-HANDOFF.md) 与 [原生交接](NATIVE-OWNER-DESKTOP.md)。[后台Agent](DESKTOP-AGENT-RUN.md) 调用真实CLI并异步轮询/取消，只可输出新隔离草案，不修改当前工程；配置真实模型仍必要。自然研究返回实际候选/缺参，提供用户重新授权的下一步，不重放旧请求。
3. 通用可编辑多层建筑与连续改参：框架、楼板、墙、门窗洞、屋顶、Block、Group、蓝图及自动四视图；先由实际模型自主完成，再验证窗洞/墙厚/层高/开间更新。禁止案例预置答案，不另开围栏类 PR。

[上一交接](https://github.com/mikidaren/TOMOAI/blob/c3d8ae32b6bce26a1c49b770e407eb6685a69f76/docs/STATUS.md) · [操作手册](DOT-PLAYBOOK.md) · [职责](../AGENTS.md)
