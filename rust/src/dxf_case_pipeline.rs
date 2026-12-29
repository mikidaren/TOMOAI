/// One local source-preparation pipeline from an owner case directory.
/// Existing native and semantic modules own parsing, scope geometry and registration.
use crate::{
    dxf_prepared_pages::{prepare_local_dxf_source_pages, PreparedDxfPagePin},
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    case_root: PathBuf,
    out: PathBuf,
    native: PathBuf,
    native_sha256: String,
    #[serde(default)]
    prepared_sources: BTreeMap<String, PreparedDxfPagePin>,
    #[serde(default = "default_seconds")]
    source_time_budget_seconds: u64,
    axis_match_tolerance_mm: f64,
}
fn default_seconds() -> u64 {
    120
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn raw(v: &Value) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| bad("case pipeline request encoding"))
}
fn save(p: &Path, v: &Value) -> Result<()> {
    fs::write(p, raw(v)?).map_err(|_| bad("case pipeline receipt publication"))
}
fn fault_value(f: Fault) -> Value {
    json!({"code":f.code,"message":f.message})
}
fn choose_reference_scope<'a>(scopes: &'a [Value], owner: &Value) -> (Option<&'a Value>, Value) {
    let eligible = scopes
        .iter()
        .filter(|s| s["nominal_mapping"]["linear_matrix"].is_array())
        .collect::<Vec<_>>();
    let exact = eligible
        .iter()
        .filter(|s| s["nominal_mapping"]["matches_explicit_origin"] == true)
        .copied()
        .collect::<Vec<_>>();
    let hint = &owner["reference_plan_hint"];
    let explicit_origin = owner["sheet_anchor_hints"]["source_origin_xy_m"].is_array();
    let candidates = if explicit_origin { &exact } else { &eligible };
    let matches = candidates
        .iter()
        .filter(|s| {
            hint["level_key"].as_str().is_some_and(|key| {
                s["title_candidates"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|t| {
                        crate::dxf_case_input::actual_plan_title_matches(
                            t["raw_text"].as_str().unwrap_or(""),
                            key,
                        )
                    })
            })
        })
        .copied()
        .collect::<Vec<_>>();
    let shared_title =
        crate::dxf_reference_title_association::resolve_shared_title(&matches, |t| {
            hint["level_key"].as_str().is_some_and(|key| {
                crate::dxf_case_input::actual_plan_title_matches(
                    t["raw_text"].as_str().unwrap_or(""),
                    key,
                )
            })
        });
    let (selected, basis) = if explicit_origin && exact.len() == 1 {
        (Some(exact[0]), "explicit_owner_origin")
    } else if matches.len() == 1 {
        (
            Some(matches[0]),
            "unique_owner_reference_plan_and_actual_title",
        )
    } else if let Some(scope) = shared_title {
        (
            Some(scope),
            "unique_owner_compatible_shared_title_association",
        )
    } else if hint.is_null() && candidates.len() == 1 {
        (Some(candidates[0]), "single_nominal_candidate")
    } else {
        (None, "ambiguous_or_missing_owner_reference_scope")
    };
    let evidence = selected.map(|s| s["title_candidates"].clone());
    (
        selected,
        json!({"basis":basis,"eligible_nominal_candidate_count":eligible.len(),"owner_origin_candidate_count":exact.len(),
        "owner_reference_plan_hint":hint,"title_matching_candidate_count":matches.len(),"selected_scope_id":selected.map(|s|&s["sheet_grid_candidate_id"]),
        "actual_selected_title_evidence":evidence,"eligible_scope_ids":eligible.iter().map(|s|&s["sheet_grid_candidate_id"]).collect::<Vec<_>>(),
        "identity_verified":false,"measurement_verified":false}),
    )
}
pub fn run_case_sources(value: Value) -> Result<Value> {
    let req: Request =
        serde_json::from_value(value).map_err(|_| bad("case source pipeline request fields"))?;
    if !req.out.is_absolute()
        || req.out.exists()
        || !req.native.is_absolute()
        || digest_file(&req.native, 256 * 1024 * 1024)? != req.native_sha256
        || req.source_time_budget_seconds == 0
        || !req.axis_match_tolerance_mm.is_finite()
        || req.axis_match_tolerance_mm <= 0.
    {
        return Err(bad("fresh case output, pinned source native carrier and explicit resource/tolerance required"));
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh case pipeline output"))?;
    let input_dir = req.out.join("case-input");
    let input = crate::dxf_case_input::run_case_request(
        json!({"case_root":req.case_root,"out":input_dir}),
    )?;
    let input_pin = digest_file(&input_dir.join("case-inputs.json"), u64::MAX)?;
    let mut result = json!({"schema":"tomoai.dxf-case-source-pipeline/1",
        "state":"case_input_unresolved","case_input_sha256":input_pin,"native_sha256":req.native_sha256,
        "source_stage_only":true,"native_geometry_written":false,"ifc_export_performed":false,
        "provider_calls":0,"independent_evaluation_performed":false,
        "registration_state":"not_started","source_results":[]});
    if input["state"] != "case_inputs_prepared" {
        save(&req.out.join("result.json"), &result)?;
        return Ok(result);
    }
    let hints = &input["owner_hints"]["sheet_anchor_hints"];
    let complete_hints = hints["x_axis_labels"].is_array() && hints["y_axis_labels"].is_array();
    let mut pins = Vec::<Value>::new();
    let mut statuses = Vec::<Value>::new();
    let mut reference_scopes = Vec::<Value>::new();
    for source in input["sources"]
        .as_array()
        .ok_or_else(|| bad("case source list"))?
    {
        let id = source["id"].as_str().ok_or_else(|| bad("case source id"))?;
        let drawing = PathBuf::from(
            source["path"]
                .as_str()
                .ok_or_else(|| bad("case drawing path"))?,
        );
        let sha = source["sha256"]
            .as_str()
            .ok_or_else(|| bad("case drawing sha"))?;
        let units = source["unit_assumption"].as_str();
        let cache_reused = req.prepared_sources.contains_key(sha);
        let prepared = if let Some(pin) = req.prepared_sources.get(sha) {
            serde_json::to_value(pin).map_err(|_| bad("cache pin encoding"))?
        } else {
            match prepare_local_dxf_source_pages(
                &drawing,
                sha,
                &req.native,
                &req.native_sha256,
                units,
                &req.out.join(format!("{id}-pages")),
            ) {
                Ok(v) => v["prepared"].clone(),
                Err(f) => {
                    statuses.push(json!({"source_id":id,"state":"native_cache_unavailable","fault":fault_value(f)}));
                    continue;
                }
            }
        };
        let inv_out = req.out.join(format!("{id}-inventory"));
        let mut inv_req = json!({"schema":"tomoai.dxf-semantic-inventory-request/1","source_id":id,
            "drawing":drawing,"source_sha256":sha,"native":req.native,"native_sha256":req.native_sha256,
            "out":inv_out,"unit_assumption":units,"prepared_pages":prepared,
            "time_budget_seconds":req.source_time_budget_seconds,"build_topology":false,
            "retain_all_actual_segments":false,"summary_only":false,"include_native_labels":true});
        if id == "architectural" && complete_hints {
            inv_req["sheet_anchor_hints"] = hints.clone();
        }
        let inv = match crate::dxf_semantic_inventory::run_inventory_request(&raw(&inv_req)?) {
            Ok(v) => v,
            Err(f) => {
                statuses.push(json!({"source_id":id,"state":"semantic_inventory_unavailable","cache_reused":cache_reused,"fault":fault_value(f)}));
                continue;
            }
        };
        let inventory = inv_out.join("semantic-inventory.json");
        let inv_pin = digest_file(&inventory, u64::MAX)?;
        let complete = inv["all_native_pages_read"] == true
            && inv["native_label_evidence"]["all_label_pages_read"] == true;
        if complete {
            pins.push(
                json!({"source_id":id,"drawing":drawing,"source_sha256":sha,"inventory":inventory,
                "inventory_sha256":inv_pin,"unit_assumption":units}),
            );
            if id == "architectural" {
                reference_scopes = inv["sheet_grid_scopes"]["sheet_grid_candidates"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
            }
        }
        let roi_out = req.out.join(format!("{id}-spatial-roi"));
        let fallback = match crate::dxf_spatial_roi_candidates::publish_fallback(
            &inv, &inv_pin, &roi_out,
        ) {
            Ok(mut v) => {
                if v["receipt_leaf"].is_string() {
                    v["receipt_root"] = json!(roi_out);
                }
                v
            }
            Err(f) => {
                json!({"state":"unavailable","fault":fault_value(f),"physical_registration_verified":false})
            }
        };
        statuses.push(json!({"source_id":id,"state":if complete{"full_source_inventory_ready"}else{"partial_source_inventory"},
            "source_sha256":sha,"inventory_sha256":inv_pin,"prepared_pages":prepared,"cache_reused":cache_reused,
            "source_record_count":inv["source_record_count"],"native_curve_count":inv["native_curve_count"],
            "native_unadmitted_record_count":inv["native_unadmitted_records"],"spatial_roi_fallback":fallback,"sheet_grid_scopes":inv["sheet_grid_scopes"]["sheet_grid_candidates"].as_array().map(Vec::len)}));
    }
    result["source_results"] = json!(statuses);
    result["inventory_pins"] = json!(pins);
    result["state"] = json!(if pins.len() == 2 {
        "full_case_sources_ready"
    } else {
        "partial_case_sources"
    });
    if pins.len() == 2 {
        let (selected, evidence) = choose_reference_scope(&reference_scopes, &input["owner_hints"]);
        result["reference_selection"] = evidence;
        if let Some(scope) = selected {
            let reg_out = req.out.join("registration");
            let reg_req = json!({"schema":"tomoai.dxf-sheet-registration-request/1","native":req.native,
                "native_sha256":req.native_sha256,"out":reg_out,"reference_source_id":"architectural",
                "reference_scope_id":scope["sheet_grid_candidate_id"],"sources":pins,
                "axis_match_tolerance_mm":req.axis_match_tolerance_mm});
            match crate::dxf_sheet_registration::run_registration_request(&raw(&reg_req)?) {
                Ok(reg) => {
                    let path = reg_out.join("sheet-registration.json");
                    result["registration_state"] = json!("nominal_candidates_ready");
                    result["registration_sha256"] = json!(digest_file(&path, u64::MAX)?);
                    result["registration_leaf"] = json!("registration/sheet-registration.json");
                    result["unique_nominal_mapping_count"] =
                        reg["unique_nominal_mapping_count"].clone();
                }
                Err(f) => {
                    result["registration_state"] = json!("unresolved");
                    result["registration_fault"] = fault_value(f);
                }
            }
        } else {
            result["registration_state"] = json!("unresolved_reference_scope");
        }
    }
    save(&req.out.join("result.json"), &result)?;
    Ok(result)
}
