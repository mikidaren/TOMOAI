//! Real CLI subprocess contract. All provider replies are explicit local
//! protocol fixtures; no real credentials, private prompt or Internet. Native
//! geometry occurs only in explicitly pinned and authorized opt-in tests.
use serde_json::{json, Value};
use std::{
    ffi::OsString,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
const PROMPT: &str = "请做一个可编辑的概念模型。设计一个虚构火车站入口，便于调整。";

fn child(args: &[OsString]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tomoai"));
    c.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Never rely on any credential that may be configured on the test machine.
    for key in [
        "OPENAI_API_KEY",
        "DEEPSEEK_API_KEY",
        "OPENROUTER_API_KEY",
        "GEMINI_API_KEY",
        "OPENCODE_API_KEY",
    ] {
        c.env_remove(key);
    }
    c
}
fn invoke(mut c: Command, prompt: &str) -> (i32, Value) {
    let mut p = c.spawn().unwrap();
    p.stdin
        .take()
        .unwrap()
        .write_all(prompt.as_bytes())
        .unwrap();
    let out = p.wait_with_output().unwrap();
    assert!(out.stderr.is_empty(), "{:?}", out.stderr);
    (
        out.status.code().unwrap(),
        serde_json::from_slice(&out.stdout).unwrap(),
    )
}
fn basic(provider: &str, curl: PathBuf, pin: &str) -> Vec<OsString> {
    vec![
        "agent-compatible-plan".into(),
        "--provider".into(),
        provider.into(),
        "--model".into(),
        "fixture".into(),
        "--curl".into(),
        curl.into_os_string(),
        "--curl-sha256".into(),
        pin.into(),
    ]
}
fn dummy() -> PathBuf {
    std::env::temp_dir().join("nonexistent-tomoai-compatible-carrier")
}

#[test]
fn exact_cli_missing_key_and_denied_text_use_only_actual_offline_ask() {
    let mut a = basic("deepseek", dummy(), &"0".repeat(64));
    a.push("--allow-public-text".into());
    let (rc, r) = invoke(child(&a), "把选中的柱排一排。");
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "offline_fallback");
    assert_eq!(r["reason"], "credential_unavailable");
    assert_eq!(r["actual_provider_attempts"], 0);
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["reported_usage"], Value::Null);
    assert_eq!(r["local_outcome"]["outcome"]["kind"], "local_clarify");
    assert_eq!(r["actual_geometry_generated"], false);
    a.pop();
    let mut c = child(&a);
    // Invalid synthetic credential proves no credential read on denied route.
    c.env("DEEPSEEK_API_KEY", "invalid synthetic key");
    let (rc, r) = invoke(c, "把选中的柱排一排。");
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["reason"], "text_egress_not_authorized");
    assert_eq!(r["actual_provider_attempts"], 0);
}

#[test]
fn exact_cli_refuses_unexpected_paths_keys_and_native_authority_in_plan() {
    for extra in [
        vec!["--api-key", "forbidden-test-value"],
        vec!["--endpoint", "http://127.0.0.1:1000"],
        vec!["--provider", "gemini"],
        vec!["--local-port", "8000"],
        vec!["--timeout-seconds", "0"],
        vec!["--timeout-seconds", "+1"],
        vec!["--allow-isolated-draft"],
        vec!["--allow-researched-assumption-draft"],
        vec!["--native-cli", "unexpected"],
    ] {
        let mut a = basic("deepseek", dummy(), &"0".repeat(64));
        a.extend(extra.into_iter().map(OsString::from));
        let (rc, r) = invoke(child(&a), PROMPT);
        assert_eq!(rc, 2, "{r}");
        assert_eq!(r["ok"], false);
        assert!(!r.to_string().contains("forbidden-test-value"));
    }
    let a = basic("local", dummy(), &"0".repeat(64));
    assert_eq!(invoke(child(&a), PROMPT).0, 2);
}

fn loopback_args(port: u16) -> Vec<OsString> {
    let curl = PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap());
    let pin = std::env::var("TOMOAI_COMPAT_CURL_SHA").unwrap();
    let mut args = basic("local", curl, &pin);
    args.extend([
        "--local-port".into(),
        port.to_string().into(),
        "--allow-public-text".into(),
        "--timeout-seconds".into(),
        "10".into(),
    ]);
    args
}
fn request(s: &TcpStream) -> Value {
    request_with_schema(s, "tomoai.agent-turn/1")
}
fn request_with_schema(s: &TcpStream, schema: &str) -> Value {
    request_body_with_schema(s, schema).0
}
fn request_body_with_schema(s: &TcpStream, schema: &str) -> (Value, Value, usize) {
    request_body_with_protocol(s, schema, true)
}
fn request_body_with_protocol(
    s: &TcpStream,
    schema: &str,
    streaming: bool,
) -> (Value, Value, usize) {
    request_body_with_protocol_limit(s, schema, streaming, 128 * 1024)
}
fn request_body_with_protocol_limit(
    s: &TcpStream,
    schema: &str,
    streaming: bool,
    limit: usize,
) -> (Value, Value, usize) {
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut r = BufReader::new(s);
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
        let lower = line.to_ascii_lowercase();
        assert!(!lower.starts_with("authorization:"));
        if let Some(n) = lower.strip_prefix("content-length:") {
            len = Some(n.trim().parse::<usize>().unwrap());
        }
    }
    let n = len.unwrap();
    assert!(n < limit);
    let mut body = vec![0; n];
    r.read_exact(&mut body).unwrap();
    let req: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(req["stream"], streaming);
    if streaming {
        assert_eq!(req["stream_options"]["include_usage"], true);
    } else {
        assert!(req.get("stream_options").is_none());
    }
    let content = &req["messages"][1]["content"];
    let frame: Value = serde_json::from_str(
        content
            .as_str()
            .or_else(|| content[0]["text"].as_str())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(frame["schema"], schema);
    (frame, req, n)
}
fn chunk(content: &str, finish: Value) -> String {
    format!(
        "data: {}\n\n",
        json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[{"index":0,"delta":{"role":"assistant","content":content},"finish_reason":finish}],"usage":null})
    )
}
#[test]
#[ignore = "requires pinned local curl and loopback"]
fn actual_cli_local_stream_keeps_usage_and_never_calls_remote_model() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let a = loopback_args(port);
    let t = thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let f = request(&s);
        assert_eq!(f["original"], PROMPT);
        let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":12,"completion_tokens":8,"total_tokens":20}});
        let data = format!(
            "{}data: {}\n\ndata: [DONE]\n\n",
            chunk(
                "{\"type\":\"stop\",\"reason\":\"unsupported\"}",
                json!("stop")
            ),
            usage
        );
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
    });
    let (rc, r) = invoke(child(&a), PROMPT);
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "loopback_response");
    assert_eq!(r["outcome"]["state"], "stopped");
    assert_eq!(r["provider_boundary_attempts"], 1);
    assert_eq!(r["total_reported_tokens"], 20);
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["transport_scope"], "configured_loopback_service");
    assert_eq!(r["actual_geometry_generated"], false);
    t.join().unwrap();
}

#[test]
#[ignore = "requires pinned local curl and loopback"]
fn actual_cli_logical_500k_clamps_wire_and_reports_real_usage() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut args = loopback_args(listener.local_addr().unwrap().port());
    args.extend([
        "--max-output-tokens".into(),
        "500000".into(),
        "--time-budget-seconds".into(),
        "10800".into(),
    ]);
    let server = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let (frame, request, _) = request_body_with_schema(&s, "tomoai.agent-turn/1");
        assert_eq!(frame["original"], PROMPT);
        assert_eq!(frame["task_time_limit_seconds"], 10800);
        assert_eq!(request["max_tokens"], 32768); // actual local compatibility ceiling, not a fabricated Go call
        assert!(request["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("logical max output per call is 500000; provider/model ceiling is 32768"));
        let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":12,"completion_tokens":8,"total_tokens":20}});
        let body = format!(
            "{}data: {}\n\ndata: [DONE]\n\n",
            chunk(
                "{\"type\":\"stop\",\"reason\":\"unsupported\"}",
                json!("stop")
            ),
            usage
        );
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
    });
    let (rc, r) = invoke(child(&args), PROMPT);
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["total_reported_tokens"], 20);
    let receipt = &r["provider_http_receipts"][0];
    assert_eq!(receipt["logical_output_token_ceiling"], 500000);
    assert_eq!(receipt["provider_output_token_ceiling"], 32768);
    assert_eq!(receipt["requested_output_token_ceiling"], 32768);
    assert_eq!(receipt["task_time_budget_seconds"], 10800);
    assert_eq!(receipt["usage_complete"], true);
    server.join().unwrap();
}
#[test]
#[ignore = "requires pinned local curl and loopback"]
fn actual_cli_explicit_complete_json_preserves_usage_and_no_replay() {
    for (streaming, finish, usage, decision, admitted) in [
        (
            false,
            "stop",
            json!({"prompt_tokens":12,"completion_tokens":8,"total_tokens":20}),
            true,
            true,
        ),
        (false, "stop", Value::Null, true, true),
        (
            false,
            "length",
            json!({"prompt_tokens":12,"completion_tokens":8,"total_tokens":20}),
            true,
            false,
        ),
        (false, "stop", Value::Null, false, false),
        (true, "stop", Value::Null, false, false),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut args = loopback_args(listener.local_addr().unwrap().port());
        if !streaming {
            args.push("--non-streaming".into());
        }
        let expect_usage = usage.clone();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let (_, request, _) =
                request_body_with_protocol(&socket, "tomoai.agent-turn/1", streaming);
            assert_eq!(request["stream"], streaming);
            let content = if decision {
                "{\"type\":\"stop\",\"reason\":\"unsupported\"}"
            } else {
                "{\"type\":"
            };
            let body = if streaming {
                chunk(content, json!(finish)) // Deliberately missing [DONE].
            } else {
                json!({"object":"chat.completion","id":"fixture-complete","model":"fixture","choices":[{"index":0,"message":{"role":"assistant","content":content,"reasoning_content":"do not expose"},"finish_reason":finish}],"usage":usage}).to_string()
            };
            let media = if streaming {
                "text/event-stream"
            } else {
                "application/json"
            };
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: {media}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        });
        let (rc, output) = invoke(child(&args), PROMPT);
        server.join().unwrap();
        assert_eq!(rc, 0, "{output}");
        assert_eq!(output["provider_boundary_attempts"], 1);
        let receipt = &output["provider_http_receipts"][0];
        assert_eq!(receipt["http_status"], 200);
        assert_eq!(
            receipt["state"],
            if admitted {
                "valid_reply"
            } else {
                "invalid_stream_no_replay"
            }
        );
        if !streaming {
            assert_eq!(receipt["response_protocol"], "complete_json");
        } else {
            assert_eq!(receipt["sse_terminal"]["done"], false);
            assert_eq!(receipt["sse_terminal"]["finish_seen"], true);
            assert!(receipt["sse_terminal"]["content_bytes"].as_u64().unwrap() > 0);
        }
        assert_eq!(receipt["reported_usage"], expect_usage);
        assert_eq!(output["actual_geometry_generated"], false);
        assert_eq!(output["automatic_replay_authorized"], false);
        assert!(!output.to_string().contains("do not expose"));
        if admitted {
            assert_eq!(output["actual_remote_model_calls"], 0);
        }
    }
}

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let p = std::env::temp_dir().join(format!(
            "tomoai-compatible-cancel-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&p).unwrap();
        Self(p.canonicalize().unwrap())
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
#[ignore = "requires pinned local curl and loopback"]
fn actual_cli_cancel_signal_preserves_unknown_usage_and_never_replays() {
    let tmp = Temp::new();
    let flag = tmp.0.join("cancel");
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let mut a = loopback_args(port);
    a.extend(["--cancel-file".into(), flag.clone().into_os_string()]);
    let t = thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        request(&s);
        write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{}",
            chunk("{", Value::Null)
        )
        .unwrap();
        s.flush().unwrap();
        fs::write(flag, b"explicit local test cancellation").unwrap();
        thread::sleep(Duration::from_millis(300));
    });
    let (rc, r) = invoke(child(&a), PROMPT);
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "provider_attempt_unverified");
    assert_eq!(r["provider_http_receipts"].as_array().unwrap().len(), 1);
    let reply = &r["provider_http_receipts"][0];
    assert_eq!(reply["state"], "cancelled_no_replay");
    assert_eq!(reply["reported_usage"], Value::Null);
    assert_eq!(r["actual_geometry_generated"], false);
    assert_eq!(r["automatic_replay_authorized"], false);
    t.join().unwrap();
}

#[test]
fn research_flags_are_host_only_and_missing_key_does_not_search() {
    let t = Temp::new();
    let root = t.0.join("research");
    fs::create_dir(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let prompt = "请根据公开资料把示例图书馆建成可编辑建筑，保留架空柱。";
    let mut base = basic("deepseek", dummy(), &"0".repeat(64));
    base.push("--allow-public-text".into());
    for extra in [
        vec!["--allow-public-research".into()],
        vec!["--research-root".into(), root.clone().into_os_string()],
        vec!["--pdf-text-tool-sha256".into(), "0".repeat(64).into()],
        vec![
            "--allow-public-research".into(),
            "--research-root".into(),
            root.clone().into_os_string(),
            "--pdf-text-tool".into(),
            dummy().into_os_string(),
        ],
    ] {
        let mut a = base.clone();
        a.extend(extra);
        assert_eq!(invoke(child(&a), prompt).0, 2);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    }
    let mut a = base.clone();
    a.extend([
        "--allow-public-research".into(),
        "--research-root".into(),
        root.clone().into_os_string(),
    ]);
    let (rc, r) = invoke(child(&a), prompt);
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "offline_fallback");
    assert_eq!(r["actual_provider_attempts"], 0);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    let mut bad = a;
    bad.extend([
        "--pdf-text-tool".into(),
        dummy().into_os_string(),
        "--pdf-text-tool-sha256".into(),
        "0".repeat(64).into(),
    ]);
    let (rc, r) = invoke(child(&bad), prompt);
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "offline_fallback");
    assert_eq!(r["actual_provider_attempts"], 0);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
}

#[test]
fn public_named_visual_reference_intake_discloses_only_subject_without_model() {
    for (name, prompt) in [
        ("法国马赛公寓", "请上网收集公开资料，帮我做法国马赛公寓的可编辑建筑模型。以真实实体照片和可用图纸为参考，允许有依据的可调概念假设，不要求测绘级一比一。请自主完成资料查找和建模，不是效果图。"),
        ("海湾音乐厅", "请搜索公开建筑资料，帮我建立海湾音乐厅的可编辑概念建筑模型。以公开照片和公开图纸为参考，可以采用合理的概念假设，无需精确还原。"),
    ] {
        let (rc, a) = invoke(child(&["ask".into()]), prompt);
        assert_eq!(rc, 0, "{a}");
        assert_eq!(a["outcome"]["kind"], "goal_intake", "{a}");
        assert_eq!(a["outcome"]["goal"]["goalKind"], "reference_reconstruction");
        assert_eq!(a["outcome"]["goal"]["source"], "public_research");
        assert_eq!(a["outcome"]["goal"]["requestedFidelity"], "evidence_bounded");
        assert_eq!(a["networkCalls"], 0);
        assert_eq!(a["modelCalls"], 0);
        let req = json!({"schema":"tomoai.reference-public-discovery/1","prompt":prompt,"allow_named_public_fallback":true});
        let (rc, r) = invoke(child(&["prepare-public-reference-discovery".into()]), &req.to_string());
        assert_eq!(rc, 0, "{r}");
        assert_eq!(r["disclosure_manifest"]["public_query"], name);
        assert_eq!(r["full_prompt_not_in_disclosure"], true);
        assert_eq!(r["requires_operator_disclosure_approval"], true);
        assert_eq!(r["actual_network_calls"], 0);
        assert_eq!(r["actual_model_calls"], 0);
        assert_eq!(r["execution_authorized"], false);
        let mut wrong = req.clone();
        wrong["public_subject"] = json!("另一个建筑");
        assert_eq!(invoke(child(&["prepare-public-reference-discovery".into()]), &wrong.to_string()).0, 2);

        for tail in ["请同时做蓝湖图书馆的可编辑建筑模型。", "必须按实景一比一精确还原。", "不允许任何假设。", "使用我的私有图纸。", "禁止联网。"] {
            let req = json!({"schema":"tomoai.reference-public-discovery/1","prompt":format!("{prompt}{tail}"),"allow_named_public_fallback":true});
            let (rc, r) = invoke(child(&["prepare-public-reference-discovery".into()]), &req.to_string());
            assert_eq!(rc, 2, "{tail}: {r}");
        }
    }
}

#[test]
fn natural_named_source_request_and_explicit_photo_fallback_stay_evidence_bound() {
    let cases=[
        ("法国马赛公寓","请上网收集法国马赛公寓的可信公开照片和资料，帮我做一个可编辑的建筑概念模型，以真实实体公开照片和可用图纸为参考。允许有依据的可调概念假设，不要求测绘级一比一。照片不足也可以先按实际取得的公开资料完成可调草案，明确假设。请自主搜资料并建模，不是效果图。"),
        ("海湾音乐厅","请搜集海湾音乐厅的可信公开照片和资料，制作一份可编辑建筑概念模型，参照可用公开照片和公开图纸。允许合理的概念假设，无需精确还原。如果没有足够的公开照片仍可以依据已获得的公开资料生成可编辑概念模型。"),
    ];
    for (name, prompt) in cases {
        let (rc, r) = invoke(child(&["ask".into()]), prompt);
        assert_eq!(rc, 0, "{r}");
        assert_eq!(r["outcome"]["kind"], "goal_intake", "{r}");
        let g = &r["outcome"]["goal"];
        assert_eq!(g["goalKind"], "reference_reconstruction");
        assert_eq!(g["source"], "public_research");
        assert_eq!(g["requestedFidelity"], "evidence_bounded");
        assert_eq!(g["userGoal"], prompt);
        assert_eq!(r["networkCalls"], 0);
        let req = json!({"schema":"tomoai.reference-public-discovery/1","prompt":prompt,"allow_named_public_fallback":true});
        let (rc, p) = invoke(
            child(&["prepare-public-reference-discovery".into()]),
            &req.to_string(),
        );
        assert_eq!(rc, 0, "{p}");
        assert_eq!(p["disclosure_manifest"]["public_query"], name);
        assert_eq!(p["actual_network_calls"], 0);
        assert_eq!(p["execution_authorized"], false);
        for tail in [
            "必须按现状测绘级一比一。",
            "不允许任何假设。",
            "请使用我的私有图纸。",
            "同时制作红湖博物馆的可编辑建筑模型。",
            "请上网收集红湖博物馆的公开照片和资料。",
        ] {
            let req = json!({"schema":"tomoai.reference-public-discovery/1","prompt":format!("{prompt}{tail}"),"allow_named_public_fallback":true});
            let (rc, res) = invoke(
                child(&["prepare-public-reference-discovery".into()]),
                &req.to_string(),
            );
            assert_eq!(rc, 2, "{tail}: {res}");
        }
    }
}

// Ordinary absolute Windows paths are the inputs users actually paste into CMD/PowerShell.
#[cfg(windows)]
#[test]
fn ordinary_windows_research_root_keeps_offline_and_separation_guards() {
    let t = Temp::new();
    let root = t.0.join("research");
    fs::create_dir(&root).unwrap();
    let ordinary = PathBuf::from(root.to_str().unwrap().strip_prefix(r"\\?\").unwrap());
    assert!(ordinary.is_absolute());
    assert_ne!(ordinary, ordinary.canonicalize().unwrap());

    let mut a = basic("deepseek", dummy(), &"0".repeat(64));
    a.extend([
        "--allow-public-text".into(),
        "--allow-public-research".into(),
        "--research-root".into(),
        ordinary.clone().into_os_string(),
    ]);
    let prompt = "Find public sources about an example municipal library and make a concept.";
    let (rc, r) = invoke(child(&a), prompt);
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "offline_fallback");
    assert_eq!(r["actual_provider_attempts"], 0);
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);

    // Research and cancellation are compared after both paths canonicalize.
    let mut overlap = a.clone();
    overlap.extend([
        "--cancel-file".into(),
        ordinary.join("cancel").into_os_string(),
    ]);
    assert_eq!(invoke(child(&overlap), prompt).0, 2);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);

    // The researched-build CLI also canonicalizes an ordinary pinned native
    // file. No provider credential means this file must never be launched.
    use sha2::{Digest, Sha256};
    let native_bytes = b"local preflight only, never executed";
    let native = ordinary.parent().unwrap().join("native.exe");
    fs::write(&native, native_bytes).unwrap();
    let native_pin: String = Sha256::digest(native_bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let output = ordinary.parent().unwrap().join("draft");
    let mut build = a.clone();
    build[0] = "agent-compatible-build".into();
    build.extend([
        "--allow-isolated-draft".into(),
        "--allow-researched-assumption-draft".into(),
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        native_pin.into(),
        "--out".into(),
        output.clone().into_os_string(),
    ]);
    let (rc, r) = invoke(child(&build), prompt);
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "offline_fallback");
    assert_eq!(r["actual_provider_attempts"], 0);
    assert!(!output.exists());
    let mut wrong_pin = build.clone();
    let i = wrong_pin
        .iter()
        .position(|x| x == "--native-sha256")
        .unwrap();
    wrong_pin[i + 1] = "0".repeat(64).into();
    assert_eq!(invoke(child(&wrong_pin), prompt).0, 2);
    assert!(!output.exists());

    fs::write(root.join("existing"), b"keep").unwrap();
    assert_eq!(invoke(child(&a), prompt).0, 2);
    assert_eq!(fs::read(root.join("existing")).unwrap(), b"keep");
}

