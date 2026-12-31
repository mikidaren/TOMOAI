use super::*;
use crate::dxf_case_mcp::{model_status, DxfCaseSession, TOOL};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Decision {
    Call { tool: String, arguments: Value },
    Stop { reason: String },
}

/// The provider may finish or exhaust its budget while an already-started
/// local stage is still running. The owner retains the actual session to poll
/// that work; dropping a provider response does not authorize a replay.
pub struct DxfCaseAgentReview {
    pub receipt: Value,
    mcp: LocalAgentMcp,
}

impl DxfCaseAgentReview {
    pub fn poll_case(&mut self) -> Value {
        self.mcp.dxf_case_host_status().unwrap_or(Value::Null)
    }
}

/// Independent explicit owner grants for actual derived source and native preview pixels.
#[derive(Clone, Copy, Default)]
pub struct DxfCaseVisualGrant {
    pub source_images: bool,
    pub native_preview_images: bool,
}

// Model-facing action affordances describe the actual worker, not the
// original requested task. A completed source-only case cannot be started again.
fn available_case_ops(
    current: &Value,
    source_images: bool,
    preview_images: bool,
) -> Vec<&'static str> {
    let mut ops = vec!["read"];
    match current["state"].as_str() {
        Some("source_case_ready") => ops.push("start"),
        Some("case_paused_at_completed_stage") => ops.push("continue"),
        _ => {}
    }
    if let Some(rows) = current["registration_catalog"]["scopes"].as_array() {
        ops.push("registration_catalog");
        if !rows.is_empty() {
            ops.push("registration_inspect");
            if source_images {
                ops.push("source_scope_image");
            }
        }
    }
    if preview_images && current["native_preview_state"] == "captured" {
        ops.push("native_preview_image");
    }
    ops
}

fn progress_key(current: &Value) -> String {
    let stages = current["case_summary"]["stages"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| json!([r["stage"], r["state"], r["receipt_sha256"]]))
        .collect::<Vec<_>>();
    hash(
        &serde_json::to_vec(&json!([
            current["state"],
            stages,
            current["checkpoint_sha256"],
            current["case_summary"]["registration_selection"]["state"]
        ]))
        .unwrap_or_default(),
    )
}

fn needs_registration_visual_pause(current: &Value) -> bool {
    current["state"] == "case_paused_at_completed_stage"
        && current["registration_catalog"]["review"]["state"] != "nominal_candidates_ready"
        && auto_source_args(current).is_none()
        && current["case_summary"]["stages"]
            .as_array()
            .is_some_and(|rows| {
                rows.iter().any(|r| r["stage"] == "sources")
                    && !rows.iter().any(|r| {
                        matches!(
                            r["stage"].as_str(),
                            Some("registration" | "registration-selection" | "vertical-plan")
                        )
                    })
            })
}

#[derive(Default)]
struct CaseProgressMemo {
    epoch: String,
    args: BTreeSet<String>,
    results: BTreeSet<String>,
    duplicate_notice: bool,
}
impl CaseProgressMemo {
    fn update(&mut self, current: &Value) {
        let next = progress_key(current);
        if next != self.epoch {
            *self = Self {
                epoch: next,
                ..Default::default()
            };
        }
    }
    fn key(args: &Value, allowed: &[&str]) -> String {
        let op = args["operation"].as_str().unwrap_or("invalid_operation");
        // Normalize only real optional defaults; all actual distinct scopes and
        // pages remain independently queryable. Invalid start/continue variants
        // do not become new evidence by changing an unsupported argument.
        if !allowed.contains(&op) {
            return format!("unavailable:{op}");
        }
        let key = match op {
            "read" | "native_preview_image" => json!([op]),
            "start" | "continue" => json!([op, args["stop_after"].as_str().unwrap_or("complete")]),
            "registration_catalog" | "registration_inspect" => json!([
                op,
                args["source_id"],
                args["scope_id"],
                args["offset"].as_u64().unwrap_or(0),
                args["limit"].as_u64().unwrap_or(12)
            ]),
            "source_scope_image" => json!([op, args["source_id"], args["scope_id"]]),
            _ => args.clone(),
        };
        key.to_string()
    }
    fn report_duplicate(&mut self) -> bool {
        if self.duplicate_notice {
            true
        } else {
            self.duplicate_notice = true;
            false
        }
    }
    fn mark_result(&mut self, result: &Value) -> bool {
        if matches!(
            result["state"].as_str(),
            Some("case_tool_refused" | "invalid_case_decision")
        ) {
            return false;
        }
        let key = hash(&serde_json::to_vec(result).unwrap_or_default());
        if self.results.insert(key) {
            self.duplicate_notice = false;
            false
        } else {
            true
        }
    }
}
fn duplicate_feedback(current: &Value, ops: &[&str]) -> Value {
    json!({"state":"no_new_case_evidence","case_state":current["state"],"available_operations":ops,
        "message":"This actual case state/observation has already been processed. Do not repeat an unchanged operation. Choose a genuinely new available source scope/page if needed; otherwise report the actual partial outcome or owner/source evidence required."})
}

