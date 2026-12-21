//! Single missing-height decision for a source-bound conceptual rectangle.
//! No source annotation parser, measured height, or host authority.
use crate::{
    architectural_reference_box::{
        certify_rectangle, propose_architectural_reference_box, ArchitecturalReferenceBoxProposal,
        AssumedHeight,
    },
    cad_diagnostic::CadDiagnosticEvidence,
    cad_reference::{select_cad_reference_lines, CadReferenceSelection},
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CadHeightInput {
    Unknown,
    /// Explicit concept height, not measured or a commit grant.
    UserConceptual(AssumedHeight),
    /// No supported same entity/version/unit evidence for vertical semantics.
    DeclaredSourceHeight,
    ConflictingDimensions,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CadHeightField {
    HeightMm,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum CadHeightDecision {
    Clarify {
        question: &'static str,
        field: CadHeightField,
        dimensions_mm: [u64; 2],
        omitted_records: usize,
    },
    Conceptual {
        proposal: Box<ArchitecturalReferenceBoxProposal>,
    },
}
pub fn decide_cad_height(
    report: &[u8],
    evidence: &CadDiagnosticEvidence<'_>,
    selections: &[CadReferenceSelection],
    input: &CadHeightInput,
) -> Result<CadHeightDecision> {
    match input {
        CadHeightInput::Unknown => {
            if selections.len() != 4 {
                return Err(Fault::new(
                    ErrorCode::InvalidIntent,
                    "须明示同一轮廓的四个来源线段。",
                ));
            }
            let source = select_cad_reference_lines(report, evidence, selections)?;
            let (_, dimensions_mm, _) = certify_rectangle(&source)?;
            Ok(CadHeightDecision::Clarify {
                question: "这四条线围出的矩形可以做成概念体量。你希望它有多高（毫米）？",
                field: CadHeightField::HeightMm,
                dimensions_mm,
                omitted_records: source.diagnostic.omitted_records,
            })
        }
        CadHeightInput::UserConceptual(height) => {
            let proposal =
                propose_architectural_reference_box(report, evidence, selections, height)?;
            Ok(CadHeightDecision::Conceptual {
                proposal: Box::new(proposal),
            })
        }
        CadHeightInput::DeclaredSourceHeight => Err(Fault::new(
            ErrorCode::Unsupported,
            "这条高度未能证明对应同一实体、同一版本及明确单位，不能当作实际建筑高度。",
        )),
        CadHeightInput::ConflictingDimensions => Err(Fault::new(
            ErrorCode::Unsupported,
            "高度资料有冲突；不自动选取、平均或猜测。",
        )),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::architectural_reference_box::HeightBasis;
    const REPORT: &[u8] =
        include_bytes!("../../benchmarks/wish/public-cad-followup/strict-inspect.json");
    const SOURCE: &[u8] =
        include_bytes!("../../benchmarks/wish/public-cad-followup/house-plan.dxf");
    fn evidence() -> CadDiagnosticEvidence<'static> {
        CadDiagnosticEvidence {
            source_sha256: Some("ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815"),
            report_sha256: Some("94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239"),
            source_bytes: Some(SOURCE),
        }
    }
    fn keys() -> [CadReferenceSelection; 4] {
        std::array::from_fn(|i| CadReferenceSelection {
            source_ordinal: 1,
            fragment_index: i,
        })
    }
    fn user(height_mm: u64) -> CadHeightInput {
        CadHeightInput::UserConceptual(AssumedHeight {
            height_mm,
            basis: HeightBasis::UserExplicitConceptual,
        })
    }
    #[test]
    fn unknown_on_real_bound_rectangle_asks_one_field_no_default() {
        let outcome =
            decide_cad_height(REPORT, &evidence(), &keys(), &CadHeightInput::Unknown).unwrap();
        let json = serde_json::to_value(outcome).unwrap();
        assert_eq!(json["kind"], "clarify");
        assert_eq!(json["field"], "heightMm");
        let question = json["question"].as_str().unwrap();
        assert_eq!(question.matches('？').count(), 1);
        assert!(!question.chars().any(|c| c.is_ascii_digit()));
        assert_eq!(json["dimensionsMm"], serde_json::json!([10000, 8000]));
        assert_eq!(json["omittedRecords"], 67);
        assert_eq!(json.as_object().unwrap().len(), 5);
    }
    #[test]
    fn user_conceptual_height_reuses_bound_box_not_real_building() {
        let outcome = decide_cad_height(REPORT, &evidence(), &keys(), &user(3000)).unwrap();
        let CadHeightDecision::Conceptual { proposal } = outcome else {
            panic!("expected concept")
        };
        assert_eq!(proposal.dimensions_mm, [10000, 8000, 3000]);
        assert_eq!(proposal.volume_mm3, "240000000000");
        assert_eq!(proposal.source.unselected_fragment_count, 438);
        assert!(
            !proposal.actual_building_reconstructed
                && !proposal.actual_brep_verified
                && !proposal.executable
        );
        assert_eq!(
            decide_cad_height(REPORT, &evidence(), &keys(), &user(0))
                .unwrap_err()
                .code,
            ErrorCode::InvalidIntent
        );
    }
    #[test]
    fn invalid_selection_and_unbound_evidence_do_not_ask() {
        let mut mixed = keys();
        mixed[0].source_ordinal = 2;
        assert!(decide_cad_height(REPORT, &evidence(), &mixed, &CadHeightInput::Unknown).is_err());
        let mut unbound = evidence();
        unbound.source_bytes = None;
        for choice in [CadHeightInput::Unknown, user(3000)] {
            assert!(decide_cad_height(REPORT, &unbound, &keys(), &choice).is_err());
        }
    }
    #[test]
    fn evidence_conflict_and_source_text_are_not_an_assumption() {
        for choice in [
            CadHeightInput::DeclaredSourceHeight,
            CadHeightInput::ConflictingDimensions,
        ] {
            assert_eq!(
                decide_cad_height(REPORT, &evidence(), &keys(), &choice)
                    .unwrap_err()
                    .code,
                ErrorCode::Unsupported
            );
        }
    }
}
