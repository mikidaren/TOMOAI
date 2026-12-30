use crate::{
    local_cad_source::{digest_local_drawing_source, MAX_LOCAL_DXF_PAGED_SOURCE_BYTES},
    reference_runner::digest_file,
    source_resolution_policy::SourceResolutionMode,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

pub const TOOL: &str = "tomoai_reconstruct_dxf_case";

/// Only the application owner constructs this binding. Paths and grants are
/// never tool arguments. The existing case engine supports one architecture
/// and one structure drawing with declared or shared instruction units.
pub struct DxfCaseSource {
    pub path: PathBuf,
    pub sha256: String,
}

pub struct DxfCaseBinding {
    pub architecture: DxfCaseSource,
    pub structure: DxfCaseSource,
    pub instruction: String,
    pub shared_units: Option<String>,
    pub native: PathBuf,
    pub native_sha256: String,
    pub export_native: Option<(PathBuf, String)>,
    pub out: PathBuf,
    pub axis_match_tolerance_mm: f64,
    pub source_time_budget_seconds: u64,
    pub adjustable_window_sill_concept_mm: Option<i64>,
    pub allow_isolated_draft: bool,
    pub allow_local_preview: bool,
}

fn bad(message: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}
fn read(path: &Path) -> Result<Value> {
    serde_json::from_reader(std::io::BufReader::new(
        fs::File::open(path).map_err(|_| bad("case artifact unavailable"))?,
    ))
    .map_err(|_| bad("case artifact JSON unavailable"))
}
fn pin(path: &Path) -> Result<String> {
    digest_file(path, u64::MAX)
}

pub fn tool_schema() -> Value {
    json!({"type":"object","properties":{
        "operation":{"enum":["start","read","continue","registration_catalog","registration_inspect","source_scope_image","native_preview_image"],"description":"If source registration is unresolved, read registration_catalog to list actual scoped evidence, then registration_inspect to examine a single source_id/scope_id. Both are read-only, including after a source-only outcome. No paths or invented transforms. Continue remains limited to a paused completed stage."},
        "source_id":{"enum":["architectural","structural"]},
        "scope_id":{"type":"string"},
        "offset":{"type":"integer","minimum":0},
        "limit":{"type":"integer","minimum":1,"maximum":32},
        "stop_after":{"enum":["sources","registration","vertical-append","complete"]}
    },"required":["operation"],"additionalProperties":false})
}

pub struct DxfCaseSession {
    binding: DxfCaseBinding,
    request: Value,
    pending: Option<Receiver<Result<Value>>>,
    latest: Option<Value>,
    source_images_granted: bool,
    preview_images_granted: bool,
    latest_visual: Option<Value>,
}

impl DxfCaseSession {
    /// A new directory contains only the two exact selected source copies and
    /// the owner's instruction. Reopening the same owner binding verifies the
    /// copies and can continue the existing case, not regenerate earlier stages.
    pub fn open(binding: DxfCaseBinding) -> Result<Self> {
        Self::open_with_source_resolution_mode(binding, SourceResolutionMode::StrictReview)
    }

    /// Host-owned source completion policy. The model cannot change it;
    /// omission is byte-compatible with old strict request identities.
    pub fn open_with_source_resolution_mode(
        binding: DxfCaseBinding,
        mode: SourceResolutionMode,
    ) -> Result<Self> {
        if !binding.allow_isolated_draft
            || !binding.out.is_absolute()
            || !binding.native.is_absolute()
            || binding.instruction.trim().is_empty()
            || binding.source_time_budget_seconds == 0
            || binding
                .adjustable_window_sill_concept_mm
                .is_some_and(|v| v < 0)
            || !binding.axis_match_tolerance_mm.is_finite()
            || binding.axis_match_tolerance_mm <= 0.
            || binding
                .shared_units
                .as_deref()
                .is_some_and(|u| !matches!(u, "mm" | "cm" | "m"))
        {
            return Err(bad(
                "explicit owner source-case and isolated draft binding required",
            ));
        }
        let case = binding.out.join("case");
        let input = case.join("input");
        let mut instruction = binding.instruction.clone();
        if let Some(unit) = &binding.shared_units {
            instruction.push_str(&format!("\nDrawing units: {unit}.\n"));
        }
        let fresh = !binding.out.exists();
        if fresh {
            fs::create_dir(&binding.out).map_err(|_| bad("isolated case root unavailable"))?;
            fs::create_dir_all(&input).map_err(|_| bad("isolated case inputs unavailable"))?;
            fs::write(case.join("instruction.md"), instruction.as_bytes())
                .map_err(|_| bad("owner instruction copy unavailable"))?;
        } else if fs::read(case.join("instruction.md")).ok().as_deref()
            != Some(instruction.as_bytes())
        {
            return Err(bad("retained owner instruction differs"));
        }
        for (source, leaf) in [
            (&binding.architecture, "architecture.dxf"),
            (&binding.structure, "structure.dxf"),
        ] {
            if digest_local_drawing_source(&source.path, MAX_LOCAL_DXF_PAGED_SOURCE_BYTES)?
                != source.sha256
            {
                return Err(bad("selected source pin differs"));
            }
            let target = input.join(leaf);
            if fresh {
                fs::copy(&source.path, &target).map_err(|_| bad("source copy unavailable"))?;
            }
            if pin(&target)? != source.sha256 {
                return Err(bad("isolated source copy differs"));
            }
        }
        // No other DXF or evaluator material may enter the owner-selected case.
        if fs::read_dir(&input)
            .map_err(|_| bad("case inputs unavailable"))?
            .count()
            != 2
        {
            return Err(bad("case inputs must contain only the two selected DXFs"));
        }
        let mut request = json!({
            "schema":"tomoai.dxf-reconstruct-case-request/1",
            "case_root":case,"out":binding.out.join("pipeline"),
            "native":binding.native,"native_sha256":binding.native_sha256,
            "axis_match_tolerance_mm":binding.axis_match_tolerance_mm,
            "source_time_budget_seconds":binding.source_time_budget_seconds,
            "allow_isolated_draft":true
        });
        if mode.permits_autonomous_draft() {
            request["source_resolution_mode"] = json!(mode);
        }
        if let Some(sill) = binding.adjustable_window_sill_concept_mm {
            request["adjustable_window_sill_concept_mm"] = json!(sill);
        }
        if let Some((path, sha)) = &binding.export_native {
            request["export_native"] = json!(path);
            request["export_native_sha256"] = json!(sha);
        }
        if pin(&binding.native)? != binding.native_sha256 {
            return Err(bad("owner native carrier pin differs"));
        }
        let latest = if fresh {
            None
        } else {
            // Completed summaries are immutable artifacts of the same existing
            // orchestrator. Do not infer a result from an unfinished stage.
            let pipeline = binding.out.join("pipeline");
            let mut summaries = fs::read_dir(&pipeline)
                .map_err(|_| bad("retained case has no completed summary"))?
                .filter_map(|e| e.ok())
                .filter(|e| {
                    e.file_name()
                        .to_str()
                        .is_some_and(|n| n.starts_with("summary-") && n.ends_with(".json"))
                })
                .map(|e| e.path())
                .collect::<Vec<_>>();
            summaries.sort();
            let path = summaries
                .pop()
                .ok_or_else(|| bad("retained case outcome unresolved"))?;
            // Use the existing exact continuation identity before any new work.
            let previous = read(&pipeline.join("request.json"))?;
            if previous["request"] != request {
                return Err(bad("retained case request differs"));
            }
            let summary = read(&path)?;
            Some(project_host_status(&binding.out, summary)?)
        };
        Ok(Self {
            binding,
            request,
            pending: None,
            latest,
            source_images_granted: false,
            preview_images_granted: false,
            latest_visual: None,
        })
    }

    pub fn host_status(&mut self) -> Value {
        if let Some(pending) = &self.pending {
            match pending.try_recv() {
                Err(TryRecvError::Empty) => return self.running(),
                other => {
                    self.pending = None;
                    self.latest = Some(match other {
                        Ok(Ok(status)) => status,
                        Ok(Err(fault)) => {
                            json!({"state":"unknown_no_replay","fault":fault,"project_write_authorized":false})
                        }
                        _ => json!({"state":"unknown_no_replay","project_write_authorized":false}),
                    });
                }
            }
        }
        let mut status = self.latest.clone().unwrap_or_else(
            || json!({"state":"source_case_ready","project_write_authorized":false}),
        );
        status["source_resolution_mode"] =
            json!(SourceResolutionMode::from_request(&self.request).unwrap_or_default());
        status["latest_visual"] = json!(self.latest_visual);
        status
    }

    /// Trusted host grants, not model tool parameters. No image egress by default.
    pub(crate) fn enable_visual_requests(&mut self, source: bool, preview: bool) {
        self.source_images_granted = source;
        self.preview_images_granted = preview;
    }

    fn request_visual(&mut self, status: &Value, args: &Value, operation: &str) -> Result<Value> {
        if status["state"] == "running"
            || args.get("stop_after").is_some()
            || args.get("offset").is_some()
            || args.get("limit").is_some()
        {
            return Err(bad(
                "visual evidence requires a completed source or native preview",
            ));
        }
        let (path, pin_value, receipt, model) = if operation == "source_scope_image" {
            if !self.source_images_granted {
                return Err(Fault::new(
                    ErrorCode::WriteNotAuthorized,
                    "source image vision not granted",
                ));
            }
            let source = args["source_id"]
                .as_str()
                .ok_or_else(|| bad("actual source ID required"))?;
            let scope = args["scope_id"]
                .as_str()
                .ok_or_else(|| bad("actual scope ID required"))?;
            let row = status["registration_catalog"]["scopes"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|v| v["card"]["source_id"] == source && v["card"]["scope_id"] == scope)
                .ok_or_else(|| bad("actual source scope not in bound catalog"))?;
            let ip: crate::dxf_sheet_registration::InventoryPin =
                serde_json::from_value(row["inventory_pin"].clone())
                    .map_err(|_| bad("actual scope inventory unavailable"))?;
            let id = crate::agent_loop::hash(
                &serde_json::to_vec(&json!([ip.inventory_sha256, scope])).unwrap_or_default(),
            );
            let out = self.binding.out.join(format!("source-scope-visual-{id}"));
            let receipt = if out.exists() {
                read(&out.join("receipt.json"))?
            } else {
                crate::dxf_source_visual_roi::capture_dxf_source_scope(
                    &ip,
                    &self.binding.native,
                    &self.binding.native_sha256,
                    scope,
                    &out,
                    1200,
                    800,
                )?
            };
            let path = out.join("source-roi.png");
            let pin_value = receipt["png_sha256"]
                .as_str()
                .ok_or_else(|| bad("actual source raster pin missing"))?
                .to_owned();
            if receipt["schema"] != "tomoai.dxf-source-roi-visual/1"
                || receipt["scope_id"] != scope
                || receipt["source_id"] != source
                || receipt["inventory_sha256"] != ip.inventory_sha256
                || receipt["source_sha256"] != ip.source_sha256
                || pin(&path)? != pin_value
                || pin(&out.join("legend.json"))? != receipt["legend_sha256"].as_str().unwrap_or("")
            {
                return Err(bad("retained source image receipt differs"));
            }
            let legend=receipt["compact_label_legend"]["rows"].as_array().into_iter().flatten().map(|r|{
                let text=r["text"].as_str().filter(|s|!s.contains('\\')&&!s.starts_with('/')&&!s.contains("://"));
                json!({"label_evidence_id":r["label_evidence_id"],"anchor_pixel":r["anchor_pixel"],"anchor_normalized":r["anchor_normalized"],"text":text,"text_truncated":r["text_truncated"]})
            }).collect::<Vec<_>>();
            let model = json!({"kind":"source_scope_raster","source_id":source,"scope_id":scope,"scope_basis":receipt["scope_basis"],
                "image_sha256":pin_value,"pixel_dimensions":[receipt["width"],receipt["height"]],"source_units":receipt["source_units"],
                "rasterized_curve_count":receipt["rasterized_curve_count"],"actual_label_anchor_count":receipt["actual_label_anchor_count"],
                "outside_region_curve_count":receipt["outside_region_curve_count"],"unlocated_label_count":receipt["unlocated_label_count"],
                "text_glyphs_rendered":false,"label_legend":legend,"remaining_in_pinned_legend":receipt["compact_label_legend"]["remaining_in_pinned_legend"],
                "visual_basis":"Actual local DXF XY strokes and source label anchors, not calibrated survey or new geometry."});
            (path, pin_value, receipt, model)
        } else {
            if !self.preview_images_granted {
                return Err(Fault::new(
                    ErrorCode::WriteNotAuthorized,
                    "native preview image vision not granted",
                ));
            }
            if args.get("source_id").is_some() || args.get("scope_id").is_some() {
                return Err(bad("native preview uses current actual checkpoint only"));
            }
            let leaf = status["preview_leaf"]
                .as_str()
                .ok_or_else(|| bad("actual native preview unavailable"))?;
            let path = self.binding.out.join(leaf);
            let pin_value = status["preview_sha256"]
                .as_str()
                .ok_or_else(|| bad("actual preview pin unavailable"))?
                .to_owned();
            if status["native_preview_state"] != "captured" || pin(&path)? != pin_value {
                return Err(bad("actual native preview differs"));
            }
            let receipt = read(
                &path
                    .parent()
                    .ok_or_else(|| bad("native preview parent"))?
                    .join("complete.json"),
            )?;
            if receipt["png_sha256"] != pin_value
                || receipt["checkpoint_sha256"] != status["checkpoint_sha256"]
            {
                return Err(bad("current native preview receipt differs"));
            }
            let model = json!({"kind":"native_draft_preview","image_sha256":pin_value,"checkpoint_sha256":status["checkpoint_sha256"],
                "native_revision":status["native_revision"],"occurrence_count":status["occurrence_count"],"visual_basis":"Actual isolated native draft comparison, not an architectural source drawing or proof of survey accuracy."});
            (path, pin_value, receipt, model)
        };
        let id = crate::agent_loop::hash(&serde_json::to_vec(&receipt).unwrap_or_default());
        self.latest_visual = Some(
            json!({"visual_receipt_id":id,"image_path":path,"image_sha256":pin_value,"receipt":receipt}),
        );
        Ok(
            json!({"schema":"tomoai.dxf-case-visual-result/1","state":"actual_pinned_image_ready_for_next_authorized_request","visual_receipt_id":id,
            "image":model,"provider_delivery_verified":false,"measurement_verified":false,"project_write_authorized":false}),
        )
    }

    fn running(&self) -> Value {
        let dir = self.binding.out.join("pipeline");
        let stages = fs::read_dir(dir)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok())
            .filter(|e| {
                e.file_name().to_str().is_some_and(|n| {
                    n.ends_with(".json") && !n.starts_with("summary-") && n != "request.json"
                })
            })
            .filter_map(|e| read(&e.path()).ok())
            .filter(|v| v["stage"].is_string())
            .map(|v| json!({"stage":v["stage"],"state":v["state"],"receipt_state":v["receipt_state"]}))
            .collect::<Vec<_>>();
        json!({"state":"running","phase":"deterministic_source_case","completed_stage_receipts":stages,
            "source_resolution_mode":SourceResolutionMode::from_request(&self.request).unwrap_or_default(),"project_write_authorized":false})
    }

    pub fn query(&mut self, args: &Value) -> Result<Value> {
        if args.as_object().is_none_or(|o| {
            o.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "operation" | "stop_after" | "source_id" | "scope_id" | "offset" | "limit"
                )
            })
        }) {
            return Err(bad("only case operation and stage boundary are accepted"));
        }
        let state = self.host_status();
        let operation = args["operation"]
            .as_str()
            .ok_or_else(|| bad("source case operation required"))?;
        if matches!(operation, "source_scope_image" | "native_preview_image") {
            return self.request_visual(&state, args, operation);
        }
        if matches!(operation, "registration_catalog" | "registration_inspect") {
            return registration_query(&state, args);
        }
        if ["source_id", "scope_id", "offset", "limit"]
            .iter()
            .any(|key| args.get(*key).is_some())
        {
            return Err(bad(
                "registration selectors require a registration inspection operation",
            ));
        }
        if operation == "read" {
            if args.get("stop_after").is_some() {
                return Err(bad("read does not select a stage boundary"));
            }
            return Ok(model_status(&state));
        }
        if !((operation == "start" && state["state"] == "source_case_ready")
            || (operation == "continue" && state["state"] == "case_paused_at_completed_stage"))
        {
            return Err(bad("case must be new or paused at a completed stage"));
        }
        let mut request = self.request.clone();
        match args.get("stop_after") {
            None => {}
            Some(v) if v == "complete" => {}
            Some(v)
                if matches!(
                    v.as_str(),
                    Some("sources" | "registration" | "vertical-append")
                ) =>
            {
                request["stop_after_stage"] = v.clone();
            }
            _ => return Err(bad("unsupported case stage boundary")),
        }
        self.launch(request)
    }

    /// Trusted owner UI/CLI boundary only, never a model tool argument. A
    /// repaired source successor is a host-produced pinned receipt under the
    /// same isolated case. An explicit ambiguous scope requires owner consent;
    /// if no scope is supplied the engine may select only its own unique match.
    pub fn resume_registration_from_owner(
        &mut self,
        confirmed_scope_id: Option<&str>,
        owner_confirmed: bool,
        source_successor: Option<(PathBuf, String)>,
    ) -> Result<Value> {
        let status = self.host_status();
        if !matches!(
            status["state"].as_str(),
            Some("source_evidence_only" | "case_registration_selection_required")
        ) {
            return Err(bad(
                "case registration is not awaiting source evidence or owner selection",
            ));
        }
        if confirmed_scope_id.is_some() && !owner_confirmed {
            return Err(bad(
                "ambiguous source registration needs explicit owner confirmation",
            ));
        }
        if confirmed_scope_id.is_none() && source_successor.is_none() {
            return Err(bad(
                "actual owner selection or repaired source receipt required",
            ));
        }
        let mut selection = json!({});
        if let Some(id) = confirmed_scope_id {
            selection["reference_scope_id"] = json!(id);
        }
        if let Some((path, sha)) = source_successor {
            if pinned_case_json(&self.binding.out, &path, &json!(sha)).is_none() {
                return Err(bad(
                    "host successor must be an actual pinned receipt inside the isolated case",
                ));
            }
            selection["source_successor"] = json!({"case_result":path,"case_result_sha256":sha});
        }
        let mut request = self.request.clone();
        request["registration_selection"] = selection;
        request["stop_after_stage"] = json!("registration");
        self.launch(request)
    }

    fn launch(&mut self, request: Value) -> Result<Value> {
        let out = self.binding.out.clone();
        let renderer = self.binding.native.clone();
        let sha = self.binding.native_sha256.clone();
        let preview = self.binding.allow_local_preview;
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let result = (|| -> Result<Value> {
                let bytes =
                    serde_json::to_vec(&request).map_err(|_| bad("case request encoding"))?;
                let summary = crate::dxf_reconstruct_case::run_reconstructed_case_request(&bytes)?;
                let mut status = project_host_status(&out, summary)?;
                if preview && status["checkpoint_leaf"].is_string() {
                    let cp = out.join(status["checkpoint_leaf"].as_str().unwrap());
                    let leaf = format!("preview-{}", status["checkpoint_sha256"].as_str().unwrap());
                    match crate::native_preview_capture::capture_local_preview(
                        &cp,
                        status["checkpoint_sha256"].as_str().unwrap(),
                        &renderer,
                        &sha,
                        &out.join(&leaf),
                        status["native_revision"].as_u64().unwrap(),
                        status["occurrence_count"].as_u64().unwrap(),
                        true,
                    ) {
                        Ok(receipt) => {
                            status["preview_leaf"] = json!(format!("{leaf}/preview.png"));
                            status["preview_sha256"] = receipt["png_sha256"].clone();
                            status["native_preview_state"] = json!("captured");
                        }
                        Err(fault) => {
                            status["native_preview_state"] = json!("not_verified");
                            status["preview_fault"] = json!(fault);
                        }
                    }
                }
                Ok(status)
            })();
            let _ = tx.send(result);
        });
        self.pending = Some(rx);
        Ok(model_status(&self.running()))
    }
}

