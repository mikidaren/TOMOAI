use crate::{
    local_cad_source::{digest_local_drawing_source, MAX_LOCAL_DXF_PAGED_SOURCE_BYTES},
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::{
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
        "operation":{"enum":["start","read","continue"]},
        "stop_after":{"enum":["sources","registration","vertical-append","complete"]}
    },"required":["operation"],"additionalProperties":false})
}

pub struct DxfCaseSession {
    binding: DxfCaseBinding,
    request: Value,
    pending: Option<Receiver<Result<Value>>>,
    latest: Option<Value>,
}

impl DxfCaseSession {
    /// A new directory contains only the two exact selected source copies and
    /// the owner's instruction. Reopening the same owner binding verifies the
    /// copies and can continue the existing case, not regenerate earlier stages.
    pub fn open(binding: DxfCaseBinding) -> Result<Self> {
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
        self.latest.clone().unwrap_or_else(
            || json!({"state":"source_case_ready","project_write_authorized":false}),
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
            .map(|v| json!({"stage":v["stage"],"state":v["state"]}))
            .collect::<Vec<_>>();
        json!({"state":"running","phase":"deterministic_source_case","completed_stage_receipts":stages,"project_write_authorized":false})
    }

    pub fn query(&mut self, args: &Value) -> Result<Value> {
        if args.as_object().is_none_or(|o| {
            o.keys()
                .any(|k| !matches!(k.as_str(), "operation" | "stop_after"))
        }) {
            return Err(bad("only case operation and stage boundary are accepted"));
        }
        let state = self.host_status();
        let operation = args["operation"]
            .as_str()
            .ok_or_else(|| bad("source case operation required"))?;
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
    let mut status = json!({"state":summary["state"],"phase":"terminal",
        "geometry_kind":"dxf_reconstructed_case","provider_mode":"local_deterministic",
        "actual_remote_model_calls":0,"provider_boundary_attempts":0,"reported_tokens":0,
        "design_confirmation_notices":summary["design_confirmation_notices"],
        "project_write_authorized":false,"append_eligible":false,"native_preview_state":"not_started",
        "case_summary":summary});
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
        status["append_eligible"] = json!(true);
    }
    Ok(status)
}

// The provider sees only the actual stage state and compact notice summaries.
// Actual paths, source text, full receipt and checkpoint remain host-only.
fn model_status(status: &Value) -> Value {
    let summary = &status["case_summary"];
    let stages = summary["stages"].as_array().into_iter().flatten()
        .map(|r| json!({"stage":r["stage"],"state":r["state"],"unresolved_candidate_count":r["unresolved_candidate_count"]}))
        .collect::<Vec<_>>();
    let notices = status["design_confirmation_notices"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|n| {
            json!({"kind":n["kind"],"classification":n["classification"],
            "confirmation_required":n["confirmation_required"],"nominal_sill_mm":n["nominal_sill_mm"],"actual_sill_verified":n["actual_sill_verified"]})
        })
        .collect::<Vec<_>>();
    json!({"schema":"tomoai.dxf-case-tool-result/1","state":status["state"],
        "execution":"local_deterministic_source_engine","provider_calls":0,
        "stages":if status["state"]=="running"{status["completed_stage_receipts"].clone()}else{json!(stages)},
        "logical_component_count":summary["native_head"]["logical_component_count"],
        "native_occurrence_count":summary["native_head"]["native_occurrence_count"],
        "design_confirmation_notices":notices,"native_preview_state":status["native_preview_state"],
        "measurement_verified":false,"physical_registration_verified":false,
        "complete_reconstruction_claim":false,"project_write_authorized":false,
        "owner_append_confirmation_required":true})
}
