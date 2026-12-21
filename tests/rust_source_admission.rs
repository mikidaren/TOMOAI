//! Independent source/diagnostic accounting gates; no CAD or actual host writes.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tomoai_core::{
    cad_diagnostic::{
        assess_cad_diagnostic, CadDiagnosticEvidence, CadDiagnosticResult, CadImportReadiness,
        CadSourceBinding, CurveKind,
    },
    osm_inventory::{inventory_osm, ElementKind},
    source_receipt::{
        parse_source_receipt, verify_supplied_bytes, AcquisitionReceipt, ByteCheck, Retention,
        RightsStatement, SourceLocation, SourceReceipt, SOURCE_RECEIPT_SCHEMA,
    },
};
const OSM: &[u8] = include_bytes!("../benchmarks/wish/real-site-marseille/buildings-subset.osm");
const DXF: &[u8] = include_bytes!("../benchmarks/wish/public-cad-followup/house-plan.dxf");
const DXF_INSPECT: &str =
    include_str!("../benchmarks/wish/public-cad-followup/strict-inspect.json");
const DXF_SHA: &str = "ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815";
const INSPECT_SHA: &str = "94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239";
const OSM_SHA: &str = "de92a3d663553a61c3eca8e5a2473f4b1fffc76ad674e3fe8a1c3d912c4131ba";
#[test]
fn actual_osm_subset_inventory_matches_independent_xml() {
    let r = inventory_osm(OSM).unwrap();
    assert_eq!(r.osm_version, "0.6");
    assert_eq!(
        (
            r.counts.nodes,
            r.counts.ways,
            r.counts.relations,
            r.counts.versions_missing
        ),
        (273, 32, 1, 0)
    );
    assert_eq!(
        (
            r.counts.building_tagged,
            r.counts.building_part_tagged,
            r.counts.candidate_records,
            r.counts.candidate_nodes,
            r.counts.candidate_ways,
            r.counts.candidate_relations
        ),
        (32, 0, 32, 0, 31, 1)
    );
    assert_eq!(
        (
            r.counts.height_tag_present,
            r.counts.levels_tag_present,
            r.counts.height_and_levels_present,
            r.counts.neither_height_nor_levels
        ),
        (1, 2, 0, 29)
    );
    assert!(
        !r.complete_aoi_verified
            && !r.relation_geometry_reconstructed
            && !r.height_semantics_verified
            && !r.cad_geometry_generated
    );
    assert_eq!(r.building_records.len(), 32);
    let height: Vec<_> = r
        .building_records
        .iter()
        .filter_map(|x| x.height.as_ref().map(|v| (&*x.id, &**v)))
        .collect();
    assert_eq!(height, vec![("5051212", "56")]);
    let mut levels: Vec<_> = r
        .building_records
        .iter()
        .filter_map(|x| x.levels.as_ref().map(|v| (&*x.id, &**v)))
        .collect();
    levels.sort();
    assert_eq!(levels, vec![("154572507", "1"), ("154573477", "5")]);
    let b = r
        .building_records
        .iter()
        .find(|x| x.id == "5051212")
        .unwrap();
    assert_eq!(b.kind, ElementKind::Way);
    assert_eq!(b.version, Some(26));
    assert_eq!(b.layer.as_deref(), Some("1"));
    assert_eq!(b.closed_by_first_last_node_id, Some(true));
    assert_eq!(b.node_refs.len(), 36);
    assert_eq!(b.node_refs.first().unwrap(), "33955459");
    assert_eq!(b.node_refs.first(), b.node_refs.last());
    assert_eq!(b.missing_direct_references, 0);
    let d: Value = serde_json::from_str(include_str!(
        "../benchmarks/wish/real-site-marseille/projected-main-ring.json"
    ))
    .unwrap();
    let orig: Vec<_> = d["vertices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["node_id"].as_str().unwrap())
        .collect();
    assert_eq!(&b.node_refs[..35], orig.as_slice());
    let rel = r
        .building_records
        .iter()
        .find(|x| x.id == "18259739")
        .unwrap();
    assert_eq!(rel.kind, ElementKind::Relation);
    assert_eq!(rel.version, Some(4));
    assert_eq!(rel.members.len(), 2);
    assert_eq!(rel.members[0].kind, ElementKind::Way);
    assert_eq!(rel.members[0].id, "1331659732");
    assert_eq!(rel.members[0].role, "inner");
    assert_eq!(rel.members[1].id, "154572335");
    assert_eq!(rel.members[1].role, "outer");
    assert_eq!(rel.missing_direct_references, 1);
    assert_eq!(r.missing_references.len(), 1);
    let miss = &r.missing_references[0];
    assert_eq!(miss.owner_kind, ElementKind::Relation);
    assert_eq!(miss.owner_id, "18259739");
    assert_eq!(miss.index_zero_based, 0);
    assert_eq!(miss.expected_kind, ElementKind::Way);
    assert_eq!(miss.referenced_id, "1331659732");
}
#[test]
fn invalid_osm_input_does_not_become_complete_inventory() {
    let malformed:[&[u8];5]=[b"<osm version='0.6'><node id='1' lat='0' lon='0'/>",b"<osm version='0.6'><node id='1' lat='0' lon='0'/><node id='1' lat='1' lon='1'/></osm>",b"<osm version='0.6'><node id='1' lat='91' lon='0'/></osm>",b"<!DOCTYPE osm><osm version='0.6'/>",b"<osm version='0.6'><way id='3'><tag k='height' v='1'/><tag k='height' v='2'/></way></osm>"];
    for x in malformed {
        assert!(inventory_osm(x).is_err());
    }
    assert!(inventory_osm(&vec![b' '; 2 * 1024 * 1024 + 1]).is_err());
    let missing = inventory_osm(
        b"<osm version='0.6'><way id='3'><nd ref='7'/><tag k='building' v='yes'/></way></osm>",
    )
    .unwrap();
    assert_eq!(missing.missing_references.len(), 1);
    assert_eq!(missing.missing_references[0].referenced_id, "7");
    assert!(!missing.complete_aoi_verified && !missing.cad_geometry_generated);
}
#[test]
fn actual_cad_inspection_matches_independent_source_audit() {
    let e = CadDiagnosticEvidence {
        source_sha256: Some(DXF_SHA),
        report_sha256: Some(INSPECT_SHA),
        source_bytes: Some(DXF),
    };
    let CadDiagnosticResult::Report { summary: s } =
        assess_cad_diagnostic(DXF_INSPECT.as_bytes(), Some(&e)).unwrap()
    else {
        panic!("original real report")
    };
    assert_eq!(
        s.identity.source_binding,
        CadSourceBinding::ReceiptDigestsMatch
    );
    assert_eq!(s.identity.actual_report_sha256, INSPECT_SHA);
    assert_eq!(s.identity.actual_source_sha256.as_deref(), Some(DXF_SHA));
    assert_eq!(s.identity.report_digest_matches_receipt, Some(true));
    assert_eq!(s.identity.source_digest_matches_receipt, Some(true));
    assert_eq!(DXF.len(), 86949);
    assert_eq!(
        (s.reachable_records, s.root_records, s.nested_records),
        (278, 198, 80)
    );
    assert_eq!(
        (s.accepted_records, s.expanded_records, s.omitted_records),
        (195, 16, 67)
    );
    assert_eq!((s.root_omitted_records, s.nested_omitted_records), (65, 2));
    assert_eq!(s.curve_fragments, 442);
    assert_eq!(
        s.curve_kinds,
        BTreeMap::from([
            (CurveKind::Line, 438),
            (CurveKind::Ellipse, 1),
            (CurveKind::Circle, 3)
        ])
    );
    assert_eq!(
        (
            s.source_insunits,
            s.resolved_units.as_str(),
            s.metres_per_source_unit
        ),
        (Some(4), "Millimeters", 0.001)
    );
    let mut omitted = BTreeMap::new();
    for g in &s.omissions {
        *omitted.entry(g.source_kind.as_str()).or_insert(0) += g.count;
        assert_eq!(g.count, g.source_ordinals.len());
        assert_eq!(g.count, g.root_count + g.nested_count);
    }
    assert_eq!(
        omitted,
        BTreeMap::from([
            ("INSERT", 15),
            ("ATTRIB", 15),
            ("SEQEND", 15),
            ("LEADER", 1),
            ("TEXT", 4),
            ("MTEXT", 6),
            ("DIMENSION", 10),
            ("SOLID", 1)
        ])
    );
    assert_eq!(s.session_unsupported_curves, 1);
    assert!(!s.all_reachable_admitted && !s.native_geometry_imported && !s.three_dimensional_model);
    assert_eq!(
        s.import_readiness,
        CadImportReadiness::OmittedReachableRecords
    );
    let CadDiagnosticResult::Report { summary: u } =
        assess_cad_diagnostic(DXF_INSPECT.as_bytes(), None).unwrap()
    else {
        panic!("report with no supplied identity")
    };
    assert_eq!(u.identity.source_binding, CadSourceBinding::DeclaredOnly);
    assert!(!u.native_geometry_imported && !u.three_dimensional_model);
}
#[test]
fn cad_diagnostic_digests_and_accounting_tampering_reject() {
    let e = CadDiagnosticEvidence {
        source_sha256: Some(DXF_SHA),
        report_sha256: Some(INSPECT_SHA),
        source_bytes: Some(DXF),
    };
    let mut raw = DXF.to_vec();
    raw[0] ^= 1;
    let bad = CadDiagnosticEvidence {
        source_bytes: Some(&raw),
        ..e
    };
    assert!(assess_cad_diagnostic(DXF_INSPECT.as_bytes(), Some(&bad)).is_err());
    let mut changed = DXF_INSPECT.as_bytes().to_vec();
    changed.push(b' ');
    assert!(assess_cad_diagnostic(&changed, Some(&e)).is_err());
    let base: Value = serde_json::from_str(DXF_INSPECT).unwrap();
    let mutate = |kind: u8| {
        let mut v = base.clone();
        match kind {
            0 => v["report"]["complete"] = json!(true),
            1 => v["report"]["source_records"][0]["ordinal"] = json!(2),
            2 => {
                let first = v["report"]["curves"][0].clone();
                v["report"]["curves"].as_array_mut().unwrap().push(first);
            }
            3 => v["report"]["curves"][0]["source_record"] = json!(99999),
            4 => {
                let omitted = v["report"]["source_records"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|r| r["disposition"] == "omitted")
                    .unwrap();
                omitted["accepted_segments"] = json!(1);
            }
            5 => {
                v["report"]["curves"].as_array_mut().unwrap().remove(0);
            }
            6 => v["report"]["metres_per_source_unit"] = json!(1.0),
            7 => v["report"]["source_insunits"] = json!(6),
            8 => v["native_checkpoint_imported"] = json!(true),
            9 => {
                let nested = v["report"]["source_records"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|r| !r["occurrence_path"].as_array().unwrap().is_empty())
                    .unwrap();
                nested["occurrence_path"] = json!([1]);
            }
            _ => unreachable!(),
        }
        v
    };
    for n in 0..10 {
        let v = mutate(n);
        assert!(
            assess_cad_diagnostic(v.to_string().as_bytes(), None).is_err(),
            "mutated accounting {n}"
        );
    }
    let dup = DXF_INSPECT.replacen(
        "\"inspection_only\": true",
        "\"inspection_only\": true, \"inspection_only\": true",
        1,
    );
    assert_ne!(dup, DXF_INSPECT);
    assert!(assess_cad_diagnostic(dup.as_bytes(), None).is_err());
}
#[test]
fn actual_source_digest_only_not_authentication() {
    for (raw, sha, media) in [
        (OSM, OSM_SHA, "application/xml"),
        (DXF, DXF_SHA, "application/dxf"),
    ] {
        let r = SourceReceipt {
            schema: SOURCE_RECEIPT_SCHEMA.into(),
            source_id: "fixture".into(),
            publisher: "declared publisher".into(),
            title: "public fixture".into(),
            source: SourceLocation::HostLocalRef {
                reference: "fixture-artifact".into(),
            },
            acquisition: AcquisitionReceipt::Bytes {
                acquired_utc: "2026-12-21".into(),
                media_type: media.into(),
                bytes: raw.len() as u64,
                sha256: sha.into(),
                retention: Retention::AvailableForLocalRecheck,
            },
            rights: RightsStatement::Unknown,
            claims: vec![],
        };
        let r = parse_source_receipt(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(
            verify_supplied_bytes(&r, None).unwrap(),
            ByteCheck::DeclaredOnly
        );
        assert_eq!(
            verify_supplied_bytes(&r, Some(raw)).unwrap(),
            ByteCheck::ByteIdentityMatches
        );
        let mut modified = raw.to_vec();
        modified[0] ^= 1;
        assert!(verify_supplied_bytes(&r, Some(&modified)).is_err());
    }
}
