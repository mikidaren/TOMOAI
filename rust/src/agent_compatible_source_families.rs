//! Explicit local model review of host-registered source families. The same
//! provider transport and actual MCP dispatch prepare a proposal, never CAD.
use super::*;
use crate::dxf_progressive_append::{
    PendingSourceReplacement, SourceReplacementSession, SOURCE_REPLACEMENT_TOOL,
};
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

pub(super) fn rpc(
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

pub struct SourceReplacementReview {
    pub receipt: Value,
    pending: Option<PendingSourceReplacement>,
}
impl SourceReplacementReview {
    /// This is only a selected review; owner approval remains separate.
    pub fn into_pending(self) -> Option<PendingSourceReplacement> {
        self.pending
    }
}
#[derive(Clone, Copy)]
enum SourceReviewKind {
    Family,
    Replacement,
}
impl SourceReviewKind {
    fn tool(self) -> &'static str {
        match self {
            Self::Family => TOOL,
            Self::Replacement => SOURCE_REPLACEMENT_TOOL,
        }
    }
    fn awaiting(self) -> &'static str {
        match self {
            Self::Family => "awaiting_isolated_draft_approval",
            Self::Replacement => "awaiting_explicit_owner_confirmation",
        }
    }
    fn state(self, suffix: &str) -> String {
        format!(
            "source_{}_review_{suffix}",
            match self {
                Self::Family => "family",
                Self::Replacement => "replacement",
            }
        )
    }
    fn prepared(self, actual: &Value, mcp: &LocalAgentMcp) -> bool {
        match self {
            Self::Family => {
                actual["receipt"]["explicit_accepted_family_count"]
                    .as_u64()
                    .unwrap_or(0)
                    > 0
                    && actual["native_draft_written"] == false
                    && mcp.has_registered_source_family_artifacts()
            }
            Self::Replacement => {
                actual["state"] == self.awaiting()
                    && actual["native_geometry_written"] == false
                    && actual["owner_confirmation_required"] == true
                    && mcp.has_pending_source_replacement()
            }
        }
    }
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
        self.authorize_bound_source_review(prompt, allow_derived_local_source_text)?;
        self.mcp = LocalAgentMcp::with_registered_source_families(
            RegisteredSourceFamilySession::open(host_request)?,
        );
        self.run_bound_source_review(prompt, SourceReviewKind::Family)
    }
    /// Host-selected real source conflict catalog. Actor can only choose an
    /// actual pending proposal; a separate owner action executes it.
    pub fn run_source_replacement_review(
        &mut self,
        prompt: &str,
        catalog: &Path,
        catalog_sha256: &str,
        current_checkpoint_sha256: &str,
        current_revision: u64,
        allow_derived_local_source_text: bool,
    ) -> Result<SourceReplacementReview> {
        self.authorize_bound_source_review(prompt, allow_derived_local_source_text)?;
        self.mcp = LocalAgentMcp::with_source_replacements(SourceReplacementSession::open(
            catalog.to_path_buf(),
            catalog_sha256.to_owned(),
            current_checkpoint_sha256.to_owned(),
            current_revision,
        )?);
        let review = self.run_bound_source_review(prompt, SourceReviewKind::Replacement)?;
        let pending = review
            .prepared
            .and_then(|mut mcp| mcp.take_pending_source_replacement());
        Ok(SourceReplacementReview {
            receipt: review.receipt,
            pending,
        })
    }
    fn authorize_bound_source_review(
        &self,
        prompt: &str,
        allow_derived_local_source_text: bool,
    ) -> Result<()> {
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
        Ok(())
    }
    fn run_bound_source_review(
        &mut self,
        prompt: &str,
        kind: SourceReviewKind,
    ) -> Result<RegisteredSourceFamilyReview> {
        let tool = kind.tool();
        self.run_started = true;
        let deadline = Instant::now() + Duration::from_secs(self.deadline_seconds(false));
        rpc(
            self,
            1,
            "initialize",
            json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":match kind{SourceReviewKind::Family=>"registered-source-family-host",SourceReviewKind::Replacement=>"source-replacement-host"},"version":"1"}}),
            deadline,
        )?;
        self.mcp(
            br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            deadline,
        )?;
        let catalog = rpc(self, 2, "tools/list", json!({}), deadline)?;
        let offer = catalog["tools"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["name"] == tool))
            .ok_or_else(|| invalid("registered source family MCP capability unavailable"))?
            .clone();
        let mut latest_catalog = Value::Null;
        let mut latest_scope = Value::Null;
        let mut latest = Value::Null;
        let mut observations = Vec::new();
        let mut receipt = Value::Null;
        let mut outcome = kind.state("incomplete");
        let mut fault = Value::Null;
        for turn in 0..self.config.provider_attempt_limit() {
            if self.cancel.is_cancelled() || Instant::now() >= deadline {
                break;
            }
            let frame = json!({
                "schema":match kind{SourceReviewKind::Family=>"tomoai.registered-source-family-agent-turn/1",SourceReviewKind::Replacement=>"tomoai.source-replacement-agent-turn/1"},"original":prompt,
                "offers":[{"tool":offer["name"],"description":offer["description"],"inputSchema":offer["inputSchema"]}],
                "latest_catalog":latest_catalog,"latest_scope":latest_scope,"latest_tool_result":latest,
                "instruction":match kind{SourceReviewKind::Family=>"Use the bound local source-family tool: catalog actual candidates and nominal intervals; inspect an actual scope if needed; prepare only selected IDs with explicit adjustable controls. Unknown source roles/levels or unfinished geometry remain unknown. Choose only requested families. The host cannot Apply or generate native CAD from this review. If evidence is insufficient, stop. No file paths or external lookup.",SourceReviewKind::Replacement=>"Review the bound source conflict catalog. Inspect actual old/new source and native occurrence evidence for a requested review ID, then prepare only one appropriate actual candidate for explicit owner approval. Do not assert measurement, choose unsupported geometry, supply paths, approve or Apply. If evidence is insufficient, stop."},
                "reply_contract":{"exactly_one_json_object":[{"type":"call","tool":tool,"arguments":"use offered operation schema"},{"type":"stop","reason":"unresolved source or user choice"}]}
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
                    outcome = kind.state("stopped");
                    receipt = json!({"reason":reason});
                    break;
                }
                Some(Decision::Call { tool, arguments }) if tool == kind.tool() => {
                    let result = match rpc(
                        self,
                        3 + turn as u32,
                        "tools/call",
                        json!({"name":kind.tool(),"arguments":arguments}),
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
                        latest = json!({"state":match kind{SourceReviewKind::Family=>"source_family_tool_refused",SourceReviewKind::Replacement=>"source_replacement_tool_refused"},"message":"Use the actual catalog/scope and typed selection schema."});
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
                        Some("prepare") if kind.prepared(actual, &self.mcp) => {
                            receipt = actual.clone();
                            outcome = kind.awaiting().into();
                            break;
                        }
                        _ => latest = actual.clone(),
                    }
                }
                _ => {
                    latest = json!({"state":match kind{SourceReviewKind::Family=>"invalid_source_family_decision",SourceReviewKind::Replacement=>"invalid_source_replacement_decision"},"message":"Only the offered call or stop is accepted."})
                }
            }
        }
        let prepared = if outcome == kind.awaiting() && !self.cancel.is_cancelled() {
            Some(std::mem::take(&mut self.mcp))
        } else {
            if self.cancel.is_cancelled() {
                outcome = kind.state("cancelled");
            }
            None
        };
        let result = json!({"schema":match kind{SourceReviewKind::Family=>"tomoai.registered-source-family-agent-review/1",SourceReviewKind::Replacement=>"tomoai.source-replacement-agent-review/1"},"state":outcome,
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

    #[test]
    #[ignore = "actual generic native source replacement catalog and local curl required"]
    fn actual_local_compatible_source_replacement_review_protocol() {
        let path =
            PathBuf::from(std::env::var_os("TOMOAI_GENERIC_SOURCE_REPLACEMENT_CATALOG").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_REPLACEMENT_HOST_PROOF_OUT").unwrap());
        let curl = PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap());
        let digest = |p: &Path| crate::reference_runner::digest_file(p, 512 * 1024 * 1024).unwrap();
        let catalog: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let pin = digest(&path);
        let cp = catalog["source_checkpoint_sha256"]
            .as_str()
            .unwrap()
            .to_owned();
        let rev = catalog["source_revision"].as_u64().unwrap();
        let mut files = vec![path.clone()];
        for e in catalog["entries"].as_array().unwrap() {
            let s = &e["proposal"]["selection"];
            let prior = PathBuf::from(s["prior"]["receipt_path"].as_str().unwrap());
            let v: Value = serde_json::from_slice(&std::fs::read(&prior).unwrap()).unwrap();
            files.extend([
                prior,
                PathBuf::from(v["native_checkpoint_path"].as_str().unwrap()),
                PathBuf::from(s["replacement"]["checkpoint_path"].as_str().unwrap()),
                PathBuf::from(s["replacement"]["component_draft_path"].as_str().unwrap()),
            ]);
        }
        let before = files.iter().map(|p| digest(p)).collect::<Vec<_>>();
        let prompt="Compare the source section conflicts. Prepare the second candidate for my review; do not apply.";
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let mut chosen = Value::Null;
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
                assert_eq!(frame["offers"][0]["tool"], SOURCE_REPLACEMENT_TOOL);
                assert!(!frame
                    .to_string()
                    .contains("source-replacement-catalog.json"));
                let args = match n {
                    0 => json!({"operation":"catalog","limit":8}),
                    1 => {
                        let rows = frame["latest_catalog"]["entries"].as_array().unwrap();
                        assert_eq!(rows.len(), 2);
                        chosen = rows[1]["review_id"].clone();
                        json!({"operation":"inspect","review_id":chosen})
                    }
                    _ => {
                        let actual = &frame["latest_scope"];
                        assert_eq!(actual["candidate"]["review_id"], chosen);
                        assert!(!actual["old_source_segment_references"]
                            .as_array()
                            .unwrap()
                            .is_empty());
                        assert!(!actual["replacement_source_segment_references"]
                            .as_array()
                            .unwrap()
                            .is_empty());
                        json!({"operation":"prepare","review_id":chosen})
                    }
                };
                let answer = json!({"type":"call","tool":SOURCE_REPLACEMENT_TOOL,"arguments":args});
                let chunk = json!({"object":"chat.completion.chunk","id":format!("source-replacement-{n}"),"model":"fixture","choices":[{"index":0,"delta":{"content":answer.to_string()},"finish_reason":"stop"}]});
                let usage = json!({"object":"chat.completion.chunk","id":format!("source-replacement-{n}"),"model":"fixture","choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
                let body = format!("data: {chunk}\n\ndata: {usage}\n\ndata: [DONE]\n\n");
                write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
            }
        });
        let mut host = CompatibleHost::new(
            CompatibleConfig::new(CompatibleProvider::Local { port }, "fixture", None, 120)
                .unwrap()
                .with_max_task_tokens(200_000)
                .unwrap(),
            curl.clone(),
            digest(&curl),
            true,
            CancelToken::default(),
        )
        .unwrap();
        assert!(host
            .run_source_replacement_review(prompt, &path, &pin, &cp, rev, false)
            .is_err());
        assert!(host
            .run_source_replacement_review(prompt, &path, &pin, &cp, rev + 1, true)
            .is_err());
        let review = host
            .run_source_replacement_review(prompt, &path, &pin, &cp, rev, true)
            .unwrap();
        server.join().unwrap();
        assert_eq!(
            review.receipt["state"], "awaiting_explicit_owner_confirmation",
            "{}",
            review.receipt
        );
        assert_eq!(review.receipt["provider_boundary_attempts"], 3);
        assert_eq!(review.receipt["reported_tokens"], 390);
        assert_eq!(review.receipt["actual_remote_model_calls"], 0);
        assert_eq!(review.receipt["native_geometry_written"], false);
        assert_eq!(review.receipt["apply_performed"], false);
        let receipt = review.receipt.clone();
        let pending = review.into_pending().unwrap();
        assert_eq!(
            pending.selected_review_id,
            catalog["entries"][1]["review_id"].as_str().unwrap()
        );
        assert_eq!(pending.catalog_sha256, pin);
        assert_eq!(pending.current_checkpoint_sha256, cp);
        assert_eq!(pending.current_revision, rev);
        assert!(pending.owner_confirmation_required);
        assert_eq!(files.iter().map(|p| digest(p)).collect::<Vec<_>>(), before);
        std::fs::create_dir(&out).unwrap();
        std::fs::write(
            out.join("review-result.json"),
            serde_json::to_vec(&receipt).unwrap(),
        )
        .unwrap();
        std::fs::write(
            out.join("pending-owner-approval.json"),
            serde_json::to_vec(&pending).unwrap(),
        )
        .unwrap();
    }
}
