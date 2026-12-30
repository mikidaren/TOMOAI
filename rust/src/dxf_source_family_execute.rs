//! Owning DXF host only: consume the exact source-family MCP prepared receipt
//! once, then use the ordinary isolated native analytic writer and component
//! receipt verifier. Operator approval is not an MCP argument and never Apply.
use crate::{
    component_layout_analytic::prepare_analytic_component_layout,
    dxf_source_family_stage::run_source_family_stage_receipt,
    mcp::LocalAgentMcp,
    reference_runner::{digest_file, run_agent_draft},
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::{fs, path::Path};

pub struct SourceFamilyStageHost<'a> {
    pub native: &'a Path,
    pub native_sha256: &'a str,
    pub out: &'a Path,
    /// Explicit owning-host approval for isolated native draft generation, not
    /// a model assertion or project-write permission. False retains preparation.
    pub isolated_draft_approved: bool,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn verify_read(p: &Path, pin: &str) -> Result<Vec<u8>> {
    if digest_file(p, 512 * 1024 * 1024)? != pin {
        return Err(Fault::new(
            ErrorCode::Stale,
            "prepared source-family artifact changed",
        ));
    }
    fs::read(p).map_err(|_| bad("prepared source-family artifact read"))
}
/// A genuine pending result must not consume the one-use receipt or write any
/// native draft. The approved route returns the same ordinary append input as
/// other source component stages. Only an owning host can call this method.
pub fn execute_registered_source_family_stage(
    mcp: &mut LocalAgentMcp,
    host: &SourceFamilyStageHost<'_>,
) -> Result<Value> {
    if !mcp.has_registered_source_family_artifacts() {
        return Err(bad("no current accepted source-family preparation"));
    }
    if !host.isolated_draft_approved {
        return Ok(
            json!({"schema":"tomoai.registered-source-family-execution/1","state":"awaiting_isolated_draft_approval","prepared":true,"native_geometry_written":false,"apply_performed":false,"project_write_authorized":false,"provider_calls":0}),
        );
    }
    if !host.native.is_absolute()
        || !host.out.is_absolute()
        || host.out.exists()
        || digest_file(host.native, 256 * 1024 * 1024)? != host.native_sha256
    {
        return Err(bad(
            "fresh isolated family stage and pinned native carrier required",
        ));
    }
    let prepared = mcp
        .take_registered_source_family_artifacts_pinned()
        .ok_or_else(|| bad("source family preparation already consumed"))?;
    execute_prepared_family(&prepared, host)
}

fn execute_prepared_family(
    prepared: &crate::dxf_source_family_register::PreparedSourceFamilyArtifacts,
    host: &SourceFamilyStageHost<'_>,
) -> Result<Value> {
    let evidence_path = prepared.root.join("source-evidence.json");
    let recipe_path = prepared.root.join("source-stage-recipe.json");
    let binding_path = prepared.root.join("source-stage-binding.json");
    verify_read(&evidence_path, &prepared.evidence_sha256)?;
    let recipe = verify_read(&recipe_path, &prepared.recipe_sha256)?;
    let binding: Value =
        serde_json::from_slice(&verify_read(&binding_path, &prepared.binding_sha256)?)
            .map_err(|_| bad("prepared source-family binding JSON"))?;
    if binding["source_recipe_sha256"] != prepared.recipe_sha256
        || binding["source_evidence_audit_sha256"] != prepared.evidence_sha256
        || binding["measurement_verified"] != false
        || binding["project_write_authorized"] != false
    {
        return Err(bad(
            "prepared source-family binding differs from host receipt",
        ));
    }
    let plan = prepare_analytic_component_layout(&recipe)?;
    fs::create_dir(host.out).map_err(|_| bad("fresh isolated source-family stage"))?;
    let native_out = host.out.join("native");
    let native = run_agent_draft(
        &plan,
        &json!({"source_evidence":{"state":"explicit_concept","source_stage_binding":binding}}),
        host.native,
        host.native_sha256,
        &native_out,
    )?;
    let cp = native_out.join("document/master.checkpoint.json");
    let native_result = native_out.join("agent-draft-result.json");
    let checkpoint_sha = digest_file(&cp, 512 * 1024 * 1024)?;
    if native["actual_geometry_generated"] != true
        || native["project_write_authorized"] != false
        || native["native_document"]["native_checkpoint_sha256"] != checkpoint_sha
    {
        return Err(bad("actual isolated native family stage proof differs"));
    }
    let component_out = host.out.join("component");
    let req = json!({"schema":"tomoai.dxf-source-family-stage-receipt-request/1","recipe":{"path":recipe_path,"sha256":prepared.recipe_sha256},"source_binding":{"path":binding_path,"sha256":prepared.binding_sha256},"source_audit":{"path":evidence_path,"sha256":prepared.evidence_sha256},"native_result":{"path":native_result,"sha256":digest_file(&native_result,512*1024*1024)?},"native_checkpoint":{"path":cp,"sha256":checkpoint_sha},"out":component_out});
    let component = run_source_family_stage_receipt(
        &serde_json::to_vec(&req).map_err(|_| bad("component stage request encode"))?,
    )?;
    let draft = component_out.join("component-draft.json");
    let draft_sha = digest_file(&draft, 512 * 1024 * 1024)?;
    Ok(
        json!({"schema":"tomoai.registered-source-family-execution/1","state":"isolated_native_source_family_stage_verified","component_draft_path":draft,"component_draft_sha256":draft_sha,"checkpoint_path":cp,"checkpoint_sha256":checkpoint_sha,"native_result_path":native_result,"native_geometry_written":component["native_geometry_written"],"accepted_logical_component_count":component["accepted_component_candidates"].as_array().map(Vec::len),"native_material_part_count":component["planned_native_material_parts"],"source_evidence_sha256":prepared.evidence_sha256,"source_recipe_sha256":prepared.recipe_sha256,"source_binding_sha256":prepared.binding_sha256,"measurement_verified":false,"apply_performed":false,"project_write_authorized":false,"provider_calls":0}),
    )
}

/// The ordinary case host consumes the same one-use source MCP preparation;
/// resolve against the actual accumulated structure before the first native
/// build. A known pre-build uncertainty retains the ordinary editable proposal.
pub(crate) fn execute_registered_source_family_stage_against_prior(
    mcp: &mut LocalAgentMcp,
    host: &SourceFamilyStageHost<'_>,
    prior: &Path,
    prior_sha: &str,
) -> Result<Value> {
    if !host.isolated_draft_approved
        || !host.out.is_absolute()
        || host.out.exists()
        || digest_file(host.native, 256 * 1024 * 1024)? != host.native_sha256
    {
        return Err(bad("fresh owner-approved family draft"));
    }
    let p = mcp
        .take_registered_source_family_artifacts_pinned()
        .ok_or_else(|| bad("source family preparation already consumed"))?;
    match execute_resolved_source_family_stage(
        &p.root,
        &p.recipe_sha256,
        &p.binding_sha256,
        &p.evidence_sha256,
        prior,
        prior_sha,
        host,
    ) {
        Ok(v) => Ok(v),
        Err(e) if !host.out.exists() => {
            let mut proposal = execute_prepared_family(&p, host)?;
            proposal["terminal_resolution_unresolved"] = json!({"code":e.code,"message":e.message});
            proposal["append_eligible"] = json!(false);
            Ok(proposal)
        }
        Err(e) => Err(e), // do not replay a native stage once its fresh output was created
    }
}

/// Owning host, re-express only existing source-family recipes against the
/// pinned current native assembly. Retain the originals and use the ordinary
/// native writer/receipt admission; this isolated proposal never applies.
pub fn execute_resolved_source_family_stage(
    prepared: &Path,
    recipe_sha: &str,
    binding_sha: &str,
    evidence_sha: &str,
    prior: &Path,
    prior_sha: &str,
    host: &SourceFamilyStageHost<'_>,
) -> Result<Value> {
    if !host.isolated_draft_approved
        || !host.out.is_absolute()
        || host.out.exists()
        || digest_file(host.native, 256 * 1024 * 1024)? != host.native_sha256
    {
        return Err(bad(
            "fresh source-family terminal proposal and pinned native carrier required",
        ));
    }
    let evidence_path = prepared.join("source-evidence.json");
    let evidence: Value = serde_json::from_slice(&verify_read(&evidence_path, evidence_sha)?)
        .map_err(|_| bad("source evidence JSON"))?;
    let mut recipe: Value = serde_json::from_slice(&verify_read(
        &prepared.join("source-stage-recipe.json"),
        recipe_sha,
    )?)
    .map_err(|_| bad("source recipe JSON"))?;
    let mut binding: Value = serde_json::from_slice(&verify_read(
        &prepared.join("source-stage-binding.json"),
        binding_sha,
    )?)
    .map_err(|_| bad("source binding JSON"))?;
    if binding["source_recipe_sha256"] != recipe_sha
        || binding["source_evidence_audit_sha256"] != evidence_sha
        || binding["project_write_authorized"] != false
    {
        return Err(bad("source family original binding differs"));
    }
    let families = recipe
        .get_mut("railing_families")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten();
    let witnesses = binding["stage_witnesses"]
        .as_array_mut()
        .ok_or_else(|| bad("source family witnesses"))?;
    for f in families {
        let w = witnesses
            .iter_mut()
            .find(|w| w["key"] == f["key"])
            .ok_or_else(|| bad("rail source witness absent"))?;
        let s = evidence["source_scope_evidence"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|s| {
                s["scope_id"] == w["scope_id"]
                    && s["source_review_sha256"] == w["source_review_sha256"]
            })
            .ok_or_else(|| bad("source rail scope absent"))?;
        let resolution =
            crate::dxf_source_family_stage::resolve_railing_terminals(prior, prior_sha, s, w, f)?;
        let original = w.clone();
        w["actual_terminal_resolution"] = json!({"prior_receipt_path":prior,"prior_progressive_receipt_sha256":prior_sha,"original_source_witness":original,"original_recipe":f,"resolution":resolution});
        *f = resolution["recipe"].clone();
    }
    let recipe_raw = serde_json::to_vec(&recipe).map_err(|_| bad("resolved recipe encoding"))?;
    let plan = prepare_analytic_component_layout(&recipe_raw)?;
    fs::create_dir(host.out).map_err(|_| bad("fresh resolved family proposal"))?;
    let recipe_path = host.out.join("source-stage-recipe.json");
    let binding_path = host.out.join("source-stage-binding.json");
    fs::write(&recipe_path, &recipe_raw).map_err(|_| bad("resolved source recipe write"))?;
    let recipe_pin = digest_file(&recipe_path, 512 * 1024 * 1024)?;
    binding["source_recipe_sha256"] = json!(recipe_pin);
    fs::write(
        &binding_path,
        serde_json::to_vec(&binding).map_err(|_| bad("resolved binding encoding"))?,
    )
    .map_err(|_| bad("resolved binding write"))?;
    let binding_pin = digest_file(&binding_path, 512 * 1024 * 1024)?;
    let native_out = host.out.join("native");
    let native = run_agent_draft(
        &plan,
        &json!({"source_evidence":{"state":"explicit_concept","source_stage_binding":binding}}),
        host.native,
        host.native_sha256,
        &native_out,
    )?;
    let cp = native_out.join("document/master.checkpoint.json");
    let native_result = native_out.join("agent-draft-result.json");
    let checkpoint_sha = digest_file(&cp, 512 * 1024 * 1024)?;
    if native["actual_geometry_generated"] != true
        || native["native_document"]["native_checkpoint_sha256"] != checkpoint_sha
    {
        return Err(bad("resolved native family proof differs"));
    }
    let component_out = host.out.join("component");
    let req = json!({"schema":"tomoai.dxf-source-family-stage-receipt-request/1","recipe":{"path":recipe_path,"sha256":recipe_pin},"source_binding":{"path":binding_path,"sha256":binding_pin},"source_audit":{"path":evidence_path,"sha256":evidence_sha},"native_result":{"path":native_result,"sha256":digest_file(&native_result,512*1024*1024)?},"native_checkpoint":{"path":cp,"sha256":checkpoint_sha},"out":component_out});
    let component = run_source_family_stage_receipt(
        &serde_json::to_vec(&req).map_err(|_| bad("resolved component stage request"))?,
    )?;
    let draft = component_out.join("component-draft.json");
    let result = json!({"state":"isolated_native_source_family_terminal_resolution_verified","component_draft_path":draft,"component_draft_sha256":digest_file(&draft,512*1024*1024)?,"checkpoint_path":cp,"checkpoint_sha256":checkpoint_sha,"accepted_logical_component_count":component["planned_logical_instances"],"native_material_part_count":component["planned_native_material_parts"],"native_geometry_written":component["native_geometry_written"],"source_recipe_sha256":recipe_pin,"source_binding_sha256":binding_pin,"source_evidence_sha256":evidence_sha,"prior_progressive_receipt_sha256":prior_sha,"append_eligible":false,"append_pending_reason":"actual whole-building material and contact preflight","apply_performed":false,"provider_calls":0});
    fs::write(
        host.out.join("result.json"),
        serde_json::to_vec(&result).map_err(|_| bad("resolved result encoding"))?,
    )
    .map_err(|_| bad("resolved result write"))?;
    Ok(result)
}

/// The known lower structural flight may embed into the source-bound
/// ground slab of the same registered physical level in autonomous draft
/// mode. Both bodies have independently verified native identities and the
/// caller has already proved actual positive-volume intersection.
fn actual_lower_stair_ground_junction(
    mode: crate::source_resolution_policy::SourceResolutionMode,
    w: &Value,
    shape: crate::component_layout_analytic::AnalyticShape,
    ground: &Value,
    ground_shape: crate::component_layout_analytic::AnalyticShape,
    family_rows: &[Value],
    owner_pairs: &std::collections::BTreeMap<
        String,
        std::collections::BTreeSet<(String, String, i64, i64)>,
    >,
) -> Option<Value> {
    if !crate::source_resolution_policy::permits_source_structural_junction(
        mode, "stair", "slab", true,
    ) {
        return None;
    }
    let stair = family_rows.iter().find(|c| {
        c["class"] == "stair"
            && c["source_id"] == "architectural"
            && c["native_binding_verified"] == true
            && c["native_instance_key"] == w["instance"]
    })?;
    let role = stair["native_family_relation"]["actual_stair_member_roles"]
        .as_array()?
        .iter()
        .find(|r| {
            r["role"] == "flight_1"
                && r["material_role"] == "structure"
                && r["body_id"] == w["definition_body"]
        })?;
    let occurrence = stair["native_occurrences"].as_array()?.iter().find(|o| {
        o["source_body_id"] == role["body_id"]
            && o["object_id"] == role["object_uuid"]
            && o["definition_id"] == role["definition_uuid"]
            && o["instance_path"] == json!([role["instance_uuid"]])
    })?;
    let interval =
        &stair["vertical_datum_evidence"]["source_witness"]["actual_structural_interval"];
    let lower_scope = interval["lower_level_key"].as_str()?;
    let lower = (interval["lower_elevation_m"].as_f64()? * 1000.).round() as i64;
    if stair["source_scope_id"] != lower_scope
        || stair["native_family_relation"]["source_datums"]["lower_elevation_mm"] != lower
    {
        return None;
    }
    let datum = &ground["architectural_datum_evidence"];
    let expected = (
        datum["actual_architectural_datum_receipt_sha256"]
            .as_str()?
            .to_owned(),
        datum["source_level_key"].as_str()?.to_owned(),
        datum["architectural_elevation_mm"].as_i64()?,
        datum["structural_datum_mm"].as_i64()?,
    );
    let pair = owner_pairs.get(lower_scope)?;
    if pair.len() != 1 || !pair.contains(&expected) || expected.2 != lower {
        return None;
    }
    let control = &stair["source_family_recipe"]["flights"][0]["underside_endpoints_z_mm"];
    let underside = lower.checked_add(control.get(0)?.as_i64()?)?;
    let b = shape.nominal_bounds().ok()?;
    let g = ground_shape.nominal_bounds().ok()?;
    if b[0][2] != underside
        || g[1][2] != expected.3
        || g[1][2] > lower
        || b[0][2] < g[0][2]
        || b[0][2] >= g[1][2]
        || b[1][2] <= lower
    {
        return None;
    }
    Some(
        json!({"kind":"source_supported_stair_lower_ground_slab_junction","classification":"reasonable_architectural_connection",
        "actual_positive_material_intersection":true,"exact_intersection_verified":true,
        "ground_component_id":ground["component_id"],"stair_component_id":stair["component_id"],
        "actual_native_stair_member":role,"actual_stair_occurrence":occurrence,"actual_lower_plan_scope_id":lower_scope,
        "actual_owner_datum_evidence":datum,"actual_selected_lower_underside_mm":underside,
        "actual_ground_nominal_bounds_mm":g,"actual_lower_flight_nominal_bounds_mm":b,
        "source_boundary_verified":false,"ground_source_assumption":ground["source_assumptions"],
        "requires_architect_confirmation":false,"measurement_verified":false,"structural_support_verified":false,
        "action":"retain_both_editable_members_and_nominal_lower_embedding"}),
    )
}
/// Final design-draft admission against the actual prior native source
/// material, not an automatic project write or a structural certification.
pub fn append_resolved_source_family_stage(
    prior_path: &Path,
    prior_sha: &str,
    resolved: &Path,
    host: &SourceFamilyStageHost<'_>,
) -> Result<Value> {
    append_resolved_source_family_stage_with_mode(
        prior_path,
        prior_sha,
        resolved,
        host,
        crate::source_resolution_policy::SourceResolutionMode::StrictReview,
    )
}
pub fn append_resolved_source_family_stage_with_mode(
    prior_path: &Path,
    prior_sha: &str,
    resolved: &Path,
    host: &SourceFamilyStageHost<'_>,
    mode: crate::source_resolution_policy::SourceResolutionMode,
) -> Result<Value> {
    use crate::{
        component_layout_analytic::{shapes_overlap, AnalyticShape},
        dxf_source_joint_material::envelope_plate_cells,
        reference_runner::read_checkpoint,
        switchback_stair_family::existing_native_rectangular_side_faces,
    };
    let read = |p: &Path, pin: &str| -> Result<Value> {
        serde_json::from_slice(&verify_read(p, pin)?)
            .map_err(|_| bad("resolved assembly source JSON"))
    };
    let rows = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let tv = |v: &Value| {
        v.as_str()
            .map(str::to_owned)
            .ok_or_else(|| bad("resolved assembly source identity"))
    };
    let prior = read(prior_path, prior_sha)?;
    if prior["native_graph_verified"] != true || !host.isolated_draft_approved || host.out.exists()
    {
        return Err(bad("fresh approved design draft append required"));
    }
    let compact = prior["native_checkpoint_schema"] == "tomo.session-history/7";
    let old_path = std::path::PathBuf::from(tv(&prior["native_checkpoint_path"])?);
    let old_pin = tv(&prior["native_checkpoint_sha256"])?;
    let old_cp = if compact {
        crate::reference_runner::native_checkpoint_context::pinned_progressive_context(&prior)?
    } else {
        read_checkpoint(&old_path, &old_pin)?
    };
    let result: Value = serde_json::from_slice(
        &fs::read(resolved.join("result.json")).map_err(|_| bad("resolved family result"))?,
    )
    .map_err(|_| bad("resolved family JSON"))?;
    let dpath = std::path::PathBuf::from(tv(&result["component_draft_path"])?);
    let dpin = tv(&result["component_draft_sha256"])?;
    let draft = read(&dpath, &dpin)?;
    let family_cp_path = std::path::PathBuf::from(tv(&result["checkpoint_path"])?);
    let family_cp_pin = tv(&result["checkpoint_sha256"])?;
    let family_cp = read_checkpoint(&family_cp_path, &family_cp_pin)?;
    if draft["native_geometry_written"] != true
        || draft["native_checkpoint_sha256"] != family_cp_pin
        || draft["native_result"]["analytic_occurrence_proof"]["checkpoint_sha256"] != family_cp_pin
    {
        return Err(bad("resolved family actual native material proof differs"));
    }
    let source_collection = |path: &Path, d: &Value| -> Result<Value> {
        let owner = path
            .parent()
            .ok_or_else(|| bad("source family material collection owner"))?;
        read(
            &owner.join(tv(&d["source_collection"])?),
            &tv(&d["source_collection_sha256"])?,
        )
    };
    let family_registration = if mode.permits_autonomous_draft() {
        source_collection(&dpath, &draft)?["registration_sha256"]
            .as_str()
            .map(str::to_owned)
    } else {
        None
    };
    let mut ground_candidates = std::collections::BTreeMap::<String, Value>::new();
    let mut owner_pairs = std::collections::BTreeMap::<
        String,
        std::collections::BTreeSet<(String, String, i64, i64)>,
    >::new();
    let retired: std::collections::BTreeSet<String> = rows(&prior["retired_components"])
        .iter()
        .map(|r| tv(&r["component_id"]))
        .collect::<Result<_>>()?;
    let mut supports = Vec::new();
    for s in rows(&prior["stages"]) {
        let path = std::path::PathBuf::from(tv(&s["component_draft_path"])?);
        let pin = tv(&s["component_draft_sha256"])?;
        let d = read(&path, &pin)?;
        supports.push((path, pin, d));
    }
    let mut material = Vec::<(String, AnalyticShape)>::new();
    let mut upper_faces = Vec::new();
    let mut prior_slab_levels = Vec::<(String, Vec<i64>)>::new();
    let mut architectural_pairs =
        std::collections::BTreeMap::<String, std::collections::BTreeSet<(String, i64, i64)>>::new();
    let joint = envelope_plate_cells(&supports)?;
    let rect = |b: [[i64; 3]; 2]| AnalyticShape::RectPrism {
        origin_mm: b[0],
        size_mm: std::array::from_fn(|i| b[1][i] - b[0][i]),
    };
    for (b, w) in &joint {
        let id = tv(&w["component_id"])?;
        if !retired.contains(&id) {
            material.push((id, rect(*b)));
        }
    }
    for (support_path, _, d) in &supports {
        let actual_collection = if let Some(registration) = family_registration.as_deref() {
            let c = source_collection(support_path, d)?;
            (c["registration_sha256"] == registration).then_some(c)
        } else {
            None
        };
        for c in rows(&d["accepted_component_candidates"]) {
            let id = tv(&c["component_id"])?;
            if retired.contains(&id) {
                continue;
            }
            if c["class"] == "slab" {
                let source = &c["actual_source_top_level"];
                let key = source["level_key"].as_str().unwrap_or("").to_owned();
                let mut zs = vec![];
                if let Some(z) = source["nominal_elevation_m"]
                    .as_f64()
                    .map(|n| (n * 1000.).round() as i64)
                {
                    zs.push(z);
                }
                if let Some(z) = c["nominal_level_elevation_mm"].as_i64() {
                    zs.push(z);
                }
                if let Some(z) = c["nominal_world_bounds_mm"][1][2].as_i64() {
                    zs.push(z);
                }
                zs.extend(
                    rows(&c["actual_material_boxes_mm"])
                        .into_iter()
                        .filter_map(|b| b[1][2].as_i64()),
                );
                prior_slab_levels.push((key, zs));
            }
            let datum = &c["architectural_datum_evidence"];
            if c["source_id"] == "architectural" {
                if let (Some(scope), Some(key), Some(arch), Some(structure)) = (
                    c["source_scope_id"].as_str(),
                    datum["source_level_key"].as_str(),
                    datum["architectural_elevation_mm"].as_i64(),
                    datum["structural_datum_mm"].as_i64(),
                ) {
                    architectural_pairs
                        .entry(scope.to_owned())
                        .or_default()
                        .insert((key.to_owned(), arch, structure));
                }
            }
            if let Some(collection) = actual_collection
                .as_ref()
                .filter(|_| c["native_binding_verified"] == true)
            {
                if c["source_id"] == "architectural" {
                    if let (Some(scope), Some(pin), Some(key), Some(arch), Some(structure)) = (
                        c["source_scope_id"].as_str(),
                        datum["actual_architectural_datum_receipt_sha256"].as_str(),
                        datum["source_level_key"].as_str(),
                        datum["architectural_elevation_mm"].as_i64(),
                        datum["structural_datum_mm"].as_i64(),
                    ) {
                        owner_pairs.entry(scope.to_owned()).or_default().insert((
                            pin.to_owned(),
                            key.to_owned(),
                            arch,
                            structure,
                        ));
                    }
                }
                if c["class"] == "slab"
                    && c["actual_plate_role"] == "ground_slab_shared_boundary_concept"
                    && c["source_resolution_mode"] == "autonomous_complete"
                    && c["source_boundary_verified"] == false
                    && d["append_eligible"] == true
                    && d["native_geometry_admitted_to_isolated_draft"] == true
                    && c["source_assumptions"].as_array().is_some_and(|a| {
                        a.iter().any(|v| {
                            v["basis"] == "shared_registered_plan_outline"
                                && v["assumed"] == true
                                && v["measurement_verified"] == false
                        })
                    })
                    && collection["components"].as_array().is_some_and(|rs| {
                        rs.iter().any(|r| {
                            r["component_id"] == c["component_id"]
                                && r["architectural_datum_evidence"]
                                    == c["architectural_datum_evidence"]
                                && r["source_assumptions"] == c["source_assumptions"]
                        })
                    })
                {
                    ground_candidates.insert(id.clone(), c.clone());
                }
            }
            let cells = rows(&c["actual_material_boxes_mm"]);
            if !cells.is_empty() {
                for b in cells {
                    material.push((
                        id.clone(),
                        rect(
                            serde_json::from_value(b)
                                .map_err(|_| bad("actual source material cell"))?,
                        ),
                    ));
                }
            } else if joint.iter().any(|(_, w)| w["component_id"] == id) { /* exact plate cells already retained */
            } else {
                // Existing exact native occurrence proof (e.g. raft profile) rather
                // than filling the whole bounding rectangle of an irregular slab.
                let proof = &d["native_result"]["analytic_occurrence_proof"];
                if proof["checkpoint_sha256"] != d["native_checkpoint_sha256"] {
                    return Err(bad("prior material not supported by actual proof"));
                }
                for o in rows(&c["native_occurrences"]) {
                    let found = rows(&proof["actual_world_components"])
                        .into_iter()
                        .filter(|r| {
                            r["definition_body"] == o["source_body_id"]
                                && r["instance"] == c["native_instance_key"]
                        })
                        .collect::<Vec<_>>();
                    if found.len() != 1 {
                        return Err(bad("prior actual material occurrence not unique"));
                    }
                    material.push((
                        id.clone(),
                        serde_json::from_value(found[0]["shape"].clone())
                            .map_err(|_| bad("previous actual material shape"))?,
                    ));
                }
            }
            if c["class"] == "slab"
                && c["nominal_source_plate_profile_mm"]["holes"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty())
            {
                let level = &c["actual_source_top_level"];
                if let (Some(key), Some(top)) = (
                    level["level_key"].as_str(),
                    level["nominal_elevation_m"].as_f64(),
                ) {
                    for o in rows(&c["native_occurrences"]) {
                        upper_faces.extend(
                            existing_native_rectangular_side_faces(&old_cp, &o)?
                                .into_iter()
                                .map(|f| (key.to_owned(), (top * 1000.).round() as i64, f)),
                        );
                    }
                }
            }
        }
    }
    let proof = &draft["native_result"]["analytic_occurrence_proof"];
    let family_rows = rows(&draft["accepted_component_candidates"]);
    let mut approved_junctions = Vec::new();
    let mut count = 0;
    for w in rows(&proof["actual_world_components"]) {
        let shape: AnalyticShape = serde_json::from_value(w["shape"].clone())
            .map_err(|_| bad("resolved actual family shape"))?;
        for (id, p) in &material {
            if shapes_overlap(shape, *p)? {
                if let Some(mut evidence) = ground_candidates.get(id).and_then(|g| {
                    actual_lower_stair_ground_junction(
                        mode,
                        &w,
                        shape,
                        g,
                        *p,
                        &family_rows,
                        &owner_pairs,
                    )
                }) {
                    evidence["actual_registration_sha256"] = json!(family_registration);
                    approved_junctions.push(evidence);
                    count += 1;
                    continue;
                }
                return Err(Fault::new(
                    ErrorCode::InvalidIntent,
                    format!(
                        "actual resolved family positive material overlap: {} / {id}",
                        w["definition_body"]
                    ),
                ));
            }
            count += 1;
        }
    }
    let contact = |a: &Value, b: &Value| -> Option<f64> {
        if a["axis"] != b["axis"] || (a["plane_m"].as_f64()? - b["plane_m"].as_f64()?).abs() > 1e-8
        {
            return None;
        }
        let span = |k: &str| -> Option<f64> {
            Some(
                a[k][1].as_f64()?.min(b[k][1].as_f64()?) - a[k][0].as_f64()?.max(b[k][0].as_f64()?),
            )
        };
        let x = span("cross_range_m")?;
        let z = span("z_range_m")?;
        (x > 1e-8 && z > 1e-8).then_some(x * z)
    };
    let mut stair_contacts = Vec::new();
    let mut missing_upper_plate_notices = Vec::new();
    let mut rail_ends = Vec::new();
    for c in rows(&draft["accepted_component_candidates"]) {
        if c["class"] == "stair" {
            let before = stair_contacts.len();
            let interval =
                &c["vertical_datum_evidence"]["source_witness"]["actual_structural_interval"];
            let upper_key = tv(&interval["upper_level_key"])?;
            let upper_z = (interval["upper_elevation_m"]
                .as_f64()
                .ok_or_else(|| bad("actual stair upper source datum"))?
                * 1000.)
                .round() as i64;
            // The observed finished-plan scope can own a distinct structural
            // top only through the actual source architectural datum pair.
            let paired = architectural_pairs
                .get(&upper_key)
                .filter(|p| p.len() == 1)
                .and_then(|p| p.iter().next())
                .filter(|p| p.1 == upper_z);
            for o in rows(&c["native_occurrences"]) {
                for f in existing_native_rectangular_side_faces(&family_cp, &o)? {
                    for (key, top, u) in &upper_faces {
                        if (key == &upper_key && *top == upper_z)
                            || paired.is_some_and(|p| &p.0 == key && p.2 == *top)
                        {
                            if let Some(a) = contact(&f, u) {
                                stair_contacts.push(json!({"family_face":f,"prior_upper_plate_face":u,"actual_contact_area_m2":a,"actual_upper_source_level_key":key,"structural_top_mm":top,"source_arrival_datum_mm":upper_z}));
                            }
                        }
                    }
                }
            }
            if stair_contacts.len() == before {
                let witness = &c["vertical_datum_evidence"]["source_witness"];
                let upper_pair = &interval["actual_upper_finished_datum"]["actual_datum_pair"];
                let structural = upper_pair["structural_datum_mm"].as_i64();
                let level_key = upper_pair["level_key"].as_str().unwrap_or("");
                let corresponding_plate_exists = prior_slab_levels.iter().any(|(key, zs)| {
                    (!level_key.is_empty() && key == level_key)
                        || zs.contains(&upper_z)
                        || structural.is_some_and(|z| zs.contains(&z))
                });
                let actual_full = mode.permits_autonomous_draft()
                    && witness["actual_full_return_stair_evidence"].is_object()
                    && interval["basis"]
                        == "actual_registered_full_stair_named_section_and_finished_datum_pairs"
                    && interval["source_assumption"]["disposition"] == "autonomous_isolated_draft"
                    && interval["actual_lower_finished_datum"]["actual_datum_pair"].is_object()
                    && structural.is_some();
                if !actual_full || corresponding_plate_exists {
                    return Err(bad(
                        "actual stair has no rectangular upper plate side contact",
                    ));
                }
                // All exact prior material pairs passed above. The actual
                // upper plate does not exist yet, so do not invent its contact.
                missing_upper_plate_notices.push(json!({"kind":"upper_plate_contact_unverified","basis":"actual_source_full_stair_and_finished_datum_with_no_corresponding_native_upper_plate","component_id":c["component_id"],"actual_upper_finished_datum":interval["actual_upper_finished_datum"],"actual_upper_plate_exists":false,"actual_contact_verified":false,"structural_load_verified":false,"notice":"Corresponding upper plate is not in the initial native design model; stair source geometry retained, verify the real opening and support when the plate is generated."}));
            }
        } else if c["class"] == "railing" {
            let mut rail_faces = Vec::new();
            for o in rows(&c["native_occurrences"]).iter().filter(|o| {
                o["logical_part_role"] == "handrail" || o["logical_part_role"] == "lower_rail"
            }) {
                rail_faces.extend(
                    existing_native_rectangular_side_faces(&family_cp, o)?
                        .into_iter()
                        .map(|f| (o["logical_part_role"].clone(), f)),
                );
            }
            let res = &c["vertical_datum_evidence"]["source_witness"]["actual_terminal_resolution"]
                ["resolution"];
            if res["prior_progressive_receipt_sha256"] != prior_sha {
                return Err(bad("rail support belongs to another prior revision"));
            }
            for e in rows(&res["actual_terminal_faces"]) {
                let f = &e["native_face"]["actual_contact_face"];
                let p = f["actual_plane_range_m"][0]
                    .as_f64()
                    .ok_or_else(|| bad("actual terminal plane"))?;
                let axis = e["axis"]
                    .as_u64()
                    .ok_or_else(|| bad("actual terminal axis"))?;

                let support = json!({"axis":axis,"plane_m":p,"cross_range_m":f["actual_cross_range_m"],"z_range_m":f["actual_z_range_m"]});
                let contacts=rail_faces.iter().filter_map(|(kind,r)|contact(r,&support).map(|area|json!({"kind":kind,"actual_family_face":r,"actual_contact_area_m2":area}))).collect::<Vec<_>>();
                if !contacts.iter().any(|r| r["kind"] == "handrail") {
                    return Err(bad("no actual terminal handrail face contact"));
                }
                rail_ends.push(json!({"source_support":e,"actual_terminal_contacts":contacts}));
            }
        }
    }
    let parent = host
        .out
        .parent()
        .ok_or_else(|| bad("assembly output parent"))?;
    let audit = parent.join("actual-family-material-contact-proof.json");
    use std::io::Write;
    let mut notices = Vec::new();
    if rows(&draft["accepted_component_candidates"])
        .iter()
        .any(|c| c["class"] == "stair")
    {
        notices.push(json!({"kind":"stair_lower_support_and_headroom_unverified","basis":"initial_design_geometry_not_structural_certification","notice":if missing_upper_plate_notices.is_empty(){"Stair lower support and headroom remain unverified; actual upper plate contact is a geometric design relation, not structural certification."}else{"Stair lower support and headroom remain unverified; any upper plate contact is a geometric design relation, not structural certification."}}));
    }
    if rows(&draft["accepted_component_candidates"])
        .iter()
        .any(|c| c["class"] == "railing")
    {
        notices.push(json!({"kind":"guard_finished_floor_support_unverified","basis":"source_finished_datum_retained_without_invented_anchorage_or_finish","notice":"Guard finished-floor support and anchorage remain unverified; retain the actual source datum and any proven terminal column face contact."}));
    }
    notices.extend(missing_upper_plate_notices);
    notices.extend(approved_junctions.iter().cloned());
    let audit_value = json!({"schema":"tomoai.source-family-assembly-proof/1","prior_receipt_sha256":prior_sha,"prior_checkpoint_sha256":prior["native_checkpoint_sha256"],"family_checkpoint_sha256":family_cp_pin,"actual_material_pairs_checked":count,"actual_positive_material_overlap_count":approved_junctions.len(),"unresolved_positive_material_overlap_count":0,"source_resolution_mode":mode,"approved_structural_junctions":approved_junctions,"actual_stair_upper_plate_contacts":stair_contacts,"actual_guard_terminal_contacts":rail_ends,"design_confirmation_notices":notices,"structural_load_verified":false,"measurement_verified":false,"apply_performed":false});
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&audit)
        .and_then(|mut f| f.write_all(&serde_json::to_vec(&audit_value).unwrap()))
        .map_err(|_| bad("fresh family material proof write"))?;
    let mut req = json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":host.native,"native_sha256":host.native_sha256,"out":host.out,"prior":{"receipt_path":prior_path,"receipt_sha256":prior_sha},"stages":[{"component_draft_path":dpath,"component_draft_sha256":dpin,"checkpoint_path":family_cp_path,"checkpoint_sha256":family_cp_pin}]});
    if compact {
        req["checkpoint_schema"] = json!("compact");
    }
    crate::dxf_progressive_append::run_append_request(
        &serde_json::to_vec(&req).map_err(|_| bad("resolved family append request"))?,
    )
}

