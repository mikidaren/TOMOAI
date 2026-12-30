//! In-process TOMOAI planning in the native desktop host. The existing exact
//! native CLI and HTTP carrier remain bounded tools; no TOMOAI subprocess.
use crate::{
    agent_provider::compatible::{
        CancelToken, CompatibleConfig, CompatibleHost, CompatibleProvider, GoCatalogModel,
        GoCatalogScope,
    },
    desktop_agent_run::DesktopAgentGrant,
    native_preview_capture::capture_local_preview,
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn unknown(s: &str) -> Fault {
    Fault::new(ErrorCode::Unknown, s)
}
#[derive(Clone)]
pub struct DesktopEmbeddedConfig {
    pub native: PathBuf,
    pub native_sha: String,
    pub curl: PathBuf,
    pub curl_sha: String,
    pub provider: CompatibleProvider,
    pub model: String,
    pub pdf: Option<(PathBuf, String)>,
    /// Desktop task wall budget, not a per-provider-call timeout.
    pub timeout_seconds: u64,
    pub max_task_tokens: Option<u64>,
    pub max_output_tokens: Option<u64>,
}
#[derive(Clone, Debug)]
pub enum DesktopAttachmentKind {
    Image,
    Pdf,
    PdfPage(DesktopPdfPageOptions),
    Dwg,
    DwgReference(DesktopDwgReferenceOptions),
    Dxf,
    DxfReference(DesktopDxfReferenceOptions),
}
/// Operator-selected local page, nominal scale and approved derived-text
/// disclosure. Parser paths are trusted installation configuration.
#[derive(Clone, Debug)]
pub struct DesktopPdfPageOptions {
    pub page: u32,
    pub scale: Option<u32>,
    pub allow_derived_text: bool,
    pub cairo: PathBuf,
    pub cairo_sha: String,
    pub text: PathBuf,
    pub text_sha: String,
}
#[derive(Clone, Debug)]
pub struct DesktopDwgReferenceOptions {
    pub explicit_units: Option<String>,
    pub allow_derived_text: bool,
}
/// DXF uses the same explicit physical-unit and derived-text admission.
pub type DesktopDxfReferenceOptions = DesktopDwgReferenceOptions;
#[derive(Clone, Debug)]
pub struct DesktopAttachment {
    pub path: PathBuf,
    pub sha256: String,
    pub kind: DesktopAttachmentKind,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopSourceContext {
    pub document_id: String,
    pub revision: u64,
    pub selection_ids: Vec<String>,
}
#[derive(Clone)]
pub enum DesktopAgentMode {
    Quick,
    Professional(DesktopProfessionalOptions),
}
#[derive(Clone)]
pub struct DesktopProfessionalOptions {
    pub supervisor_provider: CompatibleProvider,
    pub supervisor_model: String,
    pub supervisor_vision_documentation: Option<String>,
    pub rounds: u64,
    pub max_task_tokens: u64,
    pub time_budget_seconds: u64,
    pub allow_supervisor_review: bool,
}
#[derive(Clone)]
pub struct DesktopAgentOptions {
    pub mode: DesktopAgentMode,
    pub source_context: Option<DesktopSourceContext>,
    pub attachments: Vec<DesktopAttachment>,
    pub allow_image_vision: bool,
}
impl Default for DesktopAgentOptions {
    fn default() -> Self {
        Self {
            mode: DesktopAgentMode::Quick,
            source_context: None,
            attachments: Vec::new(),
            allow_image_vision: false,
        }
    }
}
pub struct EmbeddedDesktopAgentRun {
    root: PathBuf,
    cancel: CancelToken,
    rx: Receiver<Result<Value>>,
    terminal: Option<Value>,
    phase: Arc<AtomicU8>,
    deadline_reached: Arc<AtomicBool>,
    source: Option<DesktopSourceContext>,
    supports_floor_pause: bool,
    dxf_case_progress: Option<Arc<Mutex<Value>>>,
}
pub const MAX_DESKTOP_TASK_SECONDS: u64 = 10800;
pub use crate::agent_provider::compatible::MAX_PROFESSIONAL_ROUNDS;
fn provider_call_timeout(c: &DesktopEmbeddedConfig) -> Result<u64> {
    if !(1..=MAX_DESKTOP_TASK_SECONDS).contains(&c.timeout_seconds) {
        return Err(bad("desktop task wall budget must be 1..10800 seconds"));
    }
    let max = if matches!(
        c.provider,
        CompatibleProvider::OpenCodeGo | CompatibleProvider::OpenCode
    ) && c.model == "deepseek-v4.1-flash"
    {
        1800
    } else {
        480
    };
    Ok(c.timeout_seconds.min(max))
}
/// Cancels the actual shared provider token at the user-selected wall deadline.
/// Native isolated work already started may finish; no additional provider turn.
struct WallClock(Sender<()>);
impl Drop for WallClock {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}
fn task_wall(cancel: CancelToken, seconds: u64, expired: Arc<AtomicBool>) -> WallClock {
    let (done, wait) = mpsc::channel();
    thread::spawn(move || {
        if let Err(mpsc::RecvTimeoutError::Timeout) =
            wait.recv_timeout(Duration::from_secs(seconds))
        {
            expired.store(true, Ordering::Release);
            cancel.cancel();
        }
    });
    WallClock(done)
}
fn write_new(p: &Path, v: &Value) -> Result<()> {
    let mut o = OpenOptions::new();
    o.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o
        .open(p)
        .map_err(|_| unknown("desktop run receipt unavailable"))?;
    f.write_all(&serde_json::to_vec(v).map_err(|_| unknown("desktop receipt encoding"))?)
        .and_then(|_| f.sync_all())
        .map_err(|_| unknown("desktop run receipt publication"))
}
fn provider_port(provider: CompatibleProvider) -> Option<u16> {
    if let CompatibleProvider::Local { port } = provider {
        Some(port)
    } else {
        None
    }
}
fn source_resume_contract(
    c: &DesktopEmbeddedConfig,
    p: &DesktopProfessionalOptions,
    source_pin: &str,
    prompt: &str,
    units: Option<&str>,
) -> Value {
    json!({"schema":"tomoai.source-schedule-resume-contract/1","source_sha256":source_pin,"prompt_sha256":crate::agent_loop::hash(prompt.as_bytes()),
        "native_sha256":c.native_sha,"curl_sha256":c.curl_sha,"provider":c.provider.name(),"provider_local_port":provider_port(c.provider),"model":c.model,
        "supervisor_provider":p.supervisor_provider.name(),"supervisor_local_port":provider_port(p.supervisor_provider),"supervisor_model":p.supervisor_model,
        "supervisor_vision_documentation":p.supervisor_vision_documentation,"logical_output_token_ceiling":c.max_output_tokens,
        "derived_text":true,"derived_image_vision":true,"supervisor_review":true,"public_text":true,"isolated_draft":true,"preview":true,"public_research":false,"project_write_authorized":false,
        "total_token_budget":p.max_task_tokens,"time_budget_seconds":p.time_budget_seconds,"max_rounds":p.rounds,"operator_unit_assumption":units})
}
impl EmbeddedDesktopAgentRun {
    /// Two actual owner-selected DXFs, roles, units and instruction are bound
    /// before the provider can see the case tool. This is distinct from the
    /// single-DXF Quick reference-edit path.
    pub fn start_dxf_case(
        c: &DesktopEmbeddedConfig,
        g: &DesktopAgentGrant,
        source: DesktopSourceContext,
        binding: crate::dxf_case_mcp::DxfCaseBinding,
        prompt: &str,
        allow_derived_case_status: bool,
        allow_local_fallback: bool,
    ) -> Result<Self> {
        Self::start_dxf_case_with_vision(
            c,
            g,
            source,
            binding,
            prompt,
            allow_derived_case_status,
            allow_local_fallback,
            crate::agent_provider::compatible::DxfCaseVisualGrant::default(),
            None,
        )
    }

    /// Owner explicitly grants derived source and/or actual native-preview image
    /// egress; Go model metadata must be from the selected official catalogue.
    pub fn start_dxf_case_with_vision(
        c: &DesktopEmbeddedConfig,
        g: &DesktopAgentGrant,
        source: DesktopSourceContext,
        binding: crate::dxf_case_mcp::DxfCaseBinding,
        prompt: &str,
        allow_derived_case_status: bool,
        allow_local_fallback: bool,
        visual: crate::agent_provider::compatible::DxfCaseVisualGrant,
        go_model: Option<GoCatalogModel>,
    ) -> Result<Self> {
        Self::start_dxf_case_with_vision_and_resolution(
            c,
            g,
            source,
            binding,
            prompt,
            allow_derived_case_status,
            allow_local_fallback,
            visual,
            go_model,
            crate::source_resolution_policy::SourceResolutionMode::StrictReview,
        )
    }

    /// Explicit owner-selected source resolution policy, independent of Quick
    /// and Professional agent modes; never authorizes live project writes.
    pub fn start_dxf_case_with_vision_and_resolution(
        c: &DesktopEmbeddedConfig,
        g: &DesktopAgentGrant,
        source: DesktopSourceContext,
        binding: crate::dxf_case_mcp::DxfCaseBinding,
        prompt: &str,
        allow_derived_case_status: bool,
        allow_local_fallback: bool,
        visual: crate::agent_provider::compatible::DxfCaseVisualGrant,
        go_model: Option<GoCatalogModel>,
        source_resolution_mode: crate::source_resolution_policy::SourceResolutionMode,
    ) -> Result<Self> {
        let images_requested = visual.source_images || visual.native_preview_images;
        if visual.native_preview_images && !g.preview {
            return Err(bad("native preview image grant requires local preview"));
        }
        if let Some(m) = &go_model {
            if !matches!(c.provider, CompatibleProvider::OpenCodeGo)
                || m.id() != c.model
                || !m.selectable()
                || (images_requested && !m.vision())
            {
                return Err(bad("actual Go catalogue model/vision selection differs"));
            }
        } else if images_requested && matches!(c.provider, CompatibleProvider::OpenCodeGo) {
            return Err(bad("actual selected Go vision catalogue metadata required"));
        }
        let catalogue = go_model.into_iter().collect::<Vec<_>>();
        let _catalog = (!catalogue.is_empty()).then(|| GoCatalogScope::enter(&catalogue));
        if !g.isolated_draft
            || g.public_research
            || g.researched_concept
            || !source.selection_ids.is_empty()
            || source.document_id.is_empty()
            || binding.native != c.native
            || binding.native_sha256 != c.native_sha
            || (binding.allow_local_preview && !g.preview)
        {
            return Err(bad("isolated selected source-case grant required"));
        }
        let mut config =
            CompatibleConfig::from_selected_env(c.provider, &c.model, provider_call_timeout(c)?)?
                .with_task_time_budget_seconds(c.timeout_seconds)?;
        if let Some(n) = c.max_task_tokens {
            config = config.with_max_task_tokens(n)?;
        }
        if let Some(n) = c.max_output_tokens {
            config = config.with_max_output_tokens(n)?;
        }
        let root = binding.out.clone();
        let session = crate::dxf_case_mcp::DxfCaseSession::open_with_source_resolution_mode(
            binding,
            source_resolution_mode,
        )?;
        let token = CancelToken::default();
        let cancel = token.clone();
        let curl = c.curl.clone();
        let curl_sha = c.curl_sha.clone();
        let allow_text = g.public_text;
        let deadline_reached = Arc::new(AtomicBool::new(false));
        let wall = task_wall(
            cancel.clone(),
            c.timeout_seconds,
            Arc::clone(&deadline_reached),
        );
        let phase = Arc::new(AtomicU8::new(1));
        let shared = Arc::new(Mutex::new(
            json!({"state":"source_case_ready","source_resolution_mode":source_resolution_mode}),
        ));
        let progress = Arc::clone(&shared);
        let owner_root = root.clone();
        let prompt = prompt.to_owned();
        let (tx, rx) = mpsc::channel();
        // Existing provider transport may own host-local thread state. The
        // case worker's actual output remains isolated under owner_root.
        thread::spawn(move || {
            let update = |status: &Value| {
                if let Ok(mut v) = progress.lock() {
                    *v = status.clone();
                }
            };
            let result = (|| -> Result<Value> {
                let mut host = CompatibleHost::new(config, curl, curl_sha, allow_text, cancel)?;
                let mut review = host.run_dxf_case_agent_with_vision(
                    &prompt,
                    session,
                    allow_derived_case_status,
                    allow_local_fallback,
                    visual,
                    update,
                )?;
                let mut actual = review.poll_case();
                while actual["state"] == "running" {
                    // Stop provider work at the wall budget/cancel. An already
                    // begun local stage may finish; preserve actual progress.
                    if let Ok(mut v) = progress.lock() {
                        *v = actual.clone();
                    }
                    thread::sleep(Duration::from_millis(200));
                    actual = review.poll_case();
                }
                review.receipt["case_status"] = actual.clone();
                let mut status = actual;
                status["cli_reported_state"] = status["state"].clone();
                status["case_agent_state"] = review.receipt["state"].clone();
                status["provider_mode"] = review.receipt["mode"].clone();
                for key in [
                    "reported_tokens",
                    "token_usage_complete",
                    "provider_boundary_attempts",
                    "actual_remote_model_calls",
                ] {
                    status[key] = review.receipt[key].clone();
                }
                status["orchestration"] = json!("embedded_tomoai_core");
                status["state"] = json!(if status["append_eligible"] == true
                    && status["checkpoint_leaf"].is_string()
                    && status["checkpoint_sha256"].is_string()
                {
                    "isolated_native_draft_verified"
                } else {
                    "finished_without_verified_draft"
                });
                status["project_write_authorized"] = json!(false);
                let leaf = format!(
                    "case-agent-receipt-{}.json",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos()
                );
                write_new(&owner_root.join(leaf), &review.receipt)?;
                Ok(status)
            })();
            drop(wall);
            let _ = tx.send(result);
        });
        Ok(Self {
            root,
            cancel: token,
            rx,
            terminal: None,
            phase,
            deadline_reached,
            source: Some(source),
            supports_floor_pause: false,
            dxf_case_progress: Some(shared),
        })
    }
    pub fn start(
        c: &DesktopEmbeddedConfig,
        g: &DesktopAgentGrant,
        o: &DesktopAgentOptions,
        root: &Path,
        prompt: &str,
    ) -> Result<Self> {
        Self::start_internal(c, g, o, root, prompt, None, None, vec![])
    }
    /// A new explicitly authorized segment of one completed source-only task.
    /// The host must identify its own immutable prior run and current grants.
    pub fn start_continued(
        c: &DesktopEmbeddedConfig,
        g: &DesktopAgentGrant,
        o: &DesktopAgentOptions,
        root: &Path,
        prompt: &str,
        prior: &crate::source_schedule_resume::SourceScheduleResumeRequest,
        allow_continue: bool,
    ) -> Result<Self> {
        let DesktopAgentMode::Professional(p) = &o.mode else {
            return Err(bad("source continuation requires Professional mode"));
        };
        let [attachment] = o.attachments.as_slice() else {
            return Err(bad("same single local source required"));
        };
        let DesktopAttachmentKind::DwgReference(opts) = &attachment.kind else {
            return Err(bad("source continuation requires DWG"));
        };
        if !allow_continue
            || !g.public_text
            || !g.isolated_draft
            || !g.preview
            || g.public_research
            || g.researched_concept
            || !o.allow_image_vision
            || !opts.allow_derived_text
            || !p.allow_supervisor_review
        {
            return Err(bad(
                "new explicit source continuation and same disclosure grants required",
            ));
        }
        if prior.source != attachment.path
            || prior.native != c.native
            || prior.curl != c.curl
            || prior.source_sha256 != attachment.sha256
            || prior.prompt_sha256 != crate::agent_loop::hash(prompt.as_bytes())
            || prior.native_sha256 != c.native_sha
            || prior.curl_sha256 != c.curl_sha
            || prior.provider != c.provider.name()
            || prior.model != c.model
            || prior.provider_local_port != provider_port(c.provider)
            || prior.supervisor_provider != p.supervisor_provider.name()
            || prior.supervisor_model != p.supervisor_model
            || prior.supervisor_local_port != provider_port(p.supervisor_provider)
            || prior.supervisor_vision_documentation != p.supervisor_vision_documentation
            || prior.logical_output_token_ceiling != c.max_output_tokens
            || prior.operator_unit_assumption != opts.explicit_units
            || prior.total_token_budget != p.max_task_tokens
            || prior.time_budget_seconds != p.time_budget_seconds
            || prior.max_rounds != p.rounds
        {
            return Err(bad(
                "continued source, roles, prompt, pins or original task budget changed",
            ));
        }
        let owner = fs::canonicalize(
            root.parent()
                .ok_or_else(|| bad("continued run owner absent"))?,
        )
        .map_err(|_| bad("continued run owner unavailable"))?;
        let prior_root =
            fs::canonicalize(&prior.prior_root).map_err(|_| bad("prior source run unavailable"))?;
        if prior_root.parent() != Some(owner.as_path()) {
            return Err(bad("prior source run must belong to the same host owner"));
        }
        let resume = crate::source_schedule_resume::load_source_schedule_resume(prior)?;
        Self::start_internal(c, g, o, root, prompt, Some(resume), None, vec![])
    }
    /// Continue an owner-selected completed clean accepted-floor pause. It
    /// carries the same source/roles/contract and starts only the next floor.
    pub fn start_floor_continued(
        c: &DesktopEmbeddedConfig,
        g: &DesktopAgentGrant,
        o: &DesktopAgentOptions,
        root: &Path,
        prompt: &str,
        prior: &crate::professional_floor_resume::ProfessionalFloorResumeRequest,
        allow_continue: bool,
    ) -> Result<Self> {
        if !allow_continue {
            return Err(bad("explicit floor continuation required"));
        }
        let contract = Self::floor_continuation_contract(c, g, o, root, prompt, prior)?;
        let resume = crate::professional_floor_resume::load(prior, &contract)?;
        Self::start_internal(c, g, o, root, prompt, None, Some(resume), vec![])
    }
    /// Read-only eligibility from the same cold loader used to continue.
    /// Does not claim the prior boundary or authorize a provider request.
    pub fn inspect_floor_continuation(
        c: &DesktopEmbeddedConfig,
        g: &DesktopAgentGrant,
        o: &DesktopAgentOptions,
        root: &Path,
        prompt: &str,
        prior: &crate::professional_floor_resume::ProfessionalFloorResumeRequest,
    ) -> Result<Value> {
        let contract = Self::floor_continuation_contract(c, g, o, root, prompt, prior)?;
        crate::professional_floor_resume::inspect(prior, &contract)
    }
    fn floor_continuation_contract(
        c: &DesktopEmbeddedConfig,
        g: &DesktopAgentGrant,
        o: &DesktopAgentOptions,
        root: &Path,
        prompt: &str,
        prior: &crate::professional_floor_resume::ProfessionalFloorResumeRequest,
    ) -> Result<Value> {
        let DesktopAgentMode::Professional(p) = &o.mode else {
            return Err(bad("floor continuation requires Professional mode"));
        };
        let [attachment] = o.attachments.as_slice() else {
            return Err(bad("same single local source required"));
        };
        let DesktopAttachmentKind::DwgReference(opts) = &attachment.kind else {
            return Err(bad("floor continuation requires DWG"));
        };
        if !g.public_text
            || !g.isolated_draft
            || !g.preview
            || g.public_research
            || g.researched_concept
            || !o.allow_image_vision
            || !opts.allow_derived_text
            || !p.allow_supervisor_review
        {
            return Err(bad(
                "explicit floor continuation and same source grants required",
            ));
        }
        let owner = fs::canonicalize(
            root.parent()
                .ok_or_else(|| bad("floor continuation owner absent"))?,
        )
        .map_err(|_| bad("floor continuation owner unavailable"))?;
        let prior_root =
            fs::canonicalize(&prior.prior_root).map_err(|_| bad("paused run unavailable"))?;
        if prior_root.parent() != Some(owner.as_path()) {
            return Err(bad("paused run must belong to the same owner"));
        }
        if digest_file(
            &attachment.path,
            crate::local_cad_source::MAX_LOCAL_DWG_SOURCE_BYTES,
        )? != attachment.sha256
            || digest_file(&c.native, 256 * 1024 * 1024)? != c.native_sha
            || digest_file(&c.curl, 64 * 1024 * 1024)? != c.curl_sha
        {
            return Err(bad("floor continuation source or carrier pin differs"));
        }
        Ok(source_resume_contract(
            c,
            p,
            &attachment.sha256,
            prompt,
            opts.explicit_units.as_deref(),
        ))
    }
    /// Explicit per-run official Go catalogue selection. No model fallback.
    pub fn start_with_go_catalog(
        c: &DesktopEmbeddedConfig,
        g: &DesktopAgentGrant,
        o: &DesktopAgentOptions,
        root: &Path,
        prompt: &str,
        roles: Vec<GoCatalogModel>,
    ) -> Result<Self> {
        let pro = match &o.mode {
            DesktopAgentMode::Professional(p) => Some(p),
            _ => None,
        };
        for m in &roles {
            let builder = matches!(c.provider, CompatibleProvider::OpenCodeGo) && m.id() == c.model;
            let supervisor = pro.is_some_and(|p| {
                matches!(p.supervisor_provider, CompatibleProvider::OpenCodeGo)
                    && p.supervisor_model == m.id()
            });
            if !m.selectable()
                || !(builder || supervisor)
                || ((builder && o.allow_image_vision || supervisor) && !m.vision())
            {
                return Err(bad(
                    "catalogue selection does not match enabled role or vision scope",
                ));
            }
        }
        Self::start_internal(c, g, o, root, prompt, None, None, roles)
    }
    fn start_internal(
        c: &DesktopEmbeddedConfig,
        g: &DesktopAgentGrant,
        o: &DesktopAgentOptions,
        root: &Path,
        prompt: &str,
        resume: Option<crate::source_schedule_resume::SourceScheduleResume>,
        floor_resume: Option<crate::professional_floor_resume::ProfessionalFloorResume>,
        roles: Vec<GoCatalogModel>,
    ) -> Result<Self> {
        let _catalog = GoCatalogScope::enter(&roles);
        let professional = match &o.mode {
            DesktopAgentMode::Quick => None,
            DesktopAgentMode::Professional(p) => {
                if !(1..=MAX_PROFESSIONAL_ROUNDS).contains(&p.rounds)
                    || !p.allow_supervisor_review
                    || !g.preview
                    || g.public_research
                    || g.researched_concept
                    || c.pdf.is_some()
                {
                    return Err(bad("professional mode requires explicit supervisor/preview grant and local concept references"));
                }
                Some(p.clone())
            }
        };
        if !g.public_text
            || !g.isolated_draft
            || g.researched_concept && !g.public_research
            || c.pdf.is_some() && !g.public_research
            || prompt.trim().is_empty()
            || prompt.encode_utf16().count() > 2048
            || prompt.len() > 8192
        {
            return Err(bad(
                "explicit bounded isolated concept and text grant required",
            ));
        }
        let image_count = o
            .attachments
            .iter()
            .filter(|a| matches!(a.kind, DesktopAttachmentKind::Image))
            .count();
        let drawing_image_grant = o.attachments.len() == 1
            && matches!(
                o.attachments[0].kind,
                DesktopAttachmentKind::PdfPage(_) | DesktopAttachmentKind::DwgReference(_)
            );
        if o.attachments.len() > 6
            || (image_count > 0 && !o.allow_image_vision)
            || (o.allow_image_vision && image_count == 0 && !drawing_image_grant)
            || (!o.attachments.is_empty() && g.public_research)
        {
            return Err(bad(
                "separate local image disclosure and public research scopes required",
            ));
        }
        if let Some(s) = &o.source_context {
            if s.document_id.is_empty() || s.document_id.len() > 256 || !s.selection_ids.is_empty()
            {
                return Err(bad("selected existing geometry requires native desktop-session preview; no replacement by isolated draft"));
            }
        }
        if !root.is_absolute()
            || !c.native.is_absolute()
            || digest_file(&c.native, 256 * 1024 * 1024)? != c.native_sha
        {
            return Err(bad(
                "trusted new workspace and installed native carrier required",
            ));
        }
        let mut images = Vec::new();
        let mut selected_pdf = None;
        let mut selected_cad = None;
        for a in &o.attachments {
            if !a.path.is_absolute() {
                return Err(bad("explicit local attachment path required"));
            }
            match &a.kind{
                DesktopAttachmentKind::Image=>{
                    if digest_file(&a.path,4*1024*1024)?!=a.sha256{return Err(bad("selected image pin differs"));}
                    images.push((a.path.clone(),a.sha256.clone()));
                }
                DesktopAttachmentKind::PdfPage(opts)=>{
                    if o.attachments.len()!=1||professional.is_some()||g.public_research||opts.page==0{
                        return Err(bad("select one PDF page and its separate local recognition/derived-text scope"));
                    }
                    selected_pdf=Some((a.path.clone(),a.sha256.clone(),opts.clone()));
                }
                DesktopAttachmentKind::DwgReference(opts)|DesktopAttachmentKind::DxfReference(opts)=>{
                    if o.attachments.len()!=1||(professional.is_some()&&(!o.allow_image_vision||!opts.allow_derived_text||matches!(&a.kind,DesktopAttachmentKind::DxfReference(_))))||(o.allow_image_vision&&matches!(&a.kind,DesktopAttachmentKind::DxfReference(_)))||g.public_research{
                        return Err(bad("select one DWG/DXF and its separate derived-reference scope"));
                    }
                    selected_cad=Some((a.path.clone(),a.sha256.clone(),opts.clone(),matches!(&a.kind,DesktopAttachmentKind::DxfReference(_))));
                }
                _=>return Err(bad("raw PDF/DWG/DXF need an explicit recognized source projection, not silently ignored")),
            }
        }
        // The selected provider is configured in TOMOAI, directly in this
        // process, before any actual model request. No model receives paths.
        let mut config =
            CompatibleConfig::from_selected_env(c.provider, &c.model, provider_call_timeout(c)?)?
                .with_task_time_budget_seconds(c.timeout_seconds)?;
        if let Some(n) = c.max_task_tokens {
            config = config.with_max_task_tokens(n)?;
        }
        if let Some(n) = c.max_output_tokens {
            config = config.with_max_output_tokens(n)?;
        }
        let token = CancelToken::default();
        let mut dir = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dir.mode(0o700);
        }
        dir.create(root)
            .map_err(|_| bad("new host-owned run directory required"))?;
        let root = fs::canonicalize(root).map_err(|_| bad("run directory unavailable"))?;
        if let Some(r) = resume.as_ref() {
            // A sibling owner-ledger claim is atomic across worker restarts and
            // leaves the original run directory byte-for-byte untouched.
            let claim = root
                .parent()
                .ok_or_else(|| bad("continued run owner unavailable"))?
                .join(format!(
                    ".source-continuation-{}.json",
                    r.prior_complete_sha256
                ));
            write_new(&claim,&json!({"schema":"tomoai.source-continuation-claim/1","prior_complete_sha256":r.prior_complete_sha256,"new_run_leaf":root.file_name().and_then(|n|n.to_str()),"automatic_replay_authorized":false})).map_err(|_|bad("prior source continuation already claimed or owner ledger unavailable"))?;
        }
        if let Some(r) = floor_resume.as_ref() {
            let claim = root
                .parent()
                .ok_or_else(|| bad("floor continuation owner unavailable"))?
                .join(format!(
                    ".floor-continuation-{}.json",
                    r.request.prior_complete_sha256
                ));
            write_new(&claim,&json!({"schema":"tomoai.floor-continuation-claim/1","prior_complete_sha256":r.request.prior_complete_sha256,"new_run_leaf":root.file_name().and_then(|n|n.to_str()),"automatic_replay_authorized":false})).map_err(|_|bad("prior floor continuation already claimed or owner ledger unavailable"))?;
        }
        write_new(
            &root.join("started.json"),
            &json!({"state":"started_unknown_no_replay","project_write_authorized":false,"orchestration":"embedded_tomoai_core"}),
        )?;
        if !roles.is_empty() {
            write_new(
                &root.join("go-catalog-selection.json"),
                &json!({"provider":"opencode-go","source":crate::agent_provider::compatible::GO_MODEL_CATALOG_URL,"models":roles}),
            )?;
        }
        let work = root.clone();
        let cancel = token.clone();
        let native = c.native.clone();
        let pin = c.native_sha.clone();
        let prompt = prompt.to_owned();
        let researched = g.researched_concept;
        let preview = g.preview;
        let public_research = g.public_research;
        let scan_vision = o.allow_image_vision;
        let pdf = c.pdf.clone();
        let curl = c.curl.clone();
        let curl_pin = c.curl_sha.clone();
        let deadline_reached = Arc::new(AtomicBool::new(false));
        let wall = if professional.is_none() {
            Some(task_wall(
                cancel.clone(),
                c.timeout_seconds,
                Arc::clone(&deadline_reached),
            ))
        } else {
            None
        };
        let professional_args = professional
            .as_ref()
            .map(|p| professional_args(c, p, &root, &images));
        let professional_resume_contract = professional.as_ref().and_then(|p| {
            selected_cad
                .as_ref()
                .filter(|(_, _, _, dxf)| !*dxf)
                .map(|(_, source_pin, opts, _)| {
                    source_resume_contract(
                        c,
                        p,
                        source_pin,
                        &prompt,
                        opts.explicit_units.as_deref(),
                    )
                })
        });
        let supports_floor_pause = professional.is_some()
            && selected_cad.as_ref().is_some_and(|(_, _, _, dxf)| !*dxf)
            && floor_resume.is_none()
            && resume.is_none();
        let phase = Arc::new(AtomicU8::new(0));
        let worker_phase = Arc::clone(&phase);
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _wall = wall;
            let _catalog = GoCatalogScope::enter(&roles);
            let r = (|| -> Result<Value> {
                if let Some(args) = professional_args {
                    if cancel.is_cancelled() {
                        return Err(bad("professional run cancelled before start"));
                    }
                    // Same library entry as CLI; the trusted typed desktop
                    // configuration supplies all options. No process spawn.
                    worker_phase.store(2, Ordering::Relaxed);
                    let report = if let Some((path, source_pin, opts, false)) = &selected_cad {
                        crate::agent_compatible_cli::run_dual_with_dwg(
                            &args,
                            prompt.as_bytes(),
                            path.clone(),
                            source_pin.clone(),
                            opts.explicit_units.clone(),
                            professional_resume_contract
                                .ok_or_else(|| bad("source resume contract absent"))?,
                            resume,
                            floor_resume,
                        )?
                    } else {
                        crate::agent_compatible_cli::run_dual(&args, prompt.as_bytes())?
                    };
                    let mut status = project_professional(&report, &work)?;
                    if report["floor_continuation"].is_object() {
                        status["floor_continuation"] = report["floor_continuation"].clone();
                        status["new_segment_reported_tokens"] =
                            report["new_segment_reported_tokens"].clone();
                        status["new_segment_elapsed_ms"] = report["new_segment_elapsed_ms"].clone();
                        status["prior_provider_boundary_attempts"] =
                            report["floor_continuation"]["prior_provider_attempts"].clone();
                        status["new_segment_provider_boundary_attempts"] = json!(status
                            ["provider_boundary_attempts"]
                            .as_u64()
                            .unwrap_or(0)
                            .saturating_sub(
                                report["floor_continuation"]["prior_provider_attempts"]
                                    .as_u64()
                                    .unwrap_or(0)
                            ));
                    }
                    if report["recovery_head_sha256"].is_string() {
                        status["floor_continuation_available"] = json!(true);
                        status["recovery_head_sha256"] = report["recovery_head_sha256"].clone();
                        status["known_floor_failure"] = report["known_floor_failure"].clone();
                    }
                    if report["state"] == "floor_workflow_paused" {
                        status["state"] = json!("paused_after_accepted_floor");
                        status["floor_continuation_available"] = json!(true);
                        status["paused_head_sha256"] = report["paused_head_sha256"].clone();
                        status["append_eligible"] = json!(false);
                    }
                    if report["source_continuation"].is_object() {
                        status["source_continuation"] = report["source_continuation"].clone();
                        status["new_segment_reported_tokens"] =
                            report["new_segment_reported_tokens"].clone();
                        status["new_segment_elapsed_ms"] = report["new_segment_elapsed_ms"].clone();
                        status["prior_provider_boundary_attempts"] =
                            report["source_continuation"]["prior_provider_attempts"].clone();
                        status["new_segment_provider_boundary_attempts"] = json!(status
                            ["provider_boundary_attempts"]
                            .as_u64()
                            .unwrap_or(0)
                            .saturating_sub(
                                report["source_continuation"]["prior_provider_attempts"]
                                    .as_u64()
                                    .unwrap_or(0)
                            ));
                    }
                    if let Some(source) = report
                        .get("cad_source_observation")
                        .filter(|v| v.is_object())
                    {
                        status["geometry_kind"] = json!("dwg_architectural_concept");
                        status["source_sha256"] = source["source_sha256"].clone();
                        status["scale_verified"] = json!(false);
                        status["source_whole_file_imported"] = json!(false);
                        if report["progressive_floor_workflow"].is_object() {
                            status["progressive_floor_workflow"] =
                                report["progressive_floor_workflow"].clone();
                        }
                        if report["design_confirmation_notices"].is_array() {
                            status["design_confirmation_notices"] =
                                report["design_confirmation_notices"].clone();
                        }
                        status["append_eligible"] = json!(
                            status["state"] == "isolated_native_draft_verified"
                                && report["state"] == "supervisor_accepted"
                        );
                        status["drawing_review"] = json!({"admitted_source_rows":source["admitted_exact_rows"],"unselected_or_unsupported_count":source["omitted_exact_rows"],"scale_verified":false,"model_scale_assumption_required":source["model_scale_assumption_required"]});
                    }
                    write_new(&work.join("receipt.json"), &report)?;
                    return Ok(status);
                }
                // Native research authorities are thread-local. Construct the
                // real MCP/CompatibleHost in its worker, not Send it across.
                let mut host = CompatibleHost::new(config, curl, curl_pin, true, cancel.clone())?;
                if !images.is_empty() {
                    host.enable_local_reference_images(&prompt, &images)?;
                }
                if public_research {
                    fs::create_dir(work.join("research")).map_err(|_| bad("research directory"))?;
                    host.enable_public_research_with_pdf(
                        &prompt,
                        &work.join("research"),
                        pdf.as_ref().map(|(p, s)| (p.as_path(), s.as_str())),
                    )?;
                }
                if let Some((source, source_sha, pdf_opts)) = selected_pdf {
                    let review = crate::local_pdf_drawing::review_page(
                        &source,
                        &source_sha,
                        pdf_opts.page,
                        &pdf_opts.cairo,
                        &pdf_opts.cairo_sha,
                        &pdf_opts.text,
                        &pdf_opts.text_sha,
                    )?;
                    let review_stats = json!({"page":review.page,"line_count":review.lines.len(),"other_path_count":review.other_path_count,
                        "raster_or_image_count":review.raster_or_image_count,"scale_verified":false});
                    if review.lines.is_empty() && review.raster_or_image_count > 0 {
                        use crate::local_pdf_scan_agent::{run_pdf_scan_agent, PdfScanAgentPaths};
                        worker_phase.store(1, Ordering::Relaxed);
                        let scan = run_pdf_scan_agent(
                            &mut host,
                            &prompt,
                            &review,
                            pdf_opts.scale,
                            scan_vision,
                            true,
                            PdfScanAgentPaths {
                                pdf: &source,
                                cairo: &pdf_opts.cairo,
                                cairo_sha: &pdf_opts.cairo_sha,
                                image_out: &work.join("pdf-page.png"),
                                native: &native,
                                native_sha: &pin,
                                draft_out: &work.join("draft"),
                            },
                        )?;
                        let mut status = if scan["native_report"].is_object() {
                            project_native(&scan["native_report"], &work.join("draft"))?
                        } else {
                            json!({"state":"finished_without_verified_draft","actual_remote_model_calls":0,"provider_boundary_attempts":0,"reported_tokens":0,"token_usage_complete":true,"orchestration":"embedded_tomoai_core","native_preview_state":"not_started","project_write_authorized":false,"automatic_replay_authorized":false})
                        };
                        status["cli_reported_state"] = scan["state"].clone();
                        status["source_sha256"] = scan["source_sha256"].clone();
                        status["source_page"] = scan["page"].clone();
                        status["drawing_review"] = review_stats;
                        status["geometry_kind"] = json!("pdf_scan_visual_concept");
                        status["scale_verified"] = json!(false);
                        status["vector_geometry_extracted"] = json!(false);
                        status["append_eligible"] =
                            json!(status["state"] == "isolated_native_draft_verified");
                        status["source_image_sha256"] =
                            scan["local_page_image"]["image_sha256"].clone();
                        if scan["state"] == "needs_scan_vision" {
                            status["message"]=json!("This PDF page is image-only for the vector parser; explicitly approve raster-image recognition or choose a vector PDF page.");
                        }
                        write_new(&work.join("receipt.json"), &scan)?;
                        return Ok(status);
                    }
                    // Retain only the locally observed page and separately
                    // authorized nominal reference lines. No PDF bytes sent.
                    worker_phase.store(1, Ordering::Relaxed);
                    let report = host.run_local_pdf_agent(
                        &prompt,
                        review,
                        pdf_opts.allow_derived_text,
                        pdf_opts.scale,
                        Some((&native, &pin, &work.join("draft"))),
                    );
                    let mut status = project_pdf(&report, &work)?;
                    status["drawing_review"] = review_stats;
                    if status["state"] == "isolated_native_draft_verified" {
                        status["drawing_review"]["imported_line_count"] =
                            status["occurrence_count"].clone();
                    }
                    write_new(&work.join("receipt.json"), &report)?;
                    return Ok(status);
                }
                if let Some((path, source_sha, opts, dxf)) = selected_cad {
                    worker_phase.store(1, Ordering::Relaxed);
                    if !dxf && scan_vision {
                        let architecture = work.join("cad-architecture");
                        let mut report = host.run_local_dwg_architecture_agent(
                            &prompt,
                            &path,
                            &source_sha,
                            opts.explicit_units.as_deref(),
                            &native,
                            &pin,
                            &architecture,
                            opts.allow_derived_text,
                            true,
                            true,
                        );
                        let mut status = if report["native_report"].is_object() {
                            project_native(&report["native_report"], &architecture.join("draft"))?
                        } else {
                            json!({"state":"finished_without_verified_draft","orchestration":"embedded_tomoai_core","provider_boundary_attempts":report["provider_boundary_attempts"],"fault":report["fault"],"native_preview_state":"not_started","project_write_authorized":false})
                        };
                        status["cli_reported_state"] = report["state"].clone();
                        status["geometry_kind"] = json!("dwg_architectural_concept");
                        status["source_sha256"] =
                            report["source_observation"]["source_sha256"].clone();
                        status["scale_verified"] = json!(false);
                        status["source_whole_file_imported"] = json!(false);
                        if report["progressive_floor_workflow"].is_object() {
                            status["progressive_floor_workflow"] =
                                report["progressive_floor_workflow"].clone();
                        }
                        status["append_eligible"] =
                            json!(status["state"] == "isolated_native_draft_verified");
                        status["drawing_review"] = json!({"admitted_source_rows":report["source_observation"]["admitted_exact_rows"],"unselected_or_unsupported_count":report["source_observation"]["omitted_exact_rows"],"scale_verified":false,"model_scale_assumption_required":report["source_observation"]["model_scale_assumption_required"]});
                        if let Some(leaf) = status["checkpoint_leaf"].as_str() {
                            status["checkpoint_leaf"] = json!(format!("cad-architecture/{leaf}"));
                        }
                        if preview
                            && !cancel.is_cancelled()
                            && status["checkpoint_leaf"].is_string()
                        {
                            worker_phase.store(3, Ordering::Relaxed);
                            let cp = work.join(status["checkpoint_leaf"].as_str().unwrap());
                            match capture_local_preview(
                                &cp,
                                status["checkpoint_sha256"].as_str().unwrap(),
                                &native,
                                &pin,
                                &work.join("preview"),
                                status["native_revision"].as_u64().unwrap(),
                                status["occurrence_count"].as_u64().unwrap(),
                                true,
                            ) {
                                Ok(p) => {
                                    status["preview_leaf"] = json!("preview/preview.png");
                                    status["preview_sha256"] = p["png_sha256"].clone();
                                    status["native_preview_state"] = json!("captured");
                                    report["native_preview"] = p;
                                }
                                Err(e) => {
                                    status["native_preview_state"] = json!("not_verified");
                                    status["preview_fault"] = json!(e);
                                }
                            }
                        }
                        write_new(&work.join("receipt.json"), &report)?;
                        return Ok(status);
                    }
                    let report = if dxf {
                        host.run_local_dxf_agent(
                            &prompt,
                            &path,
                            &source_sha,
                            opts.explicit_units.as_deref(),
                            &native,
                            &pin,
                            &work.join("draft"),
                            opts.allow_derived_text,
                            true,
                        )
                    } else {
                        host.run_local_dwg_agent(
                            &prompt,
                            &path,
                            &source_sha,
                            opts.explicit_units.as_deref(),
                            &native,
                            &pin,
                            &work.join("draft"),
                            opts.allow_derived_text,
                            true,
                        )
                    };
                    let status = project_cad_reference(&report, &work, dxf)?;
                    write_new(&work.join("receipt.json"), &report)?;
                    return Ok(status);
                }
                worker_phase.store(1, Ordering::Relaxed);
                let draft = work.join("draft");
                let mut report = if researched {
                    host.run_researched_isolated(&prompt, &native, &pin, &draft)
                } else {
                    host.run_isolated(&prompt, &native, &pin, &draft)
                };
                let mut status = project_native(&report, &draft)?;
                if preview && !cancel.is_cancelled() && status["checkpoint_leaf"].is_string() {
                    worker_phase.store(3, Ordering::Relaxed);
                    let cp = work.join(status["checkpoint_leaf"].as_str().unwrap());
                    match capture_local_preview(
                        &cp,
                        status["checkpoint_sha256"].as_str().unwrap(),
                        &native,
                        &pin,
                        &work.join("preview"),
                        status["native_revision"].as_u64().unwrap(),
                        status["occurrence_count"].as_u64().unwrap(),
                        true,
                    ) {
                        Ok(p) => {
                            status["preview_leaf"] = json!("preview/preview.png");
                            status["preview_sha256"] = p["png_sha256"].clone();
                            status["native_preview_state"] = json!("captured");
                            report["native_preview"] =
                                json!({"state":"captured","completion_verified":true,"receipt":p});
                        }
                        Err(e) => {
                            status["native_preview_state"] = json!("not_verified");
                            status["preview_fault"] = json!(e);
                        }
                    }
                }
                write_new(&work.join("receipt.json"), &report)?;
                Ok(status)
            })();
            drop(_wall);
            let _ = tx.send(r);
        });
        Ok(Self {
            root,
            cancel: token,
            rx,
            terminal: None,
            phase,
            deadline_reached,
            source: o.source_context.clone(),
            supports_floor_pause,
            dxf_case_progress: None,
        })
    }
    /// Current-document planning only. The native owner constructed the
    /// actual desktop-session packet and selected IDs; no ID comes from the
    /// model. A ready result still requires a real owner preview lease and
    /// final user confirmation against the current complete snapshot.
    pub fn start_selected_with_go_catalog(
        c: &DesktopEmbeddedConfig,
        source: &DesktopSourceContext,
        raw_packet: &[u8],
        allow_selected_text: bool,
        root: &Path,
        model: &GoCatalogModel,
    ) -> Result<Self> {
        if !matches!(c.provider, CompatibleProvider::OpenCodeGo)
            || c.model != model.id()
            || !model.selectable()
        {
            return Err(bad("catalogue selection does not match selected builder"));
        }
        let _catalog = GoCatalogScope::enter(std::slice::from_ref(model));
        Self::start_selected(c, source, raw_packet, allow_selected_text, root)
    }
    pub fn start_selected(
        c: &DesktopEmbeddedConfig,
        source: &DesktopSourceContext,
        raw_packet: &[u8],
        allow_selected_text: bool,
        root: &Path,
    ) -> Result<Self> {
        let packet =
            crate::request::strict_json_bounded(raw_packet, crate::desktop_session::MAX_INPUT)
                .map_err(|_| bad("invalid selected session packet"))?;
        let snap = &packet["snapshot"];
        if packet["schema"] != "tomoai.desktop-session/1"
            || snap["document"] != source.document_id
            || snap["revision"] != source.revision
            || snap["selectionCount"].as_u64() != Some(source.selection_ids.len() as u64)
            || source.selection_ids.len() > 1
            || !root.is_absolute()
        {
            return Err(bad("selected request differs from actual owner snapshot"));
        }
        // Reuse the existing strict desktop-session parser before launch.
        let _ = crate::desktop_session::review(raw_packet)?;
        let mut config = if allow_selected_text {
            CompatibleConfig::from_selected_env(c.provider, &c.model, provider_call_timeout(c)?)?
        } else {
            CompatibleConfig::new(c.provider, &c.model, None, provider_call_timeout(c)?)?
        }
        .with_non_streaming()
        .with_task_time_budget_seconds(c.timeout_seconds)?;
        if let Some(n) = c.max_task_tokens {
            config = config.with_max_task_tokens(n)?;
        }
        if let Some(n) = c.max_output_tokens {
            config = config.with_max_output_tokens(n)?;
        }
        let mut dir = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dir.mode(0o700);
        }
        dir.create(root)
            .map_err(|_| bad("fresh selected run directory required"))?;
        let root = fs::canonicalize(root).map_err(|_| bad("selected run root unavailable"))?;
        write_new(
            &root.join("started.json"),
            &json!({"state":"selected_plan_started","project_write_authorized":false,"orchestration":"embedded_tomoai_core"}),
        )?;
        let work = root.clone();
        let token = CancelToken::default();
        let cancel = token.clone();
        let raw = raw_packet.to_vec();
        let curl = c.curl.clone();
        let curl_pin = c.curl_sha.clone();
        let phase = Arc::new(AtomicU8::new(0));
        let worker_phase = Arc::clone(&phase);
        let (tx, rx) = mpsc::channel();
        let deadline_reached = Arc::new(AtomicBool::new(false));
        let wall = task_wall(
            cancel.clone(),
            c.timeout_seconds,
            Arc::clone(&deadline_reached),
        );
        thread::spawn(move || {
            let _wall = wall;
            let result = (|| -> Result<Value> {
                let mut host = CompatibleHost::new(
                    config,
                    curl,
                    curl_pin,
                    allow_selected_text,
                    cancel.clone(),
                )?;
                worker_phase.store(4, Ordering::Relaxed);
                let review = host.run_selected_scope(&raw, allow_selected_text)?;
                write_new(&work.join("receipt.json"), &review)?;
                let ready =
                    !cancel.is_cancelled() && review["proposal"]["kind"] == "host_preview_required";
                Ok(
                    json!({"state":if ready{"selected_proposal_ready"}else if cancel.is_cancelled(){"selected_cancelled"}else{"selected_not_ready"},
                    "orchestration":"embedded_tomoai_core","selected_review":review,"native_preview_state":"not_started",
                    "reported_tokens":review["total_reported_tokens"],"provider_boundary_attempts":review["provider_boundary_attempts"],
                    "token_usage_complete":review["token_usage_complete"],"actual_remote_model_calls":review["actual_remote_model_calls"],
                    "project_write_authorized":false,"automatic_replay_authorized":false}),
                )
            })();
            drop(_wall);
            let _ = tx.send(result);
        });
        Ok(Self {
            root,
            cancel: token,
            rx,
            terminal: None,
            phase,
            deadline_reached,
            source: Some(source.clone()),
            supports_floor_pause: false,
            dxf_case_progress: None,
        })
    }
    /// Request pause at the next clean accepted-floor boundary. This never
    /// cancels or interrupts an already started model request.
    pub fn floor_pause_available(&self) -> bool {
        self.supports_floor_pause && self.terminal.is_none() && !self.cancel.is_cancelled()
    }
    pub fn request_pause_after_floor(&self) -> Result<()> {
        if !self.floor_pause_available() {
            return Err(bad("active Professional DWG floor pause required"));
        }
        let path = self.root.join("pause-after-floor.request");
        if path.is_file() {
            return Ok(());
        }
        write_new(
            &path,
            &json!({"state":"pause_after_next_accepted_floor","automatic_replay_authorized":false}),
        )
    }
    pub fn cancel(&mut self) -> Result<()> {
        if self.terminal.is_some() || self.cancel.is_cancelled() {
            return Err(bad("run terminal or already cancelling"));
        }
        self.cancel.cancel();
        write_new(
            &self.root.join("cancel.json"),
            &json!({"state":"cancellation_requested"}),
        )
    }
    pub fn source_matches(&self, current: &DesktopSourceContext) -> bool {
        self.source.as_ref() == Some(current)
    }
    pub fn poll(&mut self) -> Value {
        if let Some(v) = &self.terminal {
            return v.clone();
        }
        let mut v = match self.rx.try_recv() {
            Err(TryRecvError::Empty) => {
                let mut status = json!({"state":if self.cancel.is_cancelled(){"cancellation_requested"}else{"running"},"deadline_reached":self.deadline_reached.load(Ordering::Acquire),"phase":match self.phase.load(Ordering::Relaxed){1=>"planning_and_native",2=>"dual_orchestration",3=>"capturing_native_preview",4=>"selected_planning",_=>"preparing_local_source"},"project_write_authorized":false,"automatic_replay_authorized":false});
                if let Some(progress) = progressive_floor_progress(&self.root) {
                    status["progressive_floor_progress"] = progress;
                }
                if let Some(case) = &self.dxf_case_progress {
                    if let Ok(case) = case.lock() {
                        status["dxf_case_progress"] = case.clone();
                    }
                }
                return status;
            }
            Ok(Ok(v)) => v,
            Ok(Err(e)) => json!({"state":"unknown_no_replay","fault":e}),
            Err(TryRecvError::Disconnected) => json!({"state":"unknown_no_replay"}),
        };
        if let Some(c) = &self.source {
            v["source_context"] = json!({"document_id":c.document_id,"revision":c.revision,"selection_ids":c.selection_ids});
        }
        v["project_write_authorized"] = json!(false);
        v["automatic_replay_authorized"] = json!(false);
        v["phase"] = json!("terminal");
        if let Some(progress) = progressive_floor_progress(&self.root) {
            v["progressive_floor_progress"] = progress;
        }
        v["deadline_reached"] = json!(
            self.deadline_reached.load(Ordering::Acquire)
                || v["cli_reported_state"] == "time_budget"
        );
        self.terminal = Some(v.clone());
        v
    }
}
/// Latest complete immutable host progress record; partially written records
/// are ignored in favour of the previous actual event.
fn progressive_floor_progress(root: &Path) -> Option<Value> {
    let mut paths = fs::read_dir(root.join("professional/progress"))
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("floor-status-") && n.ends_with(".json"))
        })
        .map(|e| e.path())
        .collect::<Vec<_>>();
    paths.sort();
    for p in paths.into_iter().rev() {
        let m = fs::symlink_metadata(&p).ok()?;
        if !m.is_file() || m.len() > 256 * 1024 {
            continue;
        }
        if let Ok(v) = serde_json::from_slice::<Value>(&fs::read(&p).ok()?) {
            if v["schema"] == "tomoai.progressive-floor-progress/1"
                && v["project_write_authorized"] == false
            {
                let mut v = v;
                if matches!(v["phase"].as_str(), Some("level_schedule" | "incomplete")) {
                    let mut reviews = fs::read_dir(
                        root.join("professional/schedule/cad-source/schedule-reviews"),
                    )
                    .ok()
                    .into_iter()
                    .flatten()
                    .filter_map(|e| e.ok())
                    .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
                    .map(|e| e.path())
                    .collect::<Vec<_>>();
                    reviews.sort();
                    if let Some(p) = reviews.last().filter(|p| {
                        fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && m.len() <= 256 * 1024)
                    }) {
                        if let Some(review) = fs::read(p)
                            .ok()
                            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                        {
                            if review["schema"] == "tomoai.schedule-evidence-review/1" {
                                v["schedule_evidence_review"] = review;
                            }
                        }
                    }
                }
                return Some(v);
            }
        }
    }
    None
}
fn professional_args(
    c: &DesktopEmbeddedConfig,
    p: &DesktopProfessionalOptions,
    root: &Path,
    images: &[(PathBuf, String)],
) -> Vec<std::ffi::OsString> {
    use std::ffi::OsString;
    let mut args: Vec<OsString> = vec![
        "agent-compatible-dual-build".into(),
        "--provider".into(),
        c.provider.name().into(),
        "--model".into(),
        c.model.clone().into(),
        "--curl".into(),
        c.curl.as_os_str().into(),
        "--curl-sha256".into(),
        c.curl_sha.clone().into(),
        "--native-cli".into(),
        c.native.as_os_str().into(),
        "--native-sha256".into(),
        c.native_sha.clone().into(),
        "--out".into(),
        root.join("professional").into_os_string(),
        "--cancel-file".into(),
        root.join("cancel.json").into_os_string(),
        "--allow-public-text".into(),
        "--allow-isolated-draft".into(),
        "--allow-public-component-controls".into(),
        "--allow-grouped-member-revision".into(),
        "--allow-supervisor-review".into(),
        "--supervisor-provider".into(),
        p.supervisor_provider.name().into(),
        "--supervisor-model".into(),
        p.supervisor_model.clone().into(),
        "--max-rounds".into(),
        p.rounds.to_string().into(),
        "--max-task-tokens".into(),
        p.max_task_tokens.to_string().into(),
        "--time-budget-seconds".into(),
        p.time_budget_seconds.to_string().into(),
        "--timeout-seconds".into(),
        provider_call_timeout(c)
            .expect("validated desktop task budget")
            .to_string()
            .into(),
    ];
    if let CompatibleProvider::Local { port } = c.provider {
        args.extend(["--local-port".into(), port.to_string().into()]);
    }
    if let CompatibleProvider::Local { port } = p.supervisor_provider {
        args.extend(["--supervisor-local-port".into(), port.to_string().into()]);
    }
    if let Some(doc) = &p.supervisor_vision_documentation {
        args.extend(["--supervisor-vision-documentation".into(), doc.into()]);
    }
    if let Some(n) = c.max_output_tokens {
        args.extend(["--max-output-tokens".into(), n.to_string().into()]);
    }
    if !images.is_empty() {
        args.push("--allow-local-reference-image-vision".into());
        for (path, pin) in images {
            args.extend([
                "--local-reference-image".into(),
                path.as_os_str().into(),
                pin.into(),
            ]);
        }
    }
    args
}
fn professional_role_status(r: &Value) -> Value {
    let Some(stages) = r["stage_receipts"].as_array() else {
        return json!({});
    };
    let mut rows = Vec::new();
    let mut attempts = Some(0u64);
    let mut remote = Some(0u64);
    let mut modes = std::collections::BTreeSet::new();
    for stage in stages {
        for role in ["builder", "supervisor"] {
            let mode_key = format!("{role}_mode");
            let count_key = format!("{role}_boundary_attempts");
            let remote_key = format!("{role}_actual_remote_model_calls");
            let fault_key = format!("{role}_fault");
            if stage[&mode_key].is_null() && stage[&fault_key].is_null() {
                continue;
            }
            let mode = stage[&mode_key].as_str();
            if let Some(m) = mode {
                modes.insert(m);
            }
            let count = stage[&count_key].as_u64();
            let remote_count = stage[&remote_key].as_u64();
            attempts = attempts.zip(count).and_then(|(a, b)| a.checked_add(b));
            remote = remote.zip(remote_count).and_then(|(a, b)| a.checked_add(b));
            rows.push(json!({"round":stage["round"],"role":role,"mode":mode,"provider_boundary_attempts":count,"actual_remote_model_calls":remote_count}));
        }
    }
    let mode = if modes.len() == 1 {
        modes.first().copied()
    } else if modes.len() > 1 {
        Some("mixed")
    } else {
        None
    };
    json!({"provider_mode":mode,"provider_boundary_attempts":attempts,"actual_remote_model_calls":remote,"role_stages":rows})
}
fn project_professional(r: &Value, root: &Path) -> Result<Value> {
    let latest = &r["latest_verified_native"];
    let artifact = |path: &Value, pin: &Value, cap: u64| -> Option<String> {
        let path = Path::new(path.as_str()?);
        let actual = fs::canonicalize(path).ok()?;
        let base = fs::canonicalize(root).ok()?;
        let rel = actual.strip_prefix(base).ok()?;
        if !fs::symlink_metadata(path).ok()?.is_file()
            || digest_file(&actual, cap).ok()? != pin.as_str()?
        {
            return None;
        }
        Some(rel.to_str()?.replace('\\', "/"))
    };
    let cp = if r["actual_geometry_generated"] == true && r["project_write_authorized"] == false {
        artifact(
            &latest["checkpoint"],
            &latest["checkpoint_sha256"],
            crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
        )
    } else {
        None
    };
    let png = if cp.is_some() {
        artifact(
            &latest["preview"],
            &latest["preview_sha256"],
            16 * 1024 * 1024,
        )
    } else {
        None
    };
    let role = professional_role_status(r);
    Ok(
        json!({"state":if cp.is_some(){"isolated_native_draft_verified"}else if r["actual_geometry_generated"]==true{"unknown_no_replay"}else{"finished_without_verified_draft"},
        "orchestration":"embedded_tomoai_core","professional_mode":true,"cli_reported_state":r["state"],"supervisor_accepted":r["supervisor_accepted"]==true,"last_supervisor_review":r["last_supervisor_review"],
        "checkpoint_leaf":cp,"checkpoint_sha256":if cp.is_some(){latest["checkpoint_sha256"].clone()}else{Value::Null},"native_revision":latest["revision"],"occurrence_count":latest["occurrence_count"],"architectural_evidence":latest["architectural_evidence"],
        "preview_leaf":png,"preview_sha256":if png.is_some(){latest["preview_sha256"].clone()}else{Value::Null},"native_preview_state":if png.is_some(){"captured"}else{"not_verified"},
        "reported_tokens":r["reported_tokens"],"token_usage_complete":r["token_usage_complete"]==true,"provider_mode":role["provider_mode"],"provider_boundary_attempts":role["provider_boundary_attempts"],"actual_remote_model_calls":role["actual_remote_model_calls"],"role_stages":role["role_stages"],"project_write_authorized":false,"automatic_replay_authorized":false}),
    )
}
fn project_cad_reference(r: &Value, root: &Path, dxf: bool) -> Result<Value> {
    let n = &r["outcome"];
    let mut s = json!({"state":"finished_without_verified_draft","orchestration":"embedded_tomoai_core","provider_mode":r["mode"],
        "cli_reported_state":n["state"],"reported_tokens":r["total_reported_tokens"],"provider_boundary_attempts":r["provider_boundary_attempts"],
        "actual_remote_model_calls":r["actual_remote_model_calls"],"token_usage_complete":r["provider_http_receipts"].as_array().is_some_and(|a|a.iter().all(|v|v["usage_complete"]==true)),
        "checkpoint_leaf":null,"preview_leaf":null,"native_preview_state":"not_started","geometry_kind":if dxf {"dxf_reference_curves"} else {"dwg_reference_curves"},
        "source_whole_file_imported":false,"project_write_authorized":false});
    if r["schema"]
        == (if dxf {
            "tomoai.compatible-dxf-run/1"
        } else {
            "tomoai.compatible-dwg-run/1"
        })
        && n["state"]
            == (if dxf {
                "verified_native_dxf_draft"
            } else {
                "verified_native_dwg_draft"
            })
        && n["source_unchanged"] == true
    {
        let cp = &n["native_checkpoint"];
        let path = Path::new(
            cp["path"]
                .as_str()
                .ok_or_else(|| unknown("Drawing native path missing"))?,
        );
        let actual =
            fs::canonicalize(path).map_err(|_| unknown("Drawing checkpoint unavailable"))?;
        let root = fs::canonicalize(root).map_err(|_| unknown("Drawing draft root unavailable"))?;
        let rel = actual
            .strip_prefix(&root)
            .map_err(|_| unknown("Drawing checkpoint outside host workspace"))?;
        let sha = cp["sha256"]
            .as_str()
            .ok_or_else(|| unknown("Drawing native pin missing"))?;
        if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
            || digest_file(
                &actual,
                crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
            )? != sha
        {
            return Err(unknown("Drawing native checkpoint pin differs"));
        }
        s["state"] = json!("isolated_native_draft_verified");
        s["checkpoint_leaf"] = json!(rel
            .to_str()
            .ok_or_else(|| unknown("Drawing path encoding"))?
            .replace('\\', "/"));
        s["checkpoint_sha256"] = json!(sha);
        s["native_revision"] = cp["revision"].clone();
        s["geometry_kind"] = json!(if n["actual_geometry_generated"] == true {
            if dxf {
                "dxf_reference_and_native_solid"
            } else {
                "dwg_reference_and_native_solid"
            }
        } else {
            if dxf {
                "dxf_reference_curves"
            } else {
                "dwg_reference_curves"
            }
        });
        s["source_sha256"] = n["source_sha256"].clone();
        s["native_reference_curves_imported"] = n["native_reference_curves_imported"].clone();
        s["unselected_or_unsupported_source_count"] =
            n["unselected_or_unsupported_source_count"].clone();
        s["cold_query_count"] = n["cold_query_count"].clone();
        s["source_bindings"] = n["source_bindings"].clone();
        s["append_eligible"] =
            json!(n["authored_document"]["native_checkpoint"] == n["native_checkpoint"]);
        if dxf {
            s["drawing_review"] = json!({"imported_curve_count":n["native_reference_curves_imported"],"unselected_native_curve_count":n["unselected_native_curve_count"],"omitted_source_records":n["omitted_source_records"],"omitted_session_segments":n["omitted_session_segments"],"source_insunits":r["source_observation"]["source_insunits"],"resolved_units":r["source_observation"]["resolved_units"]});
        } else {
            s["drawing_review"] = json!({"imported_curve_count":n["native_reference_curves_imported"],"unselected_or_unsupported_count":n["unselected_or_unsupported_source_count"]});
        }
    }
    Ok(s)
}
fn project_pdf(r: &Value, root: &Path) -> Result<Value> {
    let n = &r["native_result"];
    let mut s = json!({"state":"finished_without_verified_draft","orchestration":"embedded_tomoai_core","provider_mode":r["mode"],
        "cli_reported_state":r["state"],"reported_tokens":r["total_reported_tokens"],"token_usage_complete":r["token_usage_complete"]==true,
        "provider_boundary_attempts":r["actual_provider_attempts"],"actual_remote_model_calls":r["actual_remote_model_calls"],"checkpoint_leaf":null,
        "preview_leaf":null,"native_preview_state":"not_started","geometry_kind":"pdf_reference_lines","three_dimensional_model":false,"project_write_authorized":false});
    if r["state"] == "isolated_native_lines_verified"
        && n["schema"] == "tomoai.local-pdf-native-lines/1"
        && n["state"] == "isolated_native_reference_lines_verified"
        && n["actual_geometry_generated"] == true
    {
        let sha = n["checkpoint_sha256"]
            .as_str()
            .ok_or_else(|| unknown("PDF native checkpoint pin missing"))?;
        let cp = if n["append_eligible"] == true {
            if n["native_checkpoint"]["sha256"] != sha
                || n["native_checkpoint"]["revision"] != n["revision"]
            {
                return Err(unknown("PDF authored checkpoint receipt differs"));
            }
            PathBuf::from(
                n["native_checkpoint"]["path"]
                    .as_str()
                    .ok_or_else(|| unknown("PDF authored checkpoint path missing"))?,
            )
        } else {
            root.join("draft/master.checkpoint.json")
        };
        let actual = fs::canonicalize(&cp).map_err(|_| unknown("PDF checkpoint unavailable"))?;
        let root = fs::canonicalize(root).map_err(|_| unknown("PDF draft root unavailable"))?;
        let rel = actual
            .strip_prefix(root)
            .map_err(|_| unknown("PDF checkpoint outside host workspace"))?;
        if !fs::symlink_metadata(&cp).is_ok_and(|m| m.is_file())
            || digest_file(
                &actual,
                crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
            )? != sha
        {
            return Err(unknown("PDF native checkpoint differs"));
        }
        s["state"] = json!("isolated_native_draft_verified");
        s["append_eligible"] = json!(n["append_eligible"] == true);
        s["checkpoint_leaf"] = json!(rel
            .to_str()
            .ok_or_else(|| unknown("PDF path encoding"))?
            .replace('\\', "/"));
        s["checkpoint_sha256"] = json!(sha);
        s["native_revision"] = n["revision"].clone();
        s["occurrence_count"] = n["actual_editable_line_count"].clone();
        s["source_sha256"] = n["source_sha256"].clone();
        s["source_page"] = n["page"].clone();
        s["scale_verified"] = json!(false);
    }
    Ok(s)
}
fn project_native(r: &Value, draft: &Path) -> Result<Value> {
    let top = &r["native_draft"];
    let mut s = json!({"state":"finished_without_verified_draft","orchestration":"embedded_tomoai_core","provider_mode":r["mode"],
        "reported_tokens":r["total_reported_tokens"],"token_usage_complete":r["token_usage_complete"]==true,
        "provider_boundary_attempts":r["provider_boundary_attempts"],"actual_remote_model_calls":r["actual_remote_model_calls"],
        "source_clarification":r["mcp_journal"]["source_clarification"],"local_clarification":r["mcp_journal"]["local_clarification"],
        "checkpoint_leaf":null,"preview_leaf":null,"native_preview_state":"not_started",
        "project_write_authorized":false,"automatic_replay_authorized":false});
    if r["actual_geometry_generated"] != true
        || top["state"] != "isolated_native_document_verified"
        || top["project_write_authorized"] != false
    {
        if r["actual_geometry_generated"].is_null() || r["mode"] == "provider_attempt_unverified" {
            s["state"] = json!("unknown_no_replay");
        }
        return Ok(s);
    }
    let (leaf, rel) = match top["schema"].as_str() {
        Some("tomoai.agent-isolated-draft/1") => (top, "document/master.checkpoint.json"),
        Some("tomoai.parametric-building-isolated-result/1") => (
            &top["native_result"],
            "native/document/master.checkpoint.json",
        ),
        _ => return Err(unknown("unsupported verified native result")),
    };
    let n = &leaf["native_document"];
    let cp = draft.join(rel);
    let sha = n["native_checkpoint_sha256"]
        .as_str()
        .ok_or_else(|| unknown("native checkpoint pin missing"))?;
    if leaf["state"] != "isolated_native_document_verified"
        || n["native_graph_verified"] != true
        || n["actual_native_document_written"] != true
        || digest_file(
            &cp,
            crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
        )? != sha
    {
        return Err(unknown(
            "native receipt differs from actual isolated checkpoint",
        ));
    }
    let rev = n["native_revision"]
        .as_u64()
        .ok_or_else(|| unknown("native revision missing"))?;
    let count = leaf["actual_occurrence_bounds_checked"]
        .as_u64()
        .ok_or_else(|| unknown("native occurrences missing"))?;
    s["state"] = json!("isolated_native_draft_verified");
    s["checkpoint_leaf"] = json!(format!("draft/{rel}"));
    s["checkpoint_sha256"] = json!(sha);
    s["native_revision"] = json!(rev);
    s["occurrence_count"] = json!(count);
    if let Some(ledger) = leaf["binding"]["source_evidence"].get("architectural_intent_ledger") {
        s["architectural_evidence"] = json!({"summary":ledger["summary"],"current_native_revision":true,"source_native_revision":rev});
    }
    Ok(s)
}

