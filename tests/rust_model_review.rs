//! The original product pilot decisions must win over external proposals.
use serde_json::Value;
use tomoai_core::{
    ask::ask,
    model_review::{review_external_proposal, ModelReviewOutcome},
    provider_contract::{prepare_provider_input, InferenceOperation},
    types::ArrayIntent,
};
const ALLOWED: &[InferenceOperation] = &[
    InferenceOperation::ArrayLinear,
    InferenceOperation::Move,
    InferenceOperation::ReferenceReconstruction,
    InferenceOperation::CadReconstruction,
    InferenceOperation::DesignOptimization,
    InferenceOperation::SiteMassing,
];
#[test]
fn original_local_decisions_win_over_supplied_model_output() {
    let pilot: Value =
        serde_json::from_str(include_str!("../benchmarks/pilot/TOMO-AI-pilot.json")).unwrap();
    let wishes: Value =
        serde_json::from_str(include_str!("../benchmarks/wish/TOMOAI-wish-v0.1.json")).unwrap();
    let proposal = serde_json::to_string(&ArrayIntent::new([1000., 0., 0.], 2)).unwrap();
    for (doc, id, expected) in [
        (&pilot, "C1", "local_proposal"),
        (&pilot, "C2", "local_proposal"),
        (&pilot, "C3", "local_proposal"),
        (&pilot, "C4", "local_proposal"),
        (&pilot, "N1", "local_clarify"),
        (&pilot, "N2", "refuse"),
        (&pilot, "W1", "local_proposal"),
        (&pilot, "W2", "local_proposal"),
        (&wishes, "W-MAR-P", "goal_intake"),
        (&wishes, "W-CAD-P", "goal_intake"),
        (&wishes, "W-OPT-P", "goal_intake"),
        (&wishes, "W-OSM-P", "goal_intake"),
        (&wishes, "W-MAR-N", "goal_clarify"),
        (&wishes, "W-CAD-N", "goal_clarify"),
        (&wishes, "W-OPT-N", "goal_clarify"),
        (&wishes, "W-OSM-N", "goal_clarify"),
    ] {
        let original = doc["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == id)
            .unwrap()["prompt"]
            .as_str()
            .unwrap();
        let local = ask(original);
        let v = serde_json::to_value(&local).unwrap();
        assert_eq!(v["outcome"]["kind"], expected, "{id}");
        if id == "W1" || id == "W2" {
            assert_eq!(v["outcome"]["availability"], "opening_host_unsupported");
        }
        for raw in [proposal.as_str(), "not JSON and must never be read"] {
            let r = review_external_proposal(original, raw, ALLOWED, None);
            assert_eq!(
                (
                    r.model_calls,
                    r.network_calls,
                    r.host_calls,
                    r.write_attempted
                ),
                (0, 0, 0, false)
            );
            assert!(!r.external_output_examined);
            let ModelReviewOutcome::LocalDecisionRetained { local: a } = r.outcome else {
                panic!("local override {id}")
            };
            assert_eq!(a, local);
        }
        assert!(prepare_provider_input(original, ALLOWED).unwrap().is_none());
    }
}
