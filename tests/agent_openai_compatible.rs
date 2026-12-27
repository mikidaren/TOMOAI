//! Actual pinned curl + local HTTP only. The server is a synthetic SSE protocol
//! fixture, not a real model. Never use provider credentials or internet.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use tomoai_core::{
    agent_loop::LoopHost,
    agent_provider::compatible::{
        CancelToken, CompatibleConfig, CompatibleHost, CompatibleProvider,
    },
};

fn curl() -> (PathBuf, String) {
    let path =
        PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").expect("pinned local curl path"));
    let pin = std::env::var("TOMOAI_COMPAT_CURL_SHA").expect("pinned local curl SHA");
    let observed = Sha256::digest(std::fs::read(&path).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    assert_eq!(pin, observed);
    (path, pin)
}
fn read_request(stream: &TcpStream) -> Value {
    read_request_bounded(stream, 65536)
}
fn read_request_bounded(stream: &TcpStream, max_bytes: usize) -> Value {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert_eq!(line.trim_end(), "POST /v1/chat/completions HTTP/1.1");
    let mut n = None;
    loop {
        line.clear();
        reader.read_line(&mut line).unwrap();
        if line == "\r\n" {
            break;
        }
        let lower = line.to_ascii_lowercase();
        assert!(!lower.starts_with("authorization:"));
        if let Some(s) = lower.strip_prefix("content-length:") {
            n = Some(s.trim().parse::<usize>().unwrap());
        }
    }
    let n = n.unwrap();
    assert!(n < max_bytes);
    let mut body = vec![0; n];
    reader.read_exact(&mut body).unwrap();
    let r: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(r["model"], "fixture");
    assert_eq!(r["stream"], true);
    assert_eq!(r["stream_options"]["include_usage"], true);
    r
}
fn chunk(delta: Value, finish: Value) -> String {
    format!(
        "data: {}\n\n",
        json!({"id":"local-fixture","object":"chat.completion.chunk","model":"fixture","choices":[{"index":0,"delta":delta,"finish_reason":finish}],"usage":null})
    )
}
fn host(port: u16, cancel: CancelToken, seconds: u64) -> CompatibleHost {
    let (path, pin) = curl();
    CompatibleHost::new(
        CompatibleConfig::new(CompatibleProvider::Local { port }, "fixture", None, seconds)
            .unwrap(),
        path,
        pin,
        true,
        cancel,
    )
    .unwrap()
}

// This exercises real local HTTP and receipt accounting, not a real model
// tokenizer. The generic CAD-style payload is synthetic and contains no source files.
#[test]
#[ignore = "requires explicit pinned curl and allowed loopback socket"]
fn actual_curl_task_tokens_not_raw_utf8_frame_bytes() {
    fn frame(target: usize) -> Vec<u8> {
        let mut rows = Vec::new();
        let row = |i: usize| json!({"row_index":i+1,"source_handle_hex":format!("{:x}",i+16),"source_local_curve":{"kind":"line","start":[i*10,0,0],"end":[i*10,1000,0]},"measurement_verified":false});
        let per = serde_json::to_vec(&row(1)).unwrap().len() + 1;
        rows.extend((0..target / per).map(row));
        loop {
            let raw = serde_json::to_vec(
                &json!({"schema":"tomoai.agent-turn/1","observed_generic_source_rows":rows}),
            )
            .unwrap();
            if raw.len() >= target {
                return raw;
            }
            rows.push(row(rows.len()));
        }
    }
    fn reply(s: &mut TcpStream, usage: Option<(u64, u64)>) {
        let mut data = chunk(
            json!({"role":"assistant","content":"{\"type\":\"stop\",\"reason\":\"unsupported\"}"}),
            json!("stop"),
        );
        if let Some((p, c)) = usage {
            data.push_str(&format!("data: {}\n\n",json!({"id":"local-fixture","object":"chat.completion.chunk","model":"fixture","choices":[],"usage":{"prompt_tokens":p,"completion_tokens":c,"total_tokens":p+c}})));
        }
        data.push_str("data: [DONE]\n\n");
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
    }
    let first = frame(60_000);
    let second = frame(153_965);
    let third = frame(6000);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let frames = [first.len(), second.len(), third.len()];
    let server = thread::spawn(move || {
        for (i, usage) in [(24_000, 1000), (52_000, 2000), (71_001, 1)]
            .into_iter()
            .enumerate()
        {
            let (mut s, _) = listener.accept().unwrap();
            let r = read_request_bounded(&s, 256 * 1024);
            assert_eq!(
                r["messages"][1]["content"].as_str().unwrap().len(),
                frames[i]
            );
            assert!(r["max_tokens"].as_u64().unwrap() > 0);
            reply(&mut s, Some(usage));
        }
    });
    let (path, pin) = curl();
    let config = CompatibleConfig::new(CompatibleProvider::Local { port }, "fixture", None, 10)
        .unwrap()
        .with_max_task_tokens(150_000)
        .unwrap()
        .with_max_context_bytes(256 * 1024)
        .unwrap();
    let mut h = CompatibleHost::new(config, path, pin, true, CancelToken::default()).unwrap();
    h.infer(&first, Instant::now() + Duration::from_secs(10), 8192)
        .unwrap();
    assert_eq!(h.remaining_provider_token_budget(), Some(125_000));
    assert!(
        second.len() > 125_000,
        "old byte-as-token reservation would refuse before HTTP"
    );
    h.infer(&second, Instant::now() + Duration::from_secs(10), 8192)
        .unwrap();
    assert_eq!(h.remaining_provider_token_budget(), Some(71_000));
    assert!(h
        .infer(&third, Instant::now() + Duration::from_secs(10), 8192)
        .is_err());
    server.join().unwrap();
    assert!(h
        .infer(b"{}", Instant::now() + Duration::from_secs(10), 8192)
        .is_err());
    let [a, b, c] = h.receipts() else {
        panic!("exactly three actual HTTP receipts")
    };
    assert_eq!(a["state"], "valid_reply");
    assert_eq!(b["state"], "valid_reply");
    assert_eq!(c["state"], "reported_budget_exceeded");
    assert_eq!(b["http_status"], 200);
    assert_eq!(b["remaining_token_budget_before"], 125_000);
    assert_eq!(b["text_context_bytes"], second.len());
    assert_eq!(b["input_reservation_measured_history_samples"], 1);
    assert_eq!(b["input_reservation_is_measured_usage"], false);
    assert_eq!(b["reported_usage"]["total_tokens"], 54_000);
    assert!(b["estimated_input_token_reservation"].as_u64().unwrap() < 125_000);
    assert_eq!(h.remaining_provider_token_budget(), Some(0));
    println!("actual fixture: prior remaining 125000, old text bytes {}, estimated reservation {}, reported next usage 54000; reported overrun 150002, no fourth request",second.len(),b["estimated_input_token_reservation"]);
    // Known valid response but no usage: shared-task mode holds its actual
    // remaining allowance rather than inventing usage or sending a new turn.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        read_request_bounded(&s, 256 * 1024);
        reply(&mut s, None);
    });
    let (path, pin) = curl();
    let config = CompatibleConfig::new(CompatibleProvider::Local { port }, "fixture", None, 10)
        .unwrap()
        .with_max_task_tokens(150_000)
        .unwrap()
        .with_max_context_bytes(256 * 1024)
        .unwrap()
        .with_stop_after_unreported_usage();
    let mut h = CompatibleHost::new(config, path, pin, true, CancelToken::default()).unwrap();
    h.infer(&second, Instant::now() + Duration::from_secs(10), 8192)
        .unwrap();
    server.join().unwrap();
    assert_eq!(h.receipts()[0]["usage_state"], "usage_unavailable");
    assert_eq!(h.receipts()[0]["reported_usage"], Value::Null);
    assert_eq!(h.receipts()[0]["unreported_token_reservation"], 150_000);
    assert_eq!(h.remaining_provider_token_budget(), Some(0));
    assert!(h
        .infer(b"{}", Instant::now() + Duration::from_secs(10), 8192)
        .is_err());
    assert_eq!(h.receipts().len(), 1);
}

