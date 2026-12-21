//! Host-owned, one-slot conversation for a read-only CAD height question.
use crate::{
    cad_height_decision::CadHeightInput,
    cad_height_reply::{parse_cad_height_reply, CadHeightReply},
    cad_user_review::{CadReviewCard, SelectedFootprint},
    host_readonly_review::{
        capture_review_stamp, review_for_host, HostReadonlyReview, HostReviewCard, ReviewSource,
        ReviewStamp,
    },
    types::{ErrorCode, Fault, Snapshot, MAX_SAFE_INTEGER},
};
use serde::Serialize;

struct Pending {
    id: u64,
    original: String,
    stamp: ReviewStamp,
    footprint: SelectedFootprint,
}

/// One instance per native owner. Generations are strictly increasing during
/// that owner's lifetime. The owner must isolate windows/process incarnations,
/// serialize access, and obtain the current snapshot/source itself. Neither
/// this state nor its stamp can be supplied by a client or recovered from disk.
#[derive(Default)]
pub struct CadHeightConversation {
    last_id: u64,
    pending: Option<Pending>,
}

#[derive(Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum CadHeightStart {
    AwaitingReply {
        question_id: u64,
        display: HostReadonlyReview,
    },
    NoQuestion {
        display: HostReadonlyReview,
    },
    InvalidGeneration,
}
#[derive(Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum CadHeightAnswer {
    OutlineOnly {
        footprint: SelectedFootprint,
        message: &'static str,
    },
    ConceptHeightRecorded {
        display: HostReadonlyReview,
    },
    InvalidReply {
        code: ErrorCode,
        message: String,
    },
    Stale {
        message: &'static str,
    },
    NotPending {
        message: &'static str,
    },
}
fn stale() -> CadHeightAnswer {
    CadHeightAnswer::Stale {
        message: "图纸、选区或项目已变化，请重新查看轮廓后再回答。",
    }
}
fn not_pending() -> CadHeightAnswer {
    CadHeightAnswer::NotPending {
        message: "这道高度问题已失效或回答过了。",
    }
}

impl CadHeightConversation {
    /// Call for a new Ask using a new native generation, including when there
    /// is no eligible source. Only a real M14 displayed stamp and checked
    /// NeedsHeight card open a slot. Caller height is never used to open it.
    pub fn begin(
        &mut self,
        question_id: u64,
        original: &str,
        current: &Snapshot,
        displayed: Option<&ReviewStamp>,
        source: Option<&ReviewSource<'_>>,
    ) -> CadHeightStart {
        if question_id <= self.last_id || question_id > MAX_SAFE_INTEGER {
            return CadHeightStart::InvalidGeneration;
        }
        self.last_id = question_id;
        self.pending = None;
        let unknown = CadHeightInput::Unknown;
        let cad_source = match source {
            Some(ReviewSource::Cad {
                report,
                evidence,
                selections,
                ..
            }) => Some(ReviewSource::Cad {
                report,
                evidence,
                selections,
                height: &unknown,
            }),
            _ => None,
        };
        let display = review_for_host(original, current, displayed, cad_source.as_ref().or(source));
        if let (
            Some(cad),
            Some(previous),
            Some(HostReviewCard::Cad(CadReviewCard::NeedsHeight { footprint, .. })),
        ) = (cad_source.as_ref(), displayed, display.review.as_ref())
        {
            if let Ok(stamp) = capture_review_stamp(current, cad) {
                if &stamp == previous {
                    self.pending = Some(Pending {
                        id: question_id,
                        original: original.to_owned(),
                        stamp,
                        footprint: footprint.clone(),
                    });
                    return CadHeightStart::AwaitingReply {
                        question_id,
                        display,
                    };
                }
            }
        }
        CadHeightStart::NoQuestion { display }
    }

    /// A late cancellation/answer cannot erase a different, newer question.
    pub fn cancel(&mut self, question_id: u64) -> bool {
        if self.pending.as_ref().is_some_and(|p| p.id == question_id) {
            self.pending = None;
            true
        } else {
            false
        }
    }

