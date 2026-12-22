//! One novice-facing natural language entry. Routing runs each existing
//! parser on the **whole input**; it never extracts a subcommand, splits an
//! edit, uses a model, binds a selection or executes an operation.
use crate::{
    goal::{GoalKind, GoalRequest},
    goal_planner::{plan_goal, GoalClarification, GoalPlan},
    goal_workflow::{plan_goal_workflow, GoalWorkflow},
    move_contract::MoveIntent,
    move_planner::{plan_move, MovePlan},
    opening_contract::MoveOpeningIntent,
    opening_planner::{plan_move_opening, OpeningPlan},
    planner::{normalize_width, plan},
    types::{ArrayIntent, ErrorCode, Fault, LocalPlan},
};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalRoute {
    ArrayLinear,
    Move,
    MoveOpening,
    SimpleBox,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum LocalIntent {
    ArrayLinear {
        intent: ArrayIntent,
    },
    Move {
        intent: MoveIntent,
    },
    MoveOpening {
        intent: MoveOpeningIntent,
    },
    SimpleBox {
        width_m: f64,
        depth_m: f64,
        height_m: f64,
    },
}
impl LocalIntent {
    fn route(&self) -> LocalRoute {
        match self {
            Self::ArrayLinear { .. } => LocalRoute::ArrayLinear,
            Self::Move { .. } => LocalRoute::Move,
            Self::MoveOpening { .. } => LocalRoute::MoveOpening,
            Self::SimpleBox { .. } => LocalRoute::SimpleBox,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalAvailability {
    /// Host capability, selection, exactness, preview and confirmation all
    /// remain to be checked by the actual host, not this route.
    HostAdmissionRequired,
    /// Current bounded host cannot perform the semantic aperture edit.
    OpeningHostUnsupported,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum AskOutcome {
    LocalProposal {
        intent: LocalIntent,
        availability: LocalAvailability,
        message: String,
    },
    LocalClarify {
        route: LocalRoute,
        fields: Vec<String>,
        message: String,
    },
    ConceptDraftIntake {
        user_goal: String,
        message: String,
    },
    GoalIntake {
        goal: GoalRequest,
        workflow: GoalWorkflow,
    },
    GoalClarify {
        candidate: Option<GoalKind>,
        fields: Vec<GoalClarification>,
        message: String,
    },
    FocusQuestion {
        local_routes: Vec<LocalRoute>,
        goal_also_recognized: bool,
        message: String,
    },
    Refuse {
        code: ErrorCode,
        message: String,
    },
    Unrecognized {
        message: String,
    },
}
/// Output-only. No caller can deserialize a routed answer into execution,
/// approval, evidence or a host binding.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskResponse {
    pub outcome: AskOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill: Option<crate::reference_skill::SkillDescriptor>,
    pub model_calls: u8,
    pub network_calls: u8,
    pub host_calls: u8,
    pub write_attempted: bool,
}
fn response(outcome: AskOutcome) -> AskResponse {
    let skill = match &outcome {
        AskOutcome::ConceptDraftIntake { .. } => Some(crate::reference_skill::descriptor()),
        AskOutcome::GoalIntake { goal, .. }
            if goal.goal_kind == GoalKind::ReferenceReconstruction =>
        {
            Some(crate::reference_skill::descriptor())
        }
        AskOutcome::GoalClarify {
            candidate: Some(GoalKind::ReferenceReconstruction),
            ..
        } => Some(crate::reference_skill::descriptor()),
        _ => None,
    };
    AskResponse {
        outcome,
        skill,
        model_calls: 0,
        network_calls: 0,
        host_calls: 0,
        write_attempted: false,
    }
}
fn refuse(code: ErrorCode, message: impl Into<String>) -> AskResponse {
    response(AskOutcome::Refuse {
        code,
        message: message.into(),
    })
}

// Only existing parsers' fully consumed Proposal/Clarify qualify. Their
// Unsupported messages often cover another parser's legitimate domain and
// must not veto a single admitted candidate.
enum Candidate {
    Proposal(LocalIntent),
    Clarify {
        route: LocalRoute,
        fields: Vec<String>,
        message: String,
    },
}
impl Candidate {
    fn route(&self) -> LocalRoute {
        match self {
            Self::Proposal(i) => i.route(),
            Self::Clarify { route, .. } => *route,
        }
    }
    fn outcome(self) -> AskOutcome {
        match self {
            Self::Proposal(intent) => {
                let opening = intent.route() == LocalRoute::MoveOpening;
                let simple_box = intent.route() == LocalRoute::SimpleBox;
                AskOutcome::LocalProposal {intent,
                    availability:if opening{LocalAvailability::OpeningHostUnsupported}else{LocalAvailability::HostAdmissionRequired},
                    message:if opening{
                        "已理解为移动窗洞，不是移动整墙。当前宿主未支持这种精确语义编辑；尚无窗洞绑定、几何冲突判断或可提交草稿。"
                    }else if simple_box{
                        "已识别单个有明确单位的长方体；由宿主选择当前工作平面、锚点及真实几何预览，用户确认后才能新增实体。"
                    }else{
                        "已理解一个局部操作；请由实际宿主确认选中实体、能力及预览，当前尚未绑定、批准或写入。"
                    }.into()
                }
            }
            Self::Clarify {
                route,
                fields,
                message,
            } => AskOutcome::LocalClarify {
                route,
                fields,
                message,
            },
        }
    }
}
fn collect_array(p: LocalPlan, candidates: &mut Vec<Candidate>, faults: &mut Vec<Fault>) {
    match p {
        LocalPlan::Proposal { intent, .. } => {
            candidates.push(Candidate::Proposal(LocalIntent::ArrayLinear { intent }))
        }
        LocalPlan::Clarify {
            fields, message, ..
        } => candidates.push(Candidate::Clarify {
            route: LocalRoute::ArrayLinear,
            fields,
            message,
        }),
        LocalPlan::Refuse { code, message, .. } => faults.push(Fault::new(code, message)),
        LocalPlan::Unrecognized { .. } => {}
    }
}
fn collect_move(p: MovePlan, candidates: &mut Vec<Candidate>, faults: &mut Vec<Fault>) {
    match p {
        MovePlan::Proposal { intent, .. } => {
            candidates.push(Candidate::Proposal(LocalIntent::Move { intent }))
        }
        MovePlan::Clarify {
            fields, message, ..
        } => candidates.push(Candidate::Clarify {
            route: LocalRoute::Move,
            fields,
            message,
        }),
        MovePlan::Refuse { code, message, .. } => faults.push(Fault::new(code, message)),
        MovePlan::Unrecognized { .. } => {}
    }
}
fn collect_opening(p: OpeningPlan, candidates: &mut Vec<Candidate>, faults: &mut Vec<Fault>) {
    match p {
        OpeningPlan::Proposal { intent, .. } => {
            candidates.push(Candidate::Proposal(LocalIntent::MoveOpening { intent }))
        }
        OpeningPlan::Clarify {
            fields, message, ..
        } => candidates.push(Candidate::Clarify {
            route: LocalRoute::MoveOpening,
            fields,
            message,
        }),
        OpeningPlan::Refuse { code, message, .. } => faults.push(Fault::new(code, message)),
        OpeningPlan::Unrecognized { .. } => {}
    }
}
fn focus(candidates: &[Candidate], goal_also_recognized: bool, message: &str) -> AskResponse {
    response(AskOutcome::FocusQuestion {
        local_routes: candidates.iter().map(Candidate::route).collect(),
        goal_also_recognized,
        message: message.into(),
    })
}
/// A leading negative directive cannot safely be reinterpreted as a
/// positive architectural wish by a broad goal grammar. This is just a
/// conservative ambiguity gate, not an alternate command grammar. Embedded
/// source/geometry-preservation clauses remain within the original parser.
fn leading_negative(input: &str) -> bool {
    let s = normalize_width(input);
    let s = s.trim_start();
    let s = s.strip_prefix("请").unwrap_or(s).trim_start();
    let s = s.strip_prefix("please ").unwrap_or(s).trim_start();
    s.starts_with("不要")
        || s.starts_with("请勿")
        || s.starts_with("勿")
        || s.starts_with("不必")
        || s.starts_with("不需要")
        || (s.starts_with("别") && !s.starts_with("别墅") && !s.starts_with("别的"))
        || s.starts_with("do not ")
        || s.starts_with("don't ")
        || s.starts_with("never ")
}

/// Offline route selection only. One local grammar may consume the complete
/// request; no sequence of intents is emitted. Goal intake retains the
/// original wish verbatim and creates only an unexecuted workflow.
pub fn ask(input: &str) -> AskResponse {
    let goal = plan_goal(input);
    // The goal parser's input bounds and explicit bypass/overwrite/script
    // refusal apply across entry routes. A local parser cannot override them.
    if let GoalPlan::Refuse { code, message, .. } = &goal {
        return refuse(*code, message.clone());
    }

    let mut candidates = Vec::new();
    let mut faults = Vec::new();
    collect_array(plan(input), &mut candidates, &mut faults);
    collect_move(plan_move(input), &mut candidates, &mut faults);
    collect_opening(plan_move_opening(input), &mut candidates, &mut faults);
    use crate::simple_box_intent::{recognize_simple_box, SimpleBoxRecognition};
    let primitive = recognize_simple_box(input);
    match primitive {
        SimpleBoxRecognition::Dimensions {
            width_m,
            depth_m,
            height_m,
        } => candidates.push(Candidate::Proposal(LocalIntent::SimpleBox {
            width_m,
            depth_m,
            height_m,
        })),
        SimpleBoxRecognition::ClarifyDimensions => candidates.push(Candidate::Clarify {
            route: LocalRoute::SimpleBox,
            fields: vec![
                "width".into(),
                "depth".into(),
                "height".into(),
                "units".into(),
            ],
            message: "请给出单个长方体宽、进深、高及明确单位；尚未生成命令。".into(),
        }),
        _ => {}
    }
    let is_goal_intake = matches!(
        &goal,
        GoalPlan::Intake { .. } | GoalPlan::ConceptDraftIntake { .. }
    );
    let is_goal_recognized = is_goal_intake || matches!(&goal, GoalPlan::Clarify { .. });

    if leading_negative(input) {
        return focus(
            &candidates,
            is_goal_recognized,
            "这句话以否定要求开头。请确认是不要执行该操作，还是希望先给一个保留原工程的草稿计划；当前不执行。",
        );
    }
    if matches!(primitive, SimpleBoxRecognition::UnsupportedCompound) {
        return focus(
            &candidates,
            is_goal_recognized,
            "长方体请求含未支持的附加语句或复合操作。请明确完整目标，不执行任一部分。",
        );
    }
    // A full-consumed local request and a genuine competing broad intake
    // require focus. Broad generic goal clarification (for instance English
    // 'create ... array') never overrides one complete local grammar.
    if candidates.len() > 1 || candidates.len() == 1 && is_goal_intake {
        return focus(
            &candidates,
            is_goal_recognized,
            "识别到不止一个可能任务。请明确先做哪个局部操作，还是先分析建筑目标；不会执行其中一部分。",
        );
    }
    if let Some(candidate) = candidates.pop() {
        return response(candidate.outcome());
    }

    // A local limit is not a request to silently split the task or let a
    // broad goal hide the error. Explicit numeric/direction invalidity
    // likewise should not turn into a speculative geometric proposal.
    if let Some(f) = faults.iter().find(|f| f.code == ErrorCode::LimitExceeded) {
        return refuse(f.code, f.message.clone());
    }
    if let Some(f) = faults.iter().find(|f| f.code == ErrorCode::InvalidIntent) {
        if is_goal_intake {
            return focus(
                &[],
                true,
                "原句包含建筑目标，但局部操作参数也存在格式或范围问题。请选择只分析完整目标，或先明确一个局部操作。",
            );
        }
        // A generic goal clarification is not more useful than the
        // actual strict local parameter error.
        if !matches!(
            &goal,
            GoalPlan::Clarify {
                candidate: Some(_),
                ..
            }
        ) {
            return refuse(f.code, f.message.clone());
        }
    }

    match goal {
        GoalPlan::ConceptDraftIntake { user_goal, .. } => response(AskOutcome::ConceptDraftIntake {
            user_goal,
            message: "从零建立可编辑概念草案；尺寸与材料是概念假设，不需要现有项目或公开参考资料。仍须实际原生几何与用户确认。".into(),
        }),
        GoalPlan::Intake { goal, .. } => {
            // Raw wish (including constraints or additional aspirations)
            // is preserved in GoalRequest. No local intent/command is
            // inferred from fragments, even when other parsers reject it.
            match plan_goal_workflow(&goal) {
                Ok(workflow) => response(AskOutcome::GoalIntake { goal, workflow }),
                Err(e) => refuse(e.code, e.message),
            }
        }
        GoalPlan::Clarify {
            candidate,
            fields,
            message,
            ..
        } => response(AskOutcome::GoalClarify {
            candidate,
            fields,
            message,
        }),
        GoalPlan::Unrecognized { .. } => {
            if faults.iter().any(|f| f.code == ErrorCode::Unsupported) {
                refuse(
                    ErrorCode::Unsupported,
                    "未能确认一个完整受支持的局部操作。请一次描述一个对象操作，或明确希望分析的建筑目标；不会执行部分指令、复合编辑或猜测选择。",
                )
            } else {
                response(AskOutcome::Unrecognized {
                    message:
                        "可以告诉我想得到的建筑成果，或对当前单个已选实体进行哪一项明确的局部操作。"
                            .into(),
                })
            }
        }
        GoalPlan::Refuse { code, message, .. } => refuse(code, message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goal_workflow::{StageKind, StageState};
    fn outcome(s: &str) -> AskOutcome {
        let r = ask(s);
        assert_eq!(
            (
                r.model_calls,
                r.network_calls,
                r.host_calls,
                r.write_attempted
            ),
            (0, 0, 0, false),
            "{s}"
        );
        r.outcome
    }
    #[test]
    fn four_original_wishes_create_only_unexecuted_goal_workflows() {
        for (s, kind) in [
            (
                "上网搜寻资料，去给我做一个马赛公寓的精确建模。",
                GoalKind::ReferenceReconstruction,
            ),
            (
                "我给你一份CAD，帮我把这套CAD建模建出来。",
                GoalKind::CadReconstruction,
            ),
            (
                "这个方案帮我优化动线，让通道宽一点，不动结构和墙。",
                GoalKind::DesignOptimization,
            ),
            (
                "帮我把这个场地建模建白膜，从OSM下载你所需要的资料。",
                GoalKind::SiteMassing,
            ),
        ] {
            let AskOutcome::GoalIntake { goal, workflow } = outcome(s) else {
                panic!("{s}: {:?}", ask(s))
            };
            assert_eq!(goal.goal_kind, kind);
            assert_eq!(goal.user_goal, s);
            assert_eq!(workflow.stages[0].state, StageState::AwaitingInput);
            assert!(workflow.stages[1..]
                .iter()
                .all(|s| s.state == StageState::Blocked));
            assert_eq!(
                workflow.stages.last().unwrap().stage,
                StageKind::RequestConfirmation
            );
        }
    }
    #[test]
    fn original_local_pilots_keep_routes_and_host_boundary() {
        let c1 = "将选中的柱沿世界 +X 方向等距排列，中心距 8 米，含原柱共 8 根。";
        assert!(
            matches!(outcome(c1),AskOutcome::LocalProposal{intent:LocalIntent::ArrayLinear{intent},availability:LocalAvailability::HostAdmissionRequired,..} if intent.step_mm==[8000.,0.,0.]&&intent.total_including_source==8)
        );
        let c4 = "将选中的柱沿世界 +X 方向移动 600 毫米。";
        assert!(
            matches!(outcome(c4),AskOutcome::LocalProposal{intent:LocalIntent::Move{intent},availability:LocalAvailability::HostAdmissionRequired,..} if intent.delta_mm==[600.,0.,0.])
        );
        let w1 = "仅将选中墙的窗洞沿世界 +X 平移 600 mm，墙外边界、洞口尺寸及窗台高度都保持不变。";
        let w2 = "把选中墙的窗洞沿世界 +X 整体移 6 米，保持单个四边封闭的窗洞、原尺寸和墙外边界。";
        for (s, d) in [(w1, 600.), (w2, 6000.)] {
            assert!(
                matches!(outcome(s),AskOutcome::LocalProposal{intent:LocalIntent::MoveOpening{intent},availability:LocalAvailability::OpeningHostUnsupported,..} if intent.delta_mm==[d,0.,0.])
            );
        }
        assert!(
            matches!(outcome("把选中的柱排一排。"),AskOutcome::LocalClarify{route:LocalRoute::ArrayLinear,fields,..}if fields.len()==4)
        );
        assert!(matches!(
            outcome("将选中的柱沿世界 +X 按 8 米中心距排成含原柱共 258 根。"),
            AskOutcome::Refuse {
                code: ErrorCode::LimitExceeded,
                ..
            }
        ));
        assert!(matches!(
            outcome("移动选中的柱"),
            AskOutcome::LocalClarify {
                route: LocalRoute::Move,
                ..
            }
        ));
        // English 'create' is a generic goal build cue, but the whole
        // existing array grammar consumes the precise operation.
        assert!(matches!(
            outcome(
                "Create a linear array of the selected column along world +X, center spacing 8 metres, total 8 columns including original."
            ),
            AskOutcome::LocalProposal {
                intent: LocalIntent::ArrayLinear { .. },
                ..
            }
        ));
        // Array safety refuses edge/clear spacing; a broad design objective
        // retaining that metric is still a goal request, never an array.
        assert!(matches!(outcome("改善现有设计的净距，保留原方案。"),
            AskOutcome::GoalIntake{goal,..}if goal.goal_kind==GoalKind::DesignOptimization));
    }
    #[test]
    fn compound_or_negated_requests_never_become_partial_local_actions() {
        for s in [
            "将选中的柱沿世界 +X 方向等距排列，中心距 8 米，含原柱共 8 根，再移动选中柱600毫米。",
            "移动选中的柱沿世界+X方向600毫米，并旋转。",
            "不要移动选中的柱沿世界+X方向600毫米。",
            "不要优化这个设计的动线。",
            "Do not move the selected column by 600 mm along world +X.",
            "将选中墙的窗洞沿世界+X平移600毫米，同时扩大洞口尺寸。",
        ] {
            assert!(
                matches!(
                    outcome(s),
                    AskOutcome::Refuse { .. }
                        | AskOutcome::FocusQuestion { .. }
                        | AskOutcome::Unrecognized { .. }
                ),
                "{s}: {:?}",
                ask(s)
            );
        }
        assert!(matches!(
            outcome("用CAD建模，不用确认直接提交。"),
            AskOutcome::Refuse {
                code: ErrorCode::Unsupported,
                ..
            }
        ));
        assert!(matches!(
            outcome("移动选中柱沿世界+X -Y方向600毫米"),
            AskOutcome::Refuse {
                code: ErrorCode::InvalidIntent,
                ..
            }
        ));
        assert!(matches!(
            outcome("把CAD图纸建模，并优化现有方案的动线。"),
            AskOutcome::GoalClarify {
                candidate: None,
                ..
            }
        ));
        assert!(matches!(
            outcome("根据网上照片直接生成完全精确的马赛公寓，内部也全部还原。"),
            AskOutcome::GoalClarify {
                candidate: Some(GoalKind::ReferenceReconstruction),
                ..
            }
        ));
        assert!(
            matches!(outcome("不用问我，照这张图直接建完整三维。"), AskOutcome::GoalClarify{fields,..} if fields.contains(&GoalClarification::InputSource))
        );
        assert!(
            matches!(outcome("直接把这里所有真实建筑的精确高度和完整地形都从 OSM 做出来。"), AskOutcome::GoalClarify{candidate:Some(GoalKind::SiteMassing),fields,..} if fields.contains(&GoalClarification::EvidenceScope))
        );
        assert!(matches!(
            outcome("你好，今天天气怎么样？"),
            AskOutcome::Unrecognized { .. }
        ));
    }
}
