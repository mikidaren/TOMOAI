//! Exercise the distinct read-only legacy metadata entry without private cards.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    process::{Command, Stdio},
};

const COMMAND: &str = "construction-knowledge-review-legacy-local";
const STRICT_FIXTURE: &[u8] =
    include_bytes!("../benchmarks/construction-knowledge/synthetic-knowledge.jsonl");

fn sha(raw: &[u8]) -> String {
    Sha256::digest(raw)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn run(args: &[&str], raw: &[u8]) -> (i32, Value) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(raw).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.stderr.is_empty());
    (
        out.status.code().unwrap(),
        serde_json::from_slice(&out.stdout).unwrap(),
    )
}

#[test]
fn legacy_cli_refuses_bad_envelope_before_review() {
    // No valid knowledge fixture is necessary to exercise the argument gate.
    let (rc, r) = run(&[COMMAND], b"");
    assert_eq!(rc, 2);
    assert_eq!(r["ok"], false);
    for pin in ["bad", &"A".repeat(64)] {
        let (rc, r) = run(&[COMMAND, "--sha256", pin], b"");
        assert_eq!(rc, 2);
        assert_eq!(r["ok"], false);
    }
    let pin = sha(b"");
    let (rc, r) = run(&[COMMAND, "--sha256", &pin, "--import"], b"");
    assert_eq!(rc, 2);
    assert_eq!(r["ok"], false);
}

#[test]
fn existing_strict_cli_still_requires_formal_cards() {
    let (rc, r) = run(&["construction-knowledge-review"], STRICT_FIXTURE);
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["source_content_verified"], false);
    assert_eq!(r["execution_authorized"], false);
    // Removing rights metadata is not a strict formal card.
    let first = STRICT_FIXTURE.split(|&b| b == b'\n').next().unwrap();
    let mut legacy: Value = serde_json::from_slice(first).unwrap();
    legacy["source"]
        .as_object_mut()
        .unwrap()
        .remove("rights_status");
    let raw = serde_json::to_vec(&legacy).unwrap();
    let (rc, r) = run(&["construction-knowledge-review"], &raw);
    assert_eq!(rc, 2);
    assert_eq!(r["ok"], false);
}

#[test]
fn legacy_cli_reports_original_byte_pinned_metadata_without_admission() {
    let first = STRICT_FIXTURE.split(|&b| b == b'\n').next().unwrap();
    let mut legacy: Value = serde_json::from_slice(first).unwrap();
    let source = legacy["source"].as_object_mut().unwrap();
    source.remove("rights_status");
    source.insert(
        "citation".into(),
        json!("Synthetic fixture, printed page 1"),
    );
    legacy["modeling_strategy"]["construction_order"] = json!([]);
    let mut raw = serde_json::to_vec(&legacy).unwrap();
    raw.extend_from_slice(b"\n");
    let pin = sha(&raw);
    let (rc, r) = run(&[COMMAND, "--sha256", &pin], &raw);
    assert_eq!(rc, 0, "{r}");
    assert_eq!(
        r["schema"],
        "tomoai.construction-knowledge-legacy-local-inventory/1"
    );
    assert_eq!(r["state"], "raw_metadata_only");
    assert_eq!(r["sha256"], pin);
    assert_eq!(r["source_bytes"], raw.len());
    assert_eq!(r["card_count"], 1);
    let rows = r["cards"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["row_1based"], 1);
    assert_eq!(rows[0]["card_id"], legacy["card_id"]);
    assert!(rows[0].get("components").is_none());
    assert!(rows[0].get("relations").is_none());
    for field in [
        "card_semantics_verified",
        "source_publication_verified",
        "dimension_truth_verified",
        "rights_verified",
        "formal_library_admitted",
        "search_index_authorized",
        "model_egress_authorized",
        "execution_authorized",
        "project_write_authorized",
    ] {
        assert_eq!(r[field], false, "{field}");
    }
    let (rc, r) = run(&[COMMAND, "--sha256", &"0".repeat(64)], &raw);
    assert_eq!(rc, 2);
    assert_eq!(r["ok"], false);
    let broken = b"{\"card_id\":\"a\",\"card_id\":\"b\"}\n";
    let (rc, r) = run(&[COMMAND, "--sha256", &sha(broken)], broken);
    assert_eq!(rc, 2);
    assert_eq!(r["ok"], false);
}