struct CaseImage {
    path: PathBuf,
    pin: String,
    model: Value,
}
fn bound_case_image(current: &Value, model: &Value) -> Result<CaseImage> {
    let local = &current["latest_visual"];
    if local["visual_receipt_id"] != model["visual_receipt_id"]
        || local["image_sha256"] != model["image"]["image_sha256"]
    {
        return Err(err(ErrorCode::Stale, "selected case image receipt differs"));
    }
    let path = PathBuf::from(
        local["image_path"]
            .as_str()
            .ok_or_else(|| err(ErrorCode::Unknown, "bound case image unavailable"))?,
    );
    let pin = local["image_sha256"]
        .as_str()
        .ok_or_else(|| err(ErrorCode::Unknown, "bound case image pin unavailable"))?
        .to_owned();
    Ok(CaseImage {
        path,
        pin,
        model: model.clone(),
    })
}
fn auto_source_args(current: &Value) -> Option<Value> {
    let id = current["registration_catalog"]["review"]["reference_selection"]["selected_scope_id"]
        .as_str()?;
    let rows = current["registration_catalog"]["scopes"].as_array()?;
    let matches = rows
        .iter()
        .filter(|r| {
            r["card"]["source_id"] == "architectural"
                && r["card"]["scope_id"] == id
                && r["card"]["nominal_mapping_available"] == true
        })
        .collect::<Vec<_>>();
    (matches.len() == 1).then(
        || json!({"operation":"source_scope_image","source_id":"architectural","scope_id":id}),
    )
}
// The page must be an actual, uniquely catalogued selected scope with
// an exact pinned unresolved component witness. Do not cycle through all
// floors merely because they have an image.
fn stage_source_args(current: &Value, attempted: &BTreeSet<String>) -> Option<Value> {
    let scopes = current["compact_source_evidence"]["selected_visual_scopes"].as_array()?;
    let catalog = current["registration_catalog"]["scopes"].as_array()?;
    scopes.iter().filter(|row|row["source_binding_review"].as_array().is_some_and(|v|!v.is_empty()))
        .filter(|row|!attempted.contains(&json!([row["source_id"],row["scope_id"]]).to_string()))
        .find(|row|catalog.iter().filter(|v|v["card"]["source_id"]==row["source_id"] && v["card"]["scope_id"]==row["scope_id"] && v["card"]["nominal_mapping_available"]==true).count()==1)
        .map(|row|json!({"operation":"source_scope_image","source_id":row["source_id"],"scope_id":row["scope_id"]}))
}

fn visual_scope_key(model: &Value) -> String {
    if model["image"]["kind"] == "source_scope_raster" {
        json!([model["image"]["source_id"], model["image"]["scope_id"]]).to_string()
    } else {
        json!(["native_preview", model["image"]["checkpoint_sha256"]]).to_string()
    }
}

