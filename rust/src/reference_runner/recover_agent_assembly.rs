//! Explicit host-local publication of a previously accepted flat draft after
//! a separately performed, verified native atomic document assembly.
//! This function never invokes a model, native executable or geometry builder.
use super::*;
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    failed_draft: PathBuf,
    failed_run_receipt: PathBuf,
    failed_run_receipt_sha256: String,
    source_checkpoint_sha256: String,
    recovered_checkpoint: PathBuf,
    recovered_checkpoint_sha256: String,
    physical_batch: PathBuf,
    physical_batch_sha256: String,
    native_receipt: PathBuf,
    native_receipt_sha256: String,
    native_cli: PathBuf,
    native_cli_sha256: String,
    out: PathBuf,
}
fn parse(raw: &[u8]) -> Result<Value> {
    serde_json::from_slice(raw).map_err(|_| bad("recovery artifact JSON"))
}
fn canon(p: &Path) -> Result<PathBuf> {
    if !p.is_absolute() {
        return Err(bad("absolute host-selected recovery path required"));
    }
    fs::canonicalize(p).map_err(|_| bad("recovery path unavailable"))
}
fn read_pinned(
    pins: &mut Vec<InputPin>,
    p: &Path,
    cap: usize,
    sha: Option<&str>,
) -> Result<Vec<u8>> {
    pin_read(pins, canon(p)?, cap, sha)
}
pub fn recover(raw: &[u8], allowed: bool) -> Result<Value> {
    if !allowed {
        return Err(bad(
            "explicit new isolated draft recovery approval required",
        ));
    }
    let r: Request = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 32768)
            .map_err(|_| bad("strict recovery request"))?,
    )
    .map_err(|_| bad("recovery request fields"))?;
    if r.schema != "tomoai.recover-agent-assembly/1"
        || !r.out.is_absolute()
        || r.out.exists()
        || !r.native_cli.is_absolute()
        || digest_file(&r.native_cli, 1024 * 1024 * 1024)? != r.native_cli_sha256
    {
        return Err(bad(
            "fresh output and pinned actual recovery carrier required",
        ));
    }
    let failed = canon(&r.failed_draft)?;
    if failed.join("agent-draft-result.json").exists() {
        return Err(bad("original draft already has a completed result"));
    }
    let mut pins = Vec::new();
    let failed_raw = read_pinned(
        &mut pins,
        &r.failed_run_receipt,
        4 * 1024 * 1024,
        Some(&r.failed_run_receipt_sha256),
    )?;
    let failed_receipt = parse(&failed_raw)?;
    let candidate_raw = read_pinned(
        &mut pins,
        &failed.join("agent-candidate.json"),
        8 * 1024 * 1024,
        None,
    )?;
    let candidate = parse(&candidate_raw)?;
    let binding_raw = read_pinned(
        &mut pins,
        &failed.join("agent-binding.json"),
        1024 * 1024,
        None,
    )?;
    let binding = parse(&binding_raw)?;
    let candidate_sha = digest(&candidate_raw);
    if failed_receipt["outcome"]["state"] != "prepared_draft"
        || failed_receipt["outcome"]["receipt_id"] != binding["receipt_id"]
        || failed_receipt["prepared_draft"] != candidate
        || failed_receipt["automatic_replay_authorized"] != false
        || failed_receipt["native_draft"]["state"] != "isolated_execution_refused_or_failed"
        || failed_receipt["native_draft"]["verified_native_draft_available"] != false
        || failed_receipt["native_draft"]["isolated_partial_artifacts_may_exist"] != true
        || binding["tool"] != "component_layout"
        || binding["plan_sha256"] != candidate_sha
        || candidate["schema"] != "tomoai.component-layout-plan/1"
        || candidate["execution_authorized"] != false
        || candidate["actual_geometry_generated"] != false
        || candidate["evidence"]["state"] != "explicit_concept"
        || candidate["document_manifest_template"]["schema"]
            != "tomoai.reference-document-assembly/1"
        || !candidate["document_manifest_template"]["checkpoint_sha256"].is_null()
        || candidate.get("fixed_window_families").is_some()
        || candidate.get("declared_support").is_some()
        || candidate.get("spatial_scope_receipt").is_some()
        || binding["source_evidence"]
            .get("reported_envelope")
            .is_some()
    {
        return Err(bad(
            "retained accepted flat concept and failed native assembly required",
        ));
    }
    let events = failed_receipt["mcp_journal"]["events"]
        .as_array()
        .ok_or_else(|| bad("retained accepted journal absent"))?;
    let mut admitted = false;
    for e in events {
        if e["event"] == "prepared_receipts_invalidated_by_new_evidence" {
            admitted = false;
        }
        if e["event"] == "mcp_tool_receipt"
            && e["receipt_id"] == binding["receipt_id"]
            && e["candidate_ready"] == true
            && e["tool"] == binding["tool"]
            && e["sha256"] == binding["plan_sha256"]
            && e["args_sha256"] == binding["arguments_sha256"]
            && e["result_schema"] == candidate["schema"]
        {
            admitted = true;
        }
    }
    if !admitted {
        return Err(bad(
            "accepted retained journal receipt does not bind candidate",
        ));
    }
    let seed_path = canon(&failed.join("geometry/master.checkpoint.json"))?;
    let seed = read_pinned(
        &mut pins,
        &seed_path,
        MAX_CP,
        Some(&r.source_checkpoint_sha256),
    )?;
    let old_doc_source = read_pinned(
        &mut pins,
        &failed.join("document/source.checkpoint.json"),
        MAX_CP,
        Some(&r.source_checkpoint_sha256),
    )?;
    if seed != old_doc_source {
        return Err(bad("failed assembly source differs from retained geometry"));
    }
    let geometry_raw = read_pinned(
        &mut pins,
        &failed.join("geometry/run-report.json"),
        4 * 1024 * 1024,
        None,
    )?;
    let geometry = parse(&geometry_raw)?;
    let geometry_plan_raw = read_pinned(
        &mut pins,
        &failed.join("geometry/plan.json"),
        8 * 1024 * 1024,
        None,
    )?;
    let geometry_plan = parse(&geometry_plan_raw)?;
    let mut expected_assembly = candidate["assembly_plan"].clone();
    expected_assembly["protected_voids"] = json!([]);
    if geometry_plan != expected_assembly
        || geometry["schema"] != "tomoai.reference-run/1"
        || geometry["state"] != "isolated_native_archive_created"
        || geometry["checkpoint_sha256"] != r.source_checkpoint_sha256
        || geometry["actual_geometry_generated"] != true
        || geometry["project_write_authorized"] != false
        || geometry["observed_native_archive_topology"] != true
    {
        return Err(bad("retained geometry report/plan differs"));
    }
    let rev = geometry["native_revision"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| bad("retained geometry revision"))?;
    let (seed_sha, bodies, bounds) = archive(&seed_path, rev)?;
    let cmds = crate::parametric_building::delta_commands(&candidate["assembly_plan"])?;
    if seed_sha != r.source_checkpoint_sha256
        || bodies.keys().ne(cmds.keys())
        || geometry["component_count"] != bodies.len()
    {
        return Err(bad("retained geometry source inventory differs"));
    }
    for (id, c) in &cmds {
        let expected = command_bbox(c)?;
        let a = bounds[id];
        if (0..3)
            .any(|k| (a.0[k] - expected.0[k]).abs() > 1e-9 || (a.1[k] - expected.1[k]).abs() > 1e-9)
        {
            return Err(bad(
                "retained native geometry differs from accepted seed bounds",
            ));
        }
    }
    let (world, voids) = verify_world(&candidate, &bounds)?;
    let mut manifest = candidate["document_manifest_template"].clone();
    manifest["checkpoint_sha256"] = json!(seed_sha);
    let plan = crate::reference_document_assembly::prepare(&encode(&manifest)?, &seed)?;
    let failed_plan_raw = read_pinned(
        &mut pins,
        &failed.join("document/document-plan.json"),
        8 * 1024 * 1024,
        None,
    )?;
    if parse(&failed_plan_raw)? != plan {
        return Err(bad("failed document plan differs from accepted geometry"));
    }
    let next = read_pinned(
        &mut pins,
        &r.recovered_checkpoint,
        MAX_CP,
        Some(&r.recovered_checkpoint_sha256),
    )?;
    let physical_raw = read_pinned(
        &mut pins,
        &r.physical_batch,
        8 * 1024 * 1024,
        Some(&r.physical_batch_sha256),
    )?;
    let physical = parse(&physical_raw)?;
    if physical != crate::reference_document_assembly::physical_batch(&plan, &seed, true)?
        || physical == plan["batch"]
    {
        return Err(bad(
            "actual recovery physical batch differs from atomic logical translation",
        ));
    }
    let receipt_raw = read_pinned(
        &mut pins,
        &r.native_receipt,
        65536,
        Some(&r.native_receipt_sha256),
    )?;
    let receipt = parse(&receipt_raw)?;
    let mut document = crate::reference_document_assembly::verify(&plan, &seed, &next)?;
    if document["native_checkpoint_sha256"] != r.recovered_checkpoint_sha256
        || document["atomic_assembly"]["physical_mode"] != "atomic_flat_block_assembly"
        || receipt["ok"] != true
        || receipt["base_revision"] != physical["expected_revision"]
        || receipt["revision"] != document["native_revision"]
        || receipt["command_count"] != document["atomic_assembly"]["physical_native_command_count"]
        || receipt["body_count"] != document["live_root_body_count"]
    {
        return Err(bad("actual atomic recovery receipt or graph differs"));
    }
    document["native_receipt"] = receipt;
    document["native_cli_sha256"] = json!(r.native_cli_sha256);
    document["actual_native_document_written"] = json!(true);
    document["project_write_authorized"] = json!(false);
    let mut result = json!({"schema":"tomoai.agent-isolated-draft/1","state":"isolated_native_document_verified","candidate_sha256":candidate_sha,"binding":binding,"geometry":geometry,"native_document":document,"actual_geometry_generated":true,"actual_occurrence_bounds_checked":world,"protected_voids_checked":voids,"project_write_authorized":false,"live_desktop_verified":false,"independent_step_readback_measured":false,"verified_recovery":{"prior_failed_receipt_sha256":r.failed_run_receipt_sha256,"source_checkpoint_sha256":r.source_checkpoint_sha256,"recovered_checkpoint_sha256":r.recovered_checkpoint_sha256,"physical_batch_sha256":r.physical_batch_sha256,"native_receipt_sha256":r.native_receipt_sha256,"geometry_regenerated":false,"remote_model_replayed":false,"native_invocations_during_recovery_publication":0,"original_draft_unchanged":true}});
    if let Some(review) = crate::preliminary_design_review::native_review(&candidate, &result) {
        result["preliminary_design_review"] = review;
    }
    verify_all_pins(&pins)?;
    if digest_file(&r.native_cli, 1024 * 1024 * 1024)? != r.native_cli_sha256 {
        return Err(bad("recovery native carrier pin changed"));
    }
    fs::create_dir(&r.out).map_err(|_| bad("fresh recovery output required"))?;
    let out = canon(&r.out)?;
    let geo = out.join("geometry");
    let doc = out.join("document");
    fs::create_dir(&geo).map_err(|_| bad("recovery geometry directory"))?;
    fs::create_dir(&doc).map_err(|_| bad("recovery document directory"))?;
    for (p, b) in [
        (out.join("agent-candidate.json"), candidate_raw.as_slice()),
        (out.join("agent-binding.json"), binding_raw.as_slice()),
        (geo.join("master.checkpoint.json"), seed.as_slice()),
        (geo.join("run-report.json"), geometry_raw.as_slice()),
        (geo.join("plan.json"), geometry_plan_raw.as_slice()),
        (doc.join("source.checkpoint.json"), seed.as_slice()),
        (doc.join("master.checkpoint.json"), next.as_slice()),
        (doc.join("document-plan.json"), failed_plan_raw.as_slice()),
        (doc.join("document.batch.json"), physical_raw.as_slice()),
        (doc.join("stage-000.stdout.json"), receipt_raw.as_slice()),
    ] {
        write_new(&p, b)?;
    }
    json_new(
        &doc.join("document-readback.json"),
        &result["native_document"],
    )?;
    verify_all_pins(&pins)?;
    json_new(&out.join("agent-draft-result.json"), &result)?;
    Ok(result)
}
