use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use tomoai_core::{
    agent_provider::compatible::{
        fetch_go_model_catalog, CompatibleConfig, CompatibleProvider, DxfCaseVisualGrant,
    },
    desktop_agent_embedded::{
        DesktopEmbeddedConfig, DesktopSourceContext, EmbeddedDesktopAgentRun,
    },
    desktop_agent_run::DesktopAgentGrant,
    dxf_case_mcp::{DxfCaseBinding, DxfCaseSource},
    source_resolution_policy::SourceResolutionMode,
    types::{ErrorCode, Fault, Result},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PinnedFile {
    path: PathBuf,
    sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    architecture: PinnedFile,
    structure: PinnedFile,
    instruction: String,
    shared_units: Option<String>,
    native: PinnedFile,
    export_native: Option<PinnedFile>,
    curl: PinnedFile,
    provider: String,
    model: String,
    local_port: Option<u16>,
    output_root: PathBuf,
    prompt: String,
    total_token_budget: u64,
    time_budget_seconds: u64,
    max_output_tokens: u64,
    source_time_budget_seconds: u64,
    axis_match_tolerance_mm: f64,
    adjustable_window_sill_concept_mm: Option<i64>,
    #[serde(default)]
    source_resolution_mode: SourceResolutionMode,
    grants: Grants,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grants {
    public_text: bool,
    derived_case_status: bool,
    isolated_draft: bool,
    preview: bool,
    #[serde(default)]
    source_image_vision: bool,
    #[serde(default)]
    preview_image_vision: bool,
    #[serde(default)]
    allow_local_fallback: bool,
}

fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}

pub fn help() -> Value {
    json!({"schema":"tomoai.headless-dxf-case-agent-help/1",
        "usage":"tomoai agent-dxf-case inspect|start < request.json",
        "request":{
            "architecture":{"path":"ABS owner-selected DXF","sha256":"SHA256"},
            "structure":{"path":"ABS owner-selected DXF","sha256":"SHA256"},
            "instruction":"original owner drawing instruction; do not supply invented source answers",
            "shared_units":null,"native":{"path":"ABS native CLI","sha256":"SHA256"},
            "export_native":null,"curl":{"path":"ABS curl","sha256":"SHA256"},
            "provider":"opencode-go","model":"deepseek-v4.1-flash","local_port":null,
            "output_root":"ABS fresh child of owner directory","prompt":"original modeling wish",
            "total_token_budget":2000000,"time_budget_seconds":1800,"max_output_tokens":100000,
            "source_time_budget_seconds":120,"axis_match_tolerance_mm":1,
            "adjustable_window_sill_concept_mm":null,"source_resolution_mode":"strict_review",
            "grants":{"public_text":true,"derived_case_status":true,"isolated_draft":true,
                "preview":true,"source_image_vision":false,"preview_image_vision":false,"allow_local_fallback":false}},
        "inspect":"Read-only local source/carrier pins, provider configuration and credential presence. No inference, file writes or native reconstruction.",
        "start":"Direct configured compatible API, same embedded provider/MCP case loop; isolated candidate only, no CAD write or automatic replay.",
        "cancel":"Create cancel.request in this run output_root. Stops further provider turns; an already started local native stage may finish.",
        "receipt":"stdout terminal status, stderr compact actual progress, existing immutable case-agent-receipt and case stage reports in output_root."
    })
}

fn provider(request: &Request) -> Result<(CompatibleProvider, String)> {
    if request.provider == "local" {
        let port = request
            .local_port
            .filter(|p| *p != 0)
            .ok_or_else(|| bad("explicit numeric loopback port required"))?;
        return Ok((
            CompatibleProvider::Local { port },
            format!("http://127.0.0.1:{port}/v1/chat/completions"),
        ));
    }
    if request.local_port.is_some() {
        return Err(bad("local port applies only to local provider"));
    }
    let (provider, endpoint) = match request.provider.as_str() {
        "opencode-go" => (
            CompatibleProvider::OpenCodeGo,
            "https://opencode.ai/inference/go/openai/v1/chat/completions",
        ),
        "opencode" => (
            CompatibleProvider::OpenCode,
            "https://opencode.ai/inference/openai/v1/chat/completions",
        ),
        "deepseek" => (
            CompatibleProvider::DeepSeek,
            "https://api.deepseek.com/chat/completions",
        ),
        "openai" => (
            CompatibleProvider::OpenAi,
            "https://api.openai.com/v1/chat/completions",
        ),
        "gemini" => (
            CompatibleProvider::Gemini,
            "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
        ),
        "openrouter" => (
            CompatibleProvider::OpenRouter,
            "https://openrouter.ai/api/v1/chat/completions",
        ),
        _ => return Err(bad("explicit configured provider required")),
    };
    Ok((provider, endpoint.to_owned()))
}

fn verify(file: &PinnedFile) -> Result<u64> {
    if !file.path.is_absolute() {
        return Err(bad("absolute owner-selected file required"));
    }
    let metadata = fs::metadata(&file.path).map_err(|_| bad("selected file unavailable"))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(bad("nonempty selected file required"));
    }
    let mut input = fs::File::open(&file.path).map_err(|_| bad("selected file unreadable"))?;
    let mut digest = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = input
            .read(&mut buf)
            .map_err(|_| bad("selected file read failed"))?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
    }
    let actual = digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    if actual != file.sha256 {
        return Err(bad("owner-selected file pin differs"));
    }
    Ok(metadata.len())
}

