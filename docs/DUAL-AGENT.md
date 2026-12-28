# 快速建模与双 Agent 监督建模

- 快速：继续使用已有 `agent-compatible-build`，不会因升级自动触发监督调用。
- 专业：显式选用 `agent-compatible-dual-build`。用户只需提供一次原始建模目标与可选参考图；建模 Agent 负责现有 MCP / TOMO3D 原生工具，监督 Agent 只读原始目标、参考图和当前真实原生预览，返回接受、局部纠正、需要用户决定。局部改模沿同一文档历史接续，保留其他构件，禁止把整栋重建当作局部改动。
- 模型独立选择：默认是同一个所选模型的独立新监督会话。用户也可以指定不同的 `--supervisor-provider NAME --supervisor-model ID`。独立模型需有实际可用的对应 API 配置；非已知 Go DeepSeek 多模态路由需由操作者核实模型文档并显式提供 `--supervisor-vision-documentation HTTPS`，不自动探测或降级到另一个模型。Astra API 端点与账户此处未验证。

查看产品 CLI 的实际参数：

```text
tomoai agent-compatible-dual-build --help
```

宿主将用户输入的原始 UTF-8 任务送入 stdin，并提供已选 provider/model、curl 和 TOMO3D native 路径及 SHA，独立新输出目录 `--out`，以及显式 `--allow-public-text --allow-isolated-draft --allow-public-component-controls --allow-grouped-member-revision --allow-supervisor-review`。选定参考图片时使用 `--allow-local-reference-image-vision --local-reference-image ABS SHA`（1–6 个）；无参考图仍可审查文字目标与原生预览，但不能宣称照片相似性。双模式目前不自动网络搜集参考资料。图像、原始任务和生成预览仅发送给明确选中的服务，不上传原生检查点或项目文件。

`--max-rounds 1..8` 计数监督次数（最多再执行 rounds−1 次局改）；例如 3 次监督、总计 `--max-task-tokens 1000000 --time-budget-seconds 1800`，另可设置每次输出上限。两路累计实际报告的 token；预算耗尽、用量未知、未验证的传输、不能继续、需要用户决定或已接受即停止，不自动重放。图像输入 token 数由服务实际报告，不能在发送前假装精确已知；已经启动的本机原生事务可在期限后完成，绝不因此发起下一次模型调用。

最后 `complete.json` 包含停止原因、最近一次经验证的原生检查点/PNG、总已报告 token 与完整性、简短监督意见。每轮 `receipt.json` 和 `supervisor.json` 保留详细过程；前一稿不覆盖。监督接受只是视觉/意图建议，不是测绘、结构证明或项目写入许可。当前实证范围为支持的孤立概念组件编排和原生 grouped member 局改；如果首稿合法且已验证，但现有局改载体不支持其解析/族/支承/嵌套配方，保留首稿并明确停止，不额外调用监督。不宣称任意解析曲面或现有用户工程均可自动编辑。

## 已执行的本机端到端验收

两个独立 localhost 接收器使用不同模型 ID，真实 CLI→MCP→TOMO3D 初建、原生 PNG→监督纠正→同历史一次局部原生更新→新 PNG→监督接受：2 闭合 B-Rep 出现次数，原生 rev8→9，一次 Undo，一未选构件的完整原生记录保持，四次 localhost 回复累计报告 520 tokens；未调用远端模型。缺失监督 token 回执的负例保留初始原生模型和 PNG，停止且不发送第三次请求。这证明产品编排、双角色及真实内核联动，而非真实模型的建筑质量评估；还需实际经用户授权的双远端服务测试。

## Headless Professional DWG

Same embedded native workflow, no project writes:

```text
tomoai agent-professional-dwg --help
tomoai agent-professional-dwg start < request.json
tomoai agent-professional-dwg inspect < continued-request.json
tomoai agent-professional-dwg continue < continued-request.json
```