#[test]
#[ignore = "requires explicit pinned curl and allowed loopback socket"]
fn actual_curl_sse_transport_reports_real_http_usage_and_fragmented_content() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let r = read_request(&s);
        assert_eq!(r["messages"][1]["content"], "{\"explicit\":true}");
        let first = chunk(
            json!({"role":"assistant","content":"{\"type\":\"stop\","}),
            Value::Null,
        );
        let second = chunk(
            json!({"content":"\"reason\":\"unsupported\"}"}),
            json!("stop"),
        );
        let usage = format!(
            "data: {}\n\n",
            json!({"id":"local-fixture","object":"chat.completion.chunk","model":"fixture","choices":[],"usage":{"prompt_tokens":21,"completion_tokens":11,"total_tokens":32}})
        );
        let data = format!("{first}{second}{usage}data: [DONE]\n\n");
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nX-Request-Id: local-request-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",data.len()).unwrap();
        s.write_all(first.as_bytes()).unwrap();
        s.flush().unwrap();
        thread::sleep(Duration::from_millis(60));
        s.write_all(data.as_bytes().get(first.len()..).unwrap())
            .unwrap();
    });
    let mut h = host(port, CancelToken::default(), 10);
    let out = h
        .infer(
            b"{\"explicit\":true}",
            Instant::now() + Duration::from_secs(10),
            8192,
        )
        .unwrap();
    server.join().unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&out).unwrap(),
        json!({"type":"stop","reason":"unsupported"})
    );
    let [r] = h.receipts() else {
        panic!("one actual transport invocation required")
    };
    assert_eq!(r["state"], "valid_reply");
    assert_eq!(r["http_status"], 200);
    assert_eq!(r["http_request_id"], "local-request-1");
    assert_eq!(r["reported_usage"]["total_tokens"], 32);
    assert!(r["first_content_ms"].as_u64().unwrap() <= r["elapsed_ms"].as_u64().unwrap());
}

