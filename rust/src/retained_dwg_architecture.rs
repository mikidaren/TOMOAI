//! Explicit operator recovery of a completed, pre-native-refused model decision.
//! The archive stays local. No model transport or automatic replay is available.
use super::*;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};
const ARTIFACT_LIMIT: usize = 16 * 1024 * 1024;
fn local_json(path: &Path, cap: usize) -> Result<(Vec<u8>, Value)> {
    let raw = crate::public_source_acquisition::bounded_file(path, cap)?;
    let value = crate::request::strict_json_bounded_depth(&raw, cap, 32)
        .map_err(|_| invalid("retained local receipt JSON"))?;
    Ok((raw, value))
}
fn write_local(path: &Path, value: &Value) -> Result<()> {
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .and_then(|mut f| {
            f.write_all(&bytes(value))?;
            f.sync_all()
        })
        .map_err(|_| fault(ErrorCode::Unknown, "retained local receipt publication"))
}
fn pinned(path: &Path, sha: &str) -> Result<Value> {
    let (raw, v) = local_json(path, ARTIFACT_LIMIT)?;
    if hash(&raw) != sha {
        return Err(fault(
            ErrorCode::Stale,
            "retained provider receipt pin differs",
        ));
    }
    Ok(v)
}
struct LocalOnly {
    mcp: crate::mcp::LocalAgentMcp,
}
impl LoopHost for LocalOnly {
    fn mcp(&mut self, frame: &[u8], deadline: Instant) -> Result<Option<Vec<u8>>> {
        self.mcp.exchange(frame, deadline)
    }
    fn allow_provider_payload(&mut self, _: &[u8]) -> bool {
        false
    }
    fn infer(&mut self, _: &[u8], _: Instant, _: usize) -> Result<Vec<u8>> {
        Err(fault(
            ErrorCode::WriteNotAuthorized,
            "retained execution cannot invoke provider",
        ))
    }
}
/// Exact local operator-selected evidence and destination. Neither paths nor
/// authorization originate in a model reply.
pub struct RetainedDwgArchitectureRequest<'a> {
    pub original_run: &'a Path,
    pub first_started_sequence: u64,
    pub provider_started_sha256: &'a str,
    pub provider_finished_sha256: &'a str,
    pub source: &'a Path,
    pub source_sha256: &'a str,
    pub native: &'a Path,
    pub native_sha256: &'a str,
    pub out: &'a Path,
    pub allow_isolated_execution: bool,
}
/// Re-admit the unchanged archived decision through actual local MCP and normal
/// compiler/native verifier. A fresh receipt is constructed from that new MCP
/// result; an old rejected receipt is never treated as prepared or replayed.
pub fn run_retained_dwg_architecture(req: RetainedDwgArchitectureRequest<'_>) -> Result<Value> {
    if !req.allow_isolated_execution
        || !req.original_run.is_absolute()
        || !req.source.is_absolute()
        || !req.native.is_absolute()
        || !req.out.is_absolute()
        || req.out.exists()
    {
        return Err(fault(
            ErrorCode::WriteNotAuthorized,
            "explicit local retained-decision execution to a new isolated output required",
        ));
    }
    let recheck = || -> Result<()> {
        if crate::local_cad_source::digest_local_drawing_source(
            req.source,
            crate::local_cad_source::MAX_LOCAL_DWG_SOURCE_BYTES,
        )? != req.source_sha256
            || crate::reference_runner::digest_file(req.native, 256 * 1024 * 1024)?
                != req.native_sha256
        {
            return Err(fault(
                ErrorCode::Stale,
                "retained source or selected carrier pin differs",
            ));
        }
        Ok(())
    };
    recheck()?;
    let progress = req.original_run.join("turn-progress");
    let started = pinned(
        &progress.join(format!("{:06}.json", req.first_started_sequence)),
        req.provider_started_sha256,
    )?;
    let finished = pinned(
        &progress.join(format!("{:06}.json", req.first_started_sequence + 1)),
        req.provider_finished_sha256,
    )?;
    if started["schema"] != "tomoai.local-turn-progress/1"
        || finished["schema"] != started["schema"]
        || started["event"] != "provider_started"
        || finished["event"] != "provider_finished"
        || started["sequence"] != req.first_started_sequence
        || finished["sequence"] != req.first_started_sequence + 1
        || started["data"]["turn"] != finished["data"]["turn"]
    {
        return Err(invalid("retained provider boundary pair mismatch"));
    }
    let receipt = &finished["data"]["receipt"];
    if receipt["state"] != "valid_reply"
        || receipt["http_status"] != 200
        || receipt["carrier_started"] != true
        || receipt["provider"] == "local"
        || !receipt["reported_usage"]["total_tokens"].is_u64()
        || receipt["request_sha256"] != started["data"]["wire_sha256"]
        || receipt["request_bytes"] != started["data"]["wire_bytes"]
        || !finished["data"]["fault"].is_null()
    {
        return Err(invalid("completed actual remote response receipt required"));
    }
    let mut seq = 0u64;
    let mut terminal = false;
    for file in
        fs::read_dir(&progress).map_err(|_| invalid("retained progress directory unavailable"))?
    {
        let file = file.map_err(|_| invalid("retained progress entry"))?;
        let name = file.file_name().to_string_lossy().into_owned();
        if name.ends_with(".partial") {
            return Err(fault(
                ErrorCode::Unknown,
                "incomplete original progress record; no retained execution",
            ));
        }
        if !name.ends_with(".json") {
            continue;
        }
        let (_, v) = local_json(&file.path(), ARTIFACT_LIMIT)?;
        if v["event"] == "native_started" {
            return Err(fault(ErrorCode::WriteNotAuthorized,"original run reached native boundary; do not repeat unknown or completed native execution"));
        }
        if v["event"] == "run_finished" {
            if terminal || v["data"]["actual_geometry_generated"] != false {
                return Err(invalid(
                    "original terminal run must be a pre-native refusal",
                ));
            }
            terminal = true;
        }
        seq += 1;
    }
    if !terminal || seq < req.first_started_sequence + 1 {
        return Err(invalid(
            "completed original pre-native-refused run required",
        ));
    }
    let (_, original_result) = local_json(
        &req.original_run.join("architecture-result.json"),
        ARTIFACT_LIMIT,
    )?;
    if original_result["schema"] != "tomoai.dwg-architecture-agent/1"
        || original_result["state"] != "draft_not_verified"
        || original_result["actual_geometry_generated"] != false
        || original_result["source_unchanged"] != true
    {
        return Err(invalid(
            "original architectural run not a completed pre-native refusal",
        ));
    }
    let frame_text = started["data"]["frame"]
        .as_str()
        .ok_or_else(|| invalid("original planning frame absent"))?;
    let frame =
        crate::request::strict_json_bounded_depth(frame_text.as_bytes(), 2 * 1024 * 1024, 32)
            .map_err(|_| invalid("retained planning frame invalid"))?;
    let prompt = frame["original"]
        .as_str()
        .ok_or_else(|| invalid("original prompt absent"))?;
    let prompt_sha = hash(prompt.as_bytes());
    let mut binding = frame["observations"]
        .as_array()
        .and_then(|rows| {
            rows.iter().find_map(|v| {
                (v["binding"]["state"] == "local_image_reference_concept")
                    .then(|| v["binding"].clone())
            })
        })
        .ok_or_else(|| invalid("original host-bound local image evidence absent"))?;
    let context = &binding["cad_drawing"];
    let (_, source_observation) = local_json(
        &req.original_run.join("source-observation.json"),
        2 * 1024 * 1024,
    )?;
    if context["schema"] != "tomoai.local-cad-drawing-context/1"
        || context["source_sha256"] != req.source_sha256
        || context != &frame["cad_drawing"]
        || context != &source_observation
        || context != &original_result["source_observation"]
        || binding["original_prompt_sha256"] != prompt_sha
        || binding["run_sha256"] != prompt_sha
        || binding["host_epoch"] != 1
        || binding["public_research_authorized"] != false
        || binding["measurement_verified"] != false
    {
        return Err(fault(
            ErrorCode::Stale,
            "original drawing evidence binding differs",
        ));
    }
    let image_pins = binding["images"]
        .as_array()
        .ok_or_else(|| invalid("original image pins absent"))?
        .iter()
        .map(|r| r["encoded_sha256"].clone())
        .collect::<Vec<_>>();
    if image_pins.is_empty()
        || image_pins.len() > 6
        || receipt["local_reference_image_sha256"] != json!(image_pins)
    {
        return Err(fault(ErrorCode::Stale, "original model image pins differ"));
    }
    let mut observed = BTreeSet::new();
    for f in fs::read_dir(req.original_run.join("projections"))
        .map_err(|_| invalid("original projections unavailable"))?
    {
        let f = f.map_err(|_| invalid("projection entry"))?;
        if f.path().extension().is_some_and(|s| s == "png")
            && f.file_type()
                .map_err(|_| invalid("projection file type"))?
                .is_file()
        {
            let pin = crate::reference_runner::digest_file(&f.path(), 4 * 1024 * 1024)?;
            observed.insert(pin);
        }
    }
    if image_pins
        .iter()
        .any(|pin| !pin.as_str().is_some_and(|p| observed.contains(p)))
    {
        return Err(fault(
            ErrorCode::Stale,
            "original local projection bytes unavailable or changed",
        ));
    }
    let reply = finished["data"]["reply"]
        .as_str()
        .ok_or_else(|| invalid("actual retained model reply absent"))?;
    let decision = parse_decision(
        strict_json_bounded(reply.as_bytes(), REPLY)
            .map_err(|_| invalid("strict retained model decision"))?,
    )?;
    let Decision::Call {
        tool: t,
        arguments,
        reported_envelope: None,
        finish_if_prepared: Some(true),
        architectural_intent,
        reuse_definition_ids: None,
        derive_definition_variants: None,
    } = decision
    else {
        return Err(invalid(
            "retained decision must explicitly finish an assumption-only analytic concept",
        ));
    };
    if t != PrepareTool::AnalyticComponentLayout
        || arguments["evidence"] != json!({"kind":"explicit_concept"})
        || !frame["offers"]
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v["tool"] == json!(t)))
    {
        return Err(invalid("original offered analytic draft decision required"));
    }
    t.validate(&arguments, prompt)?;
    let prior_cad = frame["observations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| {
            if o["status"] != "cad_region_observed" {
                return None;
            }
            Some((
                u32::try_from(o["receipt_id"].as_u64()?).ok()?,
                o["result"].clone(),
            ))
        })
        .collect::<Vec<_>>();
    binding["architectural_intent_ledger"] = crate::architectural_intent::build(
        architectural_intent.as_ref(),
        &binding,
        &prior_cad,
        &arguments,
    );
    fs::create_dir(req.out).map_err(|_| invalid("fresh retained execution directory required"))?;
    let provenance = json!({"schema":"tomoai.retained-dwg-decision/1","original_provider_started_sha256":req.provider_started_sha256,"original_provider_finished_sha256":req.provider_finished_sha256,"original_provider_reply_sha256":hash(reply.as_bytes()),"original_prompt_sha256":prompt_sha,"source_sha256":req.source_sha256,"original_reported_tokens":receipt["reported_usage"]["total_tokens"],"original_arguments_sha256":hash(&bytes(&arguments)),"new_provider_calls":0,"automatic_replay_authorized":false,"project_write_authorized":false});
    write_local(&req.out.join("re-admission-started.json"), &provenance)?;
    let execution = (|| -> Result<Value> {
        let deadline = Instant::now() + Duration::from_secs(180);
        let mut local = LocalOnly {
            mcp: crate::mcp::LocalAgentMcp::default(),
        };
        rpc(
            &mut local,
            1,
            "initialize",
            json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"tomoai-retained-local-decision","version":"1"}}),
            deadline,
        )?;
        local.mcp(
            br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            deadline,
        )?;
        let plan = tool(&mut local, 2, t.name(), &arguments, deadline)?;
        let (ready, observation) = summarize(t, &plan, Some(&binding))?;
        if !ready {
            return Err(fault(
                ErrorCode::Unsupported,
                observation["message"]
                    .as_str()
                    .unwrap_or("retained native preflight refused"),
            ));
        }
        recheck()?;
        let mut new = Journal::default();
        new.original_prompt_sha256 = Some(prompt_sha.clone());
        new.mcp_tool_attempts = 1;
        new.events.push(json!({"event":"actual_retained_provider_reply_re_admitted","provenance":provenance,"new_provider_calls":0,"mcp_receipt_id":2,"plan_sha256":hash(&bytes(&plan))}));
        new.local_results.push((2, plan));
        new.prepared_inputs.push((2, t, arguments, Some(binding)));
        new.prepared_receipt = Some(2);
        let prepared = json!({"state":"retained_decision_prepared","provenance":provenance,"actual_local_mcp_receipt":2,"observation":observation});
        write_local(&req.out.join("re-admission-prepared.json"), &prepared)?;
        let result = new.execute_observed_prepared_isolated(
            2,
            &prompt_sha,
            1,
            req.native,
            req.native_sha256,
            &req.out.join("draft"),
        )?;
        recheck()?;
        Ok(result)
    })();
    let result = match execution {
        Ok(native) => {
            json!({"schema":"tomoai.retained-dwg-execution/1","state":"retained_native_plan_verified","provenance":provenance,"native_result":native,"new_provider_calls":0,"actual_geometry_generated":true,"project_write_authorized":false,"automatic_replay_authorized":false})
        }
        Err(e) => {
            json!({"schema":"tomoai.retained-dwg-execution/1","state":"retained_plan_refused_or_failed","provenance":provenance,"fault":e,"new_provider_calls":0,"actual_geometry_generated":false,"project_write_authorized":false,"automatic_replay_authorized":false})
        }
    };
    write_local(&req.out.join("re-admission-result.json"), &result)?;
    Ok(result)
}
