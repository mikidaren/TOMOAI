//! Deterministic, isolated nominal material draft from actual multi-DXF source
//! candidates. The ordinary native component-layout compiler remains geometry authority.
#[path = "dxf_vertical_dimensions.rs"]
mod dimensions;
#[path = "dxf_orthogonal_profile.rs"]
mod orthogonal;
#[path = "dxf_source_slabs.rs"]
pub(crate) mod source_slabs;
use crate::{
    component_layout::prepare_component_layout,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
    sources: Vec<Value>,
    vertical_rules: BTreeMap<String, VerticalRule>,
    #[serde(default)]
    allow_nominal_band_end_closure: bool,
    allow_isolated_draft: bool,
    #[serde(default)]
    native_append_stage: bool,
    #[serde(default)]
    scoped_registration: Option<ScopedRegistration>,
    #[serde(default)]
    nominal_quantization_max_residual_mm: f64,
    #[serde(default)]
    join_overlapping_material: bool,
    #[serde(default)]
    adjustable_window_sill_concept_mm: Option<i64>,
    /// When selected, keep thin-symbol-only window candidates in source review.
    #[serde(default)]
    adjustable_window_sill_actual_jamb_only: bool,
    #[serde(default)]
    source_resolution_mode: crate::source_resolution_policy::SourceResolutionMode,
}
// Actual admitted source openings use a singleton semantic candidate; the
// optional class is emitted by some derived proposals only.
fn source_opening_candidate_matches_prior_role(opening: &Value, prior: &Value) -> bool {
    matches!(
        prior["class"].as_str(),
        Some("door" | "window" | "curtain_wall")
    ) && opening["semantic_candidates"] == json!([prior["class"]])
        && (opening["class"].is_null() || opening["class"] == prior["class"])
}
// A nominal prior applies only to an explicitly ordinary scheduled window,
// not a curtain wall, full-height glazing, or an unclassified symbol.
fn autonomous_ordinary_window_sill(row: &Value) -> Option<i64> {
    let schedule = &row["source_schedule"];
    let types = schedule["actual_source_rows"].as_array()?;
    let ordinary = |r: &Value| {
        let Some(t) = r["actual_type_label"]["native_row"]["display_text"].as_str() else {
            return false;
        };
        matches!(
            t.trim().to_lowercase().as_str(),
            "普通窗"
                | "平开窗"
                | "推拉窗"
                | "ordinary window"
                | "casement window"
                | "sliding window"
        )
    };
    (row["class"] == "window"
        && row["reason"] == "window_sill_not_resolved_from_source_note_and_code"
        && row["direct_source_mark_unique_jamb_pair"] == true
        && row["actual_opening_footprint_basis"] == "actual_source_wall_jamb_pair"
        && row["actual_wall_jamb_references"]
            .as_array()
            .is_some_and(|v| v.len() == 2)
        && schedule["state"] == "consistent_source_schedule"
        && schedule["sill_conflicting"] == false
        && schedule["sill_mm"].is_null()
        && schedule["width_mm"].as_i64().is_some_and(|v| v > 0)
        && schedule["height_mm"].as_i64().is_some_and(|v| v > 0)
        && !types.is_empty()
        && types.iter().all(ordinary))
    .then_some(900)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScopedRegistration {
    registration: PathBuf,
    registration_sha256: String,
    inventories: Vec<crate::dxf_sheet_registration::InventoryPin>,
    selections: Vec<ScopeSelection>,
    #[serde(default)]
    level_table_receipt: Option<LevelTablePin>,
    #[serde(default)]
    architectural_datum_receipt: Option<LevelTablePin>,
    #[serde(default)]
    support_component_receipts: Vec<LevelTablePin>,
    #[serde(default)]
    source_plate_material_ownership: Option<LevelTablePin>,
    #[serde(default)]
    trim_new_walls_against_verified_rectangular_supports: bool,
    #[serde(default)]
    review_alignment_proposals: Vec<ReviewAlignmentProposal>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ReviewAlignmentProposal {
    source_id: String,
    sheet_grid_candidate_id: String,
    linear_matrix: [[i8; 2]; 2],
    translation_m: [f64; 2],
    evidence: LevelTablePin,
}
impl ReviewAlignmentProposal {
    fn mapping(&self) -> Result<Value> {
        let m = self.linear_matrix;
        if !m
            .iter()
            .all(|row| row.iter().map(|x| i16::from(*x).abs()).sum::<i16>() == 1)
            || !(0..2).all(|i| i16::from(m[0][i]).abs() + i16::from(m[1][i]).abs() == 1)
            || !self.translation_m.iter().all(|x| x.is_finite())
        {
            return Err(bad(
                "review alignment requires a finite signed cardinal rigid map",
            ));
        }
        if crate::reference_runner::digest_file(&self.evidence.path, 128 * 1024 * 1024)?
            != self.evidence.sha256
        {
            return Err(bad("review alignment source evidence pin differs"));
        }
        Ok(json!({"linear_matrix":m,"translation_m":self.translation_m,
                  "state":"explicit_adjustable_nominal_alignment_proposal",
                  "evidence_sha256":self.evidence.sha256,"physical_registration_verified":false,
                  "requires_architect_confirmation":true}))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LevelTablePin {
    path: PathBuf,
    sha256: String,
}
/// A host-supplied cross-view association, scoped to one plan occurrence and
/// one storey. The evidence is pinned, not a measurement or an inferred match.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SourceWindowSillBinding {
    source_record: Value,
    occurrence_path: Vec<Value>,
    sill_mm: i64,
    facade_evidence: LevelTablePin,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceWindowSillEvidence {
    schema: String,
    source_sha256: String,
    source_scope_id: String,
    nominal_level_mm: i64,
    source_record: Value,
    occurrence_path: Vec<Value>,
    nominal_sill_mm: i64,
    nominal_head_mm: i64,
    facade_geometry_evidence: Value,
    datum_marker_evidence: Value,
}
fn resolve_bound_window_sill(
    binding: &SourceWindowSillBinding,
    inventory: &Value,
    scope: &str,
    level_mm: i64,
    unresolved: &[Value],
) -> Result<Value> {
    let matches = unresolved
        .iter()
        .filter(|row| {
            let label = &row["actual_instance_label"]["native_row"];
            row["class"] == "window"
                && row["reason"] == "window_sill_not_resolved_from_source_note_and_code"
                && row["actual_opening_footprint_basis"] == "actual_source_wall_jamb_pair"
                && label["source"] == binding.source_record
                && label["occurrence_path"] == json!(binding.occurrence_path)
        })
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        return Err(bad(
            "source window sill requires one actual unresolved window jamb occurrence",
        ));
    }
    let candidate = matches[0];
    let height = candidate["source_schedule"]["height_mm"]
        .as_i64()
        .ok_or_else(|| bad("source window sill requires actual schedule height"))?;
    if binding.sill_mm < 0 || height <= 0 {
        return Err(bad(
            "source window sill and schedule height must be nonnegative/positive",
        ));
    }
    if fs::metadata(&binding.facade_evidence.path)
        .map_err(|_| bad("source window facade evidence metadata"))?
        .len()
        > 128 * 1024 * 1024
    {
        return Err(bad("source window facade evidence too large"));
    }
    let raw = fs::read(&binding.facade_evidence.path)
        .map_err(|_| bad("source window facade evidence read"))?;
    if raw.len() > 128 * 1024 * 1024
        || crate::agent_loop::hash(&raw) != binding.facade_evidence.sha256
    {
        return Err(bad("source window facade evidence pin differs"));
    }
    let proof: SourceWindowSillEvidence =
        serde_json::from_slice(&raw).map_err(|_| bad("source window facade evidence JSON"))?;
    if proof.schema != "tomoai.dxf-window-cross-view-sill-evidence/1"
        || inventory["source_sha256"] != proof.source_sha256
        || proof.source_scope_id != scope
        || proof.nominal_level_mm != level_mm
        || proof.source_record != binding.source_record
        || proof.occurrence_path != binding.occurrence_path
        || proof.nominal_sill_mm != binding.sill_mm
        || binding.sill_mm.checked_add(height) != Some(proof.nominal_head_mm)
        || !proof.facade_geometry_evidence["native_curve_references"]
            .as_array()
            .is_some_and(|r| !r.is_empty())
        || !proof.datum_marker_evidence["native_datum_references"]
            .as_array()
            .is_some_and(|r| !r.is_empty())
    {
        return Err(bad(
            "source window facade evidence identity, level or height differs",
        ));
    }
    let mut c = candidate.clone();
    let label = &candidate["actual_instance_label"]["native_row"];
    c["component_candidate_id"] = json!(crate::agent_loop::hash(
        &serde_json::to_vec(&json!([
            inventory["source_sha256"],
            label["source"],
            label["occurrence_path"],
            candidate["class"]
        ]))
        .unwrap()
    ));
    c["semantic_candidates"] = json!([candidate["class"]]);
    c["geometry_basis"] = json!("schedule_and_native_opening_symbol");
    c["opening_schedule"] = candidate["source_schedule"].clone();
    c["opening_height_mm"] = json!(height);
    c["opening_sill_offset_mm"] = json!(binding.sill_mm);
    c["opening_vertical_evidence"] = json!({
        "basis":"host_bound_nominal_drawing_cross_view_window_sill",
        "nominal_sill_mm":binding.sill_mm,
        "nominal_head_mm":proof.nominal_head_mm,
        "facade_evidence_sha256":binding.facade_evidence.sha256,
        "source_scope_id":scope,
        "source_record":binding.source_record,
        "occurrence_path":binding.occurrence_path,
        "nominal_level_mm":level_mm,
        "facade_geometry_evidence":proof.facade_geometry_evidence,
        "datum_marker_evidence":proof.datum_marker_evidence,
        "source_identity_binding_verified":true,
        "facade_semantic_association_independently_verified_by_compiler":false,
        "measurement_verified":false
    });
    c["semantic_verified"] = json!(false);
    c["measurement_verified"] = json!(false);
    Ok(c)
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LevelBinding {
    lower_level_key: Option<String>,
    upper_level_key: String,
    mode: String,
}
#[derive(Clone)]
struct ActualLevelBounds {
    lower_mm: Option<i64>,
    upper_mm: i64,
    evidence: Value,
    mode: String,
}
fn level_bounds(
    binding: &LevelBinding,
    table: &Value,
    table_pin: &str,
) -> Result<ActualLevelBounds> {
    let select = |key: &str| {
        let rows = table["consensus_level_rows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| {
                r["table_role"] == "structural_elevation"
                    && r["level_key"] == key
                    && r["state"] == "consistent_source_table_elevation"
            })
            .collect::<Vec<_>>();
        if rows.len() != 1 {
            return Err(bad("source structural level row absent or conflicting"));
        }
        let value = rows[0]["nominal_elevation_m"]
            .as_f64()
            .and_then(mm)
            .ok_or_else(|| bad("source structural level needs representable nominal datum"))?
            .0;
        Ok((
            value,
            json!({"level_key":key,"nominal_elevation_mm":value,"actual_source_row_count":rows[0]["independent_source_table_rows"],"representative_actual_source_row":rows[0]["actual_source_rows"][0]}),
        ))
    };
    let (upper, upper_evidence) = select(&binding.upper_level_key)?;
    let lower = binding
        .lower_level_key
        .as_ref()
        .map(|k| select(k))
        .transpose()?;
    if !matches!(
        binding.mode.as_str(),
        "span_structure_levels" | "top_structure_level" | "owner_bottom_to_structure_top"
    ) || binding.mode == "span_structure_levels"
        && lower.as_ref().is_none_or(|(l, _)| *l >= upper)
    {
        return Err(bad("actual source level interval mode"));
    }
    Ok(ActualLevelBounds {
        lower_mm: lower.as_ref().map(|(n, _)| *n),
        upper_mm: upper,
        mode: binding.mode.clone(),
        evidence: json!({"basis":"actual_source_structural_level_table","source_level_table_receipt_sha256":table_pin,"table_source_id":table["source_id"],"table_source_sha256":table["source_sha256"],"lower":lower.map(|(_,v)|v),"upper":upper_evidence,"mode":binding.mode,"measurement_verified":false}),
    })
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ScopeSelection {
    source_id: String,
    sheet_grid_candidate_id: String,
    owner_nominal_level_m: f64,
    #[serde(default)]
    allowed_classes: Vec<String>,
    #[serde(default)]
    dimension_evidence_scope_ids: Vec<String>,
    #[serde(default)]
    vertical_rules_override: BTreeMap<String, VerticalRule>,
    #[serde(default)]
    vertical_level_binding: Option<LevelBinding>,
    #[serde(default)]
    logical_level_instance: Option<String>,
    #[serde(default)]
    nominal_level_basis: Option<String>,
    #[serde(default)]
    architectural_level_key: Option<String>,
    #[serde(default)]
    derive_source_slab_panels: bool,
    /// Caller-selected nominal plan domains; whole source candidates only.
    /// Empty preserves ordinary whole-sheet modeling.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    nominal_component_regions_mm: Vec<[[i64; 2]; 2]>,
    /// Explicit supplemental source wall faces, using proven rough opening
    /// jambs and finite adjacent edges; ordinary wall selection is unchanged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    derive_source_opening_adjacent_wall_faces: bool,
    /// Explicit nominal cross-view evidence keyed by the actual plan mark.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    source_window_sill_bindings: Vec<SourceWindowSillBinding>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct VerticalRule {
    base_offset_mm: i64,
    height_mm: i64,
}
#[derive(Clone)]
struct Pick {
    candidate: Value,
    source_id: String,
    class: String,
    minimum: [i64; 3],
    maximum: [i64; 3],
    gross_parts: Vec<SolidBox>,
    rough_opening: Option<SolidBox>,
    group: String,
    level_elevation_mm: i64,
    residual_mm: f64,
    closure_assumed: bool,
    source_scope_id: Option<String>,
    vertical_dimension_evidence: Option<Value>,
    vertical_datum_evidence: Option<Value>,
}
fn bad(s: impl Into<String>) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn save(p: &Path, v: &Value) -> Result<()> {
    let raw = serde_json::to_vec(v).map_err(|_| bad("source draft receipt encoding"))?;
    std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(p)
        .and_then(|mut f| std::io::Write::write_all(&mut f, &raw))
        .map_err(|_| bad("new source draft receipt publication"))
}
fn role(class: &str) -> Option<&'static str> {
    match class {
        "beam" => Some("facade_frame"),
        "column" => Some("pilotis"),
        "slab" | "foundation" => Some("floor"),
        "roof" => Some("roof"),
        "wall" => Some("wall"),
        "window" | "curtain_wall" => Some("glazing"),
        "door" => Some("other"),
        _ => None,
    }
}
fn point(v: &Value) -> Option<[f64; 2]> {
    Some([v[0].as_f64()?, v[1].as_f64()?])
}
fn mm(n: f64) -> Option<(i64, f64)> {
    mm_with_operand_scale(n, n.abs())
}
fn mm_with_operand_scale(n: f64, operand_scale_m: f64) -> Option<(i64, f64)> {
    let v = n * 1000.;
    let rounded = v.round();
    // Only remove arithmetic roundoff in an explicitly nominal integer-mm
    // chart; record maximum residual. Do not snap geometric nonintegral values.
    let error = (v - rounded).abs();
    (v.is_finite()
        && rounded.abs() <= 1_000_000_000.
        && error <= 64. * f64::EPSILON * (operand_scale_m * 1000.).max(v.abs()).max(1.))
    .then_some((rounded as i64, error))
}
fn map_rectangle(rect: &Value, source: &Value, quantize: f64) -> Option<([[i64; 2]; 2], f64)> {
    let lo = point(&rect[0])?;
    let hi = point(&rect[1])?;
    let matrix = source["nominal_transform_to_reference_m"]["linear_matrix"].as_array();
    let linear = if source["registration_state"] == "nominal_reference_source" {
        [[1., 0.], [0., 1.]]
    } else if source["registration_state"] == "nominal_automatic_candidate" {
        let m = matrix?;
        [point(&m[0])?, point(&m[1])?]
    } else {
        return None;
    };
    let translation = if source["registration_state"] == "nominal_reference_source" {
        [0., 0.]
    } else {
        point(&source["nominal_transform_to_reference_m"]["translation_m"])?
    };
    let mut points = BTreeSet::new();
    let mut residual: f64 = 0.;
    let (mut min, mut max) = ([i64::MAX; 2], [i64::MIN; 2]);
    for x in [lo[0], hi[0]] {
        for y in [lo[1], hi[1]] {
            let mut p = [0; 2];
            for axis in 0..2 {
                let ax = linear[axis][0] * x;
                let ay = linear[axis][1] * y;
                let t = translation[axis];
                let n = ax + ay + t;
                let (v, e) =
                    mm_with_operand_scale(n, ax.abs() + ay.abs() + t.abs()).or_else(|| {
                        let q = n * 1000.;
                        let round = q.round();
                        let err = (q - round).abs();
                        (q.is_finite()
                            && round.abs() <= 1_000_000_000.
                            && err <= quantize
                            && quantize <= 0.5)
                            .then_some((round as i64, err))
                    })?;
                p[axis] = v;
                residual = residual.max(e);
                min[axis] = min[axis].min(v);
                max[axis] = max[axis].max(v);
            }
            points.insert(p);
        }
    }
    if min[0] >= max[0]
        || min[1] >= max[1]
        || points
            != BTreeSet::from([
                [min[0], min[1]],
                [min[0], max[1]],
                [max[0], min[1]],
                [max[0], max[1]],
            ])
    {
        return None;
    }
    Some(([min, max], residual))
}
fn map_closed_ring_profile(
    ring: &Value,
    source: &Value,
    quantize: f64,
) -> Option<(Vec<orthogonal::Rect>, f64)> {
    let points = ring.as_array()?;
    if points.len() < 4 {
        return None;
    }
    let matrix: [[f64; 2]; 2] = if source["registration_state"] == "nominal_reference_source" {
        [[1., 0.], [0., 1.]]
    } else if source["registration_state"] == "nominal_automatic_candidate" {
        serde_json::from_value(source["nominal_transform_to_reference_m"]["linear_matrix"].clone())
            .ok()?
    } else {
        return None;
    };
    let t: [f64; 2] = if source["registration_state"] == "nominal_reference_source" {
        [0., 0.]
    } else {
        serde_json::from_value(source["nominal_transform_to_reference_m"]["translation_m"].clone())
            .ok()?
    };
    let mut world = Vec::new();
    let mut residual: f64 = 0.;
    for v in points {
        let p = point(v)?;
        let mut w = [0; 2];
        for a in 0..2 {
            let x = matrix[a][0] * p[0];
            let y = matrix[a][1] * p[1];
            let z = t[a];
            let n = x + y + z;
            let (q, e) = mm_with_operand_scale(n, x.abs() + y.abs() + z.abs()).or_else(|| {
                let d = n * 1000.;
                let r = d.round();
                let err = (d - r).abs();
                (d.is_finite() && r.abs() <= 1_000_000_000. && err <= quantize && quantize <= 0.5)
                    .then_some((r as i64, err))
            })?;
            w[a] = q;
            residual = residual.max(e);
        }
        world.push(w);
    }
    Some((orthogonal::partition(world)?, residual))
}

pub(crate) type SolidBox = [[i64; 3]; 2];
pub(crate) struct JointPlateCells {
    pub scope_id: String,
    pub top_mm: i64,
    pub cells: Vec<SolidBox>,
    pub evidence: Value,
}
pub(crate) fn box_overlap(a: SolidBox, b: SolidBox) -> bool {
    (0..3).all(|i| a[0][i].max(b[0][i]) < a[1][i].min(b[1][i]))
}
pub(crate) fn box_volume(a: SolidBox) -> i128 {
    (0..3).map(|i| i128::from(a[1][i] - a[0][i])).product()
}
fn subtract_box(a: SolidBox, b: SolidBox) -> Vec<SolidBox> {
    if !box_overlap(a, b) {
        return vec![a];
    }
    let lo: [i64; 3] = std::array::from_fn(|i| a[0][i].max(b[0][i]));
    let hi: [i64; 3] = std::array::from_fn(|i| a[1][i].min(b[1][i]));
    let mut pieces = Vec::new();
    let mut inner = a;
    for axis in 0..3 {
        if inner[0][axis] < lo[axis] {
            let mut part = inner;
            part[1][axis] = lo[axis];
            pieces.push(part);
            inner[0][axis] = lo[axis];
        }
        if inner[1][axis] > hi[axis] {
            let mut part = inner;
            part[0][axis] = hi[axis];
            pieces.push(part);
            inner[1][axis] = hi[axis];
        }
    }
    debug_assert_eq!(
        pieces.iter().copied().map(box_volume).sum::<i128>() + box_volume([lo, hi]),
        box_volume(a)
    );
    pieces
}
/// Exact orthogonal source profile cells for intersection accounting only.
pub(crate) fn joint_plate_cells(
    outer: Vec<[i64; 2]>,
    holes: Vec<Vec<[i64; 2]>>,
    bottom: i64,
    top: i64,
) -> Option<Vec<SolidBox>> {
    if top <= bottom {
        return None;
    }
    let lift = |r: orthogonal::Rect| [[r[0][0], r[0][1], bottom], [r[1][0], r[1][1], top]];
    let mut cells = orthogonal::partition(outer)?
        .into_iter()
        .map(lift)
        .collect::<Vec<_>>();
    for hole in holes {
        for cut in orthogonal::partition(hole)?.into_iter().map(lift) {
            let before = cells.iter().copied().map(box_volume).sum::<i128>();
            cells = cells
                .into_iter()
                .flat_map(|c| subtract_box(c, cut))
                .collect();
            if before - cells.iter().copied().map(box_volume).sum::<i128>() != box_volume(cut) {
                return None;
            }
        }
    }
    (!cells.is_empty()).then_some(cells)
}
fn receiving_priority(class: &str) -> u8 {
    match class {
        "column" => 0,
        "beam" => 1,
        "foundation" => 2,
        "slab" | "roof" => 3,
        "door" | "window" | "curtain_wall" => 4,
        "wall" => 5,
        _ => 6,
    }
}
fn overlap(a: &Pick, b: &Pick) -> bool {
    a.gross_parts
        .iter()
        .any(|x| b.gross_parts.iter().any(|y| box_overlap(*x, *y)))
}
fn source_ref_key(v: &Value) -> String {
    json!([
        v["source_sha256"],
        v["record"],
        v["segment"],
        v["occurrence_path"]
    ])
    .to_string()
}
fn unresolved(row: &Value, reason: &str) -> Value {
    json!({"component_candidate_id":row["component_candidate_id"],"semantic_candidates":row["semantic_candidates"],"reason":reason})
}
fn collect_picks(
    req: &Request,
    inventory: &Value,
    candidates: &Value,
    registration: &Value,
    id: &str,
    z: f64,
    allowed_classes: &[String],
    dimensions: &[dimensions::Dimension],
    rules_override: &BTreeMap<String, VerticalRule>,
    levels: Option<&ActualLevelBounds>,
    scope_id: Option<&str>,
    group_by_z: &mut BTreeMap<i64, String>,
    picked: &mut Vec<Pick>,
    pending: &mut Vec<Value>,
) {
    let z_mm = mm(z).map(|(n, _)| n);
    let group = z_mm.map(|z| {
        let n = group_by_z.len() + 1;
        group_by_z
            .entry(z)
            .or_insert_with(|| format!("level-{n}"))
            .clone()
    });

    let bands = candidates["parallel_band_candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    let mut incidence = BTreeMap::<String, usize>::new();
    for band in &bands {
        for r in band["source_segment_references"]
            .as_array()
            .into_iter()
            .flatten()
        {
            *incidence.entry(source_ref_key(r)).or_default() += 1;
        }
    }
    let mut covered = BTreeSet::new();
    for (row, band) in bands.iter().map(|r| (*r, true)).chain(
        candidates["connected_line_candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| (r, false)),
    ) {
        let refs = row["source_segment_references"]
            .as_array()
            .expect("trusted candidate refs");
        if !band && refs.iter().all(|r| covered.contains(&source_ref_key(r))) {
            continue;
        }
        let classes = row["semantic_candidates"]
            .as_array()
            .expect("trusted semantic candidates");
        let Some(class) = classes
            .first()
            .and_then(Value::as_str)
            .filter(|_| classes.len() == 1)
        else {
            pending.push(unresolved(row, "ambiguous_class"));
            continue;
        };
        if !allowed_classes.is_empty() && !allowed_classes.iter().any(|c| c == class) {
            continue;
        }
        if role(class).is_none() {
            pending.push(unresolved(
                row,
                "class_requires_additional_symbol_opening_or_vertical_topology",
            ));
            continue;
        }
        if class == "slab"
            && refs.iter().all(|r| {
                r["layer"].as_str().is_some_and(|l| {
                    l.contains("板厚")
                        || l.to_ascii_lowercase().contains("slab-thickness")
                        || l.to_ascii_lowercase().contains("slab_thickness")
                })
            })
        {
            pending.push(unresolved(
                row,
                "actual_slab_thickness_annotation_is_not_slab_boundary",
            ));
            continue;
        }
        let opening = row["geometry_basis"] == "schedule_and_native_opening_symbol";
        if matches!(class, "door" | "window" | "curtain_wall") && !opening {
            pending.push(unresolved(
                row,
                "opening_requires_actual_schedule_symbol_or_host_evidence",
            ));
            continue;
        }
        let rule = rules_override
            .get(class)
            .or_else(|| req.vertical_rules.get(class))
            .filter(|r| r.height_mm > 0);
        if !inventory["all_native_pages_read"]
            .as_bool()
            .unwrap_or(false)
        {
            pending.push(unresolved(row, "source_inventory_incomplete"));
            continue;
        }
        if band
            && (!req.allow_nominal_band_end_closure
                || (row["source_span_pair_unambiguous"] != true
                    && refs.iter().any(|r| incidence[&source_ref_key(r)] != 1)))
        {
            pending.push(unresolved(
                row,
                "parallel_band_competing_or_end_closure_not_assumed",
            ));
            continue;
        }
        let rect = if band {
            if class == "wall"
                && row["actual_wall_corner_boundary_evidence"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty())
            {
                &row["nominal_wall_corner_closed_bounds_xy_m"]
            } else {
                &row["nominal_overlap_bounds_xy_m"]
            }
        } else {
            &row["nominal_exact_cardinal_rectangle_xy_m"]
        };
        let Some((footprints, err)) =
            map_rectangle(rect, registration, req.nominal_quantization_max_residual_mm)
                .map(|(r, e)| (vec![r], e))
                .or_else(|| {
                    if !band
                        && (row["geometry_basis"] == "closed_planar_line_loop"
                            || row["geometry_basis"] == "closed_drawn_centerline_profile"
                            || row["geometry_basis"]
                                == "actual_native_source_planar_fill_outline_candidate")
                    {
                        map_closed_ring_profile(
                            &row["nominal_outline_xyz_m"],
                            registration,
                            req.nominal_quantization_max_residual_mm,
                        )
                    } else {
                        None
                    }
                })
        else {
            pending.push(unresolved(
                row,
                "open_nonrectangular_or_unregistered_profile",
            ));
            continue;
        };
        let bounds = [
            std::array::from_fn(|k| footprints.iter().map(|r| r[0][k]).min().unwrap()),
            std::array::from_fn(|k| footprints.iter().map(|r| r[1][k]).max().unwrap()),
        ];
        let Some((z, group)) = z_mm.zip(group.clone()) else {
            pending.push(unresolved(
                row,
                "nominal_level_requires_general_coordinate_support",
            ));
            continue;
        };
        let observed = dimensions::choose(
            class,
            bounds,
            dimensions,
            row["component_candidate_id"].as_str().unwrap_or(""),
        );
        let height = if opening {
            row["opening_height_mm"].as_i64()
        } else {
            observed
                .as_ref()
                .map(|(h, _)| *h)
                .or(rule.map(|r| r.height_mm))
        };
        let full_span = levels.is_some_and(|l| {
            l.mode == "span_structure_levels" || l.mode == "owner_bottom_to_structure_top"
        });
        if !full_span && height.is_none() {
            pending.push(unresolved(
                row,
                "vertical_dimension_requires_adjustable_rule",
            ));
            continue;
        }
        let nominal_base = z.checked_add(rule.map_or(0, |r| r.base_offset_mm));
        let (base, top) = if opening {
            let base = row["opening_sill_offset_mm"]
                .as_i64()
                .and_then(|offset| z.checked_add(offset));
            (
                base,
                base.and_then(|b| height.and_then(|h| b.checked_add(h))),
            )
        } else if let Some(l) = levels {
            match l.mode.as_str() {
                "span_structure_levels" => (l.lower_mm, Some(l.upper_mm)),
                "top_structure_level" => (
                    height.and_then(|h| l.upper_mm.checked_sub(h)),
                    Some(l.upper_mm),
                ),
                "owner_bottom_to_structure_top" => (nominal_base, Some(l.upper_mm)),
                _ => (None, None),
            }
        } else if rule.is_some_and(|r| r.base_offset_mm < 0) {
            let top = nominal_base.and_then(|x| rule.and_then(|r| x.checked_add(r.height_mm)));
            (top.and_then(|x| height.and_then(|h| x.checked_sub(h))), top)
        } else {
            (
                nominal_base,
                nominal_base.and_then(|x| height.and_then(|h| x.checked_add(h))),
            )
        };
        let (Some(base), Some(top)) = (base, top) else {
            pending.push(unresolved(row, "vertical_rule_out_of_range"));
            continue;
        };
        if top <= base {
            pending.push(unresolved(row, "source_vertical_interval_not_positive"));
            continue;
        }
        if matches!(
            row["opening_vertical_evidence"]["basis"].as_str(),
            Some(
                "explicit_adjustable_concept_window_sill_not_source_verified"
                    | "host_bound_nominal_drawing_cross_view_window_sill"
            )
        ) && levels.is_some_and(|l| top > l.upper_mm)
        {
            pending.push(unresolved(
                row,
                "adjustable_window_sill_exceeds_nominal_structural_top",
            ));
            continue;
        }
        let gross_parts = footprints
            .iter()
            .map(|r| [[r[0][0], r[0][1], base], [r[1][0], r[1][1], top]])
            .collect();
        if band {
            covered.extend(refs.iter().map(source_ref_key));
        }
        let rough_opening =
            if opening && row["actual_opening_footprint_basis"] == "actual_source_wall_jamb_pair" {
                map_rectangle(
                    &row["rough_opening_footprint_xy_m"],
                    registration,
                    req.nominal_quantization_max_residual_mm,
                )
                .map(|(r, _)| [[r[0][0], r[0][1], base], [r[1][0], r[1][1], top]])
            } else {
                None
            };
        picked.push(Pick {
            candidate: row.clone(),
            source_id: id.into(),
            class: class.into(),
            minimum: [bounds[0][0], bounds[0][1], base],
            maximum: [bounds[1][0], bounds[1][1], top],
            gross_parts,
            rough_opening,
            group,
            level_elevation_mm: z,
            residual_mm: err,
            closure_assumed: band,
            source_scope_id: scope_id.map(str::to_owned),
            vertical_dimension_evidence: if opening{Some(json!({"basis":"actual_opening_schedule_and_instance","source_schedule":row["opening_schedule"],"actual_instance_label":row["actual_instance_label"],"opening_vertical_evidence":row["opening_vertical_evidence"]}))} else {observed.map(|(_, e)| e)},
            vertical_datum_evidence: if opening{None}else{levels.map(|l| l.evidence.clone())},
        });
    }
}

/// Extend a wall only across the XY intersection of its existing source
/// footprint and a previously verified material cell whose actual top is
/// the same floor's structural datum. Preserve gaps in the source footprint,
/// plate holes, unsupported regions and the FFL-based opening footprint.
fn supported_wall_base_extensions<'a>(
    gross: &[SolidBox],
    structure: i64,
    finished: i64,
    supports: impl IntoIterator<Item = &'a (SolidBox, Value)>,
    openings: &[SolidBox],
) -> (Vec<SolidBox>, Vec<Value>) {
    let mut extensions = Vec::<SolidBox>::new();
    let mut evidence = Vec::new();
    if structure >= finished {
        return (extensions, evidence);
    }
    for (support, witness) in supports {
        if support[1][2] != structure
            || !matches!(
                witness["class"].as_str(),
                Some("slab" | "beam" | "column" | "wall")
            )
        {
            continue;
        }
        let mut used = Vec::new();
        for wall in gross.iter().filter(|b| b[0][2] == finished) {
            let b = [
                [
                    wall[0][0].max(support[0][0]),
                    wall[0][1].max(support[0][1]),
                    structure,
                ],
                [
                    wall[1][0].min(support[1][0]),
                    wall[1][1].min(support[1][1]),
                    finished,
                ],
            ];
            if (0..3).any(|k| b[0][k] >= b[1][k]) {
                continue;
            }
            let mut pieces = vec![b];
            // Keep an opening that begins at the finished floor open below
            // it too; do not make a nominal wall threshold under the door.
            for aperture in openings.iter().filter(|b| b[0][2] == finished) {
                let cut = [
                    [aperture[0][0], aperture[0][1], structure],
                    [aperture[1][0], aperture[1][1], finished],
                ];
                pieces = pieces
                    .into_iter()
                    .flat_map(|b| subtract_box(b, cut))
                    .collect();
            }
            for existing in &extensions {
                pieces = pieces
                    .into_iter()
                    .flat_map(|b| subtract_box(b, *existing))
                    .collect();
            }
            used.extend(pieces.iter().copied());
            extensions.extend(pieces);
        }
        if !used.is_empty() {
            evidence.push(json!({"verified_support_component_id":witness["component_id"],"class":witness["class"],"actual_previous_floor_key":witness["actual_previous_floor_key"],"actual_previous_wall_receipt_sha256":witness["actual_previous_wall_receipt_sha256"],"actual_support_cell_mm":support,"nominal_transition_boxes_mm":used}));
        }
    }
    (extensions, evidence)
}

/// The pair and the wall's actual level binding must describe the *same*
/// structural datum; owner FFL remains the native/IFC floor group and the
/// coordinate basis of every filling.
fn source_wall_base_pair(p: &Pick) -> Option<(i64, i64)> {
    if p.class != "wall"
        || p.candidate["nominal_level_basis"] != "source_architectural_finished_floor_candidate"
    {
        return None;
    }
    let datum = p.vertical_datum_evidence.as_ref()?;
    let arch = &p.candidate["architectural_datum_evidence"];
    let base = arch["structural_datum_mm"].as_i64()?;
    let finished = arch["architectural_elevation_mm"].as_i64()?;
    if datum["mode"] != "owner_bottom_to_structure_top"
        || datum["lower"]["nominal_elevation_mm"].as_i64() != Some(base)
        || p.level_elevation_mm != finished
        || p.minimum[2] != finished
        || base >= finished
    {
        return None;
    }
    Some((base, finished))
}

// A source-bound owner finished floor may deliberately have no verified
// structural *lower* datum (for example, the first occupied floor). Its
// actual native wall TOP can nevertheless support the following storey.
// Reuse the already validated datum receipt and selected source scope, never
// a guessed lower foundation height or the generated logical group name.
fn prior_wall_source_level<'a>(
    row: &'a Value,
    collection: &Value,
    datums: Option<&'a Value>,
    current_datum_pin: Option<&str>,
) -> Option<&'a str> {
    if let Some(key) = row["architectural_datum_evidence"]["source_level_key"]
        .as_str()
        .filter(|k| k.starts_with("floor_"))
    {
        return Some(key);
    }
    if row["nominal_level_basis"] != "owner_finished_floor"
        || row["vertical_datum_evidence"]["mode"] != "owner_bottom_to_structure_top"
        || collection["architectural_datum_receipt"]["sha256"].as_str()? != current_datum_pin?
    {
        return None;
    }
    let scope_id = row["source_scope_id"].as_str()?;
    let ffl = row["nominal_level_elevation_mm"].as_i64()?;
    let upper = &row["vertical_datum_evidence"]["upper"];
    let selected = collection["selected_actual_scopes"]
        .as_array()?
        .iter()
        .filter(|r| {
            r["source_id"] == "architectural"
                && r["actual_scope_candidate"]["sheet_grid_candidate_id"] == scope_id
                && r["scope"]["sheet_grid_candidate_id"] == scope_id
                && r["scope"]["nominal_level_basis"] == "owner_finished_floor"
                && r["scope"]["owner_nominal_level_m"]
                    .as_f64()
                    .and_then(mm)
                    .map(|(v, _)| v)
                    == Some(ffl)
                && r["scope"]["vertical_level_binding"]["upper_level_key"] == upper["level_key"]
        })
        .collect::<Vec<_>>();
    if selected.len() != 1 {
        return None;
    }
    let pairs = datums?["paired_architectural_structural_datums"]
        .as_array()?
        .iter()
        .filter(|r| {
            r["state"] == "nominal_source_owner_finished_datum"
                && r["actual_architectural_scope_id"] == scope_id
                && r["architectural_elevation_mm"].as_i64() == Some(ffl)
                && r["upper_structural_level_key"] == upper["level_key"]
                && r["upper_structural_datum_mm"] == upper["nominal_elevation_mm"]
        })
        .collect::<Vec<_>>();
    let [pair] = pairs.as_slice() else {
        return None;
    };
    pair["level_key"]
        .as_str()
        .filter(|k| k.starts_with("floor_"))
}

fn prepare_source_wall_base_transitions(
    picked: &mut [Pick],
    structural_supports: &[(SolidBox, Value)],
    prior_wall_tops: &[(SolidBox, Value)],
    prior_openings: &[SolidBox],
    mode: crate::source_resolution_policy::SourceResolutionMode,
) {
    use crate::source_resolution_policy::{SourceAssumption, SourceAssumptionBasis};
    let openings = picked
        .iter()
        .filter(|p| matches!(p.class.as_str(), "door" | "window" | "curtain_wall"))
        .flat_map(|p| {
            p.rough_opening
                .map(|b| vec![b])
                .unwrap_or_else(|| p.gross_parts.clone())
        })
        .chain(prior_openings.iter().copied())
        .collect::<Vec<_>>();
    for p in picked {
        let Some((base, finished)) = source_wall_base_pair(p) else {
            continue;
        };
        let prior_key = p.candidate["architectural_datum_evidence"]["source_level_key"]
            .as_str()
            .and_then(|k| k.strip_prefix("floor_"))
            .and_then(|n| n.parse::<u32>().ok())
            .filter(|n| *n > 1)
            .map(|n| format!("floor_{}", n - 1));
        let supports = structural_supports
            .iter()
            .filter(|(_, e)| matches!(e["class"].as_str(), Some("beam" | "column" | "slab")))
            .chain(prior_wall_tops.iter().filter(|(_, e)| {
                prior_key.as_deref() == e["actual_previous_floor_key"].as_str()
                    && prior_key.is_some()
            }));
        let (extension, evidence) =
            supported_wall_base_extensions(&p.gross_parts, base, finished, supports, &openings);
        let applied = mode.permits_autonomous_draft() && !extension.is_empty();
        let assumption = SourceAssumption::new(mode,SourceAssumptionBasis::SourceSupportedInference,
            vec![p.candidate["architectural_datum_evidence"].clone(),json!(evidence)],
            "Nominal wall base connection to a verified structural or preceding-wall support top within its authored XY footprint. Building finished floor and source door/window sill heights remain unchanged; no finish layer or surveyed material is inferred.".into());
        p.candidate["actual_wall_base_transition"] = json!({
            "state":if applied {"autonomous_supported_wall_base_extension"} else if extension.is_empty() {"structural_finish_difference_without_verified_wall_support"} else {"supported_wall_base_review_proposal"},
            "source_finished_floor_mm":finished,"actual_same_floor_structural_top_mm":base,
            "source_wall_profile_before_transition_mm":p.gross_parts,
            "nominal_supported_transition_boxes_mm":extension,
            "actual_support_intersections":evidence,"opening_floor_unchanged":true,
            "source_assumption":(!extension.is_empty()).then_some(assumption),"measurement_verified":false
        });
        if applied {
            p.minimum[2] = base;
            let mut remaining = extension;
            // Where the complete wall footprint has a continuous top-face
            // witness, retain one full-height native box rather than adding
            // a needless horizontal seam. Preserve FFL-based jamb sides
            // wherever a source opening touches this wall; its original
            // side cell is consumed by the existing exact host correction.
            for wall in &mut p.gross_parts {
                let adjacent_opening = openings.iter().any(|a| {
                    a[0][2] >= finished
                        && a[0][2] < wall[1][2]
                        && (0..2).all(|k| a[0][k] <= wall[1][k] && wall[0][k] <= a[1][k])
                });
                if adjacent_opening {
                    continue;
                }
                let needed = [
                    [wall[0][0], wall[0][1], base],
                    [wall[1][0], wall[1][1], finished],
                ];
                let uncovered = remaining.iter().fold(vec![needed], |parts, cell| {
                    parts
                        .into_iter()
                        .flat_map(|b| subtract_box(b, *cell))
                        .collect::<Vec<_>>()
                });
                if uncovered.is_empty() {
                    wall[0][2] = base;
                    remaining = remaining
                        .into_iter()
                        .flat_map(|b| subtract_box(b, needed))
                        .collect();
                }
            }
            // Partial or opening-adjacent supports remain exact material
            // cells within the same logical wall. No new logical element.
            p.gross_parts.extend(remaining);
        }
    }
}

pub fn run_draft_request(raw: &[u8]) -> Result<Value> {
    run_draft_request_impl(raw, false).map(|(value, _)| value)
}
pub(crate) fn run_draft_request_published(raw: &[u8]) -> Result<(Value, String)> {
    run_draft_request_impl(raw, true).map(|(value, pin)| (value, pin.expect("published draft pin")))
}
fn publish_draft(
    path: &Path,
    result: Value,
    pin_requested: bool,
) -> Result<(Value, Option<String>)> {
    let bytes = serde_json::to_vec(&result).map_err(|_| bad("source draft receipt encoding"))?;
    std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .and_then(|mut f| std::io::Write::write_all(&mut f, &bytes))
        .map_err(|_| bad("new source draft receipt publication"))?;
    let pin = pin_requested.then(|| crate::agent_loop::hash(&bytes));
    Ok((result, pin))
}
fn run_draft_request_impl(raw: &[u8], pin_requested: bool) -> Result<(Value, Option<String>)> {
    let v = crate::request::strict_json_bounded(raw, 1024 * 1024)
        .map_err(|_| bad("DXF draft request JSON"))?;
    let req: Request = serde_json::from_value(v).map_err(|_| bad("DXF draft request fields"))?;
    if req.schema != "tomoai.dxf-component-draft-request/1"
        || !req.allow_isolated_draft
        || !req.out.is_absolute()
        || (req.sources.is_empty() && req.scoped_registration.is_none())
        || !req.nominal_quantization_max_residual_mm.is_finite()
        || req.nominal_quantization_max_residual_mm < 0.
        || req.nominal_quantization_max_residual_mm > 0.5
    {
        return Err(bad("explicit new isolated DXF concept required"));
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh isolated DXF output required"))?;
    let mut inventories = Vec::new();
    let mut design_confirmation_notices = Vec::<Value>::new();
    let mut picked = Vec::<Pick>::new();
    let mut prior_wall_trim_cells = Vec::<(SolidBox, Value)>::new();
    let mut prior_wall_top_cells = Vec::<(SolidBox, Value)>::new();
    let mut prior_wall_opening_footprints = Vec::<SolidBox>::new();
    let mut source_joint_plate_owners = Vec::<JointPlateCells>::new();
    let joint_requested = req
        .scoped_registration
        .as_ref()
        .is_some_and(|s| s.source_plate_material_ownership.is_some());
    let mut pending = Vec::new();
    let mut group_by_z = BTreeMap::<i64, String>::new();
    if let Some(selected) = &req.scoped_registration {
        if let Some(pin) = &selected.source_plate_material_ownership {
            if !req.join_overlapping_material
                || selected
                    .selections
                    .iter()
                    .any(|s| s.allowed_classes != ["beam"])
            {
                return Err(bad(
                    "source plate joint ownership is only for actual beam material stage",
                ));
            }
            let table = selected
                .level_table_receipt
                .as_ref()
                .ok_or_else(|| bad("source plate joint level receipt"))?;
            #[cfg(not(target_arch = "wasm32"))]
            {
                source_joint_plate_owners = crate::dxf_source_joint_material::plate_ownership(
                    &pin.path,
                    &pin.sha256,
                    &selected.registration,
                    &selected.registration_sha256,
                    &table.path,
                    &table.sha256,
                    &selected.inventories,
                    &req.native,
                    &req.native_sha256,
                )?;
            }
            #[cfg(target_arch = "wasm32")]
            {
                let _ = (pin, table);
                return Err(bad("source plate ownership requires native host"));
            }
        }
        let registration = crate::dxf_sheet_registration::read_case_metadata(
            &selected.registration,
            &selected.registration_sha256,
        )?;
        if registration["schema"] != "tomoai.dxf-sheet-registration/1" {
            return Err(bad("actual sheet registration schema"));
        }
        fs::create_dir(req.out.join("collection"))
            .map_err(|_| bad("new scoped collection output"))?;
        let mut bound_scopes = Vec::new();
        let mut review_maps = BTreeMap::new();
        if !selected.review_alignment_proposals.is_empty() && req.native_append_stage {
            return Err(bad(
                "unconfirmed review alignment must remain an isolated draft",
            ));
        }
        for proposal in &selected.review_alignment_proposals {
            let bound = registration["source_sheet_comparisons"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|r| {
                    r["source_id"] == proposal.source_id
                        && r["sheet_grid_candidate_id"] == proposal.sheet_grid_candidate_id
                })
                .ok_or_else(|| {
                    bad("review alignment must refer to actual registered source inventory scope")
                })?;
            if bound["comparison"]["nominal_mapping"].is_object() {
                return Err(bad("review alignment only replaces an unresolved mapping"));
            }
            let mapping = proposal.mapping()?;
            if review_maps
                .insert(
                    (
                        proposal.source_id.clone(),
                        proposal.sheet_grid_candidate_id.clone(),
                    ),
                    mapping.clone(),
                )
                .is_some()
            {
                return Err(bad("one review alignment per source scope"));
            }
            design_confirmation_notices.push(json!({"kind":"explicit_adjustable_nominal_alignment_proposal","classification":"evidence_insufficient",
               "source_id":proposal.source_id,"source_scope_id":proposal.sheet_grid_candidate_id,"mapping":mapping,
               "requires_architect_confirmation":true,"physical_registration_verified":false}));
        }

        let level_table = selected
            .level_table_receipt
            .as_ref()
            .map(|pin| {
                let table =
                    crate::dxf_sheet_registration::read_case_metadata(&pin.path, &pin.sha256)?;
                if table["schema"] != "tomoai.dxf-source-level-tables/1"
                    || !selected.inventories.iter().any(|i| {
                        table["source_id"] == i.source_id
                            && table["native_sha256"]
                                == i.source_native_sha256
                                    .as_deref()
                                    .unwrap_or(&req.native_sha256)
                            && table["source_sha256"] == i.source_sha256
                            && table["inventory_sha256"] == i.inventory_sha256
                    })
                {
                    return Err(bad("actual source level table identity differs"));
                }
                Ok(table)
            })
            .transpose()?;

        let architectural_datums = selected
            .architectural_datum_receipt
            .as_ref()
            .map(|pin| {
                let d = crate::dxf_sheet_registration::read_case_metadata(&pin.path, &pin.sha256)?;
                if d["schema"] != "tomoai.local-source-vertical-datum-reconciliation/1"
                    || d["actual_structural_table_sha256"]
                        != selected
                            .level_table_receipt
                            .as_ref()
                            .map(|p| p.sha256.as_str())
                            .unwrap_or("")
                    || !selected.inventories.iter().any(|i| {
                        d["architectural_source_sha256"] == i.source_sha256
                            && d["architectural_inventory_sha256"] == i.inventory_sha256
                    })
                    || !selected.inventories.iter().any(|i| {
                        d["structural_source_sha256"] == i.source_sha256
                            && d["structural_inventory_sha256"] == i.inventory_sha256
                    })
                {
                    return Err(bad(
                        "actual architectural datum/source inventory binding differs",
                    ));
                }
                Ok(d)
            })
            .transpose()?;
        let mut accepted_supports = Vec::<Value>::new();
        #[cfg(not(target_arch = "wasm32"))]
        let mut actual_support_receipts = Vec::new();
        for pin in &selected.support_component_receipts {
            if crate::reference_runner::digest_file(&pin.path, 128 * 1024 * 1024)? != pin.sha256 {
                return Err(bad("source slab support receipt pin differs"));
            }
            let d: Value = serde_json::from_slice(
                &fs::read(&pin.path).map_err(|_| bad("source slab support receipt read"))?,
            )
            .map_err(|_| bad("source slab support receipt JSON"))?;
            let cp = pin
                .path
                .parent()
                .ok_or_else(|| bad("source slab support directory"))?
                .join("native/document/master.checkpoint.json");
            if d["schema"] != "tomoai.dxf-component-draft/1"
                || d["native_geometry_written"] != true
                || d["native_result"]["native_document"]["native_graph_verified"] != true
                || crate::reference_runner::digest_file(
                    &cp,
                    crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
                )? != d["native_checkpoint_sha256"].as_str().unwrap_or("")
            {
                return Err(bad("source slab support checkpoint binding differs"));
            }
            // A prior envelope's actual native wall tops are continuation
            // witnesses, not wall-trim obstacles. Require the very same
            // source registration/coordinate frame and actual bound walls.
            let prior_walls = d["accepted_component_candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|c| {
                    c["class"] == "wall"
                        && c["source_id"] == "architectural"
                        && c["native_binding_verified"] == true
                })
                .collect::<Vec<_>>();
            let has_fill = d["accepted_component_candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|c| {
                    c["native_binding_verified"] == true
                        && c["source_id"] == "architectural"
                        && matches!(
                            c["class"].as_str(),
                            Some("door" | "window" | "curtain_wall")
                        )
                });
            if (!prior_walls.is_empty() || has_fill)
                && d["source_collection"] == "collection/collection.json"
            {
                let collection = pin
                    .path
                    .parent()
                    .unwrap()
                    .join("collection/collection.json");
                if crate::reference_runner::digest_file(&collection, 128 * 1024 * 1024)
                    .ok()
                    .as_deref()
                    == d["source_collection_sha256"].as_str()
                    && d["source_collection_sha256"].is_string()
                {
                    let source_collection = fs::read(&collection)
                        .ok()
                        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
                    if source_collection
                        .as_ref()
                        .is_some_and(|v| v["registration_sha256"] == selected.registration_sha256)
                    {
                        // Wall-only jamb supplements have no filling Pick of
                        // their own. The same actual source registration's
                        // current-floor native filling receipt is already
                        // supplied as support. Keep its original rough
                        // aperture (or exact filling footprint) in the
                        // opening mask so both host sides retain FFL cells.
                        for c in d["accepted_component_candidates"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|c| {
                                c["native_binding_verified"] == true
                                    && c["source_id"] == "architectural"
                                    && matches!(
                                        c["class"].as_str(),
                                        Some("door" | "window" | "curtain_wall")
                                    )
                            })
                        {
                            if let Ok(b) = serde_json::from_value::<SolidBox>(
                                c["rough_opening_world_bounds_mm"].clone(),
                            ) {
                                prior_wall_opening_footprints.push(b);
                            } else {
                                prior_wall_opening_footprints.extend(
                                    c["actual_material_boxes_mm"]
                                        .as_array()
                                        .into_iter()
                                        .flatten()
                                        .filter_map(|b| {
                                            serde_json::from_value::<SolidBox>(b.clone()).ok()
                                        }),
                                );
                            }
                        }
                        for c in prior_walls {
                            let Some(previous_key) = prior_wall_source_level(
                                c,
                                source_collection
                                    .as_ref()
                                    .expect("matched source collection"),
                                architectural_datums.as_deref(),
                                selected
                                    .architectural_datum_receipt
                                    .as_ref()
                                    .map(|p| p.sha256.as_str()),
                            ) else {
                                continue;
                            };
                            let Some(top) = c["vertical_datum_evidence"]["upper"]
                                ["nominal_elevation_mm"]
                                .as_i64()
                            else {
                                continue;
                            };
                            let Some(cells) = c["actual_material_boxes_mm"].as_array() else {
                                continue;
                            };
                            if cells.len() as u64 != c["native_part_count"].as_u64().unwrap_or(0)
                                || cells.len()
                                    != c["native_occurrences"].as_array().map_or(0, Vec::len)
                            {
                                continue;
                            }
                            for cell in cells {
                                let b: SolidBox = serde_json::from_value(cell.clone())
                                    .map_err(|_| bad("verified prior wall top cell"))?;
                                if b[1][2] == top && box_volume(b) > 0 {
                                    prior_wall_top_cells.push((b,json!({"class":"wall","component_id":c["component_id"],"actual_previous_floor_key":previous_key,"actual_previous_wall_receipt_sha256":pin.sha256,"actual_material_box_mm":cell})));
                                }
                            }
                        }
                    }
                }
            }
            accepted_supports.extend(
                d["accepted_component_candidates"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|c| c["native_binding_verified"] == true)
                    .cloned(),
            );
            #[cfg(not(target_arch = "wasm32"))]
            actual_support_receipts.push((pin.path.clone(), pin.sha256.clone(), d));
        }
        if selected.trim_new_walls_against_verified_rectangular_supports {
            if !req.join_overlapping_material {
                return Err(bad(
                    "prior wall material join requires explicit join policy",
                ));
            }
            #[cfg(not(target_arch = "wasm32"))]
            prior_wall_trim_cells.extend(crate::dxf_source_joint_material::envelope_plate_cells(
                &actual_support_receipts,
            )?);
            let autonomous_wall_supplement = req.source_resolution_mode.permits_autonomous_draft()
                && selected.selections.iter().all(|s| {
                    s.derive_source_opening_adjacent_wall_faces && s.allowed_classes == ["wall"]
                });
            for c in &accepted_supports {
                let incumbent_envelope = autonomous_wall_supplement
                    && matches!(
                        c["class"].as_str(),
                        Some("wall" | "door" | "window" | "curtain_wall")
                    );
                if !(incumbent_envelope || matches!(c["class"].as_str(),Some("column"|"beam"|"slab"))) ||
                    c["material_join_basis"]!="preserve_receiving_component_cross_section_and_trim_lower_priority_rectangular_material" {
                    continue;
                }
                let Some(cells) = c["actual_material_boxes_mm"].as_array() else {
                    continue;
                };
                if cells.len() as u64 != c["native_part_count"].as_u64().unwrap_or(0)
                    || cells.len() != c["native_occurrences"].as_array().map_or(0, Vec::len)
                {
                    continue;
                }
                for cell in cells {
                    let b: SolidBox = serde_json::from_value(cell.clone())
                        .map_err(|_| bad("verified source rectangular material cell"))?;
                    if box_volume(b) > 0 {
                        prior_wall_trim_cells.push((b,json!({"component_id":c["component_id"],"class":c["class"],"actual_material_box_mm":cell,"native_occurrences":c["native_occurrences"]})));
                    }
                }
            }
        }
        for source in &selected.inventories {
            if !selected
                .selections
                .iter()
                .any(|s| s.source_id == source.source_id)
            {
                inventories.push(crate::dxf_sheet_registration::verified_inventory_receipt(
                    source,
                    &req.native,
                    &req.native_sha256,
                )?);
                continue;
            }
            let inventory = crate::dxf_sheet_registration::load_inventory(
                source,
                &req.native,
                &req.native_sha256,
            )?;
            inventories.push(json!({"source_id":source.source_id,"source_sha256":source.source_sha256,"inventory_sha256":source.inventory_sha256,"all_native_pages_read":inventory["all_native_pages_read"]}));
            for sel in selected
                .selections
                .iter()
                .filter(|s| s.source_id == source.source_id)
            {
                let bound = registration["source_sheet_comparisons"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|r| {
                        r["source_id"] == source.source_id
                            && r["source_sha256"] == source.source_sha256
                            && r["inventory_sha256"] == source.inventory_sha256
                            && r["sheet_grid_candidate_id"] == sel.sheet_grid_candidate_id
                    })
                    .ok_or_else(|| bad("selected actual sheet registration absent"))?;
                let scope = inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|s| s["sheet_grid_candidate_id"] == sel.sheet_grid_candidate_id)
                    .ok_or_else(|| bad("selected actual inventory sheet absent"))?;
                let mapping = review_maps
                    .get(&(sel.source_id.clone(), sel.sheet_grid_candidate_id.clone()))
                    .unwrap_or(&bound["comparison"]["nominal_mapping"]);
                if !mapping.is_object() {
                    pending.push(json!({"source_id":source.source_id,"sheet_grid_candidate_id":sel.sheet_grid_candidate_id,"reason":"nominal_sheet_alignment_unresolved"}));
                    continue;
                }
                let bounds: [f64; 4] = serde_json::from_value(scope["grid_bounds_xy_m"].clone())
                    .map_err(|_| bad("actual source grid bounds"))?;
                let mut candidates =
                    crate::dxf_sheet_registration::scoped_component_candidates_cached(
                        &inventory,
                        &sel.sheet_grid_candidate_id,
                        bounds,
                        req.nominal_quantization_max_residual_mm * 0.001,
                        mapping,
                        &sel.allowed_classes,
                    )?;
                if sel.allowed_classes.iter().any(|c| c == "foundation") {
                    for r in candidates["connected_line_candidates"]
                        .as_array_mut()
                        .unwrap()
                    {
                        if r["semantic_candidates"] == json!(["slab"])
                            && r["source_segment_references"].as_array().is_some_and(|rs| {
                                !rs.is_empty()
                                    && rs.iter().all(|x| {
                                        x["layer"].as_str().is_some_and(|l| {
                                            l.contains("筏板")
                                                || l.to_ascii_lowercase().contains("raft")
                                        })
                                    })
                            })
                        {
                            let id = crate::agent_loop::hash(
                                &serde_json::to_vec(&json!([
                                    r["component_candidate_id"],
                                    "foundation"
                                ]))
                                .unwrap(),
                            );
                            r["component_candidate_id"] = json!(id);
                            r["semantic_candidates"] = json!(["foundation"]);
                            r["source_reclassification_basis"] =
                                json!("explicit_raft_foundation_source_layer");
                        }
                    }
                }
                let path = req.out.join(format!(
                    "scope-{:03}-candidate.json",
                    bound_scopes.len() + 1
                ));
                let map = json!({"registration_state":"nominal_automatic_candidate","nominal_transform_to_reference_m":mapping});
                let mut dims = dimensions::candidates(&inventory, scope, mapping);
                if sel.allowed_classes.iter().any(|c| c == "foundation") {
                    dims.extend(dimensions::foundation_notes(&inventory, scope, mapping));
                }
                let mut references = Vec::<(Value, Value)>::new();
                for id in &sel.dimension_evidence_scope_ids {
                    let Some(other_scope) = inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|s| s["sheet_grid_candidate_id"] == *id)
                    else {
                        continue;
                    };
                    let Some(other) = registration["source_sheet_comparisons"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|r| {
                            r["source_id"] == source.source_id
                                && r["source_sha256"] == source.source_sha256
                                && r["inventory_sha256"] == source.inventory_sha256
                                && r["sheet_grid_candidate_id"] == *id
                        })
                    else {
                        continue;
                    };
                    let m = review_maps
                        .get(&(sel.source_id.clone(), id.clone()))
                        .unwrap_or(&other["comparison"]["nominal_mapping"]);
                    if m.is_object() {
                        dims.extend(dimensions::candidates(&inventory, other_scope, m));
                        references.push((other_scope.clone(), m.clone()));
                    }
                }

                let actual_beam_widths = dimensions::beam_width_evidence(&dims);
                if sel.derive_source_slab_panels
                    || sel.allowed_classes.is_empty()
                    || sel.allowed_classes.iter().any(|c| c == "beam")
                {
                    let bands = crate::dxf_semantic_inventory::observed_width_beam_bands(
                        &inventory,
                        bounds,
                        req.nominal_quantization_max_residual_mm * 0.001,
                        &actual_beam_widths,
                    );
                    if !bands.is_empty() {
                        let target = candidates["parallel_band_candidates"]
                            .as_array_mut()
                            .expect("actual source bands");
                        target.retain(|r| r["semantic_candidates"] != json!(["beam"]));
                        target.extend(bands);
                        candidates["beam_pairing_basis"]=json!("actual observed structural section widths; compatible parallel source edge overlaps incl authored layer boundaries; unresolved alternatives retained as connected source candidates");
                    }
                }
                if sel.derive_source_opening_adjacent_wall_faces
                    || sel.allowed_classes.is_empty()
                    || sel
                        .allowed_classes
                        .iter()
                        .any(|c| matches!(c.as_str(), "door" | "window" | "curtain_wall"))
                {
                    let openings = crate::dxf_sheet_registration::scoped_source_openings_cached(
                        &inventory,
                        &sel.sheet_grid_candidate_id,
                        bounds,
                        req.nominal_quantization_max_residual_mm * 0.001,
                    );
                    let mut selected_openings = openings["accepted_candidates"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .cloned()
                        .collect::<Vec<_>>();
                    let autonomous_sill = req.source_resolution_mode.permits_autonomous_draft()
                        && req.adjustable_window_sill_concept_mm.is_none();
                    if let Some(sill) = req
                        .adjustable_window_sill_concept_mm
                        .or(autonomous_sill.then_some(900))
                    {
                        if sill < 0 {
                            return Err(bad("adjustable nominal window sill must be nonnegative"));
                        }
                        for candidate in openings["unresolved_candidates"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|r| {
                                r["reason"] == "window_sill_not_resolved_from_source_note_and_code"
                                    && r["rough_opening_footprint_xy_m"].is_array()
                                    && r["nominal_exact_cardinal_rectangle_xy_m"].is_array()
                                    && (!autonomous_sill
                                        || autonomous_ordinary_window_sill(r) == Some(sill))
                                    && (!autonomous_sill
                                        || !sel.source_window_sill_bindings.iter().any(|b| {
                                            r["actual_instance_label"]["native_row"]["source"]
                                                == b.source_record
                                                && r["actual_instance_label"]["native_row"]
                                                    ["occurrence_path"]
                                                    == json!(b.occurrence_path)
                                        }))
                                    && (!req.adjustable_window_sill_actual_jamb_only
                                        || r["actual_opening_footprint_basis"]
                                            == "actual_source_wall_jamb_pair")
                            })
                        {
                            let Some(height) = candidate["source_schedule"]["height_mm"].as_i64()
                            else {
                                continue;
                            };
                            let mut c = candidate.clone();
                            let label = &candidate["actual_instance_label"]["native_row"];
                            c["component_candidate_id"] = json!(crate::agent_loop::hash(
                                &serde_json::to_vec(&json!([
                                    inventory["source_sha256"],
                                    label["source"],
                                    label["occurrence_path"],
                                    candidate["class"]
                                ]))
                                .unwrap()
                            ));
                            c["semantic_candidates"] = json!([candidate["class"]]);
                            c["geometry_basis"] = json!("schedule_and_native_opening_symbol");
                            c["opening_schedule"] = candidate["source_schedule"].clone();
                            c["opening_height_mm"] = json!(height);
                            c["opening_sill_offset_mm"] = json!(sill);
                            c["opening_vertical_evidence"] = json!({"basis":"explicit_adjustable_concept_window_sill_not_source_verified","nominal_sill_mm":sill,"measurement_verified":false,"requires_architect_confirmation":true});
                            if autonomous_sill {
                                let assumption = crate::source_resolution_policy::SourceAssumption::new(
                                    req.source_resolution_mode,
                                    crate::source_resolution_policy::SourceAssumptionBasis::ArchitecturalNominalPrior,
                                    vec![candidate["actual_instance_label"].clone(), candidate["actual_wall_jamb_references"].clone(), candidate["source_schedule"].clone()],
                                    format!("Editable nominal ordinary-window sill {sill} mm above finished floor; source sill absent, not measured."),
                                );
                                c["opening_vertical_evidence"]["source_assumption"] =
                                    json!(assumption);
                            }
                            c["semantic_verified"] = json!(false);
                            c["measurement_verified"] = json!(false);
                            design_confirmation_notices.push(json!({"kind":"adjustable_window_sill_concept","classification":"evidence_insufficient","source_component_candidate_id":c["component_candidate_id"],"actual_source_schedule":candidate["source_schedule"],"actual_instance_label":candidate["actual_instance_label"],"nominal_sill_mm":sill,"actual_sill_verified":false,"requires_architect_confirmation":true}));
                            selected_openings.push(c);
                        }
                    }
                    if !sel.source_window_sill_bindings.is_empty() {
                        if req.adjustable_window_sill_concept_mm.is_some() {
                            return Err(bad("source window sill bindings cannot mix with general adjustable sill concept"));
                        }
                        let level_mm = mm(sel.owner_nominal_level_m)
                            .ok_or_else(|| bad("source window sill requires nominal storey datum"))?
                            .0;
                        let unresolved = openings["unresolved_candidates"]
                            .as_array()
                            .map(Vec::as_slice)
                            .unwrap_or(&[]);
                        let mut ids = BTreeSet::new();
                        for binding in &sel.source_window_sill_bindings {
                            let c = resolve_bound_window_sill(
                                binding,
                                &inventory,
                                &sel.sheet_grid_candidate_id,
                                level_mm,
                                unresolved,
                            )?;
                            let id = c["component_candidate_id"].as_str().unwrap().to_owned();
                            if !ids.insert(id) {
                                return Err(bad(
                                    "duplicate source window sill binding in one scope",
                                ));
                            }
                            selected_openings.push(c);
                        }
                    }
                    candidates["connected_line_candidates"]
                        .as_array_mut()
                        .expect("source connected candidates")
                        .extend(selected_openings.iter().cloned());
                    pending.extend(
                        openings["unresolved_candidates"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|row| {
                                let label = &row["actual_instance_label"]["native_row"];
                                !(autonomous_sill
                                    && row["reason"]
                                        == "window_sill_not_resolved_from_source_note_and_code"
                                    && selected_openings.iter().any(|c| {
                                        c["actual_instance_label"] == row["actual_instance_label"]
                                    }))
                                    && !sel.source_window_sill_bindings.iter().any(|binding| {
                                        row["reason"]
                                            == "window_sill_not_resolved_from_source_note_and_code"
                                            && row["class"] == "window"
                                            && label["source"] == binding.source_record
                                            && label["occurrence_path"]
                                                == json!(binding.occurrence_path)
                                    })
                            })
                            .cloned(),
                    );
                    if sel.derive_source_opening_adjacent_wall_faces {
                        if sel.allowed_classes != ["wall"] {
                            return Err(bad(
                                "source jamb wall supplement requires explicit wall-only selection",
                            ));
                        }
                        let mut wall_openings = openings.as_ref().clone();
                        // Preserve the legacy default. Explicit cross-view bindings
                        // admit those same selected openings into the wall-only route.
                        if req.source_resolution_mode.permits_autonomous_draft() {
                            // Only supplement a source opening actually written in the
                            // immediately preceding isolated envelope, same scope and level.
                            selected_openings.retain(|opening| {
                                accepted_supports.iter().any(|prior| {
                                    prior["native_binding_verified"] == true
                                        && source_opening_candidate_matches_prior_role(
                                            opening, prior,
                                        )
                                        && prior["source_id"] == sel.source_id
                                        && prior["source_scope_id"] == sel.sheet_grid_candidate_id
                                        && prior["logical_level_instance"]
                                            == json!(sel.logical_level_instance)
                                        && prior["source_component_candidate_id"]
                                            == opening["component_candidate_id"]
                                })
                            });
                            wall_openings["accepted_candidates"] = json!(selected_openings);
                        } else if !sel.source_window_sill_bindings.is_empty() {
                            wall_openings["accepted_candidates"] = json!(selected_openings);
                        }
                        candidates["parallel_band_candidates"] = json!(
                            crate::dxf_semantic_inventory::source_opening_adjacent_wall_faces(
                                &inventory,
                                bounds,
                                &wall_openings,
                                req.nominal_quantization_max_residual_mm * 0.001
                            )
                        );
                        candidates["connected_line_candidates"] = json!([]);
                    }
                    candidates["opening_source_evidence"] =
                        std::sync::Arc::unwrap_or_clone(openings);
                }
                let mut beam_rects = candidates["parallel_band_candidates"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|r| r["semantic_candidates"] == json!(["beam"]))
                    .filter_map(|r| {
                        Some((
                            r["component_candidate_id"].as_str()?.to_owned(),
                            map_rectangle(
                                &r["nominal_overlap_bounds_xy_m"],
                                &map,
                                req.nominal_quantization_max_residual_mm,
                            )?
                            .0,
                        ))
                    })
                    .collect::<Vec<_>>();
                // Also bind actual closed rectangular beam outlines, not
                // only paired-edge bands. Preserve prior band behavior where
                // a band already describes this identical physical rectangle.
                for r in candidates["connected_line_candidates"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|r| {
                        r["semantic_candidates"] == json!(["beam"])
                            && r["geometry_basis"] == "closed_planar_line_loop"
                    })
                {
                    let Some(id) = r["component_candidate_id"].as_str() else {
                        continue;
                    };
                    let Some((rect, _)) = map_rectangle(
                        &r["nominal_exact_cardinal_rectangle_xy_m"],
                        &map,
                        req.nominal_quantization_max_residual_mm,
                    ) else {
                        continue;
                    };
                    if !beam_rects.iter().any(|(_, b)| *b == rect) {
                        beam_rects.push((id.to_owned(), rect));
                    }
                }
                dimensions::bind_oriented_beam_annotations(&mut dims, &beam_rects);
                candidates["oriented_beam_annotation_binding_count"] = json!(beam_rects
                    .iter()
                    .filter(|(id, rect)| dimensions::choose("beam", *rect, &dims, id).is_some())
                    .count());
                let levels = sel
                    .vertical_level_binding
                    .as_ref()
                    .map(|b| {
                        level_bounds(
                            b,
                            level_table
                                .as_ref()
                                .ok_or_else(|| bad("source level evidence required"))?,
                            &selected
                                .level_table_receipt
                                .as_ref()
                                .ok_or_else(|| bad("source level receipt required"))?
                                .sha256,
                        )
                    })
                    .transpose()?;
                let basis = sel
                    .nominal_level_basis
                    .as_deref()
                    .unwrap_or("owner_nominal_level_or_adjustable_zero_datum");
                let architectural_datum = if let Some(key) = sel.architectural_level_key.as_deref()
                {
                    let d = architectural_datums
                        .as_ref()
                        .ok_or_else(|| bad("actual architectural datum receipt required"))?;
                    if d["architectural_source_sha256"] != source.source_sha256
                        || d["architectural_inventory_sha256"] != source.inventory_sha256
                    {
                        return Err(bad("architectural datum scope source differs"));
                    }
                    let pairs = d["paired_architectural_structural_datums"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|r| {
                            r["level_key"] == key && r["state"] == "nominal_source_datum_pair"
                        })
                        .collect::<Vec<_>>();
                    if pairs.len() != 1
                        || pairs[0]["architectural_elevation_mm"].as_i64()
                            != mm(sel.owner_nominal_level_m).map(|(v, _)| v)
                    {
                        return Err(bad(
                            "nominal architectural finished level differs from actual datum pair",
                        ));
                    }
                    Some(
                        json!({"actual_architectural_datum_receipt_sha256":selected.architectural_datum_receipt.as_ref().unwrap().sha256,"source_level_key":key,"architectural_elevation_mm":pairs[0]["architectural_elevation_mm"],"structural_datum_mm":pairs[0]["structural_datum_mm"],"basis":pairs[0]["basis"],"measurement_verified":false}),
                    )
                } else {
                    None
                };
                match basis {
                    "source_architectural_finished_floor_candidate"
                        if architectural_datum.is_some() => {}
                    "owner_finished_floor"
                    | "explicit_adjustable_nominal"
                    | "owner_nominal_level_or_adjustable_zero_datum" => {}
                    "source_structural_interval_lower" | "source_structural_interval_upper" => {
                        let actual = levels.as_ref().and_then(|l| {
                            if basis == "source_structural_interval_lower" {
                                l.lower_mm
                            } else {
                                Some(l.upper_mm)
                            }
                        });
                        if actual.is_none()
                            || actual != mm(sel.owner_nominal_level_m).map(|(n, _)| n)
                        {
                            return Err(bad("nominal source group differs from selected actual structural datum"));
                        }
                    }
                    _ => return Err(bad("unknown nominal level source basis")),
                }
                let picked_before = picked.len();
                if sel.derive_source_slab_panels {
                    let l = levels
                        .as_ref()
                        .filter(|l| l.mode == "top_structure_level")
                        .ok_or_else(|| bad("actual structural target slab datum required"))?;
                    let z = mm(sel.owner_nominal_level_m)
                        .ok_or_else(|| bad("source slab nominal level"))?
                        .0;
                    let n = group_by_z.len() + 1;
                    let group = group_by_z
                        .entry(z)
                        .or_insert_with(|| format!("level-{n}"))
                        .clone();
                    let footprint_candidates = candidates["parallel_band_candidates"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|r| {
                            r["semantic_candidates"] == json!(["beam"])
                                && r["source_span_pair_unambiguous"] == true
                                && r["geometry_basis"] == "observed_width_parallel_source_edges"
                        })
                        .filter_map(|r| {
                            map_rectangle(
                                &r["nominal_overlap_bounds_xy_m"],
                                &map,
                                req.nominal_quantization_max_residual_mm,
                            )
                            .map(|(rect, _)| (rect, r.clone()))
                        })
                        .chain(
                            candidates["connected_line_candidates"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter(|r| {
                                    r["semantic_candidates"] == json!(["column"])
                                        && (r["geometry_basis"] == "closed_planar_line_loop"
                                            || r["geometry_basis"]
                                                == "closed_drawn_centerline_profile")
                                })
                                .filter_map(|r| {
                                    // Only an actual exact cardinal rectangle is admitted as
                                    // a panel boundary. The column role is not a load proof.
                                    map_rectangle(
                                        &r["nominal_exact_cardinal_rectangle_xy_m"],
                                        &map,
                                        req.nominal_quantization_max_residual_mm,
                                    )
                                    .map(|(rect, _)| (rect, r.clone()))
                                }),
                        )
                        .collect::<Vec<_>>();
                    let (panels, unresolved) = source_slabs::derive(
                        &inventory,
                        scope,
                        mapping,
                        &references,
                        &accepted_supports,
                        l.upper_mm,
                        &footprint_candidates,
                        req.source_resolution_mode,
                    );
                    pending.extend(unresolved);
                    for panel in panels {
                        let top = l
                            .upper_mm
                            .checked_sub(panel.top_drop_mm)
                            .ok_or_else(|| bad("source slab local top offset"))?;
                        let base = top
                            .checked_sub(panel.thickness)
                            .ok_or_else(|| bad("source slab thickness interval"))?;
                        let gross_parts = panel
                            .rects
                            .iter()
                            .map(|r| [[r[0][0], r[0][1], base], [r[1][0], r[1][1], top]])
                            .collect::<Vec<_>>();
                        let minimum = std::array::from_fn(|k| {
                            gross_parts.iter().map(|r| r[0][k]).min().unwrap()
                        });
                        let maximum = std::array::from_fn(|k| {
                            gross_parts.iter().map(|r| r[1][k]).max().unwrap()
                        });
                        picked.push(Pick {
                            candidate: panel.candidate,
                            source_id: source.source_id.clone(),
                            class: "slab".into(),
                            minimum,
                            maximum,
                            gross_parts,
                            rough_opening: None,
                            group: group.clone(),
                            level_elevation_mm: z,
                            residual_mm: 0.,
                            closure_assumed: false,
                            source_scope_id: Some(sel.sheet_grid_candidate_id.clone()),
                            vertical_dimension_evidence: Some(panel.evidence),
                            vertical_datum_evidence: Some({
                                let mut datum = l.evidence.clone();
                                datum["actual_nominal_local_top_mm"] = json!(top);
                                datum["actual_nominal_top_drop_mm"] = json!(panel.top_drop_mm);
                                datum
                            }),
                        });
                    }
                }
                save(&path, &candidates)?;
                collect_picks(
                    &req,
                    &inventory,
                    &candidates,
                    &map,
                    &source.source_id,
                    sel.owner_nominal_level_m,
                    &sel.allowed_classes,
                    &dims,
                    &sel.vertical_rules_override,
                    levels.as_ref(),
                    Some(&sel.sheet_grid_candidate_id),
                    &mut group_by_z,
                    &mut picked,
                    &mut pending,
                );
                let nominal_region_admission = if sel.nominal_component_regions_mm.is_empty() {
                    Value::Null
                } else {
                    if sel
                        .nominal_component_regions_mm
                        .iter()
                        .any(|r| r[0][0] >= r[1][0] || r[0][1] >= r[1][1])
                    {
                        return Err(bad("positive nominal source region required"));
                    }
                    let current = picked.split_off(picked_before);
                    let total = current.len();
                    for mut p in current {
                        // A region must contain all actual material cells and
                        // the complete rough opening when one is known.
                        // Never crop a connected source component at a domain edge.
                        let contained = |r: &[[i64; 2]; 2], b: &SolidBox| {
                            (0..2).all(|i| r[0][i] <= b[0][i] && b[1][i] <= r[1][i])
                        };
                        if let Some(region) = sel.nominal_component_regions_mm.iter().find(|r| {
                            p.gross_parts.iter().all(|b| contained(r, b))
                                && p.rough_opening.as_ref().is_none_or(|b| contained(r, b))
                        }) {
                            p.candidate["actual_selected_nominal_region_mm"] = json!(region);
                            picked.push(p);
                        } else {
                            let mut row = unresolved(
                                &p.candidate,
                                "source_component_outside_or_crosses_selected_nominal_regions",
                            );
                            row["actual_nominal_world_bounds_mm"] = json!([p.minimum, p.maximum]);
                            row["caller_selected_nominal_regions_mm"] =
                                json!(sel.nominal_component_regions_mm);
                            pending.push(row);
                        }
                    }
                    let admitted = picked.len() - picked_before;
                    json!({"mode":"whole_source_candidate_in_one_caller_selected_nominal_region","actual_candidate_count_before_region_admission":total,"admitted":admitted,"retained_outside_or_cross_region":total-admitted,"source_geometry_clipped":false,"physical_registration_verified":false})
                };
                for p in &mut picked[picked_before..] {
                    let r = &mut p.candidate;
                    r["nominal_level_basis"] = json!(basis);
                    if let Some(e) = &architectural_datum {
                        r["architectural_datum_evidence"] = e.clone();
                    }
                    if let Some(level_instance) = &sel.logical_level_instance {
                        let l=levels.as_ref().ok_or_else(|| bad("repeated source logical level needs actual structural level binding"))?;
                        if level_instance.is_empty() {
                            return Err(bad("empty explicit source level instance"));
                        }
                        let original = r["component_candidate_id"].clone();
                        r["source_component_candidate_id"] = original.clone();
                        r["logical_level_instance"] = json!(level_instance);
                        r["component_candidate_id"] = json!(crate::agent_loop::hash(
                            &serde_json::to_vec(&json!([
                                original,
                                level_instance,
                                l.evidence["lower"]["level_key"],
                                l.evidence["upper"]["level_key"],
                                l.mode
                            ]))
                            .unwrap()
                        ));
                    }
                }
                let mut bound_scope = json!({"source_id":source.source_id,"scope":sel,"actual_scope_candidate":scope,"nominal_mapping":mapping,"component_candidates_sha256":crate::reference_runner::digest_file(&path,128*1024*1024)?});
                if !nominal_region_admission.is_null() {
                    bound_scope["nominal_region_admission"] = nominal_region_admission;
                }
                bound_scopes.push(bound_scope);
            }
        }
        save(
            &req.out.join("collection/collection.json"),
            &json!({"schema":"tomoai.dxf-sheet-scoped-source-collection/1","registration_sha256":selected.registration_sha256,"selected_actual_scopes":bound_scopes,"source_inventories":inventories,"architectural_datum_receipt":selected.architectural_datum_receipt.as_ref().map(|p|json!({"path":p.path,"sha256":p.sha256})),"physical_registration_verified":false}),
        )?;
    } else {
        let collection_request = json!({"schema":"tomoai.dxf-reference-collection-request/1","native":req.native,
        "native_sha256":req.native_sha256,"out":req.out.join("collection"),"sources":req.sources});
        let collection = crate::dxf_reference_collection::run_collection_request(
            &serde_json::to_vec(&collection_request).map_err(|_| bad("collection request"))?,
        )?;
        for (i, source) in req.sources.iter().enumerate() {
            let id = source["id"].as_str().ok_or_else(|| bad("source id"))?;
            let registration = collection["sources"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|r| r["id"] == source["id"])
                .ok_or_else(|| bad("actual source registration missing"))?;
            let path = req.out.join(format!("source-{:03}", i + 1));
            let r = json!({"schema":"tomoai.dxf-semantic-inventory-request/1","source_id":id,"drawing":source["path"],"source_sha256":source["sha256"],
            "native":req.native,"native_sha256":req.native_sha256,"out":path,"unit_assumption":source["unit_assumption"],
            "owner_nominal_level_m":source["owner_nominal_level_m"]});
            let inventory = crate::dxf_semantic_inventory::run_inventory_request(
                &serde_json::to_vec(&r).map_err(|_| bad("inventory request"))?,
            )?;
            let inventory_pin = crate::reference_runner::digest_file(
                &path.join("semantic-inventory.json"),
                128 * 1024 * 1024,
            )?;
            inventories.push(json!({"source_id":id,"source_sha256":source["sha256"],"inventory_sha256":inventory_pin,
            "inventory_relative_leaf":format!("source-{:03}/semantic-inventory.json",i+1),"all_native_pages_read":inventory["all_native_pages_read"]}));
            collect_picks(
                &req,
                &inventory,
                &inventory["component_candidates"],
                registration,
                id,
                source["owner_nominal_level_m"].as_f64().unwrap_or(0.),
                &[],
                &[],
                &BTreeMap::new(),
                None,
                None,
                &mut group_by_z,
                &mut picked,
                &mut pending,
            );
        }
    }
    if req.join_overlapping_material {
        prepare_source_wall_base_transitions(
            &mut picked,
            &prior_wall_trim_cells,
            &prior_wall_top_cells,
            &prior_wall_opening_footprints,
            req.source_resolution_mode,
        );
    }
    let collection_pin = crate::reference_runner::digest_file(
        &req.out.join("collection/collection.json"),
        128 * 1024 * 1024,
    )?;
    // Native layout material may not double-occupy space. Retain actual
    // conflicting candidates for ordinary design resolution; don't invent cuts.
    let mut conflicts = BTreeSet::new();
    let mut parts_by_pick = vec![Vec::<SolidBox>::new(); picked.len()];
    let mut prior_trim_by_pick = vec![Vec::<Value>::new(); picked.len()];
    let mut prior_trim_volume_by_pick = vec![0i128; picked.len()];
    let mut joint_trim_volume_by_pick = vec![0i128; picked.len()];
    let mut joint_trim_evidence_by_pick = vec![Vec::<Value>::new(); picked.len()];

    if req.join_overlapping_material {
        let mut sorted = (0..picked.len()).collect::<Vec<_>>();
        sorted.sort_by_key(|i| {
            (
                receiving_priority(&picked[*i].class),
                std::cmp::Reverse(
                    picked[*i]
                        .gross_parts
                        .iter()
                        .copied()
                        .map(box_volume)
                        .sum::<i128>(),
                ),
                picked[*i].candidate["component_candidate_id"]
                    .as_str()
                    .unwrap_or("")
                    .to_owned(),
            )
        });
        let mut occupied = Vec::<SolidBox>::new();
        for i in sorted {
            if matches!(picked[i].class.as_str(), "door" | "window" | "curtain_wall") {
                let collisions = prior_wall_trim_cells
                    .iter()
                    .filter(|(b, _)| {
                        picked[i]
                            .gross_parts
                            .iter()
                            .any(|a| (0..3).all(|k| a[0][k].max(b[0][k]) < a[1][k].min(b[1][k])))
                    })
                    .map(|(_, e)| e.clone())
                    .collect::<Vec<_>>();
                if !collisions.is_empty() {
                    let c = &picked[i].candidate;
                    let notice = json!({"kind":"opening_and_prior_structural_material_clash","classification":"evidence_insufficient","component_id":c["component_candidate_id"],
                        "actual_source_schedule":c["opening_schedule"],"actual_instance_label":c["actual_instance_label"],"actual_source_wall_jamb_references":c["actual_wall_jamb_references"],
                        "proposed_nominal_material_bounds_mm":picked[i].gross_parts,"actual_prior_rectangular_material":collisions,
                        "source_inconsistency_verified":false,"model_error_verified":false,"requires_architect_confirmation":true,
                        "action":"retain_source_candidate_without_changing_prior_structure_or_source_opening_dimensions"});
                    design_confirmation_notices.push(notice.clone());
                    let mut pending_row = unresolved(
                        c,
                        "source_opening_conflicts_with_retained_structural_material",
                    );
                    pending_row["design_confirmation_notice"] = notice;
                    pending.push(pending_row);
                    continue;
                }
            }
            let mut parts = picked[i].gross_parts.clone();
            if picked[i].class == "wall" {
                for aperture in picked.iter().filter_map(|p| p.rough_opening) {
                    parts = parts
                        .into_iter()
                        .flat_map(|p| subtract_box(p, aperture))
                        .collect();
                }
            }

            if picked[i].class == "wall" {
                for (existing, evidence) in &prior_wall_trim_cells {
                    if parts.is_empty() {
                        break;
                    }
                    let before = parts.iter().copied().map(box_volume).sum::<i128>();
                    let successor = parts
                        .into_iter()
                        .flat_map(|p| subtract_box(p, *existing))
                        .collect::<Vec<_>>();
                    let removed = before - successor.iter().copied().map(box_volume).sum::<i128>();
                    if removed > 0 {
                        prior_trim_volume_by_pick[i] += removed;
                        prior_trim_by_pick[i].push(json!({"verified_prior_material":evidence,"removed_nominal_volume_mm3":removed.to_string()}));
                    }
                    parts = successor;
                }
            }
            if joint_requested && picked[i].class == "beam" {
                let owners = source_joint_plate_owners
                    .iter()
                    .filter(|p| {
                        Some(p.scope_id.as_str()) == picked[i].source_scope_id.as_deref()
                            && p.top_mm == picked[i].maximum[2]
                    })
                    .collect::<Vec<_>>();
                if owners.is_empty() {
                    pending.push(unresolved(
                        &picked[i].candidate,
                        "actual_source_plate_joint_ownership_unresolved",
                    ));
                    continue;
                }
                for owner in owners {
                    let mut removed_total = 0i128;
                    let mut cuts = Vec::new();
                    for cell in &owner.cells {
                        let before = parts.iter().copied().map(box_volume).sum::<i128>();
                        parts = parts
                            .into_iter()
                            .flat_map(|b| subtract_box(b, *cell))
                            .collect();
                        let removed = before - parts.iter().copied().map(box_volume).sum::<i128>();
                        if removed > 0 {
                            removed_total += removed;
                            cuts.push(json!({"actual_plate_domain_cell_mm":cell,"removed_nominal_volume_mm3":removed.to_string()}));
                        }
                    }
                    joint_trim_volume_by_pick[i] += removed_total;
                    joint_trim_evidence_by_pick[i].push(json!({"actual_source_plate_owner":owner.evidence,"actual_intersected_cells":cuts,"removed_nominal_volume_mm3":removed_total.to_string()}));
                }
            }
            for existing in &occupied {
                if parts.is_empty() {
                    break;
                }
                parts = parts
                    .into_iter()
                    .flat_map(|p| subtract_box(p, *existing))
                    .collect();
            }
            if parts.is_empty() {
                pending.push(unresolved(
                    &picked[i].candidate,
                    "source_material_already_covered_by_received_component",
                ));
            } else {
                occupied.extend(parts.iter().copied());
                parts_by_pick[i] = parts;
            }
        }
    } else {
        for i in 0..picked.len() {
            for j in i + 1..picked.len() {
                if overlap(&picked[i], &picked[j]) {
                    conflicts.insert(i);
                    conflicts.insert(j);
                }
            }
        }
        for (i, p) in picked.iter().enumerate() {
            if !conflicts.contains(&i) {
                parts_by_pick[i] = p.gross_parts.clone()
            }
        }
    }
    if joint_requested
        && parts_by_pick.iter().flatten().any(|b| {
            source_joint_plate_owners
                .iter()
                .any(|owner| owner.cells.iter().any(|c| box_overlap(*b, *c)))
        })
    {
        return Err(bad(
            "source beam plate joint still contains positive material overlap",
        ));
    }
    let mut prototypes = Vec::new();
    let mut instances = Vec::new();
    let mut semantic = Vec::new();
    let mut identical_definitions = BTreeMap::<String, String>::new();
    for (i, p) in picked.iter().enumerate() {
        if conflicts.contains(&i) {
            pending.push(unresolved(
                &p.candidate,
                "overlapping_candidate_requires_join_or_scope_resolution",
            ));
            continue;
        }
        let world_parts = &parts_by_pick[i];
        if world_parts.is_empty() {
            continue;
        }
        let key = format!("component-{}", i + 1);
        let size: [i64; 3] = std::array::from_fn(|a| p.maximum[a] - p.minimum[a]);
        let mut local_boxes = world_parts
            .iter()
            .map(|b| {
                let origin: [i64; 3] = std::array::from_fn(|a| b[0][a] - p.minimum[a]);
                let part_size: [i64; 3] = std::array::from_fn(|a| b[1][a] - b[0][a]);
                [origin, part_size]
            })
            .collect::<Vec<_>>();
        local_boxes.sort();
        let signature = json!([p.class, size, local_boxes]).to_string();
        let prototype = if let Some(existing) = identical_definitions.get(&signature) {
            existing.clone()
        } else {
            let proto = if req.native_append_stage {
                format!(
                    "s{}-shape-{}",
                    &collection_pin[..10],
                    identical_definitions.len() + 1
                )
            } else {
                format!("shape-{}", identical_definitions.len() + 1)
            };
            let parts=local_boxes.iter().enumerate().map(|(n,b)|json!({"key":format!("material-{n}"),"role":role(&p.class).unwrap(),"rect":{"origin_mm":b[0],"size_mm":b[1]},
                "repeats":[],"material":"nominal","basis":"explicit_concept_assumption","photo_region_note":"Actual nominal source outline or explicit parallel-band closure; vertical dimensions and join convention declared."})).collect::<Vec<_>>();
            prototypes
                .push(json!({"key":proto,"extent_mm":size,"parts":parts,"protected_voids":[]}));
            identical_definitions.insert(signature, proto.clone());
            proto
        };
        instances
            .push(json!({"key":key,"prototype":prototype,"group":p.group,"origin_mm":p.minimum}));
        semantic.push(json!({"component_id":p.candidate["component_candidate_id"],"class":p.class,"source_component_candidate_id":p.candidate["source_component_candidate_id"],"logical_level_instance":p.candidate["logical_level_instance"],"nominal_level_basis":p.candidate["nominal_level_basis"],"source_id":p.source_id,"source_scope_id":p.source_scope_id,
            "source_segment_references":p.candidate["source_segment_references"],"geometry_basis":p.candidate["geometry_basis"],"wide_outline_interpretation":p.candidate["wide_outline_interpretation"],"source_width_evidence":p.candidate["source_width_evidence"],"actual_opening_footprint_basis":p.candidate["actual_opening_footprint_basis"],"actual_filling_footprint_evidence":p.candidate["actual_filling_footprint_evidence"],"actual_support_component_ids":p.candidate["actual_support_component_ids"],"actual_source_2d_boundary_candidate_ids":p.candidate["actual_source_2d_boundary_candidate_ids"],"actual_slab_field_labels":p.candidate["actual_slab_field_labels"],"nominal_panel_area_mm2":p.candidate["nominal_panel_area_mm2"],"unverified_hidden_opening_possible":p.candidate["unverified_hidden_opening_possible"],"rough_opening_world_bounds_mm":p.rough_opening,"actual_wall_jamb_references":p.candidate["actual_wall_jamb_references"],"source_host_relationship_verified":p.candidate["source_host_relationship_verified"],"nominal_band_end_closure_assumed":p.closure_assumed,
            "native_instance_key":key,"native_prototype_key":prototype,"nominal_world_bounds_mm":[p.minimum,p.maximum],"gross_source_profile_boxes_mm":p.gross_parts,"actual_material_boxes_mm":world_parts,"native_part_count":world_parts.len(),"material_join_basis":if req.join_overlapping_material{"preserve_receiving_component_cross_section_and_trim_lower_priority_rectangular_material"}else{"disjoint_source_concepts"},"material_trimmed_volume_mm3":(p.gross_parts.iter().copied().map(box_volume).sum::<i128>()-world_parts.iter().copied().map(box_volume).sum::<i128>()).to_string(),"coordinate_roundoff_residual_mm":p.residual_mm,
            "level_group":p.group,"nominal_level_elevation_mm":p.level_elevation_mm,"vertical_dimension_basis":if p.candidate["geometry_basis"]=="schedule_and_native_opening_symbol"{"actual_source_opening_schedule_and_nominal_sill"}else if p.vertical_datum_evidence.as_ref().is_some_and(|v|v["mode"]=="span_structure_levels"){"source_structural_span"}else if p.vertical_datum_evidence.as_ref().is_some_and(|v|v["mode"]=="owner_bottom_to_structure_top"){"owner_bottom_and_source_structure_top"}else if p.vertical_dimension_evidence.is_some(){"localized_actual_source_label_candidate"}else{"explicit_adjustable_rule"},"vertical_dimension_evidence":p.vertical_dimension_evidence,"vertical_datum_evidence":p.vertical_datum_evidence,"semantic_verified":false}));
        let entry = semantic.last_mut().expect("just authored semantic row");
        if !p.candidate["actual_selected_nominal_region_mm"].is_null() {
            entry["actual_selected_nominal_region_mm"] =
                p.candidate["actual_selected_nominal_region_mm"].clone();
        }
        for field in [
            "planar_outline_interpretation",
            "source_role_context",
            "direct_source_mark_unique_jamb_pair",
            "opening_vertical_evidence",
            "opening_schedule",
            "actual_instance_label",
        ] {
            entry[field] = p.candidate[field].clone();
        }
        if p.candidate["actual_wall_corner_boundary_evidence"].is_array() {
            entry["actual_wall_corner_boundary_evidence"] =
                p.candidate["actual_wall_corner_boundary_evidence"].clone();
            entry["nominal_wall_corner_closed_bounds_xy_m"] =
                p.candidate["nominal_wall_corner_closed_bounds_xy_m"].clone();
        }
        if p.candidate["actual_adjacent_opening_candidate_ids"].is_array() {
            entry["actual_adjacent_opening_candidate_ids"] =
                p.candidate["actual_adjacent_opening_candidate_ids"].clone();
        }
        entry["architectural_datum_evidence"] = p.candidate["architectural_datum_evidence"].clone();
        if let Some(mut transition) = p.candidate.get("actual_wall_base_transition").cloned() {
            if transition["state"] == "autonomous_supported_wall_base_extension" {
                let low = transition["actual_same_floor_structural_top_mm"]
                    .as_i64()
                    .unwrap();
                let ffl = transition["source_finished_floor_mm"].as_i64().unwrap();
                let actual = world_parts
                    .iter()
                    .filter_map(|b| {
                        let mut v = *b;
                        v[0][2] = v[0][2].max(low);
                        v[1][2] = v[1][2].min(ffl);
                        (v[1][2] > v[0][2]).then_some(v)
                    })
                    .collect::<Vec<_>>();
                transition["actual_retained_transition_boxes_mm"] = json!(actual);
                transition["actual_retained_transition_volume_mm3"] = json!(actual
                    .iter()
                    .copied()
                    .map(box_volume)
                    .sum::<i128>()
                    .to_string());
                entry["vertical_dimension_basis"]=json!("source_finished_floor_with_verified_structure_and_preceding_wall_base_continuity");
            }
            entry["actual_wall_base_transition"] = transition;
        }
        entry["prior_verified_rectangular_material_trim_volume_mm3"] =
            json!(prior_trim_volume_by_pick[i].to_string());
        entry["prior_verified_rectangular_material_trim_evidence"] = json!(prior_trim_by_pick[i]);
        if joint_requested {
            entry["source_plate_joint_material_trim_volume_mm3"] =
                json!(joint_trim_volume_by_pick[i].to_string());
            entry["source_plate_joint_material_evidence"] = json!(joint_trim_evidence_by_pick[i]);
            entry["gross_beam_nominal_parameters_preserved"] = json!(true);
        }
    }
    let level_elevations_mm = group_by_z
        .iter()
        .map(|(z, g)| {
            let bases = semantic
                .iter()
                .filter(|r| r["nominal_level_elevation_mm"] == *z)
                .filter_map(|r| r["nominal_level_basis"].as_str())
                .collect::<BTreeSet<_>>();
            let basis = if bases.len() == 1 {
                *bases.iter().next().unwrap()
            } else if bases.is_empty() {
                "owner_nominal_level_or_adjustable_zero_datum"
            } else {
                "mixed_explicit_source_and_owner_nominal_basis"
            };
            json!({"level_group":g,"elevation_mm":z,"basis":basis})
        })
        .collect::<Vec<_>>();
    let mut result = json!({"schema":"tomoai.dxf-component-draft/1","source_collection":"collection/collection.json","source_collection_sha256":collection_pin,
        "source_inventories":inventories,"prior_rectangular_material_support_cell_count":prior_wall_trim_cells.len(),"prior_nonrectangular_clearance_verified":false,"design_confirmation_notices":design_confirmation_notices,"level_elevations_mm":level_elevations_mm,"accepted_component_candidates":semantic,"unresolved_component_candidates":pending,
        "planned_unique_definitions":prototypes.len(),"planned_logical_instances":instances.len(),"planned_native_material_parts":semantic.iter().map(|c|c["native_part_count"].as_u64().unwrap_or(0)).sum::<u64>(),"native_geometry_written":false,"physical_registration_verified":false,"measurement_verified":false,"provider_calls":0});
    if req.source_resolution_mode.permits_autonomous_draft() {
        result["source_assumptions"] = json!(result["accepted_component_candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(
                |row| row["vertical_dimension_evidence"]["opening_vertical_evidence"]
                    .get("source_assumption")
                    .or_else(|| row["vertical_dimension_evidence"].get("source_assumption"))
                    .or_else(|| row["actual_wall_base_transition"].get("source_assumption"))
                    .filter(|v| v.is_object())
                    .cloned()
            )
            .collect::<Vec<_>>());
    }
    if joint_requested {
        result["joint_material_partition_verified"] = json!(false);
        result["source_plate_joint_material_ownership"]=json!(source_joint_plate_owners.iter().map(|p|json!({"actual_source_owner":p.evidence,"actual_material_intersection_cells_mm":p.cells})).collect::<Vec<_>>());
    }
    if !prototypes.is_empty() {
        let namespace = crate::agent_loop::hash(
            &serde_json::to_vec(
                &semantic
                    .iter()
                    .map(|s| {
                        json!([
                            s["component_id"],
                            s["level_group"],
                            s["nominal_world_bounds_mm"]
                        ])
                    })
                    .collect::<Vec<_>>(),
            )
            .map_err(|_| bad("source namespace encoding"))?,
        );
        let layout = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":format!("dxf-{}",&namespace[..10]),
            "evidence":{"kind":"explicit_concept"},"materials":[{"key":"nominal","rgb":[210,210,210]}],"prototypes":prototypes,"instances":instances});
        save(&req.out.join("source-bound-layout.json"), &layout)?;
        save(
            &req.out.join("source-component-plan-candidate.json"),
            &result,
        )?;
        let plan = match prepare_component_layout(
            &serde_json::to_vec(&layout).map_err(|_| bad("layout JSON"))?,
        ) {
            Ok(v) => v,
            Err(e) => {
                result["state"] = json!("native_build_not_started");
                result["fault"] =
                    serde_json::to_value(e).map_err(|_| bad("layout fault encoding"))?;
                return publish_draft(&req.out.join("component-draft.json"), result, pin_requested);
            }
        };
        let binding = json!({"kind":"host_source_bound_dxf_nominal_component_draft","source_evidence":{"inventory_receipts":inventories,"source_collection_sha256":collection_pin,"components":semantic,"registration_nominal":true}});
        let native = crate::reference_runner::run_agent_draft(
            &plan,
            &binding,
            &req.native,
            &req.native_sha256,
            &req.out.join("native"),
        )?;
        let checkpoint = req.out.join("native/document/master.checkpoint.json");
        let checkpoint_pin = crate::reference_runner::digest_file(
            &checkpoint,
            crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
        )?;
        if native["native_document"]["native_checkpoint_sha256"] != checkpoint_pin
            || native["actual_occurrence_bounds_checked"]
                != semantic
                    .iter()
                    .map(|c| c["native_part_count"].as_u64().unwrap_or(0))
                    .sum::<u64>()
            || native["native_document"]["native_graph_verified"] != true
        {
            return Err(bad("actual native component geometry binding differs"));
        }
        let cp: Value = serde_json::from_slice(
            &fs::read(&checkpoint).map_err(|_| bad("native checkpoint read"))?,
        )
        .map_err(|_| bad("native checkpoint JSON"))?;
        let cursor = cp["cursor"]
            .as_u64()
            .ok_or_else(|| bad("native checkpoint cursor"))? as usize;
        let graph = cp["edits"]
            .as_array()
            .and_then(|e| e.get(..cursor))
            .and_then(|e| {
                e.iter()
                    .rev()
                    .find_map(|e| e.get("document").filter(|d| d.is_object()))
            })
            .ok_or_else(|| bad("actual native document graph absent"))?;
        let mut bound = Vec::new();
        for component in &semantic {
            let instance = graph["instances"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|i| i["name"] == component["native_instance_key"])
                .ok_or_else(|| bad("native instance binding missing"))?;
            let definition = graph["definitions"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|d| d["id"] == instance["definition"])
                .ok_or_else(|| bad("native definition binding missing"))?;
            let members = definition["members"]
                .as_array()
                .filter(|m| m.len() as u64 == component["native_part_count"].as_u64().unwrap_or(0))
                .ok_or_else(|| bad("actual native logical component member count"))?;
            let mut occurrences = Vec::new();
            for member in members {
                let object = graph["objects"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|o| o["id"] == *member)
                    .ok_or_else(|| bad("actual body object absent"))?;
                let entity = &object["geometry"]["entity"];
                if entity["kind"] != "body" {
                    return Err(bad("native source component is not body"));
                }
                let archive: Value = serde_json::from_str(
                    entity["archive"]
                        .as_str()
                        .ok_or_else(|| bad("native archive missing"))?,
                )
                .map_err(|_| bad("native archive JSON"))?;
                if archive["schema"] != "tomo.brep/2" {
                    return Err(bad("native closed body archive missing"));
                }
                occurrences.push(json!({"source_body_id":archive["id"],"object_id":object["id"],"instance_path":[instance["id"]],"definition_id":definition["id"],"metre_transform":instance["metre_transform"],"logical_part_role":"material_part"}));
            }
            let mut c = component.clone();
            c["native_occurrences"] = json!(occurrences);
            c["native_binding_verified"] = json!(true);
            bound.push(c);
        }
        result["accepted_component_candidates"] = json!(bound);
        result["native_checkpoint_sha256"] = json!(checkpoint_pin);
        result["native_geometry_written"] = native["actual_geometry_generated"].clone();
        result["native_result"] = native;
        if joint_requested {
            result["joint_material_partition_verified"] = json!(
                result["native_geometry_written"] == true && !source_joint_plate_owners.is_empty()
            );
        }
    }
    publish_draft(&req.out.join("component-draft.json"), result, pin_requested)
}
/// Reuse the same source-native beam pair and localized section binding used by
/// ordinary floor drafting; this only yields nominal plan/material candidates.
pub(crate) fn scoped_roof_beam_evidence(
    inventory: &Value,
    scope: &Value,
    mapping: &Value,
) -> Result<Value> {
    let bounds: [f64; 4] = serde_json::from_value(scope["grid_bounds_xy_m"].clone())
        .map_err(|_| bad("roof beam scope bounds"))?;
    let mut dims = dimensions::candidates(inventory, scope, mapping);
    let widths = dimensions::beam_width_evidence(&dims);
    let bands = crate::dxf_semantic_inventory::observed_width_beam_bands(
        inventory, bounds, 0.0005, &widths,
    );
    let map = json!({"registration_state":"nominal_automatic_candidate","nominal_transform_to_reference_m":mapping});
    let rects = bands
        .iter()
        .filter_map(|r| {
            Some((
                r["component_candidate_id"].as_str()?.to_owned(),
                map_rectangle(&r["nominal_overlap_bounds_xy_m"], &map, 0.5)?.0,
            ))
        })
        .collect::<Vec<_>>();
    dimensions::bind_oriented_beam_annotations(&mut dims, &rects);
    let rows=rects.iter().map(|(id,rect)|{
       let band=bands.iter().find(|r|r["component_candidate_id"]==*id).unwrap();
       let depth=dimensions::choose("beam",*rect,&dims,id);
       json!({"source_candidate":band,"nominal_rectangle_mm":rect,"source_section_depth_mm":depth.as_ref().map(|(h,_)|h),"source_section_evidence":depth.as_ref().map(|(_,e)|e)})
    }).collect::<Vec<_>>();
    Ok(
        json!({"source_beam_plan_candidates":rows,"actual_width_evidence":widths,"native_geometry_written":false}),
    )
}

