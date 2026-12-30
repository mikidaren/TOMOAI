//! Host-only binding of a selected DXF to an actual native exact diagnostic.
//! A diagnostic (even a complete one) grants neither strict import nor 3D build.
use crate::{
    cad_diagnostic::{
        assess_cad_diagnostic, CadDiagnosticEvidence, CadDiagnosticResult, CadImportReadiness,
        CadSourceBinding, CurveKind,
    },
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const MAX_DXF_BYTES: usize = 16 * 1024 * 1024;
const MAX_REPORT_BYTES: usize = 32 * 1024 * 1024;
const MAX_CLI_BYTES: u64 = 256 * 1024 * 1024;
const NATIVE_TIMEOUT: Duration = Duration::from_secs(20);

fn err(code: ErrorCode, message: &'static str) -> Fault {
    Fault::new(code, message)
}

fn bad(message: &'static str) -> Fault {
    err(ErrorCode::InvalidIntent, message)
}

fn hex_sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn is_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn read_source(path: &Path) -> Result<Vec<u8>> {
    let m = fs::symlink_metadata(path).map_err(|_| bad("selected DXF does not exist"))?;
    if !m.is_file() {
        return Err(bad("selected DXF must be a regular non-symlink file"));
    }
    if m.len() == 0 || m.len() > MAX_DXF_BYTES as u64 {
        return Err(err(
            ErrorCode::LimitExceeded,
            "selected DXF outside byte budget",
        ));
    }
    let file = File::open(path).map_err(|_| bad("cannot open selected DXF"))?;
    let mut out = Vec::new();
    file.take(MAX_DXF_BYTES as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|_| bad("cannot read selected DXF"))?;
    if out.len() > MAX_DXF_BYTES {
        return Err(err(
            ErrorCode::LimitExceeded,
            "selected DXF outside byte budget",
        ));
    }
    if out.len() as u64 != m.len() {
        return Err(err(ErrorCode::Stale, "selected DXF changed during reading"));
    }
    Ok(out)
}

fn pin_cli(path: &Path, expected: &str) -> Result<()> {
    let mut f = File::open(path).map_err(|_| bad("pinned native CLI not available"))?;
    let m = f
        .metadata()
        .map_err(|_| bad("cannot stat pinned native CLI"))?;
    if !m.is_file() || m.len() == 0 || m.len() > MAX_CLI_BYTES {
        return Err(bad("pinned native CLI outside file budget"));
    }
    let mut h = Sha256::new();
    let bytes = std::io::copy(&mut (&mut f).take(MAX_CLI_BYTES + 1), &mut HashSink(&mut h))
        .map_err(|_| bad("cannot hash pinned native CLI"))?;
    let actual: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if bytes != m.len() || actual != expected {
        return Err(err(
            ErrorCode::IncompatibleHost,
            "native CLI SHA-256 pin mismatch",
        ));
    }
    Ok(())
}

struct HashSink<'a>(&'a mut Sha256);
impl Write for HashSink<'_> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0.update(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Scratch<'a>(&'a Path);
impl Drop for Scratch<'_> {
    fn drop(&mut self) {
        // No recursive deletion and no paths furnished by CAD content.
        for leaf in ["source.dxf", "review.json", "cold.json"] {
            let _ = fs::remove_file(self.0.join(leaf));
        }
        let _ = fs::remove_dir(self.0);
    }
}

fn create_scratch(path: &Path) -> Result<Scratch<'_>> {
    let mut b = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(path)
        .map_err(|_| bad("new isolated CAD inspection directory required"))?;
    Ok(Scratch(path))
}

fn native_inspect(cli: &Path, input: &Path, scratch: &Path) -> Result<Vec<u8>> {
    native_stdout(
        cli,
        scratch,
        &[
            OsStr::new("kernel"),
            OsStr::new("dxf-inspect-exact"),
            input.as_os_str(),
            OsStr::new("--units"),
            OsStr::new("declared"),
        ],
        MAX_REPORT_BYTES,
    )
}

