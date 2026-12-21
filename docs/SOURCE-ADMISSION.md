# TOMOAI 来源准入与证据保全（设计 v0.1）

来源记录是可审计声明，不是认证凭证。来源、派生资料、实际宿主几何与批准提交
是四个独立证据域，禁止把来源取得或哈希匹配解释为导入成功或写入许可。

1. **原始资料**：记录发布方、题名、具体 URI、版本、读取时间、范围、使用许可
   及原始字节摘要。只有实际获得原字节才计算 SHA-256；只查阅页面数字事实则
   用 citation-only，不伪造原网页摘要。公开可读不代表可以再分发或采信。
2. **派生资料**：独立冻结父原件摘要、派生工具/版本/转换参数、输出摘要、
   逐对象来源身份、遗漏、未支持项、精度及舍入误差。父、子摘要绝不互换。
3. **模型**：实际宿主 checkpoint/闭体/拓扑证据及独立读回，绑定项目修订和原件；
   证据只验证指定范围，不以概念体量冒称完整建筑。禁止替换源、补造未知数据、
   修改图纸或绕过内核失败。
4. **授权**：真实宿主用户事件独立绑定任务、范围、版本、选集、草稿、动作、
   确认。来源文件、许可证和模型字段均不授予项目写入/保存/外发权限。

## 可复用 Rust 记录契约

候选版本 `tomoai.source-receipt/1`，严格 named fields、未知/重复字段拒绝、
有限字符串/数量/byte 预算。区分 `CitationOnly` 与 `Bytes`（UTC 时间、media
type、实际原件长度、SHA-256、原字节仍可复查或只留收据）。来源 URL 是可读引用，
不可执行，也不自行 fetch；host-local reference 仅为有权宿主中的局部标识。
许可声明（Unknown / CitationFactsOnly / DeclaredLicense）不等于许可已验证。
Claim 状态 Reported / ObservedBytes / Derived / Assumed / Unknown / Conflicting。
已有目标与尺寸意图只引用 claim ID；来源冲突不能随意覆盖。仅当调用方实际提供
字节且重算等长、等 SHA 才标 byte-identity-matches；这仍不是签名或事实验证。
派生记录独立关联父摘要、输出摘要、工具参数/范围和误差/排除项记录。不在默认遥测
保存私人文件路径、凭据、未授权原图或用户提示。

## 三个真实实例

- [Fondation Le Corbusier](https://www.fondationlecorbusier.fr/en/work-architecture/achievements-unite-dhabitation-marseille-france-1945-1952/) 名义尺寸
  135×24×56m；检索阅读文本没有保存原始 HTTP 页面字节，不能写原网页 SHA。
  本地实际声明 JSON 摘要 582ecf62a445aba94af337f9a5af28567e5f3e6d04694f39873aae2c04510def，
  不是网页摘要。实际一概念长方体证据见 [M5](../benchmarks/results/marseille-nominal-envelope/README.md)。
- [OSM license](https://www.openstreetmap.org/copyright)：实际原响应 553246B 的获取收据
  见[manifest](../benchmarks/wish/real-site-marseille/manifest.json)；当前仓库保留
  50722B ODbL 子集原样（子集不等于全 API 响应），摘要
  de92a3d663553a61c3eca8e5a2473f4b1fffc76ad674e3fe8a1c3d912c4131ba。
  35点投影及格点诊断原始 SHA f7c0e5092b82d43b951e067185e39d2c4c0edc303a6ca74258c8f020b2045d07。
  125mm格改变两转向拒绝；1/1024m另行证实转向保持并产生[原生概念闭体](../benchmarks/results/marseille-osm-prism/README.md)；
  AP214/AP242严格凸证书实际拒绝，完整STEP外部验收未成立。
- [CC0 DXF 公开原档](../benchmarks/wish/public-cad/SOURCE.md) 8621B SHA
  f7fc066e7941d71fe3b1a6a74d5d113e3e7fc1efab911e29511de1777ceaac60，原档
  未修改，真实 strict import 拒绝。第二[CC0真实有效演示样本](CAD-FOLLOWUP.md)
  严格逐源诊断通过，导入因67 omitted拒绝；独立审计真实不等于三维重建。
  CC0 不证明内容是实际建筑或所有相关权利均获授权。

## 准入边界与验收

场地 profile 需源范围、way/relation/node 稳定身份、缺成员清单、CRS/轴序和实际
投影参数、局部原点、点序、量化误差、拓扑不变性，以及高度/底部的明确证据。
缺高度不得写0，未知地坪/架空不得当真实材积；生成的概念形体始终标明假设。
错误 SHA/长度、错误父引用、来源冲突、假造 verified、超出预算或模型自行授权，
均不得自动导入、打开路径、访问 URL、执行 CAD。完整交付另需真实宿主和独立读回。
