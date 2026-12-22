//! Operator-only loopback acceptance entry. No provider configuration in HTTP.
use crate::request::strict_json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fmt::Write as FmtWrite,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const MODEL: &str = "opencode-go/deepseek-v4.1-flash";
const REPLY_MAX: usize = 1024 * 1024;
const CSP: &str = "default-src 'none'; script-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'";

pub struct Research {
    pub curl: PathBuf,
    pub curl_sha256: String,
    pub allow_public_images: bool,
}
pub struct Config {
    pub cli: PathBuf,
    pub opencode: PathBuf,
    pub opencode_sha256: String,
    pub native_cli: PathBuf,
    pub native_sha256: String,
    pub root: PathBuf,
    pub research: Option<Research>,
}

fn bad(s: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, s)
}
fn is_hash(x: &str) -> bool {
    x.len() == 64
        && x.bytes()
            .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
}
#[cfg(unix)]
fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut b = [0; N];
    File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b)
}
#[cfg(not(unix))]
fn random<const N: usize>() -> io::Result<[u8; N]> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "loopback operator entry currently requires Unix",
    ))
}
fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}
fn private_dir(p: &Path) -> io::Result<()> {
    let mut d = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        d.mode(0o700);
    }
    d.create(p)
}

#[derive(Clone)]
enum Phase {
    Idle,
    Running,
    Cancelling,
    Cancelled,
    Done(Value),
}
struct Seat {
    cap: String,
    id: String,
    phase: Phase,
}
struct State {
    seats: Mutex<Vec<Seat>>,
    job: Arc<Job>,
}
type Job = dyn Fn(&str, &str, bool) -> Value + Send + Sync;
impl State {
    fn lookup(&self, auth: &str) -> Option<(usize, String)> {
        let cap = auth.strip_prefix("Bearer ")?.as_bytes();
        if cap.len() != 64 {
            return None;
        }
        self.seats
            .lock()
            .ok()?
            .iter()
            .enumerate()
            .find_map(|(i, s)| {
                let diff = s.cap.bytes().zip(cap).fold(0, |v, (a, b)| v | (a ^ b));
                (diff == 0).then(|| (i, s.id.clone()))
            })
    }
    fn snapshot(&self, i: usize) -> Value {
        let s = self.seats.lock().unwrap();
        match &s[i].phase {
            Phase::Idle => json!({"state":"idle"}),
            Phase::Running => json!({"state":"running"}),
            Phase::Cancelling => json!({"state":"cancel_requested"}),
            Phase::Cancelled => json!({"state":"cancelled","result_withheld":true}),
            Phase::Done(v) => json!({"state":"finished","result":v}),
        }
    }
    fn start(self: &Arc<Self>, i: usize, prompt: String, assumption_preview: bool) -> bool {
        let mut seats = self.seats.lock().unwrap();
        if !matches!(seats[i].phase, Phase::Idle) {
            return false;
        }
        let id = seats[i].id.clone();
        seats[i].phase = Phase::Running;
        let this = Arc::clone(self);
        if std::thread::Builder::new()
            .name("tomoai-loopback-run".into())
            .spawn(move || {
                let next = if matches!(this.seats.lock().unwrap()[i].phase, Phase::Cancelling) {
                    Value::Null
                } else {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        (this.job)(&id, &prompt, assumption_preview)
                    }))
                    .unwrap_or_else(|_| json!({"status":"worker_unknown_no_replay"}))
                };
                let mut seats = this.seats.lock().unwrap();
                seats[i].phase = if matches!(seats[i].phase, Phase::Cancelling) {
                    Phase::Cancelled
                } else {
                    Phase::Done(next)
                };
            })
            .is_err()
        {
            seats[i].phase = Phase::Done(json!({"status":"worker_unavailable"}));
        }
        true
    }
    fn cancel(&self, i: usize) -> bool {
        let mut s = self.seats.lock().unwrap();
        match s[i].phase {
            Phase::Running => {
                s[i].phase = Phase::Cancelling;
                true
            }
            Phase::Cancelling => true,
            _ => false,
        }
    }
}