#[cfg(test)]
mod source_window_sill_tests {
    use super::*;
    #[test]
    fn actual_occurrence_sill_binding_retains_nominal_source_evidence() {
        let path = std::env::temp_dir().join(format!(
            "tomoai-window-sill-evidence-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let source = json!({"handle":"AB","line":12});
        let occurrence_path = vec![json!({"handle":"1A"})];
        let inventory = json!({"source_sha256":"source"});
        let candidate = json!({
            "class":"window",
            "reason":"window_sill_not_resolved_from_source_note_and_code",
            "actual_opening_footprint_basis":"actual_source_wall_jamb_pair",
            "actual_instance_label":{"native_row":{"source":source,"occurrence_path":occurrence_path}},
            "source_schedule":{"height_mm":1200}
        });
        let proof = json!({
            "schema":"tomoai.dxf-window-cross-view-sill-evidence/1",
            "source_sha256":"source","source_scope_id":"plan","nominal_level_mm":3000,
            "source_record":source,"occurrence_path":occurrence_path,
            "nominal_sill_mm":800,"nominal_head_mm":2000,
            "facade_geometry_evidence":{"native_curve_references":[{"handle":"F1"}]},
            "datum_marker_evidence":{"native_datum_references":[{"handle":"D1"}]}
        });
        let raw = serde_json::to_vec(&proof).unwrap();
        fs::write(&path, &raw).unwrap();
        let mut b = SourceWindowSillBinding {
            source_record: source,
            occurrence_path,
            sill_mm: 800,
            facade_evidence: LevelTablePin {
                path: path.clone(),
                sha256: crate::agent_loop::hash(&raw),
            },
        };
        let rows = [candidate];
        let c = resolve_bound_window_sill(&b, &inventory, "plan", 3000, &rows).unwrap();
        assert_eq!(c["opening_sill_offset_mm"], 800);
        assert_eq!(
            c["opening_vertical_evidence"]["measurement_verified"],
            false
        );
        assert_eq!(
            c["opening_vertical_evidence"]
                ["facade_semantic_association_independently_verified_by_compiler"],
            false
        );
        assert!(resolve_bound_window_sill(&b, &inventory, "plan", 6000, &rows).is_err());
        b.sill_mm = 900;
        assert!(resolve_bound_window_sill(&b, &inventory, "plan", 3000, &rows).is_err());
        fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod retained_beam_source_tests {
    use super::*;
    #[test]
    #[ignore = "requires an actual retained source-only beam request and pinned native carrier"]
    fn actual_retained_closed_beam_annotations_native() {
        let p = std::path::PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_BEAM_REQUEST").unwrap());
        let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_BEAM_OUT").unwrap());
        let original = crate::reference_runner::digest_file(&p, u64::MAX).unwrap();
        let mut req: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        req["out"] = json!(out);
        req["native_append_stage"] = json!(true);
        let receipt = run_draft_request(&serde_json::to_vec(&req).unwrap()).unwrap();
        assert_eq!(receipt["native_geometry_written"], true, "{receipt}");
        assert!(!receipt["accepted_component_candidates"]
            .as_array()
            .unwrap()
            .is_empty());
        assert!(receipt["accepted_component_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["class"] == "beam" && c["vertical_dimension_evidence"].is_object()));
        assert_eq!(
            crate::reference_runner::digest_file(&p, u64::MAX).unwrap(),
            original
        );
    }
}
#[cfg(test)]
mod joint_tests {
    use super::*;
    #[test]
    fn actual_source_shape_cells_keep_hole_and_nonplate_beam_top() {
        let outer = vec![[0, 0], [8000, 0], [8000, 6000], [0, 6000]];
        let hole = vec![[3000, 2000], [3000, 4000], [5000, 4000], [5000, 2000]];
        let cells = joint_plate_cells(outer, vec![hole], 2850, 3000).unwrap();
        let gross = [[-1000, 2800, 2400], [9000, 3200, 3000]];
        let mut remaining = vec![gross];
        for c in &cells {
            remaining = remaining
                .into_iter()
                .flat_map(|b| subtract_box(b, *c))
                .collect();
        }
        assert!(remaining
            .iter()
            .all(|b| cells.iter().all(|c| !box_overlap(*b, *c))));
        let removed = box_volume(gross) - remaining.iter().copied().map(box_volume).sum::<i128>();
        assert_eq!(removed, 6000 * 400 * 150);
        // Actual hole and both exterior beam-top zones retain their material.
        for p in [[-500, 3000, 2950], [4000, 3000, 2950], [8500, 3000, 2950]] {
            assert!(remaining
                .iter()
                .any(|r| (0..3).all(|k| p[k] > r[0][k] && p[k] < r[1][k])));
        }
    }
    #[test]
    #[ignore = "actual self-authored plate and beam joint native carrier"]
    fn actual_generic_native_beam_plate_joint() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_GENERIC_JOINT_OUT").unwrap());
        let outer = vec![[0, 0], [8000, 0], [8000, 6000], [0, 6000]];
        let hole = vec![[3000, 2000], [3000, 4000], [5000, 4000], [5000, 2000]];
        let cells = joint_plate_cells(outer.clone(), vec![hole.clone()], 2750, 3000).unwrap();
        let gross = [[-1000, 2750, 2500], [9000, 3250, 3000]];
        let mut material = vec![gross];
        for c in &cells {
            material = material
                .into_iter()
                .flat_map(|b| subtract_box(b, *c))
                .collect();
        }
        let beam_parts=material.iter().enumerate().map(|(j,b)|json!({"key":format!("beam-part-{j}"),"role":"other","material":"nominal","basis":"explicit_concept_assumption","photo_region_note":"Actual generic material partition of a nominal beam at the continuous plate, preserving nonplate region.","repeats":[],"shape":{"kind":"rect_prism","origin_mm":[b[0][0]+1000,b[0][1]-2750,b[0][2]-2500],"size_mm":[b[1][0]-b[0][0],b[1][1]-b[0][1],b[1][2]-b[0][2]]}})).collect::<Vec<_>>();
        let layout = json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"joint-generic","evidence":{"kind":"explicit_concept"},"materials":[{"key":"nominal","rgb":[200,200,200]}],"prototypes":[
            {"key":"plate","local_min_mm":[0,0,0],"extent_mm":[8000,6000,250],"parts":[{"key":"plate","role":"floor","material":"nominal","basis":"explicit_concept_assumption","photo_region_note":"Generic actual plate with inner hole.","repeats":[],"shape":{"kind":"planar_plate_prism","origin_mm":[0,0,0],"profile":{"outer_mm":outer,"holes_mm":[hole]},"depth_mm":250}}],"protected_voids":[]},
            {"key":"beam","local_min_mm":[0,0,0],"extent_mm":[10000,500,500],"parts":beam_parts,"protected_voids":[]}],
            "instances":[{"key":"plate","prototype":"plate","group":"level-joint","origin_mm":[0,0,2750]},{"key":"beam","prototype":"beam","group":"level-joint","origin_mm":[-1000,2750,2500]}]});
        let plan = crate::component_layout_analytic::prepare_analytic_component_layout(
            &serde_json::to_vec(&layout).unwrap(),
        )
        .unwrap();
        let result = crate::reference_runner::run_agent_draft(
            &plan,
            &json!({"kind":"generic_source_plate_beam_joint"}),
            &native,
            &crate::reference_runner::digest_file(&native, u64::MAX).unwrap(),
            &out,
        )
        .unwrap();
        assert_eq!(result["actual_geometry_generated"], true);
        assert_eq!(
            result["analytic_occurrence_proof"]["positive_material_overlap_count"],
            0
        );
        assert_eq!(
            result["actual_occurrence_bounds_checked"],
            material.len() + 1
        );
    }
}

#[cfg(test)]
mod autonomous_sill_tests {
    use super::*;
    #[test]
    fn ordinary_sill_requires_actual_type_and_unique_jamb() {
        let mut r = json!({"class":"window","reason":"window_sill_not_resolved_from_source_note_and_code","direct_source_mark_unique_jamb_pair":true,"actual_opening_footprint_basis":"actual_source_wall_jamb_pair","actual_wall_jamb_references":[{"handle":"1"},{"handle":"2"}],"source_schedule":{"state":"consistent_source_schedule","sill_conflicting":false,"sill_mm":null,"width_mm":1200,"height_mm":1500,"actual_source_rows":[{"actual_type_label":{"native_row":{"display_text":"ordinary window"}}}]}});
        assert_eq!(autonomous_ordinary_window_sill(&r), Some(900));
        r["source_schedule"]["actual_source_rows"][0]["actual_type_label"]["native_row"]
            ["display_text"] = json!("curtain wall");
        assert_eq!(autonomous_ordinary_window_sill(&r), None);
        r["source_schedule"]["actual_source_rows"][0]["actual_type_label"]["native_row"]
            ["display_text"] = json!("ordinary window");
        r["source_schedule"]["sill_conflicting"] = json!(true);
        assert_eq!(autonomous_ordinary_window_sill(&r), None);
        r["source_schedule"]["sill_conflicting"] = json!(false);
        r["source_schedule"]["sill_mm"] = json!(1000);
        assert_eq!(autonomous_ordinary_window_sill(&r), None);
        r["source_schedule"]["sill_mm"] = Value::Null;
        r["direct_source_mark_unique_jamb_pair"] = json!(false);
        assert_eq!(autonomous_ordinary_window_sill(&r), None);
    }
    #[test]
    #[ignore = "retained actual source candidates only"]
    fn actual_retained_autonomous_ordinary_windows() {
        let path = PathBuf::from(std::env::var("TOMOAI_ACTUAL_SILL_DRAFT").unwrap());
        let expected = std::env::var("TOMOAI_ACTUAL_SILL_DRAFT_SHA").unwrap();
        assert_eq!(
            crate::reference_runner::digest_file(&path, u64::MAX).unwrap(),
            expected
        );
        let d: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        let rows = d["unresolved_component_candidates"].as_array().unwrap();
        assert_eq!(
            rows.iter()
                .filter(|r| autonomous_ordinary_window_sill(r) == Some(900))
                .count(),
            25
        );
        let actual_wall_span = d["accepted_component_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["class"] == "wall")
            .filter_map(|r| {
                Some(
                    r["nominal_world_bounds_mm"][1][2].as_i64()?
                        - r["nominal_world_bounds_mm"][0][2].as_i64()?,
                )
            })
            .max()
            .unwrap();
        assert!(rows
            .iter()
            .filter(|r| autonomous_ordinary_window_sill(r).is_some())
            .all(|r| r["source_schedule"]["height_mm"].as_i64().unwrap() + 900 < actual_wall_span));
    }
}

#[cfg(test)]
mod actual_supplement_role_tests {
    use super::*;
    #[test]
    fn opening_role_uses_actual_singleton_not_optional_class() {
        let prior = json!({"class":"door"});
        assert!(source_opening_candidate_matches_prior_role(
            &json!({"semantic_candidates":["door"]}),
            &prior
        ));
        assert!(!source_opening_candidate_matches_prior_role(
            &json!({"semantic_candidates":["door"],"class":"window"}),
            &prior
        ));
        assert!(!source_opening_candidate_matches_prior_role(
            &json!({"semantic_candidates":["door","window"]}),
            &prior
        ));
    }
    #[test]
    #[ignore = "retained actual source/native envelope identity only"]
    fn actual_retained_door_side_supplement_roles() {
        let get = |key: &str| {
            let path =
                PathBuf::from(std::env::var(format!("TOMOAI_ACTUAL_SUPPLEMENT_{key}")).unwrap());
            assert_eq!(
                crate::reference_runner::digest_file(&path, u64::MAX).unwrap(),
                std::env::var(format!("TOMOAI_ACTUAL_SUPPLEMENT_{key}_SHA")).unwrap()
            );
            serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap()
        };
        let candidates = get("SOURCE");
        let draft = get("DRAFT");
        let rows = candidates["opening_source_evidence"]["accepted_candidates"]
            .as_array()
            .unwrap();
        let doors = rows
            .iter()
            .filter(|c| c["semantic_candidates"] == json!(["door"]) && c["class"].is_null())
            .collect::<Vec<_>>();
        assert!(!doors.is_empty());
        assert!(doors.iter().all(|c| draft["accepted_component_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |prior| prior["source_component_candidate_id"] == c["component_candidate_id"]
                    && prior["native_binding_verified"] == true
                    && source_opening_candidate_matches_prior_role(c, prior)
            )));
    }
}

#[cfg(test)]
mod wall_base_continuity_tests {
    use super::*;
    #[test]
    fn source_owner_floor_unknown_lower_can_witness_actual_upper_wall_top() {
        let wall = json!({"nominal_level_basis":"owner_finished_floor","source_scope_id":"actual-owner-scope","nominal_level_elevation_mm":0,"vertical_datum_evidence":{"mode":"owner_bottom_to_structure_top","lower":null,"upper":{"level_key":"actual-upper","nominal_elevation_mm":3200}}});
        let collection = json!({"architectural_datum_receipt":{"sha256":"actual-datum-pin"},"selected_actual_scopes":[{"source_id":"architectural","actual_scope_candidate":{"sheet_grid_candidate_id":"actual-owner-scope"},"scope":{"sheet_grid_candidate_id":"actual-owner-scope","nominal_level_basis":"owner_finished_floor","owner_nominal_level_m":0.0,"vertical_level_binding":{"upper_level_key":"actual-upper"}}}]});
        let mut datums = json!({"paired_architectural_structural_datums":[{"state":"nominal_source_owner_finished_datum","actual_architectural_scope_id":"actual-owner-scope","architectural_elevation_mm":0,"structural_datum_mm":null,"upper_structural_level_key":"actual-upper","upper_structural_datum_mm":3200,"level_key":"floor_1"}]});
        assert_eq!(
            prior_wall_source_level(&wall, &collection, Some(&datums), Some("actual-datum-pin")),
            Some("floor_1")
        );
        assert_eq!(
            prior_wall_source_level(&wall, &collection, Some(&datums), Some("different-receipt")),
            None
        );
        datums["paired_architectural_structural_datums"][0]["upper_structural_datum_mm"] =
            json!(3300);
        assert_eq!(
            prior_wall_source_level(&wall, &collection, Some(&datums), Some("actual-datum-pin")),
            None
        );
    }

    #[test]
    fn supported_wall_base_preserves_door_clearance_and_uncovered_region() {
        let wall = [[0, 0, 3100], [1600, 200, 6000]];
        let supports = vec![
            (
                [[0, 0, 2800], [800, 200, 3000]],
                json!({"class":"slab","component_id":"plate"}),
            ),
            (
                [[800, 0, 500], [1400, 200, 3000]],
                json!({"class":"wall","component_id":"lower-wall"}),
            ),
            (
                [[1400, 0, 2800], [1600, 200, 2900]],
                json!({"class":"beam","component_id":"different-top"}),
            ),
        ];
        let door = [[400, 0, 3100], [700, 200, 5200]];
        let (cells, evidence) =
            supported_wall_base_extensions(&[wall], 3000, 3100, &supports, &[door]);
        assert_eq!(
            cells.iter().copied().map(box_volume).sum::<i128>(),
            (1400 - 300) * 200 * 100
        );
        assert!(cells
            .iter()
            .all(|b| b[0][2] == 3000 && b[1][2] == 3100 && b[1][0] <= 1400));
        assert!(cells
            .iter()
            .all(|b| !box_overlap(*b, [[400, 0, 3000], [700, 200, 3100]])));
        assert_eq!(evidence.len(), 2);
        assert!(cells
            .iter()
            .enumerate()
            .all(|(i, b)| cells[i + 1..].iter().all(|c| !box_overlap(*b, *c))));
        assert!(
            supported_wall_base_extensions(&[wall], 3100, 3100, &supports, &[door])
                .0
                .is_empty()
        );
    }
    #[test]
    fn wall_transition_does_not_shift_level_group_or_filling_origin() {
        use crate::source_resolution_policy::SourceResolutionMode;
        let wall = |x0, x1| Pick {
            candidate: json!({"nominal_level_basis":"source_architectural_finished_floor_candidate","architectural_datum_evidence":{"source_level_key":"floor_3","structural_datum_mm":5500,"architectural_elevation_mm":5580}}),
            source_id: "architectural".into(),
            class: "wall".into(),
            minimum: [x0, 0, 5580],
            maximum: [x1, 200, 8100],
            gross_parts: vec![[[x0, 0, 5580], [x1, 200, 8100]]],
            rough_opening: None,
            group: "level-group".into(),
            level_elevation_mm: 5580,
            residual_mm: 0.,
            closure_assumed: false,
            source_scope_id: Some("plan".into()),
            vertical_dimension_evidence: None,
            vertical_datum_evidence: Some(
                json!({"mode":"owner_bottom_to_structure_top","lower":{"nominal_elevation_mm":5500}}),
            ),
        };
        let mut door = wall(1000, 1400);
        door.class = "door".into();
        door.rough_opening = Some([[1000, 0, 5580], [1400, 200, 7680]]);
        let prior = vec![(
            [[0, 0, 5400], [2200, 200, 5500]],
            json!({"class":"wall","actual_previous_floor_key":"floor_2","component_id":"previous"}),
        )];
        let mut picks = vec![wall(0, 1000), wall(1600, 2200), door];
        let original = picks.clone();
        let mut strict = picks.clone();
        prepare_source_wall_base_transitions(
            &mut strict,
            &[],
            &prior,
            &[],
            SourceResolutionMode::StrictReview,
        );
        assert_eq!(strict[0].gross_parts, original[0].gross_parts);
        prepare_source_wall_base_transitions(
            &mut picks,
            &[],
            &prior,
            &[],
            SourceResolutionMode::AutonomousComplete,
        );
        // A wall-only source supplement is passed the existing verified
        // filling receipt instead of having its own opening Pick. Both
        // sides must keep exactly the same FFL-based original jamb cell.
        let mut supplement = vec![wall(0, 1000), wall(1400, 1800)];
        let opening = original[2].rough_opening.unwrap();
        prepare_source_wall_base_transitions(
            &mut supplement,
            &[],
            &prior,
            &[opening],
            SourceResolutionMode::AutonomousComplete,
        );
        assert!(supplement[0]
            .gross_parts
            .contains(&original[0].gross_parts[0]));
        assert!(supplement[1]
            .gross_parts
            .contains(&[[1400, 0, 5580], [1800, 200, 8100]]));
        assert!(supplement.iter().all(|p| p.minimum[2] == 5500));
        // Opening-adjacent jamb keeps its original full-height side cell.
        assert!(picks[0].gross_parts.contains(&original[0].gross_parts[0]));
        assert_eq!(picks[0].minimum[2], 5500);
        // Independent fully supported wall remains one continuous box.
        assert_eq!(
            picks[1].gross_parts,
            vec![[[1600, 0, 5500], [2200, 200, 8100]]]
        );
        assert_eq!(picks[2].rough_opening, original[2].rough_opening);
        assert_eq!(picks[2].minimum, original[2].minimum);
        assert!(picks
            .iter()
            .all(|p| p.group == "level-group" && p.level_elevation_mm == 5580));
    }
    #[test]
    #[ignore = "actual retained verified material receipts; no source scan or native writes"]
    fn actual_retained_wall_base_continuity() {
        let path = PathBuf::from(std::env::var("TOMOAI_ACTUAL_WALL_CONTINUITY_PRIOR").unwrap());
        let pin = std::env::var("TOMOAI_ACTUAL_WALL_CONTINUITY_PRIOR_SHA").unwrap();
        assert_eq!(
            crate::reference_runner::digest_file(&path, u64::MAX).unwrap(),
            pin
        );
        let prior: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(prior["native_graph_verified"], true);
        let mut structure = Vec::new();
        let mut floors = BTreeMap::<u32, Vec<Value>>::new();
        for stage in prior["stages"].as_array().unwrap() {
            let path = PathBuf::from(stage["component_draft_path"].as_str().unwrap());
            assert_eq!(
                crate::reference_runner::digest_file(&path, u64::MAX).unwrap(),
                stage["component_draft_sha256"].as_str().unwrap()
            );
            let draft: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            assert_eq!(draft["native_geometry_written"], true);
            for row in draft["accepted_component_candidates"].as_array().unwrap() {
                assert_eq!(row["native_binding_verified"], true);
                if matches!(row["class"].as_str(), Some("slab" | "beam" | "column")) {
                    for b in row["actual_material_boxes_mm"]
                        .as_array()
                        .into_iter()
                        .flatten()
                    {
                        structure.push((
                            serde_json::from_value::<SolidBox>(b.clone()).unwrap(),
                            json!({"class":row["class"],"component_id":row["component_id"]}),
                        ));
                    }
                }
                if let Some(n) = row["architectural_datum_evidence"]["source_level_key"]
                    .as_str()
                    .and_then(|k| k.strip_prefix("floor_"))
                    .and_then(|n| n.parse::<u32>().ok())
                {
                    floors.entry(n).or_default().push(row.clone());
                }
            }
        }
        let mut full = 0usize;
        let mut partial = 0usize;
        for (n, rows) in &floors {
            let Some(previous) = n.checked_sub(1).and_then(|i| floors.get(&i)) else {
                continue;
            };
            let mut support = structure.clone();
            for w in previous.iter().filter(|r| r["class"] == "wall") {
                for b in w["actual_material_boxes_mm"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    support.push((
                        serde_json::from_value::<SolidBox>(b.clone()).unwrap(),
                        json!({"class":"wall","component_id":w["component_id"]}),
                    ));
                }
            }
            let openings = rows
                .iter()
                .filter(|r| {
                    matches!(
                        r["class"].as_str(),
                        Some("door" | "window" | "curtain_wall")
                    )
                })
                .flat_map(|r| {
                    serde_json::from_value::<SolidBox>(r["rough_opening_world_bounds_mm"].clone())
                        .map(|b| vec![b])
                        .unwrap_or_else(|_| {
                            serde_json::from_value(r["actual_material_boxes_mm"].clone())
                                .unwrap_or_default()
                        })
                })
                .collect::<Vec<_>>();
            for wall in rows.iter().filter(|r| r["class"] == "wall") {
                let Some(fin) =
                    wall["architectural_datum_evidence"]["architectural_elevation_mm"].as_i64()
                else {
                    continue;
                };
                let Some(base) =
                    wall["architectural_datum_evidence"]["structural_datum_mm"].as_i64()
                else {
                    continue;
                };
                if fin <= base {
                    continue;
                }
                for b in wall["gross_source_profile_boxes_mm"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    let b: SolidBox = serde_json::from_value(b.clone()).unwrap();
                    if b[0][2] != fin {
                        continue;
                    }
                    let (ext, _) =
                        supported_wall_base_extensions(&[b], base, fin, &support, &openings);
                    let covered = ext.iter().copied().map(box_volume).sum::<i128>();
                    let requested = box_volume([[b[0][0], b[0][1], base], [b[1][0], b[1][1], fin]]);
                    if covered == requested {
                        full += 1;
                    } else if covered > 0 {
                        partial += 1;
                    }
                }
            }
        }
        let minimum = std::env::var("TOMOAI_ACTUAL_WALL_CONTINUITY_MIN_FULL")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert!(
            full >= minimum,
            "actual supported full wall cells {full}, partial {partial}"
        );
        eprintln!("actual retained full wall base continuity cells {full}, partial {partial}; not a fresh native output");
    }
}
