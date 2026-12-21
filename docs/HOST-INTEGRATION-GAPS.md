# TOMOAI ↔ TOMO3D：原题验收尚需的真实宿主能力

本文件是跨仓交接要求，不是已实施或已授权的 TOMO3D 修改。TOMOAI 只
持有目标、意图、事务编排和证据。TOMO3D 继续唯一持有几何、文档和写入。
已验证的 Rust→实际 pinned WASM 是隔离工程，不是桌面用户会话。

## M1 / M2：实际选集、预览确认、增量显示

- 当前隔离实测通过真实数组/移动、保护对象原始档案、Undo/Redo、过期和丢回执。
  选集、工作平面、可信确认事件、请求状态台账仍为测试宿主。
- 真宿主须提供文档 incarnation、当前 revision、选集/工作平面版本、绑定对象，
  原子校验预览 lease 和真人确认。模型或 CLI 请求不得构造真实 ID/确认。
- 千体 C4 已核对 999 个未修改对象档案逐字节不变，非 GPU/视口重建量。
  原生 `IndexedKernelSessionV2` 有脏体支持；核对的 WASM full read 仍遍历显示实体。
  应复用局部读回和版本化变更回执，分别测交互快路径、完整独立审计、真实帧。
  失配、过期、缺漏精确状态必须回退全量核验；绝不降低原始 CAD 判据。
  参见 [研究假设](../论文/003-逐体变更与全量独立审计.md)。

## M3：真实移动已有窗洞，禁止另造墙冒名

实际读取 TOMO3D main `a62f062b86c08f6d07aa6ab57811076c1a6cf79c`：
[command.rs](https://github.com/mikidaren/OpenRhino-RS/blob/a62f062b86c08f6d07aa6ab57811076c1a6cf79c/crates/tomo-nurbs/src/brep/v2/command.rs)、
[session_prepare.rs](https://github.com/mikidaren/OpenRhino-RS/blob/a62f062b86c08f6d07aa6ab57811076c1a6cf79c/crates/tomo-nurbs/src/brep/v2/session_prepare.rs)、
[planar_wall_opening.rs](https://github.com/mikidaren/OpenRhino-RS/blob/a62f062b86c08f6d07aa6ab57811076c1a6cf79c/crates/tomo-nurbs/src/brep/v2/fillet/planar_wall_opening.rs)。
存在新开洞、整个物体移动、个别支撑面/边编辑；未找到已暴露的既有洞口
原子移动且保留语义身份的命令。不能把一次新 CutPlanarWallOpening、整墙 Move、
逐面位移或重造墙冒充 W1。

需要显式 `move_opening` capability，真实宿主绑定 wall BodyId、唯一原洞
owner/ref、两侧 rim/face、四个 jamb faces、source revision/selection/plane
及精确原档案。利用内核已有同时支撑面求解和贯穿材料证书，保证旧窗洞
移至新位置、原 rim/支撑/归属及拓扑身份延续，外墙、厚度、窗台、其他构件、
原参数属性不变；不得以近邻或模型提供 ID 猜测归属。若未能证明则拒绝。
600mm 与原二进制浮点坐标存在精确相加表示边界，需内核自身明确证书；
0.01mm 独立验收容差不是静默更改几何精度的许可。

原始试点的独立解析判据（不是实际测量）：
- W1：W0 8×0.2×3.6m，原洞 X[1.2,2.7] Z[0.9,2.4]、Y 全贯穿；新洞
  X[1.8,3.3]，宽高/窗台保持；净截面26.55m²、净体积5.31m³、外面积58.94m²。
  原洞实心探针 (1.5,0.1,1.5) 变材料，新洞探针 (3,0.1,1.5) 变空，重叠区仍空；
  厚度中至少三处截面无残留盲洞或多洞。源墙 ID/外表面不变、未选墙原档案不变，
  单闭合正确拓扑、一次 history、冷撤销/重做。
- W2：条件性原洞右边界+6m→8.7m，超原墙端0.7m；触端亦不能保留四边闭洞。
  原样几何和 history，无任何写入、缩窗或延墙。

当前 Rust 只提供 W1/W2 类型化意图以及来源明确的整数毫米声明证据范围检查，
无实际洞口绑定，无 B-Rep 执行接口。CLI/MCP 结果明确 `executable=false`、
`actualGeometryVerified=false`。不称 W1/W2 真实宿主验收已完成。

## M4：真实保存与有权原请求恢复

真实 pinned 内核 checkpoint 保存已提交快照、历史游标、原生拓扑ID/owner关系；
fresh-process stage_open 能冷重开几何、Undo/Redo。已核对的
[`session_history_checkpoint.rs`](https://github.com/mikidaren/OpenRhino-RS/blob/91cacf1/crates/tomo-nurbs/src/brep/v2/session_history_checkpoint.rs)
和 WASM journal wrapper 不提供持久 AI request 状态台账。
revision/cursor、几何相同或 request not_found 均不能证明请求未执行；
进程退出后原测试 fixture ledger 不存在。

TOMOAI 本地 metadata journal 只提供预先记录、启动冻结、原请求查询、严格
匹配已认证终局状态的构件；不储几何、令牌或第二套 CAD history。当前无可信
生产 durable host resolver。宿主未来须在一个持久原子事务内对项目稳定身份、
原 incarnation/revision/请求指纹做 CAS，并连同原生 checkpoint 世代及
终局 receipt/transaction 标记发布；确切状态 unavailable 时永远冻结，禁止重发。
日志信任 app-owned 目录，不防外部完整尾部回滚，不宣称跨平台掉电 exactly-once。
代码不把解除冻结接口暴露给模型/CLI/MCP。

人工覆盖与参数关系须由真实宿主保存 source-to-derived IDs、被保护对象、人工改动
关系和版本。冷重开旧草稿全部失效；重新计算需要重新绑定、独立验收和真人确认。
未观察实际存储的参数关系或覆盖语义，不能称已经支持；只证明真实 geometry history。

## 实际 35 点 OSM 概念棱柱 STEP 阻塞

真实 Rust→native 已生成 70V/105E/37F 闭体、原35边及 rails 全部保留，
AP214/AP242 两次实际导出明确拒绝凸支持面证书。独立原生档案精确有理
拓扑检查发现27侧面、408个严格凸性反例；另原归一化侧面法向有70处
微小非零 dyadic incidence 残差。不可简单放宽凸性或误差。
建议宿主保留已验证凸证书，另增狭义非凸 translated line prism 证书：
实际两平行 cap/所有 side rails 一一对应、共同精确位移、完整源环与
线 master 所属 coedge/owner/pcurve 关系、非自交和方向、原 chart 可证误差；
写读端判据一致、完整冷回读所有 topology bits；用已有
[真实原生 checkpoint 与失败收据](../benchmarks/results/marseille-osm-prism/README.md)
作为外部 35 点实体验收输入。未认证则仍拒绝，禁止简化、填洞或外接矩形代替。
