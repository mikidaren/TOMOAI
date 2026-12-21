//! Scope-specific delivery summaries. Public functions summarize *declared*
//! records or perform bounded nominal arithmetic; they cannot authenticate
//! sources, verify CAD, obtain permissions, execute tools, or create a full
//! delivery. Output-only private state prevents callers from setting a
//! completion/verification flag. Receipt hashes are references, not proof.
use crate::{
    goal::{validate_goal, GoalKind, GoalRequest},
    reference_evidence::{propose_nominal_envelope, ReferenceEvidence},
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;

pub const DELIVERY_SCHEMA: &str = "tomoai.delivery-status/1";
const MAX_COUNT: u64 = crate::types::MAX_SAFE_INTEGER;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Completion {
    /// Reserved for future admission of an independently verified whole goal.
    /// No current public constructor can produce this variant.
    Full,
    Partial,
    NeedsEvidence,
    Blocked,
    NotRun,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceCategory {
    UnboundRequestedSource,
    PublishedNominalDimensions,
    PublicCadOriginal,
    PublicOsmSubset,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    SourceAcquisition,
    SourceInventory,
    EvidenceAssessment,
    ExactAdmission,
    NativeGeometry,
    NativeTopologyReadback,
    StepExport,
    IndependentReadback,
    FullGoalVerification,
    ProjectConfirmation,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StageStatus {
    NotRun,
    NeedsEvidence,
    Blocked,
    /// Caller record reports this stage. It has not been independently
    /// corroborated by this function.
    Reported,
    /// Bounded, local arithmetic produced a conditional candidate.
    Provisional,
    /// Reserved for trusted independent runner observation, not public input.
    Verified,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VerifiedScope {
    None,
    NominalRectangularEnvelope,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Protection {
    Required,
    ReportedUnchanged,
    VerifiedUnchanged,
    Unverified,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptKind {
    SourceEvidence,
    NativeResult,
    Checkpoint,
    StepAp214,
    StepAp242,
    IndependentStepReader,
    CadDiagnostic,
    CadOriginal,
    OsmSourceManifest,
    OsmRawResponse,
    OsmBuildingSubset,
    OsmRingDiagnostic,
    OsmSourceMath,
    NativeBodyArchive,
    StepRefusalReport,
    StepAp214Refusal,
    StepAp242Refusal,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ReceiptProvenance {
    Declared,
    /// Marks only receipt content bound by a real local independent reader.
    /// Source factual truth and licensing remain outside that scope.
    #[cfg(test)]
    RunnerBound,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct ReceiptRef {
    kind: ReceiptKind,
    sha256: String,
    provenance: ReceiptProvenance,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct StageReport {
    stage: Stage,
    status: StageStatus,
    explanation: &'static str,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProtectionReport {
    original_source: Protection,
    existing_project: Protection,
    editable_exact_geometry: Protection,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeliveredScope {
    None,
    NominalRectangularEnvelope {
        dimensions_mm: [u64; 3],
        claim_ids: [String; 3],
    },
    CadDiagnosticsOnly {
        modelspace_records: u64,
        legacy_curves: u64,
    },
    OsmDataDiagnosticsOnly {
        raw_bytes: u64,
        subset_bytes: u64,
        subset_nodes: u64,
        subset_ways: u64,
        subset_relations: u64,
        missing_member_ways: u64,
        conditional_finer_grid_candidate: bool,
    },
    /// Reported local-zero, flat, nominal-height prism of one OSM ring, not
    /// actual building occupancy, survey or externally verified STEP.
    OsmNativePrismTopologyOnly {
        source_nodes: u64,
        reported_height_mm: u64,
        source_concept_area_m2_fraction: [u64; 2],
        source_concept_volume_m3_fraction: [u64; 2],
        reported_native_vertices: u64,
        reported_native_edges: u64,
        reported_native_faces: u64,
    },
}

/// Output-only. No serde Deserialize or public fields/constructor. In
/// particular a caller cannot request Full or Verified by supplying JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryStatus {
    schema: &'static str,
    goal_kind: GoalKind,
    source_category: SourceCategory,
    completion: Completion,
    scope: DeliveredScope,
    verified_scope: VerifiedScope,
    stages: Vec<StageReport>,
    protection: ProtectionReport,
    receipts: Vec<ReceiptRef>,
    not_established: Vec<&'static str>,
    user_summary: &'static str,
}
impl DeliveryStatus {
    pub fn completion(&self) -> Completion {
        self.completion
    }
    pub fn verified_scope(&self) -> VerifiedScope {
        self.verified_scope
    }
    pub fn scope(&self) -> &DeliveredScope {
        &self.scope
    }
}
fn invalid(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn receipt(kind: ReceiptKind, sha256: &str) -> Result<ReceiptRef> {
    if !digest(sha256) {
        return Err(invalid("收据引用须为64位小写十六进制 SHA-256。"));
    }
    Ok(ReceiptRef {
        kind,
        sha256: sha256.into(),
        provenance: ReceiptProvenance::Declared,
    })
}
fn stage(stage: Stage, status: StageStatus, explanation: &'static str) -> StageReport {
    StageReport {
        stage,
        status,
        explanation,
    }
}
fn base(
    kind: GoalKind,
    source: SourceCategory,
    completion: Completion,
    scope: DeliveredScope,
    summary: &'static str,
) -> DeliveryStatus {
    DeliveryStatus {
        schema: DELIVERY_SCHEMA,
        goal_kind: kind,
        source_category: source,
        completion,
        scope,
        verified_scope: VerifiedScope::None,
        stages: vec![],
        protection: ProtectionReport {
            original_source: Protection::Unverified,
            existing_project: Protection::Required,
            editable_exact_geometry: Protection::Required,
        },
        receipts: vec![],
        not_established: vec![],
        user_summary: summary,
    }
}
/// No source or execution receipt: the requested project is unbound.
pub fn summarize_unrun_goal(goal: &GoalRequest) -> Result<DeliveryStatus> {
    validate_goal(goal)?;
    let mut r = base(
        goal.goal_kind,
        SourceCategory::UnboundRequestedSource,
        Completion::NeedsEvidence,
        DeliveredScope::None,
        "目标已记录，尚未绑定实际来源或执行建模；先提供证据并确认隔离范围。",
    );
    r.stages = vec![
        stage(
            Stage::SourceAcquisition,
            StageStatus::NeedsEvidence,
            "未绑定实际来源",
        ),
        stage(
            Stage::EvidenceAssessment,
            StageStatus::NotRun,
            "未运行证据评估",
        ),
        stage(
            Stage::ExactAdmission,
            StageStatus::NotRun,
            "未运行宿主几何准入",
        ),
        stage(Stage::NativeGeometry, StageStatus::NotRun, "无实际几何"),
        stage(
            Stage::IndependentReadback,
            StageStatus::NotRun,
            "无独立读回",
        ),
        stage(
            Stage::FullGoalVerification,
            StageStatus::NotRun,
            "完整目标未验收",
        ),
        stage(
            Stage::ProjectConfirmation,
            StageStatus::NotRun,
            "未确认或提交",
        ),
    ];
    r.not_established = vec![
        "来源身份和权限",
        "实际几何",
        "独立读回",
        "原工程保护实际状态",
    ];
    Ok(r)
}

/// Declaration of a native nominal box result. The source/checkpoint/STEP
/// links are checked for consistency with the independently reported record,
/// not for authenticity. No public input can mark them runner-bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredNativeNominal {
    pub native_receipt_sha256: String,
    pub source_sha256: String,
    pub checkpoint_sha256: String,
    pub ap214_sha256: String,
    pub ap242_sha256: String,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredIndependentNominal {
    pub receipt_sha256: String,
    pub native_receipt_sha256: String,
    pub source_sha256: String,
    pub checkpoint_sha256: String,
    pub ap214_sha256: String,
    pub ap242_sha256: String,
    /// Reported bounds dimensions; matching the nominal input is necessary,
    /// but insufficient for independent verification in this module.
    pub dimensions_mm: [u64; 3],
    pub reported_closed_single_solids: [bool; 2],
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredNominalReceipts {
    pub source_evidence_sha256: String,
    pub native: Option<DeclaredNativeNominal>,
    pub independent: Option<DeclaredIndependentNominal>,
}

/// The only affirmative geometry scope for this goal family is nominal
/// rectangular concept. Even a matched pair of claimed STEP readbacks
/// yields Reported, never Verified or Full.
pub fn summarize_declared_reference(
    evidence: &ReferenceEvidence,
    declared: &DeclaredNominalReceipts,
) -> Result<DeliveryStatus> {
    let p = match propose_nominal_envelope(evidence) {
        Ok(p) => p,
        Err(e)
            if e.code == ErrorCode::Unsupported
                && declared.native.is_none()
                && declared.independent.is_none() =>
        {
            let mut r = base(
                GoalKind::ReferenceReconstruction,
                SourceCategory::PublishedNominalDimensions,
                Completion::NeedsEvidence,
                DeliveredScope::None,
                "调用方尺寸记录不足或冲突，无法形成名义矩形概念包络。",
            );
            r.receipts.push(receipt(
                ReceiptKind::SourceEvidence,
                &declared.source_evidence_sha256,
            )?);
            r.stages = vec![
                stage(
                    Stage::SourceAcquisition,
                    StageStatus::Reported,
                    "调用方提供的公开尺寸记录，来源真实性未独立核验",
                ),
                stage(
                    Stage::EvidenceAssessment,
                    StageStatus::NeedsEvidence,
                    "需要一致的直接长宽高证据",
                ),
                stage(Stage::ExactAdmission, StageStatus::NotRun, "没有宿主准入"),
                stage(Stage::NativeGeometry, StageStatus::NotRun, "没有实际几何"),
                stage(
                    Stage::IndependentReadback,
                    StageStatus::NotRun,
                    "没有独立读回",
                ),
                stage(
                    Stage::FullGoalVerification,
                    StageStatus::NotRun,
                    "完整建筑未验收",
                ),
                stage(
                    Stage::ProjectConfirmation,
                    StageStatus::NotRun,
                    "未确认或提交",
                ),
            ];
            r.not_established = vec![
                "名义包络尺寸",
                "来源真实性、建筑身份和实际形态",
                "实际几何及原工程状态",
            ];
            return Ok(r);
        }
        Err(e) => return Err(e),
    };
    let mut r = base(
        GoalKind::ReferenceReconstruction,
        SourceCategory::PublishedNominalDimensions,
        Completion::Partial,
        DeliveredScope::NominalRectangularEnvelope {
            dimensions_mm: p.dimensions_mm,
            claim_ids: p.claim_ids,
        },
        "有名义长宽高候选；仅为矩形概念包络，不是建筑现状或完整重建。",
    );
    r.receipts.push(receipt(
        ReceiptKind::SourceEvidence,
        &declared.source_evidence_sha256,
    )?);
    r.stages = vec![
        stage(
            Stage::SourceAcquisition,
            StageStatus::Reported,
            "调用方提供的公开尺寸记录，来源真实性未独立核验",
        ),
        stage(
            Stage::EvidenceAssessment,
            StageStatus::Provisional,
            "已运行名义尺寸一致性评估；实际形态和基准仍未知",
        ),
        stage(
            Stage::ExactAdmission,
            StageStatus::NotRun,
            "没有实际本地宿主准入观察",
        ),
        stage(
            Stage::NativeGeometry,
            StageStatus::NotRun,
            "没有实际几何观察",
        ),
        stage(
            Stage::IndependentReadback,
            StageStatus::NotRun,
            "没有独立读回观察",
        ),
        stage(
            Stage::FullGoalVerification,
            StageStatus::NotRun,
            "完整建筑重建未验证",
        ),
        stage(
            Stage::ProjectConfirmation,
            StageStatus::NotRun,
            "正式工程未确认或提交",
        ),
    ];
    r.not_established = vec![
        "实际建筑身份、来源真实性及权利",
        "真实形态及测量基准",
        "楼层、内部、立面、柱网和洞口",
        "原工程状态的实际读回",
    ];
    if let Some(n) = &declared.native {
        if n.source_sha256 != declared.source_evidence_sha256 {
            return Err(invalid("名义包络原始证据与 native 收据不一致。"));
        }
        r.receipts.extend([
            receipt(ReceiptKind::NativeResult, &n.native_receipt_sha256)?,
            receipt(ReceiptKind::Checkpoint, &n.checkpoint_sha256)?,
            receipt(ReceiptKind::StepAp214, &n.ap214_sha256)?,
            receipt(ReceiptKind::StepAp242, &n.ap242_sha256)?,
        ]);
        r.stages[2] = stage(
            Stage::ExactAdmission,
            StageStatus::Reported,
            "声明的隔离 native 准入结果，仅限名义盒体",
        );
        r.stages[3] = stage(
            Stage::NativeGeometry,
            StageStatus::Reported,
            "声明已生成名义盒体，并非本函数实际宿主观察",
        );
        r.user_summary = "名义矩形概念包络已有声明的 native 成果；实际建筑及完整重建均未验证。";
    }
    if let Some(i) = &declared.independent {
        let Some(n) = &declared.native else {
            return Err(invalid("独立STEP记录缺少对应 native 收据。"));
        };
        if i.native_receipt_sha256 != n.native_receipt_sha256
            || i.source_sha256 != n.source_sha256
            || i.checkpoint_sha256 != n.checkpoint_sha256
            || i.ap214_sha256 != n.ap214_sha256
            || i.ap242_sha256 != n.ap242_sha256
            || i.dimensions_mm != p.dimensions_mm
            || i.reported_closed_single_solids != [true, true]
        {
            return Err(invalid(
                "独立STEP声明与名义尺寸或对应native/源/STEP收据不一致。",
            ));
        }
        r.receipts.push(receipt(
            ReceiptKind::IndependentStepReader,
            &i.receipt_sha256,
        )?);
        r.stages[4] = stage(
            Stage::IndependentReadback,
            StageStatus::Reported,
            "声明了AP214/AP242独立闭合实体读回；本调用没有执行独立读取器",
        );
        r.user_summary="名义矩形概念包络已有声明的 native 和双STEP独立读回；不是已验证的完整建筑，调用方声明未升级为独立验证。";
    }
    Ok(r)
}

/// This is the strictly *refused* CAD import scope with read-only diagnostics.
/// No success, exact-entity map or checkpoint field exists here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredCadDiagnostic {
    pub diagnostic_receipt_sha256: String,
    pub original_before_sha256: String,
    pub original_after_sha256: String,
    pub modelspace_records: u64,
    pub legacy_curves: u64,
    pub refusal: CadRefusal,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CadRefusal {
    EncodingNotCertified,
    UnsupportedOrMalformedSource,
}
pub fn summarize_declared_cad_diagnostics(d: &DeclaredCadDiagnostic) -> Result<DeliveryStatus> {
    if d.original_before_sha256 != d.original_after_sha256
        || d.modelspace_records > MAX_COUNT
        || d.legacy_curves > MAX_COUNT
    {
        return Err(invalid("CAD诊断前后原始文件摘要不一致或记录数超界。"));
    }
    let reason = match d.refusal {
        CadRefusal::EncodingNotCertified => "声明的严格导入拒绝：编码未认证",
        CadRefusal::UnsupportedOrMalformedSource => "声明的严格导入拒绝：源文件不受支持或格式无效",
    };
    let mut r = base(
        GoalKind::CadReconstruction,
        SourceCategory::PublicCadOriginal,
        Completion::Blocked,
        DeliveredScope::CadDiagnosticsOnly {
            modelspace_records: d.modelspace_records,
            legacy_curves: d.legacy_curves,
        },
        "严格CAD导入受阻。已有声明的原始记录与legacy诊断，不是完整精确导入或三维建筑。",
    );
    r.receipts = vec![
        receipt(ReceiptKind::CadOriginal, &d.original_before_sha256)?,
        receipt(ReceiptKind::CadDiagnostic, &d.diagnostic_receipt_sha256)?,
    ];
    r.protection.original_source = Protection::ReportedUnchanged;
    r.stages = vec![
        stage(
            Stage::SourceAcquisition,
            StageStatus::Reported,
            "声明的原始公开CAD文件",
        ),
        stage(
            Stage::SourceInventory,
            StageStatus::Reported,
            "声明的原始实体清单和legacy只读诊断；数量不是等价精确实体映射",
        ),
        stage(Stage::ExactAdmission, StageStatus::Blocked, reason),
        stage(
            Stage::NativeGeometry,
            StageStatus::NotRun,
            "严格拒绝路径无原生checkpoint或三维建模",
        ),
        stage(
            Stage::IndependentReadback,
            StageStatus::NotRun,
            "无已导入精确实体可读回",
        ),
        stage(
            Stage::FullGoalVerification,
            StageStatus::NotRun,
            "CAD到建筑未验收",
        ),
        stage(
            Stage::ProjectConfirmation,
            StageStatus::NotRun,
            "未提交正式工程",
        ),
    ];
    r.not_established = vec![
        "逐源实体精确对应关系",
        "完整精确导入",
        "CAD三维建筑",
        "原工程实际状态",
    ];
    Ok(r)
}

/// Read-only data/CRS diagnostic; no actual extrusion, geometry proof or
/// approved ground/occupancy field exists. The optional finer grid candidate
/// describes only a reported shape-policy result, never CAD admission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredSiteDiagnostic {
    pub source_manifest_sha256: String,
    pub raw_response_sha256: String,
    pub subset_sha256: String,
    pub ring_diagnostic_sha256: String,
    pub raw_bytes: u64,
    pub subset_bytes: u64,
    pub subset_nodes: u64,
    pub subset_ways: u64,
    pub subset_relations: u64,
    pub missing_member_ways: u64,
    pub conditional_finer_grid_candidate: bool,
}
pub fn summarize_declared_site_diagnostics(d: &DeclaredSiteDiagnostic) -> Result<DeliveryStatus> {
    let counts = [
        d.raw_bytes,
        d.subset_bytes,
        d.subset_nodes,
        d.subset_ways,
        d.subset_relations,
        d.missing_member_ways,
    ];
    if counts.iter().any(|&n| n > MAX_COUNT) || d.subset_bytes == 0 || d.raw_bytes < d.subset_bytes
    {
        return Err(invalid("OSM 数据子集大小或记录数无效。"));
    }
    let mut r = base(
        GoalKind::SiteMassing,
        SourceCategory::PublicOsmSubset,
        Completion::Partial,
        DeliveredScope::OsmDataDiagnosticsOnly {
            raw_bytes: d.raw_bytes,
            subset_bytes: d.subset_bytes,
            subset_nodes: d.subset_nodes,
            subset_ways: d.subset_ways,
            subset_relations: d.subset_relations,
            missing_member_ways: d.missing_member_ways,
            conditional_finer_grid_candidate: d.conditional_finer_grid_candidate,
        },
        "仅有声明的地图数据和投影形状诊断成果；没有实际CAD白模，地面及建筑占用仍需证据。",
    );
    r.receipts = vec![
        receipt(ReceiptKind::OsmSourceManifest, &d.source_manifest_sha256)?,
        receipt(ReceiptKind::OsmRawResponse, &d.raw_response_sha256)?,
        receipt(ReceiptKind::OsmBuildingSubset, &d.subset_sha256)?,
        receipt(ReceiptKind::OsmRingDiagnostic, &d.ring_diagnostic_sha256)?,
    ];
    let inventory = if d.missing_member_ways == 0 {
        "声明的派生子集，并非完整地图或物理建筑清单"
    } else {
        "声明的派生子集存在缺失way成员，不能静默补洞"
    };
    let assessment = if d.conditional_finer_grid_candidate {
        "声明的细格保持形状政策候选，仅供条件分析，未实际准入挤出"
    } else {
        "声明的投影格点形状诊断未形成可用候选"
    };
    r.stages = vec![
        stage(
            Stage::SourceAcquisition,
            StageStatus::Reported,
            "声明的公开地图来源及数据，非本函数实际下载",
        ),
        stage(Stage::SourceInventory, StageStatus::Reported, inventory),
        stage(Stage::EvidenceAssessment, StageStatus::Reported, assessment),
        stage(
            Stage::ExactAdmission,
            StageStatus::Blocked,
            "未确认宿主挤出、底高、真实占用范围或缺失关系",
        ),
        stage(
            Stage::NativeGeometry,
            StageStatus::NotRun,
            "没有实际CAD白模",
        ),
        stage(
            Stage::IndependentReadback,
            StageStatus::NotRun,
            "没有可核验实体",
        ),
        stage(
            Stage::FullGoalVerification,
            StageStatus::NotRun,
            "场地体量目标未验收",
        ),
        stage(
            Stage::ProjectConfirmation,
            StageStatus::NotRun,
            "未提交正式工程",
        ),
    ];
    r.not_established = vec![
        "完整实际建筑范围及缺失成员",
        "真实高度、地面、架空或占用",
        "规划合规、地形与产权",
        "实际CAD白模及独立读回",
        "源真实性和原工程实际状态",
    ];
    Ok(r)
}

/// The later isolated-native topology result and genuine STEP refusal are
/// additive to the earlier data diagnostics. All values are caller-declared;
/// the source-math fractions do not quantify actual native or physical volume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredSiteNativePrism {
    pub source_oracle_sha256: String,
    pub source_profile_sha256: String,
    pub source_subset_sha256: String,
    pub native_topology_receipt_sha256: String,
    pub native_cli_sha256: String,
    pub checkpoint_sha256: String,
    pub body_archive_sha256: String,
    pub source_nodes: u64,
    pub reported_height_mm: u64,
    pub source_concept_area_m2_fraction: [u64; 2],
    pub source_concept_volume_m3_fraction: [u64; 2],
    pub reported_native_vertices: u64,
    pub reported_native_edges: u64,
    pub reported_native_faces: u64,
    pub reported_closed_shell_and_source_edges: bool,
}
/// Refusal only; there is deliberately no success or STEP artifact field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredSiteStepRefusal {
    pub receipt_sha256: String,
    pub source_profile_sha256: String,
    pub native_cli_sha256: String,
    pub checkpoint_sha256: String,
    pub body_archive_sha256: String,
    pub ap214_refusal_sha256: String,
    pub ap242_refusal_sha256: String,
    pub both_refused_convex_only_without_step: bool,
}
pub fn summarize_declared_site_native_prism(
    data: &DeclaredSiteDiagnostic,
    native: &DeclaredSiteNativePrism,
    refusal: &DeclaredSiteStepRefusal,
) -> Result<DeliveryStatus> {
    let mut r = summarize_declared_site_diagnostics(data)?;
    if !data.conditional_finer_grid_candidate
        || native.source_profile_sha256 != data.ring_diagnostic_sha256
        || native.source_subset_sha256 != data.subset_sha256
        || native.source_profile_sha256 != refusal.source_profile_sha256
        || native.native_cli_sha256 != refusal.native_cli_sha256
        || native.checkpoint_sha256 != refusal.checkpoint_sha256
        || native.body_archive_sha256 != refusal.body_archive_sha256
        || !digest(&native.native_cli_sha256)
        || !native.reported_closed_shell_and_source_edges
        || !refusal.both_refused_convex_only_without_step
    {
        return Err(invalid("源诊断、native拓扑及STEP拒绝声明不一致。"));
    }
    let n = native.source_nodes;
    if !(3..=MAX_COUNT / 3).contains(&n)
        || native.reported_native_vertices != 2 * n
        || native.reported_native_edges != 3 * n
        || native.reported_native_faces != n + 2
        || !(1..=MAX_COUNT).contains(&native.reported_height_mm)
    {
        return Err(invalid("声明的源环与棱柱拓扑数量不一致。"));
    }
    let [an, ad] = native.source_concept_area_m2_fraction;
    let [vn, vd] = native.source_concept_volume_m3_fraction;
    // A positive area times reported height (mm/1000) must match the source
    // formula volume. Overflow or mismatch refuses, never rounds.
    let lhs = (an as u128)
        .checked_mul(native.reported_height_mm as u128)
        .and_then(|x| x.checked_mul(vd as u128));
    let rhs = (vn as u128)
        .checked_mul(ad as u128)
        .and_then(|x| x.checked_mul(1000));
    if [an, ad, vn, vd].contains(&0) || lhs.is_none() || lhs != rhs {
        return Err(invalid("源概念面积与名义高度/概念体积公式不一致。"));
    }
    r.receipts.extend([
        receipt(ReceiptKind::OsmSourceMath, &native.source_oracle_sha256)?,
        receipt(
            ReceiptKind::NativeResult,
            &native.native_topology_receipt_sha256,
        )?,
        receipt(ReceiptKind::Checkpoint, &native.checkpoint_sha256)?,
        receipt(ReceiptKind::NativeBodyArchive, &native.body_archive_sha256)?,
        receipt(ReceiptKind::StepRefusalReport, &refusal.receipt_sha256)?,
        receipt(ReceiptKind::StepAp214Refusal, &refusal.ap214_refusal_sha256)?,
        receipt(ReceiptKind::StepAp242Refusal, &refusal.ap242_refusal_sha256)?,
    ]);
    r.scope = DeliveredScope::OsmNativePrismTopologyOnly {
        source_nodes: n,
        reported_height_mm: native.reported_height_mm,
        source_concept_area_m2_fraction: native.source_concept_area_m2_fraction,
        source_concept_volume_m3_fraction: native.source_concept_volume_m3_fraction,
        reported_native_vertices: native.reported_native_vertices,
        reported_native_edges: native.reported_native_edges,
        reported_native_faces: native.reported_native_faces,
    };
    r.stages[2] = stage(
        Stage::EvidenceAssessment,
        StageStatus::Reported,
        "声明的独立源投影与格点环分析；概念面积/体积公式一致，不是原生体积测量",
    );
    r.stages[3] = stage(
        Stage::ExactAdmission,
        StageStatus::Reported,
        "声明的隔离native单环平顶概念棱柱准入",
    );
    r.stages[4] = stage(
        Stage::NativeGeometry,
        StageStatus::Reported,
        "声明的实际native概念棱柱及checkpoint，仅限一条源轮廓",
    );
    r.stages.splice(
        5..5,
        [
            stage(
                Stage::NativeTopologyReadback,
                StageStatus::Reported,
                "声明已读回native闭合拓扑和完整源边；非本调用独立验证",
            ),
            stage(
                Stage::StepExport,
                StageStatus::Blocked,
                "声明的AP214/AP242均因严格凸支持面证书不足而拒绝，无STEP发布",
            ),
        ],
    );
    // Existing independent external step stage must remain NotRun.
    r.stages
        .iter_mut()
        .find(|s| s.stage == Stage::IndependentReadback)
        .unwrap()
        .explanation = "无STEP产物，未进行外部实体读回";
    r.not_established = vec![
        "完整场地白模及缺失关系",
        "实际建筑占用、地面、架空、测绘和规划合规",
        "原生物理体积或真实建筑体积",
        "AP214/AP242及外部实体读回",
        "源真实性和原工程实际状态",
    ];
    r.user_summary="局部成果：一条OSM源环有声明的实际native概念棱柱及拓扑读回；双STEP导出受阻，完整场地与外部实体验证未完成。";
    Ok(r)
}

#[cfg(test)]
#[path = "delivery_status_tests.rs"]
mod tests;