pub(crate) fn native_stdout(
    cli: &Path,
    scratch: &Path,
    fixed_args: &[&OsStr],
    cap: usize,
) -> Result<Vec<u8>> {
    native_stdout_with_timeout(cli, scratch, fixed_args, cap, NATIVE_TIMEOUT)
}
// Source diagnostics may cross the user-facing receipt boundary. Only expose
// fixed messages already defined by the native DXF source API; never relay a
// free-form tool error, path, drawing text or command line.
fn native_source_command(fixed_args: &[&OsStr]) -> bool {
    fixed_args.first().and_then(|s| s.to_str()) == Some("kernel")
        && matches!(
            fixed_args.get(1).and_then(|s| s.to_str()),
            Some(
                "dxf-inspect-exact"
                    | "dxf-prepare-source-pages"
                    | "dxf-label-locators"
                    | "dxf-building-evidence"
            )
        )
}
fn native_inspection_refusal(fixed_args: &[&OsStr], output: &[u8]) -> Fault {
    if native_source_command(fixed_args) {
        if let Ok(v) = crate::request::strict_json_bounded(output, 4096) {
            if v["ok"] == false {
                match v["error"].as_str() {
                    Some("DXF encoding is not certified") => {
                        return err(ErrorCode::Unsupported, "DXF encoding is not certified");
                    }
                    Some("DXF profile exceeds record or byte budget") => {
                        return err(
                            ErrorCode::LimitExceeded,
                            "DXF profile exceeds record or byte budget",
                        );
                    }
                    Some("missing or unitless DXF $INSUNITS; provide explicit physical units") => {
                        return bad(
                            "missing or unitless DXF $INSUNITS; provide explicit physical units",
                        );
                    }
                    _ => {}
                }
            }
        }
    }
    err(
        ErrorCode::Unsupported,
        "native exact DXF inspection refused",
    )
}

/// Same bounded native transport, with a caller-selected local preparation
/// deadline. Large one-pass pages use a separate wall-clock allowance.
pub(crate) fn native_stdout_with_timeout(
    cli: &Path,
    scratch: &Path,
    fixed_args: &[&OsStr],
    cap: usize,
    timeout: Duration,
) -> Result<Vec<u8>> {
    let deadline = Instant::now() + timeout;
    let capture_source_error = native_source_command(fixed_args);
    let mut child = Command::new(cli)
        .args(fixed_args)
        .current_dir(scratch)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(if capture_source_error {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()
        .map_err(|_| {
            err(
                ErrorCode::Unknown,
                "pinned native CAD inspection could not start",
            )
        })?;
    // Native source refusals are emitted on stderr by the real CLI. Retain
    // only a bounded prefix, then drain the remaining stream so the pipe
    // cannot block the child. Never relay free-form stderr.
    let source_error_rx = if let Some(mut stderr) = child.stderr.take() {
        let (tx, rx) = mpsc::sync_channel(1);
        if thread::Builder::new()
            .name("cad-inspect-stderr".into())
            .spawn(move || {
                let mut out = Vec::new();
                let res = (&mut stderr)
                    .take(4097)
                    .read_to_end(&mut out)
                    .and_then(|_| std::io::copy(&mut stderr, &mut std::io::sink()));
                let _ = tx.send(res.map(|_| out));
            })
            .is_err()
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(err(
                ErrorCode::Unknown,
                "native CAD inspection reader could not start",
            ));
        }
        Some(rx)
    } else {
        None
    };
    let stdout = child.stdout.take().expect("stdout explicitly piped");
    let (tx, rx) = mpsc::sync_channel(1);
    if thread::Builder::new()
        .name("cad-inspect-stdout".into())
        .spawn(move || {
            let mut out = Vec::new();
            let res = stdout.take(cap as u64 + 1).read_to_end(&mut out);
            let _ = tx.send(res.map(|_| out));
        })
        .is_err()
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(err(
            ErrorCode::Unknown,
            "native CAD inspection reader could not start",
        ));
    }
    let received = rx.recv_timeout(deadline.saturating_duration_since(Instant::now()));
    let out = match received {
        Ok(Ok(out)) if out.len() <= cap => out,
        failure => {
            let (code, message) = match &failure {
                Ok(Ok(_)) => (
                    ErrorCode::LimitExceeded,
                    "native CAD inspection exceeds report budget",
                ),
                Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    (ErrorCode::Unknown, "could not read native CAD inspection")
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    (ErrorCode::LimitExceeded, "native CAD inspection timeout")
                }
            };
            let _ = child.kill();
            let _ = child.wait();
            return Err(err(code, message));
        }
    };
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() && Instant::now() <= deadline => return Ok(out),
            Ok(Some(status)) if status.success() => {
                return Err(err(
                    ErrorCode::LimitExceeded,
                    "native CAD inspection timeout",
                ));
            }
            Ok(Some(_)) => {
                let error_output = source_error_rx.as_ref().and_then(|rx| {
                    rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                        .ok()
                        .and_then(std::result::Result::ok)
                });
                return Err(native_inspection_refusal(
                    fixed_args,
                    if out.is_empty() {
                        error_output.as_deref().unwrap_or(&out)
                    } else {
                        &out
                    },
                ));
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            res => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(if res.is_err() {
                    err(
                        ErrorCode::Unknown,
                        "native CAD inspection status unavailable",
                    )
                } else {
                    err(ErrorCode::LimitExceeded, "native CAD inspection timeout")
                });
            }
        }
    }
}

