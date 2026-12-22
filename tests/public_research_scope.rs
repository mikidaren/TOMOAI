use serde_json::{json, Value};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use tomoai_core::{
    mcp::LocalAgentMcp,
    public_research_mcp::{Phase, ResearchAuthority, Session, TOOL},
};
struct Deny;
impl ResearchAuthority for Deny {
    fn permit(&mut self, _: Phase, _: &Value) -> bool {
        false
    }
    fn bind_source(&mut self, _: &str, _: &str) -> Option<Value> {
        None
    }
}
const PROMPT: &str = "请根据公开资料把Sydney Opera House建成可编辑建筑，保留可见壳体";
fn exchange(server: &mut LocalAgentMcp, v: Value) -> Option<Value> {
    server
        .exchange(
            v.to_string().as_bytes(),
            Instant::now() + Duration::from_secs(180),
        )
        .unwrap()
        .map(|r| serde_json::from_slice(&r).unwrap())
}
fn rpc(id: u32, method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
}
fn call(id: u32, tool: &str, a: Value) -> Value {
    rpc(id, "tools/call", json!({"name":tool,"arguments":a}))
}
fn boot(s: &mut LocalAgentMcp) {
    assert!(exchange(s,rpc(1,"initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"scope-gate","version":"1"}}))).unwrap()["result"].is_object());
    assert!(exchange(
        s,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .is_none());
}
#[test]
fn scoped_public_tool_cannot_send_before_goal_or_forge_ids_or_self_authorize() {
    let root = std::env::temp_dir();
    let curl = root.join("nonexistent-research-carrier");
    let session = Session::bind(
        PROMPT,
        PathBuf::from(curl),
        "0".repeat(64),
        root,
        Box::new(Deny),
    )
    .unwrap();
    let mut s = LocalAgentMcp::with_public_research(session);
    boot(&mut s);
    let l = exchange(&mut s, rpc(2, "tools/list", json!({}))).unwrap();
    assert!(l["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["name"] == TOOL));
    assert_eq!(
        exchange(&mut s, call(3, TOOL, json!({"operation":"search"}))).unwrap()["result"]
            ["structuredContent"]["code"],
        "write_not_authorized"
    );
    assert!(
        exchange(&mut s, call(4, "tomoai_ask", json!({"input":"另一座建筑"}))).unwrap()["error"]
            .is_object()
    );
    assert!(
        exchange(&mut s, call(5, "tomoai_ask", json!({"input":PROMPT}))).unwrap()["result"]
            .is_object()
    );
    assert_eq!(
        exchange(
            &mut s,
            call(
                6,
                TOOL,
                json!({"operation":"search","url":"https://example.com"})
            )
        )
        .unwrap()["result"]["structuredContent"]["code"],
        "invalid_intent"
    );
    assert_eq!(
        exchange(
            &mut s,
            call(7, TOOL, json!({"operation":"source_links","page_id":42}))
        )
        .unwrap()["result"]["structuredContent"]["code"],
        "invalid_intent"
    );
    assert_eq!(
        exchange(&mut s, call(8, TOOL, json!({"operation":"search"}))).unwrap()["result"]
            ["structuredContent"]["code"],
        "write_not_authorized"
    );
    let mut ordinary = LocalAgentMcp::default();
    boot(&mut ordinary);
    assert!(
        !exchange(&mut ordinary, rpc(2, "tools/list", json!({}))).unwrap()["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["name"] == TOOL)
    );
}

#[test]
#[ignore = "actual approved public HTTPS discovery; run explicitly"]
fn actual_public_search_through_bound_mcp() {
    use sha2::{Digest, Sha256};
    let curl = PathBuf::from(std::env::var("TOMOAI_TEST_PUBLIC_CURL").expect("curl path"));
    let pin = Sha256::digest(std::fs::read(&curl).unwrap())
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect();
    let root = std::env::temp_dir();
    let ses = Session::bind(
        PROMPT,
        curl,
        pin,
        root,
        Box::new(tomoai_core::public_research_mcp::CatalogPublicAuthority),
    )
    .unwrap();
    let mut s = LocalAgentMcp::with_public_research(ses);
    boot(&mut s);
    exchange(&mut s, call(2, "tomoai_ask", json!({"input":PROMPT}))).unwrap();
    let r = exchange(&mut s, call(3, TOOL, json!({"operation":"search"}))).unwrap();
    println!("public search actual receipt: {}", r);
    let receipt = &r["result"]["structuredContent"]["receipt"];
    assert_eq!(
        receipt["verified_http_successes"], 1,
        "public HTTP did not succeed"
    );
    assert_eq!(receipt["state"], "search_leads");
    assert!(receipt["candidates"]
        .as_array()
        .is_some_and(|a| !a.is_empty()));
    let page = receipt["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["title"] == "Sydney Opera House")
        .expect("actual target lead")["page_id"]
        .as_u64()
        .unwrap();
    let links = exchange(
        &mut s,
        call(5, TOOL, json!({"operation":"source_links","page_id":page})),
    )
    .unwrap();
    println!("public source links receipt: {}", links);
    let source = &links["result"]["structuredContent"]["receipt"];
    assert_eq!(
        source["verified_http_successes"], 1,
        "public links HTTP did not succeed"
    );
    assert_eq!(source["state"], "source_leads");
    assert!(links["result"]["structuredContent"]["leads"]
        .as_array()
        .is_some_and(|v| !v.is_empty()));
    assert_eq!(
        exchange(&mut s, call(4, TOOL, json!({"operation":"search"}))).unwrap()["result"]
            ["isError"],
        true
    );
}

#[test]
#[ignore = "actual approved Commons HTTPS image retrieval; run explicitly"]
fn actual_commons_metadata_then_licensed_image_bytes_through_bound_mcp() {
    use sha2::{Digest, Sha256};
    let curl = PathBuf::from(std::env::var("TOMOAI_TEST_PUBLIC_CURL").expect("curl path"));
    let pin = Sha256::digest(std::fs::read(&curl).unwrap())
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect();
    let root = std::env::temp_dir().join(format!(
        "tomoai-commons-gate-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let ses = Session::bind(
        PROMPT,
        curl,
        pin,
        root.clone(),
        Box::new(tomoai_core::public_research_mcp::CatalogPublicAuthority),
    )
    .unwrap();
    let mut s = LocalAgentMcp::with_public_research(ses);
    boot(&mut s);
    exchange(&mut s, call(2, "tomoai_ask", json!({"input":PROMPT}))).unwrap();
    let r = exchange(&mut s, call(3, TOOL, json!({"operation":"commons_images"}))).unwrap();
    let receipt = &r["result"]["structuredContent"]["receipt"];
    println!(
        "actual metadata state={} rows={}",
        receipt["state"], receipt["leads"]
    );
    assert_eq!(receipt["verified_http_successes"], 1);
    assert_eq!(receipt["state"], "image_candidates");
    let lead = receipt["leads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["acquisition_eligible"] == true)
        .expect("no image result within license and raster budgets");
    let id = lead["page_id"].as_u64().unwrap();
    let a = exchange(
        &mut s,
        call(
            4,
            TOOL,
            json!({"operation":"acquire_commons_image","page_id":id}),
        ),
    )
    .unwrap();
    println!("actual image acquisition {}", a);
    let img = &a["result"]["structuredContent"]["local_image"];
    assert_eq!(img["state"], "downloaded_and_decode_checked");
    assert_eq!(img["building_identity_verified"], false);
    assert_eq!(img["physical_photo_verified"], false);
    assert_eq!(img["raw_bytes_exposed"], false);
    assert!(root.join(format!("commons-{id}/source.bin")).is_file());
    assert_eq!(
        exchange(
            &mut s,
            call(
                5,
                TOOL,
                json!({"operation":"acquire_commons_image","page_id":id})
            )
        )
        .unwrap()["result"]["isError"],
        true
    );
    println!("local licensed evidence retained: {}", root.display());
}
