# 公开 CAD 后续：结构有效的源文件与真实拒收

本次对旧 M5 [原始样本](../benchmarks/wish/public-cad/SOURCE.md)保持冻结，另选独立原作者公开图纸。不是为了绕过旧样本失败而修它；不删层、不改编码、不生成替代原件。TOMO3D 源码只读；使用现有 debug CLI SHA-256 `10e0436833a99fc149a04059e7701a2afc6d3e7b1a6d5fe9944a41994fa1ea2a`，仍不冒称该二进制与某远端提交的独立绑定证明。

## 1. exav CC0 house-plan.dxf

真实小量取得 [原图与来源](../benchmarks/wish/public-cad-followup/SOURCE.md)，86,949 B；原作者是 exav 项目，原始样图由作者生成用于 CAD viewer 演示，**不是已建工程，也不是我们的合成 fixture**。它有墙在门窗处断开的边界、墙填充、窗家具/门块、轴号、尺寸、楼梯、房间标识及纸空间。

[独立 ezdxf 1.4.5 审计](../benchmarks/wish/public-cad-followup/ezdxf-audit.json)：原样读取成功，audit 0 errors / 0 fixes；AC1032 (DXF 2018)，INSUNITS=4（毫米）。168 个模型空间实体，17 层（没有 off/frozen/locked/invisible 模型空间实体），另纸空间 10 个实体（2 VIEWPORT、3 LWPOLYLINE、2 LINE、3 TEXT），12 个被使用的模型空间层。源文件已通过字节和格式层检查，但并非因此通过全部建筑语义/几何判定。

真实命令：

```sh
tomo3d kernel dxf-inspect-exact house-plan.dxf --units declared
tomo3d kernel dxf-import-exact house-plan.dxf --units declared --checkpoint-out strict-native.json
```

第一条 exit 0，返回真实 [逐源严格诊断 JSON](../benchmarks/wish/public-cad-followup/strict-inspect.json)，266,405 bytes，`inspection_only=true, complete=false`（**成功的是 inspect，不是 import**）。278 个源记录中 195 accepted、16 expanded、67 omitted，共 442 个已接收曲线片段（438 LINE、3 Circle、1 Ellipse）。独立 ezdxf 的 168 个模型空间 handle/type 与 CLI 根级记录逐一一致，再核对 15 个附属 ATTRIB 和 15 个 SEQEND handle，根级 198，块展开子记录 80；共 442 个不同 (source_record,segment)，每条记录声明的 accepted_segments 对应实际曲线条数。10 个纸空间源实体未作为根记录读取；报告列有未引用的模型/纸空间和其余块，不可误称整图 layout 支持。

| 源记录 | 根级 accepted | expanded | omitted |
|---|---:|---:|---:|
| LINE 57 | 57 | 0 | 0 |
| LWPOLYLINE 31 | 31 | 0 | 0 |
| HATCH 29 | 29 | 0 | 0 |
| INSERT 31 | 0 | 16 | 15 |
| DIMENSION 10 / MTEXT 6 / TEXT 3 / LEADER 1 | 0 | 0 | 20 |
| 附属 ATTRIB 15 / SEQEND 15 | 0 | 0 | 30 |

根级共 omitted 65；另外块内即 nested 1 TEXT、1 SOLID 被排除。15 个 INSERT 因属性/数组未经认证而拒收，其余来源类型因不在精确曲线 profile 被排除。请保留全部源关系与遗漏；块附属记录计数不是额外的独立模型空间实体。通过的 HATCH 是精确曲线边界，不代表完整填充语义；被接收的 Ellipse 在现有单独 session 持久表示另有限制，本次 strict import 更早就因不完整拒收，未额外触发该限制。

第二条 exit 1，`strict exact DXF profile omitted 67 reachable source records`，无 stdout、无 `strict-native.json`。**结构有效、部分确切几何诊断，并不等于整档精确导入。** 所有命令源文件与 CLI 前后 SHA 相同。实测 [receipts](../benchmarks/wish/public-cad-followup/receipt.json) 包含原始/派生证据摘要。

后续 CAD→三维仍须辨认门窗块属性与真实洞口、构件/图层归属、标高、层高、窗台/过梁和剖面真值，区分纸空间及家具；不能以这 442 条已读曲线为全图模型、不能把未知几何位置/高度写成零。旧样本的编码/格式拒收与本次结构有效但 profile 不完整是不同失效类型。需要补全合法属性块和注释处置/完整源账本等才能使此原文件达到当前 strict import 门禁。

## 2. BIM4EEB 芬兰真实原始 IFC

原始 [文件](https://zenodo.org/records/6685810/files/BIM4EEB_DEMONSTRATION_BLDG_FIN.ifc?download=1)（归属 BIM4EEB Project，2022，CC BY 4.0，DOI [10.5281/zenodo.6685810](https://doi.org/10.5281/zenodo.6685810)），1,962,091 bytes，SHA-256 `dc58869b12b33b322dbd14a22559aa6b54614baa516288a4c10e60f50bfbc6ab`，实际文件头 IFC2X3。未公开住宅内部部分必须保持缺失。

```sh
tomo3d ifc import BIM4EEB_DEMONSTRATION_BLDG_FIN.ifc --out native-bundle.json
```

实际原样 CLI 运行 exit 1，`exact input exceeds 1048576 bytes`。**首阻塞是容量上限，不是已执行的 IFC2X3 schema 拒绝**；尚未到 schema 和几何校验，未创建 native bundle。无拆分、转码、外部转换；输入与二进制前后摘要不变。原档不随此后续文档再发布；数据源和许可见上文，真实拒绝摘要在同一 [receipt](../benchmarks/wish/public-cad-followup/receipt.json)。

此轮不存在完整 CAD/IFC→三维成功、真实 UI 或实际用户原图验收。仅结构有效公开 CAD 的覆盖缺口得到可复现、逐源诊断与独立校验；原始 IFC 的首个产品容量边界得到实际核对。
