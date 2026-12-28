use serde::Deserialize;
use serde_json::{json, Value};
use std::{path::PathBuf, thread, time::Duration};
use tomoai_core::{
    agent_provider::compatible::CompatibleProvider,
    desktop_agent_embedded::{
        DesktopAgentMode, DesktopAgentOptions, DesktopAttachment, DesktopAttachmentKind,
        DesktopDwgReferenceOptions, DesktopEmbeddedConfig, DesktopProfessionalOptions,
        EmbeddedDesktopAgentRun,
    },
    desktop_agent_run::DesktopAgentGrant,
    professional_floor_resume::ProfessionalFloorResumeRequest,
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
struct Role {
    provider: String,
    model: String,
    local_port: Option<u16>,
}
impl Role {
    fn provider(&self) -> Result<CompatibleProvider> {
        if self.provider == "local" {
            return self
                .local_port
                .filter(|p| *p != 0)
                .map(|port| CompatibleProvider::Local { port })
                .ok_or_else(|| bad("explicit local provider port required"));
        }
        if self.local_port.is_some() {
            return Err(bad("local port is only valid for the local provider"));
        }
        Ok(match self.provider.as_str() {
            "openai" => CompatibleProvider::OpenAi,
            "deepseek" => CompatibleProvider::DeepSeek,
            "gemini" => CompatibleProvider::Gemini,
            "openrouter" => CompatibleProvider::OpenRouter,
            "opencode" => CompatibleProvider::OpenCode,
            "opencode-go" => CompatibleProvider::OpenCodeGo,
            _ => return Err(bad("unknown explicitly selected provider")),
        })
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grants {
    public_text: bool,
    isolated_draft: bool,
    preview: bool,
    derived_text: bool,
    image_vision: bool,
    supervisor_review: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    source: PinnedFile,
    native: PinnedFile,
    curl: PinnedFile,
    builder: Role,
    supervisor: Role,
    supervisor_vision_documentation: Option<String>,
    output_root: PathBuf,
    prompt: String,
    explicit_units: Option<String>,
    max_rounds: u64,
    total_token_budget: u64,
    time_budget_seconds: u64,
    max_output_tokens: u64,
    grants: Grants,
    #[serde(default)]
    pause_after_accepted_floor: bool,
    #[serde(default)]
    allow_continue: bool,
    prior: Option<ProfessionalFloorResumeRequest>,
}
fn bad(message: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}
pub fn help() -> Value {
    json!({
        "schema":"tomoai.headless-professional-dwg-help/1",
        "usage":"tomoai agent-professional-dwg start|inspect|continue < request.json",
        "request":{
            "source":{"path":"ABS.dwg","sha256":"SHA256"},"native":{"path":"ABS native CLI","sha256":"SHA256"},
            "curl":{"path":"ABS curl","sha256":"SHA256"},
            "builder":{"provider":"local or selected remote provider","model":"ID","local_port":null},
            "supervisor":{"provider":"selected provider","model":"ID","local_port":null},
            "supervisor_vision_documentation":null,"output_root":"ABS fresh child of existing owner directory",
            "prompt":"original goal","explicit_units":null,"max_rounds":64,
            "total_token_budget":2000000,"time_budget_seconds":10800,"max_output_tokens":100000,
            "grants":{"public_text":true,"isolated_draft":true,"preview":true,"derived_text":true,"image_vision":true,"supervisor_review":true},
            "pause_after_accepted_floor":false,"allow_continue":false,"prior":null
        },
        "continuation":"inspect/continue require the original request, a fresh sibling output_root and prior pins (prior_root, prior_complete_sha256, prior_contract_sha256, prior_schedule_sha256, paused_head_sha256); continue also requires allow_continue=true. One continued segment only.",
        "scope":"Same native Professional embedded host, no project write, no automatic replay or model fallback. stdout is terminal status; durable receipts are in output_root. Inspect never writes or contacts a provider."
    })
}
pub fn run(action: &str, value: Value) -> Result<Value> {
    let request: Request = serde_json::from_value(value)
        .map_err(|_| bad("invalid headless Professional DWG request"))?;
    if !request.output_root.is_absolute() || request.output_root.exists() {
        return Err(bad("fresh absolute output root required"));
    }
    let config = DesktopEmbeddedConfig {
        native: request.native.path,
        native_sha: request.native.sha256,
        curl: request.curl.path,
        curl_sha: request.curl.sha256,
        provider: request.builder.provider()?,
        model: request.builder.model,
        pdf: None,
        timeout_seconds: request.time_budget_seconds,
        max_task_tokens: Some(request.total_token_budget),
        max_output_tokens: Some(request.max_output_tokens),
    };
    let grant = DesktopAgentGrant {
        public_text: request.grants.public_text,
        public_research: false,
        researched_concept: false,
        isolated_draft: request.grants.isolated_draft,
        preview: request.grants.preview,
    };
    let options = DesktopAgentOptions {
        mode: DesktopAgentMode::Professional(DesktopProfessionalOptions {
            supervisor_provider: request.supervisor.provider()?,
            supervisor_model: request.supervisor.model,
            supervisor_vision_documentation: request.supervisor_vision_documentation,
            rounds: request.max_rounds,
            max_task_tokens: request.total_token_budget,
            time_budget_seconds: request.time_budget_seconds,
            allow_supervisor_review: request.grants.supervisor_review,
        }),
        source_context: None,
        attachments: vec![DesktopAttachment {
            path: request.source.path,
            sha256: request.source.sha256,
            kind: DesktopAttachmentKind::DwgReference(DesktopDwgReferenceOptions {
                explicit_units: request.explicit_units,
                allow_derived_text: request.grants.derived_text,
            }),
        }],
        allow_image_vision: request.grants.image_vision,
    };
    let mut worker = match (action, &request.prior) {
        ("start", None) if !request.allow_continue => {
            let worker = EmbeddedDesktopAgentRun::start(
                &config,
                &grant,
                &options,
                &request.output_root,
                &request.prompt,
            )?;
            if request.pause_after_accepted_floor {
                worker.request_pause_after_floor()?;
            }
            worker
        }
        ("inspect", Some(prior))
            if !request.pause_after_accepted_floor && !request.allow_continue =>
        {
            return EmbeddedDesktopAgentRun::inspect_floor_continuation(
                &config,
                &grant,
                &options,
                &request.output_root,
                &request.prompt,
                prior,
            );
        }
        ("continue", Some(prior)) if !request.pause_after_accepted_floor => {
            EmbeddedDesktopAgentRun::start_floor_continued(
                &config,
                &grant,
                &options,
                &request.output_root,
                &request.prompt,
                prior,
                request.allow_continue,
            )?
        }
        _ => return Err(bad("select start, inspect or explicit single continuation")),
    };
    loop {
        let status = worker.poll();
        if status["phase"] == "terminal" {
            return Ok(status);
        }
        thread::sleep(Duration::from_millis(100));
    }
}