#[cfg(test)]
mod desktop_budget_tests {
    use super::*;
    #[test]
    fn task_budget_separates_provider_max_and_cancels_worker() {
        let mut c = DesktopEmbeddedConfig {
            native: PathBuf::new(),
            native_sha: String::new(),
            curl: PathBuf::new(),
            curl_sha: String::new(),
            provider: CompatibleProvider::DeepSeek,
            model: "test".into(),
            pdf: None,
            timeout_seconds: 1800,
            max_task_tokens: None,
            max_output_tokens: None,
        };
        assert_eq!(provider_call_timeout(&c).unwrap(), 480);
        c.provider = CompatibleProvider::OpenCodeGo;
        c.model = "deepseek-v4.1-flash".into();
        assert_eq!(provider_call_timeout(&c).unwrap(), 1800);
        c.timeout_seconds = MAX_DESKTOP_TASK_SECONDS;
        assert_eq!(provider_call_timeout(&c).unwrap(), 1800);
        c.timeout_seconds += 1;
        assert!(provider_call_timeout(&c).is_err());
        c.timeout_seconds = 0;
        assert!(provider_call_timeout(&c).is_err());
        let token = CancelToken::default();
        let expired = Arc::new(AtomicBool::new(false));
        let wall = task_wall(token.clone(), 1, Arc::clone(&expired));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !token.is_cancelled() {
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        assert!(expired.load(Ordering::Acquire));
        drop(wall);
        let stopped = CancelToken::default();
        let stopped_expired = Arc::new(AtomicBool::new(false));
        drop(task_wall(stopped.clone(), 1, Arc::clone(&stopped_expired)));
        thread::sleep(Duration::from_millis(1100));
        assert!(!stopped.is_cancelled());
        assert!(!stopped_expired.load(Ordering::Acquire));
    }
}
