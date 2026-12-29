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
    let families = recipe["railing_families"]
        .as_array_mut()
        .ok_or_else(|| bad("source rail recipe absent"))?;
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
    let result = json!({"state":"isolated_native_source_family_terminal_resolution_verified","component_draft_path":draft,"component_draft_sha256":digest_file(&draft,512*1024*1024)?,"checkpoint_path":cp,"checkpoint_sha256":checkpoint_sha,"accepted_logical_component_count":component["planned_logical_instances"],"native_material_part_count":component["planned_native_material_parts"],"append_eligible":false,"append_pending_reason":"actual whole-building material and contact preflight","apply_performed":false,"provider_calls":0});
    fs::write(
        host.out.join("result.json"),
        serde_json::to_vec(&result).map_err(|_| bad("resolved result encoding"))?,
    )
    .map_err(|_| bad("resolved result write"))?;
    Ok(result)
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
    }
}
