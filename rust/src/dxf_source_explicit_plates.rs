//! Actual closed source slab profiles, with independently admitted void loops.
//! Uses the existing analytic native plate prism; no substitute mesh or
//! fabricated support enclosure. The isolated output is gross plate material;
//! a joint beam/plate material partition is a separate explicit operation.
use crate::{
    component_layout_analytic::prepare_analytic_component_layout,
    dxf_prepared_pages::{PreparedDxfPagePin, PreparedDxfPages},
    dxf_sheet_registration::{load_inventory, InventoryPin},
    reference_runner::{digest_file, run_agent_draft, MAX_NATIVE_CHECKPOINT_BYTES},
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
            let v = void_layer(r["source_record_reference"]["layer"].as_str().unwrap_or(""));
            if !v && r["semantic_candidates"] != json!(["slab"]) {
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
    for selection in &req.selections {
        let Some(scope) = inv["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|s| s["sheet_grid_candidate_id"] == selection.scope_id && role_slab(s))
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
            .filter_map(|(id, (row, void))| source_ring(row, curves.get(id)?, bounds, map, *void))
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
        let labels = label_rows(&inv, bounds, map);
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
            let group = format!("source-plate-level-{}", selection.upper_level_key);
            let profile = json!({"outer_mm":local(&outer_ring.points),"holes_mm":holes.iter().map(|r|local(&r.points)).collect::<Vec<_>>()});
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
            rows.push(json!({"component_id":id,"class":"slab","source_id":req.source.source_id,"source_scope_id":selection.scope_id,"source_segment_references":refs,"actual_source_plate_outer":outer_ring.source_ref,"actual_source_void_loops":holes.iter().map(|r|json!({"source":r.source_ref,"nominal_ring_mm":r.points})).collect::<Vec<_>>(),
                "actual_source_thickness_labels":thickness_labels,"actual_excluded_void_or_no_slab_notes":labels.iter().filter(|(p,l)|!in_material(*p)&&no_slab.is_match(l["native_row"]["display_text"].as_str().unwrap_or(""))).map(|(_,l)|*l).collect::<Vec<_>>(),"actual_source_top_level":top,"nominal_source_plate_profile_mm":{"outer":outer_ring.points,"holes":holes.iter().map(|r|&r.points).collect::<Vec<_>>()},"nominal_source_area_twice_mm2":area.to_string(),"nominal_thickness_mm":depth,"nominal_world_bounds_mm":[origin,[hi[0],hi[1],top_mm]],"native_instance_key":key,"native_prototype_key":key,"native_part_count":1,"actual_material_boxes_mm":[],"ifc_geometry_profile":"cardinal_facets","level_group":group,"nominal_level_elevation_mm":mm(selection.owner_nominal_level_m),"vertical_dimension_basis":"actual_explicit_source_slab_thickness_and_structural_top","gross_plate_material":true,"joint_material_partition_verified":false,"semantic_verified":false}));
        }
    }
    if rows.is_empty() {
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
    let result = json!({"schema":"tomoai.dxf-component-draft/1","source_collection":"source-plate-witness.json","source_collection_sha256":witness_sha,"source_inventories":[req.source],"level_elevations_mm":levels,"accepted_component_candidates":rows,"unresolved_component_candidates":pending,"native_geometry_written":true,"native_checkpoint_sha256":cp_sha,"native_result":native,"measurement_verified":false,"physical_registration_verified":false,"joint_material_partition_verified":false,"append_eligible":false,"provider_calls":0});
    save(&req.out.join("component-draft.json"), &result)?;
    Ok(result)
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
}
