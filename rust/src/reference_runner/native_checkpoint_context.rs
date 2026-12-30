//! Read current authored geometry through the pinned native history codec.
//! This does not attest a transition or authorize a checkpoint write.
use super::{digest_file, read_bounded, MAX_NATIVE_CHECKPOINT_BYTES};
use crate::types::{ErrorCode, Fault, Result};
use serde_json::Value;
use std::path::Path;

fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}

pub(crate) struct PriorHistory<'a> {
    pub path: &'a Path,
    pub pin: &'a str,
    pub context: &'a Value,
    pub added_edits: u64,
}

pub(crate) fn read_current_context(
    native: &Path,
    native_pin: &str,
    checkpoint: &Path,
    checkpoint_pin: &str,
    revision: u64,
    codec: &str,
    projection: &Path,
) -> Result<Value> {
    inspect_context(
        native,
        native_pin,
        checkpoint,
        checkpoint_pin,
        revision,
        Some(codec),
        projection,
        None,
    )
}

/// The compact workflow requests a real native forward-history proof when it
/// advances a head. No prior history is expanded into the legacy codec.
pub(crate) fn inspect_context(
    native: &Path,
    native_pin: &str,
    checkpoint: &Path,
    checkpoint_pin: &str,
    revision: u64,
    codec: Option<&str>,
    projection: &Path,
    prior: Option<PriorHistory<'_>>,
) -> Result<Value> {
    let supported = |c: &str| matches!(c, "tomo.session-history/4" | "tomo.session-history/7");
    if codec.is_some_and(|c| !supported(c))
        || digest_file(native, 256 * 1024 * 1024)? != native_pin
        || digest_file(checkpoint, MAX_NATIVE_CHECKPOINT_BYTES as u64)? != checkpoint_pin
        || projection.exists()
    {
        return Err(bad(
            "native current context input or fresh projection differs",
        ));
    }
    let mut cmd = std::process::Command::new(native);
    cmd.args(["kernel", "checkpoint-context"])
        .arg(checkpoint)
        .arg("--expect-revision")
        .arg(revision.to_string())
        .arg("--expect-sha256")
        .arg(checkpoint_pin);
    if let Some(h) = &prior {
        cmd.arg("--prior-checkpoint")
            .arg(h.path)
            .arg("--expect-prior-sha256")
            .arg(h.pin)
            .arg("--expect-added-edits")
            .arg(h.added_edits.to_string());
    }
    let output = cmd
        .arg("--out")
        .arg(projection)
        .output()
        .map_err(|_| bad("native checkpoint context unavailable"))?;
    if !output.status.success() {
        return Err(bad(
            "native checkpoint context refused; no geometry changed",
        ));
    }
    let receipt: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| bad("native checkpoint context receipt"))?;
    let actual_codec = receipt["checkpoint_schema"]
        .as_str()
        .ok_or_else(|| bad("native checkpoint codec"))?;
    if receipt["schema"] != "tomo.native-checkpoint-context-file/1"
        || receipt["ok"] != true
        || receipt["checkpoint_sha256"] != checkpoint_pin
        || receipt["revision"] != revision
        || !supported(actual_codec)
        || codec.is_some_and(|c| c != actual_codec)
        || receipt["projection_out"]
            .as_str()
            .and_then(|p| std::fs::canonicalize(p).ok())
            != std::fs::canonicalize(projection).ok()
    {
        return Err(bad("native checkpoint context receipt differs"));
    }
    let value: Value =
        serde_json::from_slice(&read_bounded(projection, MAX_NATIVE_CHECKPOINT_BYTES)?)
            .map_err(|_| bad("native checkpoint context JSON"))?;
    if value["schema"] != "tomo.native-checkpoint-context/1"
        || value["ok"] != true
        || value["checkpoint_sha256"] != checkpoint_pin
        || value["revision"] != revision
        || value["checkpoint_schema"] != actual_codec
        || value["geometry_units"] != "m"
        || !value["active_entities"].is_array()
        || value["undo_depth"].as_u64().is_none()
        || value["redo_depth"].as_u64().is_none()
        || (!value["document_graph"].is_object() && !value["document_graph"].is_null())
    {
        return Err(bad("native current checkpoint projection differs"));
    }
    if let Some(h) = prior {
        let t = &value["history_transition"];
        if t["schema"] != "tomo.native-forward-history-prefix/1"
            || t["prior_checkpoint_sha256"] != h.pin
            || t["prior_checkpoint_schema"] != h.context["checkpoint_schema"]
            || t["prior_revision"] != h.context["revision"]
            || t["successor_revision"] != revision
            || t["prior_undo_depth"] != h.context["undo_depth"]
            || t["successor_undo_depth"] != value["undo_depth"]
            || t["prior_redo_depth"] != 0
            || t["successor_redo_depth"] != 0
            || t["added_edits"] != h.added_edits
            || t["ordered_prior_history_prefix_preserved"] != true
            || t["prior_entity_ids_reserved"] != true
            || t["prior_topology_ids_reserved"] != true
            || t["prior_document_ids_reserved"] != true
        {
            return Err(bad("native forward history transition differs"));
        }
    }
    Ok(value)
}