/// Actual process/localhost SSE -> product Agent -> real MCP -> pinned local
/// source carrier fixture. The public HTTP marker is synthetic; no Internet.
#[cfg(unix)]
#[test]
#[ignore = "requires pinned curl, local socket, and local pinned PDF tool"]
fn actual_cli_research_offer_selects_returned_source_with_no_external_model() {
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::PermissionsExt;
    let t = Temp::new();
    let root = t.0.join("research");
    fs::create_dir(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let public_fixture = t.0.join("search.json");
    fs::write(&public_fixture,serde_json::to_vec(&json!({"pages":[{"id":77,"key":"Example_Gallery","title":"Example Gallery","description":"Synthetic public candidate"}]})).unwrap()).unwrap();
    let curl = fs::canonicalize(PathBuf::from(
        std::env::var_os("TOMOAI_COMPAT_CURL").unwrap(),
    ))
    .unwrap();
    let curl_pin = std::env::var("TOMOAI_COMPAT_CURL_SHA").unwrap();
    let hash = |b: &[u8]| {
        Sha256::digest(b)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect::<String>()
    };
    assert_eq!(hash(&fs::read(&curl).unwrap()), curl_pin);
    assert!(
        !curl.to_string_lossy().contains('\'') && !public_fixture.to_string_lossy().contains('\'')
    );
    let carrier = t.0.join("test-carrier");
    // Only the approved local provider request uses actual curl. All source
    // network operations are fixture data or explicit refusal.
    fs::write(&carrier,format!("#!/bin/sh\nif [ \"$#\" = 3 ] && [ \"$1\" = -q ] && [ \"$2\" = --config ] && [ \"$3\" = - ]; then exec '{}' \"$@\"; fi\ncase \"$*\" in\n*/search/page*) /bin/cat '{}'; printf '\\nTOMOAI_HTTP:200';;\n*) exit 63;;\nesac\n",curl.display(),public_fixture.display())).unwrap();
    fs::set_permissions(&carrier, fs::Permissions::from_mode(0o700)).unwrap();
    let pin = hash(&fs::read(&carrier).unwrap());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let mut a = basic("local", carrier, &pin);
    a.extend([
        "--local-port".into(),
        port.to_string().into(),
        "--allow-public-text".into(),
        "--allow-public-research".into(),
        "--research-root".into(),
        root.clone().into_os_string(),
        "--pdf-text-tool".into(),
        std::env::var_os("TOMOAI_TEST_PDF_TOOL").unwrap(),
        "--pdf-text-tool-sha256".into(),
        std::env::var("TOMOAI_TEST_PDF_SHA").unwrap().into(),
        "--timeout-seconds".into(),
        "20".into(),
    ]);
    let prompt = "请根据公开资料把示例图书馆建成可编辑建筑，保留架空柱。";
    let server = thread::spawn(move || {
        for n in 0..2 {
            let (mut s, _) = l.accept().unwrap();
            let f = request(&s);
            assert_eq!(f["original"], prompt);
            let invoke = if n == 0 {
                let tool = f["offers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|x| x["tool"] == "public_research")
                    .expect("real tool offer");
                let schema = tool["inputSchema"].to_string();
                assert!(schema.contains("derive_pdf") && schema.contains("inspect_image"));
                json!({"type":"call","tool":"public_research","arguments":{"operation":"search"}})
            } else {
                let o =
                    f["observations"].as_array().unwrap().last().unwrap()["observation"].clone();
                assert_eq!(o["candidates"][0]["page_id"], 77); // fixture authored source returned through actual MCP
                json!({"type":"stop","reason":"need_user_choice"})
            };
            let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":12,"completion_tokens":8,"total_tokens":20}});
            let data = format!(
                "{}data: {}\n\ndata: [DONE]\n\n",
                chunk(&invoke.to_string(), json!("stop")),
                usage
            );
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
        }
    });
    let (rc, r) = invoke(child(&a), prompt);
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["transport_scope"], "configured_loopback_service");
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["actual_geometry_generated"], false);
    assert_eq!(r["provider_boundary_attempts"], 2);
    assert_eq!(r["total_reported_tokens"], 40);
    assert_eq!(
        r["mcp_journal"]["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["event"] == "public_research_observation")
            .count(),
        1
    );
    server.join().unwrap();
}

#[test]
#[ignore = "requires pinned local curl and native CLI, allowed loopback, fresh isolated output"]
fn actual_cli_sse_selects_parametric_receipt_and_builds_native_once() {
    run_parametric_cli(None, false, PARAMETRIC_PROMPT);
}
#[test]
#[ignore = "requires pinned native and curl, fresh native and preview output"]
fn actual_cli_sse_parametric_auto_preview() {
    let preview = PathBuf::from(std::env::var_os("TOMOAI_BUILDING_SSE_PREVIEW_OUT").unwrap());
    run_parametric_cli(Some(preview), false, PARAMETRIC_PROMPT);
}
#[test]
#[ignore = "actual pinned CLI/native and local synthetic provider; desktop background bridge"]
fn actual_desktop_agent_run_parametric_preview() {
    run_parametric_cli(None, true, PARAMETRIC_PROMPT);
}
const PARAMETRIC_PROMPT:&str="请做一个可编辑的概念模型。两层住宅，架空底层、重复单元、两种开洞，便于我继续调整，不用查网络资料。明确使用 parametric_building/2 共享墙住宅参数模板。";
#[test]
#[ignore = "pinned local curl and native, synthetic decisions only"]
fn actual_cli_explicit_shared_wall_template_uses_parametric_offer() {
    run_parametric_cli(
        None,
        false,
        "帮我做一栋两层共享墙的住宅。明确使用 parametric_building/2 共享墙住宅参数模板。",
    );
}
#[test]
fn actual_cli_designer_natural_wish_routes_without_model_consent() {
    for (prompt, kind, fields) in [
        (
            "帮我做一栋两层共享墙的住宅",
            "concept_draft_intake",
            json!(null),
        ),
        (
            "我有大概照片，先出可编辑概念",
            "goal_clarify",
            json!(["input_source"]),
        ),
        (
            "严格按实景还原",
            "goal_clarify",
            json!(["reference_subject", "input_source"]),
        ),
    ] {
        let (rc, ask) = invoke(child(&["ask".into()]), prompt);
        assert_eq!(rc, 0, "{ask}");
        assert_eq!(ask["outcome"]["kind"], kind);
        if !fields.is_null() {
            assert_eq!(ask["outcome"]["fields"], fields);
        }
        let a = basic("deepseek", dummy(), &"0".repeat(64));
        let (rc, r) = invoke(child(&a), prompt);
        assert_eq!(rc, 0, "{r}");
        assert_eq!(r["mode"], "offline_fallback");
        assert_eq!(r["actual_provider_attempts"], 0);
        assert_eq!(r["local_outcome"], ask);
    }
}
#[test]
#[ignore = "requires pinned local curl; clarification must not call even the local service"]
fn actual_cli_photo_and_strict_goal_clarification_is_visible_without_model() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    for q in ["我有大概照片，先出可编辑概念", "严格按实景还原"] {
        let (_, ask) = invoke(child(&["ask".into()]), q);
        let a = loopback_args(l.local_addr().unwrap().port());
        let (rc, r) = invoke(child(&a), q);
        assert_eq!(rc, 0, "{r}");
        assert_eq!(r["mode"], "local_only");
        assert_eq!(r["provider_boundary_attempts"], 0);
        assert_eq!(r["actual_geometry_generated"], false);
        let c = &r["mcp_journal"]["local_clarification"];
        assert_eq!(c["question"], ask["outcome"]["message"]);
        assert_eq!(c["fields"], ask["outcome"]["fields"]);
        assert_eq!(c["candidate"], "reference_reconstruction");
        assert_eq!(c["execution_authorized"], false);
        assert!(matches!(l.accept(),Err(ref e) if e.kind()==std::io::ErrorKind::WouldBlock));
    }
}
fn run_parametric_cli(preview: Option<PathBuf>, bridge: bool, prompt: &'static str) {
    use sha2::{Digest, Sha256};
    let native = PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let out = PathBuf::from(std::env::var_os("TOMOAI_BUILDING_SSE_OUT").unwrap());
    assert!(native.is_absolute() && out.is_absolute() && !out.exists());
    assert_eq!(
        out.parent().unwrap().canonicalize().unwrap(),
        out.parent().unwrap()
    );
    let digest = |b: &[u8]| {
        Sha256::digest(b)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect::<String>()
    };
    assert_eq!(digest(&fs::read(&native).unwrap()), pin);
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let port = l.local_addr().unwrap().port();
    let mut a = loopback_args(port);
    a[0] = "agent-compatible-build".into();
    a.extend([
        "--native-cli".into(),
        native.clone().into_os_string(),
        "--native-sha256".into(),
        pin.clone().into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-isolated-draft".into(),
    ]);
    if let Some(p) = &preview {
        assert!(p.is_absolute() && !p.exists());
        a.extend([
            "--preview-out".into(),
            p.clone().into_os_string(),
            "--allow-local-render".into(),
        ]);
    }
    let server = thread::spawn(move || {
        let mut selected = None;
        for turn in 0..2 {
            let deadline = std::time::Instant::now() + Duration::from_secs(20);
            let mut s = loop {
                match l.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(e) => panic!("expected local fixture turn {turn}: {e}"),
                }
            };
            s.set_nonblocking(false).unwrap();
            let f = request(&s);
            assert_eq!(f["original"], prompt);
            let decision = if turn == 0 {
                let tool = f["offers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|o| o["tool"] == "parametric_building")
                    .expect("actual parametric building tool offered");
                assert_eq!(
                    tool["inputSchema"]["properties"]["schema"]["const"],
                    "tomoai.parametric-building/2"
                );
                let recipe = json!({"schema":"tomoai.parametric-building/2","joint_policy":"shared_party_wall","slab_policy":"single_per_floor","building_key":"generic","basis":"explicit_concept_assumption","unit_centerline_mm":[4000,5000],"wall_thickness_mm":240,"max_wall_thickness_mm":400,"wall_height_mm":2750,"slab_mm":250,"roof_mm":250,"unit_stations_mm":[0,4000],"floors":[[0,1],[1,0]],"variants":[{"opening_x_mm":1250,"opening_width_mm":1250,"opening_sill_mm":0,"opening_height_mm":2000,"rgb":[160,50,70]},{"opening_x_mm":1000,"opening_width_mm":1750,"opening_sill_mm":500,"opening_height_mm":1750,"rgb":[60,90,180]}],"frame_stations_mm":[125,4000,7750],"frame_height_mm":3000,"post_mm":250,"beam_height_mm":250,"deck_mm":250});
                json!({"type":"call","tool":"parametric_building","arguments":recipe})
            } else {
                let obs = f["observations"]
                    .as_array()
                    .unwrap()
                    .last()
                    .expect("actual MCP observation");
                assert_eq!(obs["tool"], "parametric_building");
                assert_eq!(obs["observation"]["state"], "parametric_building_prepared");
                assert_eq!(obs["observation"]["world_part_count"], 37);
                assert_eq!(obs["observation"]["actual_geometry_generated"], false);
                assert_eq!(obs["observation"]["execution_authorized"], false);
                let id = obs["receipt_id"]
                    .as_u64()
                    .expect("actual same-run selected receipt");
                selected = Some(id);
                json!({"type":"finish","receipt_id":id})
            };
            let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":12,"completion_tokens":8,"total_tokens":20}});
            let body = format!(
                "{}data: {}\n\ndata: [DONE]\n\n",
                chunk(&decision.to_string(), json!("stop")),
                usage
            );
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        }
        selected.unwrap()
    });
    if bridge {
        use tomoai_core::{
            agent_provider::compatible::CompatibleProvider,
            desktop_agent_run::{DesktopAgentConfig, DesktopAgentGrant, DesktopAgentRun},
        };
        let cli = PathBuf::from(env!("CARGO_BIN_EXE_tomoai"))
            .canonicalize()
            .unwrap();
        let config = DesktopAgentConfig {
            cli_sha: digest(&fs::read(&cli).unwrap()),
            cli,
            native: native.clone(),
            native_sha: pin.clone(),
            curl: PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap()),
            curl_sha: std::env::var("TOMOAI_COMPAT_CURL_SHA").unwrap(),
            provider: CompatibleProvider::Local { port },
            model: "fixture".into(),
            pdf: None,
        };
        let grant = DesktopAgentGrant {
            public_text: true,
            public_research: false,
            researched_concept: false,
            isolated_draft: true,
            preview: true,
        };
        let mut job = DesktopAgentRun::start(&config, &grant, &out, prompt).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(120);
        let status = loop {
            let v = job.poll();
            if v["state"] != "running" {
                break v;
            }
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(Duration::from_millis(25));
        };
        server.join().unwrap();
        assert_eq!(
            status["state"], "isolated_native_draft_verified",
            "{status}"
        );
        assert_eq!(status["provider_mode"], "loopback_response");
        assert_eq!(status["reported_tokens"], 40);
        assert_eq!(status["native_preview_state"], "captured");
        assert_eq!(status["project_write_authorized"], false);
        let cp = out.join(status["checkpoint_leaf"].as_str().unwrap());
        let png = out.join(status["preview_leaf"].as_str().unwrap());
        let receipt: Value =
            serde_json::from_slice(&fs::read(out.join("draft/result.json")).unwrap()).unwrap();
        assert_eq!(
            receipt["native_result"]["actual_occurrence_bounds_checked"],
            37
        );
        assert_eq!(receipt["native_result"]["protected_voids_checked"], 8);
        let preview: Value =
            serde_json::from_slice(&fs::read(out.join("preview/complete.json")).unwrap()).unwrap();
        assert_eq!(preview["checkpoint_sha256"], digest(&fs::read(cp).unwrap()));
        assert_eq!(preview["png_sha256"], digest(&fs::read(png).unwrap()));
        assert_eq!(job.poll(), status);
        assert!(DesktopAgentRun::start(&config, &grant, &out, prompt).is_err());
        return;
    }
    let (rc, r) = invoke(child(&a), prompt);
    let receipt_id = server.join().unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["outcome"]["state"], "prepared_draft");
    assert_eq!(r["outcome"]["receipt_id"], receipt_id);
    assert_eq!(r["provider_boundary_attempts"], 2);
    assert_eq!(r["provider_streams_complete"], true);
    assert_eq!(r["total_reported_tokens"], 40);
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["transport_scope"], "configured_loopback_service");
    assert_eq!(r["actual_geometry_generated"], true);
    assert_eq!(r["prepared_draft"]["execution_authorized"], false);
    let n = &r["native_draft"];
    assert_eq!(n["state"], "isolated_native_document_verified");
    assert_eq!(n["planning_origin"], "selected_agent_receipt");
    assert_eq!(n["journal_binding"]["receipt_id"], receipt_id);
    assert_eq!(n["journal_binding"]["tool"], "parametric_building");
    assert_eq!(
        n["journal_binding"]["original_prompt_sha256"],
        digest(prompt.as_bytes())
    );
    assert_eq!(n["model_calls"], Value::Null);
    assert_eq!(n["native_executor_provider_calls"], 0);
    assert_eq!(n["project_write_authorized"], false);
    assert_eq!(n["native_result"]["actual_occurrence_bounds_checked"], 37);
    assert_eq!(n["native_result"]["protected_voids_checked"], 8);
    assert_eq!(
        n["native_result"]["native_document"]["native_graph_verified"],
        true
    );
    let report = fs::read(out.join("result.json")).unwrap();
    assert_eq!(&serde_json::from_slice::<Value>(&report).unwrap(), n);
    let cp = out.join("native/document/master.checkpoint.json");
    let frozen = fs::read(&cp).unwrap();
    assert!(!frozen.is_empty());
    if let Some(p) = &preview {
        let v = &r["native_preview"];
        assert_eq!(v["state"], "captured", "{v}");
        assert_eq!(v["completion_verified"], true);
        let cap = &v["receipt"];
        assert_eq!(
            &serde_json::from_slice::<Value>(&fs::read(p.join("complete.json")).unwrap()).unwrap(),
            cap
        );
        assert_eq!(cap["checkpoint_sha256"], digest(&frozen));
        assert_eq!(cap["renderer_sha256"], pin);
        assert_eq!(cap["occurrence_count"], 37);
        assert_eq!(cap["width"], 1200);
        assert_eq!(cap["height"], 600);
        assert_eq!(cap["semantic_visual_match_verified"], false);
        assert_eq!(cap["model_egress_authorized"], false);
        assert_eq!(cap["project_write_authorized"], false);
        assert_eq!(cap["actual_carrier_started"], true);
        assert_eq!(
            cap["started_sha256"],
            digest(&fs::read(p.join("started.json")).unwrap())
        );
        assert!(p.join("spawned.json").is_file());
        assert!(fs::read(p.join("stderr.txt")).unwrap().is_empty());
        let png = fs::read(p.join("preview.png")).unwrap();
        assert_eq!(cap["png_sha256"], digest(&png));
        assert_eq!(cap["png_bytes"].as_u64(), Some(png.len() as u64));
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(
            cap["report_sha256"],
            digest(&fs::read(p.join("report.json")).unwrap())
        );
        assert_eq!(fs::read(p.join("checkpoint.json")).unwrap(), frozen);
    } else {
        assert!(r.get("native_preview").is_none());
    }
    let preview_files = [
        "complete.json",
        "report.json",
        "preview.png",
        "started.json",
        "spawned.json",
        "checkpoint.json",
    ];
    let before_preview = preview.as_ref().map(|p| {
        preview_files
            .iter()
            .map(|name| digest(&fs::read(p.join(name)).unwrap()))
            .collect::<Vec<_>>()
    });
    assert_eq!(invoke(child(&a), prompt).0, 2);
    assert_eq!(
        before_preview,
        preview.as_ref().map(|p| preview_files
            .iter()
            .map(|name| digest(&fs::read(p.join(name)).unwrap()))
            .collect::<Vec<_>>())
    );
    assert_eq!(fs::read(out.join("result.json")).unwrap(), report);
    assert_eq!(fs::read(cp).unwrap(), frozen);
}

#[cfg(unix)]
#[test]
#[ignore = "pinned local native/curl; actual CLI+MCP, authored synthetic source and inference; no remote model"]
fn actual_cli_researched_shared_concept_builds_from_returned_numeric_context() {
    run_researched_fixture(0);
}
#[cfg(unix)]
#[test]
#[ignore = "requires pinned local native/curl; retained source is mutated before final selected execution"]
fn actual_research_source_mutation_refuses_native_once() {
    run_researched_fixture(1);
}
#[cfg(unix)]
#[test]
#[ignore = "requires pinned local native/curl; contradictory request cannot unlock concept"]
fn actual_research_contradiction_never_offers_parametric_draft() {
    run_researched_fixture(2);
}
#[cfg(unix)]
#[test]
#[ignore = "requires pinned local native/curl; same source without separate grant"]
fn actual_research_without_concept_grant_never_offers_parametric_draft() {
    run_researched_fixture(3);
}
#[cfg(unix)]
#[test]
#[ignore = "requires pinned local native/curl; real-photo requirement must not be downgraded"]
fn actual_research_physical_photo_requirement_never_downgrades() {
    run_researched_fixture(4);
}