#[cfg(test)]
mod native_source_refusal_tests {
    use super::*;

    #[test]
    fn native_source_refusal_keeps_known_safe_diagnostic() {
        let args = [OsStr::new("kernel"), OsStr::new("dxf-prepare-source-pages")];
        let fault = native_inspection_refusal(
            &args,
            br#"{"ok":false,"error":"DXF encoding is not certified"}"#,
        );
        assert_eq!(
            fault,
            Fault::new(ErrorCode::Unsupported, "DXF encoding is not certified")
        );
        let fault = native_inspection_refusal(
            &args,
            br#"{"ok":false,"error":"DXF profile exceeds record or byte budget"}"#,
        );
        assert_eq!(fault.code, ErrorCode::LimitExceeded);
    }

    #[test]
    fn native_source_refusal_does_not_forward_untrusted_details() {
        let args = [OsStr::new("kernel"), OsStr::new("dxf-prepare-source-pages")];
        let generic = Fault::new(
            ErrorCode::Unsupported,
            "native exact DXF inspection refused",
        );
        for output in [
            br#"{"ok":false,"error":"DXF encoding is not certified in /private/file.dxf"}"#
                .as_slice(),
            br#"{"ok":true,"error":"DXF encoding is not certified"}"#.as_slice(),
            br#"{"ok":false,"error":"DXF encoding is not certified","error":"private"}"#.as_slice(),
            b"private context".as_slice(),
        ] {
            assert_eq!(native_inspection_refusal(&args, output), generic);
        }
        let other = [OsStr::new("kernel"), OsStr::new("apply")];
        assert_eq!(
            native_inspection_refusal(
                &other,
                br#"{"ok":false,"error":"DXF encoding is not certified"}"#,
            ),
            generic
        );
    }
}

/// Narrow model-facing projection. It omits paths, layers/handles, coordinates,
/// CAD text, omitted-record messages and all source/report bytes.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCadSummary {
    pub schema: &'static str,
    pub source_sha256: String,
    pub diagnostic_sha256: String,
    pub native_cli_sha256: String,
    pub source_bytes: usize,
    pub source_insunits: Option<i32>,
    pub resolved_units: String,
    pub metres_per_source_unit: f64,
    pub reachable_records: usize,
    pub accepted_records: usize,
    pub expanded_records: usize,
    pub omitted_records: usize,
    pub curve_fragments: usize,
    pub curve_kinds: BTreeMap<CurveKind, usize>,
    pub all_reachable_admitted: bool,
    pub import_readiness: CadImportReadiness,
    pub exact_native_inspection_performed: bool,
    pub strict_import_performed: bool,
    pub vertical_dimensions_verified: bool,
    pub native_geometry_imported: bool,
    pub three_dimensional_model: bool,
    pub execution_authorized: bool,
}

