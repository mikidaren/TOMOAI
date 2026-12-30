//! Scope of locally isolated architectural draft decisions. Native validity,
//! source registration and genuine apertures remain independent authorities.
use crate::types::{ErrorCode, Fault, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceResolutionMode {
    #[default]
    StrictReview,
    AutonomousComplete,
}
impl SourceResolutionMode {
    pub fn from_request(value: &Value) -> Result<Self> {
        match value.get("source_resolution_mode") {
            None => Ok(Self::default()),
            Some(v) => serde_json::from_value(v.clone()).map_err(|_| {
                Fault::new(ErrorCode::InvalidIntent, "unknown source resolution mode")
            }),
        }
    }
    pub fn permits_autonomous_draft(self) -> bool {
        self == Self::AutonomousComplete
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceAssumptionBasis {
    SharedRegisteredPlanOutline,
    SourceSupportedInference,
    ArchitecturalNominalPrior,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceConfidence {
    SourceSupportedInference,
    NominalPrior,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssumptionDisposition {
    IsolatedReviewProposal,
    AutonomousIsolatedDraft,
}

/// An editable, nominal proposal anchored to actual evidence. The mode
/// controls admission to the isolated result, never a user's live project.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceAssumption {
    pub basis: SourceAssumptionBasis,
    pub confidence: SourceConfidence,
    pub source_refs: Vec<Value>,
    pub assumption_summary: String,
    pub assumed: bool,
    pub measurement_verified: bool,
    pub disposition: AssumptionDisposition,
    pub review_notice: bool,
    pub project_write_authorized: bool,
}
impl SourceAssumption {
    pub fn new(
        mode: SourceResolutionMode,
        basis: SourceAssumptionBasis,
        source_refs: Vec<Value>,
        assumption_summary: String,
    ) -> Self {
        Self {
            basis,
            confidence: match basis {
                SourceAssumptionBasis::ArchitecturalNominalPrior => SourceConfidence::NominalPrior,
                _ => SourceConfidence::SourceSupportedInference,
            },
            source_refs,
            assumption_summary,
            assumed: true,
            measurement_verified: false,
            disposition: if mode.permits_autonomous_draft() {
                AssumptionDisposition::AutonomousIsolatedDraft
            } else {
                AssumptionDisposition::IsolatedReviewProposal
            },
            review_notice: true,
            project_write_authorized: false,
        }
    }
}
/// A normal structural junction may have positive material intersection.
/// Only use when the caller has direct source/registered same-level relation
/// evidence and has independently verified both native solids. This is not
/// a clearance, structure or general collision certificate.
pub fn permits_source_structural_junction(
    mode: SourceResolutionMode,
    left: &str,
    right: &str,
    actual_source_junction: bool,
) -> bool {
    fn structural(s: &str) -> bool {
        matches!(
            s,
            "beam" | "slab" | "column" | "wall" | "stair" | "foundation"
        )
    }
    mode.permits_autonomous_draft()
        && actual_source_junction
        && left != right
        && structural(left)
        && structural(right)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn source_mode_default_and_editable_assumptions() {
        let strict = SourceResolutionMode::from_request(&json!({})).unwrap();
        assert_eq!(strict, SourceResolutionMode::StrictReview);
        let auto = SourceResolutionMode::from_request(
            &json!({"source_resolution_mode":"autonomous_complete"}),
        )
        .unwrap();
        assert!(auto.permits_autonomous_draft());
        let a = SourceAssumption::new(
            auto,
            SourceAssumptionBasis::SharedRegisteredPlanOutline,
            vec![json!({"source_handle":"A1"})],
            "shared source outline, separate boundary unknown".into(),
        );
        let a = serde_json::to_value(a).unwrap();
        assert_eq!(a["disposition"], "autonomous_isolated_draft");
        assert_eq!(a["measurement_verified"], false);
        assert_eq!(a["project_write_authorized"], false);
        assert!(permits_source_structural_junction(
            auto, "slab", "column", true
        ));
        assert!(!permits_source_structural_junction(
            strict, "slab", "column", true
        ));
        assert!(!permits_source_structural_junction(
            auto, "slab", "column", false
        ));
        assert!(!permits_source_structural_junction(
            auto, "slab", "window", true
        ));
    }
}
