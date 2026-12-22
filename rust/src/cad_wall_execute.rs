//! Trusted local execution of a source-pinned CAD wall recipe.
//! Stage privately, then publish exactly one immutable, no-clobber envelope
//! only after a separate cold exact admission proof.
#[path = "cad_wall_thickness_successor.rs"]
mod thickness_successor;
pub use thickness_successor::execute_thickness_successor;

use crate::{
    cad_wall_draft,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const MAX_CHECKPOINT: usize = 8 * 1024 * 1024;
const MAX_BLUEPRINT: usize = 1024 * 1024;
const MAX_ENVELOPE: usize = 19 * 1024 * 1024;
static SEQ: AtomicU64 = AtomicU64::new(0);

fn fail(s: &'static str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}

fn sha(raw: &[u8]) -> String {
    Sha256::digest(raw)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn canonical(v: &Value) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| fail("could not encode bound CAD wall execution record"))
}

fn read_text(path: &Path, cap: usize) -> Result<String> {
    let file = File::open(path).map_err(|_| fail("isolated CAD wall artifact unavailable"))?;
    let m = file
        .metadata()
        .map_err(|_| fail("unreadable isolated CAD wall metadata"))?;
    if !m.is_file() || m.len() > cap as u64 || m.len() == 0 {
        return Err(fail("empty or out-of-budget isolated CAD wall artifact"));
    }
    let mut b = Vec::new();
    file.take(cap as u64 + 1)
        .read_to_end(&mut b)
        .map_err(|_| fail("could not cold read isolated CAD wall artifact"))?;
    if b.len() > cap {
        return Err(fail("isolated CAD wall artifact size changed"));
    }
    String::from_utf8(b).map_err(|_| fail("isolated CAD wall artifact must be UTF-8"))
}

struct Stage(PathBuf);
impl Stage {
    fn new(parent: &Path) -> Result<Self> {
        for _ in 0..16 {
            let i = SEQ.fetch_add(1, Ordering::Relaxed);
            let p = parent.join(format!(".tomoai-cad-wall-{}-{i}", std::process::id()));
            let mut d = DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                d.mode(0o700);
            }
            match d.create(&p) {
                Ok(()) => return Ok(Self(p)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                _ => return Err(fail("cannot reserve isolated CAD wall staging directory")),
            }
        }
        Err(fail(
            "cannot reserve a fresh isolated CAD wall staging directory",
        ))
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Host-local only. Both input paths and both pins are selected by the local
/// caller. The only supplied JSON is the *P20 request*, not a candidate,
/// witness, recipe, native receipt or previous checkpoint.
pub fn execute_pinned(
    native_cli: &Path,
    native_pin: &str,
    source: &Path,
    source_pin: &str,
    destination: &Path,
    confirmed_isolated: bool,
    request: &[u8],
) -> Result<Value> {
    if !confirmed_isolated {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "explicit isolated CAD wall execution confirmation required",
        ));
    }
    if !destination.is_absolute() || !native_cli.is_absolute() || !source.is_absolute() {
        return Err(fail(
            "absolute native, source and new local output paths required",
        ));
    }
    let name = destination
        .file_name()
        .ok_or_else(|| fail("isolated CAD wall output file name required"))?;
    let parent = destination
        .parent()
        .ok_or_else(|| fail("isolated CAD wall output parent required"))?
        .canonicalize()
        .map_err(|_| fail("isolated CAD wall output directory unavailable"))?;
    if !parent.is_dir() {
        return Err(fail("isolated CAD wall output parent is not a directory"));
    }
    let destination = parent.join(name);
    match fs::symlink_metadata(&destination) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        _ => return Err(fail("isolated CAD wall output must not already exist")),
    }
    let stage = Stage::new(&parent)?;
    let candidate = cad_wall_draft::prepare_pinned(
        native_cli,
        native_pin,
        source,
        source_pin,
        &stage.0.join("source-review"),
        true,
        request,
    )?;
    let plan = &candidate["blueprint_plan"];
    let plan_sha = sha(&canonical(plan)?);
    if candidate["binding"]["candidate_plan_sha256"] != plan_sha
        || candidate["binding"]["source_sha256"] != source_pin
        || candidate["binding"]["native_cli_sha256"] != native_pin
        || candidate["execution_authorized"] != false
        || candidate["project_write_authorized"] != false
    {
        return Err(fail("recomputed CAD wall recipe lost its source binding"));
    }
    let native_dir = stage.0.join("native");
    let binding = json!({"kind":"host_local_source_bound_cad_wall",
        "source_binding":candidate["binding"], "recipe_sha256":plan_sha});
    let run = crate::reference_runner::run_agent_draft(
        plan,
        &binding,
        native_cli,
        native_pin,
        &native_dir,
    )?;
    let cp = read_text(&native_dir.join("master.checkpoint.json"), MAX_CHECKPOINT)?;
    let graph = read_text(&native_dir.join("editable.blueprint.json"), MAX_BLUEPRINT)?;
    let checkpoint_sha = sha(cp.as_bytes());
    let graph_sha = sha(graph.as_bytes());
    if run["schema"] != "tomoai.agent-isolated-draft/1"
        || run["state"] != "native_wall_blueprint_verified"
        || run["binding"] != binding
        || run["checkpoint_sha256"] != checkpoint_sha
        || run["verified_wall_count"] != 3
        || run["actual_geometry_generated"] != true
        || run["project_write_authorized"] != false
        || graph.as_bytes() != canonical(&plan["graph"])?.as_slice()
    {
        return Err(fail(
            "same-run native CAD wall evidence disagrees with its recipe",
        ));
    }

    // The legacy runner's topology/bounds preflight is not an exact contact
    // certificate. This second cold gate is the only publication authority.
    let proof = verify_portal(cp.as_bytes(), &candidate)?;
    if proof["state"] != "cold_exact_three_piece_verified"
        || proof["checkpoint_sha256"] != checkpoint_sha
    {
        return Err(fail(
            "exact CAD portal proof does not bind the cold checkpoint",
        ));
    }

    let receipt = json!({
        "schema":"tomoai.cad-wall-isolated-execution/1",
        "state":"cold_exact_three_piece_verified",
        "source_binding":candidate["binding"],
        "source_original_thickness_mm":candidate["source_original_thickness_mm"],
        "source_wall_band_witness":candidate["wall_band_witness"],
        "candidate_envelope_sha256":sha(&canonical(&candidate)?),
        "host_request_bytes_sha256":sha(request),
        "recipe_sha256":plan_sha, "editable_blueprint_sha256":graph_sha,
        "native_checkpoint_sha256":checkpoint_sha, "native_proof":proof,
        "independent_closed_body_count":3,"fused_body":false,
        "project_write_authorized":false,"existing_project_written":false,
        "survey_verified":false,"structural_safety_assessed":false,
        "associative_update_verified":false
    });
    let artifact = canonical(&json!({"schema":"tomoai.cad-wall-isolated-archive/1",
        "receipt":receipt, "editable_blueprint_json":graph, "native_checkpoint_json":cp}))?;
    if artifact.len() > MAX_ENVELOPE {
        return Err(fail("isolated CAD wall archive budget exceeded"));
    }
    let tmp = stage.0.join("publish.json");
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options
        .open(&tmp)
        .map_err(|_| fail("cannot create isolated CAD wall publication file"))?;
    f.write_all(&artifact)
        .and_then(|()| f.sync_all())
        .map_err(|_| fail("cannot stage the complete isolated CAD wall archive"))?;
    drop(f);
    fs::hard_link(tmp, destination)
        .map_err(|_| fail("no-clobber isolated CAD wall publication failed"))?;
    Ok(receipt)
}

fn verify_portal(checkpoint: &[u8], candidate: &Value) -> Result<Value> {
    crate::analytic_native_runner::verify_portal_geometry(checkpoint, candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_and_existing_output_refuse_before_local_reads() {
        let parent = fs::canonicalize(std::env::temp_dir()).unwrap();
        let d = Stage::new(&parent).unwrap();
        let missing = d.0.join("never-read-untrusted-cad-input");
        let e = execute_pinned(&missing, "", &missing, "", &missing, false, b"{}").unwrap_err();
        assert_eq!(e.code, ErrorCode::WriteNotAuthorized);

        let out = d.0.join("existing.json");
        fs::write(&out, b"do-not-clobber").unwrap();
        let e = execute_pinned(&missing, "", &missing, "", &out, true, b"{}").unwrap_err();
        assert!(e.message.contains("must not already exist"));
        assert_eq!(fs::read(&out).unwrap(), b"do-not-clobber");
        assert_eq!(fs::read_dir(&d.0).unwrap().count(), 1);
    }
}
