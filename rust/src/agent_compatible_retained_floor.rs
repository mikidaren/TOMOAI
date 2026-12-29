//! Fresh independent read-only review of a retained native floor following a
//! known zero-HTTP local review refusal. This is not a replay or builder resume.
use super::*;
use crate::source_schedule_resume::{initial_images, verify_image, verify_native_projection};
use crate::types::Fault;
use std::collections::BTreeSet;
use std::{fs, io::Write};

#[derive(Clone, Debug)]
pub struct RetainedFloorReviewRequest {
    /// Trusted owning-host professional run directory containing complete.json.
    pub prior_professional_root: PathBuf,
    pub prior_complete_sha256: String,
    pub source: PathBuf,
    pub source_sha256: String,
    /// Previously submitted user text, not generated correction instructions.
    pub original_prompt: String,
}

#[derive(Clone, Debug)]
pub struct RetainedFloorReviewPlan {
    pub candidate: SupervisorCandidate,
    pub references: Vec<(PathBuf, String)>,
    pub prior_tokens: u64,
    pub remaining_tokens: u64,
    pub prior_elapsed_ms: u64,
    pub remaining_seconds: u64,
    pub prior_provider_attempts: usize,
    pub supervisor_provider: String,
    pub supervisor_model: String,
}
impl RetainedFloorReviewPlan {
    /// Read-only selected source image digest/summary preflight. No request or
    /// claim is created. Actual send receipt remains the authoritative proof.
    pub fn projected_review_input(&self) -> Value {
        let (summary, refs, coverage) = super::supervisor::project_supervisor_input(
            &self.candidate.document_summary,
            &self.references,
        );
        json!({"checkpoint_sha256":self.candidate.checkpoint_sha256,"preview_sha256":self.candidate.preview_sha256,"selected_source_image_sha256":refs.iter().map(|(_,pin)|pin).collect::<Vec<_>>(),"reference_coverage":coverage,"original_summary_bytes":serde_json::to_vec(&self.candidate.document_summary).map(|v|v.len()).ok(),"projected_summary_bytes":serde_json::to_vec(&summary).map(|v|v.len()).ok(),"actual_provider_calls":0})
    }
}
fn refusal(message: &str) -> Fault {
    err(ErrorCode::InvalidIntent, message)
}
fn required(v: &Value) -> Result<&str> {
    v.as_str()
        .ok_or_else(|| refusal("retained review receipt string absent"))
}
fn integer(v: &Value) -> Result<u64> {
    v.as_u64()
        .ok_or_else(|| refusal("retained review receipt count absent"))
}
fn checked_file(path: &Path, cap: u64, pin: &str) -> Result<Vec<u8>> {
    if !path.is_absolute() || !pin_valid(pin) {
        return Err(refusal("retained review artifact pin absent"));
    }
    let m = fs::symlink_metadata(path).map_err(|_| refusal("retained review file absent"))?;
    if !m.is_file() || m.len() == 0 || m.len() > cap {
        return Err(refusal("retained review file size/type"));
    }
    let b = fs::read(path).map_err(|_| refusal("retained review file read"))?;
    if b.len() as u64 != m.len() || hash(&b) != pin {
        return Err(refusal("retained review artifact pin differs"));
    }
    Ok(b)
}
fn owned(root: &Path, p: &Value) -> Result<PathBuf> {
    let path = PathBuf::from(required(p)?);
    let actual =
        fs::canonicalize(&path).map_err(|_| refusal("retained review artifact unavailable"))?;
    if !path.is_absolute() || !actual.starts_with(root) {
        return Err(refusal("retained review artifact outside owning run"));
    }
    Ok(path)
}
fn object(root: &Path, p: &Value, pin: &Value) -> Result<Value> {
    let path = owned(root, p)?;
    let raw = checked_file(&path, 32 * 1024 * 1024, required(pin)?)?;
    crate::request::strict_json_bounded(&raw, 32 * 1024 * 1024)
        .map_err(|_| refusal("retained review receipt malformed"))
}

