# 原生宿主：桌面预览、确认、撤销交接

目标：用户在 TOMO3D 当前工程选柱，TOMOAI 解释阵列指令，宿主显示实际原生草稿，一次确认保存原档，一次撤销恢复。先跑通这一真实动作，再接开窗与多层参数，不另造内核。

核查基线：TOMOAI `d452458332a4de026cc39cc0f63ac51912d10394`；TOMO3D `2952397e809617bde0c21b1d140f14cbb9e72db0`。下列路径归 TOMO3D 宿主维护，本文仅约定本仓需要的宿主行为。

## 直接接线

| 当前接口 | DOT1 接入点 |
| --- | --- |
| `NativeExactProjectRoot::create_live`、`reopen`；`NativeExactProjectFile::adopt_live_v2` | `apps/desktop/src-tauri/src/kernel_session_v2_host.rs` 已有 `create_owned_native_exact`、`reopen_owned_native_exact`、`adopt_saved_native_exact`。保存实际返回的 `NativeExactProjectHandleV2`，与当前文档同一个 `Mutex<KernelDocumentRegistryV2>` 一起使用。 |
| `File::preview(&mut registry, &mut binding, &request, owner, base_revision, edit: KernelCommandV2) -> Result<KernelReplyV2>` | 增加宿主 wrapper；把当前选集、单位、修订和确认的 typed intent 绑定为 native request；显示 `KernelOutputV2::Preview { lease, change }` 的实际草稿。 |
| `File::commit(&mut registry, &mut binding, &request, &lease, metadata_json) -> Result<NativeProjectCommit>` | 增加确认 wrapper，提交刚才显示的同一 lease，而非重建命令；返回 `Installed` 或 `AlreadyCommitted`。 |
| `File::cancel(&mut registry, &mut binding)`、`File::resolve(project_id, &request) -> Result<NativeProjectResolution>` | 取消原草稿；回执丢失时查询原请求，不重新提交。 |
| `save_owned_native_exact` | 已有普通保存；保持同一 native handle，不以另一个 renderer 副本替代。 |

宿主实现位于 `crates/tomo-kernel-wasm/src/session_v2_native_exact_store.rs`。现桌面 wrapper 只有 create/reopen/adopt/save/dispatch，未提供 preview/commit/cancel/resolve。TOMOAI 只交 typed intent 与已知参数，由宿主持有实际身份与 lease；权限确认来自用户实际操作。

## 一次持久 Undo（待落实）

现 `KernelSessionV2::Undo` 已是真实单历史步，File 尚无 atomic Undo。已有 `commit_preview_with_checkpoint_at` 将候选历史导出、原子保存成功后发布 live session。复用此模式：

1. 在 `session_durable_preview.rs` 增 `undo_with_checkpoint_at(expected_revision, persist)`：克隆候选会话（保留 redo 历史），仅执行一次原有 Undo，持久成功后替换 live session。
2. 在 `session_v2_checkpoint.rs` 增 native-only wrapper，成功后记录 read delta。
3. File 增 `undo_current(registry, binding, request, expected_revision, metadata_json) -> Result<NativeProjectCommit>`：同一文件锁/CAS、原有 archive receipt 与 atomic write；仍由 native handle 保存。失败前后不改变原 session。Undo receipt 的 `linear_array` 为 None，原阵列历史回执仍可查询。
4. 桌面增加同一 native handle 的 Undo wrapper 与按钮。仅当前历史头仍是本次确认操作时显示「撤销这次操作」；否则明确展示当前 Undo 目标。

库层已有持久 preview/commit 冷读和普通 Undo+Save 测试；后者不能代替新原子 Undo。新增集成验收必须覆盖真实 File 保存、冷开、一次 Undo、冷开再检查。

## C1：真实界面验收

原题见 [试点定义](../benchmarks/pilot/TOMO-AI-pilot.json)，首选离线确定性规划。

