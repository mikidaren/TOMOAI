# TOMOAI Rust → TOMO3D 接入交接

当前入口见[配对构建](RUST-EMBEDDING.md)与[交接页](STATUS.md)。宿主 `1adf1bf` 的 `apps/desktop/src/app/exactAuthoringV2.ts` 已有 `previewOutputs`、`markPreviewOutputsRendered`、`cancelPreviewOutputs` 和 `commitPreviewOutputs`。先用实际选集、当前版本和渲染回执核验这些接口。下文的单体限制和权限描述仅对应历史基线。

## 历史核查

本轮只读观察主线 [e0eba89e](https://github.com/mikidaren/OpenRhino-RS/commit/e0eba89ea8d29f6c4a340322c34df7678010295d)
(#862，v0.3、原生项目存储 #859、混合视口 #861 之后)。现有隔离真实 WASM
证据使用更早固定的 kernel pin，不是该主线的桌面安装或联网模型验收。
本文件不修改 TOMO3D 源，也不联络其他 DOT。

## 复用真实产品能力

- [TomoAIPanel](https://github.com/mikidaren/OpenRhino-RS/blob/e0eba89ea8d29f6c4a340322c34df7678010295d/apps/desktop/src/components/TomoAIPanel.tsx)
  与 [tomoAiEngine](https://github.com/mikidaren/OpenRhino-RS/blob/e0eba89ea8d29f6c4a340322c34df7678010295d/apps/desktop/src/ai/tomoAiEngine.ts)
  已有助手/旧 TS planner，实际 App generic exact-lock AI command 有严格拒绝，
  已有特定 Box callback 并不是通用 Array/Move 原生预览。受支持的新语义只接
  TOMOAI Rust，不在拒绝后回退旧 planner/raw command。
- [exactAppSessionV2](https://github.com/mikidaren/OpenRhino-RS/blob/e0eba89ea8d29f6c4a340322c34df7678010295d/apps/desktop/src/app/exactAppSessionV2.ts)、
  [exactBatchTargetsV2](https://github.com/mikidaren/OpenRhino-RS/blob/e0eba89ea8d29f6c4a340322c34df7678010295d/apps/desktop/src/app/exactBatchTargetsV2.ts)
  及 documentStore 已持有实际 owner/hold/选集/锁及 ID 分配；不得复制 registry、
  store、权限或历史。第一版仅一个 editable loose exact root，不推定 occurrence/
  subobject/mesh/graph-unknown 对象。真实选集来源是宿主。
- [exactAuthoringV2](https://github.com/mikidaren/OpenRhino-RS/blob/e0eba89ea8d29f6c4a340322c34df7678010295d/apps/desktop/src/app/exactAuthoringV2.ts#L351)
  有原生 preview lease、read/渲染确认、commit/cancel及隔离不确定回执。实际
  previewTarget 当前仅一个 body 加有限曲线来源，必须扩展关联 lease 的完整
  输出集合和逐体 read/render acknowledgement 才可支持多对象 AI Array。
  [exactArrayToolV2](https://github.com/mikidaren/OpenRhino-RS/blob/e0eba89ea8d29f6c4a340322c34df7678010295d/apps/desktop/src/app/exactArrayToolV2.ts)
  常规手势预览是 display-derived，不能充原生草稿证书。
- [src-tauri kernel_session_v2_host](https://github.com/mikidaren/OpenRhino-RS/blob/e0eba89ea8d29f6c4a340322c34df7678010295d/apps/desktop/src-tauri/src/kernel_session_v2_host.rs)
  唯一共享 native registry Mutex，poison拒绝；现有 worker协议/Tauri客户端
  验证 document/revision。不能为AI另建一份几何状态或绕过当前 owner/hold。
  [project_storage](https://github.com/mikidaren/OpenRhino-RS/blob/e0eba89ea8d29f6c4a340322c34df7678010295d/apps/desktop/src-tauri/src/project_storage.rs)、
  [project_recovery](https://github.com/mikidaren/OpenRhino-RS/blob/e0eba89ea8d29f6c4a340322c34df7678010295d/apps/desktop/src-tauri/src/project_recovery.rs)
  实际项目存储、恢复世代与检查和已存在；不是 AI durable request ledger。
  [session_history_checkpoint](https://github.com/mikidaren/OpenRhino-RS/blob/e0eba89ea8d29f6c4a340322c34df7678010295d/crates/tomo-nurbs/src/brep/v2/session_history_checkpoint.rs)
  原生几何与历史 /1–/4，冷开新 incarnation，不持久旧lease。不能从相同
  revision/几何/ID/不存在状态推断原 AI request 已/未执行。
- [tomo-cli exact-cad](https://github.com/mikidaren/OpenRhino-RS/blob/e0eba89ea8d29f6c4a340322c34df7678010295d/crates/tomo-cli/src/mcp/cad_batch.rs)
  是 fresh bounded session；CLI kernel apply 是隔离档案 generation，非真实桌面
  用户选集/history。两者已有实际隔离验收，但不能冒充实时项目。

## 分阶段落地

**P0 真实 UI 只读规划。** TOMO3D pin TOMOAI `tomoai-core` Rust package 版本/
source commit/lockfile，Tauri窄只读 planner command 调用 Rust ask/goal/workflow/
report/optimization，不需要用户操作CLI或JSON。现有 panel 作为 UI；拒绝/澄清保留，
不静默调用旧TS/外部模型，web/WASM产品打包另行验收。无实际工程修改。

**P1 真实隔离产品编辑。** 在现有 App owner/authoring hold 内绑定 project/session/
document/revision/selectionVersion/planeVersion、editable exact loose root。宿主
分配ID，Rust只语义规范mm→m一次。单一 HostLifecycle<EditIntent> 跨 Array/Move
编排（现在同步主状态机，若 UI async 使用序列化 native actor/适配事件，避免TS再写
第二份生命周期）。实际 native lease、全输出 read、真实 painter ack、真人唯一确认、
原子复检绑定后提交同lease和准确关联收据；提交后独立读取原/保护/新/改对象，
分别报告 verified/committed-unverified/unknown；projection发布使用同一原生响应/
Store revision。丢回执不重放；同 owner 未知时冻结 Array/Move及冲突普通操作。P1
只允许隔离真实宿主试点，不宣称任意已有项目安全持久提交。

**P2 持久恢复。** 复用原生项目 store，持久事务同时原子保存 request UUID、
canonical content/source/revision/project/incarnation、终局收据和唯一 native
checkpoint 世代。Rust metadata journal 不是第二CAD存储；旧预览冷开失效，失联后只
问原request；missing/foreign/unknown冻结，只有有效宿主权威状态可解除，不凭几何、
revision、名称、token或不存在猜测。真实断电边界与用户 Undo/Redo 仍须实测。此前
不能对正常项目宣传 exactly-once 或跨重启真实 request status。

## 产品验收必须实际执行

1. 真实当前编译的 TOMOAI/TOMO3D head/bin/packaged worker，Windows干净安装若宣传。
   UI逐题输入，无人工CLI/JSON，无旧planner fallback。真实来源/权限边界清楚。
2. 原 C1（一根选中柱，世界+X、8m中心距、共8根）1/1000实际产品场景，原生lease
   全7输出、实际 renderer ack，预览/取消期间已提交源档案/history不变；真人确认
   一次，source+999 protected原字节，独立 exact BRep读回，单次原生Undo/Redo。
3. C4 Move +600mm 世界X，零新增/删除、唯一源更新、其他原档不变，真实锁/混合
   selection/坐标失效拒绝。
4. 修改参数/选集/plane/revision/document，取消、重复确认、错来源/回执/保护、
   渲染未确认、丢回执；跨操作和普通写入冻结，原请求恢复或持续unknown；不重发。
5. 真实进程重启/崩溃/错原请求状态以及 persist 同事务；原生几何历史 cold-open
   与持久 AI request ledger 分开，旧 lease作废。真实人工覆盖未证时不承诺自动恢复。
6. 实际屏幕性能仅在真实UI记录CPU/GPU buffer计数/帧与延迟；隔离native geometry
   清晰单列，不能以一次内核调用冒充全场渲染增量。

## 文件所有权

接线只应由受授权的 TOMO3D 产品 owner 在其仓库的既有 panel、exact session/
selection/authoring/client和 Tauri native host/store、Rust package manifest/lock
完成；本仓不越界。需要新内核接口的窗洞、非凸 STEP、持久status另走受授权内核
scope。TOMOAI 不自建任何BRep、渲染器、第二份存储/命令表或动态脚本入口。
已生成的 nominal box 和 OSM 概念棱柱之真实隔离证据与上述实际产品门禁不同；
OSM非凸原生闭体可读但 STEP真实拒绝，不替代或假称完全重建。
