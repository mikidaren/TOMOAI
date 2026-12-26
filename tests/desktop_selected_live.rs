use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::PathBuf,
    time::Duration,
};
use tomoai_core::agent_provider::compatible::{
    CancelToken, CompatibleConfig, CompatibleHost, CompatibleProvider,
};
fn packet(input: &str, empty: bool) -> Value {
    json!({"schema":"tomoai.desktop-session/1","request_id":"model-fixture","input":input,"capability":{"protocolMajor":1,"hostVersion":"fixture-owner","operations":["array_linear","move","move_mm","cut_planar_wall_opening_mm","simple_box"],"maxNew":256,"preview":true,"undo":true,"writeAuthorized":true},"snapshot":{"session":"private-fixture-session","document":"private-fixture-document","revision":12,"selectionVersion":3,"planeVersion":1,"selectionCount":if empty{0}else{1},"selectionEditable":!empty,"selectionExact":!empty},"selection_scope":{"kind":if empty{"empty"}else{"loose_body"},"layer_state":"not_applicable"}})
}
#[test]
#[ignore = "actual localhost compatible transport, requires approved pinned curl"]
fn selected_scope_live_provider_proposes_existing_host_actions() {
    run_scope(false);
}
#[test]
#[ignore = "actual embedded selected session provider requires approved pinned curl"]
fn embedded_selected_owner_scope_proposal() {
    run_scope(true);
}
fn run_scope(embedded: bool) {
    let curl =
        PathBuf::from(std::env::var_os("TOMOAI_SELECTED_CURL").expect("TOMOAI_SELECTED_CURL"));
    let pin = Sha256::digest(std::fs::read(&curl).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let cases=[("Slide the highlighted solid six hundred millimetres along the positive world X axis.",false,json!({"operation":"move","delta_mm":[600.,0.,0.]}),"move"),("Replicate the highlighted solid with a world-X step of one metre, for five including the original.",false,json!({"operation":"array_linear","step_mm":[1000.,0.,0.],"total_including_source":5}),"array_linear"),("Construct a cuboid two metres wide, three metres deep and four metres tall.",true,json!({"operation":"simple_box","width_m":2.,"depth_m":3.,"height_m":4.}),"simple_box"),("Punch a 1500 by 1500 mm rectangle through this wall, 900 mm from left and 1200 from base.",false,json!({"operation":"create_planar_wall_opening_mm","left_mm":900,"bottom_mm":1200,"width_mm":1500,"height_mm":1500}),"create_planar_wall_opening_mm")];
    for (prompt, empty, decision, expected) in cases.into_iter().take(if embedded { 1 } else { 4 })
    {
        let raw = serde_json::to_vec(&packet(prompt, empty)).unwrap();
        let local = tomoai_core::desktop_session::review(&raw).unwrap();
        assert_eq!(
            local["proposal"]["kind"], "review_only",
            "{prompt}: {local}"
        );
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let p = prompt.to_owned();
        let reply = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            let mut reader = BufReader::new(&s);
            let mut len = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':') {
                    if k.eq_ignore_ascii_case("content-length") {
                        len = v.trim().parse().unwrap();
                    }
                }
            }
            let mut b = vec![0; len];
            reader.read_exact(&mut b).unwrap();
            let req: Value = serde_json::from_slice(&b).unwrap();
            let f = req["messages"][1]["content"].as_str().unwrap();
            assert!(
                !f.contains("private-fixture-document")
                    && !f.contains("private-fixture-session")
                    && !f.contains("selectionVersion")
            );
            let frame: Value = serde_json::from_str(f).unwrap();
            assert_eq!(frame["original"], p);
            assert!(frame["reply_contract"]["exactly_one_json_object"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["operation"] == expected));
            drop(reader);
            let body=json!({"object":"chat.completion","id":"fixture","model":"selected-fixture","choices":[{"index":0,"message":{"role":"assistant","content":decision.to_string()},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}}).to_string();
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        });
        if embedded {
            use tomoai_core::desktop_agent_embedded::{
                DesktopEmbeddedConfig, DesktopSourceContext, EmbeddedDesktopAgentRun,
            };
            let parent = std::env::temp_dir().join(format!(
                "tomoai-selected-embedded-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let config = DesktopEmbeddedConfig {
                native: PathBuf::new(),
                native_sha: String::new(),
                curl: curl.clone(),
                curl_sha: pin.clone(),
                provider: CompatibleProvider::Local { port },
                model: "selected-fixture".into(),
                pdf: None,
                timeout_seconds: 60,
                max_task_tokens: Some(10000),
                max_output_tokens: Some(1000),
            };
            let source = DesktopSourceContext {
                document_id: "private-fixture-document".into(),
                revision: 12,
                selection_ids: vec!["actual-selected-fixture-id".into()],
            };
            let mut stale = source.clone();
            stale.revision += 1;
            assert!(
                EmbeddedDesktopAgentRun::start_selected(&config, &stale, &raw, true, &parent)
                    .is_err()
            );
            assert!(!parent.exists());
            let mut worker =
                EmbeddedDesktopAgentRun::start_selected(&config, &source, &raw, true, &parent)
                    .unwrap();
            assert!(worker.source_matches(&source));
            assert!(!worker.source_matches(&stale));
            let deadline = std::time::Instant::now() + Duration::from_secs(90);
            let status = loop {
                let r = worker.poll();
                if r["state"] != "running" {
                    break r;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(25));
            };
            assert_eq!(status["state"], "selected_proposal_ready", "{status}");
            assert_eq!(
                status["selected_review"]["proposal"]["intent"]["operation"],
                expected
            );
            assert_eq!(
                status["selected_review"]["proposal"]["expected_context"],
                packet(prompt, empty)["snapshot"]
            );
            assert_eq!(status["project_write_authorized"], false);
            assert_eq!(status["selected_review"]["native_invocations"], 0);
            assert_eq!(status["actual_remote_model_calls"], 0);
            assert_eq!(status["provider_boundary_attempts"], 1);
            std::fs::write(
                parent.join("status.json"),
                serde_json::to_vec(&status).unwrap(),
            )
            .unwrap();
            println!("Actual embedded selected scope: {}", parent.display());
            reply.join().unwrap();
            continue;
        }
        let cfg = CompatibleConfig::new(
            CompatibleProvider::Local { port },
            "selected-fixture",
            None,
            60,
        )
        .unwrap()
        .with_non_streaming();
        let mut host =
            CompatibleHost::new(cfg, curl.clone(), pin.clone(), true, CancelToken::default())
                .unwrap();
        let r = host.run_selected_scope(&raw, true).unwrap();
        assert_eq!(r["proposal"]["kind"], "host_preview_required", "{r}");
        assert_eq!(r["proposal"]["intent"]["operation"], expected);
        assert_eq!(
            r["proposal"]["expected_context"],
            packet(prompt, empty)["snapshot"]
        );
        assert_eq!(
            r["proposal"]["requires"],
            json!({"native_preview":true,"explicit_confirmation":true,"single_undo":true})
        );
        assert_eq!(r["execution_authorized"], false);
        assert_eq!(r["native_invocations"], 0);
        assert_eq!(r["model_calls"], 0);
        assert_eq!(r["actual_remote_model_calls"], 0);
        assert_eq!(r["provider_boundary_attempts"], 1);
        assert_eq!(r["mode"], "loopback_response");
        reply.join().unwrap();
    }
}

