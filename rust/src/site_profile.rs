//! Read-only, narrow dyadic ring evidence admission. No GIS transformation,
//! polygon repair, B-Rep, allocator, host execution or ground inference.
use crate::types::{ErrorCode, Fault, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_BYTES: usize = 512 * 1024;
const MAX_VERTICES: usize = 256;
const FIXED: i128 = 1_i128 << 40;
const GRID_IN_FIXED: i128 = FIXED / 1024;
const MAX_LOCAL_M: f64 = 2000.;
const MAX_PROJECTED_M: f64 = 100_000_000.;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalGrid {
    Fine1Over1024M,
    Coarse125Mm,
}
/// Caller declares the *supplied data scope*, not completeness of the real
/// building or absence of unmapped parts. This is not a trust credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConceptualScope {
    pub grid: LocalGrid,
    pub source_ring_count: u32,
    pub reported_part_count: u32,
    pub source_geometry_complete: bool,
}

/// A candidate-only flat envelope profile with ordered dyadic metre points.
/// The closing point is implicit; a binder must connect last to first.
/// No Deserialize: derive fresh from source evidence, not proposal JSON.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConceptualPrismProposal {
    pub source_way_id: String,
    pub source_node_ids: Vec<String>,
    pub vertices_m: Vec<[f64; 2]>,
    pub reported_height_m: f64,
    pub max_quantization_error_m: f64,
    pub projected_area_m2: f64,
    pub quantized_area_m2: f64,
    pub conceptual_origin_z_m: f64,
    pub ground_elevation_known: bool,
    pub execution_authorized: bool,
    pub declared_raw_sha256: String,
    pub declared_building_subset_sha256: String,
}

#[derive(Deserialize)]
struct Wire {
    schema: String,
    extrusion_admitted: bool,
    actual_cad_verified: bool,
    attribution: String,
    copyright: String,
    license: String,
    source: Source,
    projection: Projection,
    height: Height,
    vertices: Vec<SourceVertex>,
    alternative_1_1024m: Option<Alternative>,
}
#[derive(Deserialize)]
struct Source {
    way_id: String,
    way_version: String,
    raw_sha256: String,
    building_subset_sha256: String,
    closing_node_id: String,
}
#[derive(Deserialize)]
struct Projection {
    library_version: String,
    source_crs: String,
    target_crs: String,
    axis_order_input: String,
    origin_lon_lat_deg: [String; 2],
    origin_projected_m: [f64; 2],
    projection_not_survey_accuracy: bool,
}
#[derive(Deserialize)]
struct Height {
    mapped_tag_m: f64,
    source_tag: String,
    ground_elevation_known: bool,
    base_relative_height_known: bool,
    flat_prism_only_hypothetical_if_authorized: bool,
    actual_material_occupancy_verified: bool,
}
#[derive(Deserialize)]
struct SourceVertex {
    index_zero_based: usize,
    node_id: String,
    node_version: String,
    source_lon_lat_deg: [String; 2],
    projected_easting_northing_m: [f64; 2],
    local_projected_m: [f64; 2],
}
#[derive(Deserialize)]
struct Alternative {
    status: String,
    shape_policy_passed: bool,
    extrusion_admitted: bool,
    actual_cad_verified: bool,
    ground_or_occupancy_verified: bool,
    grid_spacing_m_exact_fraction: String,
    grid_spacing_mm: f64,
    max_actual_component_error_mm: f64,
    max_actual_euclidean_error_mm: f64,
    vertices: Vec<FineVertex>,
}
#[derive(Deserialize)]
struct FineVertex {
    index_zero_based: usize,
    node_id: String,
    grid_1_1024m_indices: [i64; 2],
    quantized_local_m: [f64; 2],
    quantization_delta_mm: [f64; 2],
    quantization_distance_mm: f64,
}

