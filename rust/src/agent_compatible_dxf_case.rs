use super::*;
use crate::dxf_case_mcp::{DxfCaseSession, TOOL};
use serde::Deserialize;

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

impl CompatibleHost {
    pub fn run_dxf_case_agent(
        &mut self,
        prompt: &str,
        session: DxfCaseSession,
        allow_derived_case_status: bool,
        allow_local_fallback: bool,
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
                let current = self.mcp.dxf_case_host_status().unwrap_or(Value::Null);
                progress(&current);
                let frame = json!({"schema":"tomoai.dxf-case-agent-turn/1","original":prompt,
                    "offers":[{"tool":offer["name"],"description":offer["description"],"inputSchema":offer["inputSchema"]}],
                    "latest_tool_result":latest,
                    "instruction":"Use the bound case tool only. Start the actual local deterministic source engine or read its actual status; continue only a completed paused source stage. For unresolved source registration, inspect the actual catalog and a relevant scope before reporting the blocker. A uniquely supported nominal registration is selected by the local engine; multiple owner-compatible scopes require the owner to confirm one. Do not invent a transform or retry an unchanged unresolved case. Confirm unknown drawing evidence and distinguish an isolated partial native candidate from a complete measured reconstruction. No paths or arbitrary source lookup. The model cannot Apply, authorize CAD writes or supply unverified geometry. Stop when the local candidate or a genuine unresolved outcome is established.",
                    "reply_contract":{"exactly_one_json_object":[{"type":"call","tool":TOOL,"arguments":"use offered schema"},{"type":"stop","reason":"brief outcome or unresolved evidence"}]}});
                let raw = serde_json::to_vec(&frame)
                    .map_err(|_| err(ErrorCode::InvalidIntent, "case frame encoding"))?;
                let response = match self.infer(&raw, deadline, MAX_REPLY) {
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
                        match case_call(
                            self,
                            &mut next_id,
                            &arguments,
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
                        latest = json!({"state":"invalid_case_decision","message":"Only an offered case call or stop is accepted."})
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
            "mcp_receipts":receipts,"last_tool_result":latest,"stop_reason":stop_reason,"fault":fault,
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
        json!({"state":"case_tool_refused","message":"Use only the offered operation and stage boundary; the host owns sources."})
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