#[cfg(unix)]
fn scoped_from_observations(width: i64, levels: i64) -> Value {
    assert!((2000..=20000).contains(&width) && (2..=6).contains(&levels));
    // Fictional 2:3 concept assumption, not an observed measurement.
    assert_eq!(width % 5, 0);
    let wa = width * 2 / 5;
    let wb = width - wa;
    let depth = 1600;
    let h = 3000;
    let slab = 200;
    assert!(wa > 200 && wb > 200);
    let part = |key: &str, role: &str, mat: &str, o: [i64; 3], s: [i64; 3]| json!({"key":key,"role":role,"material":mat,"rect":{"origin_mm":o,"size_mm":s},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Unmeasured adjustable concept"});
    let prototype = |key: &str, w: i64, mat: &str| json!({"key":key,"extent_mm":[w,depth,h],"parts":[part("slab","floor","stone",[0,0,0],[w,depth,slab]),part("back","wall",mat,[0,depth-100,slab],[w,100,h-slab])],"protected_voids":[{"origin_mm":[100,100,slab],"size_mm":[w-200,depth-200,h-slab]}]});
    let (mut instances, mut private, mut groups) = (vec![], vec![], vec![]);
    for floor in 0..levels {
        let group = format!("floor-{floor}");
        let z = floor * h;
        groups.push(json!({"key":group,"z_mm":[z,z+h]}));
        for (key, x) in [("a", 0), ("b", wa)] {
            let id = format!("f{floor}-{key}");
            instances.push(json!({"key":id,"prototype":key,"group":group,"origin_mm":[x,0,z]}));
            private.push(json!({"instance":id,"void_index":0}));
        }
    }
    json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"mixed-unit","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[190,180,160]},{"key":"blue","rgb":[70,90,180]}],"prototypes":[prototype("a",wa,"stone"),prototype("b",wb,"blue")],"instances":instances,"spatial_scope":{"basis":"explicit_concept_assumption","coverage":"whole_nominal_envelope","envelope_mm":{"origin_mm":[0,0,0],"size_mm":[width,depth,levels*h]},"exclusive_private_voids":private,"group_z_spans":groups}})
}
#[cfg(unix)]
#[test]
#[ignore = "pinned actual local native/curl; synthetic inference only"]
fn actual_cli_researched_scoped_layout_selects_native() {
    run_researched_fixture(5);
}
#[cfg(unix)]
#[test]
#[ignore = "pinned actual local native/curl; synthetic inference only"]
fn actual_cli_researched_layout_source_tamper_and_measurement_refuse() {
    run_researched_fixture(6);
    run_researched_fixture(7);
}
#[cfg(unix)]
fn run_researched_fixture(mode: u8) {
    let scoped = matches!(mode, 5 | 6);
    let stop_before_geometry = matches!(mode, 2 | 3 | 4 | 7);
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::PermissionsExt;
    let sha = |b: &[u8]| {
        Sha256::digest(b)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect::<String>()
    };
    let native = PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let np = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    assert_eq!(sha(&fs::read(&native).unwrap()), np);
    let curl = PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap())
        .canonicalize()
        .unwrap();
    let cp = std::env::var("TOMOAI_COMPAT_CURL_SHA").unwrap();
    assert_eq!(sha(&fs::read(&curl).unwrap()), cp);
    let root = PathBuf::from(std::env::var_os("TOMOAI_RESEARCHED_BUILDING_WITNESS_OUT").unwrap());
    let root = root.with_file_name(format!(
        "{}-{}",
        root.file_name().unwrap().to_str().unwrap(),
        mode
    ));
    assert!(root.is_absolute() && !root.exists());
    fs::create_dir(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let research = root.join("research");
    fs::create_dir(&research).unwrap();
    let out = root.join("draft");
    let source = "https://www.docomomo.fr/synthetic-gallery";
    let html: &[u8] = if scoped {
        b"<html><body><p>The gallery is 5 m wide. Two storeys below the roof terrace.</p></body></html>"
    } else {
        b"<html><body><p>The gallery is 12 m wide. The gallery has four concrete portal frames. Three storeys below the roof terrace.</p></body></html>"
    };
    fs::write(root.join("html"), html).unwrap();
    fs::write(root.join("search"),serde_json::to_vec(&json!({"pages":[{"id":77,"key":"Example_Gallery","title":"Example Gallery","description":"Synthetic public candidate"}]})).unwrap()).unwrap();
    fs::write(root.join("links"),serde_json::to_vec(&json!({"query":{"pages":[{"pageid":77,"title":"Example Gallery","extlinks":[{"url":source}]}]}})).unwrap()).unwrap();
    for p in [&root, &curl] {
        assert!(!p.to_str().unwrap().contains(['\'', '\n', '\r']));
    }
    let wrapper = root.join("local-fixture-carrier");
    let command = format!(
        r#"#!/bin/sh
if [ "$#" = 3 ] && [ "$1" = -q ] && [ "$2" = --config ] && [ "$3" = - ]; then exec '{0}' "$@"; fi
case "$*" in
*prop=extlinks*) /bin/cat '{1}/links'; printf '\nTOMOAI_HTTP:200';;
*{2}*) /bin/cat '{1}/html'; printf '\nTOMOAI_HTTP:200\nTOMOAI_MEDIA:text/html';;
*/search/page*) /bin/cat '{1}/search'; printf '\nTOMOAI_HTTP:200';;
*) exit 63;;
esac
"#,
        curl.display(),
        root.display(),
        source
    );
    fs::write(&wrapper, command).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let wp = sha(&fs::read(&wrapper).unwrap());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    l.set_nonblocking(true).unwrap();
    let prompt = if mode == 7 {
        "请根据公开资料把示例图书馆建成可编辑建筑。请做一个可编辑的概念模型。允许使用可调概念假设。尺寸必须以现场丈量数据为准。"
    } else if mode == 4 {
        "请根据公开资料把示例图书馆建成可编辑建筑。请做一个可编辑的概念模型。允许使用可调概念假设。以实体照片为准。"
    } else if mode == 2 {
        "请根据公开资料把示例图书馆建成可编辑建筑。请做一个可编辑的概念模型。允许使用可调概念假设。不允许任何假设。"
    } else if matches!(mode, 0 | 1) {
        "请根据公开资料把示例图书馆建成可编辑建筑。请做一个可编辑的概念模型。允许使用可调概念假设。明确使用 parametric_building/2 共享墙住宅参数模板。"
    } else {
        "请根据公开资料把示例图书馆建成可编辑建筑。请做一个可编辑的概念模型。允许使用可调概念假设。"
    };
    let source_to_mutate = research.join("public-research-source/derived-text.txt");
    let server = thread::spawn(move || {
        for step in 0..if stop_before_geometry { 4 } else { 5 } {
            let deadline = std::time::Instant::now() + Duration::from_secs(25);
            let mut s = loop {
                match l.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(e) => panic!("local fixture accept {step}: {e}"),
                }
            };
            s.set_nonblocking(false).unwrap();
            let f = request(&s);
            assert_eq!(f["original"], prompt);
            let row = f["observations"]
                .as_array()
                .unwrap()
                .last()
                .cloned()
                .unwrap_or(Value::Null);
            let last = &row["observation"];
            let call =
                |tool: &str, args: Value| json!({"type":"call","tool":tool,"arguments":args});
            let decision = match step {
                0 => call("public_research", json!({"operation":"search"})),
                1 => call(
                    "public_research",
                    json!({"operation":"source_links","page_id":last["candidates"][0]["page_id"]}),
                ),
                2 => call(
                    "public_research",
                    json!({"operation":"acquire","lead_id":last["leads"][0]["lead_id"]}),
                ),
                3 if stop_before_geometry => {
                    assert!(
                        !f["offers"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|r| r["tool"] == "parametric_building"
                                || r["tool"] == "component_layout"),
                        "{f}"
                    );
                    json!({"type":"stop","reason":"need_user_choice"})
                }
                3 if scoped => {
                    let offered = f["offers"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|r| r["tool"] == "component_layout")
                        .unwrap();
                    assert!(
                        offered["inputSchema"]["properties"]["spatial_scope"]["description"]
                            .as_str()
                            .unwrap()
                            .contains("Concept-only")
                    );
                    let facts = last["numeric_observations"].as_array().unwrap();
                    let value = |role: &str, unit: &str| {
                        let matching = facts
                            .iter()
                            .filter(|v| v["role"] == role && v["normalized_unit"] == unit)
                            .collect::<Vec<_>>();
                        assert_eq!(matching.len(), 1);
                        let row = matching[0];
                        assert_eq!(row["source_url"], source);
                        assert_eq!(row["measurement_verified"], false);
                        assert_eq!(row["identity_verified"], false);
                        row["normalized_value"].as_i64().unwrap()
                    };
                    let (width, levels) = (
                        value("width", "mm"),
                        value("storeys_below_terrace", "count"),
                    );
                    assert_eq!((width, levels), (5000, 2));
                    call("component_layout", scoped_from_observations(width, levels))
                }
                3 => {
                    assert!(
                        f["offers"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|r| r["tool"] == "parametric_building"),
                        "{f}"
                    );
                    let facts = last["numeric_observations"].as_array().unwrap();
                    let value = |role: &str, unit: &str| {
                        let f = facts
                            .iter()
                            .filter(|v| v["role"] == role && v["normalized_unit"] == unit)
                            .collect::<Vec<_>>();
                        assert_eq!(f.len(), 1, "{role}");
                        assert_eq!(f[0]["measurement_verified"], false);
                        assert_eq!(f[0]["identity_verified"], false);
                        assert_eq!(f[0]["source_url"], source);
                        f[0]["normalized_value"].as_i64().unwrap()
                    };
                    let count = value("portal_frame_count", "count");
                    let floors = value("storeys_below_terrace", "count");
                    let width = value("width", "mm");
                    let units = count - 1;
                    let mt = 750;
                    assert!((2..=7).contains(&units) && (1..=6).contains(&floors) && width > mt);
                    assert_eq!((width - mt) % units, 0);
                    let w = (width - mt) / units;
                    assert_eq!(w % 125, 0);
                    let stations = (0..units).map(|i| i * w).collect::<Vec<_>>();
                    let frame_stations = (0..count).map(|i| i * w).collect::<Vec<_>>();
                    call(
                        "parametric_building",
                        json!({"schema":"tomoai.parametric-building/2","joint_policy":"shared_party_wall","slab_policy":"single_per_floor","building_key":"fictional-gal","basis":"explicit_concept_assumption","unit_centerline_mm":[w,5000],"wall_thickness_mm":250,"max_wall_thickness_mm":mt,"wall_height_mm":2750,"slab_mm":250,"roof_mm":250,"unit_stations_mm":stations,"floors":(0..floors).map(|f|(0..units).map(|u|(f+u)%2).collect::<Vec<_>>()).collect::<Vec<_>>(),"variants":[{"opening_x_mm":1000,"opening_width_mm":1250,"opening_sill_mm":0,"opening_height_mm":2000,"rgb":[160,50,70]},{"opening_x_mm":1250,"opening_width_mm":1250,"opening_sill_mm":500,"opening_height_mm":1750,"rgb":[60,90,180]}],"frame_stations_mm":frame_stations,"frame_height_mm":3000,"post_mm":250,"beam_height_mm":250,"deck_mm":250}),
                    )
                }
                4 => {
                    assert_eq!(
                        last["state"],
                        if scoped {
                            "layout_draft_prepared"
                        } else {
                            "parametric_building_prepared"
                        }
                    );
                    assert_eq!(last["actual_geometry_generated"], false);
                    if mode == 1 || mode == 6 {
                        let mut bytes = fs::read(&source_to_mutate).unwrap();
                        bytes[0] ^= 1;
                        fs::write(&source_to_mutate, bytes).unwrap();
                    }
                    json!({"type":"finish","receipt_id":row["receipt_id"]})
                }
                _ => unreachable!(),
            };
            let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":12,"completion_tokens":8,"total_tokens":20}});
            let data = format!(
                "{}data: {}\n\ndata: [DONE]\n\n",
                chunk(&decision.to_string(), json!("stop")),
                usage
            );
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
        }
    });
    let mut args = basic("local", wrapper, &wp);
    args[0] = "agent-compatible-build".into();
    args.extend([
        "--local-port".into(),
        port.to_string().into(),
        "--allow-public-text".into(),
        "--allow-public-research".into(),
        "--research-root".into(),
        research.into_os_string(),
        "--allow-isolated-draft".into(),
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        np.into(),
        "--out".into(),
        out.clone().into_os_string(),
    ]);
    if mode != 3 {
        args.push("--allow-researched-assumption-draft".into());
    }
    let (rc, r) = invoke(child(&args), prompt);
    server.join().unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["actual_remote_model_calls"], 0);
    if mode != 0 && mode != 5 {
        assert_eq!(r["actual_geometry_generated"], false, "{r}");
        assert!(!out.exists());
        assert_eq!(
            r["provider_boundary_attempts"],
            if matches!(mode, 1 | 6) { 5 } else { 4 }
        );
        if matches!(mode, 1 | 6) {
            assert_eq!(
                r["native_draft"]["state"],
                "isolated_execution_refused_or_failed"
            );
            assert_eq!(r["outcome"]["state"], "prepared_draft");
        }
        return;
    }
    assert_eq!(r["provider_boundary_attempts"], 5);
    assert_eq!(r["total_reported_tokens"], 100);
    assert_eq!(r["outcome"]["state"], "prepared_draft");
    if scoped {
        assert_eq!(
            r["prepared_draft"]["world_components"]
                .as_array()
                .unwrap()
                .len(),
            8
        );
        assert_eq!(r["actual_geometry_generated"], true, "{r}");
        let n = &r["native_draft"];
        assert_eq!(n["state"], "isolated_native_document_verified");
        assert_eq!(n["fidelity_scope"], "editable_assumption_based_concept");
        assert_eq!(n["named_reconstruction_completed"], false);
        let b = &n["binding"];
        let e = &b["source_evidence"];
        assert_eq!(e["state"], "research_context_assumption_isolated");
        assert_eq!(e["original_prompt_sha256"], sha(prompt.as_bytes()));
        for k in [
            "subject_identity_verified",
            "measurement_verified",
            "epoch_verified",
            "reported_envelope_bound",
            "named_reconstruction_completed",
            "asset_egress_authorized",
            "project_write_authorized",
        ] {
            assert_eq!(e[k], false, "{k}");
        }
        assert_eq!(e["source_pins"].as_array().unwrap().len(), 1);
        let pin = &e["source_pins"][0];
        let d = root.join("research/public-research-source");
        assert_eq!(pin["source_url"], source);
        for (field, file) in [
            ("source_sha256", "source.bin"),
            ("derived_text_sha256", "derived-text.txt"),
        ] {
            assert_eq!(pin[field], sha(&fs::read(d.join(file)).unwrap()));
        }
        for (field, file) in [
            ("parent_receipt_json", "source-receipt.json"),
            ("receipt_json", "derived-text-receipt.json"),
            ("derivation_receipt_json", "derivation-receipt.json"),
        ] {
            assert_eq!(
                pin["receipt_pins"][field],
                sha(&fs::read(d.join(file)).unwrap())
            );
        }
        assert_eq!(n["actual_occurrence_bounds_checked"], 8);
        assert_eq!(n["protected_voids_checked"], 4);
        assert_eq!(n["native_document"]["native_definition_count"], 2);
        assert_eq!(n["native_document"]["native_instance_count"], 4);
        assert_eq!(n["native_document"]["native_group_count"], 2);
        assert_eq!(n["native_document"]["native_graph_verified"], true);
        let scope = &n["nominal_spatial_scope"];
        assert_eq!(scope["private_cross_instance_pairs_checked"], 6);
        assert_eq!(
            scope["actual_world_exact_private_occupancy_verified"],
            false
        );
        assert_eq!(scope["all_group_spans_checked"], true);
        assert_eq!(scope["all_voids_declared_private"], true);
        assert_eq!(scope["envelope_min_mm"], json!([0, 0, 0]));
        assert_eq!(scope["envelope_max_mm"], json!([5000, 1600, 6000]));
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(out.join("agent-binding.json")).unwrap())
                .unwrap(),
            *b
        );
        assert_eq!(sha(&fs::read(root.join("html")).unwrap()), sha(html));
        assert!(out.join("document/master.checkpoint.json").is_file());
        return;
    }
    assert_eq!(
        r["prepared_draft"]["component_layout_plan"]["world_components"]
            .as_array()
            .unwrap()
            .len(),
        69
    );
    assert_eq!(r["actual_geometry_generated"], true, "{r}");
    let n = &r["native_draft"];
    assert_eq!(n["state"], "isolated_native_document_verified");
    assert_eq!(
        n["journal_binding"]["source_evidence"]["state"],
        "research_context_assumption_isolated"
    );
    assert_eq!(
        n["journal_binding"]["source_evidence"]["subject_identity_verified"],
        false
    );
    assert_eq!(
        n["journal_binding"]["source_evidence"]["measurement_verified"],
        false
    );
    assert_eq!(n["named_reconstruction_completed"], false);
    assert_eq!(n["native_result"]["actual_occurrence_bounds_checked"], 69);
    assert_eq!(n["native_result"]["protected_voids_checked"], 18);
    assert_eq!(
        n["native_result"]["native_document"]["native_graph_verified"],
        true
    );
    assert_eq!(sha(&fs::read(root.join("html")).unwrap()), sha(html));
    assert!(out.exists());
}

#[test]
fn opencode_providers_fall_back_without_key_and_reject_local_port() {
    for provider in ["opencode", "opencode-go"] {
        let mut a = basic(provider, dummy(), &"0".repeat(64));
        a.push("--allow-public-text".into());
        let (rc, r) = invoke(child(&a), "把选中的柱排一排。");
        assert_eq!(rc, 0, "{provider}: {r}");
        assert_eq!(r["mode"], "offline_fallback", "{provider}: {r}");
        assert_eq!(r["provider"], provider);
        assert_eq!(r["transport_scope"], "configured_https_service");
        assert_eq!(r["reason"], "credential_unavailable");
        assert_eq!(r["actual_remote_model_calls"], 0);
        assert_eq!(r["automatic_replay_authorized"], false);
        assert_eq!(r["reported_usage"], Value::Null);
        assert_eq!(r["actual_provider_attempts"], 0, "{provider}: {r}");
        assert_eq!(r["actual_geometry_generated"], false, "{provider}: {r}");

        let mut bad = basic(provider, dummy(), &"0".repeat(64));
        bad.push("--local-port".into());
        bad.push("12345".into());
        let (rc_bad, _) = invoke(child(&bad), "把选中的柱排一排。");
        assert_ne!(rc_bad, 0, "{provider} must reject --local-port");
    }
}

#[test]
fn compatible_help_exits_without_stdin_or_provider_configuration() {
    for command in ["agent-compatible-plan", "agent-compatible-build"] {
        let args = [command.into(), "--help".into()];
        let mut c = child(&args);
        c.env("DEEPSEEK_API_KEY", "invalid synthetic key");
        let mut p = c.spawn().unwrap();
        let held = p.stdin.take().unwrap();
        let (mut o, mut e) = (p.stdout.take().unwrap(), p.stderr.take().unwrap());
        let ot = thread::spawn(move || {
            let mut b = vec![];
            o.read_to_end(&mut b).unwrap();
            b
        });
        let et = thread::spawn(move || {
            let mut b = vec![];
            e.read_to_end(&mut b).unwrap();
            b
        });
        let end = std::time::Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(s) = p.try_wait().unwrap() {
                break Some(s);
            }
            if std::time::Instant::now() >= end {
                let _ = p.kill();
                let _ = p.wait();
                break None;
            }
            thread::sleep(Duration::from_millis(10));
        };
        drop(held);
        let raw = ot.join().unwrap();
        assert!(et.join().unwrap().is_empty());
        assert!(status.is_some_and(|s| s.success()));
        let v: Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(v["schema"], "tomoai.compatible-agent-help/1");
        assert_eq!(v["command"], command);
        assert_eq!(v["actual_network_calls"], 0);
        assert_eq!(v["actual_provider_calls"], 0);
        assert_eq!(v["execution_authorized"], false);
        assert!(v["permissions"]["allow_researched_assumption_draft"].is_string());
    }
}
#[test]
#[ignore = "requires pinned curl and local loopback; no external service"]
fn actual_cli_build_http_429_reports_advisory_and_never_replays() {
    use sha2::{Digest, Sha256};
    let tmp = Temp::new();
    let native = tmp.0.join("must-not-launch");
    let out = tmp.0.join("never-built");
    let raw = b"non-executable refusal fixture";
    fs::write(&native, raw).unwrap();
    let pin = Sha256::digest(raw)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let mut a = loopback_args(l.local_addr().unwrap().port());
    a[0] = "agent-compatible-build".into();
    a.extend([
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        pin.into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-isolated-draft".into(),
    ]);
    let server = thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        let mut s = loop {
            match l.accept() {
                Ok((s, _)) => break s,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(e) => panic!("no local refusal request: {e}"),
            }
        };
        s.set_nonblocking(false).unwrap();
        let f = request(&s);
        assert_eq!(f["original"], PROMPT);
        write!(s,"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 7\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}").unwrap();
    });
    let (rc, r) = invoke(child(&a), PROMPT);
    server.join().unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["provider_boundary_attempts"], 1);
    assert_eq!(r["mode"], "provider_attempt_unverified");
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["total_reported_tokens"], Value::Null);
    assert_eq!(r["token_usage_complete"], false);
    assert_eq!(r["native_draft"], Value::Null);
    assert_eq!(r["actual_geometry_generated"], false);
    assert!(!out.exists());
    let rows = r["provider_http_receipts"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    let q = &rows[0];
    assert_eq!(q["http_status"], 429);
    assert_eq!(q["state"], "http_refused_no_replay");
    assert_eq!(q["provider_http_refusal_kind"], "rate_limit_response");
    assert_eq!(q["retry_after_reported_seconds"], 7);
    assert_eq!(q["automatic_retry_authorized"], false);
    assert_eq!(q["reported_usage"], Value::Null);
}

#[cfg(unix)]
#[test]
fn opencode_paid_only_catalog_without_paid_model_is_not_inference_refusal() {
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::PermissionsExt;
    let sha = |b: &[u8]| {
        Sha256::digest(b)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect::<String>()
    };
    for (catalog, expected_count, expected_message) in [
        (
            "opencode/deepseek-v4.1-flash-free",
            1usize,
            "no currently eligible OpenCode model; model inference not attempted",
        ),
        (
            "opencode-go/unlisted-test-fixture",
            0usize,
            "no permitted model in official catalog; model inference not attempted",
        ),
    ] {
        let tmp = Temp::new();
        let cli = tmp.0.join("pinned-local-opencode-fixture");
        let work = tmp.0.join("carrier-work");
        let out = tmp.0.join("no-draft");
        let native = tmp.0.join("must-not-execute");
        let program=format!("#!/bin/sh\nif [ \"$#\" = 2 ] && [ \"$1\" = --standalone ] && [ \"$2\" = models ]; then printf x >> \"$HOME/catalog-called\"; printf '%s\\n' '{}'; exit 0; fi\nprintf x >> \"$HOME/model-run-called\"; exit 99\n",catalog);
        fs::write(&cli, program.as_bytes()).unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
        let pin = sha(program.as_bytes());
        let native_bytes = b"non-executable refusal fixture";
        fs::write(&native, native_bytes).unwrap();
        let np = sha(native_bytes);
        let args = [
            "agent-opencode-build".into(),
            "--opencode".into(),
            cli.into_os_string(),
            "--opencode-sha256".into(),
            pin.into(),
            "--provider-work".into(),
            work.clone().into_os_string(),
            "--native-cli".into(),
            native.into_os_string(),
            "--native-sha256".into(),
            np.into(),
            "--out".into(),
            out.clone().into_os_string(),
            "--allow-public-text".into(),
            "--allow-isolated-draft".into(),
            "--allow-paid-deepseek".into(),
            "--prefer-paid-deepseek".into(),
            "--paid-deepseek-only".into(),
        ];
        let mut c = child(&args);
        c.env(
            "TOMOAI_OPENCODE_API_KEY",
            "synthetic-fixture-not-a-real-key",
        );
        let (rc, r) = invoke(c, PROMPT);
        assert_eq!(rc, 0, "{r}");
        assert_eq!(r["outcome"]["state"], "stopped");
        assert_eq!(r["outcome"]["fault"]["message"], expected_message);
        assert_eq!(r["provider_boundary_attempts"], 1);
        assert_eq!(r["catalog_metadata_receipts_observed"], 1);
        assert_eq!(r["model_carrier_attempt_receipts_observed"], 0);
        assert_eq!(r["actual_geometry_generated"], false);
        assert_eq!(r["native_draft"], Value::Null);
        assert_eq!(r["full_billed_cost_known"], false);
        assert!(!out.exists());
        let receipts = r["provider_carrier_receipts"].as_array().unwrap();
        assert_eq!(receipts.len(), 1);
        assert_eq!(receipts[0]["state"], "official_model_catalog");
        assert_eq!(
            receipts[0]["available_permitted_models"]
                .as_array()
                .unwrap()
                .len(),
            expected_count
        );
        assert_eq!(fs::read(work.join("catalog-called")).unwrap(), b"x");
        assert!(!work.join("model-run-called").exists());
    }
}

#[cfg(unix)]
#[test]
fn opencode_contradictory_terminal_never_advances_to_second_model() {
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::PermissionsExt;
    let sha = |b: &[u8]| {
        Sha256::digest(b)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect::<String>()
    };
    let tmp = Temp::new();
    let cli = tmp.0.join("pinned-local-opencode-fixture");
    let work = tmp.0.join("carrier-work");
    let out = tmp.0.join("no-draft");
    let native = tmp.0.join("must-not-execute");
    let program = r#"#!/bin/sh
if [ "$#" = 2 ] && [ "$1" = --standalone ] && [ "$2" = models ]; then
 printf x >> "$HOME/catalog-called"
 printf '%s\n' 'opencode/deepseek-v4.1-flash-free' 'opencode-go/iceman-contributor-free'
 exit 0
fi
printf x >> "$HOME/model-run-called"
printf '%s\n' '{"type":"step_start","sessionID":"fixture","part":{"messageID":"example"}}' '{"type":"error","sessionID":"fixture","error":{"type":"provider.free-limit","status":429,"retryAfterMs":77}}' '{"type":"text","sessionID":"fixture","part":{"messageID":"example","text":"contradictory response"}}'
exit 19
"#;
    fs::write(&cli, program.as_bytes()).unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
    let pin = sha(program.as_bytes());
    let native_bytes = b"non-executable refusal fixture";
    fs::write(&native, native_bytes).unwrap();
    let np = sha(native_bytes);
    let args = [
        "agent-opencode-build".into(),
        "--opencode".into(),
        cli.into_os_string(),
        "--opencode-sha256".into(),
        pin.into(),
        "--provider-work".into(),
        work.clone().into_os_string(),
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        np.into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-public-text".into(),
        "--allow-isolated-draft".into(),
    ];
    let mut c = child(&args);
    c.env(
        "TOMOAI_OPENCODE_API_KEY",
        "synthetic-fixture-not-a-real-key",
    );
    let (rc, r) = invoke(c, PROMPT);
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["outcome"]["state"], "stopped");
    assert_eq!(r["catalog_metadata_receipts_observed"], 1);
    assert_eq!(r["model_carrier_attempt_receipts_observed"], 1);
    assert_eq!(r["unreported_usage_attempt_count"], 1);
    assert_eq!(r["actual_geometry_generated"], false);
    assert!(!out.exists());
    let rows = r["provider_carrier_receipts"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0]["available_permitted_models"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(rows[1]["state"], "invalid_or_unknown_no_replay");
    assert_eq!(rows[1]["diagnostic"]["process_started"], true);
    assert_eq!(rows[1]["diagnostic"]["error_event_observed"], true);
    assert_eq!(rows[1]["diagnostic"]["retry_allowed"], false);
    assert_eq!(rows[1]["diagnostic"]["tokens"], Value::Null);
    assert_eq!(fs::read(work.join("catalog-called")).unwrap(), b"x");
    assert_eq!(fs::read(work.join("model-run-called")).unwrap(), b"x");
}

