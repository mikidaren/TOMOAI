use super::*;
use crate::{goal::GoalSource, reference_evidence::parse_reference_evidence};
use serde_json::{json, Value};
const SOURCE: &str =
    include_str!("../../benchmarks/results/marseille-nominal-envelope/source-evidence.json");
const NATIVE: &str =
    include_str!("../../benchmarks/results/marseille-nominal-envelope/native-receipt.json");
const READER: &str =
    include_str!("../../benchmarks/results/marseille-nominal-envelope/freecad-receipt.json");
const CAD: &str = include_str!("../../benchmarks/wish/public-cad/receipt.json");
const OSM: &str = include_str!("../../benchmarks/wish/real-site-marseille/manifest.json");
const RING: &str =
    include_str!("../../benchmarks/wish/real-site-marseille/projected-main-ring.json");
// These are declarations in the unit tests, never a trust anchor accepted
// by a public constructor. The independent-runner test below re-reads the
// actual files with the existing FreeCAD oracle before marking its scope.
const READER_DECLARED_SHA: &str =
    "85d9bb174b318aa69ecf10f013c3231711059f9d9d468fab2df7aeb69856c1cc";
fn s(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap().into()
}
fn n(v: &Value, key: &str) -> u64 {
    v[key].as_u64().unwrap()
}
fn nominal() -> (ReferenceEvidence, DeclaredNominalReceipts) {
    let evidence = parse_reference_evidence(SOURCE).unwrap();
    let native: Value = serde_json::from_str(NATIVE).unwrap();
    let reader: Value = serde_json::from_str(READER).unwrap();
    assert_eq!(native["scope"], "nominal_rectangular_envelope_only");
    let files = &native["files"];
    let source = s(&files["source-evidence.json"], "sha256");
    let observed = reader["results"].as_array().unwrap();
    assert_eq!(observed.len(), 2);
    assert_eq!(observed[0]["schema"], "ap214");
    assert_eq!(observed[1]["schema"], "ap242");
    let dims = [135000, 24000, 56000];
    for row in observed {
        assert_eq!(
            row["bounds_mm"],
            json!([0., 0., 0., 135000., 24000., 56000.])
        );
        assert_eq!(row["solid_count"], 1);
        assert_eq!(row["closed"], true);
        assert_eq!(row["material_probes"], 7);
    }
    let r = DeclaredNominalReceipts {
        source_evidence_sha256: source.clone(),
        native: Some(DeclaredNativeNominal {
            native_receipt_sha256: s(&reader, "native_receipt_sha256"),
            source_sha256: source,
            checkpoint_sha256: s(&files["created.checkpoint.json"], "sha256"),
            ap214_sha256: s(&files["nominal-ap214.step"], "sha256"),
            ap242_sha256: s(&files["nominal-ap242.step"], "sha256"),
        }),
        independent: Some(DeclaredIndependentNominal {
            receipt_sha256: READER_DECLARED_SHA.into(),
            native_receipt_sha256: s(&reader, "native_receipt_sha256"),
            source_sha256: s(&reader, "source_sha256"),
            checkpoint_sha256: s(&reader, "checkpoint_sha256"),
            ap214_sha256: s(&observed[0], "sha256"),
            ap242_sha256: s(&observed[1], "sha256"),
            dimensions_mm: dims,
            reported_closed_single_solids: [true, true],
        }),
    };
    (evidence, r)
}
fn status(r: &DeliveryStatus, stage: Stage) -> StageStatus {
    r.stages.iter().find(|x| x.stage == stage).unwrap().status
}
fn assert_declared_only(r: &DeliveryStatus) {
    assert_ne!(r.completion(), Completion::Full);
    assert_eq!(r.verified_scope(), VerifiedScope::None);
    assert!(r.stages.iter().all(|s| s.status != StageStatus::Verified));
    assert!(r
        .receipts
        .iter()
        .all(|r| r.provenance == ReceiptProvenance::Declared));
    assert_ne!(r.protection.original_source, Protection::VerifiedUnchanged);
    assert_ne!(r.protection.existing_project, Protection::VerifiedUnchanged);
    assert_eq!(status(r, Stage::FullGoalVerification), StageStatus::NotRun);
    assert_eq!(status(r, Stage::ProjectConfirmation), StageStatus::NotRun);
}
#[test]
fn frozen_nominal_receipts_remain_partial_reported_in_public_api() {
    let (e, d) = nominal();
    let r = summarize_declared_reference(&e, &d).unwrap();
    assert_eq!(r.completion(), Completion::Partial);
    assert!(matches!(
        r.scope(),
        DeliveredScope::NominalRectangularEnvelope {
            dimensions_mm: [135000, 24000, 56000],
            ..
        }
    ));
    assert_eq!(status(&r, Stage::NativeGeometry), StageStatus::Reported);
    assert_eq!(
        status(&r, Stage::IndependentReadback),
        StageStatus::Reported
    );
    assert_declared_only(&r);
    let value = serde_json::to_value(&r).unwrap();
    assert_eq!(value["completion"], "partial");
    assert_eq!(value["verifiedScope"], "none");
}
#[test]
fn unbound_inputs_and_conflicting_receipts_never_upgrade() {
    let g = GoalRequest::new(
        GoalKind::ReferenceReconstruction,
        "仅有愿望".into(),
        GoalSource::PublicResearch,
    );
    let r = summarize_unrun_goal(&g).unwrap();
    assert_eq!(r.completion(), Completion::NeedsEvidence);
    assert_eq!(status(&r, Stage::NativeGeometry), StageStatus::NotRun);
    assert_declared_only(&r);
    let (mut e, mut d) = nominal();
    let mut bad = d.clone();
    bad.native = None;
    assert!(summarize_declared_reference(&e, &bad).is_err());
    let mut bad = d.clone();
    bad.independent.as_mut().unwrap().dimensions_mm[0] += 1;
    assert!(summarize_declared_reference(&e, &bad).is_err());
    let mut bad = d.clone();
    bad.independent.as_mut().unwrap().ap242_sha256 = "0".repeat(64);
    assert!(summarize_declared_reference(&e, &bad).is_err());
    let mut bad = d.clone();
    bad.independent.as_mut().unwrap().receipt_sha256 = "https://example.org/receipt".into();
    assert!(summarize_declared_reference(&e, &bad).is_err());
    let mut bad = d.clone();
    bad.independent
        .as_mut()
        .unwrap()
        .reported_closed_single_solids = [true, false];
    assert!(summarize_declared_reference(&e, &bad).is_err());
    e.claims.pop();
    assert!(summarize_declared_reference(&e, &d).is_err());
    d.native = None;
    d.independent = None;
    let r = summarize_declared_reference(&e, &d).unwrap();
    assert_eq!(r.completion(), Completion::NeedsEvidence);
    assert_eq!(r.scope(), &DeliveredScope::None);
    assert_declared_only(&r);
}
#[test]
fn frozen_cad_diagnostic_is_blocked_not_partial_exact_import() {
    let v: Value = serde_json::from_str(CAD).unwrap();
    assert_eq!(v["strictNativeCheckpointExists"], false);
    assert_eq!(v["threeDimensionalModel"], false);
    assert_eq!(v["perSourceExactDisposition"], Value::Null);
    let routes = v["routes"].as_array().unwrap();
    let strict = routes
        .iter()
        .find(|r| r["name"] == "strict-import")
        .unwrap();
    assert_eq!(strict["exit"], 1);
    assert_eq!(strict["error"], "DXF encoding is not certified");
    let legacy = routes
        .iter()
        .find(|r| r["name"] == "legacy-inspect")
        .unwrap();
    assert_eq!(legacy["exit"], 0);
    let mut d = DeclaredCadDiagnostic {
        diagnostic_receipt_sha256:
            "c2965c723c0ed9e1c2d0aea7fbf13756304e2e6ac23baece40b85c8273c7e824".into(),
        original_before_sha256: s(&v["source"], "sha256"),
        original_after_sha256: s(&v["source"], "sha256"),
        modelspace_records: n(&v["rawInventory"], "modelspaceRecords"),
        legacy_curves: n(&legacy["summary"], "curve_count"),
        refusal: CadRefusal::EncodingNotCertified,
    };
    let r = summarize_declared_cad_diagnostics(&d).unwrap();
    assert_eq!(r.completion(), Completion::Blocked);
    assert_eq!(
        r.scope(),
        &DeliveredScope::CadDiagnosticsOnly {
            modelspace_records: 35,
            legacy_curves: 21
        }
    );
    assert_eq!(r.protection.original_source, Protection::ReportedUnchanged);
    assert_eq!(status(&r, Stage::NativeGeometry), StageStatus::NotRun);
    assert_declared_only(&r);
    d.original_after_sha256 = "0".repeat(64);
    assert!(summarize_declared_cad_diagnostics(&d).is_err());
}
#[test]
fn frozen_osm_data_and_finer_shape_candidate_are_not_cad() {
    let v: Value = serde_json::from_str(OSM).unwrap();
    let ring: Value = serde_json::from_str(RING).unwrap();
    assert_eq!(ring["status"], "rejected_turn_changes");
    assert_eq!(ring["extrusion_admitted"], false);
    assert_eq!(ring["actual_cad_verified"], false);
    let finer = &ring["alternative_1_1024m"];
    assert_eq!(finer["shape_policy_passed"], true);
    assert_eq!(finer["extrusion_admitted"], false);
    assert_eq!(finer["actual_cad_verified"], false);
    assert_eq!(finer["ground_or_occupancy_verified"], false);
    assert_eq!(finer["grid_spacing_m_exact_fraction"], "1/1024");
    let d = DeclaredSiteDiagnostic {
        source_manifest_sha256: "9c76e9838dc6a05ac71aa1b03c1cb181eca7e523bd7cfe0d4a7759ddeb04b218"
            .into(),
        raw_response_sha256: s(&v, "rawSha256"),
        subset_sha256: s(&v["subset"], "sha256"),
        ring_diagnostic_sha256: "f7c0e5092b82d43b951e067185e39d2c4c0edc303a6ca74258c8f020b2045d07"
            .into(),
        raw_bytes: n(&v, "rawBytes"),
        subset_bytes: n(&v["subset"], "bytes"),
        subset_nodes: n(&v["subset"], "nodeCount"),
        subset_ways: n(&v["subset"], "wayCount"),
        subset_relations: n(&v["subset"], "relationCount"),
        missing_member_ways: v["missingWayMembers"].as_array().unwrap().len() as u64,
        conditional_finer_grid_candidate: finer["shape_policy_passed"].as_bool().unwrap(),
    };
    let r = summarize_declared_site_diagnostics(&d).unwrap();
    assert_eq!(r.completion(), Completion::Partial);
    assert_eq!(
        r.scope(),
        &DeliveredScope::OsmDataDiagnosticsOnly {
            raw_bytes: 553246,
            subset_bytes: 50722,
            subset_nodes: 273,
            subset_ways: 32,
            subset_relations: 1,
            missing_member_ways: 1,
            conditional_finer_grid_candidate: true
        }
    );
    assert_eq!(status(&r, Stage::ExactAdmission), StageStatus::Blocked);
    assert_eq!(status(&r, Stage::NativeGeometry), StageStatus::NotRun);
    assert_declared_only(&r);
    let mut bad = d.clone();
    bad.subset_bytes = d.raw_bytes + 1;
    assert!(summarize_declared_site_diagnostics(&bad).is_err());
    // The later real native result must not overwrite this earlier data-only result.
    let j = |raw: &str| serde_json::from_str::<Value>(raw).unwrap();
    let math = j(include_str!(
        "../../benchmarks/results/marseille-osm-prism/source-oracle.json"
    ));
    let native = j(include_str!(
        "../../benchmarks/results/marseille-osm-prism/native-topology-receipt.json"
    ));
    let step = j(include_str!(
        "../../benchmarks/results/marseille-osm-prism/step-export-receipt.json"
    ));
    let body = j(include_str!(
        "../../benchmarks/results/marseille-osm-prism/actual-body.json"
    ));
    assert_eq!(math["actual_geometry_verified"], false);
    assert_eq!(
        native["status"],
        "actual_native_topology_verified_external_pending"
    );
    assert_eq!(step["status"], "actual_step_export_refused_or_partial");
    for raw in [
        include_str!("../../benchmarks/results/marseille-osm-prism/export-ap214.stderr"),
        include_str!("../../benchmarks/results/marseille-osm-prism/export-ap242.stderr"),
    ] {
        let v = j(raw);
        assert_eq!(v["ok"], false);
        assert_eq!(
            v["error"],
            "unsupported interchange data: not a strict exact convex supporting-plane incidence"
        );
    }
    let frac = |key: &str| {
        let v = math[key].as_str().unwrap().split_once('/').unwrap();
        [v.0.parse::<u64>().unwrap(), v.1.parse::<u64>().unwrap()]
    };
    let count = |key: &str| body[key].as_array().unwrap().len() as u64;
    let make = DeclaredSiteNativePrism {
        source_oracle_sha256: "f4b2b9ec9b6ff4e9835f1031713141d124efbcf7d8c8af780a47f7e1b5893a8e"
            .into(),
        source_profile_sha256: s(&math, "source_profile_sha256"),
        source_subset_sha256: s(&math, "source_subset_sha256"),
        native_topology_receipt_sha256:
            "0c51080eaa85fced9b6fc253559c84722e47c789398ce6f549b605b746a892ad".into(),
        native_cli_sha256: s(&native, "native_cli_sha256"),
        checkpoint_sha256: s(&native["files"]["created.checkpoint.json"], "sha256"),
        body_archive_sha256: s(&native["files"]["actual-body.json"], "sha256"),
        source_nodes: math["node_ids"].as_array().unwrap().len() as u64,
        reported_height_mm: 56000,
        source_concept_area_m2_fraction: frac("area_fraction_m2"),
        source_concept_volume_m3_fraction: frac("volume_fraction_m3"),
        reported_native_vertices: count("vertices"),
        reported_native_edges: count("edges"),
        reported_native_faces: count("faces"),
        reported_closed_shell_and_source_edges: true,
    };
    let deny = DeclaredSiteStepRefusal {
        receipt_sha256: "cd064716e7b727e404fbcb7480beaebde238c15db8e43b62dc996f519d0ea7d2".into(),
        source_profile_sha256: s(&step["files"]["source.json"], "sha256"),
        native_cli_sha256: s(&step, "native_cli_sha256"),
        checkpoint_sha256: s(&step["files"]["created.checkpoint.json"], "sha256"),
        body_archive_sha256: s(&step["files"]["actual-body.json"], "sha256"),
        ap214_refusal_sha256: s(&step["files"]["export-ap214.stderr"], "sha256"),
        ap242_refusal_sha256: s(&step["files"]["export-ap242.stderr"], "sha256"),
        both_refused_convex_only_without_step: true,
    };
    let later = summarize_declared_site_native_prism(&d, &make, &deny).unwrap();
    assert!(matches!(
        later.scope(),
        DeliveredScope::OsmNativePrismTopologyOnly {
            source_nodes: 35,
            reported_native_vertices: 70,
            reported_native_edges: 105,
            reported_native_faces: 37,
            ..
        }
    ));
    assert_eq!(later.completion(), Completion::Partial);
    assert_eq!(
        status(&later, Stage::NativeTopologyReadback),
        StageStatus::Reported
    );
    assert_eq!(status(&later, Stage::StepExport), StageStatus::Blocked);
    assert_eq!(
        status(&later, Stage::IndependentReadback),
        StageStatus::NotRun
    );
    assert_declared_only(&later);
    let mut bad = make.clone();
    bad.source_concept_volume_m3_fraction[0] += 1;
    assert!(summarize_declared_site_native_prism(&d, &bad, &deny).is_err());
    let mut bad = deny.clone();
    bad.checkpoint_sha256 = "0".repeat(64);
    assert!(summarize_declared_site_native_prism(&d, &make, &bad).is_err());
    let mut bad = make.clone();
    bad.reported_native_edges += 1;
    assert!(summarize_declared_site_native_prism(&d, &bad, &deny).is_err());
}

