//! Thin in-process owner host for a paused reconstructed-case family review.
//! No model paths, external provider, implicit native write or Apply.
use crate::{
    agent_provider::compatible::{CompatibleHost, RegisteredSourceFamilyReview},
    cad2bim_ifc_progressive_mapping::export_cad2bim_ifc_progressive,
    dxf_progressive_append::run_append_request,
    dxf_source_family_execute::{execute_registered_source_family_stage, SourceFamilyStageHost},
    mcp::LocalAgentMcp,
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn fail(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn pin(p: &Path) -> Result<String> {
    digest_file(p, u64::MAX)
}
fn read(p: &Path) -> Result<Value> {
    serde_json::from_slice(&fs::read(p).map_err(|_| fail("retained case artifact"))?)
        .map_err(|_| fail("retained case JSON"))
}
fn raw(v: &Value) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| fail("case family encoding"))
}
fn write(p: &Path, v: &Value) -> Result<()> {
    use std::io::Write;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)
        .map_err(|_| fail("case family artifact already published"))?;
    f.write_all(&raw(v)?)
        .and_then(|_| f.sync_all())
        .map_err(|_| fail("case family receipt write"))
}
fn text(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| fail("retained case field"))
}
fn path(v: &Value) -> Result<PathBuf> {
    Ok(PathBuf::from(text(v)?))
}
fn verify(p: &Path, sha: &Value) -> Result<()> {
    if !p.is_absolute() || pin(p)? != text(sha)? {
        return Err(fail("retained case artifact pin differs"));
    }
    Ok(())
}

/// Owner host keeps this pending one-use object across a confirmation UI.
/// The user-facing request is natural language; paths are resolved from the
/// already accepted case source journal, never model arguments.
pub struct PendingCaseFamilyReview {
    pub receipt: Value,
    prepared: Option<LocalAgentMcp>,
    out: PathBuf,
    prior_summary: PathBuf,
    prior_summary_sha: String,
    prior_head: Value,
    native: PathBuf,
    native_sha: String,
    export_native: PathBuf,
    export_sha: String,
}