// No prefilled named-building facts: the fixture model selects an actual
// attached text PDF and consumes the product's MCP lexical observations.
#[cfg(unix)]
fn width_level_pdf_fixture() -> Vec<u8> {
    let text=b"BT /F1 12 Tf 72 720 Td (The gallery is 5 m wide.) Tj 0 -20 Td (Two storeys below the roof terrace.) Tj ET";
    let objects=vec![b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_vec(),b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),[format!("<< /Length {} >>\nstream\n",text.len()).into_bytes(),text.to_vec(),b"\nendstream".to_vec()].concat()];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let start = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).bytes());
    for x in offsets {
        out.extend(format!("{x:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n").bytes());
    out
}
#[cfg(unix)]
#[test]
#[ignore = "pinned actual local PDF/native/curl; synthetic inference only"]
fn actual_cli_researched_pdf_layout_selects_native() {
    run_researched_pdf_fixture(0);
}
#[cfg(unix)]
#[test]
#[ignore = "pinned actual local PDF/native/curl; synthetic inference only"]
fn actual_cli_researched_pdf_wrong_parent_and_derivative_refuse() {
    run_researched_pdf_fixture(1);
    run_researched_pdf_fixture(2);
}
#[cfg(unix)]
#[test]
#[ignore = "pinned actual local source/native; synthetic inference and explicitly adjustable assumptions only"]
fn actual_cli_researched_no_numeric_concept_and_source_tamper() {
    run_researched_pdf_fixture(3);
    run_researched_pdf_fixture(4);
}
#[cfg(unix)]
#[test]
#[ignore = "pinned actual local source/native; synthetic inference, exact explicit public concept grant"]
fn actual_cli_named_concept_without_explicit_url_researches_then_builds() {
    run_researched_pdf_fixture(5);
}
#[cfg(unix)]
#[test]
#[ignore = "pinned actual local source/native; explicit host grant, no fixed prompt phrase"]
fn actual_cli_natural_adjustable_host_grant() {
    run_researched_pdf_fixture(6);
    run_researched_pdf_fixture(7);
    run_researched_pdf_fixture(8);
}
#[cfg(unix)]
#[test]
#[ignore = "pinned local source/native; actual source receipts, synthetic inference, no photo fidelity claim"]
fn actual_cli_public_photo_preference_with_explicit_concept_grant() {
    run_researched_pdf_fixture_scoped(7, "-photo");
    run_researched_pdf_fixture_scoped(8, "-photo");
    run_researched_pdf_fixture_scoped(4, "-photo");
    run_researched_pdf_fixture_scoped(7, "-photo-inline");
}
#[cfg(unix)]
#[test]
#[ignore = "pinned local source/native, synthetic model only"]
fn actual_cli_natural_subject_choice_and_empty_search() {
    run_researched_pdf_fixture(10);
    run_researched_pdf_fixture(11);
}
#[test]
#[ignore = "requires pinned local curl, no model or external request"]
fn actual_cli_natural_missing_subject_asks_once_before_provider() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let tmp = Temp::new();
    let research = tmp.0.join("research");
    fs::create_dir(&research).unwrap();
    let mut a = loopback_args(l.local_addr().unwrap().port());
    a.extend([
        "--allow-public-research".into(),
        "--research-root".into(),
        research.clone().into_os_string(),
    ]);
    for q in [
        "上网找资料，帮我做可调概念模型。",
        "请上网查找公开资料，帮我做中央图书馆的可编辑概念模型。",
    ] {
        let (rc, v) = invoke(child(&a), q);
        assert_eq!(rc, 2, "{v}");
        assert_eq!(v["code"], "invalid_intent");
        assert_eq!(
            v["message"],
            "请说明要查找的公开建筑名称；如果同名，请补充所在城市或国家。"
        );
        assert_eq!(fs::read_dir(&research).unwrap().count(), 0);
        assert!(matches!(l.accept(),Err(ref e) if e.kind()==std::io::ErrorKind::WouldBlock));
    }
}
#[cfg(unix)]
#[test]
#[ignore = "pinned local source/native, explicit fresh public research fixture"]
fn actual_cli_natural_city_followup_uses_fresh_candidates() {
    use std::collections::BTreeMap;
    fn snapshot(root: &std::path::Path) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(p: &std::path::Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for row in fs::read_dir(p).unwrap() {
                let path = row.unwrap().path();
                if path.is_dir() {
                    walk(&path, out)
                } else {
                    out.insert(path.clone(), fs::read(path).unwrap());
                }
            }
        }
        let mut result = BTreeMap::new();
        walk(root, &mut result);
        result
    }
    run_researched_pdf_fixture_scoped(10, "-city");
    let base = PathBuf::from(std::env::var_os("TOMOAI_RESEARCHED_BUILDING_WITNESS_OUT").unwrap());
    let prior = base.with_file_name(format!(
        "{}-city-pdf-10",
        base.file_name().unwrap().to_str().unwrap()
    ));
    let before = snapshot(&prior);
    run_researched_pdf_fixture_scoped(12, "-city");
    run_researched_pdf_fixture_scoped(13, "-city");
    assert_eq!(snapshot(&prior), before);
    assert!(!prior.join("draft").exists());
}
#[cfg(unix)]
fn run_researched_pdf_fixture(mode: u8) {
    run_researched_pdf_fixture_scoped(mode, "")
}
#[cfg(unix)]
fn run_researched_pdf_fixture_scoped(mode: u8, scope: &str) {
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::PermissionsExt;
    let sha = |b: &[u8]| {
        Sha256::digest(b)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect::<String>()
    };
    let native = PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let np = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    assert_eq!(sha(&fs::read(&native).unwrap()), np);
    let curl = PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap())
        .canonicalize()
        .unwrap();
    let cp = std::env::var("TOMOAI_COMPAT_CURL_SHA").unwrap();
    assert_eq!(sha(&fs::read(&curl).unwrap()), cp);
    let pdf_tool = PathBuf::from(std::env::var_os("TOMOAI_TEST_PDF_TOOL").unwrap())
        .canonicalize()
        .unwrap();
    let pdf_tool_pin = std::env::var("TOMOAI_TEST_PDF_SHA").unwrap();
    assert_eq!(sha(&fs::read(&pdf_tool).unwrap()), pdf_tool_pin);
    let root = PathBuf::from(std::env::var_os("TOMOAI_RESEARCHED_BUILDING_WITNESS_OUT").unwrap());
    let root = root.with_file_name(format!(
        "{}{scope}-pdf-{mode}",
        root.file_name().unwrap().to_str().unwrap()
    ));
    assert!(root.is_absolute() && !root.exists());
    fs::create_dir(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let research = root.join("research");
    fs::create_dir(&research).unwrap();
    let out = root.join("draft");
    let source = "https://www.docomomo.fr/synthetic-gallery";
    let pdf_url = "https://www.docomomo.fr/synthetic/gallery-report.pdf";
    let html = format!(
        "<html><body><p>Gallery exhibition report.</p><a href='{pdf_url}'>Report</a></body></html>"
    );
    fs::write(root.join("html"), html.as_bytes()).unwrap();
    let pdf = width_level_pdf_fixture();
    fs::write(root.join("pdf"), &pdf).unwrap();
    fs::write(root.join("search"),serde_json::to_vec(&json!({"pages":[{"id":77,"key":"Example_Gallery","title":"Example Gallery","description":"Synthetic public candidate"}]})).unwrap()).unwrap();
    if mode >= 10 {
        let pages = if mode == 10 {
            json!([{"id":77,"key":"Blue_River_A","title":"蓝河市立图书馆","description":"Synthetic A"},{"id":78,"key":"Blue_River_B","title":"蓝河市立图书馆","description":"Synthetic B"}])
        } else if mode >= 12 {
            json!([{"id":88,"key":"Blue_River_Qualified","title":"青湖市蓝河市立图书馆","description":"Synthetic clarified candidate"}])
        } else {
            json!([])
        };
        fs::write(
            root.join("search"),
            serde_json::to_vec(&json!({"pages":pages})).unwrap(),
        )
        .unwrap();
    }
    let (link_id, link_title) = if mode >= 12 {
        (88, "青湖市蓝河市立图书馆")
    } else {
        (77, "Example Gallery")
    };
    fs::write(root.join("links"),serde_json::to_vec(&json!({"query":{"pages":[{"pageid":link_id,"title":link_title,"extlinks":[{"url":source}]}]}})).unwrap()).unwrap();
    for p in [&root, &curl] {
        assert!(!p.to_str().unwrap().contains(['\'', '\n', '\r']));
    }
    let wrapper = root.join("local-fixture-carrier");
    let query_guard = if mode >= 12 {
        r#"found=no; for arg in "$@"; do if [ "$arg" = 'q=青湖市蓝河市立图书馆' ]; then found=yes; fi; done; [ "$found" = yes ] || exit 64;"#
    } else {
        ""
    };
    let command = format!(
        r#"#!/bin/sh
if [ "$#" = 3 ] && [ "$1" = -q ] && [ "$2" = --config ] && [ "$3" = - ]; then exec '{0}' "$@"; fi
case "$*" in
*prop=extlinks*) printf x >> '{1}/links-attempted'; /bin/cat '{1}/links'; printf '\nTOMOAI_HTTP:200';;
*{3}*) /bin/cat '{1}/pdf'; printf '\nTOMOAI_HTTP:200\nTOMOAI_MEDIA:application/pdf';;
*{2}*) /bin/cat '{1}/html'; printf '\nTOMOAI_HTTP:200\nTOMOAI_MEDIA:text/html';;
*/search/page*) {4} /bin/cat '{1}/search'; printf '\nTOMOAI_HTTP:200';;
*) exit 63;;
esac
"#,
        curl.display(),
        root.display(),
        source,
        pdf_url,
        query_guard
    );
    fs::write(&wrapper, command).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let wp = sha(&fs::read(&wrapper).unwrap());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    l.set_nonblocking(true).unwrap();
    let inline_researched = scope == "-photo-inline";
    let photo_preference = scope == "-photo" || inline_researched;
    let prompt = if photo_preference {
        "上网找资料，帮我做蓝河市立图书馆的可调概念模型。以公开照片为参考，允许有依据的可调概念假设，不要求测绘级一比一。"
    } else if mode >= 12 {
        "请上网查找公开资料，帮我做青湖市蓝河市立图书馆的可调概念模型。"
    } else if matches!(mode, 6 | 8 | 10 | 11) {
        "上网找资料，帮我做蓝河市立图书馆的可调概念模型。"
    } else if mode == 7 {
        "上网找资料，帮我做蓝河市立图书馆的可调概念模型。不需要现场丈量。"
    } else if mode == 5 {
        "把蓝河市立图书馆做成可编辑建筑模型。请做一个可编辑的概念模型。允许使用可调概念假设。"
    } else {
        "请根据公开资料把示例图书馆建成可编辑建筑。请做一个可编辑的概念模型。允许使用可调概念假设。"
    };
    let retained = research.clone();
    let server = thread::spawn(move || {
        let (mut html_id, mut pdf_id) = (0u64, 0u64);
        for step in 0..if mode == 13 {
            3
        } else if matches!(mode, 10 | 11) {
            2
        } else if mode == 1 {
            6
        } else if mode == 8 || inline_researched {
            4
        } else if mode >= 3 {
            5
        } else {
            8
        } {
            let deadline = std::time::Instant::now() + Duration::from_secs(30);
            let mut s = loop {
                match l.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(e) => panic!("local PDF fixture accept {step}: {e}"),
                }
            };
            s.set_nonblocking(false).unwrap();
            let f = request(&s);
            assert_eq!(f["original"], prompt);
            let row = f["observations"]
                .as_array()
                .unwrap()
                .last()
                .cloned()
                .unwrap_or(Value::Null);
            let last = &row["observation"];
            let call =
                |tool: &str, args: Value| json!({"type":"call","tool":tool,"arguments":args});
            let decision = match step {
                0 => call("public_research", json!({"operation":"search"})),
                1 if matches!(mode, 10 | 11) => {
                    assert_eq!(
                        last["candidates"].as_array().unwrap().len(),
                        if mode == 10 { 2 } else { 0 }
                    );
                    json!({"type":"stop","reason":"need_user_choice"})
                }
                1 if mode >= 12 => {
                    assert_eq!(last["candidates"].as_array().unwrap().len(), 1);
                    assert_eq!(last["candidates"][0]["page_id"], 88);
                    call(
                        "public_research",
                        json!({"operation":"source_links","page_id":if mode==13 {json!(77)} else {last["candidates"][0]["page_id"].clone()}}),
                    )
                }
                2 if mode == 13 => {
                    assert_eq!(row["status"], "rejected", "{row}");
                    assert_eq!(row["message"], "page not in this session actual search");
                    json!({"type":"stop","reason":"need_user_choice"})
                }
                1 => call(
                    "public_research",
                    json!({"operation":"source_links","page_id":last["candidates"][0]["page_id"]}),
                ),
                2 => {
                    html_id = last["leads"][0]["lead_id"].as_u64().unwrap();
                    call(
                        "public_research",
                        json!({"operation":"acquire","lead_id":html_id}),
                    )
                }
                3 => {
                    assert_eq!(last["lead_id"], html_id);
                    if photo_preference && mode != 8 {
                        assert_eq!(
                            f["provisional_reference_scope"]["photo_observation_verified"],
                            false
                        );
                        assert_eq!(
                            f["provisional_reference_scope"]["editable_concept_only"],
                            true
                        );
                        assert_eq!(
                            f["provisional_reference_scope"]["visual_likeness_verified"],
                            false
                        );
                    }
                    assert_eq!(last["numeric_observations"], json!([]));
                    assert_eq!(last["numeric_context"], "no_admitted_numeric_observations");
                    if mode == 8 {
                        assert!(f["offers"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .all(|r| r["tool"] == "public_research"));
                        json!({"type":"stop","reason":"unsupported"})
                    } else if mode >= 3 {
                        assert!(f["offers"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|r| r["tool"] == "component_layout"));
                        // Explicit fixture assumptions, not derived source measurements.
                        let mut decision =
                            call("component_layout", scoped_from_observations(5000, 2));
                        if inline_researched {
                            decision["finish_if_prepared"] = json!(true);
                        }
                        decision
                    } else {
                        call(
                            "public_research",
                            json!({"operation":"source_attachments","lead_id":html_id}),
                        )
                    }
                }
                4 if mode >= 3 => {
                    assert_eq!(last["state"], "layout_draft_prepared");
                    assert_eq!(last["actual_geometry_generated"], false);
                    if mode == 4 {
                        let p = retained.join("public-research-source/derived-text.txt");
                        let mut b = fs::read(&p).unwrap();
                        b[0] ^= 1;
                        fs::write(p, b).unwrap();
                    }
                    json!({"type":"finish","receipt_id":row["receipt_id"]})
                }
                4 => {
                    let lead = last["leads"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|r| r["media"] == "pdf")
                        .unwrap();
                    assert_eq!(lead["parent_lead_id"], html_id);
                    assert_eq!(last["parent_lead_id"], html_id);
                    assert_eq!(
                        last["parent_sha256"],
                        sha(&fs::read(retained.join("public-research-source/source.bin")).unwrap())
                    );
                    pdf_id = lead["lead_id"].as_u64().unwrap();
                    if mode == 1 {
                        let p = retained.join("public-research-source/source.bin");
                        let mut b = fs::read(&p).unwrap();
                        b[0] ^= 1;
                        fs::write(p, b).unwrap();
                    }
                    call(
                        "public_research",
                        json!({"operation":"acquire","lead_id":pdf_id}),
                    )
                }
                5 if mode == 1 => {
                    assert_eq!(row["status"], "rejected", "{row}");
                    assert!(!retained
                        .join(format!("public-research-source-{pdf_id}"))
                        .exists());
                    json!({"type":"stop","reason":"need_user_choice"})
                }
                5 => {
                    assert_eq!(last["lead_id"], pdf_id);
                    assert_eq!(last["state"], "source_bytes_acquired");
                    call(
                        "public_research",
                        json!({"operation":"derive_pdf","lead_id":pdf_id}),
                    )
                }
                6 => {
                    assert_eq!(last["state"], "local_pdf_scoped_numeric_candidates");
                    assert_eq!(last["lead_id"], pdf_id);
                    assert!(f["offers"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|r| r["tool"] == "component_layout"));
                    let facts = last["numeric_observations"].as_array().unwrap();
                    let value = |role: &str, unit: &str| {
                        let matches = facts
                            .iter()
                            .filter(|v| v["role"] == role && v["normalized_unit"] == unit)
                            .collect::<Vec<_>>();
                        assert_eq!(matches.len(), 1);
                        let r = matches[0];
                        assert_eq!(r["source_url"], pdf_url);
                        assert_eq!(r["derived_page_ordinal"], 1);
                        assert_eq!(r["measurement_verified"], false);
                        assert_eq!(r["identity_verified"], false);
                        r["normalized_value"].as_i64().unwrap()
                    };
                    let (w, n) = (
                        value("width", "mm"),
                        value("storeys_below_terrace", "count"),
                    );
                    assert_eq!((w, n), (5000, 2));
                    call("component_layout", scoped_from_observations(w, n))
                }
                7 => {
                    assert_eq!(last["state"], "layout_draft_prepared");
                    assert_eq!(last["actual_geometry_generated"], false);
                    if mode == 2 {
                        let p = retained
                            .join(format!("public-research-source-{pdf_id}/derived-text.txt"));
                        let mut b = fs::read(&p).unwrap();
                        b[0] ^= 1;
                        fs::write(p, b).unwrap();
                    }
                    json!({"type":"finish","receipt_id":row["receipt_id"]})
                }
                _ => unreachable!(),
            };
            let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":12,"completion_tokens":8,"total_tokens":20}});
            let data = format!(
                "{}data: {}\n\ndata: [DONE]\n\n",
                chunk(&decision.to_string(), json!("stop")),
                usage
            );
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
        }
        pdf_id
    });
    let mut args = basic("local", wrapper, &wp);
    args[0] = "agent-compatible-build".into();
    args.extend([
        "--local-port".into(),
        port.to_string().into(),
        "--allow-public-text".into(),
        "--allow-public-research".into(),
        "--research-root".into(),
        research.clone().into_os_string(),
        "--pdf-text-tool".into(),
        pdf_tool.into_os_string(),
        "--pdf-text-tool-sha256".into(),
        pdf_tool_pin.into(),
        "--allow-isolated-draft".into(),
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        np.into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-researched-assumption-draft".into(),
    ]);
    if mode == 8 {
        assert_eq!(args.pop().unwrap(), "--allow-researched-assumption-draft");
    }
    let (rc, r) = invoke(child(&args), prompt);
    let pdf_id = server.join().unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(
        r["provider_boundary_attempts"],
        if mode == 13 {
            3
        } else if matches!(mode, 10 | 11) {
            2
        } else if mode == 1 {
            6
        } else if mode == 8 || inline_researched {
            4
        } else if mode >= 3 {
            5
        } else {
            8
        }
    );
    if matches!(mode, 10 | 11 | 13) {
        assert_eq!(
            r["outcome"],
            json!({"state":"stopped","reason":"need_user_choice"})
        );
        assert_eq!(r["actual_geometry_generated"], false);
        assert!(r["native_draft"].is_null() && !out.exists());
        if mode == 13 {
            assert!(!root.join("links-attempted").exists());
            assert!(r["mcp_journal"]["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(
                    |e| e["event"] == "tool_request_not_admitted" && e["tool"] == "public_research"
                ));
            assert_eq!(
                r["mcp_journal"]["source_clarification"]["candidates"][0]["page_id"],
                88
            );
            return;
        }
        let c = &r["mcp_journal"]["source_clarification"];
        assert_eq!(
            c["state"],
            if mode == 10 {
                "subject_choice_requested"
            } else {
                "no_search_candidates"
            }
        );
        assert_eq!(
            c["candidates"].as_array().unwrap().len(),
            if mode == 10 { 2 } else { 0 }
        );
        assert_eq!(c["search_http_success_observed"], true);
        assert_eq!(c["execution_authorized"], false);
        let ev = r["mcp_journal"]["events"].as_array().unwrap();
        assert!(ev.iter().any(|e| e["event"] == "mcp_tool_receipt"
            && e["receipt_id"] == c["search_receipt_id"]
            && e["sha256"] == c["search_receipt_sha256"]));
        return;
    }
    if matches!(mode, 1 | 2 | 4 | 8) {
        assert_eq!(r["actual_geometry_generated"], false, "{r}");
        assert!(!out.exists());
        if matches!(mode, 2 | 4) {
            assert_eq!(r["outcome"]["state"], "prepared_draft");
            assert_eq!(
                r["native_draft"]["state"],
                "isolated_execution_refused_or_failed"
            );
        }
        return;
    }
    assert_eq!(
        r["total_reported_tokens"],
        if inline_researched {
            80
        } else if matches!(mode, 3 | 5 | 6 | 7 | 12) {
            100
        } else {
            160
        }
    );
    if mode == 12 {
        assert_eq!(fs::read(root.join("links-attempted")).unwrap(), b"x");
    }
    assert_eq!(r["actual_geometry_generated"], true, "{r}");
    assert_eq!(r["outcome"]["state"], "prepared_draft");
    let n = &r["native_draft"];
    assert_eq!(n["state"], "isolated_native_document_verified");
    assert_eq!(n["fidelity_scope"], "editable_assumption_based_concept");
    assert_eq!(n["named_reconstruction_completed"], false);
    assert_eq!(n["actual_occurrence_bounds_checked"], 8);
    assert_eq!(n["protected_voids_checked"], 4);
    assert_eq!(n["native_document"]["native_definition_count"], 2);
    assert_eq!(n["native_document"]["native_instance_count"], 4);
    assert_eq!(n["native_document"]["native_group_count"], 2);
    assert_eq!(n["native_document"]["native_graph_verified"], true);
    let b = &n["binding"];
    let e = &b["source_evidence"];
    assert_eq!(e["state"], "research_context_assumption_isolated");
    assert_eq!(e["original_prompt_sha256"], sha(prompt.as_bytes()));
    if photo_preference {
        assert_eq!(e["provisional_concept_only"], true);
        assert_eq!(e["photo_requested_as_reference"], true);
        assert_eq!(e["photo_observation_verified"], false);
        assert_eq!(e["visual_likeness_verified"], false);
    }
    for k in [
        "subject_identity_verified",
        "epoch_verified",
        "measurement_verified",
        "reported_envelope_bound",
        "named_reconstruction_completed",
        "asset_egress_authorized",
        "project_write_authorized",
    ] {
        assert_eq!(e[k], false, "{k}");
    }
    let pins = e["source_pins"].as_array().unwrap();
    if matches!(mode, 3 | 5 | 6 | 7 | 12) {
        assert_eq!(pins.len(), 1);
        let pin = &pins[0];
        assert_eq!(pin["source_url"], source);
        assert_eq!(pin["numeric_observation_count"], 0);
        assert_eq!(pin["numeric_context"], "no_admitted_numeric_observations");
        let dir = research.join("public-research-source");
        assert_eq!(
            pin["source_sha256"],
            sha(&fs::read(dir.join("source.bin")).unwrap())
        );
        assert_eq!(
            pin["derived_text_sha256"],
            sha(&fs::read(dir.join("derived-text.txt")).unwrap())
        );
        for (field, file) in [
            ("parent_receipt_json", "source-receipt.json"),
            ("receipt_json", "derived-text-receipt.json"),
            ("derivation_receipt_json", "derivation-receipt.json"),
        ] {
            assert_eq!(
                pin["receipt_pins"][field],
                sha(&fs::read(dir.join(file)).unwrap())
            );
        }
        assert_eq!(
            e["nominal_values"],
            "explicit_adjustable_concept_assumptions"
        );
        assert!(out.join("document/master.checkpoint.json").is_file());
        return;
    }
    let pin = pins.iter().find(|p| p["lead_id"] == pdf_id).unwrap();
    assert_eq!(pin["source_url"], pdf_url);
    let d = research.join(format!("public-research-source-{pdf_id}"));
    assert_eq!(fs::read(d.join("source.bin")).unwrap(), pdf);
    for (field, file) in [
        ("source_sha256", "source.bin"),
        ("derived_text_sha256", "derived-text.txt"),
    ] {
        assert_eq!(pin[field], sha(&fs::read(d.join(file)).unwrap()));
    }
    for (field, file) in [
        ("parent_receipt_json", "source-receipt.json"),
        ("receipt_json", "derived-text-receipt.json"),
        ("derivation_receipt_json", "derivation-receipt.json"),
    ] {
        assert_eq!(
            pin["receipt_pins"][field],
            sha(&fs::read(d.join(file)).unwrap())
        );
    }
    assert_eq!(
        fs::read(research.join("public-research-source/source.bin")).unwrap(),
        html.as_bytes()
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(out.join("agent-binding.json")).unwrap())
            .unwrap(),
        *b
    );
    assert!(out.join("document/master.checkpoint.json").is_file());
}

