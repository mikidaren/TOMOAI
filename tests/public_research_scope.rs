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

#[test]
fn catalog_uses_only_host_bound_public_name_and_does_not_self_authorize() {
    use std::sync::{Arc, Mutex};
    struct ObserveDeny(Arc<Mutex<Vec<Value>>>);
    impl ResearchAuthority for ObserveDeny {
        fn permit(&mut self, phase: Phase, prepared: &Value) -> bool {
            if matches!(phase, Phase::AuthorityCatalog) {
                self.0.lock().unwrap().push(prepared.clone());
            }
            false
        }
        fn bind_source(&mut self, _: &str, _: &str) -> Option<Value> {
            None
        }
    }
    let records = Arc::new(Mutex::new(Vec::new()));
    let root = std::env::temp_dir();
    let session = Session::bind(
        PROMPT,
        root.join("nonexistent-catalog-carrier"),
        "0".repeat(64),
        root,
        Box::new(ObserveDeny(records.clone())),
    )
    .unwrap();
    let mut s = LocalAgentMcp::with_public_research(session);
    boot(&mut s);
    let action = json!({"operation":"discover_authority","provider":"unesco"});
    let first = exchange(&mut s, call(3, TOOL, action.clone())).unwrap();
    assert_eq!(
        first["result"]["structuredContent"]["code"],
        "write_not_authorized"
    );
    assert!(records.lock().unwrap().is_empty());
    exchange(&mut s, call(4, "tomoai_ask", json!({"input":PROMPT}))).unwrap();
    let invalid = exchange(
        &mut s,
        call(
            5,
            TOOL,
            json!({"operation":"discover_authority","provider":"unesco","query":"different name"}),
        ),
    )
    .unwrap();
    assert_eq!(
        invalid["result"]["structuredContent"]["code"],
        "invalid_intent"
    );
    let refused = exchange(&mut s, call(6, TOOL, action)).unwrap();
    assert_eq!(
        refused["result"]["structuredContent"]["code"],
        "write_not_authorized"
    );
    let got = records.lock().unwrap();
    assert_eq!(got.len(), 1);
    let m = &got[0]["disclosure_manifest"];
    assert_eq!(m["public_query"], "Sydney Opera House");
    assert_eq!(m["provider"], "unesco");
    assert_eq!(m["max_transport_calls"], 1);
    assert_eq!(m["candidate_only"], true);
    assert!(!m.to_string().contains(PROMPT));
}

#[test]
#[ignore = "actual approved HTTPS authority-catalog transport; one provider, no retry"]
fn actual_authority_catalog_through_bound_mcp() {
    use sha2::{Digest, Sha256};
    let curl = PathBuf::from(std::env::var("TOMOAI_TEST_PUBLIC_CURL").expect("curl path"));
    let prompt = std::env::var("TOMOAI_TEST_CATALOG_PROMPT").expect("public research prompt");
    let provider = std::env::var("TOMOAI_TEST_CATALOG_PROVIDER").expect("unesco or crossref");
    assert!(matches!(provider.as_str(), "unesco" | "crossref"));
    let pin = Sha256::digest(std::fs::read(&curl).unwrap())
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect();
    let session = Session::bind(
        &prompt,
        curl,
        pin,
        std::env::temp_dir(),
        Box::new(tomoai_core::public_research_mcp::CatalogPublicAuthority),
    )
    .unwrap();
    let mut s = LocalAgentMcp::with_public_research(session);
    boot(&mut s);
    exchange(&mut s, call(2, "tomoai_ask", json!({"input":prompt}))).unwrap();
    let response = exchange(
        &mut s,
        call(
            3,
            TOOL,
            json!({"operation":"discover_authority","provider":provider}),
        ),
    )
    .unwrap();
    let r = &response["result"]["structuredContent"];
    let report = &r["catalog_report"];
    println!(
        "authority catalog actual receipt: {}",
        json!({"state":report["state"],"http_status":report["http_status"],"response_bytes":report["response_bytes"],"response_sha256":report["response_sha256"],"reported_total":report["reported_total"],"returned_candidates":report["candidates"].as_array().map(Vec::len),"transport_attempts":r["transport_attempts"],"identity_verified":report["identity_verified"],"source_bytes_acquired":report["source_bytes_acquired"]})
    );
    if let Some(candidates) = report["candidates"].as_array() {
        for lead in candidates {
            println!(
                "catalog lead (unverified): {}",
                json!({"id":lead["id"],"titles":lead["titles"],"scope":lead["scope"],"countries":lead["official_country_codes"]})
            );
        }
    }
    assert_eq!(r["transport_attempts"], 1);
    assert_eq!(r["execution_authorized"], false);
    for k in [
        "identity_verified",
        "rights_verified",
        "geometry_verified",
        "model_authorized",
        "source_bytes_acquired",
    ] {
        assert_eq!(report[k], false, "directory cannot grant {k}");
    }
    assert_eq!(
        report["http_status"], 200,
        "actual public catalog HTTP unavailable; no retry"
    );
    assert!(
        matches!(report["state"].as_str(), Some("leads" | "no_results")),
        "actual public catalog body not admitted"
    );
}

