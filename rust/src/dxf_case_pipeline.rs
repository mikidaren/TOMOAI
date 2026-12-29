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
    let compatible = if explicit_origin && exact.len() == 1 {
        &exact
    } else if hint.is_null() {
        candidates
    } else {
        &matches
    };
    let evidence = selected.map(|s| s["title_candidates"].clone());
    (
        selected,
        json!({"basis":basis,"eligible_nominal_candidate_count":eligible.len(),"owner_origin_candidate_count":exact.len(),
        "owner_reference_plan_hint":hint,"title_matching_candidate_count":matches.len(),"selected_scope_id":selected.map(|s|&s["sheet_grid_candidate_id"]),
        "actual_selected_title_evidence":evidence,"eligible_scope_ids":eligible.iter().map(|s|&s["sheet_grid_candidate_id"]).collect::<Vec<_>>(),
        "owner_compatible_scope_ids":compatible.iter().map(|s|&s["sheet_grid_candidate_id"]).collect::<Vec<_>>(),
        "owner_compatible_scope_candidates":compatible.iter().map(|s|json!({"reference_scope_id":s["sheet_grid_candidate_id"],"title_candidates":s["title_candidates"],"grid_bounds_xy_m":s["grid_bounds_xy_m"]})).collect::<Vec<_>>(),
        "owner_selection_required":selected.is_none()&&compatible.len()>1,
        "identity_verified":false,"measurement_verified":false}),
    )
}
/// A host-selected reference scope is a selector over actual retained nominal
/// candidates, never a supplied coordinate transformation.
fn choose_resumed_reference_scope<'a>(
    scopes: &'a [Value],
    owner: &Value,
    choice: Option<&str>,
) -> Result<(Option<&'a Value>, Value)> {
    let (auto, mut evidence) = choose_reference_scope(scopes, owner);
    let Some(id) = choice else {
        return Ok((auto, evidence));
    };
    let compatible = evidence["owner_compatible_scope_ids"]
        .as_array()
        .ok_or_else(|| bad("actual owner-compatible reference scopes"))?;
    if !compatible.iter().any(|v| v == id)
        || auto.is_some_and(|row| row["sheet_grid_candidate_id"] != id)
    {
        return Err(bad(
            "selected reference scope is not an owner-compatible actual nominal candidate",
        ));
    }
    let mut selected = scopes.iter().filter(|row| {
        row["sheet_grid_candidate_id"] == id && row["nominal_mapping"]["linear_matrix"].is_array()
    });
    let row = selected
        .next()
        .ok_or_else(|| bad("actual nominal reference scope unavailable"))?;
    if selected.next().is_some() {
        return Err(bad("selected reference scope identity is ambiguous"));
    }
    evidence["basis"] = json!("explicit_owner_reference_scope");
    evidence["selected_scope_id"] = json!(id);
    evidence["actual_selected_title_evidence"] = row["title_candidates"].clone();
    evidence["owner_selection_required"] = json!(false);
    Ok((Some(row), evidence))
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegistrationResumeRequest {
    case_result: PathBuf,
    case_result_sha256: String,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
    axis_match_tolerance_mm: f64,
    #[serde(default)]
    reference_scope_id: Option<String>,
}
fn read_json(p: &Path) -> Result<Value> {
    serde_json::from_reader(std::io::BufReader::new(
        fs::File::open(p).map_err(|_| bad("retained case receipt read"))?,
    ))
    .map_err(|_| bad("retained case receipt JSON"))
}
fn retained_registration_context(
    case_result: &Path,
    case_result_sha256: &str,
    native: &Path,
    native_sha256: &str,
) -> Result<(Value, Value, Vec<Value>)> {
    if !case_result.is_absolute()
        || !native.is_absolute()
        || digest_file(case_result, u64::MAX)? != case_result_sha256
        || digest_file(native, 256 * 1024 * 1024)? != native_sha256
    {
        return Err(bad("retained source result/carrier pin differs"));
    }
    let old = read_json(case_result)?;
    if old["schema"] != "tomoai.dxf-case-source-pipeline/1"
        || old["state"] != "full_case_sources_ready"
        || old["native_sha256"] != native_sha256
    {
        return Err(bad("complete same carrier source pipeline required"));
    }
    let parent = case_result
        .parent()
        .ok_or_else(|| bad("case result owner path"))?;
    let inp = parent.join("case-input/case-inputs.json");
    if digest_file(&inp, u64::MAX)? != old["case_input_sha256"] {
        return Err(bad("retained case input receipt differs"));
    }
    let input = read_json(&inp)?;
    let instruction = parent.join("case-input/instruction.md");
    if digest_file(&instruction, u64::MAX)? != input["instruction_sha256"] {
        return Err(bad("owner instruction pin differs"));
    }
    let text = fs::read_to_string(&instruction).map_err(|_| bad("owner instruction read"))?;
    let mut hints = input["owner_hints"].clone();
    hints["reference_plan_hint"] = json!(crate::dxf_case_input::reference_plan_anchor_hint(&text));
    let pins = old["inventory_pins"]
        .as_array()
        .ok_or_else(|| bad("retained inventory pins missing"))?;
    let reference_pin: crate::dxf_sheet_registration::InventoryPin = serde_json::from_value(
        pins.iter()
            .find(|p| p["source_id"] == "architectural")
            .ok_or_else(|| bad("architectural inventory missing"))?
            .clone(),
    )
    .map_err(|_| bad("retained architectural inventory pin fields"))?;
    let inv = crate::dxf_sheet_registration::load_inventory(&reference_pin, native, native_sha256)?;
    let scopes = inv["sheet_grid_scopes"]["sheet_grid_candidates"]
        .as_array()
        .ok_or_else(|| bad("actual sheet scope inventory"))?;
    Ok((old, hints, scopes.clone()))
}
/// A host may replace derived recognition, never the actual source evidence.
pub(crate) fn verify_retained_source_successor(
    previous: &Path,
    successor: &Path,
    successor_sha: &str,
    native: &Path,
    native_sha: &str,
) -> Result<Value> {
    let (old, _, _) = retained_registration_context(
        previous,
        &digest_file(previous, u64::MAX)?,
        native,
        native_sha,
    )?;
    let (next, _, _) = retained_registration_context(successor, successor_sha, native, native_sha)?;
    if successor == previous {
        return Err(bad("source successor must be a new derived result"));
    }
    let inputs = |p: &Path| read_json(&p.parent().unwrap().join("case-input/case-inputs.json"));
    let a = inputs(previous)?;
    let b = inputs(successor)?;
    if a["instruction_sha256"] != b["instruction_sha256"] {
        return Err(bad("source successor owner instruction differs"));
    }
    for role in ["architectural", "structural"] {
        let find = |v: &Value, key: &str| -> Result<Value> {
            v[key]
                .as_array()
                .and_then(|rows| rows.iter().find(|row| row["source_id"] == role))
                .cloned()
                .ok_or_else(|| bad("source successor role missing"))
        };
        let a = find(&old, "inventory_pins")?;
        let b = find(&next, "inventory_pins")?;
        let sa = find(&old, "source_results")?;
        let sb = find(&next, "source_results")?;
        if a["source_sha256"] != b["source_sha256"]
            || a["unit_assumption"] != b["unit_assumption"]
            || sa["prepared_pages"] != sb["prepared_pages"]
            || sb["cache_reused"] != true
        {
            return Err(bad(
                "source successor must reuse the same native source pages and units",
            ));
        }
        for row in [a, b] {
            let ip: crate::dxf_sheet_registration::InventoryPin = serde_json::from_value(row)
                .map_err(|_| bad("source successor inventory fields"))?;
            let inv = crate::dxf_sheet_registration::load_inventory(&ip, native, native_sha)?;
            if inv["prepared_pages"] != sa["prepared_pages"] {
                return Err(bad("source successor native page pin differs"));
            }
        }
    }
    Ok(next)
}
pub(crate) fn inspect_case_registration_selection(
    case_result: &Path,
    case_result_sha256: &str,
    native: &Path,
    native_sha256: &str,
) -> Result<Value> {
    let (_, hints, scopes) =
        retained_registration_context(case_result, case_result_sha256, native, native_sha256)?;
    Ok(choose_reference_scope(&scopes, &hints).1)
}

/// Reuse complete actual semantic inventories and the immutable owner text.
/// No fresh native carrier parsing, semantic inference, or model edits.
pub fn resume_case_registration(bytes: &[u8]) -> Result<Value> {
    let req: RegistrationResumeRequest = serde_json::from_value(
        crate::request::strict_json(bytes).map_err(|_| bad("case registration request JSON"))?,
    )
    .map_err(|_| bad("case registration request fields"))?;
    if !req.out.is_absolute()
        || req.out.exists()
        || !req.axis_match_tolerance_mm.is_finite()
        || req.axis_match_tolerance_mm <= 0.
    {
        return Err(bad(
            "pinned retained case result, native carrier and fresh output required",
        ));
    }
    let (old, hints, scopes) = retained_registration_context(
        &req.case_result,
        &req.case_result_sha256,
        &req.native,
        &req.native_sha256,
    )?;
    let pins = old["inventory_pins"]
        .as_array()
        .ok_or_else(|| bad("retained inventory pins missing"))?;
    let (selected, evidence) =
        choose_resumed_reference_scope(&scopes, &hints, req.reference_scope_id.as_deref())?;

    fs::create_dir(&req.out).map_err(|_| bad("fresh case registration output"))?;
    let mut result = json!({"schema":"tomoai.dxf-case-registration-resume/1","state":"unresolved_reference_scope",
        "previous_case_result_sha256":req.case_result_sha256,"case_input_sha256":old["case_input_sha256"],
        "reference_selection":evidence,"inventory_pins":pins,"reused_native_source_pages":true,
        "native_source_reparse":false,"semantic_inventory_recomputed":false,
        "physical_registration_verified":false,"geometry_written":false,"provider_calls":0});
    if let Some(scope) = selected {
        let reg_out = req.out.join("registration");
        let reg_req = json!({"schema":"tomoai.dxf-sheet-registration-request/1","native":req.native,
            "native_sha256":req.native_sha256,"out":reg_out,"reference_source_id":"architectural",
            "reference_scope_id":scope["sheet_grid_candidate_id"],"sources":pins,"axis_match_tolerance_mm":req.axis_match_tolerance_mm});
        match crate::dxf_sheet_registration::run_registration_request(&raw(&reg_req)?) {
            Ok(reg) => {
                let p = reg_out.join("sheet-registration.json");
                result["state"] = json!("nominal_candidates_ready");
                result["registration_sha256"] = json!(digest_file(&p, u64::MAX)?);
                result["registration_leaf"] = json!("registration/sheet-registration.json");
                result["unique_nominal_mapping_count"] =
                    reg["unique_nominal_mapping_count"].clone();
            }
            Err(f) => {
                result["state"] = json!("registration_unresolved");
                result["registration_fault"] = fault_value(f);
            }
        }
    }
    save(&req.out.join("result.json"), &result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a retained actual owner source result"]
    fn actual_shared_reference_title_resolution() {
        let result_path = std::env::var("TOMOAI_ACTUAL_TITLE_CASE_RESULT").unwrap();
        let result: Value = serde_json::from_slice(&fs::read(result_path).unwrap()).unwrap();
        let pin = &result["inventory_pins"][0];
        let raw = fs::read(pin["inventory"].as_str().unwrap()).unwrap();
        let inventory: Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(inventory["source_sha256"], pin["source_sha256"]);
        let owner = serde_json::json!({"reference_plan_hint":result["reference_selection"]["owner_reference_plan_hint"],"sheet_anchor_hints":{}});
        let (selected, evidence) = choose_reference_scope(
            inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
                .as_array()
                .unwrap(),
            &owner,
        );
        assert_eq!(
            evidence["basis"],
            "unique_owner_compatible_shared_title_association"
        );
        assert!(selected.is_some());
        assert!(evidence["measurement_verified"] == false);
        println!(
            "actual title scope count {} matches {} selected {}",
            evidence["eligible_nominal_candidate_count"],
            evidence["title_matching_candidate_count"],
            evidence["basis"]
        );
    }
    #[test]
    fn reference_selection_uses_unique_actual_plan_title() {
        let hint = crate::dxf_case_input::reference_plan_anchor_hint(
            "Use the second architectural floor plan as the reference.",
        )
        .unwrap();
        let owner = json!({"reference_plan_hint":hint,"sheet_anchor_hints":{}});
        let scope = |id: &str, title: &str| json!({"sheet_grid_candidate_id":id,"nominal_mapping":{"linear_matrix":[[1,0],[0,1]],"matches_explicit_origin":false},"title_candidates":[{"raw_text":title}]});
        let scopes = vec![
            scope("a", "FIRST FLOOR PLAN"),
            scope("b", "SECOND FLOOR PLAN"),
            scope("c", "SECOND FLOOR SECTION"),
            scope("d", "SECOND FLOOR THIRD FLOOR PLAN"),
        ];
        let (actual, evidence) = choose_reference_scope(&scopes, &owner);
        assert_eq!(actual.unwrap()["sheet_grid_candidate_id"], "b");
        assert_eq!(
            evidence["basis"],
            "unique_owner_reference_plan_and_actual_title"
        );
        let mut with_conflict = scopes;
        with_conflict.push(scope("e", "SECOND FLOOR PLAN"));
        assert!(choose_reference_scope(&with_conflict, &owner).0.is_none());
        assert!(crate::dxf_case_input::actual_plan_title_matches(
            "二~四层结构平面图",
            "floor_3"
        ));
        assert!(!crate::dxf_case_input::actual_plan_title_matches(
            "二~四层结构平面图",
            "floor_5"
        ));
        assert!(!crate::dxf_case_input::actual_plan_title_matches(
            "竖向构件平面布置图3",
            "floor_3"
        ));
        assert!(crate::dxf_case_input::actual_plan_title_matches(
            "FLOORS 2-4 STRUCTURAL PLAN",
            "floor_4"
        ));
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerticalDraftRequest {
    registration_result: PathBuf,
    registration_result_sha256: String,
    case_result: PathBuf,
    case_result_sha256: String,
    level_table: PathBuf,
    level_table_sha256: String,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
    allow_isolated_draft: bool,
    #[serde(default)]
    all_source_intervals: bool,
    #[serde(default)]
    plan_only: bool,
}
/// Conservative source-bound vertical draft from a stated reference plan,
/// a unique primary actual structural title and a consistent actual interval.
/// Other geometry classes are not forced through the vertical span.
pub fn run_case_vertical_draft(bytes: &[u8]) -> Result<Value> {
    let req: VerticalDraftRequest = serde_json::from_value(
        crate::request::strict_json(bytes).map_err(|_| bad("case vertical draft request JSON"))?,
    )
    .map_err(|_| bad("case vertical draft request fields"))?;
    if !req.allow_isolated_draft || !req.out.is_absolute() || req.out.exists() {
        return Err(bad("fresh authorized isolated vertical draft required"));
    }
    for (path, sha) in [
        (&req.registration_result, &req.registration_result_sha256),
        (&req.case_result, &req.case_result_sha256),
        (&req.level_table, &req.level_table_sha256),
        (&req.native, &req.native_sha256),
    ] {
        if !path.is_absolute() || digest_file(path, u64::MAX)? != *sha {
            return Err(bad("retained vertical case source pin differs"));
        }
    }
    let prior = read_json(&req.case_result)?;
    let reg_result = read_json(&req.registration_result)?;
    let table = read_json(&req.level_table)?;
    let same_fresh_registration = req.registration_result_sha256 == req.case_result_sha256
        && reg_result["schema"] == "tomoai.dxf-case-source-pipeline/1"
        && reg_result["registration_state"] == "nominal_candidates_ready";
    let resumed_registration = reg_result["schema"] == "tomoai.dxf-case-registration-resume/1"
        && reg_result["state"] == "nominal_candidates_ready"
        && reg_result["previous_case_result_sha256"] == req.case_result_sha256;
    if prior["schema"] != "tomoai.dxf-case-source-pipeline/1"
        || prior["state"] != "full_case_sources_ready"
        || !(same_fresh_registration || resumed_registration)
        || prior["native_sha256"] != req.native_sha256
        || table["schema"] != "tomoai.dxf-source-level-tables/1"
        || table["native_sha256"] != req.native_sha256
    {
        return Err(bad(
            "same retained case, actual registration and source table required",
        ));
    }
    let owner_dir = req
        .case_result
        .parent()
        .ok_or_else(|| bad("case result owner"))?
        .join("case-input");
    let input_path = owner_dir.join("case-inputs.json");
    if digest_file(&input_path, u64::MAX)? != prior["case_input_sha256"] {
        return Err(bad("case input pin differs"));
    }
    let input = read_json(&input_path)?;
    let instruction = owner_dir.join("instruction.md");
    if digest_file(&instruction, u64::MAX)? != input["instruction_sha256"] {
        return Err(bad("owner instruction pin differs"));
    }
    let hint = crate::dxf_case_input::reference_plan_anchor_hint(
        &fs::read_to_string(&instruction).map_err(|_| bad("owner instruction read"))?,
    );
    let key = hint.as_ref().and_then(|v| v["level_key"].as_str());
    let reg_path = req
        .registration_result
        .parent()
        .ok_or_else(|| bad("registration result owner"))?
        .join("registration/sheet-registration.json");
    if digest_file(&reg_path, u64::MAX)? != reg_result["registration_sha256"] {
        return Err(bad("registration receipt pin differs"));
    }
    let registration = read_json(&reg_path)?;
    let mappings = registration["source_sheet_comparisons"]
        .as_array()
        .ok_or_else(|| bad("registration comparisons required"))?;
    if req.all_source_intervals {
        return run_all_vertical_intervals(
            &req,
            &input,
            &table,
            &registration,
            &reg_path,
            &reg_result,
            &prior,
        );
    }
    let matching = mappings
        .iter()
        .filter(|s| {
            s["source_id"] == "structural"
                && s["comparison"]["nominal_mapping"].is_object()
                && key.is_some_and(|k| {
                    let Some(titles) = s["title_candidates"].as_array() else {
                        return false;
                    };
                    let Some(first) = titles.first() else {
                        return false;
                    };
                    let Some(d) = first["distance_to_grid_bounds_m"].as_f64() else {
                        return false;
                    };
                    let nearest = titles
                        .iter()
                        .filter(|t| t["distance_to_grid_bounds_m"].as_f64() == Some(d))
                        .collect::<Vec<_>>();
                    !nearest.is_empty()
                        && nearest.iter().all(|t| {
                            crate::dxf_case_input::actual_plan_title_matches(
                                t["raw_text"].as_str().unwrap_or(""),
                                k,
                            )
                        })
                })
        })
        .collect::<Vec<_>>();
    let levels = input["owner_hints"]["finished_level_elevations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|l| {
            key.is_some_and(|k| {
                crate::dxf_case_input::plan_level_key(l["label"].as_str().unwrap_or("")).as_deref()
                    == Some(k)
            })
        })
        .collect::<Vec<_>>();
    let intervals = table["consensus_interval_rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| {
            key.is_some_and(|k| r["interval_key"] == k)
                && r["state"] == "consistent_source_structural_interval"
        })
        .collect::<Vec<_>>();
    fs::create_dir(&req.out).map_err(|_| bad("fresh vertical case output"))?;
    let mut result = json!({"schema":"tomoai.dxf-case-vertical-draft/1","state":"source_vertical_scope_unresolved",
        "owner_reference_plan_hint":hint,"primary_structural_plan_candidate_count":matching.len(),
        "owner_finished_level_candidate_count":levels.len(),"source_structural_interval_candidate_count":intervals.len(),
        "registration_result_sha256":req.registration_result_sha256,"level_table_sha256":req.level_table_sha256,
        "native_geometry_written":false,"provider_calls":0,"physical_registration_verified":false,"ifc_export_performed":false,
        "scope":"only source-supported vertical wall and column nominal spans; other classes not attempted"});
    if let ([scope], [owner], [interval]) =
        (matching.as_slice(), levels.as_slice(), intervals.as_slice())
    {
        let owner_level = owner["elevation_m"]
            .as_f64()
            .ok_or_else(|| bad("owner nominal elevation unavailable"))?;
        let sel = json!({"source_id":"structural","sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],
            "owner_nominal_level_m":owner_level,"allowed_classes":["column","wall"],"vertical_level_binding":{
                "mode":"span_structure_levels","lower_level_key":interval["lower_level_key"],"upper_level_key":interval["upper_level_key"]}});
        let draft_req = json!({"schema":"tomoai.dxf-component-draft-request/1","native":req.native,
            "native_sha256":req.native_sha256,"out":req.out.join("draft"),"sources":[],"vertical_rules":{},
            "allow_isolated_draft":true,"allow_nominal_band_end_closure":false,"join_overlapping_material":true,
            "nominal_quantization_max_residual_mm":0.5,
            "scoped_registration":{"registration":reg_path,"registration_sha256":reg_result["registration_sha256"],
                "inventories":prior["inventory_pins"],"level_table_receipt":{"path":req.level_table,"sha256":req.level_table_sha256},"selections":[sel]}});
        result["source_selection"] = json!({"primary_actual_title":scope["title_candidates"][0],"selection":sel,
            "basis":"unique_primary_actual_structural_plan_title_matching_owner_reference_ordinal",
            "actual_structural_interval":interval,"nominal_selection_only":true});
        save(&req.out.join("draft-request.json"), &draft_req)?;
        match crate::dxf_component_draft::run_draft_request(&raw(&draft_req)?) {
            Ok(draft) => {
                let p = req.out.join("draft/component-draft.json");
                result["state"] = json!(if draft["native_geometry_written"] == true {
                    "native_vertical_draft_ready"
                } else {
                    "native_vertical_draft_unavailable"
                });
                result["native_geometry_written"] = draft["native_geometry_written"].clone();
                result["draft_receipt_sha256"] = json!(digest_file(&p, u64::MAX)?);
                result["draft_receipt_leaf"] = json!("draft/component-draft.json");
                result["native_checkpoint_sha256"] = draft["native_checkpoint_sha256"].clone();
                result["accepted_component_count"] = json!(draft["accepted_component_candidates"]
                    .as_array()
                    .map(Vec::len));
                result["unresolved_component_count"] = json!(draft
                    ["unresolved_component_candidates"]
                    .as_array()
                    .map(Vec::len));
                result["native_fault"] = draft["fault"].clone();
            }
            Err(f) => {
                result["state"] = json!("native_vertical_draft_unavailable");
                result["fault"] = fault_value(f);
            }
        }
    }
    save(&req.out.join("result.json"), &result)?;
    Ok(result)
}

fn run_all_vertical_intervals(
    req: &VerticalDraftRequest,
    input: &Value,
    table: &Value,
    registration: &Value,
    reg_path: &Path,
    reg_result: &Value,
    prior: &Value,
) -> Result<Value> {
    let mappings = registration["source_sheet_comparisons"]
        .as_array()
        .ok_or_else(|| bad("registered source candidates required"))?;
    let mut evidence = Vec::new();
    let mut selections = Vec::new();
    for interval in table["consensus_interval_rows"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(key) = interval["interval_key"].as_str() else {
            continue;
        };
        let matching = mappings
            .iter()
            .filter(|s| {
                s["source_id"] == "structural"
                    && s["comparison"]["nominal_mapping"].is_object()
                    && s["title_candidates"]
                        .as_array()
                        .and_then(|titles| titles.first().map(|first| (titles, first)))
                        .is_some_and(|(titles, first)| {
                            let Some(d) = first["distance_to_grid_bounds_m"].as_f64() else {
                                return false;
                            };
                            titles
                                .iter()
                                .filter(|t| t["distance_to_grid_bounds_m"].as_f64() == Some(d))
                                .all(|t| {
                                    crate::dxf_case_input::actual_plan_title_matches(
                                        t["raw_text"].as_str().unwrap_or(""),
                                        key,
                                    )
                                })
                        })
            })
            .collect::<Vec<_>>();
        let owners = input["owner_hints"]["finished_level_elevations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|l| {
                crate::dxf_case_input::plan_level_key(l["label"].as_str().unwrap_or("")).as_deref()
                    == Some(key)
            })
            .collect::<Vec<_>>();
        let owner_levels = owners
            .iter()
            .filter_map(|l| l["elevation_m"].as_f64().map(f64::to_bits))
            .collect::<std::collections::BTreeSet<_>>();
        let mut decision = json!({"source_interval_key":key,"source_interval":interval,
            "candidate_count":matching.len(),"candidate_scope_ids":matching.iter().map(|s|&s["sheet_grid_candidate_id"]).collect::<Vec<_>>(),
            "owner_finished_elevation_evidence":owners,"state":"unresolved"});
        if let [scope] = matching.as_slice() {
            if interval["state"] == "consistent_source_structural_interval"
                && owner_levels.len() <= 1
            {
                let Some(lower) = interval["lower_elevation_m"].as_f64() else {
                    evidence.push(decision);
                    continue;
                };
                let basis = if owner_levels.is_empty() {
                    "source_structural_interval_lower"
                } else {
                    "owner_finished_floor"
                };
                let elevation = owner_levels
                    .iter()
                    .next()
                    .map(|v| f64::from_bits(*v))
                    .unwrap_or(lower);
                let selection = json!({"source_id":"structural","sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],
                    "owner_nominal_level_m":elevation,"nominal_level_basis":basis,"logical_level_instance":format!("interval_{key}"),
                    "allowed_classes":["column","wall"],"vertical_level_binding":{"mode":"span_structure_levels",
                    "lower_level_key":interval["lower_level_key"],"upper_level_key":interval["upper_level_key"]}});
                selections.push(selection.clone());
                decision["state"] = json!("source_span_selection_ready");
                decision["selection"] = selection;
                decision["primary_actual_title"] = scope["title_candidates"][0].clone();
                decision["basis"]=json!("unique_primary_actual_plan_title_explicit_ordinal_or_range_and_consistent_source_interval");
            }
        }
        evidence.push(decision);
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh multi-interval case output"))?;
    let mut result = json!({"schema":"tomoai.dxf-case-vertical-draft/1","state":if selections.is_empty(){"source_vertical_scope_unresolved"}else{"source_span_selections_ready"},
        "source_selections":evidence,"selected_interval_count":selections.len(),"source_interval_count":table["consensus_interval_rows"].as_array().map(Vec::len),
        "scope":"source vertical spans only; nonvertical components not attempted","registration_result_sha256":req.registration_result_sha256,
        "level_table_sha256":req.level_table_sha256,"native_geometry_written":false,"provider_calls":0,"physical_registration_verified":false,"ifc_export_performed":false});
    if !selections.is_empty() {
        let draft_req = json!({"schema":"tomoai.dxf-component-draft-request/1","native":req.native,
            "native_sha256":req.native_sha256,"out":req.out.join("draft"),"sources":[],"vertical_rules":{},
            "allow_isolated_draft":true,"allow_nominal_band_end_closure":false,"join_overlapping_material":true,
            "nominal_quantization_max_residual_mm":0.5,
            "scoped_registration":{"registration":reg_path,"registration_sha256":reg_result["registration_sha256"],
                "inventories":prior["inventory_pins"],"level_table_receipt":{"path":req.level_table,"sha256":req.level_table_sha256},"selections":selections}});
        save(&req.out.join("draft-request.json"), &draft_req)?;
        if !req.plan_only {
            match crate::dxf_component_draft::run_draft_request(&raw(&draft_req)?) {
                Ok(draft) => {
                    let p = req.out.join("draft/component-draft.json");
                    result["state"] = json!(if draft["native_geometry_written"] == true {
                        "native_vertical_draft_ready"
                    } else {
                        "native_vertical_draft_unavailable"
                    });
                    result["native_geometry_written"] = draft["native_geometry_written"].clone();
                    result["draft_receipt_sha256"] = json!(digest_file(&p, u64::MAX)?);
                    result["draft_receipt_leaf"] = json!("draft/component-draft.json");
                    result["native_checkpoint_sha256"] = draft["native_checkpoint_sha256"].clone();
                    result["accepted_component_count"] = json!(draft
                        ["accepted_component_candidates"]
                        .as_array()
                        .map(Vec::len));
                    result["unresolved_component_count"] = json!(draft
                        ["unresolved_component_candidates"]
                        .as_array()
                        .map(Vec::len));
                    result["native_fault"] = draft["fault"].clone();
                }
                Err(f) => {
                    result["state"] = json!("native_vertical_draft_unavailable");
                    result["fault"] = fault_value(f);
                }
            }
        }
    }
    save(&req.out.join("result.json"), &result)?;
    Ok(result)
}