fn project_host_status(out: &Path, summary: Value) -> Result<Value> {
    if summary["schema"] != "tomoai.dxf-reconstructed-case/1" || summary["provider_calls"] != 0 {
        return Err(bad("actual source case summary required"));
    }
    let evidence = compact_case_evidence(out, &summary);
    let registration = registration_catalog(out, &summary);
    let mut status = json!({"state":summary["state"],"phase":"terminal",
        "geometry_kind":"dxf_reconstructed_case","provider_mode":"local_deterministic",
        "actual_remote_model_calls":0,"provider_boundary_attempts":0,"reported_tokens":0,
        "source_resolution_mode":summary["source_resolution_mode"],
        "source_assumptions":summary["source_assumptions"],
        "design_confirmation_notices":summary["design_confirmation_notices"],
        "project_write_authorized":false,"append_eligible":false,"native_preview_state":"not_started",
        "case_summary":summary,"compact_source_evidence":evidence,"registration_catalog":registration});
    let head = &status["case_summary"]["native_head"];
    if head.is_object() {
        let cp = PathBuf::from(
            head["checkpoint_path"]
                .as_str()
                .ok_or_else(|| bad("case checkpoint missing"))?,
        );
        let receipt_path = PathBuf::from(
            head["receipt_path"]
                .as_str()
                .ok_or_else(|| bad("case receipt missing"))?,
        );
        let rel = cp
            .strip_prefix(out)
            .map_err(|_| bad("case checkpoint outside isolated owner directory"))?;
        if !receipt_path.starts_with(out)
            || pin(&cp)? != head["checkpoint_sha256"].as_str().unwrap_or("")
            || pin(&receipt_path)? != head["receipt_sha256"].as_str().unwrap_or("")
        {
            return Err(bad("case native head pin differs"));
        }
        let receipt = read(&receipt_path)?;
        if receipt["native_graph_verified"] != true
            || receipt["native_checkpoint_sha256"] != head["checkpoint_sha256"]
            || receipt["native_revision"].as_u64().is_none()
            || receipt["actual_native_occurrence_count"] != head["native_occurrence_count"]
        {
            return Err(bad("case native head not verified"));
        }
        let cp_pin = head["checkpoint_sha256"].clone();
        status["checkpoint_leaf"] = json!(rel.to_string_lossy().replace('\\', "/"));
        status["checkpoint_sha256"] = cp_pin;
        status["native_revision"] = receipt["native_revision"].clone();
        status["occurrence_count"] = receipt["actual_native_occurrence_count"].clone();
        status["native_component_review"] = compact_native_head_review(&receipt, |stage| {
            pinned_case_json(
                out,
                Path::new(stage["component_draft_path"].as_str()?),
                &stage["component_draft_sha256"],
            )
        })
        .unwrap_or_else(|| json!({"state":"active_component_detail_unavailable"}));
        status["append_eligible"] = json!(true);
    }
    Ok(status)
}

