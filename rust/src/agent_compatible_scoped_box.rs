//! One bounded local edit on a host-selected native Block scope. The model
//! proposes only a member ordinal and reduction; MCP checks current controls;
//! the separate owning host grant creates an isolated native successor.
use super::*;
use crate::reference_runner::component_split::scoped_box as action;
use serde::Deserialize;

pub struct ScopedBoxDraft {
    pub receipt: Value,
    /// Host-only current native screenshot and checkpoint for the existing
    /// independent supervisor. Acceptance is not user-project Apply authority.
    pub supervisor_candidate: Option<SupervisorCandidate>,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Decision {
    Call { tool: String, arguments: Value },
    Stop { reason: String },
}
impl CompatibleHost {
    pub fn run_scoped_box_action(
        &mut self,
        prompt: &str,
        checkpoint: &Path,
        checkpoint_pin: &str,
        selected_root: &str,
        selected_group: Option<&str>,
        scope: action::EditScope,
        expected_occurrences: u64,
        native: &Path,
        native_pin: &str,
        out: &Path,
        allow_selected_controls: bool,
        allow_isolated_edit: bool,
    ) -> Result<ScopedBoxDraft> {
        if !allow_selected_controls
            || !allow_isolated_edit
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
                "explicit selected-control disclosure and isolated edit permission required",
            ));
        }
        if prompt.trim().is_empty() || prompt.len() > 8192 || !out.is_absolute() || out.exists() {
            return Err(err(
                ErrorCode::InvalidIntent,
                "bounded user request and fresh isolated output required",
            ));
        }
        let controls = action::inspect(
            checkpoint,
            checkpoint_pin,
            selected_root,
            selected_group,
            scope,
        )?;
        self.mcp = LocalAgentMcp::with_scoped_box(controls.clone());
        self.run_started = true;
        let deadline = Instant::now() + self.config.timeout;
        // Use the real LocalAgentMcp negotiation, catalog and strict dispatch,
        // not a separately rendered facade or fabricated tool result.
        for message in [
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"scoped-box-host","version":"1"}}}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        ] {
            self.mcp(
                &serde_json::to_vec(&message)
                    .map_err(|_| err(ErrorCode::Unknown, "MCP init encoding"))?,
                deadline,
            )?;
        }
        let list = json!({"jsonrpc":"2.0","id":2,"method":"tools/list"});
        let list_raw = self
            .mcp(
                &serde_json::to_vec(&list)
                    .map_err(|_| err(ErrorCode::Unknown, "MCP list encoding"))?,
                deadline,
            )?
            .ok_or_else(|| err(ErrorCode::Unknown, "MCP catalog absent"))?;
        let catalog: Value = serde_json::from_slice(&list_raw)
            .map_err(|_| err(ErrorCode::Unknown, "MCP catalog encoding"))?;
        let tool = catalog["result"]["tools"]
            .as_array()
            .and_then(|a| a.iter().find(|t| t["name"] == action::TOOL))
            .ok_or_else(|| {
                err(
                    ErrorCode::WriteNotAuthorized,
                    "selected scope MCP capability unavailable",
                )
            })?;
        let frame = json!({"schema":"tomoai.scoped-box-agent-turn/1","original":prompt,"current_controls":controls,"offers":[{"tool":tool["name"],"description":tool["description"],"inputSchema":tool["inputSchema"]}],"instruction":"Use the offered actual member index and axis (0=X,1=Y,2=Z). Desired new dimension must be a positive reduction, not added material or new hole topology. Scope is already selected by the host; never choose or change scope. If the request needs a different scope or an unsupported operation, stop and ask.","reply_contract":{"exactly_one_json_object":[{"type":"call","tool":action::TOOL,"arguments":"use offered schema"},{"type":"stop","reason":"need_user_choice"}]}});
        let raw = serde_json::to_vec(&frame)
            .map_err(|_| err(ErrorCode::Unknown, "selected agent frame encoding"))?;
        let response = self.infer(&raw, deadline, 32768)?;
        if self.cancel.is_cancelled()
            || self.receipts.len() != 1
            || self.receipts[0]["state"] != "valid_reply"
        {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "current selected model decision unavailable or cancelled",
            ));
        }
        let parsed = strict_json_bounded(&response, 32768).map_err(|_| {
            err(
                ErrorCode::InvalidIntent,
                "strict selected decision required",
            )
        })?;
        let decision: Decision = serde_json::from_value(parsed).map_err(|_| {
            err(
                ErrorCode::InvalidIntent,
                "selected action call or stop required",
            )
        })?;
        let arguments = match decision {
            Decision::Stop { reason } => {
                return Ok(ScopedBoxDraft {
                    receipt: json!({"schema":"tomoai.scoped-box-agent-result/1","state":"need_user_choice","reason":reason,"provider_http_receipts":self.receipts,"project_write_authorized":false}),
                    supervisor_candidate: None,
                })
            }
            Decision::Call { tool, arguments } if tool == action::TOOL => arguments,
            _ => {
                return Err(err(
                    ErrorCode::InvalidIntent,
                    "only offered current scope tool permitted",
                ))
            }
        };
        let call = json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":action::TOOL,"arguments":arguments}});
        let call_raw =
            serde_json::to_vec(&call).map_err(|_| err(ErrorCode::Unknown, "MCP call encoding"))?;
        let reply_raw = self
            .mcp(&call_raw, deadline)?
            .ok_or_else(|| err(ErrorCode::Unknown, "selected MCP reply absent"))?;
        let reply: Value = serde_json::from_slice(&reply_raw)
            .map_err(|_| err(ErrorCode::Unknown, "selected MCP reply encoding"))?;
        let proposal = &reply["result"]["structuredContent"];
        if reply["result"]["isError"] != false
            || proposal["schema"] != "tomoai.scoped-box-proposal/1"
            || proposal["execution_authorized"] != false
            || proposal["scope"] != controls["scope"]
            || proposal["choice"] != arguments
            || self.cancel.is_cancelled()
        {
            return Err(err(
                ErrorCode::InvalidIntent,
                "selected MCP proposal refused; no native edit",
            ));
        }
        let choice: action::Choice = serde_json::from_value(proposal["choice"].clone())
            .map_err(|_| err(ErrorCode::InvalidIntent, "selected MCP choice encoding"))?;
        let member = &controls["members"][choice.member_index];
        let summary = json!({"scope":scope,"affected_instance_count":controls["affected_instance_count"],"member_name":member["name"],"old_size_mm":member["size_mm"],"edited_axis":choice.axis,"new_axis_size_mm":choice.new_size_mm,"same_topology_material_subset":true});
        let result = action::run_local(
            checkpoint,
            checkpoint_pin,
            selected_root,
            selected_group,
            scope,
            choice,
            native,
            native_pin,
            out,
            allow_isolated_edit,
        )?;
        let cp = out.join("successor.checkpoint.json");
        let pin = result["checkpoint_sha256"]
            .as_str()
            .ok_or_else(|| err(ErrorCode::Unknown, "current native successor pin absent"))?;
        let revision = result["revision"].as_u64().ok_or_else(|| {
            err(
                ErrorCode::Unknown,
                "current native successor revision absent",
            )
        })?;
        let preview_dir = out.join("preview");
        let preview = crate::native_preview_capture::capture_local_preview(
            &cp,
            pin,
            native,
            native_pin,
            &preview_dir,
            revision,
            expected_occurrences,
            true,
        );
        let candidate = if let Ok(report) = &preview {
            let preview = preview_dir.join("preview.png");
            let receipt = preview_dir.join("complete.json");
            Some(SupervisorCandidate {
                checkpoint: cp,
                checkpoint_sha256: pin.to_owned(),
                preview_sha256: report["png_sha256"]
                    .as_str()
                    .ok_or_else(|| err(ErrorCode::Unknown, "actual preview pin absent"))?
                    .to_owned(),
                preview,
                preview_receipt_sha256: crate::reference_runner::digest_file(&receipt, 128 * 1024)?,
                preview_receipt: receipt,
                document_summary: summary,
            })
        } else {
            None
        };
        let receipt = json!({"schema":"tomoai.scoped-box-agent-result/1","state":if candidate.is_some(){"isolated_native_draft_ready_for_review"}else{"isolated_native_draft_preview_unavailable"},"provider_http_receipts":self.receipts,"provider_boundary_attempts":self.receipts.len(),"reported_tokens":self.total_tokens,"actual_remote_model_calls":if self.config.provider.is_local(){json!(0)}else{Value::Null},"mcp_call":call,"mcp_reply":reply,"native_successor":result,"preview":preview.as_ref().ok(),"preview_fault":preview.as_ref().err(),"supervision_accepted":false,"project_write_authorized":false,"explicit_apply_required":true});
        Ok(ScopedBoxDraft {
            receipt,
            supervisor_candidate: candidate,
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
    #[ignore = "actual accepted shared-floor checkpoint, pinned native executable and curl required"]
    fn actual_selected_floor_agent_mcp_native_and_supervisor() {
        let path = |k: &str| PathBuf::from(std::env::var_os(k).unwrap());
        let source = path("TOMOAI_SCOPE_TEST_CP");
        let out = path("TOMOAI_SCOPE_TEST_OUT");
        let native = path("TOMOAI_SCOPE_TEST_NATIVE");
        let curl = path("TOMOAI_COMPAT_CURL");
        let native_pin = crate::reference_runner::digest_file(&native, 256 * 1024 * 1024).unwrap();
        let curl_pin = crate::reference_runner::digest_file(&curl, 256 * 1024 * 1024).unwrap();
        let raw = std::fs::read(&source).unwrap();
        let pin = hash(&raw);
        let before: Value = serde_json::from_slice(&raw).unwrap();
        let graph =
            |v: &Value| v["edits"][v["cursor"].as_u64().unwrap() as usize - 1]["document"].clone();
        let g = graph(&before);
        let group = &g["groups"][1];
        let selected = group["members"][0].as_str().unwrap();
        let group_id = group["id"].as_str().unwrap();
        assert_eq!(g["groups"].as_array().unwrap().len(), 2);
        assert_eq!(g["definitions"].as_array().unwrap().len(), 1);
        assert_eq!(g["instances"].as_array().unwrap().len(), 4);
        let count = g["instances"].as_array().unwrap().len()
            * g["definitions"][0]["members"].as_array().unwrap().len();
        let prompt =
            "只把选中楼层这组重复开间的左侧边墙减薄到75毫米，其他楼层和共享原母件保持不变。";
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            for n in 0..2 {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(60)))
                    .unwrap();
                let mut reader = BufReader::new(socket.try_clone().unwrap());
                let mut size = None;
                loop {
                    let mut l = String::new();
                    reader.read_line(&mut l).unwrap();
                    if l == "\r\n" {
                        break;
                    }
                    if let Some(v) = l.to_ascii_lowercase().strip_prefix("content-length:") {
                        size = Some(v.trim().parse::<usize>().unwrap())
                    }
                }
                let mut raw = vec![0; size.unwrap()];
                reader.read_exact(&mut raw).unwrap();
                let req: Value = serde_json::from_slice(&raw).unwrap();
                let answer = if n == 0 {
                    let model: Value =
                        serde_json::from_str(req["messages"][1]["content"].as_str().unwrap())
                            .unwrap();
                    assert_eq!(model["original"], prompt);
                    assert_eq!(model["current_controls"]["scope"], "this_floor_instances");
                    assert_eq!(model["current_controls"]["affected_instance_count"], 2);
                    assert_eq!(model["offers"][0]["tool"], action::TOOL);
                    assert_eq!(model["current_controls"]["members"][0]["size_mm"][0], 100);
                    assert!(!model.to_string().contains("checkpoint.json"));
                    json!({"type":"call","tool":action::TOOL,"arguments":{"member_index":0,"axis":0,"new_size_mm":75}})
                } else {
                    assert!(req["messages"][1]["content"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|x| x["image_url"]["url"]
                            .as_str()
                            .is_some_and(|u| u.starts_with("data:image/png;base64,"))));
                    json!({"decision":"accept","deviations":[],"local_corrections":[],"user_question":null})
                };
                let chunk = json!({"object":"chat.completion.chunk","id":format!("scope-{n}"),"model":"fixture","choices":[{"index":0,"delta":{"content":answer.to_string()},"finish_reason":"stop"}]});
                let usage = json!({"object":"chat.completion.chunk","id":format!("scope-{n}"),"model":"fixture","choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
                let body = format!("data: {chunk}\n\ndata: {usage}\n\ndata: [DONE]\n\n");
                write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\n{}",body.len(),body).unwrap();
            }
        });
        let host = || {
            CompatibleHost::new(
                CompatibleConfig::new(CompatibleProvider::Local { port }, "fixture", None, 120)
                    .unwrap()
                    .with_max_task_tokens(80000)
                    .unwrap(),
                curl.clone(),
                curl_pin.clone(),
                true,
                CancelToken::default(),
            )
            .unwrap()
        };
        let mut model = host();
        let result = model
            .run_scoped_box_action(
                prompt,
                &source,
                &pin,
                selected,
                Some(group_id),
                action::EditScope::ThisFloorInstances,
                count as u64,
                &native,
                &native_pin,
                &out,
                true,
                true,
            )
            .unwrap();
        assert_eq!(
            result.receipt["state"], "isolated_native_draft_ready_for_review",
            "{}",
            result.receipt
        );
        assert_eq!(result.receipt["mcp_reply"]["result"]["isError"], false);
        assert_eq!(
            result.receipt["native_successor"]["affected_instance_ids"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(result.receipt["project_write_authorized"], false);
        let candidate = result.supervisor_candidate.as_ref().unwrap();
        let review = host()
            .supervise_once(prompt, &[], candidate, true, None)
            .unwrap();
        server.join().unwrap();
        assert_eq!(review.decision, Some(SupervisorDecision::Accept));
        assert!(!review.project_write_authorized);
        assert_eq!(review.checkpoint_sha256, candidate.checkpoint_sha256);
        let after: Value =
            serde_json::from_slice(&std::fs::read(&candidate.checkpoint).unwrap()).unwrap();
        let h = graph(&after);
        assert_eq!(h["groups"], g["groups"]);
        assert_eq!(h["instances"][0], g["instances"][0]);
        assert_eq!(h["instances"][1], g["instances"][1]);
        assert_eq!(h["definitions"][0], g["definitions"][0]);
        assert_eq!(
            h["objects"].as_array().unwrap()[..3],
            g["objects"].as_array().unwrap()[..]
        );
        assert_eq!(
            after["cursor"].as_u64().unwrap(),
            before["cursor"].as_u64().unwrap() + 1
        );
        assert_eq!(std::fs::read(&source).unwrap(), raw);
        std::fs::write(
            out.join("agent-action-receipt.json"),
            serde_json::to_vec_pretty(&result.receipt).unwrap(),
        )
        .unwrap();
        std::fs::write(
            out.join("supervisor-review.json"),
            serde_json::to_vec_pretty(&review).unwrap(),
        )
        .unwrap();
        eprintln!(
            "actual local Agent/MCP/native/independent supervisor proof: {}",
            out.display()
        );
    }
}