/// Opaque output from the local pinned carrier, not deserializable from JSON.
pub struct AgentCadBinding {
    summary: AgentCadSummary,
}

impl AgentCadBinding {
    pub fn model_summary(&self) -> &AgentCadSummary {
        &self.summary
    }

    pub fn require_build_admission(&self) -> Result<()> {
        let message = match self.summary.import_readiness {
            CadImportReadiness::OmittedReachableRecords => {
                "strict CAD import is blocked by omitted reachable source records"
            }
            CadImportReadiness::NoCurves => "native CAD inspection found no curves to admit",
            CadImportReadiness::UnsupportedSessionCurve => {
                "native CAD inspection contains unsupported session curves"
            }
            CadImportReadiness::CandidateRequiresActualImport => {
                "CAD diagnostic requires actual strict import and independent 3D evidence before building"
            }
        };
        Err(err(ErrorCode::Unsupported, message))
    }
}

/// The paths and pins come only from the trusted local host. The inspect-only
/// subprocess sees a byte-exact copy in a new local directory, not a model
/// path, destination, unit override or previously serialized diagnostic.
/// The host must supply its own isolated scratch parent and trusted executable.
pub fn inspect_bound_dxf(
    native_cli: &Path,
    native_cli_sha256: &str,
    source: &Path,
    expected_source_sha256: &str,
    fresh_scratch: &Path,
) -> Result<AgentCadBinding> {
    if !native_cli.is_absolute()
        || !source.is_absolute()
        || !fresh_scratch.is_absolute()
        || !is_digest(native_cli_sha256)
        || !is_digest(expected_source_sha256)
        || !source
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("dxf"))
    {
        return Err(bad(
            "absolute host-selected DXF, native binary and fresh scratch with SHA-256 pins required",
        ));
    }
    let raw = read_source(source)?;
    let source_sha = hex_sha(&raw);
    if source_sha != expected_source_sha256 {
        return Err(err(ErrorCode::Stale, "selected DXF SHA-256 pin mismatch"));
    }
    let cli = fs::canonicalize(native_cli).map_err(|_| bad("pinned native CLI not available"))?;
    pin_cli(&cli, native_cli_sha256)?;
    let _scratch = create_scratch(fresh_scratch)?;
    let input = fresh_scratch.join("source.dxf");
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&input)
            .map_err(|_| bad("cannot create isolated DXF snapshot"))?;
        f.write_all(&raw)
            .map_err(|_| bad("cannot write isolated DXF snapshot"))?;
        f.sync_all()
            .map_err(|_| bad("cannot seal isolated DXF snapshot"))?;
    }

    let report = native_inspect(&cli, &input, fresh_scratch)?;
    pin_cli(&cli, native_cli_sha256)?;
    if read_source(&input)? != raw || read_source(source)? != raw {
        return Err(err(
            ErrorCode::Stale,
            "DXF original or isolated snapshot changed",
        ));
    }
    let report_sha = hex_sha(&report);
    let evidence = CadDiagnosticEvidence {
        source_sha256: Some(&source_sha),
        report_sha256: Some(&report_sha),
        source_bytes: Some(&raw),
    };
    let CadDiagnosticResult::Report { summary: d } =
        assess_cad_diagnostic(&report, Some(&evidence))?
    else {
        return Err(err(
            ErrorCode::Unsupported,
            "native exact DXF inspection did not admit a diagnostic report",
        ));
    };
    if d.identity.source_binding != CadSourceBinding::ReceiptDigestsMatch
        || d.source_insunits.is_none()
    {
        return Err(bad(
            "DXF diagnostic is not bound to declared units and the selected source",
        ));
    }
    Ok(AgentCadBinding {
        summary: AgentCadSummary {
            schema: "tomoai.agent-cad-diagnostic/1",
            source_sha256: source_sha,
            diagnostic_sha256: report_sha,
            native_cli_sha256: native_cli_sha256.into(),
            source_bytes: raw.len(),
            source_insunits: d.source_insunits,
            resolved_units: d.resolved_units,
            metres_per_source_unit: d.metres_per_source_unit,
            reachable_records: d.reachable_records,
            accepted_records: d.accepted_records,
            expanded_records: d.expanded_records,
            omitted_records: d.omitted_records,
            curve_fragments: d.curve_fragments,
            curve_kinds: d.curve_kinds,
            all_reachable_admitted: d.all_reachable_admitted,
            import_readiness: d.import_readiness,
            exact_native_inspection_performed: true,
            strict_import_performed: false,
            vertical_dimensions_verified: false,
            native_geometry_imported: false,
            three_dimensional_model: false,
            execution_authorized: false,
        },
    })
}

