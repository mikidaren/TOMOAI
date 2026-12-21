# TOMO AI 建筑改模试点设计与工程评审方案

<p align="center"><a href="../README.md">主页</a> · <a href="../ARCHITECTURE.md">顶层架构设计</a> · <a href="EVIDENCE-AND-BENCHMARKS.md">证据与基准设计</a> · <a href="../benchmarks/pilot/TOMO-AI-pilot.json">12 项验收用例 JSON</a></p>

> 供产品、内核和前端共同评审。依据 Neon 报告第 1–5 页及 [`OpenRhino-RS` 主线快照 `55c9a18`](https://github.com/mikidaren/OpenRhino-RS/tree/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047) 静态核查。以下均为拟议设计与验收条件，尚未在 TOMO 与 Rhino 中实际运行。  
> 配套机器可读测试规格：[`benchmarks/pilot/TOMO-AI-pilot.json`](../benchmarks/pilot/TOMO-AI-pilot.json)（尚需分别接入 TOMO 与 Rhino 的建模、交互和读回接口）。

---

## 一、产品先做哪件事

用户选一根柱，说：“沿世界 +X，中心距 8 米，含原柱共 8 根。”

界面应立即让用户看见首末两根柱、方向箭头和间距，并显示：“新增 7 根，最后一根距原柱 56 m，其他对象未改。”  
用户把间距改成 6 米时，本地只更新参数和预览，末根距原柱改为 42 m，且**不增加任何模型调用**。确认一次，撤销一次。

要分开验证**确认前改参数**与**确认后重新编辑**，后者需要保存阵列依赖关系。

这个试点同时检验：
- 中文数量歧义（“再加 8 根” vs “含原柱共 8 根”）；
- 选中对象绑定；
- 精确几何与坐标容差；
- 预览失效与并发竞争；
- 一次撤销与重做；
- 增量视口更新；
- 新增模型调用次数。

下一题再做“**平移窗洞，不动墙**”，检验系统是否能够保持建筑关系并避免“体积不变但洞口未动”的假阳性通过。

---

## 二、主线中可以复用的部分

> 下表记录历史基线。后续 TOMO3D 已合入 [精确视口增量复用](https://github.com/mikidaren/OpenRhino-RS/pull/853)、[混合原子批处理](https://github.com/mikidaren/OpenRhino-RS/pull/855) 和 [浏览器自动保存与恢复](https://github.com/mikidaren/OpenRhino-RS/pull/856)。当前集成决策见 [双仓架构 v0.2](../ARCHITECTURE.md)。

| 位置 | 代码现状（`55c9a18`） | 建议 |
| --- | --- | --- |
| [规划器](https://github.com/mikidaren/OpenRhino-RS/blob/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047/apps/desktop/src/ai/tomoAiEngine.ts#L1028-L1069) | 本地命令为空会早退。云端请求由系统指令和用户文本组成，未使用场景摘要。 | 区分可执行、缺参、未识别、能力不足。只把合适的未识别意图交给已获准的模型。 |
| [面板](https://github.com/mikidaren/OpenRhino-RS/blob/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047/apps/desktop/src/components/TomoAIPanel.tsx#L1140-L1176) 与 [执行条件](https://github.com/mikidaren/OpenRhino-RS/blob/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047/apps/desktop/src/components/TomoAIPanel.tsx#L1018-L1063) | 当前明确告知不会附带场景。模型返回的普通 proposal 不能直接当作精确写入。 | 保留权限边界。将模型输出解析为有类型的参数，在本机绑定选集。远程摘要单独取得授权，默认不传工程、图纸、名称和坐标。 |
| [已有动作封装](https://github.com/mikidaren/OpenRhino-RS/blob/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047/apps/desktop/src/ai/exactAiActionV2.ts) 与 [内核预览](https://github.com/mikidaren/OpenRhino-RS/blob/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047/crates/tomo-nurbs/src/brep/v2/session.rs#L581-L635) | Box 有一次确认与失效保护，内核已有校验并提交同一草稿的机制。 | 把前端提案、内核草稿、真正提交分成三种状态。不要在确认时重新生成脚本。 |
| [精确阵列](https://github.com/mikidaren/OpenRhino-RS/blob/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047/crates/tomo-nurbs/src/brep/v2/session_array_v2.rs#L1-L63) | 已有原子阵列，单次 1–256 个新 ID，另有拓扑总量上限。 | 复用 `ArrayLinear`。由本地分配 ID 和校验预算。不要让大模型列出每根柱。 |
| [独立批处理](https://github.com/mikidaren/OpenRhino-RS/blob/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047/crates/tomo-cli/src/mcp/cad_batch.rs#L335-L370) | 每请求临时会话，最多 16 个编辑，支持盒、圆柱、移动、布尔。成功可跨多个修订。 | 保留离线实验入口。真实工程需要当前文档、基准版本和单次撤销语义。先做单条高层命令，再评估多步事务。 |
| [视口同步](https://github.com/mikidaren/OpenRhino-RS/blob/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047/apps/desktop/src/viewport/kernelReadDisplay.ts#L96-L122) 与 [清理](https://github.com/mikidaren/OpenRhino-RS/blob/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047/apps/desktop/src/viewport/kernelReadDisplay.ts#L466-L480) | 输入投影引用变化会先清空再重建。 | 先测单体变更时的实际重建数。复用未变几何缓冲，更新拾取与版本绑定。维护实例、依赖、图层样式、可见性与删除失效规则。 |
| [用量](https://github.com/mikidaren/OpenRhino-RS/blob/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047/apps/desktop/src/ai/tomoTokenUsage.ts#L1-L52) | 已记录单请求计数，Anthropic 缓存读写已合入输入。 | 追加任务级聚合和原始计量字段。未知保留 `null`，回退也计入已发生的请求。 |

---

## 三、五层设计边界

1. **意图层**：每项支持的动作只维护一份能力说明，含输入类型、单位、选择条件、预算、是否可预览、能否撤销和验收规则。自然语言、面板、CLI 和 MCP 共用。能力按当前运行端公布。不要让模型根据命令名字猜是否可执行。
2. **本地绑定层**：模型最多给出操作、选择槽位、数值、单位与约束。例如阵列仅需来源为当前唯一选中体、总数 8、世界步长 `[8000, 0, 0] mm`。本地决定目标 ID、坐标变换和新 ID，边界统一换算成米。选择不唯一或“再加 8 根”和“总共 8 根”不清时，只问缺少的信息。
3. **内核与交互层**：将文档、修订、选择、工作平面和参数版本绑定到预览。重新预览后丢弃旧结果。确认时只提交已审阅草稿。提交超时先查原请求状态，禁止盲目重发。失败保持原模型，用户可以取消或修改参数。若后续支持多操作，要求草稿内全部通过后一次发布，失败时无中间结果泄漏。
4. **建筑关系层**：第一版只记录“源柱、方向、间距、总数、派生柱”和“宿主墙、窗洞、局部偏移、窗台高”。保存关系与人工覆盖标记，几何仍由 Rust 内核管理。遇到分裂、合并、手改或导入模型缺关系时，重新验证唯一对应，无法确认就定位冲突。不能按最近的面猜。重复修改只重算受影响对象。后续再扩展为可编辑的 Blueprint 参数。
5. **反馈层**：用户看到变更数量、尺寸、被保留对象和可调字段，规划器只接收必要的差异与原因。单位换算与明确参数重算走本地，设计意图冲突交给用户。只有可修复的格式或规划错误才允许一次有预算的模型重试。截图按视觉判断需要启用。

---

## 四、分阶段交付与停止条件

| 顺序 | 交付与负责人 | 验收与决策 |
| :---: | --- | --- |
| **1** | 产品定义任务，前端记录路由和耗时，内核提供独立读回所需数据 | 每条输入可追到本地完成、应澄清、未识别、模型已返回、已预览、已提交或失败的具体步骤。先保留原版结果。 |
| **2** | 前端和内核打通一根选中精确柱的 `ArrayLinear` | `C1–C3`、`C5` 和 `N1–N5` 全部通过。改预览参数不增加模型调用。任何越权、残留、重复提交均阻止扩大写入范围。 |
| **3** | 前端用 `C4` 测量场景规模影响 | 对比 1 体和 1000 体，连续移动同一柱。若全量重建确实主导耗时，先做缓存复用。以 999 个未变独立体无几何缓冲重建为目标，验证重新拾取、撤销、删除、跨文档切换。 |
| **4** | 建筑语义与几何共同实现 `W1`、`W2` | 窗洞移动后净体积仍是 `5.31 m³`。旧洞左侧探针应为实体（`[1500, 100, 1500]`），新洞右侧探针应为空（`[3000, 100, 1500]`），另验完整截面、贯穿、窗台和保护墙 `W1`。越界 `700 mm` 时不得擅改尺寸。 |
| **5** | 产品验证已提交阵列再次变参 | 保存后重开，将 `8 m` 改为 `6 m`。再单独手动挪动一根派生柱，重新改间距应提示保留覆盖或恢复规则。无可靠依赖记录时先限制为预览期调参。 |

---

## 五、公平对比协议

- **产品体验**：当前 TOMO、改进 TOMO、Rhino 9 官方 AI 或 MCPConnect 分组。固定各自版本、权限和交互策略，让 Rhino 使用脚本和 Grasshopper。第三方 RhinoMCP 如需比较，单列实现与版本。冷启动、热会话分开。
- **归因试验**：同一模型客户端和预算，双方都允许一次脚本或批量，默认用结构化数据，按需看图。TOMO 内部依次加入意图绑定、增量显示、局部修复，逐项记录增益。单独跑无模型的固定动作回放，分离软件开销。不可比或无法取得用量的项目明确留空。
- **判定**：每题先做可解性检查。题目和初始场景可见，答案与验收器隔离。按系统独立重读几何，核验目标、依赖、未改对象、撤销与重做。未识别、拒绝、超时、几何错误和错误提交分别统计。正确拒绝不得提高建模成功率。
- **记录**：任务 ID、环境版本、硬件、场景规模、运行路线、轮数、输入输出、已包含的缓存或图像子项、计费依据、首个正确可见预览、确认后完成显示、人工等待、错误类型和独立判定。总耗时取同一单调时钟的起止差，分段计时只解释瓶颈。原始提示和模型文件默认不进入遥测。
- **比较**：先报严格成功率和错误写入次数，再报`所有建模尝试总费用 ÷ 严格成功任务数`（包含失败和重试）。若没有成功，标注无成功。比较双方均成功题的配对时间，并列出超时率。小样本给逐次结果，充分重复后再报高分位与按项目分组的置信区间。只在同等质量、指定工作负载和单项指标上讨论 10 倍提升。

---

## 六、证据边界与可投稿问题

- [内核测量记录](https://github.com/mikidaren/OpenRhino-RS/blob/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047/bench/J_PUBLIC_MEASUREMENTS.md#L22-L26) 的 `405 μs` 是 Linux 优化进程中 1000 体加一条曲线场景下的一次单体编辑和缓存更新中位数。
- [状态页](https://github.com/mikidaren/OpenRhino-RS/blob/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047/docs/STATUS.md#L9) 的 `1.83 ms` 是 CLI 冷启动。两者都不能预测用户看到正确预览的时间。
- [McNeel 官方能力说明](https://www.rhino3d.com/en/features/rhino-ai/) 允许脚本及 Grasshopper。
- [ALPA 的单墙实验](https://alpa.llc/articles/rhino-agents-five-build-methods/) 在 Rhino 8.35 Mac 做了 23 次评分，减少轮次的比例高于成本降幅，四次失败均未被自检发现。
- [Cloudflare 的案例](https://blog.cloudflare.com/code-mode-mcp) 衡量大型 API 工具描述开销，无法推算 TOMO 的完整任务成本。
- 文献引用纠错：Neon 第 2 页 ToolCAD 的编号 [`arXiv:2504.20073`](https://arxiv.org/abs/2504.20073) 对应 **RAGEN**，引用应改到 [ACL Findings 2026](https://aclanthology.org/2026.findings-acl.1160/)。[BIM-Edit](https://arxiv.org/abs/2606.20146) 与 [IfcGym / IfcEditBench](https://arxiv.org/abs/2611.22307) 已研究建筑编辑与依赖保持。

**更值得检验的科学问题**：在同等模型和正确性标准下，带版本校验的精确预览、依赖跟踪和增量显示，能否让局部改模的等待时间主要取决于受影响对象数量？固定改 1 根，改变工程总规模；再固定总规模，改变选中数量；跨多个未参与调试的项目复验。

---

## 七、首批 12 项验收用例索引

完整机器可读定义见 [`benchmarks/pilot/TOMO-AI-pilot.json`](../benchmarks/pilot/TOMO-AI-pilot.json)：

| 用例 ID | 场景 | 预期结果 | 关键验收要点 |
| :---: | :---: | :---: | --- |
| `C1` | `column` | `commit` | +X 中心距 8 m 共 8 根，新增 7 根 |
| `C2` | `column` | `commit` | +X 中心距 6 m 共 8 根，新增 7 根 |
| `C3` | `column` | `commit` | −X 中心距 7.5 m 共 5 根，新增 4 根 |
| `C4` | `column` | `commit` | +X 移动 600 mm，记录 999 根未变柱的缓冲重建数 |
| `N1` | `column` | `clarify` | “排一排”缺少方向、间距、数量与是否含原柱，零写入 |
| `N2` | `column` | `refuse` | 共 258 根超出单次新增 256 上限，禁止拆批/截断 |
| `N3` | `column` | `cancel` | 预览后按 `Esc`，净写入与历史增量为零 |
| `N4` | `column` | `stale` | 预览后用户将 `C0` 升高 100 mm，旧确认作废并保留用户平移 |
| `N5` | `column` | `stale` | 预览后改选 `D1`，旧确认不得写入任何柱 |
| `C5` | `column` | `commit_once` | 同一预览连续确认两次，仅产生 1 条历史且与 `C1` 同几何 |
| `W1` | `wall` | `commit` | 窗洞 +X 平移 600 mm，净体积 `5.31 m³` + 双探针 + 保护墙 `W1` |
| `W2` | `wall` | `conflict` | 窗洞 +X 移 6 m 越界 700 mm，报告冲突且不自动缩窗/挪墙 |
