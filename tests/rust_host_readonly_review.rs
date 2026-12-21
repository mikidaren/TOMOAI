use serde_json::Value;
use tomoai_core::{
    architectural_reference_box::{AssumedHeight, HeightBasis},
    ask::ask,
    cad_diagnostic::CadDiagnosticEvidence,
    cad_height_decision::CadHeightInput,
    cad_reference::CadReferenceSelection,
    cad_user_review::CadReviewCard,
    host_readonly_review::{capture_review_stamp, review_for_host, HostReviewCard, ReviewSource},
    osm_site_review::OsmHeightStatus,
    source_receipt::{
        AcquisitionReceipt, Retention, RightsStatement, SourceLocation, SourceReceipt,
        SOURCE_RECEIPT_SCHEMA,
    },
    types::{ErrorCode, Snapshot},
};
const REPORT: &[u8] = include_bytes!("../benchmarks/wish/public-cad-followup/strict-inspect.json");
const DXF: &[u8] = include_bytes!("../benchmarks/wish/public-cad-followup/house-plan.dxf");
const OSM: &[u8] = include_bytes!("../benchmarks/wish/real-site-marseille/buildings-subset.osm");
fn cad_evidence() -> CadDiagnosticEvidence<'static> {
    CadDiagnosticEvidence {
        source_bytes: Some(DXF),
        source_sha256: Some("ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815"),
        report_sha256: Some("94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239"),
    }
}
fn keys() -> [CadReferenceSelection; 4] {
    std::array::from_fn(|i| CadReferenceSelection {
        source_ordinal: 1,
        fragment_index: i,
    })
}
fn osm_receipt() -> SourceReceipt {
    SourceReceipt {
        schema: SOURCE_RECEIPT_SCHEMA.into(),
        source_id: "marseille-building-subset".into(),
        publisher: "OpenStreetMap contributors".into(),
        title: "Frozen derived subset".into(),
        source: SourceLocation::HostLocalRef {
            reference: "marseille-building-subset".into(),
        },
        acquisition: AcquisitionReceipt::Bytes {
            acquired_utc: "2026-12-21T20:19:02Z".into(),
            media_type: "application/xml".into(),
            bytes: 50722,
            sha256: "de92a3d663553a61c3eca8e5a2473f4b1fffc76ad674e3fe8a1c3d912c4131ba".into(),
            retention: Retention::AvailableForLocalRecheck,
        },
        rights: RightsStatement::DeclaredLicense {
            identifier: "ODbL-1.0".into(),
            basis_url: "https://www.openstreetmap.org/copyright".into(),
            attribution: "© OpenStreetMap contributors".into(),
            scope_note: "Frozen derived subset; not whole AOI".into(),
        },
        claims: vec![],
    }
}
fn snapshot() -> Snapshot {
    Snapshot {
        session: "actual-fixture-caller-session".into(),
        document: "fixture-doc".into(),
        revision: 9,
        selection_version: 2,
        plane_version: 4,
        selection_count: 1,
        selection_editable: true,
        selection_exact: true,
    }
}
fn prompt(raw: &str, id: &str) -> String {
    let v: Value = serde_json::from_str(raw).unwrap();
    v["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == id)
        .unwrap()["prompt"]
        .as_str()
        .unwrap()
        .to_owned()
}
const WISH: &str = include_str!("../benchmarks/wish/TOMOAI-wish-v0.1.json");
const PILOT: &str = include_str!("../benchmarks/pilot/TOMO-AI-pilot.json");
fn check_ask(actual: &tomoai_core::ask::AskResponse, original: &str, kind: &str) {
    assert_eq!(*actual, ask(original));
    let wire = serde_json::to_value(actual).unwrap();
    assert_eq!(wire["outcome"]["kind"], kind);
    assert_eq!(
        (
            actual.model_calls,
            actual.network_calls,
            actual.host_calls,
            actual.write_attempted
        ),
        (0, 0, 0, false)
    );
}
fn assert_stale(r: tomoai_core::host_readonly_review::HostReadonlyReview) {
    assert!(matches!(r.review,Some(HostReviewCard::Blocked(f)) if f.code==ErrorCode::Stale));
}
#[test]
fn cad_card_is_read_only_and_only_explicit_height_changes_card() {
    let s = snapshot();
    let raw = prompt(WISH, "W-CAD-P");
    let e = cad_evidence();
    let k = keys();
    let unknown = CadHeightInput::Unknown;
    let src = ReviewSource::Cad {
        report: REPORT,
        evidence: &e,
        selections: &k,
        height: &unknown,
    };
    let stamp = capture_review_stamp(&s, &src).unwrap();
    let r = review_for_host(&raw, &s, Some(&stamp), Some(&src));
    check_ask(&r.ask, &raw, "goal_intake");
    let Some(HostReviewCard::Cad(CadReviewCard::NeedsHeight {
        footprint,
        question,
        ..
    })) = r.review
    else {
        panic!("actual A0 requires explicit height")
    };
    assert_eq!(footprint.dimensions_mm, [10000, 8000]);
    assert_eq!(footprint.omitted_records, 67);
    assert_eq!(
        question.chars().filter(|&c| c == '?' || c == '？').count(),
        1
    );
    let h = CadHeightInput::UserConceptual(AssumedHeight {
        height_mm: 2500,
        basis: HeightBasis::UserExplicitConceptual,
    });
    let newer = ReviewSource::Cad {
        report: REPORT,
        evidence: &e,
        selections: &k,
        height: &h,
    };
    let r = review_for_host(&raw, &s, Some(&stamp), Some(&newer));
    check_ask(&r.ask, &raw, "goal_intake");
    assert!(matches!(
        r.review,
        Some(HostReviewCard::Cad(CadReviewCard::ConceptHeightRecorded {
            concept_height_mm: 2500,
            ..
        }))
    ));
    let mut rev = k;
    rev.reverse();
    let reorder = ReviewSource::Cad {
        report: REPORT,
        evidence: &e,
        selections: &rev,
        height: &h,
    };
    assert_stale(review_for_host(&raw, &s, Some(&stamp), Some(&reorder)));
}
#[test]
fn actual_osm_and_cross_source_cad_cannot_reuse_a_display_stamp() {
    let s = snapshot();
    let q = prompt(WISH, "W-OSM-P");
    let receipt = osm_receipt();
    let osm = ReviewSource::Osm {
        bytes: OSM,
        receipt: &receipt,
        selected_way_ids: &["5051212", "154573477"],
    };
    let os = capture_review_stamp(&s, &osm).unwrap();
    let r = review_for_host(&q, &s, Some(&os), Some(&osm));
    check_ask(&r.ask, &q, "goal_intake");
    let Some(HostReviewCard::Osm(card)) = r.review else {
        panic!("valid actual OSM card")
    };
    assert_eq!(
        card.selected_ways
            .iter()
            .map(|x| x.id.as_str())
            .collect::<Vec<_>>(),
        vec!["5051212", "154573477"]
    );
    assert!(
        matches!(&card.selected_ways[1].height_status,OsmHeightStatus::LevelsOnly{raw} if raw=="5")
    );
    assert!(!card.height_inferred && !card.ground_inferred && !card.cad_geometry_generated);
    let e = cad_evidence();
    let k = keys();
    let h = CadHeightInput::Unknown;
    let cad = ReviewSource::Cad {
        report: REPORT,
        evidence: &e,
        selections: &k,
        height: &h,
    };
    let cs = capture_review_stamp(&s, &cad).unwrap();
    assert_stale(review_for_host(&q, &s, Some(&cs), Some(&osm)));
    assert_stale(review_for_host(&q, &s, None, Some(&osm)));
    let reversed = ReviewSource::Osm {
        bytes: OSM,
        receipt: &receipt,
        selected_way_ids: &["154573477", "5051212"],
    };
    assert_stale(review_for_host(&q, &s, Some(&os), Some(&reversed)));
    let mut alias = receipt.clone();
    alias.source_id = "other-same-byte-declared-source".into();
    let same = ReviewSource::Osm {
        bytes: OSM,
        receipt: &alias,
        selected_way_ids: &["5051212", "154573477"],
    };
    assert_stale(review_for_host(&q, &s, Some(&os), Some(&same)));
    assert!(review_for_host(&q, &s, Some(&cs), Some(&cad))
        .review
        .is_none());
}
#[test]
fn stale_context_cannot_substitute_and_nonmatching_ask_stays_unchanged() {
    let s = snapshot();
    let q = prompt(WISH, "W-CAD-P");
    let e = cad_evidence();
    let k = keys();
    let h = CadHeightInput::Unknown;
    let src = ReviewSource::Cad {
        report: REPORT,
        evidence: &e,
        selections: &k,
        height: &h,
    };
    let st = capture_review_stamp(&s, &src).unwrap();
    for v in [
        Snapshot {
            session: "other-session".into(),
            ..s.clone()
        },
        Snapshot {
            document: "other-doc".into(),
            ..s.clone()
        },
        Snapshot {
            revision: s.revision + 1,
            ..s.clone()
        },
        Snapshot {
            selection_version: s.selection_version + 1,
            ..s.clone()
        },
        Snapshot {
            plane_version: s.plane_version + 1,
            ..s.clone()
        },
        Snapshot {
            selection_editable: false,
            ..s.clone()
        },
    ] {
        let r = review_for_host(&q, &v, Some(&st), Some(&src));
        check_ask(&r.ask, &q, "goal_intake");
        assert_stale(r);
    }
    let bad = ReviewSource::Cad {
        report: b"not JSON",
        evidence: &e,
        selections: &k,
        height: &h,
    };
    let r = review_for_host(&q, &s, Some(&st), Some(&bad));
    check_ask(&r.ask, &q, "goal_intake");
    assert!(matches!(r.review, Some(HostReviewCard::Blocked(_))));
    for (x, kind) in [
        (prompt(PILOT, "C1"), "local_proposal"),
        (prompt(PILOT, "N1"), "local_clarify"),
        (prompt(PILOT, "N2"), "refuse"),
        ("请把它弄得和我脑海里一样。".into(), "unrecognized"),
    ] {
        let r = review_for_host(&x, &s, Some(&st), Some(&bad));
        check_ask(&r.ask, &x, kind);
        assert!(r.review.is_none());
    }
}

#[test]
fn pending_reply_checks_new_report_bytes_even_if_json_meaning_is_unchanged() {
    use sha2::{Digest, Sha256};
    use tomoai_core::cad_height_conversation::{
        CadHeightAnswer, CadHeightConversation, CadHeightStart,
    };
    let s = snapshot();
    let original = prompt(WISH, "W-CAD-P");
    let e = cad_evidence();
    let k = keys();
    let unknown = CadHeightInput::Unknown;
    let src = ReviewSource::Cad {
        report: REPORT,
        evidence: &e,
        selections: &k,
        height: &unknown,
    };
    let stamp = capture_review_stamp(&s, &src).unwrap();
    let mut state = CadHeightConversation::default();
    assert!(matches!(
        state.begin(1, &original, &s, Some(&stamp), Some(&src)),
        CadHeightStart::AwaitingReply { .. }
    ));
    let mut changed = REPORT.to_vec();
    changed.push(b' ');
    let sha: String = Sha256::digest(&changed)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let current_evidence = CadDiagnosticEvidence {
        report_sha256: Some(&sha),
        ..e
    };
    let current = ReviewSource::Cad {
        report: &changed,
        evidence: &current_evidence,
        selections: &k,
        height: &unknown,
    };
    assert!(matches!(
        state.answer(1, "3米", &s, Some(&current)),
        CadHeightAnswer::Stale { .. }
    ));
    assert!(matches!(
        state.answer(1, "3米", &s, Some(&src)),
        CadHeightAnswer::NotPending { .. }
    ));
    let fresh = capture_review_stamp(&s, &current).unwrap();
    assert!(matches!(
        state.begin(2, &original, &s, Some(&fresh), Some(&current)),
        CadHeightStart::AwaitingReply { .. }
    ));
    assert!(matches!(
        state.answer(2, "3米", &s, Some(&current)),
        CadHeightAnswer::ConceptHeightRecorded { .. }
    ));
}
