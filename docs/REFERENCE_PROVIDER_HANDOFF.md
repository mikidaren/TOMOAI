# 参考建筑：外部证据、视觉与可信宿主接线

## 已实现与尚未实现

用户提供一句自然语言愿望与正常附件；宿主组织证据请求，用户不需要填写构件 JSON。已识别 reference_reconstruction 不走 unrecognized 文本模型 fallback。

- `prepare-reference-perception` 输入 `tomoai.reference-perception-packet/1`（256 KiB）；冻结 source receipt、声明的毫米值、图片 SHA/RGB SHA 和图面配对、直接/周期观察模式。输出 packet SHA、严格回复 schema、披露前的候选 payload。不含图像字节，包含来源和 prompt 文本，不是可直接外发的凭据。
- `review-reference-perception` 输入 packet 原始 JSON、回复 JSON、当地 RGB，最多 8 MiB，回复 32 KiB。模型只可选择允许的图面和猜测顺序四角；禁止改变物理尺寸和注入命令。Rust 实际判断透视、像素与候选布局，结果仍是估计。全包原子审核，任何错误不为未审面造几何；拒收与缺证不是空成功。输出 facade_evidence 含私有 RGB，限本机内存/文件，不能自动进入日志、下一次模型或共享报告。
- 原始编码图 SHA 当前仅与声明 receipt 绑定，实际核验的是当地解码 RGB SHA。二者的变换关系没有在 Rust 中验证。毫米值为宿主声明，不证明来源文字的真实数值、单位或建筑身份；不能晋升为实测。provider-style reply 不是实际模型调用，离线函数实际 model/network calls 均 0。
- `plan-reference` 消费可信宿主组织的 frame、facades、可选 roof_grid/对齐证据；没有证据时是 needs_evidence_adapter，而非空建筑。 `run-reference-isolated` 是明确当地操作者调用，固定 pin 的原生 CLI kernel apply、新独占隔离目录、逐阶段实际冷读 revision/IDs/归档、最后保护凹位空域。不是桌面工程写入、一次原子事务或自动提交。

## 真实宿主的阶段和凭据

1. **公共搜索**：目标允许的公共研究范围；限定查询来源和预算，明确检索词，不附私人图、CAD 或项目位置。每个原件记录真实检索、URL、版本、页图号、时间、SHA（许可允许时），否则 citation-only。模型给出处只是检索线索，不能充当文献事实。多源冲突不平均、不静默补值。
2. **来源与像素绑定**：宿主本地校验原始 PNG/JPEG 字节、大小、SHA；固定解码器版本、旋转、色彩与 row-major RGB；裁剪、缩放、转换须绑定父图、实际送出的字节 SHA、像素坐标逆变换。模型观察使用实际看到的坐标系。毫米 ledger 逐项记录建筑/面、原值、单位、locator、状态、误差；假设和未知不能晋升。
3. **Provider**：最小披露授权绑定实际目的地、模型、输出 schema、packet/payload/图像 SHA、预算和期限；本机模型优先，未核实 egress 隔离不得仅凭 localhost 认定“私有”。任何私图默认不外发。公开数据的开放访问不等于第三方披露许可。凭据留在可信宿主的已配置 transport，不进包、命令行、日志或模型。真实模型回执由实际 transport 观察并记录 request ID、模型版本、响应哈希、调用开始/结束、实际用量；未知用量为未知。对模型回显 SHA 的验证不等于认证真实调用。网络拒绝、超时、未知结果不得自动重试。
4. **局部反馈**：保持上一案、已通过构件及保护 IDs；使用结构化失败原因、面 ID 与新 evidence version 定向请求一次有界修订，重新批准新图/模型/数据，不能把自由文本转成工具指令。缺证允许部分候选或询问，不能为了通过降低独立验证阈值。
5. **几何预览与写入**：独立的几何确认绑定当前项目、session、revision、lease 与输出。搜索/视觉同意不是项目写入许可。复用 TOMO3D 已有原生预览、renderer 回读、取消和提交宿主接口（[exactAuthoringV2](https://github.com/mikidaren/OpenRhino-RS/blob/fec8c1cabdf8d945d4b25710c0819ccd6521eca7/apps/desktop/src/app/exactAuthoringV2.ts)）；现有文本 planner 不是视觉/结构化回应通道，不作静默回退。目前只有隔离原生 CLI witness，真实桌面多阶段事务尚未验证。

## 正式盲测（未运行真实 provider）

冻结两端 commit、二进制 SHA、实际 backend/model 与预算；两栋未见建筑、两份未见图纸，只提供原提示和合法附件。独立 oracle 保留图面角点/尺寸/窗洞和 STEP/IFC 真值，不向模型提供。合成/人工回复测试与实际 provider 请求分列。比较同包络不同立面、遮挡、不周期窗、错图同大小、来源冲突、批准拒绝、无 provider/超时，验证错误不写工程、不外泄。真正测可编辑 native 档、保护净空、局部改动、STEP/独立读回、冷重开与 Undo/Redo，记录真实调用/费用/耗时、人工接管率和完整/局部/正确拒绝，不以构件数量或好看渲染替代验收。

未访问用户密钥、上传私图或调用真实视觉/自动检索；实际 app 一句提示成功仍为独立门禁。
