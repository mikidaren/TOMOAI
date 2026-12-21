//! Read-only CAD review presentation for the natural-language entry.
//! This does not infer a selected outline from text, grant permissions,
//! bind geometry, import a drawing, or turn a height answer into a commit.
use crate::{
    ask::{ask, AskOutcome, AskResponse},
    cad_diagnostic::CadDiagnosticEvidence,
    cad_height_decision::{decide_cad_height, CadHeightDecision, CadHeightInput},
    cad_reference::CadReferenceSelection,
    goal::GoalKind,
    types::ErrorCode,
};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedFootprint {
    pub dimensions_mm: [u64; 2],
    pub area_m2: String,
    pub omitted_records: usize,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum CadReviewCard {
    NeedsHeight {
        footprint: SelectedFootprint,
        summary: String,
        question: &'static str,
    },
    ConceptHeightRecorded {
        footprint: SelectedFootprint,
        concept_height_mm: u64,
        summary: String,
    },
    SourceBlocked {
        code: ErrorCode,
        summary: &'static str,
        detail: String,
    },
}
/// The original AskResponse is kept verbatim, including its counters and
/// routing outcome. The optional card is a display aid, never an action.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CadUserReview {
    pub ask: AskResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<CadReviewCard>,
}

fn decimal(n: u128, scale: u32) -> String {
    let d = 10_u128.pow(scale);
    let whole = n / d;
    let fraction = n % d;
    if fraction == 0 {
        whole.to_string()
    } else {
        let tail = format!("{fraction:0width$}", width = scale as usize);
        format!("{whole}.{}", tail.trim_end_matches('0'))
    }
}
fn describe(dimensions_mm: [u64; 2], omitted_records: usize) -> (SelectedFootprint, String) {
    let [w, d] = dimensions_mm.map(u128::from);
    let area_m2 = decimal(w * d, 6);
    let mut summary = format!(
        "已核对你指定的 CAD 轮廓：{} × {} 米，面积 {} 平方米。这只是所选轮廓，不是整栋建筑的面积。",
        decimal(w, 3),
        decimal(d, 3),
        area_m2,
    );
    if omitted_records != 0 {
        summary.push_str(&format!(
            " 诊断中另有 {omitted_records} 条源记录未被接纳，不能视为已导入。"
        ));
    }
    (
        SelectedFootprint {
            dimensions_mm,
            area_m2,
            omitted_records,
        },
        summary,
    )
}

/// Whole-input routing still belongs to `ask`. Only its existing CAD
/// intake route may use explicitly supplied, byte-bound source selections
/// for this read-only card. Other outcomes don't inspect the source.
pub fn review_cad_for_user(
    input: &str,
    report: &[u8],
    evidence: &CadDiagnosticEvidence<'_>,
    selections: &[CadReferenceSelection],
    height: &CadHeightInput,
) -> CadUserReview {
    let ask = ask(input);
    let review = if matches!(&ask.outcome, AskOutcome::GoalIntake { goal, .. }
        if goal.goal_kind == GoalKind::CadReconstruction)
    {
        Some(
            match decide_cad_height(report, evidence, selections, height) {
                Ok(CadHeightDecision::Clarify {
                    question,
                    dimensions_mm,
                    omitted_records,
                    ..
                }) => {
                    let (footprint, mut summary) = describe(dimensions_mm, omitted_records);
                    summary.push_str(" 目前没有核实建筑高度，尚未生成模型。");
                    CadReviewCard::NeedsHeight {
                        footprint,
                        summary,
                        question,
                    }
                }
                Ok(CadHeightDecision::Conceptual { proposal }) => {
                    let [w, d, h] = proposal.dimensions_mm;
                    let (footprint, mut summary) =
                        describe([w, d], proposal.source.diagnostic.omitted_records);
                    summary.push_str(&format!(
                    " 已记录 {} 米作为你指定的概念高度，不能当作建筑实测高度；尚未生成或提交模型。",
                    decimal(u128::from(h), 3)
                ));
                    CadReviewCard::ConceptHeightRecorded {
                        footprint,
                        concept_height_mm: h,
                        summary,
                    }
                }
                Err(e) => CadReviewCard::SourceBlocked {
                    code: e.code,
                    summary: "这次没有得到可用于概念草稿的完整输入，未生成模型。",
                    detail: e.message,
                },
            },
        )
    } else {
        None
    };
    CadUserReview { ask, review }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::architectural_reference_box::{AssumedHeight, HeightBasis};

    const WISH: &str = "我给你一份CAD，帮我把这套CAD建模建出来。";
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
        std::array::from_fn(|fragment_index| CadReferenceSelection {
            source_ordinal: 1,
            fragment_index,
        })
    }

    #[test]
    fn actual_outline_and_one_height_question_do_not_replace_the_ask() {
        let r = review_cad_for_user(WISH, REPORT, &evidence(), &keys(), &CadHeightInput::Unknown);
        assert_eq!(r.ask, ask(WISH));
        let Some(CadReviewCard::NeedsHeight {
            footprint,
            summary,
            question,
        }) = r.review
        else {
            panic!("one height question expected");
        };
        assert_eq!(footprint.dimensions_mm, [10_000, 8_000]);
        assert_eq!(footprint.area_m2, "80");
        assert_eq!(footprint.omitted_records, 67);
        assert!(
            summary.contains("80 平方米")
                && summary.contains("67 条")
                && summary.contains("没有核实建筑高度")
        );
        assert_eq!(question.matches(['?', '？']).count(), 1);
        assert!(!question.contains("JSON"));
    }

    #[test]
    fn concept_height_not_actual_and_wrong_routes_or_sources_never_claim_area() {
        let height = CadHeightInput::UserConceptual(AssumedHeight {
            height_mm: 3000,
            basis: HeightBasis::UserExplicitConceptual,
        });
        let r = review_cad_for_user(WISH, REPORT, &evidence(), &keys(), &height);
        assert!(
            matches!(r.review, Some(CadReviewCard::ConceptHeightRecorded {
            concept_height_mm: 3000, summary, ..
        }) if summary.contains("不能当作建筑实测高度"))
        );

        let r = review_cad_for_user(
            WISH,
            b"invalid",
            &evidence(),
            &keys(),
            &CadHeightInput::Unknown,
        );
        assert!(matches!(
            r.review,
            Some(CadReviewCard::SourceBlocked { .. })
        ));
        let with_local = review_cad_for_user(
            "把选中的柱排一排。",
            b"invalid",
            &evidence(),
            &keys(),
            &CadHeightInput::Unknown,
        );
        assert_eq!(with_local.ask, ask("把选中的柱排一排。"));
        assert!(with_local.review.is_none());
    }
}