// The provider sees only the actual stage state and compact notice summaries.
// Actual paths, source text, full receipt and checkpoint remain host-only.
pub(crate) fn model_status(status: &Value) -> Value {
    let summary = &status["case_summary"];
    let stages = summary["stages"].as_array().into_iter().flatten()
        .map(|r| json!({"stage":r["stage"],"state":r["state"],"receipt_state":r["receipt_state"],"native_geometry_written":r["native_geometry_written"],"unresolved_candidate_count":r["unresolved_candidate_count"]}))
        .collect::<Vec<_>>();
    let notices = status["design_confirmation_notices"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|n| {
            json!({"kind":n["kind"],"classification":n["classification"],
            "confirmation_required":n["confirmation_required"].as_bool().or_else(||n["requires_architect_confirmation"].as_bool()),"action":notice_token(&n["action"]),"nominal_sill_mm":n["nominal_sill_mm"],"actual_sill_verified":n["actual_sill_verified"]})
        })
        .collect::<Vec<_>>();
    json!({"schema":"tomoai.dxf-case-tool-result/1","state":status["state"],
        "execution":"local_deterministic_source_engine","provider_calls":0,
        "stages":if status["state"]=="running"{status["completed_stage_receipts"].clone()}else{json!(stages)},
        "logical_component_count":summary["native_head"]["logical_component_count"],
        "native_occurrence_count":summary["native_head"]["native_occurrence_count"],
        "native_component_review":status["native_component_review"],
        "source_resolution_mode":status["source_resolution_mode"].as_str().unwrap_or("strict_review"),
        "source_resolution_receipt_mode":summary["source_resolution_mode"],
        "source_assumption_review":compact_assumptions(&status["source_assumptions"]),
        "design_confirmation_notices":notices,"compact_source_evidence":status["compact_source_evidence"],
        "registration_review":status["registration_catalog"]["review"],"native_preview_state":status["native_preview_state"],
        "measurement_verified":false,"physical_registration_verified":false,
        "complete_reconstruction_claim":false,"project_write_authorized":false,
        "owner_append_confirmation_required":true})
}

// Read only the already-pinned case stage artifacts. A missing source detail
// must not make a valid native draft unusable or create a speculative identity.
fn pinned_case_json(root: &Path, path: &Path, expected: &Value) -> Option<Value> {
    let actual = fs::canonicalize(path).ok()?;
    if !actual.starts_with(fs::canonicalize(root).ok()?)
        || pin(&actual).ok()? != expected.as_str()?
    {
        return None;
    }
    read(&actual).ok()
}

// Only compact, explicit assumption receipts from the actual case; raw source
// references and the host's physical file paths stay local.
fn compact_assumptions(value: &Value) -> Value {
    let rows = value.as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut groups = BTreeMap::<
        (
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<bool>,
            Option<bool>,
        ),
        (usize, usize, BTreeSet<String>),
    >::new();
    for row in rows {
        let basis = notice_token(&row["basis"]).unwrap_or("unclassified");
        let confidence = notice_token(&row["confidence"]).unwrap_or("unclassified");
        let disposition = notice_token(&row["disposition"]).unwrap_or("unclassified");
        let stage = notice_token(&row["source_stage"]).map(str::to_owned);
        // Local engine's authored explanation, not source text; suppress
        // potential path-bearing strings from an unexpected receipt.
        let summary = row["assumption_summary"]
            .as_str()
            .filter(|s| {
                s.len() <= 512
                    && !s.contains('/')
                    && !s.contains('\\')
                    && !s.chars().any(char::is_control)
            })
            .map(str::to_owned);
        let entry = groups
            .entry((
                basis.to_owned(),
                confidence.to_owned(),
                disposition.to_owned(),
                stage,
                summary,
                row["assumed"].as_bool(),
                row["review_notice"].as_bool(),
            ))
            .or_default();
        entry.0 += 1;
        for source_ref in row["source_refs"].as_array().into_iter().flatten() {
            entry.1 += 1;
            if entry.2.len() < 4 {
                entry.2.insert(crate::agent_loop::hash(
                    &serde_json::to_vec(source_ref).unwrap_or_default(),
                ));
            }
        }
    }
    json!({"state":if value.is_array(){"actual_case_assumption_receipts"}else{"assumption_receipts_not_reported"},"actual_assumption_receipt_rows":if value.is_array(){Some(rows.len())}else{None},"groups":groups.into_iter().map(|((basis,confidence,disposition,stage,summary,assumed,review_notice),(count,refs,opaque))|json!({
        "basis":basis,"confidence":confidence,"disposition":disposition,"source_stage":stage,"assumption_summary":summary,"assumed":assumed,"review_notice":review_notice,
        "actual_assumption_rows":count,"source_ref_count":refs,"source_evidence_id_examples":opaque,
        "measurement_verified":false,"project_write_authorized":false
    })).collect::<Vec<_>>()})
}

