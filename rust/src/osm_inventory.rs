//! Bounded read-only OSM 0.6 XML inventory of caller-supplied bytes.
//! No network, external entity resolution, GIS, ring reconstruction, or CAD.
use crate::types::{ErrorCode, Fault, Result};
use quick_xml::{
    events::{BytesStart, Event},
    Reader,
};
use serde::Serialize;
use std::collections::BTreeMap;

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_ENTITIES: usize = 20_000;
const MAX_REFERENCES: usize = 100_000;
const MAX_TAGS: usize = 100_000;
const MAX_ENTITY_REFS: usize = 4096;
const MAX_ENTITY_TAGS: usize = 128;
const MAX_ATTR_BYTES: usize = 4096;
const E7: i64 = 10_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ElementKind {
    Node,
    Way,
    Relation,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OsmMember {
    pub kind: ElementKind,
    pub id: String,
    pub role: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct BoundsE7 {
    pub min_lon: i64,
    pub min_lat: i64,
    pub max_lon: i64,
    pub max_lat: i64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeBoundsEvidence {
    AllReferencedNodesWithinDeclaredBounds,
    AtLeastOneReferencedNodeOutsideDeclaredBounds,
    Unknown,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MissingReference {
    pub owner_kind: ElementKind,
    pub owner_id: String,
    pub index_zero_based: usize,
    pub expected_kind: ElementKind,
    pub referenced_id: String,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct InventoryCounts {
    pub nodes: usize,
    pub ways: usize,
    pub relations: usize,
    pub versions_missing: usize,
    pub building_tagged: usize,
    pub building_part_tagged: usize,
    /// Union of building and building:part tag presence, not building census.
    pub candidate_records: usize,
    pub candidate_nodes: usize,
    pub candidate_ways: usize,
    pub candidate_relations: usize,
    pub height_tag_present: usize,
    pub levels_tag_present: usize,
    pub height_and_levels_present: usize,
    pub neither_height_nor_levels: usize,
    pub min_height_tag_present: usize,
    pub min_level_tag_present: usize,
    pub roof_height_tag_present: usize,
    pub roof_levels_tag_present: usize,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuildingRecord {
    pub kind: ElementKind,
    pub id: String,
    pub version: Option<u32>,
    pub timestamp: Option<String>,
    pub building: Option<String>,
    pub building_part: Option<String>,
    /// Raw tag presence only; unparsed strings are not actual heights.
    pub height: Option<String>,
    pub levels: Option<String>,
    pub min_height: Option<String>,
    pub min_level: Option<String>,
    pub roof_height: Option<String>,
    pub roof_levels: Option<String>,
    pub relation_type: Option<String>,
    pub layer: Option<String>,
    pub node_refs: Vec<String>,
    pub members: Vec<OsmMember>,
    pub node_coordinate_e7: Option<[i64; 2]>,
    pub missing_direct_references: usize,
    pub closed_by_first_last_node_id: Option<bool>,
    pub node_bounds_evidence: NodeBoundsEvidence,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OsmInventory {
    pub osm_version: String,
    pub declared_attribution: Option<String>,
    pub declared_license: Option<String>,
    pub declared_bounds: Option<BoundsE7>,
    pub counts: InventoryCounts,
    pub building_records: Vec<BuildingRecord>,
    pub missing_references: Vec<MissingReference>,
    /// Never claim whole response coverage, semantic ring validity, height
    /// inference, absolute ground or geometry/material/capability proof.
    pub complete_aoi_verified: bool,
    pub relation_geometry_reconstructed: bool,
    pub height_semantics_verified: bool,
    pub cad_geometry_generated: bool,
}
#[derive(Debug)]
struct Entity {
    kind: ElementKind,
    id: u64,
    version: Option<u32>,
    timestamp: Option<String>,
    coord: Option<[i64; 2]>,
    refs: Vec<u64>,
    members: Vec<(ElementKind, u64, String)>,
    tags: BTreeMap<String, String>,
}
impl Entity {
    fn tag(&self, k: &str) -> Option<String> {
        self.tags.get(k).cloned()
    }
}
type Key = (ElementKind, u64);
fn fail(code: ErrorCode, s: &str) -> Fault {
    Fault::new(code, s)
}
fn bad(s: &str) -> Fault {
    fail(ErrorCode::InvalidIntent, s)
}
fn unsupported(s: &str) -> Fault {
    fail(ErrorCode::Unsupported, s)
}
fn limit(s: &str) -> Fault {
    fail(ErrorCode::LimitExceeded, s)
}
fn kind(s: &str) -> Option<ElementKind> {
    match s {
        "node" => Some(ElementKind::Node),
        "way" => Some(ElementKind::Way),
        "relation" => Some(ElementKind::Relation),
        _ => None,
    }
}
fn id(s: &str) -> Result<u64> {
    if s.is_empty() || s.len() > 19 || s.starts_with('0') || !s.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(bad("OSM ID 不是规范正十进制整数。"));
    }
    s.parse::<u64>()
        .ok()
        .filter(|&n| n <= i64::MAX as u64)
        .ok_or_else(|| bad("OSM ID 超出范围。"))
}
fn coord(s: &str, maximum: i64) -> Result<i64> {
    // OSM API's decimal E7 coordinates; no rounding, exponent, or NaN.
    let (minus, text) = s.strip_prefix('-').map_or((false, s), |v| (true, v));
    let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty()
        || whole.len() > 3
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || frac.len() > 7
        || !frac.bytes().all(|b| b.is_ascii_digit())
        || text.contains('.') && frac.is_empty()
    {
        return Err(bad("OSM 经纬度不是可无损读取的 E7 十进制。"));
    }
    let w = whole.parse::<i64>().map_err(|_| bad("OSM 经纬度无效。"))?;
    let f = if frac.is_empty() {
        0
    } else {
        frac.parse::<i64>().map_err(|_| bad("OSM 经纬度无效。"))?
            * 10_i64.pow((7 - frac.len()) as u32)
    };
    let n = w * E7 + f;
    if n > maximum * E7 {
        return Err(bad("OSM 经纬度超出范围。"));
    }
    Ok(if minus { -n } else { n })
}
fn timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 20 {
        return false;
    }
    for (i, &v) in b.iter().enumerate() {
        let expected = match i {
            4 | 7 => Some(b'-'),
            10 => Some(b'T'),
            13 | 16 => Some(b':'),
            19 => Some(b'Z'),
            _ => None,
        };
        if !expected.map_or(v.is_ascii_digit(), |e| v == e) {
            return false;
        }
    }
    let n = |a: usize, z: usize| s[a..z].parse::<u32>().unwrap_or(0);
    let (year, month, day) = (n(0, 4), n(5, 7), n(8, 10));
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    year > 0 && day > 0 && day <= days && n(11, 13) < 24 && n(14, 16) < 60 && n(17, 19) <= 60
}
type Attrs = BTreeMap<String, String>;
fn attrs(e: &BytesStart<'_>, _reader: &Reader<&[u8]>, allowed: &[&str]) -> Result<Attrs> {
    let mut out = Attrs::new();
    for a in e.attributes() {
        let a = a.map_err(|_| bad("XML 属性重复或格式无效。"))?;
        let k = a.key.as_ref();
        if !allowed.contains(&k) {
            return Err(unsupported("存在不支持的 OSM XML 属性。"));
        }
        if a.value.len() > MAX_ATTR_BYTES {
            return Err(limit("XML 属性字节预算超限。"));
        }
        let v = a
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(|_| bad("XML 属性转义无效或含未知实体。"))?;
        if v.len() > MAX_ATTR_BYTES || v.chars().any(char::is_control) {
            return Err(bad("OSM 属性包含非法字符或超限。"));
        }
        if out.insert(k.to_owned(), v.into_owned()).is_some() {
            return Err(bad("XML 属性重复。"));
        }
    }
    Ok(out)
}
fn req<'a>(a: &'a Attrs, k: &str) -> Result<&'a str> {
    a.get(k)
        .map(String::as_str)
        .ok_or_else(|| bad("OSM XML 缺少必需属性。"))
}
fn entity(e: &BytesStart<'_>, reader: &Reader<&[u8]>, kind: ElementKind) -> Result<Entity> {
    let mut allowed = vec![
        "id",
        "version",
        "visible",
        "timestamp",
        "user",
        "uid",
        "changeset",
    ];
    if kind == ElementKind::Node {
        allowed.extend(["lon", "lat"])
    }
    let a = attrs(e, reader, &allowed)?;
    if a.get("visible").is_some_and(|x| x != "true") {
        return Err(unsupported("当前只支持可见 OSM 元素。"));
    }
    let version = a
        .get("version")
        .map(|s| id(s).and_then(|n| u32::try_from(n).map_err(|_| bad("OSM 版本超限。"))))
        .transpose()?;
    for k in ["uid", "changeset"] {
        if let Some(v) = a.get(k) {
            id(v)?;
        }
    }
    if a.get("timestamp").is_some_and(|t| !timestamp(t)) {
        return Err(bad("OSM 元素时间戳无效。"));
    }
    let coords = if kind == ElementKind::Node {
        Some([coord(req(&a, "lon")?, 180)?, coord(req(&a, "lat")?, 90)?])
    } else {
        None
    };
    Ok(Entity {
        kind,
        id: id(req(&a, "id")?)?,
        version,
        timestamp: a.get("timestamp").cloned(),
        coord: coords,
        refs: vec![],
        members: vec![],
        tags: BTreeMap::new(),
    })
}
fn bounds(e: &BytesStart<'_>, reader: &Reader<&[u8]>) -> Result<BoundsE7> {
    let a = attrs(e, reader, &["minlon", "minlat", "maxlon", "maxlat"])?;
    let b = BoundsE7 {
        min_lon: coord(req(&a, "minlon")?, 180)?,
        min_lat: coord(req(&a, "minlat")?, 90)?,
        max_lon: coord(req(&a, "maxlon")?, 180)?,
        max_lat: coord(req(&a, "maxlat")?, 90)?,
    };
    if b.min_lon >= b.max_lon || b.min_lat >= b.max_lat {
        return Err(unsupported("不支持退化或跨日期变更线 bounds。"));
    }
    Ok(b)
}
fn inside(p: [i64; 2], b: BoundsE7) -> bool {
    (b.min_lon..=b.max_lon).contains(&p[0]) && (b.min_lat..=b.max_lat).contains(&p[1])
}
fn insert(e: Entity, all: &mut BTreeMap<Key, Entity>) -> Result<()> {
    if all.len() >= MAX_ENTITIES {
        return Err(limit("OSM 元素数量超限。"));
    }
    if all.contains_key(&(e.kind, e.id)) {
        return Err(bad("重复 OSM 元素类型及 ID。"));
    }
    all.insert((e.kind, e.id), e);
    Ok(())
}
fn child(
    e: &BytesStart<'_>,
    reader: &Reader<&[u8]>,
    owner: &mut Entity,
    refs: &mut usize,
    tags: &mut usize,
) -> Result<()> {
    match e.name().as_ref() {
        "tag" => {
            if *tags >= MAX_TAGS || owner.tags.len() >= MAX_ENTITY_TAGS {
                return Err(limit("OSM tag 数量预算超限。"));
            }
            let a = attrs(e, reader, &["k", "v"])?;
            let k = req(&a, "k")?;
            let v = req(&a, "v")?;
            if k.trim().is_empty() || k.chars().count() > 255 || v.chars().count() > 255 {
                return Err(bad("OSM tag 键值不符合范围。"));
            }
            if owner.tags.insert(k.to_owned(), v.to_owned()).is_some() {
                return Err(bad("OSM tag 键重复。"));
            }
            *tags += 1;
        }
        "nd" if owner.kind == ElementKind::Way => {
            if *refs >= MAX_REFERENCES || owner.refs.len() >= MAX_ENTITY_REFS {
                return Err(limit("OSM 节点引用数量预算超限。"));
            }
            let a = attrs(e, reader, &["ref"])?;
            owner.refs.push(id(req(&a, "ref")?)?);
            *refs += 1;
        }
        "member" if owner.kind == ElementKind::Relation => {
            if *refs >= MAX_REFERENCES || owner.members.len() >= MAX_ENTITY_REFS {
                return Err(limit("OSM 成员引用数量预算超限。"));
            }
            let a = attrs(e, reader, &["type", "ref", "role"])?;
            let k = kind(req(&a, "type")?)
                .ok_or_else(|| unsupported("OSM relation member 类型未支持。"))?;
            let role = req(&a, "role")?;
            if role.chars().count() > 255 {
                return Err(bad("OSM relation role 超限。"));
            }
            owner
                .members
                .push((k, id(req(&a, "ref")?)?, role.to_owned()));
            *refs += 1;
        }
        _ => return Err(unsupported("不支持的 OSM 子元素、层级或非自闭合记录。")),
    }
    Ok(())
}

/// Requires a single UTF-8 osm map root. Only entity children and empty
/// bounds/nd/member/tag records are supported. DTD, processing instructions,
/// external/general entity expansion, nested documents and other XML are
/// rejected; predefined escapes are handled within bounded attributes.
pub fn inventory_osm(bytes: &[u8]) -> Result<OsmInventory> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err(limit("OSM XML 字节预算超限。"));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| bad("OSM XML 须为 UTF-8。"))?;
    let mut reader = Reader::from_str(text);
    let mut root: Option<Attrs> = None;
    let mut ended = false;
    let mut declaration = false;
    let mut active: Option<Entity> = None;
    let mut all = BTreeMap::new();
    let mut bbox = None;
    let mut refs = 0;
    let mut tags = 0;
    loop {
        let event = reader.read_event().map_err(|_| bad("OSM XML 语法无效。"))?;
        match event {
            Event::Decl(d) => {
                let start = BytesStart::from_content(d.as_ref(), 3);
                let a = attrs(&start, &reader, &["version", "encoding", "standalone"])?;
                if a.get("standalone").is_some_and(|v| v != "yes" && v != "no") {
                    return Err(unsupported("XML standalone 声明无效。"));
                }
                if declaration
                    || root.is_some()
                    || d.version().map_err(|_| bad("XML 版本声明无效。"))?.as_ref() != "1.0"
                    || d.encoding()
                        .is_some_and(|e| e.map_or(true, |v| !v.eq_ignore_ascii_case("utf-8")))
                {
                    return Err(unsupported("仅支持可选的单个 UTF-8 XML 1.0 声明。"));
                }
                declaration = true;
            }
            Event::Start(e) => {
                if ended {
                    return Err(bad("OSM 根元素结束后存在内容。"));
                }
                if root.is_none() {
                    if e.name().as_ref() != "osm" {
                        return Err(unsupported("仅支持 OSM 0.6 map 根元素。"));
                    }
                    let a = attrs(
                        &e,
                        &reader,
                        &[
                            "version",
                            "generator",
                            "copyright",
                            "attribution",
                            "license",
                        ],
                    )?;
                    if req(&a, "version")? != "0.6" {
                        return Err(unsupported("OSM 版本不支持。"));
                    }
                    root = Some(a);
                } else {
                    if active.is_some() {
                        return Err(unsupported("OSM XML 超出支持的层级或子元素非自闭合。"));
                    }
                    let k = kind(e.name().as_ref())
                        .ok_or_else(|| unsupported("OSM 根元素的子元素不支持。"))?;
                    active = Some(entity(&e, &reader, k)?);
                }
            }
            Event::Empty(e) => {
                if root.is_none() || ended {
                    return Err(bad("OSM 根元素之外存在记录。"));
                }
                if let Some(owner) = active.as_mut() {
                    child(&e, &reader, owner, &mut refs, &mut tags)?;
                } else if e.name().as_ref() == "bounds" {
                    if bbox.is_some() || !all.is_empty() {
                        return Err(bad("重复或无序 OSM bounds。"));
                    }
                    bbox = Some(bounds(&e, &reader)?);
                } else {
                    let k = kind(e.name().as_ref())
                        .ok_or_else(|| unsupported("OSM 空记录类型不支持。"))?;
                    insert(entity(&e, &reader, k)?, &mut all)?;
                }
            }
            Event::End(e) => {
                if let Some(owner) = active.take() {
                    let name = match owner.kind {
                        ElementKind::Node => "node",
                        ElementKind::Way => "way",
                        ElementKind::Relation => "relation",
                    };
                    if e.name().as_ref() != name {
                        return Err(bad("OSM 元素结束不匹配。"));
                    }
                    insert(owner, &mut all)?;
                } else if root.is_some() && !ended && e.name().as_ref() == "osm" {
                    ended = true;
                } else {
                    return Err(bad("OSM 根元素结束不匹配。"));
                }
            }
            Event::Text(t) => {
                if t.as_ref()
                    .bytes()
                    .any(|b| !matches!(b, b' ' | b'\r' | b'\n' | b'\t'))
                {
                    return Err(unsupported("OSM XML 不支持文本内容。"));
                }
            }
            Event::Eof => break,
            _ => {
                return Err(unsupported(
                    "OSM XML 不支持 DTD、实体、CDATA、处理指令或其他结构。",
                ))
            }
        }
    }
    if active.is_some() || !ended {
        return Err(bad("OSM XML 根元素或记录未闭合。"));
    }
    let root = root.ok_or_else(|| bad("缺少 OSM XML 根元素。"))?;
    summarize(root, bbox, all)
}
fn summarize(
    root: Attrs,
    bbox: Option<BoundsE7>,
    all: BTreeMap<Key, Entity>,
) -> Result<OsmInventory> {
    let mut counts = InventoryCounts::default();
    let mut missing = vec![];
    let mut buildings = vec![];
    for e in all.values() {
        match e.kind {
            ElementKind::Node => counts.nodes += 1,
            ElementKind::Way => counts.ways += 1,
            ElementKind::Relation => counts.relations += 1,
        }
        if e.version.is_none() {
            counts.versions_missing += 1
        }
        let before = missing.len();
        let mut missing_ref = |i: usize, k: ElementKind, r: u64| {
            if !all.contains_key(&(k, r)) {
                missing.push(MissingReference {
                    owner_kind: e.kind,
                    owner_id: e.id.to_string(),
                    index_zero_based: i,
                    expected_kind: k,
                    referenced_id: r.to_string(),
                });
            }
        };
        for (i, &r) in e.refs.iter().enumerate() {
            missing_ref(i, ElementKind::Node, r)
        }
        for (i, (k, r, _)) in e.members.iter().enumerate() {
            missing_ref(i, *k, *r)
        }
        let direct = missing.len() - before;
        let b = e.tags.contains_key("building");
        let part = e.tags.contains_key("building:part");
        if b {
            counts.building_tagged += 1
        }
        if part {
            counts.building_part_tagged += 1
        }
        if !b && !part {
            continue;
        }
        counts.candidate_records += 1;
        match e.kind {
            ElementKind::Node => counts.candidate_nodes += 1,
            ElementKind::Way => counts.candidate_ways += 1,
            ElementKind::Relation => counts.candidate_relations += 1,
        }
        let height = e.tag("height");
        let levels = e.tag("building:levels");
        if height.is_some() {
            counts.height_tag_present += 1
        }
        if levels.is_some() {
            counts.levels_tag_present += 1
        }
        if height.is_some() && levels.is_some() {
            counts.height_and_levels_present += 1
        }
        if height.is_none() && levels.is_none() {
            counts.neither_height_nor_levels += 1
        }
        let min_height = e.tag("min_height");
        let min_level = e.tag("building:min_level");
        let roof_height = e.tag("roof:height");
        let roof_levels = e.tag("roof:levels");
        if min_height.is_some() {
            counts.min_height_tag_present += 1
        }
        if min_level.is_some() {
            counts.min_level_tag_present += 1
        }
        if roof_height.is_some() {
            counts.roof_height_tag_present += 1
        }
        if roof_levels.is_some() {
            counts.roof_levels_tag_present += 1
        }
        let node_bounds_evidence = if let Some(bounds) = bbox {
            let coords = match e.kind {
                ElementKind::Node => e.coord.map(|p| vec![p]),
                ElementKind::Way if !e.refs.is_empty() && direct == 0 => e
                    .refs
                    .iter()
                    .map(|r| all.get(&(ElementKind::Node, *r)).and_then(|n| n.coord))
                    .collect::<Option<Vec<_>>>(),
                _ => None,
            };
            match coords {
                Some(c) if c.iter().all(|&p| inside(p, bounds)) => {
                    NodeBoundsEvidence::AllReferencedNodesWithinDeclaredBounds
                }
                Some(_) => NodeBoundsEvidence::AtLeastOneReferencedNodeOutsideDeclaredBounds,
                None => NodeBoundsEvidence::Unknown,
            }
        } else {
            NodeBoundsEvidence::Unknown
        };
        buildings.push(BuildingRecord {
            kind: e.kind,
            id: e.id.to_string(),
            version: e.version,
            timestamp: e.timestamp.clone(),
            building: e.tag("building"),
            building_part: e.tag("building:part"),
            height,
            levels,
            min_height,
            min_level,
            roof_height,
            roof_levels,
            relation_type: e.tag("type"),
            layer: e.tag("layer"),
            node_refs: e.refs.iter().map(ToString::to_string).collect(),
            members: e
                .members
                .iter()
                .map(|(k, r, role)| OsmMember {
                    kind: *k,
                    id: r.to_string(),
                    role: role.clone(),
                })
                .collect(),
            node_coordinate_e7: e.coord,
            missing_direct_references: direct,
            closed_by_first_last_node_id: (e.kind == ElementKind::Way)
                .then(|| e.refs.len() > 1 && e.refs.first() == e.refs.last()),
            node_bounds_evidence,
        });
    }
    Ok(OsmInventory {
        osm_version: "0.6".into(),
        declared_attribution: root.get("attribution").cloned(),
        declared_license: root.get("license").cloned(),
        declared_bounds: bbox,
        counts,
        building_records: buildings,
        missing_references: missing,
        complete_aoi_verified: false,
        relation_geometry_reconstructed: false,
        height_semantics_verified: false,
        cad_geometry_generated: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const REAL: &[u8] =
        include_bytes!("../../benchmarks/wish/real-site-marseille/buildings-subset.osm");
    #[test]
    fn actual_osm_subset_inventory_and_missing_member() {
        let r = inventory_osm(REAL).unwrap();
        let c = &r.counts;
        assert_eq!((c.nodes, c.ways, c.relations), (273, 32, 1));
        assert_eq!(
            (
                c.candidate_records,
                c.candidate_ways,
                c.candidate_relations,
                c.candidate_nodes
            ),
            (32, 31, 1, 0)
        );
        assert_eq!(
            (
                c.height_tag_present,
                c.levels_tag_present,
                c.neither_height_nor_levels,
                c.building_part_tagged
            ),
            (1, 2, 29, 0)
        );
        assert_eq!(
            r.missing_references,
            vec![MissingReference {
                owner_kind: ElementKind::Relation,
                owner_id: "18259739".into(),
                index_zero_based: 0,
                expected_kind: ElementKind::Way,
                referenced_id: "1331659732".into()
            }]
        );
        assert_eq!(
            r.building_records
                .iter()
                .filter(|b| b.closed_by_first_last_node_id == Some(true))
                .count(),
            31
        );
        assert_eq!(
            r.building_records
                .iter()
                .filter(|b| b.node_bounds_evidence
                    == NodeBoundsEvidence::AllReferencedNodesWithinDeclaredBounds)
                .count(),
            19
        );
        assert_eq!(
            r.building_records
                .iter()
                .filter(|b| b.node_bounds_evidence
                    == NodeBoundsEvidence::AtLeastOneReferencedNodeOutsideDeclaredBounds)
                .count(),
            12
        );
        let m = r
            .building_records
            .iter()
            .find(|b| b.id == "5051212")
            .unwrap();
        assert_eq!(m.version, Some(26));
        assert_eq!(m.node_refs.len(), 36);
        assert_eq!(m.node_refs.first(), m.node_refs.last());
        assert_eq!(m.height.as_deref(), Some("56"));
        assert_eq!(m.layer.as_deref(), Some("1"));
        assert_eq!(m.levels, None);
        assert_eq!(m.min_height, None);
        assert!(
            !r.complete_aoi_verified
                && !r.relation_geometry_reconstructed
                && !r.height_semantics_verified
                && !r.cad_geometry_generated
        );
    }
    #[test]
    fn typed_ids_raw_tags_and_missing_versions_are_not_fabricated() {
        let xml=br#"<osm version="0.6"><bounds minlat="-1" minlon="-2" maxlat="1" maxlon="2"/>
          <node id="1" lat="0.0000001" lon="-1.2000000"><tag k="building" v="yes"/></node>
          <node id="2" version="1" lat="2" lon="0"/>
          <way id="1" version="2"><nd ref="1"/><nd ref="2"/><tag k="building:part" v="yes"/><tag k="height" v="3 &amp; 4"/></way>
          <way id="2"><nd ref="9"/><tag k="building" v="no"/></way>
          <relation id="3"><member type="way" ref="1" role="outer"/><member type="relation" ref="4" role=""/>
          <member type="node" ref="9" role=""/><tag k="building" v="yes"/><tag k="building:levels" v="2"/></relation></osm>"#;
        let r = inventory_osm(xml).unwrap();
        assert_eq!(
            (
                r.counts.nodes,
                r.counts.ways,
                r.counts.relations,
                r.counts.versions_missing
            ),
            (2, 2, 1, 3)
        );
        assert_eq!(
            (
                r.counts.building_tagged,
                r.counts.building_part_tagged,
                r.counts.candidate_records
            ),
            (3, 1, 4)
        );
        assert_eq!(
            (
                r.counts.height_tag_present,
                r.counts.levels_tag_present,
                r.counts.neither_height_nor_levels
            ),
            (1, 1, 2)
        );
        let b = r
            .building_records
            .iter()
            .find(|x| x.kind == ElementKind::Way && x.id == "1")
            .unwrap();
        assert_eq!(b.height.as_deref(), Some("3 & 4"));
        assert_eq!(
            b.node_bounds_evidence,
            NodeBoundsEvidence::AtLeastOneReferencedNodeOutsideDeclaredBounds
        );
        let b = r
            .building_records
            .iter()
            .find(|x| x.kind == ElementKind::Node)
            .unwrap();
        assert_eq!(b.node_coordinate_e7, Some([-12_000_000, 1]));
        assert_eq!(b.version, None);
        assert_eq!(r.missing_references.len(), 3);
        assert!(r
            .missing_references
            .iter()
            .any(|g| g.owner_kind == ElementKind::Relation
                && g.expected_kind == ElementKind::Relation));
        assert!(r
            .missing_references
            .iter()
            .any(|g| g.owner_kind == ElementKind::Way && g.expected_kind == ElementKind::Node));
    }
    #[test]
    fn strict_structure_and_external_features_refuse() {
        for xml in [
            "<!DOCTYPE osm><osm version='0.6'/>",
            "<osm version='0.6'><?unknown test?></osm>",
            "<osm version='0.6'><![CDATA[text]]></osm>",
            "<osm version='0.6'>&amp;</osm>",
            "<osm version='0.6'><node id='1' lat='0' lon='0'><tag k='building' v='&unknown;'/></node></osm>",
            "<osmChange version='0.6'></osmChange>",
            "<osm version='0.5'></osm>",
            "<osm version='0.6'><way id='1'><node id='2' lat='0' lon='0'/></way></osm>",
            "<osm version='0.6'><node id='1' lat='0' lon='0'><nd ref='2'/></node></osm>",
            "<osm version='0.6'><way id='1'><tag k='building' v='yes'><tag k='a' v='b'/></tag></way></osm>",
            "<osm version='0.6'><way id='1'><tag k='building' v='yes'/><tag k='building' v='no'/></way></osm>",
            "<osm version='0.6'><node id='1' id='2' lat='0' lon='0'/></osm>",
            "<osm version='0.6'><way id='1'/><way id='1'/></osm>",
            "<osm version='0.6'><way id='1'></osm>",
            "<osm version='0.6'></osm><osm version='0.6'></osm>",
        ]{assert!(inventory_osm(xml.as_bytes()).is_err(),"{xml}")}
    }
    #[test]
    fn invalid_numeric_and_budget_evidence_refuses() {
        for xml in [
            "<osm version='0.6'><node id='01' lat='0' lon='0'/></osm>",
            "<osm version='0.6'><node id='1' lat='91' lon='0'/></osm>",
            "<osm version='0.6'><node id='1' lat='0' lon='181'/></osm>",
            "<osm version='0.6'><node id='1' lat='0.00000001' lon='0'/></osm>",
            "<osm version='0.6'><node id='1' lat='NaN' lon='0'/></osm>",
            "<osm version='0.6'><node id='1' version='0' lat='0' lon='0'/></osm>",
            "<osm version='0.6'><node id='1' timestamp='2025-02-29T01:02:03Z' lat='0' lon='0'/></osm>",
            "<osm version='0.6'><bounds minlat='0' maxlat='1' minlon='179' maxlon='-179'/></osm>",
        ]{assert!(inventory_osm(xml.as_bytes()).is_err(),"{xml}")}
        let too_big = vec![b' '; MAX_BYTES + 1];
        assert_eq!(
            inventory_osm(&too_big).unwrap_err().code,
            ErrorCode::LimitExceeded
        );
        let many_refs = format!(
            "<osm version='0.6'><way id='1'>{}</way></osm>",
            "<nd ref='1'/>".repeat(MAX_ENTITY_REFS + 1)
        );
        assert_eq!(
            inventory_osm(many_refs.as_bytes()).unwrap_err().code,
            ErrorCode::LimitExceeded
        );
    }
}