fn fault(code: ErrorCode, message: &str) -> Fault {
    Fault::new(code, message)
}
fn invalid(s: &str) -> Fault {
    fault(ErrorCode::InvalidIntent, s)
}
fn unsupported(s: &str) -> Fault {
    fault(ErrorCode::Unsupported, s)
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 20
        && id.bytes().all(|x| x.is_ascii_digit())
        && !id.starts_with('0')
        && id.parse::<u64>().is_ok()
}
fn digest(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn geo(p: &[String; 2]) -> bool {
    p[0].parse::<f64>()
        .is_ok_and(|x| x.is_finite() && (-180. ..=180.).contains(&x))
        && p[1]
            .parse::<f64>()
            .is_ok_and(|x| x.is_finite() && (-90. ..=90.).contains(&x))
}
fn utm_metres(crs: &str) -> bool {
    crs.strip_prefix("EPSG:")
        .and_then(|s| s.parse::<u32>().ok())
        .is_some_and(|n| (32601..=32660).contains(&n) || (32701..=32760).contains(&n))
}
/// Embed binary64 coordinates in a bounded exact integer lattice solely for
/// checking the supplied evidence. Finer-than-lattice data refuses rather
/// than rounds. Bounds guarantee i128 cross products/area sums cannot overflow.
fn fixed(v: f64, limit: f64) -> Result<i128> {
    if !v.is_finite() || v.abs() > limit {
        return Err(unsupported("坐标超出证据检查范围。"));
    }
    let scaled = v * FIXED as f64;
    if scaled.fract() != 0. {
        return Err(unsupported("投影记录不能无损表示在检查格上。"));
    }
    let n = scaled as i128;
    if n as f64 / FIXED as f64 != v {
        return Err(unsupported("投影记录不能无损回读。"));
    }
    Ok(n)
}
type P = [i128; 2];
fn pair(v: [f64; 2], limit: f64) -> Result<P> {
    Ok([fixed(v[0], limit)?, fixed(v[1], limit)?])
}
/// Round signed integer fixed coordinates to nearest grid index, ties even.
fn nearest(n: i128) -> i128 {
    let q = n.div_euclid(GRID_IN_FIXED);
    let r = n.rem_euclid(GRID_IN_FIXED);
    if r * 2 < GRID_IN_FIXED || (r * 2 == GRID_IN_FIXED && q % 2 == 0) {
        q
    } else {
        q + 1
    }
}
fn cross(a: P, b: P, c: P) -> i128 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
fn on(a: P, b: P, c: P) -> bool {
    cross(a, b, c) == 0 && (0..2).all(|k| a[k].min(b[k]) <= c[k] && c[k] <= a[k].max(b[k]))
}
fn intersects(a: P, b: P, c: P, d: P) -> bool {
    cross(a, b, c).signum() * cross(a, b, d).signum() < 0
        && cross(c, d, a).signum() * cross(c, d, b).signum() < 0
        || on(a, b, c)
        || on(a, b, d)
        || on(c, d, a)
        || on(c, d, b)
}
fn check_ring(p: &[P]) -> Result<(Vec<i128>, i128)> {
    let n = p.len();
    if p.iter().collect::<BTreeSet<_>>().len() != n {
        return Err(unsupported("轮廓有重复点或量化塌点。"));
    }
    let mut turns = Vec::with_capacity(n);
    let mut area = 0_i128;
    for i in 0..n {
        let a = p[(i + n - 1) % n];
        let b = p[i];
        let c = p[(i + 1) % n];
        if on(a, b, c) || on(b, c, a) {
            return Err(unsupported("轮廓相邻边回折或重叠。"));
        }
        turns.push(cross(a, b, c).signum());
        area += b[0] * c[1] - b[1] * c[0];
        for j in i + 1..n {
            if j == i + 1 || i == 0 && j == n - 1 {
                continue;
            }
            if intersects(b, c, p[j], p[(j + 1) % n]) {
                return Err(unsupported("轮廓非相邻边相交或接触。"));
            }
        }
    }
    if area == 0 {
        return Err(unsupported("轮廓面积退化。"));
    }
    Ok((turns, area))
}
fn reported_height(h: &Height) -> Result<f64> {
    if h.ground_elevation_known
        || h.base_relative_height_known
        || !h.flat_prism_only_hypothetical_if_authorized
        || h.actual_material_occupancy_verified
    {
        return Err(unsupported("仅支持未知地坪及底高、明确概念包络的来源。"));
    }
    let raw = h
        .source_tag
        .strip_prefix("height=")
        .ok_or_else(|| invalid("缺少来源明确的高度标签。"))?;
    if raw.is_empty() || raw.len() > 32 || !raw.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
        return Err(invalid("高度标签不是明确的十进制米数。"));
    }
    // Prove the decimal tag itself is exactly representable on the
    // declared dyadic height lattice, not just its rounded f64 parse.
    let (whole, fraction) = raw.split_once('.').unwrap_or((raw, ""));
    if whole.is_empty()
        || raw.contains('.') && fraction.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(invalid("高度标签不是明确十进制数。"));
    }
    let scale = 10_u128.pow(fraction.len() as u32);
    let w = whole
        .parse::<u128>()
        .map_err(|_| invalid("无效的高度标签。"))?;
    let f = if fraction.is_empty() {
        0
    } else {
        fraction
            .parse::<u128>()
            .map_err(|_| invalid("无效的高度标签。"))?
    };
    let n = w
        .checked_mul(scale)
        .and_then(|n| n.checked_add(f))
        .and_then(|n| n.checked_mul(1024))
        .ok_or_else(|| unsupported("高度超出数值范围。"))?;
    if n % scale != 0 || n / scale == 0 || n / scale > 1_024_000 {
        return Err(unsupported("高度缺失或不符合当前明确二进制格精度。"));
    }
    let value = (n / scale) as f64 / 1024.;
    if value != h.mapped_tag_m {
        return Err(invalid("高度标签与报告值不一致。"));
    }
    Ok(value)
}
fn close_claim(a: f64, b: f64) -> bool {
    a.is_finite() && (a - b).abs() <= 1e-9
}

