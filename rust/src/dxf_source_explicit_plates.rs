//! Actual closed source slab profiles, with independently admitted void loops.
//! Uses the existing analytic native plate prism; no substitute mesh or
//! fabricated support enclosure. The isolated output is gross plate material;
//! a joint beam/plate material partition is a separate explicit operation.
use crate::{
    component_layout_analytic::prepare_analytic_component_layout,
    dxf_prepared_pages::{PreparedDxfPagePin, PreparedDxfPages},
    dxf_sheet_registration::{load_inventory, InventoryPin},
    reference_runner::{digest_file, run_agent_draft, MAX_NATIVE_CHECKPOINT_BYTES},
    source_resolution_policy::{
        permits_source_structural_junction, SourceAssumption, SourceAssumptionBasis,
        SourceResolutionMode,
    },
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn read(p: &Path, sha: &str) -> Result<Value> {
    if !p.is_absolute() || digest_file(p, u64::MAX)? != sha {
        return Err(bad("plate source receipt pin differs"));
    }
    serde_json::from_slice(&fs::read(p).map_err(|_| bad("plate source receipt read"))?)
        .map_err(|_| bad("plate source receipt JSON"))
}
fn save(p: &Path, v: &Value) -> Result<()> {
    fs::write(
        p,
        serde_json::to_vec(v).map_err(|_| bad("plate receipt encoding"))?,
    )
    .map_err(|_| bad("plate receipt write"))
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExplicitPlateSelection {
    pub scope_id: String,
    pub upper_level_key: String,
    pub owner_nominal_level_m: f64,
    #[serde(default)]
    pub plate_role: PlateRole,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlateRole {
    #[default]
    Slab,
    FoundationRaft,
    GroundSlabSharedBoundaryConcept,
}
impl PlateRole {
    fn foundation_scope(self) -> bool {
        self != Self::Slab
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceDatumPin {
    path: PathBuf,
    sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExplicitPlateRequest {
    pub schema: String,
    pub source: InventoryPin,
    pub registration: PathBuf,
    pub registration_sha256: String,
    pub level_table: PathBuf,
    pub level_table_sha256: String,
    pub native: PathBuf,
    pub native_sha256: String,
    pub out: PathBuf,
    pub allow_isolated_draft: bool,
    pub selections: Vec<ExplicitPlateSelection>,
    #[serde(default)]
    pub architectural_datum_receipt: Option<SourceDatumPin>,
    #[serde(default)]
    pub source_resolution_mode: SourceResolutionMode,
}
type P = [i64; 2];
fn xyz(v: &Value) -> Option<[f64; 3]> {
    Some([v["x"].as_f64()?, v["y"].as_f64()?, v["z"].as_f64()?])
}
fn mm(x: f64) -> Option<i64> {
    let q = x * 1000.;
    let r = q.round();
    (q.is_finite() && r.abs() <= 1e9 && (q - r).abs() <= 0.5).then_some(r as i64)
}
fn transform(p: [f64; 2], map: &Value) -> Option<P> {
    let m: [[f64; 2]; 2] = serde_json::from_value(map["linear_matrix"].clone()).ok()?;
    let t: [f64; 2] = serde_json::from_value(map["translation_m"].clone()).ok()?;
    Some([
        mm(m[0][0] * p[0] + m[0][1] * p[1] + t[0])?,
        mm(m[1][0] * p[0] + m[1][1] * p[1] + t[1])?,
    ])
}
fn area2(r: &[P]) -> i128 {
    r.iter()
        .zip(r.iter().cycle().skip(1))
        .map(|(a, b)| a[0] as i128 * b[1] as i128 - b[0] as i128 * a[1] as i128)
        .sum()
}
fn contains(r: &[P], p: P) -> bool {
    // Ray parity, with boundary deliberately not treated as material interior.
    let mut inside = false;
    for (a, b) in r.iter().zip(r.iter().cycle().skip(1)) {
        let cross = (b[0] - a[0]) as i128 * (p[1] - a[1]) as i128
            - (b[1] - a[1]) as i128 * (p[0] - a[0]) as i128;
        if cross == 0
            && p[0] >= a[0].min(b[0])
            && p[0] <= a[0].max(b[0])
            && p[1] >= a[1].min(b[1])
            && p[1] <= a[1].max(b[1])
        {
            return false;
        }
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let lhs = (p[0] - a[0]) as i128 * (b[1] - a[1]) as i128;
            let rhs = (b[0] - a[0]) as i128 * (p[1] - a[1]) as i128;
            if if b[1] > a[1] { lhs < rhs } else { lhs > rhs } {
                inside = !inside;
            }
        }
    }
    inside
}
struct Ring {
    points: Vec<P>,
    refs: Vec<Value>,
    source_ref: Value,
    void: bool,
}
fn source_ring(
    row: &Value,
    curves: &[(Value, Value)],
    bounds: [f64; 4],
    map: &Value,
    void: bool,
) -> Option<Ring> {
    if row["geometry_basis"] != "closed_planar_native_line_profile"
        || row["all_record_segments_seen"] != true
        || curves.len() < 3
    {
        return None;
    }
    let mut rows = curves.iter().collect::<Vec<_>>();
    rows.sort_by_key(|(c, _)| c["segment"].as_u64().unwrap_or(u64::MAX));
    let mut points = Vec::new();
    let mut refs = Vec::new();
    let mut start = None;
    let mut prev = None;
    for (c, pin) in rows {
        if c["curve"]["kind"] != "line" || c["domain"]["min"] != 0.0 || c["domain"]["max"] != 1.0 {
            return None;
        }
        let a = xyz(&c["curve"]["start"])?;
        let b = xyz(&c["curve"]["end"])?;
        if a[2] != b[2] || prev.is_some_and(|p| p != a) {
            return None;
        }
        if start.is_none() {
            start = Some(a);
        }
        if a[0] < bounds[0] || a[0] > bounds[2] || a[1] < bounds[1] || a[1] > bounds[3] {
            return None;
        }
        let q = transform([a[0], a[1]], map)?;
        points.push(q);
        prev = Some(b);
        refs.push(json!({"source_record_reference":row["source_record_reference"],"segment":c["segment"],"native_curve_receipt_sha256":pin}));
    }
    if start != prev || area2(&points) == 0 {
        return None;
    }
    if (area2(&points) < 0) != void {
        points.reverse();
    }
    Some(Ring {
        points,
        refs,
        source_ref: row["source_record_reference"].clone(),
        void,
    })
}
fn role_slab(scope: &Value) -> bool {
    scope["title_candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|v| {
            let s = v["raw_text"].as_str().unwrap_or("");
            let l = s.to_ascii_lowercase();
            (s.contains("\u{677f}") || l.contains("slab"))
                && (s.contains("\u{5e73}\u{9762}") || l.contains("plan"))
                && !s.contains("\u{539f}\u{70b9}")
                && !l.contains("origin")
                && !l.contains("detail")
                && !l.contains("section")
        })
}
fn role_foundation(scope: &Value) -> bool {
    scope["title_candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|v| {
            let s = v["raw_text"].as_str().unwrap_or("");
            let l = s.to_ascii_lowercase();
            (s.contains("\u{57fa}\u{7840}")
                || s.contains("\u{7b4f}\u{677f}")
                || l.contains("foundation")
                || l.contains("raft"))
                && (s.contains("\u{5e73}\u{9762}") || l.contains("plan"))
                && !s.contains("\u{539f}\u{70b9}")
                && !l.contains("origin")
                && !l.contains("section")
                && !l.contains("detail")
        })
}
fn foundation_layer(s: &str) -> bool {
    s.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|t| matches!(t, "found" | "foundation" | "raft"))
        || s.contains("\u{57fa}\u{7840}")
        || s.contains("\u{7b4f}\u{677f}")
}
fn foundation_note_dimensions(role: PlateRole, t: &str, elevation_unit: f64) -> Option<(i64, i64)> {
    let pattern = match role {
        PlateRole::FoundationRaft => {
            r"(?i)(?:\u{7b4f}\u{677f}|raft(?: slab)?)\s*(?:\u{539a}|thickness)?\s*[:=]?\s*([0-9]+)\s*(?:mm|\u{539a})?"
        }
        PlateRole::GroundSlabSharedBoundaryConcept => {
            r"(?i)(?:\u{9996}\u{5c42}\u{5730}\u{677f}|ground(?: floor)? slab)\s*(?:\u{539a}|thickness)?\s*[:=]?\s*([0-9]+)\s*(?:mm|\u{539a})?"
        }
        PlateRole::Slab => return None,
    };
    let depth = regex::Regex::new(pattern).ok()?.captures(t)?[1]
        .parse::<i64>()
        .ok()?;
    let z=regex::Regex::new(r"(?i)(?:\u{9876}\u{6807}\u{9ad8}|\u{677f}\u{9876}|top(?: elevation)?)\s*[:=]?\s*([+-]?[0-9]+(?:\.[0-9]+)?)(?:\s*(mm|m)\b)?").ok()?;
    let c = z.captures(t)?;
    let unit = c
        .get(2)
        .map(|v| {
            if v.as_str().eq_ignore_ascii_case("mm") {
                0.001
            } else {
                1.
            }
        })
        .unwrap_or(elevation_unit);
    let nominal = mm(c[1].parse::<f64>().ok()? * unit)?;
    (depth > 0).then_some((depth, nominal))
}
fn foundation_note(role: PlateRole, t: &str, elevation_unit: f64, top_mm: i64) -> Option<i64> {
    let (depth, nominal) = foundation_note_dimensions(role, t, elevation_unit)?;
    (nominal == top_mm).then_some(depth)
}
fn slab_annotation_layer(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    s.contains("\u{677f}\u{539a}")
        || s.contains("\u{677f}\u{8bf4}\u{660e}")
        || s.contains("\u{94a2}\u{7b4b}")
        || lower.contains("thickness")
        || lower.contains("rebar")
        || lower.contains("reinforcement")
        || lower.contains("fbar")
        || lower.contains("zbar")
        || lower.contains("downbar")
}
fn void_layer(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l.contains("void")
        || l.contains("hole")
        || l.contains("slab-opening")
        || l.contains("slab_opening")
        || s.contains("\u{677f}\u{6d1e}")
        || s.contains("\u{6d1e}\u{53e3}")
}
fn label_rows<'a>(inv: &'a Value, bounds: [f64; 4], map: &Value) -> Vec<(P, &'a Value)> {
    inv["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let p: [f64; 3] =
                serde_json::from_value(v["native_row"]["nominal_world_anchor_metres"].clone())
                    .ok()?;
            if p[0] < bounds[0] || p[0] > bounds[2] || p[1] < bounds[1] || p[1] > bounds[3] {
                return None;
            }
            Some((transform([p[0], p[1]], map)?, v))
        })
        .collect()
}

