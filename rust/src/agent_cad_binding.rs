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
        let _ = fs::remove_file(self.0.join("source.dxf"));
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
    let deadline = Instant::now() + NATIVE_TIMEOUT;
    let mut child = Command::new(cli)
        .args(["kernel", "dxf-inspect-exact"])
        .arg(input)
        .args(["--units", "declared"])
        .current_dir(scratch)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| {
            err(
                ErrorCode::Unknown,
                "pinned native CAD inspection could not start",
            )
        })?;
    let stdout = child.stdout.take().expect("stdout explicitly piped");
    let (tx, rx) = mpsc::sync_channel(1);
    if thread::Builder::new()
        .name("cad-inspect-stdout".into())
        .spawn(move || {
            let mut out = Vec::new();
            let res = stdout
                .take(MAX_REPORT_BYTES as u64 + 1)
                .read_to_end(&mut out);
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
        Ok(Ok(out)) if out.len() <= MAX_REPORT_BYTES => out,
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
                return Err(err(
                    ErrorCode::Unsupported,
                    "native exact DXF inspection refused",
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