    pub fn answer(
        &mut self,
        question_id: u64,
        reply: &str,
        current: &Snapshot,
        source: Option<&ReviewSource<'_>>,
    ) -> CadHeightAnswer {
        let Some(p) = self.pending.as_ref().filter(|p| p.id == question_id) else {
            return not_pending();
        };
        let Some(
            cad @ ReviewSource::Cad {
                report,
                evidence,
                selections,
                ..
            },
        ) = source
        else {
            self.pending = None;
            return stale();
        };
        if !capture_review_stamp(current, cad).is_ok_and(|s| s == p.stamp) {
            self.pending = None;
            return stale();
        }
        let height = match parse_cad_height_reply(reply) {
            Err(Fault { code, message }) => return CadHeightAnswer::InvalidReply { code, message },
            Ok(CadHeightReply::OutlineOnly) => {
                let p = self
                    .pending
                    .take()
                    .expect("matching fresh pending question");
                return CadHeightAnswer::OutlineOnly {
                    footprint: p.footprint,
                    message: "只保留已核对的二维轮廓资料。本次没有生成模型或修改工程。",
                };
            }
            Ok(CadHeightReply::ConceptHeight(h)) => CadHeightInput::UserConceptual(h),
        };
        let answered = ReviewSource::Cad {
            report,
            evidence,
            selections,
            height: &height,
        };
        let display = review_for_host(&p.original, current, Some(&p.stamp), Some(&answered));
        match display.review.as_ref() {
            Some(HostReviewCard::Cad(CadReviewCard::ConceptHeightRecorded { .. })) => {
                self.pending = None;
                CadHeightAnswer::ConceptHeightRecorded { display }
            }
            Some(HostReviewCard::Cad(CadReviewCard::SourceBlocked { code, detail, .. }))
                if matches!(code, ErrorCode::InvalidIntent | ErrorCode::LimitExceeded) =>
            {
                CadHeightAnswer::InvalidReply {
                    code: *code,
                    message: detail.clone(),
                }
            }
            _ => {
                self.pending = None;
                stale()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ask::ask, cad_diagnostic::CadDiagnosticEvidence, cad_reference::CadReferenceSelection,
    };

    const ASK: &str = "我给你一份CAD，帮我把这套CAD建模建出来。";
    const REPORT: &[u8] =
        include_bytes!("../../benchmarks/wish/public-cad-followup/strict-inspect.json");
    const SOURCE: &[u8] =
        include_bytes!("../../benchmarks/wish/public-cad-followup/house-plan.dxf");
    fn fixture() -> (
        Snapshot,
        CadDiagnosticEvidence<'static>,
        [CadReferenceSelection; 4],
    ) {
        (
            Snapshot {
                session: "session-a".into(),
                document: "doc".into(),
                revision: 1,
                selection_version: 2,
                plane_version: 3,
                selection_count: 1,
                selection_editable: true,
                selection_exact: true,
            },
            CadDiagnosticEvidence {
                source_sha256: Some(
                    "ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815",
                ),
                report_sha256: Some(
                    "94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239",
                ),
                source_bytes: Some(SOURCE),
            },
            std::array::from_fn(|fragment_index| CadReferenceSelection {
                source_ordinal: 1,
                fragment_index,
            }),
        )
    }
    fn source<'a>(
        e: &'a CadDiagnosticEvidence<'a>,
        keys: &'a [CadReferenceSelection],
    ) -> ReviewSource<'a> {
        ReviewSource::Cad {
            report: REPORT,
            evidence: e,
            selections: keys,
            height: &CadHeightInput::Unknown,
        }
    }