#[cfg(test)]
mod terminal_resolution_tests {
    use super::*;
    #[test]
    #[ignore = "actual retained source-family and current native checkpoint; fresh isolated output"]
    fn actual_retained_source_family_terminal_resolution_native() {
        let path = |k| std::path::PathBuf::from(std::env::var_os(k).unwrap());
        let prior = path("TOMOAI_ACTUAL_FAMILY_PRIOR_RECEIPT");
        let prior_sha = std::env::var("TOMOAI_ACTUAL_FAMILY_PRIOR_SHA").unwrap();
        let previous = path("TOMOAI_ACTUAL_FAMILY_PREVIOUS");
        let out = path("TOMOAI_ACTUAL_FAMILY_RESOLVED_OUT");
        let native = path("TOMOAI_NATIVE_CLI");
        let native_sha = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let r: Value =
            serde_json::from_slice(&fs::read(previous.join("result.json")).unwrap()).unwrap();
        let result = execute_resolved_source_family_stage(
            &previous.join("execute-host/prepared-000001"),
            r["source_recipe_sha256"].as_str().unwrap(),
            r["source_binding_sha256"].as_str().unwrap(),
            r["source_evidence_sha256"].as_str().unwrap(),
            &prior,
            &prior_sha,
            &SourceFamilyStageHost {
                native: &native,
                native_sha256: &native_sha,
                out: &out,
                isolated_draft_approved: true,
            },
        )
        .unwrap();
        assert_eq!(result["accepted_logical_component_count"], 2);
        let binding: Value =
            serde_json::from_slice(&fs::read(out.join("source-stage-binding.json")).unwrap())
                .unwrap();
        let correction = &binding["stage_witnesses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["actual_terminal_resolution"].is_object())
            .unwrap()["actual_terminal_resolution"]["resolution"];
        assert_eq!(
            correction["actual_terminal_faces"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            correction["removed_source_terminal_posts"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(result["append_eligible"], false);
        assert_eq!(digest_file(&prior, 512 * 1024 * 1024).unwrap(), prior_sha);
        if let Some(p) = std::env::var_os("TOMOAI_ACTUAL_FAMILY_ASSEMBLY_OUT") {
            let merged = append_resolved_source_family_stage(
                &prior,
                &prior_sha,
                &out,
                &SourceFamilyStageHost {
                    native: &native,
                    native_sha256: &native_sha,
                    out: Path::new(&p),
                    isolated_draft_approved: true,
                },
            )
            .unwrap();
            assert_eq!(merged["native_graph_verified"], true);
        }
    }
    #[test]
    #[ignore = "retained actual source family with admitted ground slab; no new family generation"]
    fn actual_retained_autonomous_lower_stair_ground_junction() {
        let path = |k| std::path::PathBuf::from(std::env::var_os(k).unwrap());
        let prior = path("TOMOAI_ACTUAL_FAMILY_PRIOR_RECEIPT");
        let resolved = path("TOMOAI_ACTUAL_FAMILY_RESOLVED_RETAINED");
        let out = path("TOMOAI_ACTUAL_FAMILY_AUTO_ASSEMBLY_OUT");
        let native = path("TOMOAI_NATIVE_CLI");
        let native_sha = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let prior_sha = digest_file(&prior, 512 * 1024 * 1024).unwrap();
        let proposal_before =
            digest_file(&resolved.join("result.json"), 512 * 1024 * 1024).unwrap();
        let p: Value = serde_json::from_slice(&fs::read(&prior).unwrap()).unwrap();
        fs::create_dir(&out).unwrap();
        let strict = append_resolved_source_family_stage(
            &prior,
            &prior_sha,
            &resolved,
            &SourceFamilyStageHost {
                native: &native,
                native_sha256: &native_sha,
                out: &out.join("strict-append"),
                isolated_draft_approved: true,
            },
        )
        .unwrap_err();
        assert!(strict.message.contains("positive material overlap"));
        let actual = append_resolved_source_family_stage_with_mode(
            &prior,
            &prior_sha,
            &resolved,
            &SourceFamilyStageHost {
                native: &native,
                native_sha256: &native_sha,
                out: &out.join("append"),
                isolated_draft_approved: true,
            },
            crate::source_resolution_policy::SourceResolutionMode::AutonomousComplete,
        )
        .unwrap();
        let audit: Value = serde_json::from_slice(
            &fs::read(out.join("actual-family-material-contact-proof.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(actual["native_graph_verified"], true);
        assert_eq!(actual["source_stages_unchanged"], true);
        assert_eq!(audit["unresolved_positive_material_overlap_count"], 0);
        assert!(
            audit["actual_positive_material_overlap_count"]
                .as_u64()
                .unwrap()
                > 0
        );
        assert!(audit["approved_structural_junctions"]
            .as_array()
            .unwrap()
            .iter()
            .all(
                |r| r["kind"] == "source_supported_stair_lower_ground_slab_junction"
                    && r["actual_positive_material_intersection"] == true
                    && r["structural_support_verified"] == false
            ));
        assert!(!audit["actual_stair_upper_plate_contacts"]
            .as_array()
            .unwrap()
            .is_empty());
        assert!(!audit["actual_guard_terminal_contacts"]
            .as_array()
            .unwrap()
            .is_empty());
        let res: Value =
            serde_json::from_slice(&fs::read(resolved.join("result.json")).unwrap()).unwrap();
        assert_eq!(
            actual["logical_component_count"].as_u64().unwrap(),
            p["logical_component_count"].as_u64().unwrap()
                + res["accepted_logical_component_count"].as_u64().unwrap()
        );
        assert_eq!(digest_file(&prior, 512 * 1024 * 1024).unwrap(), prior_sha);
        assert_eq!(
            digest_file(&resolved.join("result.json"), 512 * 1024 * 1024).unwrap(),
            proposal_before
        );
    }
}