#[test]
#[ignore = "requires explicit pinned curl and allowed loopback socket"]
fn actual_curl_cancellation_never_returns_partial_decision_or_retries() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (sent, received) = std::sync::mpsc::channel();
    let server = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        read_request(&s);
        write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{}",
            chunk(json!({"role":"assistant","content":"{"}), Value::Null)
        )
        .unwrap();
        s.flush().unwrap();
        sent.send(()).unwrap();
        thread::sleep(Duration::from_millis(300));
    });
    let token = CancelToken::default();
    let other = token.clone();
    let canceller = thread::spawn(move || {
        received.recv_timeout(Duration::from_secs(5)).unwrap();
        other.cancel();
    });
    let mut h = host(port, token, 10);
    assert!(h
        .infer(b"{}", Instant::now() + Duration::from_secs(10), 8192)
        .is_err());
    canceller.join().unwrap();
    server.join().unwrap();
    let [r] = h.receipts() else {
        panic!("one actual transport invocation required")
    };
    assert_eq!(r["state"], "cancelled_no_replay");
    assert_eq!(r["reported_usage"], Value::Null);
    assert!(h
        .infer(b"{}", Instant::now() + Duration::from_secs(10), 8192)
        .is_err());
    assert_eq!(h.receipts().len(), 1);
}

