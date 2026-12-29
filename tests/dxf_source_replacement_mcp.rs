use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tomoai_core::{dxf_progressive_append::SourceReplacementSession, mcp::LocalAgentMcp};
const TOOL: &str = "tomoai_review_source_replacements";
fn hash(p: &Path) -> String {
    Sha256::digest(fs::read(p).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn rpc(h: &mut LocalAgentMcp, id: u32, method: &str, params: Value) -> Value {
    let q = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
    serde_json::from_slice(
        &h.exchange(
            &serde_json::to_vec(&q).unwrap(),
            Instant::now() + Duration::from_secs(60),
        )
        .unwrap()
        .unwrap(),
    )
    .unwrap()
}
fn init(h: &mut LocalAgentMcp) {
    assert!(rpc(h,1,"initialize",json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"actual-source-replacement-fixture","version":"1"}}))["result"].is_object());
    h.exchange(
        br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        Instant::now() + Duration::from_secs(60),
    )
    .unwrap();
}
fn call(h: &mut LocalAgentMcp, id: u32, args: Value) -> Value {
    rpc(h, id, "tools/call", json!({"name":TOOL,"arguments":args}))
}
#[test]
#[ignore = "actual generic source replacement catalog from native source stages; no provider or write"]
fn actual_source_replacement_mcp_pending_owner_review() {
    let path =
        PathBuf::from(std::env::var_os("TOMOAI_GENERIC_SOURCE_REPLACEMENT_CATALOG").unwrap());
    let catalog: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let pin = hash(&path);
    let cp = catalog["source_checkpoint_sha256"]
        .as_str()
        .unwrap()
        .to_owned();
    let rev = catalog["source_revision"].as_u64().unwrap();
    let mut files = vec![path.clone()];
    for e in catalog["entries"].as_array().unwrap() {
        let s = &e["proposal"]["selection"];
        files.push(PathBuf::from(s["prior"]["receipt_path"].as_str().unwrap()));
        files.push(PathBuf::from(
            s["replacement"]["checkpoint_path"].as_str().unwrap(),
        ));
        files.push(PathBuf::from(
            s["replacement"]["component_draft_path"].as_str().unwrap(),
        ));
        let p: Value =
            serde_json::from_slice(&fs::read(files[files.len() - 3].clone()).unwrap()).unwrap();
        files.push(PathBuf::from(p["native_checkpoint_path"].as_str().unwrap()));
    }
    let before = files.iter().map(|p| hash(p)).collect::<Vec<_>>();
    let mut bare = LocalAgentMcp::default();
    init(&mut bare);
    assert!(
        !rpc(&mut bare, 2, "tools/list", json!({}))["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["name"] == TOOL)
    );
    assert!(
        SourceReplacementSession::open(path.clone(), pin.clone(), cp.clone(), rev + 1).is_err()
    );
    let mut h = LocalAgentMcp::with_source_replacements(
        SourceReplacementSession::open(path.clone(), pin.clone(), cp.clone(), rev).unwrap(),
    );
    init(&mut h);
    let tools = rpc(&mut h, 2, "tools/list", json!({}));
    assert!(tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["name"] == TOOL && r["annotations"]["readOnlyHint"] == true));
    let c = call(&mut h, 3, json!({"operation":"catalog","limit":16}));
    let rows = c["result"]["structuredContent"]["entries"]
        .as_array()
        .unwrap();
    assert!(rows.len() >= 2);
    let id = rows[1]["review_id"].clone();
    let inspect = call(&mut h, 4, json!({"operation":"inspect","review_id":id}));
    assert_eq!(inspect["result"]["isError"], false);
    let data = &inspect["result"]["structuredContent"];
    assert!(!data["old_source_segment_references"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(!data["replacement_source_segment_references"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(!inspect.to_string().contains(&path.display().to_string()));
    assert_eq!(
        call(
            &mut h,
            5,
            json!({"operation":"prepare","review_id":id,"owner_confirmed":true})
        )["result"]["isError"],
        true
    );
    assert!(h.take_pending_source_replacement().is_none());
    let prepare = call(&mut h, 6, json!({"operation":"prepare","review_id":id}));
    let pending = &prepare["result"]["structuredContent"];
    assert_eq!(pending["state"], "awaiting_explicit_owner_confirmation");
    assert_eq!(pending["native_geometry_written"], false);
    assert_eq!(pending["project_write_authorized"], false);
    assert_eq!(pending["selected_review_id"], id);
    let trusted = h.take_pending_source_replacement().unwrap();
    assert_eq!(trusted.catalog, path);
    assert_eq!(trusted.catalog_sha256, pin);
    assert_eq!(trusted.selected_review_id, id.as_str().unwrap());
    assert_eq!(trusted.current_revision, rev);
    assert!(trusted.owner_confirmation_required);
    assert!(h.take_pending_source_replacement().is_none());
    assert_eq!(files.iter().map(|p| hash(p)).collect::<Vec<_>>(), before);
    println!(
        "actual local protocol reviewed {} native source alternatives, pending owner only",
        rows.len()
    );
}
