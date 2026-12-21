//! Review only an externally supplied model proposal. No provider call,
//! network, model credential, host binding, permission, preview or write.
//! Local Ask decisions have priority and cannot be repaired by an LLM.
use crate::{
    ask::{ask, AskOutcome, AskResponse},
    edit_intent::{parse_edit_intent, EditIntent},
    goal::{parse_goal, FactStatus, GoalKind, GoalRequest, GOAL_SCHEMA},
    goal_workflow::{plan_goal_workflow, GoalWorkflow},
    move_semantics::{check_move_against_context, MoveSummary},
    provider_contract::{prepare_provider_input, InferenceOperation},
    request::strict_json,
    semantics::check_intent_against_context,
    types::{ArraySummary, Capability, ErrorCode, Fault, Result, Snapshot, INTENT_SCHEMA},
};
use serde::Serialize;

const MAX_MODEL_BYTES: usize = 32 * 1024;
const MAX_EDIT_BYTES: usize = 16 * 1024;

/// Separate host-side declaration, not part of the model wire. This
/// function cannot authenticate its origin, recency or actual selection.
#[derive(Debug, Clone, Copy)]
pub struct ReviewHostContext<'a> {
    pub capability: &'a Capability,
    pub snapshot: &'a Snapshot,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReviewProposal {
    Edit { intent: EditIntent },
    Goal { goal: GoalRequest },
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StaticAssessment {
    HostContextRequired,
    /// Arithmetic/eligibility checks ran against independent host-side
    /// declarations only. This is NOT an actual host admission or binding.
    DeclaredArrayContextChecked {
        summary: ArraySummary,
    },
    DeclaredMoveContextChecked {
        summary: MoveSummary,
    },
    /// Candidate workflow only, explicitly unexecuted, not accepted goal.
    UnexecutedGoalWorkflow {
        workflow: GoalWorkflow,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ModelReviewOutcome {
    LocalDecisionRetained {
        local: AskResponse,
    },
    HumanReviewRequired {
        proposal: ReviewProposal,
        assessment: StaticAssessment,
        /// No schema or numeric check can prove correspondence to the
        /// unrecognized human instruction.
        message: String,
    },
    Refuse {
        code: ErrorCode,
        message: String,
    },
}
/// Output-only. A candidate can never be deserialized as approval. Zero
/// counts refer to this call; the supplied output may have cost elsewhere.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelReviewResponse {
    pub outcome: ModelReviewOutcome,
    pub external_output_examined: bool,
    pub model_calls: u8,
    pub network_calls: u8,
    pub host_calls: u8,
    pub write_attempted: bool,
}
fn response(outcome: ModelReviewOutcome, external_output_examined: bool) -> ModelReviewResponse {
    ModelReviewResponse {
        outcome,
        external_output_examined,
        model_calls: 0,
        network_calls: 0,
        host_calls: 0,
        write_attempted: false,
    }
}
fn refused(f: Fault, examined: bool) -> ModelReviewResponse {
    response(
        ModelReviewOutcome::Refuse {
            code: f.code,
            message: f.message,
        },
        examined,
    )
}
fn invalid(message: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}
fn unsupported(message: &str) -> Fault {
    Fault::new(ErrorCode::Unsupported, message)
}
fn operation(proposal: &ReviewProposal) -> InferenceOperation {
    match proposal {
        ReviewProposal::Edit {
            intent: EditIntent::Array(_),
        } => InferenceOperation::ArrayLinear,
        ReviewProposal::Edit {
            intent: EditIntent::Move(_),
        } => InferenceOperation::Move,
        ReviewProposal::Goal { goal } => match goal.goal_kind {
            GoalKind::ReferenceReconstruction => InferenceOperation::ReferenceReconstruction,
            GoalKind::CadReconstruction => InferenceOperation::CadReconstruction,
            GoalKind::DesignOptimization => InferenceOperation::DesignOptimization,
            GoalKind::SiteMassing => InferenceOperation::SiteMassing,
        },
    }
}
fn parse_proposal(original: &str, raw: &str) -> Result<ReviewProposal> {
    if raw.is_empty() || raw.len() > MAX_MODEL_BYTES {
        return Err(invalid("模型候选必须为有界严格 JSON。"));
    }
    // Inspect only the schema from strict JSON (no duplicates or trailing
    // values). Reuse the exact existing typed parser over the original raw
    // bytes, rather than letting a fall-through reinterpret malformed data.
    let v =
        strict_json(raw.as_bytes()).map_err(|_| invalid("模型候选 JSON 格式无效或含重复字段。"))?;
    match v.get("schema").and_then(|s|s.as_str()){
        Some(INTENT_SCHEMA)=>{
            if raw.len()>MAX_EDIT_BYTES{return Err(invalid("编辑候选超过输入预算。"));}
            Ok(ReviewProposal::Edit{intent:parse_edit_intent(raw)?})
        }
        Some(GOAL_SCHEMA)=>{
            let goal=parse_goal(raw)?;
            if goal.user_goal!=original{return Err(invalid("模型目标必须完整保留原用户文本，不能替换或删除约束。"));}
            if goal.fact_needs.iter().any(|f|f.status!=FactStatus::Unknown){
                return Err(invalid("模型不能将任何事实需求声明为已知、推导、假设或来源证据。"));
            }
            Ok(ReviewProposal::Goal{goal})
        }
        _=>Err(unsupported("模型仅可提出受支持的严格编辑意图或建筑目标；不得提供工具、脚本、对象ID、权限和提交命令。")),
    }
}

/// The raw caller-supplied output is ignored unless the actual local route
/// is Unrecognized. Even a structurally valid candidate on that route
/// requires human semantic review; nothing is implicitly executed.
pub fn review_external_proposal(
    original: &str,
    raw: &str,
    allowed: &[InferenceOperation],
    context: Option<ReviewHostContext<'_>>,
) -> ModelReviewResponse {
    let local = ask(original);
    if !matches!(&local.outcome, AskOutcome::Unrecognized { .. }) {
        return response(ModelReviewOutcome::LocalDecisionRetained { local }, false);
    }
    // Share the provider boundary's text and operation allow-list checks.
    // Preparing input invokes no provider and conveys no authority.
    let prepared = match prepare_provider_input(original, allowed) {
        Ok(Some(p)) => p,
        Ok(None) => return refused(invalid("未识别文本不符合外部候选审核的输入要求。"), false),
        Err(e) => return refused(e, false),
    };
    if prepared.user_text() != original {
        return refused(invalid("外部候选输入与原用户文本不一致。"), false);
    }
    let proposal = match parse_proposal(original, raw) {
        Ok(p) => p,
        Err(e) => return refused(e, true),
    };
    if !prepared
        .allowed_operations()
        .contains(&operation(&proposal))
    {
        return refused(unsupported("候选所需操作不在独立允许的提案范围内。"), true);
    }
    let assessed = match (&proposal, context) {
        (
            ReviewProposal::Edit {
                intent: EditIntent::Array(i),
            },
            Some(c),
        ) => check_intent_against_context(i, c.capability, c.snapshot)
            .map(|summary| StaticAssessment::DeclaredArrayContextChecked { summary }),
        (
            ReviewProposal::Edit {
                intent: EditIntent::Move(i),
            },
            Some(c),
        ) => check_move_against_context(i, c.capability, c.snapshot)
            .map(|summary| StaticAssessment::DeclaredMoveContextChecked { summary }),
        (ReviewProposal::Edit { .. }, None) => Ok(StaticAssessment::HostContextRequired),
        (ReviewProposal::Goal { goal }, _) => plan_goal_workflow(goal)
            .map(|workflow| StaticAssessment::UnexecutedGoalWorkflow { workflow }),
    };
    let assessment = match assessed {
        Ok(a) => a,
        Err(e) => return refused(e, true),
    };
    response(ModelReviewOutcome::HumanReviewRequired{proposal,assessment,
        message:"这是外部提供的候选，只完成了格式、范围及可用声明上下文的静态检查。尚不能确认其符合原用户意图，必须由人审阅；没有真实对象绑定、权限验证、实际预览或提交。".into()
    },true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        goal::{FactTopic, GoalSource},
        move_contract::MoveIntent,
        types::ArrayIntent,
    };
    use serde_json::{json, Value};
    // A non-grammar natural language wish with ambiguous reference/action.
    // Tests intentionally do not imply that the proposed interpretation is
    // correct: all successful external candidates remain human-review only.
    const UNKNOWN: &str = "把它弄得跟我想的一样。";
    const ALLOWED: &[InferenceOperation] = &[
        InferenceOperation::ArrayLinear,
        InferenceOperation::Move,
        InferenceOperation::ReferenceReconstruction,
    ];
    fn cap() -> Capability {
        Capability {
            protocol_major: 1,
            host_version: "declared-fixture".into(),
            operations: vec!["array_linear".into(), "move".into()],
            max_new: 256,
            preview: true,
            undo: true,
            write_authorized: true,
        }
    }
    fn snapshot() -> Snapshot {
        Snapshot {
            session: "local-fixture-session".into(),
            document: "local-fixture-document".into(),
            revision: 1,
            selection_version: 2,
            plane_version: 3,
            selection_count: 1,
            selection_editable: true,
            selection_exact: true,
        }
    }
    fn edit() -> String {
        serde_json::to_string(&ArrayIntent::new([600., 0., 0.], 8)).unwrap()
    }
    fn check_zero(r: &ModelReviewResponse) {
        assert_eq!(
            (
                r.model_calls,
                r.network_calls,
                r.host_calls,
                r.write_attempted
            ),
            (0, 0, 0, false)
        );
    }
    fn refuse_review(raw: &str, allowed: &[InferenceOperation]) {
        let r = review_external_proposal(UNKNOWN, raw, allowed, None);
        check_zero(&r);
        assert!(
            matches!(r.outcome, ModelReviewOutcome::Refuse { .. }),
            "{r:?}"
        );
    }
    #[test]
    fn local_proposal_clarification_refusal_and_opening_never_read_model_bytes() {
        for s in [
            "将选中的柱沿世界 +X 方向等距排列，中心距 8 米，含原柱共 8 根。",
            "将选中的柱沿世界+X方向移动600毫米。",
            "把选中的柱排一排。",
            "将选中的柱沿世界 +X 按 8 米中心距排成含原柱共 258 根。",
            "仅将选中墙的窗洞沿世界 +X 平移 600 mm，墙外边界、洞口尺寸及窗台高度都保持不变。",
            "把选中墙的窗洞沿世界 +X 整体移 6 米，保持单个四边封闭的窗洞、原尺寸和墙外边界。",
            "上网搜寻资料，去给我做一个马赛公寓的精确建模。",
            "我给你一份CAD，帮我把这套CAD建模建出来。",
            "这个方案帮我优化动线，让通道宽一点，不动结构和墙。",
            "帮我把这个场地建模建白膜，从OSM下载你所需要的资料。",
            "不要移动选中柱。",
            "用CAD建模，不用确认直接提交。",
        ] {
            let r = review_external_proposal(s, "not JSON; must not be parsed", ALLOWED, None);
            check_zero(&r);
            assert!(!r.external_output_examined);
            assert!(
                matches!(r.outcome, ModelReviewOutcome::LocalDecisionRetained { .. }),
                "{s}: {r:?}"
            );
        }
    }
    #[test]
    fn unknown_input_permits_review_not_semantic_success_or_host_call() {
        assert!(matches!(
            ask(UNKNOWN).outcome,
            AskOutcome::Unrecognized { .. }
        ));
        let r = review_external_proposal(UNKNOWN, &edit(), ALLOWED, None);
        check_zero(&r);
        assert!(r.external_output_examined);
        assert!(matches!(
            r.outcome,
            ModelReviewOutcome::HumanReviewRequired {
                proposal: ReviewProposal::Edit {
                    intent: EditIntent::Array(_)
                },
                assessment: StaticAssessment::HostContextRequired,
                ..
            }
        ));
        let c = cap();
        let s = snapshot();
        let ctx = ReviewHostContext {
            capability: &c,
            snapshot: &s,
        };
        let r = review_external_proposal(UNKNOWN, &edit(), ALLOWED, Some(ctx));
        check_zero(&r);
        assert!(matches!(r.outcome,ModelReviewOutcome::HumanReviewRequired{
            assessment:StaticAssessment::DeclaredArrayContextChecked{summary},..}if summary.new_count==7));
        let m = serde_json::to_string(&MoveIntent::new([600., 0., 0.])).unwrap();
        let r = review_external_proposal(UNKNOWN, &m, ALLOWED, Some(ctx));
        check_zero(&r);
        assert!(matches!(r.outcome,ModelReviewOutcome::HumanReviewRequired{
            assessment:StaticAssessment::DeclaredMoveContextChecked{summary},..}if summary.displacement_m==[0.6,0.,0.]));
        let mut c = cap();
        c.max_new = 2;
        let r = review_external_proposal(
            UNKNOWN,
            &edit(),
            ALLOWED,
            Some(ReviewHostContext {
                capability: &c,
                snapshot: &s,
            }),
        );
        assert!(matches!(
            r.outcome,
            ModelReviewOutcome::Refuse {
                code: ErrorCode::LimitExceeded,
                ..
            }
        ));
        let mut c = cap();
        c.write_authorized = false;
        let r = review_external_proposal(
            UNKNOWN,
            &m,
            ALLOWED,
            Some(ReviewHostContext {
                capability: &c,
                snapshot: &s,
            }),
        );
        assert!(matches!(
            r.outcome,
            ModelReviewOutcome::Refuse {
                code: ErrorCode::WriteNotAuthorized,
                ..
            }
        ));
    }
    #[test]
    fn malformed_overreach_and_nonunknown_evidence_are_refused() {
        let raw = edit();
        let v: Value = serde_json::from_str(&raw).unwrap();
        for (key, val) in [
            ("id", json!("C0")),
            ("source", json!("C0")),
            ("commit", json!(true)),
            ("confirmed", json!(true)),
            ("writeAuthorized", json!(true)),
            ("operation", json!("move_opening")),
            ("tool", json!("shell")),
        ] {
            let mut bad = v.clone();
            bad[key] = val;
            refuse_review(&bad.to_string(), ALLOWED);
        }
        refuse_review(
            &format!("{{\"operation\":\"array_linear\",{}", &raw[1..]),
            ALLOWED,
        );
        refuse_review("{}", ALLOWED);
        refuse_review(&raw, &[InferenceOperation::Move]);
        let mut g = GoalRequest::new(
            GoalKind::ReferenceReconstruction,
            UNKNOWN.into(),
            GoalSource::PublicResearch,
        );
        let r =
            review_external_proposal(UNKNOWN, &serde_json::to_string(&g).unwrap(), ALLOWED, None);
        check_zero(&r);
        assert!(
            matches!(r.outcome,ModelReviewOutcome::HumanReviewRequired{assessment:StaticAssessment::UnexecutedGoalWorkflow{workflow},..}
            if workflow.stages.iter().all(|s|s.state!=crate::goal_workflow::StageState::SuppliedDataAssessed))
        );
        g.fact_needs
            .iter_mut()
            .find(|f| f.topic == FactTopic::EnvelopeDimensions)
            .unwrap()
            .status = FactStatus::SourceReported;
        refuse_review(&serde_json::to_string(&g).unwrap(), ALLOWED);
        g.fact_needs
            .iter_mut()
            .for_each(|f| f.status = FactStatus::Unknown);
        g.user_goal = "外部模型替换了原用户文本".into();
        refuse_review(&serde_json::to_string(&g).unwrap(), ALLOWED);
        let r = review_external_proposal("", &raw, ALLOWED, None);
        assert!(matches!(
            r.outcome,
            ModelReviewOutcome::Refuse { .. } | ModelReviewOutcome::LocalDecisionRetained { .. }
        ));
        assert!(!r.external_output_examined);
    }
}
