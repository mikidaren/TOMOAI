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

#[derive(Clone)]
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

#[derive(Clone)]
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
#[derive(Clone)]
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
    if file_pin(
        &cp,
        crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
    )? != sha
        || old.is_some_and(|p| rev <= p.rev || sha == p.sha)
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
    run_dual_inner(options(args)?, raw, None, None)
}
pub(crate) fn run_dual_with_dwg(
    args: &[OsString],
    raw: &[u8],
    drawing: PathBuf,
    pin: String,
    units: Option<String>,
    resume_contract: Value,
    resume: Option<crate::source_schedule_resume::SourceScheduleResume>,
    floor_resume: Option<crate::professional_floor_resume::ProfessionalFloorResume>,
) -> Result<Value> {
    run_progressive_dwg(
        options(args)?,
        raw,
        drawing,
        pin,
        units,
        resume_contract,
        resume,
        floor_resume,
    )
}
use crate::reference_runner::progressive_floor::{stage_current_floor, FloorHead, FloorScope};
#[derive(Clone)]
struct FloorProgress {
    root: PathBuf,
    sequence: usize,
    planned: Value,
    current: Value,
    accepted: Vec<Value>,
    subject: Option<String>,
    preview: Option<(PathBuf, String, String, u64)>,
}
impl FloorProgress {
    fn emit(&mut self, phase: &str, review: Option<&str>, completed: bool) -> Result<()> {
        self.sequence += 1;
        let preview = self.preview.as_ref().and_then(|(p, pin, level, revision)| {
            let leaf = p
                .strip_prefix(self.root.parent()?)
                .ok()?
                .to_str()?
                .replace('\\', "/");
            Some((leaf, pin, level, revision))
        });
        persist(
            &self
                .root
                .join("progress")
                .join(format!("floor-status-{:06}.json", self.sequence)),
            &json!({"schema":"tomoai.progressive-floor-progress/1","phase":phase,"sequence":self.sequence,"subject":self.subject,"planned_levels":self.planned,"current_level":self.current,"accepted_floors":self.accepted,"current_review":review,"preview_leaf":preview.as_ref().map(|p|&p.0),"preview_sha256":preview.as_ref().map(|p|p.1),"preview_level_id":preview.as_ref().map(|p|p.2),"preview_revision":preview.as_ref().map(|p|p.3),"completed":completed,"project_write_authorized":false}),
        )?;
        Ok(())
    }
}
struct FloorRound {
    scope: FloorScope,
    previous: Option<FloorHead>,
    pending_levels: Value,
    stage: Option<FloorHead>,
    progress: FloorProgress,
}
/// Professional DWG always determines the subject/schedule from actual source
/// evidence first, even for a terse request such as "model this". No keyword
/// guess or whole-building fallback for unresolved architecture.
fn run_progressive_dwg(
    mut o: Options,
    raw: &[u8],
    drawing: PathBuf,
    pin: String,
    units: Option<String>,
    resume_contract: Value,
    resume: Option<crate::source_schedule_resume::SourceScheduleResume>,
    floor_resume: Option<crate::professional_floor_resume::ProfessionalFloorResume>,
) -> Result<Value> {
    if !o.refs.is_empty() {
        return Err(invalid("professional DWG source-only scope"));
    }
    // Preserve an explicit caller cap. Rich local CAD/tool schemas actually
    // exceeded the former 64KiB default before any model request.
    if o.context.is_none() {
        o.context = Some(crate::agent_loop::MAX_PROVIDER_FRAME_BYTES);
    }
    let prior_tokens = floor_resume
        .as_ref()
        .map(|r| r.consumed)
        .unwrap_or_else(|| resume.as_ref().map_or(0, |r| r.consumed_tokens));
    let prior_elapsed_ms = floor_resume
        .as_ref()
        .map(|r| r.elapsed_ms)
        .unwrap_or_else(|| resume.as_ref().map_or(0, |r| r.elapsed_ms));
    let prior_seconds = prior_elapsed_ms.saturating_add(999) / 1000;
    let segment_seconds = o.seconds.saturating_sub(prior_seconds);
    if prior_tokens >= o.total || segment_seconds == 0 {
        return Err(invalid("continued task budget exhausted"));
    }
    let prior_stage=resume.as_ref().map(|r|json!({"stage":"prior_completed_level_schedule","carried_prior_source_segment":true,"builder_receipt_sha256":r.prior_schedule_sha256,"builder_reported_tokens":r.consumed_tokens,"builder_boundary_attempts":r.prior_provider_attempts,"builder_actual_remote_model_calls":r.prior_remote_calls,"builder_mode":r.prior_mode,"builder_elapsed_ms":r.elapsed_ms,"native_geometry_generated":false}));
    let continuation=resume.as_ref().map(|r|json!({"schema":"tomoai.source-schedule-continued-segment/1","prior_complete_sha256":r.prior_complete_sha256,"prior_schedule_sha256":r.prior_schedule_sha256,"prior_contract_sha256":r.prior_contract_sha256,"prior_reported_tokens":prior_tokens,"prior_elapsed_ms":prior_elapsed_ms,"prior_provider_attempts":r.prior_provider_attempts,"remaining_tokens_at_start":o.total-prior_tokens,"remaining_time_seconds_at_start":segment_seconds,"automatic_replay_authorized":false}));
    let floor_continuation=floor_resume.as_ref().map(|r|json!({"schema":"tomoai.professional-floor-continued-segment/1","prior_complete_sha256":r.request.prior_complete_sha256,"prior_schedule_sha256":r.request.prior_schedule_sha256,"paused_head_sha256":r.request.paused_head_sha256,"accepted_checkpoint_sha256":r.head.sha,"next_level_index":r.next_level,"prior_reported_tokens":prior_tokens,"prior_elapsed_ms":prior_elapsed_ms,"remaining_tokens_at_start":o.total-prior_tokens,"remaining_time_seconds_at_start":segment_seconds,"remaining_rounds_at_start":r.rounds_left,"known_failure":r.known_failure,"prior_provider_attempts":r.complete["stage_receipts"].as_array().into_iter().flatten().map(|s|s["builder_boundary_attempts"].as_u64().unwrap_or(0)+s["supervisor_boundary_attempts"].as_u64().unwrap_or(0)).sum::<u64>(),"automatic_replay_authorized":false}));
    let mut paused_head_pin: Option<String> = None;
    let mut recovery_head_pin: Option<String> = None;
    let mut known_floor_failure = Value::Null;
    let mut last_accepted_snapshot: Option<Value> = None;
    fs::create_dir(&o.root).map_err(|_| invalid("fresh progressive output required"))?;
    fs::create_dir(o.root.join("progress")).map_err(|_| invalid("progress directory"))?;
    let mut progress = FloorProgress {
        root: o.root.clone(),
        sequence: 0,
        planned: json!([]),
        current: Value::Null,
        accepted: vec![],
        subject: None,
        preview: None,
    };
    progress.emit("level_schedule", None, false)?;
    let start = Instant::now();
    let deadline = start + Duration::from_secs(segment_seconds);
    let watch = Watch::new(deadline, o.cancel.clone());
    let contract_pin = persist(&o.root.join("resume-contract.json"), &resume_contract)?;
    persist(
        &o.root.join("started.json"),
        &json!({"schema":"tomoai.progressive-dwg-started/1","original_prompt_sha256":hash(raw),"source_sha256":pin,"max_rounds":o.rounds,"total_token_budget":o.total,"time_budget_seconds":o.seconds,"resume_contract_sha256":contract_pin,"source_continuation":continuation,"floor_continuation":floor_continuation,"project_write_authorized":false}),
    )?;
    let schedule_dir = floor_resume
        .as_ref()
        .map(|r| r.prior_root.join("professional/schedule"))
        .unwrap_or_else(|| o.root.join("schedule"));
    let scheduled = if let Some(r) = floor_resume.as_ref() {
        r.scheduled.clone()
    } else {
        fs::create_dir(&schedule_dir).map_err(|_| invalid("fresh schedule directory"))?;
        let mut source = DualCadSource {
            drawing: drawing.clone(),
            pin: pin.clone(),
            units: units.clone(),
            images: Vec::new(),
            context: Value::Null,
            schedule_only: true,
            reference_set: None,
            schedule_resume: resume,
            registration_only: false,
            floor_scope: None,
            overview_cache: None,
            cache_receipt: None,
        };
        let args = build_args(&o, &schedule_dir, None, &[], None);
        run_controlled_with_cad(
            &args,
            raw,
            watch.token.clone(),
            Some(DualBudget {
                total: o.total - prior_tokens,
                output: o.output_tokens,
                context: o.context,
                wall_seconds: segment_seconds,
            }),
            Some(&mut source),
        )?
    };
    let schedule_path = o.root.join("schedule.json");
    let schedule_pin = persist(&schedule_path, &scheduled)?;
    let provider = &scheduled["provider_report"];
    let mut used = prior_tokens;
    let preflight_stop = if floor_resume.is_some() {
        None
    } else {
        charge(
            &mut used,
            o.total,
            usage(provider),
            provider["token_usage_complete"] == true
                || usage(provider) == Some(0) && provider["provider_boundary_attempts"] == 0,
        )
    };
    let mut unknown = preflight_stop == Some("usage_unknown");
    let mut receipts = vec![
        json!({"stage":"level_schedule","builder_receipt":schedule_path,"builder_receipt_sha256":schedule_pin,"builder_reported_tokens":usage(provider),"builder_boundary_attempts":provider["provider_boundary_attempts"],"builder_actual_remote_model_calls":provider["actual_remote_model_calls"],"builder_mode":provider["mode"],"builder_elapsed_ms":start.elapsed().as_millis(),"native_geometry_generated":false}),
    ];
    if let Some(prior) = prior_stage {
        receipts.insert(0, prior);
    }
    if let Some(r) = floor_resume.as_ref() {
        receipts = r.complete["stage_receipts"]
            .as_array()
            .cloned()
            .ok_or_else(|| invalid("carried floor receipt rows"))?;
    }

    let schedule = &scheduled["level_schedule"];
    let reference_set = scheduled["source_observation"]["reference_set"]["manifest_sha256"]
        .as_str()
        .filter(|_| {
            schedule_dir
                .join("cad-source/reference-set/reference-set.json")
                .is_file()
        })
        .map(|pin| {
            (
                schedule_dir.join("cad-source/reference-set"),
                pin.to_owned(),
            )
        });
    let bound_reference_set = reference_set.as_ref().and_then(|(root, sha)| {
        resume_contract["native_sha256"]
            .as_str()
            .and_then(|native| {
                crate::cad_reference_set_reader::BoundReferenceSet::load(root, sha, &pin, native)
                    .ok()
            })
    });
    if floor_resume.is_some()
        && scheduled["source_observation"]["reference_set"]["manifest_sha256"].is_string()
        && bound_reference_set.is_none()
    {
        return Err(invalid(
            "paused source reference set changed before continuation",
        ));
    }
    let cached_source = (|| -> Result<(Vec<(PathBuf, String)>, (PathBuf, String), Value)> {
        let source_root =
            fs::canonicalize(&schedule_dir).map_err(|_| invalid("actual schedule directory"))?;
        let retained = |row: &Value, cap: u64| -> Result<(PathBuf, String)> {
            let p = PathBuf::from(
                row["path"]
                    .as_str()
                    .ok_or_else(|| invalid("retained source artifact path"))?,
            );
            let pin = row["sha256"]
                .as_str()
                .ok_or_else(|| invalid("retained source artifact pin"))?
                .to_owned();
            let canonical =
                fs::canonicalize(&p).map_err(|_| invalid("retained source artifact absent"))?;
            if !canonical.starts_with(&source_root) || file_pin(&p, cap)? != pin {
                return Err(invalid("retained source artifact differs"));
            }
            Ok((p, pin))
        };
        let images = scheduled["local_source_images"]
            .as_array()
            .ok_or_else(|| invalid("retained source images absent"))?
            .iter()
            .map(|r| retained(r, 4 * 1024 * 1024))
            .collect::<Result<Vec<_>>>()?;
        let overview = retained(&scheduled["local_overview_receipt"], 8 * 1024 * 1024)?;
        let context = scheduled["source_observation"].clone();
        if context["source_sha256"] != pin || images.is_empty() {
            return Err(invalid("retained source context differs"));
        }
        Ok((images, overview, context))
    })();
    progress.subject = schedule["subject"].as_str().map(str::to_owned);
    let mut stop = preflight_stop
        .or_else(|| available(&watch, deadline, used, o.total))
        .unwrap_or("schedule_not_ready");
    let mut accepted = floor_resume
        .as_ref()
        .and_then(|r| {
            r.complete["progressive_floor_workflow"]["accepted_floors"]
                .as_array()
                .cloned()
        })
        .unwrap_or_default();
    let mut registration_revisions = floor_resume
        .as_ref()
        .and_then(|r| {
            r.complete["progressive_floor_workflow"]["registration_revisions"]
                .as_array()
                .cloned()
        })
        .unwrap_or_default();
    let start_level = floor_resume.as_ref().map_or(0, |r| r.next_level);
    let remaining_rounds = floor_resume.as_ref().map_or(o.rounds, |r| r.rounds_left);
    let mut latest = floor_resume.as_ref().map_or(Value::Null, |r| {
        r.complete["latest_verified_native"].clone()
    });
    let mut last_review = floor_resume.as_ref().map_or(Value::Null, |r| {
        r.complete["last_supervisor_review"].clone()
    });
    let recovered_failure = floor_resume.as_ref().and_then(|r| r.known_failure.clone());
    let mut head: Option<FloorHead> = floor_resume.map(|r| r.head);
    progress.accepted = accepted.clone();
    let mut component_accepted = false;
    if preflight_stop.is_none()
        && available(&watch, deadline, used, o.total).is_none()
        && schedule["source_sha256"] == pin
    {
        if schedule["non_building_fallback_eligible"] == true {
            progress.emit("component_review", None, false)?;
            // An actual source-bound non-building component keeps the old,
            // proven local-edit review path; never infer this from prompt text.
            let mut sub = o.clone();
            sub.root = o.root.join("component-workflow");
            sub.total = o.total - used;
            sub.seconds = deadline
                .saturating_duration_since(Instant::now())
                .as_secs()
                .max(1);
            let (images, overview, context) = cached_source.as_ref().map_err(Clone::clone)?;
            let cad = DualCadSource {
                drawing: drawing.clone(),
                pin: pin.clone(),
                units: units.clone(),
                images: images.clone(),
                context: context.clone(),
                schedule_only: false,
                reference_set: reference_set.clone(),
                schedule_resume: None,
                registration_only: false,
                floor_scope: None,
                overview_cache: Some(overview.clone()),
                cache_receipt: None,
            };
            let report = run_dual_inner(sub, raw, Some(cad), None)?;
            used = used.saturating_add(report["reported_tokens"].as_u64().unwrap_or(0));
            unknown |= report["token_usage_complete"] != true;
            receipts.extend(
                report["stage_receipts"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            );
            latest = report["latest_verified_native"].clone();
            last_review = report["last_supervisor_review"].clone();
            component_accepted = report["supervisor_accepted"] == true;
            stop = if component_accepted {
                "supervisor_accepted"
            } else {
                "component_review_incomplete"
            };
        } else if schedule["ready_for_progressive_floor_stages"] == true
            || schedule["concept_execution_ready"] == true
        {
            let mut levels = schedule["levels"]
                .as_array()
                .cloned()
                .ok_or_else(|| invalid("reviewed levels absent"))?;
            levels.sort_by_key(|v| v["elevation_mm"].as_i64());
            let all_unique = levels
                .windows(2)
                .all(|w| w[0]["elevation_mm"].as_i64() < w[1]["elevation_mm"].as_i64());
            if !all_unique {
                return Err(invalid("registered level elevations must be distinct"));
            }
            progress.planned=json!(levels.iter().map(|l|json!({"level_id":l["level_id"],"elevation_mm":l["elevation_mm"],"group":l["group_binding"]["group"],"anchor_id":l["registration"]["anchor_id"],"world_anchor_xy_mm":l["registration"]["world_anchor_xy_mm"],"plan_sheet_id":l["plan_reference"]["sheet_id"],"plan_identity_bound":l["plan_reference"]["identity_bound"],"source_anchor_xy":l["registration"]["source_anchor_xy"],"source_anchor_matched":l["registration"]["native_source_point_matched"],"source_confirmation_required":l["source_confirmation_required"]})).collect::<Vec<_>>());
            progress.emit("anchor_registration", None, false)?;
            let mut rounds_left = remaining_rounds;
            for (i, level) in levels.iter().enumerate().skip(start_level) {
                if let Some(s) = available(&watch, deadline, used, o.total) {
                    stop = s;
                    break;
                }
                if rounds_left == 0 {
                    stop = "round_limit";
                    break;
                }
                if file_pin(&drawing, 8 * 1024 * 1024)? != pin {
                    stop = "cad_source_changed";
                    break;
                }
                let label = |v: &Value| {
                    v.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| invalid("registered floor key"))
                };
                let scope = FloorScope {
                    level_id: label(&level["level_id"])?,
                    group: label(&level["group_binding"]["group"])?,
                    elevation_mm: level["elevation_mm"]
                        .as_i64()
                        .ok_or_else(|| invalid("registered elevation"))?,
                    next_elevation_mm: levels.get(i + 1).and_then(|l| l["elevation_mm"].as_i64()),
                    anchor_id: label(&level["registration"]["anchor_id"])?,
                    world_anchor_xy_mm: serde_json::from_value(
                        level["registration"]["world_anchor_xy_mm"].clone(),
                    )
                    .map_err(|_| invalid("registered anchor"))?,
                };
                let mut stage_context = json!({"source_sha256":pin,"coordinate_mode":"floor_local_mm","execution_basis":level["execution_basis"],"reuse_catalog":head.as_ref().map(|h|h.reuse_catalog()).unwrap_or_else(||json!([])),"level_id":scope.level_id,"group":scope.group,"other_floor_group_keys":levels.iter().enumerate().filter(|(index,_)|*index!=i).map(|(_,l)|l["group_binding"]["group"].clone()).collect::<Vec<_>>(),"elevation_mm":scope.elevation_mm,"registration":level["registration"],"plan_reference":level["plan_reference"],"elevation_references":level["elevation_references"],"previous_stage_summary":{"accepted_groups":accepted,"native_occurrences":head.as_ref().map(|h|h.count),"last_level_id":i.checked_sub(1).map(|n|&levels[n]["level_id"]),"last_plan_reference":i.checked_sub(1).map(|n|&levels[n]["plan_reference"])},"native_namespace_instruction":"Return floor-local integer millimetre instance origins, Z=0; host registers to the common anchor/elevation. Use unique occurrence keys. Local semantic group labels are retained as receipt metadata and assigned to this host floor Group; never explicitly assign another actual scheduled floor Group. Reuse earlier exact Block definitions only by offered explicit UUID; otherwise unique building/prototype keys. Do not model pending floors."});
                if i == start_level {
                    if let Some(failure) = &recovered_failure {
                        stage_context["known_previous_geometry_rejection"] = failure.clone();
                    }
                }
                let pending=json!(levels.iter().skip(i+1).map(|l|json!({"level_id":l["level_id"],"elevation_mm":l["elevation_mm"],"group":l["group_binding"]["group"]})).collect::<Vec<_>>());
                progress.current = json!({"index":i+1,"total":levels.len(),"level_id":scope.level_id,"group":scope.group,"elevation_mm":scope.elevation_mm,"anchor_id":scope.anchor_id,"world_anchor_xy_mm":scope.world_anchor_xy_mm});
                let carried_registration = if i == start_level && recovered_failure.is_some() {
                    registration_revisions
                        .iter()
                        .find(|r| {
                            r["level_id"] == scope.level_id
                                && r["original_registration"] == stage_context["registration"]
                                && r["prior_checkpoint_sha256"]
                                    == json!(head.as_ref().map(|h| h.sha.clone()))
                        })
                        .cloned()
                } else {
                    None
                };
                if let Some(correction) = carried_registration {
                    if correction["state"] == "revised_nominal" {
                        stage_context["registration"] = correction["registration"].clone();
                    } else if correction["state"] == "conflict_unresolved" {
                        stage_context["execution_basis"] = json!("adjustable_assumption");
                        stage_context["registration"]["direction_review_required"] = json!(true);
                        stage_context["registration"]["effective_basis"] =
                            json!("adjustable_assumption");
                    } else {
                        return Err(invalid("retained registration revision state"));
                    }
                    stage_context["registration_revision_sha256"] =
                        correction["receipt_sha256"].clone();
                } else if stage_context["registration"]["direction_advisory"]["state"]
                    == "nominal_direction_conflict"
                {
                    // Same-source two-point conflict is corrected before writing
                    // this floor. Unknown direction is never a forced extra turn.
                    progress.emit("anchor_registration", Some("revise"), false)?;
                    let correction_dir = o.root.join(format!("floor-{:02}-registration", i + 1));
                    fs::create_dir(&correction_dir)
                        .map_err(|_| invalid("fresh registration correction directory"))?;
                    let old_sha = head.as_ref().map(|h| h.sha.clone());
                    if let Some(h) = head.as_ref() {
                        if file_pin(
                            &h.checkpoint,
                            crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
                        )? != h.sha
                        {
                            return Err(invalid("previous floor changed"));
                        }
                    }
                    let mut cad = DualCadSource {
                        drawing: drawing.clone(),
                        pin: pin.clone(),
                        units: units.clone(),
                        images: Vec::new(),
                        context: Value::Null,
                        schedule_only: false,
                        reference_set: reference_set.clone(),
                        schedule_resume: None,
                        registration_only: true,
                        floor_scope: Some(stage_context.clone()),
                        overview_cache: None,
                        cache_receipt: None,
                    };
                    let a = build_args(&o, &correction_dir, None, &[], None);
                    let started = Instant::now();
                    let correction = match run_controlled_with_cad(
                        &a,
                        raw,
                        watch.token.clone(),
                        Some(DualBudget {
                            total: o.total - used,
                            output: o.output_tokens,
                            context: o.context,
                            wall_seconds: deadline
                                .saturating_duration_since(Instant::now())
                                .as_secs()
                                .max(1),
                        }),
                        Some(&mut cad),
                    ) {
                        Ok(r) => r,
                        Err(e) => {
                            receipts.push(json!({"stage":"floor_registration_revision","level_id":scope.level_id,"builder_fault":e}));
                            unknown = true;
                            stop = "floor_registration_unresolved";
                            break;
                        }
                    };
                    let receipt_path = correction_dir.join("registration-revision.json");
                    let receipt_pin = persist(&receipt_path, &correction)?;
                    let usage_stop = charge(
                        &mut used,
                        o.total,
                        usage(&correction),
                        correction["token_usage_complete"] == true,
                    );
                    unknown |= usage_stop == Some("usage_unknown");
                    receipts.push(json!({"stage":"floor_registration_revision","level_id":scope.level_id,"builder_receipt":receipt_path,"builder_receipt_sha256":receipt_pin,"builder_reported_tokens":usage(&correction),"builder_boundary_attempts":correction["provider_boundary_attempts"],"builder_actual_remote_model_calls":correction["actual_remote_model_calls"],"builder_mode":correction["mode"],"builder_elapsed_ms":started.elapsed().as_millis(),"native_geometry_generated":false}));
                    registration_revisions.push(json!({"level_id":scope.level_id,"receipt_sha256":receipt_pin,"state":correction["state"],"original_registration":correction["original_registration"],"registration":correction["registration"],"prior_checkpoint_sha256":old_sha,"native_geometry_generated":false}));
                    if file_pin(&drawing, 8 * 1024 * 1024)? != pin {
                        stop = "cad_source_changed";
                        break;
                    }
                    if let Some(h) = head.as_ref() {
                        if file_pin(
                            &h.checkpoint,
                            crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
                        )? != h.sha
                        {
                            return Err(invalid("previous floor changed during source correction"));
                        }
                    }
                    if let Some(s) =
                        usage_stop.or_else(|| available(&watch, deadline, used, o.total))
                    {
                        stop = s;
                        break;
                    }
                    if !matches!(
                        correction["state"].as_str(),
                        Some("revised_nominal" | "conflict_unresolved")
                    ) || correction["source_sha256"] != pin
                        || correction["level_id"] != scope.level_id
                        || correction["original_registration"] != stage_context["registration"]
                        || correction["actual_geometry_generated"] != false
                        || correction["project_write_authorized"] != false
                    {
                        stop = "floor_registration_unresolved";
                        break;
                    }
                    if correction["state"] == "revised_nominal" {
                        stage_context["registration"] = correction["registration"].clone();
                    } else {
                        // Valid admitted source correction did not establish alignment.
                        // Continue the explicitly nominal floor concept and disclose the
                        // conflict to the independent reviewer; never claim it was solved.
                        stage_context["execution_basis"] = json!("adjustable_assumption");
                        stage_context["registration"]["direction_review_required"] = json!(true);
                        stage_context["registration"]["effective_basis"] =
                            json!("adjustable_assumption");
                    }
                    stage_context["registration_revision_sha256"] = json!(receipt_pin);
                }
                let effective_registration = stage_context["registration"].clone();
                let effective_execution_basis = stage_context["execution_basis"].clone();
                progress.emit("floor_building", None, false)?;
                let mut round = FloorRound {
                    scope,
                    previous: head.clone(),
                    pending_levels: pending,
                    stage: None,
                    progress: progress.clone(),
                };
                let mut sub = o.clone();
                sub.root = o.root.join(format!("floor-{:02}", i + 1));
                sub.total = o.total - used;
                sub.seconds = deadline
                    .saturating_duration_since(Instant::now())
                    .as_secs()
                    .max(1);
                sub.rounds = rounds_left;
                let (images, overview, context) = cached_source.as_ref().map_err(Clone::clone)?;
                let selected = crate::selected_cad_views::select_stage_views(
                    level,
                    &scheduled,
                    images,
                    context,
                    &schedule_dir,
                    bound_reference_set.as_ref(),
                )?;
                stage_context["selected_visual_scope"] =
                    selected.context["selected_visual_scope"].clone();
                let cad = DualCadSource {
                    drawing: drawing.clone(),
                    pin: pin.clone(),
                    units: units.clone(),
                    images: selected.images,
                    context: selected.context,
                    schedule_only: false,
                    reference_set: reference_set.clone(),
                    schedule_resume: None,
                    registration_only: false,
                    floor_scope: Some(stage_context),
                    overview_cache: Some(overview.clone()),
                    cache_receipt: None,
                };
                let report = run_dual_inner(sub, raw, Some(cad), Some(&mut round))?;
                progress = round.progress.clone();
                let stage_rows = report["stage_receipts"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                rounds_left = rounds_left.saturating_sub(stage_rows.len());
                receipts.extend(stage_rows);
                used = used.saturating_add(report["reported_tokens"].as_u64().unwrap_or(0));
                unknown |= report["token_usage_complete"] != true;
                last_review = report["last_supervisor_review"].clone();
                if report["supervisor_accepted"] != true || round.stage.is_none() {
                    stop = "floor_review_incomplete";
                    if start_level == 0
                        && continuation.is_none()
                        && !unknown
                        && rounds_left > 0
                        && available(&watch, deadline, used, o.total).is_none()
                        && report["latest_verified_native"].is_null()
                    {
                        if let (Some(snapshot), Some(last)) =
                            (&last_accepted_snapshot, receipts.last())
                        {
                            if let Some(failure) =
                                crate::professional_floor_resume::known_unbuilt_failure(
                                    o.root
                                        .parent()
                                        .ok_or_else(|| invalid("professional owner root"))?,
                                    last,
                                    &round.scope.level_id,
                                )
                                .ok()
                                .flatten()
                            {
                                known_floor_failure = failure.clone();
                                recovery_head_pin = persist(
                                    &o.root.join("recoverable-head.json"),
                                    &json!({"schema":"tomoai.professional-floor-recovery/1","head":snapshot,"known_failure":failure,"next_level_index":i,"rounds_left":rounds_left,"reported_tokens":used,"schedule_sha256":schedule_pin,"resume_contract_sha256":contract_pin}),
                                ).ok();
                            }
                        }
                    }
                    break;
                }
                let h = round.stage.take().unwrap();
                accepted.push(json!({"level_id":h.receipt["level_id"],"group":h.receipt["group"],"group_id":h.receipt["group_id"],"elevation_mm":h.receipt["elevation_mm"],"checkpoint_sha256":h.sha,"native_revision":h.revision,"floor_occurrences":h.receipt["floor_occurrences"],"native_occurrences":h.count,"registration_rotation_degrees":effective_registration["rotation_degrees"],"registration_direction_state":effective_registration["direction_advisory"]["state"],"registration_review_required":effective_registration["direction_review_required"],"execution_basis":effective_execution_basis,"reused_definition_ids":h.receipt["reused_definition_ids"],"wall_endpoint_junctions":h.receipt["wall_endpoint_junctions"],"room_enclosure_families":h.receipt["room_enclosure_families"],"room_parameter_revision":h.receipt["room_parameter_revision"],"derived_definition_variants":h.receipt["derived_definition_variants"],"cross_floor_definition_reuse_verified":h.receipt["cross_floor_definition_reuse_verified"],"cross_floor_reuse_before_scoped_revision_verified":h.receipt["cross_floor_reuse_before_scoped_revision_verified"],"scoped_revision":h.receipt["scoped_revision"]}));
                latest = report["latest_verified_native"].clone();
                progress.accepted = accepted.clone();
                progress.emit("floor_accepted", Some("accepted"), false)?;
                last_accepted_snapshot=(||->Result<Value>{
                    let accepted_stage=receipts.last().and_then(|r|r["builder_receipt"].as_str()).and_then(|p|Path::new(p).parent().map(|p|p.join("floor-accumulation"))).ok_or_else(||invalid("accepted floor stage absent"))?;
                    let snapshot=h.pause_snapshot(&accepted_stage)?;
                    persist(&o.root.join(format!("accepted-head-{:02}.json",i+1)),&json!({"schema":"tomoai.professional-accepted-boundary/1","head":snapshot,"next_level_index":i+1,"rounds_left":rounds_left,"reported_tokens":used,"schedule_sha256":schedule_pin,"resume_contract_sha256":contract_pin}))?;
                    Ok(snapshot)
                })().map_err(|e|{if let Some(last)=receipts.last_mut(){last["durable_head_fault"]=json!(e);}}).ok();
                head = Some(h);
                stop = if i + 1 == levels.len() {
                    "supervisor_accepted"
                } else {
                    "floor_workflow_partial"
                };
                if unknown {
                    stop = "usage_unknown";
                    break;
                }
                if i + 1 < levels.len()
                    && rounds_left > 0
                    && available(&watch, deadline, used, o.total).is_none()
                    && start_level == 0
                    && o.root
                        .parent()
                        .is_some_and(|p| p.join("pause-after-floor.request").is_file())
                {
                    let Some(snapshot) = last_accepted_snapshot.as_ref() else {
                        stop = "floor_workflow_paused_head_unavailable";
                        break;
                    };
                    paused_head_pin = persist(
                        &o.root.join("paused-head.json"),
                        &json!({"schema":"tomoai.professional-floor-pause/1","head":snapshot,"next_level_index":i+1,"rounds_left":rounds_left,"reported_tokens":used,"schedule_sha256":schedule_pin,"resume_contract_sha256":contract_pin}),
                    ).ok();
                    stop = if paused_head_pin.is_some() {
                        "floor_workflow_paused"
                    } else {
                        "floor_workflow_paused_head_unavailable"
                    };
                    break;
                }
            }
        }
    }
    let source_unchanged =
        file_pin(&drawing, 8 * 1024 * 1024).ok().as_deref() == Some(pin.as_str());
    if !source_unchanged {
        stop = "cad_source_changed";
    }
    let completed = stop == "supervisor_accepted";
    progress.emit(
        if completed {
            "complete"
        } else if stop == "floor_workflow_paused" {
            "paused"
        } else {
            "incomplete"
        },
        Some(if completed { "accepted" } else { "incomplete" }),
        completed,
    )?;
    let mut confirmation_notices=receipts.iter().filter(|r|r["cross_floor_conflict"].is_object()||r["cross_floor_repair_result"].is_object()||r["stair_family_regeneration"].is_object()).map(|r|json!({"conflict":r["cross_floor_conflict"],"source_context":r["source_conflict_context"],"local_change":if r["stair_family_regeneration"].is_object(){r["stair_family_regeneration"].clone()}else{r["cross_floor_repair_result"].clone()},"confirmation_required":true})).collect::<Vec<_>>();
    confirmation_notices.extend(receipts.iter().filter(|r|r["grouped_geometry_rejection"].is_object()||r["grouped_geometry_repair_result"].is_object()).map(|r|json!({"kind":"grouped_geometry_confirmation","classification":"evidence_insufficient","confirmation_required":true,"conflict":r["grouped_geometry_rejection"],"source_context":r["source_conflict_context"],"local_change":r["grouped_geometry_repair_result"],"notice":"A local revision conflicted with nominal material or protected voids. Review the retained concept and source evidence; no drawing or earlier accepted floor was changed."})));
    for floor in &accepted {
        if floor["room_parameter_revision"].is_object() {
            confirmation_notices.push(json!({"kind":"room_parameter_confirmation","level_id":floor["level_id"],"classification":"adjustable_assumption","confirmation_required":true,"local_change":floor["room_parameter_revision"],"notice":"Nominal room wall/entry parameters changed by native editing; net-space annotation preserved, physical drawing alignment and engineering clearance acceptance remain unverified."}));
        }
        if floor["derived_definition_variants"].is_object() {
            confirmation_notices.push(json!({"kind":"prior_floor_block_variant_confirmation","classification":"evidence_insufficient","confirmation_required":true,"level_id":floor["level_id"],"source_context":floor["derived_definition_variants"],"notice":"The model selected an existing accepted Block recipe and produced a new target-floor Block with explicit local edits. Shared source-plan similarity, physical axis registration and dimensions remain unverified; confirm before engineering use."}));
        }
    }
    let pending_source=schedule["levels"].as_array().into_iter().flatten().filter(|l|l["source_confirmation_required"]==true).map(|l|json!({"level_id":l["level_id"],"elevation_mm":l["elevation_mm"],"plan_sheet_id":l["plan_reference"]["sheet_id"],"plan_identity_bound":l["plan_reference"]["identity_bound"],"source_anchor_xy":l["registration"]["source_anchor_xy"],"source_anchor_matched":l["registration"]["native_source_point_matched"],"nominal_insertion_xy_mm":l["registration"]["world_anchor_xy_mm"],"source_scale_verified":l["registration"]["scale_verified"]})).collect::<Vec<_>>();
    if !pending_source.is_empty() {
        confirmation_notices.push(json!({"kind":"source_alignment_confirmation","classification":"evidence_insufficient","confirmation_required":true,"source_sha256":pin,"source_axis_evidence":schedule["source_axis_evidence"],"levels":pending_source,"notice":"Selected plan identities and nominal model insertion coordinates are not verified physical registration. Confirm unresolved source anchors, relative location, scale and elevations before engineering use."}));
    }
    let result = json!({"schema":"tomoai.compatible-dual-run/1","state":stop,"supervisor_accepted":completed,"last_supervisor_review":last_review,"latest_verified_native":latest,"actual_geometry_generated":latest.is_object(),"stage_receipts":receipts,"reported_tokens":used,"new_segment_reported_tokens":used.saturating_sub(prior_tokens),"token_usage_complete":!unknown,"total_token_budget":o.total,"time_budget_seconds":o.seconds,"elapsed_ms":u128::from(prior_elapsed_ms)+start.elapsed().as_millis(),"new_segment_elapsed_ms":start.elapsed().as_millis(),"resume_contract_sha256":contract_pin,"source_continuation":continuation,"floor_continuation":floor_continuation,"paused_head_sha256":paused_head_pin,"recovery_head_sha256":recovery_head_pin,"known_floor_failure":known_floor_failure,"max_rounds":o.rounds,"supervisor_provider":o.supervisor.provider.name(),"supervisor_model":o.supervisor.model,"automatic_replay_authorized":false,"project_write_authorized":false,"cad_source_observation":scheduled["source_observation"],"design_confirmation_notices":confirmation_notices,"progressive_floor_workflow":{"subject":schedule["subject"],"source_registration_ready":schedule["ready_for_progressive_floor_stages"],"concept_execution_ready":schedule["concept_execution_ready"],"schedule_stop":scheduled["schedule_stop"],"schedule_receipt_sha256":schedule_pin,"planned_levels":schedule["levels"],"accepted_floors":accepted,"registration_revisions":registration_revisions,"completed":completed&&!component_accepted,"source_unchanged":source_unchanged,"cross_floor_definition_reuse_verified":accepted.iter().any(|r|r["cross_floor_definition_reuse_verified"]==true),"cross_floor_reuse_before_scoped_revision_verified":accepted.iter().any(|r|r["cross_floor_reuse_before_scoped_revision_verified"]==true),"survey_verified":false},"scope":"isolated native concept; floor-by-floor source-bound review, not measured likeness"});
    persist(&o.root.join("complete.json"), &result)?;
    Ok(result)
}

fn run_dual_inner(
    mut o: Options,
    raw: &[u8],
    mut cad: Option<DualCadSource>,
    mut floor: Option<&mut FloorRound>,
) -> Result<Value> {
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
    let mut grouped_rejections = std::collections::BTreeSet::new();
    let mut last_review = Value::Null;
    let mut stop = "round_limit";
    let mut unknown_usage = false;
    let mut review_refs = o.refs.clone();
    let mut review_context = None::<Value>;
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
        let mut scoped_successor = None;
        let scoped_requested = i > 0
            && floor
                .as_ref()
                .and_then(|f| f.stage.as_ref())
                .is_some_and(FloorHead::needs_scoped_shared_revision);
        let result = if scoped_requested {
            // Reuse makes a second append of the isolated floor source wrong:
            // the earlier floor owns the same native definition. Stay on the
            // current provisional cumulative checkpoint, with host Group scope.
            let f = floor.as_ref().expect("current scoped floor");
            let h = f.stage.as_ref().expect("current provisional floor");
            let (root, group) = match h.scoped_shared_group() {
                Ok(v) => v,
                Err(e) => {
                    history.push(json!({"round":i+1,"scoped_revision_fault":e}));
                    stop = "feedback_needs_user";
                    break;
                }
            };
            let b = p.build.as_ref().ok_or_else(|| {
                invalid("current native scoped edit requires isolated build grant")
            })?;
            let run = (|| -> Result<_> {
                let mut config =
                    CompatibleConfig::from_selected_env(p.provider, &p.model, timeout)?
                        .with_max_task_tokens(rem)?
                        .with_task_time_budget_seconds(budget.wall_seconds)?
                        .with_stop_after_unreported_usage();
                if let Some(m) = p.expected_model.as_deref() {
                    config = config.with_expected_model(m)?;
                }
                if let Some(n) = o.output_tokens {
                    config = config.with_max_output_tokens(n.min(rem))?;
                }
                if let Some(n) = o.context {
                    config = config.with_max_context_bytes(n)?;
                }
                if p.non_streaming {
                    config = config.with_non_streaming();
                }
                let mut model = CompatibleHost::new(
                    config,
                    p.curl.clone(),
                    p.curl_pin.clone(),
                    p.allow_text,
                    watch.token.clone(),
                )?;
                model.run_scoped_box_action(&prompt,&h.checkpoint,&h.sha,&root,Some(&group),crate::reference_runner::component_split::scoped_box::EditScope::ThisFloorInstances,h.count,&b.native,&b.native_pin,&dir.join("floor-accumulation"),p.allow_text,true)
            })();
            match run {
                Ok(draft) => {
                    let mut receipt = draft.receipt.clone();
                    let provider_rows = receipt["provider_http_receipts"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    let reported = provider_rows
                        .iter()
                        .map(|r| r["reported_usage"]["total_tokens"].as_u64())
                        .collect::<Option<Vec<_>>>()
                        .map(|rows| rows.iter().sum::<u64>());
                    receipt["total_reported_tokens"] = json!(reported);
                    receipt["token_usage_complete"] = json!(
                        !provider_rows.is_empty()
                            && provider_rows.iter().all(|r| r["usage_complete"] == true)
                    );
                    receipt["provider_boundary_attempts"] = json!(provider_rows.len());
                    receipt["mode"] =
                        json!(if matches!(p.provider, CompatibleProvider::Local { .. }) {
                            "loopback_response"
                        } else {
                            "live_llm"
                        });
                    receipt["actual_remote_model_calls"] =
                        if matches!(p.provider, CompatibleProvider::Local { .. }) {
                            json!(0)
                        } else {
                            Value::Null
                        };
                    if draft.supervisor_candidate.is_some() {
                        match h.adopt_scoped_successor(&draft, &dir.join("floor-accumulation")) {
                            Ok(next) => scoped_successor = Some(next),
                            Err(e) => {
                                receipt["scoped_adoption_fault"] = json!(e);
                            }
                        }
                    }
                    receipt
                }
                Err(e) => {
                    history.push(json!({"round":i+1,"scoped_revision_fault":e}));
                    unknown_usage = true;
                    stop = "builder_unavailable";
                    break;
                }
            }
        } else {
            match run_controlled_with_cad(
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
            }
        };
        if i == 0 {
            if let Some(c) = cad.as_ref() {
                o.refs = c.images.clone();
                review_refs = o.refs.clone();
                let mut ctx = c.context.clone();
                crate::selected_cad_views::append_builder_review_visuals(
                    &mut review_refs,
                    &mut ctx,
                    &result,
                    &dir.join("cad-source"),
                );
                review_context = Some(ctx);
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
        if scoped_requested {
            if scoped_successor.is_none() {
                history.push(stage);
                stop = builder_stop.unwrap_or("feedback_needs_user");
                break;
            }
            stage["scoped_floor_revision"] = result["native_successor"].clone();
        } else {
            match native(&result, &dir, latest.as_ref()) {
                Ok(Some(n)) => {
                    latest = Some(n);
                    if i > 0 {
                        previous.push(dir.join("native"));
                    }
                    stage["native"] = overview(latest.as_ref().unwrap());
                }
                Ok(None) => {
                    // A rejected local seed never starts a source-document transaction.
                    // Reuse the retained accepted edit chain, not the rejected directory.
                    if let (Some(f), Some(local), Some(rejection)) = (
                        floor.as_deref_mut(),
                        latest.as_ref(),
                        fs::read(dir.join("native/grouped-geometry-rejection.json"))
                            .ok()
                            .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok()),
                    ) {
                        if i > 0
                            && builder_complete
                            && builder_stop.is_none()
                            && result["outcome"]["state"] == "refinement_refused_or_failed"
                            && result["actual_native_document_edited"] == false
                            && rejection["schema"] == "tomoai.grouped-geometry-rejection/1"
                            && rejection["source_document_started"] == false
                            && rejection["source_checkpoint_sha256"] == local.sha
                            && rejection["world_proof"]["conflict_count"]
                                .as_u64()
                                .is_some_and(|n| n > 0)
                        {
                            stage["grouped_geometry_rejection"] = rejection.clone();
                            stage["source_conflict_context"]=cad.as_ref().and_then(|c|c.floor_scope.as_ref()).map(|v|json!({"level_id":f.scope.level_id,"source_sha256":v["source_sha256"],"plan_reference":v["plan_reference"],"elevation_references":v["elevation_references"],"registration":v["registration"]})).unwrap_or(Value::Null);
                            let signature =
                                format!("{}:{}", local.sha, rejection["world_proof"]["conflicts"]);
                            let mut retry = goal.to_owned();
                            retry.push_str("\n\nNative local revision refused before editing. Keep the existing protected voids and prior accepted floors; correct only the offending current-floor members. Determine whether the drawing is inconsistent, your model is wrong, or evidence is insufficient. Preserve other geometry and report unresolved source assumptions for architect confirmation. Actual nominal millimetre conflicts (bounds are min/max):\n");
                            for row in rejection["world_proof"]["conflicts"]
                                .as_array()
                                .into_iter()
                                .flatten()
                            {
                                let line = format!(
                                    "{}: {} {:?}; other {} {:?}; overlap {:?}\n",
                                    row["kind"],
                                    row["first"],
                                    row["first_nominal_world_mm"],
                                    if row["protected_void_index"].is_number() {
                                        row["protected_void_index"].clone()
                                    } else {
                                        row["second"].clone()
                                    },
                                    if row["protected_void_bounds_mm"].is_object() {
                                        row["protected_void_bounds_mm"].clone()
                                    } else {
                                        row["second_nominal_world_mm"].clone()
                                    },
                                    row["actual_overlap_size_mm"]
                                );
                                if retry.encode_utf16().count() + line.encode_utf16().count() > 1900
                                {
                                    break;
                                }
                                retry.push_str(&line);
                            }
                            if let Some(corrections) = last_review["local_corrections"].as_array() {
                                for c in corrections.iter().filter_map(Value::as_str) {
                                    if retry.encode_utf16().count() + c.encode_utf16().count() + 80
                                        > 1950
                                    {
                                        break;
                                    }
                                    retry.push_str("Supervisor correction: ");
                                    retry.push_str(c);
                                    retry.push('\n');
                                }
                            }
                            retry.push_str(&format!(
                                "Total {} conflicts; inspect current controls and resolve all.\n",
                                rejection["world_proof"]["conflict_count"]
                            ));
                            if i + 1 < o.rounds
                                && retry.encode_utf16().count() <= 2048
                                && available(&watch, deadline, used, o.total).is_none()
                                && grouped_rejections.insert(signature)
                            {
                                stage["grouped_geometry_repair_requested"] = json!(true);
                                history.push(stage);
                                prompt = retry;
                                f.progress.emit("floor_building", Some("revise"), false)?;
                                continue;
                            }
                        }
                    }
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
                if floor.is_some() && leaf["analytic_occurrence_proof"]["schema"].is_string() {
                    crate::reference_runner::component_split::stair_family_revision::inspect(
                        &dir.join("native"),
                    )?;
                    return Ok(());
                }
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
                if !(floor.is_some()
                    && leaf["analytic_occurrence_proof"]["schema"].is_string()
                    && leaf["native_document"]["native_graph_verified"] == true)
                {
                    history.push(stage);
                    stop = "local_revision_unsupported";
                    break;
                }
            } else {
                stage["local_revision_supported"] = json!(true);
            }
        }
        let local = latest.as_ref().unwrap();
        let mut cumulative = None;
        if let Some(f) = floor.as_deref_mut() {
            let b = p
                .build
                .as_ref()
                .ok_or_else(|| invalid("registered floor native build required"))?;
            let stage_dir = dir.join("floor-accumulation");
            let successor = (i > 0).then_some((
                local.cp.as_path(),
                local.sha.as_str(),
                local.rev,
                local.count,
            ));
            let staged = if let Some(h) = scoped_successor.take() {
                Ok(h)
            } else {
                stage_current_floor(
                    &f.scope,
                    &initial_dir.join("native"),
                    successor,
                    f.previous.as_ref(),
                    &b.native,
                    &b.native_pin,
                    &stage_dir,
                )
            };
            match staged {
                Ok(h) => {
                    let c = h.supervisor_candidate(&stage_dir, Value::Null)?;
                    cumulative = Some(Native {
                        cp: h.checkpoint.clone(),
                        sha: h.sha.clone(),
                        rev: h.revision,
                        count: h.count,
                        preview: Some((
                            c.preview.clone(),
                            c.preview_sha256.clone(),
                            c.preview_receipt,
                            c.preview_receipt_sha256,
                        )),
                        intent_ledger: local.intent_ledger.clone(),
                        intent_revision: if scoped_requested {
                            local.intent_revision
                        } else {
                            h.revision
                        },
                    });
                    stage["floor_stage"] = h.receipt.clone();
                    if h.receipt["stair_family_regeneration"].is_object() {
                        stage["stair_family_regeneration"] =
                            h.receipt["stair_family_regeneration"].clone();
                        stage["source_conflict_context"]=cad.as_ref().and_then(|c|c.floor_scope.as_ref()).map(|v|json!({"source_sha256":v["source_sha256"],"plan_reference":v["plan_reference"],"elevation_references":v["elevation_references"],"registration":v["registration"]})).unwrap_or(Value::Null);
                        // Further changes require an explicit current regenerated family chain.
                        stage["local_revision_supported"] = json!(false);
                    }
                    if let Some(previous) = history
                        .last()
                        .filter(|r| r["cross_floor_repair_requested"] == true)
                    {
                        stage["cross_floor_repair_result"] = json!({"level_id":f.scope.level_id,"before_checkpoint_sha256":previous["cross_floor_conflict"]["current_checkpoint_sha256"],"after_checkpoint_sha256":h.sha,"state":"actual_nominal_cross_floor_conflict_resolved_before_append","classification":"evidence_insufficient","source_consistency_verified":false,"accepted_predecessor_preserved":true,"user_confirmation_notice":"Local geometry changed to resolve a material conflict. Review nominal source/elevation assumptions; no original drawing was changed."});
                    }
                    if let Some(previous) = history
                        .last()
                        .filter(|r| r["grouped_geometry_repair_requested"] == true)
                    {
                        stage["grouped_geometry_repair_result"] = json!({"level_id":f.scope.level_id,"before_checkpoint_sha256":previous["grouped_geometry_rejection"]["source_checkpoint_sha256"],"after_checkpoint_sha256":local.sha,"state":"actual_grouped_local_revision_resolved","classification":"evidence_insufficient","source_consistency_verified":false,"accepted_predecessor_preserved":true,"confirmation_required":true});
                    }
                    if scoped_requested {
                        stage["native"] =
                            overview(cumulative.as_ref().expect("verified scoped cumulative"));
                    }
                    f.progress.preview = Some((
                        c.preview.clone(),
                        c.preview_sha256.clone(),
                        f.scope.level_id.clone(),
                        h.revision,
                    ));
                    f.progress.emit("floor_review", Some("pending"), false)?;
                    f.stage = Some(h);
                }
                Err(e) => {
                    stage["floor_stage_fault"] = json!(e);
                    // A verified local candidate blocked solely by actual cross-floor
                    // conflict can return to the existing grouped local-edit route.
                    // The accepted predecessor is never modified or appended here.
                    let conflict_path = stage_dir.join("cross-floor-conflict.json");
                    if let Ok(raw) = fs::read(&conflict_path) {
                        if let Ok(conflict) = serde_json::from_slice::<Value>(&raw) {
                            if conflict["schema"] == "tomoai.cross-floor-conflict/1" {
                                stage["cross_floor_conflict"] = conflict.clone();
                                stage["cross_floor_conflict"]["current_checkpoint_sha256"] =
                                    json!(local.sha);
                                stage["cross_floor_conflict"]["level_id"] = json!(f.scope.level_id);
                                stage["source_conflict_context"]=cad.as_ref().and_then(|c|c.floor_scope.as_ref()).map(|v|json!({"source_sha256":v["source_sha256"],"plan_reference":v["plan_reference"],"elevation_references":v["elevation_references"],"registration":v["registration"]})).unwrap_or(Value::Null);
                                if stage["local_revision_supported"] == false {
                                    history.push(stage);
                                    stop="analytic_floor_cross_conflict_requires_family_regeneration";
                                    break;
                                }
                                let mut retry = goal.to_owned();
                                retry.push_str("\n\nNative cross-floor check: current isolated floor conflicts with protected accepted geometry. Determine whether drawing evidence is inconsistent, your modeling is wrong, or evidence is insufficient. Only edit current affected members, keep earlier floor unchanged; don't silently change source or measured claims. Explain adjustable assumptions/confirmation needs in the intent ledger. Legitimate continuous stair/shaft is allowed but positive shared material or obstructed void must be resolved. Actual nominal mm bounds:\n");
                                for row in conflict["examples"].as_array().into_iter().flatten() {
                                    let line = format!(
                                        "{} current {} / {} {:?}; accepted {} / {} {:?}\n",
                                        row["kind"].as_str().unwrap_or("conflict"),
                                        row["current"]["instance"].as_str().unwrap_or("void"),
                                        row["current"]["member"].as_str().unwrap_or(""),
                                        row["current"]["bounds_mm"],
                                        row["accepted"]["instance"].as_str().unwrap_or("void"),
                                        row["accepted"]["member"].as_str().unwrap_or(""),
                                        row["accepted"]["bounds_mm"]
                                    );
                                    if retry.encode_utf16().count() + line.encode_utf16().count()
                                        > 1950
                                    {
                                        break;
                                    }
                                    retry.push_str(&line);
                                }
                                retry.push_str(&format!("Total {} actual conflicts; inspect current controls and resolve all.\n",conflict["conflict_count"]));
                                if i + 1 < o.rounds
                                    && retry.encode_utf16().count() <= 2048
                                    && available(&watch, deadline, used, o.total).is_none()
                                    && !last_feedback
                                        .as_ref()
                                        .is_some_and(|(p, f)| p == &local.sha && *f == conflict)
                                {
                                    last_feedback = Some((local.sha.clone(), conflict));
                                    stage["cross_floor_repair_requested"] = json!(true);
                                    history.push(stage);
                                    prompt = retry;
                                    f.progress.emit("floor_building", Some("revise"), false)?;
                                    continue;
                                }
                            }
                        }
                    }
                    history.push(stage);
                    stop = "floor_accumulation_unverified";
                    break;
                }
            }
        }
        let n = cumulative.as_ref().unwrap_or(local);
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
                stage["supervisor_boundary_attempts"] = json!(0);
                stage["supervisor_actual_remote_model_calls"] = json!(0);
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
            document_summary: json!({"revision":n.rev,"occurrence_count":n.count,"native_verified_isolated_document":true,"floor_stage_scope":floor.as_ref().map(|f|json!({"current_level_id":f.scope.level_id,"nominal_z_mm":f.scope.elevation_mm,"next_elevation_mm":f.scope.next_elevation_mm,"source_registration":cad.as_ref().and_then(|c|c.floor_scope.as_ref()).map(|s|json!({"source_sha256":s["source_sha256"],"level_id":s["level_id"],"registration":s["registration"],"plan_reference":s["plan_reference"],"elevation_references":s["elevation_references"],"coordinate_mode":s["coordinate_mode"],"execution_basis":s["execution_basis"],"source_mapping_available":s["registration"]["source_transform_complete"],"direction_review_required":s["registration"]["direction_review_required"]})),"group":f.scope.group,"stage":f.stage.as_ref().map(|h|h.review_summary()),"pending_levels":f.pending_levels,"partial_floors_expected":true})),"architectural_intent_ledger":n.intent_ledger.as_ref().map(|v|crate::architectural_intent::review_summary(v,n.intent_revision==n.rev)),"cad_source":cad.as_ref().map(|c|json!({"source_sha256":c.context["source_sha256"],"source_units":c.context["source_units"],"resolved_units":c.context["resolved_units"],"source_bounds_xy":c.context["source_bounds_xy"],"images":review_context.as_ref().unwrap_or(&c.context)["images"],"measurement_verified":false,"source_drawing_complete":false}))}),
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
        let review = match supervisor.supervise_once(
            goal,
            &review_refs,
            &candidate,
            true,
            vision.as_ref(),
        ) {
            Ok(r) => r,
            Err(e) => {
                stage["supervisor_fault"] = json!(e);
                let boundary = supervisor.review_boundary_started();
                stage["supervisor_boundary_attempts"] = json!(u64::from(boundary));
                if !boundary {
                    stage["supervisor_actual_remote_model_calls"] = json!(0);
                }
                history.push(stage);
                unknown_usage |= boundary;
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
            json!(u64::from(supervisor.review_boundary_started()));
        stage["supervisor_actual_remote_model_calls"] =
            review_value["provider_receipt"]["actual_remote_model_calls"].clone();
        stage["supervisor_elapsed_ms"] = json!(stage_start.elapsed().as_millis());
        last_review = json!({"decision":review_value["decision"],"deviations":review_value["deviations"],"local_corrections":review_value["local_corrections"],"user_question":review_value["user_question"],"reference_evidence_review":review_value["reference_evidence_review"]});
        stage["supervisor_reported_tokens"] = json!(review_tokens);
        let local_revision_supported = stage["local_revision_supported"] != false;
        let regenerated_current_family = stage["stair_family_regeneration"].is_object();
        history.push(stage);
        if review_value["state"] != "reviewed" {
            stop = "supervisor_unavailable";
            break;
        }
        match review_value["decision"].as_str() {
            Some("accept") => {
                if let Some(f) = floor.as_deref_mut() {
                    if let Some(h) = f.stage.as_mut() {
                        if let Err(e) =
                            h.accept_supervisor(&review, &dir.join("floor-accumulation"))
                        {
                            history.push(json!({"floor_acceptance_fault":e}));
                            stop = "floor_review_not_bound";
                            break;
                        }
                    } else {
                        stop = "floor_review_not_bound";
                        break;
                    }
                }
                stop = "supervisor_accepted";
                break;
            }
            Some("needs_user") => {
                stop = "needs_user";
                break;
            }
            Some("revise") => {
                if !local_revision_supported {
                    stop = if regenerated_current_family {
                        "analytic_family_additional_revision_requires_current_recipe"
                    } else {
                        "analytic_floor_revision_requires_family_regeneration"
                    };
                    break;
                }
                if let Some(f) = floor.as_deref_mut() {
                    f.progress.emit("floor_building", Some("revise"), false)?;
                }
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
    let latest_floor=floor.as_ref().and_then(|f|f.stage.as_ref()).and_then(|h|{
        let p=history.iter().rev().find(|s|s["floor_stage"]["native_checkpoint_sha256"]==h.sha)?;
        let d=PathBuf::from(p["builder_receipt"].as_str()?).parent()?.join("floor-accumulation");
        let c=h.supervisor_candidate(&d,Value::Null).ok()?;
        Some(json!({"checkpoint":h.checkpoint,"checkpoint_sha256":h.sha,"revision":h.revision,"occurrence_count":h.count,"preview":c.preview,"preview_sha256":c.preview_sha256}))
    });
    let result = json!({"schema":"tomoai.compatible-dual-run/1","state":stop,
        "latest_verified_native":latest_floor.or_else(||latest.as_ref().map(overview)),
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