const ATTRIBUTED_SOURCE_CAP: usize = 2 * 1024 * 1024;
const ATTRIBUTED_WIRE_CAP: usize = 8 * 1024 * 1024;

/// Only safe aggregate evidence leaves the host. This is never a commit grant.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCadReviewSummary {
    pub schema: &'static str,
    pub source_sha256: String,
    pub native_cli_sha256: String,
    pub inspection_sha256: String,
    pub exact_report_sha256: String,
    pub source_audit_sha256: String,
    pub bundle_sha256: String,
    pub context_sha256: String,
    pub source_insunits: i64,
    pub metres_per_source_unit: f64,
    pub native_curves: usize,
    pub native_arcs: usize,
    pub omitted_source_records: usize,
    pub omitted_session_segments: usize,
    pub cold_revision: u64,
    pub review_candidate_only: bool,
    pub complete_drawing: bool,
    pub strict_import_performed: bool,
    pub vertical_dimensions_verified: bool,
    pub three_dimensional_model: bool,
    pub project_write_authorized: bool,
    pub project_committed: bool,
    pub independent_native_report_and_archive_match: bool,
}

fn write_snapshot(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| bad("cannot create private CAD review artifact"))?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|_| bad("cannot seal private CAD review artifact"))
}

fn bounded_artifact(path: &Path, cap: usize) -> Result<Vec<u8>> {
    let m = fs::symlink_metadata(path).map_err(|_| bad("missing native CAD review artifact"))?;
    if !m.is_file() || m.len() == 0 || m.len() > cap as u64 {
        return Err(bad("native CAD review artifact type or size not certified"));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| bad("cannot open native CAD review artifact"))?
        .take(cap as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| bad("cannot read native CAD review artifact"))?;
    if bytes.len() as u64 != m.len() || bytes.len() > cap {
        return Err(err(ErrorCode::Stale, "native CAD review artifact changed"));
    }
    Ok(bytes)
}

/// Trusted local host API; approval must result from a local user interaction,
/// not a model-generated value or a persisted receipt. Paths never come from CAD
/// data, prompts or MCP. Two producer calls and one separate cold context query.
pub fn prepare_bound_dxf_review(
    native_cli: &Path,
    native_pin: &str,
    source: &Path,
    source_pin: &str,
    fresh_scratch: &Path,
    locally_approved: bool,
) -> Result<AgentCadReviewSummary> {
    prepare_bound_dxf_review_inner(
        native_cli,
        native_pin,
        source,
        source_pin,
        fresh_scratch,
        locally_approved,
    )
    .map(|(summary, _)| summary)
}

/// Explicit local-only 2D selection against a freshly rebound review.
pub fn prepare_bound_dxf_wall_band(
    native_cli: &Path,
    native_pin: &str,
    source: &Path,
    source_pin: &str,
    fresh_scratch: &Path,
    locally_approved: bool,
    pick: &crate::cad_wall_band::WallBandPick,
) -> Result<crate::cad_wall_band::WallBandWitness> {
    let (_, review) = prepare_bound_dxf_review_inner(
        native_cli,
        native_pin,
        source,
        source_pin,
        fresh_scratch,
        locally_approved,
    )?;
    crate::cad_wall_band::derive(&review, pick)
}

