# 愿望式建模 UX 调研：先圈定证据，再生成可编辑草案

核对官方文档及演示说明，未安装/登录/实测这些产品，不将其营销视为功能验收。

| 项目 | 官方实际工作流 | 需要区分 |
|---|---|---|
| Reer（第三方） | [Desktop 官网 FAQ](https://www.reer.co/#faq) 描述连接 Rhino/Grasshopper/Revit、指定模型、输入目标和复杂任务逐步审批；[Academy](https://www.reer.co/resources) 提供缩小任务范围的入口。[官方 drawing 教程](https://www.youtube.com/watch?v=e5sZijnh8QE) 从已有 Rhino 三维模型设置剖切与样式、出2D/PDF。 | 3D→2D不是任意 DWG/PDF 平立剖一键变可编辑3D。未核实稳定ID与事务；[隐私政策](https://www.reer.co/legal-terms/privacy-policy) 提及用户选择内容和第三方推理，不能从本地路径推出全离线。 |
| McNeel RhinoAI | [官方探索指南](https://www.rhino3d.com/en/docs/guides/ai/exploring-ai/) 在建模窗口贴图或附件、@对象/图层/视图再连续追问，配置工具权限；[体育场概念演示](https://www.rhino3d.com/docs/guides/ai/vibe-modeling/architecture/) 比较单/multi图，分层模型混有多重曲面和网格。 | 概念参考图不是施工证据；外形渲染、分层不等于原生精确闭体或可编辑参数、真实尺寸。 |
| Autodesk Forma Building Design | [官方实操文档](https://www.autodesk.com/blogs/design-with-forma/whats-new-in-forma-building-design-indoor-daylight-parking-furniture-and-autocad-workflows/) 将DXF作楼层参考、沿底图描绘，再设计/转Revit BIM或DWG输出。 | 这是有底图的人工认定；非自然语言自动赋予BIM语义，不推断输入直接读取DWG。 |

## TOMOAI 优先借鉴两步

1. 一个输入框，实际图纸、范围和选物变成可点引用。输入“按这张图建这一层的墙和门洞”默认带当前选区，不要求用户复制路径、CLI或JSON。引用卡显示楼层、页号、修订和选区，点击回到底图高亮。自动找单位、比例和对应视图；仅当改变几何的关键项缺失或冲突，问一个问题：“剖面没标明这层高度，你希望概念草案多高？” 不把确认的假设变成测量事实。不支持原档是只读参考，不偷换格式或暗用云端。
2. 一次可看懂草案确认而非人工审核代码。平面与3D并排，差异着色，新增/修改/保持、单位、证据尺寸、未建模项可回到原图。“在新草案生成/取消”，真实宿主租约、独立原生核验、渲染完整确认后才有提交，保留原图及无关对象和真实Undo。渲染不等于可编辑，未知提交冻结不重试。

验收应是同合法夹具的证据齐全/缺高度/平剖冲突三版本，选区失效、取消、旧确认、回执丢失。记录首次草案点击与澄清、错误参数、无关对象原始记录、Undo及冷重开；STEP限制独立列明。尚无本轮真实产品 UI 联调结果。