#[test]
#[ignore = "actual embedded wall deadline with stalled localhost HTTP provider"]
fn embedded_selected_task_deadline_stops_carrier() {
    use tomoai_core::desktop_agent_embedded::*;
    let curl =
        PathBuf::from(std::env::var_os("TOMOAI_SELECTED_CURL").expect("TOMOAI_SELECTED_CURL"));
    let pin = Sha256::digest(std::fs::read(&curl).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut r = BufReader::new(&stream);
        let mut n = 0;
        loop {
            let mut line = String::new();
            assert_ne!(r.read_line(&mut line).unwrap(), 0);
            if line == "\r\n" {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                if k.eq_ignore_ascii_case("content-length") {
                    n = v.trim().parse().unwrap();
                }
            }
        }
        let mut raw = vec![0; n];
        r.read_exact(&mut raw).unwrap();
        assert!(!raw.is_empty());
        drop(r);
        std::thread::sleep(Duration::from_secs(4));
        let _ =
            stream.write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n");
        listener.set_nonblocking(true).unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    });
    let config = DesktopEmbeddedConfig {
        native: PathBuf::new(),
        native_sha: String::new(),
        curl,
        curl_sha: pin,
        provider: CompatibleProvider::Local { port },
        model: "selected-fixture".into(),
        pdf: None,
        timeout_seconds: 2,
        max_task_tokens: Some(10000),
        max_output_tokens: Some(1000),
    };
    let raw = serde_json::to_vec(&packet(
        "Slide the highlighted solid six hundred millimetres along the positive world X axis.",
        false,
    ))
    .unwrap();
    let source = DesktopSourceContext {
        document_id: "private-fixture-document".into(),
        revision: 12,
        selection_ids: vec!["selected-fixture-id".into()],
    };
    let root = std::env::temp_dir().join(format!(
        "tomoai-selected-deadline-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let start = std::time::Instant::now();
    let mut run =
        EmbeddedDesktopAgentRun::start_selected(&config, &source, &raw, true, &root).unwrap();
    let status = loop {
        let r = run.poll();
        if r["state"] != "running" && r["state"] != "cancellation_requested" {
            break r;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(
        start.elapsed() < Duration::from_secs(4),
        "wall budget was not enforced: {status}"
    );
    assert_eq!(status["deadline_reached"], true, "{status}");
    assert_ne!(status["state"], "selected_proposal_ready");
    assert_eq!(status["provider_boundary_attempts"], 1);
    assert_eq!(status["project_write_authorized"], false);
    server.join().unwrap();
}
