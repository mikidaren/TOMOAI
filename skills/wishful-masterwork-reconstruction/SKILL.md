---
name: wishful-masterwork-reconstruction
description: Research and recreate a named architectural work from correctly identified physical photographs, drawings and details into editable native CAD and Blueprint; visual concept first, independent measurement and verification before certification.
---

# Wish-style architectural reconstruction

1. **Identity and references.** Identify the named building and actual target physical photos. Search the architect, official architectural archive, photographer and project galleries such as ArchDaily. If user-supplied information is incorrect, continue research and replace it with correctly identified sources. Mark wrong-building, render-only and ambiguous references separately. Keep a categorized local source pack as specified in [source-pack](references/source-pack.md), with caption, identity, date, source URL, file hash and rights. Do not publish the original pictures or send them to providers without separate lawful authorization.
2. **Calibrate before sculpting.** Fit long vanishing lines and distinct corners to a visible photo ROI, lock source pixels/mask and a known dimensions/datum when available. Reserve independent landmarks; freeze camera before model changes. Do not infer scale or hidden depth from a single image. A reversible visual concept can start with an explicit scale assumption rather than waiting for perfect drawings.
3. **Architectural hierarchy.** Start from mass and slab contours, draw centerlines then symmetric thickness and height; 200/240 mm explicit adjustable conceptual defaults where no actual thickness is known. Use floor/zone groups, room/unit block prototypes, stable placements, mixed variants, material slots and parameterized rails, louvers and facade profiles. Repeat only verified relative rhythm; no uniform openings across exceptional or blind zone. Actual physical photo governs exterior appearance. Reference renders are weak hints. If actual photo identity is unresolved, model only identified local visible scope and keep uncertainty.
4. **Actual CAD and Blueprint.** TOMOAI plans and authors editable Blueprint; TOMO3D supplies native Rust B-Rep and generic geometry/graph/document transactions. Preserve source and prior accepted checkpoint. Show actual native preview, approve through trusted host, separate native persistent parameters, Blocks, Groups and actual material from plan hints. User should change sliders without another model invocation. No triangulated or raster substitute for exact geometry.
5. **Independent stage gates.** Compare same-camera silhouette, interior landmark positions, per-zone geometry/color/opaque-wall and openings, section material/air, variable windows, special bands and pilotis. A solid flat panel matching silhouette but filling visible cavities is a failure. Sweep bounded uncertain parameters and mark unidentifiable values adjustable. Report visual residuals, source scope, actual native readback/STEP, cold reopen/Undo and non-target bytes. Retain old verified checkpoint if the new version fails any relevant hard gate.
6. **Case promotion.** Report actual provider calls and tools, measured failures, hypotheses and cost. No claim complete while unknown hidden/occluded portion or native UI is untested. Only place in TOMOAI example library after explicit owner approval; working evidence may be kept privately and indexed separately.

[TOMOAI shared native workflow](../reference-architecture-modeling/SKILL.md) · [Reviewed public methods](references/public-methods.md).

## Agent 自主构件规划（不是案例脚本）

用户只给建筑愿望时，必须由 Agent 从输入、已核身份来源和可用工具 schema 自行决定构件、参数、材料、组和重复关系。不得读取预制案例的答案、专属建筑生成器、人工预填构件表或既有模型来冒充本次规划。资料文件夹与研究索引为证据，不是预生成建模指令。

- 常规建筑体块/构件族：调用 `tomoai_prepare_architectural_assembly`。
- 室内单元、立面构件族、Block 实例、楼层 Group、材质、保护空区：调用 `tomoai_prepare_component_layout`；它只产出方案及文档模板，严格拒绝正体积重叠和保护空区侵入。没有可信来源绑定时，参数只能是显式概念假设，不能把 declared_photo 摘要当成已经验证。
- 固定墙基线与可调厚度：调用 `tomoai_prepare_parametric_wall_blueprint`，优先保留参数关系，不以生成新墙替代原文档关联编辑。
- 实际生成必须由宿主在已批准的隔离草稿中使用同次 Agent 输出的结构化计划，通过通用原生内核与实际读回。任何工具成功文本都不证明几何真实、最终视觉正确或工程已提交。记录真实模型调用与工具返回，并独立校验。
- 已知建筑案例只作独立回归题；产品冻结后用未参与开发的公开建筑盲测。同一套技能与工具必须自主产出不同构件参数，禁止向模型展示评分答案或替模型补写参数。案例正式收录需业主另确认。