1. 打开原生工程，选择原柱；输入「将选中的柱沿世界 +X 方向等距排列，中心距 8 米，含原柱共 8 根」。其它对象保持不动。
2. 显示 7 根新柱的原生草稿，位置为原柱 +X 的 8、16、24、32、40、48、56 米。此时正式 revision、文件 hash 和撤销栈不变。可把间距调为 6 米，立即替换预览，不再调用模型。
3. 点击一次确认，发布当前草稿，正式 revision +1；原档保存；实际独立读取 7 个新 ID、位置及未选对象。关闭、重新打开，草稿已经成为工程。
4. 点击一次撤销，再次真实冷开，7 根新柱均消失，原柱及用户手工对象保持原数据；历史一次变化。重做恢复同一批身份。重复确认只查询原提交。
5. 记录实际桌面截图、文件 SHA/修订、原生实体读回和操作耗时。若仅运行库测试或 CLI 隔离草案，明确标记未通过桌面 C1。

## 开窗及层内查看

- 已存在真实 `KernelCommandV2::CutPlanarWallOpeningMm { body, entry_face, exit_face, profile_mm, new_outer_rim }` 与 `MovePlanarWallOpeningMm { body, entry_face, exit_face, outer_rim, displacement_mm }`，以及以米为单位的版本。它们是单个已认证原生直墙的入口/出口局部图表操作。选中墙后，由宿主确定真实 face/rim 与世界 +X 到局部位移的对应，绑定原有墙身份，不从文字猜洞。先执行 W1（+600mm）、W2（+6000mm 拒绝）：W1 原洞尺寸/窗台/墙外边界不变，验收目标窗 X=[1800,3300]mm、Z=[900,2400]mm、净体积5.31m³；W2 右界超过墙端700mm。将真实草稿、确认、一次撤销接入同一 owner。
- 现有 `BlockEditV2::RespaceBodyStations` 可一次修改固定数量、同尺寸的精确125mm网格站点；`EditGeometry` 只替换一个 definition leaf。不能用它们承诺通用窗宽、层高、整母件多叶编辑。多叶参数改动需要单独实现一次 native transaction，并用真实闭体、接触、留空及原 ID 验证。
- 临时看楼层内部：`Viewport3D.tsx::applyClippingToModel` 已调用 `kernelDisplayRef.current?.clip(planes)`，后者将 clipping planes 同步给 native Block 显示。直接接当前工程的 ClippingPlane，按楼层 Group 的真实根对象/实例 ID 进行临时显示筛选；`nativeDocumentDisplayV2` 的 display graph 若缺 group members，补只读投影字段，不修改持久 visibility 或文件。使用「显示剖切」而非「精确工程剖面」标签；不能把显示三角形当作可计量曲线或 DXF。
- 真实37构件隔离档的完整四视图已通过原生 renderer。装配精确 section/Make2D 仍拒收；直接调用原定义体的9个局部剖面在 Z=4.5m 皆因面积/投影标量精确表示条件拒绝。因此先验证用户能实际看到内部，精确线稿接口另行改进。

现有库层复测：`session_durable_preview` 3/3 通过（保留的旧本地构建，非本基线全量重测）；File owner 新 Undo 和真实 C1 桌面仍待实现与实测。

## 毫米移动：600 mm 不是近似 0.6 m

TOMOAI 的显式整数毫米位移应保持整数到 native command 边界。单个已认证 loose body 使用：

```json
{"type":"move_mm","body":"<宿主绑定的真实body ID>","world_displacement_mm":[600,0,0]}
```

现有 `KernelCommandV2::MoveMm` 调用 `transform::move_body_mm` → `architectural_mm::moved_placement`：有界 ±2^26 mm、signed-cardinal placement、原点与局部 B-Rep/UV 可逆整数毫米认证，平移只替换 placement，不改变实体及拓扑 ID。普通 `Move` 继续保持精确 binary64 affine 语义。不能把毫米转为浮点普通 Move 后失败再悄悄重试，也不能把非毫米意图取整。

已有前端 `apps/desktop/src/app/exactMoveMillimetresV2.ts::exactMmMoveCommand` 对明确 600 mm 已选择该 wire；要求单个 loose body，不在文档 graph 中附着，也不把混合选集拆开。TOMOAI 的 native owner 绑定应复用这一语义和实际 kernel 验证。等距 dyadic 位移可保留原有 transform_batch 行为；若要确保非 dyadic 原点上的显式整数毫米意图，需在选定操作前核实 source/target 表示域，而不能仅依据位移本身 dyadic 判断可执行。

