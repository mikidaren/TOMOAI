//! Explicit operator-owned frozen image inputs; no named building fixture.
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use tomoai_core::{
    reference_visual_revision::{admit_review, RefRole, VisualHost, VisualReference},
    request::strict_json_bounded,
    source_receipt::parse_source_receipt,
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pinned {
    path: PathBuf,
    sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: String,
    revision: u64,
    renderer_sha256: String,
    checkpoint: Pinned,
    complete: Pinned,
    report: Pinned,
    native_png: Pinned,
    reference_image: Pinned,
    reference_receipt: Pinned,
    reference_role: RefRole,
}
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn bounded_read(path: &Path, max: usize) -> Vec<u8> {
    assert!(path.is_absolute());
    let meta = fs::symlink_metadata(path).unwrap();
    assert!(meta.is_file() && !meta.file_type().is_symlink() && meta.len() <= max as u64);
    let mut b = Vec::new();
    fs::File::open(path)
        .unwrap()
        .take(max as u64 + 1)
        .read_to_end(&mut b)
        .unwrap();
    assert!(!b.is_empty() && b.len() <= max);
    b
}
fn pinned(p: &Pinned, max: usize) -> Vec<u8> {
    let b = bounded_read(&p.path, max);
    assert_eq!(sha(&b), p.sha256, "operator pin mismatch");
    b
}
#[test]
#[ignore = "requires trusted operator-selected local original visual evidence and explicit pins"]
fn actual_visual_bytes_role_and_unknown_only() {
    let manifest_path = PathBuf::from(
        std::env::var_os("TOMOAI_VISUAL_MANIFEST").expect("trusted local manifest path"),
    );
    let manifest_sha =
        std::env::var("TOMOAI_VISUAL_MANIFEST_SHA256").expect("independent operator manifest pin");
    let raw = bounded_read(&manifest_path, 16 * 1024);
    assert_eq!(sha(&raw), manifest_sha);
    let m: Manifest =
        serde_json::from_value(strict_json_bounded(&raw, 16 * 1024).unwrap()).unwrap();
    assert_eq!(m.schema, "tomoai.test-visual-input/1");
    let cp = pinned(&m.checkpoint, 64 * 1024 * 1024);
    let complete = pinned(&m.complete, 16 * 1024);
    let report = pinned(&m.report, 16 * 1024);
    let png = pinned(&m.native_png, 4 * 1024 * 1024);
    let reference = pinned(&m.reference_image, 4 * 1024 * 1024);
    let source_raw = pinned(&m.reference_receipt, 256 * 1024);
    let source = parse_source_receipt(std::str::from_utf8(&source_raw).unwrap()).unwrap();
    let refs = [VisualReference {
        receipt: &source,
        image: &reference,
        role: m.reference_role,
    }];
    let host = VisualHost {
        expected_checkpoint_sha256: &m.checkpoint.sha256,
        expected_complete_sha256: &m.complete.sha256,
        expected_renderer_sha256: &m.renderer_sha256,
        revision: m.revision,
        checkpoint: &cp,
        complete: &complete,
        report: &report,
        png: &png,
        references: &refs,
        selected: &[],
        protected: &[],
    };
    let q = json!({"schema":"tomoai.visual-revision/1","checkpoint_sha256":m.checkpoint.sha256,"native_png_sha256":m.native_png.sha256,"observed_revision":m.revision,"deviations":[{"reference_source_id":source.source_id,"reference_sha256":m.reference_image.sha256,"reference_roi_xywh":[0,0,1,1],"native_roi_xywh":[0,0,1,1],"visibility":"unknown","cue":"opening_rhythm","target_id":null,"proposal":"none"}]});
    let run = |req: &Value, h: &VisualHost<'_>| admit_review(&serde_json::to_vec(req).unwrap(), h);
    let r = run(&q, &host).unwrap();
    assert_eq!(r["reference_bytes_verified"], true);
    assert_eq!(r["four_view_composite_bytes_match_host_pins"], true);
    let a = &r["observations"][0];
    assert_eq!(
        a["role_declared_by_host"],
        serde_json::to_value(m.reference_role).unwrap()
    );
    assert_eq!(a["visibility_declared_unverified"], "unknown");
    assert_eq!(a["proposal"], "none");
    assert_eq!(a["source_sha256"], m.reference_image.sha256);
    for k in [
        "same_frame_verified",
        "source_identity_verified",
        "measurement_verified",
    ] {
        assert_eq!(a[k], false)
    }
    for k in [
        "semantic_visual_match_verified",
        "execution_authorized",
        "project_write_authorized",
        "model_egress_authorized",
    ] {
        assert_eq!(r[k], false)
    }
    assert_eq!(r["actual_model_calls"], 0);
    assert_eq!(r["actual_network_calls"], 0);
    let mut forged = q.clone();
    forged["observed_revision"] = json!(m.revision.checked_add(1).unwrap());
    assert!(run(&forged, &host).is_err());
    let mut forged = q.clone();
    forged["deviations"][0]["visibility"] = json!("visible");
    forged["deviations"][0]["proposal"] = json!("inspect_selected");
    forged["deviations"][0]["target_id"] = json!("unapproved-target");
    assert!(run(&forged, &host).is_err());
    let mut forged = q.clone();
    forged["deviations"][0]["reference_sha256"] = json!("0".repeat(64));
    assert!(run(&forged, &host).is_err());
    let wrong_cp_pin = "0".repeat(64);
    let wrong_host = VisualHost {
        expected_checkpoint_sha256: &wrong_cp_pin,
        ..host
    };
    assert!(run(&q, &wrong_host).is_err());
    let mut tampered = reference.clone();
    let n = tampered.len() - 1;
    tampered[n] ^= 1;
    let bad_refs = [VisualReference {
        receipt: &source,
        image: &tampered,
        role: m.reference_role,
    }];
    let bad_host = VisualHost {
        expected_checkpoint_sha256: &m.checkpoint.sha256,
        references: &bad_refs,
        ..wrong_host
    };
    assert!(run(&q, &bad_host).is_err());
    let mut wrong_png = png.clone();
    let n = wrong_png.len() - 1;
    wrong_png[n] ^= 1;
    let png_host = VisualHost {
        png: &wrong_png,
        references: &refs,
        ..bad_host
    };
    assert!(run(&q, &png_host).is_err());
    for (p, b, max) in [
        (&m.checkpoint, &cp, 64 * 1024 * 1024),
        (&m.complete, &complete, 16 * 1024),
        (&m.report, &report, 16 * 1024),
        (&m.native_png, &png, 4 * 1024 * 1024),
        (&m.reference_image, &reference, 4 * 1024 * 1024),
        (&m.reference_receipt, &source_raw, 256 * 1024),
    ] {
        assert_eq!(&pinned(p, max), b, "source mutated");
    }
    assert_eq!(sha(&bounded_read(&manifest_path, 16 * 1024)), manifest_sha);
}

#[test]
#[ignore = "requires explicitly selected local actual visual manifest, no model or network"]
fn actual_local_cli_visual_review_accepts_pins_and_refuses_forged_manifest_or_target() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let path = PathBuf::from(std::env::var_os("TOMOAI_VISUAL_CLI_MANIFEST").unwrap());
    let pin = std::env::var("TOMOAI_VISUAL_CLI_MANIFEST_SHA256").unwrap();
    let raw = bounded_read(&path, 16 * 1024);
    assert_eq!(sha(&raw), pin);
    let m: Manifest = serde_json::from_slice(&raw).unwrap();
    assert_eq!(m.schema, "tomoai.visual-review-host/1");
    let source_raw = pinned(&m.reference_receipt, 256 * 1024);
    let source = parse_source_receipt(std::str::from_utf8(&source_raw).unwrap()).unwrap();
    let q = json!({"schema":"tomoai.visual-revision/1","checkpoint_sha256":m.checkpoint.sha256,"native_png_sha256":m.native_png.sha256,"observed_revision":m.revision,"deviations":[{"reference_source_id":source.source_id,"reference_sha256":m.reference_image.sha256,"reference_roi_xywh":[0,0,1,1],"native_roi_xywh":[0,0,1,1],"visibility":"unknown","cue":"opening_rhythm","target_id":null,"proposal":"none"}]});
    let run = |value: &Value, h: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tomoai"));
        let mut p = c
            .arg("review-visual-revision-local")
            .arg("--manifest")
            .arg(&path)
            .arg("--manifest-sha256")
            .arg(h)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        p.stdin
            .take()
            .unwrap()
            .write_all(&serde_json::to_vec(value).unwrap())
            .unwrap();
        let o = p.wait_with_output().unwrap();
        assert!(o.stderr.is_empty());
        (
            o.status.code().unwrap(),
            serde_json::from_slice::<Value>(&o.stdout).unwrap(),
        )
    };
    let (rc, r) = run(&q, &pin);
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["reference_bytes_verified"], true);
    assert_eq!(r["four_view_composite_bytes_match_host_pins"], true);
    assert_eq!(r["semantic_visual_match_verified"], false);
    assert_eq!(r["execution_authorized"], false);
    assert_eq!(r["actual_network_calls"], 0);
    assert_eq!(r["actual_model_calls"], 0);
    assert_eq!(run(&q, &"0".repeat(64)).0, 2);
    let mut q2 = q.clone();
    q2["observed_revision"] = json!(m.revision + 1);
    assert_eq!(run(&q2, &pin).0, 2);
    let mut role = q.clone();
    role["deviations"][0]["reference_role"] = json!("physical_photo");
    assert_eq!(run(&role, &pin).0, 2);
    let mut occluded = q.clone();
    occluded["deviations"][0]["visibility"] = json!("occluded");
    occluded["deviations"][0]["target_id"] = json!("unapproved-target");
    occluded["deviations"][0]["proposal"] = json!("inspect_selected");
    let (rc, r) = run(&occluded, &pin);
    assert_eq!(rc, 2);
    assert!(r["message"].as_str().unwrap().contains("occluded/unknown"));
    let mut q3 = q;
    q3["deviations"][0]["target_id"] = json!("unapproved-target");
    q3["deviations"][0]["visibility"] = json!("visible");
    q3["deviations"][0]["proposal"] = json!("inspect_selected");
    assert_eq!(run(&q3, &pin).0, 2);
    assert_eq!(sha(&bounded_read(&path, 16 * 1024)), pin);
}