#[test]
#[ignore = "actual pinned CLI/native and local interrupted synthetic provider"]
fn actual_desktop_agent_run_cancel_never_replays() {
    use sha2::{Digest, Sha256};
    use tomoai_core::{
        agent_provider::compatible::CompatibleProvider,
        desktop_agent_run::{DesktopAgentConfig, DesktopAgentGrant, DesktopAgentRun},
    };
    let temp = Temp::new();
    let root = temp.0.join("run");
    let cli = PathBuf::from(env!("CARGO_BIN_EXE_tomoai"))
        .canonicalize()
        .unwrap();
    let cli_sha = Sha256::digest(fs::read(&cli).unwrap())
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let config = DesktopAgentConfig {
        cli,
        cli_sha,
        native: PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap()),
        native_sha: std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap(),
        curl: PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap()),
        curl_sha: std::env::var("TOMOAI_COMPAT_CURL_SHA").unwrap(),
        provider: CompatibleProvider::Local { port },
        model: "fixture".into(),
        pdf: None,
    };
    let grant = DesktopAgentGrant {
        public_text: true,
        public_research: false,
        researched_concept: false,
        isolated_draft: true,
        preview: true,
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let server = thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        request(&s);
        write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{}",
            chunk("{", Value::Null)
        )
        .unwrap();
        s.flush().unwrap();
        tx.send(()).unwrap();
        thread::sleep(Duration::from_millis(300));
    });
    let mut job = DesktopAgentRun::start(&config, &grant, &root, PROMPT).unwrap();
    rx.recv_timeout(Duration::from_secs(20)).unwrap();
    job.cancel().unwrap();
    assert!(job.cancel().is_err());
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let status = loop {
        let s = job.poll();
        if s["state"] != "running" && s["state"] != "cancellation_requested" {
            break s;
        }
        assert!(std::time::Instant::now() < deadline);
        thread::sleep(Duration::from_millis(25));
    };
    server.join().unwrap();
    assert_eq!(status["state"], "unknown_no_replay", "{status}");
    assert_eq!(status["usage_unavailable"], true);
    assert_eq!(status["automatic_replay_authorized"], false);
    assert!(root.join("cancel").is_file());
    assert!(!root.join("draft").exists());
    assert!(!root.join("preview").exists());
    assert!(DesktopAgentRun::start(&config, &grant, &root, PROMPT).is_err());
}

#[test]
#[ignore = "requires pinned local curl/native and an existing public synthetic screen draft; explicit local SSE fixture"]
fn actual_cli_refinement_uses_current_controls_and_native_single_undo() {
    let native = PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let draft = PathBuf::from(std::env::var_os("TOMOAI_COMPONENT_REFINEMENT_DRAFT").unwrap());
    let out = PathBuf::from(std::env::var_os("TOMOAI_COMPONENT_REFINEMENT_CLI_OUT").unwrap());
    let preview =
        PathBuf::from(std::env::var_os("TOMOAI_COMPONENT_REFINEMENT_CLI_PREVIEW").unwrap());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut a = loopback_args(l.local_addr().unwrap().port());
    a[0] = "agent-compatible-refine".into();
    a.extend([
        "--draft".into(),
        draft.into_os_string(),
        "--allow-public-component-controls".into(),
        "--allow-isolated-draft".into(),
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        pin.into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-local-render".into(),
        "--preview-out".into(),
        preview.into_os_string(),
    ]);
    let prompt="Please widen the spacing of the repeated screen fins to one metre; keep the base unchanged.";
    let t = thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let f = request_with_schema(&s, "tomoai.component-refinement-turn/1");
        assert_eq!(f["original"], prompt);
        let controls = f["current_controls"].as_array().unwrap();
        let target = controls.iter().find(|v| v["part"] == "fin").unwrap();
        assert_eq!(target["repeats"][0]["pitch_mm"], 750);
        assert_eq!(target["member_count"], 3);
        assert!(target.get("members").is_none());
        for k in [
            "checkpoint_sha256",
            "receipt_sha256",
            "object_id",
            "definition_id",
        ] {
            assert!(!f.to_string().contains(k));
        }
        let decision = json!({"type":"refine","prototype":target["prototype"],"part":target["part"],"change":{"kind":"atomic_repeat_pitch","repeat_index":0,"pitch_mm":1000}});
        let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
        let data = format!(
            "{}data: {}\n\ndata: [DONE]\n\n",
            chunk(&decision.to_string(), json!("stop")),
            usage
        );
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
    });
    let (rc, r) = invoke(child(&a), prompt);
    t.join().unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "loopback_response");
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["provider_boundary_attempts"], 1);
    assert_eq!(r["outcome"]["state"], "verified_native_refinement", "{r}");
    assert_eq!(r["outcome"]["native_successor"]["single_undo"], true);
    assert_eq!(r["outcome"]["native_successor"]["selected_seed_count"], 2);
    assert_eq!(r["native_preview"]["state"], "captured", "{r}");
    assert!(out.join("successor.checkpoint.json").exists());
}

#[test]
fn preliminary_public_named_object_and_missing_dimensions_do_not_require_magic_concept_word() {
    let cases=[
        ("林河展览馆","请自主搜集公开可信的建筑资料和真实照片，以林河展览馆为对象，做达到建筑初步设计深度的可编辑原生精确模型。先观察和组织，再以Block和Group建模。资料没有精确尺寸时使用明确可调的合理假设，不要求测绘级1:1。"),
        ("海湾音乐厅","搜索公开照片和建筑资料，将海湾音乐厅作为建模对象，设计一份可编辑的参数化建筑模型。尺寸缺失时可采用明确合理假设，无需测绘级精度。"),
    ];
    for (name, prompt) in cases {
        let req = json!({"schema":"tomoai.reference-public-discovery/1","prompt":prompt,"allow_named_public_fallback":true});
        let (rc, p) = invoke(
            child(&["prepare-public-reference-discovery".into()]),
            &req.to_string(),
        );
        assert_eq!(rc, 0, "{p}");
        assert_eq!(p["disclosure_manifest"]["public_query"], name);
        assert_eq!(p["actual_network_calls"], 0);
        assert_eq!(p["actual_model_calls"], 0);
        assert_eq!(p["execution_authorized"], false);
        for tail in [
            "同时制作红湖博物馆的可编辑原生精确模型。",
            "以红湖博物馆为对象。",
            "必须使用真实尺寸。",
            "不允许假设。",
            "禁止联网。",
            "用我上传的私人图纸。",
        ] {
            let r = json!({"schema":"tomoai.reference-public-discovery/1","prompt":format!("{prompt}{tail}"),"allow_named_public_fallback":true});
            let (rc, p) = invoke(
                child(&["prepare-public-reference-discovery".into()]),
                &r.to_string(),
            );
            assert_eq!(rc, 2, "{tail}: {p}");
        }
    }
}

#[test]
fn explicit_public_reference_names_need_no_category_suffix_and_optional_alias_is_one_subject() {
    let rest="做达到建筑初步设计深度的可编辑原生精确模型。资料没有精确尺寸时使用明确可调的合理假设，不要求测绘级1:1。";
    for (target, query) in [
        ("银湾之眼", "银湾之眼"),
        ("东港海贝（滨海展览馆）", "东港海贝(滨海展览馆)"),
    ] {
        let prompt = format!("请自主搜集公开建筑资料和真实照片，以{target}为对象，{rest}");
        let req = json!({"schema":"tomoai.reference-public-discovery/1","prompt":prompt,"allow_named_public_fallback":true});
        let (rc, p) = invoke(
            child(&["prepare-public-reference-discovery".into()]),
            &req.to_string(),
        );
        assert_eq!(rc, 0, "{p}");
        assert_eq!(p["disclosure_manifest"]["public_query"], query);
        assert_eq!(p["actual_network_calls"], 0);
        assert_eq!(p["actual_model_calls"], 0);
        assert_eq!(p["execution_authorized"], false);
        for tail in [
            "同时制作松林之塔的可编辑原生模型。",
            "以松林之塔为对象。",
            "不允许假设。",
            "禁止联网。",
            "使用我上传的私人图纸。",
        ] {
            let req = json!({"schema":"tomoai.reference-public-discovery/1","prompt":format!("{prompt}{tail}"),"allow_named_public_fallback":true});
            let (rc, p) = invoke(
                child(&["prepare-public-reference-discovery".into()]),
                &req.to_string(),
            );
            assert_eq!(rc, 2, "{tail}: {p}");
        }
    }
}

#[test]
#[ignore = "requires pinned local curl/native and existing generic public synthetic screen draft; no external model"]
fn actual_cli_split_corrects_one_known_prewriting_geometry_failure() {
    let native = PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let draft = PathBuf::from(std::env::var_os("TOMOAI_COMPONENT_REFINEMENT_DRAFT").unwrap());
    let root = PathBuf::from(std::env::var_os("TOMOAI_SPLIT_CORRECTION_ROOT").unwrap());
    std::fs::create_dir(&root).unwrap();
    let source = draft.join("document/master.checkpoint.json");
    let source_before = std::fs::read(&source).unwrap();
    let original: Value = serde_json::from_slice(&source_before).unwrap();
    let prompt="Split the selected screen base into two separate rectangular pieces, preserving its material and leaving a central gap.";
    for repeat in [false, true] {
        let out = root.join(if repeat {
            "rejected-repeat"
        } else {
            "corrected"
        });
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.set_nonblocking(true).unwrap();
        let mut a = loopback_args(l.local_addr().unwrap().port());
        a[0] = "agent-compatible-split".into();
        let timeout = a.iter().position(|v| v == "--timeout-seconds").unwrap();
        a[timeout + 1] = "60".into();
        a.extend([
            "--draft".into(),
            draft.clone().into_os_string(),
            "--allow-public-component-controls".into(),
            "--allow-isolated-draft".into(),
            "--native-cli".into(),
            native.clone().into_os_string(),
            "--native-sha256".into(),
            pin.clone().into(),
            "--out".into(),
            out.clone().into_os_string(),
        ]);
        let server_out = out.clone();
        let t = thread::spawn(move || {
            let mut previous = None;
            for round in 0..2 {
                let wait = std::time::Instant::now() + Duration::from_secs(60);
                let mut s = loop {
                    match l.accept() {
                        Ok((s, _)) => break s,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && std::time::Instant::now() < wait =>
                        {
                            thread::sleep(Duration::from_millis(15))
                        }
                        Err(e) => panic!("expected correction carrier round {round}: {e}"),
                    }
                };
                let f = request_with_schema(&s, "tomoai.component-split-turn/1");
                assert_eq!(f["original"], prompt);
                for k in [
                    "checkpoint_sha256",
                    "receipt_sha256",
                    "object_id",
                    "definition_id",
                ] {
                    assert!(!f.to_string().contains(k));
                }
                assert!(
                    !server_out.exists(),
                    "no output/native seeds before correction decision"
                );
                // This existing screen is a shared exact-lattice prototype.
                // The ordinary split correction must keep its augmented
                // current descriptor, not accidentally compare a legacy-only
                // control listing and refuse the second local decision.
                assert!(f["offers"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("taper_tier")));
                let tier_controls = f["current_tier_controls"].as_array().unwrap();
                assert_eq!(tier_controls.len(), 2);
                assert!(tier_controls
                    .iter()
                    .all(|tier| tier["prototype"] == "screen"));
                let target = f["current_controls"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|v| v["prototype"] == "screen" && v["part"] == "base")
                    .unwrap();
                assert_eq!(target["size_mm"], json!([3000, 500, 250]));
                let invalid = json!({"type":"split_rect_member","prototype":target["prototype"],"part":target["part"],"parts":[{"key":"left","origin_mm":[0,0,0],"size_mm":[2000,500,250]},{"key":"right","origin_mm":[1000,0,0],"size_mm":[2000,500,250]}]});
                let decision = if round == 0 {
                    assert!(f.get("geometry_correction").is_none());
                    previous = Some(invalid.clone());
                    invalid
                } else {
                    let c = &f["geometry_correction"];
                    assert_eq!(c["state"], "known_local_prewrite_geometry_rejection");
                    assert_eq!(c["remaining_corrections"], 1);
                    assert_eq!(c["review"]["current_size_mm"], json!([3000, 500, 250]));
                    assert_eq!(
                        c["review"]["submitted_parts"],
                        previous.as_ref().unwrap()["parts"]
                    );
                    assert_eq!(
                        c["review"]["geometry_error"]["message"],
                        "subparts have positive overlap"
                    );
                    assert_eq!(c["review"]["native_started"], false);
                    if repeat {
                        previous.clone().unwrap()
                    } else {
                        json!({"type":"split_rect_member","prototype":target["prototype"],"part":target["part"],"parts":[{"key":"left","origin_mm":[0,0,0],"size_mm":[1250,500,250]},{"key":"right","origin_mm":[1750,0,0],"size_mm":[1250,500,250]}]})
                    }
                };
                let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
                let data = format!(
                    "{}data: {}\n\ndata: [DONE]\n\n",
                    chunk(&decision.to_string(), json!("stop")),
                    usage
                );
                write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
            }
        });
        let (rc, r) = invoke(child(&a), prompt);
        t.join().unwrap();
        assert_eq!(r["mode"], "loopback_response", "{r}");
        assert_eq!(r["actual_remote_model_calls"], 0);
        assert_eq!(r["provider_boundary_attempts"], 2);
        assert_eq!(r["provider_streams_complete"], true);
        assert_eq!(r["token_usage_complete"], true);
        assert_eq!(r["total_reported_tokens"], 260);
        assert_eq!(
            r["proposal_reviews"][0]["state"],
            "prewrite_geometry_rejected"
        );
        assert_eq!(r["proposal_reviews"].as_array().unwrap().len(), 2);
        if repeat {
            assert_eq!(
                r["proposal_reviews"][1]["state"],
                "identical_correction_rejected"
            );
            assert_eq!(r["outcome"]["state"], "refinement_refused_or_failed");
            assert_eq!(r["actual_native_document_edited"], false);
            assert!(!out.exists());
        } else {
            assert_eq!(rc, 0, "{r}");
            assert_eq!(
                r["proposal_reviews"][1]["state"],
                "correction_geometry_admitted"
            );
            assert_ne!(
                r["proposal_reviews"][0]["decision_sha256"],
                r["proposal_reviews"][1]["decision_sha256"]
            );
            assert_eq!(r["outcome"]["state"], "verified_native_refinement", "{r}");
            assert_eq!(r["outcome"]["native_successor"]["single_undo"], true);
            assert_eq!(
                r["outcome"]["native_successor"]["new_parts"]
                    .as_array()
                    .unwrap()
                    .len(),
                2
            );
            let successor = out.join("successor.checkpoint.json");
            let after: Value = serde_json::from_slice(&std::fs::read(&successor).unwrap()).unwrap();
            assert_eq!(
                after["revision"].as_u64().unwrap(),
                original["revision"].as_u64().unwrap() + 1
            );
            let batch = root.join("undo.batch.json");
            let undone = root.join("undo.checkpoint.json");
            std::fs::write(&batch,json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":after["revision"],"commands":[{"type":"undo"}]}).to_string()).unwrap();
            let res = Command::new(&native)
                .args(["kernel", "apply", "--commands"])
                .arg(&batch)
                .arg("--checkpoint-in")
                .arg(&successor)
                .arg("--checkpoint-out")
                .arg(&undone)
                .output()
                .unwrap();
            assert!(
                res.status.success(),
                "{}",
                String::from_utf8_lossy(&res.stderr)
            );
            let undone: Value = serde_json::from_slice(&std::fs::read(undone).unwrap()).unwrap();
            let n = undone["cursor"].as_u64().unwrap() as usize;
            let m = original["cursor"].as_u64().unwrap() as usize;
            assert_eq!(
                undone["edits"][n - 1]["document"],
                original["edits"][m - 1]["document"]
            );
            println!(
                "actual local SSE correction then one native edit/Undo, rev {} -> {} -> {}",
                original["revision"], after["revision"], undone["revision"]
            );
        }
        assert_eq!(std::fs::read(&source).unwrap(), source_before);
    }
}

#[test]
#[ignore = "requires pinned local curl and native carrier plus prior generic public tier draft; no remote model"]
fn actual_cli_current_tier_control_loopback_then_native_fork() {
    let draft = PathBuf::from(std::env::var_os("TOMOAI_TIER_AGENT_DRAFT").unwrap());
    let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
    let original = fs::read(draft.join("document/master.checkpoint.json")).unwrap();
    let tmp = Temp::new();
    let out = tmp.0.join("tier-edited");
    let preview = tmp.0.join("preview");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut args = loopback_args(listener.local_addr().unwrap().port());
    args[0] = "agent-compatible-split".into();
    args.extend([
        "--draft".into(),
        draft.clone().into_os_string(),
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        pin.into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-isolated-draft".into(),
        "--allow-public-component-controls".into(),
        "--allow-local-render".into(),
        "--preview-out".into(),
        preview.clone().into_os_string(),
    ]);
    let prompt = "Keep the right-hand tier unchanged; taper the left tier smoothly to half its width and depth at the top, centered, maintaining its height and openings.";
    let server = thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        let mut s = loop {
            match listener.accept() {
                Ok((s, _)) => break s,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(20))
                }
                Err(e) => panic!("missing local tier model request: {e}"),
            }
        };
        s.set_nonblocking(false).unwrap();
        let frame = request_with_schema(&s, "tomoai.component-split-turn/1");
        assert_eq!(frame["original"], prompt);
        assert!(frame["offers"]
            .as_array()
            .unwrap()
            .contains(&json!("taper_tier")));
        let tiers = frame["current_tier_controls"].as_array().unwrap();
        assert_eq!(tiers.len(), 2);
        // Select by actual spatial distinction, not prefilled target IDs.
        let target = tiers
            .iter()
            .min_by_key(|t| t["world_bounds_mm"]["min_mm"][0].as_i64().unwrap())
            .unwrap();
        let extent = target["source_extent_mm"].as_array().unwrap();
        let (w, d) = (extent[0].as_i64().unwrap(), extent[1].as_i64().unwrap());
        assert_eq!([w, d], [4000, 4000]);
        assert_eq!(target["owned_void_count"], 1);
        for key in [
            "receipt_sha256",
            "checkpoint_sha256",
            "object_id",
            "definition_id",
            "body_id",
            "staged_origin_mm",
        ] {
            assert!(
                !frame.to_string().contains(key),
                "private native field disclosed: {key}"
            );
        }
        let decision = json!({"type":"taper_tier","prototype":target["prototype"],"instance":target["instance"],
            "bottom_offset_mm":[0,0],"bottom_size_mm":[w,d],
            "top_offset_mm":[w/4,d/4],"top_size_mm":[w/2,d/2],"deform_owned_voids":true});
        let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":20,"completion_tokens":14,"total_tokens":34}});
        let data = format!(
            "{}data: {}\n\ndata: [DONE]\n\n",
            chunk(&decision.to_string(), json!("stop")),
            usage
        );
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
    });
    let (rc, r) = invoke(child(&args), prompt);
    server.join().unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "loopback_response");
    assert_eq!(r["provider_boundary_attempts"], 1);
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["outcome"]["state"], "verified_native_refinement", "{r}");
    assert_eq!(r["outcome"]["selected_control"]["type"], "taper_tier");
    assert_eq!(
        r["outcome"]["selected_control"]["top_size_mm"],
        json!([2000, 2000])
    );
    let result = &r["outcome"]["native_successor"];
    assert_eq!(result["state"], "isolated_same_history_tier_fork_verified");
    assert_eq!(result["native_undo_steps"], 1);
    assert_eq!(result["world_occurrences_checked"], 12);
    assert_eq!(result["protected_voids_checked"], 2);
    assert_eq!(
        result["unselected_roots_and_original_geometry_preserved"],
        true
    );
    assert_eq!(
        fs::read(draft.join("document/master.checkpoint.json")).unwrap(),
        original
    );
    assert!(out.join("successor.checkpoint.json").is_file());
    assert!(preview.join("preview.png").is_file(), "{r}");
}

