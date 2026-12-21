//! Isolated native IFC4 integration from the actual Rust contract.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf, process::Command};
use tomoai_core::{
    architectural_reference_box::{
        propose_architectural_reference_box, AssumedHeight, HeightBasis,
    },
    cad_diagnostic::CadDiagnosticEvidence,
    cad_reference::CadReferenceSelection,
    concept_export_plan::{plan_concept_export, ConceptExportFormat, ConceptExportScope},
};
const SOURCE: &[u8] = include_bytes!("../benchmarks/wish/public-cad-followup/house-plan.dxf");
const REPORT: &[u8] = include_bytes!("../benchmarks/wish/public-cad-followup/strict-inspect.json");
const SRC_SHA: &str = "ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815";
const RPT_SHA: &str = "94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239";
const CLI_SHA: &str = "10e0436833a99fc149a04059e7701a2afc6d3e7b1a6d5fe9944a41994fa1ea2a";
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
#[test]
#[ignore = "needs pinned actual native CLI and exclusive scratch directory"]
fn actual_cad_concept_ifc_roundtrip() {
    let cli = PathBuf::from(std::env::var("TOMOAI_NATIVE_CLI").unwrap())
        .canonicalize()
        .unwrap();
    assert_eq!(sha(&fs::read(&cli).unwrap()), CLI_SHA);
    assert_eq!(sha(SOURCE), SRC_SHA);
    assert_eq!(sha(REPORT), RPT_SHA);
    let dir = PathBuf::from(std::env::var("TOMOAI_CAD_IFC_ARTIFACT_DIR").unwrap());
    assert!(dir.is_absolute());
    fs::create_dir(&dir).unwrap();
    let evidence = CadDiagnosticEvidence {
        source_sha256: Some(SRC_SHA),
        report_sha256: Some(RPT_SHA),
        source_bytes: Some(SOURCE),
    };
    let keys = std::array::from_fn::<_, 4, _>(|fragment_index| CadReferenceSelection {
        source_ordinal: 1,
        fragment_index,
    });
    let height = AssumedHeight {
        height_mm: 3000,
        basis: HeightBasis::UserExplicitConceptual,
    };
    let proposal = propose_architectural_reference_box(REPORT, &evidence, &keys, &height).unwrap();
    let plan = plan_concept_export(
        REPORT,
        &evidence,
        &keys,
        &height,
        &proposal,
        ConceptExportScope::IsolatedConcept,
        ConceptExportFormat::Ifc4,
    )
    .unwrap();
    fs::write(dir.join("batch.json"), plan.batch_json().unwrap()).unwrap();
    fs::write(
        dir.join("concept.mapping.json"),
        plan.mapping_json().unwrap().unwrap(),
    )
    .unwrap();
    fs::write(
        dir.join("plan.provenance.json"),
        serde_json::to_vec(&plan.provenance()).unwrap(),
    )
    .unwrap();
    let run = |label: &str, args: &[&str]| {
        let o = Command::new(&cli)
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap();
        fs::write(dir.join(format!("{label}.stdout")), &o.stdout).unwrap();
        fs::write(dir.join(format!("{label}.stderr")), &o.stderr).unwrap();
        assert!(
            o.status.success(),
            "{label}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice::<Value>(&o.stdout).unwrap()
    };
    let created = run(
        "create",
        &[
            "kernel",
            "apply",
            "--commands",
            "batch.json",
            "--checkpoint-out",
            "concept.checkpoint.json",
        ],
    );
    assert_eq!(created["body_count"], 1);
    assert_eq!(created["revision"], 1);
    let c = fs::read(dir.join("concept.checkpoint.json")).unwrap();
    let export = run("export", &plan.argv());
    assert_eq!(export["ok"], true);
    let imported = run(
        "import",
        &[
            "ifc",
            "import",
            "concept.ifc",
            "--out",
            "import.bundle.json",
        ],
    );
    assert_eq!(imported["body_count"], 1);
    assert_eq!(imported["semantic_metadata_retained"], true);
    let body = imported["source_products"][0]["body_id"].as_str().unwrap();
    assert!(body.starts_with("ifc4:"));
    assert_ne!(body, plan.body_id());
    let extracted = run(
        "extract",
        &[
            "ifc",
            "checkpoint",
            "import.bundle.json",
            "--out",
            "readback.checkpoint.json",
        ],
    );
    assert_eq!(extracted["geometry_only_extraction"], true);
    let t = run(
        "takeoff",
        &[
            "takeoff",
            "readback.checkpoint.json",
            "--entity-id",
            body,
            "--require-complete",
        ],
    );
    assert_eq!(t["complete"], true);
    assert_eq!(t["rows"][0]["volume_m3"], 240.0);
    assert_eq!(t["rows"][0]["surface_area_m2"]["value"], 268.0);
    assert_eq!(t["rows"][0]["centroid_m"], json!([5., 4., 1.5]));
    run(
        "re-export",
        &[
            "ifc",
            "re-export",
            "import.bundle.json",
            "--out",
            "readback.ifc",
        ],
    );
    let old = fs::read(dir.join("concept.ifc")).unwrap();
    let refuse = Command::new(&cli)
        .current_dir(&dir)
        .args(plan.argv())
        .output()
        .unwrap();
    assert!(!refuse.status.success());
    assert_eq!(fs::read(dir.join("concept.ifc")).unwrap(), old);
    assert_eq!(fs::read(dir.join("concept.checkpoint.json")).unwrap(), c);
    fs::write(dir.join("no-clobber.stderr"), refuse.stderr).unwrap();
    let mut hashes = serde_json::Map::new();
    for name in [
        "batch.json",
        "concept.checkpoint.json",
        "concept.mapping.json",
        "concept.ifc",
        "plan.provenance.json",
        "import.bundle.json",
        "readback.checkpoint.json",
        "readback.ifc",
    ] {
        hashes.insert(name.into(), json!(sha(&fs::read(dir.join(name)).unwrap())));
    }
    let receipt = json!({"scope":"isolated concept, not source building BIM","height_test_assumption_mm":3000,"source_sha256":SRC_SHA,"diagnostic_sha256":RPT_SHA,"native_cli_sha256":CLI_SHA,"actual_export":true,"actual_import":true,"actual_readback_takeoff":true,"actual_reexport":true,"independent_verification":"separate IFC4 receipt required","source_body_id":plan.body_id(),"readback_body_id":body,"sha256":hashes});
    fs::write(
        dir.join("native.receipt.json"),
        serde_json::to_vec_pretty(&receipt).unwrap(),
    )
    .unwrap();
}