impl CompatibleHost {
    pub fn run_dxf_case_agent(
        &mut self,
        prompt: &str,
        session: DxfCaseSession,
        allow_derived_case_status: bool,
        allow_local_fallback: bool,
        progress: impl FnMut(&Value),
    ) -> Result<DxfCaseAgentReview> {
        self.run_dxf_case_agent_with_vision(
            prompt,
            session,
            allow_derived_case_status,
            allow_local_fallback,
            DxfCaseVisualGrant::default(),
            progress,
        )
    }

    pub fn run_dxf_case_agent_with_vision(
        &mut self,
        prompt: &str,
        mut session: DxfCaseSession,
        allow_derived_case_status: bool,
        allow_local_fallback: bool,
        visual: DxfCaseVisualGrant,
        mut progress: impl FnMut(&Value),
    ) -> Result<DxfCaseAgentReview> {
        if self.run_started
            || !self.receipts.is_empty()
            || self.research_requested
            || self.local_reference_images.is_some()
            || self.public_image_vision_enabled
            || prompt.trim().is_empty()
            || prompt.len() > 8192
        {
            return Err(err(
                ErrorCode::InvalidIntent,
                "new isolated DXF case host required",
            ));
        }
        let vision_capable = self.config.local_reference_vision();
        let source_images =
            visual.source_images && vision_capable && allow_derived_case_status && self.allow_text;
        let preview_images = visual.native_preview_images
            && vision_capable
            && allow_derived_case_status
            && self.allow_text;
        session.enable_visual_requests(source_images, preview_images);
        self.run_started = true;
        self.mcp = LocalAgentMcp::with_dxf_case(session);
        let deadline = Instant::now() + Duration::from_secs(self.deadline_seconds(false));
        let rpc = source_families::rpc;
        rpc(
            self,
            1,
            "initialize",
            json!({"protocolVersion":"2025-11-25",
            "capabilities":{},"clientInfo":{"name":"dxf-case-agent","version":"1"}}),
            deadline,
        )?;
        self.mcp(
            br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            deadline,
        )?;
        let catalog = rpc(self, 2, "tools/list", json!({}), deadline)?;
        let offer = catalog["tools"]
            .as_array()
            .and_then(|rows| rows.iter().find(|r| r["name"] == TOOL))
            .ok_or_else(|| err(ErrorCode::InvalidIntent, "bound DXF case tool unavailable"))?
            .clone();
        let mut receipts = Vec::new();
        let mut scheduler_events = Vec::new();
        let mut memo = CaseProgressMemo::default();
        let mut visual_attempted = BTreeSet::new();
        let mut automatic_source_epochs = BTreeSet::new();
        let mut delivered_visual_scopes = BTreeSet::new();
        let mut latest = Value::Null;
        let mut fault = Value::Null;
        let mut stop_reason = Value::Null;
        let provider_allowed = allow_derived_case_status
            && self.allow_text
            && self.config.credential_ready()
            && !crate::goal_planner::strict_offline(prompt);
        let mut state = "case_agent_incomplete";
        let mut next_id = 3u32;
        if !provider_allowed {
            state = "provider_unavailable_or_not_authorized";
            if allow_local_fallback && !self.cancel.is_cancelled() {
                let actual = self.mcp.dxf_case_host_status().unwrap_or(Value::Null);
                let operation = match actual["state"].as_str() {
                    Some("source_case_ready") => Some("start"),
                    Some("case_paused_at_completed_stage") => Some("continue"),
                    _ => None,
                };
                if let Some(operation) = operation {
                    let args = json!({"operation":operation});
                    latest = case_call(
                        self,
                        &mut next_id,
                        &args,
                        "explicit_local_fallback",
                        &mut receipts,
                        deadline,
                    )?;
                    wait_case(self, deadline, &mut progress);
                }
                state = "explicit_local_deterministic_fallback";
            }
        } else {
            for _ in 0..self.config.provider_attempt_limit() {
                if self.cancel.is_cancelled() || Instant::now() >= deadline {
                    break;
                }
                let mut current = self.mcp.dxf_case_host_status().unwrap_or(Value::Null);
                progress(&current);
                memo.update(&current);
                let allowed = available_case_ops(&current, source_images, preview_images);
                let mut turn_offer = offer.clone();
                if let Some(ops) =
                    turn_offer["inputSchema"]["properties"]["operation"]["enum"].as_array_mut()
                {
                    ops.retain(|v| v.as_str().is_some_and(|op| allowed.contains(&op)));
                }
                let mut images = Vec::<CaseImage>::new();
                let mut visual_notes = Vec::<Value>::new();
                // Explicit model-selected crops are still supported; actual
                // selected source and current native preview also become
                // available once without making the model discover an image tool.
                if latest["state"] == "actual_pinned_image_ready_for_next_authorized_request" {
                    let kind = latest["image"]["kind"].as_str().unwrap_or("");
                    if !((kind == "source_scope_raster" && source_images)
                        || (kind == "native_draft_preview" && preview_images))
                    {
                        return Err(err(
                            ErrorCode::WriteNotAuthorized,
                            "image request is not host granted",
                        ));
                    }
                    visual_attempted.insert(visual_scope_key(&latest));
                    images.push(bound_case_image(&current, &latest)?);
                }
                let mut automatic = Vec::<(String, Value)>::new();
                if source_images
                    && !images
                        .iter()
                        .any(|i| i.model["image"]["kind"] == "source_scope_raster")
                {
                    // At most one automatic source observation for a genuine
                    // new completed-stage state, never another round solely
                    // to send another sheet. Explicit new scope requests remain.
                    let epoch = progress_key(&current);
                    if !automatic_source_epochs.contains(&epoch) {
                        let initial = auto_source_args(&current).filter(|args| {
                            !visual_attempted
                                .contains(&json!([args["source_id"], args["scope_id"]]).to_string())
                        });
                        if let Some(args) =
                            initial.or_else(|| stage_source_args(&current, &visual_attempted))
                        {
                            let key = json!([args["source_id"], args["scope_id"]]).to_string();
                            automatic_source_epochs.insert(epoch);
                            automatic.push((key, args));
                        }
                    }
                }
                if preview_images
                    && current["native_preview_state"] == "captured"
                    && !images
                        .iter()
                        .any(|i| i.model["image"]["kind"] == "native_draft_preview")
                {
                    automatic.push((
                        json!(["native_preview", current["checkpoint_sha256"]]).to_string(),
                        json!({"operation":"native_preview_image"}),
                    ));
                }
                for (key, args) in automatic {
                    if !visual_attempted.insert(key) {
                        continue;
                    }
                    let model = case_call(
                        self,
                        &mut next_id,
                        &args,
                        "host_visual_context",
                        &mut receipts,
                        deadline,
                    )?;
                    current = self.mcp.dxf_case_host_status().unwrap_or(Value::Null);
                    if model["state"] == "actual_pinned_image_ready_for_next_authorized_request" {
                        let image = bound_case_image(&current, &model)?;
                        if !images.iter().any(|v| v.pin == image.pin) {
                            images.push(image);
                        }
                    } else {
                        visual_notes.push(model);
                    }
                }
                let frame = json!({"schema":"tomoai.dxf-case-agent-turn/1","original":prompt,
                    "offers":[{"tool":turn_offer["name"],"description":turn_offer["description"],"inputSchema":turn_offer["inputSchema"]}],
                    "actual_case_status":model_status(&current),"latest_tool_result":latest,
                    "visual_observations":images.iter().map(|i|&i.model).collect::<Vec<_>>(),"visual_notes":visual_notes,
                    "visual_request_grants":{"source_scope_image":source_images,"native_preview_image":preview_images},
                    "previous_visual_provider_reply_scope_keys":delivered_visual_scopes,
                    "source_resolution_instruction":if current["source_resolution_mode"]=="autonomous_complete"{
                        "The owner chose autonomous completion. Continue actual source-bound or reasonable source-constrained inferred/assumed isolated draft stages without individual approvals. The native engine may append validated proposals to the new isolated output only; never apply to a live project. State what is assumed and why, with confidence and original gap. Genuine incompatible or absent evidence remains explicit. Never call assumed values measured or invent units, datums, bodies or openings."
                    }else{
                        "The owner chose strict source review. Retain nominal proposals and genuine source conflicts for review before engineering use; never apply to a live project."
                    },
                    "instruction":"Use only actions offered for the current actual case state, never restart a completed case. Read source scope evidence when useful; a unique nominal selected source crop and current native preview are attached automatically when explicitly granted and available. A selected role scope with a pinned unresolved source binding may be attached on an existing next turn. Unresolved binding does not prove the drawing lacks data. Source conflict notices and native execution failures are separate. Request a different actual scope only if useful. Pixels and text anchor markers are not measurements. Stop with the genuine partial result when remaining work cannot proceed within the selected source resolution policy; do not repeat unchanged actions. No source paths, guessed transforms, Apply, or project writes.",
                    "reply_contract":{"exactly_one_json_object":[{"type":"call","tool":TOOL,"arguments":"use offered schema"},{"type":"stop","reason":"brief outcome or unresolved evidence"}]}});
                let raw = serde_json::to_vec(&frame)
                    .map_err(|_| err(ErrorCode::InvalidIntent, "case frame encoding"))?;
                if !images.is_empty() {
                    self.local_reference_images = Some(local_images::LocalImages::load(
                        prompt,
                        &images
                            .iter()
                            .map(|i| (i.path.clone(), i.pin.clone()))
                            .collect::<Vec<_>>(),
                    )?);
                }
                let before = self.receipts.len();
                let inferred = self.infer(&raw, deadline, MAX_REPLY);
                self.local_reference_images = None;
                if !images.is_empty() {
                    if let Some(r) = self.receipts.get_mut(before) {
                        r["case_visual_receipts"]=json!(images.iter().map(|i|json!({"visual_receipt_id":i.model["visual_receipt_id"],"kind":i.model["image"]["kind"],"image_sha256":i.pin})).collect::<Vec<_>>());
                        if r["state"] == "valid_reply" {
                            for image in &images {
                                if r["request_image_sha256"]
                                    .as_array()
                                    .is_some_and(|pins| pins.iter().any(|p| p == &image.pin))
                                {
                                    delivered_visual_scopes.insert(visual_scope_key(&image.model));
                                }
                            }
                        }
                        if images.len() == 1 {
                            r["case_visual_receipt_id"] =
                                images[0].model["visual_receipt_id"].clone();
                            r["case_visual_kind"] = images[0].model["image"]["kind"].clone();
                        }
                    }
                }
                let response = match inferred {
                    Ok(v) => v,
                    Err(e) => {
                        fault = json!(e);
                        break;
                    }
                };
                match strict_json_bounded(&response, MAX_REPLY)
                    .ok()
                    .and_then(|v| serde_json::from_value::<Decision>(v).ok())
                {
                    Some(Decision::Stop { reason }) => {
                        stop_reason = json!(reason);
                        state = "case_agent_stopped";
                        break;
                    }
                    Some(Decision::Call { tool, arguments }) if tool == TOOL => {
                        let args_key = CaseProgressMemo::key(&arguments, &allowed);
                        let visual_key = match arguments["operation"].as_str() {
                            Some("source_scope_image") if source_images => Some(
                                json!([arguments["source_id"], arguments["scope_id"]]).to_string(),
                            ),
                            Some("native_preview_image") if preview_images => Some(
                                json!(["native_preview", current["checkpoint_sha256"]]).to_string(),
                            ),
                            _ => None,
                        };
                        let already_visual = visual_key
                            .as_ref()
                            .is_some_and(|k| visual_attempted.contains(k));
                        if already_visual || !memo.args.insert(args_key) {
                            let terminated = memo.report_duplicate();
                            scheduler_events.push(json!({"kind":"duplicate_action_no_state_progress","operation":arguments["operation"],"case_state":current["state"],"terminated":terminated}));
                            latest = duplicate_feedback(&current, &allowed);
                            if terminated {
                                state = "case_agent_stopped_no_new_evidence";
                                stop_reason=json!("No new actual case evidence or executable stage; repeated unchanged action.");
                                break;
                            }
                            continue;
                        }
                        let mut actual_arguments = arguments.clone();
                        // Vision-enabled default start yields at the first
                        // source stage, before writing native geometry. If
                        // that source receipt cannot select a scope, the next
                        // ordinary continue can yield at registration instead.
                        // Explicit intermediate stage requests are untouched.
                        if source_images
                            && (arguments.get("stop_after").is_none()
                                || arguments["stop_after"] == "complete")
                        {
                            let stage = if arguments["operation"] == "start"
                                && current["state"] == "source_case_ready"
                            {
                                Some("sources")
                            } else if arguments["operation"] == "continue"
                                && needs_registration_visual_pause(&current)
                            {
                                Some("registration")
                            } else {
                                None
                            };
                            if let Some(stage) = stage {
                                actual_arguments["stop_after"] = json!(stage);
                                scheduler_events.push(json!({"kind":"source_visual_stage_pause","operation":arguments["operation"],"model_stage_boundary":arguments["stop_after"],"actual_stage_boundary":stage,"case_state":current["state"]}));
                            }
                        }
                        match case_call(
                            self,
                            &mut next_id,
                            &actual_arguments,
                            "model",
                            &mut receipts,
                            deadline,
                        ) {
                            Ok(v) => latest = v,
                            Err(e) => {
                                fault = json!(e);
                                break;
                            }
                        }
                        if memo.mark_result(&latest) {
                            let terminated = memo.report_duplicate();
                            scheduler_events.push(json!({"kind":"duplicate_result_no_state_progress","operation":arguments["operation"],"case_state":current["state"],"terminated":terminated}));
                            latest = duplicate_feedback(&current, &allowed);
                            if terminated {
                                state = "case_agent_stopped_no_new_evidence";
                                stop_reason =
                                    json!("No new actual case evidence; repeated observation.");
                                break;
                            }
                        }
                        if latest["state"] == "running" {
                            // Wait locally, not in repeated billable provider turns.
                            wait_case(self, deadline, &mut progress);
                            if self.cancel.is_cancelled() || Instant::now() >= deadline {
                                break;
                            }
                            // A genuine protocol read accompanies the original
                            // model-selected start/continue; attribution is explicit.
                            match case_call(
                                self,
                                &mut next_id,
                                &json!({"operation":"read"}),
                                "host_progress",
                                &mut receipts,
                                deadline,
                            ) {
                                Ok(v) => latest = v,
                                Err(e) => {
                                    fault = json!(e);
                                    break;
                                }
                            }
                        }
                    }
                    _ => {
                        if !memo.args.insert("invalid_decision".to_owned()) {
                            let terminated = memo.report_duplicate();
                            scheduler_events.push(json!({"kind":"repeated_invalid_decision","case_state":current["state"],"terminated":terminated}));
                            if terminated {
                                state = "case_agent_stopped_no_new_evidence";
                                stop_reason = json!(
                                    "Repeated invalid decisions without new actual case evidence."
                                );
                                break;
                            }
                        }
                        latest = json!({"state":"invalid_case_decision","message":"Only an offered current case call or stop is accepted."});
                    }
                }
            }
        }
        let actual = self.mcp.dxf_case_host_status().unwrap_or(Value::Null);
        progress(&actual);
        if self.cancel.is_cancelled() {
            state = "case_agent_cancelled";
        } else if Instant::now() >= deadline && actual["state"] == "running" {
            state = "case_agent_budget_reached_local_stage_running";
        }
        let attempted = !self.receipts.is_empty();
        let valid = self.receipts.iter().any(|r| r["state"] == "valid_reply");
        let mode = if valid && self.config.provider.is_local() {
            "loopback_response"
        } else if valid {
            "live_llm"
        } else if attempted {
            "provider_attempt_unverified"
        } else {
            "local_only"
        };
        let receipt = json!({"schema":"tomoai.dxf-case-agent-run/1","state":state,
            "mode":mode,"provider_http_receipts":self.receipts,"provider_boundary_attempts":self.receipts.len(),
            "reported_tokens":if !attempted{Some(0)}else{self.receipts.iter().any(|r|r["reported_usage"].is_object()).then_some(self.total_tokens)},
            "token_usage_complete":self.receipts.iter().all(|r|r["usage_complete"]==true),
            "actual_remote_model_calls":if self.config.provider.is_local()||!attempted{json!(0)}else{Value::Null},
            "mcp_receipts":receipts,"scheduler_events":scheduler_events,"visual_request_grants":{"source_images":source_images,"native_preview_images":preview_images,"configured_vision_capable":vision_capable},"last_tool_result":latest,"stop_reason":stop_reason,"fault":fault,
            "case_status":actual,"project_write_authorized":false,"automatic_replay_authorized":false});
        Ok(DxfCaseAgentReview {
            receipt,
            mcp: std::mem::take(&mut self.mcp),
        })
    }
}