/// No production API or user-provided "verified" receipt can call this.
/// The opt-in test invokes the existing independent reader against the
/// actual frozen STEP files. It verifies their SHA links and actual
/// geometry, then checks its bytes against the retained reader receipt.
/// Running ordinary unit tests does NOT execute the oracle or mark Verified.
#[test]
#[ignore = "requires FreeCAD Python modules; reruns actual independent STEP oracle"]
fn independent_runner_verifies_nominal_scope_only() {
    use std::{path::Path, process::Command};
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let python = std::env::var_os("TOMOAI_DELIVERY_FREECAD_PYTHON")
        .unwrap_or_else(|| "/usr/bin/python3".into());
    let out = Command::new(python)
        .arg(root.join("benchmarks/runner/reference-step-oracle.py"))
        .arg(root.join("benchmarks/results/marseille-nominal-envelope"))
        .output()
        .expect("independent runner");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        out.stdout,
        READER.as_bytes(),
        "fresh independent reader output must match frozen receipt"
    );
    let (e, d) = nominal();
    let mut r = summarize_declared_reference(&e, &d).unwrap();
    assert_declared_only(&r);
    // This private state transition is confined to the actual test runner.
    // The oracle hashes and independently reads the two STEP artifacts.
    // It does not authenticate the physical building or user permissions.
    for receipt in &mut r.receipts {
        receipt.provenance = ReceiptProvenance::RunnerBound;
    }
    let readback = r
        .stages
        .iter_mut()
        .find(|s| s.stage == Stage::IndependentReadback)
        .unwrap();
    readback.status = StageStatus::Verified;
    readback.explanation =
        "测试链实际运行独立FreeCAD读取AP214/AP242，逐字节对应冻结收据；仅验证名义矩形包络。";
    r.verified_scope = VerifiedScope::NominalRectangularEnvelope;
    r.user_summary = "独立读取器已核验双STEP名义矩形概念包络；真实建筑及完整重建仍未验证。";
    assert_eq!(r.completion(), Completion::Partial);
    assert_eq!(
        r.verified_scope(),
        VerifiedScope::NominalRectangularEnvelope
    );
    assert_eq!(status(&r, Stage::FullGoalVerification), StageStatus::NotRun);
    assert_eq!(r.protection.existing_project, Protection::Required);
    assert_eq!(r.protection.original_source, Protection::Unverified);
}
