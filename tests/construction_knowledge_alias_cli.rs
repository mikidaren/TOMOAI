//! Real dedicated local CLI against the same host-pinned original catalog.
//! Synthetic operator alias hints are test inputs, not translation claims.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};
use tomoai_core::construction_knowledge::catalog::{
    alias_search::ALIAS_SCHEMA, local_host::HOST_SCHEMA,
};
const SEARCH: &str = "construction-knowledge-catalog-alias-search-local";
const SUMMARY: &str = "construction-knowledge-catalog-summary-local";
const DETAIL: &str = "construction-knowledge-catalog-application-local";
fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = std::env::temp_dir().canonicalize().unwrap();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        for _ in 0..128 {
            let dir = parent.join(format!(
                "tomoai-alias-cli-test-{}-{stamp}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot allocate unique alias CLI test scratch: {e}"),
            }
        }
        panic!("alias CLI test scratch collision budget exhausted")
    }
    fn file(&self, name: &str, v: &Value) -> (PathBuf, String) {
        let p = self.0.join(name);
        let b = serde_json::to_vec(v).unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
            .unwrap()
            .write_all(&b)
            .unwrap();
        (p, digest(&b))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if self.0.is_absolute()
            && std::fs::symlink_metadata(&self.0)
                .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
            && std::fs::canonicalize(&self.0).is_ok_and(|p| p == self.0)
        {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
fn base(command: &str, host: &Path, pin: &str) -> Vec<OsString> {
    vec![
        command.into(),
        "--host-manifest".into(),
        host.as_os_str().to_owned(),
        "--host-manifest-sha256".into(),
        pin.into(),
    ]
}
fn run(args: &[OsString], ok: bool) -> Value {
    let r = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(r.status.code(), Some(if ok { 0 } else { 2 }));
    let v: Value = serde_json::from_slice(&r.stdout).unwrap();
    if !ok {
        assert_eq!(v["ok"], false);
    }
    v
}
fn alias_args(host: &Path, pin: &str, alias: &Path, ap: &str, tags: &[&str]) -> Vec<OsString> {
    let mut a = base(SEARCH, host, pin);
    a.extend([
        "--alias-hints".into(),
        alias.as_os_str().to_owned(),
        "--alias-hints-sha256".into(),
        ap.into(),
        "--limit".into(),
        "8".into(),
    ]);
    for tag in tags {
        a.extend(["--tag".into(), (*tag).into()]);
    }
    a
}
#[test]
fn actual_local_alias_cli_candidates_do_not_select_detail_or_expand_visibility() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("knowledge/cards/Architects Data/cards-01.jsonl")
        .canonicalize()
        .unwrap();
    let original = std::fs::read(&p).unwrap();
    let bp = digest(&original);
    let rows = original
        .split(|b| *b == b'\n')
        .filter(|b| !b.is_empty())
        .map(|b| serde_json::from_slice::<Value>(b).unwrap())
        .collect::<Vec<_>>();
    let (ac, target) = rows
        .iter()
        .find_map(|v| {
            v["tags"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|t| t.as_str().filter(|s| !s.is_ascii()))
                .map(|t| (v, t))
        })
        .unwrap();
    let (ec, query) = rows
        .iter()
        .filter(|v| {
            v["card_id"] != ac["card_id"]
                && !v["tags"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| norm(t.as_str().unwrap()) == norm(target))
        })
        .find_map(|v| {
            v["tags"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|t| {
                    t.as_str().filter(|s| {
                        s.is_ascii()
                            && !ac["tags"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|t| norm(t.as_str().unwrap()) == norm(s))
                    })
                })
                .map(|t| (v, t))
        })
        .unwrap();
    let aid = ac["card_id"].as_str().unwrap();
    let eid = ec["card_id"].as_str().unwrap();
    let scratch = Scratch::new();
    let mut host = json!({"schema":HOST_SCHEMA,"batches":[{"path":p,"sha256":bp}],"visible_card_ids":[aid,eid],"detail_selected_card_ids":[eid],"model_selections":[],"native_inspection":null});
    let (h, hp) = scratch.file("host.json", &host);
    let summary = run(&base(SUMMARY, &h, &hp), true);
    let ch = summary["catalog_receipt_sha256"].as_str().unwrap();
    let mut hints = json!({"schema":ALIAS_SCHEMA,"origin":"operator_declared_search_hints","catalog_receipt_sha256":ch,"aliases":[{"query":query,"target_exact_tags":[target]}]});
    let (a, ap) = scratch.file("hints.json", &hints);
    let found = run(&alias_args(&h, &hp, &a, &ap, &[query]), true);
    assert_eq!(found["host_manifest_sha256"], hp);
    assert_eq!(found["operator_alias_sha256"], ap);
    assert_eq!(found["matches"][0]["card_id"], eid);
    assert_eq!(found["matches"][1]["card_id"], aid);
    assert_eq!(found["matches"][1]["alias_term_count"], 1);
    assert_eq!(found["matches"][1]["card_title"], ac["title"]);
    assert_eq!(
        found["matches"][1]["declared_printed_page"],
        ac["source"]["printed_page"]
    );
    assert_eq!(
        found["matches"][1]["matches"][0]["matched_normalized_source_tags"],
        json!([norm(target)])
    );
    assert_eq!(found["matches"][1]["detail_selection_authorized"], false);
    assert_eq!(found["detail_selection_authorized"], false);
    assert_eq!(found["model_egress_authorized"], false);
    assert_eq!(found["public_redistribution_authorized"], false);
    assert_eq!(found["rights_status"], "unknown_local_review_only");
    let mut detail = base(DETAIL, &h, &hp);
    detail.extend(["--card-id".into(), aid.into()]);
    assert_eq!(run(&detail, false)["code"], "write_not_authorized");
    let mut selected = base(DETAIL, &h, &hp);
    selected.extend(["--card-id".into(), eid.into()]);
    assert_eq!(run(&selected, true)["execution_authorized"], false);
    host["visible_card_ids"] = json!([eid]);
    let (n, np) = scratch.file("narrow.json", &host);
    let narrow = run(&alias_args(&n, &np, &a, &ap, &[query]), true);
    assert_eq!(narrow["total_matches"], 1);
    assert_eq!(narrow["matches"][0]["card_id"], eid);
    run(&alias_args(&h, &hp, &a, &"0".repeat(64), &[query]), false);
    let mut unknown = hints.clone();
    unknown["aliases"][0]["rights_verified"] = json!(true);
    let (u, up) = scratch.file("unknown.json", &unknown);
    run(&alias_args(&h, &hp, &u, &up, &[query]), false);
    let mut injected = alias_args(&h, &hp, &a, &ap, &[query]);
    injected.extend(["--approve".into(), "true".into()]);
    run(&injected, false);
    run(
        &alias_args(&h, &hp, Path::new("relative-alias.json"), &ap, &[query]),
        false,
    );
    hints["catalog_receipt_sha256"] = json!("0".repeat(64));
    let (stale, sp) = scratch.file("stale.json", &hints);
    run(&alias_args(&h, &hp, &stale, &sp, &[query]), false);
    assert_eq!(std::fs::read(p).unwrap(), original);
}
