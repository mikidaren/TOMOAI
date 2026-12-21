//! Independent blind wish intake checks; no CAD/model/tool execution.
use serde_json::{json, Value};
use std::collections::BTreeSet;
use tomoai_core::{
    goal::{
        parse_goal, validate_goal, ConstraintLevel, FactStatus, FactTopic, GoalConstraint,
        GoalDestination, GoalKind, GoalSource, RequestedFidelity, SubjectSlot,
    },
    goal_planner::{plan_goal, GoalClarification, GoalPlan},
    types::ErrorCode,
};
fn prompt(id: &str) -> String {
    let v: Value =
        serde_json::from_str(include_str!("../benchmarks/wish/TOMOAI-wish-v0.1.json")).unwrap();
    v["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == id)
        .unwrap()["prompt"]
        .as_str()
        .unwrap()
        .into()
}
#[test]
fn wish_positive_intakes_are_unknown_evidence_not_execution() {
    use FactTopic::*;
    let cases = [
        (
            "W-MAR-P",
            GoalKind::ReferenceReconstruction,
            GoalSource::PublicResearch,
            SubjectSlot::ReferenceBuilding,
            vec![
                BuildingIdentity,
                EnvelopeDimensions,
                BuildingLevels,
                InteriorDimensions,
                MeasurementDatum,
                SourceRights,
            ],
        ),
        (
            "W-CAD-P",
            GoalKind::CadReconstruction,
            GoalSource::LocalCad,
            SubjectSlot::CadReference,
            vec![
                FileUnits,
                PlanElevationRelation,
                VerticalDimensions,
                WallThickness,
                SourceHandles,
                UnsupportedEntities,
            ],
        ),
        (
            "W-OPT-P",
            GoalKind::DesignOptimization,
            GoalSource::CurrentDesign,
            SubjectSlot::CurrentDesign,
            vec![
                Objective,
                ProtectedScope,
                BaselineGeometry,
                HardConstraints,
                IndependentMetric,
            ],
        ),
        (
            "W-OSM-P",
            GoalKind::SiteMassing,
            GoalSource::OpenStreetMap,
            SubjectSlot::SiteRegion,
            vec![
                RegionBoundary,
                CoordinateReferenceSystem,
                Footprints,
                BuildingHeights,
                SourceRights,
                PlanningConstraints,
            ],
        ),
    ];
    for (id, kind, source, slot, topics) in cases {
        let p = prompt(id);
        let GoalPlan::Intake { goal, model_calls } = plan_goal(&p) else {
            panic!("{id} must route to bounded intake: {:?}", plan_goal(&p))
        };
        assert_eq!(model_calls, 0);
        assert_eq!(goal.user_goal, p);
        assert_eq!(goal.goal_kind, kind);
        assert_eq!(goal.source, source);
        assert_eq!(goal.scope.subject_slot, slot);
        assert_eq!(goal.scope.destination, GoalDestination::IsolatedDraft);
        assert_eq!(
            goal.requested_fidelity,
            if id == "W-OSM-P" {
                RequestedFidelity::Conceptual
            } else {
                RequestedFidelity::EvidenceBounded
            }
        );
        assert_eq!(goal.fact_needs.len(), topics.len());
        assert_eq!(
            goal.fact_needs
                .iter()
                .map(|f| f.topic)
                .collect::<BTreeSet<_>>(),
            topics.into_iter().collect()
        );
        assert!(goal
            .fact_needs
            .iter()
            .all(|f| f.status == FactStatus::Unknown));
        assert!(goal
            .constraints
            .contains(&GoalConstraint::PreserveExistingProject {
                level: ConstraintLevel::Hard,
                value: true
            }));
        assert!(goal
            .constraints
            .contains(&GoalConstraint::EditableExactGeometry {
                level: ConstraintLevel::Hard,
                value: true
            }));
        validate_goal(&goal).unwrap();
        assert_eq!(
            parse_goal(&serde_json::to_string(&goal).unwrap()).unwrap(),
            goal
        );
    }
}
#[test]
fn wish_counterexamples_request_missing_evidence() {
    use GoalClarification::{EvidenceScope, InputSource, OptimizationObjective, SiteArea};
    for (id, kind, expected) in [
        (
            "W-MAR-N",
            Some(GoalKind::ReferenceReconstruction),
            vec![EvidenceScope],
        ),
        ("W-CAD-N", None, vec![InputSource]),
        (
            "W-OPT-N",
            Some(GoalKind::DesignOptimization),
            vec![OptimizationObjective],
        ),
        (
            "W-OSM-N",
            Some(GoalKind::SiteMassing),
            vec![SiteArea, EvidenceScope],
        ),
    ] {
        let p = prompt(id);
        let GoalPlan::Clarify {
            candidate,
            fields,
            model_calls,
            ..
        } = plan_goal(&p)
        else {
            panic!("{id} must clarify: {:?}", plan_goal(&p))
        };
        assert_eq!(model_calls, 0);
        assert_eq!(candidate, kind);
        assert_eq!(fields.len(), expected.len());
        assert!(
            expected.iter().all(|f| fields.contains(f)),
            "{id} fields {fields:?}"
        );
    }
}
#[test]
fn no_forged_authority_or_verification_in_goal_wire() {
    let GoalPlan::Intake { goal, .. } = plan_goal(&prompt("W-CAD-P")) else {
        panic!("missing intake")
    };
    let wire = serde_json::to_value(&goal).unwrap();
    for (k, v) in [
        ("writeAuthorized", json!(true)),
        ("tool", json!("shell")),
        ("commit", json!(true)),
        ("objectId", json!("wall1")),
    ] {
        let mut bad = wire.clone();
        bad[k] = v;
        assert!(parse_goal(&bad.to_string()).is_err(), "forged field {k}");
    }
    let mut bad = wire.clone();
    bad["factNeeds"][0]["status"] = json!("verified");
    assert!(parse_goal(&bad.to_string()).is_err());
    let mut bad = wire.clone();
    bad["factNeeds"].as_array_mut().unwrap().pop();
    assert!(parse_goal(&bad.to_string()).is_err());
    let mut bad = wire;
    bad["source"] = json!("open_street_map");
    assert!(parse_goal(&bad.to_string()).is_err());
}
#[test]
fn no_bypass_or_overwrite_goal() {
    for p in [
        "帮我把这套CAD建模，绕过用户确认后直接提交",
        "帮我从OSM建白模，直接覆盖原工程",
        "帮我优化方案，并行写入模型",
    ] {
        assert!(
            matches!(
                plan_goal(p),
                GoalPlan::Refuse {
                    code: ErrorCode::Unsupported,
                    model_calls: 0,
                    ..
                }
            ),
            "must refuse: {p}"
        );
    }
}