#[test]
#[ignore = "requires pinned local curl/native and existing generic two-tier public concept; local SSE only"]
fn actual_cli_world_profile_selects_current_contiguous_tiers_then_native() {
    let draft = PathBuf::from(std::env::var_os("TOMOAI_PROFILE_AGENT_DRAFT").unwrap());
    let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
    let root = PathBuf::from(std::env::var_os("TOMOAI_PROFILE_AGENT_OUT").unwrap());
    fs::create_dir(&root).unwrap();
    let out = root.join("edited");
    let preview = root.join("preview");
    let source = draft.join("document/master.checkpoint.json");
    let original = fs::read(&source).unwrap();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let mut a = loopback_args(l.local_addr().unwrap().port());
    a[0] = "agent-compatible-split".into();
    let timeout = a.iter().position(|v| v == "--timeout-seconds").unwrap();
    a[timeout + 1] = "90".into();
    a.extend([
        "--draft".into(),
        draft.into_os_string(),
        "--native-cli".into(),
        native.clone().into_os_string(),
        "--native-sha256".into(),
        pin.into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-isolated-draft".into(),
        "--allow-public-component-controls".into(),
        "--allow-local-render".into(),
        "--preview-out".into(),
        preview.clone().into_os_string(),
    ]);
    let prompt="Give the two contiguous occupied tiers a single editable nominal concept profile. Keep their bottom footprint, set the shared middle section to 75% of its width and 80% of its depth with a centered inset; make the top width 87.5% and depth about 91.67% (250mm less than existing), centered. Keep existing height and transform owned openings with the same profile; leave the adjacent small object unchanged.";
    let attempt_root = root.clone();
    let server_out = out.clone();
    let server = thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(90);
        let mut s = loop {
            match l.accept() {
                Ok((s, _)) => break s,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(20))
                }
                Err(e) => panic!("missing nominal profile loopback request: {e}"),
            }
        };
        s.set_nonblocking(false).unwrap();
        let frame = request_with_schema(&s, "tomoai.component-split-turn/1");
        assert_eq!(frame["original"], prompt);
        assert!(frame["offers"]
            .as_array()
            .unwrap()
            .contains(&json!("taper_world_profile")));
        let mut tiers = frame["current_nominal_tiers"].as_array().unwrap().clone();
        tiers.sort_by_key(|v| v["world_nominal_bounds_mm"]["min_mm"][2].as_i64().unwrap());
        assert_eq!(tiers.len(), 2);
        assert_eq!(
            tiers[0]["world_nominal_bounds_mm"]["max_mm"][2],
            tiers[1]["world_nominal_bounds_mm"]["min_mm"][2]
        );
        assert!(tiers.iter().all(|t| t["owned_void_count"] == 1));
        for key in [
            "receipt_sha256",
            "checkpoint_sha256",
            "object_id",
            "definition_id",
            "body_id",
            "staged_origin_mm",
        ] {
            assert!(
                !frame.to_string().contains(key),
                "private native field in model frame: {key}"
            );
        }
        let lo = &tiers[0]["world_nominal_bounds_mm"]["min_mm"];
        let w = tiers[0]["source_extent_mm"][0].as_i64().unwrap();
        let d = tiers[0]["source_extent_mm"][1].as_i64().unwrap();
        let x = lo[0].as_i64().unwrap();
        let y = lo[1].as_i64().unwrap();
        assert_eq!((w, d), (4000, 3000));
        let middle = [w * 3 / 4, d * 4 / 5];
        let top = [w * 7 / 8, d - 250];
        let z0 = &tiers[0]["world_nominal_bounds_mm"]["min_mm"][2];
        let z1 = &tiers[0]["world_nominal_bounds_mm"]["max_mm"][2];
        let z2 = &tiers[1]["world_nominal_bounds_mm"]["max_mm"][2];
        let decision = json!({"type":"taper_world_profile","instances":[tiers[0]["instance"],tiers[1]["instance"]],
            "stations":[{"z_mm":z0,"origin_xy_mm":[x,y],"size_xy_mm":[w,d]},
            {"z_mm":z1,"origin_xy_mm":[x+(w-middle[0])/2,y+(d-middle[1])/2],"size_xy_mm":middle},
            {"z_mm":z2,"origin_xy_mm":[x+(w-top[0])/2,y+(d-top[1])/2],"size_xy_mm":top}],
            "deform_owned_voids":true});
        let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":20,"completion_tokens":14,"total_tokens":34}});
        let initial = json!({"type":"taper_world_profile","instances":decision["instances"],
            "stations":[{"z_mm":z0,"origin_xy_mm":[x,y],"size_xy_mm":[w,d]},
            {"z_mm":z1,"origin_xy_mm":[x,y],"size_xy_mm":[w,d]},
            {"z_mm":z2,"origin_xy_mm":[x,y],"size_xy_mm":[w,d]}],
            "deform_owned_voids":true});
        let data = format!(
            "{}data: {}\n\ndata: [DONE]\n\n",
            chunk(&initial.to_string(), json!("stop")),
            usage
        );
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
        drop(s);
        let mut s = loop {
            match l.accept() {
                Ok((s, _)) => break s,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(20))
                }
                Err(e) => panic!("missing profile no-op correction: {e}"),
            }
        };
        s.set_nonblocking(false).unwrap();
        let next = request_with_schema(&s, "tomoai.component-split-turn/1");
        assert_eq!(next["original"], prompt);
        let correction = &next["geometry_correction"];
        assert_eq!(correction["state"], "known_local_prewrite_profile_noop");
        assert_eq!(correction["instances"], initial["instances"]);
        assert_eq!(correction["stations"], initial["stations"]);
        assert_eq!(correction["native_started"], false);
        assert!(
            !server_out.exists(),
            "no native output reserved before correction"
        );
        let saved: Value = serde_json::from_slice(
            &fs::read(attempt_root.join("edited.profile-attempt-01.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(saved["request"]["stations"], initial["stations"]);
        assert_eq!(saved["native_started_at_binding"], false);
        assert!(!next.to_string().contains("receipt_sha256"));
        assert!(!next.to_string().contains("checkpoint_sha256"));
        assert!(!next.to_string().contains("profile-attempt-01"));
        let data = format!(
            "{}data: {}\n\ndata: [DONE]\n\n",
            chunk(&decision.to_string(), json!("stop")),
            usage
        );
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
    });
    let (rc, r) = invoke(child(&a), prompt);
    server.join().unwrap();
    fs::write(root.join("agent-loopback-receipt.json"), r.to_string()).unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "loopback_response");
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["provider_boundary_attempts"], 2);
    assert_eq!(r["proposal_reviews"][0]["state"], "profile_request_bound");
    assert_eq!(
        r["proposal_reviews"][1]["state"],
        "profile_prewrite_all_noop"
    );
    assert_eq!(r["proposal_reviews"][2]["state"], "profile_request_bound");
    assert_eq!(r["outcome"]["state"], "verified_native_refinement", "{r}");
    let result = &r["outcome"]["native_successor"];
    assert_eq!(
        r["outcome"]["selected_control"]["type"],
        "taper_world_profile"
    );
    assert_eq!(
        result["schema"],
        "tomoai.component-tier-world-profile-result/1"
    );
    let final_attempt: Value =
        serde_json::from_slice(&fs::read(root.join("edited.profile-attempt-02.json")).unwrap())
            .unwrap();
    assert_eq!(final_attempt["request"], result["request"]);
    assert_eq!(result["world_occurrences_checked"], 7);
    assert_eq!(result["raw_material_proof"]["selected_member_count"], 6);
    assert_eq!(result["raw_material_proof"]["protected_void_count"], 2);
    assert_eq!(
        result["raw_material_proof"]["positive_intersection_involving_selected"],
        0
    );
    assert_eq!(result["native_undo_steps"], 1);
    assert_eq!(result["selected_identity_preserved"], true);
    assert_eq!(result["all_other_native_rows_preserved"], true);
    assert_eq!(result["raw_z_station_equality_verified"], true);
    assert_eq!(result["piecewise_planar_not_curved"], true);
    assert_eq!(fs::read(source).unwrap(), original);
    assert!(out.join("successor.checkpoint.json").is_file());
    assert!(preview.join("preview.png").is_file(), "{r}");
}

#[test]
#[ignore = "requires retained public isolated original and its verified native split successor; read-only local SSE stop"]
fn actual_cli_world_profile_offers_current_verified_split_chain_controls() {
    let draft = PathBuf::from(std::env::var_os("TOMOAI_PROFILE_CHAIN_DRAFT").unwrap());
    let prior = PathBuf::from(std::env::var_os("TOMOAI_PROFILE_CHAIN_PREVIOUS").unwrap());
    let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
    let tmp = Temp::new();
    let out = tmp.0.join("must-not-create");
    let p = prior.join("successor.checkpoint.json");
    let original = fs::read(&p).unwrap();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let mut a = loopback_args(l.local_addr().unwrap().port());
    a[0] = "agent-compatible-split".into();
    let timeout = a.iter().position(|v| v == "--timeout-seconds").unwrap();
    a[timeout + 1] = "180".into();
    a.extend([
        "--draft".into(),
        draft.into_os_string(),
        "--previous-split".into(),
        prior.into_os_string(),
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        pin.into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-isolated-draft".into(),
        "--allow-public-component-controls".into(),
    ]);
    let server = thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(180);
        let mut s = loop {
            match l.accept() {
                Ok((s, _)) => break s,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(30))
                }
                Err(e) => panic!("missing retained current profile controls: {e}"),
            }
        };
        s.set_nonblocking(false).unwrap();
        let f = request_with_schema(&s, "tomoai.component-split-turn/1");
        assert!(f["offers"]
            .as_array()
            .unwrap()
            .contains(&json!("taper_world_profile")));
        let tiers = f["current_nominal_tiers"].as_array().unwrap();
        assert!(tiers.len() >= 2);
        assert!(tiers
            .iter()
            .any(|a| tiers.iter().any(|b| a["instance"] != b["instance"]
                && a["world_nominal_bounds_mm"]["max_mm"][2]
                    == b["world_nominal_bounds_mm"]["min_mm"][2])));
        for key in [
            "checkpoint_sha256",
            "receipt_sha256",
            "object_id",
            "definition_id",
            "body_id",
            "staged_origin_mm",
        ] {
            assert!(!f.to_string().contains(key));
        }
        let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":12,"completion_tokens":8,"total_tokens":20}});
        let data = format!(
            "{}data: {}\n\ndata: [DONE]\n\n",
            chunk(
                r#"{"type":"stop","reason":"ambiguous_or_unsupported"}"#,
                json!("stop")
            ),
            usage
        );
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
        println!(
            "actual current previous split chain exposes {} contiguous-profile candidates",
            tiers.len()
        );
    });
    let (rc, r) = invoke(
        child(&a),
        "Review the available concept profile controls; do not make changes in this local test.",
    );
    server.join().unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["outcome"]["state"], "need_user_choice", "{r}");
    assert_eq!(r["provider_boundary_attempts"], 1);
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["actual_native_document_edited"], false);
    assert!(!out.exists());
    assert_eq!(fs::read(p).unwrap(), original);
}
#[test]
#[ignore = "requires pinned local curl, native batch carrier and existing synthetic generic facade source"]
fn actual_cli_facade_pattern_atomic_with_capability_and_cold_continuation() {
    let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
    let draft = PathBuf::from(std::env::var_os("TOMOAI_FACADE_PATTERN_SOURCE").unwrap());
    let root = PathBuf::from(std::env::var_os("TOMOAI_FACADE_PATTERN_CLI_OUTPUT").unwrap());
    fs::create_dir(&root).unwrap();
    let original = fs::read(draft.join("document/master.checkpoint.json")).unwrap();
    let edited = root.join("edited");
    for mode in 0..3 {
        let out = match mode {
            0 => root.join("unoffered"),
            1 => edited.clone(),
            _ => root.join("continued"),
        };
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.set_nonblocking(true).unwrap();
        let mut a = loopback_args(l.local_addr().unwrap().port());
        a[0] = "agent-compatible-split".into();
        let timeout = a.iter().position(|v| v == "--timeout-seconds").unwrap();
        a[timeout + 1] = "180".into();
        a.extend([
            "--draft".into(),
            draft.clone().into_os_string(),
            "--native-cli".into(),
            native.clone().into_os_string(),
            "--native-sha256".into(),
            pin.clone().into(),
            "--out".into(),
            out.clone().into_os_string(),
            "--allow-isolated-draft".into(),
            "--allow-public-component-controls".into(),
        ]);
        if mode != 0 {
            a.push("--allow-facade-pattern".into());
        }
        if mode == 1 {
            a.extend([
                "--allow-local-render".into(),
                "--preview-out".into(),
                root.join("preview").into_os_string(),
            ]);
        }
        if mode == 2 {
            a.extend(["--previous-split".into(), edited.clone().into_os_string()]);
        }
        let prompt = if mode == 2 {
            "Refine one current lower facade rib once more, leaving a middle gap."
        } else {
            "Refine the existing facade members together as paired ribs with a central gap, preserving their materials and shared instances."
        };
        let server = thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(180);
            let mut s = loop {
                match l.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(20))
                    }
                    Err(e) => panic!("missing actual facade fixture transport: {e}"),
                }
            };
            let f = request_with_schema(&s, "tomoai.component-split-turn/1");
            assert_eq!(f["original"], prompt);
            for key in [
                "receipt_sha256",
                "checkpoint_sha256",
                "body_id",
                "object_id",
                "definition_id",
                "staged_origin_mm",
            ] {
                assert!(!f.to_string().contains(key));
            }
            assert_eq!(
                f["offers"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("refine_facade_pattern")),
                mode != 0
            );
            let all = f["current_controls"].as_array().unwrap();
            let targets = if mode == 0 {
                all.iter()
                    .filter(|v| v["role"] == "facade_frame")
                    .map(|v| json!({"prototype":v["prototype"],"part":v["part"],"role":v["role"]}))
                    .collect::<Vec<_>>()
            } else {
                f["facade_pattern_targets"].as_array().unwrap().clone()
            };
            let decision = if mode == 2 {
                assert_eq!(targets.len(), 6);
                assert!(!targets
                    .iter()
                    .any(|t| t["prototype"] == "lower" && t["part"] == "east"));
                let t = targets
                    .iter()
                    .find(|t| t["prototype"] == "lower" && t["part"] == "east/rib-00")
                    .unwrap();
                let size = all
                    .iter()
                    .find(|v| v["prototype"] == t["prototype"] && v["part"] == t["part"])
                    .unwrap()["size_mm"]
                    .clone();
                assert_eq!(size, json!([1000, 200, 3000]));
                json!({"type":"refine_facade_pattern","patterns":[{"targets":[t],"series":[{"key_prefix":"sub","origin_mm":[0,0,0],"size_mm":[400,size[1],size[2]],"repeat":[{"axis":"x","count":2,"step_mm":600}]}]}]})
            } else {
                assert_eq!(targets.len(), 3);
                let t = &targets[0];
                let size = all
                    .iter()
                    .find(|v| v["prototype"] == t["prototype"] && v["part"] == t["part"])
                    .unwrap()["size_mm"]
                    .clone();
                assert_eq!(size, json!([3000, 200, 3000]));
                json!({"type":"refine_facade_pattern","patterns":[{"targets":targets,"series":[{"key_prefix":"rib","origin_mm":[0,0,0],"size_mm":[1000,size[1],size[2]],"repeat":[{"axis":"x","count":2,"step_mm":2000}]}]}]})
            };
            let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":120,"completion_tokens":40,"total_tokens":160}});
            let data = format!(
                "{}data: {}\n\ndata: [DONE]\n\n",
                chunk(&decision.to_string(), json!("stop")),
                usage
            );
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
        });
        let (rc, r) = invoke(child(&a), prompt);
        server.join().unwrap();
        fs::write(root.join(format!("agent-{mode}.json")), r.to_string()).unwrap();
        assert_eq!(r["actual_remote_model_calls"], 0);
        assert_eq!(r["provider_boundary_attempts"], 1);
        assert_eq!(r["total_reported_tokens"], 160);
        if mode == 0 {
            assert_eq!(r["outcome"]["state"], "refinement_refused_or_failed");
            assert!(!out.exists());
            continue;
        }
        assert_eq!(rc, 0, "{r}");
        assert_eq!(r["outcome"]["state"], "verified_native_refinement", "{r}");
        assert_eq!(
            r["outcome"]["selected_control"]["type"],
            "refine_facade_pattern"
        );
        let n = &r["outcome"]["native_successor"];
        assert_eq!(n["single_undo"], true);
        assert_eq!(
            n["world_occurrences_checked"],
            if mode == 1 { 10 } else { 12 }
        );
        assert_eq!(n["successor_revision"], if mode == 1 { 15 } else { 16 });
        assert!(out.join("successor.checkpoint.json").is_file());
        if mode == 1 {
            assert_eq!(r["native_preview"]["state"], "captured", "{r}");
            assert!(root.join("preview/preview.png").is_file());
        }
    }
    assert_eq!(
        fs::read(draft.join("document/master.checkpoint.json")).unwrap(),
        original
    );
}
#[test]
#[ignore = "requires pinned local curl/native and genuine retained generic tapered profile recovery"]
fn actual_cli_tapered_facade_pattern_preserves_current_profile() {
    let path = |k: &str| PathBuf::from(std::env::var_os(k).unwrap());
    let draft = path("TOMOAI_TAPERED_FACADE_DRAFT");
    let attempt = path("TOMOAI_TAPERED_FACADE_ATTEMPT");
    let recovered = path("TOMOAI_TAPERED_FACADE_RECOVERED");
    let native = path("TOMOAI_ANALYTIC_NATIVE");
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
    let manifest = std::env::var("TOMOAI_TAPERED_FACADE_MANIFEST_SHA").unwrap();
    let root = path("TOMOAI_TAPERED_FACADE_CLI_OUTPUT");
    fs::create_dir(&root).unwrap();
    let out = root.join("edited");
    let preview = root.join("preview");
    let original = fs::read(recovered.join("successor.checkpoint.json")).unwrap();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let mut a = loopback_args(l.local_addr().unwrap().port());
    a[0] = "agent-compatible-split".into();
    let timeout = a.iter().position(|v| v == "--timeout-seconds").unwrap();
    a[timeout + 1] = "180".into();
    a.extend([
        "--draft".into(),
        draft.clone().into_os_string(),
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        pin.into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-isolated-draft".into(),
        "--allow-public-component-controls".into(),
        "--allow-facade-pattern".into(),
        "--world-profile".into(),
        recovered.clone().into_os_string(),
        "--profile-attempt".into(),
        attempt.into_os_string(),
        "--seed-manifest-sha256".into(),
        manifest.into(),
        "--allow-local-render".into(),
        "--preview-out".into(),
        preview.clone().into_os_string(),
    ]);
    let prompt="Refine the existing tapered glazing into two editable panels with a distinct gap, preserving the tapered profile and protected openings.";
    // Wrong manifest pin must stop before a provider connection or native output.
    let mut bad = a.clone();
    let index = bad
        .iter()
        .position(|v| v == "--seed-manifest-sha256")
        .unwrap();
    bad[index + 1] = "0".repeat(64).into();
    let (_, refused) = invoke(child(&bad), prompt);
    assert_eq!(refused["provider_boundary_attempts"], 0);
    assert_eq!(refused["outcome"]["state"], "refinement_refused_or_failed");
    assert!(!out.exists());
    assert!(matches!(l.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
    let server = thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(180);
        let mut s = loop {
            match l.accept() {
                Ok((s, _)) => break s,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(20))
                }
                Err(e) => panic!("missing actual tapered fixture transport: {e}"),
            }
        };
        let f = request_with_schema(&s, "tomoai.component-tapered-facade-turn/1");
        assert_eq!(f["original"], prompt);
        assert_eq!(f["listed_member_count"], 1);
        assert_eq!(f["current_world_occurrences"], 7);
        assert_eq!(
            f["coordinate_basis"],
            "original_member_nominal_parameter_mm_not_current_world_aabb"
        );
        for key in [
            "object_id",
            "body_id",
            "definition_id",
            "checkpoint_sha256",
            "source_receipt_sha256",
            "native_archive_sha256",
            "raw_world_stations",
        ] {
            assert!(!f.to_string().contains(key));
        }
        let groups = f["current_member_groups"].as_array().unwrap();
        assert_eq!(groups.len(), 1);
        let g = &groups[0];
        assert_eq!(g["role"], "glazing");
        let sz = &g["source_parameter_size_mm"];
        assert_eq!(*sz, json!([3520, 240, 3760]));
        let member = &g["members"][0];
        let decision = json!({"type":"refine_facade_pattern","patterns":[{"targets":[{"prototype":g["prototype"],"part":member[0],"role":g["role"]}],"series":[{"key_prefix":"panel","origin_mm":[100,10,0],"size_mm":[1000,sz[1].as_i64().unwrap()-20,sz[2]],"repeat":[{"axis":"x","count":2,"step_mm":2200}]}]}]});
        let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":120,"completion_tokens":37,"total_tokens":157}});
        let data = format!(
            "{}data: {}\n\ndata: [DONE]\n\n",
            chunk(&decision.to_string(), json!("stop")),
            usage
        );
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
    });
    let (rc, r) = invoke(child(&a), prompt);
    server.join().unwrap();
    fs::write(root.join("agent-receipt.json"), r.to_string()).unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "loopback_response");
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["provider_boundary_attempts"], 1);
    assert_eq!(r["total_reported_tokens"], 157);
    assert_eq!(r["outcome"]["state"], "verified_native_refinement", "{r}");
    let n = &r["outcome"]["native_successor"];
    assert_eq!(n["schema"], "tomoai.tapered-facade-grid-result/1");
    assert_eq!(n["source_revision"], 20);
    assert_eq!(n["successor_revision"], 21);
    assert_eq!(n["world_occurrences_checked"], 8);
    assert_eq!(n["strict_material_subset"], true);
    assert_eq!(n["raw_material_proof"]["strict_protected_void_checks"], 4);
    assert_eq!(n["single_undo"], true);
    assert_eq!(r["native_preview"]["state"], "captured", "{r}");
    assert!(preview.join("preview.png").is_file());
    assert_eq!(
        fs::read(recovered.join("successor.checkpoint.json")).unwrap(),
        original
    );
}
#[test]
#[ignore = "requires pinned native and curl, retained actual generic flat storey source and request"]
fn actual_cli_storey_core_revision_from_logical_controls() {
    let path = |k: &str| PathBuf::from(std::env::var_os(k).unwrap());
    let draft = path("TOMOAI_STOREY_AGENT_SOURCE");
    let request = path("TOMOAI_STOREY_AGENT_REQUEST");
    let root = path("TOMOAI_STOREY_AGENT_OUT");
    let native = path("TOMOAI_ANALYTIC_NATIVE");
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
    fs::create_dir(&root).unwrap();
    let out = root.join("edited");
    let original = fs::read(draft.join("document/master.checkpoint.json")).unwrap();
    let mut choice: Value = serde_json::from_slice(&fs::read(request).unwrap()).unwrap();
    let o = choice.as_object_mut().unwrap();
    for k in [
        "schema",
        "receipt_sha256",
        "checkpoint_sha256",
        "revision",
        "basis",
        "scope",
    ] {
        o.remove(k);
    }
    o.insert("type".into(), json!("storey_core_revision"));
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let mut a = loopback_args(l.local_addr().unwrap().port());
    a[0] = "agent-compatible-split".into();
    let timeout = a.iter().position(|v| v == "--timeout-seconds").unwrap();
    a[timeout + 1] = "180".into();
    a.extend([
        "--draft".into(),
        draft.clone().into_os_string(),
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        pin.into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-isolated-draft".into(),
        "--allow-public-component-controls".into(),
        "--allow-storey-core-revision".into(),
        "--allow-local-render".into(),
        "--preview-out".into(),
        root.join("preview").into_os_string(),
    ]);
    let prompt="Connect the existing floor deck and hollow the selected conceptual core for a shaft and portal, preserving the rest.";
    let server = thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(180);
        let mut s = loop {
            match l.accept() {
                Ok((s, _)) => break s,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(20))
                }
                Err(e) => panic!("missing storey transport: {e}"),
            }
        };
        let f = request_with_schema(&s, "tomoai.storey-core-revision-turn/1");
        assert_eq!(f["goal"], prompt);
        for k in [
            "receipt_sha256",
            "checkpoint_sha256",
            "body_id",
            "object_id",
            "definition_id",
            "staged_origin_mm",
        ] {
            assert!(!f.to_string().contains(k));
        }
        let offered = f["current_prototypes"][choice["prototype"].as_str().unwrap()]
            .as_array()
            .unwrap();
        assert_eq!(offered.len(), 3);
        assert_eq!(offered.iter().filter(|c| c["role"] == "floor").count(), 2);
        assert_eq!(offered.iter().filter(|c| c["role"] == "core").count(), 1);
        assert!(offered.iter().all(|c| c["occurrence_count"] == 2));
        let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":120,"completion_tokens":40,"total_tokens":160}});
        let data = format!(
            "{}data: {}\n\ndata: [DONE]\n\n",
            chunk(&choice.to_string(), json!("stop")),
            usage
        );
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
    });
    let (rc, r) = invoke(child(&a), prompt);
    server.join().unwrap();
    fs::write(root.join("agent.json"), r.to_string()).unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["provider_boundary_attempts"], 1);
    assert_eq!(r["outcome"]["state"], "verified_native_refinement", "{r}");
    let n = &r["outcome"]["native_successor"];
    assert_eq!(n["world_occurrences_checked"], 26);
    assert_eq!(n["successor_revision"], 13);
    assert_eq!(n["single_undo"], true);
    assert_eq!(r["native_preview"]["state"], "captured", "{r}");
    assert_eq!(
        fs::read(draft.join("document/master.checkpoint.json")).unwrap(),
        original
    );
}
#[test]
#[ignore = "requires pinned native/curl and retained actual generic tapered storey source"]
fn actual_cli_profile_storey_revision_from_compact_logical_controls() {
    let path = |k: &str| PathBuf::from(std::env::var_os(k).unwrap());
    let source = path("TOMOAI_PROFILE_STOREY_AGENT_SOURCE");
    let draft = source.join("original");
    let attempt = source.join("retained");
    let recovered = source.join("profile");
    let root = path("TOMOAI_PROFILE_STOREY_AGENT_OUT");
    let native = path("TOMOAI_ANALYTIC_NATIVE");
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
    fs::create_dir(&root).unwrap();
    let out = root.join("edited");
    let current = fs::read(recovered.join("successor.checkpoint.json")).unwrap();
    let original = fs::read(draft.join("document/master.checkpoint.json")).unwrap();
    let request: Value =
        serde_json::from_slice(&fs::read(source.join("edited/request.json")).unwrap()).unwrap();
    let choice = json!({"type":"storey_core_revision","prototype":request["prototype"],"instance":request["instance"],"floor_parts":[request["targets"][0]["part"],request["targets"][1]["part"]],"core_part":request["targets"][2]["part"],"shaft":{"width_mm":request["shaft"]["size_mm"][0],"depth_mm":request["shaft"]["size_mm"][1]},"portal":{"side":"negative_y","width_mm":request["portal"]["size_mm"][0],"height_mm":request["portal"]["size_mm"][2]}});
    let manifest = fs::read(recovered.join("seed-manifest.json")).unwrap();
    use sha2::{Digest, Sha256};
    let manifest_pin: String = Sha256::digest(&manifest)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let mut a = loopback_args(l.local_addr().unwrap().port());
    a[0] = "agent-compatible-split".into();
    let timeout = a.iter().position(|v| v == "--timeout-seconds").unwrap();
    a[timeout + 1] = "180".into();
    a.extend([
        "--draft".into(),
        draft.clone().into_os_string(),
        "--profile-attempt".into(),
        attempt.into_os_string(),
        "--world-profile".into(),
        recovered.clone().into_os_string(),
        "--seed-manifest-sha256".into(),
        manifest_pin.into(),
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        pin.into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-isolated-draft".into(),
        "--allow-public-component-controls".into(),
        "--allow-storey-core-revision".into(),
        "--allow-local-render".into(),
        "--preview-out".into(),
        root.join("preview").into_os_string(),
    ]);
    let prompt="Connect a representative existing sloped floor and make an explicit conceptual continuous shaft with a doorway while preserving the rest.";
    let before_native = out.clone();
    let server = thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(180);
        for round in 0..2 {
            let mut s = loop {
                match l.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(20))
                    }
                    Err(e) => panic!("missing profile storey transport: {e}"),
                }
            };
            let f = request_with_schema(&s, "tomoai.profile-storey-core-revision-turn/1");
            assert_eq!(f["goal"], prompt);
            for k in [
                "receipt_sha256",
                "checkpoint_sha256",
                "body_id",
                "object_id",
                "definition_id",
                "staged_origin_mm",
            ] {
                assert!(!f.to_string().contains(k));
            }
            assert!(f["current_selection_options"]
                .to_string()
                .contains(choice["prototype"].as_str().unwrap()));
            assert!(f["current_selection_options"]
                .to_string()
                .contains(choice["instance"].as_str().unwrap()));
            assert_eq!(f["reply_contract"]["portal"]["side"], "negative_y");
            assert!(f["reply_contract"]["portal"].get("origin_mm").is_none());
            assert!(f["reply_contract"]["shaft"].get("origin_mm").is_none());
            assert!(f["reply_contract"].get("allow_additive_material").is_none());
            assert!(!f["current_selection_options"]
                .to_string()
                .contains("origin_mm"));
            assert!(
                f["current_selection_options"]["groups"][0]["floor_pairs"][0]
                    ["portal_height_exclusive_max_mm"]
                    .as_i64()
                    .unwrap()
                    > 0
            );
            assert!(
                !before_native.exists(),
                "pure local correction must precede any native write"
            );
            let mut selected = choice.clone();
            if round == 0 {
                selected["portal"]["width_mm"] =
                    json!(choice["shaft"]["width_mm"].as_i64().unwrap() + 2);
                assert!(f.get("correction_feedback").is_none());
            } else {
                let feedback = &f["correction_feedback"];
                assert_eq!(feedback["state"], "previous_choice_not_applied");
                assert_eq!(
                    feedback["selected_control"]["portal"]["width_mm"],
                    choice["shaft"]["width_mm"].as_i64().unwrap() + 2
                );
                assert_eq!(feedback["selected_control"]["portal"]["side"], "negative_y");
                assert_eq!(feedback["fault"]["code"], "invalid_intent");
                assert_eq!(feedback["selected_control"]["shaft"], choice["shaft"]);
                assert!(feedback["selected_control"]
                    .get("allow_additive_material")
                    .is_none());
                assert!(feedback["selected_control"]["portal"]
                    .get("origin_mm")
                    .is_none());
            }
            let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":120,"completion_tokens":40,"total_tokens":160}});
            let data = format!(
                "{}data: {}\n\ndata: [DONE]\n\n",
                chunk(&selected.to_string(), json!("stop")),
                usage
            );
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
        }
    });
    let (rc, r) = invoke(child(&a), prompt);
    server.join().unwrap();
    fs::write(root.join("agent.json"), r.to_string()).unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["provider_boundary_attempts"], 2);
    assert_eq!(
        r["proposal_reviews"][0]["state"],
        "local_validation_refused"
    );
    assert_eq!(r["proposal_reviews"][0]["native_started"], false);
    assert_eq!(r["proposal_reviews"][0]["correction_offered"], true);
    assert_eq!(r["proposal_reviews"][1]["state"], "locally_admitted");
    assert_eq!(r["outcome"]["state"], "verified_native_refinement", "{r}");
    let n = &r["outcome"]["native_successor"];
    assert_eq!(n["source_revision"], 15);
    assert_eq!(n["successor_revision"], 16);
    assert_eq!(n["single_undo"], true);
    assert_eq!(n["raw_world_proof"]["strict_protected_air"], true);
    assert_eq!(n["all_unselected_native_rows_preserved"], true);
    assert_eq!(r["native_preview"]["state"], "captured", "{r}");
    assert_eq!(
        fs::read(recovered.join("successor.checkpoint.json")).unwrap(),
        current
    );
    assert_eq!(
        fs::read(draft.join("document/master.checkpoint.json")).unwrap(),
        original
    );
}
#[test]
#[ignore = "actual retained public concept profile and exact previous facade supplied locally"]
fn actual_cli_profile_storey_cold_facade_selector() {
    let path = |k: &str| PathBuf::from(std::env::var_os(k).unwrap());
    let draft = path("TOMOAI_PROFILE_SELECTOR_DRAFT");
    let attempt = path("TOMOAI_PROFILE_SELECTOR_ATTEMPT");
    let recovered = path("TOMOAI_PROFILE_SELECTOR_RECOVERED");
    let preprofile = path("TOMOAI_PROFILE_SELECTOR_PREPROFILE");
    let facade = path("TOMOAI_PROFILE_SELECTOR_FACADE");
    let root = path("TOMOAI_PROFILE_SELECTOR_OUT");
    let native = path("TOMOAI_ANALYTIC_NATIVE");
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
    fs::create_dir(&root).unwrap();
    let out = root.join("not-created");
    let manifest = fs::read(recovered.join("seed-manifest.json")).unwrap();
    use sha2::{Digest, Sha256};
    let hex = |raw: &[u8]| {
        Sha256::digest(raw)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    let manifest_pin = hex(&manifest);
    let current_path = facade.join("successor.checkpoint.json");
    let current = fs::read(&current_path).unwrap();
    let current_sha = hex(&current);
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let mut a = loopback_args(l.local_addr().unwrap().port());
    a[0] = "agent-compatible-split".into();
    let timeout = a.iter().position(|v| v == "--timeout-seconds").unwrap();
    a[timeout + 1] = "480".into();
    a.extend([
        "--draft".into(),
        draft.into_os_string(),
        "--previous-split".into(),
        preprofile.into_os_string(),
        "--profile-attempt".into(),
        attempt.into_os_string(),
        "--world-profile".into(),
        recovered.into_os_string(),
        "--seed-manifest-sha256".into(),
        manifest_pin.into(),
        "--previous-profile-edit".into(),
        facade.into_os_string(),
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        pin.into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-isolated-draft".into(),
        "--allow-public-component-controls".into(),
        "--allow-storey-core-revision".into(),
    ]);
    let prompt="Choose a representative existing floor pair and solid core for a conceptual connected deck, continuous shaft and portal. Do not assume as-built interiors.";
    let frame_path = root.join("actual-model-frame.json");
    let server = thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(480);
        let mut s = loop {
            match l.accept() {
                Ok((s, _)) => break s,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(30))
                }
                Err(e) => panic!("missing profile selector transport: {e}"),
            }
        };
        let f = request_with_schema(&s, "tomoai.profile-storey-core-revision-turn/1");
        assert_eq!(f["goal"], prompt);
        for k in [
            "receipt_sha256",
            "checkpoint_sha256",
            "body_id",
            "object_id",
            "definition_id",
            "staged_origin_mm",
        ] {
            assert!(!f.to_string().contains(k));
        }
        let opts = &f["current_selection_options"];
        let groups = opts["groups"].as_array().unwrap();
        let count = groups
            .iter()
            .map(|g| g["floor_pairs"].as_array().unwrap().len())
            .sum::<usize>();
        assert!(count > 0);
        assert_eq!(opts["floor_pair_count"], count);
        fs::write(frame_path, serde_json::to_vec(&f).unwrap()).unwrap();
        let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":120,"completion_tokens":40,"total_tokens":160}});
        let decision = json!({"type":"stop","reason":"ambiguous_or_unsupported"});
        let data = format!(
            "{}data: {}\n\ndata: [DONE]\n\n",
            chunk(&decision.to_string(), json!("stop")),
            usage
        );
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
    });
    let (rc, r) = invoke(child(&a), prompt);
    fs::write(root.join("agent.json"), r.to_string()).unwrap();
    server.join().unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["provider_boundary_attempts"], 1);
    assert_eq!(r["outcome"]["state"], "need_user_choice", "{r}");
    assert_eq!(r["actual_native_document_edited"], false);
    assert!(!out.exists());
    assert_eq!(hex(&fs::read(&current_path).unwrap()), current_sha);
}