fn run_cli(c: &Config, id: &str, prompt: &str, assumption_preview: bool) -> io::Result<Value> {
    let dir = c.root.join(id);
    private_dir(&dir)?;
    let log = dir.join("agent-receipt.json");
    let output = OpenOptions::new().create_new(true).write(true).open(&log)?;
    let mut cmd = Command::new(&c.cli);
    cmd.arg("agent-opencode-build")
        .arg("--opencode")
        .arg(&c.opencode)
        .arg("--opencode-sha256")
        .arg(&c.opencode_sha256)
        .arg("--provider-work")
        .arg(dir.join("carrier"))
        .arg("--native-cli")
        .arg(&c.native_cli)
        .arg("--native-sha256")
        .arg(&c.native_sha256)
        .arg("--out")
        .arg(dir.join("draft"))
        .args([
            "--allow-public-text",
            "--allow-isolated-draft",
            "--allow-paid-deepseek",
            "--prefer-paid-deepseek",
            "--paid-deepseek-only",
        ]);
    if assumption_preview {
        cmd.arg("--allow-assumption-preview");
    }
    if let Some(r) = &c.research {
        private_dir(&dir.join("research"))?;
        cmd.arg("--research-root")
            .arg(dir.join("research"))
            .arg("--curl")
            .arg(&r.curl)
            .arg("--curl-sha256")
            .arg(&r.curl_sha256)
            .arg("--allow-public-research");
        if r.allow_public_images {
            cmd.arg("--allow-public-images");
        }
    }
    // The process inherits operator-configured environment. No HTTP access
    // to that environment, and the server never reads credential variables.
    let mut child = cmd
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::from(output))
        .stderr(Stdio::null())
        .spawn()?;
    let sent = child
        .stdin
        .take()
        .ok_or_else(|| bad("missing child input"))
        .and_then(|mut input| input.write_all(prompt.as_bytes()));
    let status = child.wait()?;
    sent?;
    let mut b = Vec::new();
    File::open(log)?
        .take((REPLY_MAX + 1) as u64)
        .read_to_end(&mut b)?;
    let v = crate::request::strict_json_bounded(&b, REPLY_MAX)
        .map_err(|_| bad("invalid carrier receipt"))?;
    if !status.success() || v["schema"] != "tomoai.opencode-agent-run/1" {
        return Ok(json!({"status":"cli_refused"}));
    }
    let mut summary = public_result(&v);
    if summary["status"] == "isolated_native_draft" {
        let relative = match summary["native_state"].as_str() {
            Some("isolated_native_document_verified") => "document/master.checkpoint.json",
            Some("native_seed_verified") => "geometry/master.checkpoint.json",
            Some("native_wall_blueprint_verified") => "master.checkpoint.json",
            _ => unreachable!(),
        };
        if !checkpoint_matches(
            &dir.join("draft").join(relative),
            summary["checkpoint_sha256"].as_str().unwrap(),
        ) {
            summary["status"] = json!("checkpoint_unavailable_or_mismatched");
            summary["terminal_reason"] = json!("checkpoint_unavailable_or_mismatched");
            summary["checkpoint_sha256"] = Value::Null;
            summary["native_state"] = Value::Null;
            for key in [
                "draft_scope",
                "named_reconstruction_completed",
                "identity_verified",
                "measurement_verified",
                "source_material_used",
            ] {
                summary[key] = Value::Null;
            }
        } else {
            summary["terminal_reason"] = json!("verified_native_checkpoint");
        }
    }
    Ok(summary)
}

fn checkpoint_matches(path: &Path, expected: &str) -> bool {
    use sha2::{Digest, Sha256};
    let run = || -> io::Result<bool> {
        const LIMIT: u64 = 64 * 1024 * 1024;
        if !path.symlink_metadata()?.file_type().is_file() {
            return Ok(false);
        }
        let f = File::open(path)?;
        let mut h = Sha256::new();
        let mut reader = f.take(LIMIT + 1);
        let mut size = 0;
        let mut buf = [0; 16 * 1024];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            size += n as u64;
            h.update(&buf[..n]);
        }
        Ok(size != 0 && size <= LIMIT && hex(&h.finalize()) == expected)
    };
    run().unwrap_or(false)
}

