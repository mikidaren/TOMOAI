//! Explicit local model review of host-registered source families. The same
//! provider transport and actual MCP dispatch prepare a proposal, never CAD.
use super::*;
use crate::dxf_source_family_register::{RegisteredSourceFamilySession, TOOL};
use serde::Deserialize;

pub struct RegisteredSourceFamilyReview {
    pub receipt: Value,
    prepared: Option<LocalAgentMcp>,
}

impl RegisteredSourceFamilyReview {
    /// Owning host only. This still requires a separate explicit native-draft
    /// approval through execute_registered_source_family_stage.
    pub fn into_prepared_mcp(self) -> Option<LocalAgentMcp> {
        self.prepared
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Decision {
    Call { tool: String, arguments: Value },
    Stop { reason: String },
}

fn invalid(s: &str) -> crate::types::Fault {
    err(ErrorCode::InvalidIntent, s)
}

fn rpc(
    host: &mut CompatibleHost,
    id: u32,
    method: &str,
    params: Value,
    deadline: Instant,
) -> Result<Value> {
    let raw = serde_json::to_vec(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
        .map_err(|_| invalid("source family MCP frame encoding"))?;
    let response = host
        .mcp(&raw, deadline)?
        .ok_or_else(|| invalid("source family MCP reply absent"))?;
    let val = crate::request::strict_json_bounded_depth(
        &response,
        crate::mcp::MAX_AGENT_MCP_REPLY_BYTES,
        32,
    )
    .map_err(|_| invalid("source family MCP reply encoding"))?;
    if val["jsonrpc"] != "2.0" || val["id"] != id || !val["result"].is_object() {
        return Err(invalid("source family MCP reply mismatch"));
    }
    Ok(val["result"].clone())
}

impl CompatibleHost {
    /// Host supplies existing pinned source reviews, registration and optional
    /// level table, not paths from the model. Only a configured loopback model
    /// and an explicit grant for derived local source evidence are admitted.
    pub fn run_registered_source_family_review(
        &mut self,
        prompt: &str,
        host_request: &[u8],
        allow_derived_local_source_text: bool,
    ) -> Result<RegisteredSourceFamilyReview> {
        if !self.config.provider.is_local()
            || !allow_derived_local_source_text
            || !self.allow_text
            || self.run_started
            || !self.receipts.is_empty()
            || self.research_requested
            || self.local_reference_images.is_some()
            || self.cancel.is_cancelled()
            || !self.config.credential_ready()
            || crate::goal_planner::strict_offline(prompt)
        {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "explicit local source family review permission required",
            ));
        }
        if prompt.trim().is_empty() || prompt.len() > 8192 {
            return Err(invalid("source family review user request required"));
        }
        self.mcp = LocalAgentMcp::with_registered_source_families(
            RegisteredSourceFamilySession::open(host_request)?,
        );
        self.run_started = true;
        let deadline = Instant::now() + Duration::from_secs(self.deadline_seconds(false));
        rpc(
            self,
            1,
            "initialize",
            json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"registered-source-family-host","version":"1"}}),
            deadline,
        )?;
        self.mcp(
            br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            deadline,
        )?;
        let catalog = rpc(self, 2, "tools/list", json!({}), deadline)?;
        let offer = catalog["tools"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["name"] == TOOL))
            .ok_or_else(|| invalid("registered source family MCP capability unavailable"))?
            .clone();
        let mut latest_catalog = Value::Null;
        let mut latest_scope = Value::Null;
        let mut latest = Value::Null;
        let mut observations = Vec::new();
        let mut receipt = Value::Null;
        let mut outcome = "source_family_review_incomplete";
        let mut fault = Value::Null;
        for turn in 0..self.config.provider_attempt_limit() {
            if self.cancel.is_cancelled() || Instant::now() >= deadline {
                break;
            }
            let frame = json!({
                "schema":"tomoai.registered-source-family-agent-turn/1","original":prompt,
                "offers":[{"tool":offer["name"],"description":offer["description"],"inputSchema":offer["inputSchema"]}],
                "latest_catalog":latest_catalog,"latest_scope":latest_scope,"latest_tool_result":latest,
                "instruction":"Use the bound local source-family tool: catalog actual candidates and nominal intervals; inspect an actual scope if needed; prepare only selected IDs with explicit adjustable controls. Unknown source roles/levels or unfinished geometry remain unknown. Choose only requested families. The host cannot Apply or generate native CAD from this review. If evidence is insufficient, stop. No file paths or external lookup.",
                "reply_contract":{"exactly_one_json_object":[{"type":"call","tool":TOOL,"arguments":"use offered operation schema"},{"type":"stop","reason":"unresolved source or user choice"}]}
            });
            let raw = serde_json::to_vec(&frame)
                .map_err(|_| invalid("source family review frame encoding"))?;
            let response = match self.infer(&raw, deadline, MAX_REPLY) {
                Ok(response) => response,
                Err(e) => {
                    fault = json!(e);
                    break;
                }
            };
            let decision = strict_json_bounded(&response, MAX_REPLY)
                .ok()
                .and_then(|v| serde_json::from_value::<Decision>(v).ok());
            match decision {
                Some(Decision::Stop { reason }) => {
                    outcome = "source_family_review_stopped";
                    receipt = json!({"reason":reason});
                    break;
                }
                Some(Decision::Call { tool, arguments }) if tool == TOOL => {
                    let result = match rpc(
                        self,
                        3 + turn as u32,
                        "tools/call",
                        json!({"name":TOOL,"arguments":arguments}),
                        deadline,
                    ) {
                        Ok(r) => r,
                        Err(e) => {
                            fault = json!(e);
                            break;
                        }
                    };
                    let actual = &result["structuredContent"];
                    observations.push(json!({"operation":arguments["operation"],"is_error":result["isError"],"result_sha256":hash(&serde_json::to_vec(&result).map_err(|_|invalid("source family tool receipt encoding"))?),"schema":actual["schema"]}));
                    if result["isError"] == true {
                        latest = json!({"state":"source_family_tool_refused","message":"Use the actual catalog/scope and typed selection schema."});
                        continue;
                    }
                    match arguments["operation"].as_str() {
                        Some("catalog") => {
                            latest_catalog = actual.clone();
                            latest = Value::Null;
                        }
                        Some("inspect") => {
                            latest_scope = actual.clone();
                            latest = Value::Null;
                        }
                        Some("prepare")
                            if actual["receipt"]["explicit_accepted_family_count"]
                                .as_u64()
                                .unwrap_or(0)
                                > 0
                                && actual["native_draft_written"] == false
                                && self.mcp.has_registered_source_family_artifacts() =>
                        {
                            receipt = actual.clone();
                            outcome = "awaiting_isolated_draft_approval";
                            break;
                        }
                        _ => latest = actual.clone(),
                    }
                }
                _ => {
                    latest = json!({"state":"invalid_source_family_decision","message":"Only the offered call or stop is accepted."})
                }
            }
        }
        let prepared =
            if outcome == "awaiting_isolated_draft_approval" && !self.cancel.is_cancelled() {
                Some(std::mem::take(&mut self.mcp))
            } else {
                if self.cancel.is_cancelled() {
                    outcome = "source_family_review_cancelled";
                }
                None
            };
        let result = json!({"schema":"tomoai.registered-source-family-agent-review/1","state":outcome,
            "mode":"local_model_endpoint","provider_http_receipts":self.receipts,"provider_boundary_attempts":self.receipts.len(),
            "reported_tokens":self.receipts.iter().any(|r|r["reported_usage"].is_object()).then_some(self.total_tokens),
            "actual_remote_model_calls":0,"mcp_receipts":observations,"proposal":receipt,"fault":fault,
            "native_geometry_written":false,"apply_performed":false,"project_write_authorized":false});
        Ok(RegisteredSourceFamilyReview {
            receipt: result,
            prepared,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };
    #[test]
    #[ignore = "actual generic registered source artifacts and curl required"]
    fn actual_local_compatible_source_family_review_protocol() {
        let source = PathBuf::from(std::env::var_os("TOMOAI_A5_STAIR_ONLY_SOURCE_ROOT").unwrap());
        let levels = PathBuf::from(std::env::var_os("TOMOAI_A5_STAIR_ONLY_LEVEL_TABLE").unwrap());
        let root = PathBuf::from(std::env::var_os("TOMOAI_A5_COMPAT_FAMILY_OUT").unwrap());
        let curl = PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap());
        let digest = |p: &Path| crate::reference_runner::digest_file(p, 512 * 1024 * 1024).unwrap();
        let curl_pin = digest(&curl);
        std::fs::create_dir(&root).unwrap();
        let raw = std::fs::read(source.join("host-request.json")).unwrap();
        let mut request: Value = serde_json::from_slice(&raw).unwrap();
        request["level_table"] = json!({"path":levels,"sha256":digest(&levels)});
        request["out"] = json!(root.join("mcp-session"));
        let request = serde_json::to_vec(&request).unwrap();
        let source_sha = digest(&source.join("source.dxf"));
        let prompt="Review the registered source for a nominal stair; prepare only a stair with adjustable thickness.";
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let mut selection = Value::Null;
            for n in 0..3 {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(60)))
                    .unwrap();
                let mut reader = BufReader::new(socket.try_clone().unwrap());
                let mut len = None;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    if let Some(x) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = Some(x.trim().parse::<usize>().unwrap());
                    }
                }
                let mut bytes = vec![0; len.unwrap()];
                reader.read_exact(&mut bytes).unwrap();
                let wire: Value = serde_json::from_slice(&bytes).unwrap();
                let frame: Value =
                    serde_json::from_str(wire["messages"][1]["content"].as_str().unwrap()).unwrap();
                assert_eq!(frame["original"], prompt);
                assert_eq!(frame["offers"].as_array().unwrap().len(), 1);
                assert_eq!(frame["offers"][0]["tool"], TOOL);
                assert!(!frame.to_string().contains("host-request.json"));
                assert!(!frame.to_string().contains("source-review.json"));
                assert!(!frame.to_string().contains("sheet-registration.json"));
                let args = match n {
                    0 => json!({"operation":"catalog","limit":8}),
                    1 => {
                        let cat = &frame["latest_catalog"];
                        assert_eq!(cat["schema"], "tomoai.registered-source-family-catalog/1");
                        let scope = cat["scopes"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .find(|s| {
                                s["nominal_registration_state"] == "actual_nominal_mapping"
                                    && s["stair_return_candidates"].as_array().unwrap().iter().any(
                                        |c| {
                                            !c["complete_platform_candidate_indices"]
                                                .as_array()
                                                .unwrap()
                                                .is_empty()
                                        },
                                    )
                            })
                            .unwrap();
                        let candidate = scope["stair_return_candidates"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .find(|c| {
                                !c["complete_platform_candidate_indices"]
                                    .as_array()
                                    .unwrap()
                                    .is_empty()
                            })
                            .unwrap();
                        let interval = cat["actual_structural_interval_candidates"]
                            .as_array()
                            .unwrap()
                            .first()
                            .unwrap();
                        selection = json!({"kind":"stair","source_id":scope["source_id"],"scope_id":scope["scope_id"],"candidate_id":candidate["candidate_id"],"interval_key":interval["interval_key"],"basis_note":"Local protocol fixture, explicitly adjustable ascent/thickness and structural datum.","controls":{"key":"return-stair","group":"lower-floor","platform_candidate_index":candidate["complete_platform_candidate_indices"][0],"first_ascending_flight_index":0,"source_intervals_interpreted_as_risers":true,"intermediate_level_mm":null,"slab_vertical_thickness_mm":150,"finish_thickness_mm":0,"structure_material":"concrete","finish_material":"concrete","nominal_rounding_tolerance_mm":0.5}});
                        json!({"operation":"inspect","source_id":scope["source_id"],"scope_id":scope["scope_id"]})
                    }
                    _ => {
                        assert_eq!(
                            frame["latest_scope"]["schema"],
                            "tomoai.registered-source-family-scope/1"
                        );
                        assert_eq!(
                            frame["latest_scope"]["actual_scope"]["scope_id"],
                            selection["scope_id"]
                        );
                        assert!(frame["latest_scope"]["actual_scope"]
                            ["registered_candidate_placements"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|p| p["return_candidate_id"] == selection["candidate_id"]
                                && p["actual_far_edge_continuous"] == true));
                        json!({"operation":"prepare","recipe_base":{"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"local-source-family-review","evidence":{"kind":"explicit_concept"},"materials":[{"key":"concrete","rgb":[145,145,145]}],"prototypes":[],"instances":[]},"selections":[selection]})
                    }
                };
                let answer = json!({"type":"call","tool":TOOL,"arguments":args});
                let chunk = json!({"object":"chat.completion.chunk","id":format!("source-family-{n}"),"model":"fixture","choices":[{"index":0,"delta":{"content":answer.to_string()},"finish_reason":"stop"}]});
                let usage = json!({"object":"chat.completion.chunk","id":format!("source-family-{n}"),"model":"fixture","choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
                let body = format!("data: {chunk}\n\ndata: {usage}\n\ndata: [DONE]\n\n");
                write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\n{}",body.len(),body).unwrap();
            }
        });
        let mut host = CompatibleHost::new(
            CompatibleConfig::new(CompatibleProvider::Local { port }, "fixture", None, 120)
                .unwrap()
                .with_max_task_tokens(200_000)
                .unwrap(),
            curl,
            curl_pin,
            true,
            CancelToken::default(),
        )
        .unwrap();
        assert!(host
            .run_registered_source_family_review(prompt, &request, false)
            .is_err());
        assert!(!root.join("mcp-session").exists());
        let review = host
            .run_registered_source_family_review(prompt, &request, true)
            .unwrap();
        assert_eq!(
            review.receipt["state"], "awaiting_isolated_draft_approval",
            "{}",
            review.receipt
        );
        server.join().unwrap();
        assert_eq!(review.receipt["provider_boundary_attempts"], 3);
        assert_eq!(review.receipt["reported_tokens"], 390);
        assert_eq!(review.receipt["actual_remote_model_calls"], 0);
        assert_eq!(review.receipt["native_geometry_written"], false);
        assert_eq!(review.receipt["apply_performed"], false);
        assert_eq!(
            review.receipt["proposal"]["receipt"]["explicit_accepted_family_count"],
            1
        );
        assert!(review.receipt["proposal"]["typed_family_recipe"]
            .get("railing_families")
            .is_none());
        let receipt = review.receipt.clone();
        let mut prepared = review
            .into_prepared_mcp()
            .expect("exact prepared MCP ownership retained");
        let out = prepared
            .take_registered_source_family_artifacts()
            .expect("actual prepared local stage");
        assert_eq!(
            digest(&out.join("source-stage-recipe.json")),
            receipt["proposal"]["receipt"]["source_recipe_sha256"]
                .as_str()
                .unwrap()
        );
        assert_eq!(
            digest(&out.join("source-stage-binding.json")),
            receipt["proposal"]["receipt"]["source_binding_sha256"]
                .as_str()
                .unwrap()
        );
        assert!(prepared.take_registered_source_family_artifacts().is_none());
        assert_eq!(digest(&source.join("source.dxf")), source_sha);
        std::fs::write(
            root.join("review-result.json"),
            serde_json::to_vec(&receipt).unwrap(),
        )
        .unwrap();
    }
}
