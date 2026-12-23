# TOMO3D 面板与 Rust 只读规划

## 当前组合构建

在两个隔离目录检出待验版本。记录两端 `git rev-parse HEAD`、工作区差异、Rust 工具链和产物 SHA-256。下列命令从 TOMOAI 根目录运行，要求已有 Node、Rust 及 `wasm32-unknown-unknown` 标准库。宿主需要本次适配和既有前端依赖。路径参数指向对应的宿主检出目录。

```sh
cargo build --locked --bin tomoai
cargo build --locked --example desktop_plan --release --target wasm32-unknown-unknown
node tools/pair-desktop.mjs ../OpenRhino-RS
```

配对命令先对照本机 CLI 与无外部导入的 WASM，再将产物放入消费端已忽略的 `apps/desktop/src/ai/generated/desktop_plan.wasm`。所有输入都走同一个 `desktop_plan::review`。固定缓冲区为 16 KiB，输入文本上限 4096 字节。返回长度为零表示拒绝无效包。模型、网络、工程和几何写入均未授权。更换任一版本后重新构建、配对并重启 Vite。不要将私有模块提交到宿主或随公开构建发布。

在宿主 `apps/desktop` 运行 `node node_modules/vite/bin/vite.js --host 127.0.0.1`。输入 `TomoAI`，进入“生成 & 预览”，输入[原始试点](../benchmarks/pilot/TOMO-AI-pilot.json)的 prompt，点击“TOMOAI 只读规划”。未配对的版本不显示这个按钮。原“生成 Plan”保留既有路径，两者不能混用验收结果。

- C1 和 C2 分别显示 X 方向 8000 和 6000 mm，含原件 8 个。C3 是 −7500 mm，含原件 5 个。C4 位移为世界坐标 [600, 0, 0] mm。
- N1 追问方向、间距、数量和计数口径，N2 拒绝超限。单盒 `box 3x4x5m` 只显示尺寸。追加 `then move it` 不得拆开执行。
- 以上均保持 Run 禁用。修改提示、关闭面板或切换工程时丢弃过期回包。未配对、无效包或加载错误不能触发执行、联网推理或回退到旧规划器。
- 这一步仅验证浏览器中的真实面板与规划器。后续宿主流程见[当前状态](STATUS.md)。不把旧版 Tauri 接线设想作为并行实现任务。

## 历史方案 · Tauri 原生接线与来源审阅