fn case_call(
    host: &mut CompatibleHost,
    id: &mut u32,
    args: &Value,
    actor: &str,
    receipts: &mut Vec<Value>,
    deadline: Instant,
) -> Result<Value> {
    let result = source_families::rpc(
        host,
        *id,
        "tools/call",
        json!({"name":TOOL,"arguments":args}),
        deadline,
    )?;
    receipts.push(json!({"rpc_id":*id,"actor":actor,"operation":args["operation"],
        "is_error":result["isError"],"result_sha256":hash(&serde_json::to_vec(&result).map_err(|_|err(ErrorCode::Unknown,"case tool receipt encoding"))?),
        "state":result["structuredContent"]["state"]}));
    *id += 1;
    Ok(if result["isError"] == true {
        json!({"state":"case_tool_refused","message":"Use only the offered operation and stage boundary; the host owns sources and image grants. No image delivered by a refused call."})
    } else {
        result["structuredContent"].clone()
    })
}

fn wait_case(host: &mut CompatibleHost, deadline: Instant, progress: &mut impl FnMut(&Value)) {
    loop {
        let status = host.mcp.dxf_case_host_status().unwrap_or(Value::Null);
        progress(&status);
        if status["state"] != "running" || host.cancel.is_cancelled() || Instant::now() >= deadline
        {
            break;
        }
        thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod stage_visual_tests {
    use super::*;

    #[test]
    fn automatic_continue_does_not_pause_again_after_embedded_registration() {
        let mut current = json!({
            "state":"case_paused_at_completed_stage",
            "case_summary":{"stages":[{"stage":"sources","state":"completed"}]},
            "registration_catalog":{"review":{"state":"unresolved_reference_scope"}}
        });
        assert!(needs_registration_visual_pause(&current));
        current["registration_catalog"]["review"]["state"] = json!("nominal_candidates_ready");
        assert!(!needs_registration_visual_pause(&current));
    }

    #[test]
    fn only_unseen_bound_actionable_scope_is_automatic() {
        let scope = |id: &str, review: Value| {
            json!({"source_id":"structural","scope_id":id,"source_binding_review":review,
            "selected_roles":[{"role":"beam","level_key":"floor_1"},{"role":"slab","level_key":"floor_1"}]})
        };
        let card = |id: &str| json!({"card":{"source_id":"structural","scope_id":id,"nominal_mapping_available":true}});
        let review = json!([{"classification":"source_binding_unresolved","raw_candidate_rows":2}]);
        let current = json!({"compact_source_evidence":{"selected_visual_scopes":[scope("seen",review.clone()),scope("unbound",review.clone()),scope("complete",json!([])),scope("wanted",review)]},
            "registration_catalog":{"scopes":[card("seen"),card("complete"),card("wanted")]}});
        let mut seen = BTreeSet::from([json!(["structural", "seen"]).to_string()]);
        let next = stage_source_args(&current, &seen).unwrap();
        assert_eq!(next["scope_id"], "wanted");
        seen.insert(json!(["structural", "wanted"]).to_string());
        assert!(stage_source_args(&current, &seen).is_none());
    }
}
