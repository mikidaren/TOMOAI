use crate::{
    local_cad_source::{digest_local_drawing_source, MAX_LOCAL_DXF_PAGED_SOURCE_BYTES},
    reference_runner::digest_file,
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
            .map(|v| json!({"stage":v["stage"],"state":v["state"],"receipt_state":v["receipt_state"]}))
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
    let evidence = compact_case_evidence(out, &summary);
    let mut status = json!({"state":summary["state"],"phase":"terminal",
        "geometry_kind":"dxf_reconstructed_case","provider_mode":"local_deterministic",
        "actual_remote_model_calls":0,"provider_boundary_attempts":0,"reported_tokens":0,
        "design_confirmation_notices":summary["design_confirmation_notices"],
        "project_write_authorized":false,"append_eligible":false,"native_preview_state":"not_started",
        "case_summary":summary,"compact_source_evidence":evidence});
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
        .map(|r| json!({"stage":r["stage"],"state":r["state"],"receipt_state":r["receipt_state"],"unresolved_candidate_count":r["unresolved_candidate_count"]}))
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
        "design_confirmation_notices":notices,"compact_source_evidence":status["compact_source_evidence"],"native_preview_state":status["native_preview_state"],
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

fn compact_component_evidence(root: &Path, path: &Path, receipt: &Value) -> Value {
    let rows = receipt["unresolved_component_candidates"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut scopes = Vec::new();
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
                        pinned_case_json(root, &p, &row["component_candidates_sha256"])
                            .map(|v| (i, v))
                    })
                    .collect();
            }
        }
    }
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

fn compact_case_evidence(root: &Path, summary: &Value) -> Value {
    let mut unresolved = Vec::new();
    let mut horizontal = Value::Null;
    for row in summary["stages"].as_array().into_iter().flatten() {
        let has_unresolved = row["unresolved_candidate_count"].as_u64().unwrap_or(0) > 0;
        if row["state"] != "completed" || !(has_unresolved || row["stage"] == "horizontal-plan") {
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
        if row["stage"] == "horizontal-plan"
            && artifact["schema"] == "tomoai.dxf-case-horizontal-plan/1"
        {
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
            );
            detail["stage"] = row["stage"].clone();
            unresolved.push(detail);
        }
    }
    json!({"component_review":unresolved,"horizontal_source_plan":horizontal})
}

#[cfg(test)]
mod compact_tests {
    use super::*;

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
