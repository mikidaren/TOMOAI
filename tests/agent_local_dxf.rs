use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use tomoai_core::{
    agent_provider::compatible::CompatibleProvider, desktop_agent_embedded::*,
    desktop_agent_run::DesktopAgentGrant,
};

#[test]
#[ignore = "actual embedded provider, native exact DXF fixture and CLI"]
fn actual_embedded_dxf_selects_native_curves_and_authors_only_selected_roots() {
    let get = |k: &str| std::env::var(k).unwrap();
    let source = PathBuf::from(get("TOMOAI_DXF_FIXTURE"));
    let source_sha = get("TOMOAI_DXF_FIXTURE_SHA");
    let native = PathBuf::from(get("TOMOAI_DXF_NATIVE"));
    let native_sha = get("TOMOAI_DXF_NATIVE_SHA");
    let out = PathBuf::from(get("TOMOAI_DXF_OUTPUT"));
    let curl = PathBuf::from(get("TOMOAI_COMPAT_CURL"));
    let curl_sha = get("TOMOAI_COMPAT_CURL_SHA");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let t = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut reader = BufReader::new(&s);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line.trim_end(), "POST /v1/chat/completions HTTP/1.1");
        let mut len = None;
        loop {
            line.clear();
            assert!(reader.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" {
                break;
            }
            let low = line.to_ascii_lowercase();
            assert!(!low.starts_with("authorization:"));
            if let Some(n) = low.strip_prefix("content-length:") {
                len = Some(n.trim().parse::<usize>().unwrap())
            }
        }
        let mut raw = vec![0; len.unwrap()];
        reader.read_exact(&mut raw).unwrap();
        let request: Value = serde_json::from_slice(&raw).unwrap();
        let frame: Value =
            serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(frame["schema"], "tomoai.local-dxf-agent-turn/1");
        let obs = &frame["cad_observation"];
        assert_eq!(obs["source_insunits"], 4);
        assert_eq!(obs["resolved_units"], "Millimeters");
        assert_eq!(obs["coordinates_in_metres"], true);
        assert_eq!(obs["admitted_native_curves"], 6);
        assert_eq!(obs["omitted_source_records"], 0);
        assert_eq!(obs["whole_file_imported"], false);
        let rows = obs["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 6);
        let row = |k: &str| rows.iter().find(|r| r["source_reference"] == k).unwrap();
        assert_eq!(row("3:0")["occurrence_path"], json!([1, 2]));
        assert_eq!(row("3:0")["curve"]["kind"], "line");
        assert_eq!(row("4:0")["curve"]["kind"], "arc");
        assert_eq!(row("4:1")["curve"]["kind"], "arc");
        assert_eq!(row("5:0")["curve"]["radius"], 2.0);
        assert_eq!(frame["tools"].as_array().unwrap().len(), 2);
        assert!(!frame
            .to_string()
            .contains("reviewed-source.checkpoint.json"));
        let plan=json!({"type":"tool_call","tool":"tomoai_prepare_dxf_reference_edit","arguments":{"handles":["3:0","5:0"],"extrude":{"handle":"5:0","height_mm":1000}}}).to_string();
        let c = json!({"object":"chat.completion.chunk","id":"dxf-local-fixture","model":"fixture","choices":[{"index":0,"delta":{"role":"assistant","content":plan},"finish_reason":"stop"}],"usage":null});
        let u = json!({"object":"chat.completion.chunk","id":"dxf-local-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":20,"completion_tokens":20,"total_tokens":40}});
        let data = format!("data: {c}\n\ndata: {u}\n\ndata: [DONE]\n\n");
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
    });
    let c = DesktopEmbeddedConfig {
        native,
        native_sha,
        curl,
        curl_sha,
        provider: CompatibleProvider::Local { port },
        model: "fixture".into(),
        pdf: None,
        timeout_seconds: 180,
        max_task_tokens: Some(10000),
        max_output_tokens: Some(1000),
    };
    let g = DesktopAgentGrant {
        public_text: true,
        public_research: false,
        researched_concept: false,
        isolated_draft: true,
        preview: false,
    };
    let o = DesktopAgentOptions {
        mode: DesktopAgentMode::Quick,
        source_context: None,
        attachments: vec![DesktopAttachment {
            path: source.clone(),
            sha256: source_sha.clone(),
            kind: DesktopAttachmentKind::DxfReference(DesktopDxfReferenceOptions {
                explicit_units: None,
                allow_derived_text: true,
            }),
        }],
        allow_image_vision: false,
    };
    let mut run=EmbeddedDesktopAgentRun::start(&c,&g,&o,&out,"Use only the reference line and circle from this DXF, extrude the circle vertically 1 metre.").unwrap();
    let deadline = Instant::now() + Duration::from_secs(200);
    let r = loop {
        let v = run.poll();
        if v["state"] != "running" {
            break v;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(30));
    };
    std::fs::write(
        out.join("embedded-status.json"),
        serde_json::to_vec_pretty(&r).unwrap(),
    )
    .unwrap();
    assert_eq!(r["state"], "isolated_native_draft_verified", "{r}");
    assert_eq!(r["geometry_kind"], "dxf_reference_and_native_solid");
    assert_eq!(r["append_eligible"], true);
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["provider_boundary_attempts"], 1);
    assert_eq!(r["native_revision"], 9);
    assert_eq!(r["drawing_review"]["unselected_native_curve_count"], 4);
    assert_eq!(r["drawing_review"]["omitted_source_records"], 0);
    assert_eq!(r["source_whole_file_imported"], false);
    let digest = |p: &Path| {
        Sha256::digest(std::fs::read(p).unwrap())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    assert_eq!(digest(&source), source_sha);
    assert_eq!(
        r["checkpoint_sha256"],
        digest(&out.join(r["checkpoint_leaf"].as_str().unwrap()))
    );
    let report: Value =
        serde_json::from_slice(&std::fs::read(out.join("receipt.json")).unwrap()).unwrap();
    assert_eq!(report["mcp_tool_receipts"].as_array().unwrap().len(), 2);
    let native = &report["outcome"];
    assert_eq!(
        native["authored_document"]["root_bindings"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(native["native_reference_curves_imported"], 2);
    assert_eq!(native["source_bindings"][0]["source_reference"], "3:0");
    assert_eq!(native["source_bindings"][1]["source_reference"], "5:0");
    assert_eq!(
        native["reviewed_source_checkpoint_sha256"],
        digest(&out.join("draft/reviewed-source.checkpoint.json"))
    );
    assert_eq!(
        native["reviewed_source_sha256"],
        digest(&out.join("draft/reviewed-source.json"))
    );
    t.join().unwrap();
}
