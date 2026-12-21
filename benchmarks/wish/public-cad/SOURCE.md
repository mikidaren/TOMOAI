# 原始公开 CAD 试点：Apartment floor plan

原文件 `sample-plan.dxf`，8,621 bytes，SHA-256：

```text
f7fc066e7941d71fe3b1a6a74d5d113e3e7fc1efab911e29511de1777ceaac60
```

来源：[FreeDXFViewer — sample DXF files](https://freedxfviewer.com/sample-dxf-files/)，作者公布的示例图纸，原始 [下载链接](https://freedxfviewer.com/samples/sample-plan.dxf)。检索于 2026-12-21 UTC。来源明确将样本置于 [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/)；保留引源方便复现。原始字节完整复制，未转换编码、修改版本、修复块、删除实体或另存文件。不是实际私人住宅/工程图。

## 真实库存和读取情况

- 原始 group-code 库存见 [raw-inventory.json](raw-inventory.json)：35 个模型空间源记录，8 个使用中的图层，另有 12 个块记录（包括块头及结束记录）。原始 AC1015（DXF 2000），INSUNITS=4（mm），文本可按 UTF-8 解码但 8 个非 ASCII 字节分布于两行标注，无 DWGCODEPAGE 声明。块内有四个 LWPOLYLINE 没有 handle/AcDbPolyline subclass，模型空间的九个 LWPOLYLINE 均有 subclass。
- 独立 ezdxf 1.4.5 实际原样 readfile **拒收**，`DXFStructureError: missing 'AcDbPolyline' subclass in LWPOLYLINE(#None)`。这是真实独立读取失败，而不是 ezdxf 几何校验通过；没有执行恢复后保存或转换。
- 真实现存 TOMO3D debug CLI（无重编译）二进制 SHA-256 `10e0436833a99fc149a04059e7701a2afc6d3e7b1a6d5fe9944a41994fa1ea2a`，尚无该二进制的独立 Git commit 绑定证明。源与二进制在实跑前后摘要完全相同。四条真实命令及输出摘要/字节哈希在 [receipt.json](receipt.json)。

| 命令 | 实际结果 |
|---|---|
| `tomo3d inspect sample-plan.dxf --json` | exit 0，旧显示路线仅 21 条曲线：9 Polyline、7 Line、3 Circle、2 Arc；0 layer/block/solid/mesh；bbox Z=0。 |
| `tomo3d convert sample-plan.dxf legacy-diagnostic.svg --json` | exit 0，实际输出旧显示路线 SVG；不是精确 DXF、不是 native checkpoint，也不是三维成果。仅在隔离目录保留派生文件用于诊断，其 SHA/字节记入收据。 |
| `tomo3d kernel dxf-inspect-exact sample-plan.dxf --units declared` | exit 1，`DXF encoding is not certified`；无 stdout，不产生逐源精确支持/排除报表。 |
| `tomo3d kernel dxf-import-exact sample-plan.dxf --units declared --checkpoint-out strict-native.json` | exit 1，同一编码拒绝；未创建 checkpoint，也没有精确导入或三维成功。 |

旧路线的四类曲线数与原档同类数一致，但没有稳定源映射证明。原档另外有 2 INSERT、2 HATCH、1 ELLIPSE、2 TEXT、3 MTEXT、4 DIMENSION（14 个模型空间记录），未在旧路线结果中表示为对应记录；原层、块映射同样缺失。不能视为整图原样导入，也不能把显示的 21 条曲线作为精确逐源验收。在严格路线，本次原始档案被编码检查整体拒绝，不能宣称已核实每一类型会被接收/排除。只读源码显示该版本严格 profile 对部分有证的 INSERT、HATCH 等具备受限路径；不是“所有 INSERT/HATCH 都不支持”的结论。后续需要实际合法原档/来源可追溯的新测试确认支持边界；不得将改码/修复后的新档冒称本样本。

## 愿望任务与不得假设的信息

输入目标：根据墙边/中心线、门窗开口标记、尺寸和单位形成可编辑模型；保留原图层和未知对象清单。原样 DXF strict 导入失败是本轮准确结果。平面原数据未证明任何楼高、窗台/过梁高度、屋盖或结构构造；旧显示 bbox 零高不表示构件高度为零。必须从独立立/剖或用户明确确认获取语义及缺参，不能自动设置墙厚/层高或把家具、弧、轴线与标注挤出成墙。

后续独立人工审图、源实体全部 disposition 与 geometry/semantic/host 独立验收（包括保护对象、单次撤销及冷重开）之前不记 CAD→三维成功。参见 [公开资料方案](../../../docs/PUBLIC-WISH-DATASETS.md)。
