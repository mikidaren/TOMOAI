//! Actual host-selected local files + bounded dedicated stdio, no provider.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tomoai_core::construction_knowledge::catalog::{local_host::*, local_mcp::*};
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn source(p: &Path) -> Value {
    let p = p.canonicalize().unwrap();
    let b = std::fs::read(&p).unwrap();
    json!({"path":p,"sha256":digest(&b)})
}
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let p = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tomoai-local-host-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn record(&self, name: &str, v: &Value) -> (PathBuf, String) {
        let path = self.0.join(name);
        let b = serde_json::to_vec(v).unwrap();
        std::fs::write(&path, &b).unwrap();
        (path, digest(&b))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn actual_owner_host_manifest_stdio_and_detail_are_explicit_scope() {
    let root = Scratch::new();
    let b = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("knowledge/cards/Fundamentals of Building Construction");
    let first = "fbc5-veneer-cavity";
    let other = "fbc5-shaft-stud";
    let manifest = source(&b.join("models/manifest.json"));
    let asset = source(&b.join("models/fbc5-veneer-cavity.3dm"));
    let pin = asset["sha256"].as_str().unwrap();
    let h = json!({"schema":HOST_SCHEMA,"batches":[source(&b.join("cards-01.jsonl"))],"visible_card_ids":[first,other],"detail_selected_card_ids":[first],"model_selections":[{"card_id":first,"manifest":manifest,"selected_asset":asset},{"card_id":other,"manifest":manifest,"selected_asset":null}],"native_inspection":null});
    let (p, sha) = root.record("host.json", &h);
    let r = migration_summary_local(&p, &sha).unwrap();
    assert_eq!(r["card_count"], 49);
    assert_eq!(r["host_visible_card_count"], 2);
    assert_eq!(r["model_egress_authorized"], false);
    let app = review_application_local(&p, &sha, first).unwrap();
    assert_eq!(app["host_manifest_sha256"], sha);
    assert_eq!(app["execution_authorized"], false);
    assert!(review_application_local(&p, &sha, other).is_err());
    assert!(inspect_selected_native_local(&p, &sha, first).is_err());
    let req = |id: usize, method: &str, params: Value| json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
    let frames = vec![
        req(
            1,
            "initialize",
            json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"owner-local-fixture","version":"1"}}),
        ),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        req(2, "tools/list", json!({})),
        req(
            3,
            "tools/call",
            json!({"name":BIND_TOOL,"arguments":{"card_id":first,"asset_sha256":pin}}),
        ),
        req(
            4,
            "tools/call",
            json!({"name":BIND_TOOL,"arguments":{"card_id":other,"asset_sha256":pin}}),
        ),
        req(
            5,
            "tools/call",
            json!({"name":LOOKUP_TOOL,"arguments":{"card_id":first,"path":"must-not-read"}}),
        ),
    ];
    let wire = frames.iter().map(|v| format!("{v}\n")).collect::<String>();
    let mut out = vec![];
    assert_eq!(
        serve_stdio(&p, &sha, std::io::Cursor::new(wire.as_bytes()), &mut out).unwrap(),
        0
    );
    let out = std::str::from_utf8(&out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(out.len(), 5);
    assert_eq!(out[1]["result"]["tools"].as_array().unwrap().len(), 4);
    assert_eq!(
        out[2]["result"]["structuredContent"]["selected_model_sha256"],
        pin
    );
    assert_eq!(
        out[3]["result"]["structuredContent"]["state"],
        "host_selected_model_bytes_unavailable"
    );
    assert_eq!(out[4]["result"]["isError"], true);
    let mut none = Vec::new();
    assert!(serve_stdio(
        &p,
        &"0".repeat(64),
        std::io::Cursor::new(wire.as_bytes()),
        &mut none
    )
    .is_err());
    assert!(none.is_empty());
    let mut altered = h.clone();
    altered["detail_selected_card_ids"] = json!(["not-visible"]);
    let (p, sha) = root.record("scope.json", &altered);
    assert!(migration_summary_local(&p, &sha).is_err());
    altered = h.clone();
    altered["execution_authorized"] = json!(true);
    let (p, sha) = root.record("authority.json", &altered);
    assert!(migration_summary_local(&p, &sha).is_err());
    altered = h;
    altered["model_selections"][0]["selected_asset"]["sha256"] = json!("0".repeat(64));
    let (p, sha) = root.record("asset.json", &altered);
    // Summary/application did not need a model file: no false model admission.
    assert_eq!(
        migration_summary_local(&p, &sha).unwrap()["execution_authorized"],
        false
    );
    let mut none = vec![];
    assert!(serve_stdio(&p, &sha, std::io::Cursor::new(wire.as_bytes()), &mut none).is_err());
    assert!(none.is_empty());
}
