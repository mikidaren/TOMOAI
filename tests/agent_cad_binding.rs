use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
use tomoai_core::{
    agent_cad_binding::inspect_bound_dxf,
    cad_diagnostic::{CadImportReadiness, CurveKind},
    types::ErrorCode,
};

const SOURCE_SHA: &str = "ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815";
const DIAGNOSTIC_SHA: &str = "94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239";

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("benchmarks/wish/public-cad-followup/house-plan.dxf")
}

fn native() -> (PathBuf, String) {
    (
        PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").expect("explicit native executable")),
        std::env::var("TOMOAI_NATIVE_CLI_SHA256").expect("explicit native SHA-256 pin"),
    )
}

struct Work(PathBuf);
impl Work {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "tomoai-agent-cad-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "requires TOMOAI_NATIVE_CLI and TOMOAI_NATIVE_CLI_SHA256 for the actual native command"]
fn native_exav_receipt_keeps_strict_refusal_and_never_claims_model() {
    let source = fixture();
    let before = fs::read(&source).unwrap();
    let (cli, pin) = native();
    let work = Work::new();
    let scratch = work.0.join("fresh");
    let binding = inspect_bound_dxf(&cli, &pin, &source, SOURCE_SHA, &scratch).unwrap();
    let v = binding.model_summary();

    assert_eq!(v.source_sha256, SOURCE_SHA);
    assert_eq!(v.source_bytes, 86_949);
    assert_eq!(v.diagnostic_sha256, DIAGNOSTIC_SHA);
    assert_eq!(v.native_cli_sha256, pin);
    assert_eq!(v.source_insunits, Some(4));
    assert_eq!(v.resolved_units, "Millimeters");
    assert_eq!(v.metres_per_source_unit, 0.001);
    assert_eq!(v.reachable_records, 278);
    assert_eq!(v.accepted_records, 195);
    assert_eq!(v.expanded_records, 16);
    assert_eq!(v.omitted_records, 67);
    assert_eq!(v.curve_fragments, 442);
    assert_eq!(v.curve_kinds[&CurveKind::Line], 438);
    assert_eq!(v.curve_kinds[&CurveKind::Circle], 3);
    assert_eq!(v.curve_kinds[&CurveKind::Ellipse], 1);
    assert_eq!(
        v.import_readiness,
        CadImportReadiness::OmittedReachableRecords
    );
    assert!(v.exact_native_inspection_performed);
    assert!(!v.strict_import_performed);
    assert!(!v.all_reachable_admitted);
    assert!(!v.native_geometry_imported);
    assert!(!v.vertical_dimensions_verified);
    assert!(!v.three_dimensional_model);
    assert!(!v.execution_authorized);
    assert_eq!(
        binding.require_build_admission().unwrap_err().code,
        ErrorCode::Unsupported
    );

    let summary = serde_json::to_string(v).unwrap();
    assert!(summary.len() < 1800);
    assert!(!summary.contains("house-plan"));
    assert!(!summary.contains("source_records"));
    assert!(!summary.contains("occurrence_path"));

    let forbidden_output = work.0.join("strict-output.json");
    let strict = Command::new(&cli)
        .args(["kernel", "dxf-import-exact"])
        .arg(&source)
        .args(["--units", "declared", "--checkpoint-out"])
        .arg(&forbidden_output)
        .output()
        .unwrap();
    assert!(!strict.status.success());
    assert!(String::from_utf8_lossy(&strict.stderr).contains("omitted 67 reachable source records"));
    assert!(!forbidden_output.exists());
    assert!(!scratch.exists(), "private exact-byte copy cleaned up");
    assert_eq!(fs::read(&source).unwrap(), before);
}

#[test]
fn source_mismatch_rejects_before_executable_or_scratch_access() {
    let work = Work::new();
    let path = work.0.join("scratch");
    let wrong = "0".repeat(64);
    let error = inspect_bound_dxf(
        &work.0.join("no-executable"),
        &wrong,
        &fixture(),
        &wrong,
        &path,
    )
    .err()
    .expect("selected DXF pin mismatch");
    assert_eq!(error.code, ErrorCode::Stale);
    assert!(!path.exists());
}

#[test]
#[ignore = "requires TOMOAI_NATIVE_CLI and TOMOAI_NATIVE_CLI_SHA256 for the actual native command"]
fn native_pin_and_scratch_collisions_fail_without_overwriting() {
    let (cli, pin) = native();
    let work = Work::new();
    let path = work.0.join("scratch");
    let wrong = "0".repeat(64);
    let error = inspect_bound_dxf(&cli, &wrong, &fixture(), SOURCE_SHA, &path)
        .err()
        .expect("native pin mismatch");
    assert_eq!(error.code, ErrorCode::IncompatibleHost);
    assert!(!path.exists());

    fs::create_dir(&path).unwrap();
    let old = path.join("source.dxf");
    fs::write(&old, b"pre-existing-sentinel").unwrap();
    let error = inspect_bound_dxf(&cli, &pin, &fixture(), SOURCE_SHA, &path)
        .err()
        .expect("scratch reuse rejected");
    assert_eq!(error.code, ErrorCode::InvalidIntent);
    assert_eq!(fs::read(old).unwrap(), b"pre-existing-sentinel");
}

#[test]
#[ignore = "requires TOMOAI_NATIVE_CLI and TOMOAI_NATIVE_CLI_SHA256 for the actual native command"]
fn actual_agent_cad_cli_exposes_summary_only() {
    let work = Work::new();
    let scratch = work.0.join("cli-scratch");
    let source = fixture();
    let (cli, pin) = native();
    let result = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .args(["agent-inspect-cad", "--native-cli"])
        .arg(&cli)
        .args(["--native-sha256", &pin, "--source"])
        .arg(&source)
        .args(["--source-sha256", SOURCE_SHA, "--scratch"])
        .arg(&scratch)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "stdout: {}",
        String::from_utf8_lossy(&result.stdout)
    );
    let v: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(v["schema"], "tomoai.agent-cad-diagnostic/1");
    assert_eq!(v["diagnosticSha256"], DIAGNOSTIC_SHA);
    assert_eq!(v["importReadiness"], "omitted_reachable_records");
    assert_eq!(v["omittedRecords"], 67);
    assert_eq!(v["executionAuthorized"], false);
    assert_eq!(v["strictImportPerformed"], false);
    assert_eq!(v["threeDimensionalModel"], false);
    assert!(!String::from_utf8_lossy(&result.stdout).contains("house-plan.dxf"));
    assert!(!scratch.exists());
}

#[test]
#[ignore = "requires TOMOAI_NATIVE_CLI and TOMOAI_NATIVE_CLI_SHA256 for the actual native command"]
fn even_complete_curve_diagnostic_is_not_strict_import_or_3d_authority() {
    use sha2::{Digest, Sha256};

    let work = Work::new();
    let source = work.0.join("line.dxf");
    let data = b"0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n1000\n20\n2000\n30\n3000\n11\n4000\n21\n5000\n31\n6000\n0\nENDSEC\n0\nEOF\n";
    fs::write(&source, data).unwrap();
    let source_pin: String = Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let (cli, pin) = native();
    let b = inspect_bound_dxf(&cli, &pin, &source, &source_pin, &work.0.join("fresh")).unwrap();
    let s = b.model_summary();
    assert!(s.all_reachable_admitted);
    assert_eq!(s.curve_fragments, 1);
    assert_eq!(
        s.import_readiness,
        CadImportReadiness::CandidateRequiresActualImport
    );
    assert!(!s.strict_import_performed);
    assert!(!s.execution_authorized);
    assert_eq!(
        b.require_build_admission().unwrap_err().code,
        ErrorCode::Unsupported
    );
}
