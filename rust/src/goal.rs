//! Goal-level request data, separate from executable array intents.
//! No goal, source label or reported fact confers host/network permission.
use crate::types::{ErrorCode, Fault, Result};
use serde::{
    de::{value::MapAccessDeserializer, MapAccess, Visitor},
    Deserialize, Deserializer, Serialize,
};
use std::{collections::BTreeSet, fmt, marker::PhantomData};

pub const GOAL_SCHEMA: &str = "tomoai.goal/1";
const MAX_GOAL_BYTES: usize = 32 * 1024;
const MAX_GOAL_TEXT_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalKind {
    ReferenceReconstruction,
    CadReconstruction,
    DesignOptimization,
    SiteMassing,
}

/// Requested source category, not an actual source identity or permission.
/// The authorized acquisition/binding boundary remains the host's job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalSource {
    PublicResearch,
    LocalCad,
    CurrentDesign,
    OpenStreetMap,
    Unspecified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubjectSlot {
    ReferenceBuilding,
    CadReference,
    CurrentDesign,
    SiteRegion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalDestination {
    IsolatedDraft,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GoalScope {
    pub subject_slot: SubjectSlot,
    pub destination: GoalDestination,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestedFidelity {
    EvidenceBounded,
    Conceptual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetProfile {
    StandardPreview,
    LocalOnly,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConstraintLevel {
    Hard,
    Preference,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetailLevel {
    DocumentedFeatures,
    MainMassing,
    Conceptual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "key", rename_all = "snake_case", deny_unknown_fields)]
pub enum GoalConstraint {
    PreserveExistingProject {
        level: ConstraintLevel,
        value: bool,
    },
    EditableExactGeometry {
        level: ConstraintLevel,
        value: bool,
    },
    DetailLevel {
        level: ConstraintLevel,
        value: DetailLevel,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactTopic {
    BuildingIdentity,
    EnvelopeDimensions,
    BuildingLevels,
    InteriorDimensions,
    MeasurementDatum,
    SourceRights,
    FileUnits,
    PlanElevationRelation,
    VerticalDimensions,
    WallThickness,
    SourceHandles,
    UnsupportedEntities,
    Objective,
    ProtectedScope,
    BaselineGeometry,
    HardConstraints,
    IndependentMetric,
    RegionBoundary,
    CoordinateReferenceSystem,
    Footprints,
    BuildingHeights,
    PlanningConstraints,
}

/// These are descriptive intake statements, never independently verified
/// evidence. There is intentionally no "verified" variant. Evidence acquisition
/// and its provenance/validation are separate, later host-controlled tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactStatus {
    Unknown,
    UserStatement,
    SourceReported,
    Derived,
    Assumption,
    Conflict,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FactNeed {
    pub topic: FactTopic,
    pub status: FactStatus,
}

/// Versioned goal request, not a write command. Free text is retained as data;
/// no tool name, object ID, source URL, authorization, or commit is accepted
/// as a typed field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GoalRequest {
    pub schema: String,
    pub goal_kind: GoalKind,
    pub user_goal: String,
    pub source: GoalSource,
    #[serde(deserialize_with = "named")]
    pub scope: GoalScope,
    #[serde(deserialize_with = "named_rows")]
    pub constraints: Vec<GoalConstraint>,
    pub requested_fidelity: RequestedFidelity,
    pub budget_profile: BudgetProfile,
    #[serde(deserialize_with = "named_rows")]
    pub fact_needs: Vec<FactNeed>,
}

impl GoalKind {
    fn slot(self) -> SubjectSlot {
        match self {
            Self::ReferenceReconstruction => SubjectSlot::ReferenceBuilding,
            Self::CadReconstruction => SubjectSlot::CadReference,
            Self::DesignOptimization => SubjectSlot::CurrentDesign,
            Self::SiteMassing => SubjectSlot::SiteRegion,
        }
    }
    fn source(self) -> GoalSource {
        match self {
            Self::ReferenceReconstruction => GoalSource::PublicResearch,
            Self::CadReconstruction => GoalSource::LocalCad,
            Self::DesignOptimization => GoalSource::CurrentDesign,
            Self::SiteMassing => GoalSource::OpenStreetMap,
        }
    }
    pub fn required_facts(self) -> &'static [FactTopic] {
        use FactTopic::*;
        match self {
            Self::ReferenceReconstruction => &[
                BuildingIdentity,
                EnvelopeDimensions,
                BuildingLevels,
                InteriorDimensions,
                MeasurementDatum,
                SourceRights,
            ],
            Self::CadReconstruction => &[
                FileUnits,
                PlanElevationRelation,
                VerticalDimensions,
                WallThickness,
                SourceHandles,
                UnsupportedEntities,
            ],
            Self::DesignOptimization => &[
                Objective,
                ProtectedScope,
                BaselineGeometry,
                HardConstraints,
                IndependentMetric,
            ],
            Self::SiteMassing => &[
                RegionBoundary,
                CoordinateReferenceSystem,
                Footprints,
                BuildingHeights,
                SourceRights,
                PlanningConstraints,
            ],
        }
    }
}

impl GoalRequest {
    /// Produce only safe intake defaults. No fact is promoted from unknown by
    /// constructing a request, even if its requested source is public.
    pub fn new(kind: GoalKind, user_goal: String, source: GoalSource) -> Self {
        Self {
            schema: GOAL_SCHEMA.into(),
            goal_kind: kind,
            user_goal,
            source,
            scope: GoalScope {
                subject_slot: kind.slot(),
                destination: GoalDestination::IsolatedDraft,
            },
            constraints: vec![
                GoalConstraint::PreserveExistingProject {
                    level: ConstraintLevel::Hard,
                    value: true,
                },
                GoalConstraint::EditableExactGeometry {
                    level: ConstraintLevel::Hard,
                    value: true,
                },
                GoalConstraint::DetailLevel {
                    level: ConstraintLevel::Preference,
                    value: DetailLevel::DocumentedFeatures,
                },
            ],
            requested_fidelity: RequestedFidelity::EvidenceBounded,
            budget_profile: BudgetProfile::StandardPreview,
            fact_needs: kind
                .required_facts()
                .iter()
                .map(|&topic| FactNeed {
                    topic,
                    status: FactStatus::Unknown,
                })
                .collect(),
        }
    }
}

// Struct derives also admit positional arrays. The wire requires named maps
// at all record boundaries; serde's direct map deserializers reject duplicate
// known fields and the closed structs reject unrecognized ones.
struct Named<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct NamedVisitor<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for NamedVisitor<T> {
            type Value = Named<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("named goal record")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                m: M,
            ) -> std::result::Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(m)).map(Named)
            }
        }
        d.deserialize_map(NamedVisitor(PhantomData))
    }
}
fn named<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> std::result::Result<T, D::Error> {
    Named::<T>::deserialize(d).map(|Named(v)| v)
}
fn named_rows<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Vec<T>, D::Error> {
    Vec::<Named<T>>::deserialize(d).map(|rows| rows.into_iter().map(|Named(v)| v).collect())
}
fn invalid(reason: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, reason)
}