真实独立本机对照：BoxMm origin [17200,0,0]、size [500,500,3000]；普通 Move x=0.6 m 返回精确 affine 不可表示，无输出档；MoveMm [600,0,0] 成功 revision 1→2，origin X=17.8m（整数意图 17800mm）、所有局部 B-Rep 记录相同；冷输入执行 Undo 到 revision3 恢复17.2m。实际 Node WASM 与 Native checkpoint 在失败前、成功后、Undo 后逐字节相同（最终31303 bytes）。使用已有编译产物，无新内核构建。

整层/Block instance 的 `TransformBatch` 目前仍是精确 metre affine；该路由不等于 MoveMm，不能通过选择实例私自改其多个定义叶，也不能默认将层高取整。需要显式 whole-mm instance transaction 时由宿主按当前实例及单位、原始矩阵的可逆整数毫米认证设计对应命令，再验真实世界位置与一次 Undo；当前优先先跑现已支持的单体 C4。

## C1 原位阵列与独立局部阵列：两个不同结论

真实原始柱 `p6-portal-post-a-000-000-000` 在 X=17.2m，现有 `ArrayLinear` +8m、7个新ID 的真实 Native CLI 和 WASM Preview 均拒绝（exact affine coordinate not representable），未写输出、源 rev16 不变。

独立局部对照必须明示是另一份草案：A6 先对源的独立副本执行 `MoveMm [-17200,0,0]`，原柱移至 X=0、新档 rev17；原工程、原始档 untouched。这不是设置工程 datum，也不是原位 C1 通过。随后使用现有 `ArrayLinear` 实际预览7个新体、取消、再次预览/确认 rev18、一次 Undo rev19、Redo rev20；保留原16个实体，新增7体各为真实柱副本。冷重开 rev20 实际23体。独立核对 Native/WASM 三档的原始 checkpoint 字节完全一致：提交391490B SHA1847e24b…、撤销391469B SHA14365983…、重做391490B SHA30400550…。批准流程为模拟宿主、内核实测，不等于真实桌面 C1。

尚无 `ArrayLinearMm`。可提议复用 `session_array_v2.rs::prepare_array_copies` 的显式 fresh IDs、真实 copy_body 和单次 EntityEdit，逐站以整数 `checked_mul` 计算相对原柱的 step，走 `move_body_mm`；所有站通过才提交。当前整数认证上限 ±67,108,864mm。原柱从17200mm按8000mm步进，最后一根73200mm超限6091136mm；即使新增该命令，原位请求仍须整批拒绝，不能生成前6根或放宽常量。

现有构造平面 CPlane/CPlaneOrigin 是绘图输入坐标参考，非工程全局 datum：native DocumentGraphV2 记录单位、对象、定义与实例，但没有持久全局 datum 字段。Block 定义当前也仅允许 world-origin datum；`DefineWithInitialInstance` 保留原有坐标，并不任意迁移基点。更改 body placement 会真正移动物体，不能当作无几何变化的坐标视图切换。

下一步：若用户接受独立局部概念阵列，直接走已实测现有 ArrayLinear；若坚持原位 C1，宿主应报告当前能力缺口，不自动 rebase。通用整数站点编辑与持久 datum/绝对坐标支持需分别设计、验证，明确改变的是坐标表达还是实体实际位置；现有 CPlane 设置不能解决该缺口。

## Real group scope and shared definitions

For a selected floor/group, use the host's actual same-revision native graph
and occurrence query, not a name, color, or string match. Show both nominal
graph membership and independently verified exact occurrences. On the actual
37-component draft, each residential floor has six roots and thirteen nominal
components; strict world-matrix publication verifies four leaves, while two
root instances on each floor are refused. The UI may show the graph/member
scope, but cannot silently perform an edit on the verified subset.

A shared party-wall definition has six references, three per residential floor.
A user choosing the current floor would affect three references only if the
native owner can fork and rebind those instances atomically; that capability
is not currently connected. Choosing all instances of that shared definition
means six references across both floors, requires real native preview and
explicit confirmation, and is not authorized by the range choice itself.
Reuse the native group inspector for names and membership. Do not infer floor
identity or grant execution from a displayed group name.

Box/Move/Array/opening capabilities require actual compatible native context.
For a certified integer-mm Move, use MoveMm directly; do not try ordinary
floating-point Move as a hidden fallback. For the original C1 source where
the native array preview refuses, show the exact limitation and preserve the
source. An explicit local test origin is a different independent draft.