**交接方案，不是已接通桌面的声明。** 核查的是 TOMO3D GitHub 主线
[`a401dfc4a6a1be046890f65eac3f4201bf0d9177`](https://github.com/mikidaren/OpenRhino-RS/commit/a401dfc4a6a1be046890f65eac3f4201bf0d9177)
与 TOMOAI 主线 [`19fffd80cfae4796410ac63eb00b6f2afa77b19c`](https://github.com/mikidaren/TOMOAI/commit/19fffd80cfae4796410ac63eb00b6f2afa77b19c)。
这不是用本机旧 checkout 猜测远端，也没有修改 TOMO3D。这份文档只补充
[既有 P0/P1/P2 交接](TOMO3D-INTEGRATION-HANDOFF.md) 的 P0 接线，不提前做 P1。

## 已核对的真实接点

- TOMO3D [根 Cargo.toml](https://github.com/mikidaren/OpenRhino-RS/blob/a401dfc4a6a1be046890f65eac3f4201bf0d9177/Cargo.toml)
  是 resolver 2、工作区 0.3.0 / edition 2021，成员包含 `apps/desktop/src-tauri`，本轮不增工作区成员。
  [桌面清单](https://github.com/mikidaren/OpenRhino-RS/blob/a401dfc4a6a1be046890f65eac3f4201bf0d9177/apps/desktop/src-tauri/Cargo.toml)
  的包名是 `tomo-desktop`、Tauri 2、已有 `serde_json.workspace`，已有 `planar-step-proof` 特性，没有 TOMOAI 依赖。
- [Tauri `src/lib.rs`](https://github.com/mikidaren/OpenRhino-RS/blob/a401dfc4a6a1be046890f65eac3f4201bf0d9177/apps/desktop/src-tauri/src/lib.rs#L551)
  中 `run()` 维护一份 v2 原生内核 registry 并显式列出 `generate_handler!`；`kernel_session_command_v2`
  从托管状态调度实际请求。P0 新只读命令单独登记，**不传递/注入该状态**。
- [面板提交路径](https://github.com/mikidaren/OpenRhino-RS/blob/a401dfc4a6a1be046890f65eac3f4201bf0d9177/apps/desktop/src/components/TomoAIPanel.tsx#L1144)
  已有显式预览、图纸、移动、Box、旧规划与云端分支，并会设置命令脚本。启用 P0 后，应在自然语言提交的这些副作用**之前**分流，而不是在旧分支之后补一次调用。对该入口只显示新 Rust 结果；失败或未识别都不隐式回落旧 TS、云端、脚本或几何预览。
- TOMOAI 入口是 `tomoai_core::ask::ask(&str)`；包为 `tomoai-core = 0.1.0`、edition 2021、`publish=false`，
  无生产必选 Cargo feature。**不要启用 `kernel-fixture`**，其隔离测试桥不是桌面产品宿主。已查本机验证工具为 Rust/Cargo 1.100.1；不是最低支持版本声明。远端现有 pin 可接基础 `ask`；M14 组合卡在有经核准的公开/私有可达提交后才能另行 pin。

## 最小由宿主 owner 实现的改动

1. **消费方控制版本。** 仅在已获准的隔离接线分支添加依赖和 `tomoai-readonly` feature。下面两种依赖来源二选一，不同时使用；路径依赖用于拥有匹配 SHA 的同目录开发检查：

```toml
# apps/desktop/src-tauri/Cargo.toml；同级 checkout 必须另核对 git rev-parse。
[dependencies]
tomoai-core = { path = "../../../../TOMOAI", version = "=0.1.0", optional = true, default-features = false }

# CI/发布可改用具备授权访问的真实 Git pin（基础 ask 版本示例）：
# tomoai-core = { git = "https://github.com/mikidaren/TOMOAI", rev = "19fffd80cfae4796410ac63eb00b6f2afa77b19c", version = "=0.1.0", optional = true, default-features = false }

[features]
# 保留现有 planar-step-proof 等定义。
tomoai-readonly = ["dep:tomoai-core"]
```

   路径依赖说明的是目录布局，Cargo 不会检查该目录的 Git SHA。Git 方案记录确切 `rev` 和消费方锁文件；即便是可选依赖，Cargo 解析锁也可能需要读取私有 Git 仓库。没有已经获准、可复现的 CI 拉取/分发方案前，不把私有引用放进公共主线，也不填入凭据。Cargo 锁、版本升级和发布交由消费仓 owner 审核。

2. **一个独立只读 Tauri 命令。** 在已有 `generate_handler![...]` 中加 `tomoai_readonly_ask`。以下是供 owner 应用的示例，不是已编译的 Tauri 代码。保留同名的禁用响应简化注册，不依赖宏对条目 `cfg` 的处理。

```rust
#[tauri::command]
fn tomoai_readonly_ask(input: String) -> Result<serde_json::Value, &'static str> {
    #[cfg(feature = "tomoai-readonly")]
    {
        let answer = tomoai_core::ask::ask(&input);
        serde_json::to_value(answer).map_err(|_| "tomoaiReadonlyUnavailable")
    }
    #[cfg(not(feature = "tomoai-readonly"))]
    {
        let _ = input;
        Err("tomoaiReadonlyDisabled")
    }
}
```

   `ask` 自行校验原文上限，返回规划/澄清/拒绝，零网络及宿主写入；该命令只接收文本，无选择、模型权限、文件路径和任意 JSON 调度。Tauri 现有本机进程是唯一执行 owner；不启动外部 AI 进程、node sidecar、CLI 子进程、MCP server、网络端口或新 kernel registry。也不修改 `KernelDocumentRegistryV2` / worker 版本、几何命令、协议、视口或项目存储。应用入口如需要区分 Web 与桌面，仅用现有桌面桥检测和显式禁用态，不能在 Web 环境重新启用旧 TS planner 作为此入口的后备。

3. **现有面板只读显示，不复用执行按钮。** 薄 UI 通过已有 Tauri 客户端调用 `invoke("tomoai_readonly_ask", { input })`。启动请求之前清除面板的旧脚本显示并禁用 Run/确认入口；已有原生租约仍归原 owner，P0 不读取、不取消也不修改它。继续用现有 request gate 丢弃迟到结果，切项目或关闭面板不接收旧回复。读取 `outcome.kind`：局部提案标示仅提案、窗洞明确不支持；澄清显示问题；目标显示证据缺口和下一步；拒绝与未识别直显。未知响应类型、invoke 失败或 feature disabled 都是不可执行状态，不把 `intent` 交给脚本框或 `kernel_session_command_v2`。

4. **M14 源卡只用同进程受信引用。** 在 M14 新 pin 后，owner 可用 A1
   `host_readonly_review`，不开放任意来源字节、receipt 和快照给前端。宿主读取真实已经持有并获准的当前快照、原始字节/回执及绑定的明示选择；在来源显示时保存进程内 `ReviewStamp`，而不是让前端重建或回传该 stamp。命令交给 Rust 的是这个显示凭记和当前宿主快照。以下是源适配层最小调用形状（已对照 M14 A1 实际源码，发布时仍须固定提交）：

```rust
use tomoai_core::host_readonly_review::{
    capture_review_stamp, review_for_host, ReviewSource,
};

// 由现有工程 owner 在显示来源卡时调用；不读取虚构前端快照。
let stamp = capture_review_stamp(displayed_snapshot, selected_source)?;
// selected_source: &ReviewSource<'_>；当前快照与来源都来自同一宿主。
let result = review_for_host(text, current_snapshot, Some(&stamp), Some(selected_source));
// 只展示其中未改的 AskResponse 和可用的 CAD/OSM 卡。
// 没有可信绑定就不附卡，版本/选择变化显示需重新选择，不触发任何写入。
```

   `ReviewSource` 复用 A1 CAD / OSM 类型，真实来源字节留在本地，不把 UI 的权限布尔值或一个自报 JSON 当证明。纯 Ask 可先独立交付，不必等待来源卡；没有现成权限/选择桥就停在纯 Ask，不新增读取项目、CAD 文件或地理服务的命令。

## 消费仓验收与仍未完成事项

- 从准确的双 repo SHA、Rust 工具链及消费方锁文件开始。实际跑 feature-off 和 feature-on 构建（例如 `cargo check --locked -p tomo-desktop` 与加 `--features tomoai-readonly`），核对 `cargo tree -e features -p tomo-desktop --features tomoai-readonly` 未引入 `kernel-fixture`。现有桌面系统依赖、锁变化及目标平台须由产品 owner 验证；这些命令**本轮未运行**。
- 启动实际 Tauri WebView，从新会话直接输入原 C1/C4/W1、模糊 CAD、一个正常许愿、复合拒绝、禁用/出错、切换项目的迟到结果。断言每次只发对应只读 invoke，无旧脚本、无自动云端、无预览/写入命令；通过现有宿主读取验证文档修订、Undo/Redo 和打开项目不变。若接来源卡，同一真实绑定通过、错文档或过期版本不附卡。
- [该 pin 的 `tauri.conf.json`](https://github.com/mikidaren/OpenRhino-RS/blob/a401dfc4a6a1be046890f65eac3f4201bf0d9177/apps/desktop/src-tauri/tauri.conf.json#L31) 仍是 `bundle.active=false`。
  文档、库测试、实际独立进程载体、`cargo check`、真实桌面 UI、Windows 安装是不同层级。未接线前不宣传桌面已工作，P0 已接时也不宣传 P1 原生多对象预览、真实确认/写入或持久恢复。

## 已实际验收的外部消费者（不是 Tauri 桌面）

[独立 Cargo 路径消费夹具](../benchmarks/results/rust-host-embedding/) 以
default-features=false 编译，实际直调 Rust，不经过 CLI 或 npm。
普通愿望、原图 CAD A0 高度与真实 Marseille OSM 快照三类与现有 CLI
对应只读结果一致；源码处于相同阶段，私库线上 Git 拉取、Windows 打包/
桌面面板尚未验收。必须由真实 App owner 在同步捕获后再次校验异步回包。
Rust stamp 是进程内的当前资料联系，不是访问授权或可从 UI 传回的 token。