fn inspect(request: &Request, provider: CompatibleProvider, endpoint: &str) -> Result<Value> {
    if !request.output_root.is_absolute()
        || request.output_root.exists()
        || !request.output_root.parent().is_some_and(Path::is_dir)
        || request.instruction.trim().is_empty()
        || request.prompt.trim().is_empty()
        || request.source_time_budget_seconds == 0
        || !request.axis_match_tolerance_mm.is_finite()
        || request.axis_match_tolerance_mm <= 0.
        || request
            .shared_units
            .as_deref()
            .is_some_and(|u| !matches!(u, "mm" | "cm" | "m"))
        || request
            .adjustable_window_sill_concept_mm
            .is_some_and(|v| v < 0)
        || (request.grants.preview_image_vision && !request.grants.preview)
        || request.architecture.path == request.structure.path
    {
        return Err(bad(
            "fresh output and explicit paired local source case required",
        ));
    }
    // Same configured transport validation used by the embedded worker.
    // Inspect never reads a credential into a provider configuration or sends it.
    let large = matches!(
        provider,
        CompatibleProvider::OpenCodeGo | CompatibleProvider::OpenCode
    ) && request.model == "deepseek-v4.1-flash";
    let request_seconds = request
        .time_budget_seconds
        .min(if large { 1800 } else { 480 });
    let _ = CompatibleConfig::new(provider, &request.model, None, request_seconds)?
        .with_task_time_budget_seconds(request.time_budget_seconds)?
        .with_max_task_tokens(request.total_token_budget)?
        .with_max_output_tokens(request.max_output_tokens)?;
    let architecture_bytes = verify(&request.architecture)?;
    let structure_bytes = verify(&request.structure)?;
    let source_cap = tomoai_core::local_cad_source::MAX_LOCAL_DXF_PAGED_SOURCE_BYTES;
    if architecture_bytes > source_cap || structure_bytes > source_cap {
        return Err(bad(
            "selected DXF exceeds current local paged source budget",
        ));
    }
    let native_bytes = verify(&request.native)?;
    let curl_bytes = verify(&request.curl)?;
    if let Some(file) = &request.export_native {
        verify(file)?;
    }
    let credential_present = provider
        .credential_env()
        .map(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
        .unwrap_or(true);
    let provider_allowed =
        request.grants.public_text && request.grants.derived_case_status && credential_present;
    Ok(
        json!({"schema":"tomoai.headless-dxf-case-agent-preflight/1","state":"local_preflight_only",
        "configured_provider":provider.name(),"configured_endpoint":endpoint,"configured_model":request.model,
        "credential_present":credential_present,"provider_disclosure_granted":request.grants.public_text&&request.grants.derived_case_status,
        "provider_config_grants_present":provider_allowed,"local_fallback_explicitly_allowed":request.grants.allow_local_fallback,
        "source_image_vision_explicitly_granted":request.grants.source_image_vision,"preview_image_vision_explicitly_granted":request.grants.preview_image_vision,
        "selected_go_vision_metadata_requires_actual_catalog_on_authorized_start":(request.grants.source_image_vision||request.grants.preview_image_vision)&&matches!(provider,CompatibleProvider::OpenCodeGo),
        "sources":[{"role":"architectural","sha256":request.architecture.sha256,"bytes":architecture_bytes},{"role":"structural","sha256":request.structure.sha256,"bytes":structure_bytes}],
        "shared_units":request.shared_units,"source_resolution_mode":request.source_resolution_mode,"native_sha256":request.native.sha256,"native_bytes":native_bytes,
        "curl_sha256":request.curl.sha256,"curl_bytes":curl_bytes,
        "total_token_budget":request.total_token_budget,"task_wall_seconds":request.time_budget_seconds,
        "configured_request_timeout_seconds":request_seconds,"logical_output_ceiling":request.max_output_tokens,
        "configured_provider_output_ceiling":CompatibleConfig::provider_output_limit_for(provider,&request.model),
        "configured_context_compaction_tokens":CompatibleConfig::default_context_compaction_tokens_for(provider,&request.model),
        "provider_limits_live_verified":false,"provider_requests":0,"actual_remote_model_calls":0,"reported_tokens":0,
        "native_geometry_written":false,"project_write_authorized":false,"automatic_replay_authorized":false}),
    )
}

pub fn run(action: &str, value: Value) -> Result<Value> {
    let r: Request =
        serde_json::from_value(value).map_err(|_| bad("invalid headless DXF case request"))?;
    let (provider, endpoint) = provider(&r)?;
    let preflight = inspect(&r, provider, &endpoint)?;
    if action == "inspect" {
        return Ok(preflight);
    }
    if action != "start" {
        return Err(bad("select inspect or explicit start"));
    }
    if !r.grants.isolated_draft
        || (preflight["provider_config_grants_present"] != true && !r.grants.allow_local_fallback)
    {
        return Err(bad("explicit isolated draft and provider grant/credential or owner-selected local fallback required"));
    }
    let visual = DxfCaseVisualGrant {
        source_images: r.grants.source_image_vision,
        native_preview_images: r.grants.preview_image_vision,
    };
    // Only an explicitly selected start with image grants and actual provider
    // authorization can read the official Go metadata; inspect remains offline.
    let go_model = if (visual.source_images || visual.native_preview_images)
        && matches!(provider, CompatibleProvider::OpenCodeGo)
        && preflight["provider_config_grants_present"] == true
    {
        let catalog = fetch_go_model_catalog(&r.curl.path, &r.curl.sha256)?;
        Some(
            catalog
                .model(&r.model)
                .filter(|m| m.selectable() && m.vision())
                .ok_or_else(|| bad("selected Go catalogue model is not advertised for vision"))?
                .clone(),
        )
    } else {
        None
    };
    let config = DesktopEmbeddedConfig {
        native: r.native.path.clone(),
        native_sha: r.native.sha256.clone(),
        curl: r.curl.path,
        curl_sha: r.curl.sha256,
        provider,
        model: r.model,
        pdf: None,
        timeout_seconds: r.time_budget_seconds,
        max_task_tokens: Some(r.total_token_budget),
        max_output_tokens: Some(r.max_output_tokens),
    };
    let grant = DesktopAgentGrant {
        public_text: r.grants.public_text,
        public_research: false,
        researched_concept: false,
        isolated_draft: r.grants.isolated_draft,
        preview: r.grants.preview,
    };
    let source = DesktopSourceContext {
        document_id: "headless-isolated-dxf-case".into(),
        revision: 0,
        selection_ids: vec![],
    };
    let root = r.output_root.clone();
    let binding = DxfCaseBinding {
        architecture: DxfCaseSource {
            path: r.architecture.path,
            sha256: r.architecture.sha256,
        },
        structure: DxfCaseSource {
            path: r.structure.path,
            sha256: r.structure.sha256,
        },
        instruction: r.instruction,
        shared_units: r.shared_units,
        native: r.native.path,
        native_sha256: r.native.sha256,
        export_native: r.export_native.map(|v| (v.path, v.sha256)),
        out: root.clone(),
        axis_match_tolerance_mm: r.axis_match_tolerance_mm,
        source_time_budget_seconds: r.source_time_budget_seconds,
        adjustable_window_sill_concept_mm: r.adjustable_window_sill_concept_mm,
        allow_isolated_draft: r.grants.isolated_draft,
        allow_local_preview: r.grants.preview,
    };
    let start = Instant::now();
    let mut worker = EmbeddedDesktopAgentRun::start_dxf_case_with_vision_and_resolution(
        &config,
        &grant,
        source,
        binding,
        &r.prompt,
        r.grants.derived_case_status,
        r.grants.allow_local_fallback,
        visual,
        go_model,
        r.source_resolution_mode,
    )?;
    let mut cancelled = false;
    let mut previous = Value::Null;
    loop {
        let mut status = worker.poll();
        if status["phase"] == "terminal" {
            status["headless_isolated_only"] = json!(true);
            status["live_document_bound"] = json!(false);
            status["elapsed_ms"] = json!(start.elapsed().as_millis());
            status["configured_preflight"] = preflight;
            return Ok(status);
        }
        if !cancelled && root.join("cancel.request").is_file() {
            if status["state"] != "cancellation_requested" {
                if let Err(e) = worker.cancel() {
                    let _ = writeln!(
                        io::stderr(),
                        "{}",
                        json!({"state":"cancel_request_not_confirmed","fault":e})
                    );
                }
            }
            cancelled = true;
        }
        let progress = json!({"state":status["state"],"phase":status["phase"],"case_state":status["dxf_case_progress"]["state"],"source_resolution_mode":status["dxf_case_progress"]["source_resolution_mode"],
            "completed_stage_receipts":status["dxf_case_progress"]["completed_stage_receipts"]});
        if progress != previous {
            let _ = writeln!(io::stderr(), "{}", progress);
            previous = progress;
        }
        thread::sleep(Duration::from_millis(200));
    }
}