pub fn validate_goal(goal: &GoalRequest) -> Result<()> {
    if goal.schema != GOAL_SCHEMA
        || goal.user_goal.trim().is_empty()
        || goal.user_goal.len() > MAX_GOAL_TEXT_BYTES
        || goal
            .user_goal
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        || goal.scope.subject_slot != goal.goal_kind.slot()
        || (goal.source != GoalSource::Unspecified && goal.source != goal.goal_kind.source())
    {
        return Err(invalid("目标版本、文本、来源类别或作用域无效。"));
    }
    let mut preserve = false;
    let mut editable = false;
    let mut detail = false;
    for c in &goal.constraints {
        match c {
            GoalConstraint::PreserveExistingProject {
                level: ConstraintLevel::Hard,
                value: true,
            } if !preserve => preserve = true,
            GoalConstraint::EditableExactGeometry {
                level: ConstraintLevel::Hard,
                value: true,
            } if !editable => editable = true,
            GoalConstraint::DetailLevel {
                level: ConstraintLevel::Preference,
                ..
            } if !detail => detail = true,
            _ => return Err(invalid("目标约束重复、类型不适用或试图取消硬保护。")),
        }
    }
    if !preserve || !editable {
        return Err(invalid("目标必须保留现有工程并要求可编辑的精确几何。"));
    }
    let required: BTreeSet<_> = goal.goal_kind.required_facts().iter().copied().collect();
    let mut seen = BTreeSet::new();
    for f in &goal.fact_needs {
        if !required.contains(&f.topic)
            || !seen.insert(f.topic)
            || (goal.source == GoalSource::Unspecified && f.status == FactStatus::SourceReported)
        {
            return Err(invalid("事实需求重复、超出目标范围或缺少来源类别。"));
        }
    }
    if seen != required {
        return Err(invalid("缺少必要事实需求，未知事实也须明确保留。"));
    }
    Ok(())
}