pub fn propose_conceptual_prism(
    raw: &str,
    scope: ConceptualScope,
) -> Result<ConceptualPrismProposal> {
    if scope.grid != LocalGrid::Fine1Over1024M {
        return Err(unsupported("125mm 粗格不准入概念轮廓。"));
    }
    if scope.source_ring_count != 1
        || scope.reported_part_count != 0
        || !scope.source_geometry_complete
    {
        return Err(unsupported(
            "仅支持成员齐全、单闭环、未提供部件的来源范围。",
        ));
    }
    if raw.is_empty() || raw.len() > MAX_BYTES {
        return Err(fault(ErrorCode::LimitExceeded, "投影证据字节预算超限。"));
    }
    if !raw.trim_start().starts_with('{') {
        return Err(invalid("投影证据必须为命名记录。"));
    }
    let w: Wire = serde_json::from_str(raw).map_err(|_| invalid("无法读取规范投影证据。"))?;
    if w.schema != "tomoai.site.projected-ring-diagnostic/1"
        || w.extrusion_admitted
        || w.actual_cad_verified
        || w.license != "ODbL-1.0"
        || w.attribution != "© OpenStreetMap contributors"
        || w.copyright != "https://www.openstreetmap.org/copyright"
        || !valid_id(&w.source.way_id)
        || !valid_id(&w.source.way_version)
        || !valid_id(&w.source.closing_node_id)
        || !digest(&w.source.raw_sha256)
        || !digest(&w.source.building_subset_sha256)
    {
        return Err(invalid("投影来源、授权界限或回执字段无效。"));
    }
    let p = &w.projection;
    if p.library_version.trim().is_empty()
        || p.source_crs != "EPSG:4326"
        || !utm_metres(&p.target_crs)
        || p.axis_order_input != "longitude,latitude (proj_normalize_for_visualization)"
        || !p.projection_not_survey_accuracy
        || !geo(&p.origin_lon_lat_deg)
    {
        return Err(unsupported(
            "仅接收声明的 WGS84 至 UTM 米制投影证据；不重算 GIS。",
        ));
    }
    let origin = pair(p.origin_projected_m, MAX_PROJECTED_M)?;
    let alt = w
        .alternative_1_1024m
        .as_ref()
        .ok_or_else(|| unsupported("缺少细格证据。"))?;
    if alt.status != "shape_policy_passed_candidate_only"
        || !alt.shape_policy_passed
        || alt.extrusion_admitted
        || alt.actual_cad_verified
        || alt.ground_or_occupancy_verified
        || alt.grid_spacing_m_exact_fraction != "1/1024"
        || alt.grid_spacing_mm != 1000. / 1024.
    {
        return Err(unsupported("候选格点声明不符合只读细格范围。"));
    }
    let n = w.vertices.len();
    if !(3..=MAX_VERTICES).contains(&n)
        || alt.vertices.len() != n
        || w.source.closing_node_id != w.vertices[0].node_id
    {
        return Err(invalid("顶点数量、细格对应或闭环身份不符。"));
    }
    let mut ids = BTreeSet::new();
    let mut source = Vec::with_capacity(n);
    let mut quantized = Vec::with_capacity(n);
    let mut max_component = 0_i128;
    let mut max_d2 = 0_i128;
    for (i, (v, q)) in w.vertices.iter().zip(&alt.vertices).enumerate() {
        if v.index_zero_based != i
            || q.index_zero_based != i
            || v.node_id != q.node_id
            || !valid_id(&v.node_id)
            || !valid_id(&v.node_version)
            || !ids.insert(v.node_id.as_str())
            || !geo(&v.source_lon_lat_deg)
        {
            return Err(invalid("源节点身份、顺序或地理坐标不符。"));
        }
        let projected = pair(v.projected_easting_northing_m, MAX_PROJECTED_M)?;
        let local = pair(v.local_projected_m, MAX_LOCAL_M)?;
        if [projected[0] - origin[0], projected[1] - origin[1]] != local {
            return Err(invalid("局部坐标与声明的投影归属原点不符。"));
        }
        let expected = [nearest(local[0]), nearest(local[1])];
        if [
            q.grid_1_1024m_indices[0] as i128,
            q.grid_1_1024m_indices[1] as i128,
        ] != expected
        {
            return Err(invalid("细格整数索引不符合固定舍入规则。"));
        }
        let fixed_q = expected.map(|k| k * GRID_IN_FIXED);
        if pair(q.quantized_local_m, MAX_LOCAL_M + 1.)? != fixed_q {
            return Err(invalid("细格米坐标和整数格索引不一致。"));
        }
        let delta = [fixed_q[0] - local[0], fixed_q[1] - local[1]];
        let d2 = delta[0] * delta[0] + delta[1] * delta[1];
        if delta.iter().any(|x| x.abs() > GRID_IN_FIXED / 2) || d2 * 1_000_000 > FIXED * FIXED {
            return Err(unsupported("细格误差超过分量或 1 mm 上限。"));
        }
        for (k, d) in delta.iter().enumerate() {
            max_component = max_component.max(d.abs());
            if !close_claim(q.quantization_delta_mm[k], *d as f64 / FIXED as f64 * 1000.) {
                return Err(invalid("逐点量化分量误差记录不符。"));
            }
        }
        max_d2 = max_d2.max(d2);
        if !close_claim(
            q.quantization_distance_mm,
            (d2 as f64).sqrt() / FIXED as f64 * 1000.,
        ) {
            return Err(invalid("逐点量化距离记录不符。"));
        }
        source.push(local);
        quantized.push(fixed_q);
    }
    let max_err = (max_d2 as f64).sqrt() / FIXED as f64;
    if !close_claim(
        alt.max_actual_component_error_mm,
        max_component as f64 / FIXED as f64 * 1000.,
    ) || !close_claim(alt.max_actual_euclidean_error_mm, max_err * 1000.)
    {
        return Err(invalid("量化最大误差回执与计算不符。"));
    }
    let (st, sa) = check_ring(&source)?;
    let (qt, qa) = check_ring(&quantized)?;
    if st != qt || sa.signum() != qa.signum() {
        return Err(unsupported("量化改变原始转向或环方向。"));
    }
    let area = |a: i128| a.unsigned_abs() as f64 / (2. * (FIXED as f64).powi(2));
    let h = reported_height(&w.height)?;
    Ok(ConceptualPrismProposal {
        source_way_id: w.source.way_id,
        source_node_ids: w.vertices.into_iter().map(|v| v.node_id).collect(),
        vertices_m: quantized
            .into_iter()
            .map(|p| p.map(|x| x as f64 / FIXED as f64))
            .collect(),
        reported_height_m: h,
        max_quantization_error_m: max_err,
        projected_area_m2: area(sa),
        quantized_area_m2: area(qa),
        conceptual_origin_z_m: 0.,
        ground_elevation_known: false,
        execution_authorized: false,
        declared_raw_sha256: w.source.raw_sha256,
        declared_building_subset_sha256: w.source.building_subset_sha256,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    const REAL: &str =
        include_str!("../../benchmarks/wish/real-site-marseille/projected-main-ring.json");
    fn scope() -> ConceptualScope {
        ConceptualScope {
            grid: LocalGrid::Fine1Over1024M,
            source_ring_count: 1,
            reported_part_count: 0,
            source_geometry_complete: true,
        }
    }
    #[test]
    fn actual_35_node_fine_grid_admits_only_candidate_and_coarse_refuses() {
        let p = propose_conceptual_prism(REAL, scope()).unwrap();
        assert_eq!(p.source_way_id, "5051212");
        assert_eq!(p.vertices_m.len(), 35);
        assert_eq!(p.source_node_ids.len(), 35);
        assert_eq!(p.reported_height_m, 56.);
        assert_eq!(p.quantized_area_m2, 1745002141_f64 / 524288.);
        assert!((p.projected_area_m2 - 3328.309395609897).abs() < 1e-9);
        assert!((p.max_quantization_error_m - 0.0006178287434091596).abs() < 1e-12);
        assert_eq!(p.conceptual_origin_z_m, 0.);
        assert!(!p.ground_elevation_known && !p.execution_authorized);
        let mut s = scope();
        s.grid = LocalGrid::Coarse125Mm;
        assert_eq!(
            propose_conceptual_prism(REAL, s).unwrap_err().code,
            ErrorCode::Unsupported
        );
        for (rings, parts, complete) in [(2, 0, true), (0, 0, true), (1, 1, true), (1, 0, false)] {
            let mut s = scope();
            s.source_ring_count = rings;
            s.reported_part_count = parts;
            s.source_geometry_complete = complete;
            assert!(propose_conceptual_prism(REAL, s).is_err());
        }
    }
    #[test]
    fn evidence_drift_invalid_order_and_missing_height_refuse() {
        let base: Value = serde_json::from_str(REAL).unwrap();
        // Do not serialize/parse a Value as a source for a successful result:
        // the input parser must consume the original numeric lexemes.
        for (path, value) in [
            ("/alternative_1_1024m/grid_spacing_mm", json!(125.)),
            (
                "/alternative_1_1024m/vertices/0/grid_1_1024m_indices/0",
                json!(999999),
            ),
            ("/alternative_1_1024m/vertices/0/node_id", json!("501")),
            ("/vertices/0/local_projected_m/0", json!(123.)),
            ("/vertices/0/source_lon_lat_deg/0", json!("200")),
            ("/height/mapped_tag_m", json!(0.)),
            (
                "/height/source_tag",
                json!("height=56.000000000000000000001"),
            ),
            ("/height/base_relative_height_known", json!(true)),
            ("/actual_cad_verified", json!(true)),
            ("/source/closing_node_id", json!("501")),
        ] {
            let mut x = base.clone();
            *x.pointer_mut(path).unwrap() = value;
            assert!(
                propose_conceptual_prism(&x.to_string(), scope()).is_err(),
                "{path}"
            );
        }
        let mut x = base.clone();
        x["height"].as_object_mut().unwrap().remove("source_tag");
        assert!(propose_conceptual_prism(&x.to_string(), scope()).is_err());
    }
    #[test]
    fn generic_ordered_ring_checks_have_no_marseille_shape_special_case() {
        let p = [[0, 0], [2 * FIXED, 0], [2 * FIXED, FIXED], [0, FIXED]];
        let (t, a) = check_ring(&p).unwrap();
        assert_eq!(t, vec![1; 4]);
        assert_eq!(a, 4 * FIXED * FIXED);
        assert_eq!(nearest(GRID_IN_FIXED / 2), 0);
        assert_eq!(nearest(3 * GRID_IN_FIXED / 2), 2);
        assert_eq!(nearest(-GRID_IN_FIXED / 2), 0);
        assert_eq!(nearest(-3 * GRID_IN_FIXED / 2), -2);
        assert!(check_ring(&[[0, 0], [FIXED, FIXED], [0, FIXED], [FIXED, 0]]).is_err());
        assert!(check_ring(&[[0, 0], [FIXED, 0], [FIXED, 0], [0, FIXED]]).is_err());
        assert!(check_ring(&[[0, 0], [FIXED, 0], [FIXED / 2, 0], [0, FIXED]]).is_err());
    }
    #[test]
    fn real_coarse_grid_has_two_turn_changes_under_same_exact_checks() {
        let w: Value = serde_json::from_str(REAL).unwrap();
        let rows = w["vertices"].as_array().unwrap();
        let source = rows
            .iter()
            .map(|v| {
                let a = v["local_projected_m"].as_array().unwrap();
                pair(
                    [a[0].as_f64().unwrap(), a[1].as_f64().unwrap()],
                    MAX_LOCAL_M,
                )
                .unwrap()
            })
            .collect::<Vec<_>>();
        let coarse = rows
            .iter()
            .map(|v| {
                let a = v["grid_125mm_indices"].as_array().unwrap();
                [
                    a[0].as_i64().unwrap() as i128 * (FIXED / 8),
                    a[1].as_i64().unwrap() as i128 * (FIXED / 8),
                ]
            })
            .collect::<Vec<_>>();
        let (a, _) = check_ring(&source).unwrap();
        let (b, _) = check_ring(&coarse).unwrap();
        assert_eq!(a.iter().zip(b).filter(|(a, b)| **a != *b).count(), 2);
    }
}
