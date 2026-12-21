// Independent external Rust consumer. No CLI transport, MCP, npm, network,
// subprocess, geometry generation or model provider. JSON only for evidence.
use serde_json::{json, Value};
use tomoai_core::{
    cad_diagnostic::CadDiagnosticEvidence,
    cad_height_decision::CadHeightInput,
    cad_reference::CadReferenceSelection,
    host_readonly_review::{capture_review_stamp, review_for_host, HostReviewCard, ReviewSource},
    source_receipt::{
        AcquisitionReceipt, Retention, RightsStatement, SourceLocation, SourceReceipt,
        SOURCE_RECEIPT_SCHEMA,
    },
    types::Snapshot,
};
const CAD: &[u8] = include_bytes!("../fixtures/cad.dxf");
const CAD_REPORT: &[u8] = include_bytes!("../fixtures/cad.report.json");
const OSM: &[u8] = include_bytes!("../fixtures/osm.xml");
const CAD_PROMPT: &str = include_str!("../fixtures/cad.txt");
const OSM_PROMPT: &str = include_str!("../fixtures/osm.txt");
fn snapshot() -> Snapshot {
    Snapshot {
        session: "embed-smoke-session".into(),
        document: "embed-smoke-document".into(),
        revision: 7,
        selection_version: 2,
        plane_version: 1,
        selection_count: 0,
        selection_editable: false,
        selection_exact: false,
    }
}
fn receipt() -> SourceReceipt {
    SourceReceipt {
        schema: SOURCE_RECEIPT_SCHEMA.into(),
        source_id: "marseille-building-subset".into(),
        publisher: "OpenStreetMap contributors".into(),
        title: "Frozen derived building subset, not original response".into(),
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
            scope_note:
                "Frozen public derived subset; not whole AOI or proof of publisher authenticity."
                    .into(),
        },
        claims: vec![],
    }
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(args.len(), 2);
    let current = snapshot();
    let source_before = serde_json::to_value(&current).unwrap();
    let evidence = CadDiagnosticEvidence {
        source_sha256: Some("ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815"),
        report_sha256: Some("94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239"),
        source_bytes: Some(CAD),
    };
    let keys = [0, 1, 2, 3].map(|fragment_index| CadReferenceSelection {
        source_ordinal: 1,
        fragment_index,
    });
    let cad = ReviewSource::Cad {
        report: CAD_REPORT,
        evidence: &evidence,
        selections: &keys,
        height: &CadHeightInput::Unknown,
    };
    let osm_receipt = receipt();
    let osm = ReviewSource::Osm {
        bytes: OSM,
        receipt: &osm_receipt,
        selected_way_ids: &["5051212", "154572329"],
    };
    let emit = |ask, review: Option<Value>| json!({ "ask": ask, "review": review });
    let result = match args[1].as_str() {
        "generic" => {
            let x = review_for_host(
                include_str!("../fixtures/generic.txt"),
                &current,
                None,
                None,
            );
            assert!(x.review.is_none());
            emit(x.ask, None)
        }
        "cad" => {
            let s = capture_review_stamp(&current, &cad).unwrap();
            let x = review_for_host(CAD_PROMPT, &current, Some(&s), Some(&cad));
            let Some(HostReviewCard::Cad(review)) = x.review else {
                panic!("expected CAD card: {:?}", x.review)
            };
            emit(x.ask, Some(serde_json::to_value(review).unwrap()))
        }
        "osm" => {
            let s = capture_review_stamp(&current, &osm).unwrap();
            let x = review_for_host(OSM_PROMPT, &current, Some(&s), Some(&osm));
            let Some(HostReviewCard::Osm(review)) = x.review else {
                panic!("expected OSM card: {:?}", x.review)
            };
            emit(x.ask, Some(serde_json::to_value(review).unwrap()))
        }
        "contract" => {
            let s = capture_review_stamp(&current, &cad).unwrap();
            let mut stale = current.clone();
            stale.revision += 1;
            let changed = review_for_host(CAD_PROMPT, &stale, Some(&s), Some(&cad));
            let missing = review_for_host(CAD_PROMPT, &current, None, Some(&cad));
            let wrong_source = review_for_host(OSM_PROMPT, &current, Some(&s), Some(&osm));
            let blocked = |x| match x {
                Some(HostReviewCard::Blocked(f)) => serde_json::to_value(f).unwrap(),
                _ => panic!("review did not block stale/missing/mismatched stamp"),
            };
            json!({
                "integration":"typed Rust Cargo path dependency only",
                "stable_binary_abi_claimed":false,
                "snapshot_before":source_before,
                "snapshot_after":serde_json::to_value(&current).unwrap(),
                "faults":{"stale_revision":blocked(changed.review),"missing_stamp":blocked(missing.review),"wrong_source":blocked(wrong_source.review)},
                "transport":{"mcp":false,"cli":false,"npm":false,"network":false},
            })
        }
        _ => panic!("unknown fixture case"),
    };
    assert_eq!(serde_json::to_value(current).unwrap(), source_before);
    println!("{}", result);
}