// Native head rows reference immutable per-stage draft receipts, including
// the actual joint and family drafts nested inside wrapper stages. Count
// surviving classes from the head, not from stage completion or hypotheses.
fn notice_token(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 128
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}

fn compact_native_head_review(
    head: &Value,
    mut draft_for: impl FnMut(&Value) -> Option<Value>,
) -> Option<Value> {
    if head["schema"] != "tomoai.dxf-progressive-component-draft/1"
        || head["native_graph_verified"] != true
    {
        return None;
    }
    let retired = head["retired_components"]
        .as_array()?
        .iter()
        .map(|r| Some((r["stage_id"].as_str()?, r["component_id"].as_str()?)))
        .collect::<Option<BTreeSet<_>>>()?;
    let mut classes = BTreeMap::<String, (usize, usize)>::new();
    let mut reasons = BTreeMap::<(String, String), usize>::new();
    let mut notices = BTreeMap::<(String, String, Option<String>, Option<bool>), usize>::new();
    let mut unknown = BTreeMap::<(String, String), usize>::new();
    let mut flags = BTreeSet::new();
    let mut active = BTreeSet::new();
    for stage in head["stages"].as_array()? {
        let stage_id = stage["stage_id"].as_str()?;
        let draft = draft_for(stage)?;
        if draft["schema"] != "tomoai.dxf-component-draft/1"
            || draft["native_geometry_written"] != true
            || draft["native_checkpoint_sha256"] != stage["checkpoint_sha256"]
        {
            return None;
        }
        let mut bindings = BTreeMap::<&str, usize>::new();
        for binding in stage["occurrence_bindings"].as_array()? {
            let id = binding["component_id"].as_str()?;
            if !retired.contains(&(stage_id, id)) {
                if binding["identity_verified"] != true {
                    return None;
                }
                *bindings.entry(id).or_default() += 1;
            }
        }
        for c in draft["accepted_component_candidates"].as_array()? {
            let id = c["component_id"].as_str()?;
            if retired.contains(&(stage_id, id)) {
                continue;
            }
            let count = bindings.remove(id)?;
            if !active.insert(id.to_owned()) {
                return None;
            }
            let class = notice_token(&c["class"])?;
            let entry = classes.entry(class.to_owned()).or_default();
            entry.0 += 1;
            entry.1 += count;
            // Native generation does not verify these source interpretations.
            let witness = &c["vertical_datum_evidence"]["source_witness"];
            for field in [
                "ascent_verified",
                "finished_elevations_verified",
                "rail_role_verified",
                "headroom_verified",
            ] {
                if witness[field] == false {
                    *unknown
                        .entry((class.to_owned(), field.to_owned()))
                        .or_default() += 1;
                }
            }
            if class == "stair" && witness["headroom_verified"].is_null() {
                *unknown
                    .entry((
                        class.to_owned(),
                        "headroom_verification_not_reported".to_owned(),
                    ))
                    .or_default() += 1;
            }
            if c["native_family_relation"]["external_support_faces_verified"] == false {
                *unknown
                    .entry((
                        class.to_owned(),
                        "external_support_faces_verified".to_owned(),
                    ))
                    .or_default() += 1;
            }
        }
        if !bindings.is_empty() {
            return None;
        }
        for row in draft["unresolved_component_candidates"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let raw_class = candidate_class(row);
            let class = notice_token(&json!(raw_class))
                .unwrap_or("unknown_or_ambiguous")
                .to_owned();
            let reason = notice_token(&row["reason"]).unwrap_or("unresolved_source_evidence");
            *reasons.entry((class, reason.to_owned())).or_default() += 1;
        }
        for row in draft["design_confirmation_notices"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let kind = notice_token(&row["kind"]).unwrap_or("source_review");
            let classification =
                notice_token(&row["classification"]).unwrap_or("unclassified_review");
            let action = notice_token(&row["action"]).map(str::to_owned);
            let confirmation = row["confirmation_required"]
                .as_bool()
                .or_else(|| row["requires_architect_confirmation"].as_bool());
            *notices
                .entry((
                    kind.to_owned(),
                    classification.to_owned(),
                    action,
                    confirmation,
                ))
                .or_default() += 1;
        }
        for flag in [
            "joint_material_partition_verified",
            "actual_foundation_material_clearance_verified",
        ] {
            if draft[flag] == true {
                flags.insert(flag);
            }
        }
    }
    let logical = classes.values().map(|v| v.0).sum::<usize>();
    let native = classes.values().map(|v| v.1).sum::<usize>();
    if Some(logical as u64) != head["logical_component_count"].as_u64()
        || Some(native as u64) != head["actual_native_occurrence_count"].as_u64()
    {
        return None;
    }
    Some(json!({"state":"actual_active_native_components_verified",
        "logical_component_count":logical,"native_occurrence_count":native,
        "classes":classes.into_iter().map(|(class,(logical,native))|json!({"class":class,"logical_count":logical,"native_occurrence_count":native})).collect::<Vec<_>>(),
        "retired_logical_component_count":retired.len(),"actual_stage_material_verifications":flags,
        "retained_source_review_rows_by_class_reason":reasons.into_iter().map(|((class,reason),n)|json!({"class":class,"reason":reason,"raw_candidate_rows":n})).collect::<Vec<_>>(),
        "raw_review_rows_are_not_physical_missing_component_count":true,
        "source_notice_groups":notices.into_iter().map(|((kind,classification,action,confirmation),count)|json!({"kind":kind,"classification":classification,"action":action,"confirmation_required":confirmation,"source_notice_count":count})).collect::<Vec<_>>(),
        "actual_unverified_family_fields":unknown.into_iter().map(|((class,field),n)|json!({"class":class,"field":field,"verification_state":if field.ends_with("_not_reported"){"not_reported"}else{"not_verified"},"logical_count":n})).collect::<Vec<_>>(),
        "engineering_completion_verified":false}))
}

