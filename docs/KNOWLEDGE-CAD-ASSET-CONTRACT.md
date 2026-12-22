# TOMOAI × 细部知识库：卡片与 CAD 资产契约

本契约面向原创、来源可追溯的知识卡与可复用构件。图书页码是参考定位，不是当前工程的测绘或施工批准。知识卡、CAD 文件和原生模型是三个独立的对象；不能因为某文件可读就自动允许模型发送、工程写入或声称结构正确。

## DOT3 建议交付粒度
- 每张卡保留稳定 `card_id`；书名、版次、印刷页码、PDF 页号和原文档摘要；页码文字与 DOI/公开原始链接可分别保存。没有可确认的权利依据时保留未知，不填造 `rights_status`。原始卡的 SHA-256 不因适配或显示而改写。
- 组件以稳定 `role` 表示；材料适用性、关系、原始数值和原单位、换算后 μm、证据类别、范围和明确不适用条件分开。上下限相等应表达经核对的点值，而非典型范围；没有标注时使用 unspecified，不生成伪尺寸。文字限制作文字保存，不造数值限制。
- 每个原创可复用细部可单独提供 `.dxf`（2D 剖面、轴线、标注、节点）或 `.3dm`（对象、Block/实例、精确可编辑几何）；不强制两个格式都有。保留明确的单位、基准坐标、实际对象/源片段标识、材料与组件关系。3DM 是交付和参考格式；产品最终几何仍由 TOMO3D 原生内核生成或严格导入，不自动退化为网格或 STEP。
- 建议目录 `cards-*.jsonl`、`models/<card_id>/<asset_id>.<ext>`、 `models/<card_id>/<asset_id>.link.json`；一个卡可有不同方案的多个资产，资产版本变化必须变更原文件摘要。

## 当前 `tomoai.construction-cad-sidecar/1`
侧车声明 `card_id` 与卡片固定 canonical digest、`asset`（ID、原文件 SHA、长度、格式 `dxf_detail2d`/`native3dm`、声明单位、来源类别），`frame`（右手正交源轴，signed axis ±1/2/3，μm 基准），`members`（原源片段 ordinal/segment/handle 或 3DM object UUID/嵌套 occurrence path，稳定 key、层、实际卡组件角色 `card_component_role`、语义类别与材料标签），`parameters`（μm 值或 null、允许范围、依据、证据key），`contacts`（两个构件相对的边界标签、接触意图与证据key；`bearing_transfer` 必须明确源坐标 A→B 带符号轴向 normal，仍只表示意图），`evidence_keys`。资产身份取实际字节 SHA，不能只用同名文件。侧车边界标签不是原生 FaceId。

隔离审阅阶段只核文件与声明，未知来源不能进入正式索引、远端模型或执行。正式本地运行还要求宿主当前检索句柄及 canonical 卡摘要，以及每个成员确实属于卡片中的 component role。未来 DXF 应使用真实 attributed review 的源/遗漏对账，3DM 应先独立核单位与完整严格导入，再核原生对象/实例、真实两侧 FaceId、法向、接触面积和相对位置。所有 CAD 资产未实跑时都标 unverified；实际结构安全需要独立专业复核。

`construction-knowledge-review-local --sha256 SHA` 接收原始未核卡 JSONL（stdin），只输出聚合隔离审阅诊断，不生成正式库、模型权限或输出卡文字；原始权利、文献内容和真实几何都不是 SHA 所能认证。正式知识库保留原有严格门禁，不能通过给不完整卡附加未经核定的授权声明来绕过。

### 侧车示意（字段说明，不是可执行或已验实际文件）
```json
{
  "schema": "tomoai.construction-cad-sidecar/1",
  "card_id": "example-joint",
  "card_canonical_sha256": "<正式卡片规范编码的实际SHA256>",
  "asset": {"asset_id":"example-joint-v1","source_sha256":"<实际文件SHA256>","source_bytes":0,"format":"native3dm","declared_units":"mm","origin":"independently_authored"},
  "frame":{"signed_axes":[1,2,3],"datum_um":[0,0,0]},
  "members":[
    {"key":"member-a","card_component_role":"column","selector":{"kind":"archive_object","object_uuid":"<源对象实际UUID>"},"declared_layer":"Structure/Column","role":"column","declared_material_label":"<材料标签>"},
    {"key":"member-b","card_component_role":"beam","selector":{"kind":"archive_object","object_uuid":"<源对象实际UUID>"},"declared_layer":"Structure/Beam","role":"beam","declared_material_label":"<材料标签>"}
  ],
  "parameters":[{"key":"example-offset","value_um":null,"allowed_um":[0,240000],"basis":"card_reference_hint","evidence_key":"detail-example"}],
  "contacts":[{"a":{"member":"member-a","boundary_label":"top"},"b":{"member":"member-b","boundary_label":"bottom"},"intent":"bearing_transfer","source_normal_a_to_b":[0,0,1],"evidence_key":"detail-example"}],
  "evidence_keys":["detail-example"]
}
```
上例 SHA、文件长度、UUID、卡片角色等必需取真实文件，示意值不可提交为真实资产。承托方向表示建模意图，而非结构验算。