The help output specifies the local operator JSON request: original goal, one
pinned DWG, pinned native and curl carriers, selected builder/supervisor and
explicit derived-text, image, supervision and isolated-draft grants; no raw DWG
upload. The start request may set `pause_after_accepted_floor: true`. For a
closed pause or eligible known unbuilt floor fault, keep the original source,
goal, grants, model roles and budget unchanged; give a fresh sibling output
root and the previous run's actual complete, resume-contract, schedule and
paused/recoverable-head SHA-256 pins in `prior`. Read-only inspect uses the same
validation as Continue, and reports remaining tokens/time/rounds and next
floor; it never claims or writes a run or contacts a provider. Only an explicit
`allow_continue: true` starts the next segment. An unknown provider request
is not replayed; one continuation segment is currently supported. The terminal
JSON and durable receipts preserve actual execution results, including
non-completion, rather than claiming a successful whole building.


For multiple independent tasks, `tomoai agent-professional-dwg batch --help`
describes a ledger root and explicit case list. Each case uses the same
single-case request and separate output root/budget. A failure is recorded
without stopping later cases. Repeating the exact manifest reuses completed
terminal/error records and cannot rerun an incomplete started case. The batch
result preserves each product status, not an IFC or independent quality score.


A batch case may also use action `prepare-dxf` and the existing
`tomoai.dxf-reference-collection-request/1` request object. This calls the
native read-only multi-file collection with each source's own units, role
hint, layers and page offsets. It retains actual per-source and nominal
alignment receipts, including unresolved files. A source-only result is
not an editable model, measured registration, IFC export or benchmark pass.

### Scope-aware local DXF component preparation

The local owner can prepare native record/curve and label pages once with
`dxf_prepared_pages::prepare_local_dxf_source_pages`. Its pinned index and each
actual native page are rechecked by the consumer; older carriers can still use
the paged source inspection. The prepared page path and carrier pin belong to
the local host, not a provider/model argument.

Three local JSON-on-stdin actions are available:

- `dxf-semantic-inventory` with schema `tomoai.dxf-semantic-inventory-request/1`:
  source ID, local drawing/source SHA, local native carrier/SHA, fresh output,
  optional unit and nominal level, and optional `prepared_pages`
  (`root`, `index_sha256`, `native_sha256`). The result includes actual record
  candidates, known auxiliary and omitted records, source topology groups,
  drawn closed-centerline candidates when available, and grid/title/navigation
  scopes. Use `build_topology:false`, `summary_only:true`, and
  `retain_all_actual_segments:false` for a compact whole-source index.
- `dxf-sheet-registration` with schema `tomoai.dxf-sheet-registration-request/1`:
  pinned full inventories, source pins, an actual owner-bound reference sheet,
  a nominal axis-match tolerance and fresh output. Actual local axis signatures
  can match a full or partial grid independently for each sheet. An ambiguous
  location, reflection, or missing role remains unresolved; alignment does not
  itself establish the floor or physical registration.
- `dxf-component-draft` with schema `tomoai.dxf-component-draft-request/1`:
  same actual local native carrier, fresh isolated output, explicit adjustable
  vertical rules, and explicit isolated-draft authorization. A simple collection
  can be used directly; multiple drawing sheets use `scoped_registration` with
  an actual pinned registration receipt, inventory pins and selected source
  scope IDs, nominal levels, and optional permitted classes. Localized actual
  beam/slab text may contribute a nominal vertical dimension candidate. Closed
  outlines and explicitly accepted parallel bands can become exact native
  material parts. Identical full local geometry shares a native definition;
  each logical component retains its own source evidence and actual body
  occurrence list. An explicit nominal material join may trim a lower-priority
  rectangular member while preserving its logical identity and source envelope.

These are local preparation and isolated native material draft actions, not
survey certification, automatic IFC semantic validation or project Apply.
Complex openings, symbol relationships, nonrectangular geometry not admitted
by the current route, and missing data remain visible unresolved candidates.
Raw source bytes and prior output directories are not replaced. The direct
orthogonal layout uses the actual native document command and placed-part
capacity rather than independent small prototype/instance ceilings; a larger
multi-floor job can be staged separately.