// Registration is a read-only projection of completed source receipts. The
// inventory pin authenticates the actual locators, without re-reading every
// native page on each provider turn. No transform or source coordinates leave
// this projection; actual selection remains the source engine's responsibility.
fn registration_catalog(root: &Path, summary: &Value) -> Value {
    let artifact = |stage: &str| {
        let row = summary["stages"]
            .as_array()?
            .iter()
            .find(|r| r["stage"] == stage && r["state"] == "completed")?;
        pinned_case_json(
            root,
            Path::new(row["receipt_path"].as_str()?),
            &row["receipt_sha256"],
        )
    };
    let Some(original) = artifact("sources") else {
        return json!({"review":{"state":"source_receipt_unavailable"},"scopes":[]});
    };
    let offer = artifact("registration-selection-offer-successor")
        .or_else(|| artifact("registration-selection-offer"))
        .unwrap_or(Value::Null);
    let registration = artifact("registration-selection")
        .or_else(|| artifact("registration"))
        .unwrap_or(Value::Null);
    let successor = &offer["host_source_successor"];
    let (sources, source_root, active_source) = if let Some(path) =
        successor["case_result"].as_str()
    {
        let path = Path::new(path);
        let Some(value) = pinned_case_json(root, path, &successor["case_result_sha256"]) else {
            return json!({"review":{"state":"active_source_successor_receipt_unavailable"},"scopes":[]});
        };
        (
            value,
            path.parent().unwrap_or(root).to_path_buf(),
            "verified_derived_source_successor",
        )
    } else {
        (
            original,
            root.join("pipeline/sources"),
            "original_source_receipt",
        )
    };
    let selection = summary["registration_selection"]
        .get("reference_selection")
        .or_else(|| offer.get("reference_selection"))
        .or_else(|| registration.get("reference_selection"))
        .unwrap_or(&sources["reference_selection"]);
    let owner = pinned_case_json(
        root,
        &source_root.join("case-input/case-inputs.json"),
        &sources["case_input_sha256"],
    )
    .unwrap_or(Value::Null);
    let hints = &owner["owner_hints"];
    let count = |v: &Value| v.as_array().map(Vec::len);
    let mut scopes = Vec::new();
    let mut source_counts = Vec::new();
    for p in sources["inventory_pins"].as_array().into_iter().flatten() {
        let Some(source_id) = p["source_id"]
            .as_str()
            .filter(|id| matches!(*id, "architectural" | "structural"))
        else {
            continue;
        };
        let inv = p["inventory"]
            .as_str()
            .and_then(|path| pinned_case_json(root, Path::new(path), &p["inventory_sha256"]));
        let Some(inv) = inv.filter(|v| {
            v["schema"] == "tomoai.dxf-semantic-inventory/1"
                && v["source_id"] == source_id
                && v["source_sha256"] == p["source_sha256"]
                && v["native_sha256"] == sources["native_sha256"]
                && v["all_native_pages_read"] == true
        }) else {
            source_counts
                .push(json!({"source_id":source_id,"state":"pinned_inventory_unavailable"}));
            continue;
        };
        let start = scopes.len();
        for scope in inv["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let Some(scope_id) = scope["sheet_grid_candidate_id"].as_str() else {
                continue;
            };
            let opaque = |v: &Value| {
                crate::agent_loop::hash(
                    &serde_json::to_vec(&json!([p["inventory_sha256"], scope_id, v]))
                        .unwrap_or_default(),
                )
            };
            let mut evidence = Vec::new();
            for title in scope["title_candidates"].as_array().into_iter().flatten() {
                let text = title["raw_text"]
                    .as_str()
                    .filter(|v| !v.contains('\\') && !v.contains("://"))
                    .map(|v| {
                        v.chars()
                            .filter(|c| !c.is_control())
                            .take(120)
                            .collect::<String>()
                    });
                let owner_match = selection["owner_reference_plan_hint"]["level_key"]
                    .as_str()
                    .is_some_and(|key| {
                        crate::dxf_case_input::actual_plan_title_matches(
                            title["raw_text"].as_str().unwrap_or(""),
                            key,
                        )
                    });
                evidence.push(json!({"kind":"title_candidate","text":text,"owner_plan_title_matches":owner_match,"evidence_id":opaque(title)}));
            }
            for label in scope["located_axis_labels"]
                .as_array()
                .into_iter()
                .flatten()
            {
                for occurrence in label["occurrences"].as_array().into_iter().flatten() {
                    let text = label["label"]
                        .as_str()
                        .filter(|v| !v.contains('\\') && !v.contains("://"))
                        .map(|v| {
                            v.chars()
                                .filter(|c| !c.is_control())
                                .take(32)
                                .collect::<String>()
                        });
                    evidence.push(json!({"kind":"located_axis_label","label":text,"evidence_id":opaque(occurrence)}));
                }
            }
            for axis in scope["actual_axis_references"]
                .as_array()
                .into_iter()
                .flatten()
            {
                evidence.push(json!({"kind":"native_axis_segment","evidence_id":opaque(axis)}));
            }
            let eligible = scope["nominal_mapping"]["linear_matrix"].is_array();
            let title_count = count(&scope["title_candidates"]);
            let located_count = count(&scope["located_axis_labels"]);
            let mut card = json!({"source_id":source_id,"source_role":if source_id=="architectural" {"architecture"} else {"structure"},
                "scope_id":scope_id,"native_axis_segment_count":scope["native_axis_segment_count"],
                "located_axis_label_count":located_count,"title_candidate_count":title_count,
                "nominal_mapping_available":eligible,"owner_reference_eligible":selection["eligible_scope_ids"].as_array().is_some_and(|ids|ids.iter().any(|id|id==scope_id)),
                "owner_compatible_candidate": selection["owner_compatible_scope_ids"].as_array().map(|ids|ids.iter().any(|id|id==scope_id)),
                "sheet_identity_verified":false,"physical_registration_verified":false});
            card["title_examples"] = json!(evidence
                .iter()
                .filter(|v| v["kind"] == "title_candidate")
                .take(2)
                .collect::<Vec<_>>());
            scopes.push(json!({"card":card,"evidence":evidence,"inventory_pin":p}));
        }
        let local = &scopes[start..];
        // A single real example per source in read; every other scope and its
        // exact evidence remain available through the paged inspection.
        let example = local.first().map(|v| {
            let mut card = v["card"].clone();
            let selected = v["evidence"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|e| e["kind"] == "located_axis_label")
                .or_else(|| {
                    v["evidence"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|e| e["kind"] == "native_axis_segment")
                });
            card["axis_evidence_example"] = json!(selected);
            card
        });
        source_counts.push(json!({"source_id":source_id,"state":"pinned_inventory_ready","scope_count":local.len(),
            "nominal_mapping_scope_count":local.iter().filter(|v|v["card"]["nominal_mapping_available"]==true).count(),
            "scope_example":example}));
    }
    json!({"review":{"state":sources["registration_state"],"registration_receipt_state":registration["state"],"active_source":active_source,"registration_selection_state":summary["registration_selection"]["state"],
        "reference_selection":{"basis":selection["basis"],"eligible_nominal_candidate_count":selection["eligible_nominal_candidate_count"],
        "owner_origin_candidate_count":selection["owner_origin_candidate_count"],"title_matching_candidate_count":selection["title_matching_candidate_count"],
        "selected_scope_id":selection["selected_scope_id"],"owner_selection_required":selection["owner_selection_required"],"owner_compatible_candidate_count":count(&selection["owner_compatible_scope_ids"]),"owner_reference_plan_level":selection["owner_reference_plan_hint"]["level_key"],"owner_reference_plan_role":selection["owner_reference_plan_hint"]["role"]},
        "owner_hint_counts":{"source_origins":count(&hints["source_origin_candidates"]),"axis_directions":count(&hints["axis_direction_candidates"]),
        "explicit_axis_spans":count(&hints["explicit_axis_pair_spans"]),"finished_levels":count(&hints["finished_level_elevations"])},
        "sources":source_counts,"scope_count":scopes.len(),"inspection_operations":["registration_catalog","registration_inspect"],"selection_supported":false,"explicit_owner_selection_supported":summary["state"]=="case_registration_selection_required"},
        "scopes":scopes})
}

fn registration_query(status: &Value, args: &Value) -> Result<Value> {
    if args.get("stop_after").is_some() {
        return Err(bad(
            "registration inspection does not select a stage boundary",
        ));
    }
    let catalog = &status["registration_catalog"];
    let scopes = catalog["scopes"]
        .as_array()
        .ok_or_else(|| bad("completed pinned source catalog unavailable"))?;
    let offset = args
        .get("offset")
        .map(|v| {
            v.as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| bad("invalid registration page offset"))
        })
        .transpose()?
        .unwrap_or(0);
    let limit = args
        .get("limit")
        .map(|v| {
            v.as_u64()
                .filter(|n| (1..=32).contains(n))
                .ok_or_else(|| bad("invalid registration page limit"))
        })
        .transpose()?
        .unwrap_or(12) as usize;
    let source = args
        .get("source_id")
        .map(|v| {
            v.as_str()
                .filter(|s| matches!(*s, "architectural" | "structural"))
                .ok_or_else(|| bad("unknown bound source identity"))
        })
        .transpose()?;
    let mut rows = scopes
        .iter()
        .filter(|v| source.is_none_or(|s| v["card"]["source_id"] == s))
        .collect::<Vec<_>>();
    let inspect = args["operation"] == "registration_inspect";
    let card = if inspect {
        let source = source.ok_or_else(|| bad("source identity required"))?;
        let scope = args["scope_id"]
            .as_str()
            .ok_or_else(|| bad("scope identity required"))?;
        let row = scopes
            .iter()
            .find(|r| r["card"]["source_id"] == source && r["card"]["scope_id"] == scope)
            .ok_or_else(|| bad("scope not present in pinned source catalog"))?;
        let card = row["card"].clone();
        rows = row["evidence"].as_array().into_iter().flatten().collect();
        card
    } else {
        if args.get("scope_id").is_some() {
            return Err(bad("scope identity requires registration_inspect"));
        }
        Value::Null
    };
    let total = rows.len();
    let page = rows
        .iter()
        .skip(offset)
        .take(limit)
        .map(|r| {
            if inspect {
                (*r).clone()
            } else {
                r["card"].clone()
            }
        })
        .collect::<Vec<_>>();
    let next = offset.saturating_add(page.len());
    Ok(
        json!({"schema":"tomoai.dxf-case-registration-review/1","state":"read_only_source_evidence",
        "registration_review":catalog["review"],"scope":card,"rows":page,"total":total,"next_offset":(next<total).then_some(next),
        "measurement_verified":false,"project_write_authorized":false}),
    )
}

fn source_segment_ids(row: &Value) -> BTreeSet<String> {
    row["source_segment_references"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            // Both native page pins, source pin, exact occurrence and segment are
            // needed. No same-code, coordinates, bbox, or nearest-neighbor match.
            let key = json!([
                r["source_sha256"].as_str()?,
                r["native_curve_receipt_sha256"].as_str()?,
                r["native_record_receipt_sha256"].as_str()?,
                r["record"].as_u64()?,
                r["segment"].as_u64()?,
                r["occurrence_path"].as_array()?
            ]);
            serde_json::to_string(&key).ok()
        })
        .collect::<Option<BTreeSet<_>>>()
        .unwrap_or_default()
}

fn candidate_class(row: &Value) -> String {
    row["class"]
        .as_str()
        .or_else(|| {
            let classes = row["semantic_candidates"].as_array()?;
            (classes.len() == 1).then(|| classes[0].as_str()).flatten()
        })
        .unwrap_or("unknown_or_ambiguous")
        .to_owned()
}

struct ReviewItem {
    class: String,
    reasons: BTreeSet<String>,
    code: Option<String>,
    schedule_size_mm: Option<[u64; 2]>,
    scope: Option<usize>,
    refs: BTreeSet<String>,
    generic_opening: bool,
    specific_opening: bool,
    raw_rows: usize,
}

