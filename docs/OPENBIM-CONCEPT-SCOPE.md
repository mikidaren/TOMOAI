# OpenBIM：让概念体保留为概念体

可独立测量的闭体不等于已认定的楼板。IFC4 ADD2 TC1
[IfcSlab](https://standards.buildingsmart.org/IFC/RELEASE/IFC4/ADD2_TC1/HTML/schema/ifcsharedbldgelements/lexical/ifcslab.htm)
有建筑构造含义，形状、图层和几何精度均不足以赋类。仅在目标 profile 允许的
未分类概念构件交换采用 [IfcBuildingElementProxy](https://standards.buildingsmart.org/IFC/RELEASE/IFC4/ADD2_TC1/HTML/schema/ifcsharedbldgelements/lexical/ifcbuildingelementproxy.htm) / NOTDEFINED；
纯包络/空间默认独立原生草案。不能把映射跨 schema 平移：
[IFC4.3 proxy](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBuildingElementProxy.htm)
不建议用代理表达空间占位或任意已建构件。

实际产品先例（官方资料核查，未实测）：
[VisualARQ IFC Tag](https://help.visualarq.com/visualarq-tools/ifc-translator/ifc-tag/)
让用户为普通 Rhino 对象选择代理、类型或不导出；
[Revit Link IFC](https://help.autodesk.com/cloudhelp/2026/ENU/Revit-Model/files/GUID-DE8B322A-A507-4E03-93EC-AA21F354E43B.htm)
是进一步设计的参考，不等于原生楼板族。参考与语义映射应独立。

1. 默认保留概念草案；显式选择未分类代理或已核实构件类，不从形状/图层推断材料、构造用途、楼层与实地标高。当前测试 GUID/层级仅隔离 IFC 容器，不能联邦组装真实项目。存在真实使用要求但证据不足则拒绝。
2. 用可核查来源引用和用途声明，不让用户假设变测量。未来公开授权引用可通过 IFC4 [IfcDocumentReference](https://standards.buildingsmart.org/IFC/RELEASE/IFC4/ADD2_TC1/HTML/schema/ifcexternalreferenceresource/lexical/ifcdocumentreference.htm) 关联；目前详细来源留侧车，不在 IFC 发布私图路径。按 [BIMForum LOD](https://bimforum.org/resource/lod-level-of-development-lod-specification/) 关注可靠内容，不因面数或类名授予 LOD。
3. 单列 schema/EXPRESS、约定 profile、IDS、独立几何与出处。[buildingSMART IDS](https://technical.buildingsmart.org/projects/information-delivery-specification-ids/) 可检查类别与信息要求，[规格](https://github.com/buildingSMART/IDS/blob/development/Documentation/UserManual/specifications.md)不替代几何或外部引用校验。未分类概念体不能计入楼板工程量。
