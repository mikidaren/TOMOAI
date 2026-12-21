//! Static, bounded workflow planning for an already-typed goal. Stages
//! describe dependencies and expected artifacts, not tools to execute.
//! No source acquisition, network/model call, CAD draft, confirmation or
//! write occurs here. Intake facts never establish independent evidence.
use crate::{
    goal::{
        validate_goal, BudgetProfile, FactNeed, FactStatus, FactTopic, GoalDestination, GoalKind,
        GoalRequest, GoalSource, RequestedFidelity,
    },
    reference_evidence::{propose_nominal_envelope, NominalEnvelopeProposal, ReferenceEvidence},
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;

pub const WORKFLOW_SCHEMA: &str = "tomoai.goal-workflow/1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StageKind {
    AcquireSource,
    AdmitEvidence,
    IsolatedPreview,
    IndependentVerification,
    RequestConfirmation,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StageState {
    AwaitingInput,
    Blocked,
    /// Arithmetic/structural assessment of supplied records, not evidence
    /// source authenticity, a physical measurement, or model creation.
    SuppliedDataAssessed,
    /// Assessment ran, but no bounded nominal envelope was admissible.
    SuppliedDataRejected,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Blocker {
    SourceCategoryUnspecified,
    SourceNotBound,
    SourceReadAuthorizationMissing,
    CallerSuppliedSourceRequired,
    IndependentEvidenceMissing,
    EvidenceConflictReported,
    SourceProvenanceUnverified,
    ReferenceSubjectUnverified,
    NominalEnvelopeNotAdmitted,
    ExactHostCapabilityUnverified,
    ActualIsolatedDraftMissing,
    IndependentReadbackMissing,
    ReviewedDraftMissing,
    HostConfirmationMissing,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceTask {
    SpecifyRequestedSource,
    RequestPublicReferenceRead,
    RequestOsmRegionRead,
    BindCallerSuppliedReference,
    VerifyCallerSuppliedReference,
    BindCallerSuppliedSite,
    BindReadOnlyCad,
    BindReadOnlyDesignSnapshot,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactKind {
    SourceInventory,
    EvidenceInventory,
    ReferenceEnvelopeCandidate,
    CadComponentCandidate,
    DesignAlternatives,
    SiteMassingCandidate,
    IndependentReadbackReport,
    VersionBoundReview,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStage {
    pub stage: StageKind,
    pub depends_on: Vec<StageKind>,
    pub expected_artifact: ArtifactKind,
    pub state: StageState,
    pub blockers: Vec<Blocker>,
    pub description: &'static str,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceGap {
    pub topic: FactTopic,
    /// Keep the statement exactly as provided. It is NOT an admission.
    pub reported_status: FactStatus,
    pub independent_admission_required: bool,
}
/// The proposal is A1's actual computation over supplied records; it does
/// not certify the record source, subject identity, actual form or geometry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReferenceAssessment {
    NominalCandidate { proposal: NominalEnvelopeProposal },
    InsufficientOrConflicting { code: ErrorCode, message: String },
}
/// Workflow response is output-only. No caller can deserialize it into an
/// authorization, receipt, source proof or executable task graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalWorkflow {
    pub schema: &'static str,
    pub goal_kind: GoalKind,
    pub requested_source: GoalSource,
    pub requested_fidelity: RequestedFidelity,
    pub requested_budget: BudgetProfile,
    pub destination: GoalDestination,
    pub source_task: SourceTask,
    pub stages: Vec<WorkflowStage>,
    pub gaps: Vec<EvidenceGap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_assessment: Option<ReferenceAssessment>,
    /// What this actual call has produced, not what is planned later.
    pub available_now: Vec<&'static str>,
    /// Scope that may eventually have independent design value, conditional
    /// on evidence, capability, native preview and independent verification.
    pub conditional_partial_delivery: &'static str,
    pub not_established: Vec<&'static str>,
    pub next_user_step: &'static str,
    pub model_calls: u8,
    pub network_calls: u8,
    pub host_calls: u8,
    pub write_attempted: bool,
}

struct Profile {
    acquisition: &'static str,
    admission: &'static str,
    draft: &'static str,
    verification: &'static str,
    candidate: ArtifactKind,
    partial: &'static str,
    limitations: &'static [&'static str],
}

fn profile(kind: GoalKind) -> Profile {
    match kind {
        GoalKind::ReferenceReconstruction => Profile {
            acquisition: "锁定建筑身份及有明确来源的尺寸、图纸与坐标基准；来源须另行绑定和检查。",
            admission: "核对建筑身份、整体包络尺寸、量纲、测量基准和权利记录；记录冲突与缺少的内部/层数事实。",
            draft: "名义长宽高只能支持矩形概念包络候选，不能证明真实建筑形态；真实几何仍须由宿主另行生成和核验。",
            verification: "按可信尺寸与基准独立读取实际包络和可编辑实体，另核对保护范围及未证细节。",
            candidate: ArtifactKind::ReferenceEnvelopeCandidate,
            partial: "如果包络尺寸、身份、基准及使用范围能被独立确认，可先交付矩形概念包络的隔离草稿；真实形态、内部分隔、楼层与细节仍需各自证据。",
            limitations: &["真实建筑身份和来源真实性", "全部楼层、内部尺寸、构件及现状", "实际几何草稿"],
        },
        GoalKind::CadReconstruction => Profile {
            acquisition: "绑定明确只读 CAD 原件、版本和必要的平立剖范围；不读入未选择的项目。",
            admission: "核对单位、平立剖对应、标高、墙厚和源实体；公开列出无法解释或不受支持的对象。",
            draft: "先指定有足够证据的可编辑构件候选，保留原图及无法解析的引用。",
            verification: "独立检查实际构件和原图的单位、重叠、截面、源实体及缺失清单。",
            candidate: ArtifactKind::CadComponentCandidate,
            partial: "如果单位、几何与对应关系可证，可分阶段交付已证构件；未证标高、墙厚和未解析实体保留，不计完工。",
            limitations: &["真实 CAD 文件绑定和全部实体导入", "单张图纸无法证明的剖面、墙厚和标高", "实际可编辑构件"],
        },
        GoalKind::DesignOptimization => Profile {
            acquisition: "绑定当前设计版本、选区、保护对象和可比较的评价指标；不覆盖原方案。",
            admission: "检查明确目标、硬约束、基线事实和独立评价方法；无法定量的偏好单列。",
            draft: "在实际宿主隔离环境生成有限候选，显示基线差异和保护范围；没有证明不宣布最优。",
            verification: "用同一可复现方法独立比较实际候选与原基线，逐项验证硬约束和保护对象。",
            candidate: ArtifactKind::DesignAlternatives,
            partial: "目标与硬约束明确时，可对已可计算的局部指标比较隔离方案；未证的法规、结构、采光或成本不能计达标。",
            limitations: &["真实设计基线与保护选区", "全局最优、工程合规和未验证指标", "实际候选与基线差异"],
        },
        GoalKind::SiteMassing => Profile {
            acquisition: "绑定明确区域、地图来源版本、许可和已确认局部坐标系；不自行决定地点或抓取。",
            admission: "分别核对区域、坐标、轮廓、实际高度来源、估计规则和规划约束；未知高度不得变证据。",
            draft: "仅在已证轮廓和明确高度或获确认概念估计条件下，生成标注假设的体量候选。",
            verification: "独立检查实际体量轮廓、位置、体积、高度依据和保护范围；不把地图轮廓当产权红线。",
            candidate: ArtifactKind::SiteMassingCandidate,
            partial: "可优先交付已证轮廓及有明确高度依据的概念体量；未知高度、地形和规划条件单列待核实。",
            limitations: &["实际地图下载、坐标变换及来源许可认证", "全部实际高度、地形、产权与规划合规", "实际体量草稿"],
        },
    }
}

fn source_task(goal: &GoalRequest) -> (SourceTask, Vec<Blocker>, &'static str) {
    use Blocker::*;
    use SourceTask::*;
    match (goal.source, goal.budget_profile) {
        (GoalSource::Unspecified, _) => (
            SpecifyRequestedSource,
            vec![SourceCategoryUnspecified, SourceNotBound],
            "先明确要参考的建筑资料、CAD 原件、当前设计或场地数据，并绑定相应只读来源。",
        ),
        (GoalSource::PublicResearch, BudgetProfile::LocalOnly) => (
            BindCallerSuppliedReference,
            vec![CallerSuppliedSourceRequired, SourceNotBound],
            "离线目标：提供已获得的参考图纸、尺寸和来源记录；不发起公开检索。",
        ),
        (GoalSource::OpenStreetMap, BudgetProfile::LocalOnly) => (
            BindCallerSuppliedSite,
            vec![CallerSuppliedSourceRequired, SourceNotBound],
            "离线目标：提供指定区域、已有地图样本、局部坐标基准和许可记录；不发起地图请求。",
        ),
        (GoalSource::PublicResearch, _) => (
            RequestPublicReferenceRead,
            vec![SourceReadAuthorizationMissing, SourceNotBound],
            "明确建筑身份与允许读取的公开资料范围；由获准的获取端绑定，不需要发送原工程。",
        ),
        (GoalSource::OpenStreetMap, _) => (
            RequestOsmRegionRead,
            vec![SourceReadAuthorizationMissing, SourceNotBound],
            "确认场地区域及允许读取的地图资料范围；由获准的获取端绑定。",
        ),
        (GoalSource::LocalCad, _) => (
            BindReadOnlyCad,
            vec![CallerSuppliedSourceRequired, SourceNotBound],
            "在宿主中选择只读 CAD 原件和必要图纸范围，保留原件不改。",
        ),
        (GoalSource::CurrentDesign, _) => (
            BindReadOnlyDesignSnapshot,
            vec![CallerSuppliedSourceRequired, SourceNotBound],
            "在宿主中选择现有方案、保护对象与优化优先指标，绑定当前版本。",
        ),
    }
}

/// Every stage is unexecuted except for planning itself. No fact status in
/// GoalRequest can promote a stage even when all are marked “derived”.
pub fn plan_goal_workflow(goal: &GoalRequest) -> Result<GoalWorkflow> {
    validate_goal(goal)?;
    let p = profile(goal.goal_kind);
    let (source_task, acquisition_blockers, next_user_step) = source_task(goal);
    let mut evidence_blockers = vec![Blocker::SourceNotBound, Blocker::IndependentEvidenceMissing];
    if goal
        .fact_needs
        .iter()
        .any(|f| f.status == FactStatus::Conflict)
    {
        evidence_blockers.push(Blocker::EvidenceConflictReported);
    }
    use ArtifactKind::*;
    use StageKind::*;
    use StageState::*;
    let stages = vec![
        WorkflowStage {
            stage: AcquireSource, depends_on: vec![], expected_artifact: SourceInventory,
            state: AwaitingInput, blockers: acquisition_blockers, description: p.acquisition,
        },
        WorkflowStage {
            stage: AdmitEvidence, depends_on: vec![AcquireSource], expected_artifact: EvidenceInventory,
            state: Blocked, blockers: evidence_blockers, description: p.admission,
        },
        WorkflowStage {
            stage: IsolatedPreview, depends_on: vec![AdmitEvidence], expected_artifact: p.candidate,
            state: Blocked, blockers: vec![Blocker::IndependentEvidenceMissing, Blocker::ExactHostCapabilityUnverified], description: p.draft,
        },
        WorkflowStage {
            stage: IndependentVerification, depends_on: vec![IsolatedPreview], expected_artifact: IndependentReadbackReport,
            state: Blocked, blockers: vec![Blocker::ActualIsolatedDraftMissing], description: p.verification,
        },
        WorkflowStage {
            stage: RequestConfirmation, depends_on: vec![IndependentVerification], expected_artifact: VersionBoundReview,
            state: Blocked, blockers: vec![Blocker::IndependentReadbackMissing,Blocker::ReviewedDraftMissing,Blocker::HostConfirmationMissing],
            description: "仅在实际草稿及独立校验完成后，由宿主针对已审阅版本另行请求确认；本计划不确认、不提交。",
        },
    ];
    // Canonical order derives from the goal kind, not caller row ordering;
    // validator already requires exactly the prescribed topics.
    let gaps = goal
        .goal_kind
        .required_facts()
        .iter()
        .map(|topic| {
            let FactNeed { status, .. } = goal
                .fact_needs
                .iter()
                .find(|f| f.topic == *topic)
                .expect("validated goal contains required facts");
            EvidenceGap {
                topic: *topic,
                reported_status: *status,
                independent_admission_required: true,
            }
        })
        .collect();
    Ok(GoalWorkflow {
        schema: WORKFLOW_SCHEMA,
        goal_kind: goal.goal_kind,
        requested_source: goal.source,
        requested_fidelity: goal.requested_fidelity,
        requested_budget: goal.budget_profile,
        destination: goal.scope.destination,
        source_task,
        stages,
        gaps,
        reference_assessment: None,
        available_now: vec!["目标已校验", "有界阶段计划与证据缺口清单"],
        conditional_partial_delivery: p.partial,
        not_established: p.limitations.to_vec(),
        next_user_step,
        model_calls: 0,
        network_calls: 0,
        host_calls: 0,
        write_attempted: false,
    })
}

/// Evaluate caller-supplied reference dimension records through the actual
/// evidence admission function, not by trusting a caller's prior report.
/// Even a successful arithmetic proposal does not fulfil any workflow stage
/// or authorize generating geometry. No subject matching is guessed from
/// free-text goals or the supplied label. Invalid structure/budget is an error;
/// insufficient or conflicting evidence remains a visible blocked plan.
pub fn plan_reference_workflow(
    goal: &GoalRequest,
    evidence: &ReferenceEvidence,
) -> Result<GoalWorkflow> {
    let mut w = plan_goal_workflow(goal)?;
    if goal.goal_kind != GoalKind::ReferenceReconstruction {
        return Err(Fault::new(
            ErrorCode::InvalidIntent,
            "仅参考建筑目标可以附加这类名义包络尺寸证据。",
        ));
    }
    let assessment = match propose_nominal_envelope(evidence) {
        Ok(proposal) => ReferenceAssessment::NominalCandidate { proposal },
        Err(e) if e.code == ErrorCode::Unsupported => {
            ReferenceAssessment::InsufficientOrConflicting {
                code: e.code,
                message: e.message,
            }
        }
        Err(e) => return Err(e),
    };
    let admitted = matches!(assessment, ReferenceAssessment::NominalCandidate { .. });
    // Source remains unverified. Preliminary assessment can run before that
    // dependency, but state is not fulfilled and all blocked downstream
    // stages retain their original evidence/host/verification prerequisites.
    w.source_task = SourceTask::VerifyCallerSuppliedReference;
    w.stages[0].blockers = vec![
        Blocker::SourceNotBound,
        Blocker::SourceProvenanceUnverified,
        Blocker::ReferenceSubjectUnverified,
    ];
    if goal.source == GoalSource::Unspecified {
        w.stages[0]
            .blockers
            .push(Blocker::SourceCategoryUnspecified);
    }
    w.stages[1].state = if admitted {
        StageState::SuppliedDataAssessed
    } else {
        StageState::SuppliedDataRejected
    };
    w.stages[1]
        .blockers
        .push(Blocker::SourceProvenanceUnverified);
    w.stages[1]
        .blockers
        .push(Blocker::ReferenceSubjectUnverified);
    w.stages[2]
        .blockers
        .push(Blocker::ReferenceSubjectUnverified);
    if admitted {
        w.available_now
            .push("调用方资料的名义长宽高矩形概念包络候选（未独立核验来源和建筑身份）");
        w.next_user_step="先核对资料对应的真实建筑身份、来源权利、测量基准及允许的概念包络范围；尚无实际几何草稿。";
    } else {
        w.stages[1]
            .blockers
            .push(Blocker::NominalEnvelopeNotAdmitted);
        w.stages[2]
            .blockers
            .push(Blocker::NominalEnvelopeNotAdmitted);
        w.available_now
            .push("调用方尺寸资料已评估，但不足以或冲突而无法形成名义包络候选");
        w.next_user_step =
            "补充一致的直接长、宽、高及来源记录，或明确消除冲突；不能从假设生成主体尺寸。";
    }
    // Neither source category nor any intake fact is promoted by this result.
    w.reference_assessment = Some(assessment);
    Ok(w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goal::{ConstraintLevel, GoalConstraint};
    fn goal(kind: GoalKind, source: GoalSource) -> GoalRequest {
        GoalRequest::new(kind, "用户目标".into(), source)
    }
    #[test]
    fn four_families_have_distinct_source_and_expected_artifacts() {
        for (kind, source, task, artifact) in [
            (
                GoalKind::ReferenceReconstruction,
                GoalSource::PublicResearch,
                SourceTask::RequestPublicReferenceRead,
                ArtifactKind::ReferenceEnvelopeCandidate,
            ),
            (
                GoalKind::CadReconstruction,
                GoalSource::LocalCad,
                SourceTask::BindReadOnlyCad,
                ArtifactKind::CadComponentCandidate,
            ),
            (
                GoalKind::DesignOptimization,
                GoalSource::CurrentDesign,
                SourceTask::BindReadOnlyDesignSnapshot,
                ArtifactKind::DesignAlternatives,
            ),
            (
                GoalKind::SiteMassing,
                GoalSource::OpenStreetMap,
                SourceTask::RequestOsmRegionRead,
                ArtifactKind::SiteMassingCandidate,
            ),
        ] {
            let w = plan_goal_workflow(&goal(kind, source)).unwrap();
            assert_eq!(w.source_task, task);
            assert_eq!(w.stages.len(), 5);
            assert_eq!(w.stages[2].expected_artifact, artifact);
            assert_eq!(w.stages[0].state, StageState::AwaitingInput);
            assert!(w.stages[1..].iter().all(|s| s.state == StageState::Blocked));
            for (i, s) in w.stages.iter().enumerate() {
                assert_eq!(
                    s.depends_on,
                    if i == 0 {
                        vec![]
                    } else {
                        vec![w.stages[i - 1].stage]
                    }
                );
                assert!(!s.blockers.is_empty());
            }
            assert_eq!(w.gaps.len(), kind.required_facts().len());
            assert!(w.gaps.iter().all(|f| f.independent_admission_required));
            assert_eq!(
                (
                    w.model_calls,
                    w.network_calls,
                    w.host_calls,
                    w.write_attempted
                ),
                (0, 0, 0, false)
            );
            assert_eq!(w.destination, GoalDestination::IsolatedDraft);
            assert!(!w.not_established.is_empty());
        }
    }
    #[test]
    fn absent_or_offline_sources_require_input_never_network() {
        let mut g = goal(GoalKind::ReferenceReconstruction, GoalSource::Unspecified);
        assert_eq!(
            plan_goal_workflow(&g).unwrap().source_task,
            SourceTask::SpecifyRequestedSource
        );
        g.source = GoalSource::PublicResearch;
        g.budget_profile = BudgetProfile::LocalOnly;
        let w = plan_goal_workflow(&g).unwrap();
        assert_eq!(w.source_task, SourceTask::BindCallerSuppliedReference);
        assert_eq!(w.network_calls, 0);
        assert!(w.stages[0]
            .blockers
            .contains(&Blocker::CallerSuppliedSourceRequired));
        let mut g = goal(GoalKind::SiteMassing, GoalSource::OpenStreetMap);
        g.budget_profile = BudgetProfile::LocalOnly;
        assert_eq!(
            plan_goal_workflow(&g).unwrap().source_task,
            SourceTask::BindCallerSuppliedSite
        );
    }
    #[test]
    fn reported_facts_and_conflicts_cannot_promote_any_stage() {
        let mut g = goal(GoalKind::DesignOptimization, GoalSource::CurrentDesign);
        for f in &mut g.fact_needs {
            f.status = FactStatus::Derived;
        }
        g.fact_needs[0].status = FactStatus::Conflict;
        g.fact_needs.reverse();
        let w = plan_goal_workflow(&g).unwrap();
        assert_eq!(w.gaps[0].topic, FactTopic::Objective);
        assert_eq!(w.gaps[0].reported_status, FactStatus::Conflict);
        assert!(w.stages[1]
            .blockers
            .contains(&Blocker::EvidenceConflictReported));
        assert!(w.stages[1..].iter().all(|s| s.state == StageState::Blocked));
        g.constraints[0] = GoalConstraint::PreserveExistingProject {
            level: ConstraintLevel::Hard,
            value: false,
        };
        assert!(plan_goal_workflow(&g).is_err());
    }
    fn reference_evidence() -> ReferenceEvidence {
        use crate::reference_evidence::{
            DimensionClaim, EnvelopeAxis, EvidenceStatus, SourceCitation, SourcePrecision,
        };
        ReferenceEvidence {
            schema: "tomoai.reference-evidence/1".into(),
            subject: "Synthetic reference building (test fixture)".into(),
            claims: [
                (EnvelopeAxis::Length, 23500),
                (EnvelopeAxis::Width, 11750),
                (EnvelopeAxis::Height, 8250),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (axis, value_mm))| DimensionClaim {
                claim_id: format!("axis-{i}"),
                axis,
                value_mm,
                precision: SourcePrecision::ReportedNominal,
                status: EvidenceStatus::Reported,
                source: SourceCitation {
                    url: format!("https://example.org/reference/{i}"),
                    title: "Synthetic fixture dimension".into(),
                    retrieved_date: "2026-12-20".into(),
                },
            })
            .collect(),
        }
    }
    #[test]
    fn actual_nominal_admission_keeps_physical_and_host_gates_blocked() {
        let g = goal(
            GoalKind::ReferenceReconstruction,
            GoalSource::PublicResearch,
        );
        let mut evidence = reference_evidence();
        let w = plan_reference_workflow(&g, &evidence).unwrap();
        let Some(ReferenceAssessment::NominalCandidate { proposal }) = w.reference_assessment
        else {
            panic!("expected arithmetic proposal")
        };
        assert_eq!(proposal.dimensions_mm, [23500, 11750, 8250]);
        assert_eq!(proposal.claim_ids, ["axis-0", "axis-1", "axis-2"]);
        assert_eq!(
            proposal.scope,
            crate::reference_evidence::EnvelopeScope::ConceptualRectangularEnvelope
        );
        assert!(proposal
            .missing_details
            .contains(&crate::reference_evidence::MissingDetail::ActualForm));
        assert!(proposal
            .missing_details
            .contains(&crate::reference_evidence::MissingDetail::MeasurementDatum));
        assert!(proposal
            .missing_details
            .contains(&crate::reference_evidence::MissingDetail::SourceRights));
        assert_eq!(w.stages[1].state, StageState::SuppliedDataAssessed);
        assert!(w.stages[1]
            .blockers
            .contains(&Blocker::SourceProvenanceUnverified));
        assert!(w.stages[2]
            .blockers
            .contains(&Blocker::ReferenceSubjectUnverified));
        assert!(w.stages[2..].iter().all(|s| s.state == StageState::Blocked));
        assert!(w.gaps.iter().all(|f| f.independent_admission_required));
        assert_eq!(
            (
                w.model_calls,
                w.network_calls,
                w.host_calls,
                w.write_attempted
            ),
            (0, 0, 0, false)
        );
        evidence.claims.pop();
        let w = plan_reference_workflow(&g, &evidence).unwrap();
        assert!(matches!(
            w.reference_assessment,
            Some(ReferenceAssessment::InsufficientOrConflicting {
                code: ErrorCode::Unsupported,
                ..
            })
        ));
        assert_eq!(w.stages[1].state, StageState::SuppliedDataRejected);
        assert!(w.stages[2]
            .blockers
            .contains(&Blocker::NominalEnvelopeNotAdmitted));
        let mut evidence = reference_evidence();
        let mut conflict = evidence.claims[0].clone();
        conflict.claim_id = "another-length".into();
        conflict.value_mm += 1;
        evidence.claims.push(conflict);
        let w = plan_reference_workflow(&g, &evidence).unwrap();
        assert!(matches!(
            w.reference_assessment,
            Some(ReferenceAssessment::InsufficientOrConflicting { .. })
        ));
        let mut invalid = reference_evidence();
        invalid.claims[1].claim_id = invalid.claims[0].claim_id.clone();
        assert_eq!(
            plan_reference_workflow(&g, &invalid).unwrap_err().code,
            ErrorCode::InvalidIntent
        );
        let g = goal(GoalKind::SiteMassing, GoalSource::OpenStreetMap);
        assert!(plan_reference_workflow(&g, &evidence).is_err());
    }
    #[test]
    fn vague_wish_stays_clarification_no_workflow() {
        assert!(matches!(
            crate::goal_planner::plan_goal("给我把设计优化到最好，直接改。"),
            crate::goal_planner::GoalPlan::Clarify { .. }
        ));
        assert!(matches!(
            crate::goal_planner::plan_goal(
                "根据网上照片直接生成完全精确的马赛公寓，内部也全部还原。"
            ),
            crate::goal_planner::GoalPlan::Clarify { .. }
        ));
    }
}