pub fn load_retained_floor_review(
    req: &RetainedFloorReviewRequest,
) -> Result<RetainedFloorReviewPlan> {
    let root = fs::canonicalize(&req.prior_professional_root)
        .map_err(|_| refusal("retained review root absent"))?;
    let complete = object(
        &root,
        &json!(root.join("complete.json")),
        &json!(req.prior_complete_sha256),
    )?;
    let workflow = &complete["progressive_floor_workflow"];
    let stages = complete["stage_receipts"]
        .as_array()
        .ok_or_else(|| refusal("retained stage receipts absent"))?;
    // This narrow path addresses the failed first independent floor review; no
    // unknown previous review call, arbitrary incomplete model, or auto-apply.
    if complete["state"] != "floor_review_incomplete"
        || complete["project_write_authorized"] != false
        || complete["supervisor_accepted"] != false
        || workflow["completed"] != false
        || !workflow["accepted_floors"]
            .as_array()
            .is_some_and(|a| a.is_empty())
        || stages.len() != 2
    {
        return Err(refusal(
            "retained task is not a first-floor local review refusal",
        ));
    }
    let first = &stages[0];
    let floor = &stages[1];
    if first["stage"] != "level_schedule"
        || floor["supervisor_fault"]["code"] != "limit_exceeded"
        || floor["supervisor_fault"]["message"] != "supervisor reference or document summary budget"
        || !floor["supervisor_receipt"].is_null()
        || floor["supervisor_boundary_attempts"].as_u64().unwrap_or(0) != 0
        || !floor["supervisor_actual_remote_model_calls"].is_null()
            && floor["supervisor_actual_remote_model_calls"] != 0
    {
        return Err(refusal(
            "prior supervisor transport not proven absent; no replay",
        ));
    }
    let schedule = object(
        &root,
        &first["builder_receipt"],
        &first["builder_receipt_sha256"],
    )?;
    let builder = object(
        &root,
        &floor["builder_receipt"],
        &floor["builder_receipt_sha256"],
    )?;
    let source = &schedule["source_observation"];
    if source["source_sha256"] != req.source_sha256
        || builder["cad_source_observation"]["source_sha256"] != req.source_sha256
        || builder["local_reference_images"]["original_prompt_sha256"]
            != hash(req.original_prompt.as_bytes())
    {
        return Err(refusal("retained source or original prompt differs"));
    }
    if !fs::symlink_metadata(&req.source)
        .map_err(|_| refusal("retained drawing source absent"))?
        .is_file()
        || crate::local_cad_source::digest_local_drawing_source(
            &req.source,
            crate::local_cad_source::MAX_LOCAL_DWG_SOURCE_BYTES,
        )? != req.source_sha256
    {
        return Err(refusal("retained review drawing source pin differs"));
    }
    let mut attempts = BTreeSet::new();
    let mut consumed = 0u64;
    for (summary, report) in [(first, &schedule["provider_report"]), (floor, &builder)] {
        let rows = report["provider_http_receipts"]
            .as_array()
            .ok_or_else(|| refusal("retained provider receipts absent"))?;
        let mut tokens = 0u64;
        if report["token_usage_complete"] != true
            || rows.len() as u64 != integer(&summary["builder_boundary_attempts"])?
        {
            return Err(refusal("prior builder usage unknown"));
        }
        for row in rows {
            let request = required(&row["request_sha256"])?;
            if !pin_valid(request)
                || !attempts.insert(request.to_owned())
                || row["usage_complete"] != true
                || row["state"] != "valid_reply"
                || row["http_status"] != 200
            {
                return Err(refusal("prior builder boundary not fully admitted"));
            }
            tokens = tokens
                .checked_add(integer(&row["reported_usage"]["total_tokens"])?)
                .ok_or_else(|| refusal("prior token overflow"))?;
        }
        if tokens != integer(&summary["builder_reported_tokens"])? {
            return Err(refusal("prior builder usage differs"));
        }
        consumed = consumed
            .checked_add(tokens)
            .ok_or_else(|| refusal("prior token overflow"))?;
    }
    if consumed != integer(&complete["reported_tokens"])? {
        return Err(refusal("prior total usage differs"));
    }
    let budget = integer(&complete["total_token_budget"])?;
    let elapsed = integer(&complete["elapsed_ms"])?;
    let remaining_tokens = budget
        .checked_sub(consumed)
        .ok_or_else(|| refusal("prior budget exhausted"))?;
    let remaining_seconds =
        integer(&complete["time_budget_seconds"])?.saturating_sub(elapsed.div_ceil(1000));
    if remaining_tokens < 1024 || remaining_seconds == 0 {
        return Err(refusal("remaining task budget exhausted"));
    }
    let stage = &floor["floor_stage"];
    let native = &floor["native"];
    let original_cp = owned(&root, &native["checkpoint"])?;
    let original_png = owned(&root, &native["preview"])?;
    let floor_root = owned(&root, &floor["builder_receipt"])?
        .parent()
        .ok_or_else(|| refusal("builder artifact parent missing"))?
        .to_path_buf();
    let stage_preview = floor_root.join("floor-accumulation/preview");
    let cp = owned(&root, &json!(stage_preview.join("checkpoint.json")))?;
    let png = owned(&root, &json!(stage_preview.join("preview.png")))?;
    let cp_pin = required(&native["checkpoint_sha256"])?;
    let png_pin = required(&native["preview_sha256"])?;
    if stage["native_checkpoint_sha256"] != cp_pin
        || stage["preview"]["png_sha256"] != png_pin
        || stage["native_revision"] != native["revision"]
        || stage["native_occurrences"] != native["occurrence_count"]
    {
        return Err(refusal("retained verified native stage differs"));
    }
    checked_file(
        &original_cp,
        crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
        cp_pin,
    )?;
    checked_file(&original_png, 24 * 1024 * 1024, png_pin)?;
    checked_file(
        &cp,
        crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
        cp_pin,
    )?;
    checked_file(&png, 24 * 1024 * 1024, png_pin)?;
    let preview_receipt = png.with_file_name("complete.json");
    // Preview complete is canonical serialized receipt from actual native capture;
    // check parsed equality as well as recording the actual file digest.
    let preview_bytes =
        fs::read(&preview_receipt).map_err(|_| refusal("preview receipt absent"))?;
    if preview_bytes.len() > 128 * 1024
        || serde_json::from_slice::<Value>(&preview_bytes)
            .ok()
            .as_ref()
            != Some(&stage["preview"])
    {
        return Err(refusal("retained native preview receipt differs"));
    }
    let mut refs = initial_images(&root, &schedule)?;
    let mut retained_crop_meta = None;
    // Latest actual builder-admitted crop (if any); never fabricate a source role.
    if let Some(meta) = builder["provider_http_receipts"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .find_map(|r| {
            r["cad_query_image"]
                .is_object()
                .then_some(&r["cad_query_image"])
        })
    {
        let transport_sha = required(&meta["transport_sha256"])?;
        let dir = floor_root.join("cad-source/projections");
        for entry in fs::read_dir(&dir).map_err(|_| refusal("retained regional crop absent"))? {
            let p = entry.map_err(|_| refusal("regional crop path"))?.path();
            let Some(leaf) = p
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_suffix(".transport.png"))
            else {
                continue;
            };
            if checked_file(&p, 16 * 1024 * 1024, transport_sha).is_err() {
                continue;
            }
            let native_path = p.with_file_name(format!("{leaf}.png"));
            verify_image(&root, &native_path, &p, &meta["transport"], transport_sha)?;
            verify_native_projection(&root, &native_path, meta)?;
            if !refs.iter().any(|(_, pin)| pin == transport_sha) {
                refs.push((p, transport_sha.to_owned()));
            }
            retained_crop_meta = Some(meta.clone());
            break;
        }
        if retained_crop_meta.is_none() {
            return Err(refusal("admitted regional crop bytes unavailable"));
        }
    }
    let levels = workflow["planned_levels"]
        .as_array()
        .ok_or_else(|| refusal("planned level schedule absent"))?;
    let scope = schedule["level_schedule"]["levels"]
        .as_array()
        .and_then(|a| a.iter().find(|v| v["level_id"] == stage["level_id"]));
    let mut source_images = source["images"].as_array().cloned().unwrap_or_default();
    if let Some(meta) = retained_crop_meta {
        let i = source_images.len() + 1;
        source_images.push(json!({"image_index":i,"sha256":meta["transport_sha256"],"region_xy":meta["region_xy"],"pixel_mapping":meta["pixel_mapping"],"transport":meta["transport"],"kind":meta["kind"],"source_view_role":"unknown"}));
    }
    let source_registration=scope.map(|v|json!({"source_sha256":req.source_sha256,"level_id":v["level_id"],"registration":v["registration"],"plan_reference":v["plan_reference"],"elevation_references":v["elevation_references"],"coordinate_mode":"floor_local_mm","execution_basis":v["execution_basis"],"source_mapping_available":v["registration"]["source_transform_complete"],"direction_review_required":v["registration"]["direction_review_required"]}));
    let ledger =
        &builder["native_draft"]["binding"]["source_evidence"]["architectural_intent_ledger"];
    let review_ledger = ledger
        .is_object()
        .then(|| crate::architectural_intent::review_summary(ledger, true));
    let mut stage = stage.clone();
    if stage["current_floor_cross_level_review"].is_null() {
        if let Some(draft) = original_cp.parent().and_then(Path::parent) {
            stage["current_floor_cross_level_review"] =
                crate::reference_runner::progressive_floor::retained_cross_level_review(
                    &cp, cp_pin, &stage, draft,
                );
        }
    }
    let candidate = SupervisorCandidate {
        checkpoint: cp,
        checkpoint_sha256: cp_pin.into(),
        preview: png,
        preview_sha256: png_pin.into(),
        preview_receipt,
        preview_receipt_sha256: hash(&preview_bytes),
        document_summary: json!({"revision":native["revision"],"occurrence_count":native["occurrence_count"],"native_verified_isolated_document":true,
            "floor_stage_scope":{"current_level_id":stage["level_id"],"nominal_z_mm":stage["elevation_mm"],"next_elevation_mm":stage["next_elevation_mm"],"source_registration":source_registration,"group":stage["group"],"stage":stage,"pending_levels":levels.iter().filter(|l|l["level_id"]!=stage["level_id"]).collect::<Vec<_>>(),"partial_floors_expected":true},
            "architectural_intent_ledger":review_ledger,
            "cad_source":{"source_sha256":req.source_sha256,"source_units":source["source_units"],"resolved_units":source["resolved_units"],"source_bounds_xy":source["source_bounds_xy"],"images":source_images,"measurement_verified":false,"source_drawing_complete":false}}),
    };
    Ok(RetainedFloorReviewPlan {
        candidate,
        references: refs,
        prior_tokens: consumed,
        remaining_tokens,
        prior_elapsed_ms: elapsed,
        remaining_seconds,
        prior_provider_attempts: attempts.len(),
        supervisor_provider: required(&complete["supervisor_provider"])?.into(),
        supervisor_model: required(&complete["supervisor_model"])?.into(),
    })
}
fn write_new(path: &Path, value: &Value) -> Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| refusal("retained review receipt exists or inaccessible"))?;
    f.write_all(
        &serde_json::to_vec(value).map_err(|_| refusal("retained review receipt encoding"))?,
    )
    .and_then(|_| f.sync_all())
    .map_err(|_| refusal("retained review receipt publication"))
}
impl CompatibleHost {
    /// Owning host supplies a documented selected capability, or the same
    /// built-in Go DeepSeek documentation used by the professional route.
    pub fn review_retained_floor_once_with_selected_documentation(
        &mut self,
        req: &RetainedFloorReviewRequest,
        out: &Path,
        allow_new_review: bool,
        documentation: Option<&str>,
    ) -> Result<Value> {
        let documentation = documentation.or_else(|| {
            self.config
                .go_deepseek()
                .then_some("https://opencode.ai/docs/console/api/models/")
        });
        let capability = if self.config.provider.is_local() {
            None
        } else if let Some(doc) = documentation {
            Some(DocumentedVisionCapability::review(
                &self.config,
                1,
                doc,
                |provider, model, d| {
                    provider == self.config.provider.name()
                        && model == self.config.model
                        && d == doc
                },
            )?)
        } else {
            None
        };
        self.review_retained_floor_once(req, out, allow_new_review, capability.as_ref())
    }
    /// Explicit one-time replacement of the supervisor role only. The old
    /// builder/task/source/native pins and remaining allowance remain unchanged.
    /// The owning host must bind the newly authorized exact provider/model and
    /// its verified vision documentation; this never enables fallback.
    pub fn review_retained_floor_once_with_selected_role(
        &mut self,
        req: &RetainedFloorReviewRequest,
        out: &Path,
        allow_new_review: bool,
        approved_provider: &str,
        approved_model: &str,
        documentation: Option<&str>,
    ) -> Result<Value> {
        if !allow_new_review
            || approved_provider != self.config.provider.name()
            || approved_model != self.config.model
        {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "exact newly selected supervisor approval required",
            ));
        }
        let capability = if self.config.provider.is_local() {
            None
        } else {
            let doc = documentation.ok_or_else(|| {
                err(
                    ErrorCode::WriteNotAuthorized,
                    "new supervisor vision capability requires selected documentation",
                )
            })?;
            Some(DocumentedVisionCapability::review(
                &self.config,
                1,
                doc,
                |provider, model, d| {
                    provider == approved_provider && model == approved_model && d == doc
                },
            )?)
        };
        self.review_retained_floor_bound(
            req,
            out,
            true,
            capability.as_ref(),
            Some((approved_provider, approved_model)),
        )
    }
    pub fn review_retained_floor_once(
        &mut self,
        req: &RetainedFloorReviewRequest,
        out: &Path,
        allow_new_review: bool,
        vision: Option<&DocumentedVisionCapability>,
    ) -> Result<Value> {
        self.review_retained_floor_bound(req, out, allow_new_review, vision, None)
    }
    fn review_retained_floor_bound(
        &mut self,
        req: &RetainedFloorReviewRequest,
        out: &Path,
        allow_new_review: bool,
        vision: Option<&DocumentedVisionCapability>,
        approved_role: Option<(&str, &str)>,
    ) -> Result<Value> {
        if !allow_new_review || self.run_started || !self.receipts.is_empty() {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "explicit new retained-floor review approval required",
            ));
        }
        let plan = load_retained_floor_review(req)?;
        let role_changed = self.config.provider.name() != plan.supervisor_provider
            || self.config.model != plan.supervisor_model;
        let approved_change = approved_role
            .is_some_and(|(p, m)| p == self.config.provider.name() && m == self.config.model);
        if (role_changed && !approved_change)
            || self.config.total_limit() > plan.remaining_tokens
            || self.config.timeout.as_secs() > plan.remaining_seconds
        {
            return Err(refusal("new supervisor role or remaining budget differs"));
        }
        let parent = out
            .parent()
            .and_then(|p| fs::canonicalize(p).ok())
            .ok_or_else(|| refusal("new review parent absent"))?;
        let old = fs::canonicalize(&req.prior_professional_root)
            .map_err(|_| refusal("old review root absent"))?;
        let owner = old
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| refusal("owning runs directory absent"))?;
        if !out.is_absolute() || parent != owner {
            return Err(refusal("review output must not change prior run"));
        }
        fs::create_dir(out).map_err(|_| refusal("new independent review directory required"))?;
        let binding = json!({"schema":"tomoai.retained-floor-review-started/1","prior_complete_sha256":req.prior_complete_sha256,"source_sha256":req.source_sha256,"prompt_sha256":hash(req.original_prompt.as_bytes()),"checkpoint_sha256":plan.candidate.checkpoint_sha256,"preview_sha256":plan.candidate.preview_sha256,"prior_tokens":plan.prior_tokens,"remaining_tokens":plan.remaining_tokens,"prior_elapsed_ms":plan.prior_elapsed_ms,"remaining_seconds":plan.remaining_seconds,"prior_provider_attempts":plan.prior_provider_attempts,"prior_supervisor_provider":plan.supervisor_provider,"prior_supervisor_model":plan.supervisor_model,"selected_supervisor_provider":self.config.provider.name(),"selected_supervisor_model":self.config.model,"selected_supervisor_changed":role_changed,"automatic_replay_authorized":false});
        let claim = parent.join(format!(
            ".retained-floor-review-{}.json",
            req.prior_complete_sha256
        ));
        write_new(
            &claim,
            &json!({"schema":"tomoai.retained-floor-review-claim/1","prior_complete_sha256":req.prior_complete_sha256,"new_run_leaf":out.file_name().and_then(|n|n.to_str()),"automatic_replay_authorized":false}),
        )?;
        write_new(&out.join("started.json"), &binding)?;
        let review = self.supervise_once(
            &req.original_prompt,
            &plan.references,
            &plan.candidate,
            true,
            vision,
        );
        let value = match review {
            Ok(v) => serde_json::to_value(v).map_err(|_| refusal("retained review encoding"))?,
            Err(e) => json!({"state":"unavailable","fault":e}),
        };
        let tokens = self
            .receipts()
            .last()
            .and_then(|r| r["reported_usage"]["total_tokens"].as_u64());
        let known = !self.run_started
            || self
                .receipts()
                .last()
                .is_some_and(|r| r["usage_complete"] == true);
        let result = json!({"schema":"tomoai.retained-floor-review/1","binding":binding,"review":value,"new_provider_boundary_attempts":if self.run_started{1}else{0},"new_reported_tokens":tokens,"token_usage_complete":known,"cumulative_reported_tokens":plan.prior_tokens.saturating_add(tokens.unwrap_or(0)),"builder_replayed":false,"native_geometry_changed":false,"project_write_authorized":false,"building_complete":false,"automatic_replay_authorized":false,"provider_receipts":self.receipts()});
        write_new(&out.join("complete.json"), &result)?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires actual retained local professional run; read-only, zero provider"]
    fn actual_retained_floor_review_cold_load() {
        let e = |n| std::env::var(n).unwrap();
        let req = RetainedFloorReviewRequest {
            prior_professional_root: e("TOMOAI_RETAINED_REVIEW_ROOT").into(),
            prior_complete_sha256: e("TOMOAI_RETAINED_REVIEW_COMPLETE_SHA256"),
            source: e("TOMOAI_RETAINED_REVIEW_SOURCE").into(),
            source_sha256: e("TOMOAI_RETAINED_REVIEW_SOURCE_SHA256"),
            original_prompt: e("TOMOAI_RETAINED_REVIEW_PROMPT"),
        };
        let plan = load_retained_floor_review(&req).unwrap();
        println!("retained native {} preview {} references {} prior requests {} prior tokens {} remaining {} elapsed {} ms",plan.candidate.checkpoint_sha256,plan.candidate.preview_sha256,plan.references.len(),plan.prior_provider_attempts,plan.prior_tokens,plan.remaining_tokens,plan.prior_elapsed_ms);
    }
    #[test]
    #[ignore = "actual generic retained native draft and localhost supervisor only; consumes one new review claim"]
    fn actual_retained_floor_review_only_loopback() {
        use std::{
            collections::BTreeMap,
            io::{BufRead, BufReader},
            net::TcpListener,
        };
        fn inventory(p: &Path, m: &mut BTreeMap<PathBuf, String>) {
            for e in fs::read_dir(p).unwrap() {
                let e = e.unwrap();
                let p = e.path();
                if e.file_type().unwrap().is_dir() {
                    inventory(&p, m)
                } else {
                    m.insert(p.clone(), hash(&fs::read(p).unwrap()));
                }
            }
        }
        let e = |n| std::env::var(n).unwrap();
        let req = RetainedFloorReviewRequest {
            prior_professional_root: e("TOMOAI_RETAINED_REVIEW_ROOT").into(),
            prior_complete_sha256: e("TOMOAI_RETAINED_REVIEW_COMPLETE_SHA256"),
            source: e("TOMOAI_RETAINED_REVIEW_SOURCE").into(),
            source_sha256: e("TOMOAI_RETAINED_REVIEW_SOURCE_SHA256"),
            original_prompt: e("TOMOAI_RETAINED_REVIEW_PROMPT"),
        };
        let plan = load_retained_floor_review(&req).unwrap();
        assert_eq!(
            plan.supervisor_provider, "local",
            "fixture must never call a real provider"
        );
        let mut before = BTreeMap::new();
        inventory(&req.prior_professional_root, &mut before);
        let curl = PathBuf::from(e("TOMOAI_COMPAT_CURL"));
        let curl_pin = hash(&fs::read(&curl).unwrap());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let selected_model = "selected-visual-fixture";
        let canonical_model = "fixture/selected-visual-fixture";
        let config = || {
            CompatibleConfig::new(CompatibleProvider::Local { port }, selected_model, None, 30)
                .unwrap()
                .with_documented_reported_alias(canonical_model)
                .unwrap()
                .with_json_prompt_only()
                .with_max_task_tokens(plan.remaining_tokens)
                .unwrap()
        };
        let mut host = CompatibleHost::new(
            config(),
            curl.clone(),
            curl_pin.clone(),
            true,
            CancelToken::default(),
        )
        .unwrap();
        let output = req
            .prior_professional_root
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!("retained-floor-review-test-{}", std::process::id()));
        assert!(host
            .review_retained_floor_once_with_selected_documentation(&req, &output, false, None)
            .is_err());
        assert!(
            host.review_retained_floor_once_with_selected_documentation(&req, &output, true, None)
                .is_err(),
            "same-role adapter cannot silently switch"
        );
        assert!(host
            .review_retained_floor_once_with_selected_role(
                &req,
                &output,
                true,
                "local",
                "not-selected-model",
                None
            )
            .is_err());
        assert!(host.receipts().is_empty() && !output.exists());
        let uri = |p: &Path| {
            format!(
                "data:image/png;base64,{}",
                vision::base64(&fs::read(p).unwrap())
            )
        };
        let mut expected = plan
            .references
            .iter()
            .map(|(p, _)| uri(p))
            .collect::<Vec<_>>();
        expected.push(uri(&plan.candidate.preview));
        let model = selected_model.to_owned();
        let prompt = req.original_prompt.clone();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(25)))
                .unwrap();
            let mut reader = BufReader::new(&mut socket);
            let mut len = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse::<usize>().unwrap();
                }
            }
            let mut bytes = vec![0; len];
            reader.read_exact(&mut bytes).unwrap();
            let frame: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(frame["model"], model);
            assert!(frame["tools"].is_null());
            assert!(frame["response_format"].is_null());
            let content = frame["messages"][1]["content"].as_array().unwrap();
            assert!(content[0]["text"].as_str().unwrap().contains(&prompt));
            let sent = content
                .iter()
                .filter_map(|v| v["image_url"]["url"].as_str())
                .collect::<Vec<_>>();
            assert_eq!(sent.last().copied(), expected.last().map(String::as_str));
            assert_eq!(sent.len(), expected.len());
            assert!(expected.iter().all(|s| sent.contains(&s.as_str())));
            let advice=json!({"decision":"accept","deviations":[],"local_corrections":[],"user_question":null}).to_string();
            let c = json!({"object":"chat.completion.chunk","id":"local-retained-floor-review","model":canonical_model,"choices":[{"index":0,"delta":{"content":advice},"finish_reason":"stop"}]});
            let u = json!({"object":"chat.completion.chunk","id":"local-retained-floor-review","model":canonical_model,"choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
            let body = format!("data: {c}\n\ndata: {u}\n\ndata: [DONE]\n\n");
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        });
        let result = host
            .review_retained_floor_once_with_selected_role(
                &req,
                &output,
                true,
                "local",
                selected_model,
                None,
            )
            .unwrap();
        server.join().unwrap();
        assert_eq!(result["review"]["decision"], "accept");
        assert_eq!(
            result["binding"]["prior_supervisor_model"],
            plan.supervisor_model
        );
        assert_eq!(
            result["binding"]["selected_supervisor_model"],
            selected_model
        );
        assert_eq!(result["binding"]["selected_supervisor_changed"], true);
        assert_eq!(
            result["provider_receipts"][0]["response"]["model"],
            canonical_model
        );
        assert_eq!(result["new_provider_boundary_attempts"], 1);
        assert_eq!(result["new_reported_tokens"], 130);
        assert_eq!(
            result["cumulative_reported_tokens"],
            plan.prior_tokens + 130
        );
        assert_eq!(result["token_usage_complete"], true);
        assert_eq!(result["builder_replayed"], false);
        assert_eq!(result["native_geometry_changed"], false);
        assert_eq!(result["building_complete"], false);
        assert_eq!(result["project_write_authorized"], false);
        let mut after = BTreeMap::new();
        inventory(&req.prior_professional_root, &mut after);
        assert_eq!(before, after);
        assert_eq!(hash(&fs::read(&req.source).unwrap()), req.source_sha256);
        let mut retry =
            CompatibleHost::new(config(), curl, curl_pin, true, CancelToken::default()).unwrap();
        let retry_out = output.with_extension("retry");
        assert!(retry
            .review_retained_floor_once_with_selected_role(
                &req,
                &retry_out,
                true,
                "local",
                selected_model,
                None
            )
            .is_err());
        assert!(retry.receipts().is_empty());
        println!("retained independent review proof {}", output.display());
    }
}
