//! Bounded *caller-supplied* site evidence arithmetic. Not an OSM client,
//! CRS transformer, polygon repairer, B-Rep generator, or CAD write permit.
//! Coordinates must already be approved local integral millimetres.
use crate::types::{ErrorCode, Fault, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MAX_FEATURES: usize = 500;
const MAX_HOLES: usize = 64;
const MAX_RING_POINTS: usize = 256;
const MAX_COORD_MM: i64 = 2_000_000;
const MAX_SPAN_MM: i64 = 2_000_000;
const MAX_HEIGHT_MM: u64 = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Synthetic,
    CallerSuppliedOsm,
}

/// This records a caller declaration, not an independently verified download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteSource {
    pub kind: SourceKind,
    pub dataset_ref: String,
    pub declared_sha256: Option<String>,
    pub license: Option<String>,
    pub local_chart_ref: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FootprintMm {
    pub outer: Vec<[i64; 2]>,
    pub holes: Vec<Vec<[i64; 2]>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FeatureRole {
    Outline,
    Part { outline_id: String },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeightTags {
    pub height: Option<String>,
    pub min_height: Option<String>,
    pub levels: Option<String>,
    pub min_level: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureEvidence {
    /// Dataset-qualified caller ID; never an allocated kernel body ID.
    pub id: String,
    pub role: FeatureRole,
    pub footprint: FootprintMm,
    pub tags: HeightTags,
    /// Explicit evidence of ground-relative bottom=0, not absolute elevation.
    pub base_at_ground_explicit: bool,
}

/// Presence represents a trusted caller's approval of this estimation rule
/// including flat-roof simplification, not consent inferred from raw tags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovedLevelEstimate {
    pub millimetres_per_level: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteEvidence {
    pub source: SiteSource,
    pub features: Vec<FeatureEvidence>,
    pub approved_level_estimate: Option<ApprovedLevelEstimate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeightBasis {
    MappedTag,
    EstimatedFromLevels,
    ExplicitGroundRelativeZero,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeightSummary {
    pub bottom_mm: u64,
    pub top_mm: u64,
    pub bottom_basis: HeightBasis,
    pub top_basis: HeightBasis,
}
impl HeightSummary {
    pub fn uses_estimate(&self) -> bool {
        self.bottom_basis == HeightBasis::EstimatedFromLevels
            || self.top_basis == HeightBasis::EstimatedFromLevels
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FeatureDisposition {
    Ready {
        height: HeightSummary,
        volume_mm3: u128,
    },
    NeedsEvidence {
        reason: String,
    },
    Unsupported {
        reason: String,
    },
    Conflict {
        reason: String,
    },
    OutlineSuppressed {
        part_ids: Vec<String>,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureSummary {
    pub evidence: FeatureEvidence,
    pub area_mm2: Option<u64>,
    pub disposition: FeatureDisposition,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteSummary {
    pub source: SiteSource,
    pub approved_level_estimate: Option<ApprovedLevelEstimate>,
    pub features: Vec<FeatureSummary>,
    /// Only the admitted, nonduplicated subset, never a complete-site estimate
    /// when complete is false. Exact integer square/cubic millimetres.
    pub total_ready_area_mm2: u64,
    pub total_ready_volume_mm3: u128,
    pub complete: bool,
    /// Heights are ground-relative; this module does not establish elevation.
    pub absolute_ground_elevation_known: bool,
}

fn fail(code: ErrorCode, message: &str) -> Fault {
    Fault::new(code, message)
}
fn valid_text(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
fn needs(s: &str) -> FeatureDisposition {
    FeatureDisposition::NeedsEvidence { reason: s.into() }
}
fn unsupported(s: &str) -> FeatureDisposition {
    FeatureDisposition::Unsupported { reason: s.into() }
}
fn conflict(s: &str) -> FeatureDisposition {
    FeatureDisposition::Conflict { reason: s.into() }
}

fn mark_needs(row: &mut FeatureSummary, reason: &str) {
    if !matches!(
        row.disposition,
        FeatureDisposition::Unsupported { .. } | FeatureDisposition::Conflict { .. }
    ) {
        row.disposition = needs(reason);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect {
    lo: [i64; 2],
    hi: [i64; 2],
}
impl Rect {
    fn area(self) -> u64 {
        // Bounds checked before constructing Rect; maximum 4e12 mm2.
        ((self.hi[0] - self.lo[0]) as u64) * ((self.hi[1] - self.lo[1]) as u64)
    }
    fn contains(self, b: Self, strict: bool) -> bool {
        (0..2).all(|k| {
            if strict {
                self.lo[k] < b.lo[k] && b.hi[k] < self.hi[k]
            } else {
                self.lo[k] <= b.lo[k] && b.hi[k] <= self.hi[k]
            }
        })
    }
    fn overlap(self, b: Self) -> bool {
        (0..2).all(|k| self.lo[k] < b.hi[k] && b.lo[k] < self.hi[k])
    }
    fn touches_or_overlap(self, b: Self) -> bool {
        (0..2).all(|k| self.lo[k] <= b.hi[k] && b.lo[k] <= self.hi[k])
    }
}
fn rect(r: &[[i64; 2]]) -> std::result::Result<Rect, FeatureDisposition> {
    if r.len() != 5 {
        return Err(unsupported("仅支持四边闭合轴向矩形，未证明其他轮廓。"));
    }
    if r[0] != r[4] {
        return Err(conflict("轮廓没有按原始端点精确闭合。"));
    }
    if r.iter()
        .flatten()
        .any(|&x| !(-MAX_COORD_MM..=MAX_COORD_MM).contains(&x))
    {
        return Err(unsupported("轮廓超出局部坐标证据范围。"));
    }
    let mut lo = r[0];
    let mut hi = r[0];
    let mut seen = BTreeSet::new();
    for i in 0..4 {
        let p = r[i];
        let q = r[i + 1];
        if !seen.insert(p) || (p[0] == q[0]) == (p[1] == q[1]) {
            return Err(unsupported("非轴向矩形或退化边。"));
        }
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if (0..2).any(|k| hi[k] <= lo[k] || hi[k] - lo[k] > MAX_SPAN_MM) {
        return Err(unsupported("轮廓尺寸超出支持范围。"));
    }
    if seen
        .iter()
        .any(|p| (0..2).any(|k| p[k] != lo[k] && p[k] != hi[k]))
    {
        return Err(unsupported("轮廓不是完整矩形。"));
    }
    Ok(Rect { lo, hi })
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct RectFootprint {
    outer: Rect,
    holes: Vec<Rect>,
    area: u64,
}
fn footprint(f: &FootprintMm) -> std::result::Result<RectFootprint, FeatureDisposition> {
    let outer = rect(&f.outer)?;
    let mut holes = Vec::<Rect>::new();
    let mut area = outer.area();
    for h in &f.holes {
        let h = rect(h)?;
        if !outer.contains(h, true) || holes.iter().any(|p| p.touches_or_overlap(h)) {
            return Err(conflict("洞口接触、相交、嵌套或不严格位于外环内。"));
        }
        area = area
            .checked_sub(h.area())
            .ok_or_else(|| conflict("洞口面积超出外环。"))?;
        holes.push(h);
    }
    holes.sort_by_key(|r| (r.lo, r.hi));
    Ok(RectFootprint { outer, holes, area })
}

/// Strict decimal length with known units. No approximate ranges, comma,
/// exponent, implicit feet/inches, or fractional-mm quantization.
fn length_mm(raw: &str) -> Option<u64> {
    let raw = raw.trim();
    let (number, num, den) = if let Some(s) = raw.strip_suffix("mm") {
        (s, 1_u128, 1_u128)
    } else if let Some(s) = raw.strip_suffix("cm") {
        (s, 10, 1)
    } else if let Some(s) = raw.strip_suffix("ft") {
        (s, 1524, 5)
    } else if let Some(s) = raw.strip_suffix('m') {
        (s, 1000, 1)
    } else {
        (raw, 1000, 1)
    };
    let number = number.trim();
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
        || fraction.len() > 9
        || (number.contains('.') && fraction.is_empty())
    {
        return None;
    }
    let scale = 10_u128.pow(fraction.len() as u32);
    let integer = whole.parse::<u128>().ok()?;
    let fractional = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<u128>().ok()?
    };
    let numerator = integer
        .checked_mul(scale)?
        .checked_add(fractional)?
        .checked_mul(num)?;
    let denominator = scale.checked_mul(den)?;
    if numerator % denominator != 0 {
        return None;
    }
    let mm = u64::try_from(numerator / denominator).ok()?;
    (mm <= MAX_HEIGHT_MM).then_some(mm)
}
fn level(raw: &str) -> Option<u64> {
    let raw = raw.trim();
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = raw.parse::<u64>().ok()?;
    (n <= 500).then_some(n)
}
fn optional_tag<T>(
    raw: &Option<String>,
    parse: impl Fn(&str) -> Option<T>,
    reason: &str,
) -> std::result::Result<Option<T>, FeatureDisposition> {
    raw.as_deref()
        .map(|r| parse(r).ok_or_else(|| conflict(reason)))
        .transpose()
}
fn height(
    feature: &FeatureEvidence,
    policy: Option<&ApprovedLevelEstimate>,
) -> std::result::Result<HeightSummary, FeatureDisposition> {
    let t = &feature.tags;
    let top = optional_tag(&t.height, length_mm, "顶高标签不符合严格单位、数值或范围。")?;
    let bottom = optional_tag(
        &t.min_height,
        length_mm,
        "底高标签不符合严格单位、数值或范围。",
    )?;
    let levels = optional_tag(&t.levels, level, "楼层数无法按明确整数解释。")?;
    let minlevel = optional_tag(&t.min_level, level, "跳过楼层数无法按明确整数解释。")?;
    if levels == Some(0) || top == Some(0) || levels.zip(minlevel).is_some_and(|(a, b)| a <= b) {
        return Err(conflict("高度或楼层区间无效。"));
    }
    if feature.base_at_ground_explicit
        && (bottom.is_some_and(|b| b != 0) || minlevel.is_some_and(|m| m != 0))
    {
        return Err(conflict("明确落地证据与架空底高冲突。"));
    }
    if bottom
        .zip(minlevel)
        .is_some_and(|(b, m)| (b == 0) != (m == 0))
    {
        return Err(conflict("底高与跳过楼层的落地语义冲突。"));
    }
    let estimate = |n: u64| -> std::result::Result<u64, FeatureDisposition> {
        let p = policy.ok_or_else(|| needs("楼层数需明确批准的层高估算规则。"))?;
        n.checked_mul(p.millimetres_per_level)
            .filter(|&h| h <= MAX_HEIGHT_MM)
            .ok_or_else(|| conflict("估算高度超出范围。"))
    };
    let (top_mm, top_basis) = match (top, levels) {
        (Some(h), _) => (h, HeightBasis::MappedTag),
        (None, Some(n)) => (estimate(n)?, HeightBasis::EstimatedFromLevels),
        _ => return Err(needs("缺少顶高或可估算的楼层数。")),
    };
    let (bottom_mm, bottom_basis) = match (bottom, minlevel, feature.base_at_ground_explicit) {
        (Some(h), _, _) => (h, HeightBasis::MappedTag),
        (None, Some(n), _) => (estimate(n)?, HeightBasis::EstimatedFromLevels),
        (None, None, true) => (0, HeightBasis::ExplicitGroundRelativeZero),
        _ => return Err(needs("缺少明确相对底高；不能假定架空建筑落地。")),
    };
    if top_mm <= bottom_mm {
        return Err(conflict("顶高必须大于底高。"));
    }
    Ok(HeightSummary {
        bottom_mm,
        top_mm,
        bottom_basis,
        top_basis,
    })
}

fn valid_source(source: &SiteSource) -> bool {
    let digest_ok = source
        .declared_sha256
        .as_ref()
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    valid_text(&source.dataset_ref, 1024)
        && valid_text(&source.local_chart_ref, 1024)
        && source.declared_sha256.as_ref().map_or(true, |_| digest_ok)
        && source.license.as_ref().map_or(true, |s| valid_text(s, 256))
        && (source.kind != SourceKind::CallerSuppliedOsm
            || digest_ok && source.license.as_deref() == Some("ODbL-1.0"))
}
fn valid_feature(f: &FeatureEvidence) -> bool {
    valid_text(&f.id, 256)
        && match &f.role {
            FeatureRole::Outline => true,
            FeatureRole::Part { outline_id } => valid_text(outline_id, 256),
        }
        && [
            &f.tags.height,
            &f.tags.min_height,
            &f.tags.levels,
            &f.tags.min_level,
        ]
        .iter()
        .all(|s| {
            s.as_ref()
                .map_or(true, |v| v.len() <= 128 && !v.chars().any(char::is_control))
        })
}

/// A partition proof for projected footprints only. Exact identical single
/// part (including holes) or full hole-free rectangle tiling, without
/// positive-area overlaps. No union, trimming or general polygon kernel.
fn covers(parent: &RectFootprint, parts: &[&RectFootprint]) -> bool {
    if let [child] = parts {
        return *child == parent;
    }
    if !parent.holes.is_empty()
        || parts
            .iter()
            .any(|p| !p.holes.is_empty() || !parent.outer.contains(p.outer, false))
    {
        return false;
    }
    if parts
        .iter()
        .enumerate()
        .any(|(i, p)| parts[..i].iter().any(|q| q.outer.overlap(p.outer)))
    {
        return false;
    }
    parts.iter().map(|p| p.area as u128).sum::<u128>() == parent.area as u128
}

/// Summarize the caller's bounded evidence; per-feature failures are retained
/// explicitly and no overlapping or unresolved family is counted as ready.
pub fn summarize_site(input: &SiteEvidence) -> Result<SiteSummary> {
    if !valid_source(&input.source) {
        return Err(fail(ErrorCode::InvalidIntent, "来源或局部坐标证据无效。"));
    }
    if input.features.is_empty() || input.features.len() > MAX_FEATURES {
        return Err(fail(ErrorCode::LimitExceeded, "场地证据要素数量超限。"));
    }
    if input
        .approved_level_estimate
        .as_ref()
        .is_some_and(|p| p.millimetres_per_level == 0 || p.millimetres_per_level > MAX_HEIGHT_MM)
    {
        return Err(fail(ErrorCode::InvalidIntent, "批准的层高规则无效。"));
    }
    let mut ids = BTreeMap::new();
    for (i, f) in input.features.iter().enumerate() {
        if !valid_feature(f) || ids.insert(f.id.as_str(), i).is_some() {
            return Err(fail(
                ErrorCode::InvalidIntent,
                "来源要素 ID 重复或字段无效。",
            ));
        }
        if f.footprint.holes.len() > MAX_HOLES
            || f.footprint.outer.len() > MAX_RING_POINTS
            || f.footprint.holes.iter().any(|h| h.len() > MAX_RING_POINTS)
        {
            return Err(fail(ErrorCode::LimitExceeded, "轮廓证据预算超限。"));
        }
    }
    let shapes: Vec<_> = input
        .features
        .iter()
        .map(|f| footprint(&f.footprint))
        .collect();
    // Assert the complete admitted coordinate envelope, not just each ring.
    // Unsupported features remain reported separately rather than clipped.
    let mut lo = [i64::MAX; 2];
    let mut hi = [i64::MIN; 2];
    for shape in shapes.iter().filter_map(|s| s.as_ref().ok()) {
        for k in 0..2 {
            lo[k] = lo[k].min(shape.outer.lo[k]);
            hi[k] = hi[k].max(shape.outer.hi[k]);
        }
    }
    if (0..2).any(|k| lo[k] <= hi[k] && hi[k] - lo[k] > MAX_SPAN_MM) {
        return Err(fail(
            ErrorCode::LimitExceeded,
            "场地范围超出局部证据跨度上限。",
        ));
    }
    let mut out = Vec::with_capacity(input.features.len());
    for (f, s) in input.features.iter().zip(&shapes) {
        let (area_mm2, disposition) = match s {
            Err(e) => (None, e.clone()),
            Ok(p) => (
                Some(p.area),
                match height(f, input.approved_level_estimate.as_ref()) {
                    Ok(h) => FeatureDisposition::Ready {
                        volume_mm3: p.area as u128 * (h.top_mm - h.bottom_mm) as u128,
                        height: h,
                    },
                    Err(e) => e,
                },
            ),
        };
        out.push(FeatureSummary {
            evidence: f.clone(),
            area_mm2,
            disposition,
        });
    }
    let mut family = BTreeMap::<usize, Vec<usize>>::new();
    for (i, f) in input.features.iter().enumerate() {
        if let FeatureRole::Part { outline_id } = &f.role {
            match ids.get(outline_id.as_str()).copied() {
                Some(parent) if matches!(input.features[parent].role, FeatureRole::Outline) => {
                    family.entry(parent).or_default().push(i)
                }
                _ => mark_needs(&mut out[i], "部件缺少明确、唯一的母建筑轮廓。"),
            }
        }
    }
    for (&parent, children) in &family {
        let ok = shapes[parent]
            .as_ref()
            .ok()
            .zip(
                children
                    .iter()
                    .map(|&i| shapes[i].as_ref().ok())
                    .collect::<Option<Vec<_>>>(),
            )
            .is_some_and(|(p, c)| covers(p, &c));
        if ok {
            out[parent].disposition = FeatureDisposition::OutlineSuppressed {
                part_ids: children
                    .iter()
                    .map(|&i| input.features[i].id.clone())
                    .collect(),
            };
        } else {
            mark_needs(
                &mut out[parent],
                "母建筑与部件覆盖关系尚未得到证明，不能重复统计。",
            );
            for &i in children {
                mark_needs(
                    &mut out[i],
                    "母建筑与部件覆盖关系尚未得到证明，不能重复统计。",
                )
            }
        }
    }
    // Disallow any positive projected overlap between distinct outline
    // families. Conservative for courtyards/stacked bodies; no spatial
    // subtraction or guessed building relationships.
    let roots: Vec<_> = input
        .features
        .iter()
        .enumerate()
        .filter_map(|(i, f)| matches!(f.role, FeatureRole::Outline).then_some(i))
        .collect();
    for (k, &i) in roots.iter().enumerate() {
        for &j in &roots[..k] {
            if shapes[i]
                .as_ref()
                .ok()
                .zip(shapes[j].as_ref().ok())
                .is_some_and(|(a, b)| a.outer.overlap(b.outer))
            {
                for p in [i, j] {
                    mark_needs(&mut out[p], "不同建筑范围可能重叠，需补充关系证据。");
                    if let Some(children) = family.get(&p) {
                        for &q in children {
                            mark_needs(&mut out[q], "不同建筑范围可能重叠，需补充关系证据。")
                        }
                    }
                }
            }
        }
    }
    let mut total_ready_area_mm2 = 0_u64;
    let mut total_ready_volume_mm3 = 0_u128;
    for f in &out {
        if let FeatureDisposition::Ready { volume_mm3, .. } = &f.disposition {
            total_ready_area_mm2 = total_ready_area_mm2
                .checked_add(f.area_mm2.unwrap())
                .ok_or_else(|| fail(ErrorCode::LimitExceeded, "面积超限。"))?;
            total_ready_volume_mm3 = total_ready_volume_mm3
                .checked_add(*volume_mm3)
                .ok_or_else(|| fail(ErrorCode::LimitExceeded, "体积超限。"))?;
        }
    }
    let complete = out.iter().all(|f| {
        matches!(
            f.disposition,
            FeatureDisposition::Ready { .. } | FeatureDisposition::OutlineSuppressed { .. }
        )
    });
    Ok(SiteSummary {
        source: input.source.clone(),
        approved_level_estimate: input.approved_level_estimate.clone(),
        features: out,
        total_ready_area_mm2,
        total_ready_volume_mm3,
        complete,
        absolute_ground_elevation_known: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(a: [i64; 2], b: [i64; 2]) -> Vec<[i64; 2]> {
        vec![a, [b[0], a[1]], b, [a[0], b[1]], a]
    }
    fn feature(id: &str, a: [i64; 2], b: [i64; 2]) -> FeatureEvidence {
        FeatureEvidence {
            id: id.into(),
            role: FeatureRole::Outline,
            footprint: FootprintMm {
                outer: ring(a, b),
                holes: vec![],
            },
            tags: HeightTags {
                height: Some("5".into()),
                ..Default::default()
            },
            base_at_ground_explicit: true,
        }
    }
    fn input(features: Vec<FeatureEvidence>) -> SiteEvidence {
        SiteEvidence {
            source: SiteSource {
                kind: SourceKind::Synthetic,
                dataset_ref: "synthetic-control".into(),
                declared_sha256: None,
                license: None,
                local_chart_ref: "fictional local integral mm".into(),
            },
            features,
            approved_level_estimate: None,
        }
    }
    fn ready(row: &FeatureSummary) -> (&HeightSummary, u128) {
        let FeatureDisposition::Ready { height, volume_mm3 } = &row.disposition else {
            panic!("{:?}", row.disposition)
        };
        (height, *volume_mm3)
    }

    #[test]
    fn synthetic_fixture_elevated_and_courtyard_exact_arithmetic() {
        // Same authored rectangles as the committed synthetic-wish fixture,
        // translated to another nonoverlapping local region for one summary.
        let mut elevated = feature("elevated", [0, 0], [10_000, 6_000]);
        elevated.base_at_ground_explicit = false;
        elevated.tags.height = Some("12 m".into());
        elevated.tags.min_height = Some("300 cm".into());
        let mut courtyard = feature("courtyard", [20_000, 0], [40_000, 10_000]);
        courtyard
            .footprint
            .holes
            .push(ring([27_000, 3_000], [33_000, 7_000]));
        let r = summarize_site(&input(vec![elevated, courtyard])).unwrap();
        assert!(r.complete);
        assert!(!r.absolute_ground_elevation_known);
        assert_eq!(r.features[0].area_mm2, Some(60_000_000));
        let (h, v) = ready(&r.features[0]);
        assert_eq!((h.bottom_mm, h.top_mm, v), (3000, 12_000, 540_000_000_000));
        assert_eq!(h.bottom_basis, HeightBasis::MappedTag);
        assert_eq!(r.features[1].area_mm2, Some(176_000_000));
        assert_eq!(ready(&r.features[1]).1, 880_000_000_000);
        assert_eq!(r.total_ready_area_mm2, 236_000_000);
        assert_eq!(r.total_ready_volume_mm3, 1_420_000_000_000);
    }

    #[test]
    fn only_explicit_estimation_and_bottom_evidence_can_produce_height() {
        let mut f = feature("levels", [0, 0], [4_000, 5_000]);
        f.tags.height = None;
        f.tags.levels = Some("4".into());
        let mut i = input(vec![f]);
        let r = summarize_site(&i).unwrap();
        assert!(!r.complete);
        assert_eq!(r.total_ready_volume_mm3, 0);
        assert!(matches!(
            r.features[0].disposition,
            FeatureDisposition::NeedsEvidence { .. }
        ));
        i.approved_level_estimate = Some(ApprovedLevelEstimate {
            millimetres_per_level: 3000,
        });
        let r = summarize_site(&i).unwrap();
        let (h, v) = ready(&r.features[0]);
        assert!(h.uses_estimate());
        assert_eq!((h.top_mm, v), (12_000, 240_000_000_000));
        assert!(r.features[0].evidence.tags.height.is_none());
        // Subtract skipped levels, not add them to the total.
        i.features[0].tags.min_level = Some("1".into());
        i.features[0].base_at_ground_explicit = false;
        let r = summarize_site(&i).unwrap();
        let (h, v) = ready(&r.features[0]);
        assert_eq!((h.bottom_mm, h.top_mm, v), (3000, 12_000, 180_000_000_000));
        i.features[0].tags.levels = None;
        i.features[0].tags.min_level = None;
        assert!(matches!(
            summarize_site(&i).unwrap().features[0].disposition,
            FeatureDisposition::NeedsEvidence { .. }
        ));
        i.features[0].tags.height = Some("12".into());
        assert!(matches!(
            summarize_site(&i).unwrap().features[0].disposition,
            FeatureDisposition::NeedsEvidence { .. }
        ));
    }

    #[test]
    fn strict_units_conflicts_and_top_bottom() {
        assert_eq!(length_mm("5 ft"), Some(1524));
        assert_eq!(length_mm("1 ft"), None);
        assert_eq!(length_mm("12.125m"), Some(12_125));
        assert_eq!(length_mm("0 mm"), Some(0));
        for x in [
            "12-14", "12.0001m", "NaN", "1e3", "-3", "1;2", "1 yd", "", "9999999m",
        ] {
            assert_eq!(length_mm(x), None, "{x}")
        }
        let mut f = feature("height", [0, 0], [1000, 1000]);
        f.tags.height = Some("3".into());
        f.tags.min_height = Some("4".into());
        f.base_at_ground_explicit = false;
        let r = summarize_site(&input(vec![f.clone()])).unwrap();
        assert!(matches!(
            r.features[0].disposition,
            FeatureDisposition::Conflict { .. }
        ));
        f.tags.height = Some("12".into());
        f.tags.levels = Some("four".into());
        assert!(matches!(
            summarize_site(&input(vec![f])).unwrap().features[0].disposition,
            FeatureDisposition::Conflict { .. }
        ));
    }

    #[test]
    fn only_exact_complete_part_tiling_suppresses_outline() {
        let parent = feature("outline", [0, 0], [10_000, 6_000]);
        let mut a = feature("part-a", [0, 0], [4000, 6000]);
        a.role = FeatureRole::Part {
            outline_id: "outline".into(),
        };
        let mut b = feature("part-b", [4000, 0], [10_000, 6000]);
        b.role = a.role.clone();
        b.tags.height = Some("7".into());
        let r = summarize_site(&input(vec![parent.clone(), a.clone(), b.clone()])).unwrap();
        assert!(r.complete);
        assert!(
            matches!(&r.features[0].disposition,FeatureDisposition::OutlineSuppressed{part_ids} if part_ids==&["part-a","part-b"])
        );
        assert_eq!(r.total_ready_area_mm2, 60_000_000);
        assert_eq!(r.total_ready_volume_mm3, 372_000_000_000);
        let r = summarize_site(&input(vec![parent.clone(), a.clone()])).unwrap();
        assert!(!r.complete);
        assert_eq!(r.total_ready_volume_mm3, 0);
        b.footprint.outer = ring([3000, 0], [9000, 6000]); // overlap + gap, same summed area
        let r = summarize_site(&input(vec![parent, a, b])).unwrap();
        assert!(!r.complete);
        assert_eq!(r.total_ready_area_mm2, 0);
    }

    #[test]
    fn unsupported_boundaries_and_conflicting_holes_never_become_geometry() {
        let mut a = feature("triangle", [0, 0], [1000, 1000]);
        a.footprint.outer = vec![[0, 0], [1000, 0], [0, 1000], [0, 0]];
        let mut b = feature("touching-hole", [2000, 0], [4000, 2000]);
        b.footprint.holes.push(ring([2000, 100], [3000, 1000]));
        let mut c = feature("orphan", [5000, 0], [6000, 1000]);
        c.role = FeatureRole::Part {
            outline_id: "absent".into(),
        };
        let r = summarize_site(&input(vec![a, b, c])).unwrap();
        assert!(!r.complete);
        assert_eq!(r.total_ready_area_mm2, 0);
        assert!(matches!(
            r.features[0].disposition,
            FeatureDisposition::Unsupported { .. }
        ));
        assert!(matches!(
            r.features[1].disposition,
            FeatureDisposition::Conflict { .. }
        ));
        assert!(matches!(
            r.features[2].disposition,
            FeatureDisposition::NeedsEvidence { .. }
        ));
        let a = feature("a", [0, 0], [1000, 1000]);
        let b = feature("b", [500, 500], [1500, 1500]);
        let r = summarize_site(&input(vec![a, b])).unwrap();
        assert!(!r.complete);
        assert_eq!(r.total_ready_volume_mm3, 0);
    }
    #[test]
    fn source_and_id_validation_requires_caller_provenance_without_claiming_verified_osm() {
        let f = feature("a", [0, 0], [1000, 1000]);
        let mut i = input(vec![f.clone(), f.clone()]);
        assert_eq!(
            summarize_site(&i).unwrap_err().code,
            ErrorCode::InvalidIntent
        );
        i.features.pop();
        i.source.kind = SourceKind::CallerSuppliedOsm;
        assert_eq!(
            summarize_site(&i).unwrap_err().code,
            ErrorCode::InvalidIntent
        );
        // The declaration is preserved, not independently verified.
        i.source.declared_sha256 = Some("a".repeat(64));
        i.source.license = Some("ODbL-1.0".into());
        let r = summarize_site(&i).unwrap();
        assert_eq!(r.source, i.source);
        assert!(!r.absolute_ground_elevation_known);
    }
}