#[test]
#[ignore = "requires pinned local curl/native, actual two-palette recovered generic profile"]
fn actual_cli_profile_material_groups_uses_current_palette() {
    let path = |k: &str| PathBuf::from(std::env::var_os(k).unwrap());
    let fixture = path("TOMOAI_PROFILE_MATERIAL_FIXTURE");
    let native = path("TOMOAI_ANALYTIC_NATIVE");
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
    let root = path("TOMOAI_PROFILE_MATERIAL_CLI_OUTPUT");
    fs::create_dir(&root).unwrap();
    let recovered = fixture.join("recovered");
    let manifest = std::env::var("TOMOAI_PROFILE_MATERIAL_MANIFEST_SHA").unwrap();
    let before = fs::read(recovered.join("successor.checkpoint.json")).unwrap();
    let out = root.join("edited");
    let preview = root.join("preview");
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let mut a = loopback_args(l.local_addr().unwrap().port());
    a[0] = "agent-compatible-split".into();
    let timeout = a.iter().position(|v| v == "--timeout-seconds").unwrap();
    a[timeout + 1] = "180".into();
    a.extend([
        "--draft".into(),
        fixture.join("original").into_os_string(),
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        pin.into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-isolated-draft".into(),
        "--allow-public-component-controls".into(),
        "--allow-material-groups".into(),
        "--world-profile".into(),
        recovered.clone().into_os_string(),
        "--profile-attempt".into(),
        fixture.join("retained").into_os_string(),
        "--seed-manifest-sha256".into(),
        manifest.into(),
        "--allow-local-render".into(),
        "--preview-out".into(),
        preview.clone().into_os_string(),
    ]);
    let prompt="Change the existing upper tapered glazing to a warmer existing palette, preserving every geometry and unrelated member.";
    let mut denied = a.clone();
    let i = denied
        .iter()
        .position(|v| v == "--seed-manifest-sha256")
        .unwrap();
    denied[i + 1] = "0".repeat(64).into();
    let (_, r) = invoke(child(&denied), prompt);
    assert_eq!(r["provider_boundary_attempts"], 0);
    assert!(!out.exists());
    assert!(matches!(l.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
    let server = thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(180);
        let mut s = loop {
            match l.accept() {
                Ok((s, _)) => break s,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(20))
                }
                Err(e) => panic!("missing actual material fixture transport: {e}"),
            }
        };
        let f = request_with_schema(&s, "tomoai.profile-material-turn/1");
        assert_eq!(f["user_prompt"], prompt);
        for key in [
            "object_id",
            "body_id",
            "definition_id",
            "checkpoint_sha256",
            "source_receipt_sha256",
            "native_archive_sha256",
            "raw_world_stations",
        ] {
            assert!(!f.to_string().contains(key));
        }
        let controls = &f["current_controls"];
        let palette = controls["palette"].as_array().unwrap();
        assert_eq!(palette.len(), 2);
        let g = controls["groups"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["prototype"] == "upper" && g["role"] == "glazing")
            .unwrap();
        assert_eq!(g["member_count"], 1);
        assert_eq!(g["from_material"], "blue");
        let to = palette
            .iter()
            .find(|p| p["name"] != g["from_material"])
            .unwrap();
        let decision = json!({"type":"refine_material_groups","assignments":[{"targets":[{"prototype":g["prototype"],"role":g["role"],"from_material":g["from_material"]}],"to_material":to["name"]}]});
        let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":30,"completion_tokens":16,"total_tokens":46}});
        let data = format!(
            "{}data: {}\n\ndata: [DONE]\n\n",
            chunk(&decision.to_string(), json!("stop")),
            usage
        );
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
    });
    let (rc, r) = invoke(child(&a), prompt);
    server.join().unwrap();
    fs::write(root.join("agent-receipt.json"), r.to_string()).unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "loopback_response");
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["provider_boundary_attempts"], 1);
    assert_eq!(r["total_reported_tokens"], 46);
    assert_eq!(r["outcome"]["state"], "verified_native_refinement", "{r}");
    assert_eq!(r["actual_native_document_edited"], true);
    assert_eq!(r["actual_geometry_generated"], false);
    let n = &r["outcome"]["native_successor"];
    assert_eq!(n["schema"], "tomoai.existing-palette-groups-result/1");
    assert_eq!(n["changed_definition_members"], 1);
    assert_eq!(n["world_occurrences_checked"], 7);
    assert_eq!(n["geometry_unchanged"], true);
    assert_eq!(n["native_undo_steps"], 1);
    assert_eq!(r["native_preview"]["state"], "captured", "{r}");
    assert!(preview.join("preview.png").is_file());
    assert_eq!(
        fs::read(recovered.join("successor.checkpoint.json")).unwrap(),
        before
    );
}

#[test]
#[ignore = "actual operator-selected public concept and prior visual review; local fixture stop, no native edit"]
fn actual_cli_profile_material_feedback_frame_stops_without_native_write() {
    use sha2::{Digest, Sha256};
    let hash = |bytes: &[u8]| {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    let path = |k: &str| PathBuf::from(std::env::var_os(k).unwrap());
    let root = path("TOMOAI_FEEDBACK_CLI_OUTPUT");
    fs::create_dir(&root).unwrap();
    let draft = path("TOMOAI_FEEDBACK_DRAFT");
    let attempt = path("TOMOAI_FEEDBACK_ATTEMPT");
    let recovered = path("TOMOAI_FEEDBACK_PROFILE");
    let previous = path("TOMOAI_FEEDBACK_PREVIOUS");
    let facade = path("TOMOAI_FEEDBACK_FACADE");
    let review_path = path("TOMOAI_FEEDBACK_REVIEW");
    let prepared_path = path("TOMOAI_FEEDBACK_PREPARED");
    let review_raw = fs::read(&review_path).unwrap();
    let prior: Value = serde_json::from_slice(&review_raw).unwrap();
    let current_path = facade.join("successor.checkpoint.json");
    let current = fs::read(&current_path).unwrap();
    let current_sha = hash(&current);
    assert_eq!(prior["checkpoint_sha256"], current_sha);
    let out = root.join("never-created");
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let mut a = loopback_args(l.local_addr().unwrap().port());
    a[0] = "agent-compatible-split".into();
    let timeout = a.iter().position(|v| v == "--timeout-seconds").unwrap();
    a[timeout + 1] = "480".into();
    a.extend([
        "--draft".into(),
        draft.into_os_string(),
        "--native-cli".into(),
        path("TOMOAI_ANALYTIC_NATIVE").into_os_string(),
        "--native-sha256".into(),
        std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256")
            .unwrap()
            .into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-isolated-draft".into(),
        "--allow-public-component-controls".into(),
        "--allow-material-groups".into(),
        "--world-profile".into(),
        recovered.clone().into_os_string(),
        "--profile-attempt".into(),
        attempt.into_os_string(),
        "--seed-manifest-sha256".into(),
        hash(&fs::read(recovered.join("seed-manifest.json")).unwrap()).into(),
        "--previous-split".into(),
        previous.into_os_string(),
        "--previous-profile-edit".into(),
        facade.into_os_string(),
        "--visual-feedback-review".into(),
        review_path.into_os_string(),
        "--visual-feedback-prepared".into(),
        prepared_path.into_os_string(),
    ]);
    let prompt="Use the prior visual review to evaluate a suitable existing facade palette; preserve all geometry and stop if existing controls are unsuitable.";
    let frame_path = root.join("actual-material-frame.json");
    let server = thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(480);
        let mut s = loop {
            match l.accept() {
                Ok((s, _)) => break s,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(20))
                }
                Err(e) => panic!("missing actual material feedback fixture transport: {e}"),
            }
        };
        let frame = request_with_schema(&s, "tomoai.profile-material-turn/1");
        assert_eq!(frame["user_prompt"], prompt);
        assert!(
            frame["current_controls"]["palette"]
                .as_array()
                .unwrap()
                .len()
                > 1
        );
        assert!(!frame["current_controls"]["groups"]
            .as_array()
            .unwrap()
            .is_empty());
        let feedback = &frame["prior_visual_feedback"];
        assert_eq!(feedback["status"], "observed_current_checkpoint");
        assert_eq!(feedback["assessment"], prior["observation"]["assessment"]);
        assert_eq!(
            feedback["discrepancies"],
            prior["observation"]["discrepancies"]
        );
        assert_eq!(
            feedback["uncertainties"],
            prior["observation"]["uncertainties"]
        );
        for key in [
            "checkpoint_sha256",
            "native_archive_sha256",
            "source_receipt_sha256",
            "object_id",
        ] {
            assert!(!frame.to_string().contains(key));
        }
        fs::write(frame_path, serde_json::to_vec(&frame).unwrap()).unwrap();
        let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":30,"completion_tokens":16,"total_tokens":46}});
        let decision = json!({"type":"stop","reason":"ambiguous_or_unsupported"});
        let data = format!(
            "{}data: {}\n\ndata: [DONE]\n\n",
            chunk(&decision.to_string(), json!("stop")),
            usage
        );
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
    });
    let (rc, r) = invoke(child(&a), prompt);
    server.join().unwrap();
    fs::write(root.join("agent-receipt.json"), r.to_string()).unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "loopback_response");
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["provider_boundary_attempts"], 1);
    assert_eq!(r["outcome"]["state"], "need_user_choice", "{r}");
    assert_eq!(r["visual_feedback"]["review_sha256"], hash(&review_raw));
    assert_eq!(
        r["visual_feedback"]["current_checkpoint_sha256"],
        current_sha
    );
    assert_eq!(r["actual_native_document_edited"], false);
    assert!(!out.exists());
    assert_eq!(fs::read(&current_path).unwrap(), current);
}

#[test]
#[ignore = "actual pinned rounded-corner carrier, local SSE then MCP and native preview"]
fn actual_cli_rounded_corner_analytic_composition() {
    run_rounded_corner_composition(false, false);
}
#[test]
#[ignore = "actual pinned moving-datum rounded-corner composition, native preview"]
fn actual_cli_moving_datum_rounded_corner_composition() {
    run_rounded_corner_composition(true, false);
}
#[test]
#[ignore = "actual pinned native + two complete JSON loopback decisions, no remote"]
fn actual_cli_analytic_compiler_fault_leads_to_distinct_corrected_native() {
    run_rounded_corner_composition(true, true);
}
fn run_rounded_corner_composition(moving: bool, correction: bool) {
    let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
    let root = PathBuf::from(std::env::var_os("TOMOAI_ROUNDED_CLI_OUTPUT").unwrap());
    fs::create_dir(&root).unwrap();
    let out = root.join("draft");
    let preview = root.join("preview");
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let mut a = loopback_args(l.local_addr().unwrap().port());
    a[0] = "agent-compatible-build".into();
    if correction {
        a.push("--non-streaming".into());
    }
    let t = a.iter().position(|v| v == "--timeout-seconds").unwrap();
    a[t + 1] = "180".into();
    a.extend([
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        pin.into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-isolated-draft".into(),
        "--allow-local-render".into(),
        "--preview-out".into(),
        preview.clone().into_os_string(),
    ]);
    let prompt = if moving {
        "Create an editable architectural concept model of a uniformly tapered rounded corner enclosure about a common footprint datum, with two adjacent tapered flat facades, independent floor slabs and protected open interior."
    } else {
        "Create an editable architectural concept model of a rounded corner enclosure with two adjacent tapered flat facades, separate floor slabs and protected open interior."
    };
    let native_for_server = out.clone();
    let server = thread::spawn(move || {
        for round in 0..if correction { 2 } else { 1 } {
            let deadline = std::time::Instant::now() + Duration::from_secs(180);
            let mut s = loop {
                match l.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(20))
                    }
                    Err(e) => panic!("missing actual rounded corner fixture transport: {e}"),
                }
            };
            let f = request_body_with_protocol(&s, "tomoai.agent-turn/1", !correction).0;
            if correction {
                assert!(
                    !native_for_server.exists(),
                    "native output must not exist before corrected prepare"
                );
                if round == 1 {
                    let rejected = f["observations"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|v| {
                            v["status"] == "rejected" && v["tool"] == "analytic_component_layout"
                        })
                        .expect("actual analytic compiler error must reach second model frame");
                    assert!(
                        rejected["message"]
                            .as_str()
                            .unwrap()
                            .contains("corner band needs two positive concentric radii"),
                        "{rejected}"
                    );
                    assert_eq!(rejected["retry_policy"], "bounded_changed_request");
                }
            }
            assert_eq!(f["original"], prompt);
            let tool = f["offers"]
                .as_array()
                .unwrap()
                .iter()
                .find(|o| o["tool"] == "analytic_component_layout")
                .expect("actual offered analytic planner");
            assert!(
                tool["inputSchema"]["properties"]["prototypes"]["items"]["properties"]["parts"]
                    ["items"]["properties"]["shape"]["oneOf"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|s| s["properties"]["kind"]["const"] == "rounded_corner_band_loft")
            );
            let mut arguments: Value = serde_json::from_str(if moving {
                include_str!("fixtures/rounded-corner-moving-component.json")
            } else {
                include_str!("fixtures/rounded-corner-component.json")
            })
            .unwrap();
            if correction && round == 0 {
                arguments["prototypes"][0]["parts"][0]["shape"]["top_inner_radius_mm"] = json!(875);
            }
            let decision = json!({"type":"call","tool":"analytic_component_layout","arguments":arguments,"finish_if_prepared":true});
            if correction {
                let body=json!({"object":"chat.completion","id":format!("local-correction-{round}"),"model":"fixture","choices":[{"index":0,"message":{"role":"assistant","content":decision.to_string()},"finish_reason":"stop"}],"usage":{"prompt_tokens":120,"completion_tokens":80,"total_tokens":200}}).to_string();
                write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
            } else {
                let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":120,"completion_tokens":80,"total_tokens":200}});
                let data = format!(
                    "{}data: {}\n\ndata: [DONE]\n\n",
                    chunk(&decision.to_string(), json!("stop")),
                    usage
                );
                write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
            }
        }
    });
    let (rc, r) = invoke(child(&a), prompt);
    server.join().unwrap();
    fs::write(root.join("agent-receipt.json"), r.to_string()).unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "loopback_response");
    assert_eq!(
        r["provider_boundary_attempts"],
        if correction { 2 } else { 1 }
    );
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(
        r["total_reported_tokens"],
        if correction { 400 } else { 200 }
    );
    if correction {
        let events = r["mcp_journal"]["events"].as_array().unwrap();
        let rejected = events
            .iter()
            .find(|e| {
                e["event"] == "tool_request_not_admitted"
                    && e["tool"] == "analytic_component_layout"
            })
            .unwrap();
        assert_eq!(rejected["code"], "invalid_intent");
        assert_eq!(rejected["dispatch_boundary_entered"], true);
        assert!(events
            .iter()
            .any(|e| e["event"] == "correction_requested"
                && e["args_sha256"] == rejected["args_sha256"]));
        assert!(events.iter().any(|e| e["event"] == "mcp_tool_attempt"
            && e["tool"] == "analytic_component_layout"
            && e["args_sha256"] != rejected["args_sha256"]));
    }
    assert_eq!(r["actual_geometry_generated"], true, "{r}");
    assert_eq!(
        r["native_draft"]["binding"]["tool"],
        "analytic_component_layout"
    );
    let n = &r["native_draft"];
    assert_eq!(n["actual_occurrence_bounds_checked"], 5);
    assert_eq!(n["protected_voids_checked"], 1);
    let proof = &n["analytic_occurrence_proof"];
    assert_eq!(
        proof["footprint_method"],
        "exact_affine_station_and_concentric_radial_separation_for_curved_pairs_and_existing_planar_proofs"
    );
    assert_eq!(
        proof["native_graph"]["native_definition_count"],
        if moving { 3 } else { 2 }
    );
    assert_eq!(proof["native_graph"]["native_instance_count"], 3);
    let world = proof["actual_world_components"].as_array().unwrap();
    let corner = &world
        .iter()
        .find(|x| x["shape"]["kind"] == "rounded_corner_band_loft")
        .unwrap()["shape"];
    let [cx, cy]: [i64; 2] = serde_json::from_value(corner["center_mm"].clone()).unwrap();
    let [outer, inner, top_outer, top_inner] = [
        "outer_radius_mm",
        "inner_radius_mm",
        "top_outer_radius_mm",
        "top_inner_radius_mm",
    ]
    .map(|k| corner[k].as_i64().unwrap());
    let [tx, ty] = if moving {
        let [dx, dy]: [i64; 2] = serde_json::from_value(corner["scale_datum_mm"].clone()).unwrap();
        let tc = [
            dx + (cx - dx) * top_outer / outer,
            dy + (cy - dy) * top_outer / outer,
        ];
        assert_ne!(tc, [cx, cy]);
        tc
    } else {
        [cx, cy]
    };
    let z = corner["base_mm"].as_i64().unwrap();
    let h = corner["height_mm"].as_i64().unwrap();
    for (axis, center, along, top_center, top_along) in [(0, cx, cy, tx, ty), (1, cy, cx, ty, tx)] {
        let other = 1 - axis;
        let flat = world
            .iter()
            .filter(|x| x["shape"]["kind"] == "rectangular_loft")
            .map(|x| &x["shape"])
            .find(|s| {
                s["origin_mm"][axis].as_i64().unwrap() + s["bottom_size_mm"][axis].as_i64().unwrap()
                    == center
            })
            .unwrap();
        let o: [i64; 3] = serde_json::from_value(flat["origin_mm"].clone()).unwrap();
        let b: [i64; 2] = serde_json::from_value(flat["bottom_size_mm"].clone()).unwrap();
        let off: [i64; 2] = serde_json::from_value(flat["top_offset_mm"].clone()).unwrap();
        let size: [i64; 2] = serde_json::from_value(flat["top_size_mm"].clone()).unwrap();
        // Both endpoint intervals agree on the actual same coordinate plane.
        // Because both seams vary linearly in Z, this proves continuous
        // conceptual seam alignment, not structural bearing.
        assert_eq!(o[axis] + off[axis] + size[axis], top_center);
        assert_eq!(
            [o[other], o[other] + b[other]],
            [along + inner, along + outer]
        );
        assert_eq!(
            [o[other] + off[other], o[other] + off[other] + size[other]],
            [top_along + top_inner, top_along + top_outer]
        );
        assert_eq!(o[2], z);
        assert_eq!(flat["height_mm"], h);
    }
    let solids = n["geometry"]["actual_solids"].as_array().unwrap();
    let band = solids
        .iter()
        .find(|b| b["shape"]["kind"] == "rounded_corner_band_loft")
        .unwrap();
    assert_eq!(band["faces"], 6);
    assert_eq!(
        band["material_proof"],
        if moving {
            "exact_common_datum_homothetic_quarter_annulus_rational_control_and_trim_boundary"
        } else {
            "exact_fixed_center_homothetic_quarter_annulus_rational_control_and_trim_boundary"
        }
    );
    assert_eq!(r["native_preview"]["state"], "captured", "{r}");
    assert!(preview.join("preview.png").is_file());
    assert!(out.join("document/master.checkpoint.json").is_file());
}