#[test]
#[ignore = "requires explicit pinned curl and allowed loopback socket"]
fn actual_curl_refusal_missing_usage_and_timeout_are_not_offline_fallbacks() {
    for (kind, expected_state) in [
        ("refusal", "http_refused_no_replay"),
        ("unavailable", "http_refused_no_replay"),
        ("missing_usage", "valid_reply"),
        ("timeout", "timeout_no_replay"),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let server = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(15);
            let mut s = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(e) => panic!("loopback expected: {e}"),
                }
            };
            s.set_nonblocking(false).unwrap();
            read_request(&s);
            match kind {
                "refusal" => {
                    write!(s,"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 7\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}").unwrap();
                }
                "unavailable" => {
                    write!(s,"HTTP/1.1 503 Service Unavailable\r\nRetry-After: Wed, 24 Dec 2026 00:00:00 GMT\r\nContent-Length: 2\r\nConnection: close\r\n\r\n").unwrap();
                    s.write_all(&[0xff, 0]).unwrap();
                }
                "missing_usage" => {
                    let data = format!(
                        "{}data: [DONE]\n\n",
                        chunk(
                            json!({"role":"assistant","content":"```json\n{}\n```"}),
                            json!("stop")
                        )
                    );
                    write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", data.len(),data).unwrap();
                }
                _ => {
                    // A valid TCP request but no HTTP reply before the same deadline.
                    thread::sleep(Duration::from_millis(1300));
                }
            }
        });
        let mut h = host(
            port,
            CancelToken::default(),
            if kind == "timeout" { 1 } else { 10 },
        );
        let reply = h.infer(b"{}", Instant::now() + Duration::from_secs(10), 8192);
        if kind == "missing_usage" {
            assert_eq!(reply.unwrap(), b"{}");
        } else {
            assert!(reply.is_err());
        }
        server.join().unwrap();
        let [r] = h.receipts() else {
            panic!("one actual transport attempt")
        };
        assert_eq!(r["state"], expected_state, "{kind}: {r}");
        assert_eq!(r["reported_usage"], Value::Null);
        if kind == "refusal" {
            assert_eq!(r["http_status"], 429);
            assert_eq!(r["retry_after_reported_seconds"], 7);
            assert_eq!(r["automatic_retry_authorized"], false);
        }
        if kind == "unavailable" {
            assert_eq!(r["http_status"], 503);
            assert_eq!(
                r["provider_http_refusal_kind"],
                "service_unavailable_response"
            );
            assert_eq!(r["retry_after_reported_seconds"], Value::Null);
            assert_eq!(r["automatic_retry_authorized"], false);
        }
        if kind == "missing_usage" {
            assert_eq!(r["http_status"], 200);
            assert_eq!(r["usage_complete"], false);
            assert_eq!(r["usage_state"], "usage_unavailable");
            continue;
        }
        assert!(h
            .infer(b"{}", Instant::now() + Duration::from_secs(10), 8192)
            .is_err());
        assert_eq!(h.receipts().len(), 1);
    }
}

#[test]
#[ignore = "requires explicit pinned curl and allowed loopback socket"]
fn actual_compatible_sse_agent_selects_real_local_mcp_receipt() {
    actual_two_turn(false, false);
}

#[cfg(unix)]
#[test]
#[ignore = "requires explicit pinned curl and allowed loopback socket"]
fn actual_carrier_pin_mutation_blocks_second_boundary() {
    actual_two_turn(true, false);
}