#[test]
#[ignore = "requires two distinct actual native PNGs of matching length and one pinned visual manifest"]
fn actual_wrong_native_image_with_valid_individual_pin_refuses_capture_receipt() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let path = PathBuf::from(std::env::var_os("TOMOAI_VISUAL_CLI_MANIFEST").unwrap());
    let pin = std::env::var("TOMOAI_VISUAL_CLI_MANIFEST_SHA256").unwrap();
    let other = PathBuf::from(std::env::var_os("TOMOAI_VISUAL_SWAP_IMAGE").unwrap());
    let other_pin = std::env::var("TOMOAI_VISUAL_SWAP_IMAGE_SHA256").unwrap();
    let out = PathBuf::from(std::env::var_os("TOMOAI_VISUAL_SWAP_MANIFEST_OUT").unwrap());
    let raw = bounded_read(&path, 16 * 1024);
    assert_eq!(sha(&raw), pin);
    let m: Manifest = serde_json::from_slice(&raw).unwrap();
    let original = pinned(&m.native_png, 4 * 1024 * 1024);
    let swapped = bounded_read(&other, 4 * 1024 * 1024);
    assert_eq!(sha(&swapped), other_pin);
    assert_eq!(original.len(), swapped.len());
    assert_ne!(sha(&original), sha(&swapped));
    let source_raw = pinned(&m.reference_receipt, 256 * 1024);
    let source = parse_source_receipt(std::str::from_utf8(&source_raw).unwrap()).unwrap();
    let mut manifest: Value = serde_json::from_slice(&raw).unwrap();
    manifest["native_png"] = json!({"path":other,"sha256":other_pin});
    let bytes = serde_json::to_vec(&manifest).unwrap();
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&out)
        .unwrap();
    f.write_all(&bytes).unwrap();
    f.sync_all().unwrap();
    drop(f);
    let q = json!({"schema":"tomoai.visual-revision/1","checkpoint_sha256":m.checkpoint.sha256,"native_png_sha256":other_pin,"observed_revision":m.revision,"deviations":[{"reference_source_id":source.source_id,"reference_sha256":m.reference_image.sha256,"reference_roi_xywh":[0,0,1,1],"native_roi_xywh":[0,0,1,1],"visibility":"unknown","cue":"opening_rhythm","target_id":null,"proposal":"none"}]});
    let mut c = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .arg("review-visual-revision-local")
        .arg("--manifest")
        .arg(&out)
        .arg("--manifest-sha256")
        .arg(sha(&bytes))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(&q).unwrap())
        .unwrap();
    let r = c.wait_with_output().unwrap();
    assert_eq!(r.status.code(), Some(2));
    assert!(r.stderr.is_empty());
    let v: Value = serde_json::from_slice(&r.stdout).unwrap();
    assert!(
        v["message"]
            .as_str()
            .unwrap()
            .contains("four-view render receipt mismatch"),
        "{v}"
    );
    assert_eq!(sha(&bounded_read(&path, 16 * 1024)), pin);
    assert_eq!(pinned(&m.native_png, 4 * 1024 * 1024), original);
    assert_eq!(bounded_read(&other, 4 * 1024 * 1024), swapped);
}
