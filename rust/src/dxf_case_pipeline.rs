/// One local source-preparation pipeline from an owner case directory.
/// Existing native and semantic modules own parsing, scope geometry and registration.
use crate::{
    dxf_prepared_pages::{prepare_local_dxf_source_pages, PreparedDxfPagePin},
    reference_runner::digest_file,
    source_resolution_policy::{SourceAssumption, SourceAssumptionBasis, SourceResolutionMode},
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
    #[serde(default)]
    source_resolution_mode: SourceResolutionMode,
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
    choose_reference_scope_mode(scopes, owner, SourceResolutionMode::StrictReview)
}
pub(crate) fn choose_reference_scope_mode<'a>(
    scopes: &'a [Value],
    owner: &Value,
    mode: SourceResolutionMode,
) -> (Option<&'a Value>, Value) {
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
    let named_origin = owner["named_axis_origin_candidates"]
        .as_array()
        .is_some_and(|rows| !rows.is_empty());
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
    let autonomous = if mode.permits_autonomous_draft() && shared_title.is_none() {
        crate::dxf_reference_title_association::infer_same_title_same_nominal_frame(&matches, |t| {
            hint["level_key"].as_str().is_some_and(|key| {
                crate::dxf_case_input::actual_plan_title_matches(
                    t["raw_text"].as_str().unwrap_or(""),
                    key,
                )
            })
        })
    } else {
        None
    };
    let local_candidates =
        if mode.permits_autonomous_draft() && !explicit_origin && matches.is_empty() {
            scopes
                .iter()
                .filter(|s| {
                    (s["actual_axis_references"]
                        .as_array()
                        .is_some_and(|r| r.len() >= 4)
                        || s["dimension_station_evidence"]["chart_stations"]
                            .as_array()
                            .is_some_and(|v| {
                                v.len() == 2
                                    && v.iter().all(|s| s.as_array().is_some_and(|r| r.len() >= 2))
                            }))
                        && s["title_candidates"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|t| {
                                hint["level_key"].as_str().is_some_and(|key| {
                                    crate::dxf_case_input::actual_plan_title_matches(
                                        t["raw_text"].as_str().unwrap_or(""),
                                        key,
                                    )
                                })
                            })
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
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
    } else if let Some((scope, _)) = &autonomous {
        (
            Some(*scope),
            "autonomous_same_actual_title_same_nominal_frame_inference",
        )
    } else if local_candidates.len() == 1
        && !named_origin
        && !local_candidates[0]["dimension_station_evidence"].is_object()
        && !local_candidates[0]["relative_axis_chain_evidence"]["adaptive_title_region"].is_object()
        && !local_candidates[0]["relative_axis_chain_evidence"]["adaptive_title_region"]
            ["title_candidates"]
            .as_array()
            .is_some_and(|t| {
                t.iter()
                    .filter_map(|x| x["anchor_xy_m"].as_array())
                    .map(|a| json!(a).to_string())
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    > 1
            })
    {
        (
            Some(local_candidates[0]),
            "autonomous_actual_title_local_relative_reference",
        )
    } else if hint.is_null() && candidates.len() == 1 {
        (Some(candidates[0]), "single_nominal_candidate")
    } else {
        (None, "ambiguous_or_missing_owner_reference_scope")
    };
    let compatible = if !local_candidates.is_empty() {
        &local_candidates
    } else if explicit_origin && exact.len() == 1 {
        &exact
    } else if hint.is_null() {
        candidates
    } else {
        &matches
    };
    let evidence = selected.map(|s| s["title_candidates"].clone());
    let mut receipt = json!({"basis":basis,"eligible_nominal_candidate_count":eligible.len(),"owner_origin_candidate_count":exact.len(),
        "owner_reference_plan_hint":hint,"title_matching_candidate_count":matches.len(),"selected_scope_id":selected.map(|s|&s["sheet_grid_candidate_id"]),
        "actual_selected_title_evidence":evidence,"eligible_scope_ids":eligible.iter().map(|s|&s["sheet_grid_candidate_id"]).collect::<Vec<_>>(),
        "owner_compatible_scope_ids":compatible.iter().map(|s|&s["sheet_grid_candidate_id"]).collect::<Vec<_>>(),
        "owner_compatible_scope_candidates":compatible.iter().map(|s|json!({"reference_scope_id":s["sheet_grid_candidate_id"],"title_candidates":s["title_candidates"],"grid_bounds_xy_m":s["grid_bounds_xy_m"]})).collect::<Vec<_>>(),
        "owner_selection_required":selected.is_none()&&compatible.len()>1,
        "identity_verified":false,"measurement_verified":false});
    if basis == "autonomous_actual_title_local_relative_reference" {
        if let Some(scope) = selected {
            let refs = scope["actual_axis_references"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            receipt["source_assumption"]=serde_json::to_value(SourceAssumption::new(mode,SourceAssumptionBasis::SourceSupportedInference,refs,"Use the unique actual owner-plan title to choose a local reference chart; its coordinate origin is nominal, not a measured owner origin. Independent axis correspondence still determines cross-sheet alignment.".into())).unwrap_or(Value::Null);
        }
    }
    if basis == "autonomous_same_actual_title_same_nominal_frame_inference" {
        if let Some((winner, ranking)) = autonomous {
            let mut refs = winner["actual_axis_references"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            refs.push(ranking["selected_title"].clone());
            receipt["actual_autonomous_scope_ranking"] = ranking;
            receipt["source_assumption"]=serde_json::to_value(SourceAssumption::new(mode,SourceAssumptionBasis::SourceSupportedInference,refs,"One actual owner-plan title is shared by overlapping grid candidates with the same proven nominal transform; choose the unique nearer source extent, retaining competing scopes.".into())).unwrap_or(Value::Null);
        }
    }
    (selected, receipt)
}
/// A host-selected reference scope is a selector over actual retained nominal
/// candidates, never a supplied coordinate transformation.
fn choose_resumed_reference_scope<'a>(
    scopes: &'a [Value],
    owner: &Value,
    choice: Option<&str>,
    mode: SourceResolutionMode,
) -> Result<(Option<&'a Value>, Value)> {
    let (auto, mut evidence) = choose_reference_scope_mode(scopes, owner, mode);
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
        row["sheet_grid_candidate_id"] == id
            && (row["nominal_mapping"]["linear_matrix"].is_array()
                || mode.permits_autonomous_draft()
                    && owner["sheet_anchor_hints"]["source_origin_xy_m"].is_null())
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
            "native_unadmitted_record_count":inv["native_unadmitted_records"],"spatial_roi_fallback":fallback,"sheet_grid_scopes":inv["sheet_grid_scopes"]["sheet_grid_candidates"].as_array().map(Vec::len),
            "grid_evidence_summary":{"native_building_evidence_state":inv["native_building_evidence"]["state"],"native_building_evidence_fault":inv["native_building_evidence"]["fault"],"native_report_sha256":inv["native_building_evidence"]["report_sha256"],"native_geometry_complete":inv["native_building_evidence"]["geometry_complete"],"axis_segments":inv["sheet_grid_scopes"]["axis_segments"],"orthogonal_intersections":inv["sheet_grid_scopes"]["actual_orthogonal_intersections"],"unmatched_axis_segments":inv["sheet_grid_scopes"]["axis_segments_without_orthogonal_group"],"native_families":inv["sheet_grid_scopes"]["native_axis_chain_family_count"],"native_family_directions":inv["sheet_grid_scopes"]["native_axis_chain_directions"],"native_labelled_segments":inv["sheet_grid_scopes"]["native_axis_chain_labelled_segment_count"],"native_bound_segments":inv["sheet_grid_scopes"]["native_axis_chain_bound_segment_count"],"native_cardinal_segments":inv["sheet_grid_scopes"]["native_axis_chain_cardinal_segments"],"native_promoted_records":inv["sheet_grid_scopes"]["native_axis_chain_promoted_record_count"],"native_relative_chain_scopes":inv["sheet_grid_scopes"]["native_relative_chain_scope_count"]}}));
    }
    result["source_results"] = json!(statuses);
    result["inventory_pins"] = json!(pins);
    result["state"] = json!(if pins.len() == 2 {
        "full_case_sources_ready"
    } else {
        "partial_case_sources"
    });
    if pins.len() == 2 {
        let (selected, evidence) = choose_reference_scope_mode(
            &reference_scopes,
            &input["owner_hints"],
            req.source_resolution_mode,
        );
        if evidence["source_assumption"].is_object() {
            result["source_assumptions"] = json!([evidence["source_assumption"]]);
        }
        result["reference_selection"] = evidence;
        if let Some(scope) = selected {
            let reg_out = req.out.join("registration");
            let reg_req = json!({"schema":"tomoai.dxf-sheet-registration-request/1","native":req.native,
                "native_sha256":req.native_sha256,"out":reg_out,"reference_source_id":"architectural",
                "reference_scope_id":scope["sheet_grid_candidate_id"],"allow_local_nominal_reference":req.source_resolution_mode.permits_autonomous_draft(),"sources":pins,
                "axis_match_tolerance_mm":req.axis_match_tolerance_mm});
            match crate::dxf_sheet_registration::run_registration_request(&raw(&reg_req)?) {
                Ok(reg) => {
                    let path = reg_out.join("sheet-registration.json");
                    result["registration_state"] =
                        json!(
                            if reg["unique_nominal_mapping_count"].as_u64().unwrap_or(0) > 0 {
                                "nominal_candidates_ready"
                            } else {
                                "relative_hypotheses_only"
                            }
                        );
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
            // The lack of a chosen owner title is not a reason to erase
            // actual dual-axis source hypotheses. Compare them once in the
            // existing registration receipt without inventing an origin.
            let ids = reference_scopes
                .iter()
                .filter(|s| s["relative_axis_chain_evidence"].is_object())
                .filter_map(|s| s["sheet_grid_candidate_id"].as_str())
                .collect::<Vec<_>>();
            if !ids.is_empty() {
                let reg_out = req.out.join("registration");
                let compatible =
                    result["reference_selection"]["owner_compatible_scope_ids"].clone();
                // An unresolved named origin is not proof that no plan is
                // usable. Rank true source-relative charts; a uniquely supported
                // local draft remains explicitly distinct from the named origin.
                let can_admit = req.source_resolution_mode.permits_autonomous_draft()
                    && input["owner_hints"]["sheet_anchor_hints"]["source_origin_xy_m"].is_null();
                let reg_req = json!({"schema":"tomoai.dxf-sheet-registration-request/1","native":req.native,"native_sha256":req.native_sha256,"out":reg_out,"reference_source_id":"architectural","reference_scope_id":null,"sources":pins,"axis_match_tolerance_mm":req.axis_match_tolerance_mm,"allow_local_nominal_reference":can_admit,"reference_hypotheses":ids,"owner_compatible_hypotheses":compatible});
                match crate::dxf_sheet_registration::run_registration_request(&raw(&reg_req)?) {
                    Ok(reg) => {
                        result["registration_state"] = json!(
                            if reg["unique_nominal_mapping_count"].as_u64().unwrap_or(0) > 0 {
                                "nominal_candidates_ready"
                            } else {
                                "relative_hypotheses_only"
                            }
                        );
                        result["registration_sha256"] = json!(digest_file(
                            &reg_out.join("sheet-registration.json"),
                            u64::MAX
                        )?);
                        result["registration_leaf"] = json!("registration/sheet-registration.json");
                        result["unique_nominal_mapping_count"] =
                            reg["unique_nominal_mapping_count"].clone();
                        if reg["reference_nominal_mapping"].is_object()
                            && reg["reference_scope_id"].is_string()
                        {
                            result["reference_selection"]["basis"] =
                                json!("autonomous_unique_actual_cross_source_station_rank");
                            result["reference_selection"]["selected_scope_id"] =
                                reg["reference_scope_id"].clone();
                            result["reference_selection"]["owner_selection_required"] =
                                json!(false);
                            if let Some(scope) = reference_scopes
                                .iter()
                                .find(|s| s["sheet_grid_candidate_id"] == reg["reference_scope_id"])
                            {
                                let refs = scope["actual_axis_references"]
                                    .as_array()
                                    .cloned()
                                    .unwrap_or_default();
                                result["reference_selection"]["actual_selected_title_evidence"] =
                                    scope["title_candidates"].clone();
                                let assumption=serde_json::to_value(SourceAssumption::new(req.source_resolution_mode,SourceAssumptionBasis::SourceSupportedInference,refs,"Actual source-title candidate with unique independent two-direction station rank; local origin and direction convention remain nominal, not measured owner coordinates.".into())).unwrap_or(Value::Null);
                                result["reference_selection"]["source_assumption"] =
                                    assumption.clone();
                                result["source_assumptions"] = json!([assumption]);
                            }
                        }
                    }
                    Err(f) => {
                        result["registration_fault"] = fault_value(f);
                    }
                }
            }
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
    #[serde(default)]
    source_resolution_mode: SourceResolutionMode,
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
pub(crate) fn inspect_case_registration_selection_with_mode(
    case_result: &Path,
    case_result_sha256: &str,
    native: &Path,
    native_sha256: &str,
    mode: SourceResolutionMode,
) -> Result<Value> {
    let (_, hints, scopes) =
        retained_registration_context(case_result, case_result_sha256, native, native_sha256)?;
    Ok(choose_reference_scope_mode(&scopes, &hints, mode).1)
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
    let (selected, evidence) = choose_resumed_reference_scope(
        &scopes,
        &hints,
        req.reference_scope_id.as_deref(),
        req.source_resolution_mode,
    )?;

    fs::create_dir(&req.out).map_err(|_| bad("fresh case registration output"))?;
    let mut result = json!({"schema":"tomoai.dxf-case-registration-resume/1","state":"unresolved_reference_scope",
        "previous_case_result_sha256":req.case_result_sha256,"case_input_sha256":old["case_input_sha256"],
        "reference_selection":evidence,"inventory_pins":pins,"reused_native_source_pages":true,
        "native_source_reparse":false,"semantic_inventory_recomputed":false,
        "physical_registration_verified":false,"geometry_written":false,"provider_calls":0});
    if result["reference_selection"]["source_assumption"].is_object() {
        result["source_assumptions"] = json!([result["reference_selection"]["source_assumption"]]);
    }
    if let Some(scope) = selected {
        let reg_out = req.out.join("registration");
        let reg_req = json!({"schema":"tomoai.dxf-sheet-registration-request/1","native":req.native,
            "native_sha256":req.native_sha256,"out":reg_out,"reference_source_id":"architectural",
            "reference_scope_id":scope["sheet_grid_candidate_id"],"allow_local_nominal_reference":req.source_resolution_mode.permits_autonomous_draft(),"sources":pins,"axis_match_tolerance_mm":req.axis_match_tolerance_mm});
        match crate::dxf_sheet_registration::run_registration_request(&raw(&reg_req)?) {
            Ok(reg) => {
                let p = reg_out.join("sheet-registration.json");
                result["state"] = json!(
                    if reg["unique_nominal_mapping_count"].as_u64().unwrap_or(0) > 0 {
                        "nominal_candidates_ready"
                    } else {
                        "relative_hypotheses_only"
                    }
                );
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
    fn named_origin_retains_relative_owner_plan_for_independent_ranking() {
        let scope = json!({"sheet_grid_candidate_id":"actual-source-chart",
            "nominal_mapping":null,"title_candidates":[{"raw_text":"FIRST FLOOR PLAN"}],
            "dimension_station_evidence":{"chart_stations":[[0.,3.2],[0.,6.4]]}});
        let owner = json!({"reference_plan_hint":{"level_key":"floor_1"},
            "sheet_anchor_hints":{},"named_axis_origin_candidates":[{"labels":["1","A"]}]});
        let scopes = [scope];
        let (selected, evidence) =
            choose_reference_scope_mode(&scopes, &owner, SourceResolutionMode::AutonomousComplete);
        assert!(selected.is_none(), "ranking and origin remain unresolved");
        assert_eq!(
            evidence["owner_compatible_scope_ids"],
            json!(["actual-source-chart"])
        );
        assert!(choose_reference_scope(&scopes, &owner).0.is_none());
    }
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

// Foundation-top through roof is a column coverage range, not a plan
// belonging to the occupied interval starting at the roof datum.
fn foundation_to_roof_column_title(raw: &str) -> bool {
    let t = raw.to_lowercase();
    let zh = t.contains("柱")
        && t.contains("平面")
        && (t.contains("基础顶") || t.contains("基顶"))
        && (t.contains("屋面") || t.contains("屋顶"));
    let en = t.contains("column")
        && t.contains("plan")
        && (t.contains("foundation top") || t.contains("top of foundation"))
        && t.contains("roof");
    (zh || en)
        && (["~", "～", "至", "到", "—", "–", "-", " to ", " through "]
            .iter()
            .any(|w| t.contains(w)))
        && !["详图", "剖面", "detail", "section"]
            .iter()
            .any(|w| t.contains(w))
}

fn foundation_roof_span(table: &Value) -> Option<(f64, f64)> {
    let intervals = table["consensus_interval_rows"].as_array()?;
    let mut lower = Vec::new();
    let mut roof = Vec::new();
    for row in intervals {
        if row["state"] != "consistent_source_structural_interval" {
            continue;
        }
        if row["actual_source_interval_rows"]
            .as_array()?
            .iter()
            .any(|raw| {
                matches!(
                    raw["lower_datum_qualifier"].as_str(),
                    Some("基顶" | "基础顶" | "foundation_top")
                )
            })
        {
            lower.push(row["lower_elevation_m"].as_f64()?);
        }
        // The roof interval starts at the terminal roof datum of the
        // dedicated column span, not at the top of a further roof storey.
        if row["interval_key"] == "roof" {
            roof.push(row["lower_elevation_m"].as_f64()?);
        }
    }
    if roof.is_empty() {
        roof.extend(
            table["consensus_level_rows"]
                .as_array()?
                .iter()
                .filter(|r| {
                    r["level_key"] == "roof" && r["state"] == "consistent_source_table_elevation"
                })
                .filter_map(|r| r["nominal_elevation_m"].as_f64()),
        );
    }
    lower.sort_by(f64::total_cmp);
    lower.dedup();
    roof.sort_by(f64::total_cmp);
    roof.dedup();
    match (lower.as_slice(), roof.as_slice()) {
        ([lo], [hi]) if lo.is_finite() && hi.is_finite() && lo < hi => Some((*lo, *hi)),
        _ => None,
    }
}

// Source title-driven member spans have independent numeric endpoints and
// a real title/scope reference. The interval key is an opaque source identity,
// not a floor number to feed into the ordinary floor-title matcher.
// Named structural endpoint titles may be available even when the source
// table has only independently measured named levels rather than interval rows.
fn named_member_title_endpoints(raw: &str) -> Option<(String, String)> {
    if foundation_to_roof_column_title(raw) {
        return None;
    }
    let lower = raw.to_lowercase();
    if ["详图", "剖面", "detail", "section", "origin", "原点"]
        .iter()
        .any(|v| lower.contains(v))
    {
        return None;
    }
    let stem = if lower.contains("平面") && lower.contains("柱") {
        lower
            .split("墙柱")
            .next()
            .filter(|v| *v != lower)
            .or_else(|| lower.split("柱").next())?
    } else if lower.contains("column") && lower.contains("plan") {
        lower
            .split("wall and column")
            .next()
            .filter(|v| *v != lower)
            .or_else(|| lower.split("column").next())?
    } else {
        return None;
    };
    let endpoint = |raw: &str| -> Option<String> {
        let raw = raw.trim();
        let label = raw
            .trim_end_matches("结构板面")
            .trim_end_matches("板面")
            .trim_end_matches(" slab top")
            .trim_end_matches(" slab")
            .trim_end_matches(" floor")
            .trim();
        if matches!(
            label,
            "基顶" | "基础顶" | "foundation top" | "top of foundation"
        ) {
            return Some("foundation_top".into());
        }
        crate::dxf_case_input::plan_level_key(label)
    };
    ["~", "～", "至", "到", "—", "–", " to ", " through "]
        .iter()
        .find_map(|sep| {
            let (a, b) = stem.split_once(sep)?;
            Some((endpoint(a)?, endpoint(b)?))
        })
}

fn derive_named_member_span_table(table: &Value, available: &[&Value]) -> (Value, Vec<Value>) {
    let mut derived = table.clone();
    let Some(levels) = table["consensus_level_rows"].as_array() else {
        return (derived, vec![]);
    };
    let level = |key: &str| {
        let mut rows = levels.iter().filter(|r| {
            r["level_key"] == key
                && r["table_role"] == "structural_elevation"
                && r["state"] == "consistent_source_table_elevation"
        });
        let first = rows.next()?;
        rows.next().is_none().then_some(first)
    };
    let mut plans = Vec::new();
    let mut notices = Vec::new();
    for scope in available.iter().copied().filter(|s| {
        s["comparison"]["ambiguous_or_reflected"] == false
            && s["comparison"]["best_alignment_count"] == 1
            && s["source_sha256"] == table["source_sha256"]
            && s["inventory_sha256"] == table["inventory_sha256"]
    }) {
        let titles = scope["title_candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| {
                let (lo, hi) = named_member_title_endpoints(t["raw_text"].as_str()?)?;
                Some((t, lo, hi))
            })
            .collect::<Vec<_>>();
        let [(title, lo, hi)] = titles.as_slice() else {
            continue;
        };
        let (Some(a), Some(b)) = (level(lo), level(hi)) else {
            continue;
        };
        let (Some(z0), Some(z1)) = (
            a["nominal_elevation_m"].as_f64(),
            b["nominal_elevation_m"].as_f64(),
        ) else {
            continue;
        };
        if !(z0.is_finite() && z1.is_finite() && z0 < z1) {
            continue;
        }
        plans.push((scope, *title, lo.clone(), hi.clone(), a, b, z0, z1));
    }
    if plans.is_empty() {
        return (derived, notices);
    }
    let mut additions = Vec::new();
    let mut explicit = Vec::new();
    let mut scoped_ranges = Vec::new();
    for (scope, title, lo, hi, a, b, z0, z1) in &plans {
        // Competing registered member title coverage requires local role
        // review rather than automatically overlapping full-height products.
        if plans.iter().any(|(s, _, _, _, _, _, p, q)| {
            s["sheet_grid_candidate_id"] != scope["sheet_grid_candidate_id"] && *p < *z1 && *q > *z0
        }) {
            continue;
        }
        let sloped = b["actual_source_rows"].as_array().is_some_and(|rows| {
            rows.iter().any(|r| {
                let label = r["raw_level_label"].as_str().unwrap_or("").to_lowercase();
                label.contains("坡屋面")
                    || label.contains("sloped roof")
                    || label.contains("pitched roof")
            })
        });
        let (upper_key, upper, upper_z) = if sloped {
            let Some(stop) = levels
                .iter()
                .filter(|r| {
                    r["state"] == "consistent_source_table_elevation"
                        && r["table_role"] == "structural_elevation"
                        && r["nominal_elevation_m"]
                            .as_f64()
                            .is_some_and(|z| z > *z0 && z < *z1)
                })
                .max_by(|a, b| {
                    a["nominal_elevation_m"]
                        .as_f64()
                        .unwrap()
                        .total_cmp(&b["nominal_elevation_m"].as_f64().unwrap())
                })
            else {
                notices.push(json!({"source_scope_id":scope["sheet_grid_candidate_id"],"reason":"sloped_terminal_member_boundary_requires_local_source_geometry","actual_terminal_level":b}));
                continue;
            };
            notices.push(json!({"source_scope_id":scope["sheet_grid_candidate_id"],"reason":"sloped_terminal_member_boundary_requires_local_source_geometry","actual_terminal_level":b,"admitted_lower_subspan_upper":stop}));
            (
                stop["level_key"].as_str().unwrap_or(""),
                stop,
                stop["nominal_elevation_m"].as_f64().unwrap(),
            )
        } else {
            (hi.as_str(), *b, *z1)
        };
        let key = format!(
            "source_named_member_span_{}_{}_{}",
            scope["sheet_grid_candidate_id"].as_str().unwrap_or(""),
            lo,
            upper_key
        );
        scoped_ranges.push((*z0, *z1));
        let mut source_title = (**title).clone();
        source_title["source_sha256"] = scope["source_sha256"].clone();
        let basis = "actual_registered_named_member_title_consensus_structural_endpoints";
        additions.push(json!({"interval_key":key,"state":"consistent_source_structural_interval","lower_level_key":lo,"upper_level_key":upper_key,
            "lower_elevation_m":z0,"upper_elevation_m":upper_z,"measurement_verified":false,"independent_source_table_rows":1,
            "actual_source_interval_rows":[{"source_scope_id":scope["sheet_grid_candidate_id"],"actual_source_title_reference":source_title,
            "actual_lower_named_level":a,"actual_upper_named_level":upper,"actual_terminal_named_level":b,"nominal_source_basis":basis,
            "lower_level_key":lo,"upper_level_key":upper_key,"lower_elevation_m":z0,"upper_elevation_m":upper_z,"measurement_verified":false}]}));
        explicit.push(json!({"interval_key":key,"state":"explicit_source_column_span_candidate","source_scope_id":scope["sheet_grid_candidate_id"],
            "actual_title_reference":source_title,"lower_level_key":lo,"upper_level_key":upper_key,"lower_elevation_m":z0,"upper_elevation_m":upper_z,
            "nominal_source_basis":basis,"native_geometry_generated":false}));
    }
    if !additions.is_empty() {
        // Named dedicated plans own their real source coverage. Preserve the
        // original source table as evidence; do not duplicate an overlapping
        // generic interval for the same material or invent a sloped roof cap.
        let old = table["consensus_interval_rows"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut intervals = old
            .iter()
            .filter(|r| {
                let (Some(a), Some(b)) = (
                    r["lower_elevation_m"].as_f64(),
                    r["upper_elevation_m"].as_f64(),
                ) else {
                    return true;
                };
                !scoped_ranges.iter().any(|(lo, hi)| a < *hi && b > *lo)
            })
            .cloned()
            .collect::<Vec<_>>();
        intervals.extend(additions);
        derived["retained_original_consensus_interval_rows"] = json!(old);
        derived["consensus_interval_rows"] = json!(intervals);
        if let Some(c) = derived["explicit_column_title_span_candidates"].as_array_mut() {
            c.extend(explicit);
        }
    }
    (derived, notices)
}

fn title_bound_column_interval<'a>(
    interval: &Value,
    table: &Value,
    available: &[&'a Value],
) -> Option<Vec<(&'a Value, &'a Value)>> {
    let key = interval["interval_key"].as_str()?;
    let candidates = table["explicit_column_title_span_candidates"].as_array()?;
    let matching = candidates
        .iter()
        .filter(|r| {
            r["interval_key"] == key && r["state"] == "explicit_source_column_span_candidate"
        })
        .collect::<Vec<_>>();
    if matching.is_empty() {
        return None;
    }
    let [candidate] = matching.as_slice() else {
        return Some(Vec::new());
    };
    let actual_rows = interval["actual_source_interval_rows"].as_array()?;
    if interval["state"] != "consistent_source_structural_interval"
        || ![
            "lower_level_key",
            "upper_level_key",
            "lower_elevation_m",
            "upper_elevation_m",
        ]
        .iter()
        .all(|k| candidate[*k] == interval[*k])
        || actual_rows.is_empty()
        || !actual_rows.iter().all(|r| {
            r["source_scope_id"] == candidate["source_scope_id"]
                && r["actual_source_title_reference"] == candidate["actual_title_reference"]
        })
    {
        return Some(Vec::new());
    }
    let source_title = &candidate["actual_title_reference"];
    let mut result = Vec::new();
    for scope in available.iter().copied().filter(|s| {
        s["sheet_grid_candidate_id"] == candidate["source_scope_id"]
            && s["source_sha256"] == table["source_sha256"]
            && s["inventory_sha256"] == table["inventory_sha256"]
            && s["comparison"]["ambiguous_or_reflected"] == false
    }) {
        for title in scope["title_candidates"].as_array().into_iter().flatten() {
            let raw = title["raw_text"].as_str().unwrap_or("");
            if (raw.contains("柱") && raw.contains("平面")
                || raw.to_ascii_lowercase().contains("column")
                    && raw.to_ascii_lowercase().contains("plan"))
                && [
                    "source",
                    "raw_text",
                    "native_label_receipt_sha256",
                    "occurrence_path",
                ]
                .iter()
                .all(|k| title[*k] == source_title[*k])
            {
                result.push((scope, title));
            }
        }
    }
    Some(result)
}

fn registered_span_column_title(scope: &Value) -> Option<&Value> {
    let comparison = &scope["comparison"];
    // An adjacent partial grid with the same title is not the complete
    // registered member plan. A whole grid must have actual unique alignment.
    let expected_axes = comparison["reference_distinct_axes"]
        .as_array()?
        .iter()
        .map(Value::as_u64)
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .sum::<u64>();
    if !comparison["nominal_mapping"].is_object()
        || comparison["ambiguous_or_reflected"] != false
        || comparison["best_alignment_count"] != 1
        || comparison["target_distinct_axes"] != comparison["reference_distinct_axes"]
        || comparison["best_distinct_axis_match_count"].as_u64() != Some(expected_axes)
    {
        return None;
    }
    let mut titles = scope["title_candidates"]
        .as_array()?
        .iter()
        .filter(|t| foundation_to_roof_column_title(t["raw_text"].as_str().unwrap_or("")));
    let title = titles.next()?;
    titles.next().is_none().then_some(title)
}

/// A real plan title is not an axis-origin note containing the word "plan".
fn vertical_plan_title<'a>(scope: &'a Value, key: &str) -> Option<&'a Value> {
    let titles = scope["title_candidates"].as_array()?;
    let eligible = titles
        .iter()
        .filter(|t| {
            let raw = t["raw_text"].as_str().unwrap_or("");
            let l = raw.to_ascii_lowercase();
            let role = raw.contains("\u{7ed3}\u{6784}")
                || raw.contains("\u{67f1}")
                || raw.contains("\u{5899}")
                || l.contains("structur")
                || l.contains("column")
                || l.contains("wall");
            let plan = raw.contains("\u{5e73}\u{9762}") || l.contains("plan");
            role && plan
                && !foundation_to_roof_column_title(raw)
                && !raw.contains("\u{539f}\u{70b9}")
                && !l.contains("origin")
                && !l.contains("detail")
                && !l.contains("section")
                && !raw.contains("\u{5256}\u{9762}")
                && !raw.contains("\u{8be6}\u{56fe}")
                && !raw.contains("\u{697c}\u{68af}")
        })
        .collect::<Vec<_>>();
    let distance = eligible
        .iter()
        .filter_map(|t| t["distance_to_grid_bounds_m"].as_f64())
        .min_by(f64::total_cmp)?;
    let nearest = eligible
        .into_iter()
        .filter(|t| t["distance_to_grid_bounds_m"].as_f64() == Some(distance))
        .collect::<Vec<_>>();
    let matches = |raw: &str| {
        crate::dxf_case_input::actual_plan_title_matches(raw, key)
            || key == "roof"
                && (raw.contains("\u{5c4b}\u{9762}")
                    || raw.contains("\u{5c4b}\u{9876}")
                    || raw.to_ascii_lowercase().contains("roof"))
    };
    nearest
        .iter()
        .all(|t| matches(t["raw_text"].as_str().unwrap_or("")))
        .then(|| nearest[0])
}
fn explicit_column_plan(scope: &Value) -> bool {
    scope["title_candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|t| {
            let raw = t["raw_text"].as_str().unwrap_or("");
            let l = raw.to_ascii_lowercase();
            (raw.contains("\u{67f1}") && raw.contains("\u{5e73}\u{9762}")
                || l.contains("column") && l.contains("plan"))
                && !raw.contains("\u{539f}\u{70b9}")
                && !l.contains("origin")
        })
}
fn source_xy(v: &Value) -> Option<[f64; 2]> {
    let p = if v.is_array() {
        [v[0].as_f64()?, v[1].as_f64()?]
    } else {
        [v["x"].as_f64()?, v["y"].as_f64()?]
    };
    p.iter().all(|x| x.is_finite()).then_some(p)
}
fn scope_bounds(s: &Value) -> Option<[f64; 4]> {
    let b = &s["grid_bounds_xy_m"];
    Some([
        b[0].as_f64()?,
        b[1].as_f64()?,
        b[2].as_f64()?,
        b[3].as_f64()?,
    ])
}
fn within(p: [f64; 2], b: [f64; 4]) -> bool {
    p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3]
}
fn nominal_mm(n: f64) -> Option<i64> {
    let q = n * 1000.;
    let r = q.round();
    (q.is_finite() && r.abs() <= 1e9 && (q - r).abs() <= 0.5).then_some(r as i64)
}
type RectMm = [[i64; 2]; 2];
#[derive(Clone)]
struct SourceColumnMark {
    rect: RectMm,
    center: [f64; 2],
    type_mark: String,
    evidence: Value,
}
fn actual_column_rect(row: &Value) -> Option<([[f64; 2]; 2], Vec<[f64; 2]>)> {
    if row["semantic_candidates"] != json!(["column"])
        || row["geometry_basis"] != "closed_planar_native_line_profile"
    {
        return None;
    }
    let segments = row["actual_native_segments"].as_array()?;
    if segments.len() != 4 || row["all_record_segments_seen"] != true {
        return None;
    }
    let mut vertices = Vec::<[f64; 2]>::new();
    let mut edges = Vec::new();
    for s in segments {
        let c = &s["curve"];
        if c["kind"] != "line" {
            return None;
        }
        let a = source_xy(&c["start"])?;
        let b = source_xy(&c["end"])?;
        if (a[0] == b[0]) == (a[1] == b[1]) {
            return None;
        }
        let mut ids = [0; 2];
        for (i, p) in [a, b].into_iter().enumerate() {
            ids[i] = vertices.iter().position(|v| *v == p).unwrap_or_else(|| {
                vertices.push(p);
                vertices.len() - 1
            });
        }
        edges.push(ids);
    }
    if vertices.len() != 4 || (0..4).any(|i| edges.iter().filter(|e| e.contains(&i)).count() != 2) {
        return None;
    }
    let mut lo = vertices[0];
    let mut hi = lo;
    for p in &vertices {
        for a in 0..2 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    if lo[0] >= hi[0]
        || lo[1] >= hi[1]
        || vertices
            .iter()
            .any(|p| (p[0] != lo[0] && p[0] != hi[0]) || (p[1] != lo[1] && p[1] != hi[1]))
    {
        return None;
    }
    Some(([lo, hi], vertices))
}
fn map_column_rect(points: &[[f64; 2]], scope: &Value) -> Option<RectMm> {
    let m = &scope["comparison"]["nominal_mapping"];
    let matrix: [[f64; 2]; 2] = serde_json::from_value(m["linear_matrix"].clone()).ok()?;
    let translate = source_xy(&m["translation_m"])?;
    let mut pts = std::collections::BTreeSet::new();
    for p in points {
        pts.insert([
            nominal_mm(matrix[0][0] * p[0] + matrix[0][1] * p[1] + translate[0])?,
            nominal_mm(matrix[1][0] * p[0] + matrix[1][1] * p[1] + translate[1])?,
        ]);
    }
    if pts.len() != 4 {
        return None;
    }
    let mut lo = [i64::MAX; 2];
    let mut hi = [i64::MIN; 2];
    for p in &pts {
        for a in 0..2 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    if lo[0] >= hi[0]
        || lo[1] >= hi[1]
        || pts
            .iter()
            .any(|p| (p[0] != lo[0] && p[0] != hi[0]) || (p[1] != lo[1] && p[1] != hi[1]))
    {
        return None;
    }
    Some([lo, hi])
}
fn source_column_marks(
    inv: &Value,
    scope: &Value,
    catalog: &BTreeMap<String, [i64; 2]>,
) -> Vec<SourceColumnMark> {
    let Some(bounds) = scope_bounds(scope) else {
        return vec![];
    };
    let unit = inv["units"]["metres_per_source_unit"]
        .as_f64()
        .unwrap_or(0.);
    if unit <= 0. {
        return vec![];
    }
    let mark=regex::Regex::new(r"(?i)^\s*([a-z][a-z0-9-]*[0-9][a-z0-9-]*)(?:\s+(\d+(?:\.\d+)?)\s*[x\u{00d7}*]\s*(\d+(?:\.\d+)?))?\s*$").unwrap();
    let candidates = inv["semantic_records"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let ([lo, hi], pts) = actual_column_rect(row)?;
            if !within(lo, bounds) || !within(hi, bounds) {
                return None;
            }
            let center = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
            Some((
                row,
                map_column_rect(&pts, scope)?,
                center,
                [hi[0] - lo[0], hi[1] - lo[1]],
            ))
        })
        .collect::<Vec<_>>();
    let mut found = BTreeMap::<RectMm, Vec<SourceColumnMark>>::new();
    for label in inv["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let r = &label["native_row"];
        let Some(text) = r["display_text"].as_str() else {
            continue;
        };
        let Some(c) = mark.captures(text) else {
            continue;
        };
        let Some(anchor) = source_xy(&r["nominal_world_anchor_metres"]) else {
            continue;
        };
        if !within(anchor, bounds) {
            continue;
        }
        let ty = c[1].to_ascii_uppercase();
        let Some(section) = catalog.get(&ty) else {
            continue;
        };
        let dims = [section[0] as f64 / 1000., section[1] as f64 / 1000.];
        // A bare repeated type mark is valid only because the actual same
        // source schedule declares that type and section. An explicit local
        // section contradicting the schedule is not silently ignored.
        if let (Some(a), Some(b)) = (c.get(2), c.get(3)) {
            let (Ok(a), Ok(b)) = (a.as_str().parse::<f64>(), b.as_str().parse::<f64>()) else {
                continue;
            };
            let actual = [a * unit, b * unit];
            let eq = |v: f64, w: f64| (v - w).abs() <= 0.0005;
            if !(eq(actual[0], dims[0]) && eq(actual[1], dims[1])
                || eq(actual[0], dims[1]) && eq(actual[1], dims[0]))
            {
                continue;
            }
        }
        let mut hits = candidates
            .iter()
            .filter_map(|(row, rect, center, size)| {
                let eq = |v: f64, w: f64| (v - w).abs() <= 0.0005;
                if !(eq(dims[0], size[0]) && eq(dims[1], size[1])
                    || eq(dims[1], size[0]) && eq(dims[0], size[1]))
                {
                    return None;
                }
                let d = (anchor[0] - center[0]).hypot(anchor[1] - center[1]);
                // Label must be local to its actual cross section, not merely
                // nearest among a whole distant drawing.
                (d <= size[0].hypot(size[1])).then_some((d, row, rect, center))
            })
            .collect::<Vec<_>>();
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((d, row, rect, center)) = hits.first() {
            if hits.get(1).is_some_and(|n| (n.0 - d).abs() <= 0.0005) {
                continue;
            }
            let ty = c[1].to_ascii_uppercase();
            found.entry(**rect).or_default().push(SourceColumnMark{rect:**rect,center:**center,type_mark:ty.clone(),evidence:json!({"type_mark":ty,"actual_schedule_section_mm":section,"actual_local_label_declares_section":c.get(2).is_some(),"source_record_reference":row["source_record_reference"],"actual_source_label":label,"actual_label_offset_m":[anchor[0]-center[0],anchor[1]-center[1]],"nominal_world_rect_mm":rect})});
        }
    }
    found
        .into_values()
        .filter_map(|mut v| (v.len() == 1).then(|| v.pop().unwrap()))
        .collect()
}
#[derive(Clone)]
struct MemberSpan {
    type_mark: Option<String>,
    section_mm: Option<[i64; 2]>,
    repeat_level: Option<String>,
    lower: i64,
    upper: i64,
    label: Value,
    cancel_axis_pair: Option<[String; 2]>,
}
fn actual_member_spans(inv: &Value, scope: &Value, table: &Value) -> Vec<MemberSpan> {
    let Some(bounds) = scope_bounds(scope) else {
        return vec![];
    };
    let units = table["actual_tables"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["table_role"] == "structural_elevation")
        .filter_map(|v| v["source_unit_to_metres"].as_f64().map(f64::to_bits))
        .collect::<std::collections::BTreeSet<_>>();
    let unit = (units.len() == 1).then(|| f64::from_bits(*units.iter().next().unwrap()));
    let range=regex::Regex::new(r"(?i)([+-]?\d+(?:\.\d+)?)\s*(?:~|\u{ff5e}|\u{81f3}|\u{2014}|to)\s*([+-]?\d+(?:\.\d+)?)(?:\s*(mm|m)\b)?").unwrap();
    let ty = regex::Regex::new(
        r"(?i)^\s*([a-z][a-z0-9-]*[0-9][a-z0-9-]*)\s+(\d+(?:\.\d+)?)\s*[x\u{00d7}*]\s*(\d+(?:\.\d+)?)",
    )
    .unwrap();
    let floor=regex::Regex::new(r"(?i)([\u{4e00}\u{4e8c}\u{4e09}\u{56db}\u{4e94}\u{516d}\u{4e03}\u{516b}\u{4e5d}\u{5341}0-9]+\u{5c42}|first|second|third|fourth|fifth|[0-9]+(?:st|nd|rd|th))").unwrap();
    let cancel = regex::Regex::new(
        r"(?i)([a-z0-9]+)\s*/\s*([a-z0-9]+)\s*(?:\u{53d6}\u{6d88}|omitted|cancelled|canceled)",
    )
    .unwrap();
    inv["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|label| {
            let r = &label["native_row"];
            let text = r["display_text"].as_str()?;
            let anchor = source_xy(&r["nominal_world_anchor_metres"])?;
            if !within(anchor, bounds) {
                return None;
            }
            let lower = text.to_ascii_lowercase();
            let c = range.captures(text)?;
            let scale = c
                .get(3)
                .map(|u| {
                    if u.as_str().eq_ignore_ascii_case("mm") {
                        0.001
                    } else {
                        1.
                    }
                })
                .or(unit)?;
            let lo = nominal_mm(c[1].parse::<f64>().ok()? * scale)?;
            let hi = nominal_mm(c[2].parse::<f64>().ok()? * scale)?;
            if hi <= lo {
                return None;
            }
            let explicit = text.contains("\u{7ed3}\u{6784}\u{6807}\u{9ad8}")
                || lower.contains("structural elevation");
            let repeat = text.contains("\u{67f1}\u{540c}\u{8f74}")
                || lower.contains("column")
                    && (lower.contains("same axes") || lower.contains("same axis"));
            let type_mark = if explicit {
                ty.captures(text).map(|c| c[1].to_ascii_uppercase())
            } else {
                None
            };
            let section_mm = if explicit {
                ty.captures(text).and_then(|c| {
                    let unit = inv["units"]["metres_per_source_unit"].as_f64()?;
                    let mut s = [
                        nominal_mm(c[2].parse::<f64>().ok()? * unit)?,
                        nominal_mm(c[3].parse::<f64>().ok()? * unit)?,
                    ];
                    s.sort();
                    (s[0] > 0).then_some(s)
                })
            } else {
                None
            };
            let repeat_level = if repeat {
                floor
                    .captures(text)
                    .and_then(|m| crate::dxf_case_input::plan_level_key(&m[1]))
            } else {
                None
            };
            if type_mark.is_none() && repeat_level.is_none() {
                return None;
            }
            Some(MemberSpan {
                type_mark,
                section_mm,
                repeat_level,
                lower: lo,
                upper: hi,
                label: label.clone(),
                cancel_axis_pair: cancel
                    .captures(text)
                    .map(|c| [c[1].to_ascii_uppercase(), c[2].to_ascii_uppercase()]),
            })
        })
        .collect()
}
/// Verify an omitted repeated column is at the actual named-axis crossing.
fn omitted_axis_witness(
    inv: &Value,
    scope: &Value,
    center: [f64; 2],
    pair: &[String; 2],
) -> Option<Value> {
    let mut evidence = Vec::new();
    for name in pair {
        let groups = scope["located_axis_labels"].as_array()?;
        let group = groups.iter().find(|r| {
            r["label"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(name))
        })?;
        let mut hits = Vec::new();
        for o in group["occurrences"].as_array()? {
            let ar = &o["source"]["axis_source_reference"];
            let row = inv["semantic_records"]
                .as_array()?
                .iter()
                .find(|r| r["source_record_reference"]["record"] == ar["record"])?;
            let s = row["actual_native_segments"]
                .as_array()?
                .iter()
                .find(|s| s["segment"] == ar["segment"])?;
            let a = source_xy(&s["curve"]["start"])?;
            let b = source_xy(&s["curve"]["end"])?;
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let d = dx.hypot(dy);
            if d > 0. && ((center[0] - a[0]) * dy - (center[1] - a[1]) * dx).abs() / d <= 0.0005 {
                hits.push(o.clone());
            }
        }
        if hits.is_empty() {
            return None;
        }
        evidence.push(json!({"axis_name":name,"actual_label_axis_evidence":hits}));
    }
    Some(json!({"actual_source_column_center_m":center,"axes":evidence}))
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
    let structural: crate::dxf_sheet_registration::InventoryPin = serde_json::from_value(
        prior["inventory_pins"]
            .as_array()
            .and_then(|rows| rows.iter().find(|r| r["source_id"] == "structural"))
            .ok_or_else(|| bad("structural inventory pin"))?
            .clone(),
    )
    .map_err(|_| bad("structural inventory fields"))?;
    let inv = crate::dxf_sheet_registration::load_inventory(
        &structural,
        &req.native,
        &req.native_sha256,
    )?;
    let available = mappings
        .iter()
        .filter(|s| {
            s["source_id"] == "structural" && s["comparison"]["nominal_mapping"].is_object()
        })
        .collect::<Vec<_>>();
    let (named_span_table, named_span_notices) = derive_named_member_span_table(table, &available);
    let named_intervals_added = &named_span_table != table;
    let table = &named_span_table;
    let schedules = available
        .iter()
        .filter(|s| explicit_column_plan(s))
        .filter_map(|s| {
            let spans = actual_member_spans(&inv, s, table);
            (!spans.is_empty()).then_some((*s, spans))
        })
        .collect::<Vec<_>>();
    let mut sections = BTreeMap::<String, std::collections::BTreeSet<[i64; 2]>>::new();
    for (_, spans) in &schedules {
        for span in spans {
            if let (Some(ty), Some(size)) = (&span.type_mark, span.section_mm) {
                sections.entry(ty.clone()).or_default().insert(size);
            }
        }
    }
    let catalog = sections
        .into_iter()
        .filter_map(|(ty, values)| {
            (values.len() == 1).then(|| (ty, *values.iter().next().unwrap()))
        })
        .collect::<BTreeMap<_, _>>();
    let marks = available
        .iter()
        .map(|s| {
            (
                s["sheet_grid_candidate_id"]
                    .as_str()
                    .unwrap_or("")
                    .to_owned(),
                source_column_marks(&inv, s, &catalog),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let mut derived_table = table.clone();
    let mut member_rows = Vec::new();
    let mut evidence = Vec::new();
    let mut selections = Vec::new();
    let long_span = foundation_roof_span(table);
    let span_plans = available
        .iter()
        .filter_map(|s| registered_span_column_title(s).map(|title| (*s, title)))
        .collect::<Vec<_>>();
    for interval in table["consensus_interval_rows"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(key) = interval["interval_key"].as_str() else {
            continue;
        };
        let direct = available
            .iter()
            .filter_map(|s| vertical_plan_title(s, key).map(|t| (*s, t)))
            .collect::<Vec<_>>();
        let direct_column = direct
            .iter()
            .copied()
            .filter(|(_, title)| {
                let raw = title["raw_text"].as_str().unwrap_or("");
                raw.contains("柱") || raw.to_ascii_lowercase().contains("column")
            })
            .collect::<Vec<_>>();
        let within_span = long_span.is_some_and(|(lo, hi)| {
            interval["state"] == "consistent_source_structural_interval"
                && interval["lower_elevation_m"]
                    .as_f64()
                    .is_some_and(|z| z >= lo && z < hi)
                && interval["upper_elevation_m"]
                    .as_f64()
                    .is_some_and(|z| z <= hi)
        });
        let title_bound = title_bound_column_interval(interval, table, &available);
        let title_scoped = title_bound.is_some();
        let span_scoped =
            !title_scoped && within_span && !span_plans.is_empty() && direct_column.is_empty();
        let matching = if let Some(matching) = title_bound {
            matching
        } else if !direct_column.is_empty() {
            direct_column
        } else if span_scoped {
            span_plans.clone()
        } else {
            direct
        };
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
            "candidate_count":matching.len(),"candidate_scope_ids":matching.iter().map(|(s,_)|&s["sheet_grid_candidate_id"]).collect::<Vec<_>>(),
            "owner_finished_elevation_evidence":owners,"state":"unresolved"});
        if title_scoped {
            decision["actual_direct_title_member_span"] = json!({
                "basis":"source_table_actual_column_title_reference_and_registered_scope",
                "source_interval_key":key,
                "actual_source_interval_rows":interval["actual_source_interval_rows"]
            });
        }
        if span_scoped {
            decision["actual_dedicated_column_coverage"] = json!({
                "basis":"registered_whole_grid_foundation_to_roof_column_plan_and_source_table",
                "source_span_elevation_m":long_span,
                "coverage_end_is_exclusive_lower_interval":true,
                "candidate_scope_ids":span_plans.iter().map(|(s,_)| &s["sheet_grid_candidate_id"]).collect::<Vec<_>>()
            });
        }
        // Above an explicitly scoped whole column plan, a generic floor/roof
        // slab plan cannot invent further vertical column coverage. A direct
        // dedicated column override may still independently supply it.
        let beyond_span = long_span.is_some()
            && !span_plans.is_empty()
            && !within_span
            && matching.iter().all(|(s, _)| !explicit_column_plan(s));

        if let [(scope, title)] = matching.as_slice() {
            if interval["state"] == "consistent_source_structural_interval"
                && owner_levels.len() <= 1
            {
                let Some(lower) = interval["lower_elevation_m"].as_f64() else {
                    evidence.push(decision);
                    continue;
                };
                let Some(lo) = nominal_mm(lower) else {
                    evidence.push(decision);
                    continue;
                };
                let Some(upper) = interval["upper_elevation_m"].as_f64().and_then(nominal_mm)
                else {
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
                let level_key = interval["upper_level_key"].as_str().unwrap_or("");
                let upper_plans = available
                    .iter()
                    .filter_map(|s| vertical_plan_title(s, level_key).map(|t| (*s, t)))
                    .collect::<Vec<_>>();
                let lower_marks = marks
                    .get(scope["sheet_grid_candidate_id"].as_str().unwrap_or(""))
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let mut selected_members = Vec::new();
                let mut pending_member_rows = Vec::new();
                // True actual member spans take precedence over the storey
                // table (which may describe slab top rather than column top).
                for (schedule, spans) in schedules.iter().filter(|_| !title_scoped) {
                    let detail_marks = marks
                        .get(schedule["sheet_grid_candidate_id"].as_str().unwrap_or(""))
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    let types = spans
                        .iter()
                        .filter_map(|s| s.type_mark.as_deref())
                        .collect::<std::collections::BTreeSet<_>>();
                    for span in spans.iter().filter(|s| s.lower == lo && s.upper <= upper) {
                        let Some(ty) = span.type_mark.as_deref().or_else(|| {
                            (span.repeat_level.as_deref() == Some(key) && types.len() == 1)
                                .then(|| *types.iter().next().unwrap())
                        }) else {
                            continue;
                        };
                        let typed = |rows: &[SourceColumnMark]| {
                            rows.iter()
                                .filter(|r| r.type_mark == ty)
                                .map(|r| r.rect)
                                .collect::<std::collections::BTreeSet<_>>()
                        };
                        let detail_set = typed(detail_marks);
                        let lower_set = typed(lower_marks);
                        if detail_set.is_empty() || detail_set != lower_set {
                            continue;
                        }
                        let mut active = *scope;
                        let mut members = lower_marks
                            .iter()
                            .filter(|r| r.type_mark == ty)
                            .cloned()
                            .collect::<Vec<_>>();
                        let mut cancel_witness = Value::Null;
                        let mut upper_refs = Value::Null;
                        if span.repeat_level.is_some() {
                            let [(up, up_title)] = upper_plans.as_slice() else {
                                continue;
                            };
                            let up_marks = marks
                                .get(up["sheet_grid_candidate_id"].as_str().unwrap_or(""))
                                .map(Vec::as_slice)
                                .unwrap_or(&[]);
                            let up_set = typed(up_marks);
                            if up_set.is_empty() || !up_set.is_subset(&lower_set) {
                                continue;
                            }
                            let removed =
                                lower_set.difference(&up_set).copied().collect::<Vec<_>>();
                            if let Some(pair) = &span.cancel_axis_pair {
                                let [missing] = removed.as_slice() else {
                                    continue;
                                };
                                let Some(row) = detail_marks
                                    .iter()
                                    .find(|r| r.rect == *missing && r.type_mark == ty)
                                else {
                                    continue;
                                };
                                let Some(actual_scope) = inv["sheet_grid_scopes"]
                                    ["sheet_grid_candidates"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .find(|v| {
                                        v["sheet_grid_candidate_id"]
                                            == schedule["sheet_grid_candidate_id"]
                                    })
                                else {
                                    continue;
                                };
                                let Some(witness) =
                                    omitted_axis_witness(&inv, actual_scope, row.center, pair)
                                else {
                                    continue;
                                };
                                cancel_witness = json!({"actual_omitted_member":row.evidence,"actual_named_axis_crossing":witness});
                            } else if !removed.is_empty() {
                                continue;
                            }
                            active = *up;
                            members = up_marks
                                .iter()
                                .filter(|r| r.type_mark == ty)
                                .cloned()
                                .collect();
                            upper_refs = json!({"actual_upper_plan_title":up_title,"actual_upper_scope_id":up["sheet_grid_candidate_id"]});
                        }
                        if members.is_empty() {
                            continue;
                        }
                        let member_id = format!("member_span_{}_{}", key, selected_members.len());
                        let lower_key = format!("{member_id}_lower");
                        let upper_key = format!("{member_id}_upper");
                        let evidence = json!({"basis":"actual_source_column_type_and_explicit_member_endpoint_span","type_mark":ty,"actual_schedule_scope_id":schedule["sheet_grid_candidate_id"],"actual_schedule_title_candidates":schedule["title_candidates"],
                            "actual_member_span_label":span.label,"actual_joint_source_notes":inv["native_label_evidence"]["labels"].as_array().into_iter().flatten().filter(|l|{let r=&l["native_row"];let t=r["display_text"].as_str().unwrap_or("");source_xy(&r["nominal_world_anchor_metres"]).zip(scope_bounds(schedule)).is_some_and(|(p,b)|within(p,b))&&(t.contains("\u{67f1}\u{9876}")||t.to_ascii_lowercase().contains("column top"))}).collect::<Vec<_>>(),"actual_lower_plan_scope_id":scope["sheet_grid_candidate_id"],"actual_lower_plan_title":title,"actual_schedule_members":detail_marks.iter().filter(|r|r.type_mark==ty).map(|r|&r.evidence).collect::<Vec<_>>(),
                            "actual_lower_plan_members":lower_marks.iter().filter(|r|r.type_mark==ty).map(|r|&r.evidence).collect::<Vec<_>>(),"actual_active_plan_members":members.iter().map(|r|&r.evidence).collect::<Vec<_>>(),"actual_upper_plan_evidence":upper_refs,"actual_cancelled_member_evidence":cancel_witness,
                            "member_lower_mm":span.lower,"member_upper_mm":span.upper,"structural_storey_table_upper_mm":upper,"finished_floor_equivalence_assumed":false,"measurement_verified":false,"structural_contact_verified":false});
                        // The existing typed level binding gives actual endpoint
                        // authority precedence over generic local height text.
                        // Never modify the retained original storey table.
                        for (k, z, role) in [
                            (&lower_key, span.lower, "column_member_lower"),
                            (&upper_key, span.upper, "column_member_upper"),
                        ] {
                            pending_member_rows.push(json!({"table_role":"structural_elevation","level_key":k,"state":"consistent_source_table_elevation","nominal_elevation_m":z as f64/1000.0,"independent_source_table_rows":1,
                                "actual_source_rows":[{"datum_role":role,"nominal_elevation_m":z as f64/1000.0,"actual_member_source_span_evidence":evidence}]}));
                        }
                        let sel = json!({"source_id":"structural","sheet_grid_candidate_id":active["sheet_grid_candidate_id"],"owner_nominal_level_m":elevation,"nominal_level_basis":basis,
                            "logical_level_instance":format!("interval_{key}"),"allowed_classes":["column"],"nominal_component_regions_mm":members.iter().map(|r|r.rect).collect::<Vec<_>>(),
                            "vertical_level_binding":{"mode":"span_structure_levels","lower_level_key":lower_key,"upper_level_key":upper_key}});
                        selected_members
                            .push(json!({"selection":sel,"actual_member_span_evidence":evidence}));
                    }
                }
                // Independent schedules competing for the same source interval
                // are not automatically resolved. Keep a single actual span if
                // independently scoped and unambiguous.
                if selected_members.len() == 1 {
                    member_rows.extend(pending_member_rows);
                    selections.push(selected_members[0]["selection"].clone());
                    decision["actual_column_member_selection"] = selected_members[0].clone();
                } else if !selected_members.is_empty() {
                    decision["competing_member_span_candidates"] = json!(selected_members);
                }
                let has_explicit_member_evidence = !schedules.is_empty() && !title_scoped;
                let suppress_generic_columns = beyond_span;
                let sel = json!({"source_id":"structural","sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],
                    "owner_nominal_level_m":elevation,"nominal_level_basis":basis,"logical_level_instance":format!("interval_{key}"),
                    "allowed_classes":if title_scoped {if title["raw_text"].as_str().is_some_and(|raw| raw.contains("墙柱") || raw.to_ascii_lowercase().contains("wall and column")) {json!(["column","wall"])}else{json!(["column"])}}else if has_explicit_member_evidence || suppress_generic_columns{json!(["wall"])}else{json!(["column","wall"])},
                    "vertical_level_binding":{"mode":"span_structure_levels","lower_level_key":interval["lower_level_key"],"upper_level_key":interval["upper_level_key"]}});
                selections.push(sel.clone());
                decision["state"] = json!("source_span_selection_ready");
                decision["selection"] = sel;
                decision["primary_actual_title"] = (*title).clone();
                decision["basis"] = json!(if title_scoped {
                    "actual_registered_column_title_and_source_span"
                } else if span_scoped {
                    "actual_dedicated_column_span_and_registered_source_table"
                } else {
                    "actual_structural_plan_role_and_source_interval"
                });
                if suppress_generic_columns {
                    decision["column_coverage_state"] =
                        json!("outside_explicit_dedicated_member_span_no_generic_column");
                }
                decision["column_member_top_state"] = json!(if selected_members.len() == 1 {
                    "actual_member_endpoints_bound"
                } else if suppress_generic_columns {
                    "outside_explicit_dedicated_member_span_no_generic_column"
                } else if has_explicit_member_evidence {
                    "explicit_member_evidence_unresolved_no_floor_fallback"
                } else {
                    "adjustable_nominal_storey_span_member_top_unverified"
                });
                if !has_explicit_member_evidence && !suppress_generic_columns {
                    decision["column_nominal_assumption"] = json!({"adjustable":true,"member_top_verified":false,"structural_contact_verified":false,"basis":"isolated nominal concept spans a source storey interval; no claimed slab underside or support contact"});
                }
            }
        }
        evidence.push(decision);
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh multi-interval case output"))?;
    let (active_table, active_table_pin) = if member_rows.is_empty() && !named_intervals_added {
        (req.level_table.clone(), req.level_table_sha256.clone())
    } else {
        derived_table["basis"]=json!("retained source storey schedule and explicit actual column member endpoint spans (not storey top equivalence)");
        derived_table["retained_original_level_table_sha256"] = json!(req.level_table_sha256);
        derived_table["consensus_level_rows"]
            .as_array_mut()
            .ok_or_else(|| bad("actual level rows"))?
            .extend(member_rows);
        let path = req.out.join("member-endpoint-level-tables.json");
        save(&path, &derived_table)?;
        let pin = digest_file(&path, u64::MAX)?;
        (path, pin)
    };
    let mut result = json!({"schema":"tomoai.dxf-case-vertical-draft/1","state":if selections.is_empty(){"source_vertical_scope_unresolved"}else{"source_span_selections_ready"},
        "source_selections":evidence,"selected_interval_count":evidence.iter().filter(|d|d["state"]=="source_span_selection_ready").count(),"source_interval_count":table["consensus_interval_rows"].as_array().map(Vec::len),
        "scope":"source vertical spans only; nonvertical components not attempted","registration_result_sha256":req.registration_result_sha256,
        "level_table_sha256":req.level_table_sha256,"active_member_endpoint_level_table_sha256":active_table_pin,"native_geometry_written":false,"provider_calls":0,"physical_registration_verified":false,"ifc_export_performed":false});
    if !named_span_notices.is_empty() {
        result["unresolved_named_member_boundaries"] = json!(named_span_notices);
    }
    if !selections.is_empty() {
        let draft_req = json!({"schema":"tomoai.dxf-component-draft-request/1","native":req.native,
            "native_sha256":req.native_sha256,"out":req.out.join("draft"),"sources":[],"vertical_rules":{},
            "allow_isolated_draft":true,"allow_nominal_band_end_closure":false,"join_overlapping_material":true,
            "nominal_quantization_max_residual_mm":0.5,
            "scoped_registration":{"registration":reg_path,"registration_sha256":reg_result["registration_sha256"],
                "inventories":prior["inventory_pins"],"level_table_receipt":{"path":active_table,"sha256":active_table_pin},"selections":selections}});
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
#[cfg(test)]
mod vertical_member_tests {
    use super::*;
    #[test]
    fn actual_plan_roles_ignore_origin_and_bind_roof() {
        let s = json!({"title_candidates":[{"raw_text":"1/A Plan origin","distance_to_grid_bounds_m":0.0},{"raw_text":"FIRST FLOOR COLUMN PLAN","distance_to_grid_bounds_m":0.8}]});
        assert_eq!(
            vertical_plan_title(&s, "floor_1").unwrap()["raw_text"],
            "FIRST FLOOR COLUMN PLAN"
        );
        assert!(vertical_plan_title(&s, "floor_2").is_none());
        let roof = json!({"title_candidates":[{"raw_text":"Roof structural plan","distance_to_grid_bounds_m":0.5}]});
        assert!(vertical_plan_title(&roof, "roof").is_some());
    }

    #[test]
    #[ignore = "requires retained actual source-only named structural member title scopes"]
    fn actual_retained_named_member_span_plan() {
        let result = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_MEMBER_CASE_RESULT").unwrap());
        let table = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_MEMBER_LEVEL_TABLE").unwrap());
        let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_MEMBER_OUT").unwrap());
        let result_sha = digest_file(&result, u64::MAX).unwrap();
        let table_sha = digest_file(&table, u64::MAX).unwrap();
        let original = read_json(&table).unwrap();
        let answer=run_case_vertical_draft(&raw(&json!({"registration_result":result,"registration_result_sha256":result_sha,
            "case_result":result,"case_result_sha256":result_sha,"level_table":table,"level_table_sha256":table_sha,
            "native":native,"native_sha256":digest_file(&native,u64::MAX).unwrap(),"out":out,
            "allow_isolated_draft":true,"all_source_intervals":true,"plan_only":true})).unwrap()).unwrap();
        assert_eq!(answer["native_geometry_written"], false);
        let derived = read_json(&out.join("member-endpoint-level-tables.json")).unwrap();
        assert_eq!(derived["retained_original_level_table_sha256"], table_sha);
        let mut selected = 0;
        for row in answer["source_selections"].as_array().unwrap() {
            if row["basis"] != "actual_registered_column_title_and_source_span" {
                continue;
            }
            let interval = &row["source_interval"];
            let raw = &interval["actual_source_interval_rows"][0];
            if raw["nominal_source_basis"]
                != "actual_registered_named_member_title_consensus_structural_endpoints"
            {
                continue;
            }
            selected += 1;
            assert_eq!(row["candidate_count"], 1);
            assert_eq!(
                raw["source_scope_id"],
                row["selection"]["sheet_grid_candidate_id"]
            );
            for k in ["actual_lower_named_level", "actual_upper_named_level"] {
                assert!(original["consensus_level_rows"]
                    .as_array()
                    .unwrap()
                    .contains(&raw[k]));
            }
        }
        assert!(selected > 0);
        for notice in answer["unresolved_named_member_boundaries"]
            .as_array()
            .unwrap()
        {
            assert_eq!(
                notice["reason"],
                "sloped_terminal_member_boundary_requires_local_source_geometry"
            );
            assert!(original["consensus_level_rows"]
                .as_array()
                .unwrap()
                .contains(&notice["actual_terminal_level"]));
        }
        assert_eq!(digest_file(&table, u64::MAX).unwrap(), table_sha);
        assert_eq!(digest_file(&result, u64::MAX).unwrap(), result_sha);
    }

    #[test]
    #[ignore = "requires retained actual source-only title-bound column interval table"]
    fn actual_retained_title_bound_column_interval_plan() {
        let result = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_MEMBER_CASE_RESULT").unwrap());
        let table = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_MEMBER_LEVEL_TABLE").unwrap());
        let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_MEMBER_OUT").unwrap());
        let result_sha = digest_file(&result, u64::MAX).unwrap();
        let table_sha = digest_file(&table, u64::MAX).unwrap();
        let original = read_json(&table).unwrap();
        let expected = original["explicit_column_title_span_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["state"] == "explicit_source_column_span_candidate")
            .map(|r| {
                (
                    r["interval_key"].as_str().unwrap().to_owned(),
                    r["source_scope_id"].clone(),
                )
            })
            .collect::<BTreeMap<_, _>>();
        assert!(!expected.is_empty());
        let answer=run_case_vertical_draft(&raw(&json!({"registration_result":result,"registration_result_sha256":result_sha,
            "case_result":result,"case_result_sha256":result_sha,"level_table":table,"level_table_sha256":table_sha,
            "native":native,"native_sha256":digest_file(&native,u64::MAX).unwrap(),"out":out,
            "allow_isolated_draft":true,"all_source_intervals":true,"plan_only":true})).unwrap()).unwrap();
        assert_eq!(answer["native_geometry_written"], false);
        let actual = answer["source_selections"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["basis"] == "actual_registered_column_title_and_source_span")
            .map(|v| {
                assert_eq!(v["candidate_count"], 1);
                assert_eq!(v["selection"]["allowed_classes"], json!(["column"]));
                (
                    v["source_interval_key"].as_str().unwrap().to_owned(),
                    v["selection"]["sheet_grid_candidate_id"].clone(),
                )
            })
            .collect::<BTreeMap<_, _>>();
        assert_eq!(actual, expected);
        assert_eq!(digest_file(&table, u64::MAX).unwrap(), table_sha);
        assert_eq!(digest_file(&result, u64::MAX).unwrap(), result_sha);
    }

    #[test]
    #[ignore = "requires retained source-only case with registered dedicated column span"]
    fn actual_retained_dedicated_column_coverage_plan() {
        let result = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_MEMBER_CASE_RESULT").unwrap());
        let table = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_MEMBER_LEVEL_TABLE").unwrap());
        let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_MEMBER_OUT").unwrap());
        let result_sha = digest_file(&result, u64::MAX).unwrap();
        let table_sha = digest_file(&table, u64::MAX).unwrap();
        let original = read_json(&table).unwrap();
        let (lo, hi) =
            foundation_roof_span(&original).expect("actual independently labelled endpoints");
        let expected = original["consensus_interval_rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| {
                row["state"] == "consistent_source_structural_interval"
                    && row["lower_elevation_m"]
                        .as_f64()
                        .is_some_and(|z| z >= lo && z < hi)
                    && row["upper_elevation_m"].as_f64().is_some_and(|z| z <= hi)
            })
            .count();
        assert!(expected > 0);
        let answer=run_case_vertical_draft(&raw(&json!({"registration_result":result,"registration_result_sha256":result_sha,
            "case_result":result,"case_result_sha256":result_sha,"level_table":table,"level_table_sha256":table_sha,
            "native":native,"native_sha256":digest_file(&native,u64::MAX).unwrap(),"out":out,
            "allow_isolated_draft":true,"all_source_intervals":true,"plan_only":true})).unwrap()).unwrap();
        assert_eq!(answer["native_geometry_written"], false);
        let selections = answer["source_selections"].as_array().unwrap();
        let actual = selections
            .iter()
            .filter(|v| v["basis"] == "actual_dedicated_column_span_and_registered_source_table")
            .collect::<Vec<_>>();
        assert_eq!(actual.len(), expected);
        assert!(actual.iter().all(|v| v["candidate_count"] == 1
            && v["state"] == "source_span_selection_ready"
            && v["selection"]["allowed_classes"]
                .as_array()
                .unwrap()
                .contains(&json!("column"))));
        assert!(selections
            .iter()
            .filter(|v| v["source_interval_key"] == "roof")
            .all(|v| {
                !v["selection"]["allowed_classes"]
                    .as_array()
                    .is_some_and(|classes| classes.contains(&json!("column")))
            }));
        assert_eq!(digest_file(&table, u64::MAX).unwrap(), table_sha);
        assert_eq!(digest_file(&result, u64::MAX).unwrap(), result_sha);
    }

    #[test]
    #[ignore = "requires retained source-only local case, table and native carrier"]
    fn actual_retained_column_member_endpoint_plan() {
        let result = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_MEMBER_CASE_RESULT").unwrap());
        let table = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_MEMBER_LEVEL_TABLE").unwrap());
        let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_MEMBER_OUT").unwrap());
        let result_sha = digest_file(&result, u64::MAX).unwrap();
        let table_sha = digest_file(&table, u64::MAX).unwrap();
        let original = read_json(&table).unwrap();
        let answer=run_case_vertical_draft(&raw(&json!({"registration_result":result,"registration_result_sha256":result_sha,"case_result":result,"case_result_sha256":result_sha,
            "level_table":table,"level_table_sha256":table_sha,"native":native,"native_sha256":digest_file(&native,u64::MAX).unwrap(),"out":out,"allow_isolated_draft":true,"all_source_intervals":true,"plan_only":true})).unwrap()).unwrap();
        assert_eq!(answer["native_geometry_written"], false);
        let selected = answer["source_selections"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["column_member_top_state"] == "actual_member_endpoints_bound")
            .collect::<Vec<_>>();
        assert!(!selected.is_empty(), "{answer}");
        let derived = read_json(&out.join("member-endpoint-level-tables.json")).unwrap();
        assert_eq!(derived["retained_original_level_table_sha256"], table_sha);
        assert_eq!(
            derived["consensus_interval_rows"],
            original["consensus_interval_rows"]
        );
        assert_eq!(digest_file(&table, u64::MAX).unwrap(), table_sha);
        assert_eq!(digest_file(&result, u64::MAX).unwrap(), result_sha);
        for selection in selected {
            let m = &selection["actual_column_member_selection"]["actual_member_span_evidence"];
            assert!(
                m["member_lower_mm"].as_i64().unwrap() < m["member_upper_mm"].as_i64().unwrap()
            );
            assert!(
                m["member_upper_mm"].as_i64().unwrap()
                    <= m["structural_storey_table_upper_mm"].as_i64().unwrap()
            );
            assert!(!m["actual_active_plan_members"]
                .as_array()
                .unwrap()
                .is_empty());
            assert_eq!(m["measurement_verified"], false);
        }
    }
}

#[cfg(test)]
mod autonomous_reference_tests {
    use super::*;
    #[test]
    #[ignore = "actual retained owner case and grid inventory; no source reparse"]
    fn actual_retained_autonomous_same_title_scope_selection() {
        let input =
            PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_AUTONOMOUS_SCOPE_INPUT").unwrap());
        let inv =
            PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_AUTONOMOUS_SCOPE_INVENTORY").unwrap());
        let a = std::env::var("TOMOAI_ACTUAL_AUTONOMOUS_SCOPE_INPUT_SHA").unwrap();
        let b = std::env::var("TOMOAI_ACTUAL_AUTONOMOUS_SCOPE_INVENTORY_SHA").unwrap();
        assert_eq!(digest_file(&input, u64::MAX).unwrap(), a);
        assert_eq!(digest_file(&inv, u64::MAX).unwrap(), b);
        let owner = read_json(&input).unwrap();
        let inventory = read_json(&inv).unwrap();
        let scopes = inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .unwrap();
        let (strict, strict_evidence) = choose_reference_scope(scopes, &owner["owner_hints"]);
        assert!(strict.is_none());
        assert_eq!(strict_evidence["owner_selection_required"], true);
        let (auto, evidence) = choose_reference_scope_mode(
            scopes,
            &owner["owner_hints"],
            SourceResolutionMode::AutonomousComplete,
        );
        assert!(auto.is_some());
        assert_eq!(
            evidence["basis"],
            "autonomous_same_actual_title_same_nominal_frame_inference"
        );
        assert_eq!(evidence["source_assumption"]["assumed"], true);
        assert_eq!(evidence["source_assumption"]["measurement_verified"], false);
        assert!(
            evidence["actual_autonomous_scope_ranking"]["candidates"]
                .as_array()
                .unwrap()
                .len()
                > 1
        );
        assert_eq!(digest_file(&input, u64::MAX).unwrap(), a);
        assert_eq!(digest_file(&inv, u64::MAX).unwrap(), b);
    }
}