fn review_items(rows: &[Value], scopes: &[(usize, Value)]) -> Vec<ReviewItem> {
    let mut items = Vec::new();
    for row in rows {
        let reason = row["reason"]
            .as_str()
            .unwrap_or("unresolved_source_evidence")
            .to_owned();
        let class = candidate_class(row);
        let code = row["opening_code"]
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 32
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            })
            .map(str::to_owned);
        let specific =
            row["actual_instance_label"].is_object() && row["source_schedule"].is_object();
        let generic = reason == "opening_requires_actual_schedule_symbol_or_host_evidence";
        let mut refs = source_segment_ids(row);
        // Only the pinned same-scope record can supply a compact row's missing
        // native identities. A reused candidate in two placements is ambiguous.
        let matches = scopes
            .iter()
            .filter_map(|(index, scope)| {
                if specific {
                    scope["opening_source_evidence"]["unresolved_candidates"]
                        .as_array()?
                        .iter()
                        .any(|v| v == row)
                        .then_some((*index, None))
                } else if generic {
                    let id = row["component_candidate_id"].as_str()?;
                    let found = scope["connected_line_candidates"]
                        .as_array()?
                        .iter()
                        .filter(|v| v["component_candidate_id"] == id)
                        .collect::<Vec<_>>();
                    (found.len() == 1).then(|| (*index, Some(found[0])))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let scope = if matches.len() == 1 {
            if let Some(source) = matches[0].1 {
                if refs.is_empty() {
                    refs = source_segment_ids(source);
                }
            }
            Some(matches[0].0)
        } else {
            None
        };
        items.push(ReviewItem {
            class,
            reasons: BTreeSet::from([reason]),
            code,
            schedule_size_mm: row["source_schedule"]["width_mm"]
                .as_u64()
                .zip(row["source_schedule"]["height_mm"].as_u64())
                .filter(|(w, h)| *w > 0 && *h > 0)
                .map(|(w, h)| [w, h]),
            scope,
            refs,
            generic_opening: generic,
            specific_opening: specific,
            raw_rows: 1,
        });
    }

    // Merge only a generic opening stroke that belongs to exactly one concrete
    // unresolved opening in the same authored scope. Preserve raw row counts;
    // the resulting count is review items, not surveyed physical products.
    let mut merges = Vec::new();
    for (i, row) in items.iter().enumerate() {
        if !row.generic_opening || row.scope.is_none() || row.refs.is_empty() {
            continue;
        }
        let matches = items
            .iter()
            .enumerate()
            .filter(|(j, other)| {
                *j != i
                    && other.specific_opening
                    && other.class == row.class
                    && other.scope == row.scope
                    && row.refs.is_subset(&other.refs)
            })
            .map(|(j, _)| j)
            .collect::<Vec<_>>();
        if matches.len() == 1 {
            merges.push((i, matches[0]));
        }
    }
    let mut merged = BTreeSet::new();
    for (from, to) in merges {
        let reasons = items[from].reasons.clone();
        let raw_rows = items[from].raw_rows;
        items[to].reasons.extend(reasons);
        items[to].raw_rows += raw_rows;
        merged.insert(from);
    }
    items
        .into_iter()
        .enumerate()
        .filter_map(|(index, row)| (!merged.contains(&index)).then_some(row))
        .collect()
}

fn compact_component_evidence(
    root: &Path,
    path: &Path,
    receipt: &Value,
    visual_index: &mut BTreeMap<(String, String), Value>,
    stage: &Value,
) -> Value {
    let rows = receipt["unresolved_component_candidates"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut scopes = Vec::new();
    let mut selections = BTreeMap::new();
    if let Some(parent) = path.parent() {
        if let Some(leaf) = receipt["source_collection"].as_str() {
            if let Some(collection) = pinned_case_json(
                root,
                &parent.join(leaf),
                &receipt["source_collection_sha256"],
            ) {
                scopes = collection["selected_actual_scopes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .filter_map(|(i, row)| {
                        let p = parent.join(format!("scope-{:03}-candidate.json", i + 1));
                        pinned_case_json(root, &p, &row["component_candidates_sha256"]).map(|v| {
                            selections.insert(i, row["scope"].clone());
                            (i, v)
                        })
                    })
                    .collect();
            }
        }
    }
    add_scope_review(visual_index, &scopes, &selections, receipt, stage);
    let items = review_items(rows, &scopes);
    // Keep every class/reason count. Examples are only a bounded readable
    // projection; the exact original candidate rows stay in their receipt.
    let mut groups: BTreeMap<(String, Vec<String>), (usize, usize, Vec<Value>)> = BTreeMap::new();
    for item in &items {
        let key = (
            item.class.clone(),
            item.reasons.iter().cloned().collect::<Vec<_>>(),
        );
        let entry = groups.entry(key).or_default();
        entry.0 += 1;
        entry.1 += item.raw_rows;
        if entry.2.len() < 4 {
            let id = (!item.refs.is_empty()).then(|| {
                crate::agent_loop::hash(
                    &serde_json::to_vec(&json!([item.scope, item.refs])).unwrap_or_default(),
                )
            });
            entry
                .2
                .push(json!({"opening_code":item.code,"known_schedule_width_height_mm":item.schedule_size_mm,"source_evidence_id":id,
                "exact_source_segment_count":item.refs.len(),"raw_candidate_rows":item.raw_rows}));
        }
    }
    let groups = groups
        .into_iter()
        .map(|((class, reasons), (count, raw, examples))| {
            json!({"class":class,"reasons":reasons,"review_items":count,"raw_candidate_rows":raw,
            "additional_examples":count-examples.len(),"examples":examples})
        })
        .collect::<Vec<_>>();
    json!({"raw_unresolved_candidate_rows":rows.len(),"review_items_not_physical_count":items.len(),
        "exact_shared_native_evidence_coalesced_rows":rows.len().saturating_sub(items.len()),"groups":groups})
}

// A selected source scope is not a missing-data diagnosis. Keep the role/level
// index separate from exact component-review matches, and never assign a
// stage-wide unresolved count to every selected sheet.
fn add_visual_scope(
    index: &mut BTreeMap<(String, String), Value>,
    selection: &Value,
    role: &str,
    level: &Value,
) {
    let (Some(source), Some(scope)) = (
        selection["source_id"].as_str(),
        selection["sheet_grid_candidate_id"].as_str(),
    ) else {
        return;
    };
    let entry = index
        .entry((source.to_owned(), scope.to_owned()))
        .or_insert_with(|| {
            json!({
                "source_id":source,"scope_id":scope,"selected_roles":[],"source_binding_review":[]
            })
        });
    let role = json!({"role":role,"level_key":level});
    let roles = entry["selected_roles"].as_array_mut().unwrap();
    if !roles.contains(&role) {
        roles.push(role);
    }
}

fn add_scope_review(
    index: &mut BTreeMap<(String, String), Value>,
    scopes: &[(usize, Value)],
    selections: &BTreeMap<usize, Value>,
    receipt: &Value,
    stage: &Value,
) {
    let mut candidate_scopes = BTreeMap::<String, BTreeSet<usize>>::new();
    for (i, candidate) in scopes {
        for key in [
            "connected_line_candidates",
            "parallel_band_candidates",
            "actual_closed_drawn_centerline_candidates",
            "actual_planar_face_outline_candidates",
        ] {
            for row in candidate[key].as_array().into_iter().flatten() {
                if let Some(id) = row["component_candidate_id"].as_str() {
                    candidate_scopes
                        .entry(id.to_owned())
                        .or_default()
                        .insert(*i);
                }
            }
        }
        for row in candidate["opening_source_evidence"]["unresolved_candidates"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if let Some(id) = row["component_candidate_id"].as_str() {
                candidate_scopes
                    .entry(id.to_owned())
                    .or_default()
                    .insert(*i);
            }
        }
    }
    // Only evidence lookup failures for which inspecting the real plan/labels
    // can help. Native construction failures and owner-only dimensional rules
    // are not visual proof of missing data.
    let actionable = |reason: &str| {
        matches!(
            reason,
            "opening_requires_actual_schedule_symbol_or_host_evidence"
                | "vertical_dimension_requires_adjustable_rule"
                | "window_sill_not_resolved_from_source_note_and_code"
        )
    };
    for row in receipt["unresolved_component_candidates"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(reason) = row["reason"].as_str().filter(|r| actionable(r)) else {
            continue;
        };
        let Some(id) = row["component_candidate_id"].as_str() else {
            continue;
        };
        let Some(matching) = candidate_scopes.get(id) else {
            continue;
        };
        if matching.len() != 1 {
            continue;
        }
        let Some(sel) = matching.iter().next().and_then(|i| selections.get(i)) else {
            continue;
        };
        let (Some(source), Some(scope)) = (
            sel["source_id"].as_str(),
            sel["sheet_grid_candidate_id"].as_str(),
        ) else {
            continue;
        };
        // Only the same actual selected plan scope, not another occurrence
        // of the candidate or an invented placement.
        let Some(item) = index.get_mut(&(source.to_owned(), scope.to_owned())) else {
            continue;
        };
        let review = item["source_binding_review"].as_array_mut().unwrap();
        let class = candidate_class(row);
        let level = &sel["logical_level_instance"];
        if let Some(existing) = review.iter_mut().find(|v| {
            v["stage"] == *stage
                && v["class"] == class
                && v["reason"] == reason
                && v["logical_level_instance"] == *level
        }) {
            existing["raw_candidate_rows"] =
                json!(existing["raw_candidate_rows"].as_u64().unwrap_or(0) + 1);
        } else {
            review.push(json!({"stage":stage,"class":class,"reason":reason,"logical_level_instance":level,"raw_candidate_rows":1,
            "classification":"source_binding_unresolved","source_absence_verified":false,"geometry_error_verified":false}));
        }
    }
}

fn compact_case_evidence(root: &Path, summary: &Value) -> Value {
    let mut unresolved = Vec::new();
    let mut horizontal = Value::Null;
    let mut vertical = Value::Null;
    let mut envelope = Value::Null;
    let mut visual_index = BTreeMap::new();
    let mut native_stage_feedback = Vec::new();
    for row in summary["stages"].as_array().into_iter().flatten() {
        let has_unresolved = row["unresolved_candidate_count"].as_u64().unwrap_or(0) > 0;
        let stage_name = row["stage"].as_str().unwrap_or("");
        let native_feedback = stage_name.starts_with("family-native-resolved")
            || stage_name.starts_with("family-design-append")
            || stage_name == "horizontal-joint-native"
            || stage_name == "foundation-native";
        if row["state"] != "completed"
            || !(has_unresolved
                || native_feedback
                || matches!(
                    row["stage"].as_str(),
                    Some("horizontal-plan" | "vertical-plan" | "envelope-plan")
                ))
        {
            continue;
        }
        let artifact = row["receipt_path"]
            .as_str()
            .and_then(|p| pinned_case_json(root, Path::new(p), &row["receipt_sha256"]));
        let Some(artifact) = artifact else {
            unresolved.push(json!({"stage":row["stage"],"raw_unresolved_candidate_rows":row["unresolved_candidate_count"],
                "source_details_state":"pinned_artifact_unavailable"}));
            continue;
        };
        if native_feedback {
            native_stage_feedback.push(json!({"stage":row["stage"],"receipt_state":artifact["state"],
                "native_geometry_written":artifact["native_geometry_written"],"append_eligible":artifact["append_eligible"],
                "apply_performed":artifact["apply_performed"],"actual_joint_material_verified":artifact["actual_joint_beam_plate_verified"],
                "actual_foundation_material_clearance_verified":artifact["actual_foundation_material_clearance_verified"],
                "terminal_resolution_unresolved_code":notice_token(&artifact["terminal_resolution_unresolved"]["code"]),
                "active_counts_from_final_native_head_only":true}));
        }
        if row["stage"] == "vertical-plan" {
            for v in artifact["source_selections"]
                .as_array()
                .into_iter()
                .flatten()
            {
                add_visual_scope(
                    &mut visual_index,
                    &v["selection"],
                    "column",
                    &v["source_interval_key"],
                );
            }
            let intervals=artifact["source_selections"].as_array().into_iter().flatten().map(|v|json!({"interval_key":v["source_interval_key"],"state":v["state"],"candidate_count":v["candidate_count"]})).collect::<Vec<_>>();
            vertical = json!({"receipt_state":artifact["state"],"source_interval_count":artifact["source_interval_count"],"selected_interval_count":artifact["selected_interval_count"],"intervals":intervals});
        }
        if row["stage"] == "envelope-plan" {
            for v in artifact["actual_source_level_selections"]
                .as_array()
                .into_iter()
                .flatten()
            {
                add_visual_scope(
                    &mut visual_index,
                    &v["actual_scope"],
                    "envelope",
                    &v["level_key"],
                );
            }
            let levels=artifact["actual_source_level_selections"].as_array().into_iter().flatten().map(|v|json!({"level_key":v["level_key"],"state":v["state"],"candidate_scope_count":v["candidate_scope_count"],"actual_structural_interval_count":v["actual_structural_interval_count"],"actual_architectural_datum_present":!v["actual_architectural_datum"].is_null()})).collect::<Vec<_>>();
            envelope = json!({"receipt_state":artifact["state"],"ready_stage_count":artifact["ready_stage_count"],"levels":levels});
        }
        if row["stage"] == "horizontal-plan"
            && artifact["schema"] == "tomoai.dxf-case-horizontal-plan/1"
        {
            for v in artifact["source_plane_candidates"]
                .as_array()
                .into_iter()
                .flatten()
            {
                add_visual_scope(
                    &mut visual_index,
                    &v["beam_selection"],
                    "beam",
                    &v["interval_key"],
                );
                add_visual_scope(
                    &mut visual_index,
                    &v["slab_selection"],
                    "slab",
                    &v["interval_key"],
                );
            }
            let planes = artifact["source_plane_candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| json!({"interval_key":p["interval_key"],"state":p["state"]}))
                .collect::<Vec<_>>();
            horizontal = json!({"receipt_state":artifact["state"],"beam_selections":artifact["beam_selections"],
                "slab_selections":artifact["slab_selections"],"source_plane_candidates":planes,
                "unresolved_plan_means_no_source_bound_selection_not_measured_absence":true,
                "review_instruction": "Do not infer beam or slab geometry for an interval whose corresponding source plan is unresolved."});
        }
        if has_unresolved && artifact["schema"] == "tomoai.dxf-component-draft/1" {
            let mut detail = compact_component_evidence(
                root,
                Path::new(row["receipt_path"].as_str().unwrap()),
                &artifact,
                &mut visual_index,
                &row["stage"],
            );
            detail["stage"] = row["stage"].clone();
            unresolved.push(detail);
        }
    }
    json!({"component_review":unresolved,"horizontal_source_plan":horizontal,"vertical_source_plan":vertical,"envelope_source_plan":envelope,
        "selected_visual_scopes":visual_index.into_values().collect::<Vec<_>>(),
        "native_stage_feedback":native_stage_feedback,
        "review_distinction":"Unresolved source binding is not proof the drawing lacks data. Confirmed source conflicts are separately listed as design notices; native execution states are separate from source recognition."})
}

#[cfg(test)]
mod compact_tests {
    use super::*;

    #[test]
    #[ignore = "actual retained authored native head; no source/native/provider replay"]
    fn actual_retained_active_native_component_review() {
        let p = PathBuf::from(std::env::var_os("TOMOAI_CASE_ACTIVE_HEAD").unwrap());
        let expected = std::env::var("TOMOAI_CASE_ACTIVE_HEAD_SHA").unwrap();
        assert_eq!(pin(&p).unwrap(), expected);
        let head = read(&p).unwrap();
        // Retained staged QA artifacts live in separate approved directories.
        // The production closure instead requires all stage paths under the
        // isolated case root. This test verifies the real head and child pins.
        let result = compact_native_head_review(&head, |stage| {
            let path = Path::new(stage["component_draft_path"].as_str()?);
            (pin(path).ok()? == stage["component_draft_sha256"].as_str()?)
                .then(|| read(path).ok())
                .flatten()
        })
        .unwrap();
        assert_eq!(
            result["logical_component_count"],
            head["logical_component_count"]
        );
        assert_eq!(
            result["native_occurrence_count"],
            head["actual_native_occurrence_count"]
        );
        assert_eq!(result["classes"].as_array().unwrap().len(), 8);
        assert!(result["source_notice_groups"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |v| v["kind"] == "column_outline_extends_outside_source_raft_plan_boundary"
                    && v["confirmation_required"] == true
            ));
        assert!(result["actual_unverified_family_fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["field"] == "finished_elevations_verified"));
        let wire = serde_json::to_string(&result).unwrap();
        assert!(!wire.contains("receipt_path"));
        assert!(!wire.contains("checkpoint_path"));
    }

    #[test]
    #[ignore = "actual retained authored case, no provider/native replay"]
    fn actual_retained_selected_stage_visual_scope_index() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_CASE_STAGE_VISUAL_ROOT").unwrap());
        let terminal = read(&root.join("terminal-status.json")).unwrap();
        let out = root.join("run");
        let summary = &terminal["case_summary"];
        let result = compact_case_evidence(&out, summary);
        let rows = result["selected_visual_scopes"].as_array().unwrap();
        assert!(rows.len() > 1);
        let identities = rows
            .iter()
            .map(|r| json!([r["source_id"], r["scope_id"]]).to_string())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(identities.len(), rows.len());
        assert!(rows
            .iter()
            .any(|v| v["selected_roles"].as_array().unwrap().len() > 1));
        assert!(rows.iter().any(|v| v["source_binding_review"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["class"] == "beam" && r["source_absence_verified"] == false)));
        let encoded = serde_json::to_string(&result["selected_visual_scopes"]).unwrap();
        assert!(!encoded.contains("receipt_path"));
        assert!(!encoded.contains("source_sha256"));
    }
    #[test]
    #[ignore = "actual retained source-only and successful generic receipts; no replay"]
    fn actual_retained_registration_catalog() {
        for (env, failure) in [
            ("TOMOAI_CASE_REGISTRATION_FAILED_ROOT", true),
            ("TOMOAI_CASE_COMPACT_ROOT", false),
        ] {
            let root = PathBuf::from(std::env::var_os(env).unwrap());
            let terminal = read(&root.join("terminal-status.json")).unwrap();
            let out = root.join("run");
            let source = out.join("pipeline/sources/result.json");
            let old_pin = pin(&source).unwrap();
            let req = read(&out.join("pipeline/request.json")).unwrap()["request"].clone();
            let bound_source = |leaf| {
                let path = out.join("case/input").join(leaf);
                DxfCaseSource {
                    sha256: pin(&path).unwrap(),
                    path,
                }
            };
            let binding = DxfCaseBinding {
                architecture: bound_source("architecture.dxf"),
                structure: bound_source("structure.dxf"),
                instruction: fs::read_to_string(out.join("case/instruction.md")).unwrap(),
                shared_units: None,
                native: PathBuf::from(req["native"].as_str().unwrap()),
                native_sha256: req["native_sha256"].as_str().unwrap().to_owned(),
                export_native: req["export_native"].as_str().map(|v| {
                    (
                        PathBuf::from(v),
                        req["export_native_sha256"].as_str().unwrap().to_owned(),
                    )
                }),
                out: out.clone(),
                axis_match_tolerance_mm: req["axis_match_tolerance_mm"].as_f64().unwrap(),
                source_time_budget_seconds: req["source_time_budget_seconds"].as_u64().unwrap(),
                adjustable_window_sill_concept_mm: req["adjustable_window_sill_concept_mm"]
                    .as_i64(),
                allow_isolated_draft: true,
                allow_local_preview: false,
            };
            let mut mcp =
                crate::mcp::LocalAgentMcp::with_dxf_case(DxfCaseSession::open(binding).unwrap());
            let mut rpc = |frame: Value| {
                mcp.exchange(
                    &serde_json::to_vec(&frame).unwrap(),
                    std::time::Instant::now() + std::time::Duration::from_secs(30),
                )
                .unwrap()
                .map(|v| serde_json::from_slice::<Value>(&v).unwrap())
            };
            rpc(
                json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"actual-retained-registration-test","version":"1"}}}),
            );
            rpc(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
            let list =
                rpc(json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}})).unwrap();
            let tool = list["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["name"] == TOOL)
                .unwrap();
            assert!(tool["inputSchema"]["properties"]["operation"]["enum"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "registration_inspect"));
            let mut id = 2;
            let mut call = |args: Value| {
                id += 1;
                rpc(json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":TOOL,"arguments":args}})).unwrap()["result"].clone()
            };
            let model = call(json!({"operation":"read"}))["structuredContent"].clone();
            assert_eq!(model["state"], terminal["case_summary"]["state"]);
            let review = &model["registration_review"];
            let total = review["scope_count"].as_u64().unwrap();
            assert!(total > 0);
            assert_eq!(review["selection_supported"], false);
            if failure {
                assert_eq!(model["state"], "source_evidence_only");
                assert_eq!(
                    review["registration_receipt_state"],
                    "unresolved_reference_scope"
                );
                assert_eq!(
                    review["reference_selection"]["eligible_nominal_candidate_count"],
                    0
                );
            } else {
                assert!(
                    review["reference_selection"]["eligible_nominal_candidate_count"]
                        .as_u64()
                        .unwrap()
                        > 0
                );
            }
            let page = call(json!({"operation":"registration_catalog","limit":1}))
                ["structuredContent"]
                .clone();
            assert_eq!(page["total"], total);
            assert_eq!(page["rows"].as_array().unwrap().len(), 1);
            let card = &page["rows"][0];
            let inspection=call(json!({"operation":"registration_inspect","source_id":card["source_id"],"scope_id":card["scope_id"],"limit":32}))["structuredContent"].clone();
            assert_eq!(inspection["scope"], *card);
            assert!(inspection["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["kind"] == "native_axis_segment"));
            if failure {
                assert_eq!(card["located_axis_label_count"], 0);
                assert_eq!(card["nominal_mapping_available"], false);
            } else {
                assert!(inspection["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v["kind"] == "located_axis_label"));
            }
            assert_eq!(
                call(
                    json!({"operation":"registration_inspect","source_id":card["source_id"],"scope_id":"missing"})
                )["isError"],
                true
            );
            for value in [model, page, inspection] {
                let encoded = serde_json::to_string(&value).unwrap();
                for forbidden in [
                    "receipt_path",
                    "checkpoint_path",
                    "source_sha256",
                    "linear_matrix",
                    "grid_bounds_xy_m",
                    "architecture.dxf",
                    "structure.dxf",
                ] {
                    assert!(!encoded.contains(forbidden));
                }
            }
            assert_eq!(pin(&source).unwrap(), old_pin);
        }
    }

    #[test]
    fn exact_scope_and_source_segments_not_equal_opening_codes_control_coalescing() {
        // Pure projection counterexample, not a claimed native fixture.
        let seg = |record| {
            json!({"source_sha256":"source","native_curve_receipt_sha256":"curve-page",
            "native_record_receipt_sha256":"record-page","record":record,"segment":0,"occurrence_path":[]})
        };
        let opening = |record| {
            json!({"class":"window","opening_code":"W1","reason":"window_sill_not_resolved_from_source_note_and_code",
            "actual_instance_label":{},"source_schedule":{},"source_segment_references":[seg(record)]})
        };
        let generic = json!({"semantic_candidates":["window"],"component_candidate_id":"generic",
            "reason":"opening_requires_actual_schedule_symbol_or_host_evidence"});
        let a = opening(1);
        let b = opening(2);
        let scope = json!({"connected_line_candidates":[{"component_candidate_id":"generic","source_segment_references":[seg(1)]}],
            "opening_source_evidence":{"unresolved_candidates":[a.clone(),b.clone()]}});
        let result = review_items(
            &[a.clone(), b.clone(), generic.clone()],
            &[(1, scope.clone())],
        );
        assert_eq!(result.len(), 2);
        assert_eq!(result.iter().map(|i| i.raw_rows).sum::<usize>(), 3);
        assert_eq!(result.iter().filter(|i| i.raw_rows == 2).count(), 1);
        // Shared source scope appears in more than one placement: ambiguous,
        // don't collapse even if the source lines are identical.
        let ambiguous = review_items(&[a, b, generic], &[(1, scope.clone()), (2, scope)]);
        assert_eq!(ambiguous.len(), 3);
    }

    #[test]
    #[ignore = "real retained generic case receipt, no provider or native replay"]
    fn actual_retained_case_compact_source_evidence() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_CASE_COMPACT_ROOT").unwrap());
        let terminal = read(&root.join("terminal-status.json")).unwrap();
        let out = root.join("run");
        let artifacts = out.join("pipeline");
        let cp = PathBuf::from(
            terminal["case_summary"]["native_head"]["checkpoint_path"]
                .as_str()
                .unwrap(),
        );
        let previous = pin(&cp).unwrap();
        let mut host = project_host_status(&out, terminal["case_summary"].clone()).unwrap();
        host["native_preview_state"] = terminal["native_preview_state"].clone();
        let model = model_status(&host);
        let detail = &model["compact_source_evidence"];
        let review = detail["component_review"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["stage"] == "envelope-floor_1")
            .unwrap();
        assert_eq!(review["raw_unresolved_candidate_rows"], 2);
        assert_eq!(review["review_items_not_physical_count"], 1);
        assert_eq!(review["exact_shared_native_evidence_coalesced_rows"], 1);
        let group = &review["groups"][0];
        assert_eq!(group["class"], "window");
        assert_eq!(group["examples"][0]["opening_code"], "W1");
        assert_eq!(
            group["examples"][0]["known_schedule_width_height_mm"],
            json!([1200, 1100])
        );
        assert_eq!(group["examples"][0]["raw_candidate_rows"], 2);
        assert!(group["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r == "window_sill_not_resolved_from_source_note_and_code"));
        assert!(group["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r == "opening_requires_actual_schedule_symbol_or_host_evidence"));
        let horizontal = &detail["horizontal_source_plan"];
        assert_eq!(horizontal["receipt_state"], "unresolved");
        assert_eq!(horizontal["beam_selections"], 0);
        assert_eq!(horizontal["slab_selections"], 0);
        assert!(horizontal["source_plane_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["state"] == "unresolved_plan"));
        assert!(model["stages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["stage"] == "horizontal-plan" && r["receipt_state"] == "unresolved"));
        let bytes = serde_json::to_vec(&model).unwrap();
        let encoded = std::str::from_utf8(&bytes).unwrap();
        assert!(!encoded.contains("receipt_path"));
        assert!(!encoded.contains("checkpoint_path"));
        assert!(!encoded.contains("user-selected-a.dxf"));
        assert!(!encoded.contains("source_sha256"));
        assert_eq!(pin(&cp).unwrap(), previous);
        let raw = read(&artifacts.join("envelope-floor_1/component-draft.json")).unwrap();
        assert_eq!(
            raw["unresolved_component_candidates"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let report = fs::read_dir(&out)
            .unwrap()
            .filter_map(|e| e.ok())
            .find(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("case-agent-receipt-")
            })
            .unwrap()
            .path();
        let original = read(&report).unwrap();
        let before = serde_json::to_vec(&original["last_tool_result"])
            .unwrap()
            .len();
        let proof = json!({"prior_model_status_bytes":before,"compact_model_status_bytes":bytes.len(),
            "native_checkpoint_sha256":previous,"raw_candidate_rows_retained":true,
            "provider_calls":0,"native_replayed":false,"compact_status":model});
        let proof_path = PathBuf::from(std::env::var_os("TOMOAI_CASE_COMPACT_PROOF").unwrap());
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(proof_path)
            .unwrap();
        use std::io::Write;
        file.write_all(&serde_json::to_vec_pretty(&proof).unwrap())
            .unwrap();
    }
}