pub fn review_registered_case_families(
    host: &mut CompatibleHost,
    prompt: &str,
    prior_summary: &Path,
    prior_summary_sha: &str,
    out: &Path,
    allow_derived_local_source_text: bool,
) -> Result<PendingCaseFamilyReview> {
    if !allow_derived_local_source_text || !out.is_absolute() || out.exists() {
        return Err(fail(
            "explicit local review and fresh isolated owner output required",
        ));
    }
    verify(prior_summary, &json!(prior_summary_sha))?;
    let prior = read(prior_summary)?;
    if prior["schema"] != "tomoai.dxf-reconstructed-case/1"
        || prior["state"] != "case_paused_at_completed_stage"
        || prior["native_head"].is_null()
        || prior["ifc_export_performed"] == true
    {
        return Err(fail("paused isolated family-review case required"));
    }
    let row = prior["stages"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| r["stage"] == "family-review" && r["state"] == "completed")
        .ok_or_else(|| fail("actual case family catalog absent"))?;
    let catalog_path = path(&row["receipt_path"])?;
    verify(&catalog_path, &row["receipt_sha256"])?;
    let case_root = catalog_path
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| fail("case catalog owner"))?;
    let head = prior["native_head"].clone();
    let head_receipt = path(&head["receipt_path"])?;
    let head_cp = path(&head["checkpoint_path"])?;
    if !head_receipt.starts_with(case_root) || !head_cp.starts_with(case_root) {
        return Err(fail("native head not owned by case"));
    }
    verify(&head_receipt, &head["receipt_sha256"])?;
    verify(&head_cp, &head["checkpoint_sha256"])?;
    let config = read(&case_root.join("request.json"))?;
    let req = &config["request"];
    let native = path(&req["native"])?;
    let native_sha = text(&req["native_sha256"])?.to_owned();
    verify(&native, &json!(native_sha))?;
    let (export_native, export_sha) = if req["export_native"].is_null() {
        (native.clone(), native_sha.clone())
    } else {
        (
            path(&req["export_native"])?,
            text(&req["export_native_sha256"])?.to_owned(),
        )
    };
    verify(&export_native, &json!(export_sha))?;
    let catalog = read(&catalog_path)?;
    if catalog["schema"] != "tomoai.dxf-case-family-catalog/1" {
        return Err(fail("case catalog schema"));
    }
    let mut request = catalog["host_request"].clone();
    fs::create_dir(out).map_err(|_| fail("fresh owner review directory"))?;
    request["out"] = json!(out.join("mcp-session"));
    let review: RegisteredSourceFamilyReview = host.run_registered_source_family_review(
        prompt,
        &raw(&request)?,
        allow_derived_local_source_text,
    )?;
    let receipt = review.receipt.clone();
    let prepared = review.into_prepared_mcp();
    write(&out.join("review-result.json"), &receipt)?;
    Ok(PendingCaseFamilyReview {
        receipt,
        prepared,
        out: out.to_path_buf(),
        prior_summary: prior_summary.to_path_buf(),
        prior_summary_sha: prior_summary_sha.to_owned(),
        prior_head: head,
        native,
        native_sha,
        export_native,
        export_sha,
    })
}
impl PendingCaseFamilyReview {
    /// Explicit confirmation of this same pending proposal. A decline leaves the
    /// session available; a confirmed attempt consumes it and never replays.
    pub fn approve(&mut self, owner_confirmed: bool) -> Result<Value> {
        if !owner_confirmed {
            return Ok(
                json!({"state":"awaiting_isolated_draft_approval","native_geometry_written":false,"apply_performed":false}),
            );
        }
        verify(&self.prior_summary, &json!(self.prior_summary_sha))?;
        let old_receipt = path(&self.prior_head["receipt_path"])?;
        verify(&old_receipt, &self.prior_head["receipt_sha256"])?;
        let old_cp = path(&self.prior_head["checkpoint_path"])?;
        verify(&old_cp, &self.prior_head["checkpoint_sha256"])?;
        let mut mcp = self
            .prepared
            .take()
            .ok_or_else(|| fail("no pending one-use owner proposal"))?;
        let draft = execute_registered_source_family_stage(
            &mut mcp,
            &SourceFamilyStageHost {
                native: &self.native,
                native_sha256: &self.native_sha,
                out: &self.out.join("family-stage"),
                isolated_draft_approved: true,
            },
        )?;
        write(&self.out.join("family-stage-receipt.json"), &draft)?;
        let append = run_append_request(&raw(
            &json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":self.native,"native_sha256":self.native_sha,"out":self.out.join("append"),"prior":{"receipt_path":old_receipt,"receipt_sha256":self.prior_head["receipt_sha256"]},"stages":[{"component_draft_path":draft["component_draft_path"],"component_draft_sha256":draft["component_draft_sha256"],"checkpoint_path":draft["checkpoint_path"],"checkpoint_sha256":draft["checkpoint_sha256"]}]}),
        )?)?;
        let cp = path(&append["native_checkpoint_path"])?;
        verify(&cp, &append["native_checkpoint_sha256"])?;
        let append_receipt = self.out.join("append/progressive-component-draft.json");
        let native_head = json!({"receipt_path":append_receipt,"receipt_sha256":pin(&append_receipt)?,"checkpoint_path":cp,"checkpoint_sha256":append["native_checkpoint_sha256"],"logical_component_count":append["logical_component_count"],"native_occurrence_count":append["actual_native_occurrence_count"]});
        // The native successor is published before exchange, so a known IFC
        // failure cannot lose the owner's accepted local draft.
        write(&self.out.join("native-successor.json"), &native_head)?;
        let exported = export_cad2bim_ifc_progressive(
            &append_receipt,
            &cp,
            &self.export_native,
            &self.export_sha,
            &self.out.join("ifc"),
        );
        verify(&old_cp, &self.prior_head["checkpoint_sha256"])?;
        verify(&old_receipt, &self.prior_head["receipt_sha256"])?;
        let result = match exported {
            Ok(v) => {
                json!({"state":"source_bound_partial_ifc_ready","native_head":native_head,"ifc":{"receipt":v.result,"receipt_path":self.out.join("ifc/result.json")},"prior_summary_sha256":self.prior_summary_sha,"prior_case_unchanged":true,"source_reconstruction_replayed":false,"apply_performed":false,"provider_calls_during_approval":0,"review_provider_boundary_attempts":self.receipt["provider_boundary_attempts"],"review_reported_tokens":self.receipt["reported_tokens"],"review_receipt_path":self.out.join("review-result.json"),"review_receipt_sha256":pin(&self.out.join("review-result.json"))?,"actual_remote_model_calls":0,"complete_reconstruction_claim":false})
            }
            Err(f) => {
                json!({"state":"source_bound_native_candidate_ready","native_head":native_head,"ifc_fault":{"code":f.code,"message":f.message},"prior_summary_sha256":self.prior_summary_sha,"prior_case_unchanged":true,"source_reconstruction_replayed":false,"apply_performed":false,"provider_calls_during_approval":0,"review_provider_boundary_attempts":self.receipt["provider_boundary_attempts"],"review_reported_tokens":self.receipt["reported_tokens"],"review_receipt_path":self.out.join("review-result.json"),"review_receipt_sha256":pin(&self.out.join("review-result.json"))?,"actual_remote_model_calls":0,"complete_reconstruction_claim":false})
            }
        };
        write(&self.out.join("case-family-successor.json"), &result)?;
        Ok(result)
    }
}
