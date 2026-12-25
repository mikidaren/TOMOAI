//! Host-only native preview following a verified isolated document.
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};
use tomoai_core::{
    native_preview_capture::{capture_local_preview, MAX_NATIVE_RENDER_OCCURRENCES},
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
const RECEIPT_CAP: usize = 4 * 1024 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::Stale, s)
}
fn disk_receipt(p: &Path) -> Result<Value> {
    let m = fs::symlink_metadata(p).map_err(|_| bad("native receipt unavailable"))?;
    if !m.is_file()
        || m.len() == 0
        || m.len() > RECEIPT_CAP as u64
        || fs::canonicalize(p).ok().as_deref() != Some(p)
    {
        return Err(bad("native receipt path or size"));
    }
    let mut b = Vec::new();
    File::open(p)
        .and_then(|f| f.take(RECEIPT_CAP as u64 + 1).read_to_end(&mut b))
        .map_err(|_| bad("native receipt read"))?;
    if b.len() as u64 != m.len() {
        return Err(bad("native receipt changed"));
    }
    strict_json_bounded(&b, RECEIPT_CAP).map_err(|_| bad("invalid native receipt"))
}
fn capture(result: &Value, root: &Path, native: &Path, pin: &str, out: &Path) -> Result<Value> {
    let top = &result["native_draft"];
    if fs::canonicalize(root).ok().as_deref() != Some(root)
        || !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir())
    {
        return Err(bad("native draft root unavailable"));
    }
    let (leaf, docroot) = match top["schema"].as_str() {
        Some("tomoai.agent-isolated-draft/1") => {
            if disk_receipt(&root.join("agent-draft-result.json"))? != *top {
                return Err(bad("direct receipt mismatch"));
            }
            (top, root.to_path_buf())
        }
        Some("tomoai.parametric-building-isolated-result/1") => {
            if top["native_cli_sha256"] != pin
                || disk_receipt(&root.join("result.json"))? != *top
                || disk_receipt(&root.join("native/agent-draft-result.json"))?
                    != top["native_result"]
            {
                return Err(bad("parametric receipt mismatch"));
            }
            (&top["native_result"], root.join("native"))
        }
        _ => return Err(bad("unsupported native receipt")),
    };
    let d = &leaf["native_document"];
    if leaf["schema"] != "tomoai.agent-isolated-draft/1"
        || leaf["state"] != "isolated_native_document_verified"
        || leaf["actual_geometry_generated"] != true
        || leaf["project_write_authorized"] != false
        || d["native_graph_verified"] != true
        || d["native_cli_sha256"] != pin
        || d["actual_native_document_written"] != true
        || d["project_write_authorized"] != false
        || d["live_root_body_count"].as_u64() != Some(0)
    {
        return Err(bad("verified bounded native assembly required"));
    }
    let revision = d["native_revision"]
        .as_u64()
        .filter(|x| *x > 0)
        .ok_or_else(|| bad("native revision missing"))?;
    let n = leaf["actual_occurrence_bounds_checked"]
        .as_u64()
        .filter(|x| (1..=MAX_NATIVE_RENDER_OCCURRENCES).contains(x))
        .ok_or_else(|| bad("native occurrence count outside capture boundary"))?;
    if d["native_nested_paths_graph_verified"] == true
        && (d["native_occurrence_query_verified"] != true
            || d["expanded_leaf_count"].as_u64() != Some(n))
    {
        return Err(bad("nested native leaf proof missing"));
    }
    let cp_pin = d["native_checkpoint_sha256"]
        .as_str()
        .ok_or_else(|| bad("native checkpoint pin missing"))?;
    capture_local_preview(
        &docroot.join("document/master.checkpoint.json"),
        cp_pin,
        native,
        pin,
        out,
        revision,
        n,
        true,
    )
}
pub(super) fn after_build(
    result: &Value,
    root: &Path,
    native: &Path,
    pin: &str,
    out: &Path,
    cancelled: bool,
) -> Value {
    if cancelled
        || result["provider_streams_complete"] != true
        || result["actual_geometry_generated"] != true
        || result["native_draft"]["state"] != "isolated_native_document_verified"
        || result["native_draft"]["project_write_authorized"] != false
    {
        return json!({"state":"not_started","reason":if cancelled{"cancelled"}else{"verified_native_document_unavailable"},"completion_verified":false,"automatic_replay_authorized":false});
    }
    match capture(result, root, native, pin, out) {
        Ok(receipt) => {
            json!({"state":"captured","completion_verified":true,"receipt":receipt,"automatic_replay_authorized":false})
        }
        Err(fault) => {
            json!({"state":"unverified_no_replay","completion_verified":false,"fault":fault,"automatic_replay_authorized":false})
        }
    }
}

pub(super) fn after_refinement(
    result: &Value,
    root: &Path,
    native: &Path,
    pin: &str,
    out: &Path,
    cancelled: bool,
) -> Value {
    if cancelled
        || result["outcome"]["state"] != "verified_native_refinement"
        || (result["actual_geometry_generated"] != true
            && result["actual_native_document_edited"] != true)
    {
        return json!({"state":"not_started","reason":"verified current successor unavailable or cancelled","completion_verified":false});
    }
    let verified = (|| -> Result<Value> {
        let r = &result["outcome"]["native_successor"];
        if disk_receipt(&root.join("result.json"))? != *r || r["project_write_authorized"] != false
        {
            return Err(bad("refinement receipt differs"));
        }
        let sha = r["successor_checkpoint_sha256"]
            .as_str()
            .ok_or_else(|| bad("successor pin"))?;
        let rev = r["successor_revision"]
            .as_u64()
            .ok_or_else(|| bad("successor revision"))?;
        let n = r["world_occurrences_checked"]
            .as_u64()
            .ok_or_else(|| bad("successor occurrences"))?;
        capture_local_preview(
            &root.join("successor.checkpoint.json"),
            sha,
            native,
            pin,
            out,
            rev,
            n,
            true,
        )
    })();
    match verified {
        Ok(receipt) => {
            json!({"state":"captured","completion_verified":true,"receipt":receipt,"automatic_replay_authorized":false})
        }
        Err(fault) => {
            json!({"state":"unverified_no_replay","completion_verified":false,"fault":fault,"automatic_replay_authorized":false})
        }
    }
}
