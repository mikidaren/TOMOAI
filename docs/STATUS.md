# TOMOAI 当前交接

本页只保留当前动作、证据与恢复条件；历史留在 Git 与 PR。主负责人每轮先查询本仓全部开放 PR（含 Draft），最多一个。

## 用户动作

在宿主面板输入“将选中的柱沿世界 +X 方向等距排列，中心距 8 米，含原柱共 8 根。”本阶段只读本地规划，应显示世界步进 [8000, 0, 0] mm、总数 8、新增 7。缺参追问；258 根拒绝；Run 始终禁用、零 CAD 写入。不是在线模型或工程预览。

## 当前证据

- 本仓 [#89](https://github.com/mikidaren/TOMOAI/pull/89) 已合入 [22e62aa](https://github.com/mikidaren/TOMOAI/commit/22e62aa1f902c3c1137b98e4e3a4b9d0b7a36df2)，[最新双平台 Rust CI](https://github.com/mikidaren/TOMOAI/actions/runs/51541832091) 全绿。实际 473 项默认测试通过、475 项 all-features 通过；42/58 忽略分别列计。
- DOT3 知识卡 20 份、568 张、24 项参考模型。两处预览路径修正；原始来源和未知项保留。legacy inventory 可读 20/20，旧严格审查仅 3/20 批通过；不是正式语义准入、模型导入、公开许可或执行授权。
- 阶段 1 已从上述基线恢复 Rust `desktop-plan/1` WASM；实际 native/WASM 8/8 等价、零 imports，非法包拒绝；交接检查 2/2。独立宿主 Vite 真实面板三条中文输入通过（总8、新增7、步进[8000,0,0]mm；缺参；258拒绝），Run均禁用，外部请求0；宿主定向测试37/37。实际原生工程修订在该浏览器环境不可观察，不作为完整宿主、Tauri或真实 CAD 写入验收。最终 CI 及精确版本在当前 PR。
- 真实 LLM 本轮 0。离线确定性规划明确标注；没有模型服务或实际工程写入时不声称自主建模、确认提交或 M1 全闭环。

## 下一步

按 [Rust/WASM 复测](RUST-EMBEDDING.md) 以同一源码核对零外部 imports、CLI/WASM 等价、非法输入拒绝，并在隔离宿主面板验证只读行为。最新提交 Linux/Windows 双绿方合并；然后推进真实模型 Provider/MCP、自主来源证据、多模态复检、通用建筑规划、宿主事务及独立盲测。不得预置特定建筑答案；模型、证据、规划、内核、验收各自如实报告。

[此前完整历史](https://github.com/mikidaren/TOMOAI/blob/22e62aa1f902c3c1137b98e4e3a4b9d0b7a36df2/docs/STATUS.md) · [操作手册](DOT-PLAYBOOK.md) · [职责](../AGENTS.md)
