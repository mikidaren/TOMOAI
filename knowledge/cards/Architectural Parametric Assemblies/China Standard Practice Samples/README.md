# 中国标准做法原创参数族：湿区、窗台、屋面、地下防水

四套原创可编辑毫米制 NURBS/B-Rep 构造例件，补充《中国建筑规范与标准做法》资料集。每个角色为独立实体或参考曲线；真实对象 UUID、层、卡片角色及源文件 SHA 写入严格 sidecar。当前共 70 个对象（63 个有效闭合 B-Rep、7 条参考曲线，没有 Mesh）。8 张轴测及关键剖面从实际重新开放的几何生成。变参脚本仅为本研究族的再生，不声称静态 3DM 带 Rhino 历史。

| 例件 | 实际默认回读量 | 参考规则卡 |
| --- | --- | --- |
| 湿区墙地接缝/开放线槽 | 1.517857%排水坡；高端完成面−10 mm、低端−27 mm、邻接差10 mm；墙面防水自高端完成面2050 mm；68 mm真实槽开口 | cn-residential-wet-room、cn-wet-room-waterproof |
| 外窗台防水接头 | 向外坡6%；粗窗台850、完成面900 mm；45 mm挑出；实际10×8 mm滴水开口；玻璃由独立垫块承托 | cn-window-water-management |
| 正置式平屋面双防水层 | 2.5%排水坡；结构顶0、完成面236→161 mm；两道真实几何防水层，另有保护层；250 mm上翻、1250 mm女儿墙高端 | cn-roof-drainage、cn-roof-waterproof |
| 地下室外防水连续转角 | 结构底−300、内完成面+30、室外地坪+2400 mm、防水上端+2750 mm，即高地坪350 mm；底板外侧膜实际相接 | cn-basement-waterproof |

规范来源：[GB 55030-2022《建筑与市政工程防水通用规范》](https://www.mohurd.gov.cn/gongkai/zc/wjk/art/2022/art_17339_768499.html)，[GB 55038-2025《住宅项目规范》](https://www.mohurd.gov.cn/gongkai/zc/wjk/art/2025/art_66adac27fa2144bb86f98fe4c297efd6.html)，[23J909《工程做法》](https://ebook.chinabuilding.com.cn/zbooklib/book/detail/show?SiteID=1&bookID=155371)。详细条件及比较符在相邻 `China Building Standards/normative-rules.json` 中。几何是独立原创示例而非原图集翻模。表中非条文规定的名义尺寸、材料厚度及范围均为明确的可调设计假设，实际构件类型、材料相容性、喷淋口高度、实际雨水管、荷载、饰面等由工程输入确定。示例数字与特定规范阈值比较，不是完整合规或性能验收。

湿区开放线槽用实体槽底、槽边与独立格条，实际留空；不伪造排水管连接。窗台外倾面有真实滴水槽，密封有斜底接口与框侧接面。屋面找坡、保温、基层、卷材、第二道防水、保护面层不合并；膜上翻与坡面贴合，保护层止在其内侧，低端有槽腔而非实心导排。地下侧墙与底板防水在结构外侧的真实相接面形成连续转角；回填和保护层分开。

`parameters` 用 μm，范围为样件设计空间而非规范批准上下限。源坐标的负标高以 signed Z 写入 fixtures/manifest；严格侧车只接受非负长度，因此例如 `floor-high-below-datum` 表示从±0向下的正深度，方向清楚而未改动实际几何。规则值与样件输入值相互区分。

## 再生及独立复核

Python 3.12，rhino3dm 8.17、matplotlib 3.11.2。

```sh
python generate.py
python verify.py
tomoai construction-knowledge-review-local --sha256 "$(sha256sum cards-01.jsonl | cut -d ' ' -f1)" < cards-01.jsonl
python generate.py --overrides variation-example.json --output /tmp/cn-standard-practice-study
python verify.py --output /tmp/cn-standard-practice-study
```

独立复核重新读入实际 3DM、文件摘要、真实对象 UUID、材料角色、精确体有效性和闭合性质；实际轴向承托用两侧 B-Rep planar face 环及相反外法线检查正面积（61处）。坡体用重新读回的截面与平面方程，不以底层曲面的扩大控制包络代替 trimmed face 实际边界。对成对构件进行840个平面位置的正体积重叠探测；探测不是全局布尔认证。实际滴水凹槽、排水槽开敞、墙地接口和膜厚亦分别测量。四组非默认参数（湿区1280mm投影与21mm落差、窗台155mm投影与10mm落差、屋面3400mm投影与92mm落差、地下防水高出365mm）已回读与本地产品字节绑定验证。

每个实际模型旁 `manifest.json` 保存复核和预览 pins；`family-index.json` 总结全部身份。产品本地目录的真实模型绑定和 sidecar quarantine 已通过，不把本地参考身份等同正式入库和原生执行批准。
