//! Two independent agent roles over the existing isolated native build/edit route.
//! No project write, automatic transport replay, or generation of replacement documents.
use super::{
    fresh_path, integer, invalid, parse, pin, required, run_controlled_with_cad, DualBudget,
    DualCadSource,
};
use crate::{
    agent_provider::compatible::{
        CancelToken, CompatibleConfig, CompatibleHost, CompatibleProvider,
        DocumentedVisionCapability, SupervisorCandidate, SupervisorReview,
        MAX_LOGICAL_OUTPUT_TOKENS,
    },
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

const USAGE: &str = "agent-compatible-dual-build --provider NAME --model ID --curl ABS --curl-sha256 SHA --native-cli ABS --native-sha256 SHA --out NEW --allow-public-text --allow-isolated-draft --allow-public-component-controls --allow-grouped-member-revision --allow-supervisor-review --max-rounds 1..64 --max-task-tokens 1..2000000 --time-budget-seconds 1..10800 [--timeout-seconds N] [--max-output-tokens N] [--max-context-bytes N] [--expected-model ID] [--supervisor-provider NAME --supervisor-model ID [--supervisor-expected-model ID] [--supervisor-local-port PORT]] [--supervisor-vision-documentation HTTPS] [--non-streaming] [--local-port PORT] [--cancel-file ABS] [--allow-local-reference-image-vision --local-reference-image ABS SHA (1..6)]; original UTF-8 goal via stdin";
pub fn dual_help() -> Value {
    json!({"schema":"tomoai.compatible-dual-help/1","usage":USAGE,
        "scope":"Explicit isolated concept build and independent read-only preview supervision. Revisions use current native grouped component edit, not whole-model rebuild. Original goal and authorized references are kept; automatic rounds share one reported-token ceiling and wall-time window.",
        "rounds":"max-rounds counts supervisor reviews; at most max-rounds-1 edits after the initial build",
        "acceptance":"model advisory acceptance, not measured geometry likeness or project write",
        "reference_scope":"optional explicitly pinned local reference images only; no web acquisition in dual mode yet",
        "supervisor_selection":"Defaults to the selected builder model in a fresh independent session. Explicit supervisor provider/model select a separate service with no fallback. Remote vision requires known Go DeepSeek capability or operator-verified model documentation; no Astra endpoint is assumed.",
        "budget":"provider-reported total tokens; image tokenization may be unknown before a call, no further calls after missing usage or overrun. A started native operation may finish after wall deadline; no further provider calls.",
        "single_agent_default_unchanged":true,"actual_provider_calls":0})
}

struct SupervisorSelection {
    provider: CompatibleProvider,
    model: String,
    expected: Option<String>,
    documentation: Option<String>,
}
fn supervisor_selection(values: &BTreeMap<String, OsString>) -> Result<SupervisorSelection> {
    let explicit = values.contains_key("--supervisor-provider")
        || values.contains_key("--supervisor-model")
        || values.contains_key("--supervisor-local-port")
        || values.contains_key("--supervisor-expected-model");
    let (provider_key, model_key, port_key, expected_key) = if explicit {
        (
            "--supervisor-provider",
            "--supervisor-model",
            "--supervisor-local-port",
            "--supervisor-expected-model",
        )
    } else {
        ("--provider", "--model", "--local-port", "--expected-model")
    };
    let provider_name = super::text(values, provider_key)?;
    let model = super::text(values, model_key)?.to_owned();
    let port = opt_num(values, port_key, 1, 65535)?;
    let provider = match provider_name {
        "openai" => CompatibleProvider::OpenAi,
        "deepseek" => CompatibleProvider::DeepSeek,
        "gemini" => CompatibleProvider::Gemini,
        "openrouter" => CompatibleProvider::OpenRouter,
        "opencode" => CompatibleProvider::OpenCode,
        "opencode-go" => CompatibleProvider::OpenCodeGo,
        "local" => CompatibleProvider::Local {
            port: port.ok_or_else(|| invalid("explicit supervisor loopback port required"))? as u16,
        },
        _ => return Err(invalid("unknown supervisor provider")),
    };
    if !matches!(provider, CompatibleProvider::Local { .. }) && port.is_some() {
        return Err(invalid("supervisor port requires local provider"));
    }
    let expected = values
        .get(expected_key)
        .map(|x| {
            x.to_str()
                .map(str::to_owned)
                .ok_or_else(|| invalid("supervisor expected model"))
        })
        .transpose()?;
    let documentation = values
        .get("--supervisor-vision-documentation")
        .map(|x| {
            x.to_str()
                .map(str::to_owned)
                .ok_or_else(|| invalid("supervisor vision documentation"))
        })
        .transpose()?;
    let documentation = match (provider, documentation) {
        (CompatibleProvider::Local { .. }, None) => None,
        (CompatibleProvider::Local { .. }, Some(_)) => {
            return Err(invalid(
                "loopback does not require remote vision documentation",
            ))
        }
        (CompatibleProvider::OpenCodeGo, None) if model == "deepseek-v4.1-flash" => {
            Some("https://opencode.ai/docs/console/api/models/".into())
        }
        (_, Some(s))
            if s.starts_with("https://") && s.len() <= 2048 && !s.chars().any(char::is_control) =>
        {
            Some(s)
        }
        _ => {
            return Err(invalid(
                "explicit operator-reviewed supervisor vision documentation required",
            ))
        }
    };
    // Validate model identity and configuration without reading credentials or calling any service.
    let mut cfg = CompatibleConfig::new(provider, &model, None, 1)?;
    if let Some(v) = expected.as_deref() {
        cfg = cfg.with_expected_model(v)?;
    }
    if let Some(doc) = documentation.as_deref() {
        let _ = DocumentedVisionCapability::review(&cfg, 1, doc, |p, m, d| {
            p == provider.name() && m == model && d == doc
        })?;
    }
    Ok(SupervisorSelection {
        provider,
        model,
        expected,
        documentation,
    })
}

struct Options {
    supervisor: SupervisorSelection,
    common: Vec<OsString>,
    refs: Vec<(PathBuf, String)>,
    root: PathBuf,
    rounds: usize,
    total: u64,
    seconds: u64,
    output_tokens: Option<u64>,
    context: Option<usize>,
    cancel: Option<PathBuf>,
}
fn opt_num(
    values: &BTreeMap<String, OsString>,
    name: &str,
    min: u64,
    max: u64,
) -> Result<Option<u64>> {
    values
        .get(name)
        .map(|v| {
            let n = integer(v.to_str().ok_or_else(|| invalid(USAGE))?)?;
            if !(min..=max).contains(&n) {
                return Err(invalid(USAGE));
            }
            Ok(n)
        })
        .transpose()
}
fn options(args: &[OsString]) -> Result<Options> {
    let mut it = args.iter().skip(1);
    let mut values = BTreeMap::<String, OsString>::new();
    let mut switches = BTreeSet::new();
    let mut refs = Vec::new();
    let mut common = Vec::new();
    while let Some(raw) = it.next() {
        let flag = raw.to_str().ok_or_else(|| invalid(USAGE))?;
        match flag {
            "--provider"
            | "--model"
            | "--curl"
            | "--curl-sha256"
            | "--native-cli"
            | "--native-sha256"
            | "--expected-model"
            | "--local-port"
            | "--timeout-seconds"
            | "--out"
            | "--max-rounds"
            | "--max-task-tokens"
            | "--time-budget-seconds"
            | "--max-output-tokens"
            | "--max-context-bytes"
            | "--supervisor-provider"
            | "--supervisor-model"
            | "--supervisor-local-port"
            | "--supervisor-expected-model"
            | "--supervisor-vision-documentation"
            | "--cancel-file" => {
                let v = it.next().ok_or_else(|| invalid(USAGE))?.clone();
                if values.insert(flag.to_owned(), v.clone()).is_some() {
                    return Err(invalid("duplicate dual option"));
                }
                if matches!(
                    flag,
                    "--provider"
                        | "--model"
                        | "--curl"
                        | "--curl-sha256"
                        | "--native-cli"
                        | "--native-sha256"
                        | "--expected-model"
                        | "--local-port"
                        | "--timeout-seconds"
                ) {
                    common.extend([raw.clone(), v]);
                }
            }
            "--non-streaming" => {
                if !switches.insert(flag.to_owned()) {
                    return Err(invalid("duplicate dual option"));
                }
                common.push(raw.clone());
            }
            "--allow-public-text"
            | "--allow-isolated-draft"
            | "--allow-public-component-controls"
            | "--allow-grouped-member-revision"
            | "--allow-supervisor-review"
            | "--allow-local-reference-image-vision" => {
                if !switches.insert(flag.to_owned()) {
                    return Err(invalid("duplicate dual grant"));
                }
            }
            "--local-reference-image" => {
                if refs.len() >= 6 {
                    return Err(invalid("at most six reference images"));
                }
                let p = PathBuf::from(it.next().ok_or_else(|| invalid(USAGE))?);
                let s = it
                    .next()
                    .and_then(|v| v.to_str())
                    .ok_or_else(|| invalid(USAGE))?
                    .to_owned();
                refs.push((p, s));
            }
            _ => return Err(invalid(USAGE)),
        }
    }
    for g in [
        "--allow-public-text",
        "--allow-isolated-draft",
        "--allow-public-component-controls",
        "--allow-grouped-member-revision",
        "--allow-supervisor-review",
    ] {
        if !switches.contains(g) {
            return Err(invalid(
                "dual mode requires explicit supervisor disclosure and isolated native edit grants",
            ));
        }
    }
    if switches.contains("--allow-local-reference-image-vision") != !refs.is_empty() {
        return Err(invalid(
            "explicit local-reference grant must match pinned image selection",
        ));
    }
    for name in ["--provider", "--model", "--curl", "--native-cli"] {
        required(&values, name)?;
    }
    pin(&values, "--curl-sha256")?;
    pin(&values, "--native-sha256")?;
    let root = fresh_path(&PathBuf::from(required(&values, "--out")?))?;
    let cancel = values
        .get("--cancel-file")
        .map(|p| fresh_path(&PathBuf::from(p)))
        .transpose()?;
    if cancel
        .as_ref()
        .is_some_and(|p| p.starts_with(&root) || root.starts_with(p))
    {
        return Err(invalid("cancel file must be outside dual output"));
    }
    common.extend([
        "--allow-public-text".into(),
        "--allow-isolated-draft".into(),
        "--allow-local-render".into(),
    ]);
    if !refs.is_empty() {
        common.push("--allow-local-reference-image-vision".into());
        for (p, s) in &refs {
            common.extend([
                "--local-reference-image".into(),
                p.as_os_str().to_owned(),
                s.into(),
            ]);
        }
    }
    Ok(Options {
        supervisor: supervisor_selection(&values)?,
        common,
        refs,
        root,
        rounds: opt_num(
            &values,
            "--max-rounds",
            1,
            crate::agent_provider::compatible::MAX_PROFESSIONAL_ROUNDS,
        )?
        .ok_or_else(|| invalid(USAGE))? as usize,
        total: opt_num(&values, "--max-task-tokens", 1, 2_000_000)?
            .ok_or_else(|| invalid(USAGE))?,
        seconds: opt_num(&values, "--time-budget-seconds", 1, 10800)?
            .ok_or_else(|| invalid(USAGE))?,
        output_tokens: opt_num(&values, "--max-output-tokens", 1, MAX_LOGICAL_OUTPUT_TOKENS)?,
        context: opt_num(&values, "--max-context-bytes", 65536, 1048576)?.map(|n| n as usize),
        cancel,
    })
}
fn hash(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn file_pin(p: &Path, cap: u64) -> Result<String> {
    let m = fs::symlink_metadata(p).map_err(|_| invalid("dual artifact missing"))?;
    if !m.is_file() || m.len() == 0 || m.len() > cap {
        return Err(invalid("dual artifact size/type"));
    }
    let mut f = File::open(p)
        .map_err(|_| invalid("dual artifact read"))?
        .take(cap + 1);
    let mut d = Sha256::new();
    let mut b = [0u8; 65536];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut b).map_err(|_| invalid("dual artifact read"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        d.update(&b[..n]);
    }
    if total != m.len() {
        return Err(invalid("dual artifact changed"));
    }
    Ok(d.finalize().iter().map(|x| format!("{x:02x}")).collect())
}
fn persist(p: &Path, v: &Value) -> Result<String> {
    let b = serde_json::to_vec(v).map_err(|_| invalid("dual receipt encoding"))?;
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)
        .map_err(|_| invalid("dual receipt publication"))?;
    f.write_all(&b)
        .and_then(|_| f.sync_all())
        .map_err(|_| invalid("dual receipt publication"))?;
    Ok(hash(&b))
}
fn usage(v: &Value) -> Option<u64> {
    v["total_reported_tokens"].as_u64().or_else(|| {
        (v["provider_boundary_attempts"].as_u64() == Some(0)
            || v["actual_provider_attempts"].as_u64() == Some(0))
        .then_some(0)
    })
}
fn charge(used: &mut u64, total: u64, tokens: Option<u64>, complete: bool) -> Option<&'static str> {
    if let Some(n) = tokens {
        *used = used.saturating_add(n);
    }
    if tokens.is_none() || !complete {
        Some("usage_unknown")
    } else if *used >= total {
        Some("token_budget")
    } else {
        None
    }
}
struct Watch {
    token: CancelToken,
    done: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Watch {
    fn new(deadline: Instant, cancel: Option<PathBuf>) -> Self {
        let token = CancelToken::default();
        let done = Arc::new(AtomicBool::new(false));
        let ta = token.clone();
        let da = done.clone();
        let worker = thread::spawn(move || {
            while !da.load(Ordering::Acquire) {
                if Instant::now()>=deadline||cancel.as_ref().is_some_and(|p|!matches!(fs::symlink_metadata(p),Err(e) if e.kind()==std::io::ErrorKind::NotFound)){
                    ta.cancel();break;
                }
                thread::sleep(Duration::from_millis(30));
            }
        });
        Self {
            token,
            done,
            worker: Some(worker),
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Release);
        if let Some(t) = self.worker.take() {
            let _ = t.join();
        }
    }
}
fn available(w: &Watch, deadline: Instant, used: u64, total: u64) -> Option<&'static str> {
    if Instant::now() >= deadline {
        Some("time_budget")
    } else if w.token.is_cancelled() {
        Some("cancelled")
    } else if used >= total {
        Some("token_budget")
    } else {
        None
    }
}
fn append(args: &mut Vec<OsString>, key: &str, value: &Path) {
    args.extend([key.into(), value.as_os_str().to_owned()]);
}
fn build_args(
    o: &Options,
    round: &Path,
    initial: Option<(&Path, &str)>,
    previous: &[PathBuf],
    current: Option<(&Path, &str)>,
) -> Vec<OsString> {
    let mut args = vec![if initial.is_some() {
        "agent-compatible-split".into()
    } else {
        "agent-compatible-build".into()
    }];
    args.extend(o.common.clone());
    append(&mut args, "--out", &round.join("native"));
    append(&mut args, "--preview-out", &round.join("preview"));
    if let Some((initial, receipt)) = initial {
        append(&mut args, "--draft", &initial.join("native"));
        args.extend([
            "--allow-public-component-controls".into(),
            "--allow-grouped-member-revision".into(),
        ]);
        for p in previous {
            append(&mut args, "--previous-split", p);
        }
        if !o.refs.is_empty() {
            append(&mut args, "--compare-local-reference-run", initial);
            args.extend(["--compare-local-reference-sha256".into(), receipt.into()]);
            if let Some((capture, pin)) = current.filter(|_| !previous.is_empty()) {
                append(&mut args, "--compare-current-capture", capture);
                args.extend(["--compare-current-capture-sha256".into(), pin.into()]);
            }
        }
    }
    args
}
struct Native {
    cp: PathBuf,
    sha: String,
    rev: u64,
    count: u64,
    preview: Option<(PathBuf, String, PathBuf, String)>,
    intent_ledger: Option<Value>,
    intent_revision: u64,
}
fn native(result: &Value, round: &Path, old: Option<&Native>) -> Result<Option<Native>> {
    let (cp, sha, rev, count) = if old.is_none() {
        let d = &result["native_draft"];
        if result["actual_geometry_generated"] != true
            || d["state"] != "isolated_native_document_verified"
            || d["project_write_authorized"] != false
        {
            return Ok(None);
        }
        let (leaf, cp) = match d["schema"].as_str() {
            Some("tomoai.agent-isolated-draft/1") => {
                (d, round.join("native/document/master.checkpoint.json"))
            }
            Some("tomoai.parametric-building-isolated-result/1") => (
                &d["native_result"],
                round.join("native/native/document/master.checkpoint.json"),
            ),
            _ => return Ok(None),
        };
        let n = &leaf["native_document"];
        if leaf["state"] != "isolated_native_document_verified"
            || leaf["project_write_authorized"] != false
            || n["native_graph_verified"] != true
            || n["actual_native_document_written"] != true
        {
            return Ok(None);
        }
        (
            cp,
            &n["native_checkpoint_sha256"],
            &n["native_revision"],
            &leaf["actual_occurrence_bounds_checked"],
        )
    } else {
        let d = &result["outcome"]["native_successor"];
        if result["outcome"]["state"] != "verified_native_refinement"
            || result["actual_native_document_edited"] != true
            || d["project_write_authorized"] != false
            || d["new_full_document_generated"] != false
        {
            return Ok(None);
        }
        let prior = old.unwrap();
        if d["source_checkpoint_sha256"] != prior.sha || d["source_revision"] != prior.rev {
            return Err(Fault::new(
                ErrorCode::Stale,
                "dual successor lineage differs",
            ));
        }
        (
            round.join("native/successor.checkpoint.json"),
            &d["successor_checkpoint_sha256"],
            &d["successor_revision"],
            &d["world_occurrences_checked"],
        )
    };
    let sha = sha
        .as_str()
        .ok_or_else(|| invalid("native checkpoint pin"))?
        .to_owned();
    let rev = rev.as_u64().ok_or_else(|| invalid("native revision"))?;
    let count = count
        .as_u64()
        .ok_or_else(|| invalid("native occurrence count"))?;
    if file_pin(&cp, 128 * 1024 * 1024)? != sha || old.is_some_and(|p| rev <= p.rev || sha == p.sha)
    {
        return Err(Fault::new(
            ErrorCode::Stale,
            "dual native checkpoint identity differs",
        ));
    }
    let capture = &result["native_preview"];
    let preview = if capture["state"] == "captured" && capture["completion_verified"] == true {
        let r = &capture["receipt"];
        let p = round.join("preview/preview.png");
        let receipt = round.join("preview/complete.json");
        let png_pin = file_pin(&p, 16 * 1024 * 1024)?;
        let receipt_pin = file_pin(&receipt, 65536)?;
        let observed = serde_json::from_slice::<Value>(
            &fs::read(&receipt).map_err(|_| invalid("preview receipt read"))?,
        )
        .map_err(|_| invalid("preview receipt JSON"))?;
        if observed != *r
            || r["checkpoint_sha256"] != sha
            || r["revision"] != rev
            || r["occurrence_count"] != count
            || r["png_sha256"] != png_pin
        {
            return Err(Fault::new(
                ErrorCode::Stale,
                "dual preview identity differs",
            ));
        }
        Some((p, png_pin, receipt, receipt_pin))
    } else {
        None
    };
    let intent_ledger = if let Some(previous) = old {
        previous.intent_ledger.clone()
    } else {
        result["native_draft"]["binding"]["source_evidence"]
            .get("architectural_intent_ledger")
            .filter(|v| v.is_object())
            .cloned()
    };
    let intent_revision = old.map_or(rev, |p| p.intent_revision);
    Ok(Some(Native {
        cp,
        sha,
        rev,
        count,
        preview,
        intent_ledger,
        intent_revision,
    }))
}
fn overview(n: &Native) -> Value {
    json!({"checkpoint":n.cp,"checkpoint_sha256":n.sha,"revision":n.rev,"occurrence_count":n.count,
        "preview":n.preview.as_ref().map(|p|&p.0),"preview_sha256":n.preview.as_ref().map(|p|&p.1),"architectural_evidence":n.intent_ledger.as_ref().map(|v|json!({"summary":v["summary"],"current_native_revision":n.intent_revision==n.rev,"source_native_revision":n.intent_revision}))})
}
fn correction(original: &str, r: &SupervisorReview) -> Result<String> {
    let v = serde_json::to_value(r).map_err(|_| invalid("supervisor review encoding"))?;
    let corrections = v["local_corrections"]
        .as_array()
        .ok_or_else(|| invalid("supervisor corrections"))?;
    let mut prompt = original.to_owned();
    prompt.push_str("\n\nIndependent preview supervisor asks for these local revisions. Preserve all other geometry, placement and original constraints. Do not rebuild the document.\n");
    for c in corrections {
        prompt.push_str("- ");
        prompt.push_str(
            c.as_str()
                .ok_or_else(|| invalid("supervisor correction text"))?,
        );
        prompt.push('\n');
    }
    if corrections.is_empty()
        || prompt.encode_utf16().count() > 2048
        || prompt.len() > super::MAX_INPUT
    {
        return Err(invalid(
            "supervisor feedback cannot fit the existing bounded local edit prompt",
        ));
    }
    Ok(prompt)
}
pub fn run_dual(args: &[OsString], raw: &[u8]) -> Result<Value> {
    run_dual_inner(args, raw, None)
}
pub(crate) fn run_dual_with_dwg(
    args: &[OsString],
    raw: &[u8],
    drawing: PathBuf,
    pin: String,
    units: Option<String>,
) -> Result<Value> {
    run_dual_inner(
        args,
        raw,
        Some(DualCadSource {
            drawing,
            pin,
            units,
            images: Vec::new(),
            context: Value::Null,
        }),
    )
}
fn run_dual_inner(args: &[OsString], raw: &[u8], mut cad: Option<DualCadSource>) -> Result<Value> {
    let goal = std::str::from_utf8(raw).map_err(|_| invalid("UTF-8 original goal required"))?;
    if raw.len() > super::MAX_INPUT
        || goal.trim().is_empty()
        || goal.encode_utf16().count() > 2048
        || goal
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(invalid("bounded original goal required"));
    }
    let mut o = options(args)?;
    if cad.is_some() && !o.refs.is_empty() {
        return Err(invalid("professional DWG source-only scope"));
    }
    fs::create_dir(&o.root).map_err(|_| invalid("fresh dual destination required"))?;
    let started = Instant::now();
    let deadline = started + Duration::from_secs(o.seconds);
    let watch = Watch::new(deadline, o.cancel.clone());
    persist(
        &o.root.join("started.json"),
        &json!({"schema":"tomoai.dual-agent-started/1","original_prompt_sha256":hash(raw),"max_rounds":o.rounds,"total_token_budget":o.total,"time_budget_seconds":o.seconds,"project_write_authorized":false}),
    )?;
    let mut history = Vec::new();
    let mut used = 0;
    let mut prompt = goal.to_owned();
    let mut latest: Option<Native> = None;
    let mut previous = Vec::new();
    let mut initial_receipt = None;
    let initial_dir = o.root.join("round-01");
    let mut last_feedback: Option<(String, Value)> = None;
    let mut last_review = Value::Null;
    let mut stop = "round_limit";
    let mut unknown_usage = false;
    for i in 0..o.rounds {
        if cad.as_ref().is_some_and(|c| {
            file_pin(&c.drawing, 8 * 1024 * 1024).ok().as_deref() != Some(c.pin.as_str())
        }) {
            stop = "cad_source_changed";
            break;
        }
        if let Some(s) = available(&watch, deadline, used, o.total) {
            stop = s;
            break;
        }
        let dir = o.root.join(format!("round-{:02}", i + 1));
        fs::create_dir(&dir).map_err(|_| invalid("fresh round directory required"))?;
        let current = latest
            .as_ref()
            .and_then(|n| n.preview.as_ref())
            .map(|p| (p.2.parent().unwrap(), p.3.as_str()));
        let a = build_args(
            &o,
            &dir,
            initial_receipt
                .as_deref()
                .map(|p| (initial_dir.as_path(), p)),
            &previous,
            current,
        );
        // Validate builder args and configure a fresh, tool-free supervisory transport independently.
        let p = match parse(&a) {
            Ok(p) => p,
            Err(e) => {
                history.push(json!({"round":i+1,"builder_fault":e}));
                stop = "builder_preflight";
                break;
            }
        };
        let rem = o.total - used;
        let timeout = p.timeout.min(
            deadline
                .saturating_duration_since(Instant::now())
                .as_secs()
                .max(1),
        );
        let budget = DualBudget {
            total: rem,
            output: o.output_tokens,
            context: o.context,
            wall_seconds: deadline
                .saturating_duration_since(Instant::now())
                .as_secs()
                .max(1),
        };
        let stage_start = Instant::now();
        eprintln!("dual-agent round {}: building", i + 1);
        let result = match run_controlled_with_cad(
            &a,
            prompt.as_bytes(),
            watch.token.clone(),
            Some(budget),
            cad.as_mut(),
        ) {
            Ok(r) => r,
            Err(e) => {
                history.push(json!({"round":i+1,"builder_fault":e}));
                unknown_usage = true;
                stop = "builder_unavailable";
                break;
            }
        };
        if i == 0 {
            if let Some(c) = cad.as_ref() {
                o.refs = c.images.clone();
                if !o.refs.is_empty() {
                    o.common.push("--allow-local-reference-image-vision".into());
                    for (path, pin) in &o.refs {
                        o.common.extend([
                            "--local-reference-image".into(),
                            path.as_os_str().into(),
                            pin.into(),
                        ]);
                    }
                }
            }
        }
        let receipt_pin = persist(&dir.join("receipt.json"), &result)?;
        if i == 0 {
            initial_receipt = Some(receipt_pin.clone());
        }
        let builder_complete = result["token_usage_complete"] == true
            || usage(&result) == Some(0)
                && result["provider_boundary_attempts"].as_u64() == Some(0);
        let builder_stop = charge(&mut used, o.total, usage(&result), builder_complete);
        unknown_usage |= builder_stop == Some("usage_unknown");
        let mut stage = json!({"round":i+1,"builder_receipt":dir.join("receipt.json"),"builder_receipt_sha256":receipt_pin,"builder_reported_tokens":usage(&result),"builder_elapsed_ms":stage_start.elapsed().as_millis(),"builder_boundary_attempts":result["provider_boundary_attempts"],"builder_actual_remote_model_calls":result["actual_remote_model_calls"],"builder_mode":result["mode"]});
        match native(&result, &dir, latest.as_ref()) {
            Ok(Some(n)) => {
                latest = Some(n);
                if i > 0 {
                    previous.push(dir.join("native"));
                }
                stage["native"] = overview(latest.as_ref().unwrap());
            }
            Ok(None) => {
                history.push(stage);
                stop = builder_stop.unwrap_or("builder_no_verified_progress");
                break;
            }
            Err(e) => {
                stage["fault"] = json!(e);
                history.push(stage);
                stop = "native_lineage_unverified";
                break;
            }
        }
        if let Some(s) = builder_stop.or_else(|| available(&watch, deadline, used, o.total)) {
            history.push(stage);
            stop = s;
            break;
        }
        if i == 0 {
            // Use the actual continuation reader, not a duplicate geometric
            // recipe check. Legitimate analytic, family, support or nested
            // drafts remain deliverable; do not spend on automatic review for
            // something this grouped local-edit carrier cannot continue.
            let leaf = &result["native_draft"];
            let eligible = (|| -> Result<()> {
                if leaf["schema"] != "tomoai.agent-isolated-draft/1"
                    || leaf["binding"]["tool"] != "component_layout"
                {
                    return Err(invalid(
                        "verified initial recipe does not support grouped local revision",
                    ));
                }
                let controls = crate::reference_runner::component_split::inspect_chain(
                    &dir.join("native"),
                    &[],
                )?;
                if !controls["grouped_member_controls"]
                    .as_array()
                    .is_some_and(|r| !r.is_empty())
                {
                    return Err(invalid("no supported current grouped member controls"));
                }
                Ok(())
            })();
            if let Err(e) = eligible {
                stage["local_revision_supported"] = json!(false);
                stage["local_revision_fault"] = json!(e);
                history.push(stage);
                stop = "local_revision_unsupported";
                break;
            }
            stage["local_revision_supported"] = json!(true);
        }
        let n = latest.as_ref().unwrap();
        let Some((png, png_sha, preview_receipt, preview_receipt_sha)) = n.preview.as_ref() else {
            history.push(stage);
            stop = "native_preview_unavailable";
            break;
        };
        if o.total - used < 1024 {
            history.push(stage);
            stop = "token_budget";
            break;
        }
        let timeout = timeout
            .min(
                if matches!(
                    o.supervisor.provider,
                    CompatibleProvider::OpenCode | CompatibleProvider::OpenCodeGo
                ) && o.supervisor.model == "deepseek-v4.1-flash"
                {
                    1800
                } else {
                    480
                },
            )
            .min(
                deadline
                    .saturating_duration_since(Instant::now())
                    .as_secs()
                    .max(1),
            );
        let config_result = CompatibleConfig::from_selected_env(
            o.supervisor.provider,
            &o.supervisor.model,
            timeout,
        )
        .and_then(|c| c.with_max_task_tokens(o.total - used));
        let mut config = match config_result {
            Ok(c) => c,
            Err(e) => {
                stage["supervisor_fault"] = json!(e);
                history.push(stage);
                stop = "supervisor_unavailable";
                break;
            }
        };
        let setup = (|| -> Result<_> {
            if let Some(m) = o.supervisor.expected.as_deref() {
                config = config.with_expected_model(m)?;
            }
            if let Some(limit) = o.output_tokens {
                config = config.with_max_output_tokens(limit.min(o.total - used))?;
            }
            if p.non_streaming {
                config = config.with_non_streaming();
            }
            let vision = if let Some(doc) = o.supervisor.documentation.as_deref() {
                Some(DocumentedVisionCapability::review(
                    &config,
                    1,
                    doc,
                    |provider, model, d| {
                        provider == o.supervisor.provider.name()
                            && model == o.supervisor.model
                            && d == doc
                    },
                )?)
            } else {
                None
            };
            let supervisor =
                CompatibleHost::new(config, p.curl, p.curl_pin, true, watch.token.clone())?;
            Ok((supervisor, vision))
        })();
        let (mut supervisor, vision) = match setup {
            Ok(v) => v,
            Err(e) => {
                stage["supervisor_fault"] = json!(e);
                history.push(stage);
                stop = "supervisor_unavailable";
                break;
            }
        };
        let candidate = SupervisorCandidate {
            checkpoint: n.cp.clone(),
            checkpoint_sha256: n.sha.clone(),
            preview: png.clone(),
            preview_sha256: png_sha.clone(),
            preview_receipt: preview_receipt.clone(),
            preview_receipt_sha256: preview_receipt_sha.clone(),
            document_summary: json!({"revision":n.rev,"occurrence_count":n.count,"native_verified_isolated_document":true,"architectural_intent_ledger":n.intent_ledger.as_ref().map(|v|crate::architectural_intent::review_summary(v,n.intent_revision==n.rev)),"cad_source":cad.as_ref().map(|c|json!({"source_sha256":c.context["source_sha256"],"source_units":c.context["source_units"],"resolved_units":c.context["resolved_units"],"source_bounds_xy":c.context["source_bounds_xy"],"images":c.context["images"],"measurement_verified":false,"source_drawing_complete":false}))}),
        };
        if let Some(s) = available(&watch, deadline, used, o.total) {
            history.push(stage);
            stop = s;
            break;
        }
        if cad.as_ref().is_some_and(|c| {
            file_pin(&c.drawing, 8 * 1024 * 1024).ok().as_deref() != Some(c.pin.as_str())
        }) {
            history.push(stage);
            stop = "cad_source_changed";
            break;
        }
        let stage_start = Instant::now();
        eprintln!("dual-agent round {}: independent review", i + 1);
        let review =
            match supervisor.supervise_once(goal, &o.refs, &candidate, true, vision.as_ref()) {
                Ok(r) => r,
                Err(e) => {
                    stage["supervisor_fault"] = json!(e);
                    history.push(stage);
                    unknown_usage = true;
                    stop = "supervisor_unavailable";
                    break;
                }
            };
        let review_value =
            serde_json::to_value(&review).map_err(|_| invalid("supervisor review encoding"))?;
        let review_pin = persist(&dir.join("supervisor.json"), &review_value)?;
        let review_tokens =
            review_value["provider_receipt"]["reported_usage"]["total_tokens"].as_u64();
        let review_complete = review_value["provider_receipt"]["usage_complete"] == true;
        let review_stop = charge(&mut used, o.total, review_tokens, review_complete);
        unknown_usage |= review_stop == Some("usage_unknown");
        stage["supervisor_receipt"] = json!(dir.join("supervisor.json"));
        stage["supervisor_receipt_sha256"] = json!(review_pin);
        stage["supervisor_decision"] = review_value["decision"].clone();
        stage["supervisor_mode"] = review_value["mode"].clone();
        stage["supervisor_boundary_attempts"] =
            json!(u64::from(review_value["provider_receipt"].is_object()));
        stage["supervisor_actual_remote_model_calls"] =
            review_value["provider_receipt"]["actual_remote_model_calls"].clone();
        stage["supervisor_elapsed_ms"] = json!(stage_start.elapsed().as_millis());
        last_review = json!({"decision":review_value["decision"],"deviations":review_value["deviations"],"local_corrections":review_value["local_corrections"],"user_question":review_value["user_question"]});
        stage["supervisor_reported_tokens"] = json!(review_tokens);
        history.push(stage);
        if review_value["state"] != "reviewed" {
            stop = "supervisor_unavailable";
            break;
        }
        match review_value["decision"].as_str() {
            Some("accept") => {
                stop = "supervisor_accepted";
                break;
            }
            Some("needs_user") => {
                stop = "needs_user";
                break;
            }
            Some("revise") => {
                if let Some(s) = review_stop.or_else(|| available(&watch, deadline, used, o.total))
                {
                    stop = s;
                    break;
                }
                let feedback = review_value["local_corrections"].clone();
                if last_feedback
                    .as_ref()
                    .is_some_and(|(p, f)| p == png_sha && *f == feedback)
                {
                    stop = "no_visual_progress";
                    break;
                }
                last_feedback = Some((png_sha.clone(), feedback));
                if i + 1 == o.rounds {
                    stop = "round_limit";
                    break;
                }
                match correction(goal, &review) {
                    Ok(s) => prompt = s,
                    Err(_) => {
                        stop = "feedback_needs_user";
                        break;
                    }
                }
            }
            _ => {
                stop = "supervisor_unavailable";
                break;
            }
        }
    }
    let result = json!({"schema":"tomoai.compatible-dual-run/1","state":stop,
        "latest_verified_native":latest.as_ref().map(overview),
        "supervisor_accepted":stop=="supervisor_accepted","last_supervisor_review":last_review,
        "actual_geometry_generated":latest.is_some(),
        "stage_receipts":history,"reported_tokens":used,"token_usage_complete":!unknown_usage,
        "total_token_budget":o.total,"time_budget_seconds":o.seconds,"elapsed_ms":started.elapsed().as_millis(),
        "max_rounds":o.rounds,"supervisor_provider":o.supervisor.provider.name(),"supervisor_model":o.supervisor.model,"automatic_replay_authorized":false,"project_write_authorized":false,
        "cad_source_observation":cad.as_ref().map(|c|&c.context),"scope":"isolated native concept; independent model review is advisory, not measured likeness"});
    persist(&o.root.join("complete.json"), &result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_budget_refuses_unknown_or_exhausted_usage() {
        let mut n = 20;
        assert_eq!(charge(&mut n, 100, Some(40), true), None);
        assert_eq!(n, 60);
        assert_eq!(charge(&mut n, 100, None, false), Some("usage_unknown"));
        assert_eq!(n, 60);
        assert_eq!(charge(&mut n, 100, Some(40), true), Some("token_budget"));
    }
}
