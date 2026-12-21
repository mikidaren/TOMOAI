//! Exact source-bound, explicitly selected rectangular conceptual prism.
//! No semantic inference, healing, CAD writes, or verification of real height.
use crate::{
    cad_diagnostic::CadDiagnosticEvidence,
    cad_reference::{select_cad_reference_lines, CadReferenceProposal, CadReferenceSelection},
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
const MAX_COORD_MM: i64 = 1_000_000_000;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeightBasis {
    UserExplicitConceptual,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssumedHeight {
    pub height_mm: u64,
    pub basis: HeightBasis,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchitecturalReferenceScope {
    ConceptualRectangularPrism,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchitecturalReferenceBoxProposal {
    pub source: CadReferenceProposal,
    pub boundary_keys: [CadReferenceSelection; 4],
    pub height: AssumedHeight,
    pub origin_mm: [i64; 3],
    pub dimensions_mm: [u64; 3],
    pub footprint_mm2: String,
    pub volume_mm3: String,
    pub surface_area_mm2: String,
    pub twice_centroid_mm: [i64; 3],
    pub scope: ArchitecturalReferenceScope,
    pub executable: bool,
    pub actual_brep_verified: bool,
    pub actual_building_reconstructed: bool,
}
fn invalid(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn unsupported(s: &str) -> Fault {
    Fault::new(ErrorCode::Unsupported, s)
}
fn limit(s: &str) -> Fault {
    Fault::new(ErrorCode::LimitExceeded, s)
}
// FMA rejects a rounded v*1000 product that only appears integral.
fn exact_mm(v: f64) -> Result<i64> {
    let x = v * 1000.;
    if !v.is_finite() || !x.is_finite() || x.abs() > MAX_COORD_MM as f64 {
        return Err(limit("参考线坐标超出局部整数毫米范围"));
    }
    if x.trunc() != x || v.mul_add(1000., -x) != 0. {
        return Err(unsupported("诊断坐标不能无损表示为整数毫米"));
    }
    Ok(x as i64)
}
fn point(p: [f64; 3]) -> Result<[i64; 3]> {
    Ok([exact_mm(p[0])?, exact_mm(p[1])?, exact_mm(p[2])?])
}
pub(super) fn certify_rectangle(
    source: &CadReferenceProposal,
) -> Result<([i64; 3], [u64; 2], [CadReferenceSelection; 4])> {
    let lines = &source.lines;
    if lines.len() != 4 || source.selected_fragment_count != 4 {
        return Err(invalid("必须明确选择四个线段"));
    }
    let first = &lines[0];
    let ordinal = first.selection.source_ordinal;
    if !matches!(
        first.source_kind.as_str(),
        "HATCH" | "LWPOLYLINE" | "POLYLINE"
    ) || lines.iter().any(|l| {
        l.selection.source_ordinal != ordinal
            || l.source_handle != first.source_handle
            || l.source_layer != first.source_layer
            || l.source_kind != first.source_kind
            || l.occurrence_path != first.occurrence_path
            || l.boundary != first.boundary
    }) {
        return Err(unsupported("须选择同一完整原始轮廓记录，不拼接不同来源"));
    }
    if first.boundary.is_some_and(|b| b != [0, 3])
        || (first.source_kind == "HATCH" && first.boundary != Some([0, 3]))
    {
        return Err(unsupported("原始边界元数据与完整四边循环不符"));
    }
    let row = source
        .source_inventory
        .iter()
        .find(|r| r.source_ordinal == ordinal)
        .ok_or_else(|| invalid("缺少所选源记录"))?;
    if row.disposition != "accepted"
        || row.accepted_segments != 4
        || row.selected_fragment_indices != [0, 1, 2, 3]
        || !row.unselected_fragment_indices.is_empty()
    {
        return Err(unsupported("原始记录并非完整接纳的四线段轮廓"));
    }
    let mut edges = Vec::with_capacity(4);
    for l in lines {
        edges.push((point(l.start_m)?, point(l.end_m)?, l.selection));
    }
    let z = edges[0].0[2];
    let mut lo = [i64::MAX; 2];
    let mut hi = [i64::MIN; 2];
    for (a, b, _) in &edges {
        if a[2] != z || b[2] != z || a == b {
            return Err(unsupported("轮廓不共水平面或线段退化"));
        }
        for p in [a, b] {
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
    }
    if lo[0] >= hi[0] || lo[1] >= hi[1] {
        return Err(unsupported("轮廓矩形无面积"));
    }
    let corners = [
        [lo[0], lo[1], z],
        [hi[0], lo[1], z],
        [hi[0], hi[1], z],
        [lo[0], hi[1], z],
    ];
    let mut slots = [None; 4];
    for (a, b, key) in edges {
        let side = (0..4)
            .find(|&i| {
                let u = corners[i];
                let v = corners[(i + 1) % 4];
                (a == u && b == v) || (a == v && b == u)
            })
            .ok_or_else(|| unsupported("线段不是精确完整矩形边（禁止修复或容差）"))?;
        if slots[side].replace(key).is_some() {
            return Err(unsupported("矩形边重复"));
        }
    }
    let [Some(a), Some(b), Some(c), Some(d)] = slots else {
        return Err(unsupported("矩形边缺失"));
    };
    Ok((
        [lo[0], lo[1], z],
        [(hi[0] - lo[0]) as u64, (hi[1] - lo[1]) as u64],
        [a, b, c, d],
    ))
}
/// Height is a declared concept assumption, never a verified storey dimension
/// or a user authorization event.
pub fn propose_architectural_reference_box(
    raw: &[u8],
    evidence: &CadDiagnosticEvidence<'_>,
    selections: &[CadReferenceSelection],
    assumption: &AssumedHeight,
) -> Result<ArchitecturalReferenceBoxProposal> {
    if selections.len() != 4 || assumption.height_mm == 0 {
        return Err(invalid("需要四个明示来源线段及正概念高度"));
    }
    if assumption.height_mm > MAX_COORD_MM as u64 {
        return Err(limit("高度超出局部毫米范围"));
    }
    let source = select_cad_reference_lines(raw, evidence, selections)?;
    let (origin, xy, boundary_keys) = certify_rectangle(&source)?;
    let h = assumption.height_mm;
    if origin[2] + h as i64 > MAX_COORD_MM {
        return Err(limit("概念体顶部超出局部毫米范围"));
    }
    let (w, d, h128) = (xy[0] as u128, xy[1] as u128, h as u128);
    let area = w * d;
    let volume = area * h128;
    let surface = 2 * (area + w * h128 + d * h128);
    let dims = [xy[0], xy[1], h];
    let twice_centroid_mm = std::array::from_fn(|i| 2 * origin[i] + dims[i] as i64);
    Ok(ArchitecturalReferenceBoxProposal {
        source,
        boundary_keys,
        height: *assumption,
        origin_mm: origin,
        dimensions_mm: dims,
        footprint_mm2: area.to_string(),
        volume_mm3: volume.to_string(),
        surface_area_mm2: surface.to_string(),
        twice_centroid_mm,
        scope: ArchitecturalReferenceScope::ConceptualRectangularPrism,
        executable: false,
        actual_brep_verified: false,
        actual_building_reconstructed: false,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    const REPORT: &[u8] =
        include_bytes!("../../benchmarks/wish/public-cad-followup/strict-inspect.json");
    const SOURCE: &[u8] =
        include_bytes!("../../benchmarks/wish/public-cad-followup/house-plan.dxf");
    fn evidence() -> CadDiagnosticEvidence<'static> {
        CadDiagnosticEvidence {
            source_sha256: Some("ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815"),
            report_sha256: Some("94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239"),
            source_bytes: Some(SOURCE),
        }
    }
    fn key(o: usize, i: usize) -> CadReferenceSelection {
        CadReferenceSelection {
            source_ordinal: o,
            fragment_index: i,
        }
    }
    fn keys() -> [CadReferenceSelection; 4] {
        std::array::from_fn(|i| key(1, i))
    }
    fn height() -> AssumedHeight {
        AssumedHeight {
            height_mm: 3000,
            basis: HeightBasis::UserExplicitConceptual,
        }
    }
    #[test]
    fn real_source_boundary_only() {
        let p = propose_architectural_reference_box(
            REPORT,
            &evidence(),
            &[key(1, 3), key(1, 1), key(1, 0), key(1, 2)],
            &height(),
        )
        .unwrap();
        assert_eq!(p.origin_mm, [0, 0, 0]);
        assert_eq!(p.dimensions_mm, [10000, 8000, 3000]);
        assert_eq!(p.boundary_keys, keys());
        assert_eq!(p.twice_centroid_mm, [10000, 8000, 3000]);
        assert_eq!(p.footprint_mm2, "80000000");
        assert_eq!(p.volume_mm3, "240000000000");
        assert_eq!(p.surface_area_mm2, "268000000");
        assert_eq!(p.source.lines[0].source_handle, "A0");
        assert_eq!(p.source.lines[0].source_layer, "A-SLAB");
        assert_eq!(p.source.source_inventory.len(), 278);
        assert_eq!(p.source.unselected_fragment_count, 438);
        assert_eq!(
            p.source
                .source_inventory
                .iter()
                .filter(|r| r.disposition == "omitted")
                .count(),
            67
        );
        assert!(!p.executable && !p.actual_brep_verified && !p.actual_building_reconstructed);
    }
    #[test]
    fn exact_reverse_geometry_and_invalid_edges() {
        let p = select_cad_reference_lines(REPORT, &evidence(), &keys()).unwrap();
        let mut reversed = p.clone();
        for l in &mut reversed.lines {
            std::mem::swap(&mut l.start_m, &mut l.end_m);
        }
        reversed.lines.reverse();
        assert_eq!(
            certify_rectangle(&reversed).unwrap(),
            certify_rectangle(&p).unwrap()
        );
        let mut bad = p.clone();
        bad.lines[0].end_m[0] = 9.999;
        assert!(certify_rectangle(&bad).is_err());
        bad = p.clone();
        bad.lines[0].end_m[2] = 0.125;
        assert!(certify_rectangle(&bad).is_err());
        bad = p.clone();
        bad.lines[1].start_m = bad.lines[0].start_m;
        bad.lines[1].end_m = bad.lines[0].end_m;
        assert!(certify_rectangle(&bad).is_err());
        bad = p.clone();
        bad.lines[1].boundary = Some([4, 7]);
        assert!(certify_rectangle(&bad).is_err());
    }
    #[test]
    fn fail_closed_receipts_selection_height_and_metric() {
        let mut e = evidence();
        e.source_bytes = None;
        assert!(propose_architectural_reference_box(REPORT, &e, &keys(), &height()).is_err());
        let mut e = evidence();
        e.report_sha256 = e.source_sha256;
        assert!(propose_architectural_reference_box(REPORT, &e, &keys(), &height()).is_err());
        for s in [
            [key(1, 0), key(1, 0), key(1, 2), key(1, 3)],
            [key(1, 0), key(1, 1), key(1, 2), key(2, 3)],
            [key(2, 0), key(2, 1), key(2, 2), key(2, 3)],
        ] {
            assert!(
                propose_architectural_reference_box(REPORT, &evidence(), &s, &height()).is_err()
            );
        }
        let mut h = height();
        h.height_mm = 0;
        assert!(propose_architectural_reference_box(REPORT, &evidence(), &keys(), &h).is_err());
        assert_eq!(exact_mm(-0.125).unwrap(), -125);
        assert!(exact_mm(0.15).is_err());
        assert!(exact_mm(f64::NAN).is_err());
        assert!(exact_mm(1e9).is_err());
    }
}