fn public_result(v: &Value) -> Value {
    let receipts: Vec<&Value> = v["provider_carrier_receipts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["state"] != "official_model_catalog")
        .collect();
    let valid = receipts
        .iter()
        .filter(|r| r["state"] == "valid_response_carrier_receipt" && r["model"] == MODEL)
        .count();
    let model_lock_witness = valid > 0 && receipts.iter().all(|r| r["model"] == MODEL);
    let n = &v["native_draft"];
    let kind = n["state"].as_str().filter(|s| {
        matches!(
            *s,
            "native_seed_verified"
                | "isolated_native_document_verified"
                | "native_wall_blueprint_verified"
        )
    });
    let checkpoint = match kind {
        Some("isolated_native_document_verified") => {
            n["native_document"]["native_checkpoint_sha256"].as_str()
        }
        Some("native_seed_verified") => n["geometry"]["checkpoint_sha256"].as_str(),
        Some("native_wall_blueprint_verified") => n["checkpoint_sha256"].as_str(),
        _ => None,
    }
    .filter(|x| is_hash(x));
    // Fixed terminal facts only. An earlier valid receipt cannot override
    // an unresolved carrier outcome or authorize a replay.
    let unknown = receipts.iter().rev().find(|r| {
        matches!(
            r["state"].as_str(),
            Some("unknown_no_replay" | "invalid_or_unknown_no_replay")
        )
    });
    let preview = v["draft_scope"] == "isolated_assumption_preview";
    let scope = &n["binding"]["source_evidence"];
    let preview_bound = n["draft_scope"] == "isolated_assumption_preview"
        && scope["state"] == "isolated_assumption_preview"
        && scope["original_prompt_sha256"]
            .as_str()
            .is_some_and(is_hash)
        && scope["original_prompt_sha256"] == n["binding"]["original_prompt_sha256"]
        && [
            "named_reconstruction_completed",
            "identity_verified",
            "measurement_verified",
            "source_material_used",
            "asset_egress_authorized",
            "project_write_authorized",
        ]
        .iter()
        .all(|k| scope[*k] == false);
    let generated = model_lock_witness
        && (!preview || preview_bound)
        && unknown.is_none()
        && kind.is_some()
        && checkpoint.is_some()
        && v["actual_geometry_generated"] == true
        && n["actual_geometry_generated"] == true;
    let reason = if let Some(r) = unknown {
        match r["diagnostic"]["local_failure"].as_str() {
            Some("local_deadline") => "local_deadline_no_replay",
            Some("local_output_cap" | "local_decision_byte_cap") => "local_output_cap_no_replay",
            Some(
                "carrier_nonzero_exit"
                | "carrier_exited_without_terminal_event"
                | "carrier_terminal_not_admitted",
            ) => "carrier_exit_no_replay",
            Some("carrier_launch_failed" | "trace_create_failed") => {
                "carrier_not_started_no_replay"
            }
            _ => "provider_outcome_unknown_no_replay",
        }
    } else if generated {
        "verified_native_pending_checkpoint_check"
    } else if v["provider_configured"] == false {
        "credential_unavailable"
    } else if v["outcome"]["state"] == "budget_exhausted" {
        "local_run_budget_exhausted"
    } else if v["outcome"]["state"] == "stopped" && v["outcome"]["reason"] == "need_evidence" {
        "need_evidence"
    } else if v["outcome"]["state"] == "stopped" && v["outcome"]["reason"] == "need_user_choice" {
        "need_user_choice"
    } else if v["outcome"]["state"] == "stopped" && v["outcome"]["reason"] == "unsupported" {
        "unsupported"
    } else if n["state"] == "isolated_execution_refused_or_failed" {
        "native_execution_refused_or_failed"
    } else {
        "no_verified_draft"
    };
    json!({
        "terminal_reason":reason,
        "status": if generated {"isolated_native_draft"} else if v["provider_configured"] == false {
            "credential_unavailable"
        } else {"no_verified_draft"},
        "requested_model":MODEL, "valid_paid_deepseek_carrier_replies":valid,
        "only_expected_model_in_carrier_receipts":model_lock_witness,
        "provider_http_request_id":null,
        "mcp_tool_attempts":v["mcp_journal"]["mcp_tool_attempts"].as_u64(),
        "checkpoint_sha256": if generated {checkpoint} else {None},
        "native_state":if generated {kind} else {None},
        "draft_scope": if generated && preview {
            Some("isolated_assumption_preview")
        } else { None },
        "named_reconstruction_completed": if generated && preview { Some(false) } else { None },
        "identity_verified": if generated && preview { Some(false) } else { None },
        "measurement_verified": if generated && preview { Some(false) } else { None },
        "source_material_used": if generated && preview { Some(false) } else { None },

        "project_write_authorized":false
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    prompt: String,
    public_text: bool,
    isolated_draft: bool,
    #[serde(default)]
    assumption_preview: bool,
}
fn start_dto(raw: &[u8]) -> Option<Start> {
    let s: Start = serde_json::from_value(strict_json(raw).ok()?).ok()?;
    (s.public_text
        && s.isolated_draft
        && !s.prompt.trim().is_empty()
        && s.prompt.len() <= 8192
        && s.prompt.encode_utf16().count() <= 2048
        && !s
            .prompt
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')))
    .then_some(s)
}

struct Http {
    method: String,
    url: String,
    host: String,
    origin: String,
    auth: String,
    mime: String,
    body: Vec<u8>,
}
fn request(s: &mut TcpStream) -> io::Result<Http> {
    let until = Instant::now() + Duration::from_secs(2);
    s.set_read_timeout(Some(Duration::from_millis(300)))?;
    let mut all = Vec::new();
    let mut buf = [0; 2048];
    let end = loop {
        if let Some(i) = all.windows(4).position(|w| w == b"\r\n\r\n") {
            if i > 8192 {
                return Err(bad("request header size"));
            }
            break i + 4;
        }
        if all.len() > 8192 || Instant::now() >= until {
            return Err(bad("header bound"));
        }
        let n = s.read(&mut buf)?;
        if n == 0 {
            return Err(bad("empty request"));
        }
        all.extend_from_slice(&buf[..n]);
    };
    let head = std::str::from_utf8(&all[..end - 4]).map_err(|_| bad("header utf8"))?;
    let mut lines = head.split("\r\n");
    let mut line = lines.next().unwrap_or("").split(' ');
    let mut h = Http {
        method: line.next().unwrap_or("").into(),
        url: line.next().unwrap_or("").into(),
        host: String::new(),
        origin: String::new(),
        auth: String::new(),
        mime: String::new(),
        body: Vec::new(),
    };
    if line.next() != Some("HTTP/1.1") || line.next().is_some() {
        return Err(bad("request line"));
    }
    let mut len = None;
    let mut seen = std::collections::BTreeSet::new();
    for l in lines {
        let (k, v) = l.split_once(':').ok_or_else(|| bad("header format"))?;
        if !k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || k.is_empty()
            || v.bytes().any(|b| b < 32 && b != b'\t' || b == 127)
        {
            return Err(bad("header character"));
        }
        let k = k.to_ascii_lowercase();
        let v = v.trim();
        match k.as_str() {
            "host" | "origin" | "authorization" | "content-type" | "content-length" => {
                if !seen.insert(k.clone()) {
                    return Err(bad("duplicate header"));
                }
                match k.as_str() {
                    "host" => h.host = v.into(),
                    "origin" => h.origin = v.into(),
                    "authorization" => h.auth = v.into(),
                    "content-type" => h.mime = v.into(),
                    _ if !v.is_empty() && v.bytes().all(|x| x.is_ascii_digit()) => {
                        len = Some(v.parse::<usize>().map_err(|_| bad("body size"))?)
                    }
                    _ => return Err(bad("body size")),
                }
            }
            "transfer-encoding" | "expect" => return Err(bad("request framing unavailable")),
            _ => {}
        }
    }
    let n = len.unwrap_or(0);
    if n > 12 * 1024
        || all.len() - end > n
        || (h.method == "POST" && len.is_none())
        || (h.method != "POST" && n != 0)
    {
        return Err(bad("body bound"));
    }
    while all.len() - end < n {
        if Instant::now() >= until {
            return Err(bad("body deadline"));
        }
        let remaining = (n + end - all.len()).min(buf.len());
        let num = s.read(&mut buf[..remaining])?;
        if num == 0 {
            return Err(bad("truncated body"));
        }
        all.extend_from_slice(&buf[..num]);
    }
    h.body = all.split_off(end);
    Ok(h)
}

fn respond(s: &mut TcpStream, code: u16, mime: &str, data: &[u8]) {
    let _ = s.set_write_timeout(Some(Duration::from_secs(1)));
    let reason = match code {
        200 => "OK",
        202 => "Accepted",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        _ => "Bad Request",
    };
    let _ = write!(s, "HTTP/1.1 {code} {reason}\r\nConnection: close\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: {CSP}\r\n\r\n", data.len())
        .and_then(|_| s.write_all(data));
}
fn api(s: &mut TcpStream, code: u16, v: Value) {
    respond(
        s,
        code,
        "application/json",
        &serde_json::to_vec(&v).unwrap(),
    );
}

fn route(mut s: TcpStream, host: &str, state: &Arc<State>) {
    let Ok(r) = request(&mut s) else {
        return api(&mut s, 400, json!({"error":"bad_request"}));
    };
    if r.host != host || (r.method == "POST" && r.origin != format!("http://{host}")) {
        return api(&mut s, 403, json!({"error":"origin_or_host"}));
    }
    match (r.method.as_str(), r.url.as_str()) {
        ("GET", "/") => return respond(&mut s, 200, "text/html; charset=utf-8", HTML.as_bytes()),
        ("GET", "/app.js") => {
            return respond(
                &mut s,
                200,
                "text/javascript; charset=utf-8",
                SCRIPT.as_bytes(),
            );
        }
        _ => {}
    }
    let Some((i, id)) = state.lookup(&r.auth) else {
        return api(&mut s, 404, json!({"error":"not_found"}));
    };
    let run = format!("/v1/runs/{id}");
    match r.method.as_str() {
        "GET" if r.url == "/v1/seat" => api(&mut s, 200, json!({"id":id,"run":state.snapshot(i)})),
        "GET" if r.url == run => api(&mut s, 200, state.snapshot(i)),
        "POST" if r.url == "/v1/runs" => {
            let parsed = (r.mime == "application/json")
                .then(|| start_dto(&r.body))
                .flatten();
            let Some(dto) = parsed else {
                return api(&mut s, 400, json!({"error":"invalid_prompt_or_consent"}));
            };
            if state.start(i, dto.prompt, dto.assumption_preview) {
                api(&mut s, 202, json!({"id":id}));
            } else {
                api(&mut s, 409, json!({"error":"seat_already_used"}));
            }
        }
        "POST"
            if r.url == run + "/cancel"
                && r.mime == "application/json"
                && strict_json(&r.body).ok() == Some(json!({})) =>
        {
            if state.cancel(i) {
                api(&mut s, 202, state.snapshot(i));
            } else {
                api(&mut s, 409, json!({"error":"not_running"}));
            }
        }
        _ => api(&mut s, 404, json!({"error":"not_found"})),
    }
}

/// Blocking operator entry. Caller owns the configured secret and the CLI
/// paid-only guard. URLs are out-of-band seat credentials: do not publish.
pub fn serve(mut config: Config, mut terminal: impl Write) -> io::Result<()> {
    if ![&config.cli, &config.opencode, &config.native_cli]
        .iter()
        .all(|p| p.is_absolute() && p.is_file())
        || !config.root.is_absolute()
        || !is_hash(&config.opencode_sha256)
        || !is_hash(&config.native_sha256)
        || config
            .research
            .as_ref()
            .is_some_and(|r| !r.curl.is_absolute() || !r.curl.is_file() || !is_hash(&r.curl_sha256))
    {
        return Err(bad(
            "absolute binaries, pins and fresh absolute root required",
        ));
    }
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let host = listener.local_addr()?.to_string();
    private_dir(&config.root)?;
    config.root = fs::canonicalize(&config.root)?;
    let mut seats = Vec::new();
    for _ in 0..3 {
        seats.push(Seat {
            cap: hex(&random::<32>()?),
            id: hex(&random::<16>()?),
            phase: Phase::Idle,
        });
    }
    for (i, seat) in seats.iter().enumerate() {
        writeln!(terminal, "Seat {}: http://{host}/#{}", i + 1, seat.cap)?;
    }
    terminal.flush()?;
    let state = Arc::new(State {
        seats: Mutex::new(seats),
        job: Arc::new(move |id, prompt, assumption_preview| {
            run_cli(&config, id, prompt, assumption_preview)
                .unwrap_or_else(|_| json!({"status":"cli_result_unavailable_no_replay"}))
        }),
    });
    for conn in listener.incoming() {
        let s = conn?;
        route(s, &host, &state);
    }
    Ok(())
}

const HTML: &str = r#"<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>TOMOAI 本地建模验收</title><h1>TOMOAI 本地建模验收</h1><p>仅输入可公开提示。启动将使用已配置的付费 DeepSeek，每席最多一次；只生成隔离草案，不改当前工程。</p><label>建模提示<br><textarea id="prompt" rows="5" cols="65" maxlength="2048"></textarea></label><p><label><input id="public" type="checkbox">允许向配置的模型服务提交此公开提示</label><br><label><input id="draft" type="checkbox">允许生成新的隔离建模草案</label><br><label><input id="assumption" type="checkbox">若目标可先看外观，允许做带假设标记的可编辑概念草案（不作为实物复原）</label></p><button id="start">开始建模</button> <button id="cancel" disabled>停止领取结果</button><p>已在途的调用可能继续并计费。</p><pre id="result" aria-live="polite"></pre><script src="/app.js" defer></script></html>"#;
const SCRIPT: &str = r#"
const el=id=>document.getElementById(id);
const cap=location.hash.slice(1); history.replaceState(null,'','/');
let id, pending=false, state='idle';
const show=x=>{el('result').textContent=JSON.stringify(x,null,2);};
async function send(path,body) {
  const headers={Authorization:'Bearer '+cap};
  if(body!==undefined) headers['Content-Type']='application/json';
  const r=await fetch(path,{method:body===undefined?'GET':'POST',headers,
    body:body===undefined?undefined:JSON.stringify(body),redirect:'error',cache:'no-store'});
  if(!r.ok) throw Error('HTTP '+r.status);
  return r.json();
}
function update(x) {
  state=x.state; el('start').disabled=state!=='idle';
  el('cancel').disabled=state!=='running'; show(x);
}
async function poll() {
  try {const x=await send('/v1/runs/'+id); update(x);
    if(x.state==='running'||x.state==='cancel_requested') setTimeout(poll,950);}
  catch(e){show({state:'connection_unknown_no_replay'});}
}
el('start').disabled=true;
el('start').onclick=async()=>{
  if(!id||pending||state!=='idle'||!el('public').checked||!el('draft').checked) return;
  pending=true; el('start').disabled=true;
  try {await send('/v1/runs',{prompt:el('prompt').value,public_text:true,isolated_draft:true,assumption_preview:el('assumption').checked});}
  catch(e){show({state:'submission_unknown_no_replay'});}
  await poll();
};
el('cancel').onclick=async()=>{
  el('cancel').disabled=true;
  try {await send('/v1/runs/'+id+'/cancel',{});}
  catch(e){show({state:'cancel_outcome_unknown'});}
};
if(/^[a-f0-9]{64}$/.test(cap)) send('/v1/seat').then(x=>{id=x.id;update(x.run);
  if(state==='running'||state==='cancel_requested') poll();}).catch(()=>show({state:'seat_unavailable'}));
else show({state:'open_a_private_seat_link'});
"#;

#[cfg(test)]
#[path = "agent_loopback_tests.rs"]
mod tests;