/// Explicit compact writes are offered only by a carrier which advertises
/// the full current/forward-history contract and both native edit operations.
fn native_help(native: &Path, pin: &str) -> Result<String> {
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier pin differs"));
    }
    let output = std::process::Command::new(native)
        .arg("help")
        .output()
        .map_err(|_| bad("native compact capability help"))?;
    if !output.status.success() {
        return Err(bad("native compact capability help failed"));
    }
    let raw =
        std::str::from_utf8(&output.stdout).map_err(|_| bad("native compact help encoding"))?;
    let parsed = serde_json::from_str::<Value>(raw).ok();
    Ok(parsed
        .as_ref()
        .and_then(|v| v["text"].as_str())
        .unwrap_or(raw)
        .to_owned())
}
fn help_line<'a>(text: &'a str, op: &str) -> &'a str {
    text.lines()
        .map(str::trim)
        .find(|l| l.starts_with(op))
        .unwrap_or("")
}
pub(crate) fn require_compact_apply_carrier(native: &Path, pin: &str) -> Result<()> {
    let text = native_help(native, pin)?;
    if !help_line(&text, "tomo3d kernel apply ").contains("--checkpoint-schema legacy|compact") {
        return Err(bad("native compact apply unavailable"));
    }
    Ok(())
}
/// The cumulative receipt already pins a real native final context. Reuse that
/// read-only projection rather than cold-open the same compact history again.
pub(crate) fn pinned_progressive_context(prior: &Value) -> Result<Value> {
    let cp = Path::new(
        prior["native_checkpoint_path"]
            .as_str()
            .ok_or_else(|| bad("native checkpoint path"))?,
    );
    let pin = prior["native_checkpoint_sha256"]
        .as_str()
        .ok_or_else(|| bad("native checkpoint pin"))?;
    if digest_file(
        cp,
        crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
    )? != pin
    {
        return Err(bad("native cumulative checkpoint changed"));
    }
    let row = prior["append_receipts"]
        .as_array()
        .and_then(|a| a.last())
        .ok_or_else(|| bad("native cumulative transition"))?;
    let p = Path::new(
        row["native_history_transition_context_path"]
            .as_str()
            .ok_or_else(|| bad("native cumulative projection path"))?,
    );
    let sha = row["native_history_transition_context_sha256"]
        .as_str()
        .ok_or_else(|| bad("native cumulative projection pin"))?;
    if digest_file(
        p,
        crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
    )? != sha
    {
        return Err(bad("native cumulative projection changed"));
    }
    let context: Value = serde_json::from_reader(std::io::BufReader::new(
        std::fs::File::open(p).map_err(|_| bad("native cumulative projection read"))?,
    ))
    .map_err(|_| bad("native cumulative projection JSON"))?;
    if context["schema"] != "tomo.native-checkpoint-context/1"
        || context["ok"] != true
        || context["checkpoint_sha256"] != pin
        || context["revision"] != prior["native_revision"]
        || context["checkpoint_schema"] != "tomo.session-history/7"
    {
        return Err(bad("native cumulative projection identity differs"));
    }
    Ok(context)
}
pub(crate) fn supports_native_append_batch(native: &Path, pin: &str) -> Result<bool> {
    let text = native_help(native, pin)?;
    let line = help_line(&text, "tomo3d kernel append-document-batch ");
    Ok([
        "--manifest",
        "--expect-revision",
        "--expect-target-sha256",
        "--checkpoint-out",
    ]
    .iter()
    .all(|f| line.contains(*f)))
}
pub(crate) fn require_compact_transition_carrier(native: &Path, pin: &str) -> Result<()> {
    let text = native_help(native, pin)?;
    let context = help_line(&text, "tomo3d kernel checkpoint-context ");
    if !help_line(&text, "tomo3d kernel append-document ")
        .contains("--checkpoint-schema legacy|compact")
        || !help_line(&text, "tomo3d kernel apply ").contains("--checkpoint-schema legacy|compact")
        || ![
            "--prior-checkpoint",
            "--expect-prior-sha256",
            "--expect-added-edits",
        ]
        .iter()
        .all(|flag| context.contains(*flag))
    {
        return Err(bad(
            "native compact transition capability unavailable; use legacy",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};
    #[test]
    #[ignore = "requires actual generic native legacy/compact twins and compatible carrier"]
    fn actual_native_current_context_codec_twins() {
        let path = |k| PathBuf::from(std::env::var_os(k).unwrap());
        let native = path("TOMOAI_CONTEXT_NATIVE");
        let old = path("TOMOAI_CONTEXT_LARGE_LEGACY");
        let compact = path("TOMOAI_CONTEXT_LARGE_COMPACT");
        let out = path("TOMOAI_CONTEXT_OUT");
        fs::create_dir(&out).unwrap();
        let native_pin = digest_file(&native, 256 * 1024 * 1024).unwrap();
        let op = digest_file(&old, MAX_NATIVE_CHECKPOINT_BYTES as u64).unwrap();
        let cp = digest_file(&compact, MAX_NATIVE_CHECKPOINT_BYTES as u64).unwrap();
        assert!(fs::metadata(&old).unwrap().len() > 128 * 1024 * 1024);
        let revision = std::env::var("TOMOAI_CONTEXT_LARGE_REVISION")
            .unwrap()
            .parse()
            .unwrap();
        let mut a = read_current_context(
            &native,
            &native_pin,
            &old,
            &op,
            revision,
            "tomo.session-history/4",
            &out.join("legacy-context.json"),
        )
        .unwrap();
        let mut b = read_current_context(
            &native,
            &native_pin,
            &compact,
            &cp,
            revision,
            "tomo.session-history/7",
            &out.join("compact-context.json"),
        )
        .unwrap();
        for key in ["checkpoint_sha256", "checkpoint_schema"] {
            a.as_object_mut().unwrap().remove(key);
            b.as_object_mut().unwrap().remove(key);
        }
        assert_eq!(a, b);
        assert!(a["document_graph"]["instances"]
            .as_array()
            .is_some_and(|r| !r.is_empty()));
        assert_eq!(
            digest_file(&old, MAX_NATIVE_CHECKPOINT_BYTES as u64).unwrap(),
            op
        );
        assert_eq!(
            digest_file(&compact, MAX_NATIVE_CHECKPOINT_BYTES as u64).unwrap(),
            cp
        );
        println!(
            "actual codec-neutral context: revision {revision}, instances {}, undo {}, redo {}",
            a["document_graph"]["instances"].as_array().unwrap().len(),
            a["undo_depth"],
            a["redo_depth"]
        );
    }
    #[test]
    #[ignore = "requires genuine small native legacy/compact append twins"]
    fn actual_native_small_codec_preview_and_wall_prior_graph() {
        let path = |k| PathBuf::from(std::env::var_os(k).unwrap());
        let native = path("TOMOAI_CONTEXT_NATIVE");
        let old = path("TOMOAI_CONTEXT_SMALL_LEGACY");
        let compact = path("TOMOAI_CONTEXT_SMALL_COMPACT");
        let out = path("TOMOAI_CONTEXT_SMALL_OUT");
        fs::create_dir(&out).unwrap();
        let n = digest_file(&native, 256 * 1024 * 1024).unwrap();
        let op = digest_file(&old, MAX_NATIVE_CHECKPOINT_BYTES as u64).unwrap();
        let cp = digest_file(&compact, MAX_NATIVE_CHECKPOINT_BYTES as u64).unwrap();
        let revision = std::env::var("TOMOAI_CONTEXT_SMALL_REVISION")
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let visible = std::env::var("TOMOAI_CONTEXT_SMALL_OCCURRENCES")
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let (a, old_projected) = crate::dxf_source_wall_hosts::read_prior_graph(
            &native,
            &n,
            &old,
            &op,
            Some(revision),
            &out.join("legacy-graph"),
        )
        .unwrap();
        let (b, compact_projected) = crate::dxf_source_wall_hosts::read_prior_graph(
            &native,
            &n,
            &compact,
            &cp,
            Some(revision),
            &out.join("compact-graph"),
        )
        .unwrap();
        assert!(!old_projected && compact_projected);
        assert_eq!(a, b);
        assert!(out
            .join("compact-graph/prior-checkpoint-context.json")
            .is_file());
        let legacy = crate::native_preview_capture::capture_local_preview(
            &old,
            &op,
            &native,
            &n,
            &out.join("legacy-preview"),
            revision,
            visible,
            true,
        )
        .unwrap();
        let packed = crate::native_preview_capture::capture_local_preview(
            &compact,
            &cp,
            &native,
            &n,
            &out.join("compact-preview"),
            revision,
            visible,
            true,
        )
        .unwrap();
        assert_eq!(legacy["png_sha256"], packed["png_sha256"]);
        assert_eq!(packed["native_checkpoint_schema"], "tomo.session-history/7");
        assert_eq!(legacy["occurrence_count"], packed["occurrence_count"]);
        assert_eq!(
            digest_file(
                &out.join("compact-preview/checkpoint-context.json"),
                MAX_NATIVE_CHECKPOINT_BYTES as u64
            )
            .unwrap(),
            packed["native_checkpoint_context_sha256"].as_str().unwrap()
        );
        assert_eq!(
            digest_file(&old, MAX_NATIVE_CHECKPOINT_BYTES as u64).unwrap(),
            op
        );
        assert_eq!(
            digest_file(&compact, MAX_NATIVE_CHECKPOINT_BYTES as u64).unwrap(),
            cp
        );
        println!("actual identical prior graph and native PNG, {visible} visible, revision {revision}, PNG {}", packed["png_sha256"]);
    }
}