pub fn parse_goal(raw: &str) -> Result<GoalRequest> {
    if raw.is_empty() || raw.len() > MAX_GOAL_BYTES {
        return Err(invalid("目标请求为空或超出传输限制。"));
    }
    let Named(goal): Named<GoalRequest> =
        serde_json::from_str(raw).map_err(|_| invalid("目标请求不是规范的类型化数据。"))?;
    validate_goal(&goal)?;
    Ok(goal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn request() -> GoalRequest {
        GoalRequest::new(
            GoalKind::ReferenceReconstruction,
            "重建参考建筑".into(),
            GoalSource::PublicResearch,
        )
    }
    fn wire() -> Value {
        serde_json::to_value(request()).unwrap()
    }

    #[test]
    fn four_goal_families_are_intake_only_with_explicit_unknowns() {
        for (kind, source, slot) in [
            (
                GoalKind::ReferenceReconstruction,
                GoalSource::PublicResearch,
                SubjectSlot::ReferenceBuilding,
            ),
            (
                GoalKind::CadReconstruction,
                GoalSource::LocalCad,
                SubjectSlot::CadReference,
            ),
            (
                GoalKind::DesignOptimization,
                GoalSource::CurrentDesign,
                SubjectSlot::CurrentDesign,
            ),
            (
                GoalKind::SiteMassing,
                GoalSource::OpenStreetMap,
                SubjectSlot::SiteRegion,
            ),
        ] {
            let g = GoalRequest::new(kind, "用户目标".into(), source);
            assert_eq!(g.scope.subject_slot, slot);
            assert_eq!(g.scope.destination, GoalDestination::IsolatedDraft);
            assert!(g.fact_needs.iter().all(|f| f.status == FactStatus::Unknown));
            assert_eq!(parse_goal(&serde_json::to_string(&g).unwrap()).unwrap(), g);
        }
    }
    #[test]
    fn fact_reports_and_assumptions_do_not_become_verified_or_disappear() {
        let mut g = request();
        g.fact_needs[0].status = FactStatus::UserStatement;
        g.fact_needs[1].status = FactStatus::SourceReported;
        g.fact_needs[2].status = FactStatus::Assumption;
        assert_eq!(parse_goal(&serde_json::to_string(&g).unwrap()).unwrap(), g);
        let mut bad = serde_json::to_value(&g).unwrap();
        bad["factNeeds"][1]["status"] = json!("verified");
        assert!(parse_goal(&bad.to_string()).is_err());
        let mut missing = g.clone();
        missing.fact_needs.pop();
        assert!(validate_goal(&missing).is_err());
        let mut duplicate = g.clone();
        duplicate.fact_needs.push(duplicate.fact_needs[0]);
        assert!(validate_goal(&duplicate).is_err());
        let mut unbound = g.clone();
        unbound.source = GoalSource::Unspecified;
        assert!(validate_goal(&unbound).is_err());
        let empty = GoalRequest::new(
            GoalKind::ReferenceReconstruction,
            "待确认".into(),
            GoalSource::Unspecified,
        );
        assert!(validate_goal(&empty).is_ok());
    }
    #[test]
    fn strict_named_fields_reject_forged_tools_commit_ids_and_permissions() {
        for (key, value) in [
            ("tool", json!("shell")),
            ("code", json!("script")),
            ("confirmed", json!(true)),
            ("objectId", json!("abc")),
            ("writeAuthorized", json!(true)),
            ("source", json!("https://example.invalid")),
            ("schema", json!("tomoai.goal/2")),
            ("goalKind", json!("execute")),
            ("budgetProfile", json!("unlimited")),
        ] {
            let mut g = wire();
            g[key] = value;
            assert_eq!(
                parse_goal(&g.to_string()).unwrap_err().code,
                ErrorCode::InvalidIntent
            );
        }
        let mut g = wire();
        g["scope"]["objectId"] = json!("xyz");
        assert!(parse_goal(&g.to_string()).is_err());
        let mut g = wire();
        g["factNeeds"][0]["evidenceId"] = json!("fake");
        assert!(parse_goal(&g.to_string()).is_err());
        let mut g = wire();
        g["constraints"][0]["confirm"] = json!(true);
        assert!(parse_goal(&g.to_string()).is_err());
        let raw = wire().to_string();
        assert!(parse_goal(&format!("{{\"schema\":\"tomoai.goal/1\",{}", &raw[1..])).is_err());
        assert!(parse_goal(&format!(
            "{{\"schem\\u0061\":\"tomoai.goal/1\",{}",
            &raw[1..]
        ))
        .is_err());
        let mut g = wire();
        g["scope"] = json!(["reference_building", "isolated_draft"]);
        assert!(parse_goal(&g.to_string()).is_err());
        let mut g = wire();
        g["factNeeds"][0] = json!(["building_identity", "unknown"]);
        assert!(parse_goal(&g.to_string()).is_err());
        assert!(parse_goal("[]").is_err());
    }
    #[test]
    fn scope_and_hard_protections_cannot_be_weakened() {
        let mut g = request();
        g.scope.subject_slot = SubjectSlot::SiteRegion;
        assert!(validate_goal(&g).is_err());
        let mut g = request();
        g.source = GoalSource::LocalCad;
        assert!(validate_goal(&g).is_err());
        let mut g = request();
        g.constraints[0] = GoalConstraint::PreserveExistingProject {
            level: ConstraintLevel::Hard,
            value: false,
        };
        assert!(validate_goal(&g).is_err());
        let mut g = request();
        g.constraints.remove(1);
        assert!(validate_goal(&g).is_err());
        let mut g = request();
        g.constraints.push(g.constraints[0].clone());
        assert!(validate_goal(&g).is_err());
        let mut g = wire();
        g["scope"]["destination"] = json!("live_project");
        assert!(parse_goal(&g.to_string()).is_err());
    }
    #[test]
    fn bounded_input_and_free_text_is_never_a_typed_operation() {
        let g = GoalRequest::new(
            GoalKind::CadReconstruction,
            "文字中有“运行脚本”，但这里只做愿望记录".into(),
            GoalSource::LocalCad,
        );
        assert_eq!(parse_goal(&serde_json::to_string(&g).unwrap()).unwrap(), g);
        let mut g = request();
        g.user_goal = " ".into();
        assert!(validate_goal(&g).is_err());
        let mut g = request();
        g.user_goal = "x".repeat(MAX_GOAL_TEXT_BYTES + 1);
        assert!(validate_goal(&g).is_err());
        assert!(parse_goal(&" ".repeat(MAX_GOAL_BYTES + 1)).is_err());
    }
}
