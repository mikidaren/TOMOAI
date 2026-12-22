//! Local CLI adapter for the actual agent intake and already-certified wall executor.
//! Operator flags and the named request are never put in a provider frame.
use super::{hash, invalid, run_loop, End, Journal, LoopHost, PrepareTool};
use crate::{
    ask::{ask, AskOutcome},
    goal::{GoalKind, GoalSource},
    mcp::LocalAgentMcp,
    request::strict_json_bounded_depth,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{path::Path, time::Instant};

pub const MAX_LOCAL_CAD_OPERATOR_INPUT: usize = 16 * 1024;

pub struct LocalCadOperatorPaths<'a> {
    pub native: &'a Path,
    pub native_sha256: &'a str,
    pub source: &'a Path,
    pub source_sha256: &'a str,
    pub out: &'a Path,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OperatorRequest {
    schema: String,
    prompt: String,
    wall_request: Value,
}
struct OperatorHost<'a> {
    mcp: LocalAgentMcp,
    paths: LocalCadOperatorPaths<'a>,
    pending: Option<(String, Vec<u8>)>,
}
impl LoopHost for OperatorHost<'_> {
    fn execute_local_cad_draft(&mut self, goal_sha: &str) -> Result<Option<Value>> {
        let (exact_sha, raw) = self
            .pending
            .take()
            .ok_or_else(|| invalid("local CAD selection already consumed"))?;
        if exact_sha != goal_sha {
            return Err(Fault::new(
                ErrorCode::Stale,
                "local CAD selection does not match original goal",
            ));
        }
        let p = &self.paths;
        crate::cad_wall_execute::execute_pinned(
            p.native,
            p.native_sha256,
            p.source,
            p.source_sha256,
            p.out,
            true,
            &raw,
        )
        .map(Some)
    }
    fn mcp(&mut self, frame: &[u8], deadline: Instant) -> Result<Option<Vec<u8>>> {
        self.mcp.exchange(frame, deadline)
    }
    fn allow_provider_payload(&mut self, _: &[u8]) -> bool {
        false
    }
    fn infer(&mut self, _: &[u8], _: Instant, _: usize) -> Result<Vec<u8>> {
        Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "local CAD operator has no provider",
        ))
    }
}

pub fn run_local_cad_operator(
    paths: LocalCadOperatorPaths<'_>,
    operator_confirmed: bool,
    raw: &[u8],
) -> Result<Value> {
    if !operator_confirmed {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "explicit isolated local CAD confirmation required",
        ));
    }
    let v = strict_json_bounded_depth(raw, MAX_LOCAL_CAD_OPERATOR_INPUT, 24)
        .map_err(|_| invalid("bounded strict local CAD operator request required"))?;
    let r: OperatorRequest =
        serde_json::from_value(v).map_err(|_| invalid("invalid local CAD operator request"))?;
    if r.schema != "tomoai.local-cad-operator/1"
        || !r.wall_request.is_object()
        || r.prompt.is_empty()
        || r.prompt.len() > 8192
        || r.prompt.encode_utf16().count() > 2048
    {
        return Err(invalid(
            "local CAD schema, bounded prompt and named wall_request required",
        ));
    }
    // Fail a non-CAD prompt before even configuring the operator host; the same
    // ask is independently run by the real agent MCP path before the one-shot hook.
    if !matches!(ask(&r.prompt).outcome, AskOutcome::GoalIntake{goal,..}
        if goal.goal_kind == GoalKind::CadReconstruction && goal.source == GoalSource::LocalCad)
    {
        return Err(invalid(
            "this local operator accepts CAD reconstruction only",
        ));
    }
    let text = r.prompt.to_lowercase();
    if [
        "不要建模",
        "不用建模",
        "禁止建模",
        "不生成模型",
        "不生成草稿",
        "只做诊断",
        "只读诊断",
        "不允许假设",
        "do not model",
        "do not generate",
        "diagnostic only",
        "review only",
        "no assumptions",
    ]
    .iter()
    .any(|term| text.contains(*term))
    {
        return Err(invalid(
            "prompt conflicts with isolated modeling or assumed design dimensions",
        ));
    }
    let req =
        serde_json::to_vec(&r.wall_request).map_err(|_| invalid("local wall request encoding"))?;
    if req.len() > crate::cad_wall_draft::MAX_INPUT {
        return Err(invalid("local wall request exceeds CAD wall input budget"));
    }
    let goal_sha = hash(r.prompt.as_bytes());
    let request_sha = hash(&req);
    let mut h = OperatorHost {
        mcp: LocalAgentMcp::default(),
        paths,
        pending: Some((goal_sha.clone(), req)),
    };
    let mut j = Journal::default();
    let End::LocalCadDraft { receipt } = run_loop(&mut h, &r.prompt, &PrepareTool::ALL, &mut j)?
    else {
        return Err(invalid(
            "local CAD path did not produce a verified isolated wall",
        ));
    };
    Ok(json!({
        "schema":"tomoai.agent-local-cad-run/1",
        "outcome":{"state":"local_cad_draft","original_prompt_sha256":goal_sha,
            "operator_wall_request_canonical_sha256":request_sha,"scope":"one_selected_wall_portal",
            "whole_cad_reconstructed":false,"original_goal_completed":false,
            "actual_interactive_confirmation_verified":false,"receipt":receipt},
        "provider_attempts":j.provider_attempts, "provider_payload_count":0,"model_calls":0,
        "network_calls":0,"mcp_journal":j,"native_geometry_generated":true,
        "existing_project_written":false,"project_write_authorized":false
    }))
}
