//! Host-owned multi-file DXF evidence. Native parser remains the only source
//! geometry authority; registration proposals are nominal, never automatic survey.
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
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    id: String,
    path: PathBuf,
    sha256: String,
    #[serde(default)]
    unit_assumption: Option<String>,
    #[serde(default)]
    layer_selection: Vec<String>,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    owner_nominal_level_m: Option<f64>,
    #[serde(default)]
    record_offset: u64,
    #[serde(default)]
    curve_offset: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
    sources: Vec<Source>,
    #[serde(default = "default_page")]
    page_limit: usize,
}
fn default_page() -> usize {
    256
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn persist(path: &Path, v: &Value) -> Result<()> {
    let bytes = serde_json::to_vec(v).map_err(|_| bad("collection encoding"))?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(|_| bad("collection receipt publication"))
}
fn point(v: &Value) -> Option<[f64; 3]> {
    let p = [v["x"].as_f64()?, v["y"].as_f64()?, v["z"].as_f64()?];
    p.iter().all(|x| x.is_finite()).then_some(p)
}
fn lines(page: &Value, s: &Source) -> (Vec<Value>, usize) {
    let report = &page["report"];
    let by_id = report["source_records"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| Some((r["ordinal"].as_u64()?, r)))
        .collect::<BTreeMap<_, _>>();
    let mut omitted = 0;
    let mut out = Vec::new();
    for c in report["curves"].as_array().into_iter().flatten() {
        let r = c["source_record"]
            .as_u64()
            .and_then(|i| by_id.get(&i).copied());
        let Some(r) = r else {
            omitted += 1;
            continue;
        };
        if !s.layer_selection.is_empty()
            && !r["layer"]
                .as_str()
                .is_some_and(|l| s.layer_selection.iter().any(|x| x == l))
        {
            continue;
        }
        // Only the native original LINE entity, not generated polyline/arc pieces.
        if r["kind"] != "LINE" || c["curve"]["kind"] != "line" {
            continue;
        }
        let (Some(a), Some(b)) = (point(&c["curve"]["start"]), point(&c["curve"]["end"])) else {
            omitted += 1;
            continue;
        };
        if a[2] != b[2] || (a[0] == b[0] && a[1] == b[1]) {
            omitted += 1;
            continue;
        }
        out.push(json!({"start_xy_m":[a[0],a[1]],"end_xy_m":[b[0],b[1]],"native_z_m":a[2],"source_record_reference":{"source_id":s.id,"source_sha256":page["source_sha256"],"native_receipt_sha256":page["native_receipt_sha256"],"record":c["source_record"],"segment":c["segment"],"handle":r["handle"],"layer":r["layer"],"occurrence_path":r["occurrence_path"],"entity_kind":r["kind"]}}));
    }
    (out, omitted)
}
/// Read-only local source collection CLI. Every file has independent native
/// units, pin and page; unresolved unit input does not cancel other files.
pub fn run_collection_request(raw: &[u8]) -> Result<Value> {
    let input: Value = crate::request::strict_json_bounded(raw, 1024 * 1024)
        .map_err(|_| bad("invalid collection request"))?;
    let req: Request =
        serde_json::from_value(input).map_err(|_| bad("invalid collection fields"))?;
    if req.schema != "tomoai.dxf-reference-collection-request/1"
        || req.sources.len() < 2
        || !(1..=256).contains(&req.page_limit)
        || !req.out.is_absolute()
    {
        return Err(bad(
            "select at least two DXF files, native pins and fresh local output",
        ));
    }
    let mut ids = BTreeSet::new();
    for s in &req.sources {
        if s.id.is_empty()
            || !ids.insert(s.id.clone())
            || !s.path.is_absolute()
            || s.owner_nominal_level_m.is_some_and(|z| !z.is_finite())
        {
            return Err(bad(
                "source IDs must be unique; local absolute source and finite nominal level",
            ));
        }
        // Never replace a changed source with alternate data.
        if digest_local_drawing_source(&s.path, MAX_LOCAL_DXF_PAGED_SOURCE_BYTES)? != s.sha256 {
            return Err(Fault::new(ErrorCode::Stale, "selected DXF source changed"));
        }
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh collection output required"))?;
    let mut sources = Vec::new();
    let mut all_lines = Vec::new();
    for (i, s) in req.sources.iter().enumerate() {
        let dir = req.out.join(format!("source-{:03}", i + 1));
        match inspect_local_dxf_source_page(&s.path,&s.sha256,&req.native,&req.native_sha256,s.unit_assumption.as_deref(),s.record_offset,s.curve_offset,req.page_limit,&dir){
            Ok(page)=>{
                let (l,missing)=lines(&page,s);
                let levels=l.iter().filter_map(|x|x["native_z_m"].as_f64()).fold(Vec::<f64>::new(),|mut v,z|{if !v.contains(&z){v.push(z)}v});
                let report=&page["report"];
                sources.push(json!({"id":s.id,"source_sha256":s.sha256,"state":"native_source_page_read","role_owner_label":s.role,"source_insunits":report["source_insunits"],"resolved_units":report["resolved_units"],"metres_per_source_unit":report["metres_per_source_unit"],"unit_assumption":s.unit_assumption,"coordinates_in_metres":true,"native_receipt_sha256":page["native_receipt_sha256"],"page_result_leaf":format!("source-{:03}/source-page.json",i+1),"source_record_page":page["source_record_page"],"curve_page":page["curve_page"],"native_report_complete":report["complete"],"whole_report_returned":page["whole_report_returned"],"layer_selection":s.layer_selection,"actual_selected_straight_rows":l,"unprojected_or_unbound_rows":missing,"native_line_z_candidates_m":levels,"owner_nominal_level_m":s.owner_nominal_level_m,"elevation_semantic_role_verified":false,"registration_state":"unconfirmed","measurement_verified":false}));
                all_lines.push((i,l));
            }
            Err(e)=>sources.push(json!({"id":s.id,"source_sha256":s.sha256,"state":"native_source_unavailable_or_units_unresolved","fault":e,"unit_assumption":s.unit_assumption,"registration_state":"unconfirmed","measurement_verified":false,"geometry_written":false}))
        }
    }
    let mut comparisons = Vec::new();
    for (n, (i, a)) in all_lines.iter().enumerate() {
        for (j, b) in all_lines.iter().skip(n + 1) {
            if req.sources[*i].sha256 == req.sources[*j].sha256 {
                continue;
            }
            let mut c = crate::axis_grid_fingerprint::compare_normalized_dxf_axes(a, b);
            c["first_source_id"] = json!(req.sources[*i].id);
            c["second_source_id"] = json!(req.sources[*j].id);
            c["source_sha256"] = json!([req.sources[*i].sha256, req.sources[*j].sha256]);
            c["source_pages_complete"] = json!([
                sources[*i]["whole_report_returned"] == true
                    && sources[*i]["native_report_complete"] == true,
                sources[*j]["whole_report_returned"] == true
                    && sources[*j]["native_report_complete"] == true
            ]);
            c["nominal_automatic_mapping"] = nominal_pair(&c).unwrap_or(Value::Null);
            comparisons.push(c);
        }
    }
    // Reuse the first successfully decoded source as the reference only for
    // uniquely selected, direct nominal mappings. Other source pairs remain
    // independent evidence; no invented alignment for disconnected drawings.
    let anchor = all_lines.first().map(|(i, _)| req.sources[*i].id.clone());
    let maps = comparisons
        .iter()
        .filter(|c| anchor.as_ref().is_some_and(|a| c["first_source_id"] == *a))
        .filter_map(|c| {
            c["nominal_automatic_mapping"]
                .is_object()
                .then(|| c["nominal_automatic_mapping"].clone())
        })
        .collect::<Vec<_>>();
    for src in &mut sources {
        if anchor.as_ref().is_some_and(|a| src["id"] == *a) {
            src["registration_state"] = json!("nominal_reference_source");
        }
        if let Some(m) = maps.iter().find(|m| m["second_source_id"] == src["id"]) {
            src["registration_state"] = json!("nominal_automatic_candidate");
            src["nominal_transform_to_reference_m"] = m["second_to_first"].clone();
        }
    }
    for s in &req.sources {
        if digest_local_drawing_source(&s.path, MAX_LOCAL_DXF_PAGED_SOURCE_BYTES)? != s.sha256 {
            return Err(Fault::new(
                ErrorCode::Stale,
                "selected DXF source changed during collection",
            ));
        }
    }
    let result = json!({"schema":"tomoai.dxf-reference-collection/1","sources":sources,"cross_source_axis_candidates":comparisons,"registration_state":"nominal_candidate_not_physical_confirmation","nominal_reference_source_id":anchor,"automatic_nominal_mapping_count":maps.len(),"level_association":"native line Z is not a drawing level unless explicitly confirmed","source_unchanged":true,"geometry_written":false,"provider_calls":0,"measurement_verified":false,"automatic_registration":!maps.is_empty(),"physical_registration_verified":false});
    persist(&req.out.join("collection.json"), &result)?;
    Ok(result)
}
fn nominal_pair(c: &Value) -> Option<Value> {
    if c["source_pages_complete"] != json!([true, true]) {
        return None;
    }
    let candidates = c["two_family_candidates"].as_array()?;
    // Multiple distinct alignments (including reflections) remain unresolved.
    if candidates.len() != 1 {
        return None;
    }
    let p = &candidates[0];
    if p["reflection_candidate"] != false || p["nominal_unit_scale_consistent"] != true {
        return None;
    }
    let matrix: [[f64; 2]; 2] =
        serde_json::from_value(p["linear_orthogonal_matrix"].clone()).ok()?;
    let translation: [f64; 2] = serde_json::from_value(p["translation_m"].clone()).ok()?;
    let scale = p["nominal_coordinate_similarity_scale"].as_f64()?;
    let point = |key: &str| serde_json::from_value::<[f64; 2]>(p[key]["source_xy"].clone()).ok();
    let project = |a: [f64; 2]| {
        [
            scale * (matrix[0][0] * a[0] + matrix[0][1] * a[1]) + translation[0],
            scale * (matrix[1][0] * a[0] + matrix[1][1] * a[1]) + translation[1],
        ]
    };
    let mut residual = 0f64;
    for (a, b) in [
        (
            "first_grid_intersection_candidate",
            "second_grid_intersection_candidate",
        ),
        (
            "first_grid_second_landmark_candidate",
            "second_grid_second_landmark_candidate",
        ),
    ] {
        if p[a]["observed_segments_both_reach_intersection"] != true
            || p[b]["observed_segments_both_reach_intersection"] != true
        {
            return None;
        }
        let a = project(point(a)?);
        let b = point(b)?;
        residual = residual.max((a[0] - b[0]).hypot(a[1] - b[1]));
    }
    if !residual.is_finite() {
        return None;
    }
    let inverse = [
        [matrix[0][0] / scale, matrix[1][0] / scale],
        [matrix[0][1] / scale, matrix[1][1] / scale],
    ];
    let inv_t = [
        -(inverse[0][0] * translation[0] + inverse[0][1] * translation[1]),
        -(inverse[1][0] * translation[0] + inverse[1][1] * translation[1]),
    ];
    Some(
        json!({"state":"unique_nominal_axis_mapping_automatically_selected","first_source_id":c["first_source_id"],"second_source_id":c["second_source_id"],"source_sha256":c["source_sha256"],"first_to_second":{"rotation_degrees":p["rotation_degrees_if_not_reflected"],"linear_orthogonal_matrix":matrix,"nominal_similarity_scale":scale,"translation_m":translation},"second_to_first":{"linear_matrix":inverse,"translation_m":inv_t},"actual_two_landmark_transform_residual_m":residual,"actual_axis_evidence":p,"owner_confirmation_required_for_physical_registration":true,"measurement_verified":false,"source_level_association_verified":false}),
    )
}