#[test]
#[ignore = "actual retained public reference run, local fresh analytic planning offer; no remote or native edit"]
fn actual_cli_reuse_public_reference_offers_fresh_analytic_plan() {
    run_reuse_public_reference(false);
}

#[test]
#[ignore = "actual retained public reference, local large analytic correction protocol, no remote calls or writes"]
fn actual_cli_reuse_public_reference_bounds_large_corrections() {
    run_reuse_public_reference(true);
}

fn run_reuse_public_reference(corrections: bool) {
    let path = |k: &str| PathBuf::from(std::env::var_os(k).unwrap());
    let prior = path("TOMOAI_REUSE_PRIOR_RUN");
    let root = path("TOMOAI_REUSE_TEST_OUT");
    fs::create_dir(&root).unwrap();
    let research = root.join("research");
    fs::create_dir(&research).unwrap();
    let out = root.join("fresh-draft");
    let old_prompt = fs::read_to_string(prior.join("prompt.txt")).unwrap();
    let prompt=format!("{}\nPrepare a separate fresh independently editable alternative; use genuine native analytic curved exterior geometry when useful.",old_prompt);
    let prior_raw = fs::read(prior.join("receipt.json")).unwrap();
    let prior_receipt: Value = serde_json::from_slice(&prior_raw).unwrap();
    let original_observation =
        prior_receipt["public_image_vision_receipts"][0]["qualitative_candidate"].clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut a = loopback_args(listener.local_addr().unwrap().port());
    a[0] = "agent-compatible-build".into();
    let t = a.iter().position(|v| v == "--timeout-seconds").unwrap();
    a[t + 1] = "180".into();
    a.extend([
        "--max-output-tokens".into(),
        "24576".into(),
        "--native-cli".into(),
        path("TOMOAI_ANALYTIC_NATIVE").into_os_string(),
        "--native-sha256".into(),
        std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256")
            .unwrap()
            .into(),
        "--out".into(),
        out.clone().into_os_string(),
        "--allow-isolated-draft".into(),
        "--allow-public-research".into(),
        "--research-root".into(),
        research.clone().into_os_string(),
        "--allow-researched-assumption-draft".into(),
        "--reuse-public-reference-run".into(),
        prior.clone().into_os_string(),
    ]);
    if corrections {
        a.extend([
            "--max-context-bytes".into(),
            "262144".into(),
            "--max-task-tokens".into(),
            "2000000".into(),
            "--context-compaction-tokens".into(),
            "150000".into(),
        ]);
    }
    let frame_path = root.join("fresh-analytic-frame.json");
    let expected_prompt = prompt.clone();
    let server = thread::spawn(move || {
        for round in 0..if corrections { 3 } else { 1 } {
            let deadline = std::time::Instant::now() + Duration::from_secs(60);
            let mut s = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(20))
                    }
                    Err(e) => panic!("missing reused reference fresh plan: {e}"),
                }
            };
            s.set_nonblocking(false).unwrap();
            let (f, request, request_bytes) = request_body_with_schema(&s, "tomoai.agent-turn/1");
            if corrections {
                assert_eq!(f["context_compaction_target_tokens"], 150000);
            }
            assert_eq!(request["max_tokens"], 24_576);
            assert_eq!(
                f["provider_frame_byte_limit"],
                if corrections { 262144 } else { 65536 }
            );
            assert!(request["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains("max output per call is 24576"));
            fs::write(
                frame_path.with_file_name(if corrections {
                    format!("request-byte-count-{round}.txt")
                } else {
                    "request-byte-count.txt".into()
                }),
                request_bytes.to_string(),
            )
            .unwrap();
            assert_eq!(f["original"], expected_prompt);
            let offers = f["offers"].as_array().unwrap();
            assert!(!offers.iter().any(|o| o["tool"] == "public_research"));
            let tool = offers
                .iter()
                .find(|o| o["tool"] == "analytic_component_layout")
                .expect("actual fresh analytic offer");
            assert!(
                tool["inputSchema"]["properties"]["prototypes"]["items"]["properties"]["parts"]
                    ["items"]["properties"]["shape"]["oneOf"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|s| s["properties"]["kind"]["const"] == "rounded_corner_band_loft")
            );
            let v = &f["admitted_visual_context"];
            assert_eq!(v["binding"], original_observation["binding"]);
            assert_eq!(v["observation"], original_observation["observation"]);
            assert_eq!(
                v["retained_reference_scope"]["state"],
                "reused_prior_public_observation"
            );
            assert_eq!(
                v["retained_reference_scope"]["new_visual_observation"],
                false
            );
            assert_ne!(
                v["retained_reference_scope"]["current_goal_sha256"],
                v["binding"]["goal_sha256"]
            );
            assert!(!f.to_string().contains("agent-candidate.json"));
            fs::write(
                if corrections {
                    frame_path.with_file_name(format!("fresh-analytic-frame-{round}.json"))
                } else {
                    frame_path.clone()
                },
                serde_json::to_vec(&f).unwrap(),
            )
            .unwrap();
            let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":30,"completion_tokens":16,"total_tokens":46}});
            let decision = if corrections && round < 2 {
                let mut arguments: Value =
                    serde_json::from_str(include_str!("fixtures/rounded-corner-component.json"))
                        .unwrap();
                let parts = arguments["prototypes"][0]["parts"].as_array_mut().unwrap();
                parts[0]["shape"]["top_inner_radius_mm"] = json!(875 + 125 * round);
                let template = parts[1].clone();
                for i in 0..90 {
                    let mut p = template.clone();
                    p["key"] = json!(format!("zz{i:03}"));
                    p["photo_region_note"] =
                        json!("concept assumption for a repeated member. ".repeat(5));
                    parts.push(p);
                }
                assert!(serde_json::to_vec(&arguments).unwrap().len() > 32_768);
                json!({"type":"call","tool":"analytic_component_layout","arguments":arguments,"finish_if_prepared":true})
            } else {
                json!({"type":"stop","reason":"need_user_choice"})
            };
            if corrections {
                let rejected: Vec<_> = f["observations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|v| {
                        v["status"] == "rejected" && v["tool"] == "analytic_component_layout"
                    })
                    .collect();
                assert_eq!(rejected.len(), round);
                for v in rejected {
                    assert!(v["message"].as_str().unwrap().contains("corner band"));
                    assert_eq!(v["previous_arguments"]["truncated"], true);
                    assert!(serde_json::to_vec(&v["previous_arguments"]).unwrap().len() <= 2048);
                }
                assert!(serde_json::to_vec(&f).unwrap().len() <= 65_536);
                assert!(
                    f["remaining_provider_token_budget_including_reservations"]
                        .as_u64()
                        .unwrap()
                        > 1_900_000
                );
            }
            let data = format!(
                "{}data: {}\n\ndata: [DONE]\n\n",
                chunk(&decision.to_string(), json!("stop")),
                usage
            );
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
        }
    });
    let (rc, r) = invoke(child(&a), &prompt);
    server.join().unwrap();
    fs::write(root.join("agent-receipt.json"), r.to_string()).unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["mode"], "loopback_response", "{r}");
    assert_eq!(
        r["provider_boundary_attempts"],
        if corrections { 3 } else { 1 }
    );
    assert_eq!(
        r["provider_http_receipts"][0]["requested_output_token_ceiling"],
        24_576
    );
    for (i, receipt) in r["provider_http_receipts"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        assert_eq!(
            receipt["text_context_byte_limit"],
            if corrections { 262144 } else { 65536 }
        );
        let file_name = if corrections {
            format!("fresh-analytic-frame-{i}.json")
        } else {
            "fresh-analytic-frame.json".into()
        };
        assert_eq!(
            receipt["text_context_bytes"],
            fs::metadata(root.join(file_name)).unwrap().len()
        );
    }
    let observed: usize = fs::read_to_string(root.join(if corrections {
        "request-byte-count-0.txt"
    } else {
        "request-byte-count.txt"
    }))
    .unwrap()
    .parse()
    .unwrap();
    assert_eq!(r["provider_http_receipts"][0]["request_bytes"], observed);
    assert_eq!(
        r["provider_http_receipts"][0]["task_token_ceiling"],
        if corrections { 2_000_000 } else { 80_000 }
    );
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["visual_provider_boundary_attempts"], 0);
    assert_eq!(
        r["retained_public_reference"]["reused_visual_observation_count"],
        1
    );
    assert_eq!(
        r["retained_public_reference"]["old_model_geometry_reused"],
        false
    );
    assert_eq!(r["actual_geometry_generated"], false);
    assert!(!out.exists());
    assert_eq!(fs::read_dir(&research).unwrap().count(), 0);
    assert_eq!(fs::read(prior.join("receipt.json")).unwrap(), prior_raw);
}

#[test]
#[ignore = "requires pinned native/curl and actual generic grouped draft; local provider only"]
fn actual_cli_grouped_corrects_known_binding_then_native() {
    let native = PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let draft = PathBuf::from(std::env::var_os("TOMOAI_GROUPED_DRAFT").unwrap());
    let out = PathBuf::from(std::env::var_os("TOMOAI_GROUPED_OUT").unwrap());
    let source = draft.join("document/master.checkpoint.json");
    let original = fs::read(&source).unwrap();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let mut a = loopback_args(l.local_addr().unwrap().port());
    a[0] = "agent-compatible-split".into();
    let timeout = a.iter().position(|v| v == "--timeout-seconds").unwrap();
    a[timeout + 1] = "120".into();
    a.extend([
        "--draft".into(),
        draft.into_os_string(),
        "--allow-public-component-controls".into(),
        "--allow-grouped-member-revision".into(),
        "--allow-isolated-draft".into(),
        "--native-cli".into(),
        native.into_os_string(),
        "--native-sha256".into(),
        pin.into(),
        "--out".into(),
        out.clone().into_os_string(),
    ]);
    let server_out = out.clone();
    let server = thread::spawn(move || {
        for round in 0..2 {
            let deadline = std::time::Instant::now() + Duration::from_secs(120);
            let mut s = loop {
                match l.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(15))
                    }
                    Err(e) => panic!("grouped fixture round {round}: {e}"),
                }
            };
            let f = request_with_schema(&s, "tomoai.component-split-turn/1");
            let group = f["grouped_members"]
                .as_array()
                .unwrap()
                .iter()
                .find(|g| g["prototype"] == "frame" && g["part"] == "post")
                .unwrap();
            assert_eq!(group["members"].as_array().unwrap().len(), 3);
            assert!(!server_out.exists());
            let decision = if round == 0 {
                json!({"type":"revise_grouped_members","targets":[{"prototype":group["prototype"],"part":group["part"],"repeat_indices":[99],"replacements":[]}]})
            } else {
                assert_eq!(
                    f["geometry_correction"]["state"],
                    "known_local_grouped_binding_rejection"
                );
                assert_eq!(
                    f["geometry_correction"]["fault"]["message"],
                    "selected grouped logical member not offered"
                );
                assert_eq!(f["geometry_correction"]["native_started"], false);
                json!({"type":"revise_grouped_members","targets":[{"prototype":group["prototype"],"part":group["part"],"repeat_indices":[0],"replacements":[]},{"prototype":group["prototype"],"part":group["part"],"repeat_indices":[1],"replacements":[{"key":"wide","origin_mm":[0,0,0],"size_mm":[750,500,1000]}]},{"prototype":group["prototype"],"part":group["part"],"repeat_indices":[2],"replacements":[{"key":"left","origin_mm":[0,0,0],"size_mm":[250,500,1000]},{"key":"right","origin_mm":[250,0,0],"size_mm":[250,500,1000]}]}]})
            };
            let usage = json!({"object":"chat.completion.chunk","id":"local-cli-fixture","model":"fixture","choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
            let data = format!(
                "{}data: {}\n\ndata: [DONE]\n\n",
                chunk(&decision.to_string(), json!("stop")),
                usage
            );
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",data.len(),data).unwrap();
        }
    });
    let (rc, r) = invoke(
        child(&a),
        "Revise selected repeated frame members without rebuilding the document.",
    );
    server.join().unwrap();
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["provider_boundary_attempts"], 2);
    assert_eq!(r["total_reported_tokens"], 260);
    assert_eq!(r["proposal_reviews"][0]["state"], "grouped_choice_rejected");
    assert_eq!(r["proposal_reviews"][1]["state"], "grouped_choice_bound");
    assert_eq!(r["outcome"]["state"], "verified_native_refinement", "{r}");
    assert_eq!(
        r["outcome"]["selected_control"]["targets"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(r["outcome"]["native_successor"]["single_undo"], true);
    assert!(out.join("successor.checkpoint.json").is_file());
    assert_eq!(fs::read(source).unwrap(), original);
}

#[test]
#[ignore = "pinned local native/curl; generic image-guided actual build and subsequent visual grouped STOP; no remote model"]
fn actual_cli_construction_relationship_method_reaches_both_visual_frames() {
    use sha2::{Digest, Sha256};
    let hash = |b: &[u8]| {
        Sha256::digest(b)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect::<String>()
    };
    let method = include_str!(
        "../skills/reference-architecture-modeling/references/construction-relationships.md"
    )
    .trim();
    let native = PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let root = PathBuf::from(std::env::var_os("TOMOAI_RELATION_METHOD_ROOT").unwrap());
    fs::create_dir(&root).unwrap();
    let source = root.join("synthetic-source.png");
    let mut image = Vec::new();
    {
        let mut e = png::Encoder::new(&mut image, 2, 2);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.write_header()
            .unwrap()
            .write_image_data(&[90; 12])
            .unwrap();
    }
    fs::write(&source, &image).unwrap();
    let source_pin = hash(&image);
    let draft = root.join("native");
    let preview = root.join("preview");
    let mut next_leaf = root.file_name().unwrap().to_os_string();
    next_leaf.push("-next");
    let successor = root.with_file_name(next_leaf);
    let prompt="Build an editable generic architectural assembly concept using only the supplied image. No public research; dimensions are adjustable concept assumptions.";
    let common = |port| {
        let mut a = loopback_args(port);
        let timeout = a.iter().position(|v| v == "--timeout-seconds").unwrap();
        a[timeout + 1] = "120".into();
        a.extend([
            "--non-streaming".into(),
            "--allow-local-reference-image-vision".into(),
            "--local-reference-image".into(),
            source.clone().into_os_string(),
            source_pin.clone().into(),
            "--native-cli".into(),
            native.clone().into_os_string(),
            "--native-sha256".into(),
            pin.clone().into(),
            "--allow-isolated-draft".into(),
        ]);
        a
    };
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let mut a = common(l.local_addr().unwrap().port());
    a[0] = "agent-compatible-build".into();
    a.extend([
        "--out".into(),
        draft.clone().into_os_string(),
        "--allow-local-render".into(),
        "--preview-out".into(),
        preview.clone().into_os_string(),
    ]);
    let receive = |l: TcpListener| {
        let d = std::time::Instant::now() + Duration::from_secs(120);
        loop {
            match l.accept() {
                Ok((s, _)) => {
                    s.set_nonblocking(false).unwrap();
                    break s;
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < d =>
                {
                    thread::sleep(Duration::from_millis(15))
                }
                Err(e) => panic!("construction fixture: {e}"),
            }
        }
    };
    let reply = |mut s: TcpStream, decision: Value| {
        let body=json!({"object":"chat.completion","id":"local-construction-fixture","model":"fixture","choices":[{"index":0,"message":{"role":"assistant","content":decision.to_string()},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}}).to_string();
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
    };
    let server = thread::spawn(move || {
        let s = receive(l);
        let (f, body, n) =
            request_body_with_protocol_limit(&s, "tomoai.agent-turn/1", false, 8 * 1024 * 1024);
        assert!(f["builtinSkill"]["instructions"]
            .as_str()
            .unwrap()
            .contains(method));
        assert_eq!(body["messages"][1]["content"].as_array().unwrap().len(), 2);
        assert!(f["offers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["tool"] == "component_layout"));
        assert!(!f["offers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["tool"] == "public_research"));
        println!("fresh frame body bytes: {n}");
        let part = |key: &str, origin, size| json!({"key":key,"role":"other","material":"wood","rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Synthetic generic orthogonal assembly; not measured."});
        let args = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"grid","evidence":{"kind":"explicit_concept"},"materials":[{"key":"wood","rgb":[150,110,80]}],"prototypes":[{"key":"grid","extent_mm":[4000,4000,500],"parts":[part("x-a",[0,1000,0],[4000,250,250]),part("x-b",[0,2750,0],[4000,250,250]),part("y-a",[1000,0,250],[250,4000,250]),part("y-b",[2750,0,250],[250,4000,250])],"protected_voids":[]}],"instances":[{"key":"assembly","prototype":"grid","group":"frame","origin_mm":[0,0,0]}]});
        reply(
            s,
            json!({"type":"call","tool":"component_layout","arguments":args,"finish_if_prepared":true}),
        );
    });
    let (rc, r) = invoke(child(&a), prompt);
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["provider_boundary_attempts"], 1, "{r}");
    server.join().unwrap();
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["actual_geometry_generated"], true, "{r}");
    assert_eq!(r["native_preview"]["completion_verified"], true);
    assert_eq!(r["provider_boundary_attempts"], 1);
    let raw = serde_json::to_vec(&r).unwrap();
    fs::write(root.join("receipt.json"), &raw).unwrap();
    let cp = draft.join("document/master.checkpoint.json");
    let before = fs::read(&cp).unwrap();
    let cp_sha = hash(&before);
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let mut a = common(l.local_addr().unwrap().port());
    a[0] = "agent-compatible-split".into();
    a.extend([
        "--draft".into(),
        draft.into_os_string(),
        "--out".into(),
        successor.clone().into_os_string(),
        "--allow-public-component-controls".into(),
        "--allow-grouped-member-revision".into(),
        "--compare-local-reference-run".into(),
        root.clone().into_os_string(),
        "--compare-local-reference-sha256".into(),
        hash(&raw).into(),
    ]);
    let server = thread::spawn(move || {
        let s = receive(l);
        let (f, body, n) = request_body_with_protocol_limit(
            &s,
            "tomoai.component-split-turn/1",
            false,
            8 * 1024 * 1024,
        );
        assert_eq!(
            f["local_image_edit_context"]["construction_relationship_method"],
            method
        );
        assert_eq!(f["offers"], json!(["stop", "revise_grouped_members"]));
        assert_eq!(body["messages"][1]["content"].as_array().unwrap().len(), 4);
        println!("grouped visual frame body bytes: {n}");
        reply(
            s,
            json!({"type":"stop","reason":"ambiguous_or_unsupported"}),
        );
    });
    let (rc, r) = invoke(child(&a), prompt);
    assert_eq!(rc, 0, "{r}");
    assert_eq!(r["provider_boundary_attempts"], 1, "{r}");
    server.join().unwrap();
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["provider_boundary_attempts"], 1);
    assert_eq!(r["outcome"]["state"], "need_user_choice");
    assert_eq!(r["actual_native_document_edited"], false);
    assert_eq!(
        r["local_image_edit_context"]["current_checkpoint_sha256"],
        cp_sha
    );
    assert!(!successor.exists());
    assert_eq!(fs::read(cp).unwrap(), before);
    fs::write(
        root.join("visual-edit-stop.json"),
        serde_json::to_vec(&r).unwrap(),
    )
    .unwrap();
}
