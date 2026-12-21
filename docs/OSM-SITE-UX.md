# 从地图选择场地，保留可编辑的概念环境

1. **框选，不默认整个城市。** 范围、对象数、来源与日期可见。边界接触时选择扩大范围保留整栋或仅截取参考，不能把截断当完整建筑。保留类型/ID/版本、原节点顺序、外/内环、部件和缺失状态，没画不代表不存在。底图仅作导航，遵守 [OSMF 瓦片政策](https://operations.osmfoundation.org/policies/tiles/)，不将瓦片批量重建建筑。
2. **高度按来源分开，缺了先留轮廓。** [height](https://wiki.openstreetmap.org/wiki/Key:height) 常规无单位值以米计；[Simple 3D Buildings](https://wiki.openstreetmap.org/wiki/Simple_3D_Buildings) 指相对建筑地面至最高屋顶，不是地理海拔；[building:levels](https://wiki.openstreetmap.org/wiki/Key:building:levels) 表示地上楼层，不等于高度；[min_height](https://wiki.openstreetmap.org/wiki/Key:min_height) 是底部离地，不能互代。只显示报告、仅层数、无/冲突三类；用户明示概念高度才能选择单独测试体，不从楼层数自动换算。缺内环、复杂部件与屋顶若不能确认，保留参考和拒收项，不填满。
3. **新草案，原图不动。** 用适合当地的米制 CRS，保存源CRS/轴顺序/变换/局部原点/量化误差，参见 [PROJ](https://proj.org/en/stable/development/quickstart.html)。局部Z=0是工作平面，真实地面未知。导入单独地形则记录分辨率、平面和竖向基准、空值；裸地/屋顶不混用，[USGS术语](https://www.usgs.gov/publications/digital-elevation-models-terminology-and-definitions)。真实原生几何以输入规则为准，用户预览、宿主确认、Undo。STEP拒绝不换外接盒。

公开/交付保留 © OpenStreetMap contributors，链接 [Copyright and License](https://www.openstreetmap.org/copyright)。参考 [OSMF署名](https://osmfoundation.org/wiki/Licence/Attribution_Guidelines)、[Produced Work](https://osmfoundation.org/wiki/Licence/Community_Guidelines/Produced_Work_-_Guideline)、[ODbL1.0原文](https://opendatacommons.org/licenses/odbl/1-0/)。显示作品与能重建实质数据的派生数据库分别审查，不单凭 CAD/IFC 格式判定，不把所有混入文件自动同许可。公开或合并数据前核对署名/共享及派生数据库要求/重建途径，保留许可清单。这是产品记录而非法律意见，用户私图/项目位置不默认上传。

验收：冻结真实范围中，报告高度、仅楼层与用户假设可区分；边界截断/缺关系和真实地面未知保留；新的原生可编辑草案能重开并查原节点/未建模记录，原档不变。当前已有真实本地快照、只读 Rust 审阅和独立原生几何夹具，不宣称在线自动取数或实际地图UI。
