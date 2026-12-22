# 只回答当前概念高度，不把数值当提交

Rust 小闭环适用于已选定且证据绑定的矩形参考轮廓，不是任意墙或楼层。
真实 A0 原图给出 10×8m、80m²，67条未接纳；毫米单位、1:50 和 ±0.00
datum不能确定真实高度。平面资料或单位未知，不拿高度回答校准；来源冲突拒绝。

- 只问一个问题，空白输入 3米、3 m、3000 毫米、用2.5米做概念体量，
  或说“只保留轮廓”。显示“3m（你提供的概念值）”。米/毫米无损为整数
  毫米。裸数、逗号区域小数/千位、多答案、英尺、厘米（本轮未启用）、超限、
  复合编辑、来源断言和“确认提交”不接受。逗号的拒绝是当前窄语法，
  不否定 [BIPM 小数分隔规则](https://www.bipm.org/en/committees/ci/cipm/22-2003/resolution-10)。
- 只在当前宿主显示问题后接答，不从旧问题获取授权。版本、来源与选区改变
  要求刷新；旧问题ID不清掉新问题，终局只接受一次；取消/重启不恢复旧问题。
  卡片仍明确未创建预览/模型、未改工程。
- 解析成功不是原生可建证明。3.001m 是可精确解析的3001mm概念值，但
  现有 native box 若不能无损表示米制二进制数会拒绝。区分“概念值已记录”、
  “原生草案已生成”和“经确认写入实际工程”，不能把概念当真实楼板厚度。

设计依据（官方资料，未实测软件）：[Rhino 单位后缀](https://docs.mcneel.com/rhino/8/help/en-us/user_interface/accurate_modeling.htm)、
[Revit 导入比例与单位](https://help.autodesk.com/cloudhelp/2026/ENU/Revit-Model/files/GUID-D184A004-D0BF-44D1-9C02-99480B129CAD.htm)、
[GOV.UK 问题设计](https://www.gov.uk/service-manual/design/designing-good-questions)、
[Microsoft HAX 不确定时缩小行动范围](https://www.microsoft.com/en-us/haxtoolkit/guideline/scope-services-when-in-doubt/)。

真实 App 验收待做：回点原图选区、只问缺的一个问题；等价单位实际读回相同；
未知单位/变更图纸/不清楚数值不改工程；保留轮廓、取消及过期确认不启动内核；
真正预览与生成另由宿主确认，独立读回原生档/保护对象/Undo。当前没有联调或
实际用户批准的证据。
