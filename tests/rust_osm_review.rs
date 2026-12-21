use serde_json::{json, Value};
use std::{
    io::Write,
    process::{Command, Stdio},
};
use tomoai_core::{
    osm_inventory::ElementKind,
    osm_site_review::{review_osm_site, OsmClarificationField, OsmHeightStatus},
    source_receipt::{
        AcquisitionReceipt, ByteCheck, Retention, RightsStatement, SourceLocation, SourceReceipt,
        SOURCE_RECEIPT_SCHEMA,
    },
};
const OSM: &[u8] = include_bytes!("../benchmarks/wish/real-site-marseille/buildings-subset.osm");
const SUB_SHA: &str = "de92a3d663553a61c3eca8e5a2473f4b1fffc76ad674e3fe8a1c3d912c4131ba";
const RAW_SHA: &str = "283afdb8d281c5010fb3573187349de9ce24d370f056ace9756a5e0ecf7fc847";
fn source() -> SourceReceipt {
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
            sha256: SUB_SHA.into(),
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
fn one_question(s: &str) {
    assert_eq!(s.chars().filter(|c| matches!(c, '?' | '？')).count(), 1);
}
#[test]
fn actual_height_tag_and_unknown_vertical_datum_stay_separate() {
    let s = source();
    let r = review_osm_site(OSM, &s, &["5051212"]).unwrap();
    assert_eq!(r.source, s);
    assert_eq!(r.source_byte_check, ByteCheck::ByteIdentityMatches);
    let w = &r.selected_ways[0];
    assert_eq!((w.id.as_str(), w.version), ("5051212", 26));
    assert!(matches!(&w.height_status,OsmHeightStatus::ObservedHeightTag{raw} if raw=="56"));
    assert_eq!(r.unselected_way_count, 30);
    assert_eq!(r.clarification.field, OsmClarificationField::VerticalDatum);
    one_question(r.clarification.question);
    assert!(!r.height_inferred && !r.ground_inferred && !r.cad_geometry_generated);
    let i = &r.inventory;
    assert_eq!(
        (
            i.counts.building_tagged,
            i.counts.height_tag_present,
            i.counts.levels_tag_present,
            i.counts.neither_height_nor_levels
        ),
        (32, 1, 2, 29)
    );
    let live = i
        .building_records
        .iter()
        .find(|x| x.id == "5051212")
        .unwrap();
    assert_eq!(live.node_refs.len(), 36);
    assert_eq!(live.node_refs.first(), live.node_refs.last());
    let f: Value = serde_json::from_str(include_str!(
        "../benchmarks/wish/real-site-marseille/projected-main-ring.json"
    ))
    .unwrap();
    let ids: Vec<_> = f["vertices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["node_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 35);
    assert!(live.node_refs[..35].iter().map(String::as_str).eq(ids));
    assert_eq!(i.missing_references.len(), 1);
    let hole = &i.missing_references[0];
    assert_eq!(hole.owner_kind, ElementKind::Relation);
    assert_eq!(hole.owner_id, "18259739");
    assert_eq!(hole.index_zero_based, 0);
    assert_eq!(hole.expected_kind, ElementKind::Way);
    assert_eq!(hole.referenced_id, "1331659732");
    assert!(
        !i.complete_aoi_verified
            && !i.relation_geometry_reconstructed
            && !i.height_semantics_verified
    );
}
#[test]
fn mixed_preserves_order_levels_and_unknown_without_metre_defaults() {
    let r = review_osm_site(OSM, &source(), &["153539043", "5051212", "154573477"]).unwrap();
    assert_eq!(
        r.selected_ways
            .iter()
            .map(|w| (w.id.as_str(), w.version))
            .collect::<Vec<_>>(),
        vec![("153539043", 1), ("5051212", 26), ("154573477", 5)]
    );
    assert!(matches!(
        &r.selected_ways[0].height_status,
        OsmHeightStatus::Unknown
    ));
    assert!(
        matches!(&r.selected_ways[1].height_status,OsmHeightStatus::ObservedHeightTag{raw} if raw=="56")
    );
    assert!(
        matches!(&r.selected_ways[2].height_status,OsmHeightStatus::LevelsOnly{raw} if raw=="5")
    );
    assert_eq!(r.unselected_way_count, 28);
    assert_eq!(r.clarification.field, OsmClarificationField::MissingHeights);
    one_question(r.clarification.question);
    assert!(!r.height_inferred && !r.ground_inferred && !r.cad_geometry_generated);
    let only = review_osm_site(OSM, &source(), &["154572507"]).unwrap();
    assert_eq!(only.selected_ways[0].version, 6);
    assert!(
        matches!(&only.selected_ways[0].height_status,OsmHeightStatus::LevelsOnly{raw} if raw=="1")
    );
    assert_eq!(
        only.clarification.field,
        OsmClarificationField::MissingHeights
    );
}
#[test]
fn relation_outer_substitution_stale_receipts_and_bad_ids_are_refused() {
    let s = source();
    for ids in [
        vec![],
        vec!["5051212", "5051212"],
        vec!["18259739"],
        vec!["154572335"],
        vec!["5051212", "18259739"],
        vec!["1331659732"],
        vec!["05051212"],
        vec!["5051212"; 33],
    ] {
        assert!(
            review_osm_site(OSM, &s, &ids).is_err(),
            "unsafe selection {ids:?}"
        );
    }
    let mut changed = OSM.to_vec();
    let h = changed
        .windows(b"v=\"56\"".len())
        .position(|w| w == b"v=\"56\"")
        .unwrap();
    changed[h + 3] = b'9';
    assert_eq!(changed.len(), OSM.len());
    assert!(review_osm_site(&changed, &s, &["5051212"]).is_err());
    let mut raw = s.clone();
    if let AcquisitionReceipt::Bytes { sha256, bytes, .. } = &mut raw.acquisition {
        *sha256 = RAW_SHA.into();
        *bytes = 553246;
    }
    assert!(review_osm_site(OSM, &raw, &["5051212"]).is_err());
    let mut citation = s.clone();
    citation.acquisition = AcquisitionReceipt::CitationOnly {
        consulted_date: "2026-12-21".into(),
    };
    assert!(review_osm_site(OSM, &citation, &["5051212"]).is_err());
}
fn invoke(mode: &str, bytes: &[u8]) -> (i32, Vec<Value>) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .arg(mode)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(bytes).unwrap();
    let o = c.wait_with_output().unwrap();
    (
        o.status.code().unwrap(),
        std::str::from_utf8(&o.stdout)
            .unwrap()
            .lines()
            .map(|x| serde_json::from_str(x).unwrap())
            .collect(),
    )
}
#[test]
fn actual_cli_and_mcp_have_same_review_and_version_rejection() {
    let arg = json!({"sourceXml":std::str::from_utf8(OSM).unwrap(),"sourceReceipt":source(),"selectedWays":[{"id":"5051212","version":26},{"id":"154573477","version":5}]});
    let (status, site) = invoke("osm-site-review", arg.to_string().as_bytes());
    assert_eq!(status, 0);
    assert_eq!(
        site[0]["selectedWays"][1]["heightStatus"]["kind"],
        "levels_only"
    );
    assert_eq!(site[0]["cadGeometryGenerated"], false);
    let mut stale = arg.clone();
    stale["selectedWays"][0]["version"] = json!(25);
    assert_eq!(invoke("osm-site-review", stale.to_string().as_bytes()).0, 2);
    let mut unexpected = arg.clone();
    unexpected["url"] = json!("https://example.invalid");
    assert_eq!(
        invoke("osm-site-review", unexpected.to_string().as_bytes()).0,
        2
    );
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_osm_site_review","arguments":arg}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tomoai_osm_site_review","arguments":stale}}),
    ];
    assert!(frames[2].to_string().len() < 65536);
    let data = frames.iter().map(|v| format!("{v}\n")).collect::<String>();
    let (code, out) = invoke("mcp", data.as_bytes());
    assert_eq!(code, 0);
    assert_eq!(out.len(), 3);
    assert_eq!(out[2]["error"]["code"], -32602);
    let response: Value =
        serde_json::from_str(out[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(response, site[0]);
}