#[test]
fn unknown_catalog_registry_lead_is_refused_before_any_transport() {
    let root = std::env::temp_dir();
    let session = Session::bind(
        PROMPT,
        root.join("nonexistent-registry-carrier"),
        "0".repeat(64),
        root,
        Box::new(Deny),
    )
    .unwrap();
    let mut s = LocalAgentMcp::with_public_research(session);
    boot(&mut s);
    exchange(&mut s, call(2, "tomoai_ask", json!({"input":PROMPT}))).unwrap();
    let r = exchange(
        &mut s,
        call(
            3,
            TOOL,
            json!({"operation":"fetch_catalog_record","lead_id":1}),
        ),
    )
    .unwrap();
    assert_eq!(r["result"]["structuredContent"]["code"], "invalid_intent");
    let r = exchange(
        &mut s,
        call(
            4,
            TOOL,
            json!({"operation":"fetch_catalog_record","lead_id":1,"property":"965"}),
        ),
    )
    .unwrap();
    assert_eq!(r["result"]["structuredContent"]["code"], "invalid_intent");
}

#[test]
#[ignore = "actual approved public catalog and fixed official registry record; distinct no-retry requests"]
fn actual_catalog_lead_to_fixed_official_record_is_not_identity() {
    use sha2::{Digest, Sha256};
    let curl = PathBuf::from(std::env::var("TOMOAI_TEST_PUBLIC_CURL").expect("curl path"));
    let root = PathBuf::from(
        std::env::var("TOMOAI_TEST_CATALOG_REGISTRY_ROOT").expect("fresh local artifact root"),
    );
    let prompt = "请根据公开资料把Rietveld Schröder House建成可编辑建筑模型。";
    let pin = Sha256::digest(std::fs::read(&curl).unwrap())
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect();
    let session = Session::bind(
        prompt,
        curl,
        pin,
        root.clone(),
        Box::new(tomoai_core::public_research_mcp::CatalogPublicAuthority),
    )
    .unwrap();
    let mut s = LocalAgentMcp::with_public_research(session);
    boot(&mut s);
    exchange(&mut s, call(2, "tomoai_ask", json!({"input":prompt}))).unwrap();
    let catalog = exchange(
        &mut s,
        call(
            3,
            TOOL,
            json!({"operation":"discover_authority","provider":"unesco"}),
        ),
    )
    .unwrap();
    let r = &catalog["result"]["structuredContent"];
    println!(
        "actual catalog state: {}",
        json!({"state":r["state"],"candidates":r["registry_leads"],"response_sha256":r["catalog_report"]["response_sha256"]})
    );
    let leads = r["registry_leads"]
        .as_array()
        .expect("actual current catalog leads");
    let lead = leads
        .iter()
        .find(|x| x["property"] == "965")
        .expect("actual returned matching registry candidate")["lead_id"]
        .as_u64()
        .unwrap();
    let actual = exchange(
        &mut s,
        call(
            4,
            TOOL,
            json!({"operation":"fetch_catalog_record","lead_id":lead}),
        ),
    )
    .unwrap();
    let r = &actual["result"]["structuredContent"];
    println!(
        "actual official registry receipt: {}",
        json!({"state":r["state"],"http_status":r["http_status"],"response_sha256":r["response_sha256"],"transport_attempts":r["transport_attempts"],"identity_verified":r["identity_verified"],"record":r["official_registry_record"]})
    );
    assert_eq!(
        r["state"], "official_record_retrieved",
        "actual registry failed; no replay"
    );
    assert_eq!(r["transport_attempts"], 1);
    let report = &r["official_registry_record"];
    assert_eq!(report["official_property_id"], "965");
    assert!(report["selected_component_id"].is_null());
    for k in [
        "identity_verified",
        "rights_verified",
        "measurement_verified",
        "source_material_acquired",
        "execution_authorized",
    ] {
        assert_eq!(report[k], false);
    }
    let raw = std::fs::read(root.join("official-unesco-registry-965.json")).unwrap();
    let sha: String = Sha256::digest(&raw)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(r["response_sha256"], sha);
    assert_eq!(report["source_receipt"]["acquisition"]["sha256"], sha);
    let dup = exchange(
        &mut s,
        call(
            5,
            TOOL,
            json!({"operation":"fetch_catalog_record","lead_id":lead}),
        ),
    )
    .unwrap();
    assert_eq!(dup["result"]["isError"], true);
}
