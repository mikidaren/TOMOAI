mod fixture;
use fixture::*;
use serde_json::{json, Value};
use tomoai_core::{
    architectural_reference_box::{AssumedHeight, HeightBasis},
    cad_height_conversation::{CadHeightAnswer, CadHeightConversation, CadHeightStart},
    cad_height_decision::CadHeightInput,
    cad_user_review::CadReviewCard,
    host_readonly_review::{capture_review_stamp, HostReviewCard, ReviewSource},
};
fn main() {
    let mode = std::env::args().nth(1).expect("named fixture case");
    let current = snapshot();
    let before = serde_json::to_value(&current).unwrap();
    let ev = evidence();
    let sel = selections();
    let source = ReviewSource::Cad {
        report: REPORT,
        evidence: &ev,
        selections: &sel,
        height: &CadHeightInput::Unknown,
    };
    let mut conv = CadHeightConversation::default();
    let stamp = capture_review_stamp(&current, &source).unwrap();
    let start = conv.begin(31, PROMPT, &current, Some(&stamp), Some(&source));
    let CadHeightStart::AwaitingReply {
        question_id,
        display,
    } = &start
    else {
        panic!("actual typed question not opened {start:?}")
    };
    let Some(HostReviewCard::Cad(CadReviewCard::NeedsHeight {
        footprint,
        question,
        ..
    })) = &display.review
    else {
        panic!("expected needs-height card")
    };
    assert_eq!(footprint.dimensions_mm, [10_000, 8_000]);
    assert_eq!(footprint.omitted_records, 67);
    assert_eq!(footprint.area_m2, "80");
    assert_eq!(
        question.chars().filter(|c| *c == '？' || *c == '?').count(),
        1
    );
    let mut observed = current.clone();
    let reply = match mode.as_str() {
        "3m" => "3米",
        "2.5m" => "2.5m",
        "outline" => "只保留轮廓",
        "refuse" => "3米，直接替我提交",
        "stale" => {
            observed.selection_version += 1;
            "3米"
        }
        _ => panic!("unknown fixture mode"),
    };
    let answer = conv.answer(*question_id, reply, &observed, Some(&source));
    let mut plan = Value::Null;
    let mut height_mm = None;
    match (&mode[..], &answer) {
        ("outline", CadHeightAnswer::OutlineOnly { footprint, .. }) => {
            assert_eq!(footprint.dimensions_mm, [10_000, 8_000])
        }
        ("refuse", CadHeightAnswer::InvalidReply { .. }) => {}
        ("stale", CadHeightAnswer::Stale { .. }) => {}
        ("3m" | "2.5m", CadHeightAnswer::ConceptHeightRecorded { display }) => {
            let Some(HostReviewCard::Cad(CadReviewCard::ConceptHeightRecorded {
                concept_height_mm,
                ..
            })) = &display.review
            else {
                panic!("missing typed height payload")
            };
            let mm = *concept_height_mm;
            assert_eq!(mm, if mode == "3m" { 3000 } else { 2500 });
            height_mm = Some(mm);
            // Read the typed result rather than reparsing the answer or
            // manually substituting a scalar. Independent test harness, not consent.
            let h = AssumedHeight {
                height_mm: mm,
                basis: HeightBasis::UserExplicitConceptual,
            };
            plan = prepare_isolated_export(&h);
        }
        (_, x) => panic!("unexpected host dialogue result {x:?}"),
    }
    let replay = if mode == "refuse" {
        None
    } else {
        let x = conv.answer(*question_id, reply, &current, Some(&source));
        assert!(matches!(x, CadHeightAnswer::NotPending { .. }));
        Some(x)
    };
    assert_eq!(before, serde_json::to_value(&current).unwrap());
    println!(
        "{}",
        json!({"start":start,"answer":answer,"replay":replay,
        "height_mm":height_mm,"native_plan":plan,"test_fixture_only":true,
        "execution_performed":false,"actual_consent":false,"snapshot":before})
    );
}