struct TestCarrierDir(PathBuf);
impl Drop for TestCarrierDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
#[test]
#[ignore = "requires explicit pinned curl and allowed loopback socket"]
fn actual_compatible_sse_missing_usage_still_finishes_real_mcp_receipt() {
    actual_two_turn(false, true);
}
fn actual_two_turn(mutate: bool, missing_final_usage: bool) {
    let (original, pin) = curl();
    let scratch = if mutate {
        let p = std::env::temp_dir().join(format!(
            "tomoai-carrier-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&p).unwrap();
        let guard = TestCarrierDir(p);
        std::fs::copy(&original, guard.0.join("curl")).unwrap();
        Some(guard)
    } else {
        None
    };
    let carrier = scratch
        .as_ref()
        .map(|p| p.0.join("curl"))
        .unwrap_or(original);
    let mutate_path = mutate.then(|| carrier.clone());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        for turn in 0..if mutate { 1 } else { 2 } {
            let (mut s, _) = listener.accept().unwrap();
            let r = read_request(&s);
            let frame: Value =
                serde_json::from_str(r["messages"][1]["content"].as_str().unwrap()).unwrap();
            assert_eq!(frame["schema"], "tomoai.agent-turn/1");
            let decision = if turn == 0 {
                assert!(frame["offers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|x| x["tool"] == "component_layout"));
                let part = |key: &str, origin: [i64; 3], size: [i64; 3]| json!({"key":key,"role":"wall","material":"stone","rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"public numeric control fixture"});
                json!({"type":"call","tool":"component_layout","arguments":{"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"entry-control","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[190,180,160]}],"prototypes":[{"key":"entry","extent_mm":[3000,2800,3400],"parts":[part("left",[0,0,0],[400,300,3000]),part("right",[2600,0,0],[400,300,3000]),part("lintel",[0,0,3000],[3000,300,400])],"protected_voids":[{"origin_mm":[400,0,0],"size_mm":[2200,300,3000]}]}],"instances":[{"key":"a","prototype":"entry","group":"entry-group","origin_mm":[0,0,0]},{"key":"b","prototype":"entry","group":"entry-group","origin_mm":[3700,0,0]}]}})
            } else {
                let actual = frame["observations"].as_array().unwrap().last().unwrap();
                let id = actual["receipt_id"]
                    .as_u64()
                    .expect("actual same-run receipt ID");
                json!({"type":"finish","receipt_id":id})
            };
            if let Some(p) = &mutate_path {
                std::fs::rename(p, p.with_extension("old")).unwrap();
                std::fs::write(p, b"test-only non-executable replacement").unwrap();
            }
            let usage = if missing_final_usage && turn == 1 {
                String::new()
            } else {
                format!(
                    "data: {}\n\n",
                    json!({"id":"local-fixture","object":"chat.completion.chunk","model":"fixture","choices":[],"usage":{"prompt_tokens":20,"completion_tokens":10,"total_tokens":30}})
                )
            };
            let data = format!(
                "{}{usage}data: [DONE]\n\n",
                chunk(
                    json!({"role":"assistant","content":decision.to_string()}),
                    json!("stop")
                )
            );
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
        }
        listener
    });
    let mut h = CompatibleHost::new(
        CompatibleConfig::new(CompatibleProvider::Local { port }, "fixture", None, 10).unwrap(),
        carrier,
        pin,
        true,
        CancelToken::default(),
    )
    .unwrap();
    let out = h.run("请做一个可编辑的概念模型。设计一个虚构火车站入口，便于调整。");
    assert_eq!(out["mode"], "loopback_response", "{out}");
    assert_eq!(out["provider_boundary_attempts"], 2);
    if mutate {
        assert_eq!(out["outcome"]["state"], "stopped", "{out}");
        assert_eq!(out["outcome"]["fault"]["code"], "incompatible_host");
        assert_eq!(
            out["outcome"]["fault"]["message"],
            "compatible curl pin mismatch"
        );
        let rs = out["provider_http_receipts"].as_array().unwrap();
        assert_eq!(rs.len(), 1);
        assert_eq!(rs[0]["state"], "valid_reply");
        assert_eq!(rs[0]["http_status"], 200);
        assert_eq!(out["total_reported_tokens"], 30);
        assert_eq!(out["provider_streams_complete"], false);
        assert_eq!(out["token_usage_complete"], false);
        assert_eq!(out["actual_remote_model_calls"], 0);
        assert_eq!(out["native_draft"], Value::Null);
        assert_eq!(out["actual_geometry_generated"], false);
        assert_eq!(out["automatic_replay_authorized"], false);
        let listener = server.join().unwrap();
        listener.set_nonblocking(true).unwrap();
        assert!(matches!(listener.accept(),Err(ref e) if e.kind()==std::io::ErrorKind::WouldBlock));
        return;
    }
    assert_eq!(out["outcome"]["state"], "prepared_draft", "{out}");
    assert_eq!(out["provider_streams_complete"], true);
    assert_eq!(
        out["total_reported_tokens"],
        if missing_final_usage { 30 } else { 60 }
    );
    assert_eq!(out["token_usage_complete"], !missing_final_usage);
    assert_eq!(out["actual_remote_model_calls"], 0);
    assert_eq!(out["actual_geometry_generated"], false);
    assert_eq!(out["prepared_draft"]["execution_authorized"], false);
    server.join().unwrap();
}
