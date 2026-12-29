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