/// Direct source-bound horizontal exact plate stage using only pinned native
/// source pages and registered actual slab plan scopes. It intentionally does
/// not claim that independently generated full nominal beams and slabs have
/// a non-overlapping joint material partition.
pub fn run_explicit_plate_request(raw: &[u8]) -> Result<Value> {
    run_explicit_plate_request_inner(raw, None)
}
type PriorPlateMember = (
    Value,
    bool,
    Vec<crate::component_layout_analytic::AnalyticShape>,
);
fn ordinary_prior_members(
    supports: &[Value],
    registration_sha: &str,
) -> Result<Vec<PriorPlateMember>> {
    use crate::component_layout_analytic::AnalyticShape;
    let mut result = Vec::new();
    for p in supports {
        let path = PathBuf::from(
            p["path"]
                .as_str()
                .ok_or_else(|| bad("explicit plate prior path"))?,
        );
        let d = read(
            &path,
            p["sha256"]
                .as_str()
                .ok_or_else(|| bad("explicit plate prior pin"))?,
        )?;
        let cp = path
            .parent()
            .ok_or_else(|| bad("explicit plate prior owner"))?
            .join("native/document/master.checkpoint.json");
        if d["native_geometry_written"] != true
            || d["native_result"]["native_document"]["native_graph_verified"] != true
            || digest_file(&cp, MAX_NATIVE_CHECKPOINT_BYTES as u64)?
                != d["native_checkpoint_sha256"].as_str().unwrap_or("")
        {
            return Err(bad("explicit plate prior native checkpoint differs"));
        }
        let collection = read(
            &path.parent().unwrap().join(
                d["source_collection"]
                    .as_str()
                    .ok_or_else(|| bad("explicit plate prior collection"))?,
            ),
            d["source_collection_sha256"]
                .as_str()
                .ok_or_else(|| bad("explicit plate prior collection pin"))?,
        )?;
        let same = collection["registration_sha256"] == registration_sha;
        let proof = &d["native_result"]["analytic_occurrence_proof"];
        for row in d["accepted_component_candidates"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if row["native_binding_verified"] != true {
                continue;
            }
            let mut shapes = Vec::new();
            if proof["checkpoint_sha256"] == d["native_checkpoint_sha256"] {
                for w in proof["actual_world_components"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|w| w["instance"] == row["native_instance_key"])
                {
                    if let Ok(shape) = serde_json::from_value::<AnalyticShape>(w["shape"].clone()) {
                        shapes.push(shape);
                    }
                }
            }
            if shapes.is_empty() {
                for b in row["actual_material_boxes_mm"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    if let Ok(b) = serde_json::from_value::<[[i64; 3]; 2]>(b.clone()) {
                        shapes.push(AnalyticShape::RectPrism {
                            origin_mm: b[0],
                            size_mm: std::array::from_fn(|k| b[1][k] - b[0][k]),
                        });
                    }
                }
            }
            result.push((row.clone(), same, shapes));
        }
    }
    Ok(result)
}
fn run_explicit_plate_request_inner(
    raw: &[u8],
    ordinary_prior: Option<&[PriorPlateMember]>,
) -> Result<Value> {
    use crate::component_layout_analytic::{shapes_overlap, AnalyticShape};
    let req: ExplicitPlateRequest = serde_json::from_value(
        crate::request::strict_json(raw).map_err(|_| bad("plate request JSON"))?,
    )
    .map_err(|_| bad("plate request fields"))?;
    if req.schema != "tomoai.dxf-explicit-source-plate-request/1"
        || !req.allow_isolated_draft
        || !req.out.is_absolute()
        || req.out.exists()
        || req.selections.is_empty()
    {
        return Err(bad("fresh isolated source plate request"));
    }
    let inv = load_inventory(&req.source, &req.native, &req.native_sha256)?;
    let reg = read(&req.registration, &req.registration_sha256)?;
    let table = read(&req.level_table, &req.level_table_sha256)?;
    if table["source_id"] != req.source.source_id
        || table["source_sha256"] != req.source.source_sha256
        || table["inventory_sha256"] != req.source.inventory_sha256
    {
        return Err(bad("plate level table source differs"));
    }
    let owner_pair = if req
        .selections
        .iter()
        .any(|s| s.plate_role.foundation_scope())
    {
        let pin = req
            .architectural_datum_receipt
            .as_ref()
            .ok_or_else(|| bad("foundation source owner datum pin missing"))?;
        let pair = foundation_owner_pair(
            &pin.path,
            &pin.sha256,
            &req.source,
            &reg,
            &req.level_table_sha256,
        )?
        .ok_or_else(|| bad("foundation source owner datum unresolved"))?;
        if req.selections.iter().any(|s| {
            s.plate_role.foundation_scope()
                && mm(s.owner_nominal_level_m) != pair["architectural_elevation_mm"].as_i64()
        }) {
            return Err(bad(
                "foundation owner level differs from actual source datum",
            ));
        }
        Some(pair)
    } else {
        None
    };
    let pin: PreparedDxfPagePin = serde_json::from_value(inv["prepared_pages"].clone())
        .map_err(|_| bad("plate prepared pages"))?;
    let (carrier, carrier_sha) = match (&req.source.source_native, &req.source.source_native_sha256)
    {
        (Some(p), Some(s)) => (p.as_path(), s.as_str()),
        (None, None) => (req.native.as_path(), req.native_sha256.as_str()),
        _ => return Err(bad("plate source carrier")),
    };
    let source = PreparedDxfPages::load(
        pin,
        &req.source.drawing,
        &req.source.source_sha256,
        carrier,
        carrier_sha,
        req.source.unit_assumption.as_deref(),
    )?;
    let selected_records = inv["semantic_records"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let layer = r["source_record_reference"]["layer"].as_str().unwrap_or("");
            let v = void_layer(layer);
            if !v && slab_annotation_layer(layer) {
                return None;
            }
            if !v
                && r["semantic_candidates"] != json!(["slab"])
                && !foundation_layer(r["source_record_reference"]["layer"].as_str().unwrap_or(""))
            {
                return None;
            }
            Some((r["source_record_reference"]["record"].as_u64()?, (r, v)))
        })
        .collect::<BTreeMap<_, _>>();
    let mut curves = BTreeMap::<u64, Vec<(Value, Value)>>::new();
    for item in source.geometry_pages()? {
        let (p, page) = item?;
        for c in page["report"]["curves"]
            .as_array()
            .ok_or_else(|| bad("plate native page rows"))?
        {
            if let Some(id) = c["source_record"]
                .as_u64()
                .filter(|id| selected_records.contains_key(id))
            {
                curves
                    .entry(id)
                    .or_default()
                    .push((c.clone(), p["sha256"].clone()));
            }
        }
    }
    let thick = regex::Regex::new(
        r"(?i)(?:\bh\s*=|\u{677f}\u{539a}\s*[:=\u{ff1a}]?|slab\s*thickness\s*[:=]?)\s*([0-9]{1,4})",
    )
    .unwrap();
    let slab_mark = regex::Regex::new(
        r"(?i)(?:\b(?:B|WB|LB|SLAB)[-_]?[0-9]+\b|\u{677f}\u{539a}|slab\s*thickness)",
    )
    .unwrap();
    let no_slab = regex::Regex::new(
        r"(?i)(?:\u{65e0}(?:\u{5c4b}\u{9762})?\u{677f}|no\s+(?:roof\s+)?slab|\u{6d1e}\u{53e3})",
    )
    .unwrap();
    let mut prototypes = Vec::new();
    let mut instances = Vec::new();
    let mut rows = Vec::new();
    let mut pending = Vec::new();
    let mut levels = Vec::new();
    let mut admitted_shapes = Vec::<AnalyticShape>::new();
    let mut junctions = Vec::<Value>::new();
    for selection in &req.selections {
        let Some(scope) = inv["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|s| {
                s["sheet_grid_candidate_id"] == selection.scope_id
                    && if selection.plate_role.foundation_scope() {
                        role_foundation(s)
                    } else {
                        role_slab(s)
                            || (req.source_resolution_mode.permits_autonomous_draft()
                                && crate::dxf_component_draft::source_slabs::source_default(
                                    &inv, s, true,
                                )
                                .is_some_and(|(_, e, _)| {
                                    e["actual_source_global_default_top_notes"]
                                        .as_array()
                                        .is_some_and(|v| !v.is_empty())
                                }))
                    }
            })
        else {
            pending.push(
                json!({"scope_id":selection.scope_id,"reason":"actual_slab_plan_role_unresolved"}),
            );
            continue;
        };
        let Some(compare) = reg["source_sheet_comparisons"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|s| {
                s["sheet_grid_candidate_id"] == selection.scope_id
                    && s["source_id"] == req.source.source_id
                    && s["source_sha256"] == req.source.source_sha256
                    && s["inventory_sha256"] == req.source.inventory_sha256
            })
        else {
            pending.push(json!({"scope_id":selection.scope_id,"reason":"actual_slab_registration_unresolved"}));
            continue;
        };
        let map = &compare["comparison"]["nominal_mapping"];
        let Some(bounds) =
            serde_json::from_value::<[f64; 4]>(scope["grid_bounds_xy_m"].clone()).ok()
        else {
            continue;
        };
        let top = table["consensus_level_rows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| {
                v["level_key"] == selection.upper_level_key
                    && v["table_role"] == "structural_elevation"
                    && v["state"] == "consistent_source_table_elevation"
            })
            .collect::<Vec<_>>();
        let [top] = top.as_slice() else {
            pending
                .push(json!({"scope_id":selection.scope_id,"reason":"actual_slab_top_unresolved"}));
            continue;
        };
        let Some(top_mm) = top["nominal_elevation_m"].as_f64().and_then(mm) else {
            continue;
        };
        let rings = selected_records
            .iter()
            .filter_map(|(id, (row, void))| {
                let foundation = foundation_layer(
                    row["source_record_reference"]["layer"]
                        .as_str()
                        .unwrap_or(""),
                );
                if !*void && foundation != selection.plate_role.foundation_scope() {
                    return None;
                }
                source_ring(row, curves.get(id)?, bounds, map, *void)
            })
            .collect::<Vec<_>>();
        // A closed source void crossing/inside the admitted scope cannot
        // silently disappear merely because its ring was not representable.
        let unresolved_local_voids = selected_records
            .iter()
            .filter(|(id, (_, is_void))| {
                *is_void
                    && curves.get(*id).is_some_and(|rs| {
                        rs.iter().any(|(c, _)| {
                            xyz(&c["curve"]["start"]).is_some_and(|p| {
                                p[0] >= bounds[0]
                                    && p[0] <= bounds[2]
                                    && p[1] >= bounds[1]
                                    && p[1] <= bounds[3]
                            })
                        })
                    })
                    && !rings
                        .iter()
                        .any(|ring| ring.void && ring.source_ref["record"].as_u64() == Some(**id))
            })
            .map(|(_, (r, _))| r["source_record_reference"].clone())
            .collect::<Vec<_>>();
        if !unresolved_local_voids.is_empty() {
            pending.push(json!({"scope_id":selection.scope_id,"reason":"actual_source_void_ring_unresolved","source_void_records":unresolved_local_voids}));
            continue;
        }
        let outer = rings.iter().filter(|r| !r.void).collect::<Vec<_>>();
        let actual_global_default = (!selection.plate_role.foundation_scope()
            && req.source_resolution_mode.permits_autonomous_draft())
        .then(|| crate::dxf_component_draft::source_slabs::source_default(&inv, scope, true))
        .flatten();
        let labels = label_rows(&inv, bounds, map);
        if selection.plate_role == PlateRole::GroundSlabSharedBoundaryConcept && outer.len() != 1 {
            pending.push(json!({"scope_id":selection.scope_id,"reason":"ground_slab_shared_boundary_not_unique"}));
            continue;
        }
        if selection.plate_role == PlateRole::GroundSlabSharedBoundaryConcept
            && selected_records.iter().any(|(id, (row, v))| {
                !*v && row["semantic_candidates"] == json!(["slab"])
                    && !foundation_layer(
                        row["source_record_reference"]["layer"]
                            .as_str()
                            .unwrap_or(""),
                    )
                    && curves
                        .get(id)
                        .and_then(|c| source_ring(row, c, bounds, map, false))
                        .is_some()
            })
        {
            pending.push(json!({"scope_id":selection.scope_id,"reason":"independent_slab_plan_boundary_requires_source_role_binding"}));
            continue;
        }
        let units = table["actual_tables"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["table_role"] == "structural_elevation")
            .filter_map(|r| r["source_unit_to_metres"].as_f64().map(f64::to_bits))
            .collect::<std::collections::BTreeSet<_>>();
        let elevation_unit = if units.len() == 1 {
            units.iter().next().copied().map(f64::from_bits)
        } else {
            None
        };
        for outer_ring in &outer {
            let holes = rings
                .iter()
                .filter(|r| r.void && r.points.iter().all(|p| contains(&outer_ring.points, *p)))
                .collect::<Vec<_>>();
            if holes.iter().any(|h| {
                outer
                    .iter()
                    .filter(|o| h.points.iter().all(|p| contains(&o.points, *p)))
                    .count()
                    != 1
            }) {
                pending.push(json!({"scope_id":selection.scope_id,"source":outer_ring.source_ref,"reason":"source_void_host_ambiguous"}));
                continue;
            }
            let in_material = |p: P| {
                contains(&outer_ring.points, p) && !holes.iter().any(|h| contains(&h.points, p))
            };
            let mut heights = BTreeMap::<i64, Vec<Value>>::new();
            let mut blockers = Vec::new();
            for (p, l) in &labels {
                let t = l["native_row"]["display_text"].as_str().unwrap_or("");
                if !in_material(*p) {
                    continue;
                }
                if selection.plate_role.foundation_scope() {
                    if inv["units"]["metres_per_source_unit"] == 0.001 {
                        if let Some((h, z)) = elevation_unit
                            .and_then(|u| foundation_note_dimensions(selection.plate_role, t, u))
                        {
                            if z == top_mm {
                                heights.entry(h).or_default().push((*l).clone());
                            } else {
                                blockers.push((*l).clone());
                            }
                        }
                    }
                    if no_slab.is_match(t) {
                        blockers.push((*l).clone());
                    }
                    continue;
                }
                let h = thick.captures(t).and_then(|c| c[1].parse::<i64>().ok());
                if h == Some(0) || no_slab.is_match(t) {
                    blockers.push((*l).clone());
                    continue;
                }
                if slab_mark.is_match(t) && inv["units"]["metres_per_source_unit"] == 0.001 {
                    if let Some(h) = h.filter(|x| *x > 0) {
                        heights.entry(h).or_default().push((*l).clone());
                    }
                }
            }
            let mut global_default_evidence = None;
            if heights.is_empty() && blockers.is_empty() {
                if let Some((depth, ev, _)) = &actual_global_default {
                    if ev["actual_source_global_default_top_notes"]
                        .as_array()
                        .is_some_and(|v| !v.is_empty())
                    {
                        heights.insert(
                            *depth,
                            ev["actual_source_notes"]
                                .as_array()
                                .cloned()
                                .unwrap_or_default(),
                        );
                        global_default_evidence = Some(ev.clone());
                    }
                }
            }
            if heights.len() != 1 || !blockers.is_empty() {
                pending.push(json!({"scope_id":selection.scope_id,"source":outer_ring.source_ref,"reason":"plate_thickness_or_source_void_extent_unresolved","actual_thickness_labels":heights,"actual_conflicting_void_notes":blockers}));
                continue;
            }
            let (depth, thickness_labels) = heights.into_iter().next().unwrap();
            let lo = [
                outer_ring.points.iter().map(|p| p[0]).min().unwrap(),
                outer_ring.points.iter().map(|p| p[1]).min().unwrap(),
            ];
            let hi = [
                outer_ring.points.iter().map(|p| p[0]).max().unwrap(),
                outer_ring.points.iter().map(|p| p[1]).max().unwrap(),
            ];
            let z = top_mm - depth;
            let origin = [lo[0], lo[1], z];
            let local = |r: &[P]| {
                r.iter()
                    .map(|p| [p[0] - lo[0], p[1] - lo[1]])
                    .collect::<Vec<_>>()
            };
            let key = format!(
                "plate-{}-{}",
                rows.len() + 1,
                &req.source.source_sha256[..12]
            );
            // Native seed identity depends on the normalized prototype key,
            // not the layout building key. New foundation/ground roles must
            // not reuse the previously appended ordinary slab seed.
            let key = match selection.plate_role {
                PlateRole::Slab if ordinary_prior.is_some() => {
                    let pin = crate::agent_loop::hash(
                        &serde_json::to_vec(&json!([
                            req.source.source_sha256,
                            selection.scope_id,
                            selection.upper_level_key,
                            outer_ring.source_ref,
                            "explicit-slab-supplement"
                        ]))
                        .unwrap(),
                    );
                    format!("plate-supplement-{}", &pin[..16])
                }
                PlateRole::Slab => key,
                PlateRole::FoundationRaft | PlateRole::GroundSlabSharedBoundaryConcept => {
                    let role = if selection.plate_role == PlateRole::FoundationRaft {
                        "raft"
                    } else {
                        "ground-concept"
                    };
                    let pin = crate::agent_loop::hash(
                        &serde_json::to_vec(&json!([
                            req.source.source_sha256,
                            selection.scope_id,
                            outer_ring.source_ref,
                            selection.upper_level_key,
                            role
                        ]))
                        .unwrap(),
                    );
                    format!("plate-{role}-{}", &pin[..16])
                }
            };
            let group = format!("source-plate-level-{}", selection.upper_level_key);
            let profile = json!({"outer_mm":local(&outer_ring.points),"holes_mm":holes.iter().map(|r|local(&r.points)).collect::<Vec<_>>()});
            if let Some(prior) = ordinary_prior {
                let shape: AnalyticShape = match serde_json::from_value(
                    json!({"kind":"planar_plate_prism","origin_mm":origin,"profile":profile,"depth_mm":depth}),
                ) {
                    Ok(v) => v,
                    Err(_) => {
                        pending.push(json!({"source":outer_ring.source_ref,"reason":"explicit_source_profile_not_native_representable"}));
                        continue;
                    }
                };
                let Ok(bounds) = shape.nominal_bounds() else {
                    pending.push(json!({"source":outer_ring.source_ref,"reason":"explicit_source_profile_not_native_representable"}));
                    continue;
                };
                let mut blocked = Vec::new();
                let mut local_junctions = Vec::new();
                for (other, same, shapes) in prior {
                    let ob = serde_json::from_value::<[[i64; 3]; 2]>(
                        other["nominal_world_bounds_mm"].clone(),
                    )
                    .ok();
                    if ob.is_some_and(|b| !crate::dxf_component_draft::box_overlap(bounds, b)) {
                        continue;
                    }
                    let overlap = if shapes.is_empty() {
                        None
                    } else {
                        shapes
                            .iter()
                            .map(|v| shapes_overlap(shape, *v))
                            .collect::<Result<Vec<_>>>()
                            .ok()
                            .map(|v| v.into_iter().any(|x| x))
                    };
                    if overlap == Some(false) {
                        continue;
                    }
                    let role = other["class"].as_str().unwrap_or("");
                    // A plate and actual beam at its authored top, or a
                    // column whose real endpoint meets/enters the slab,
                    // are ordinary same-source structural junctions.
                    let at_slab = ob.is_some_and(|b| match role {
                        "beam" => b[1][2] == top_mm,
                        "column" => {
                            (z..=top_mm).contains(&b[1][2]) || (z..=top_mm).contains(&b[0][2])
                        }
                        "wall" => b[1][2] == top_mm || b[1][2] == z,
                        _ => false,
                    });
                    let actual = *same && at_slab && other["source_id"] == req.source.source_id;
                    if permits_source_structural_junction(
                        req.source_resolution_mode,
                        "slab",
                        role,
                        actual,
                    ) {
                        local_junctions.push(json!({"kind":"source_supported_nominal_structural_junction","source_plate":outer_ring.source_ref,"prior_component_id":other["component_id"],"actual_positive_material_intersection":overlap,"exact_intersection_verified":overlap.is_some(),"measurement_verified":false,"structural_support_verified":false}));
                    } else {
                        blocked.push(json!({"prior_component_id":other["component_id"],"prior_role":role,"actual_positive_material_intersection":overlap}));
                    }
                }
                if !blocked.is_empty()
                    || admitted_shapes
                        .iter()
                        .any(|v| !matches!(shapes_overlap(shape, *v), Ok(false)))
                {
                    pending.push(json!({"source":outer_ring.source_ref,"reason":"explicit_source_plate_already_covered_or_conflicting_material","actual_prior_material_candidates":blocked}));
                    continue;
                }
                admitted_shapes.push(shape);
                junctions.extend(local_junctions);
            }
            prototypes.push(json!({"key":key,"local_min_mm":[0,0,0],"extent_mm":[hi[0]-lo[0],hi[1]-lo[1],depth],"parts":[{"key":"plate","role":"floor","material":"nominal","repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Actual registered closed source plate and explicit inner void loops with source label thickness. Gross nominal material, joint ownership not yet partitioned.","shape":{"kind":"planar_plate_prism","origin_mm":[0,0,0],"profile":profile,"depth_mm":depth}}],"protected_voids":[]}));
            instances.push(json!({"key":key,"prototype":key,"group":group,"origin_mm":origin}));
            levels.push(json!({"level_group":group,"elevation_mm":mm(selection.owner_nominal_level_m),"basis":"owner_nominal_source_level"}));
            let refs = outer_ring
                .refs
                .iter()
                .cloned()
                .chain(holes.iter().flat_map(|r| r.refs.iter().cloned()))
                .collect::<Vec<_>>();
            let area = area2(&outer_ring.points).abs()
                - holes.iter().map(|r| area2(&r.points).abs()).sum::<i128>();
            let id = crate::agent_loop::hash(
                &serde_json::to_vec(&json!([
                    req.source.source_sha256,
                    selection.scope_id,
                    outer_ring.source_ref
                ]))
                .unwrap(),
            );
            let same_scope_repeated = req
                .selections
                .iter()
                .filter(|s| {
                    s.scope_id == selection.scope_id && s.plate_role == selection.plate_role
                })
                .count()
                > 1;
            let id = if selection.plate_role.foundation_scope() || same_scope_repeated {
                crate::agent_loop::hash(
                    &serde_json::to_vec(&json!([
                        id,
                        selection.plate_role,
                        selection.upper_level_key
                    ]))
                    .unwrap(),
                )
            } else {
                id
            };
            rows.push(json!({"component_id":id,"class":"slab","source_id":req.source.source_id,"source_scope_id":selection.scope_id,"source_segment_references":refs,"actual_source_plate_outer":outer_ring.source_ref,"actual_source_void_loops":holes.iter().map(|r|json!({"source":r.source_ref,"nominal_ring_mm":r.points})).collect::<Vec<_>>(),
                "actual_source_thickness_labels":thickness_labels,"actual_excluded_void_or_no_slab_notes":labels.iter().filter(|(p,l)|!in_material(*p)&&no_slab.is_match(l["native_row"]["display_text"].as_str().unwrap_or(""))).map(|(_,l)|*l).collect::<Vec<_>>(),"actual_source_top_level":top,"nominal_source_plate_profile_mm":{"outer":outer_ring.points,"holes":holes.iter().map(|r|&r.points).collect::<Vec<_>>()},"nominal_source_area_twice_mm2":area.to_string(),"nominal_thickness_mm":depth,"nominal_world_bounds_mm":[origin,[hi[0],hi[1],top_mm]],"native_instance_key":key,"native_prototype_key":key,"native_part_count":1,"actual_material_boxes_mm":[],"ifc_geometry_profile":"cardinal_facets","level_group":group,"nominal_level_elevation_mm":mm(selection.owner_nominal_level_m),"vertical_dimension_basis":"actual_explicit_source_slab_thickness_and_structural_top","gross_plate_material":true,"joint_material_partition_verified":false,"semantic_verified":false}));
            if !selection.plate_role.foundation_scope() {
                let row = rows.last_mut().expect("plate component");
                row["ifc_geometry_profile"] = json!("planar_facets");
                row["source_level_key"] = json!(selection.upper_level_key);
                if let Some(ev) = global_default_evidence {
                    let assumption=SourceAssumption::new(req.source_resolution_mode,SourceAssumptionBasis::SourceSupportedInference,
                        vec![row["actual_source_plate_outer"].clone(),ev.clone()],
                        "The actual closed source slab outline preserves its authored holes. The registered structural plan explicitly declares the global slab thickness and top baseline; no local thickness or void contradiction was identified. This is an editable nominal design, not measured or structurally certified.".into());
                    row["actual_global_plate_default_evidence"] = ev;
                    row["source_assumptions"] = json!([assumption]);
                }
            }
            if selection.plate_role.foundation_scope() {
                let row = rows.last_mut().expect("plate component");
                let is_raft = selection.plate_role == PlateRole::FoundationRaft;
                row["actual_plate_role"] = json!(selection.plate_role);
                row["source_level_key"] = json!("floor_1");
                row["architectural_datum_evidence"] = owner_pair.clone().unwrap_or(Value::Null);
                row["ifc_geometry_profile"] = json!("planar_facets");
                row["ifc_predefined_type_candidate"] =
                    json!(if is_raft { "BASESLAB" } else { "FLOOR" });
                row["source_boundary_verified"] = json!(is_raft);
                row["vertical_dimension_basis"] =
                    json!("actual_source_role_specific_thickness_and_structural_top");
                if !is_raft {
                    row["source_boundary_assumption"] =
                        json!("shared_foundation_plan_outline_concept_not_source_verified");
                    row["requires_architect_confirmation"] =
                        json!(!req.source_resolution_mode.permits_autonomous_draft());
                    let assumption=SourceAssumption::new(req.source_resolution_mode,SourceAssumptionBasis::SharedRegisteredPlanOutline,
                        std::iter::once(row["actual_source_plate_outer"].clone())
                        .chain(row["actual_source_thickness_labels"].as_array().into_iter().flatten().cloned()).collect(),
                        "Ground slab thickness and structural top are source-bound; the same registered foundation plan outline is used as the nominal ground slab boundary because an independent slab outline is not established.".into());
                    row["source_resolution_mode"] = json!(req.source_resolution_mode);
                    row["source_assumptions"] = json!([assumption]);
                }
                // Independently located matching thickness/top notes, not
                // used to invent a second plan outline.
                if let Some(unit) = elevation_unit {
                    row["actual_corroborating_plate_notes"] = json!(inv["native_label_evidence"]
                        ["labels"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|l| foundation_note(
                            selection.plate_role,
                            l["native_row"]["display_text"].as_str().unwrap_or(""),
                            unit,
                            top_mm
                        ) == Some(depth))
                        .collect::<Vec<_>>());
                }
            }
        }
    }
    if rows.is_empty() {
        if ordinary_prior.is_some() {
            fs::create_dir(&req.out).map_err(|_| bad("explicit slab outcome directory"))?;
            let result = json!({"schema":"tomoai.dxf-component-draft/1","state":"no_additional_actual_explicit_source_plate","native_geometry_written":false,"append_eligible":false,"accepted_component_candidates":[],"unresolved_component_candidates":pending});
            save(&req.out.join("component-draft.json"), &result)?;
            return Ok(result);
        }
        return Err(bad("no actual explicit source plate candidate"));
    }
    fs::create_dir(&req.out).map_err(|_| bad("plate output directory"))?;
    let witness = json!({"schema":"tomoai.dxf-explicit-source-plate-witness/1","source":req.source,"registration_sha256":req.registration_sha256,"level_table_sha256":req.level_table_sha256,"prepared_source_index_sha256":source.pin.index_sha256,"components":rows,"unresolved":pending,"joint_material_partition_verified":false});
    let witness_path = req.out.join("source-plate-witness.json");
    save(&witness_path, &witness)?;
    let witness_sha = digest_file(&witness_path, u64::MAX)?;
    let mut layout = json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":format!("source-plates-{}",&witness_sha[..10]),"evidence":{"kind":"explicit_concept"},"materials":[{"key":"nominal","rgb":[205,205,205]}],"prototypes":prototypes,"instances":instances});
    // The public analytic compiler canonicalizes long source names to
    // native identifiers. Bind receipts to that actual normalized manifest,
    // retaining the original source-plan names as provenance (no guessed ID).
    let aliases = crate::component_layout::normalize_identifiers(&mut layout)?;
    for row in &mut rows {
        for (field, original) in [
            ("native_instance_key", "source_layout_instance_key"),
            ("native_prototype_key", "source_layout_prototype_key"),
            ("level_group", "source_layout_level_group"),
        ] {
            let raw = row[field]
                .as_str()
                .ok_or_else(|| bad("plate source layout identifier"))?
                .to_owned();
            let effective = aliases
                .get(&raw)
                .ok_or_else(|| bad("plate native layout identifier absent"))?;
            row[original] = json!(raw);
            row[field] = json!(effective);
        }
    }
    for level in &mut levels {
        let raw = level["level_group"]
            .as_str()
            .ok_or_else(|| bad("plate source level identifier"))?
            .to_owned();
        let effective = aliases
            .get(&raw)
            .ok_or_else(|| bad("plate native level identifier absent"))?;
        level["source_layout_level_group"] = json!(raw);
        level["level_group"] = json!(effective);
    }
    save(&req.out.join("source-bound-layout.json"), &layout)?;
    let plan = prepare_analytic_component_layout(
        &serde_json::to_vec(&layout).map_err(|_| bad("source plate layout encoding"))?,
    )?;
    let native = run_agent_draft(
        &plan,
        &json!({"kind":"actual_source_closed_plate_profiles","source_evidence":{"source_collection_sha256":witness_sha}}),
        &req.native,
        &req.native_sha256,
        &req.out.join("native"),
    )?;
    let cp = req.out.join("native/document/master.checkpoint.json");
    let cp_sha = digest_file(&cp, MAX_NATIVE_CHECKPOINT_BYTES as u64)?;
    if native["native_document"]["native_graph_verified"] != true
        || native["native_document"]["native_checkpoint_sha256"] != cp_sha
        || native["actual_occurrence_bounds_checked"] != rows.len()
    {
        return Err(bad("actual native plate binding differs"));
    }
    let archive = read(&cp, &cp_sha)?;
    let graph = archive["edits"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .find_map(|v| v.get("document").filter(|d| d.is_object()))
        .ok_or_else(|| bad("plate native graph"))?;
    for row in &mut rows {
        let instance = graph["instances"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|i| i["name"] == row["native_instance_key"])
            .ok_or_else(|| bad("plate native instance"))?;
        let definition = graph["definitions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|d| d["id"] == instance["definition"])
            .ok_or_else(|| bad("plate native definition"))?;
        let members = definition["members"]
            .as_array()
            .filter(|m| m.len() == 1)
            .ok_or_else(|| bad("single exact plate native body"))?;
        let object = graph["objects"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|o| o["id"] == members[0])
            .ok_or_else(|| bad("plate native object"))?;
        let e = &object["geometry"]["entity"];
        let raw = e["archive"]
            .as_str()
            .ok_or_else(|| bad("plate BRep archive"))?;
        let body: Value = serde_json::from_str(raw).map_err(|_| bad("plate BRep JSON"))?;
        if e["kind"] != "body" || body["schema"] != "tomo.brep/2" {
            return Err(bad("plate body is not exact native BRep"));
        }
        row["native_occurrences"] = json!([{"source_body_id":body["id"],"object_id":object["id"],"instance_path":[instance["id"]],"definition_id":definition["id"],"metre_transform":instance["metre_transform"],"logical_part_role":"material_part"}]);
        row["native_binding_verified"] = json!(true);
    }
    let mut result = json!({"schema":"tomoai.dxf-component-draft/1","source_collection":"source-plate-witness.json","source_collection_sha256":witness_sha,"source_inventories":[req.source],"level_elevations_mm":levels,"accepted_component_candidates":rows,"unresolved_component_candidates":pending,"native_geometry_written":true,"native_checkpoint_sha256":cp_sha,"native_result":native,"measurement_verified":false,"physical_registration_verified":false,"joint_material_partition_verified":false,"append_eligible":false,"provider_calls":0});
    let assumptions = result["accepted_component_candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|r| {
            r["source_assumptions"]
                .as_array()
                .into_iter()
                .flatten()
                .cloned()
        })
        .collect::<Vec<_>>();
    if !assumptions.is_empty() {
        result["source_resolution_mode"] = json!(req.source_resolution_mode);
        result["source_assumptions"] = json!(assumptions);
    }
    if ordinary_prior.is_some() {
        result["append_eligible"] = json!(req.source_resolution_mode.permits_autonomous_draft());
        result["source_resolution_mode"] = json!(req.source_resolution_mode);
        result["actual_reasonable_structural_junction_count"] = json!(junctions.len());
        result["design_confirmation_notices"] = json!(junctions);
        result["native_geometry_admitted_to_isolated_draft"] = json!(true);
    }
    save(&req.out.join("component-draft.json"), &result)?;
    Ok(result)
}
/// Existing horizontal source selections are the only authority for this
/// distinct exact polygon supplement. The model supplies no new coordinates.
pub(crate) fn ordinary_explicit_plate_request(
    slab: &Value,
    supports: &[Value],
) -> Result<Option<Value>> {
    if !SourceResolutionMode::from_request(slab)?.permits_autonomous_draft() {
        return Ok(None);
    }
    let s = &slab["scoped_registration"];
    let Some(source) = s["inventories"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| r["source_id"] == "structural")
    else {
        return Ok(None);
    };
    let selections=s["selections"].as_array().into_iter().flatten().filter(|r|r["allowed_classes"]==json!(["slab"])).map(|v|json!({"scope_id":v["sheet_grid_candidate_id"],"upper_level_key":v["vertical_level_binding"]["upper_level_key"],"owner_nominal_level_m":v["owner_nominal_level_m"]})).collect::<Vec<_>>();
    if selections.is_empty() {
        return Ok(None);
    }
    Ok(Some(
        json!({"schema":"tomoai.dxf-explicit-source-plate-request/1","source":source,"registration":s["registration"],"registration_sha256":s["registration_sha256"],"level_table":s["level_table_receipt"]["path"],"level_table_sha256":s["level_table_receipt"]["sha256"],"native":slab["native"],"native_sha256":slab["native_sha256"],"allow_isolated_draft":true,"source_resolution_mode":"autonomous_complete","selections":selections,"ordinary_support_component_receipts":supports}),
    ))
}
pub(crate) fn run_ordinary_explicit_plate_stage(mut request: Value, out: &Path) -> Result<Value> {
    let prior = ordinary_prior_members(
        request["ordinary_support_component_receipts"]
            .as_array()
            .ok_or_else(|| bad("explicit plate prior members"))?,
        request["registration_sha256"]
            .as_str()
            .ok_or_else(|| bad("explicit plate registration pin"))?,
    )?;
    request
        .as_object_mut()
        .unwrap()
        .remove("ordinary_support_component_receipts");
    request["out"] = json!(out);
    run_explicit_plate_request_inner(
        &serde_json::to_vec(&request).map_err(|_| bad("explicit plate request encoding"))?,
        Some(&prior),
    )
}
fn foundation_owner_pair(
    datum_path: &Path,
    datum_sha: &str,
    source: &InventoryPin,
    reg: &Value,
    table_sha: &str,
) -> Result<Option<Value>> {
    let d = read(datum_path, datum_sha)?;
    if d["actual_structural_table_sha256"] != table_sha
        || d["structural_source_sha256"] != source.source_sha256
        || d["structural_inventory_sha256"] != source.inventory_sha256
        || !reg["source_sheet_comparisons"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|r| {
                r["source_id"] == "architectural"
                    && r["source_sha256"] == d["architectural_source_sha256"]
                    && r["inventory_sha256"] == d["architectural_inventory_sha256"]
                    && r["comparison"]["nominal_mapping"].is_object()
            })
    {
        return Err(bad("foundation owner datum source binding differs"));
    }
    let rows = d["paired_architectural_structural_datums"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| {
            r["level_key"] == "floor_1"
                && r["state"] == "nominal_source_datum_pair"
                && r["architectural_elevation_mm"].is_number()
                && r["structural_datum_mm"].is_number()
        })
        .collect::<Vec<_>>();
    let [r] = rows.as_slice() else {
        return Ok(None);
    };
    Ok(Some(
        json!({"source_level_key":r["level_key"],"actual_architectural_datum_receipt_sha256":datum_sha,
        "architectural_elevation_mm":r["architectural_elevation_mm"],"structural_datum_mm":r["structural_datum_mm"]}),
    ))
}
/// Discover the foundation from the actual registered plan and the independent
/// structural level table. Ground-slab geometry uses only an explicitly
/// separate nominal concept when its own plan boundary is not established.
pub(crate) fn foundation_stage_request(
    source: &Value,
    registration: &Path,
    registration_sha: &str,
    table: &Path,
    table_sha: &str,
    datums: &Path,
    datums_sha: &str,
    native: &Path,
    native_sha: &str,
    role: PlateRole,
) -> Result<Option<Value>> {
    let source: InventoryPin =
        serde_json::from_value(source.clone()).map_err(|_| bad("foundation source pin"))?;
    let inventory = load_inventory(&source, native, native_sha)?;
    let reg = read(registration, registration_sha)?;
    let levels = read(table, table_sha)?;
    let top_key = if role == PlateRole::FoundationRaft {
        "raft_top"
    } else {
        "floor_1"
    };
    let top = levels["consensus_level_rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| {
            v["level_key"] == top_key
                && v["table_role"] == "structural_elevation"
                && v["state"] == "consistent_source_table_elevation"
        })
        .collect::<Vec<_>>();
    let [top] = top.as_slice() else {
        return Ok(None);
    };
    let Some(top_mm) = top["nominal_elevation_m"].as_f64().and_then(mm) else {
        return Ok(None);
    };
    let units = levels["actual_tables"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["table_role"] == "structural_elevation")
        .filter_map(|v| v["source_unit_to_metres"].as_f64().map(f64::to_bits))
        .collect::<std::collections::BTreeSet<_>>();
    let Some(unit) = units
        .iter()
        .next()
        .copied()
        .filter(|_| units.len() == 1)
        .map(f64::from_bits)
    else {
        return Ok(None);
    };
    let Some(owner) = foundation_owner_pair(datums, datums_sha, &source, &reg, table_sha)? else {
        return Ok(None);
    };
    let Some(owner_level) = owner["architectural_elevation_mm"]
        .as_f64()
        .map(|v| v / 1000.)
    else {
        return Ok(None);
    };
    let selections=inventory["sheet_grid_scopes"]["sheet_grid_candidates"].as_array().into_iter().flatten()
        .filter(|s|role_foundation(s))
        .filter_map(|s|{
            let id=s["sheet_grid_candidate_id"].as_str()?;
            let compare=reg["source_sheet_comparisons"].as_array().into_iter().flatten().find(|v|v["sheet_grid_candidate_id"]==id && v["source_id"]==source.source_id && v["source_sha256"]==source.source_sha256 && v["inventory_sha256"]==source.inventory_sha256)?;
            let map=&compare["comparison"]["nominal_mapping"];
            let bounds: [f64;4]=serde_json::from_value(s["grid_bounds_xy_m"].clone()).ok()?;
            if !map.is_object()||!label_rows(&inventory,bounds,map).iter().any(|(_,l)|foundation_note(role,l["native_row"]["display_text"].as_str().unwrap_or(""),unit,top_mm).is_some()){
                return None;
            }
            Some(json!({"scope_id":id,"upper_level_key":top_key,"owner_nominal_level_m":owner_level,"plate_role":role}))
        }).collect::<Vec<_>>();
    if selections.is_empty() {
        return Ok(None);
    }
    Ok(Some(
        json!({"schema":"tomoai.dxf-explicit-source-plate-request/1","source":source,
        "registration":registration,"registration_sha256":registration_sha,"level_table":table,"level_table_sha256":table_sha,
        "native":native,"native_sha256":native_sha,"allow_isolated_draft":true,"architectural_datum_receipt":{"path":datums,"sha256":datums_sha},"selections":selections}),
    ))
}
/// Promote only the actual source raft (not a shared-boundary ground concept)
/// whose material is disjoint from the already verified source-stage bodies.
pub(crate) fn run_foundation_stage(
    mut request: Value,
    out: &Path,
    supports: &[Value],
) -> Result<Value> {
    let mode = SourceResolutionMode::from_request(&request)?;
    let registration_sha = request["registration_sha256"].clone();
    request["out"] = json!(out);
    let mut draft = run_explicit_plate_request(
        &serde_json::to_vec(&request).map_err(|_| bad("foundation request encoding"))?,
    )?;
    let is_ground = draft["accepted_component_candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .all(|r| r["actual_plate_role"] == "ground_slab_shared_boundary_concept");
    if is_ground && !mode.permits_autonomous_draft() {
        return Ok(draft);
    }
    let mut prior = Vec::new();
    for p in supports {
        let path = PathBuf::from(
            p["path"]
                .as_str()
                .ok_or_else(|| bad("foundation support path"))?,
        );
        let d = read(
            &path,
            p["sha256"]
                .as_str()
                .ok_or_else(|| bad("foundation support pin"))?,
        )?;
        let cp = path
            .parent()
            .ok_or_else(|| bad("foundation support owner"))?
            .join("native/document/master.checkpoint.json");
        if d["native_geometry_written"] != true
            || d["native_result"]["native_document"]["native_graph_verified"] != true
            || digest_file(&cp, MAX_NATIVE_CHECKPOINT_BYTES as u64)?
                != d["native_checkpoint_sha256"].as_str().unwrap_or("")
        {
            return Err(bad("foundation prior native stage differs"));
        }
        let collection = if mode.permits_autonomous_draft() {
            let owner = path
                .parent()
                .ok_or_else(|| bad("source material collection owner"))?;
            Some(read(
                &owner.join(
                    d["source_collection"]
                        .as_str()
                        .ok_or_else(|| bad("source material collection"))?,
                ),
                d["source_collection_sha256"]
                    .as_str()
                    .ok_or_else(|| bad("source material collection pin"))?,
            )?)
        } else {
            None
        };
        let same_registration = collection
            .as_ref()
            .is_some_and(|c| c["registration_sha256"] == registration_sha);
        for row in d["accepted_component_candidates"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let mut actual_shapes = Vec::new();
            let proof = &d["native_result"]["analytic_occurrence_proof"];
            if proof["checkpoint_sha256"] == d["native_checkpoint_sha256"] {
                for w in proof["actual_world_components"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|w| w["instance"] == row["native_instance_key"])
                {
                    if let Ok(shape) = serde_json::from_value::<
                        crate::component_layout_analytic::AnalyticShape,
                    >(w["shape"].clone())
                    {
                        actual_shapes.push(shape);
                    }
                }
            }
            prior.push((row.clone(), same_registration, actual_shapes));
        }
    }
    let mut admitted = true;
    let mut conflicts = Vec::new();
    let mut notices = Vec::new();
    for row in draft["accepted_component_candidates"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let outer: Vec<P> =
            serde_json::from_value(row["nominal_source_plate_profile_mm"]["outer"].clone())
                .map_err(|_| bad("foundation material profile"))?;
        let holes = serde_json::from_value(row["nominal_source_plate_profile_mm"]["holes"].clone())
            .map_err(|_| bad("foundation material holes"))?;
        let b: crate::dxf_component_draft::SolidBox =
            serde_json::from_value(row["nominal_world_bounds_mm"].clone())
                .map_err(|_| bad("foundation material bounds"))?;
        let Some(cells) =
            crate::dxf_component_draft::joint_plate_cells(outer, holes, b[0][2], b[1][2])
        else {
            admitted = false;
            continue;
        };
        let plate_shape: crate::component_layout_analytic::AnalyticShape = serde_json::from_value(
            draft["native_result"]["analytic_occurrence_proof"]["actual_world_components"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|w| w["instance"] == row["native_instance_key"])
                .ok_or_else(|| bad("actual source plate shape"))?["shape"]
                .clone(),
        )
        .map_err(|_| bad("actual source plate shape"))?;
        for (other, same_registration, analytic_shapes) in &prior {
            let ob: crate::dxf_component_draft::SolidBox =
                match serde_json::from_value(other["nominal_world_bounds_mm"].clone()) {
                    Ok(b) => b,
                    Err(_) if !analytic_shapes.is_empty() => {
                        let mut all = analytic_shapes.iter().map(|s| s.nominal_bounds());
                        let mut b = all.next().unwrap()?;
                        for r in all {
                            let r = r?;
                            for k in 0..3 {
                                b[0][k] = b[0][k].min(r[0][k]);
                                b[1][k] = b[1][k].max(r[1][k]);
                            }
                        }
                        b
                    }
                    Err(_) => {
                        admitted = false;
                        continue;
                    }
                };
            if crate::dxf_component_draft::box_overlap(b, ob) {
                let parts = serde_json::from_value::<Vec<crate::dxf_component_draft::SolidBox>>(
                    other["actual_material_boxes_mm"].clone(),
                )
                .unwrap_or_default();
                let overlapping = if !parts.is_empty() {
                    Some(cells.iter().any(|a| {
                        parts
                            .iter()
                            .any(|p| crate::dxf_component_draft::box_overlap(*a, *p))
                    }))
                } else if !analytic_shapes.is_empty() {
                    analytic_shapes
                        .iter()
                        .map(|v| crate::component_layout_analytic::shapes_overlap(plate_shape, *v))
                        .collect::<Result<Vec<_>>>()
                        .ok()
                        .map(|r| r.into_iter().any(|v| v))
                } else {
                    None
                };
                if overlapping != Some(false) {
                    // Same registered physical level + actual member role is
                    // needed to recognize a typical structural junction.
                    let same_floor =
                        other["nominal_level_elevation_mm"] == row["nominal_level_elevation_mm"];
                    let actual_junction = *same_registration
                        && same_floor
                        && other["native_binding_verified"] == true
                        && (other["source_id"] == row["source_id"]
                            || (other["class"] == "stair"
                                && other["native_family_relation"]["source_datums"]
                                    ["lower_elevation_mm"]
                                    == row["architectural_datum_evidence"]
                                        ["architectural_elevation_mm"]));
                    let ordinary = permits_source_structural_junction(
                        mode,
                        "slab",
                        other["class"].as_str().unwrap_or(""),
                        actual_junction,
                    );
                    if ordinary {
                        notices.push(json!({"kind":"source_supported_nominal_structural_junction","classification":"reasonable_architectural_connection",
                            "foundation_component_id":row["component_id"],"prior_component_id":other["component_id"],
                            "actual_positive_material_intersection":overlapping,"exact_intersection_verified":overlapping.is_some(),"requires_architect_confirmation":false,
                            "measurement_verified":false,"structural_support_verified":false,"action":"retain_source_derived_editable_members_and_nominal_connection"}));
                    } else {
                        admitted = false;
                        conflicts.push(json!({"foundation_component_id":row["component_id"],"prior_component_id":other["component_id"],"prior_material_clearance_unresolved_or_overlapping":true}));
                    }
                }
            }
            if other["class"] == "column"
                && other["nominal_level_elevation_mm"] == row["nominal_level_elevation_mm"]
                && (0..2).all(|k| b[0][k] < ob[1][k] && ob[0][k] < b[1][k])
                && (0..2).any(|k| ob[0][k] < b[0][k] || ob[1][k] > b[1][k])
            {
                notices.push(json!({"kind":"column_outline_extends_outside_source_raft_plan_boundary",
                    "classification":"source_geometry_review","foundation_component_id":row["component_id"],
                    "prior_column_component_id":other["component_id"],"actual_nominal_raft_bounds_mm":b,
                    "actual_nominal_column_bounds_mm":ob,"actual_vertical_gap_mm":(ob[0][2]-b[1][2]).max(0),"requires_architect_confirmation":true,
                    "structural_support_verified":false,"action":"preserve_actual_source_dimensions"}));
            }
        }
    }
    draft["append_eligible"] = json!(admitted);
    let ordinary_junctions = notices
        .iter()
        .filter(|v| v["kind"] == "source_supported_nominal_structural_junction")
        .count();
    draft["actual_foundation_material_clearance_verified"] =
        json!(admitted && ordinary_junctions == 0);
    if is_ground || ordinary_junctions > 0 {
        draft["source_resolution_mode"] = json!(mode);
        draft["actual_reasonable_structural_junction_count"] = json!(ordinary_junctions);
        draft["native_geometry_admitted_to_isolated_draft"] = json!(admitted);
    }
    draft["actual_foundation_material_conflicts"] = json!(conflicts);
    draft["design_confirmation_notices"] = json!(notices);
    // The gross witness stays immutable; this disposition is part of the
    // same fresh stage and never changes the actual native checkpoint.
    save(&out.join("component-draft.json"), &draft)?;
    Ok(draft)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn true_concave_region_and_inner_hole_membership() {
        let outer = [[0, 0], [8, 0], [8, 4], [5, 4], [5, 8], [0, 8]];
        let inner = [[1, 1], [1, 3], [3, 3], [3, 1]];
        assert!(contains(&outer, [2, 2]) && contains(&inner, [2, 2]));
        assert!(contains(&outer, [4, 6]) && !contains(&outer, [6, 6]));
        assert_eq!(area2(&outer).abs() - area2(&inner).abs(), 96);
    }
    #[test]
    #[ignore = "requires retained source-only slab request with actual hole and concave outer and local native carrier"]
    fn actual_retained_explicit_plate_holes_native() {
        let source_request = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_SLAB_REQUEST").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_PLATE_OUT").unwrap());
        let original = digest_file(&source_request, u64::MAX).unwrap();
        let req = read(&source_request, &original).unwrap();
        let s = &req["scoped_registration"];
        let source: InventoryPin = serde_json::from_value(
            s["inventories"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["source_id"] == "structural")
                .unwrap()
                .clone(),
        )
        .unwrap();
        let before = digest_file(&source.drawing, u64::MAX).unwrap();
        let selections=s["selections"].as_array().unwrap().iter().map(|v|json!({"scope_id":v["sheet_grid_candidate_id"],"upper_level_key":v["vertical_level_binding"]["upper_level_key"],"owner_nominal_level_m":v["owner_nominal_level_m"]})).collect::<Vec<_>>();
        let actual=run_explicit_plate_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-explicit-source-plate-request/1","source":source,
            "registration":s["registration"],"registration_sha256":s["registration_sha256"],"level_table":s["level_table_receipt"]["path"],"level_table_sha256":s["level_table_receipt"]["sha256"],
            "native":req["native"],"native_sha256":req["native_sha256"],"out":out,"allow_isolated_draft":true,"selections":selections})).unwrap()).unwrap();
        let rows = actual["accepted_component_candidates"].as_array().unwrap();
        assert_eq!(actual["native_geometry_written"], true);
        assert_eq!(rows.len(), selections.len());
        assert!(rows
            .iter()
            .all(|r| r["native_part_count"] == 1 && r["native_binding_verified"] == true));
        assert!(rows
            .iter()
            .any(|r| !r["actual_source_void_loops"].as_array().unwrap().is_empty()));
        assert!(rows
            .iter()
            .any(|r| r["nominal_source_plate_profile_mm"]["outer"]
                .as_array()
                .unwrap()
                .len()
                > 4));
        assert_eq!(actual["joint_material_partition_verified"], false);
        assert_eq!(digest_file(&source_request, u64::MAX).unwrap(), original);
        assert_eq!(digest_file(&source.drawing, u64::MAX).unwrap(), before);
    }
    #[test]
    #[ignore = "actual retained source closed L profile and hole; real native stage then progressive append"]
    fn actual_ordinary_explicit_plate_native_append() {
        let request = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_SLAB_REQUEST").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_PLATE_OUT").unwrap());
        let pin = digest_file(&request, u64::MAX).unwrap();
        let mut slab = read(&request, &pin).unwrap();
        slab["source_resolution_mode"] = json!("autonomous_complete");
        let supports = std::env::var_os("TOMOAI_ACTUAL_EXPLICIT_PLATE_SUPPORTS")
            .map(|p| serde_json::from_slice::<Vec<Value>>(&fs::read(p).unwrap()).unwrap())
            .unwrap_or_default();
        let req = ordinary_explicit_plate_request(&slab, &supports)
            .unwrap()
            .unwrap();
        fs::create_dir(&out).unwrap();
        let stage = out.join("plate");
        let d = run_ordinary_explicit_plate_stage(req, &stage).unwrap();
        assert_eq!(d["native_geometry_written"], true);
        assert_eq!(d["append_eligible"], true);
        assert!(d["accepted_component_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["nominal_source_plate_profile_mm"]["outer"]
                .as_array()
                .unwrap()
                .len()
                > 4
                && r["native_binding_verified"] == true));
        let receipt = stage.join("component-draft.json");
        let mut append = json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":slab["native"],"native_sha256":slab["native_sha256"],"out":out.join("append"),"stages":[{"component_draft_path":receipt,"component_draft_sha256":digest_file(&receipt,u64::MAX).unwrap(),"checkpoint_path":stage.join("native/document/master.checkpoint.json"),"checkpoint_sha256":d["native_checkpoint_sha256"]}]});
        if let Some(p) = std::env::var_os("TOMOAI_ACTUAL_EXPLICIT_PLATE_PRIOR") {
            let p = PathBuf::from(p);
            append["prior"] =
                json!({"receipt_path":p,"receipt_sha256":digest_file(&p,u64::MAX).unwrap()});
        }
        let a = crate::dxf_progressive_append::run_append_request(
            &serde_json::to_vec(&append).unwrap(),
        )
        .unwrap();
        assert_eq!(a["native_graph_verified"], true);
        assert!(
            a["logical_component_count"].as_u64().unwrap()
                >= d["accepted_component_candidates"].as_array().unwrap().len() as u64
        );
        assert_eq!(digest_file(&request, u64::MAX).unwrap(), pin);
    }
    #[test]
    fn explicit_raft_and_ground_slab_notes_are_distinct() {
        assert_eq!(
            foundation_note(
                PlateRole::FoundationRaft,
                "raft slab thickness 300 top elevation -0.4",
                1.,
                -400
            ),
            Some(300)
        );
        assert_eq!(
            foundation_note(
                PlateRole::GroundSlabSharedBoundaryConcept,
                "ground floor slab thickness 175 top elevation -225 mm",
                1.,
                -225
            ),
            Some(175)
        );
        assert_eq!(
            foundation_note(
                PlateRole::FoundationRaft,
                "ground floor slab thickness 175 top elevation -225 mm",
                1.,
                -225
            ),
            None
        );
        assert_eq!(
            foundation_note(
                PlateRole::FoundationRaft,
                "raft thickness 300 top -0.4",
                1.,
                -500
            ),
            None
        );
        assert!(foundation_layer("S-FOUNDATION"));
        assert!(!foundation_layer("S-SLAB"));
    }
    #[test]
    #[ignore = "actual retained structural source foundation and separate editable ground concept"]
    fn actual_retained_source_foundation_and_ground_concept() {
        let beam = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_BEAM_REQUEST").unwrap());
        let datum = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_FOUNDATION_DATUMS").unwrap());
        let prior = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_FOUNDATION_PRIOR").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_FOUNDATION_OUT").unwrap());
        let bp = digest_file(&beam, u64::MAX).unwrap();
        let dp = digest_file(&datum, u64::MAX).unwrap();
        let pp = digest_file(&prior, u64::MAX).unwrap();
        let b = read(&beam, &bp).unwrap();

        let before = read(&prior, &pp).unwrap();
        let s = &b["scoped_registration"];
        let source = s["inventories"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["source_id"] == "structural")
            .unwrap();
        let path = |v: &Value| PathBuf::from(v.as_str().unwrap());
        let native = path(&b["native"]);
        let sha = b["native_sha256"].as_str().unwrap();
        let request = |role| {
            foundation_stage_request(
                source,
                &path(&s["registration"]),
                s["registration_sha256"].as_str().unwrap(),
                &path(&s["level_table_receipt"]["path"]),
                s["level_table_receipt"]["sha256"].as_str().unwrap(),
                &datum,
                &dp,
                &native,
                sha,
                role,
            )
            .unwrap()
            .unwrap()
        };
        let supports = before["stages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| json!({"path":v["component_draft_path"],"sha256":v["component_draft_sha256"]}))
            .collect::<Vec<_>>();
        fs::create_dir(&out).unwrap();
        let raft_out = out.join("foundation-native");
        let raft =
            run_foundation_stage(request(PlateRole::FoundationRaft), &raft_out, &supports).unwrap();
        assert_eq!(raft["actual_foundation_material_clearance_verified"], true);
        assert_eq!(raft["append_eligible"], true);
        assert!(raft["accepted_component_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["actual_plate_role"] == "foundation_raft"
                && r["native_binding_verified"] == true
                && r["native_part_count"] == 1
                && r["source_boundary_verified"] == true));
        let slab = run_foundation_stage(
            request(PlateRole::GroundSlabSharedBoundaryConcept),
            &out.join("ground-slab-concept"),
            &[],
        )
        .unwrap();
        assert_eq!(slab["append_eligible"], false);
        assert!(slab["accepted_component_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .all(
                |r| r["actual_plate_role"] == "ground_slab_shared_boundary_concept"
                    && r["native_binding_verified"] == true
                    && r["native_part_count"] == 1
                    && r["source_boundary_verified"] == false
            ));
        let receipt = raft_out.join("component-draft.json");
        let append = json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":native,"native_sha256":sha,"out":out.join("append"),
            "prior":{"receipt_path":prior,"receipt_sha256":pp},"stages":[{"component_draft_path":receipt,"component_draft_sha256":digest_file(&receipt,u64::MAX).unwrap(),"checkpoint_path":raft_out.join("native/document/master.checkpoint.json"),"checkpoint_sha256":raft["native_checkpoint_sha256"]}]});
        let actual = crate::dxf_progressive_append::run_append_request(
            &serde_json::to_vec(&append).unwrap(),
        )
        .unwrap();
        assert_eq!(actual["source_stages_unchanged"], true);
        assert_eq!(actual["native_graph_verified"], true);
        assert_eq!(
            actual["logical_component_count"].as_u64().unwrap(),
            before["logical_component_count"].as_u64().unwrap()
                + raft["accepted_component_candidates"]
                    .as_array()
                    .unwrap()
                    .len() as u64
        );
        assert_eq!(digest_file(&beam, u64::MAX).unwrap(), bp);
        assert_eq!(digest_file(&datum, u64::MAX).unwrap(), dp);
        assert_eq!(digest_file(&prior, u64::MAX).unwrap(), pp);
    }
    #[test]
    #[ignore = "actual retained source autonomous ground slab appended to source-bound building including stair"]
    fn actual_retained_autonomous_ground_slab_append() {
        let beam = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_BEAM_REQUEST").unwrap());
        let datum = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_FOUNDATION_DATUMS").unwrap());
        let prior = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_AUTO_GROUND_PRIOR").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_AUTO_GROUND_OUT").unwrap());
        let bp = digest_file(&beam, u64::MAX).unwrap();
        let dp = digest_file(&datum, u64::MAX).unwrap();
        let pp = digest_file(&prior, u64::MAX).unwrap();
        let b = read(&beam, &bp).unwrap();
        let before = read(&prior, &pp).unwrap();
        let s = &b["scoped_registration"];
        let source = s["inventories"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["source_id"] == "structural")
            .unwrap();
        let path = |v: &Value| PathBuf::from(v.as_str().unwrap());
        let native = path(&b["native"]);
        let sha = b["native_sha256"].as_str().unwrap();
        let mut req = foundation_stage_request(
            source,
            &path(&s["registration"]),
            s["registration_sha256"].as_str().unwrap(),
            &path(&s["level_table_receipt"]["path"]),
            s["level_table_receipt"]["sha256"].as_str().unwrap(),
            &datum,
            &dp,
            &native,
            sha,
            PlateRole::GroundSlabSharedBoundaryConcept,
        )
        .unwrap()
        .unwrap();
        let supports = before["stages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| json!({"path":v["component_draft_path"],"sha256":v["component_draft_sha256"]}))
            .collect::<Vec<_>>();
        fs::create_dir(&out).unwrap();
        let strict = run_foundation_stage(req.clone(), &out.join("strict"), &supports).unwrap();
        assert_eq!(strict["append_eligible"], false);
        assert_eq!(
            strict["source_assumptions"][0]["disposition"],
            "isolated_review_proposal"
        );
        req["source_resolution_mode"] = json!("autonomous_complete");
        let stage = out.join("autonomous");
        let ground = run_foundation_stage(req, &stage, &supports).unwrap();
        assert_eq!(ground["append_eligible"], true);
        assert_eq!(ground["native_geometry_admitted_to_isolated_draft"], true);
        assert_eq!(
            ground["source_assumptions"][0]["disposition"],
            "autonomous_isolated_draft"
        );
        assert_eq!(
            ground["source_assumptions"][0]["measurement_verified"],
            false
        );
        assert_eq!(
            ground["accepted_component_candidates"][0]["source_boundary_verified"],
            false
        );
        assert_eq!(
            ground["accepted_component_candidates"][0]["native_part_count"],
            1
        );
        let receipt = stage.join("component-draft.json");
        let append = json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":native,"native_sha256":sha,"out":out.join("append"),
            "prior":{"receipt_path":prior,"receipt_sha256":pp},"stages":[{"component_draft_path":receipt,"component_draft_sha256":digest_file(&receipt,u64::MAX).unwrap(),"checkpoint_path":stage.join("native/document/master.checkpoint.json"),"checkpoint_sha256":ground["native_checkpoint_sha256"]}]});
        let actual = crate::dxf_progressive_append::run_append_request(
            &serde_json::to_vec(&append).unwrap(),
        )
        .unwrap();
        assert_eq!(actual["source_stages_unchanged"], true);
        assert_eq!(actual["native_graph_verified"], true);
        assert_eq!(
            actual["logical_component_count"].as_u64().unwrap(),
            before["logical_component_count"].as_u64().unwrap()
                + ground["accepted_component_candidates"]
                    .as_array()
                    .unwrap()
                    .len() as u64
        );
        assert_eq!(digest_file(&beam, u64::MAX).unwrap(), bp);
        assert_eq!(digest_file(&datum, u64::MAX).unwrap(), dp);
        assert_eq!(digest_file(&prior, u64::MAX).unwrap(), pp);
    }
}