For an existing native model and an explicit owner-provided IFC occurrence
mapping, a case may use action `export-ifc` and request schema
`tomoai.explicit-native-ifc-export-request/1`. Supply pinned absolute
`native`, `checkpoint`, `mapping` paths and their respective
`native_sha256`, `checkpoint_sha256`, `mapping_sha256` values, plus a fresh
absolute directory `out`; `time_budget_seconds` is optional. This invokes
the actual native `ifc export-model`, retains its stdout receipt and output
IFC pin, and checks that input bytes are unchanged. No source recognition or
semantic mapping is inferred. The batch reports available and newly exported
IFC counts separately; independent readback/evaluation remains a separate step.

For an already accepted source-bound CAD2BIM native draft, action
`map-export-ifc` accepts `tomoai.cad2bim-map-export-ifc-request/1` with
absolute pinned `native`, `checkpoint`, and `component_draft` paths and
their corresponding `*_sha256` values, fresh `out`, and optional
`time_budget_seconds`. It derives the mapping using the existing native
component binding, retains mapping.json and source-binding.json, and invokes
the same native exporter in out/export. Mapping and export outcomes remain
separate. An unsupported mapping is not a successful export or an evaluation
score, and finished cases are reused without re-exporting.

For source-only inputs needing a complete nominal reconstruction, a
`reconstruct-dxf` batch case uses schema `tomoai.dxf-to-ifc-request/1`.
Provide fresh absolute out, a nested dxf-component-draft-request/1
(with no out field; the batch owns that directory), explicit owner units,
source roles, nominal levels and vertical rules as required by that existing
draft contract, and absolute ifc_native/ifc_native_sha256 plus optional
ifc_time_budget_seconds. The existing source collection, semantic inventory,
native draft builder and deterministic IFC mapping/export run sequentially.
The result retains separate stage states and unresolved candidate count;
a standard IFC for accepted components is not a finding of complete source
recognition or an independent benchmark score.

Discover a directory of case folders in one local command:
`tomoai agent-professional-dwg prepare-cases < request.json`, with absolute
case_directory (the parent of isolated inputs) and out. Each immediate case
with input/ or instruction.md enters the existing failure-isolated batch.
A case reads only DXF file metadata/hash and UTF-8 owner instruction text,
retains original text and evidence ranges, extracts explicit unit/axis/level
hints, and leaves missing or ambiguous hints unresolved. It does not infer
structural heights, select semantic components, model or export IFC. A
prepared case receipt is a handoff to source-driven modeling, not a model.

A shared `source_pipeline` object in prepare-cases (native path and SHA,
explicit axis_match_tolerance_mm, optional source_time_budget_seconds and
prepared_sources keyed by source SHA) carries all discovered cases through
native page preparation, full semantic inventory and nominal source-sheet
registration candidates. Existing prepared page pins avoid native reparse.
Missing or conflicting scope evidence remains unresolved. A source-stage
result does not authorize edits or imply a complete model.

For a retained actual semantic inventory, use `tomoai dxf-spatial-roi`
with a JSON request containing absolute inventory and inventory_sha256,
plus a fresh absolute out. This optional navigation aid uses actual retained
engineering/axis line segment midpoints at three median-length scales;
each candidate retains member source record and curve receipt references
by index. Parent relations express shared actual membership, and title-based
neighborhoods retain original source anchor/text evidence. Neither local
proximity nor a title match establishes sheet boundaries, floor identity or
physical registration. Fine candidate lists remain local; consumers can
navigate coarser parents and inspect selected actual source regions as needed.

The case source pipeline automatically attaches a spatial_roi_fallback
status only for missing existing grid scopes or unmatched actual located
title candidates. Existing grid scopes and nominal registration remain
unchanged. The compact result carries coarse candidate IDs and source bounds;
the pinned local receipt carries the complete member/parent and title
neighborhood evidence. The cold dxf-spatial-roi command accepts
fallback_only=true for the same decision on an existing inventory. If all
existing titles are associated and grid scopes exist, it returns not_needed
without creating a new spatial index.