/// Search only the freshly pinned and reconciled local review.
pub fn prepare_bound_dxf_wall_search(
    native_cli: &Path,
    native_pin: &str,
    source: &Path,
    source_pin: &str,
    fresh_scratch: &Path,
    locally_approved: bool,
) -> Result<crate::cad_wall_band::WallSearchReport> {
    let (_, review) = prepare_bound_dxf_review_inner(
        native_cli,
        native_pin,
        source,
        source_pin,
        fresh_scratch,
        locally_approved,
    )?;
    crate::cad_wall_band::search(&review)
}

/// Look for source-bound window-like plan symbols in the freshly bound local review.
pub fn prepare_bound_dxf_window_search(
    native_cli: &Path,
    native_pin: &str,
    source: &Path,
    source_pin: &str,
    fresh_scratch: &Path,
    locally_approved: bool,
) -> Result<crate::cad_wall_band::WindowSearchReport> {
    let (_, review) = prepare_bound_dxf_review_inner(
        native_cli,
        native_pin,
        source,
        source_pin,
        fresh_scratch,
        locally_approved,
    )?;
    crate::cad_wall_band::windows(&review)
}

fn prepare_bound_dxf_review_inner(
    native_cli: &Path,
    native_pin: &str,
    source: &Path,
    source_pin: &str,
    fresh_scratch: &Path,
    locally_approved: bool,
) -> Result<(
    AgentCadReviewSummary,
    crate::cad_reviewed_evidence::BoundAttributedReview,
)> {
    if !locally_approved {
        return Err(err(
            ErrorCode::Unsupported,
            "explicit local CAD review approval required",
        ));
    }
    if !native_cli.is_absolute()
        || !source.is_absolute()
        || !fresh_scratch.is_absolute()
        || !is_digest(native_pin)
        || !is_digest(source_pin)
        || !source
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("dxf"))
    {
        return Err(bad(
            "absolute host-selected DXF, native binary, fresh scratch and SHA-256 pins required",
        ));
    }
    let raw = bounded_artifact(source, ATTRIBUTED_SOURCE_CAP)?;
    if hex_sha(&raw) != source_pin {
        return Err(err(ErrorCode::Stale, "selected DXF SHA-256 pin mismatch"));
    }
    let cli = fs::canonicalize(native_cli).map_err(|_| bad("pinned native CLI not available"))?;
    pin_cli(&cli, native_pin)?;
    let _scratch = create_scratch(fresh_scratch)?;
    let input = fresh_scratch.join("source.dxf");
    let bundle_path = fresh_scratch.join("review.json");
    let cold_path = fresh_scratch.join("cold.json");
    write_snapshot(&input, &raw)?;
    let pinned_call = |args: &[&OsStr]| -> Result<Vec<u8>> {
        pin_cli(&cli, native_pin)?;
        if bounded_artifact(&input, ATTRIBUTED_SOURCE_CAP)? != raw
            || bounded_artifact(source, ATTRIBUTED_SOURCE_CAP)? != raw
        {
            return Err(err(
                ErrorCode::Stale,
                "DXF original or isolated snapshot changed",
            ));
        }
        let out = native_stdout(&cli, fresh_scratch, args, ATTRIBUTED_WIRE_CAP)?;
        pin_cli(&cli, native_pin)?;
        if bounded_artifact(&input, ATTRIBUTED_SOURCE_CAP)? != raw
            || bounded_artifact(source, ATTRIBUTED_SOURCE_CAP)? != raw
        {
            return Err(err(
                ErrorCode::Stale,
                "DXF original or isolated snapshot changed",
            ));
        }
        Ok(out)
    };
    let inspection = pinned_call(&[
        OsStr::new("kernel"),
        OsStr::new("dxf-inspect-attributed-review"),
        input.as_os_str(),
        OsStr::new("--units"),
        OsStr::new("declared"),
    ])?;
    let prepared = pinned_call(&[
        OsStr::new("kernel"),
        OsStr::new("dxf-prepare-attributed-review"),
        input.as_os_str(),
        OsStr::new("--units"),
        OsStr::new("declared"),
        OsStr::new("--out"),
        bundle_path.as_os_str(),
    ])?;
    let bundle = bounded_artifact(&bundle_path, ATTRIBUTED_WIRE_CAP)?;
    let v = crate::cad_reviewed_evidence::bind_attributed_review(
        &raw,
        source_pin,
        &inspection,
        &bundle,
    )?;
    let receipt = crate::request::strict_json_bounded(&prepared, ATTRIBUTED_WIRE_CAP)
        .map_err(|_| bad("invalid native prepare receipt"))?;
    let b = &v.binding;
    if receipt["schema"] != "tomo.dxf-attributed-review/1"
        || receipt["ok"] != true
        || receipt["complete_drawing"] != false
        || receipt["project_committed"] != false
        || receipt["review_candidate_only"] != true
        || receipt["user_confirmation_required"] != true
        || receipt["revision"] != 1
        || receipt["admitted_segments"].as_u64() != Some(b.admitted.len() as u64)
        || receipt["omitted_source_records"].as_u64() != Some(b.omitted_source_records as u64)
        || receipt["omitted_session_segments"].as_u64() != Some(b.omitted_session_segments as u64)
    {
        return Err(bad(
            "native prepare receipt disagrees with reviewed curve ledger",
        ));
    }
    write_snapshot(&cold_path, v.checkpoint.as_bytes())?;
    let context = pinned_call(&[
        OsStr::new("kernel"),
        OsStr::new("context"),
        cold_path.as_os_str(),
        OsStr::new("--expect-revision"),
        OsStr::new("1"),
    ])?;
    if bounded_artifact(&cold_path, ATTRIBUTED_WIRE_CAP)? != v.checkpoint.as_bytes() {
        return Err(err(ErrorCode::Stale, "isolated CAD checkpoint changed"));
    }
    let ctx = crate::request::strict_json_bounded(&context, ATTRIBUTED_WIRE_CAP)
        .map_err(|_| bad("invalid native cold context"))?;
    if ctx["schema"] != "tomo.host-context/1"
        || ctx["scope"] != "explicit_kernel_query"
        || ctx["revision"] != 1
        || ctx["geometry_units"] != "m"
        || ctx["authoring_authorized"] != false
        || !ctx["document_incarnation"].is_null()
        || ctx["active_kernel_entity_count"].as_u64() != Some(b.admitted.len() as u64)
    {
        return Err(bad(
            "cold native CAD context disagrees with reviewed curve ledger",
        ));
    }
    let summary = AgentCadReviewSummary {
        schema: "tomoai.agent-cad-review/1",
        source_sha256: b.source_sha256.clone(),
        native_cli_sha256: native_pin.into(),
        inspection_sha256: v.inspection_sha256.clone(),
        exact_report_sha256: b.exact_report_sha256.clone(),
        source_audit_sha256: b.source_audit_sha256.clone(),
        bundle_sha256: b.bundle_sha256.clone(),
        context_sha256: hex_sha(&context),
        source_insunits: v
            .source_insunits
            .ok_or_else(|| bad("native CAD review lacks declared units"))?,
        metres_per_source_unit: v.metres_per_source_unit,
        native_curves: b.admitted.len(),
        native_arcs: v.arc_count,
        omitted_source_records: b.omitted_source_records,
        omitted_session_segments: b.omitted_session_segments,
        cold_revision: 1,
        review_candidate_only: true,
        complete_drawing: false,
        strict_import_performed: false,
        vertical_dimensions_verified: false,
        three_dimensional_model: false,
        project_write_authorized: false,
        project_committed: false,
        independent_native_report_and_archive_match: true,
    };
    Ok((summary, v))
}
