//! Actual library worker, localhost model protocol fixture, real native B-Rep
//! and true preview capture. No TOMOAI executable or remote model is launched.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use tomoai_core::{
    agent_provider::compatible::CompatibleProvider, desktop_agent_embedded::*,
    desktop_agent_run::DesktopAgentGrant,
};
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
#[test]
#[ignore = "requires pinned local native and curl; actual embedded core/localhost and native preview"]
fn actual_embedded_quick_worker_and_current_context_staleness() {
    let proof = PathBuf::from(std::env::var_os("TOMOAI_EMBEDDED_PROOF").unwrap());
    let root = proof.join("run");
    let reference = proof.join("diagram.png");
    let mut e = png::Encoder::new(fs::File::create(&reference).unwrap(), 16, 16);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header()
        .unwrap()
        .write_image_data(&[180; 16 * 16 * 3])
        .unwrap();
    let pin = digest(&fs::read(&reference).unwrap());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let mut r = BufReader::new(&s);
        let mut n = None;
        loop {
            let mut line = String::new();
            assert_ne!(r.read_line(&mut line).unwrap(), 0);
            if line == "\r\n" {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                if k.eq_ignore_ascii_case("content-length") {
                    n = Some(v.trim().parse::<usize>().unwrap());
                }
            }
        }
        let mut raw = vec![0; n.unwrap()];
        r.read_exact(&mut raw).unwrap();
        drop(r);
        let body: Value = serde_json::from_slice(&raw).unwrap();
        let content = body["messages"][1]["content"].as_array().unwrap();
        assert_eq!(
            content.iter().filter(|c| c["type"] == "image_url").count(),
            1
        );
        let part = |key: &str, origin, size| json!({"key":key,"role":"other","material":"wood","rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Generic concept only."});
        let plan = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"frame","evidence":{"kind":"explicit_concept"},"materials":[{"key":"wood","rgb":[150,110,80]}],"prototypes":[{"key":"frame","extent_mm":[3000,500,1000],"parts":[part("panel",[0,0,0],[1000,500,1000]),part("post",[2000,0,0],[500,500,1000])],"protected_voids":[]}],"instances":[{"key":"assembly","prototype":"frame","group":"frame","origin_mm":[0,0,0]}]});
        let decision = json!({"type":"call","tool":"component_layout","arguments":plan,"finish_if_prepared":true});
        let chunk = json!({"object":"chat.completion.chunk","id":"embedded-fixture","model":"fixture","choices":[{"index":0,"delta":{"content":decision.to_string()},"finish_reason":"stop"}]});
        let usage = json!({"object":"chat.completion.chunk","id":"embedded-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
        let events = format!("data: {chunk}\n\ndata: {usage}\n\ndata: [DONE]\n\n");
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",events.len(),events).unwrap();
    });
    let c = DesktopEmbeddedConfig {
        native: PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap()),
        native_sha: std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap(),
        curl: PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap()),
        curl_sha: std::env::var("TOMOAI_COMPAT_CURL_SHA").unwrap(),
        provider: CompatibleProvider::Local { port },
        model: "fixture".into(),
        pdf: None,
        timeout_seconds: 120,
        max_task_tokens: Some(80000),
        max_output_tokens: Some(1000),
    };
    let g = DesktopAgentGrant {
        public_text: true,
        public_research: false,
        researched_concept: false,
        isolated_draft: true,
        preview: true,
    };
    let source = DesktopSourceContext {
        document_id: "test-live-document".into(),
        revision: 8,
        selection_ids: vec![],
    };
    let o = DesktopAgentOptions {
        mode: DesktopAgentMode::Quick,
        source_context: Some(source.clone()),
        attachments: vec![DesktopAttachment {
            path: reference,
            sha256: pin,
            kind: DesktopAttachmentKind::Image,
        }],
        allow_image_vision: true,
    };
    let mut run=EmbeddedDesktopAgentRun::start(&c,&g,&o,&root,"Create an editable generic concept assembly with two separate panel and post components from the supplied image.").unwrap();
    assert!(run.source_matches(&source));
    let mut changed = source.clone();
    changed.revision += 1;
    assert!(!run.source_matches(&changed));
    let deadline = Instant::now() + Duration::from_secs(240);
    let result = loop {
        let v = run.poll();
        if v["state"] != "running" {
            break v;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(30));
    };
    assert_eq!(
        result["state"], "isolated_native_draft_verified",
        "{result}"
    );
    assert_eq!(result["orchestration"], "embedded_tomoai_core");
    assert_eq!(result["actual_remote_model_calls"], 0);
    assert_eq!(result["reported_tokens"], 130);
    assert_eq!(result["occurrence_count"], 2);
    assert_eq!(result["project_write_authorized"], false);
    assert_eq!(
        result["checkpoint_sha256"],
        digest(&fs::read(root.join(result["checkpoint_leaf"].as_str().unwrap())).unwrap())
    );
    assert_eq!(
        result["preview_sha256"],
        digest(&fs::read(root.join(result["preview_leaf"].as_str().unwrap())).unwrap())
    );
    assert_eq!(run.poll(), result);
    assert!(run.cancel().is_err());
    server.join().unwrap();
    fs::write(
        proof.join("status.json"),
        serde_json::to_vec(&result).unwrap(),
    )
    .unwrap();
}
