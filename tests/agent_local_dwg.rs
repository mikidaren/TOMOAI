use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::PathBuf,
    thread,
    time::Duration,
};
use tomoai_core::agent_provider::compatible::{
    CancelToken, CompatibleConfig, CompatibleHost, CompatibleProvider,
};

#[test]
#[ignore = "requires pinned local curl and actual native DWG binary/fixture"]
fn actual_local_provider_mcp_dwg_native_edit_and_cold_read() {
    let get = |s: &str| std::env::var(s).unwrap();
    let drawing = PathBuf::from(get("TOMOAI_DWG_FIXTURE"));
    let drawing_sha = get("TOMOAI_DWG_FIXTURE_SHA");
    let native = PathBuf::from(get("TOMOAI_DWG_NATIVE"));
    let native_sha = get("TOMOAI_DWG_NATIVE_SHA");
    let out = PathBuf::from(get("TOMOAI_DWG_OUTPUT"));
    let curl = PathBuf::from(get("TOMOAI_COMPAT_CURL"));
    let curl_sha = get("TOMOAI_COMPAT_CURL_SHA");
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let t = thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut r = BufReader::new(&s);
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        assert_eq!(line.trim_end(), "POST /v1/chat/completions HTTP/1.1");
        let mut len = None;
        loop {
            line.clear();
            assert!(r.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" {
                break;
            }
            let low = line.to_ascii_lowercase();
            assert!(!low.starts_with("authorization:"));
            if let Some(x) = low.strip_prefix("content-length:") {
                len = Some(x.trim().parse::<usize>().unwrap())
            }
        }
        let mut b = vec![0; len.unwrap()];
        r.read_exact(&mut b).unwrap();
        let request: Value = serde_json::from_slice(&b).unwrap();
        let frame: Value =
            serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(frame["schema"], "tomoai.local-dwg-agent-turn/1");
        let obs = &frame["cad_observation"];
        assert_eq!(obs["source_version"], "AC1032");
        assert_eq!(obs["source_units"], "Unitless");
        assert_eq!(obs["resolved_units"], "Millimeters");
        assert_eq!(obs["unsupported_or_display_only_rows"], 4);
        assert_eq!(obs["rows"][0]["curve"]["end"], json!([6000., 0., 0.]));
        assert_eq!(obs["rows"][1]["curve"]["radius"], 500.);
        assert!(obs["rows"][2]["curve"].is_null());
        assert_eq!(frame["tools"].as_array().unwrap().len(), 2);
        assert!(!frame.to_string().contains("source-inspection.json"));
        let plan=json!({"type":"tool_call","tool":"tomoai_prepare_dwg_reference_edit","arguments":{"handles":["64","65"],"extrude":{"handle":"65","height_mm":1000}}}).to_string();
        let c = json!({"object":"chat.completion.chunk","id":"dwg-local-fixture","model":"fixture","choices":[{"index":0,"delta":{"role":"assistant","content":plan},"finish_reason":"stop"}],"usage":null});
        let u = json!({"object":"chat.completion.chunk","id":"dwg-local-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":20,"completion_tokens":20,"total_tokens":40}});
        let data = format!("data: {c}\n\ndata: {u}\n\ndata: [DONE]\n\n");
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
    });
    let config =
        CompatibleConfig::new(CompatibleProvider::Local { port }, "fixture", None, 30).unwrap();
    let mut host =
        CompatibleHost::new(config, curl, curl_sha, true, CancelToken::default()).unwrap();
    let r = host.run_local_dwg_agent(
        "Import the reference line and circle; extrude the original circle by 1 m.",
        &drawing,
        &drawing_sha,
        Some("mm"),
        &native,
        &native_sha,
        &out,
        true,
        true,
    );
    assert_eq!(r["outcome"]["state"], "verified_native_dwg_draft", "{r}");
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["provider_boundary_attempts"], 1);
    assert_eq!(r["mcp_tool_receipts"].as_array().unwrap().len(), 2);
    assert_eq!(r["outcome"]["native_checkpoint"]["revision"], 2);
    assert_eq!(r["outcome"]["source_bindings"].as_array().unwrap().len(), 2);
    assert_eq!(r["outcome"]["source_unchanged"], true);
    assert_eq!(r["outcome"]["source_whole_file_imported"], false);
    assert_eq!(r["actual_geometry_generated"], true);
    assert_eq!(r["outcome"]["unselected_or_unsupported_source_count"], 4);
    std::fs::write(
        out.join("agent-result.json"),
        serde_json::to_vec_pretty(&r).unwrap(),
    )
    .unwrap();
    t.join().unwrap();
}
