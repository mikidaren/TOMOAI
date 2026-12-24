//! Real CLI subprocess contract. All provider replies are explicit local
//! protocol fixtures; no real credentials, private prompt, internet or CAD.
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
    assert!(n < 128 * 1024);
    let mut body = vec![0; n];
    r.read_exact(&mut body).unwrap();
    let req: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(req["stream"], true);
    assert_eq!(req["stream_options"]["include_usage"], true);
    let frame: Value =
        serde_json::from_str(req["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(frame["schema"], "tomoai.agent-turn/1");
    frame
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
    assert_eq!(r["mode"], "live_llm");
    assert_eq!(r["outcome"]["state"], "stopped");
    assert_eq!(r["provider_boundary_attempts"], 1);
    assert_eq!(r["total_reported_tokens"], 20);
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["transport_scope"], "configured_loopback_service");
    assert_eq!(r["actual_geometry_generated"], false);
    t.join().unwrap();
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