    #[test]
    fn actual_selected_source_replies_change_the_card_once() {
        let (current, e, keys) = fixture();
        let unchanged = current.clone();
        let cad = source(&e, &keys);
        let stamp = capture_review_stamp(&current, &cad).unwrap();
        let mut state = CadHeightConversation::default();
        let CadHeightStart::AwaitingReply { display, .. } =
            state.begin(1, ASK, &current, Some(&stamp), Some(&cad))
        else {
            panic!("missing question")
        };
        assert_eq!(display.ask, ask(ASK));
        assert!(
            matches!(display.review,Some(HostReviewCard::Cad(CadReviewCard::NeedsHeight {footprint,..}))
            if footprint.area_m2=="80"&&footprint.omitted_records==67)
        );
        for bad in ["2500", "不要做2.5米", "2.5米，再提交"] {
            assert!(matches!(
                state.answer(1, bad, &current, Some(&cad)),
                CadHeightAnswer::InvalidReply { .. }
            ));
        }
        let CadHeightAnswer::ConceptHeightRecorded { display } =
            state.answer(1, "用2.5米做概念体量", &current, Some(&cad))
        else {
            panic!("concept card expected")
        };
        assert_eq!(display.ask, ask(ASK));
        assert!(matches!(
            display.review,
            Some(HostReviewCard::Cad(CadReviewCard::ConceptHeightRecorded {
                concept_height_mm: 2500,
                ..
            }))
        ));
        assert!(matches!(
            state.answer(1, "只保留轮廓", &current, Some(&cad)),
            CadHeightAnswer::NotPending { .. }
        ));
        assert!(matches!(
            state.begin(1, ASK, &current, Some(&stamp), Some(&cad)),
            CadHeightStart::InvalidGeneration
        ));
        assert!(matches!(
            state.begin(2, ASK, &current, Some(&stamp), Some(&cad)),
            CadHeightStart::AwaitingReply { .. }
        ));
        assert!(
            matches!(state.answer(2,"只保留轮廓",&current,Some(&cad)),CadHeightAnswer::OutlineOnly{footprint,..} if footprint.area_m2=="80")
        );
        assert_eq!(current, unchanged);
    }

    #[test]
    fn stale_source_or_selection_cannot_resolve_and_late_id_keeps_new_slot() {
        let (current, e, keys) = fixture();
        let cad = source(&e, &keys);
        let stamp = capture_review_stamp(&current, &cad).unwrap();
        let mut state = CadHeightConversation::default();
        assert!(matches!(
            state.begin(1, ASK, &current, Some(&stamp), Some(&cad)),
            CadHeightStart::AwaitingReply { .. }
        ));
        assert!(matches!(
            state.begin(2, ASK, &current, Some(&stamp), Some(&cad)),
            CadHeightStart::AwaitingReply { .. }
        ));
        assert!(!state.cancel(1));
        assert!(matches!(
            state.answer(1, "只保留轮廓", &current, Some(&cad)),
            CadHeightAnswer::NotPending { .. }
        ));
        let mut changed = current.clone();
        changed.selection_version += 1;
        assert!(matches!(
            state.answer(2, "garbage", &changed, Some(&cad)),
            CadHeightAnswer::Stale { .. }
        ));
        assert!(matches!(
            state.answer(2, "只保留轮廓", &current, Some(&cad)),
            CadHeightAnswer::NotPending { .. }
        ));
        assert!(matches!(
            state.begin(3, ASK, &current, Some(&stamp), Some(&cad)),
            CadHeightStart::AwaitingReply { .. }
        ));
        let mut reorder = keys;
        reorder.swap(0, 1);
        assert!(matches!(
            state.answer(3, "只保留轮廓", &current, Some(&source(&e, &reorder))),
            CadHeightAnswer::Stale { .. }
        ));
        assert!(matches!(
            state.begin(4, ASK, &current, None, Some(&cad)),
            CadHeightStart::NoQuestion { .. }
        ));
        assert!(matches!(
            CadHeightConversation::default().answer(4, "只保留轮廓", &current, Some(&cad)),
            CadHeightAnswer::NotPending { .. }
        ));
    }
}
