//! Cold continuation of a deliberately paused, independently accepted floor.
//! No request is carried across an unknown or in-flight provider boundary.
use crate::{
    reference_runner::progressive_floor::FloorHead,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ProfessionalFloorResumeRequest {
    pub prior_root: PathBuf,
    pub prior_complete_sha256: String,
    pub prior_contract_sha256: String,
    pub prior_schedule_sha256: String,
    pub paused_head_sha256: String,
}
pub(crate) struct ProfessionalFloorResume {
    pub prior_root: PathBuf,
    pub request: ProfessionalFloorResumeRequest,
    pub head: FloorHead,
    pub scheduled: Value,
    pub complete: Value,
    pub next_level: usize,
    pub rounds_left: usize,
    pub consumed: u64,
    pub elapsed_ms: u64,
    pub known_failure: Option<Value>,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn pin(root: &Path, p: &Path, sha: &str) -> Result<Value> {
    let path = fs::canonicalize(p).map_err(|_| bad("paused artifact missing"))?;
    if !path.starts_with(root)
        || crate::reference_runner::digest_file(&path, 32 * 1024 * 1024)? != sha
    {
        return Err(bad("paused artifact pin differs"));
    }
    let raw = fs::read(path).map_err(|_| bad("paused artifact read"))?;
    serde_json::from_slice(&raw).map_err(|_| bad("paused artifact JSON"))
}
fn num(v: &Value) -> Result<u64> {
    v.as_u64().ok_or_else(|| bad("known paused usage required"))
}
fn val(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| bad("paused pin/path required"))
}
fn ledger(root: &Path, rows: &[Value], contract: &Value) -> Result<u64> {
    let mut total = 0u64;
    for stage in rows {
        let builder = pin(
            root,
            Path::new(val(&stage["builder_receipt"])?),
            val(&stage["builder_receipt_sha256"])?,
        )?;
        let report = if stage["stage"] == "level_schedule" {
            &builder["provider_report"]
        } else {
            &builder
        };
        let receipts = report["provider_http_receipts"]
            .as_array()
            .ok_or_else(|| bad("paused builder receipts"))?;
        if report["token_usage_complete"] != true
            || receipts.len() as u64 != num(&stage["builder_boundary_attempts"])?
        {
            return Err(bad("paused builder boundary unknown"));
        }
        let mut subtotal = 0u64;
        for r in receipts {
            if r["state"] != "valid_reply"
                || r["usage_complete"] != true
                || r["requested_model"] != contract["model"]
                || r["provider"] != contract["provider"]
            {
                return Err(bad("paused builder receipt not resolved"));
            }
            subtotal = subtotal
                .checked_add(num(&r["reported_usage"]["total_tokens"])?)
                .ok_or_else(|| bad("paused token sum"))?;
        }
        if subtotal != num(&stage["builder_reported_tokens"])? {
            return Err(bad("paused builder usage differs"));
        }
        total = total
            .checked_add(subtotal)
            .ok_or_else(|| bad("paused token sum"))?;
        if stage["supervisor_receipt"].is_string() {
            let review = pin(
                root,
                Path::new(val(&stage["supervisor_receipt"])?),
                val(&stage["supervisor_receipt_sha256"])?,
            )?;
            let r = &review["provider_receipt"];
            if r["state"] != "valid_reply"
                || r["usage_complete"] != true
                || r["requested_model"] != contract["supervisor_model"]
                || r["provider"] != contract["supervisor_provider"]
                || stage["supervisor_boundary_attempts"] != 1
                || r["reported_usage"]["total_tokens"] != stage["supervisor_reported_tokens"]
            {
                return Err(bad("paused supervisor boundary unknown"));
            }
            total = total
                .checked_add(num(&stage["supervisor_reported_tokens"])?)
                .ok_or_else(|| bad("paused token sum"))?;
        } else if stage["supervisor_boundary_attempts"].as_u64().unwrap_or(0) > 0 {
            return Err(bad("paused supervisor receipt absent"));
        }
    }
    Ok(total)
}
/// Recognize only an actual, known local geometry rejection before a
/// native draft exists. A retained native draft must not be discarded by
/// this narrow rebuild-next-floor continuation.
pub(crate) fn known_unbuilt_failure(
    root: &Path,
    stage: &Value,
    level: &str,
) -> Result<Option<Value>> {
    let Some(path) = stage["builder_receipt"].as_str() else {
        return Ok(None);
    };
    let Some(sha) = stage["builder_receipt_sha256"].as_str() else {
        return Ok(None);
    };
    let path = Path::new(path);
    let b = pin(root, path, sha)?;
    if b["token_usage_complete"] != true
        || b["all_provider_responses_admitted"] != true
        || b["provider_streams_complete"] != true
        || b["actual_geometry_generated"] != false
        || !b["native_draft"].is_null()
        || stage["native"].is_object()
        || stage["floor_stage"].is_object()
        || path.parent().is_some_and(|p| p.join("native").exists())
    {
        return Ok(None);
    }
    let Some(events) = b["mcp_journal"]["events"].as_array() else {
        return Ok(None);
    };
    let Some(event) = events.iter().rev().find(|e| {
        e["event"] == "tool_request_not_admitted"
            && e["code"] == "invalid_intent"
            && e["tool"] == "component_layout"
            && e["message"].as_str().is_some_and(|s| {
                s.contains("positive volume overlap") || s.contains("protected void intrusion")
            })
    }) else {
        return Ok(None);
    };
    if b["outcome"]["state"] != "stopped" {
        return Ok(None);
    }
    Ok(Some(
        json!({"schema":"tomoai.known-unbuilt-floor-failure/1","level_id":level,"builder_receipt_sha256":sha,"tool":event["tool"],"code":event["code"],"message":event["message"],"failed_arguments_sha256":event["args_sha256"],"tool_receipt_id":event["receipt_id"],"known_local_geometry_rejection":true,"prior_native_draft_available":false,"next_action":"rebuild_only_unbuilt_current_floor_using_actual_failure_feedback","source_consistency_verified":false,"automatic_replay_authorized":false}),
    ))
}
/// Read-only owner inspection; an unsuccessful local validation is never a
/// claim or permission to retry. Starting still uses the same full loader.
pub(crate) fn inspect(
    req: &ProfessionalFloorResumeRequest,
    expected_contract: &Value,
) -> Result<Value> {
    let root =
        fs::canonicalize(&req.prior_root).map_err(|_| bad("paused owner run unavailable"))?;
    let professional = root.join("professional");
    let contract = pin(
        &root,
        &professional.join("resume-contract.json"),
        &req.prior_contract_sha256,
    )?;
    if contract != *expected_contract {
        return Err(bad("paused source/roles/grants/budget contract changed"));
    }
    let complete = pin(
        &root,
        &professional.join("complete.json"),
        &req.prior_complete_sha256,
    )?;
    let ineligible = |reason: &str| {
        json!({
            "eligible":false, "reason":reason, "state":complete["state"],
            "token_usage_complete":complete["token_usage_complete"],
            "prior_reported_tokens":complete["reported_tokens"],
            "automatic_replay_authorized":false,
        })
    };
    if complete["token_usage_complete"] != true {
        return Ok(ineligible("unknown_provider_usage_or_transport"));
    }
    if !complete["floor_continuation"].is_null() {
        return Ok(ineligible("continuation_segment_already_used"));
    }
    if root.parent().is_some_and(|owner| {
        owner
            .join(format!(
                ".floor-continuation-{}.json",
                req.prior_complete_sha256
            ))
            .exists()
    }) {
        return Ok(ineligible("already_claimed"));
    }
    if complete["state"] == "floor_review_incomplete"
        && !complete["recovery_head_sha256"].is_string()
    {
        let row = complete["stage_receipts"]
            .as_array()
            .and_then(|rows| rows.last());
        let retained = row.is_some_and(|r| {
            r["actual_geometry_generated"] == true
                || r["native"].is_object()
                || r["floor_stage"].is_object()
                || r["latest_verified_native"].is_object()
        });
        return Ok(ineligible(if retained {
            "retained_unaccepted_native_floor"
        } else {
            "no_verified_recovery_boundary"
        }));
    }
    if complete["state"] != "floor_workflow_paused"
        && complete["state"] != "floor_review_incomplete"
    {
        return Ok(ineligible("no_verified_recovery_boundary"));
    }
    let resume = load(req, &contract)?;
    let workflow = &resume.complete["progressive_floor_workflow"];
    let mut levels = workflow["planned_levels"]
        .as_array()
        .ok_or_else(|| bad("paused levels"))?
        .clone();
    levels.sort_by_key(|l| l["elevation_mm"].as_i64());
    Ok(json!({
        "eligible":true,
        "reason": if resume.known_failure.is_some() {"known_unbuilt_floor_recovery"} else {"clean_accepted_floor_pause"},
        "state":resume.complete["state"],
        "prior_reported_tokens":resume.consumed,
        "remaining_tokens":num(&contract["total_token_budget"])? - resume.consumed,
        "prior_elapsed_ms":resume.elapsed_ms,
        "remaining_time_seconds":num(&contract["time_budget_seconds"])? - resume.elapsed_ms.div_ceil(1000),
        "remaining_rounds":resume.rounds_left,
        "next_level_index":resume.next_level,
        "next_level_id":levels[resume.next_level]["level_id"],
        "accepted_floor_count":resume.next_level,
        "known_failure":resume.known_failure,
        "token_usage_complete":true,
        "automatic_replay_authorized":false,
        "source_registration_ready":workflow["source_registration_ready"],
        "survey_verified":false,
    }))
}

pub(crate) fn load(
    req: &ProfessionalFloorResumeRequest,
    expected_contract: &Value,
) -> Result<ProfessionalFloorResume> {
    let root =
        fs::canonicalize(&req.prior_root).map_err(|_| bad("paused owner run unavailable"))?;
    let professional = root.join("professional");
    let contract = pin(
        &root,
        &professional.join("resume-contract.json"),
        &req.prior_contract_sha256,
    )?;
    if contract != *expected_contract {
        return Err(bad("paused source/roles/grants/budget contract changed"));
    }
    let complete = pin(
        &root,
        &professional.join("complete.json"),
        &req.prior_complete_sha256,
    )?;
    let scheduled = pin(
        &root,
        &professional.join("schedule.json"),
        &req.prior_schedule_sha256,
    )?;
    let known_recovery = complete["state"] == "floor_review_incomplete"
        && complete["recovery_head_sha256"] == req.paused_head_sha256;
    let paused = pin(
        &root,
        &professional.join(if known_recovery {
            "recoverable-head.json"
        } else {
            "paused-head.json"
        }),
        &req.paused_head_sha256,
    )?;

    let workflow = &complete["progressive_floor_workflow"];
    if paused["schema"]
        != if known_recovery {
            "tomoai.professional-floor-recovery/1"
        } else {
            "tomoai.professional-floor-pause/1"
        }
        || paused["schedule_sha256"] != req.prior_schedule_sha256
        || paused["resume_contract_sha256"] != req.prior_contract_sha256
        || (!known_recovery && complete["state"] != "floor_workflow_paused")
        || complete["token_usage_complete"] != true
        || complete["automatic_replay_authorized"] != false
        || complete["project_write_authorized"] != false
        || complete["resume_contract_sha256"] != req.prior_contract_sha256
        || (!known_recovery && complete["paused_head_sha256"] != req.paused_head_sha256)
        || !complete["floor_continuation"].is_null()
        || workflow["source_unchanged"] != true
        || workflow["schedule_receipt_sha256"] != req.prior_schedule_sha256
        || scheduled["source_observation"]["source_sha256"] != contract["source_sha256"]
        || scheduled["level_schedule"]["concept_execution_ready"] != true
    {
        return Err(bad("not a clean accepted-floor pause boundary"));
    }
    let accepted = workflow["accepted_floors"]
        .as_array()
        .ok_or_else(|| bad("paused floors"))?;
    let mut levels = workflow["planned_levels"]
        .as_array()
        .ok_or_else(|| bad("paused levels"))?
        .clone();
    levels.sort_by_key(|l| l["elevation_mm"].as_i64());
    let next_level = num(&paused["next_level_index"])? as usize;
    if next_level == 0
        || next_level != accepted.len()
        || next_level >= levels.len()
        || accepted.iter().zip(&levels).any(|(a, l)| {
            a["level_id"] != l["level_id"] || a["group"] != l["group_binding"]["group"]
        })
    {
        return Err(bad("paused accepted sequence differs"));
    }
    let head = FloorHead::restore_paused(&root, &paused["head"])?;
    head.validate_accepted_prefix(accepted)?;
    if accepted
        .last()
        .is_none_or(|a| a["checkpoint_sha256"] != head.sha || a["native_revision"] != head.revision)
        || complete["latest_verified_native"]["checkpoint_sha256"] != head.sha
    {
        return Err(bad("paused latest accepted head differs"));
    }
    let rows = complete["stage_receipts"]
        .as_array()
        .ok_or_else(|| bad("paused boundary receipts"))?;
    let consumed = ledger(&root, rows, &contract)?;
    for revision in workflow["registration_revisions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let row = rows
            .iter()
            .find(|r| {
                r["stage"] == "floor_registration_revision"
                    && r["builder_receipt_sha256"] == revision["receipt_sha256"]
            })
            .ok_or_else(|| bad("retained registration receipt absent"))?;
        let r = pin(
            &root,
            Path::new(val(&row["builder_receipt"])?),
            val(&row["builder_receipt_sha256"])?,
        )?;
        if r["level_id"] != revision["level_id"]
            || r["state"] != revision["state"]
            || r["original_registration"] != revision["original_registration"]
            || r["registration"] != revision["registration"]
            || r["source_sha256"] != contract["source_sha256"]
            || r["actual_geometry_generated"] != false
        {
            return Err(bad("retained registration evidence differs"));
        }
    }

    let known_failure = if known_recovery {
        let last = rows
            .last()
            .ok_or_else(|| bad("known failure receipt absent"))?;
        let level = val(&levels[next_level]["level_id"])?;
        let failure = known_unbuilt_failure(&root, last, level)?
            .ok_or_else(|| bad("known unbuilt typed geometry refusal not verified"))?;
        if paused["known_failure"] != failure || complete["known_floor_failure"] != failure {
            return Err(bad("known failed floor evidence differs"));
        }
        Some(failure)
    } else {
        None
    };

    let elapsed_ms = num(&complete["elapsed_ms"])?;
    let rounds_left = num(&paused["rounds_left"])? as usize;
    if consumed != num(&complete["reported_tokens"])?
        || consumed != num(&paused["reported_tokens"])?
        || consumed >= num(&contract["total_token_budget"])?
        || elapsed_ms.div_ceil(1000) >= num(&contract["time_budget_seconds"])?
        || rounds_left == 0
        || rounds_left as u64 >= num(&contract["max_rounds"])?
    {
        return Err(bad("paused remaining task budget differs or exhausted"));
    }
    // No floor beyond the accepted prefix has been opened.
    if !known_recovery
        && (professional
            .join(format!("floor-{:02}", next_level + 1))
            .exists()
            || professional
                .join(format!("floor-{:02}-registration", next_level + 1))
                .exists())
    {
        return Err(bad("next floor already started; no automatic replay"));
    }
    Ok(ProfessionalFloorResume {
        prior_root: root,
        request: req.clone(),
        head,
        scheduled,
        complete,
        next_level,
        rounds_left,
        consumed,
        elapsed_ms,
        known_failure,
    })
}
