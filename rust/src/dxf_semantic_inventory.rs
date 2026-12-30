//! Deterministic source-record semantic candidates for native-decoded DXF.
//! Classification is evidence, not physical design authority or geometry creation.
#[path = "dxf_semantic_labels.rs"]
mod labels;
#[path = "dxf_opening_schedule.rs"]
mod openings;
#[path = "dxf_sheet_grid_scopes.rs"]
mod sheet_scopes;
#[path = "dxf_semantic_topology.rs"]
mod topology;
use crate::{
    local_cad_source::{
        digest_local_drawing_source, inspect_local_dxf_source_page,
        MAX_LOCAL_DXF_PAGED_SOURCE_BYTES,
    },
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
/// Test the real grid grouping/registration from a retained native semantic
/// inventory without reopening or parsing the original drawing.
#[cfg(test)]
pub(crate) fn retained_grid_scopes_for_test(inventory: &Value, hints: &Value) -> Result<Value> {
    let hints: sheet_scopes::SheetAnchorHints =
        serde_json::from_value(hints.clone()).map_err(|_| bad("retained owner grid hints"))?;
    let rows = inventory["semantic_records"]
        .as_array()
        .ok_or_else(|| bad("retained semantic records"))?;
    Ok(sheet_scopes::find_scopes(
        rows,
        &inventory["native_label_evidence"],
        Some(&hints),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    source_id: String,
    drawing: PathBuf,
    source_sha256: String,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
    #[serde(default)]
    unit_assumption: Option<String>,
    #[serde(default)]
    owner_nominal_level_m: Option<f64>,
    #[serde(default)]
    prepared_pages: Option<crate::dxf_prepared_pages::PreparedDxfPagePin>,
    #[serde(default)]
    sheet_anchor_hints: Option<sheet_scopes::SheetAnchorHints>,
    #[serde(default)]
    scope_region_xy_m: Option<[f64; 4]>,
    #[serde(default = "default_native_labels")]
    build_topology: bool,
    #[serde(default)]
    summary_only: bool,
    #[serde(default = "default_native_labels")]
    retain_all_actual_segments: bool,
    #[serde(default = "default_native_labels")]
    include_native_labels: bool,
    #[serde(default = "default_time")]
    time_budget_seconds: u64,
}
fn default_native_labels() -> bool {
    true
}
fn default_time() -> u64 {
    60
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn save(path: &Path, v: &Value) -> Result<()> {
    crate::reference_runner::write_source_json(path, v, false).map(|_| ())
}
fn tokens(name: &str) -> Vec<String> {
    name.to_uppercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
fn column_reinforcement_layer(name: &str) -> bool {
    let l = name.to_uppercase();
    (l.contains("COLUM") || l.contains("PILLAR")) && (l.contains("HOOP") || l.contains("TIE"))
}
fn auxiliary_layer(name: &str) -> bool {
    if column_reinforcement_layer(name) {
        return true;
    }
    let t = tokens(name);
    let has = |names: &[&str]| t.iter().any(|x| names.contains(&x.as_str()));
    has(&[
        "DIM",
        "DIMS",
        "DIMENSION",
        "DIMENSIONS",
        "TEXT",
        "MTEXT",
        "ANNO",
        "ANNOTATION",
        "GRID",
        "AXIS",
        "AXES",
        "FURN",
        "FURNITURE",
        "HATCH",
        "CENTERLINE",
        "CENTERLINES",
        "CENTER",
        "ANNOT",
        "REIN",
        "REBAR",
        "REINF",
        "BARS",
        "EQPM",
        "EQUIP",
        "PIPE",
        "VPIPE",
        "MEP",
        "DETL",
        "DETAIL",
        "PLOT",
        "SYMB",
        "SHET",
        "SHEET",
        "TITLE",
        "HATH",
    ]) || [
        "尺寸", "文字", "标注", "轴线", "家具", "填充", "钢筋", "箍筋", "纵筋", "配筋", "详图",
        "图框", "设备", "管道", "地漏", "雨水",
    ]
    .iter()
    .any(|s| name.contains(s))
}
fn categories(name: &str) -> Vec<&'static str> {
    if auxiliary_layer(name) {
        return vec![];
    }
    let t = tokens(name);
    let has = |names: &[&str]| t.iter().any(|x| names.contains(&x.as_str()));
    let mut out = Vec::new();
    let mut hit = |class, words: &[&str], chinese: &[&str]| {
        if has(words) || chinese.iter().any(|s| name.contains(s)) {
            out.push(class)
        }
    };
    hit(
        "beam",
        &["BEAM", "BEAMS", "BM", "GIRDER", "GIRDERS"],
        &["梁"],
    );
    hit(
        "slab",
        &["SLAB", "SLABS", "FLOOR", "FLOORS", "FLOR"],
        &["楼板", "板"],
    );
    hit(
        "foundation",
        &["FOUNDATION", "FOUNDATIONS", "FOOTING", "FOOTINGS", "FNDN"],
        &["基础", "承台"],
    );
    hit("roof", &["ROOF", "ROOFS"], &["屋顶", "屋面"]);
    hit(
        "column",
        &[
            "COL",
            "COLS",
            "COLUMN",
            "COLUMNS",
            "PILLAR",
            "PILLARS",
            "COLU",
            "COLUM",
            "COLUMSECT",
            "COLUMNSECTION",
            "PCOLUMSECT",
        ],
        &["柱"],
    );
    // Curtain wall is a specific window/enclosure subtype, not a generic wall.
    let curtain = has(&["CURTAIN", "CURTAINWALL", "CWALL"]) || name.contains("幕墙");
    if curtain {
        hit(
            "curtain_wall",
            &["CURTAIN", "CURTAINWALL", "CWALL"],
            &["幕墙"],
        )
    } else {
        hit("wall", &["WALL", "WALLS"], &["墙"]);
        hit(
            "window",
            &["WINDOW", "WINDOWS", "WIND", "GLAZING", "GLAZ"],
            &["窗"],
        );
    }
    hit("door", &["DOOR", "DOORS"], &["门"]);
    hit(
        "stair",
        &["STAIR", "STAIRS", "STAIRCASE", "STAIRCASES", "STRS"],
        &["楼梯"],
    );
    hit(
        "railing",
        &[
            "RAIL",
            "RAILS",
            "RAILING",
            "RAILINGS",
            "BALUSTRADE",
            "HANDRAIL",
            "HANDRAILS",
        ],
        &["栏杆", "扶手"],
    );
    if name.to_ascii_uppercase().contains("D&W")
        || name.to_ascii_uppercase().contains("DOOR-WINDOW")
    {
        out.extend(["door", "window"]);
    }
    out.sort();
    out.dedup();
    out
}
fn family(c: &str) -> &str {
    match c {
        "foundation" | "roof" | "slab" => "slab_foundation_roof",
        "curtain_wall" | "window" => "window_curtain_wall",
        "stair_flight" => "stair",
        x => x,
    }
}
fn xyz(v: &Value) -> Option<[f64; 3]> {
    let p = [v["x"].as_f64()?, v["y"].as_f64()?, v["z"].as_f64()?];
    p.iter().all(|x| x.is_finite()).then_some(p)
}
fn closed_line_profile(rows: &[(Value, String)]) -> bool {
    // Native source path segments only; don't infer a gap or fabricated join.
    if rows.len() < 3 {
        return false;
    }
    let mut edges = Vec::new();
    for (v, _) in rows {
        if v["curve"]["kind"] != "line" {
            return false;
        }
        let (Some(a), Some(b)) = (xyz(&v["curve"]["start"]), xyz(&v["curve"]["end"])) else {
            return false;
        };
        if a == b || a[2] != b[2] {
            return false;
        }
        edges.push((a, b));
    }
    if edges
        .iter()
        .any(|(a, b)| a[2] != edges[0].0[2] || b[2] != edges[0].0[2])
    {
        return false;
    }
    let first = edges[0].0;
    let mut last = edges[0].1;
    let mut used = vec![false; edges.len()];
    used[0] = true;
    for _ in 1..edges.len() {
        if last == first {
            return false;
        }
        let Some((i, (a, b))) = edges
            .iter()
            .enumerate()
            .find(|(i, (a, b))| !used[*i] && (*a == last || *b == last))
        else {
            return false;
        };
        used[i] = true;
        last = if *a == last { *b } else { *a };
    }
    last == first
}
fn label_basis(
    record: &Value,
    records: &BTreeMap<u64, (Value, String)>,
) -> (Vec<&'static str>, Vec<Value>) {
    let own = categories(record["layer"].as_str().unwrap_or(""));
    let mut evidence = vec![
        json!({"record":record["ordinal"],"layer":record["layer"],"basis":"actual_native_entity_layer","categories":own}),
    ];
    let mut chosen = own.clone();
    if auxiliary_layer(record["layer"].as_str().unwrap_or("")) {
        return (chosen, evidence);
    }
    // Inherit only actual native expanded INSERT ancestor layers. Do not guess
    // a block name (native page does not expose names), nor classify root+leaf twice.
    if let Some(path) = record["occurrence_path"].as_array() {
        for id in path {
            let Some((parent, _)) = id.as_u64().and_then(|i| records.get(&i)) else {
                continue;
            };
            if parent["kind"] != "INSERT" {
                continue;
            }
            let c = categories(parent["layer"].as_str().unwrap_or(""));
            if c.is_empty() {
                continue;
            }
            evidence.push(json!({"record":parent["ordinal"],"layer":parent["layer"],"basis":"actual_native_insert_occurrence_ancestor_layer","categories":c}));
            for x in c {
                if !chosen.contains(&x) {
                    chosen.push(x)
                }
            }
        }
    }
    chosen.sort();
    (chosen, evidence)
}
pub fn run_inventory_request(raw: &[u8]) -> Result<Value> {
    run_inventory_request_impl(raw, false).map(|(v, _)| v)
}
pub(crate) fn run_inventory_request_published(raw: &[u8]) -> Result<(Value, String)> {
    run_inventory_request_impl(raw, true).map(|(v, pin)| (v, pin.expect("published inventory pin")))
}
fn run_inventory_request_impl(raw: &[u8], pin_requested: bool) -> Result<(Value, Option<String>)> {
    let v = crate::request::strict_json_bounded(raw, 1024 * 1024)
        .map_err(|_| bad("invalid semantic request"))?;
    let req: Request =
        serde_json::from_value(v).map_err(|_| bad("invalid semantic request fields"))?;
    if req.schema != "tomoai.dxf-semantic-inventory-request/1"
        || req.source_id.trim().is_empty()
        || req.time_budget_seconds == 0
        || !req.out.is_absolute()
        || req.owner_nominal_level_m.is_some_and(|x| !x.is_finite())
        || req
            .scope_region_xy_m
            .is_some_and(|b| !b.iter().all(|x| x.is_finite()) || b[0] >= b[2] || b[1] >= b[3])
    {
        return Err(bad(
            "source-local native inventory and fresh output required",
        ));
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh semantic inventory output required"))?;
    let start = Instant::now();
    let mut records = BTreeMap::<u64, (Value, String)>::new();
    let mut curves = BTreeMap::<u64, Vec<(Value, String)>>::new();
    let mut pages = Vec::new();
    let (mut ro, mut co) = (0, 0);
    let mut complete = false;
    let mut native_complete = false;
    let mut units = Value::Null;
    let mut fault = None;
    let prepared = req
        .prepared_pages
        .clone()
        .map(|pin| {
            crate::dxf_prepared_pages::PreparedDxfPages::load(
                pin,
                &req.drawing,
                &req.source_sha256,
                &req.native,
                &req.native_sha256,
                req.unit_assumption.as_deref(),
            )
        })
        .transpose()?;
    let mut prepared_iter = prepared.as_ref().map(|p| p.geometry_pages()).transpose()?;
    loop {
        let dir = req.out.join(format!("page-{:05}", pages.len() + 1));
        let started = Instant::now();
        let page = if let Some(iter) = &mut prepared_iter {
            let Some(item) = iter.next() else { break };
            let (row, raw) = item?;
            if row["record_offset"] != ro
                || row["curve_offset"] != co
                || raw["schema"] != "tomo.dxf-exact-inspection-page/1"
                || raw["inspection_only"] != true
            {
                return Err(bad("prepared geometry page sequence differs"));
            }
            json!({"native_receipt_sha256":row["sha256"],"source_record_page":raw["source_record_page"],"curve_page":raw["curve_page"],"report":raw["report"],"prepared_relative_path":row["relative_path"]})
        } else {
            match inspect_local_dxf_source_page(
                &req.drawing,
                &req.source_sha256,
                &req.native,
                &req.native_sha256,
                req.unit_assumption.as_deref(),
                ro,
                co,
                256,
                &dir,
            ) {
                Ok(p) => p,
                Err(e) => {
                    fault = Some(e);
                    break;
                }
            }
        };
        let pin = page["native_receipt_sha256"]
            .as_str()
            .ok_or_else(|| bad("page pin missing"))?
            .to_owned();
        let report = &page["report"];
        units = json!({"source_insunits":report["source_insunits"],"resolved_units":report["resolved_units"],"metres_per_source_unit":report["metres_per_source_unit"],"unit_assumption":req.unit_assumption});
        native_complete = report["complete"] == true;
        for record in report["source_records"].as_array().into_iter().flatten() {
            let id = record["ordinal"]
                .as_u64()
                .ok_or_else(|| bad("source record ordinal"))?;
            if records.insert(id, (record.clone(), pin.clone())).is_some() {
                return Err(bad("duplicate source record page"));
            }
        }
        for c in report["curves"].as_array().into_iter().flatten() {
            let id = c["source_record"]
                .as_u64()
                .ok_or_else(|| bad("curve source record"))?;
            let rows = curves.entry(id).or_default();
            if rows.iter().any(|(old, _)| old["segment"] == c["segment"]) {
                return Err(bad("duplicate source segment page"));
            }
            rows.push((c.clone(), pin.clone()));
        }
        pages.push(json!({"prepared_relative_path":page["prepared_relative_path"],"native_receipt_sha256":pin,"source_record_page":page["source_record_page"],"curve_page":page["curve_page"],"page_result_leaf":if prepared.is_none(){Some(format!("page-{:05}/source-page.json",pages.len()+1))}else{None},"elapsed_ms":started.elapsed().as_millis()}));
        let rn = page["source_record_page"]["next_offset"].as_u64();
        let cn = page["curve_page"]["next_offset"].as_u64();
        if rn.is_none() && cn.is_none() {
            complete = true;
            break;
        }
        if prepared.is_none() && start.elapsed() >= Duration::from_secs(req.time_budget_seconds) {
            break;
        }
        ro = rn.unwrap_or_else(|| {
            page["source_record_page"]["eligible"]
                .as_u64()
                .unwrap_or(ro)
        });
        co = cn.unwrap_or_else(|| page["curve_page"]["eligible"].as_u64().unwrap_or(co));
    }
    if let Some(p) = &prepared {
        if records.len() != p.index["source_record_count"].as_u64().unwrap_or(u64::MAX) as usize
            || curves.values().map(Vec::len).sum::<usize>()
                != p.index["curve_count"].as_u64().unwrap_or(u64::MAX) as usize
        {
            return Err(bad("prepared geometry coverage differs"));
        }
    }
    let label_evidence = if req.include_native_labels {
        if let Some(p) = &prepared {
            labels::from_prepared(&req, p)?
        } else {
            labels::acquire(&req, start)?
        }
    } else {
        json!({"state":"not_requested","all_label_pages_read":false})
    };
    let label_lookup = labels::BlockLookup::new(&label_evidence);
    let mut out = Vec::new();
    let mut counts = BTreeMap::<String, usize>::new();
    let mut families = BTreeMap::<String, usize>::new();
    let mut ambiguous = 0;
    let mut unknown = 0;
    let mut auxiliary = 0;
    let mut pending_segments = 0;
    let mut nongeometry = 0;
    let mut omitted = 0;
    let mut wide_candidates = 0;
    let mut layer_counts = BTreeMap::<String, usize>::new();
    let schedule_layers = openings::schedule_layers(&label_evidence);
    for (id, (r, record_pin)) in &records {
        *layer_counts
            .entry(r["layer"].as_str().unwrap_or("").into())
            .or_default() += 1;
        let rows = curves.get(id).map(Vec::as_slice).unwrap_or(&[]);
        let (mut classes, mut evidence) = label_basis(r, &records);
        let mut block_basis = false;
        if !auxiliary_layer(r["layer"].as_str().unwrap_or("")) {
            for (class, basis) in label_lookup.block_role_evidence(r, &records) {
                if !classes.contains(&class) {
                    classes.push(class);
                    block_basis = true;
                }
                evidence.push(basis);
            }
        }
        classes.sort();
        let geometric = !rows.is_empty() && r["disposition"] == "accepted";
        let all_segments_seen = r["accepted_segments"].as_u64() == Some(rows.len() as u64);
        let state = if r["disposition"] == "omitted" {
            omitted += 1;
            if (r["face_outline_evidence"].is_object() || r["solid_fill_evidence"].is_object())
                && !classes.is_empty()
            {
                "native_planar_face_outline_source_candidate"
            } else if r["wide_polyline_evidence"].is_object() && !classes.is_empty() {
                wide_candidates += 1;
                "wide_centerline_source_candidate"
            } else {
                "native_unadmitted_record"
            }
        } else if !all_segments_seen && r["accepted_segments"].as_u64().unwrap_or(0) > 0 {
            pending_segments += 1;
            "native_segments_pending_page"
        } else if !geometric {
            nongeometry += 1;
            "context_record_no_own_geometry"
        } else if classes.len() > 1 {
            ambiguous += 1;
            "ambiguous_semantic_candidates"
        } else if classes.is_empty() && auxiliary_layer(r["layer"].as_str().unwrap_or("")) {
            auxiliary += 1;
            "known_auxiliary_layer_context"
        } else if classes.is_empty() {
            unknown += 1;
            "unclassified_geometry"
        } else {
            *counts.entry(classes[0].into()).or_default() += 1;
            *families.entry(family(classes[0]).into()).or_default() += 1;
            if block_basis {
                "single_semantic_block_candidate"
            } else {
                "single_semantic_layer_candidate"
            }
        };
        let closed = geometric && all_segments_seen && closed_line_profile(rows);
        let source_ref = json!({"source_id":req.source_id,"source_sha256":req.source_sha256,"native_record_receipt_sha256":record_pin,"record":id,"handle":r["handle"],"physical_source_line":r["line"],"layer":r["layer"],"occurrence_path":r["occurrence_path"],"entity_kind":r["kind"]});
        let component_id = crate::agent_loop::hash(
            &serde_json::to_vec(&json!({"source_sha256":req.source_sha256,"record":id,"occurrence_path":r["occurrence_path"]})).map_err(|_| bad("source identity encoding"))?,
        );
        let retain = req.retain_all_actual_segments
            || !classes.is_empty()
            || column_reinforcement_layer(r["layer"].as_str().unwrap_or(""))
            || (closed
                && tokens(r["layer"].as_str().unwrap_or(""))
                    .iter()
                    .any(|t| t == "CL"))
            || sheet_scopes::grid_layer(r["layer"].as_str().unwrap_or(""))
            || schedule_layers.contains(r["layer"].as_str().unwrap_or(""));
        out.push(json!({"candidate_id":component_id,"source_record_reference":source_ref,"semantic_candidates":classes,"semantic_state":state,"label_evidence":evidence,"native_disposition":r["disposition"],"native_omission_reason":r["reason"],"wide_polyline_evidence":r["wide_polyline_evidence"],"face_outline_evidence":r["face_outline_evidence"],"solid_fill_evidence":r["solid_fill_evidence"],"actual_native_segments_retained_inline":retain,"actual_native_segment_receipt_sha256s":rows.iter().map(|(_,p)|p).collect::<std::collections::BTreeSet<_>>(),"actual_native_segments":rows.iter().filter(|_|retain).map(|(c,p)|json!({"segment":c["segment"],"native_curve_receipt_sha256":p,"curve":c["curve"],"domain":c["domain"]})).collect::<Vec<_>>(),"geometry_basis":if closed{"closed_planar_native_line_profile"}else if geometric{"native_curve_evidence_only"}else{"no_admitted_own_geometry"},"all_record_segments_seen":all_segments_seen,"owner_nominal_level_m":req.owner_nominal_level_m,"semantic_verified":false,"native_brep_generated":false}));
    }
    if digest_local_drawing_source(&req.drawing, MAX_LOCAL_DXF_PAGED_SOURCE_BYTES)?
        != req.source_sha256
    {
        return Err(Fault::new(
            ErrorCode::Stale,
            "DXF source changed during inventory",
        ));
    }
    let (native_building_evidence, native_report) = if let Some(p) = prepared
        .as_ref()
        .filter(|_| complete && label_evidence["all_label_pages_read"] == true)
    {
        match crate::dxf_building_evidence::collect(
            &req.drawing,
            &req.source_sha256,
            &req.native,
            &req.native_sha256,
            req.unit_assumption.as_deref(),
            p,
            &req.out,
            Duration::from_secs(req.time_budget_seconds),
        ) {
            Ok((pin, report)) => (pin, Some(report)),
            Err(f) => (
                json!({"state":"native_source_candidates_unavailable","fault":f,"measurement_verified":false}),
                None,
            ),
        }
    } else {
        (
            json!({"state":"requires_complete_prepared_source_pages"}),
            None,
        )
    };
    let sheet_grid_scopes = sheet_scopes::find_scopes_with_native(
        &mut out,
        &curves,
        &label_evidence,
        req.sheet_anchor_hints.as_ref(),
        native_report.as_deref(),
    );
    drop(native_report);
    let component_candidates = if req.build_topology {
        topology::group(&out, req.scope_region_xy_m, 0.)
    } else {
        json!({"state":"source_inventory_only","connected_line_candidates":[],"parallel_band_candidates":[]})
    };
    let result = json!({"schema":"tomoai.dxf-semantic-inventory/1","source_id":req.source_id,"source_sha256":req.source_sha256,"native_sha256":req.native_sha256,"units":units,"coordinates":"native source coordinates in resolved nominal metres","source_pages":pages,"source_record_count":records.len(),"native_curve_count":curves.values().map(Vec::len).sum::<usize>(),"all_native_pages_read":complete,"native_geometry_report_complete":native_complete,"source_layer_counts":layer_counts,"single_candidate_record_counts_by_class":counts,"single_candidate_record_counts_by_family":families,"ambiguous_geometry_records":ambiguous,"unclassified_geometry_records":unknown,"auxiliary_geometry_records":auxiliary,"pending_segment_records":pending_segments,"context_records":nongeometry,"native_unadmitted_records":omitted,"wide_centerline_candidate_records":wide_candidates,"semantic_records":out,"scope_region_xy_m":req.scope_region_xy_m,"prepared_pages":prepared.as_ref().map(|p|p.pin.clone()),"component_candidates":component_candidates,"native_label_evidence":label_evidence,"sheet_grid_scopes":sheet_grid_scopes,"native_building_evidence":native_building_evidence,"fault":fault,"classification_scope":"source-record candidates, not complete building components; walls/doors/windows need grouping, opening and level evidence","physical_registration_verified":false,"measurement_verified":false,"provider_calls":0,"geometry_written":false,"source_unchanged":true,"elapsed_ms":start.elapsed().as_millis()});
    let published = crate::reference_runner::write_source_json(
        &req.out.join("semantic-inventory.json"),
        &result,
        pin_requested || req.summary_only,
    )?;
    if req.summary_only {
        let mut summary = result;
        summary
            .as_object_mut()
            .expect("schema object")
            .remove("semantic_records");
        summary["native_label_evidence"]["labels"] = json!(null);
        summary["semantic_inventory_leaf"] = json!("semantic-inventory.json");
        summary["semantic_inventory_sha256"] =
            json!(published.as_deref().expect("summary inventory pin"));
        Ok((summary, published))
    } else {
        Ok((result, published))
    }
}

// An abbreviated closed source outline is not a column on its layer name alone.
// Resolve only a source-located column plan with actual nested column hoop/tie evidence.
fn scoped_abbreviated_column_candidates(
    inventory: &Value,
    rows: &[Value],
    bounds: [f64; 4],
    axis_tolerance_m: f64,
) -> (Vec<Value>, Vec<Value>) {
    let scopes = inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| {
            serde_json::from_value::<[f64; 4]>(s["grid_bounds_xy_m"].clone()).ok() == Some(bounds)
        })
        .collect::<Vec<_>>();
    let [scope] = scopes.as_slice() else {
        return (vec![], vec![]);
    };
    let Some(title) = scope["title_candidates"].get(0) else {
        return (vec![], vec![]);
    };
    let Some(text) = title["raw_text"].as_str() else {
        return (vec![], vec![]);
    };
    if !((text.contains("\u{67f1}") && text.contains("\u{5e73}\u{9762}\u{56fe}"))
        || (text.to_lowercase().contains("column") && text.to_lowercase().contains("plan")))
    {
        return (vec![], vec![]);
    }
    let evidence_bounds = |r: &Value| -> Option<([f64; 4], Vec<Value>)> {
        if r["native_disposition"] != "accepted" || r["all_record_segments_seen"] != true {
            return None;
        }
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let mut refs = Vec::new();
        for segment in r["actual_native_segments"].as_array()? {
            let c = &segment["curve"];
            if c["kind"] != "line" {
                continue;
            }
            let a = xyz(&c["start"])?;
            let z = xyz(&c["end"])?;
            for p in [a, z] {
                b[0] = b[0].min(p[0]);
                b[1] = b[1].min(p[1]);
                b[2] = b[2].max(p[0]);
                b[3] = b[3].max(p[1]);
            }
            let mut rr = r["source_record_reference"].clone();
            rr["segment"] = segment["segment"].clone();
            rr["native_curve_receipt_sha256"] = segment["native_curve_receipt_sha256"].clone();
            refs.push(rr);
        }
        if refs.is_empty()
            || b[0] < bounds[0]
            || b[1] < bounds[1]
            || b[2] > bounds[2]
            || b[3] > bounds[3]
        {
            return None;
        }
        Some((b, refs))
    };
    let hoops = rows
        .iter()
        .filter(|r| {
            column_reinforcement_layer(r["source_record_reference"]["layer"].as_str().unwrap_or(""))
        })
        .filter_map(evidence_bounds)
        .collect::<Vec<_>>();
    let mut out = Vec::new();
    let mut unresolved = Vec::new();
    for r in rows {
        let layer = r["source_record_reference"]["layer"].as_str().unwrap_or("");
        if !tokens(layer).iter().any(|t| t == "CL")
            || r["semantic_candidates"]
                .as_array()
                .is_none_or(|c| !c.is_empty())
            || r["geometry_basis"] != "closed_planar_native_line_profile"
        {
            continue;
        }
        let Some((b, _)) = evidence_bounds(r) else {
            continue;
        };
        let mut c = r.clone();
        c["semantic_candidates"] = json!(["column"]);
        let grouped = topology::group(&[c], Some(bounds), axis_tolerance_m);
        let Some(v) = grouped["connected_line_candidates"].get(0) else {
            continue;
        };
        if v["nominal_exact_cardinal_rectangle_xy_m"].is_null() {
            continue;
        }
        let nested = hoops
            .iter()
            .filter(|(h, _)| h[0] > b[0] && h[1] > b[1] && h[2] < b[2] && h[3] < b[3])
            .flat_map(|(_, r)| r.clone())
            .collect::<Vec<_>>();
        if nested.is_empty() {
            unresolved.push(json!({"source_record_reference":r["source_record_reference"],"reason":"abbreviated_closed_outline_without_actual_nested_column_reinforcement"}));
            continue;
        }
        let mut v = v.clone();
        v["source_role_context"] = json!({"basis":"actual_primary_column_plan_title_and_nested_column_hoop_or_tie_line_evidence","actual_title_reference":title,"reinforcement_source_segment_references":nested,"candidate_only":true,"physical_component_boundary_verified":false});
        out.push(v);
    }
    (out, unresolved)
}
/// Group actual retained source curves inside a selected verified inventory scope.
pub(crate) fn scoped_component_candidates(
    inventory: &Value,
    bounds: [f64; 4],
    axis_tolerance_m: f64,
) -> Result<Value> {
    if !bounds.iter().all(|x| x.is_finite()) || bounds[0] >= bounds[2] || bounds[1] >= bounds[3] {
        return Err(bad("invalid actual scope bounds"));
    }
    let rows = inventory["semantic_records"]
        .as_array()
        .ok_or_else(|| bad("retained source records missing"))?;
    let mut grouped = topology::group(rows, Some(bounds), axis_tolerance_m);
    let (columns, unresolved) =
        scoped_abbreviated_column_candidates(inventory, rows, bounds, axis_tolerance_m);
    grouped["connected_line_candidates"]
        .as_array_mut()
        .expect("topology candidate array")
        .extend(columns);
    grouped["unresolved_abbreviated_column_outline_candidates"] = json!(unresolved);
    Ok(grouped)
}

pub(crate) fn observed_width_beam_bands(
    inventory: &Value,
    scope: [f64; 4],
    tolerance: f64,
    widths: &BTreeMap<i64, Value>,
) -> Vec<Value> {
    inventory["semantic_records"]
        .as_array()
        .map(|r| topology::observed_width_beam_bands(r, scope, tolerance, widths))
        .unwrap_or_default()
}

pub(crate) fn source_opening_candidates(
    inventory: &Value,
    scope: [f64; 4],
    tolerance: f64,
) -> Value {
    openings::opening_candidates(inventory, scope, tolerance.max(1e-8))
}

pub(crate) fn source_opening_adjacent_wall_faces(
    inventory: &Value,
    scope: [f64; 4],
    openings: &Value,
    tolerance: f64,
) -> Vec<Value> {
    openings::adjacent_wall_face_candidates(inventory, scope, openings, tolerance.max(1e-8))
}
