# TOMOAI 当前交接

只保留可执行入口、验证与恢复条件；运行日志在对应 PR。远端最多一个开放 PR（含 Draft）。

## Real-model checkpoint (2026-12-25)

- Direct OpenCode Go DeepSeek V4.1 Flash HTTPS, not CLI or loopback: configurable request ceiling 200,000 tokens, task ceiling 1,000,000 tokens, 1,200 seconds per request and 3,600 seconds per task. Source phase prioritizes at most 15 minutes, reserving 45 minutes for modeling and correction; the model sees the remaining budget. Other providers retain their existing defaults.
- Independent natural-language public-building control: 5 text and 1 actual visual HTTP 200 responses, 49,864 reported tokens, 217.818 s end-to-end. An Agent-selected ordinary public article was actually opened, its visible screenshot sent to the model, and accepted qualitative observations informed the generic component plan. TOMO3D generated 91 native closed B-Rep source bodies, four Block definitions/instances, four Groups, seven material bindings categories and four protected-void checks. Native revision 112; all 91 original archives retained byte-identically. Native four-view PNG is 1200×600, 3.536 s render. No measured survey, independent appearance match, or desktop write is claimed.
- A separate named-building attempt generated 100 native bodies from actually retained public text in 314.148 s (87,642 reported tokens), but had no valid visual observation and conflicting reported dimensions. This remains a provisional editable concept, not an accurate original-building reconstruction.
- The real workflow now accepts actual retained public text OR current host-accepted qualitative image observations for an explicitly adjustable isolated concept. Unknown dimensions are assumptions; conflicting reported values stay visible as distinct candidates. Do not force official-only sources or fail a valid concept on absent survey-grade evidence. Keep native geometry and user-document authorization strict; do not lower them to mesh or silent fallback.
- A harder public-landmark blind test independently generated 35 occurrences from 32 exact native closed B-Rep archives, nine Block definitions, 12 instances, four Groups and six materials, in 245.521 s and 41,124 reported tokens (four text replies and one actual visual reply, five valid HTTP 200 responses). First layout submission passed. Raw archives and the native preview checkpoint verified byte-identically; seven protected voids checked. Coarse recognizable massing only, not a detailed visual reconstruction: bracket/lattice and interior geometry remain incomplete. The generic intake and consumed-research transition fixes are now included.
- Next: autonomous ordinary image search and native building-detail refinement; then natural-language same-document local parameter edit, preview, confirmation and one undo through the desktop host. Do not publish named case assets as examples pending owner review.

## 当前 P0 实测（2026-12-25）

- #115 actual direct model 14,615 tokens / 101.563 s, 20 native bodies; later two-storey concept 35 occurrences. Exact as-built and accessible circulation not proven.
[FAM1/FAM2](FAM1-WINDOW-FAMILY-HANDOFF.md)：#116 已合入；真实紧凑族入口单次调用 2,765 tokens、75.8s、1500×1350 窗两实例。此原生草案未证明严格接触、3DM 回写或关联改参。

## 用户动作

TOMOAI 负责模型决策、来源、Skill、MCP与可调参数，TOMO3D 负责自研 Rust 精确几何与原生档。真实模型须显式选择端点/模型、凭据、公开文本授权与独立输出。研究概念另需当前请求明确允许可调假设与宿主 research/isolated-draft 授权；源、图、实测、施工与原貌约束不静默降级。无实际模型回执时不冒称 live。STEP 仅独立验收。

通用几何：`component_layout` 可组合不同宽度、材料、开洞和局部楼板，`instance_patterns` 压缩重复实例；可选 `module_repeat` 在同一编号组/轴/count/pitch 下组织共享嵌套 Block，不复制原始 B-Rep。当前嵌套只允许显式概念、平移及二进制精确组合，不支持混合显式实例、照片或 support_graph。物理层关联是名义分带，不是原生楼层组重绑。源体/保护空区及实际 occurrence 查询独立核验。

Wall parametric controls: use native CLI / selected checkpoint, revise thickness about an invariant centreline, generate an isolated successor only. See the family handoff.

Local preview: `agent-compatible-build --allow-local-render --preview-out ABS_NEW` creates actual pinned native views. Public image observation and native user-document confirmation remain different scopes.

本机知识：`tomoai construction-knowledge-catalog-help-local`；`construction-knowledge-catalog-create-manifest-local` 显式选择 JSONL 册、可见范围及另选卡/模型清单和实际3DM，自动pin，输出NEW不覆盖；标签、卡片、参数/应用/关系；模型 locate 与 bind 分开，关联不等于几何导入。未知权利不外发、不虚构。普通模型 MCP 不注册这些 owner-local 工具。

## 当前证据

- [#93](https://github.com/mikidaren/TOMOAI/pull/93)、[#100](https://github.com/mikidaren/TOMOAI/pull/100)、[#107](https://github.com/mikidaren/TOMOAI/pull/107)：20册568卡可本机结构化读取，24份3DM实际绑定；正式严格库0/20（权利未知等），未证明可编辑导入。
- The public-landmark detail control with richer actual visual descriptions produced 153 native source bodies and 154 occurrences, 47,290 reported tokens / 268.513 s. Stronger visible base/fin detail; no protected-void proof. A larger named-building control produced 46 source bodies / 625 occurrences, 62,641 tokens / 261.145 s; the paired native renderer now renders all 625 in 5.309 s without altering the source checkpoint. Overall visual correspondence remains insufficient.
- Actual direct-model natural-language isolated draft refinement: one valid HTTP 200, 792 tokens / 66.037 s, selected two repeated members changed, others preserved; revision12→13 and independent cold one Undo/Redo exact. Current edit entry supports one accepted draft and certified atomic repeat pitch; no arbitrary multi-turn successor support or desktop write claim.

## 下一步

1. [#111](https://github.com/mikidaren/TOMOAI/pull/111) 已合入兼容 SSE 与原生预览；旧37构件固定配方只作为历史测试，不再扩展。当前优先真实模型通用工具、独立验收及用户可编辑成果。
2. 当前主线：真实桌面。现本仓新增 `desktop-session/1` 结合宿主的选区/图层/修订给出阵列、整数毫米移动、独立体块、严格内置窗洞提案。真实原生预览、确认、持久提交/一次撤销由宿主 owner 接入，详见 [桌面提案](DESKTOP-SESSION-HANDOFF.md) 与 [原生交接](NATIVE-OWNER-DESKTOP.md)。[后台Agent](DESKTOP-AGENT-RUN.md) 调用真实CLI并异步轮询/取消，只可输出新隔离草案，不修改当前工程；配置真实模型仍必要。自然研究返回实际候选/缺参，提供用户重新授权的下一步，不重放旧请求。
3. 通用可编辑多层建筑与连续改参：框架、楼板、墙、门窗洞、屋顶、Block、Group、蓝图及自动四视图；先由实际模型自主完成，再验证窗洞/墙厚/层高/开间更新。禁止案例预置答案，不另开围栏类 PR。

[上一交接](https://github.com/mikidaren/TOMOAI/blob/c3d8ae32b6bce26a1c49b770e407eb6685a69f76/docs/STATUS.md) · [操作手册](DOT-PLAYBOOK.md) · [职责](../AGENTS.md)
