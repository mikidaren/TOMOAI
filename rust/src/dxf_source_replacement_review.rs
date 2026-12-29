//! Owner-confirmed source alternatives, isolated native successor only.
//! Uses the existing progressive retirement and append transactions.
use super::*;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    prior: Prior,
    replacement: Stage,
    old_component_id: String,
    replacement_component_id: String,
    reason: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prepare {
    schema: String,
    selection: Selection,
    out: PathBuf,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Apply {
    schema: String,
    proposal: PathBuf,
    proposal_sha256: String,
    current_checkpoint_sha256: String,
    current_revision: u64,
    old_component_id: String,
    replacement_component_id: String,
    owner_confirmed: bool,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
}
fn parse<T: serde::de::DeserializeOwned>(raw: &[u8]) -> Result<T> {
    serde_json::from_value(
        crate::request::strict_json_bounded(raw, 1024 * 1024)
            .map_err(|_| bad("source replacement JSON"))?,
    )
    .map_err(|_| bad("source replacement fields"))
}
fn components(d: &Value) -> Result<&Vec<Value>> {
    d["accepted_component_candidates"]
        .as_array()
        .ok_or_else(|| bad("source replacement components"))
}
fn source_refs(c: &Value) -> bool {
    c["source_segment_references"].as_array().is_some_and(|r| {
        !r.is_empty()
            && r.iter().all(|v| {
                v["source_sha256"].as_str().is_some_and(|s| s.len() == 64)
                    && v["native_record_receipt_sha256"]
                        .as_str()
                        .is_some_and(|s| s.len() == 64)
            })
    })
}
fn candidate(s: &Selection) -> Result<Value> {
    if s.reason.trim().is_empty() || s.old_component_id == s.replacement_component_id {
        return Err(bad(
            "distinct source alternative and review reason required",
        ));
    }
    let prior = read(&s.prior.receipt_path, &s.prior.receipt_sha256)?;
    if prior["schema"] != "tomoai.dxf-progressive-component-draft/1"
        || prior["native_graph_verified"] != true
        || prior["retired_components"]
            .as_array()
            .is_some_and(|r| r.iter().any(|c| c["component_id"] == s.old_component_id))
    {
        return Err(bad("current live progressive source receipt required"));
    }
    let path = Path::new(
        prior["native_checkpoint_path"]
            .as_str()
            .ok_or_else(|| bad("prior checkpoint path"))?,
    );
    let pin = prior["native_checkpoint_sha256"]
        .as_str()
        .ok_or_else(|| bad("prior checkpoint pin"))?;
    let cp = read_checkpoint(path, pin)?;
    let rev = revision(&cp)?;
    if prior["native_revision"] != rev {
        return Err(bad("prior revision differs"));
    }
    let mut old = None;
    for st in prior["stages"]
        .as_array()
        .ok_or_else(|| bad("prior stages"))?
    {
        let d = read(
            Path::new(
                st["component_draft_path"]
                    .as_str()
                    .ok_or_else(|| bad("stage draft path"))?,
            ),
            st["component_draft_sha256"]
                .as_str()
                .ok_or_else(|| bad("stage draft pin"))?,
        )?;
        for c in components(&d)?
            .iter()
            .filter(|c| c["component_id"] == s.old_component_id)
        {
            if old.is_some() {
                return Err(bad("ambiguous prior logical component"));
            }
            let b = bindings(&json!({"accepted_component_candidates":[c]}), &cp)?;
            let known = st["occurrence_bindings"]
                .as_array()
                .ok_or_else(|| bad("prior bindings"))?;
            if b.is_empty() || !b.iter().all(|v| known.contains(v)) {
                return Err(bad("prior occurrence changed"));
            }
            old = Some(c.clone());
        }
    }
    let old = old.ok_or_else(|| bad("old logical component not live"))?;
    let d = read(
        &s.replacement.component_draft_path,
        &s.replacement.component_draft_sha256,
    )?;
    let next = read_checkpoint(
        &s.replacement.checkpoint_path,
        &s.replacement.checkpoint_sha256,
    )?;
    if d["schema"] != "tomoai.dxf-component-draft/1"
        || d["native_geometry_written"] != true
        || d["native_checkpoint_sha256"] != s.replacement.checkpoint_sha256
        || d["native_result"]["native_document"]["native_graph_verified"] != true
        || d["wall_replacement_lineage"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
    {
        return Err(bad("actual independent native replacement draft required"));
    }
    // Initial apply accepts one independently generated logical alternative.
    // Appending a multi-candidate stage would import unapproved alternatives.
    let [new] = components(&d)?.as_slice() else {
        return Err(bad("prepare one logical alternative per proposal stage"));
    };
    revision(&next)?;
    let b = bindings(&d, &next)?;
    let expected_roots = b
        .iter()
        .filter_map(|r| r["actual_instance_path"][0].as_str())
        .collect::<BTreeSet<_>>();
    let actual_roots = graph(&next)?["instances"]
        .as_array()
        .ok_or_else(|| bad("alternative actual roots"))?
        .iter()
        .filter_map(|r| r["id"].as_str())
        .collect::<BTreeSet<_>>();
    if actual_roots != expected_roots {
        return Err(bad("alternative contains other native roots"));
    }
    if b.is_empty()
        || new["component_id"] != s.replacement_component_id
        || old["class"] != new["class"]
        || old["nominal_level_elevation_mm"] != new["nominal_level_elevation_mm"]
        || !source_refs(&old)
        || !source_refs(new)
    {
        return Err(bad(
            "replacement class, level or actual source evidence differs",
        ));
    }
    if let Some(refs) =
        new["source_role_context"].get("actual_original_face_source_segment_references")
    {
        if refs != &old["source_segment_references"] {
            return Err(bad("alternative original face lineage differs"));
        }
    }
    Ok(
        json!({"schema":"tomoai.source-replacement-review/1","selection":s,
        "state":"awaiting_explicit_owner_confirmation","source_checkpoint_sha256":pin,"source_revision":rev,
        "old_component_id":s.old_component_id,"old_native_occurrences":old["native_occurrences"],
        "replacement_component_id":s.replacement_component_id,
        "old_component":old,"replacement_component":new,
        "native_undo_steps":2,"single_native_undo":false,"project_write_authorized":false,
        "physical_registration_verified":false,"measurement_verified":false}),
    )
}
pub fn run_replacement_prepare(raw: &[u8]) -> Result<Value> {
    let req: Prepare = parse(raw)?;
    if req.schema != "tomoai.source-replacement-prepare-request/1" || !req.out.is_absolute() {
        return Err(bad("replacement prepare request"));
    }
    let proposal = candidate(&req.selection)?;
    fs::create_dir(&req.out).map_err(|_| bad("fresh source review directory"))?;
    fs::write(
        req.out.join("source-replacement-review.json"),
        serde_json::to_vec(&proposal).map_err(|_| bad("source review encoding"))?,
    )
    .map_err(|_| bad("source review publication"))?;
    Ok(proposal)
}
pub fn run_replacement_apply(raw: &[u8]) -> Result<Value> {
    let req: Apply = parse(raw)?;
    if req.schema != "tomoai.source-replacement-apply-request/1" || !req.owner_confirmed {
        return Err(bad("explicit owner confirmation required"));
    }
    let proposal = read(&req.proposal, &req.proposal_sha256)?;
    apply_review(req, proposal, None)
}
fn apply_review(req: Apply, proposal: Value, catalog_selection: Option<Value>) -> Result<Value> {
    let selection: Selection = serde_json::from_value(proposal["selection"].clone())
        .map_err(|_| bad("source review selection"))?;
    if candidate(&selection)? != proposal
        || proposal["source_checkpoint_sha256"] != req.current_checkpoint_sha256
        || proposal["source_revision"] != req.current_revision
        || selection.old_component_id != req.old_component_id
        || selection.replacement_component_id != req.replacement_component_id
    {
        return Err(bad("stale or different source replacement review"));
    }
    let approved = json!({"old_component_id":selection.old_component_id,"replacement_component_id":selection.replacement_component_id,
        "old_native_occurrences":proposal["old_native_occurrences"],"review_sha256":req.proposal_sha256,
        "reason":selection.reason,"replacement_source_segment_references":proposal["replacement_component"]["source_segment_references"],
        "owner_confirmed":true,"review_catalog_selection":catalog_selection});
    let r = json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":req.native,
        "native_sha256":req.native_sha256,"out":req.out,"prior":selection.prior,"stages":[selection.replacement]});
    run_append(
        &serde_json::to_vec(&r).map_err(|_| bad("confirmed source replacement encoding"))?,
        Some(&approved),
    )
}

/// Review independent alternatives together, but choose exactly one for the
/// current checkpoint. After a successful edit, remaining choices require a
/// new catalog against the new native head. No implicit batch approval.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogPrepare {
    schema: String,
    selections: Vec<Selection>,
    out: PathBuf,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogApply {
    schema: String,
    catalog: PathBuf,
    catalog_sha256: String,
    selected_review_id: String,
    current_checkpoint_sha256: String,
    current_revision: u64,
    owner_confirmed: bool,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
}
fn review_id(proposal: &Value) -> Result<String> {
    Ok(crate::agent_loop::hash(
        &serde_json::to_vec(proposal).map_err(|_| bad("candidate review encoding"))?,
    ))
}
pub fn run_replacement_catalog_prepare(raw: &[u8]) -> Result<Value> {
    let req: CatalogPrepare = parse(raw)?;
    if req.schema != "tomoai.source-replacement-catalog-prepare-request/1"
        || req.selections.is_empty()
        || !req.out.is_absolute()
    {
        return Err(bad("source review catalog request"));
    }
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();
    let first = &req.selections[0];
    for s in &req.selections {
        if s.prior.receipt_path != first.prior.receipt_path
            || s.prior.receipt_sha256 != first.prior.receipt_sha256
        {
            return Err(bad("alternatives must review the same current source head"));
        }
        let proposal = candidate(s)?;
        let id = review_id(&proposal)?;
        if !seen.insert(id.clone()) {
            return Err(bad("duplicate source replacement review"));
        }
        entries.push(json!({"review_id":id,"proposal":proposal}));
    }
    let result = json!({"schema":"tomoai.source-replacement-catalog/1","state":"awaiting_explicit_owner_confirmation",
        "source_checkpoint_sha256":entries[0]["proposal"]["source_checkpoint_sha256"],"source_revision":entries[0]["proposal"]["source_revision"],
        "entries":entries,"candidate_count":entries.len(),"one_choice_per_current_head":true,
        "single_native_undo":false,"native_undo_steps_per_choice":2,"project_write_authorized":false});
    fs::create_dir(&req.out).map_err(|_| bad("fresh source catalog directory"))?;
    fs::write(
        req.out.join("source-replacement-catalog.json"),
        serde_json::to_vec(&result).map_err(|_| bad("source catalog encoding"))?,
    )
    .map_err(|_| bad("source catalog publication"))?;
    Ok(result)
}
pub fn run_replacement_catalog_apply(raw: &[u8]) -> Result<Value> {
    let req: CatalogApply = parse(raw)?;
    if req.schema != "tomoai.source-replacement-catalog-apply-request/1" || !req.owner_confirmed {
        return Err(bad("explicit owner selection required"));
    }
    let catalog = read(&req.catalog, &req.catalog_sha256)?;
    if catalog["schema"] != "tomoai.source-replacement-catalog/1"
        || catalog["source_checkpoint_sha256"] != req.current_checkpoint_sha256
        || catalog["source_revision"] != req.current_revision
    {
        return Err(bad("stale source review catalog"));
    }
    let entries = catalog["entries"]
        .as_array()
        .ok_or_else(|| bad("source catalog entries"))?;
    let selected = entries
        .iter()
        .filter(|e| e["review_id"] == req.selected_review_id)
        .collect::<Vec<_>>();
    let [entry] = selected.as_slice() else {
        return Err(bad("exactly one source review choice required"));
    };
    let proposal = entry["proposal"].clone();
    if review_id(&proposal)? != req.selected_review_id {
        return Err(bad("source review choice identity differs"));
    }
    let selection: Selection = serde_json::from_value(proposal["selection"].clone())
        .map_err(|_| bad("source catalog selection"))?;
    let approval = json!({"catalog_sha256":req.catalog_sha256,"selected_review_id":req.selected_review_id,"candidate_count":entries.len(),"one_choice_per_current_head":true});
    apply_review(
        Apply {
            schema: "tomoai.source-replacement-apply-request/1".into(),
            proposal: req.catalog,
            proposal_sha256: req.selected_review_id,
            current_checkpoint_sha256: req.current_checkpoint_sha256,
            current_revision: req.current_revision,
            old_component_id: selection.old_component_id,
            replacement_component_id: selection.replacement_component_id,
            owner_confirmed: req.owner_confirmed,
            native: req.native,
            native_sha256: req.native_sha256,
            out: req.out,
        },
        proposal,
        Some(approval),
    )
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseSuccessorExport {
    schema: String,
    prior_summary: PathBuf,
    prior_summary_sha256: String,
    successor: Prior,
    export_native: PathBuf,
    export_native_sha256: String,
    out: PathBuf,
}
#[cfg(not(target_arch = "wasm32"))]
pub fn run_case_successor_export(raw: &[u8]) -> Result<Value> {
    let req: CaseSuccessorExport = parse(raw)?;
    if req.schema != "tomoai.source-replacement-case-export-request/1"
        || !req.out.is_absolute()
        || req.out.exists()
    {
        return Err(bad("fresh corrected case export request"));
    }
    let summary = read(&req.prior_summary, &req.prior_summary_sha256)?;
    if summary["schema"] != "tomoai.dxf-reconstructed-case/1" {
        return Err(bad("actual reconstructed case summary required"));
    }
    let h = &summary["native_head"];
    let prior_path = Path::new(
        h["receipt_path"]
            .as_str()
            .ok_or_else(|| bad("case prior receipt path"))?,
    );
    let prior_pin = h["receipt_sha256"]
        .as_str()
        .ok_or_else(|| bad("case prior receipt pin"))?;
    let prior = read(prior_path, prior_pin)?;
    let next = read(&req.successor.receipt_path, &req.successor.receipt_sha256)?;
    let cp_pin = h["checkpoint_sha256"]
        .as_str()
        .ok_or_else(|| bad("case prior checkpoint pin"))?;
    let old_cp = Path::new(
        h["checkpoint_path"]
            .as_str()
            .ok_or_else(|| bad("case prior checkpoint path"))?,
    );
    let old = read_checkpoint(old_cp, cp_pin)?;
    let new_cp = Path::new(
        next["native_checkpoint_path"]
            .as_str()
            .ok_or_else(|| bad("case successor checkpoint path"))?,
    );
    let new_pin = next["native_checkpoint_sha256"]
        .as_str()
        .ok_or_else(|| bad("case successor checkpoint pin"))?;
    let new = read_checkpoint(new_cp, new_pin)?;
    let old_rev = revision(&old)?;
    if prior["schema"] != "tomoai.dxf-progressive-component-draft/1"
        || next["schema"] != prior["schema"]
        || prior["native_graph_verified"] != true
        || next["native_graph_verified"] != true
        || prior["native_checkpoint_sha256"] != cp_pin
        || prior["native_revision"] != old_rev
        || revision(&new)? != old_rev + 2
        || next["native_revision"] != old_rev + 2
    {
        return Err(bad("case successor native identity differs"));
    }
    // The current single-choice action adds one correction, append, source
    // stage and retirement. Existing journal receipts must remain untouched.
    for field in [
        "stages",
        "correction_proofs",
        "append_receipts",
        "retired_components",
    ] {
        let a = prior[field]
            .as_array()
            .ok_or_else(|| bad("case prior progressive receipts"))?;
        let b = next[field]
            .as_array()
            .ok_or_else(|| bad("case successor progressive receipts"))?;
        if b.len() != a.len() + 1 || !b.starts_with(a) {
            return Err(bad("case successor changed previous stage lineage"));
        }
    }
    let correction = next["correction_proofs"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    let append = next["append_receipts"].as_array().unwrap().last().unwrap();
    let retirement = next["retired_components"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    if correction["before_checkpoint_sha256"] != cp_pin
        || correction["after_checkpoint_sha256"] != append["target_before_sha256"]
        || append["successor_checkpoint_sha256"] != new_pin
        || correction["actual_prior_nonselected_geometry_verified"] != true
        || append["actual_prior_graph_and_history_preserved"] != true
        || retirement["source_reclassification_evidence"]["basis"]
            != "owner_confirmed_source_replacement"
        || retirement["source_reclassification_evidence"]["source_review"]["owner_confirmed"]
            != true
    {
        return Err(bad(
            "case successor lacks confirmed native correction chain",
        ));
    }
    let exported = crate::cad2bim_ifc_progressive_mapping::export_cad2bim_ifc_progressive(
        &req.successor.receipt_path,
        new_cp,
        &req.export_native,
        &req.export_native_sha256,
        &req.out,
    )?;
    if exported.result["actual_ifc_exported"] != true
        || exported.result["source_checkpoint_sha256"] != new_pin
        || digest_file(
            old_cp,
            crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
        )? != cp_pin
        || digest_file(prior_path, 128 * 1024 * 1024)? != prior_pin
        || digest_file(&req.prior_summary, 128 * 1024 * 1024)? != req.prior_summary_sha256
    {
        return Err(bad("corrected case IFC receipt or prior source differs"));
    }
    let result = json!({"schema":"tomoai.dxf-reconstructed-case-successor/1",
        "prior_summary":req.prior_summary,"prior_summary_sha256":req.prior_summary_sha256,"prior_native_head":h,
        "native_head":{"checkpoint_path":new_cp,"checkpoint_sha256":new_pin,"native_revision":next["native_revision"],"receipt_path":req.successor.receipt_path,"receipt_sha256":req.successor.receipt_sha256,"logical_component_count":next["logical_component_count"],"native_occurrence_count":next["actual_native_occurrence_count"]},
        "ifc":exported.result,"state":"source_bound_corrected_case_ifc_ready","prior_case_unchanged":true,
        "source_reconstruction_performed":false,"provider_calls":0,"physical_registration_verified":false,
        "measurement_verified":false,"complete_reconstruction_claim":false});
    fs::write(
        req.out.join("case-successor.json"),
        serde_json::to_vec(&result).map_err(|_| bad("case successor encoding"))?,
    )
    .map_err(|_| bad("case successor publication"))?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "dxf_source_replacement_mcp.rs"]
mod replacement_mcp;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use replacement_mcp::{
    tool_schema as source_replacement_tool_schema, TOOL as SOURCE_REPLACEMENT_TOOL,
};
#[cfg(not(target_arch = "wasm32"))]
pub use replacement_mcp::{PendingSourceReplacement, SourceReplacementSession};
